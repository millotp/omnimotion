use crate::motion::profile::{Limits, LimitsError, Profile};
use crate::{AxisMask, AXES};

/// Short enough that the rate tracks the ramp, long enough that a 16-deep queue
/// covers plenty of lookahead.
const SLICE_SECONDS: f32 = 0.001;

/// The Bresenham parameters of a move, carried by its first segment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MoveStart {
    pub delta: [u64; AXES],
    pub dir: AxisMask,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Segment {
    /// NCO increment per engine tick.
    pub rate: u32,
    /// Master steps this segment emits.
    pub steps: u32,
    pub start: Option<MoveStart>,
    pub last: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlanError {
    EmptyMove,
    InvalidLimits(LimitsError),
    UnsupportedTickRate,
    RateExceedsTickRate,
}

/// Slices a move into segments of constant rate. The step counts always sum to
/// the master step total, so position is exact however the rates round.
pub struct Planner<P> {
    profile: P,
    limits: Limits,
    tick_hz: u32,
    original_total: u64,
    total: u64,
    travelled: u64,
    start: Option<MoveStart>,
}

impl<P: Profile> Planner<P> {
    pub fn new(
        delta: [i64; AXES],
        limits: Limits,
        tick_hz: u32,
        profile: P,
    ) -> Result<Self, PlanError> {
        limits.validate().map_err(PlanError::InvalidLimits)?;
        if tick_hz == 0 {
            return Err(PlanError::UnsupportedTickRate);
        }
        if limits.max_rate > tick_hz as f32 {
            return Err(PlanError::RateExceedsTickRate);
        }

        let mut steps = [0u64; AXES];
        let mut dir = 0;
        for axis in 0..AXES {
            steps[axis] = delta[axis].unsigned_abs();
            if delta[axis] >= 0 {
                dir |= 1 << axis;
            }
        }

        let total = steps.iter().copied().max().unwrap_or(0);
        if total == 0 {
            return Err(PlanError::EmptyMove);
        }

        Ok(Self {
            profile,
            limits,
            tick_hz,
            original_total: total,
            total,
            travelled: 0,
            start: Some(MoveStart { delta: steps, dir }),
        })
    }

    pub fn total_steps(&self) -> u64 {
        self.total
    }

    /// Ends the move as soon as the ramp allows from the planner's current
    /// cursor.
    pub fn stop(&mut self) {
        let rate = self.profile.rate(self.travelled, self.total, &self.limits);
        self.plan_deceleration(self.travelled, rate);
    }

    /// Discards lookahead beyond the master steps the engine has actually
    /// completed (`original_total - move_steps_left`) and plans the shortest
    /// deceleration ramp from the engine's `nco_rate` down to `min_rate`.
    pub fn stop_from_remaining(&mut self, move_steps_left: u64, nco_rate: u32) {
        let remaining = move_steps_left.min(self.original_total);
        let travelled = self.original_total - remaining;
        self.start = None;
        if remaining == 0 {
            self.travelled = self.original_total;
            self.total = self.original_total;
            return;
        }
        let rate = nco_rate_hz(nco_rate, self.tick_hz);
        self.plan_deceleration(travelled, rate);
    }

    fn plan_deceleration(&mut self, travelled: u64, rate_hz: f32) {
        let floor = self.limits.min_rate;
        let current = rate_hz.clamp(floor, self.limits.max_rate);
        // Cap the ceiling at the rate actually reached so ceiling rounding of
        // `stopping` never steps faster than the interrupted slice.
        self.limits.max_rate = current;
        let stopping = (current * current - floor * floor).max(0.0) / (2.0 * self.limits.accel);
        let stopping = (libm::ceilf(stopping) as u64).max(1);
        self.travelled = travelled;
        self.total = self.original_total.min(travelled.saturating_add(stopping));
    }
}

impl<P: Profile> Iterator for Planner<P> {
    type Item = Result<Segment, PlanError>;

    fn next(&mut self) -> Option<Self::Item> {
        let remaining = self.total - self.travelled;
        if remaining == 0 {
            return None;
        }

        // A move's first step goes out at once (see `StepEngine::load`), and each
        // later step waits one interval at the rate where the step before it
        // landed: this slice's steps wait at `travelled` to
        // `travelled + steps - 1`. Sampling `travelled + steps`, the stopping
        // point of a final slice, would hold the move's last step for a whole
        // interval at `min_rate`.
        let start_rate = self.profile.rate(self.travelled, self.total, &self.limits);
        let steps = ((start_rate * SLICE_SECONDS) as u64)
            .clamp(1, remaining)
            .min(u32::MAX as u64);
        let end_rate = self
            .profile
            .rate(self.travelled + steps - 1, self.total, &self.limits);
        // The lower endpoint prevents a constant-rate slice overshooting the ramp.
        let rate = match (
            nco_increment(start_rate, self.tick_hz),
            nco_increment(end_rate, self.tick_hz),
        ) {
            (Ok(start), Ok(end)) => start.min(end),
            (Err(error), _) | (_, Err(error)) => {
                self.travelled = self.total;
                return Some(Err(error));
            }
        };
        self.travelled += steps;

        Some(Ok(Segment {
            rate,
            steps: steps as u32,
            start: self.start.take(),
            last: self.travelled == self.total,
        }))
    }
}

pub fn nco_increment(rate_hz: f32, tick_hz: u32) -> Result<u32, PlanError> {
    if tick_hz == 0 {
        return Err(PlanError::UnsupportedTickRate);
    }
    if !rate_hz.is_finite() || rate_hz <= 0.0 {
        return Err(PlanError::InvalidLimits(if rate_hz.is_finite() {
            LimitsError::NonPositive
        } else {
            LimitsError::NonFinite
        }));
    }
    if rate_hz > tick_hz as f32 {
        return Err(PlanError::RateExceedsTickRate);
    }

    let increment = rate_hz as f64 / tick_hz as f64 * 4_294_967_296.0;
    Ok(increment.clamp(1.0, u32::MAX as f64) as u32)
}

pub fn nco_rate_hz(increment: u32, tick_hz: u32) -> f32 {
    (increment as f64 / 4_294_967_296.0 * tick_hz as f64) as f32
}
