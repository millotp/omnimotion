use core::future::poll_fn;
use core::sync::atomic::{fence, AtomicBool, AtomicU32, Ordering};
use core::task::Poll;

use atomic_waker::AtomicWaker;
use embassy_time::{Duration as EmbassyDuration, Timer};
use esp_hal::gpio::{AnyPin, Level, Output, OutputConfig, Pin};
use esp_hal::interrupt::Priority;
use esp_hal::peripherals::{GPIO, TIMG0};
use esp_hal::time::Duration;
use esp_hal::timer::timg::{TimerGroup, Wdt};
use esp_hal::timer::Timer as _;
use esp_hal::{handler, ram};
use heapless::spsc::{Consumer, Producer, Queue};
use omnimotion::{
    AbortGenerations, AbortState, AbortTicket, AxisMask, Segment, StepEngine, StepTiming, AXES,
    TICK_HZ,
};
use static_cell::StaticCell;

use super::supervisor;

pub(crate) type Watchdog = Wdt<TIMG0<'static>>;

const QUEUE_DEPTH: usize = 16;

/// Half the queue, so the feeder refills in batches rather than once per segment.
const REFILL_AT: usize = QUEUE_DEPTH / 2;

const PERIOD_US: u32 = 1_000_000 / TICK_HZ;
const _: () = assert!(
    PERIOD_US * TICK_HZ == 1_000_000,
    "TIMG0 ticks whole microseconds"
);

/// How long `on_tick` waits (10 ms) for the feeder to enqueue the deceleration
/// ramp after flushing queued lookahead on `request_stop`.
const STOP_REFILL_TICKS: u32 = 400;

/// The most missed ticks one late entry runs at once (200 us). While the ISR is
/// held off the rotor coasts on at the move's speed, so the catch-up brings its
/// field back to it; the steps come out together, at most this many per axis.
/// A longer stall, which the rotor does not coast through, shifts the rest of
/// the move later instead (`StepTiming::lost_ticks`).
const CATCH_UP_TICKS: u32 = 8;

/// STEP's low and high time between two pulses of one axis in one ISR run, in
/// CPU cycles at 240 MHz (200 ns; the TMC2209 needs 100 ns). A slower CPU clock
/// only waits longer.
const PULSE_HOLD_CYCLES: u32 = 48;

#[derive(Clone, Copy)]
struct QueuedSegment {
    segment: Segment,
    abort_gen: AbortTicket,
    seg_gen: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StopFlush {
    /// Stop arrived before the ISR loaded the move's first segment.
    NotStarted,
    /// Queued lookahead was dropped; decelerate from `(move_steps_left, rate)`
    /// under `seg_gen`.
    At {
        move_steps_left: u64,
        rate: u32,
        seg_gen: u32,
    },
}

struct AtomicPosition {
    low: AtomicU32,
    high: AtomicU32,
}

impl AtomicPosition {
    const fn new() -> Self {
        Self {
            low: AtomicU32::new(0),
            high: AtomicU32::new(0),
        }
    }

    fn store(&self, value: i64) {
        let bits = value as u64;
        self.low.store(bits as u32, Ordering::Relaxed);
        self.high.store((bits >> 32) as u32, Ordering::Relaxed);
    }

