//! Paths of many legs, run through the step engine tick by tick.

use omnimotion::{Limits, PathPlanner, StepEngine, AXES, TICK_HZ};

const AXIS: Limits = Limits {
    max_rate: 8_000.0,
    min_rate: 200.0,
    accel: 20_000.0,
};

fn at(x: f64, y: f64) -> [f64; AXES] {
    let mut point = [0.0; AXES];
    (point[0], point[1]) = (x, y);
    point
}

/// Many turns of a circle that starts at the zero.
fn circle(radius: f64, points: usize, turns: f64) -> Vec<[f64; AXES]> {
    (1..=points)
        .map(|i| {
            let angle = i as f64 / points as f64 * turns * std::f64::consts::TAU;
            at(radius * (1.0 - angle.cos()), radius * angle.sin())
        })
        .collect()
}

struct Run {
    /// The position after every tick.
    trace: Vec<[i64; AXES]>,
    planner: PathPlanner,
}

impl Run {
    fn seconds(&self) -> f64 {
        self.trace.len() as f64 / f64::from(TICK_HZ)
    }

    fn end(&self) -> [i64; AXES] {
        *self.trace.last().unwrap()
    }

    /// Each axis's fastest speed and fastest change of speed, over windows long enough to see through the
    /// steps.
    fn peaks(&self, axis: usize) -> (f64, f64) {
        const WINDOW: usize = 2_400;
        let window = WINDOW as f64 / f64::from(TICK_HZ);
        let speeds: Vec<f64> = self
            .trace
            .windows(WINDOW + 1)
            .map(|w| (w[WINDOW][axis] - w[0][axis]) as f64 / window)
            .collect();
        let peak = |values: &mut dyn Iterator<Item = f64>| values.fold(0.0, |a, b| b.abs().max(a));
        (
            peak(&mut speeds.iter().copied()),
            peak(
                &mut speeds
                    .windows(WINDOW + 1)
                    .map(|w| (w[WINDOW] - w[0]) / window),
            ),
        )
    }
}

/// Runs the points, asking for a stop after `stop_at` ticks. The engine flushes nothing by itself here, as it
/// takes each segment when it needs it.
fn run(points: &[[f64; AXES]], seconds: f32, stop_at: Option<usize>) -> Run {
    let mut planner = PathPlanner::new([0; AXES], [AXIS; AXES], TICK_HZ).unwrap();
    let mut engine = StepEngine::new();
    let mut points = points.iter();
    let mut finished = false;
    let (mut started, mut rate) = (0, 0);
    let mut trace = Vec::new();
    let mut stopped = false;
    loop {
        if !stopped && stop_at.is_some_and(|tick| trace.len() >= tick) {
            stopped = true;
            let (left, _) = engine.flush_for_stop();
            planner.stop(started, left, rate);
        }
        if engine.idle() {
            planner.retire(started);
            while !stopped && !finished && !planner.is_full() {
                match points.next() {
                    Some(point) => planner.push(*point, seconds),
                    None => {
                        planner.finish();
                        finished = true;
                    }
                }
            }
            let Some(segment) = planner.next_segment() else {
                break;
            };
            started += u32::from(segment.start.is_some());
            rate = segment.rate;
            engine.load(segment).unwrap();
        }
        engine.tick().unwrap();
        trace.push(engine.position());
        assert!(trace.len() < 40_000_000, "the path never ends");
    }
    Run { trace, planner }
}

#[test]
fn a_straight_line_in_pieces_is_as_fast_as_in_one() {
    let whole = run(&[at(20_000.0, 10_000.0)], 0.0, None);
    let pieces: Vec<_> = (1..=500)
        .map(|i| at(f64::from(i) * 40.0, f64::from(i) * 20.0))
        .collect();
    let pieces = run(&pieces, 0.0, None);
    assert_eq!(pieces.end()[..2], [20_000, 10_000]);
    assert_eq!(pieces.planner.points_reached(), 500);
    assert!(
        (pieces.seconds() / whole.seconds() - 1.0).abs() < 0.01,
        "{} s against {} s",
        pieces.seconds(),
        whole.seconds()
    );
}

