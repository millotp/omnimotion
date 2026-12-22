//! The flash chip is shared by NVS on the board's core and OTA on the network
//! core. Every operation on the chip goes through `exclusive`, which holds the
//! other core in RAM until the operation is done (see `park`), so each sector
//! stops both cores for tens of milliseconds.
//!
//! Two rules follow. Only one flash operation may run at a time, or one core
//! could hold the other in the middle of its own. And an OTA write must never
//! land while a move is feeding the step ISR, or the queue underruns.

use core::sync::atomic::{AtomicBool, AtomicPtr, AtomicU8, Ordering};

use embassy_time::Timer;

use super::park;
use crate::motion::stepper;

const FREE: u8 = 0;
const BRIEF: u8 = 1;
const UPLOAD: u8 = 2;

static IN_USE: AtomicBool = AtomicBool::new(false);
static MOVING: AtomicBool = AtomicBool::new(false);
static LEASE: AtomicU8 = AtomicU8::new(FREE);
static UPDATE_BLOCK: AtomicPtr<&'static str> = AtomicPtr::new(core::ptr::null_mut());

/// Closes (`Some(&reason)`) or opens (`None`) the application gate for OTA and
/// web partition uploads. While closed, `POST /ota` and `POST /web` answer 409
/// with `*reason`. Boot-trial `otadata` marks are unaffected.
pub fn set_update_block(reason: Option<&'static &'static str>) {
    let ptr = match reason {
        Some(reason) => core::ptr::from_ref(reason).cast_mut(),
        None => core::ptr::null_mut(),
    };
    UPDATE_BLOCK.store(ptr, Ordering::Release);
}

fn update_block() -> Option<&'static str> {
    let ptr = UPDATE_BLOCK.load(Ordering::Acquire);
    // SAFETY: `set_update_block` only ever stores null or `'static` references.
    unsafe { ptr.as_ref().copied() }
}

/// Runs one flash operation with the chip to itself. `operation` must not
/// await: the other core spins until it returns. The other core is held in RAM
/// for the operation (the chip's cache is off while it is written, so code
/// that core fetched from flash would hang), and the operation only starts
/// once it is. Never call this with interrupts off: the other core could be
/// waiting for the same lock, unable to take the interrupt that holds it.
pub(crate) fn exclusive<R>(operation: impl FnOnce() -> R) -> R {
    while IN_USE
        .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
        .is_err()
    {
        core::hint::spin_loop();
    }
    // No logging from here until the other core is let go: the log takes a
    // critical section. A core that never gets to its handler stops the
    // watchdog feed, so the board resets, and the next boot names the step.
    mark(STEP_WAITING);
    let result = park::with_other_core_held(|| {
        mark(STEP_RUNNING);
        let result = operation();
        mark(STEP_RELEASING);
        result
    });
    mark(STEP_DONE);
    IN_USE.store(false, Ordering::Release);
    result
}

/// `exclusive`, or `None` while a move runs, as the operation would stop the
/// step ISR. The second check is the one that counts: with the other core held
/// and this one busy, no move can start before the operation ends.
pub(crate) fn between_moves<R>(operation: impl FnOnce() -> R) -> Option<R> {
    if moving() {
        return None;
    }
    exclusive(|| (!moving()).then(operation))
}

/// A cancelled move still steps until the ISR has taken its abort.
fn moving() -> bool {
    MOVING.load(Ordering::SeqCst) || stepper::aborting()
}

// Where the last flash operation got to, kept in RTC memory so it survives the
// reset a hang ends in. Written with plain stores and no lock: the log's lock
// may be held by the core this one is waiting for.
const STEP_NONE: u32 = 0;
const STEP_WAITING: u32 = 1;
const STEP_RUNNING: u32 = 2;
const STEP_RELEASING: u32 = 3;
const STEP_DONE: u32 = 4;

/// The steps, by number, for the log.
fn step_name(step: u32) -> &'static str {
    match step {
        STEP_NONE => "none",
        STEP_WAITING => "waiting for the other core to stop in its handler",
        STEP_RUNNING => "other core held, operation running",
        STEP_RELEASING => "operation done, letting the other core go",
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

// `Lease` and `Moving` each publish their own flag before reading the other's,
// all SeqCst, so at most one of two racing claims can succeed.

/// Keeps moves from starting while OTA writes to flash.
pub(crate) struct Lease(());

impl Lease {
    /// For a single otadata update. A move that starts meanwhile waits it out.
    pub(crate) fn try_brief() -> Option<Self> {
        Self::try_acquire(BRIEF).ok()
    }

    /// For a whole image. Moves fail with `Busy` until it is dropped. Returns
    /// the 409 reason when updates are blocked by the application, a running
    /// move or another upload.
    pub(crate) fn try_upload() -> Result<Self, &'static str> {
        if let Some(reason) = update_block() {
            return Err(reason);
        }
        let lease = Self::try_acquire(UPLOAD)?;
        // The application may have closed the gate while this claimed it.
        match update_block() {
            Some(reason) => Err(reason),
            None => Ok(lease),
        }
    }

    /// The 409 reason while a move is running or another lease is held.
    fn try_acquire(kind: u8) -> Result<Self, &'static str> {
        if LEASE
            .compare_exchange(FREE, kind, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return Err("another update is already writing flash");
        }
        if moving() {
            LEASE.store(FREE, Ordering::SeqCst);
            return Err("a move is running; stop it first");
        }
        Ok(Self(()))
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
