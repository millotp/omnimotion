use serde::{Deserialize, Serialize};

pub mod abort;
pub mod engine;
pub mod planner;
pub mod profile;
pub mod rotary;
pub mod units;

/// Step-timer entry jitter measured at the start of the tick ISR.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepTiming {
    /// Worst delay from a timer alarm to the ISR entering, in microseconds.
    pub max_lateness_us: u32,
    /// Ticks where the ISR entered more than one tick period (`25 us`) late.
    pub late_ticks: u32,
}
