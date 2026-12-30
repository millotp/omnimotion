use omnimotion::{
    group_limits, steps_per_mm, AbortGenerations, AbortTicket, AxisConfig, EngineError, Limits,
    LimitsError, MoveStart, PlanError, Planner, RotaryError, RotaryPeriod, Segment, StepEngine,
    Travel, UnitError, AXES, TICK_HZ,
};
use std::collections::VecDeque;
use std::sync::{Arc, Barrier};
use std::thread;

fn limits() -> Limits {
    Limits {
        max_rate: 8_000.0,
        min_rate: 200.0,
        accel: 20_000.0,
    }
}

fn rate_hz(increment: u32) -> f32 {
    increment as f32 / 4_294_967_296.0 * TICK_HZ as f32
}

fn master_steps(delta: [i64; AXES]) -> u64 {
    delta.iter().map(|axis| axis.unsigned_abs()).max().unwrap()
}

/// Asserts every axis is within one step of its exact share of the distance
/// covered so far. This is what "the axes cannot drift" means.
fn assert_no_drift(engine: &StepEngine, delta: [i64; AXES]) {
    let total = master_steps(delta) as i64;
    let dominant = delta
        .iter()
        .position(|axis| axis.unsigned_abs() as i64 == total)
        .unwrap();
    let position = engine.position();
    let master = position[dominant].abs();
    for axis in 0..AXES {
        let expected = master * delta[axis];
        let actual = position[axis] * total;
        assert!(
            (expected - actual).abs() <= total,
            "axis {axis} drifted: {position:?} at master {master}"
        );
    }
}

/// Runs a move to completion, asserting no axis drifts on any tick, and
/// returns the engine plus the rate of each segment in Hz.
fn run(delta: [i64; AXES], limits: Limits) -> (StepEngine, Vec<f32>) {
    let mut engine = StepEngine::new();
    let mut rates = Vec::new();
    let mut ticks = 0u64;

    for segment in Planner::new(delta, limits, TICK_HZ).unwrap() {
        rates.push(rate_hz(segment.rate));
        engine.load(segment).unwrap();
        while !engine.idle() {
            engine.tick().unwrap();
            ticks += 1;
            assert!(ticks < 10_000_000, "engine never finished");
            assert_no_drift(&engine, delta);
        }
    }

    (engine, rates)
}

#[test]
fn arrives_exactly() {
    for delta in [
        [1, 0, 0],
        [1000, 0, 0],
        [1000, 400, 250],
        [-500, 0, 0],
        [-320, 640, -160],
        [7, 7, 7],
        [10_000, 1, 0],
        [0, 0, 900],
    ] {
        let (engine, _) = run(delta, limits());
        assert_eq!(engine.position(), delta, "move {delta:?} missed its target");
    }
}

#[test]
fn segment_steps_sum_to_the_master_total() {
    let planner = Planner::new([1000, 400, 250], limits(), TICK_HZ).unwrap();
    let summed: u64 = planner.map(|s| s.steps as u64).sum();
    assert_eq!(summed, 1000);
}

#[test]
fn only_the_first_segment_carries_the_bresenham_setup() {
    let mut planner = Planner::new([-5000, 100, -20], limits(), TICK_HZ).unwrap();

    let first = planner
        .next()
        .unwrap()
        .start
        .expect("first segment sets up");
    assert_eq!(first.delta, [5000, 100, 20]);
    assert_eq!(first.dir, 0b010, "direction follows the sign of each axis");
    assert!(planner.all(|segment| segment.start.is_none()));
}

#[test]
fn the_ramp_is_symmetric() {
    let (total, limits) = (4_000u64, limits());

    for travelled in (0..=total).step_by(97) {
        let forward = limits.rate_at(travelled, total);
        let mirrored = limits.rate_at(total - travelled, total);
        assert!(
            (forward - mirrored).abs() < 0.01,
            "asymmetric at {travelled}: {forward} vs {mirrored}"
        );
    }
}

#[test]
fn a_long_move_reaches_the_rate_ceiling() {
    let limits = limits();
    let (_, rates) = run([8_000, 0, 0], limits);
    let peak = rates.iter().cloned().fold(0.0f32, f32::max);

    assert!(
        (peak - limits.max_rate).abs() / limits.max_rate < 0.01,
        "expected to cruise at {}, peaked at {peak}",
        limits.max_rate
    );
}

