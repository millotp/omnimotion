//! What the board does when a move is dropped, when a limit trips, at the ends of a homed axis and when idle,
//! on the production sources. One test, as the simulated board is global to the process.

// The Lite has no endstops or outputs to run this on; its test is `lite.rs`.
#![cfg(not(feature = "lite"))]

use std::sync::atomic::{AtomicBool, Ordering};

use embassy_futures::join::join;
use embassy_time::{with_timeout, Duration, Timer};
use esp_hal::peripherals::FLASH;
use omnimotion_board::motion::homing::{Homed, HomingConfig, HomingSensor};
use omnimotion_board::motion::supervisor::{latched, Fault};
use omnimotion_board::motion::{raw_position, MotionError, Outcome};
use omnimotion_board::storage::{StorageError, Store};
use omnimotion_board::{
    Board, BoardPins, Config, EndstopConfig, Travel, TravelEnd, AXES, ENDSTOPS,
};
use omnimotion_sim::{tmc, Host, Plant};

static LIMIT: AtomicBool = AtomicBool::new(false);
static HOME: AtomicBool = AtomicBool::new(false);
static DONE: AtomicBool = AtomicBool::new(false);

/// Motors turning freely, a limit switch on E0 and a home switch on E1.
struct Bench;

impl Plant for Bench {
    fn next_step(&self) -> Option<u64> {
        None
    }
    fn step(&mut self, _: &tmc::Drivers, _: u64) {}
    fn wake(&mut self, _: u64) {}
    fn endstop_level(&self, endstop: usize, _: u64) -> Option<bool> {
        match endstop {
            0 => Some(!LIMIT.load(Ordering::Relaxed)),
            1 => Some(!HOME.load(Ordering::Relaxed)),
            _ => None,
        }
    }
    fn save(&self) -> serde_json::Value {
        serde_json::Value::Null
    }
}

fn x(steps: i64) -> [i64; AXES] {
    [steps, 0, 0]
}