    fn load(&self) -> i64 {
        ((self.high.load(Ordering::Relaxed) as u64) << 32 | self.low.load(Ordering::Relaxed) as u64)
            as i64
    }
}

static POSITION: [AtomicPosition; AXES] = [const { AtomicPosition::new() }; AXES];
static POSITION_SEQUENCE: AtomicU32 = AtomicU32::new(0);
static IDLE: AtomicBool = AtomicBool::new(true);
static ABORTS: AbortGenerations = AbortGenerations::new();
static STOPS: AtomicU32 = AtomicU32::new(0);
static MOVE_STOP_BASE: AtomicU32 = AtomicU32::new(0);
static SEGMENT_GEN: AtomicU32 = AtomicU32::new(0);
static STOP_FLUSHED: AtomicBool = AtomicBool::new(false);
static STOP_STARTED: AtomicBool = AtomicBool::new(false);
static STOP_LEFT_LO: AtomicU32 = AtomicU32::new(0);
static STOP_LEFT_HI: AtomicU32 = AtomicU32::new(0);
static STOP_RATE: AtomicU32 = AtomicU32::new(0);
static STOP_SEG_GEN: AtomicU32 = AtomicU32::new(0);
static PERIOD_TICKS: AtomicU32 = AtomicU32::new(PERIOD_US);
static MAX_LATENESS_TICKS: AtomicU32 = AtomicU32::new(0);
static LATE_TICKS: AtomicU32 = AtomicU32::new(0);
static LOST_TICKS: AtomicU32 = AtomicU32::new(0);
static OVERRUNS: AtomicU32 = AtomicU32::new(0);
static SAMPLED_OVERRUNS: AtomicU32 = AtomicU32::new(0);
static UNDERRUN: AtomicBool = AtomicBool::new(false);
static ENGINE_FAULT: AtomicBool = AtomicBool::new(false);
static STARTED: AtomicBool = AtomicBool::new(false);
/// Lock-free, unlike embassy's `AtomicWaker`, which takes the global critical
/// section: the network on the other core keeps that busy enough to hold the
/// tick ISR and the feeder off it for milliseconds at a time.
static FEEDER: AtomicWaker = AtomicWaker::new();

/// About 16 ms of samples at 250 us: far longer than the board's executor is
/// ever held up.
const SAMPLE_DEPTH: usize = 64;
/// How often the reader drains the samples, in milliseconds.
const SAMPLE_POLL_MS: u64 = 4;

/// One reading of the endstops by the step ISR, during a move.
#[derive(Clone, Copy, Debug)]
pub struct EndstopSample {
    /// Ticks that ran a move, since boot. Steps are only taken on ticks, so
    /// however late the ISR runs, no axis moves further between two samples
    /// than the ticks between them allow.
    pub tick: u64,
    /// The raw step counters, as [`super::raw_position`] reads them.
    pub raw: [i64; AXES],
    /// As [`supervisor::endstops_triggered`] reads them.
    pub triggered: u8,
}

/// Ticks between two samples; zero while nobody reads them.
static SAMPLE_TICKS: AtomicU32 = AtomicU32::new(0);
static SAMPLES_LOST: AtomicBool = AtomicBool::new(false);
static SAMPLES_TAKEN: AtomicBool = AtomicBool::new(false);
/// Written once by `start`, before the timer interrupt is enabled; reached
/// afterwards only through the one `EndstopSamples` that `SAMPLES_TAKEN` admits.
static mut SAMPLE_CONSUMER: Option<Consumer<'static, EndstopSample>> = None;

/// The endstops, read by the step ISR every `interval_us` (rounded to whole
/// ticks) while a move runs, for as long as the returned reader lives. The ISR
/// keeps its rate whatever the executors do, where a task sampling on a timer
/// waits whenever its core runs something else. `None` while another reader
/// holds them, or before the step engine starts.
pub fn sample_endstops(interval_us: u32) -> Option<EndstopSamples> {
    if SAMPLES_TAKEN.swap(true, Ordering::Acquire) {
        return None;
    }
    // SAFETY: `SAMPLES_TAKEN` admits one reader at a time.
    let Some(consumer) = (unsafe { (*core::ptr::addr_of_mut!(SAMPLE_CONSUMER)).as_mut() }) else {
        SAMPLES_TAKEN.store(false, Ordering::Release);
        return None;
    };
    while consumer.dequeue().is_some() {}
    SAMPLES_LOST.store(false, Ordering::Release);
    let ticks = (u64::from(interval_us) * u64::from(TICK_HZ) / 1_000_000).max(1);
    SAMPLE_TICKS.store(ticks as u32, Ordering::Release);
    Some(EndstopSamples { consumer })
}

/// See [`sample_endstops`]. Sampling stops when it is dropped.
pub struct EndstopSamples {
    consumer: &'static mut Consumer<'static, EndstopSample>,
}

impl EndstopSamples {
    /// The oldest sample not yet read.
    pub fn take(&mut self) -> Option<EndstopSample> {
        self.consumer.dequeue()
    }

