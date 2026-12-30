use core::task::Poll;

use embassy_time::{with_timeout, Timer};
use omnimotion::{whole_steps, PathPlanner, UnitError, AXES, TICK_HZ};

use super::stepper::{self, StopFlush};
use super::{
    aborted_since, check_faults, supervisor, AbortOnDrop, Motion, MotionError, Outcome,
    REFILL_BACKSTOP,
};
use crate::storage::flash;

/// A point of a path, in units from the zeros.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Waypoint {
    /// Not rounded to steps: the look-ahead would see turns in the rounding.
    pub position: [f64; AXES],
    /// The least time to take from the point before, for a speed the axes do not know, such as that of
    /// what they carry together. 0 for as fast as they go.
    pub seconds: f32,
}

/// How a path ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Followed {
    pub outcome: Outcome,
    /// The points passed. After a stop the axes rest on the way to the next one, so a path from there on
    /// carries on with the same line.
    pub points: u32,
}

impl Motion {
    /// Moves through the points `next` gives until it gives `None`, slowing down only where the path turns.
    /// `Poll::Pending` says the next point is not there yet: it is asked for again a few milliseconds
    /// later, and the axes slow down to rest if none comes in time. Points are taken well ahead of the axes.
    ///
    /// `AbortHandle::request_stop` stops along the path. A point that is refused ends the path at the one
    /// before it, then returns the error. As for a move, storage is closed until the path ends, and
    /// dropping the future aborts it.
    pub async fn follow(
        &mut self,
        next: impl FnMut() -> Poll<Option<Waypoint>>,
    ) -> Result<Followed, MotionError> {
        check_faults()?;
        let _moving = flash::Moving::begin().await.ok_or(MotionError::Busy)?;
        // Dropped before `_moving`, so flash stays closed until the abort lands.
        let cancelled = AbortOnDrop;
        let result = self.run_path(next).await;
        core::mem::forget(cancelled);
        result
    }

    async fn run_path(
        &mut self,
        mut next: impl FnMut() -> Poll<Option<Waypoint>>,
    ) -> Result<Followed, MotionError> {
        let ended = |outcome, planner: &PathPlanner| Followed {
            outcome,
            points: planner.points_reached(),
        };
        let mut limits = [self.axes[0].limits()?; AXES];
        for (limits, axis) in limits.iter_mut().zip(&self.axes) {
            *limits = axis.limits()?;
        }
        let mut planner = PathPlanner::new(self.position()?, limits, TICK_HZ)?;

        let abort_generation = stepper::abort_generation();
        if stepper::aborting() {
            stepper::await_abort(abort_generation).await;
            return Ok(ended(Outcome::Aborted, &planner));
        }
        let (stop_base, mut seg_gen) = stepper::begin_move();
        let first_leg = stepper::legs_started();
        if stepper::held() {
            return Ok(ended(Outcome::Aborted, &planner));
        }
        let started = || stepper::legs_started().wrapping_sub(first_leg);

        let mut pending = None;
        let mut resting = true;
        let mut finished = false;
        let mut stopping = false;
        let mut refused = None;
        loop {
            if aborted_since(abort_generation).await {
                planner.halt(started().saturating_sub(1));
                return Ok(ended(Outcome::Aborted, &planner));
            }
            if stepper::underrun() || stepper::engine_fault() {
                break;
            }
            if !stopping && stepper::stop_generation() != stop_base {
                stopping = true;
                pending = None;
                self.stepper.run();
                match self.stepper.wait_stop_flush(abort_generation).await {
                    None => continue,
                    Some(StopFlush::NotStarted) => {
                        planner.halt(started());
                        break;
                    }
                    Some(StopFlush::At {
                        move_steps_left,
                        rate,
                        seg_gen: flushed_gen,
                    }) => {
                        seg_gen = flushed_gen;
                        resting = false;
                        planner.stop(started(), move_steps_left, rate);
                    }
                }
            }

            planner.retire(started());
            while !finished && !stopping && !planner.is_full() {
                match next() {
                    Poll::Ready(Some(point)) => match self.check_point(&point, planner.target()) {
                        Ok(target) => planner.push(target, point.seconds),
                        Err(error) => {
                            refused = Some(error);
                            finished = true;
                        }
                    },
                    Poll::Ready(None) => finished = true,
                    Poll::Pending => break,
                }
                if finished {
                    planner.finish();
                }
            }

            // After a segment that comes to rest, the engine must finish it before the path starts anew.
            while !resting || self.stepper.drained() {
                if !stopping && stepper::stop_generation() != stop_base {
                    break;
                }
                let Some(segment) = pending.take().or_else(|| planner.next_segment()) else {
                    break;
                };
                // No await from here to `run`: the supervisor could switch the outputs off for idleness in
                // between.
                if resting && !supervisor::drivers_enabled() {
                    return Err(MotionError::DriversDisabled);
                }
                match self.stepper.enqueue(segment, abort_generation, seg_gen) {
                    Ok(()) => resting = segment.last,
                    Err(rejected) => {
                        pending = Some(rejected);
                        break;
                    }
                }
            }

            // Only now: the queue is full or holds all there is.
            self.stepper.run();
            if !stopping && stepper::stop_generation() != stop_base {
                continue;
            }

            if pending.is_some() {
                let _ = with_timeout(REFILL_BACKSTOP, self.stepper.room()).await;
            } else if !self.stepper.drained() {
                let _ = with_timeout(REFILL_BACKSTOP, self.stepper.finish()).await;
            } else if finished || stopping {
                break;
            } else {
                Timer::after(REFILL_BACKSTOP).await;
            }
        }

        if aborted_since(abort_generation).await {
            planner.halt(started().saturating_sub(1));
            return Ok(ended(Outcome::Aborted, &planner));
        }
        check_faults()?;
        if let Some(error) = refused.filter(|_| !stopping) {
            return Err(error);
        }
        let outcome = if stopping && !(finished && self.position()? == planner.target()) {
            Outcome::Aborted
        } else {
            Outcome::Completed
        };
        Ok(ended(outcome, &planner))
    }

    /// `point` in steps, if the axes may go there from `from`.
    fn check_point(&self, point: &Waypoint, from: [i64; AXES]) -> Result<[f64; AXES], MotionError> {
        /// Past this an `f64` no longer counts single steps.
        const FURTHEST: f64 = 9_007_199_254_740_992.0;

        let target: [f64; AXES] = core::array::from_fn(|axis| {
            point.position[axis] * f64::from(self.axes[axis].steps_per_unit)
        });
        // NaN is in no range.
        if !target
            .iter()
            .all(|steps| (-FURTHEST..FURTHEST).contains(steps))
            || !point.seconds.is_finite()
        {
            return Err(UnitError::CoordinateOverflow.into());
        }
        let whole = whole_steps(target);
        let mut delta = [0; AXES];
        for axis in 0..AXES {
            let config = &self.axes[axis];
            let steps = whole[axis];
            delta[axis] = steps - from[axis];
            if delta[axis] == 0 {
                continue;
            }
            self.check_axis(axis)?;
            if config.travel.is_some() {
                if !self.homed(axis) {
                    return Err(MotionError::NotHomed { axis });
                }
                if config.limit_target(from[axis], steps)? != steps {
                    return Err(MotionError::OutOfTravel { axis });
                }
            }
        }
        match supervisor::limit_against(&delta) {
            Some(endstop) => Err(MotionError::OnLimit { endstop }),
            None => Ok(target),
        }
    }
}