#[test]
fn a_short_move_never_reaches_the_rate_ceiling() {
    let limits = limits();
    let (_, rates) = run([600, 0, 0], limits);
    let peak = rates.iter().cloned().fold(0.0f32, f32::max);

    // 600 steps at 20 000 steps/s² tops out well under 8 000 steps/s.
    assert!(peak < limits.max_rate * 0.8, "peaked at {peak}");
    assert!(
        peak > limits.min_rate,
        "never accelerated, peaked at {peak}"
    );
}

#[test]
fn the_ramp_rises_from_the_minimum_once_and_falls_back_to_it() {
    let limits = limits();
    let (_, rates) = run([4_000, 0, 0], limits);
    let last = *rates.last().unwrap();

    assert!(
        (rates[0] - limits.min_rate).abs() < 0.5,
        "starts at {}",
        rates[0]
    );

    // The tail cannot land exactly on min_rate: a segment's rate is sampled at
    // its start, and the final segment still has one step left to decelerate over.
    let one_step_out = (limits.min_rate.powi(2) + 2.0 * limits.accel).sqrt();
    assert!(
        last <= one_step_out + 0.5,
        "ended at {last}, expected <= {one_step_out}"
    );

    let falling = rates.windows(2).position(|w| w[1] < w[0]).unwrap();
    assert!(
        rates[..falling].windows(2).all(|w| w[1] >= w[0]),
        "accel not monotonic"
    );
    assert!(
        rates[falling..].windows(2).all(|w| w[1] <= w[0]),
        "decel not monotonic"
    );
}

#[test]
fn a_move_neither_waits_to_start_nor_lingers_at_its_end() {
    // A slow floor and a fast ramp, as a microstepped leadscrew axis has.
    let limits = Limits {
        max_rate: 28_000.0,
        min_rate: 16.0,
        accel: 160_000.0,
    };
    let mut engine = StepEngine::new();
    let (mut tick, mut steps) = (0u64, Vec::new());
    for segment in Planner::new([400, 0, 0], limits, TICK_HZ).unwrap() {
        engine.load(segment).unwrap();
        while !engine.idle() {
            tick += 1;
            if engine.tick().unwrap().step != 0 {
                steps.push(tick);
            }
        }
    }

    assert_eq!(steps[0], 1, "the first step waited");
    let one_step_out = (limits.min_rate.powi(2) + 2.0 * limits.accel).sqrt();
    let last_gap = (steps[steps.len() - 1] - steps[steps.len() - 2]) as f32 / TICK_HZ as f32;
    assert!(
        last_gap <= 1.0 / one_step_out + 1.0 / TICK_HZ as f32,
        "the last step waited {last_gap} s"
    );
}

#[test]
fn abort_tickets_coalesce_and_stale_ones_stay_acknowledged() {
    let aborts = AbortGenerations::new();
    let stale = aborts.request();
    let repeated = aborts.request();
    assert!(aborts.pending());
    assert!(!aborts.is_acknowledged(stale));

    aborts.acknowledge(repeated);
    assert!(!aborts.pending());
    assert!(aborts.is_acknowledged(stale));
    assert!(aborts.is_acknowledged(repeated));

    let current = aborts.request();
    assert!(aborts.is_acknowledged(stale));
    assert!(!aborts.is_acknowledged(current));
    aborts.acknowledge(current);
    assert!(aborts.is_acknowledged(current));
}

#[test]
fn concurrent_abort_requests_are_unique_and_coalesce() {
    const REQUESTERS: usize = 8;
    let aborts = Arc::new(AbortGenerations::new());
    let barrier = Arc::new(Barrier::new(REQUESTERS));
    let mut threads = Vec::new();

    for _ in 0..REQUESTERS {
        let aborts = Arc::clone(&aborts);
        let barrier = Arc::clone(&barrier);
        threads.push(thread::spawn(move || {
            barrier.wait();
            aborts.request()
        }));
    }

    let mut tickets: Vec<_> = threads
        .into_iter()
        .map(|thread| thread.join().unwrap())
        .collect();
    tickets.sort_by_key(|ticket| ticket.generation());
    assert_eq!(
        tickets
            .iter()
            .map(|ticket| ticket.generation())
            .collect::<Vec<_>>(),
        (1..=REQUESTERS as u32).collect::<Vec<_>>()
    );

    aborts.acknowledge(*tickets.last().unwrap());
    assert!(!aborts.state().pending());
    assert!(tickets
        .into_iter()
        .all(|ticket| aborts.state().is_acknowledged(ticket)));
}