#[test]
fn a_curve_keeps_its_speed_within_every_axis_limit() {
    let radius = 4_000.0;
    let points = circle(radius, 3_000, 5.0);
    let run = run(&points, 0.0, None);
    assert_eq!(run.end()[..2], [0, 0]);
    for axis in 0..2 {
        let (speed, accel) = run.peaks(axis);
        assert!(speed <= 8_000.0 * 1.02, "axis {axis}: {speed} steps/s");
        assert!(accel <= 20_000.0 * 1.1, "axis {axis}: {accel} steps/s2");
    }
    // sqrt(accel * radius) is the fastest this circle can be taken: 2.8 s a turn.
    let best = 5.0 * std::f64::consts::TAU * radius / (20_000.0f64 * radius).sqrt();
    assert!(
        run.seconds() < best * 1.5,
        "{} s, {best} s at best",
        run.seconds()
    );
}

#[test]
fn sharp_turns_slow_down_and_every_corner_is_reached() {
    let corners = [
        at(5_000.0, 0.0),
        at(5_000.0, 5_000.0),
        at(0.0, 0.0),
        at(3_000.0, 0.0),
        at(0.0, 0.0),
    ];
    let run = run(&corners, 0.0, None);
    for corner in corners {
        let corner = corner.map(|steps| steps as i64);
        assert!(run.trace.contains(&corner), "missed {corner:?}");
    }
    for axis in 0..2 {
        let (_, accel) = run.peaks(axis);
        // The window spreads the jump of `min_rate` too.
        assert!(accel <= 20_000.0 * 1.1 + 200.0 / 0.06, "{accel} steps/s2");
    }
}

#[test]
fn legs_take_the_time_asked_for() {
    let run = run(&circle(2_000.0, 1_000, 1.0), 0.01, None);
    assert!((run.seconds() - 10.0).abs() < 0.3, "{} s", run.seconds());
}

#[test]
fn points_too_close_are_merged_and_the_end_is_exact() {
    let mut points: Vec<_> = (1..=9_999).map(|i| at(f64::from(i) * 0.3, 0.0)).collect();
    points.push(at(3_000.4, 1.0));
    let run = run(&points, 0.0, None);
    assert_eq!(run.end()[..2], [3_000, 1]);
    assert_eq!(run.planner.points_reached(), 10_000);
    assert!(run.seconds() < 1.0, "{} s", run.seconds());
}

#[test]
fn a_stop_slows_down_along_the_path_and_the_rest_can_follow() {
    let points = circle(4_000.0, 3_000, 5.0);
    let mut longest = 0;
    for stop_at in (1..80_000).step_by(1_777) {
        let run = run(&points, 0.0, Some(stop_at));
        longest = longest.max(run.trace.len() - stop_at);
        let end = run.end();
        let off = (end[0] as f64 - 4_000.0).hypot(end[1] as f64) - 4_000.0;
        assert!(off.abs() < 2.5, "stopped {off} steps off the circle");
        for axis in 0..2 {
            let (_, accel) = run.peaks(axis);
            assert!(accel <= 20_000.0 * 1.1 + 200.0 / 0.06, "{accel} steps/s2");
        }
        // The point it was going to is the next one along.
        let next = points[run.planner.points_reached() as usize];
        let gap = (next[0] - end[0] as f64).hypot(next[1] - end[1] as f64);
        assert!(gap < 60.0, "the next point is {gap} steps away");
    }
    // 8000 steps/s at 0.7 of 20000 steps/s2 is 0.57 s.
    assert!(longest < 25_000, "took {longest} ticks to stop");
}

#[test]
fn a_path_that_runs_out_of_points_rests_and_carries_on() {
    let mut planner = PathPlanner::new([0; AXES], [AXIS; AXES], TICK_HZ).unwrap();
    let mut engine = StepEngine::new();
    for target in [1_000.0, 2_000.0] {
        planner.push(at(target, 0.0), 0.0);
        let mut last = false;
        while let Some(segment) = planner.next_segment() {
            assert!(!last, "nothing follows the segment that comes to rest");
            last = segment.last;
            engine.load(segment).unwrap();
            while !engine.idle() {
                engine.tick().unwrap();
            }
        }
        assert!(last);
        assert_eq!(engine.position()[0], target as i64);
    }
}
