//! Endstop readings the step ISR takes during a move, queued for a reader.

use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use embassy_time::{Duration, Timer};
use heapless::spsc::Consumer;
use omnimotion::{AXES, TICK_HZ};

/// About 16 ms of samples at 250 us: far longer than the board's executor is
/// ever held up.
pub(super) const SAMPLE_DEPTH: usize = 64;
/// How often the reader drains the samples, in milliseconds.
const SAMPLE_POLL_MS: u64 = 4;

/// One reading of the endstops by the step ISR, during a move.
#[derive(Clone, Copy, Debug)]
pub struct EndstopSample {
    /// Ticks that ran a move, since boot. Steps are only taken on ticks, so
    /// however late the ISR runs, no axis moves further between two samples
    /// than the ticks between them allow.
    pub tick: u64,
    /// The raw step counters, as [`crate::motion::raw_position`] reads them.
    pub raw: [i64; AXES],
    /// As [`crate::motion::supervisor::endstops_triggered`] reads them.
    pub triggered: u8,
}

/// Ticks between two samples; zero while nobody reads them.
pub(super) static SAMPLE_TICKS: AtomicU32 = AtomicU32::new(0);
pub(super) static SAMPLES_LOST: AtomicBool = AtomicBool::new(false);
static SAMPLES_TAKEN: AtomicBool = AtomicBool::new(false);
/// Written once by `start`, before the timer interrupt is enabled; reached
/// afterwards only through the one `EndstopSamples` that `SAMPLES_TAKEN` admits.
pub(super) static mut SAMPLE_CONSUMER: Option<Consumer<'static, EndstopSample>> = None;

/// The endstops, read by the step ISR every `interval_us` (rounded to whole
/// ticks) while a move runs, for as long as the returned reader lives. The ISR
/// keeps its rate whatever the executors do, where a task sampling on a timer
/// waits whenever its core runs something else. `None` while another reader
/// holds them, or before the step engine starts.
pub fn sample_endstops(interval_us: u32) -> Option<EndstopSamples> {
    if SAMPLES_TAKEN.swap(true, Ordering::Acquire) {
        return None;
    }
    // SAFETY: `SAMPLES_TAKEN` admits one reader at a time.
    let Some(consumer) = (unsafe { (*core::ptr::addr_of_mut!(SAMPLE_CONSUMER)).as_mut() }) else {
        SAMPLES_TAKEN.store(false, Ordering::Release);
        return None;
    };
    while consumer.dequeue().is_some() {}
    SAMPLES_LOST.store(false, Ordering::Release);
    let ticks = (u64::from(interval_us) * u64::from(TICK_HZ) / 1_000_000).max(1);
    SAMPLE_TICKS.store(ticks as u32, Ordering::Release);
    Some(EndstopSamples { consumer })
}

/// See [`sample_endstops`]. Sampling stops when it is dropped.
pub struct EndstopSamples {
    consumer: &'static mut Consumer<'static, EndstopSample>,
}

impl EndstopSamples {
    /// The oldest sample not yet read.
    pub fn take(&mut self) -> Option<EndstopSample> {
        self.consumer.dequeue()
    }

    /// Whether samples were dropped, the queue full, since the last call.
    pub fn lost(&mut self) -> bool {
        SAMPLES_LOST.swap(false, Ordering::AcqRel)
    }

    /// Waits for the next poll: a few samples are queued, or the poll interval
    /// has passed. The step ISR does not wake the reader. A wake takes the
    /// scheduler's lock, which the radio can hold for long enough to make the
    /// tick overrun. The queue holds [`SAMPLE_DEPTH`] samples, far more than a
    /// poll's worth. The last of a move may stay queued when it ends: read them
    /// with `take` afterwards.
    pub async fn wait(&mut self) {
        Timer::after(Duration::from_millis(SAMPLE_POLL_MS)).await;
    }
}

impl Drop for EndstopSamples {
    fn drop(&mut self) {
        SAMPLE_TICKS.store(0, Ordering::Release);
        SAMPLES_TAKEN.store(false, Ordering::Release);
    }
}