#[test]
fn acknowledgement_stops_a_generation_and_preserves_exact_counters() {
    let aborts = AbortGenerations::new();
    let move_generation = aborts.request();
    aborts.acknowledge(move_generation);
    let mut queue: VecDeque<(AbortTicket, Segment)> =
        Planner::new([20_000, -10_000, 5_000], limits(), TICK_HZ)
            .unwrap()
            .map(|segment| (move_generation, segment))
            .collect();
    let mut engine = StepEngine::new();
    let mut emitted = [0i64; AXES];

    while emitted[0] < 1_000 {
        if engine.idle() {
            let (generation, segment) = queue.pop_front().unwrap();
            assert_eq!(generation, aborts.requested());
            engine.load(segment).unwrap();
        }
        let tick = engine.tick().unwrap();
        for (axis, count) in emitted.iter_mut().enumerate() {
            if tick.step & (1 << axis) != 0 {
                *count += if tick.dir & (1 << axis) != 0 { 1 } else { -1 };
            }
        }
    }

    let ticket = aborts.request();
    engine.abort();
    queue.clear();
    aborts.acknowledge(ticket);
    let acknowledged_position = engine.position();

    // Model the producer/ISR race: a segment from the stopped move arrives
    // after acknowledgement. The ISR rejects its stale generation.
    let stale_segment = Planner::new([100, 0, 0], limits(), TICK_HZ)
        .unwrap()
        .next()
        .unwrap();
    queue.push_back((move_generation, stale_segment));
    if let Some((generation, segment)) = queue.pop_front() {
        if generation == aborts.requested() {
            engine.load(segment).unwrap();
        }
    }

    for _ in 0..10_000 {
        assert_eq!(engine.tick().unwrap().step, 0);
    }
    assert!(aborts.is_acknowledged(ticket));
    assert_eq!(engine.position(), acknowledged_position);
    assert_eq!(engine.position(), emitted);
    assert_eq!(emitted, [1_000, -500, 250]);
}

#[test]
fn a_loaded_engine_resumes_from_its_current_position() {
    let mut engine = StepEngine::new();
    engine.set_position([100, -50, 25]);

    for segment in Planner::new([10, 0, 0], limits(), TICK_HZ).unwrap() {
        engine.load(segment).unwrap();
        while !engine.idle() {
            engine.tick().unwrap();
        }
    }

    assert_eq!(engine.position(), [110, -50, 25]);
}

#[test]
fn axis_config_converts_between_units_and_steps() {
    let axis = AxisConfig {
        steps_per_unit: steps_per_mm(200, 16, 40.0).unwrap(),
        max_velocity: 100.0,
        max_acceleration: 1_000.0,
        min_velocity: 2.5,
        travel: None,
    };

    assert_eq!(axis.steps_per_unit, 80.0);
    assert_eq!(axis.steps(10.0), Ok(800));
    assert_eq!(axis.units(800), Ok(10.0));

    let limits = axis.limits().unwrap();
    assert_eq!(limits.max_rate, 8_000.0);
    assert_eq!(limits.accel, 80_000.0);
    assert_eq!(limits.min_rate, 200.0);
}

#[test]
fn group_limits_are_set_by_the_most_constrained_axis() {
    let fast = AxisConfig {
        steps_per_unit: 80.0,
        max_velocity: 100.0,
        max_acceleration: 1_000.0,
        min_velocity: 2.5,
        travel: None,
    };
    let slow = AxisConfig {
        max_velocity: 25.0,
        ..fast
    };

    // Both axes travel the same distance, so the slow one caps the master rate.
    let limits = group_limits(&[fast, slow, fast], &[1_000, 1_000, 0]).unwrap();
    assert_eq!(limits.max_rate, 2_000.0);

    // The slow axis now covers a quarter of the distance, so it constrains the
    // master four times less and the two axes come out even.
    let limits = group_limits(&[fast, slow, fast], &[1_000, 250, 0]).unwrap();
    assert_eq!(limits.max_rate, 8_000.0);
    // min_rate is the rate every axis may jump to without a ramp, so the
    // lowest transformed allowance is the safe group start rate.
    assert_eq!(limits.min_rate, 200.0);

    // An axis that is not moving never constrains the group.
    let limits = group_limits(&[fast, fast, slow], &[1_000, 0, 0]).unwrap();
    assert_eq!(limits.max_rate, 8_000.0);
}

