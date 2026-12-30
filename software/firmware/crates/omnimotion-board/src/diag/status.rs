//! The status pixel D5, first on the J20 chain (J4 on the Lite), and the strip behind it.

use core::cell::RefCell;
use core::sync::atomic::{AtomicBool, Ordering};

use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::blocking_mutex::Mutex;
use embassy_time::{Duration, Instant, Ticker};
use esp_hal::gpio::{AnyPin, Level};
use esp_hal::peripherals::RMT;
use esp_hal::rmt::{PulseCode, Rmt, TxChannelConfig, TxChannelCreator};
use esp_hal::time::Rate;
use omnimotion::devices::status::{Rgb, Status};
use static_cell::ConstStaticCell;

static RUNNING: AtomicBool = AtomicBool::new(false);
static OFFLINE: AtomicBool = AtomicBool::new(false);
static UPDATING: AtomicBool = AtomicBool::new(false);

const FRAME: Duration = Duration::from_millis(20);
/// A strip plugged in later, or disturbed, has its colours by then.
const REFRESH: Duration = Duration::from_secs(1);
/// The memory of the four sending channels, 192 bits, refilled by halves.
const BLOCKS: u8 = 4;

/// 80 MHz / 8 gives 100 ns ticks. WS2812B-V5: T0H 220-380 ns, T1H, T0L and
/// T1L 580 ns-1 us.
const CLOCK_DIVIDER: u8 = 8;
const ZERO: PulseCode = PulseCode::new(Level::High, 3, Level::Low, 8);
const ONE: PulseCode = PulseCode::new(Level::High, 8, Level::Low, 6);

/// While true the pixel shows `Status::Running`. Set it for as long as the
/// application's job runs, weaving for example.
pub fn set_running(running: bool) {
    RUNNING.store(running, Ordering::Relaxed);
}

pub(crate) fn set_offline(offline: bool) {
    OFFLINE.store(offline, Ordering::Relaxed);
}

pub(crate) fn set_updating(updating: bool) {
    UPDATING.store(updating, Ordering::Relaxed);
}

/// The most pixels a strip may have: a frame keeps the board's core busy for 30 us a pixel.
pub const STRIP: usize = 60;

struct Strip {
    colours: [Rgb; STRIP],
    count: usize,
    /// Not sent yet.
    changed: bool,
}

static COLOURS: Mutex<CriticalSectionRawMutex, RefCell<Strip>> = Mutex::new(RefCell::new(Strip {
    colours: [Rgb::BLACK; STRIP],
    count: 0,
    changed: false,
}));

/// The colours of the strip behind the status pixel, from the first pixel on. Those after them,
/// and all that `STRIP` leaves out, keep the colour they have.
pub fn set_strip(colours: &[Rgb]) {
    COLOURS.lock(|strip| {
        let mut strip = strip.borrow_mut();
        let count = colours.len().min(STRIP);
        strip.changed |= strip.count != count || strip.colours[..count] != colours[..count];
        strip.colours[..count].copy_from_slice(&colours[..count]);
        strip.count = count;
    });
}

/// One pixel after the other, GRB with the most significant bit first, and an end marker.
const FRAME_CODES: usize = (1 + STRIP) * 24 + 1;

#[embassy_executor::task]
pub(crate) async fn run(rmt: RMT<'static>, pin: AnyPin<'static>) {
    static CODES: ConstStaticCell<[PulseCode; FRAME_CODES]> =
        ConstStaticCell::new([PulseCode::end_marker(); FRAME_CODES]);
    let codes = CODES.take();
    let mut channel = Rmt::new(rmt, Rate::from_mhz(80))
        .expect("RMT")
        .channel0
        .configure_tx(
            &TxChannelConfig::default()
                .with_clk_divider(CLOCK_DIVIDER)
                .with_idle_output(true)
                .with_idle_output_level(Level::Low)
                .with_memsize(BLOCKS),
        )
        .expect("RMT channel 0")
        .with_pin(pin);
    let mut ticker = Ticker::every(FRAME);
    let mut refreshed = Instant::now();
    loop {
        let status = Status::of(
            UPDATING.load(Ordering::Relaxed),
            OFFLINE.load(Ordering::Relaxed),
            RUNNING.load(Ordering::Relaxed),
        );
        // The strip keeps its colours, so most frames are only the status pixel's.
        let refresh = refreshed.elapsed() >= REFRESH;
        let mut end = encode(codes, 0, status.colour(Instant::now().as_millis()));
        COLOURS.lock(|strip| {
            let mut strip = strip.borrow_mut();
            if strip.changed || refresh {
                strip.changed = false;
                for &colour in &strip.colours[..strip.count] {
                    end = encode(codes, end, colour);
                }
            }
        });
        if refresh {
            refreshed = Instant::now();
        }
        codes[end] = PulseCode::end_marker();
        let started = Instant::now();
        // Not with the async driver: it refills the channel's memory when its task is polled,
        // which a move being planned would hold up past the 115 us there are.
        channel = match channel.transmit(&codes[..=end]) {
            Ok(sent) => sent.wait().unwrap_or_else(|(_, channel)| channel),
            Err((_, channel)) => channel,
        };
        // Something held this core up, such as a write to the flash: the colours may be wrong.
        let expected = Duration::from_micros(end as u64 * 14 / 10 + 100);
        if started.elapsed() > expected {
            COLOURS.lock(|strip| strip.borrow_mut().changed = true);
        }
        ticker.next().await;
    }
}

/// Writes a pixel's bits from `at` on and returns where they end.
fn encode(codes: &mut [PulseCode], at: usize, colour: Rgb) -> usize {
    let bits = (u32::from(colour.g) << 16) | (u32::from(colour.r) << 8) | u32::from(colour.b);
    for (bit, code) in codes[at..at + 24].iter_mut().enumerate() {
        *code = if bits & (1 << (23 - bit)) != 0 {
            ONE
        } else {
            ZERO
        };
    }
    at + 24
}
