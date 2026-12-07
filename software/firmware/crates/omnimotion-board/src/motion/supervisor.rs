extern crate alloc;

use alloc::boxed::Box;
use core::future::poll_fn;
use core::marker::PhantomData;
use core::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, Ordering};
use core::task::Poll;

use atomic_waker::AtomicWaker;
use embassy_time::{Duration, Timer};
use esp_hal::gpio::{Input, Output};
use esp_hal::timer::timg::MwdtStage;
use omnimotion::devices::endstop::{self, EndstopBank, EndstopConfig, EndstopRole, ENDSTOPS};
use omnimotion::devices::power::{Rails, SupplyMonitor};
use omnimotion::AXES;

use crate::diag::inventory::Vmon;
use crate::diag::log;
use crate::motion::stepper;
use crate::motion::Motion;

const POLL_INTERVAL: Duration = Duration::from_millis(2);

/// Protection flags only clear while ENN is inactive.
const RESET_PULSE: Duration = Duration::from_millis(10);

static LATCHED: AtomicU32 = AtomicU32::new(0);
static DRIVERS_ENABLED: AtomicBool = AtomicBool::new(false);
static HOMING_FIRED: AtomicBool = AtomicBool::new(false);
static TRIPPING: AtomicBool = AtomicBool::new(false);
static SUPERVISOR_WAKER: AtomicWaker = AtomicWaker::new();
static EVENT_WAKER: AtomicWaker = AtomicWaker::new();

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Fault {
    EStop = 1 << 0,
    Endstop = 1 << 1,
    Diag = 1 << 2,
    Underrun = 1 << 3,
    MotionEngine = 1 << 4,
    Driver = 1 << 5,
    /// VMOTOR left the motor-ready window for three consecutive readings with
    /// the outputs on. The TMC2209s run their logic off it, so they come back
    /// with power-on defaults (strapped microsteps, full current) and must be
    /// configured again before another step; `Board::enable` does that.
    Supply = 1 << 6,
}

impl Fault {
    const ALL: [Self; 7] = [
        Self::EStop,
        Self::Endstop,
        Self::Diag,
        Self::Underrun,
        Self::MotionEngine,
        Self::Driver,
        Self::Supply,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::EStop => "emergency stop",
            Self::Endstop => "limit switch",
            Self::Diag => "driver diagnostic",
            Self::Underrun => "step underrun",
            Self::MotionEngine => "motion engine",
            Self::Driver => "motor driver",
            Self::Supply => "motor supply lost",
        }
    }

    /// Whether `bits`, as `latched` returns them, include this fault.
    pub fn is_in(self, bits: u32) -> bool {
        bits & self as u32 != 0
    }

    /// The names of the faults latched in `bits`, as `latched` returns them.
    pub fn names(bits: u32) -> impl Iterator<Item = &'static str> {
        Self::ALL
            .into_iter()
            .filter(move |fault| fault.is_in(bits))
            .map(Self::name)
    }
}

/// What a homing pass waits for; handed back unlatched instead of faulting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HomingTrigger {
    Diag(usize),
    Endstop(usize),
}

pub fn latched() -> u32 {
    LATCHED.load(Ordering::Acquire)
}

fn first_latched() -> Option<Fault> {
    let bits = latched();
    Fault::ALL.into_iter().find(|fault| fault.is_in(bits))
}

/// Latches `fault`, logging it the first time.
pub(crate) fn latch(fault: Fault) {
    if !fault.is_in(LATCHED.fetch_or(fault as u32, Ordering::AcqRel)) {
        log::push_fmt(format_args!("fault latched: {}", fault.name()));
    }
    EVENT_WAKER.wake();
}

pub(crate) fn clear_latch() {
    LATCHED.store(0, Ordering::Release);
}

/// The endstop inputs and their wiring live outside the supervisor, so they
/// can be read from anywhere, even while a move has the supervisor watching.
struct Endstops {
    #[cfg(not(feature = "virtual-hardware"))]
    pins: [Input<'static>; ENDSTOPS],
    config: [EndstopConfig; ENDSTOPS],
}

// SAFETY: published once, complete, and never written again; reading an input
// only reads the GPIO input register.
unsafe impl Sync for Endstops {}

/// Set once by `FaultSupervisor::new`. No lock: the application samples the
/// endstops every few hundred microseconds on the board's core, and the global
/// critical section is held for long stretches by the network on the other.
static ENDSTOPS_INSTALLED: AtomicPtr<Endstops> = AtomicPtr::new(core::ptr::null_mut());

fn installed() -> Option<&'static Endstops> {
    // SAFETY: only `FaultSupervisor::new` stores here, a pointer to a leaked box.
    unsafe { ENDSTOPS_INSTALLED.load(Ordering::Acquire).as_ref() }
}

