use core::cell::Cell;

use embassy_futures::select::{select, Either};
use embassy_time::{Duration, Timer};
use omnimotion::devices::endstop::{EndstopKind, EndstopRole};
use omnimotion::devices::tmc2209::{Driver, DriverConfig, DriverStatus, Error, ADDRESSES};
use omnimotion::motion::homing::PassSteps;
pub use omnimotion::motion::homing::{Homed, HomingConfig, HomingSensor};
use omnimotion::{Limits, AXES};

use crate::motion::stepper;
use crate::motion::supervisor::{self, Fault, FaultSupervisor, HomingTrigger};
use crate::motion::{Motion, MotionError, Outcome};
use crate::{Board, TmcDriver, TmcError};

/// The driver's stall flag may still be set from the previous move, so nothing
/// may move for this long before a StallGuard pass starts.
const SETTLE: Duration = Duration::from_secs(2);

#[derive(Debug)]
pub enum HomingError {
    Driver(Error<TmcError>),
    Motion(MotionError),
    PreassertedDiag,
    /// Still on its reference after stepping twice the backoff off it. No
    /// fault was latched.
    PreassertedEndstop,
    DriverFault,
    Cleanup,
    Backoff,
    /// The reference was still asserted after backing off, so the axis was not
    /// zeroed. Nothing was latched; increase `backoff`.
    BackoffTooShort,
    /// Interrupted by a fault the supervisor latched, or by an abort request.
    Aborted,
    InvalidConfiguration,
}

impl From<Error<TmcError>> for HomingError {
    fn from(error: Error<TmcError>) -> Self {
        Self::Driver(error)
    }
}

impl From<MotionError> for HomingError {
    fn from(error: MotionError) -> Self {
        Self::Motion(error)
    }
}

async fn fail_safe(
    faults: &mut FaultSupervisor,
    fault: Fault,
    error: HomingError,
) -> Result<bool, HomingError> {
    faults.trip(fault).await;
    Err(error)
}

async fn arm_stallguard(
    driver: &mut TmcDriver<'_>,
    rate: f32,
    current_ma: f32,
    threshold: u8,
    microsteps: u32,
) -> Result<(), Error<TmcError>> {
    // Hold current must equal run current for the whole pass. Changing current
    // mid-homing makes StallGuard erratic.
    driver.set_current(current_ma, current_ma).await?;
    // StallGuard4 only measures in StealthChop, so the pass forces it at every
    // velocity. `Driver::restore` reapplies the normal run configuration afterwards.
    driver.set_spreadcycle(false).await?;
    driver.set_stealthchop_threshold(0).await?;
    driver.set_stallguard_threshold(threshold).await?;
    driver.gate_stallguard(rate, microsteps).await
}

impl Board {
    /// Homes `axis`, with its driver configured as `enable` left it. An axis
    /// that starts on its reference first steps off it, against the travel
    /// (see [`HomingConfig::step_off`]). Unless it returns `Found`, the axis is
    /// left not homed, even if it was before.
    pub async fn home(&mut self, axis: usize, config: &HomingConfig) -> Result<Homed, HomingError> {
        let run_config = self
            .driver_config(axis)
            .ok_or(HomingError::InvalidConfiguration)?;
        let origin = self.motion.origin()[axis];
        supervisor::set_homed(axis, false);
        if let HomingSensor::Endstop { endstop } = config.sensor {
            step_off(&mut self.motion, &mut self.faults, axis, endstop, config).await?;
        }
        let Board {
            motion,
            tmc,
            faults,
            ..
        } = self;
        let mut driver = Driver::new(tmc, ADDRESSES[axis]);
        if !pass(motion, &mut driver, faults, axis, config, &run_config).await? {
            return Ok(Homed::NotFound);
        }
        if config.repeat_slowly {
            let slow = config.slow_pass();
            if !pass(motion, &mut driver, faults, axis, &slow, &run_config).await? {
                return Ok(Homed::NotFound);
            }
        }
        supervisor::set_homed(axis, true);
        Ok(Homed::Found {
            shift: motion.origin()[axis] - origin,
        })
    }
}

fn pass_steps(
    motion: &Motion,
    axis: usize,
    config: &HomingConfig,
) -> Result<PassSteps, HomingError> {
    config
        .steps(&motion.config(axis)?)
        .ok_or(HomingError::InvalidConfiguration)
}

