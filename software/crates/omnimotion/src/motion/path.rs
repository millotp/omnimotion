//! Look-ahead over a path of many short legs, so the axes only slow down where the path turns.

use heapless::Deque;
use libm::sqrtf;

use crate::motion::planner::{nco_increment, nco_rate_hz, SLICE_SECONDS};
use crate::{AxisMask, Limits, MoveStart, PlanError, Segment, AXES};

/// Legs held at once: those the step queue still has, and the look-ahead. The speed is always one the axes
/// can stop from within the legs known, so a path of very short legs runs slower.
const LEGS: usize = 64;

/// Points closer in time than this are merged into the next one. The step queue counts segments, and each
/// leg is at least one, so shorter legs would run it dry.
const MIN_LEG_SECONDS: f32 = 2.0 * SLICE_SECONDS;

/// The part of an axis's acceleration that turning and changing speed may each use. On a curve one axis does
/// both at once, which adds up to at most its limit where the two are at a right angle.
const ACCEL_EACH: f32 = 0.7;

/// A straight leg. Its speeds are along the leg, in steps per second of the vector of all axes.
#[derive(Clone, Copy, Debug)]
struct Leg {
    start: MoveStart,
    total: u64,
    /// Each axis's share of the speed, signed.
    share: [f32; AXES],
    length: f32,
    cruise: f32,
    accel: f32,
    /// What the leg may start from and stop at without a ramp.
    rest: f32,
    /// The most the turn into this leg allows, whatever follows.
    corner: f32,
    /// The most this leg may be entered at to still make every turn after it.
    entry: f32,
    /// Points of the path reached at its end.
    points: u32,
}

impl Leg {
    fn step_length(&self) -> f32 {
        self.length / self.total as f32
    }
}

/// Turns points into segments for the step engine. The caller pushes points while there is room, takes
/// segments, and says with `retire` how far the engine is.
pub struct PathPlanner {
    axes: [Limits; AXES],
    tick_hz: u32,
    legs: Deque<Leg, LEGS>,
    /// Legs dropped from the front of `legs`, and the points they reached.
    retired: u32,
    retired_points: u32,
    /// The leg being sliced, as an index in `legs`, and how far.
    current: usize,
    travelled: u64,
    speed: f32,
    /// Where the last leg ends: exactly, and in whole steps.
    end: [f64; AXES],
    end_steps: [i64; AXES],
    /// A point merged into the next one, and the seconds asked for up to it.
    merged: Option<[f64; AXES]>,
    merged_seconds: f32,
    points: u32,
    /// The segments so far end at rest.
    at_rest: bool,
    stopping: bool,
}

impl PathPlanner {
    /// `axes` are each axis's own limits in its steps: `min_rate` is the change of speed it takes without a
    /// ramp, at rest or in a turn.
    pub fn new(from: [i64; AXES], axes: [Limits; AXES], tick_hz: u32) -> Result<Self, PlanError> {
        if tick_hz == 0 {
            return Err(PlanError::UnsupportedTickRate);
        }
        for limits in &axes {
            limits.validate().map_err(PlanError::InvalidLimits)?;
            if limits.max_rate > tick_hz as f32 {
                return Err(PlanError::RateExceedsTickRate);
            }
        }
        Ok(Self {
            axes,
            tick_hz,
            legs: Deque::new(),
            retired: 0,
            retired_points: 0,
            current: 0,
            travelled: 0,
            speed: 0.0,
            end: from.map(|steps| steps as f64),
            end_steps: from,
            merged: None,
            merged_seconds: 0.0,
            points: 0,
            at_rest: true,
            stopping: false,
        })
    }

    /// Whether `push` must wait for `retire`. One place is kept for `finish`.
    pub fn is_full(&self) -> bool {
        self.legs.len() + 1 >= LEGS
    }

    /// Adds a point, in steps from the zero but not rounded: the rounding would read as turns. `seconds` is
    /// the least time to take to it from the point before, 0 for as fast as the axes go. Only while not
    /// `is_full`.
    pub fn push(&mut self, target: [f64; AXES], seconds: f32) {
        self.points += 1;
        self.merged_seconds += seconds.max(0.0);
        self.merged = Some(target);
        self.join(MIN_LEG_SECONDS);
    }