/// The six inputs as one bitmask, bit n the level of En. Each idles high
/// through its pull-up.
#[cfg(not(feature = "virtual-hardware"))]
pub(crate) fn endstop_levels() -> u8 {
    installed().map_or(u8::MAX, |endstops| {
        endstops
            .pins
            .iter()
            .enumerate()
            .filter(|(_, pin)| pin.is_high())
            .fold(0, |levels, (endstop, _)| levels | 1 << endstop)
    })
}

/// The levels the installed machine model implies: each input is low while its endstop is
/// triggered, or high while it is, for a connector wired the other way round.
#[cfg(feature = "virtual-hardware")]
pub(crate) fn endstop_levels() -> u8 {
    let triggered = crate::virtual_hardware::triggered();
    let config = installed().map_or([EndstopConfig::UNUSED; ENDSTOPS], |endstops| endstops.config);
    (0..ENDSTOPS)
        .filter(|&endstop| (triggered & (1 << endstop) != 0) != config[endstop].active_low)
        .fold(0, |levels, endstop| levels | 1 << endstop)
}

/// The fitted endstops triggered right now (bit n is En), undebounced. Cheap
/// enough to sample every few hundred microseconds during a move, and takes
/// no lock.
pub fn endstops_triggered() -> u8 {
    installed().map_or(0, |endstops| {
        endstop::triggered(&endstops.config, endstop_levels())
    })
}

struct Hardware {
    watchdog: stepper::Watchdog,
    #[cfg_attr(feature = "virtual-hardware", allow(dead_code))]
    estop: Input<'static>,
    drv_en: Output<'static>,
    diag: [Input<'static>; AXES],
    bank: EndstopBank,
    vmon: Vmon,
    supply: SupplyMonitor,
    trigger: Option<HomingTrigger>,
    ignored_diag: Option<usize>,
    watchers: usize,
}

impl Hardware {
    #[cfg(not(feature = "virtual-hardware"))]
    fn estop_closed(&self) -> bool {
        self.estop.is_low()
    }

    #[cfg(feature = "virtual-hardware")]
    fn estop_closed(&self) -> bool {
        true
    }