/// Homing cannot start on its reference, so step off it first, at the axis's
/// own limits, twice the backoff at a time until it clears, within
/// `config.step_off`.
async fn step_off(
    motion: &mut Motion,
    faults: &mut FaultSupervisor,
    axis: usize,
    endstop: usize,
    config: &HomingConfig,
) -> Result<(), HomingError> {
    if !faults.endstop_asserted(endstop) {
        return Ok(());
    }
    let (step, increments) = pass_steps(motion, axis, config)?
        .step_off(&motion.config(axis)?, config.step_off)
        .ok_or(HomingError::InvalidConfiguration)?;
    let mut away = [0i64; AXES];
    away[axis] = step;
    for _ in 0..increments {
        match select(motion.move_by(away), faults.wait_for_fault()).await {
            Either::First(Ok(Outcome::Completed)) => {}
            Either::First(Ok(Outcome::Aborted)) | Either::Second(_) => {
                return Err(HomingError::Aborted)
            }
            Either::First(Err(error)) => return Err(HomingError::Motion(error)),
        }
        if !faults.endstop_asserted(endstop) {
            return Ok(());
        }
    }
    Err(HomingError::PreassertedEndstop)
}

/// One pass: true once the axis is zeroed off its stop, false when the travel
/// ran out first (and the outputs are off).
async fn pass(
    motion: &mut Motion,
    driver: &mut TmcDriver<'_>,
    faults: &mut FaultSupervisor,
    axis: usize,
    config: &HomingConfig,
    run_config: &DriverConfig,
) -> Result<bool, HomingError> {
    let PassSteps {
        travel: travel_steps,
        backoff: backoff_steps,
        limits,
    } = pass_steps(motion, axis, config)?;
    let trigger = match config.sensor {
        HomingSensor::StallGuard { .. } => HomingTrigger::Diag(axis),
        HomingSensor::Endstop { endstop } => {
            // A limit would latch Fault::Endstop the instant the pass worked.
            let Some(wiring) = faults.endstop_config(endstop) else {
                return Err(HomingError::InvalidConfiguration);
            };
            if wiring.kind == EndstopKind::Unused || wiring.role != EndstopRole::Reference {
                return Err(HomingError::InvalidConfiguration);
            }
            // Nothing has moved yet, so refuse without latching.
            if faults.endstop_asserted(endstop) {
                return Err(HomingError::PreassertedEndstop);
            }
            HomingTrigger::Endstop(endstop)
        }
    };
    if faults.diag_asserted(axis) {
        return fail_safe(faults, Fault::Diag, HomingError::PreassertedDiag).await;
    }

    let plan = Plan {
        axis,
        sensor: config.sensor,
        trigger,
        travel_steps,
        limits,
    };
    let approach = approach(motion, driver, faults, &plan, run_config).await;
    let restored = !plan.stallguard() || driver.restore(run_config).await.is_ok();
    let tripped_at = match approach {
        Ok(tripped_at) => tripped_at,
        Err(Interrupted::Fault(fault, error)) => return fail_safe(faults, fault, error).await,
        Err(Interrupted::Aborted) if restored => return Err(HomingError::Aborted),
        Err(Interrupted::Aborted) => return Err(HomingError::Cleanup),
    };
    if !restored {
        return fail_safe(faults, Fault::Driver, HomingError::Cleanup).await;
    }

    let Some(trip) = tripped_at else {
        faults.disable_drivers();
        return Ok(false);
    };

    // Come off the stop straight away, or the motor keeps pushing the frame.
    let mut backoff = [0i64; AXES];
    backoff[axis] = trip - backoff_steps * travel_steps.signum() - stepper::position()[axis];
    let backed_off = match select(
        motion.move_by_with(backoff, limits),
        faults.wait_for_backoff_fault(trigger),
    )
    .await
    {
        Either::First(result) => result,
        Either::Second(_) => return Err(HomingError::Aborted),
    };
    match backed_off {
        Ok(Outcome::Completed) => {}
        Ok(Outcome::Aborted) => return Err(HomingError::Aborted),
        Err(_) => return fail_safe(faults, Fault::MotionEngine, HomingError::Backoff).await,
    }
    if faults.diag_asserted(axis) {
        return fail_safe(faults, Fault::Diag, HomingError::Backoff).await;
    }
    if let HomingTrigger::Endstop(endstop) = trigger {
        if faults.endstop_asserted(endstop) {
            return Err(HomingError::BackoffTooShort);
        }
    }

    motion.zero(axis)?;
    Ok(true)
}