    /// The path ends at the last point pushed.
    pub fn finish(&mut self) {
        self.join(0.0);
    }

    /// Makes the leg to the merged point, if it lasts at least `min_seconds`.
    fn join(&mut self, min_seconds: f32) {
        let Some(target) = self.merged else {
            return;
        };
        let rounded = whole_steps(target);
        let mut start = MoveStart {
            delta: [0; AXES],
            dir: 0,
            joined: false,
        };
        let mut exact = [0.0f32; AXES];
        for axis in 0..AXES {
            let delta = rounded[axis] - self.end_steps[axis];
            start.delta[axis] = delta.unsigned_abs();
            start.dir |= AxisMask::from(delta >= 0) << axis;
            exact[axis] = (target[axis] - self.end[axis]) as f32;
        }
        let total = start.delta.iter().copied().max().unwrap_or(0);
        let length = sqrtf(exact.iter().map(|delta| delta * delta).sum());
        if total == 0 || length == 0.0 {
            return;
        }

        let share = exact.map(|delta| delta / length);
        let along = |limit: fn(&Limits) -> f32| {
            self.axes
                .iter()
                .zip(share)
                .filter(|(_, share)| *share != 0.0)
                .map(|(axis, share)| limit(axis) / share.abs())
                .fold(f32::INFINITY, f32::min)
        };
        let mut cruise = along(|axis| axis.max_rate);
        if self.merged_seconds > 0.0 {
            cruise = cruise.min(length / self.merged_seconds);
        }
        if length < cruise * min_seconds {
            return;
        }
        let rest = along(|axis| axis.min_rate).min(cruise);
        let mut leg = Leg {
            start,
            total,
            share,
            length,
            cruise,
            accel: along(|axis| axis.accel) * ACCEL_EACH,
            rest,
            corner: rest,
            entry: 0.0,
            points: self.points,
        };
        if let (false, Some(before)) = (self.at_rest, self.legs.back()) {
            leg.start.joined = true;
            leg.corner = self.corner(before, &leg);
        }
        leg.entry = leg.corner.min(reach(rest, leg.accel, length));

        self.merged = None;
        self.merged_seconds = 0.0;
        self.end = target;
        self.end_steps = rounded;
        self.at_rest = false;
        // `is_full` keeps the room.
        let _ = self.legs.push_back(leg);
        self.look_back();
    }

    /// The speed at which no axis changes speed by more than its `min_rate` at once, nor faster than its
    /// acceleration over the legs either side: a curve is many small turns, which together must be one
    /// the axis can follow.
    fn corner(&self, before: &Leg, after: &Leg) -> f32 {
        let run = before.length.min(after.length);
        let mut speed = before.cruise.min(after.cruise);
        for axis in 0..AXES {
            let turn = (after.share[axis] - before.share[axis]).abs();
            if turn > 1e-6 {
                let limits = &self.axes[axis];
                speed = speed
                    .min(limits.min_rate / turn)
                    .min(sqrtf(limits.accel * ACCEL_EACH * run / turn));
            }
        }
        speed
    }

    /// Raises the entry speeds the new last leg allows, back to the leg being sliced.
    fn look_back(&mut self) {
        let Some(mut next) = self.legs.back().map(|leg| leg.entry) else {
            return;
        };
        let last = self.legs.len() - 1;
        for index in (self.current + 1..last).rev() {
            let Some(leg) = self.legs.get_mut(index) else {
                return;
            };
            let entry = leg.corner.min(reach(next, leg.accel, leg.length));
            if entry == leg.entry {
                break;
            }
            leg.entry = entry;
            next = entry;
        }
    }

