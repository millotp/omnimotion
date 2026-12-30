use serde::{Deserialize, Serialize};

pub mod abort;
pub mod engine;
pub mod homing;
pub mod path;
pub mod planner;
pub mod stall;
pub mod units;

/// How the tick ISR keeps time: how late it enters after its timer alarm, how
/// often it runs past the next alarm, and how many ticks it could not catch up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepTiming {
    /// Worst delay from a timer alarm to the ISR entering, in microseconds.
    pub max_lateness_us: u32,
    /// Ticks where the ISR entered more than one tick period (`25 us`) late.
    /// It runs the ticks it missed at once, a few at most, so the steps keep to
    /// real time.
    pub late_ticks: u32,
    /// Missed ticks beyond those a late entry catches up: each one shifted the
    /// rest of the move one tick period later.
    pub lost_ticks: u32,
    /// Ticks still running when the next alarm fired. The next tick then enters
    /// late by the rest of that run.
    pub overruns: u32,
    /// Of those, the ticks that also took an endstop sample.
    pub sampled_overruns: u32,
}