    /// Whether samples were dropped, the queue full, since the last call.
    pub fn lost(&mut self) -> bool {
        SAMPLES_LOST.swap(false, Ordering::AcqRel)
    }

    /// Waits for the next poll: a few samples are queued, or the poll interval
    /// has passed. The step ISR does not wake the reader. A wake takes the
    /// scheduler's lock, which the radio can hold for long enough to make the
    /// tick overrun. The queue holds [`SAMPLE_DEPTH`] samples, far more than a
    /// poll's worth. The last of a move may stay queued when it ends: read them
    /// with `take` afterwards.
    pub async fn wait(&mut self) {
        Timer::after(EmbassyDuration::from_millis(SAMPLE_POLL_MS)).await;
    }
}

impl Drop for EndstopSamples {
    fn drop(&mut self) {
        SAMPLE_TICKS.store(0, Ordering::Release);
        SAMPLES_TAKEN.store(false, Ordering::Release);
    }
}

/// One GPIO bit per axis, so a tick drives every axis with a single register
/// write and all three step edges land on the same cycle.
struct Bits {
    step: [u32; AXES],
    dir: [u32; AXES],
    dir_all: u32,
    /// Held only to keep the pins as outputs; the ISR writes the registers.
    _step: [Output<'static>; AXES],
    _dir: [Output<'static>; AXES],
}

impl Bits {
    fn new(step: [AnyPin<'static>; AXES], dir: [AnyPin<'static>; AXES]) -> Self {
        let step_bits = core::array::from_fn(|axis| bit(&step[axis]));
        let dir_bits: [u32; AXES] = core::array::from_fn(|axis| bit(&dir[axis]));
        let config = OutputConfig::default();

        Self {
            step: step_bits,
            dir: dir_bits,
            dir_all: dir_bits.iter().fold(0, |all, bit| all | bit),
            _step: step.map(|pin| Output::new(pin, Level::Low, config)),
            _dir: dir.map(|pin| Output::new(pin, Level::Low, config)),
        }
    }

    fn mask(bits: &[u32; AXES], axes: AxisMask) -> u32 {
        let mut mask = 0;
        for (axis, bit) in bits.iter().enumerate() {
            if axes & (1 << axis) != 0 {
                mask |= bit;
            }
        }
        mask
    }
}

fn bit(pin: &AnyPin<'static>) -> u32 {
    let number = pin.number();
    // Every step and dir pin on this board is GPIO4-9, which keeps the ISR to
    // the low bank and therefore to one register.
    assert!(number < 32, "GPIO{number} is outside the low bank");
    1 << number
}

/// `w1ts`/`w1tc` only act on the bits written, so these never disturb a pin the
/// rest of the firmware owns.
#[inline(always)]
fn set(mask: u32) {
    if mask != 0 {
        GPIO::regs().out_w1ts().write(|w| unsafe { w.bits(mask) });
    }
}

#[inline(always)]
fn clear(mask: u32) {
    if mask != 0 {
        GPIO::regs().out_w1tc().write(|w| unsafe { w.bits(mask) });
    }
}

fn publish_position(position: [i64; AXES]) {
    POSITION_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    fence(Ordering::Release);
    for (counter, value) in POSITION.iter().zip(position) {
        counter.store(value);
    }
    POSITION_SEQUENCE.fetch_add(1, Ordering::Release);
}

struct Interrupt {
    engine: StepEngine,
    segments: Consumer<'static, QueuedSegment>,
    bits: Bits,
    /// STEP bits currently high, retired on the next tick.
    pulsed: u32,
    dir: AxisMask,
    active_move: bool,
    move_ending: bool,
    stopping: bool,
    awaiting_stop_ramp: bool,
    stop_wait_ticks: u32,
    period_ticks: u32,
    samples: Producer<'static, EndstopSample>,
    /// Ticks that ran a move, since boot.
    ticks: u64,
}

impl Interrupt {
    #[inline(always)]
    fn sample(&mut self) {
        let sample = EndstopSample {
            tick: self.ticks,
            raw: self.engine.position(),
            triggered: supervisor::endstops_triggered(),
        };
        if self.samples.enqueue(sample).is_err() {
            SAMPLES_LOST.store(true, Ordering::Release);
        }
    }

    /// One tick of the move: loads the next segment when the engine is idle,
    /// steps, and samples. `None` once this ISR run has nothing more to do
    /// (idle, faulted, or waiting for the stop ramp); otherwise whether it took
    /// an endstop sample.
    #[inline(always)]
    fn advance(&mut self) -> Option<bool> {
        while self.engine.idle() {
            let expected_seg_gen = SEGMENT_GEN.load(Ordering::Acquire);
            match self.segments.dequeue() {
                Some(queued)
                    if queued.abort_gen != ABORTS.requested()
                        || queued.seg_gen != expected_seg_gen =>
                {
                    FEEDER.wake();
                    continue;
                }
                Some(queued) => {
                    let segment = queued.segment;
                    IDLE.store(false, Ordering::Release);
                    if segment.start.is_some() {
                        self.active_move = true;
                    }
                    self.awaiting_stop_ramp = false;
                    self.move_ending = segment.last;
                    if self.engine.load(segment).is_err() {
                        self.fault();
                        return None;
                    }
                    if self.segments.len() <= REFILL_AT {
                        FEEDER.wake();
                    }
                    break;
                }
                None => {
                    if self.awaiting_stop_ramp {
                        self.stop_wait_ticks += 1;
                        if self.stop_wait_ticks <= STOP_REFILL_TICKS {
                            FEEDER.wake();
                            return None;
                        }
                    }
                    if self.active_move && !self.move_ending {
                        UNDERRUN.store(true, Ordering::Release);
                        self.engine.abort();
                    }
                    self.go_idle();
                    return None;
                }
            }
        }

        let Ok(tick) = self.engine.tick() else {
            self.fault();
            return None;
        };

        // Direction changes only at the start of a move, so this stays off the hot path.
        if tick.dir != self.dir {
            let forward = Bits::mask(&self.bits.dir, tick.dir);
            set(forward);
            clear(self.bits.dir_all & !forward);
            self.dir = tick.dir;
        }

        // Most ticks step nothing, so the mask computation stays off that path.
        if tick.step != 0 {
            let pulse = Bits::mask(&self.bits.step, tick.step);
            set(pulse);
            self.pulsed = pulse;

            publish_position(self.engine.position());
        }

        self.ticks += 1;
        let every = SAMPLE_TICKS.load(Ordering::Relaxed);
        let sampled = every != 0 && self.ticks % u64::from(every) == 0;
        if sampled {
            self.sample();
        }
        Some(sampled)
    }

    #[inline(always)]
    fn rearm(&self) {
        let regs = TIMG0::regs();
        regs.int_clr().write(|w| w.t(0).clear_bit_by_one());
        regs.t(0).config().modify(|_, w| w.alarm_en().set_bit());
    }

    #[inline(always)]
    fn discard(&mut self) {
        self.engine.abort();
        while self.segments.dequeue().is_some() {}
    }

    #[inline(always)]
    fn fault(&mut self) {
        ENGINE_FAULT.store(true, Ordering::Release);
        self.discard();
        self.go_idle();
    }

    /// Parks the timer until the feeder enqueues again. The re-check closes the
    /// race with an enqueue or abort that saw the timer still running.
    #[inline(always)]
    fn go_idle(&mut self) {
        self.active_move = false;
        self.move_ending = false;
        self.stopping = false;
        self.awaiting_stop_ramp = false;
        self.stop_wait_ticks = 0;
        IDLE.store(true, Ordering::Release);
        FEEDER.wake();
        park_timer();
        if !self.segments.is_empty() || ABORTS.pending() {
            kick_timer();
        }
    }
}

#[inline(always)]
fn kick_timer() {
    if STARTED.load(Ordering::Acquire) {
        let regs = TIMG0::regs();
        let timer = regs.t(0);
        if timer.config().read().en().bit_is_clear() {
            timer.loadlo().write(|w| unsafe { w.load_lo().bits(0) });
            timer.loadhi().write(|w| unsafe { w.load_hi().bits(0) });
            timer.load().write(|w| unsafe { w.load().bits(1) });
            regs.int_clr().write(|w| w.t(0).clear_bit_by_one());
            timer
                .config()
                .modify(|_, w| w.en().set_bit().alarm_en().set_bit());
        }
    }
}

#[inline(always)]
fn park_timer() {
    TIMG0::regs()
        .t(0)
        .config()
        .modify(|_, w| w.en().clear_bit().alarm_en().clear_bit());
}

/// Written once by `start` before the timer interrupt is enabled, and read only
/// by `on_tick` afterwards. `STARTED` rejects a second `start` so that stays true.
static mut INTERRUPT: Option<Interrupt> = None;

/// Feeds segments to the step ISR.
pub(crate) struct Stepper {
    segments: Producer<'static, QueuedSegment>,
    step_bits: [u32; AXES],
    dir_bits: [u32; AXES],
}

/// One axis's STEP and DIR, driven directly for a wiring check. Both go back to
/// their previous levels on drop, because the ISR assumes DIR still holds the
/// level it last wrote.
pub(crate) struct HeldLines<'a> {
    _stepper: &'a mut Stepper,
    #[cfg(feature = "virtual-hardware")]
    axis: usize,
    step: u32,
    dir: u32,
    saved: u32,
}

impl HeldLines<'_> {
    pub(crate) fn drive(&mut self, step: bool, dir: bool) {
        let high = if step { self.step } else { 0 } | if dir { self.dir } else { 0 };
        set(high);
        clear((self.step | self.dir) & !high);
        #[cfg(feature = "virtual-hardware")]
        crate::virtual_hardware::set_lines(self.axis, step, dir);
    }
}

impl Drop for HeldLines<'_> {
    fn drop(&mut self) {
        let lines = self.step | self.dir;
        set(self.saved & lines);
        clear(lines & !self.saved);
        #[cfg(feature = "virtual-hardware")]
        crate::virtual_hardware::set_lines(
            self.axis,
            self.saved & self.step != 0,
            self.saved & self.dir != 0,
        );
    }
}

