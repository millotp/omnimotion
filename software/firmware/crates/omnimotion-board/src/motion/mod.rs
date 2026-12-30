pub mod homing;
mod path;
pub mod stall;
pub mod stepper;
pub mod supervisor;

use embassy_time::{with_timeout, Duration};
use omnimotion::{
    group_limits, AxisConfig, AxisMask, Lifecycle, Limits, PlanError, Planner, RotaryError,
    RotaryPeriod, StepTiming, UnitError, WriteGate, AXES, TICK_HZ,
};

use crate::storage::flash;
use stepper::{Stepper, StopFlush};
use supervisor::Fault;

pub use omnimotion::{AbortState, AbortTicket};
pub use path::{Followed, Waypoint};
pub use stepper::{sample_endstops, step_timing, EndstopSample, EndstopSamples};

/// Stays below the queue's roughly 15 ms motion reserve.
const REFILL_BACKSTOP: Duration = Duration::from_millis(5);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Completed,
    /// Stopped early by abort, endstop or stall; the position counters stay exact.
    Aborted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AbortAcknowledgement {
    pub ticket: AbortTicket,
    /// Raw physical counters, unaffected by `Motion::zero`.
    pub position: [i64; AXES],
}

/// The raw step counters, readable from any core while a move runs. They are
/// unaffected by `Motion::zero`; [`position_from`] gives positions.
pub fn raw_position() -> [i64; AXES] {
    stepper::position()
}

/// The positions from the zeros `origin` (`Motion::origin`, or a status
/// snapshot's), readable from any core while a move runs.
pub fn position_from(origin: [i64; AXES]) -> Result<[i64; AXES], MotionError> {
    let raw = stepper::position();
    let mut position = [0; AXES];
    for axis in 0..AXES {
        position[axis] = raw[axis]
            .checked_sub(origin[axis])
            .ok_or(MotionError::CoordinateOverflow)?;
    }
    Ok(position)
}

/// Cross-core request path into the step ISR. It does not borrow `Motion`.
#[derive(Clone, Copy, Debug)]
pub struct AbortHandle;

impl AbortHandle {
    pub fn request(&self) -> AbortTicket {
        stepper::abort()
    }

    /// Drops queued lookahead and ends the running move along its deceleration
    /// ramp from the rate and position actually reached, so a heavy load stops
    /// promptly without losing steps. Moves started afterwards are not affected.
    pub fn request_stop(&self) {
        stepper::request_stop()
    }

    /// `request_stop` for an operator's Stop: moves started afterwards end at once as `Outcome::Aborted` too, so
    /// it also ends a sequence of moves it lands between. Each hold lasts until its own [`Self::release`], which
    /// the machine calls as it takes the Stop command.
    pub fn hold(&self) {
        stepper::hold()
    }

    pub fn release(&self) {
        stepper::release()
    }

    /// Whether a [`Self::hold`] is waiting for its release.
    pub fn held(&self) -> bool {
        stepper::held()
    }

    pub fn state(&self) -> AbortState {
        stepper::abort_state()
    }

    pub async fn wait(&self, ticket: AbortTicket) -> AbortAcknowledgement {
        stepper::await_abort(ticket).await;
        AbortAcknowledgement {
            ticket,
            position: stepper::position(),
        }
    }

