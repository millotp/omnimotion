use libm::sqrtf;

use crate::{AxisMask, AXES};

/// Short enough that the rate tracks the ramp, long enough that a 16-deep queue
/// covers plenty of lookahead.
pub(crate) const SLICE_SECONDS: f32 = 0.001;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LimitsError {
    NonFinite,
    NonPositive,
    MinimumExceedsMaximum,
}

/// Master step rate limits, in steps per second and steps per second squared.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limits {
    pub max_rate: f32,
    /// The rate a move starts and stops at; a stepper can jump to this unramped.
    pub min_rate: f32,
    pub accel: f32,
}

impl Limits {
    pub fn validate(&self) -> Result<(), LimitsError> {
        check_rates(&[self.max_rate, self.accel], self.min_rate, self.max_rate)
    }

    /// The trapezoid's rate `travelled` steps into a move of `total`.
    pub fn rate_at(&self, travelled: u64, total: u64) -> f32 {
        let remaining = total.saturating_sub(travelled);
        let start = self.min_rate * self.min_rate;

        // v² = v0² + 2as, forwards from the start and backwards from the end. The
        // lower of the two is the cruise plateau, or a triangle if they cross
        // below max_rate.
        let accelerating = sqrtf(start + 2.0 * self.accel * travelled as f32);
        let decelerating = sqrtf(start + 2.0 * self.accel * remaining as f32);

        accelerating
            .min(decelerating)
            .min(self.max_rate)
            .max(self.min_rate)
    }
}

/// `values`, `min` and `max` all finite and positive, and `min` at most `max`.
pub(crate) fn check_rates(values: &[f32], min: f32, max: f32) -> Result<(), LimitsError> {
    let all = || values.iter().chain([&min, &max]);
    if !all().all(|value| value.is_finite()) {
        return Err(LimitsError::NonFinite);
    }
    if !all().all(|&value| value > 0.0) {
        return Err(LimitsError::NonPositive);
    }
    if min > max {
        return Err(LimitsError::MinimumExceedsMaximum);
    }
    Ok(())
}

/// The Bresenham parameters of a move, or of one leg of a path, carried by its first segment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MoveStart {
    pub delta: [u64; AXES],
    pub dir: AxisMask,
    /// A leg that carries on at speed from the one before, keeping the time of its first step.
    pub joined: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Segment {
    /// NCO increment per engine tick.
    pub rate: u32,
    /// Master steps this segment emits.
    pub steps: u32,
    pub start: Option<MoveStart>,
    /// The axes come to rest at its end.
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
pub struct Planner {
    limits: Limits,
    tick_hz: u32,
    original_total: u64,
    total: u64,
    travelled: u64,
    start: Option<MoveStart>,
}

impl Planner {
    pub fn new(delta: [i64; AXES], limits: Limits, tick_hz: u32) -> Result<Self, PlanError> {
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
            limits,
            tick_hz,
            original_total: total,
            total,
            travelled: 0,
            start: Some(MoveStart {
                delta: steps,
                dir,
                joined: false,
            }),
        })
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
        let floor = self.limits.min_rate;
        let current = nco_rate_hz(nco_rate, self.tick_hz).clamp(floor, self.limits.max_rate);
        // Cap the ceiling at the rate actually reached so ceiling rounding of
        // `stopping` never steps faster than the interrupted slice.
        self.limits.max_rate = current;
        let stopping = (current * current - floor * floor).max(0.0) / (2.0 * self.limits.accel);
        let stopping = (libm::ceilf(stopping) as u64).max(1);
        self.travelled = travelled;
        self.total = self.original_total.min(travelled.saturating_add(stopping));
    }
}

impl Iterator for Planner {
    type Item = Segment;

    fn next(&mut self) -> Option<Segment> {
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
        let start_rate = self.limits.rate_at(self.travelled, self.total);
        let steps = ((start_rate * SLICE_SECONDS) as u64)
            .clamp(1, remaining)
            .min(u32::MAX as u64);
        let end_rate = self.limits.rate_at(self.travelled + steps - 1, self.total);
        // The lower endpoint prevents a constant-rate slice overshooting the ramp.
        let rate = nco_increment(start_rate.min(end_rate), self.tick_hz);
        self.travelled += steps;

        Some(Segment {
            rate,
            steps: steps as u32,
            start: self.start.take(),
            last: self.travelled == self.total,
        })
    }
}

pub(crate) fn nco_increment(rate_hz: f32, tick_hz: u32) -> u32 {
    let increment = rate_hz as f64 / tick_hz as f64 * 4_294_967_296.0;
    increment.clamp(1.0, u32::MAX as f64) as u32
}

pub(crate) fn nco_rate_hz(increment: u32, tick_hz: u32) -> f32 {
    (increment as f64 / 4_294_967_296.0 * tick_hz as f64) as f32
}