#[test]
fn invalid_planning_inputs_are_rejected() {
    for bad in [
        Limits {
            max_rate: 0.0,
            ..limits()
        },
        Limits {
            min_rate: -1.0,
            ..limits()
        },
        Limits {
            accel: f32::NAN,
            ..limits()
        },
    ] {
        assert!(Planner::new([1, 0, 0], bad, TICK_HZ).is_err());
    }

    let inverted = Limits {
        min_rate: 9_000.0,
        ..limits()
    };
    assert_eq!(
        Planner::new([1, 0, 0], inverted, TICK_HZ).err(),
        Some(PlanError::InvalidLimits(LimitsError::MinimumExceedsMaximum))
    );
    let too_fast = Limits {
        max_rate: TICK_HZ as f32 + 1.0,
        ..limits()
    };
    assert_eq!(
        Planner::new([1, 0, 0], too_fast, TICK_HZ).err(),
        Some(PlanError::RateExceedsTickRate)
    );
    assert_eq!(
        Planner::new([1, 0, 0], limits(), 0).err(),
        Some(PlanError::UnsupportedTickRate)
    );
    assert_eq!(
        Planner::new([0, 0, 0], limits(), TICK_HZ).err(),
        Some(PlanError::EmptyMove)
    );
}

#[test]
fn invalid_unit_conversions_are_rejected() {
    assert_eq!(
        steps_per_mm(200, 0, 40.0),
        Err(UnitError::InvalidLimits(LimitsError::NonPositive))
    );
    assert_eq!(
        steps_per_mm(u32::MAX, 2, 40.0),
        Err(UnitError::CoordinateOverflow)
    );

    let invalid = AxisConfig {
        steps_per_unit: f32::NAN,
        max_velocity: 1.0,
        max_acceleration: 1.0,
        min_velocity: 1.0,
        travel: None,
    };
    assert_eq!(
        invalid.steps(1.0),
        Err(UnitError::InvalidLimits(LimitsError::NonFinite))
    );
    assert_eq!(
        group_limits(&[invalid; AXES], &[0; AXES]),
        Err(UnitError::EmptyMove)
    );
}

#[test]
fn segment_rates_stay_inside_both_endpoint_envelopes() {
    let limits = limits();
    let total = 4_000;
    let mut travelled = 0;

    for segment in Planner::new([total as i64, 0, 0], limits, TICK_HZ).unwrap() {
        let end = travelled + segment.steps as u64;
        let actual = rate_hz(segment.rate);
        // Its steps wait at the positions `travelled` to `end - 1`.
        let bound = limits
            .rate_at(travelled, total)
            .min(limits.rate_at(end - 1, total));
        assert!(
            actual <= bound + 0.01,
            "segment {travelled}..{end}: {actual} exceeds {bound}"
        );
        assert_eq!(segment.last, end == total, "only the final segment is last");
        travelled = end;
    }
    assert_eq!(travelled, total);
}

#[test]
fn a_final_segment_may_end_a_move_early_but_none_overruns_it() {
    let start = Some(MoveStart {
        delta: [100, 0, 0],
        dir: 0b111,
        joined: false,
    });
    let mut engine = StepEngine::new();
    let early = Segment {
        rate: u32::MAX,
        steps: 10,
        start,
        last: true,
    };
    engine.load(early).unwrap();
    while !engine.idle() {
        engine.tick().unwrap();
    }
    assert_eq!(engine.position()[0], 10);

    let too_long = Segment {
        rate: u32::MAX,
        steps: 101,
        start,
        last: true,
    };
    assert_eq!(
        StepEngine::new().load(too_long),
        Err(EngineError::InvalidSegment)
    );
}

#[test]
fn engine_reports_coordinate_overflow_without_wrapping() {
    let mut engine = StepEngine::new();
    engine.set_position([i64::MAX, 0, 0]);
    engine
        .load(Segment {
            rate: u32::MAX,
            steps: 1,
            start: Some(MoveStart {
                delta: [1, 0, 0],
                dir: 0b111,
                joined: false,
            }),
            last: true,
        })
        .unwrap();

    assert_eq!(engine.tick(), Err(EngineError::CoordinateOverflow));
    assert_eq!(engine.position()[0], i64::MAX);
}