    /// Requests an abort and waits until the step ISR has acknowledged it.
    pub async fn abort(&self) -> AbortAcknowledgement {
        let ticket = self.request();
        self.wait(ticket).await
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MotionError {
    InvalidAxis,
    AxisUnavailable,
    Busy,
    FaultLatched,
    /// The outputs are off, so the motors would not follow.
    DriversDisabled,
    /// An axis with a `travel` takes absolute targets only once homed.
    NotHomed {
        axis: usize,
    },
    /// The move would leave the axis's `travel`.
    OutOfTravel {
        axis: usize,
    },
    /// The move would push further into a triggered limit.
    OnLimit {
        endstop: usize,
    },
    CoordinateOverflow,
    Units(UnitError),
    Planning(PlanError),
    Rotary(RotaryError),
}

impl From<UnitError> for MotionError {
    fn from(error: UnitError) -> Self {
        Self::Units(error)
    }
}

impl From<PlanError> for MotionError {
    fn from(error: PlanError) -> Self {
        Self::Planning(error)
    }
}

impl From<RotaryError> for MotionError {
    fn from(error: RotaryError) -> Self {
        Self::Rotary(error)
    }
}

pub struct Motion {
    stepper: Stepper,
    axes: [AxisConfig; AXES],
    available_axes: u8,
    origin: [i64; AXES],
}

impl Motion {
    pub(crate) fn new(stepper: Stepper, axes: [AxisConfig; AXES], available_axes: u8) -> Self {
        Self {
            stepper,
            axes,
            available_axes,
            origin: [0; AXES],
        }
    }

    pub fn axis_available(&self, axis: usize) -> bool {
        axis < AXES && self.available_axes & (1 << axis) != 0
    }

    fn check_axis(&self, axis: usize) -> Result<(), MotionError> {
        if axis >= AXES {
            Err(MotionError::InvalidAxis)
        } else if !self.axis_available(axis) {
            Err(MotionError::AxisUnavailable)
        } else {
            Ok(())
        }
    }

    pub fn available_axes(&self) -> u8 {
        self.available_axes
    }

    pub fn step_timing(&self) -> StepTiming {
        stepper::step_timing()
    }

    pub fn persistence_gate(&self, lifecycle: &Lifecycle) -> WriteGate {
        WriteGate {
            motion_drained: self.stepper.drained(),
            abort_pending: stepper::aborting(),
            lifecycle: lifecycle.state(),
            safe_boundary: lifecycle.at_safe_boundary(),
        }
    }

    pub fn abort_handle(&self) -> AbortHandle {
        AbortHandle
    }

    pub(crate) fn retain_available_axes(&mut self, axes: u8) {
        self.available_axes &= axes;
    }

    pub(crate) fn set_available_axes(&mut self, axes: u8) {
        self.available_axes = axes;
    }

    pub fn config(&self, axis: usize) -> Result<AxisConfig, MotionError> {
        self.axes.get(axis).copied().ok_or(MotionError::InvalidAxis)
    }

    pub fn position(&self) -> Result<[i64; AXES], MotionError> {
        position_from(self.origin)
    }

    /// The raw counters that read as zero: `position()` is [`raw_position`] minus this.
    pub fn origin(&self) -> [i64; AXES] {
        self.origin
    }

    /// Whether the zero of `axis` is where `Board::home` put it. Lost when the
    /// outputs go off, for whatever reason.
    pub fn homed(&self, axis: usize) -> bool {
        axis < AXES && self.homed_axes() & (1 << axis) != 0
    }

    pub fn homed_axes(&self) -> AxisMask {
        supervisor::homed()
    }

    /// Makes the current position of `axis` read as zero. The axis no longer
    /// counts as homed, as its `travel` is measured from the homed zero.
    pub fn zero(&mut self, axis: usize) -> Result<(), MotionError> {
        self.check_axis(axis)?;
        if !self.stepper.drained() || stepper::aborting() {
            return Err(MotionError::Busy);
        }
        check_faults()?;
        self.origin[axis] = stepper::position()[axis];
        supervisor::set_homed(axis, false);
        Ok(())
    }

    pub fn position_units(&self) -> Result<[f32; AXES], MotionError> {
        let steps = self.position()?;
        let mut units = [0.0; AXES];
        for axis in 0..AXES {
            units[axis] = self.axes[axis].units(steps[axis])?;
        }
        Ok(units)
    }

    /// `move_by` for a distance worked out from an absolute target, which means
    /// nothing on an axis with a travel until it is homed.
    async fn move_absolute(&mut self, delta: [i64; AXES]) -> Result<Outcome, MotionError> {
        for (axis, config) in self.axes.iter().enumerate() {
            if delta[axis] != 0 && config.travel.is_some() && !self.homed(axis) {
                return Err(MotionError::NotHomed { axis });
            }
        }
        self.move_by(delta).await
    }

    fn check_travel(&self, delta: &[i64; AXES]) -> Result<(), MotionError> {
        let here = self.position()?;
        for axis in 0..AXES {
            if delta[axis] == 0 || !self.homed(axis) {
                continue;
            }
            let target = here[axis]
                .checked_add(delta[axis])
                .ok_or(MotionError::CoordinateOverflow)?;
            if self.axes[axis].limit_target(here[axis], target)? != target {
                return Err(MotionError::OutOfTravel { axis });
            }
        }
        Ok(())
    }

    pub async fn move_to(&mut self, target: [i64; AXES]) -> Result<Outcome, MotionError> {
        let here = self.position()?;
        let mut delta = [0; AXES];
        for axis in 0..AXES {
            delta[axis] = target[axis]
                .checked_sub(here[axis])
                .ok_or(MotionError::CoordinateOverflow)?;
        }
        self.move_absolute(delta).await
    }

    pub async fn move_to_units(&mut self, target: [f32; AXES]) -> Result<Outcome, MotionError> {
        let mut steps = [0; AXES];
        for axis in 0..AXES {
            steps[axis] = self.axes[axis].steps(target[axis])?;
        }
        self.move_to(steps).await
    }

    /// Moves one axis to `target` steps from its zero; the others stay put.
    pub async fn move_axis_to(&mut self, axis: usize, target: i64) -> Result<Outcome, MotionError> {
        self.check_axis(axis)?;
        let mut delta = [0; AXES];
        delta[axis] = target
            .checked_sub(self.position()?[axis])
            .ok_or(MotionError::CoordinateOverflow)?;
        self.move_absolute(delta).await
    }

    /// Moves one rotary axis to an absolute modulo target by the shortest path.
    pub async fn move_to_modulo(
        &mut self,
        axis: usize,
        target: i64,
        period_steps: u64,
    ) -> Result<Outcome, MotionError> {
        self.check_axis(axis)?;
        let period = RotaryPeriod::new(period_steps)?;
        let mut delta = [0; AXES];
        delta[axis] = period.shortest_delta(self.position()?[axis], target);
        self.move_absolute(delta).await
    }

    /// A move of no steps completes at once, unless a fault is latched.
    pub async fn move_by(&mut self, delta: [i64; AXES]) -> Result<Outcome, MotionError> {
        if delta == [0; AXES] {
            check_faults()?;
            return Ok(Outcome::Completed);
        }
        let limits = group_limits(&self.axes, &delta)?;
        self.move_by_with(delta, limits).await
    }

    /// Where `jog` would end, in steps from the axis's zero: on a homed axis,
    /// no further than its `travel`.
    pub fn jog_target(&self, axis: usize, units: f32) -> Result<i64, MotionError> {
        self.check_axis(axis)?;
        let here = self.position()?[axis];
        let target = here
            .checked_add(self.axes[axis].steps(units)?)
            .ok_or(MotionError::CoordinateOverflow)?;
        if !self.homed(axis) {
            return Ok(target);
        }
        Ok(self.axes[axis].limit_target(here, target)?)
    }

    /// Moves one axis by `units`, stopping at the end of its `travel` once
    /// homed. At that end already, it completes without moving.
    pub async fn jog(&mut self, axis: usize, units: f32) -> Result<Outcome, MotionError> {
        let mut delta = [0; AXES];
        delta[axis] = self.jog_target(axis, units)? - self.position()?[axis];
        self.move_by(delta).await
    }

    /// Runs a move under explicit master-rate limits instead of the axis defaults.
    /// Dropping the future, as a timeout does, aborts the move where it stands.
    pub async fn move_by_with(
        &mut self,
        delta: [i64; AXES],
        limits: Limits,
    ) -> Result<Outcome, MotionError> {
        if delta
            .iter()
            .enumerate()
            .any(|(axis, steps)| *steps != 0 && !self.axis_available(axis))
        {
            return Err(MotionError::AxisUnavailable);
        }
        check_faults()?;
        self.check_travel(&delta)?;
        if let Some(endstop) = supervisor::limit_against(&delta) {
            return Err(MotionError::OnLimit { endstop });
        }
        let _moving = flash::Moving::begin().await.ok_or(MotionError::Busy)?;
        // Dropped before `_moving`, so flash stays closed until the abort lands.
        let cancelled = AbortOnDrop;
        let result = self.run_move(delta, limits).await;
        core::mem::forget(cancelled);
        result
    }

    async fn run_move(
        &mut self,
        delta: [i64; AXES],
        limits: Limits,
    ) -> Result<Outcome, MotionError> {
        let abort_generation = stepper::abort_generation();
        if stepper::aborting() {
            stepper::await_abort(abort_generation).await;
            return Ok(Outcome::Aborted);
        }

        let start = self.position()?;
        let raw = stepper::position();
        let mut target = [0; AXES];
        for axis in 0..AXES {
            target[axis] = start[axis]
                .checked_add(delta[axis])
                .ok_or(MotionError::CoordinateOverflow)?;
            raw[axis]
                .checked_add(delta[axis])
                .ok_or(MotionError::CoordinateOverflow)?;
        }

        // No await up to `begin_move`: the supervisor could switch the outputs
        // off for idleness in between.
        if !supervisor::drivers_enabled() {
            return Err(MotionError::DriversDisabled);
        }
        let (stop_base, mut seg_gen) = stepper::begin_move();
        if stepper::held() {
            return Ok(Outcome::Aborted);
        }
        let mut stopping = false;
        let mut planner = Planner::new(delta, limits, TICK_HZ)?;
        let mut pending = planner.next();

        loop {
            if aborted_since(abort_generation).await {
                return Ok(Outcome::Aborted);
            }
            if stepper::underrun() || stepper::engine_fault() {
                break;
            }
            if !stopping && stepper::stop_generation() != stop_base {
                if self.stepper.drained() && pending.is_none() {
                    break;
                }
                stopping = true;
                self.stepper.run();
                match self.stepper.wait_stop_flush(abort_generation).await {
                    None => {
                        let _ = aborted_since(abort_generation).await;
                        return Ok(Outcome::Aborted);
                    }
                    Some(StopFlush::NotStarted) => {
                        return Ok(Outcome::Aborted);
                    }
                    Some(StopFlush::At {
                        move_steps_left: 0, ..
                    }) => {
                        pending = None;
                        if self.stepper.drained() {
                            break;
                        }
                    }
                    Some(StopFlush::At {
                        move_steps_left,
                        rate,
                        seg_gen: flushed_gen,
                    }) => {
                        seg_gen = flushed_gen;
                        planner.stop_from_remaining(move_steps_left, rate);
                        pending = planner.next();
                    }
                }
            }

            while let Some(segment) = pending {
                if !stopping && stepper::stop_generation() != stop_base {
                    break;
                }
                match self.stepper.enqueue(segment, abort_generation, seg_gen) {
                    Ok(()) => {
                        if aborted_since(abort_generation).await {
                            return Ok(Outcome::Aborted);
                        }
                        pending = planner.next();
                    }
                    Err(rejected) => {
                        pending = Some(rejected);
                        break;
                    }
                }
            }

            // Only now: the queue is full or holds the whole move.
            self.stepper.run();
            if !stopping && stepper::stop_generation() != stop_base {
                continue;
            }

            if pending.is_some() {
                let _ = with_timeout(REFILL_BACKSTOP, self.stepper.room()).await;
            } else if self.stepper.drained() {
                break;
            } else {
                let _ = with_timeout(REFILL_BACKSTOP, self.stepper.finish()).await;
            }
        }

        if aborted_since(abort_generation).await {
            return Ok(Outcome::Aborted);
        }
        check_faults()?;
        if self.position()? == target {
            Ok(Outcome::Completed)
        } else {
            Ok(Outcome::Aborted)
        }
    }

    pub(crate) fn hold_lines(&mut self, axis: usize) -> Option<stepper::HeldLines<'_>> {
        self.stepper.hold_lines(axis)
    }

    pub(crate) fn clear_fault(&mut self) -> bool {
        self.stepper.clear_fault()
    }
}

/// Aborts the move whose future is dropped before it ends: nothing would feed
/// the step queue any more, and the ISR would run it dry into an underrun.
struct AbortOnDrop;

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        stepper::abort();
    }
}

/// Latches what the step ISR reported, and refuses while any fault is latched.
fn check_faults() -> Result<(), MotionError> {
    if stepper::underrun() {
        supervisor::latch(Fault::Underrun);
    }
    if stepper::engine_fault() {
        supervisor::latch(Fault::MotionEngine);
    }
    if supervisor::latched() != 0 {
        return Err(MotionError::FaultLatched);
    }
    Ok(())
}

/// Waits out an abort requested since `generation`, if there was one.
async fn aborted_since(generation: AbortTicket) -> bool {
    let requested = stepper::abort_generation();
    if requested == generation {
        return false;
    }
    stepper::await_abort(requested).await;
    true
}
