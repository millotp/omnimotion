//! Holding the other core still while this one has the flash chip, the way
//! ESP-IDF does: a software interrupt asks it to stop, and its handler, in RAM,
//! says so and spins until it is let go.
//!
//! A hardware stall would stop it anywhere, holding any lock it had (the global
//! critical section, the scheduler's, the heap's), and the first interrupt or
//! allocation on this core that wanted that lock would spin for good. An
//! interrupt is only taken with interrupts enabled, and every one of those
//! locks keeps them off while held, so the held core holds none of them.
//!
//! This core keeps its interrupts off for as long as the other is held, as
//! ESP-IDF does: an interrupt handler or a task switched in meanwhile (esp-rtos
//! running a WiFi task) could wait on the held core, and the board would hang
//! until the watchdog reset it.

use core::hint::spin_loop;
use core::sync::atomic::{AtomicBool, Ordering};

use esp_hal::handler;
use esp_hal::interrupt::software::SoftwareInterrupt;
use esp_hal::interrupt::Priority;
use esp_hal::peripherals::FLASH;
use esp_hal::ram;
use esp_hal::system::Cpu;
use esp_storage::FlashStorage;

/// Per core: its handler is installed, so it can be held.
static READY: [AtomicBool; 2] = [AtomicBool::new(false), AtomicBool::new(false)];
/// Per core: it is asked to stay in its handler.
static REQUEST: [AtomicBool; 2] = [AtomicBool::new(false), AtomicBool::new(false)];
/// Per core: it is in its handler's loop, running from RAM only.
static HELD: [AtomicBool; 2] = [AtomicBool::new(false), AtomicBool::new(false)];

/// The software interrupt that holds each core. esp-rtos takes 0 and 1.
pub(crate) type HoldCore0 = SoftwareInterrupt<'static, 3>;
pub(crate) type HoldCore1 = SoftwareInterrupt<'static, 2>;

fn index(cpu: Cpu) -> usize {
    match cpu {
        Cpu::ProCpu => 0,
        _ => 1,
    }
}

/// A handle on the chip for `flash::exclusive`, which holds the other core
/// itself: esp-storage's own parking is the hardware stall described above.
pub(crate) fn storage(flash: FLASH<'static>) -> FlashStorage<'static> {
    // Safety: every handle is used inside `exclusive` alone, with the other core held in RAM.
    unsafe { FlashStorage::new(flash).multicore_ignore() }
}

/// On core 0, before core 1 starts: core 1's flash operations hold it from now on.
pub(crate) fn install_core0(mut interrupt: HoldCore0) {
    interrupt.set_interrupt_handler(hold_core0);
    READY[0].store(true, Ordering::Release);
}

/// On core 1, first thing: core 0's flash operations hold it from now on.
pub(crate) fn install_core1(mut interrupt: HoldCore1) {
    interrupt.set_interrupt_handler(hold_core1);
    READY[1].store(true, Ordering::Release);
}

/// Waits for core 1 to have installed its handler.
pub(crate) fn wait_for_core1() {
    while !READY[1].load(Ordering::Acquire) {
        spin_loop();
    }
}

/// The flash code's own: never the global critical section, which the other
/// core may be waiting for when it is asked to stop.
static INTERRUPTS_OFF: esp_sync::RawMutex = esp_sync::RawMutex::new();

/// Runs `operation` with this core's interrupts off and the other core held in
/// RAM (when it runs at all).
pub(crate) fn with_other_core_held<R>(operation: impl FnOnce() -> R) -> R {
    INTERRUPTS_OFF.lock(|| {
        let held = hold_other_core();
        let result = operation();
        if held {
            release_other_core();
        }
        result
    })
}

/// Asks the other core to stop and waits until it runs from RAM only. Returns
/// whether there was a core to hold: a core that never started needs none.
fn hold_other_core() -> bool {
    let other = 1 - index(Cpu::current());
    if !READY[other].load(Ordering::Acquire) {
        return false;
    }
    REQUEST[other].store(true, Ordering::SeqCst);
    // Safety: only this module raises or handles these two interrupts.
    match other {
        0 => unsafe { HoldCore0::steal() }.raise(),
        _ => unsafe { HoldCore1::steal() }.raise(),
    }
    while !HELD[other].load(Ordering::Acquire) {
        spin_loop();
    }
    true
}

/// Lets the other core go, and waits until it has left its loop, so that a
/// next hold cannot mistake it for already held.
fn release_other_core() {
    let other = 1 - index(Cpu::current());
    REQUEST[other].store(false, Ordering::SeqCst);
    while HELD[other].load(Ordering::Acquire) {
        spin_loop();
    }
}

// The highest priority a Rust handler gets, the step ISR's: it masks every
// other handler on the core, all of which may run from flash.
#[handler(priority = Priority::Priority3)]
#[ram]
fn hold_core0() {
    // Safety: see `hold_other_core`.
    unsafe { HoldCore0::steal() }.reset();
    hold(0);
}

#[handler(priority = Priority::Priority3)]
#[ram]
fn hold_core1() {
    // Safety: see `hold_other_core`.
    unsafe { HoldCore1::steal() }.reset();
    hold(1);
}

/// The loop must not leave RAM while the flash cache is off: atomics and the
/// spin hint compile to inline instructions.
#[inline(always)]
fn hold(core: usize) {
    HELD[core].store(true, Ordering::Release);
    while REQUEST[core].load(Ordering::Acquire) {
        spin_loop();
    }
    HELD[core].store(false, Ordering::Release);
}
