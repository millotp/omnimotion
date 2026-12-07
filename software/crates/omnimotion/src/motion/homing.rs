//! What a homing pass is asked to do, in steps. The board runs the pass.

use crate::motion::planner::Limits;
use crate::motion::units::AxisConfig;

/// What ends a homing pass.
#[derive(Clone, Copy, Debug)]
pub enum HomingSensor {
    /// Driver load measurement on DIAG. Needs a hard end of travel to push
    /// against, so it cannot home an axis that turns without limit.
    StallGuard {
        /// Reduced current improves StallGuard sensitivity.
        current_ma: f32,
        /// 255 is most sensitive, 0 least.
        threshold: u8,
    },
    /// A switch or hall sensor on one of J11-J16, wired as
    /// `EndstopRole::Reference`.
    Endstop { endstop: usize },
}

/// Distances and rates are in the axis's own units, as for every other move.
#[derive(Clone, Copy, Debug)]
pub struct HomingConfig {
    pub sensor: HomingSensor,
    /// Signed travel budget; its sign is the direction of the pass.
    pub travel: f32,
    /// Units per second.
    pub rate: f32,
    /// Units per second squared.
    pub accel: f32,
    /// Distance to back off the stop, opposite the travel direction. The axis
    /// zeroes here, not on the stop.
    pub backoff: f32,
    /// The furthest an axis that starts on its endstop datum may step off it,
    /// against the travel, twice the backoff at a time until it clears. Twice
    /// the backoff or less is a single step. A rotary axis whose sensor reads
    /// a wide stretch needs more; a linear axis should not step far toward
    /// whatever lies the other way.
    pub step_off: f32,
    /// Once found, run `slow_pass` too, for an edge that repeats better than a
    /// fast approach gives.
    pub repeat_slowly: bool,
}

/// A pass's travel and backoff in steps, and its rate limits, which ramp from
/// a quarter of the homing rate.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PassSteps {
    pub travel: i64,
    /// Always positive: the distance, not the direction.
    pub backoff: i64,
    pub limits: Limits,
}

impl PassSteps {
    /// The move that steps an axis off its datum, against the travel, and how
    /// many of them `step_off` allows (at least one).
    pub fn step_off(&self, axis: &AxisConfig, step_off: f32) -> Option<(i64, u64)> {
        let budget = axis.steps(step_off).ok()?.unsigned_abs();
        let increment = 2 * self.backoff;
        let count = budget.div_ceil(increment.unsigned_abs()).max(1);
        Some((-increment * self.travel.signum(), count))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Homed {
    /// Reached the stop and the axis is now zeroed.
    Found {
        /// How far the zero moved, in steps: the new origin minus the old.
        /// Meaningless for an axis not homed since boot.
        shift: i64,
    },
    /// Ran the whole travel budget without the sensor triggering. The outputs
    /// are left disabled; `Board::enable` turns them back on.
    NotFound,
}

impl HomingConfig {
    /// From the zero this pass leaves, back to the stop at a quarter of the
    /// rate over twice the backoff, zeroing again.
    pub fn slow_pass(&self) -> Self {
        Self {
            travel: 2.0 * self.backoff * self.travel.signum(),
            rate: self.rate / 4.0,
            repeat_slowly: false,
            ..*self
        }
    }

    /// `None` for a pass that cannot run: no travel, no backoff, or rates the
    /// planner refuses.
    pub fn steps(&self, axis: &AxisConfig) -> Option<PassSteps> {
        let travel = axis.steps(self.travel).ok()?;
        let backoff = axis.steps(self.backoff).ok()?;
        let limits = Limits {
            max_rate: self.rate * axis.steps_per_unit,
            min_rate: self.rate * axis.steps_per_unit / 4.0,
            accel: self.accel * axis.steps_per_unit,
        };
        (travel != 0 && backoff > 0 && limits.validate().is_ok()).then_some(PassSteps {
            travel,
            backoff,
            limits,
        })
    }
}