/// Feeds `engine` from a 16-segment lookahead queue. Once the engine has
/// emitted `stop_at` master steps it flushes the queue (a stale segment raced
/// in under the old generation is rejected) and replans deceleration from the
/// rate and position actually reached, asserting no axis drifts throughout.
fn run_with_stop(delta: [i64; AXES], stop_at: u64) -> (StepEngine, u32, Vec<f32>) {
    const QUEUE_DEPTH: usize = 16;
    let mut planner = Planner::new(delta, limits(), TICK_HZ).unwrap();
    let dominant = delta
        .iter()
        .position(|axis| axis.unsigned_abs() == master_steps(delta))
        .unwrap();

    let mut generation = 1u32;
    let mut queue: VecDeque<(u32, Segment)> = VecDeque::new();
    let mut engine = StepEngine::new();
    let mut post_stop_rates = Vec::new();
    let mut stopped = false;
    let mut rate_at_stop = 0u32;

    loop {
        while queue.len() < QUEUE_DEPTH {
            let Some(segment) = planner.next() else {
                break;
            };
            queue.push_back((generation, segment));
        }
        if engine.idle() {
            let mut next = None;
            while let Some((seg_gen, segment)) = queue.pop_front() {
                if seg_gen == generation {
                    next = Some(segment);
                    break;
                }
            }
            let Some(segment) = next else {
                break;
            };
            if stopped {
                post_stop_rates.push(rate_hz(segment.rate));
            }
            engine.load(segment).unwrap();
        }

        engine.tick().unwrap();
        assert_no_drift(&engine, delta);

        let master = engine.position()[dominant].unsigned_abs();
        if !stopped && master >= stop_at {
            stopped = true;
            let stale = queue.front().copied();
            generation += 1;
            queue.clear();
            if let Some(stale) = stale {
                queue.push_back(stale);
            }
            let (steps_left, rate) = engine.flush_for_stop();
            rate_at_stop = rate;
            planner.stop_from_remaining(steps_left, rate);
        }
    }

    (engine, rate_at_stop, post_stop_rates)
}

#[test]
fn flushing_lookahead_on_stop_discards_queued_cruise_and_keeps_bresenham() {
    let limits = limits();
    let delta = [40_000, -15_000, 7_500];
    let stop_at = 5_000u64;

    // Without flushing, 16 queued cruise segments (~128 steps at 8 kHz) run first.
    let (unflushed, _, _) = run_with_stop(delta, stop_at + 128);
    let (flushed, rate_at_stop, post_rates) = run_with_stop(delta, stop_at);

    let ramp = (limits.max_rate.powi(2) - limits.min_rate.powi(2)) / (2.0 * limits.accel);
    let flushed_end = flushed.position()[0] as u64;
    let unflushed_end = unflushed.position()[0] as u64;

    assert!(
        flushed_end + 100 < unflushed_end,
        "flushed stop at {flushed_end} did not beat unflushed {unflushed_end}"
    );
    assert!(
        (flushed_end - stop_at) as f32 <= ramp + 1.0,
        "took {} steps from actual stop position, ramp is {ramp}",
        flushed_end - stop_at
    );
    let reached_hz = rate_hz(rate_at_stop);
    assert!(
        post_rates.iter().all(|&r| r <= reached_hz + 0.05),
        "post-stop ramp {post_rates:?} exceeded rate at stop {reached_hz}"
    );
    assert!(post_rates.windows(2).all(|w| w[1] <= w[0]));
}

#[test]
fn flushing_stop_mid_acceleration_ramps_down_from_actual_rate_not_lookahead() {
    let limits = limits();
    // Stop after just 50 master steps: the engine is still near the bottom of
    // the acceleration ramp (~1 400 Hz), while a 16-segment lookahead has
    // already planned segments much faster.
    let (engine, rate_at_stop, post_rates) = run_with_stop([20_000, 0, 0], 50);
    let reached_hz = rate_hz(rate_at_stop);
    assert!(
        reached_hz < 2_000.0,
        "unexpectedly fast at 50 steps: {reached_hz}"
    );

    let expected_ramp =
        ((reached_hz.powi(2) - limits.min_rate.powi(2)) / (2.0 * limits.accel)).ceil() as i64;
    assert_eq!(engine.position()[0], 50 + expected_ramp);
    assert!(
        post_rates.iter().all(|&r| r <= reached_hz + 0.05),
        "deceleration {post_rates:?} jumped above reached rate {reached_hz}"
    );
}

