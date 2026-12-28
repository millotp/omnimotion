//! A hang is a reset, not a dead board. The hardware watchdog resets the chip
//! unless `run` feeds it, and `run` feeds it only while the board's executor
//! keeps beating, so a stall on either core ends in a reset whose cause is in
//! the log it leaves behind.

use core::sync::atomic::{AtomicU32, Ordering};

use embassy_time::{Duration, Timer};
use esp_hal::rtc_cntl::{Rwdt, RwdtStage, RwdtStageAction};

use crate::diag::log;

/// How long either core may stall before the chip resets.
const TIMEOUT_S: u64 = 10;

/// How often the board's executor counts a beat.
const BEAT: Duration = Duration::from_millis(500);

/// How often `run` looks for a new one.
const CHECK: Duration = Duration::from_millis(1_000);

static BEATS: AtomicU32 = AtomicU32::new(0);

/// Runs on the board's executor, where the motion is: counts that it still runs.
#[embassy_executor::task]
pub(crate) async fn beat() {
    loop {
        BEATS.fetch_add(1, Ordering::Relaxed);
        Timer::after(BEAT).await;
    }
}

/// Starts the watchdog and feeds it while the board's executor beats. Spawn it
/// on the application's core, once its start-up is over: a start-up that takes
/// longer than the timeout would reset the board.
#[embassy_executor::task]
pub async fn run(mut rwdt: Rwdt) {
    rwdt.set_timeout(
        RwdtStage::Stage0,
        esp_hal::time::Duration::from_secs(TIMEOUT_S),
    );
    rwdt.set_stage_action(RwdtStage::Stage0, RwdtStageAction::ResetSystem);
    rwdt.enable();
    rwdt.feed();

    let mut seen = BEATS.load(Ordering::Relaxed);
    let mut warned = false;
    loop {
        Timer::after(CHECK).await;
        let beats = BEATS.load(Ordering::Relaxed);
        if beats != seen {
            seen = beats;
            warned = false;
            rwdt.feed();
        } else if !warned {
            warned = true;
            log::push_fmt(format_args!(
                "watchdog: the board's core stopped beating, the chip resets in {TIMEOUT_S} s"
            ));
        }
    }
}
