//! The Lite build starts, checks its wiring, and moves its two axes and no third.
#![cfg(feature = "lite")]

use std::sync::atomic::{AtomicBool, Ordering};

use omnimotion_board::motion::{raw_position, MotionError, Outcome};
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
    DONE.store(true, Ordering::Relaxed);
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
    omnimotion_sim::run_until(5_000_000, &mut || false);
    assert!(DONE.load(Ordering::Relaxed), "the scenario never finished");
}