#[test]
fn a_stop_inside_the_final_deceleration_reaches_the_target() {
    let (engine, _, _) = run_with_stop([4_000, -2_000, 0], 3_980);
    assert_eq!(engine.position(), [4_000, -2_000, 0]);
}

#[test]
fn rotary_deltas_take_the_shortest_way_round() {
    let period = RotaryPeriod::new(1_000).unwrap();
    for (raw, normalized) in [(0, 0), (1_000, 0), (3_125, 125), (-1, 999), (-2_125, 875)] {
        assert_eq!(period.normalize(raw), normalized, "normalize({raw})");
    }
    for (current, target, delta) in [
        (950, 25, 75),
        (25, 950, -75),
        (-2_050, 25, 75),
        (3_025, 1_950, -75),
        (123, 1_000, -123),
        // An exact half turn goes the positive way.
        (0, 500, 500),
        (500, 0, 500),
    ] {
        assert_eq!(
            period.shortest_delta(current, target),
            delta,
            "{current} to {target}"
        );
    }

    assert_eq!(RotaryPeriod::new(0), Err(RotaryError::ZeroPeriod));
    assert_eq!(
        RotaryPeriod::new(i64::MAX as u64 + 1),
        Err(RotaryError::Overflow)
    );
}

#[test]
fn a_homing_pass_converts_to_steps_and_refuses_what_cannot_run() {
    use omnimotion::motion::homing::{HomingConfig, HomingSensor};
    let axis = AxisConfig {
        steps_per_unit: 80.0,
        max_velocity: 100.0,
        max_acceleration: 1_000.0,
        min_velocity: 2.5,
        travel: None,
    };
    let config = HomingConfig {
        sensor: HomingSensor::Endstop { endstop: 0 },
        travel: -300.0,
        rate: 20.0,
        accel: 200.0,
        backoff: 2.0,
        step_off: 10.0,
        repeat_slowly: true,
    };

    let pass = config.steps(&axis).unwrap();
    assert_eq!((pass.travel, pass.backoff), (-24_000, 160));
    assert_eq!(pass.limits.max_rate, 1_600.0);
    assert_eq!(pass.limits.min_rate, 400.0);
    // Off the datum against the travel, 320 steps at a time, 800 at most.
    assert_eq!(pass.step_off(&axis, config.step_off), Some((320, 3)));
    assert_eq!(pass.step_off(&axis, 0.0), Some((320, 1)));

    let slow = config.slow_pass();
    assert_eq!((slow.travel, slow.rate), (-4.0, 5.0));
    assert!(!slow.repeat_slowly);

    for bad in [
        HomingConfig {
            travel: 0.0,
            ..config
        },
        HomingConfig {
            backoff: -1.0,
            ..config
        },
        HomingConfig {
            rate: f32::NAN,
            ..config
        },
    ] {
        assert!(bad.steps(&axis).is_none());
    }
}

#[test]
fn targets_stop_at_the_ends_of_the_travel() {
    let free = AxisConfig {
        steps_per_unit: 80.0,
        max_velocity: 100.0,
        max_acceleration: 1_000.0,
        min_velocity: 2.5,
        travel: None,
    };
    assert_eq!(free.limit_target(0, i64::MAX), Ok(i64::MAX));

    let railed = AxisConfig {
        travel: Some(Travel {
            min: -1.0,
            max: 10.0,
        }),
        ..free
    };
    for (from, target, end) in [
        (0, 800, 800),
        (0, 801, 800),
        (0, -80, -80),
        (0, -81, -80),
        // Already past an end: back in is free, further out goes nowhere.
        (900, 850, 850),
        (900, 1_000, 900),
        (900, -500, -80),
        (-200, -300, -200),
        (-200, -100, -100),
    ] {
        assert_eq!(
            railed.limit_target(from, target),
            Ok(end),
            "{from} {target}"
        );
    }

    for (min, max, error) in [
        (1.0, 1.0, LimitsError::MinimumExceedsMaximum),
        (0.0, f32::NAN, LimitsError::NonFinite),
    ] {
        let bad = AxisConfig {
            travel: Some(Travel { min, max }),
            ..free
        };
        assert_eq!(bad.validate(), Err(UnitError::InvalidLimits(error)));
    }
}