/// The approach of one pass, in steps.
struct Plan {
    axis: usize,
    sensor: HomingSensor,
    trigger: HomingTrigger,
    travel_steps: i64,
    limits: Limits,
}

impl Plan {
    fn stallguard(&self) -> bool {
        matches!(self.sensor, HomingSensor::StallGuard { .. })
    }
}

/// Why the approach ended early. Either way the driver is restored after it.
enum Interrupted {
    /// Latch this fault and fail with this error.
    Fault(Fault, HomingError),
    Aborted,
}

/// The approach to the stop, with StallGuard armed for a stall pass: where the
/// sensor tripped, or `None` when the travel ran out first.
async fn approach(
    motion: &mut Motion,
    driver: &mut TmcDriver<'_>,
    faults: &mut FaultSupervisor,
    plan: &Plan,
    run_config: &DriverConfig,
) -> Result<Option<i64>, Interrupted> {
    let (axis, trigger, stallguard) = (plan.axis, plan.trigger, plan.stallguard());
    if let HomingSensor::StallGuard {
        current_ma,
        threshold,
    } = plan.sensor
    {
        let microsteps = run_config.microsteps.number_of_microsteps();
        arm_stallguard(
            driver,
            plan.limits.max_rate,
            current_ma,
            threshold,
            microsteps,
        )
        .await
        .map_err(|error| Interrupted::Fault(Fault::Driver, HomingError::Driver(error)))?;
        match select(Timer::after(SETTLE), faults.wait_for_homing_event(trigger)).await {
            Either::First(()) => {}
            Either::Second(None) => {
                return Err(Interrupted::Fault(
                    Fault::Diag,
                    HomingError::PreassertedDiag,
                ))
            }
            Either::Second(Some(_)) => return Err(Interrupted::Aborted),
        }
    }

    let mut travel = [0i64; AXES];
    travel[axis] = plan.travel_steps;

    // A stall must stop at once, as the motor is pushing the frame. A sensor
    // trip ramps down instead, so a heavy axis keeps its steps, and the
    // backoff is measured from where the sensor tripped.
    let tripped_at = Cell::new(None);
    let aborts = stepper::abort_generation();
    let watch = async {
        let event = faults.wait_for_homing_event(trigger).await;
        if event.is_some() {
            return event;
        }
        // First: the move may end, and with it the pass, as soon as it is told to.
        tripped_at.set(Some(stepper::position()[axis]));
        if stallguard {
            let generation = stepper::abort();
            stepper::await_abort(generation).await;
            return None;
        }
        stepper::request_stop();
        Some(faults.wait_for_fault().await)
    };
    let ended = select(motion.move_by_with(travel, plan.limits), watch).await;
    let interrupted = stepper::abort_generation() != aborts && !stallguard;
    let triggered = match (ended, tripped_at.get()) {
        (Either::First(Err(error)), _) => {
            return Err(Interrupted::Fault(
                Fault::MotionEngine,
                HomingError::Motion(error),
            ))
        }
        (Either::First(Ok(_)), Some(_)) | (Either::Second(None), _) if !interrupted => true,
        (Either::First(Ok(Outcome::Completed)), None) => false,
        _ => return Err(Interrupted::Aborted),
    };
    if !triggered {
        return Ok(None);
    }

    // A stall only reports load, so ask the driver whether that load was the
    // frame or a real fault.
    if stallguard {
        match driver_is_faulted(driver).await {
            Ok(false) => {}
            Ok(true) => return Err(Interrupted::Fault(Fault::Driver, HomingError::DriverFault)),
            Err(error) => {
                return Err(Interrupted::Fault(
                    Fault::Driver,
                    HomingError::Driver(error),
                ))
            }
        }
    }
    Ok(Some(
        tripped_at.get().unwrap_or(stepper::position()[plan.axis]),
    ))
}

async fn driver_is_faulted(driver: &mut TmcDriver<'_>) -> Result<bool, Error<TmcError>> {
    let global = driver.global_status().await?;
    let status = DriverStatus::from_registers(0, driver.status().await?);
    Ok(global.drv_err() || global.uv_cp() || status.overtemperature || status.shorted())
}
