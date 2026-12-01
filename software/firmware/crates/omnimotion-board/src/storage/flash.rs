//! The flash chip is shared by NVS on the board's core and OTA on the network
//! core. Every operation on the chip goes through `exclusive`, which parks the
//! other core until the operation is done, so each sector stalls the whole
//! chip for tens of milliseconds.
//!
//! Two rules follow. Only one flash operation may run at a time, or one core
//! could park the other in the middle of its own. And an OTA write must never
//! land while a move is feeding the step ISR, or the queue underruns.

use core::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use embassy_time::Timer;
use esp_hal::peripherals::CPU_CTRL;
use esp_hal::system::{is_running, Cpu, CpuControl};

const FREE: u8 = 0;
const BRIEF: u8 = 1;
const UPLOAD: u8 = 2;

static IN_USE: AtomicBool = AtomicBool::new(false);
static MOVING: AtomicBool = AtomicBool::new(false);
static LEASE: AtomicU8 = AtomicU8::new(FREE);

/// Runs one flash operation with the chip to itself. `operation` must not
/// await: the other core spins until it returns. The other core is stalled
/// for the operation (the chip's cache is off while it is written, so code
/// that core fetches from flash would hang), and only goes on once it has
/// stopped.
pub(crate) fn exclusive<R>(operation: impl FnOnce() -> R) -> R {
    while IN_USE
        .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
        .is_err()
    {
        core::hint::spin_loop();
    }
    mark(STEP_ENTERED);
    let parked = park_other_core();
    mark(STEP_RUNNING);
    let result = operation();
    if parked {
        mark(STEP_UNPARKING);
        unpark_other_core();
    }
    mark(STEP_DONE);
    IN_USE.store(false, Ordering::Release);
    result
}

// Where the last flash operation got to, kept in RTC memory so it survives the
// reset a hang ends in. Written with plain stores and no lock: the log's lock
// may be held by the core this one is waiting for.
const STEP_NONE: u32 = 0;
const STEP_ENTERED: u32 = 1;
const STEP_WAITING: u32 = 2;
const STEP_RUNNING: u32 = 3;
const STEP_UNPARKING: u32 = 4;
const STEP_DONE: u32 = 5;

/// The steps, by number, for the log.
fn step_name(step: u32) -> &'static str {
    match step {
        STEP_NONE => "none",
        STEP_ENTERED => "entered, before the other core is stalled",
        STEP_WAITING => "waiting for the other core to stop",
        STEP_RUNNING => "other core stopped, operation running",
        STEP_UNPARKING => "operation done, unparking the other core",
        STEP_DONE => "other core running again",
        _ => "unknown",
    }
}

#[esp_hal::ram(unstable(rtc_fast, persistent))]
static mut STEP: u32 = 0;

fn mark(step: u32) {
    // SAFETY: a single word, written by the core holding `IN_USE` only.
    unsafe { core::ptr::write_volatile(&raw mut STEP, step) }
}

/// The step the last flash operation reached, as it was before a reset.
pub fn last_step() -> &'static str {
    // SAFETY: a single word; read once at boot, before any flash operation.
    step_name(unsafe { core::ptr::read_volatile(&raw const STEP) })
}

/// Stalls the other core if it runs, and waits until the stall has taken
/// effect. The stall lands only at an instruction boundary, so returning
/// before that (as esp-storage's own auto-park does) lets the other core keep
/// fetching from the flash it is about to disable. Returns whether a stall
/// was requested.
fn park_other_core() -> bool {
    let mut parked = false;
    for other in Cpu::other() {
        if !is_running(other) {
            continue;
        }
        // Safety: the stall is undone by `unpark_other_core` before `IN_USE` is released.
        unsafe { CpuControl::new(CPU_CTRL::steal()).park_core(other) };
        parked = true;
        // No logging here: the log takes a critical section, which the core being
        // waited for may hold. A stall that never lands stops this core's watchdog
        // feed, so the board resets, and the next boot names the step.
        mark(STEP_WAITING);
        while is_running(other) {
            core::hint::spin_loop();
        }
    }
    parked
}

fn unpark_other_core() {
    for other in Cpu::other() {
        CpuControl::new(unsafe { CPU_CTRL::steal() }).unpark_core(other);
    }
}

// `Lease` and `Moving` each publish their own flag before reading the other's,
// all SeqCst, so at most one of two racing claims can succeed.

/// Keeps moves from starting while OTA writes to flash.
pub(crate) struct Lease(());

impl Lease {
    /// For a single otadata update. A move that starts meanwhile waits it out.
    pub(crate) fn try_brief() -> Option<Self> {
        Self::try_acquire(BRIEF)
    }

    /// For a whole image. Moves fail with `Busy` until it is dropped.
    pub(crate) fn try_upload() -> Option<Self> {
        Self::try_acquire(UPLOAD)
    }

    /// `None` while a move is running or another lease is held.
    fn try_acquire(kind: u8) -> Option<Self> {
        if LEASE
            .compare_exchange(FREE, kind, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return None;
        }
        if MOVING.load(Ordering::SeqCst) {
            LEASE.store(FREE, Ordering::SeqCst);
            return None;
        }
        Some(Self(()))
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        LEASE.store(FREE, Ordering::SeqCst);
    }
}

/// Held by `Motion` for the whole of a move.
pub(crate) struct Moving(());

impl Moving {
    /// `None` while an upload holds the lease.
    pub(crate) async fn begin() -> Option<Self> {
        loop {
            MOVING.store(true, Ordering::SeqCst);
            match LEASE.load(Ordering::SeqCst) {
                FREE => return Some(Self(())),
                UPLOAD => {
                    MOVING.store(false, Ordering::SeqCst);
                    return None;
                }
                _ => {
                    MOVING.store(false, Ordering::SeqCst);
                    Timer::after_millis(1).await;
                }
            }
        }
    }
}

impl Drop for Moving {
    fn drop(&mut self) {
        MOVING.store(false, Ordering::SeqCst);
    }
}
