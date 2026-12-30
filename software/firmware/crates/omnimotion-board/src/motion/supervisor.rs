extern crate alloc;

use alloc::boxed::Box;
use core::future::poll_fn;
use core::marker::PhantomData;
use core::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, Ordering};
use core::task::Poll;

use atomic_waker::AtomicWaker;
use embassy_time::{Duration, Instant, Timer};
use esp_hal::gpio::{Input, Output};
use esp_hal::timer::timg::MwdtStage;
use omnimotion::devices::endstop::{self, EndstopBank, EndstopConfig, ENDSTOPS};
use omnimotion::devices::power::{Rails, SupplyMonitor};
pub use omnimotion::machine::fault::Fault;
use omnimotion::{AxisMask, AXES};

use crate::diag::inventory::Vmon;
use crate::diag::log;
use crate::motion::stepper;
use crate::motion::Motion;

const POLL_INTERVAL: Duration = Duration::from_millis(2);

static LATCHED: AtomicU32 = AtomicU32::new(0);
static DRIVERS_ENABLED: AtomicBool = AtomicBool::new(false);
/// One bit per axis whose zero is where homing put it. Cleared with the
/// outputs, as nothing holds an axis in place after that.
static HOMED: AtomicU32 = AtomicU32::new(0);
static HOMING_FIRED: AtomicBool = AtomicBool::new(false);
static TRIPPING: AtomicBool = AtomicBool::new(false);
static SUPERVISOR_WAKER: AtomicWaker = AtomicWaker::new();
static EVENT_WAKER: AtomicWaker = AtomicWaker::new();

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
    Fault::all_in(latched()).next()
}

/// Latches `fault` and switches OUT1 and OUT2 off, logging it the first time.
pub(crate) fn latch(fault: Fault) {
    let before = LATCHED.fetch_or(fault as u32, Ordering::AcqRel);
    #[cfg(not(feature = "lite"))]
    crate::outputs::all_off();
    if !fault.is_in(before) {
        log::push_fmt(format_args!("fault latched: {}", fault.name()));
    }
    EVENT_WAKER.wake();
}

pub(crate) fn drivers_enabled() -> bool {
    DRIVERS_ENABLED.load(Ordering::Acquire)
}

pub(crate) fn homed() -> AxisMask {
    HOMED.load(Ordering::Acquire) as AxisMask
}

