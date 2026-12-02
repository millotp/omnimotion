use serde::{Deserialize, Serialize};

pub mod abort;
pub mod engine;
pub mod planner;
pub mod profile;
pub mod rotary;
pub mod units;

/// How the tick ISR keeps time: how late it enters after its timer alarm, and
/// how often it runs past the next alarm.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepTiming {
    /// Worst delay from a timer alarm to the ISR entering, in microseconds.
    pub max_lateness_us: u32,
    /// Ticks where the ISR entered more than one tick period (`25 us`) late.
    pub late_ticks: u32,
    /// Ticks still running when the next alarm fired. The next tick then enters
    /// late by the rest of that run.
    pub overruns: u32,
    /// Of those, the ticks that also took an endstop sample.
    pub sampled_overruns: u32,
}
