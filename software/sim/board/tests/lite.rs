//! The Lite build starts, checks its wiring, moves its two axes and no third, and follows a path.
#![cfg(feature = "lite")]

use std::sync::atomic::{AtomicBool, Ordering};
use std::task::Poll;

use embassy_futures::join::join;
use embassy_time::{Duration, Instant, Timer};
use omnimotion::devices::status::Rgb;
use omnimotion_board::diag::status::set_strip;
use omnimotion_board::motion::supervisor::latched;
use omnimotion_board::motion::{raw_position, Followed, MotionError, Outcome, Waypoint};
use omnimotion_board::{Board, BoardPins, Config, AXES, ENDSTOPS};
use omnimotion_sim::{tmc, Host, Plant};

static DONE: AtomicBool = AtomicBool::new(false);

struct Bench;

impl Plant for Bench {
    fn next_step(&self) -> Option<u64> {
        None
    }
    fn step(&mut self, _: &tmc::Drivers, _: u64) {}
    fn wake(&mut self, _: u64) {}
    fn endstop_level(&self, _: usize, _: u64) -> Option<bool> {
        None
    }
    fn save(&self) -> serde_json::Value {
        serde_json::Value::Null
    }
}

const POINTS: u32 = 2_000;
const RADIUS: f64 = 20.0;

/// Four turns of a circle of 20 units from where the axes stand.
fn point(index: u32) -> Option<Waypoint> {
    let angle = f64::from(index) / f64::from(POINTS) * 4.0 * std::f64::consts::TAU;
    (index <= POINTS).then(|| Waypoint {
        position: [RADIUS * angle.cos() - RADIUS, RADIUS * angle.sin()],
        seconds: 0.0,
    })
}

async fn follow_a_circle(board: &mut Board) {
    for axis in 0..AXES {
        board.motion.zero(axis).unwrap();
    }
    let completed = |points| {
        Ok(Followed {
            outcome: Outcome::Completed,
            points,
        })
    };

    let mut index = 0;
    let mut next = || {
        index += 1;
        Poll::Ready(point(index))
    };
    let begun = Instant::now();
    assert_eq!(board.motion.follow(&mut next).await, completed(POINTS));
    assert_eq!(board.motion.position(), Ok([0, 0]));
    // 503 units, at the 60 to 85 a second the axes reach together. A stop at each point would take many times that.
    let took = begun.elapsed().as_millis();
    assert!((5_900..9_000).contains(&took), "{took} ms");

    // Stopped over and over, at any moment, it carries on from where it stands to the same end.
    let mut done = 0;
    let mut stops = 0;
    while done < POINTS {
        let mut index = done;
        let abort = board.motion.abort_handle();
        let follow = board.motion.follow(|| {
            index += 1;
            Poll::Ready(point(index))
        });
        let (followed, ()) = join(follow, async {
            Timer::after_micros(400_000 + 1_237 * stops).await;
            abort.request_stop();
        })
        .await;
        let followed = followed.unwrap();
        assert_eq!(latched(), 0);
        done += followed.points;
        stops += 1;
        let [x, y] = board.motion.position_units().unwrap().map(f64::from);
        let off = (x + RADIUS).hypot(y) - RADIUS;
        assert!(
            off.abs() < 0.15,
            "{off} units off the circle at point {done}"
        );
        if followed.outcome == Outcome::Completed {
            break;
        }
    }
    assert!(stops > 5, "only {stops} stops");
    assert_eq!(board.motion.position(), Ok([0, 0]));

    // Points that come too late only slow it down.
    let mut index = 0;
    let mut late = 0;
    let slow = board.motion.follow(|| {
        late += 1;
        if late % 40 != 0 {
            return Poll::Pending;
        }
        index += 1;
        Poll::Ready(point(index).filter(|_| index <= 20))
    });
    assert_eq!(slow.await, completed(20));
    assert_eq!(latched(), 0);

    // A point that makes no sense ends the path at the one before.
    let mut points = [
        Some([0.0, 0.0]),
        Some([5.0, 0.0]),
        Some([f64::NAN, 0.0]),
        Some([9.0, 0.0]),
    ]
    .into_iter();
    let refused = board.motion.follow(|| {
        Poll::Ready(points.next().flatten().map(|position| Waypoint {
            position,
            seconds: 0.0,
        }))
    });
    assert!(matches!(refused.await, Err(MotionError::Units(_))));
    assert_eq!(board.motion.position_units(), Ok([5.0, 0.0]));
}

#[embassy_executor::task]
async fn scenario(pins: BoardPins) {
    assert_eq!((AXES, ENDSTOPS), (2, 0));
    let mut board = Board::new(pins, &Config::default()).await;
    let report = board.check().await.expect("outputs are off");
    assert!(report.passed(), "{report}");

    board.enable().await.expect("board starts");
    assert_eq!(board.motion.available_axes(), 0b11);
    assert_eq!(
        board.motion.move_by([400, -300]).await,
        Ok(Outcome::Completed)
    );
    assert_eq!(raw_position(), [400, -300]);
    assert!(matches!(
        board.motion.jog(2, 1.0).await,
        Err(MotionError::InvalidAxis)
    ));

    follow_a_circle(&mut board).await;
    light_the_strip().await;
    DONE.store(true, Ordering::Relaxed);
}

/// The strip takes its colours behind the status pixel, and keeps those it is not given again.
async fn light_the_strip() {
    let colour = |r, g, b| Rgb { r, g, b };
    let shown =
        || omnimotion_sim::with(|world| world.pixels.get(1..).map_or(vec![], <[_]>::to_vec));
    set_strip(&[colour(255, 1, 128), colour(0, 2, 0), colour(3, 0, 85)]);
    Timer::after(Duration::from_millis(50)).await;
    assert_eq!(shown(), [[255, 1, 128], [0, 2, 0], [3, 0, 85]]);
    set_strip(&[colour(9, 9, 9)]);
    Timer::after(Duration::from_millis(50)).await;
    assert_eq!(shown(), [[9, 9, 9], [0, 2, 0], [3, 0, 85]]);
}

#[test]
fn the_lite_runs_its_two_axes() {
    omnimotion_sim::install(
        Host {
            park: || unreachable!("the scenario never parks"),
            restart: |_| panic!("the MCU reset"),
        },
        omnimotion_sim::Board {
            supply_v: 24.0,
            fitted: [true; AXES],
        },
        None,
        |_| Box::new(Bench),
    );
    let peripherals = esp_hal::init(esp_hal::Config::default());
    let (rtos, pins) = omnimotion_board::split!(peripherals);
    omnimotion_board::boot_on_second_core(rtos, |spawner| {
        spawner.spawn(scenario(pins).expect("spawned once"))
    });
    omnimotion_sim::run_until(120_000_000, &mut || false);
    assert!(DONE.load(Ordering::Relaxed), "the scenario never finished");
}