pub(crate) fn set_homed(axis: usize, homed: bool) {
    if homed {
        HOMED.fetch_or(1 << axis, Ordering::AcqRel);
    } else {
        HOMED.fetch_and(!(1 << axis), Ordering::AcqRel);
    }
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

/// The endstop inputs as one bitmask, bit n the level of En. Each idles high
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
    let config = installed().map_or([EndstopConfig::UNUSED; ENDSTOPS], |endstops| {
        endstops.config
    });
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

/// The triggered limit that a move of `delta` steps would push further into.
pub(crate) fn limit_against(delta: &[i64; AXES]) -> Option<usize> {
    let endstops = installed()?;
    endstop::limit_against(&endstops.config, endstop_levels(), delta)
}

struct Hardware {
    watchdog: stepper::Watchdog,
    drv_en: Output<'static>,
    diag: [Input<'static>; AXES],
    bank: EndstopBank,
    vmon: Vmon,
    supply: SupplyMonitor,
    trigger: Option<HomingTrigger>,
    ignored_diag: Option<usize>,
    watchers: usize,
    idle_off: Option<Duration>,
    /// When the outputs came on or a motor was last seen turning.
    active_at: Instant,
    seen_move: u32,
}

impl Hardware {
    fn disable(&mut self) {
        self.drv_en.set_low();
        DRIVERS_ENABLED.store(false, Ordering::Release);
        HOMED.store(0, Ordering::Release);
        self.supply.reset();
        self.watchdog.disable();
    }

    /// Switches the outputs off once nothing has moved for `idle_off`.
    fn rest_when_idle(&mut self) {
        let Some(idle_off) = self.idle_off else {
            return;
        };
        let (turning, moves) = stepper::activity();
        if turning || moves != self.seen_move {
            self.seen_move = moves;
            self.active_at = Instant::now();
        } else if self.drv_en.is_set_high() && self.active_at.elapsed() >= idle_off {
            self.disable();
            log::push_fmt(format_args!("idle: motors off"));
        }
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
        let limits = hw.bank.faulting(triggered);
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

/// Clears `TRIPPING` even when the trip's future is dropped half way, as a
/// `select` over `wait_for_fault` does.
struct Tripping;

impl Drop for Tripping {
    fn drop(&mut self) {
        TRIPPING.store(false, Ordering::Release);
        EVENT_WAKER.wake();
    }
}

async fn trip_fault(fault: Fault) {
    TRIPPING.store(true, Ordering::Release);
    let _tripping = Tripping;
    let ticket = stepper::abort();
    with_hw(|hw| {
        hw.watchdog.feed();
        hw.disable();
    });
    latch(fault);
    stepper::await_abort(ticket).await;
}

/// Continuously supervises the motor supply, DIAG, limit switches and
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
        with_hw(Hardware::rest_when_idle);
        Timer::after(POLL_INTERVAL).await;
    }
}

struct EventWatch;

impl Drop for EventWatch {
    fn drop(&mut self) {
        with_hw(|hw| {
            hw.watchers = hw.watchers.saturating_sub(1);
            // A stall that ended a homing pass stays on DIAG while the driver is restored, until the
            // backoff, which ignores it too, has taken the load off.
            hw.ignored_diag = match hw.trigger.take() {
                Some(HomingTrigger::Diag(axis)) if HOMING_FIRED.load(Ordering::Acquire) => {
                    Some(axis)
                }
                _ => None,
            };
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
        drv_en: Output<'static>,
        diag: [Input<'static>; AXES],
        endstops: [Input<'static>; ENDSTOPS],
        config: [EndstopConfig; ENDSTOPS],
        vmon: Vmon,
        idle_off: Option<Duration>,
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
        HOMED.store(0, Ordering::Release);
        HOMING_FIRED.store(false, Ordering::Release);
        TRIPPING.store(false, Ordering::Release);
        ENDSTOPS_INSTALLED.store(installed, Ordering::Release);
        with_hw(|_| {});
        // SAFETY: initialized on the board's core before `enable_drivers` wakes `supervise`.
        unsafe {
            HARDWARE = Some(Hardware {
                watchdog,
                drv_en,
                diag,
                bank: EndstopBank::new(config),
                vmon,
                supply: SupplyMonitor::new(),
                trigger: None,
                ignored_diag: None,
                watchers: 0,
                idle_off,
                active_at: Instant::now(),
                seen_move: 0,
            });
        }
        Self { _core: PhantomData }
    }

    /// The rails as VMOTOR reads now.
    pub fn rails(&mut self) -> Rails {
        with_hw(|hw| hw.vmon.read()).unwrap_or(Rails { motor_mv: 0 })
    }

    pub fn drivers_enabled(&self) -> bool {
        drivers_enabled()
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
            hw.active_at = Instant::now();
            hw.drv_en.set_high();
            DRIVERS_ENABLED.store(true, Ordering::Release);
        });
        SUPERVISOR_WAKER.wake();
    }

    pub fn disable_drivers(&mut self) {
        with_hw(|hw| hw.disable());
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

    /// AIN (J17) at the pin, in millivolts: 0 to about 3100.
    #[cfg(not(feature = "lite"))]
    pub(crate) fn ain_mv(&mut self) -> u16 {
        with_hw(|hw| hw.vmon.read_ain_mv()).unwrap_or(0)
    }

    /// Clears faults only while disabled and healthy. With nothing latched
    /// there is nothing to clear, whatever the outputs are doing.
    pub fn clear(&mut self, motion: &mut Motion) -> bool {
        self.clear_except(motion, false)
    }

    /// `clear`, for an axis parked on its limit: the limits triggered now no
    /// longer refuse it, and none of them faults again until it has released
    /// once. Meanwhile only moves away from the limit are accepted.
    pub fn clear_to_back_off(&mut self, motion: &mut Motion) -> bool {
        self.clear_except(motion, true)
    }

    fn clear_except(&mut self, motion: &mut Motion, back_off: bool) -> bool {
        with_hw(|hw| {
            hw.watchdog.feed();
            if latched() == 0 && !stepper::underrun() && !stepper::engine_fault() {
                return true;
            }
            // Refusing on a reference would strand a machine parked on its datum.
            let limits = endstops_triggered() & hw.bank.limits();
            if hw.drv_en.is_set_high()
                || hw.diag.iter().any(Input::is_high)
                || (limits != 0 && !back_off)
                || !motion.clear_fault()
            {
                return false;
            }
            hw.supply.reset();
            hw.bank.reset();
            hw.bank.ignore_until_released(limits);
            clear_latch();
            true
        })
        .unwrap_or(false)
    }

    /// Limits debounce against their configured type; the motor supply debounces
    /// over three samples; DIAG trips immediately. References are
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