    /// The next segment, or `None` until more points come. The segment is `last` when the axes come to rest
    /// at its end: a path that continues after one starts anew, so let the engine finish first.
    pub fn next_segment(&mut self) -> Option<Segment> {
        if self.stopping && self.at_rest {
            return None;
        }
        let leg = *self.legs.get(self.current)?;
        let start = (self.travelled == 0).then_some(leg.start);
        if start.is_some() && !leg.start.joined {
            self.speed = leg.entry;
        }
        let exit = self
            .legs
            .get(self.current + 1)
            .map(|next| next.entry)
            .filter(|_| !self.stopping);

        let step = leg.step_length();
        let remaining = leg.total - self.travelled;
        let mut steps = ((self.speed / step * SLICE_SECONDS) as u64).clamp(1, remaining);
        // No sliver at the end of the leg: it would take a place in the queue for no time.
        if remaining - steps < steps / 2 {
            steps = remaining;
        }
        let run = steps as f32 * step;
        let after = (remaining - steps) as f32 * step;

        let (end, last) = if self.stopping {
            let slowed = self.speed * self.speed - 2.0 * leg.accel * run;
            let end = sqrtf(slowed.max(0.0)).max(leg.rest);
            let path_ends = steps == remaining && self.current + 1 == self.legs.len();
            (end, end <= leg.rest || path_ends)
        } else {
            let end = reach(self.speed, leg.accel, run)
                .min(reach(exit.unwrap_or(leg.rest), leg.accel, after))
                .min(leg.cruise);
            (end, steps == remaining && exit.is_none())
        };
        // The lower end, as in `Planner`: a slice at one rate must not overshoot the ramp.
        let rate = nco_increment(self.speed.min(end) / step, self.tick_hz);

        self.speed = end;
        self.at_rest = last;
        self.travelled += steps;
        if self.travelled == leg.total {
            self.current += 1;
            self.travelled = 0;
        }
        Some(Segment {
            rate,
            steps: steps as u32,
            start,
            last,
        })
    }

    /// Forgets the legs before the one the engine is on, `started` being how many it has started.
    pub fn retire(&mut self, started: u32) {
        while self.current > 0 && self.retired + 1 < started {
            if let Some(leg) = self.legs.pop_front() {
                self.retired_points = leg.points;
            }
            self.retired += 1;
            self.current -= 1;
        }
    }

    /// Slows down to rest along the path from where the engine is: on the last leg it started, `steps_left`
    /// from its end, at `nco_rate`. The segments it has not run must be gone.
    pub fn stop(&mut self, started: u32, steps_left: u64, nco_rate: u32) {
        self.stopping = true;
        self.at_rest = false;
        self.current = started.saturating_sub(self.retired + 1) as usize;
        let Some(leg) = self.legs.get(self.current) else {
            self.at_rest = true;
            return;
        };
        self.speed = nco_rate_hz(nco_rate, self.tick_hz) * leg.step_length();
        self.travelled = leg.total - steps_left.min(leg.total);
        if steps_left == 0 {
            self.current += 1;
            self.travelled = 0;
            self.at_rest = !self
                .legs
                .get(self.current)
                .is_some_and(|next| next.start.joined);
        }
    }

    /// The engine was stopped after `completed` legs, and nothing more will run.
    pub fn halt(&mut self, completed: u32) {
        self.stopping = true;
        self.at_rest = true;
        self.current = completed.saturating_sub(self.retired) as usize;
        self.travelled = 0;
    }

    /// Where the last leg ends, in steps.
    pub fn target(&self) -> [i64; AXES] {
        self.end_steps
    }

    /// How many of the points pushed the segments so far have passed.
    pub fn points_reached(&self) -> u32 {
        let done = self.current.min(self.legs.len());
        if done == self.legs.len() && !self.stopping {
            return self.points;
        }
        match done.checked_sub(1).and_then(|last| self.legs.get(last)) {
            Some(leg) => leg.points,
            None => self.retired_points,
        }
    }
}

/// The steps the axes stand on for a point of a path.
pub fn whole_steps(target: [f64; AXES]) -> [i64; AXES] {
    target.map(|steps| libm::round(steps) as i64)
}

/// The speed after `length` at `accel` from `speed`, or the one to slow down to `speed` from.
fn reach(speed: f32, accel: f32, length: f32) -> f32 {
    sqrtf(speed * speed + 2.0 * accel * length)
}
