//! Jogs every axis whose driver answers back and forth, together. Start here
//! when bringing up a new board.
//!
//! The axes start and finish together because one Bresenham accumulator drives
//! them all from a single tick. Motion owns the second core and the first goes
//! back to the application, which here stops the jog after a minute: an
//! `AbortHandle` works from either core. Swap `boot_on_second_core` for `boot`
//! to put everything on one core instead.

#![no_std]
#![no_main]

use core::sync::atomic::{AtomicBool, Ordering};

use embassy_futures::select::{select, Either};
use embassy_time::{Duration, Timer};
use esp_backtrace as _;
use esp_hal::delay::Delay;
use esp_println::println;
use omnimotion_board::motion::{AbortHandle, Motion, Outcome};
use omnimotion_board::{Board, BoardPins, Config, AXES};

esp_bootloader_esp_idf::esp_app_desc!();

static MOTION_READY: AtomicBool = AtomicBool::new(false);

async fn run(motion: &mut Motion) {
    let mut out = [0.0; AXES];
    for (axis, target) in out.iter_mut().enumerate() {
        if motion.available_axes() & (1 << axis) != 0 {
            *target = 20.0;
        }
    }
    loop {
        for target in [out, [0.0; AXES]] {
            if !matches!(motion.move_to_units(target).await, Ok(Outcome::Completed)) {
                return;
            }
            println!("at {:?} mm", motion.position_units());
            Timer::after(Duration::from_millis(400)).await;
        }
    }
}

#[esp_hal::main]
fn main() -> ! {
    let peripherals = esp_hal::init(esp_hal::Config::default());
    let (rtos, pins) = omnimotion_board::split!(peripherals);

    // `board_task` builds the `Board`, which installs the tick ISR on whichever
    // core runs it, so this is what pins step generation to the second core.
    omnimotion_board::boot_on_second_core(rtos, |spawner| {
        spawner.spawn(board_task(pins).expect("board task spawned once"))
    });

    let delay = Delay::new();
    while !MOTION_READY.load(Ordering::Acquire) {
        delay.delay_millis(10);
    }
    delay.delay_millis(60_000);
    let abort = AbortHandle;
    let ticket = abort.request();
    while !abort.state().is_acknowledged(ticket) {
        delay.delay_millis(1);
    }
    println!("core 0 saw the abort acknowledged");
    loop {
        delay.delay_millis(5_000);
    }
}

#[embassy_executor::task]
async fn board_task(pins: BoardPins) {
    let mut board = Board::start(pins, Config::default())
        .await
        .expect("board startup");
    println!("{}", board.inventory);
    MOTION_READY.store(true, Ordering::Release);

    match select(run(&mut board.motion), board.faults.wait_for_fault()).await {
        Either::First(()) => println!("motion stopped"),
        Either::Second(fault) => println!("fault: {fault:?}"),
    }
    board.faults.disable_drivers();
}
