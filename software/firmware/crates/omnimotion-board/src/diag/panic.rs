//! What a panic does: write it into the log (which survives the reset), print
//! it on the USB console, and reset, so a crash costs the board a few seconds
//! instead of leaving it stopped until someone cycles the power.

use core::fmt;
use core::panic::PanicInfo;
use core::sync::atomic::{AtomicBool, Ordering};

use esp_backtrace::{Backtrace, BacktraceFrame};

use crate::diag::log;

/// The first return addresses, for `addr2line` on the firmware's ELF.
struct Frames<'a>(&'a [BacktraceFrame]);

impl fmt::Display for Frames<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for frame in self.0.iter().take(8) {
            write!(f, " {:x}", frame.program_counter())?;
        }
        Ok(())
    }
}

#[panic_handler]
fn panic(info: &PanicInfo) -> ! {
    // A panic while reporting one would never get to the reset.
    static PANICKING: AtomicBool = AtomicBool::new(false);
    if !PANICKING.swap(true, Ordering::Relaxed) {
        let (file, line) = info
            .location()
            .map_or(("?", 0), |location| (location.file(), location.line()));
        let backtrace = Backtrace::capture();
        log::push_fmt(format_args!("PANIC at {file}:{line}: {}", info.message()));
        log::push_fmt(format_args!(
            "PANIC backtrace:{}",
            Frames(backtrace.frames())
        ));
        esp_println::println!(
            "{} PANIC at {file}:{line}: {}\nbacktrace:{}",
            log::stamp(),
            info.message(),
            Frames(backtrace.frames()),
        );
    }
    esp_hal::system::software_reset()
}
