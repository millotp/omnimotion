//! The board's recent log lines, for an application to serve.
//!
//! The text lives in RTC memory that a panic, a watchdog or a software reset
//! leaves alone (only a power-on clears it), so after one the log still ends
//! with what the board did before it. Call [`init`] first thing at boot.

use core::fmt::Write;

use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::blocking_mutex::Mutex;
use embassy_time::Instant;
use omnimotion::machine::log::{copy_into, push_line_into, LogBuffer};

/// How much recent text is kept.
pub const LOG_BYTES: usize = 4_096;

/// Marks `RING` as written by this firmware, not left as RTC memory garbage.
const MAGIC: usize = 0x4c_4f_47_31;

#[esp_hal::ram(unstable(rtc_fast, persistent))]
static mut BYTES: [u8; LOG_BYTES] = [0; LOG_BYTES];
/// Magic, write position and fill count of `BYTES`.
#[esp_hal::ram(unstable(rtc_fast, persistent))]
static mut RING: [usize; 3] = [0; 3];

/// Both cores log; the critical section keeps them out of each other's way.
static GUARD: Mutex<CriticalSectionRawMutex, ()> = Mutex::new(());

fn with<R>(f: impl FnOnce(&mut [u8], &mut [usize; 3]) -> R) -> R {
    // SAFETY: the statics are reached only through here, under `GUARD`.
    GUARD.lock(|_| unsafe { f(&mut *(&raw mut BYTES), &mut *(&raw mut RING)) })
}

/// Checks what the last run left. Returns whether its log is still there (the
/// board was reset, not powered on); otherwise starts an empty log.
pub fn init() -> bool {
    with(|_, ring| {
        let kept = ring[0] == MAGIC && ring[1] < LOG_BYTES && ring[2] <= LOG_BYTES;
        if !kept {
            *ring = [MAGIC, 0, 0];
        }
        kept
    })
}

/// The time since boot as `HH:MM:SS.mmm`: the board has no clock for the date.
pub fn stamp() -> heapless::String<12> {
    let ms = Instant::now().as_millis();
    let mut text = heapless::String::new();
    let _ = write!(
        text,
        "{:02}:{:02}:{:02}.{:03}",
        ms / 3_600_000 % 100,
        ms / 60_000 % 60,
        ms / 1_000 % 60,
        ms % 1_000
    );
    text
}

/// Keeps `line` after its time stamp; the oldest text goes once `LOG_BYTES`
/// are held.
pub fn push(line: &str) {
    let mut stamped = heapless::String::<260>::new();
    let _ = write!(stamped, "{} {line}", stamp());
    with(|bytes, ring| {
        let [_, next, filled] = ring;
        push_line_into(bytes, next, filled, &stamped);
    });
}

/// Keeps a formatted line, cut at 160 bytes.
pub fn push_fmt(args: core::fmt::Arguments<'_>) {
    let mut line = heapless::String::<160>::new();
    let _ = core::fmt::write(&mut line, args);
    push(&line);
}

/// The kept text, oldest first, copied into `out`. RTC memory is slow to
/// read, and a critical section held for the copy keeps the other core out of
/// its own (the step sampler needs one every 250 us during a board move, and a
/// nail it misses is a lost nail), so only the write position is read under
/// the lock. A line written during the copy can tear the oldest text; the
/// result is cut at the first broken character.
pub fn text(out: &mut [u8; LOG_BYTES]) -> &str {
    let started = Instant::now();
    let (next, filled) = with(|_, ring| (ring[1], ring[2]));
    // SAFETY: only the oldest bytes can change under the copy, which `text_of`
    // tolerates.
    let bytes = unsafe { core::slice::from_raw_parts((&raw const BYTES).cast::<u8>(), LOG_BYTES) };
    let filled = copy_into(bytes, next, filled, out);
    let took = started.elapsed().as_micros();
    if took > 500 {
        push_fmt(format_args!("log copy took {took} us"));
    }
    LogBuffer::<LOG_BYTES>::text_of(&out[..filled])
}