#[embassy_executor::task]
async fn scenario(pins: BoardPins, flash: FLASH<'static>) {
    let mut endstops = [EndstopConfig::UNUSED; ENDSTOPS];
    endstops[0] = EndstopConfig::switch_limit(0, TravelEnd::Max);
    endstops[1] = EndstopConfig::SWITCH_REFERENCE;
    let mut config = Config {
        endstops,
        idle_off: Some(Duration::from_secs(1)),
        ..Config::default()
    };
    config.axes[0].travel = Some(Travel {
        min: 0.0,
        max: 20.0,
    });
    let mut board = Board::start(pins, config).await.expect("board starts");
    let mut store = Store::new(flash).expect("storage opens");
    assert!(board.out1.set_on() && board.out2.set_on());

    // A dropped move stops at once, without an underrun, and the next one runs.
    let dropped = with_timeout(Duration::from_millis(50), board.motion.move_by(x(20_000))).await;
    assert!(dropped.is_err(), "the move should outlast its timeout");
    Timer::after_millis(1).await;
    let stopped = raw_position();
    assert!(stopped[0] > 0, "the move should have started");
    Timer::after_millis(100).await;
    assert_eq!(raw_position(), stopped);
    assert_eq!(latched(), 0);
    assert_eq!(board.motion.move_by(x(100)).await, Ok(Outcome::Completed));

    // Storage is refused during a move and works after it.
    let (moved, stored) = join(board.motion.move_by(x(2_000)), async {
        Timer::after_millis(5).await;
        store.write_blob("test", "key", &[1])
    })
    .await;
    assert_eq!(moved, Ok(Outcome::Completed));
    assert!(matches!(stored, Err(StorageError::Moving)));
    store.write_blob("test", "key", &[1]).expect("stored");

    // An axis with a travel goes to a position only once homed, and stays in it.
    assert_eq!(
        board.motion.move_axis_to(0, 100).await,
        Err(MotionError::NotHomed { axis: 0 })
    );
    let homing = HomingConfig {
        sensor: HomingSensor::Endstop { endstop: 1 },
        travel: -50.0,
        rate: 20.0,
        accel: 200.0,
        backoff: 3.0,
        step_off: 6.0,
        repeat_slowly: false,
    };
    let (homed, ()) = join(board.home(0, &homing), async {
        Timer::after_millis(200).await;
        HOME.store(true, Ordering::Relaxed);
        Timer::after_millis(50).await;
        HOME.store(false, Ordering::Relaxed);
    })
    .await;
    assert!(matches!(homed, Ok(Homed::Found { .. })), "{homed:?}");
    assert_eq!(board.motion.homed_axes(), 0b001);
    for _ in 0..2 {
        assert_eq!(board.motion.jog(0, 100.0).await, Ok(Outcome::Completed));
        assert_eq!(board.motion.position(), Ok(x(1_600)));
    }
    assert_eq!(
        board.motion.move_by(x(1)).await,
        Err(MotionError::OutOfTravel { axis: 0 })
    );
    assert_eq!(
        board.motion.move_axis_to(0, 800).await,
        Ok(Outcome::Completed)
    );

    // A limit switches the outputs off and holds them off.
    LIMIT.store(true, Ordering::Relaxed);
    assert_eq!(board.faults.wait_for_fault().await, Fault::Endstop);
    assert!(!board.out1.is_on() && !board.out2.is_on());
    assert!(!board.motion.homed(0));
    assert!(!board.out2.set_on() && !board.out2.is_on());

    // Still on the limit: only the explicit way out clears it, and the limit
    // counts again once the switch has released.
    assert!(!board.faults.clear(&mut board.motion));
    assert!(board.faults.clear_to_back_off(&mut board.motion));
    assert!(!board.out1.is_on());
    board.faults.enable_drivers();
    assert_eq!(
        board.motion.move_by(x(500)).await,
        Err(MotionError::OnLimit { endstop: 0 })
    );
    assert_eq!(board.motion.move_by(x(-500)).await, Ok(Outcome::Completed));
    LIMIT.store(false, Ordering::Relaxed);
    Timer::after_millis(20).await;
    assert_eq!(latched(), 0);
    LIMIT.store(true, Ordering::Relaxed);
    assert_eq!(board.faults.wait_for_fault().await, Fault::Endstop);

    // Idle, the motors are let go, and nothing moves until they are back on.
    LIMIT.store(false, Ordering::Relaxed);
    assert!(board.faults.clear(&mut board.motion));
    board.faults.enable_drivers();
    Timer::after_millis(900).await;
    assert_eq!(board.motion.move_by(x(-500)).await, Ok(Outcome::Completed));
    Timer::after_millis(900).await;
    assert!(board.faults.drivers_enabled());
    Timer::after_millis(200).await;
    assert!(!board.faults.drivers_enabled());
    assert_eq!(latched(), 0);
    assert_eq!(
        board.motion.move_by(x(-500)).await,
        Err(MotionError::DriversDisabled)
    );

    DONE.store(true, Ordering::Relaxed);
}

#[test]
fn a_dropped_move_and_a_tripped_limit_leave_the_board_safe() {
    omnimotion_sim::install(
        Host {
            park: || unreachable!("the scenario never parks"),
            restart: |_| panic!("the MCU reset"),
        },
        omnimotion_sim::Board {
            supply_v: 24.0,
            fitted: [true; 3],
        },
        None,
        |_| Box::new(Bench),
    );
    let peripherals = esp_hal::init(esp_hal::Config::default());
    let (rtos, pins) = omnimotion_board::split!(peripherals);
    omnimotion_board::boot_on_second_core(rtos, |spawner| {
        spawner.spawn(scenario(pins, peripherals.FLASH).expect("spawned once"))
    });
    omnimotion_sim::run_until(20_000_000, &mut || false);
    assert!(DONE.load(Ordering::Relaxed), "the scenario never finished");
}