    fn disable(&mut self) {
        self.drv_en.set_low();
        DRIVERS_ENABLED.store(false, Ordering::Release);
        self.supply.reset();
        self.watchdog.disable();
    }
}

/// Core-1 supervisor state, reached only from the board executor's tasks
/// (`FaultSupervisor` is `!Send` and `supervise` is spawned on the same core)
/// through synchronous `with_hw` closures that never await.
static mut HARDWARE: Option<Hardware> = None;
static HW_BORROWED: AtomicBool = AtomicBool::new(false);

fn with_hw<R>(f: impl FnOnce(&mut Hardware) -> R) -> Option<R> {
    assert!(
        !HW_BORROWED.swap(true, Ordering::Acquire),
        "re-entered FaultSupervisor hardware state"
    );
    // SAFETY: single-core task-only access, guarded against re-entrancy by
    // `HW_BORROWED` and never held across an await point.
    let result = unsafe { (*core::ptr::addr_of_mut!(HARDWARE)).as_mut().map(f) };
    HW_BORROWED.store(false, Ordering::Release);
    result
}

#[derive(Clone, Copy)]
enum PollOutcome {
    Ok,
    Triggered,
    Tripped(Fault),
}

fn poll_once() -> PollOutcome {
    let Some(outcome) = with_hw(|hw| {
        hw.watchdog.feed();
        if stepper::underrun() {
            return PollOutcome::Tripped(Fault::Underrun);
        }
        if stepper::engine_fault() {
            return PollOutcome::Tripped(Fault::MotionEngine);
        }
        if !hw.estop_closed() {
            return PollOutcome::Tripped(Fault::EStop);
        }
        if hw.drv_en.is_set_high() {
            let rails = hw.vmon.read();
            if hw.supply.sample(rails) {
                log::push_fmt(format_args!("motor supply read {} mV", rails.motor_mv));
                return PollOutcome::Tripped(Fault::Supply);
            }
        }

        for axis in 0..AXES {
            if hw.diag[axis].is_high() {
                if hw.trigger == Some(HomingTrigger::Diag(axis)) {
                    HOMING_FIRED.store(true, Ordering::Release);
                    EVENT_WAKER.wake();
                    return PollOutcome::Triggered;
                }
                if hw.ignored_diag == Some(axis) {
                    continue;
                }
                log::push_fmt(format_args!("M{axis} DIAG asserted"));
                return PollOutcome::Tripped(Fault::Diag);
            }
        }

        let triggered = hw.bank.sample(endstop_levels());
        if let Some(HomingTrigger::Endstop(endstop)) = hw.trigger {
            if triggered & (1 << endstop) != 0 {
                HOMING_FIRED.store(true, Ordering::Release);
                EVENT_WAKER.wake();
                return PollOutcome::Triggered;
            }
        }
        // References are deliberately driven into, so only limits trip.
        let limits = triggered & hw.bank.role_mask(EndstopRole::Limit);
        if limits != 0 {
            log::push_fmt(format_args!("limit E{} triggered", limits.trailing_zeros()));
            return PollOutcome::Tripped(Fault::Endstop);
        }
        PollOutcome::Ok
    }) else {
        return PollOutcome::Ok;
    };
    outcome
}

async fn trip_fault(fault: Fault) {
    TRIPPING.store(true, Ordering::Release);
    let ticket = stepper::abort();
    with_hw(|hw| {
        hw.watchdog.feed();
        hw.disable();
    });
    latch(fault);
    stepper::await_abort(ticket).await;
    TRIPPING.store(false, Ordering::Release);
    EVENT_WAKER.wake();
}

/// Continuously supervises the motor supply, e-stop, DIAG, limit switches and
/// hardware watchdog on the board's core whenever the outputs are enabled or a
/// caller is waiting on [`FaultSupervisor`].
#[embassy_executor::task]
pub(crate) async fn supervise() {
    loop {
        poll_fn(|cx| {
            SUPERVISOR_WAKER.register(cx.waker());
            let active = DRIVERS_ENABLED.load(Ordering::Acquire)
                || with_hw(|hw| hw.watchers > 0).unwrap_or(false);
            if active {
                Poll::Ready(())
            } else {
                Poll::Pending
            }
        })
        .await;

        if let PollOutcome::Tripped(fault) = poll_once() {
            trip_fault(fault).await;
        }
        Timer::after(POLL_INTERVAL).await;
    }
}

struct EventWatch;

impl Drop for EventWatch {
    fn drop(&mut self) {
        with_hw(|hw| {
            hw.watchers = hw.watchers.saturating_sub(1);
            hw.trigger = None;
            hw.ignored_diag = None;
        });
    }
}

pub struct FaultSupervisor {
    /// Ties `FaultSupervisor` (and `Board`) to the core that built it.
    _core: PhantomData<*const ()>,
}

impl FaultSupervisor {
    pub(crate) fn new(
        mut watchdog: stepper::Watchdog,
        estop: Input<'static>,
        drv_en: Output<'static>,
        diag: [Input<'static>; AXES],
        endstops: [Input<'static>; ENDSTOPS],
        config: [EndstopConfig; ENDSTOPS],
        vmon: Vmon,
    ) -> Self {
        watchdog.set_timeout(MwdtStage::Stage0, esp_hal::time::Duration::from_secs(5));
        #[cfg(feature = "virtual-hardware")]
        let _ = endstops;
        let installed = Box::leak(Box::new(Endstops {
            #[cfg(not(feature = "virtual-hardware"))]
            pins: endstops,
            config,
        }));
        LATCHED.store(0, Ordering::Release);
        DRIVERS_ENABLED.store(false, Ordering::Release);
        HOMING_FIRED.store(false, Ordering::Release);
        TRIPPING.store(false, Ordering::Release);
        ENDSTOPS_INSTALLED.store(installed, Ordering::Release);
        with_hw(|_| {});
        // SAFETY: initialized on the board's core before `enable_drivers` wakes `supervise`.
        unsafe {
            HARDWARE = Some(Hardware {
                watchdog,
                estop,
                drv_en,
                diag,
                bank: EndstopBank::new(config),
                vmon,
                supply: SupplyMonitor::new(),
                trigger: None,
                ignored_diag: None,
                watchers: 0,
            });
        }
        Self { _core: PhantomData }
    }

    /// E-stop pole A idles low through the closed contact and rises when the
    /// button opens or the cable breaks.
    pub fn estop_closed(&self) -> bool {
        with_hw(|hw| hw.estop_closed()).unwrap_or(false)
    }

    /// The rails as VMOTOR reads now.
    pub fn rails(&mut self) -> Rails {
        with_hw(|hw| hw.vmon.read()).unwrap_or(Rails { motor_mv: 0 })
    }

    pub fn drivers_enabled(&self) -> bool {
        DRIVERS_ENABLED.load(Ordering::Acquire)
    }

    /// Arms the watchdog and wakes the background supervisor task: from here
    /// until `disable_drivers`, hardware faults and VMOTOR are polled every 2 ms
    /// whether a move is running or not.
    pub fn enable_drivers(&mut self) {
        with_hw(|hw| {
            hw.supply.reset();
            hw.bank.reset();
            hw.watchdog.enable();
            hw.watchdog.feed();
            hw.drv_en.set_high();
            DRIVERS_ENABLED.store(true, Ordering::Release);
        });
        SUPERVISOR_WAKER.wake();
    }

    pub fn disable_drivers(&mut self) {
        with_hw(|hw| hw.disable());
    }

    /// Clears latched driver protection while the outputs stay disabled.
    pub async fn reset_driver_fault(&mut self) {
        self.disable_drivers();
        Timer::after(RESET_PULSE).await;
    }

    pub fn diag_asserted(&self, axis: usize) -> bool {
        with_hw(|hw| hw.diag[axis].is_high()).unwrap_or(false)
    }

    pub fn endstop_config(&self, endstop: usize) -> Option<EndstopConfig> {
        with_hw(|hw| hw.bank.config(endstop)).flatten()
    }

    /// Whether a connector reads triggered right now, undebounced.
    pub fn endstop_asserted(&self, endstop: usize) -> bool {
        endstops_triggered() & (1 << endstop) != 0
    }

    pub async fn trip(&mut self, fault: Fault) {
        trip_fault(fault).await;
    }

    /// Clears faults only while disabled and healthy. With nothing latched
    /// there is nothing to clear, whatever the outputs are doing.
    pub fn clear(&mut self, motion: &mut Motion) -> bool {
        with_hw(|hw| {
            hw.watchdog.feed();
            if latched() == 0 && !stepper::underrun() && !stepper::engine_fault() {
                return true;
            }
            // Refusing on a reference would strand a machine parked on its datum.
            let limits = hw.bank.role_mask(EndstopRole::Limit);
            if hw.drv_en.is_set_high()
                || !hw.estop_closed()
                || hw.diag.iter().any(Input::is_high)
                || endstops_triggered() & limits != 0
                || !motion.clear_fault()
            {
                return false;
            }
            hw.supply.reset();
            hw.bank.reset();
            clear_latch();
            true
        })
        .unwrap_or(false)
    }

    /// Limits debounce against their configured type; the motor supply debounces
    /// over three samples; DIAG and the e-stop trip immediately. References are
    /// ignored: a job is expected to drive into them.
    pub async fn wait_for_fault(&mut self) -> Fault {
        self.wait_for_event(None, None)
            .await
            .expect("ordinary supervision never treats DIAG as a homing event")
    }

    /// Returns `None` when the homing trigger fires; other faults are latched.
    pub(crate) async fn wait_for_homing_event(&mut self, trigger: HomingTrigger) -> Option<Fault> {
        self.wait_for_event(Some(trigger), None).await
    }

    /// Supervises the retreat off the datum. A StallGuard pass must ignore its
    /// own DIAG, which stays asserted until the load comes off.
    pub(crate) async fn wait_for_backoff_fault(&mut self, trigger: HomingTrigger) -> Fault {
        let ignored_diag = match trigger {
            HomingTrigger::Diag(axis) => Some(axis),
            HomingTrigger::Endstop(_) => None,
        };
        self.wait_for_event(None, ignored_diag)
            .await
            .expect("backoff ignores its selected DIAG instead of returning it")
    }

    async fn wait_for_event(
        &mut self,
        trigger: Option<HomingTrigger>,
        ignored_diag: Option<usize>,
    ) -> Option<Fault> {
        with_hw(|hw| {
            hw.watchdog.feed();
            if trigger.is_some() {
                hw.bank.reset();
            }
            hw.trigger = trigger;
            hw.ignored_diag = ignored_diag;
            hw.watchers += 1;
        });
        HOMING_FIRED.store(false, Ordering::Release);
        let _watch = EventWatch;
        SUPERVISOR_WAKER.wake();

        while TRIPPING.load(Ordering::Acquire) {
            Timer::after(Duration::from_millis(1)).await;
        }
        if let Some(fault) = first_latched() {
            return Some(fault);
        }
        match poll_once() {
            PollOutcome::Tripped(fault) => {
                trip_fault(fault).await;
                return Some(fault);
            }
            PollOutcome::Triggered => return None,
            PollOutcome::Ok => {}
        }

        poll_fn(|cx| {
            EVENT_WAKER.register(cx.waker());
            if !TRIPPING.load(Ordering::Acquire) {
                if let Some(fault) = first_latched() {
                    return Poll::Ready(Some(fault));
                }
            }
            if trigger.is_some() && HOMING_FIRED.load(Ordering::Acquire) {
                return Poll::Ready(None);
            }
            Poll::Pending
        })
        .await
    }
}
