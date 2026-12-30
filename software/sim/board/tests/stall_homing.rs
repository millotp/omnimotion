//! StallGuard homing: the motor pushes its stop, and the stall it homes on is not taken for a fault.
#![cfg(feature = "lite")]

use std::sync::atomic::{AtomicBool, Ordering};

use omnimotion_board::motion::homing::{Homed, HomingConfig, HomingSensor};
use omnimotion_board::motion::supervisor::latched;
use omnimotion_board::{Board, BoardPins, Config};
use omnimotion_sim::{tmc, Host, Plant};

static DONE: AtomicBool = AtomicBool::new(false);

const AXIS: usize = 1;
/// The stop, in electrical radians behind where the axis starts.
const STOP: f64 = 200.0;

/// An axis whose motor stalls past its stop.
struct Stop {
    at: u64,
    load: f64,
}

impl Plant for Stop {
    fn next_step(&self) -> Option<u64> {
        Some(self.at + 1_000)
    }
    fn step(&mut self, drivers: &tmc::Drivers, now: u64) {
        self.at = now;
        let past = drivers.chips[AXIS].electrical_angle() < -STOP;
        self.load = if past { 1.0 } else { 0.1 };
    }
    fn wake(&mut self, _: u64) {}
    fn endstop_level(&self, _: usize, _: u64) -> Option<bool> {
        None
    }
    fn load(&self, axis: usize) -> f64 {
        if axis == AXIS {
            self.load
        } else {
            0.0
        }
    }
    fn save(&self) -> serde_json::Value {
        serde_json::Value::Null
    }
}

#[embassy_executor::task]
async fn scenario(pins: BoardPins) {
    let mut board = Board::start(pins, Config::default()).await.unwrap();
    let homing = HomingConfig {
        sensor: HomingSensor::StallGuard {
            current_ma: 300.0,
            threshold: 60,
        },
        travel: -100.0,
        rate: 40.0,
        accel: 400.0,
        backoff: 2.0,
        step_off: 0.0,
        repeat_slowly: false,
    };
    let homed = board.home(AXIS, &homing).await;
    assert!(matches!(homed, Ok(Homed::Found { .. })), "{homed:?}");
    assert_eq!(latched(), 0);
    assert!(board.motion.homed(AXIS));

    // Away from the stop there is nothing to feel: the pass runs out of travel.
    let homed = board
        .home(
            AXIS,
            &HomingConfig {
                travel: 50.0,
                ..homing
            },
        )
        .await;
    assert!(matches!(homed, Ok(Homed::NotFound)), "{homed:?}");
    assert_eq!(latched(), 0);
    DONE.store(true, Ordering::Relaxed);
}

#[test]
fn an_axis_homes_on_its_stall() {
    omnimotion_sim::install(
        Host {
            park: || unreachable!("the scenario never parks"),
            restart: |_| panic!("the MCU reset"),
        },
        omnimotion_sim::Board {
            supply_v: 24.0,
            fitted: [true; omnimotion_board::AXES],
        },
        None,
        |_| Box::new(Stop { at: 0, load: 0.0 }),
    );
    let peripherals = esp_hal::init(esp_hal::Config::default());
    let (rtos, pins) = omnimotion_board::split!(peripherals);
    omnimotion_board::boot_on_second_core(rtos, |spawner| {
        spawner.spawn(scenario(pins).expect("spawned once"))
    });
    omnimotion_sim::run_until(30_000_000, &mut || false);
    assert!(DONE.load(Ordering::Relaxed), "the scenario never finished");
}
