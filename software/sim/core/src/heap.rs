//! The firmware's heap, counted. The host allocator does the work; every block the firmware allocates
//! (while an executor polls, the step ISR runs or `main` boots) is tagged and counted against the heap the
//! board gives it, and the simulator's own allocations, made inside the world, are not. Going over the
//! budget resets the MCU at the next opportunity, as the board's panic handler does when an allocation
//! fails.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

use serde::Serialize;

#[allow(dead_code)]
#[path = "../../../firmware/crates/omnimotion-board/src/storage/heap.rs"]
mod board;

/// What esp-radio's WiFi buffers and esp-nvs's page cache take on the board, which the simulator does not
/// run. An estimate: `HEAP.free()` on the board, idle after boot, measures what is left of the heap.
pub const UNSEEN: usize = 48 * 1024;

/// The heap the firmware's own allocations may take.
pub const BUDGET: usize = board::DEFAULT_HEAP + board::RECLAIMED_HEAP - UNSEEN;

/// What the firmware has allocated since this boot.
#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct Stats {
    pub budget: usize,
    pub live: usize,
    pub peak: usize,
    pub blocks: usize,
    pub peak_blocks: usize,
    /// The first allocation that went over the budget, bytes.
    pub failed: Option<usize>,
}

thread_local! {
    static FIRMWARE: Cell<bool> = const { Cell::new(false) };
}

/// Tags a counted block with the boot it was allocated in, so that blocks of an earlier boot are not taken
/// off this one's count when they are freed.
static BOOT: AtomicU32 = AtomicU32::new(1);
static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
static BLOCKS: AtomicUsize = AtomicUsize::new(0);
static PEAK_BLOCKS: AtomicUsize = AtomicUsize::new(0);
/// The size of the first allocation over the budget, plus one (0: none).
static FAILED: AtomicUsize = AtomicUsize::new(0);

pub fn stats() -> Stats {
    Stats {
        budget: BUDGET,
        live: LIVE.load(Ordering::Relaxed),
        peak: PEAK.load(Ordering::Relaxed),
        blocks: BLOCKS.load(Ordering::Relaxed),
        peak_blocks: PEAK_BLOCKS.load(Ordering::Relaxed),
        failed: FAILED.load(Ordering::Relaxed).checked_sub(1),
    }
}

/// What the firmware's heap has left, as `esp_alloc::HEAP.free()` reports it on the board.
pub fn free() -> usize {
    BUDGET.saturating_sub(LIVE.load(Ordering::Relaxed))
}

/// Whether allocations are the firmware's right now.
pub fn counting() -> bool {
    FIRMWARE.with(Cell::get)
}

/// Runs `f` with its allocations counted as the firmware's (`firmware`) or not.
pub fn run<R>(firmware: bool, f: impl FnOnce() -> R) -> R {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            FIRMWARE.with(|c| c.set(self.0));
        }
    }
    let _restore = Restore(FIRMWARE.with(|c| c.replace(firmware)));
    f()
}

/// Runs simulator code called from the firmware, whose allocations are not the board's.
pub fn outside<R>(f: impl FnOnce() -> R) -> R {
    run(false, f)
}

/// A new boot: the firmware starts with an empty heap.
pub(crate) fn boot() {
    BOOT.fetch_add(1, Ordering::Relaxed);
    for counter in [&LIVE, &PEAK, &BLOCKS, &PEAK_BLOCKS, &FAILED] {
        counter.store(0, Ordering::Relaxed);
    }
}

pub(crate) fn set_counting(on: bool) {
    FIRMWARE.with(|c| c.set(on));
}

struct Counting;

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// Bytes in front of each block, holding its tag in the last 4: the block's boot when it is counted, else 0.
fn header(layout: Layout) -> usize {
    layout.align().max(8)
}

fn outer(layout: Layout) -> Layout {
    // Safety of the unwrap: the size only grows by the alignment, which a valid layout leaves room for.
    Layout::from_size_align(layout.size() + header(layout), header(layout)).unwrap()
}

/// Safety: `inner` is a block this allocator returned for `layout`.
unsafe fn tag(inner: *mut u8) -> *mut u32 {
    inner.sub(4).cast()
}

fn count(size: usize) {
    let live = LIVE.fetch_add(size, Ordering::Relaxed) + size;
    PEAK.fetch_max(live, Ordering::Relaxed);
    let blocks = BLOCKS.fetch_add(1, Ordering::Relaxed) + 1;
    PEAK_BLOCKS.fetch_max(blocks, Ordering::Relaxed);
    if live > BUDGET {
        let _ = FAILED.compare_exchange(0, size + 1, Ordering::Relaxed, Ordering::Relaxed);
    }
}

fn uncount(size: usize) {
    LIVE.fetch_sub(size, Ordering::Relaxed);
    BLOCKS.fetch_sub(1, Ordering::Relaxed);
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let base = System.alloc(outer(layout));
        if base.is_null() {
            return base;
        }
        let inner = base.add(header(layout));
        let boot = if counting() {
            count(layout.size());
            BOOT.load(Ordering::Relaxed)
        } else {
            0
        };
        tag(inner).write(boot);
        inner
    }

    unsafe fn dealloc(&self, inner: *mut u8, layout: Layout) {
        if tag(inner).read() == BOOT.load(Ordering::Relaxed) {
            uncount(layout.size());
        }
        System.dealloc(inner.sub(header(layout)), outer(layout));
    }

    unsafe fn realloc(&self, inner: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let new_layout = Layout::from_size_align_unchecked(new_size, layout.align());
        let counted = tag(inner).read() == BOOT.load(Ordering::Relaxed);
        let base = System.realloc(
            inner.sub(header(layout)),
            outer(layout),
            outer(new_layout).size(),
        );
        if base.is_null() {
            return base;
        }
        if counted {
            uncount(layout.size());
            count(new_size);
        }
        base.add(header(layout))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_only_the_firmware_and_this_boot() {
        boot();
        let host = vec![0u8; 1000];
        let mut firmware = run(true, || {
            let inner = outside(|| vec![0u8; 500]);
            assert!(counting());
            drop(inner);
            vec![0u8; 100]
        });
        assert!(!counting());
        assert_eq!((stats().live, stats().blocks), (100, 1));
        firmware.extend_from_slice(&[1; 300]);
        assert_eq!(stats().live, firmware.capacity());
        assert_eq!(free(), BUDGET - firmware.capacity());
        drop(host);
        let peak = stats().peak;
        drop(firmware);
        assert_eq!((stats().live, stats().blocks, stats().peak), (0, 0, peak));

        let earlier = run(true, || vec![0u8; 64]);
        boot();
        drop(earlier);
        assert_eq!(stats().live, 0);

        assert_eq!(stats().failed, None);
        let big = run(true, || vec![0u8; BUDGET + 1]);
        assert_eq!(stats().failed, Some(BUDGET + 1));
        drop(big);
        boot();
    }
}