/// Installs the tick ISR and starts TIMG0. Panics if called twice.
pub(crate) fn start(
    timg0: TIMG0<'static>,
    step: [AnyPin<'static>; AXES],
    dir: [AnyPin<'static>; AXES],
) -> (Stepper, Watchdog) {
    assert!(
        !STARTED.swap(true, Ordering::SeqCst),
        "the step engine is already running"
    );

    static QUEUE: StaticCell<Queue<QueuedSegment, QUEUE_DEPTH>> = StaticCell::new();
    let (producer, consumer) = QUEUE.init(Queue::new()).split();
    static SAMPLES: StaticCell<Queue<EndstopSample, SAMPLE_DEPTH>> = StaticCell::new();
    let (samples, sample_consumer) = SAMPLES.init(Queue::new()).split();

    let timers = TimerGroup::new(timg0);
    let timer = timers.timer0;
    let watchdog = timers.wdt;
    timer.set_interrupt_handler(on_tick);
    timer
        .load_value(Duration::from_micros(PERIOD_US as u64))
        .expect("tick rate out of range for TIMG0");
    timer.enable_auto_reload(true);

    let t0 = TIMG0::regs().t(0);
    let period_ticks = (((u64::from(t0.alarmhi().read().bits() & 0x3F_FFFF)) << 32)
        | u64::from(t0.alarmlo().read().bits()))
    .clamp(1, u64::from(u32::MAX)) as u32;
    PERIOD_TICKS.store(period_ticks, Ordering::Release);
    MAX_LATENESS_TICKS.store(0, Ordering::Release);
    LATE_TICKS.store(0, Ordering::Release);
    LOST_TICKS.store(0, Ordering::Release);
    OVERRUNS.store(0, Ordering::Release);
    SAMPLED_OVERRUNS.store(0, Ordering::Release);

    let bits = Bits::new(step, dir);
    let (step_bits, dir_bits) = (bits.step, bits.dir);

    // Safety: the ISR stays disabled until INTERRUPT is initialized once.
    unsafe {
        INTERRUPT = Some(Interrupt {
            engine: StepEngine::new(),
            segments: consumer,
            bits,
            pulsed: 0,
            dir: AxisMask::MAX,
            active_move: false,
            move_ending: false,
            stopping: false,
            awaiting_stop_ramp: false,
            stop_wait_ticks: 0,
            period_ticks,
            samples,
            ticks: 0,
        });
        SAMPLE_CONSUMER = Some(sample_consumer);
    }
    timer.enable_interrupt(true);
    timer.start();

    (
        Stepper {
            segments: producer,
            step_bits,
            dir_bits,
        },
        watchdog,
    )
}

pub(crate) fn abort() -> AbortTicket {
    let ticket = ABORTS.request();
    kick_timer();
    FEEDER.wake();
    ticket
}

/// Asks the running move to decelerate to a stop; see `AbortHandle::request_stop`.
pub(crate) fn request_stop() {
    STOPS.fetch_add(1, Ordering::AcqRel);
    if !IDLE.load(Ordering::Acquire) {
        kick_timer();
    }
    FEEDER.wake();
}

pub(crate) fn stop_generation() -> u32 {
    STOPS.load(Ordering::Acquire)
}

/// Resets per-move stop tracking and returns `(stop_base, seg_gen)` for the new
/// move.
pub(crate) fn begin_move() -> (u32, u32) {
    let stop_base = STOPS.load(Ordering::Acquire);
    MOVE_STOP_BASE.store(stop_base, Ordering::Release);
    STOP_FLUSHED.store(false, Ordering::Release);
    let seg_gen = SEGMENT_GEN.fetch_add(1, Ordering::AcqRel).wrapping_add(1);
    (stop_base, seg_gen)
}

/// Step-timer entry jitter and ISR run time measured since boot. Lock-free and
/// safe from any core.
pub fn step_timing() -> StepTiming {
    let period = PERIOD_TICKS.load(Ordering::Relaxed).max(1);
    let us = |ticks: u32| (u64::from(ticks) * u64::from(PERIOD_US) / u64::from(period)) as u32;
    StepTiming {
        max_lateness_us: us(MAX_LATENESS_TICKS.load(Ordering::Relaxed)),
        late_ticks: LATE_TICKS.load(Ordering::Relaxed),
        lost_ticks: LOST_TICKS.load(Ordering::Relaxed),
        overruns: OVERRUNS.load(Ordering::Relaxed),
        sampled_overruns: SAMPLED_OVERRUNS.load(Ordering::Relaxed),
    }
}

/// The timer's count since its last alarm (auto-reload restarts it at zero).
#[inline(always)]
fn since_alarm() -> u32 {
    let timer = TIMG0::regs().t(0);
    timer.update().write(|w| w.update().set_bit());
    while timer.update().read().update().bit_is_set() {}
    (((u64::from(timer.hi().read().bits() & 0x3F_FFFF)) << 32)
        | u64::from(timer.lo().read().bits()))
    .min(u64::from(u32::MAX)) as u32
}

/// Moves the running counter to `value`. LOADLO is also what auto-reload puts
/// back at each alarm, so it returns to zero afterwards.
#[inline(always)]
fn set_counter(value: u32) {
    let timer = TIMG0::regs().t(0);
    timer.loadlo().write(|w| unsafe { w.load_lo().bits(value) });
    timer.load().write(|w| unsafe { w.load().bits(1) });
    timer.loadlo().write(|w| unsafe { w.load_lo().bits(0) });
}

#[inline(always)]
fn hold_pulse() {
    use esp_hal::xtensa_lx::timer::get_cycle_count;
    let start = get_cycle_count();
    while get_cycle_count().wrapping_sub(start) < PULSE_HOLD_CYCLES {}
}

pub(crate) fn aborting() -> bool {
    ABORTS.pending()
}

pub(crate) fn abort_generation() -> AbortTicket {
    ABORTS.requested()
}

pub(crate) fn abort_state() -> AbortState {
    ABORTS.state()
}

pub(crate) async fn await_abort(ticket: AbortTicket) {
    while !ABORTS.is_acknowledged(ticket) {
        Timer::after(EmbassyDuration::from_millis(1)).await;
    }
}

pub(crate) fn position() -> [i64; AXES] {
    loop {
        let before = POSITION_SEQUENCE.load(Ordering::Acquire);
        if before & 1 != 0 {
            continue;
        }
        let position = core::array::from_fn(|axis| POSITION[axis].load());
        fence(Ordering::Acquire);
        let after = POSITION_SEQUENCE.load(Ordering::Relaxed);
        if before == after {
            return position;
        }
    }
}

pub(crate) fn underrun() -> bool {
    UNDERRUN.load(Ordering::Acquire)
}

pub(crate) fn engine_fault() -> bool {
    ENGINE_FAULT.load(Ordering::Acquire)
}

impl Stepper {
    pub(crate) fn clear_fault(&mut self) -> bool {
        if !self.drained() || aborting() {
            return false;
        }
        UNDERRUN.store(false, Ordering::Release);
        ENGINE_FAULT.store(false, Ordering::Release);
        true
    }

    pub(crate) fn enqueue(
        &mut self,
        segment: Segment,
        abort_gen: AbortTicket,
        seg_gen: u32,
    ) -> Result<(), Segment> {
        let result = self
            .segments
            .enqueue(QueuedSegment {
                segment,
                abort_gen,
                seg_gen,
            })
            .map_err(|queued| queued.segment);
        // The timer is not started here: a move's first slice is a single step
        // that the engine takes on the first tick, so the ISR would finish it
        // before the feeder could plan the next segment and report an underrun.
        // The feeder starts it with `run` once it has filled the queue.
        result
    }

    /// Starts the ISR on what is queued; harmless while it is already running.
    pub(crate) fn run(&self) {
        kick_timer();
    }

    /// `None` unless the queue is drained and no abort is pending, so the ISR
    /// never writes these pins while they are held.
    pub(crate) fn hold_lines(&mut self, axis: usize) -> Option<HeldLines<'_>> {
        if axis >= AXES || !self.drained() || aborting() {
            return None;
        }
        let (step, dir) = (self.step_bits[axis], self.dir_bits[axis]);
        let saved = GPIO::regs().out().read().bits() & (step | dir);
        Some(HeldLines {
            _stepper: self,
            #[cfg(feature = "virtual-hardware")]
            axis,
            step,
            dir,
            saved,
        })
    }

    /// True once the queue has drained and the engine has finished its segment.
    pub(crate) fn drained(&self) -> bool {
        self.segments.is_empty() && IDLE.load(Ordering::Acquire)
    }

    /// Resolves once the ISR has freed room in the queue, finished the move, or
    /// an abort is pending.
    pub(crate) async fn room(&self) {
        self.wake_when(true).await
    }

    /// Resolves once the ISR has finished the move or an abort is pending. Waiting
    /// for room instead would return at once and never yield to the executor.
    pub(crate) async fn finish(&self) {
        self.wake_when(false).await
    }

    async fn wake_when(&self, room: bool) {
        poll_fn(|context| {
            FEEDER.register(context.waker());

            if (room && self.segments.ready())
                || self.drained()
                || aborting()
                || (!STOP_FLUSHED.load(Ordering::Acquire)
                    && STOPS.load(Ordering::Acquire) != MOVE_STOP_BASE.load(Ordering::Acquire))
            {
                Poll::Ready(())
            } else {
                Poll::Pending
            }
        })
        .await
    }

    /// Waits until the ISR has dropped queued lookahead for the requested stop,
    /// or returns `None` if a hard abort superseded it.
    pub(crate) async fn wait_stop_flush(&self, abort_gen: AbortTicket) -> Option<StopFlush> {
        poll_fn(|context| {
            FEEDER.register(context.waker());
            if ABORTS.requested() != abort_gen || aborting() {
                return Poll::Ready(None);
            }
            if STOP_FLUSHED.load(Ordering::Acquire) {
                if !STOP_STARTED.load(Ordering::Relaxed) {
                    return Poll::Ready(Some(StopFlush::NotStarted));
                }
                let move_steps_left = (u64::from(STOP_LEFT_HI.load(Ordering::Relaxed)) << 32)
                    | u64::from(STOP_LEFT_LO.load(Ordering::Relaxed));
                return Poll::Ready(Some(StopFlush::At {
                    move_steps_left,
                    rate: STOP_RATE.load(Ordering::Relaxed),
                    seg_gen: STOP_SEG_GEN.load(Ordering::Relaxed),
                }));
            }
            Poll::Pending
        })
        .await
    }
}

#[handler(priority = Priority::Priority3)]
#[ram]
fn on_tick() {
    // Safety: see INTERRUPT. This is the only reader.
    let Some(state) = (unsafe { (*core::ptr::addr_of_mut!(INTERRUPT)).as_mut() }) else {
        return;
    };

    // Auto-reload reset the counter to zero when the alarm fired, so what it
    // has counted since then is the ISR's entry lateness.
    let lateness = since_alarm();
    if lateness > state.period_ticks {
        LATE_TICKS.fetch_add(1, Ordering::Relaxed);
    }
    if lateness > MAX_LATENESS_TICKS.load(Ordering::Relaxed) {
        MAX_LATENESS_TICKS.fetch_max(lateness, Ordering::Relaxed);
    }

    // With the alarm off since it fired, the counter ran on past every later
    // period without reloading: each whole period is a tick that never ran.
    // Putting the counter back on the tick grid keeps the next alarm on time,
    // and the missed ticks run below, so the steps keep to real time.
    let missed = lateness / state.period_ticks;
    if missed > 0 {
        set_counter(lateness % state.period_ticks);
    }
    let catch_up = missed.min(CATCH_UP_TICKS);
    if missed > catch_up {
        LOST_TICKS.fetch_add(missed - catch_up, Ordering::Relaxed);
    }

    state.rearm();

    // The TMC2209 needs at least 100 ns of STEP high and sets no upper bound, so
    // holding the pulse until the next tick is legal.
    clear(core::mem::take(&mut state.pulsed));

    let abort_request = ABORTS.requested();
    if ABORTS.pending() {
        state.discard();
        ABORTS.acknowledge(abort_request);
        state.go_idle();
        return;
    }

    if !state.stopping
        && !STOP_FLUSHED.load(Ordering::Relaxed)
        && STOPS.load(Ordering::Acquire) != MOVE_STOP_BASE.load(Ordering::Acquire)
    {
        state.stopping = true;
        let new_seg_gen = SEGMENT_GEN.fetch_add(1, Ordering::AcqRel).wrapping_add(1);
        while state.segments.dequeue().is_some() {}
        if state.active_move {
            let (left, rate) = state.engine.flush_for_stop();
            STOP_STARTED.store(true, Ordering::Relaxed);
            STOP_LEFT_LO.store(left as u32, Ordering::Relaxed);
            STOP_LEFT_HI.store((left >> 32) as u32, Ordering::Relaxed);
            STOP_RATE.store(rate, Ordering::Relaxed);
            STOP_SEG_GEN.store(new_seg_gen, Ordering::Relaxed);
            STOP_FLUSHED.store(true, Ordering::Release);
            FEEDER.wake();
            if left == 0 {
                state.go_idle();
                return;
            }
            state.awaiting_stop_ramp = true;
            state.stop_wait_ticks = 0;
        } else {
            STOP_STARTED.store(false, Ordering::Relaxed);
            STOP_FLUSHED.store(true, Ordering::Release);
            state.go_idle();
            return;
        }
    }

    let mut sampled = false;
    for run in 0..=catch_up {
        if run > 0 && state.pulsed != 0 {
            hold_pulse();
            clear(core::mem::take(&mut state.pulsed));
            hold_pulse();
        }
        match state.advance() {
            Some(took_sample) => sampled |= took_sample,
            None => return,
        }
    }

    // The alarm disables itself when it fires, and the entry above enabled it
    // again. Still disabled, the alarm fired during this run, so the next tick
    // enters late by the rest of it.
    if !TIMG0::regs().t(0).config().read().alarm_en().bit_is_set() {
        OVERRUNS.fetch_add(1, Ordering::Relaxed);
        if sampled {
            SAMPLED_OVERRUNS.fetch_add(1, Ordering::Relaxed);
        }
    }
}
