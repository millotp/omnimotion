use core::cell::Cell;

use embassy_futures::join::join;
use embassy_futures::select::{select, Either};
use embassy_time::{Duration, Instant, Ticker};
use omnimotion::devices::tmc2209::{Driver, DriverProblem, DriverStatus, Error, ADDRESSES};
use omnimotion::motion::stall::{off_curve, StallStats, LET_GO_READINGS};
use omnimotion::{Limits, AXES};

use crate::motion::{stepper, MotionError, Outcome};
use crate::{Board, TmcError};

/// How often a stall move reads the driver: its status and StallGuard take about 1 ms of UART each, so the two fit.
const SAMPLE_PERIOD: Duration = Duration::from_millis(4);

/// What a stall move samples: StallGuard over `window_ms` (milliseconds from its start, the steady part of its
/// cruise) into `stats`, judged against `let_go_above` (`StallJudge::let_go_above`).
pub struct StallWatch<'a> {
    pub window_ms: (u64, u64),
    pub stats: &'a mut StallStats,
    pub let_go_above: Option<u16>,
}

/// How a stall move ended. All but `Completed` and `Aborted` stopped it along its ramp.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StallMove {
    Completed,
    /// The reading went off the motor's curve for `LET_GO_READINGS` samples in a row: the rotor let go.
    Stalled,
    Driver(DriverProblem),
    /// The caller's `stop_if` asked for it.
    Stopped,
    /// Someone else's abort or stop request ended it.
    Aborted,
}

fn no_driver(axis: usize) -> Error<TmcError> {
    Error::InvalidAddress(axis as u8)
}

impl Board {
    /// Makes the driver of `axis` report StallGuard while it runs from half `slowest_rate` (microsteps/s) up, in
    /// StealthChop whatever its configuration says: StallGuard4 measures in no other mode. SGTHRS is left at 0, so
    /// DIAG never asserts: only the reading counts. Call it at standstill; `disarm_stall_reading` puts the driver
    /// back.
    pub async fn arm_stall_reading(
        &mut self,
        axis: usize,
        slowest_rate: f32,
    ) -> Result<(), Error<TmcError>> {
        let microsteps = self.driver_config(axis).ok_or(no_driver(axis))?.microsteps;
        let mut driver = self.driver(axis).ok_or(no_driver(axis))?;
        driver.set_spreadcycle(false).await?;
        driver.set_stealthchop_threshold(0).await?;
        driver
            .gate_stallguard(slowest_rate, microsteps.number_of_microsteps())
            .await
    }

    /// The driver of `axis` as `enable` configured it, StallGuard's velocity gate cleared.
    pub async fn disarm_stall_reading(&mut self, axis: usize) -> Result<(), Error<TmcError>> {
        let run = self.driver_config(axis).ok_or(no_driver(axis))?;
        let mut driver = self.driver(axis).ok_or(no_driver(axis))?;
        driver.restore(&run).await
    }

    /// Moves `axis` by `delta` steps under `limits`, reading its driver every `SAMPLE_PERIOD`: a driver fault or
    /// a rotor that lets go (see [`StallWatch`]) stops the move along its ramp, and so does `stop_if` returning
    /// true. Every StallGuard reading of the move, ramps included, goes to `on_reading` with the milliseconds
    /// since the move started; only those inside the watch's window are judged. A fault the supervisor latches
    /// ends it with `MotionError::FaultLatched`.
    pub async fn stall_move(
        &mut self,
        axis: usize,
        delta: i64,
        limits: Limits,
        watch: StallWatch<'_>,
        mut stop_if: impl FnMut() -> bool,
        mut on_reading: impl FnMut(u32, u16),
    ) -> Result<StallMove, MotionError> {
        let Board {
            motion,
            tmc,
            faults,
            ..
        } = self;
        let address = *ADDRESSES.get(axis).ok_or(MotionError::InvalidAxis)?;
        let mut driver = Driver::new(tmc, address);
        let mut vector = [0; AXES];
        vector[axis] = delta;
        let done = Cell::new(false);
        let cut = Cell::new(None);
        let stats = Cell::new(*watch.stats);
        let window = watch.window_ms.0..=watch.window_ms.1;
        let started = Instant::now();
        let moving = async {
            let result = motion.move_by_with(vector, limits).await;
            done.set(true);
            result
        };
        let watching = async {
            let mut off = 0u8;
            let mut ticker = Ticker::every(SAMPLE_PERIOD);
            loop {
                ticker.next().await;
                if done.get() {
                    return;
                }
                let mut end = stop_if().then_some(StallMove::Stopped);
                if end.is_none() {
                    if let Ok(status) = driver.status().await {
                        end = DriverStatus::from_registers(0, status)
                            .problem()
                            .map(StallMove::Driver);
                    }
                }
                if end.is_none() {
                    if let Ok(reading) = driver.stallguard_result().await {
                        let elapsed = Instant::now().duration_since(started).as_millis();
                        on_reading(elapsed as u32, reading);
                        if window.contains(&elapsed) {
                            let mut all = stats.get();
                            all.record(reading);
                            stats.set(all);
                            off = if off_curve(reading, watch.let_go_above) {
                                off + 1
                            } else {
                                0
                            };
                            end = (off >= LET_GO_READINGS).then_some(StallMove::Stalled);
                        }
                    }
                }
                if end.is_some() {
                    cut.set(end);
                    stepper::request_stop();
                    return;
                }
            }
        };
        let ended = select(join(moving, watching), faults.wait_for_fault()).await;
        *watch.stats = stats.get();
        match ended {
            Either::First((Ok(Outcome::Completed), ())) => {
                Ok(cut.get().unwrap_or(StallMove::Completed))
            }
            Either::First((Ok(Outcome::Aborted), ())) => {
                Ok(cut.get().unwrap_or(StallMove::Aborted))
            }
            Either::First((Err(error), ())) => Err(error),
            Either::Second(_) => Err(MotionError::FaultLatched),
        }
    }
}
