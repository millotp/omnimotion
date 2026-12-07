//! Asking the drivers how they are while the machine runs.

use omnimotion::devices::tmc2209::{DriverProblem, DriverStatus};
use omnimotion::AXES;

use crate::diag::log;
use crate::motion::supervisor::Fault;
use crate::Board;

/// What a poll of the drivers found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DriverHealth {
    /// `DriverStatus::UNKNOWN` for an axis that is not available or did not
    /// answer.
    pub status: [DriverStatus; AXES],
    /// The first axis with a problem, and the problem, `Reset` before any
    /// other. The poll has already tripped `Fault::Driver` for it.
    pub problem: Option<(usize, DriverProblem)>,
}

impl Board {
    /// Reads every available axis's driver status, asking twice before
    /// calling a driver silent. Overheating (warning included) and shorts trip
    /// `Fault::Driver`;
    /// so does silence with `require_response`, as while a job runs, since at
    /// idle a driver may only lack motor power. With the outputs on, a driver
    /// that reset since `enable` configured it trips it too: it runs on its
    /// power-on defaults. With them off the reset is left for `enable` to
    /// report.
    pub async fn poll_drivers(&mut self, require_response: bool) -> DriverHealth {
        let outputs_on = self.faults.drivers_enabled();
        let mut status = [DriverStatus::UNKNOWN; AXES];
        let mut reset = [false; AXES];
        for axis in 0..AXES {
            if !self.motion.axis_available(axis) {
                continue;
            }
            for _attempt in 0..2 {
                if let Some(read) = self.read_driver(axis).await {
                    status[axis] = read;
                    break;
                }
            }
            if outputs_on && status[axis].connected {
                reset[axis] = self.take_reset(axis).await;
            }
        }
        let problem = (0..AXES)
            .filter(|&axis| self.motion.axis_available(axis))
            .find_map(|axis| {
                // A reset says the motor may have jumped, which matters more
                // than whatever else the driver reports.
                reset[axis]
                    .then_some(DriverProblem::Reset)
                    .or(status[axis]
                        .problem()
                        .filter(|problem| require_response || *problem != DriverProblem::Silent))
                    .map(|problem| (axis, problem))
            });
        if let Some((axis, problem)) = problem {
            log::push_fmt(format_args!("M{axis} driver: {problem:?}"));
            self.faults.trip(Fault::Driver).await;
        }
        DriverHealth { status, problem }
    }

    async fn read_driver(&mut self, axis: usize) -> Option<DriverStatus> {
        let mut driver = self.driver(axis)?;
        let version = driver.version().await.ok()?;
        let status = driver.status().await.ok()?;
        Some(DriverStatus::from_registers(version, status))
    }

    /// A driver that does not answer this has already been reported silent.
    async fn take_reset(&mut self, axis: usize) -> bool {
        match self.driver(axis) {
            Some(mut driver) => driver.take_reset().await.unwrap_or(false),
            None => false,
        }
    }
}
