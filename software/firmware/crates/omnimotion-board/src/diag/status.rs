//! The status pixel D5, first on the J20 chain (J4 on the Lite). Each frame is that one
//! pixel's 24 bits, so the strip behind it keeps whatever it last latched.

use core::sync::atomic::{AtomicBool, Ordering};

use embassy_time::{Duration, Instant, Ticker};
use esp_hal::gpio::{AnyPin, Level};
use esp_hal::peripherals::RMT;
use esp_hal::rmt::{PulseCode, Rmt, TxChannelConfig, TxChannelCreator};
use esp_hal::time::Rate;
use omnimotion::devices::status::{Rgb, Status};

static RUNNING: AtomicBool = AtomicBool::new(false);
static OFFLINE: AtomicBool = AtomicBool::new(false);
static UPDATING: AtomicBool = AtomicBool::new(false);

const FRAME: Duration = Duration::from_millis(20);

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

#[embassy_executor::task]
pub(crate) async fn run(rmt: RMT<'static>, pin: AnyPin<'static>) {
    let rmt = Rmt::new(rmt, Rate::from_mhz(80)).expect("RMT").into_async();
    let mut channel = rmt
        .channel0
        .configure_tx(
            &TxChannelConfig::default()
                .with_clk_divider(CLOCK_DIVIDER)
                .with_idle_output(true)
                .with_idle_output_level(Level::Low),
        )
        .expect("RMT channel 0")
        .with_pin(pin);
    let mut ticker = Ticker::every(FRAME);
    loop {
        let status = Status::of(
            UPDATING.load(Ordering::Relaxed),
            OFFLINE.load(Ordering::Relaxed),
            RUNNING.load(Ordering::Relaxed),
        );
        let _ = channel
            .transmit(&frame(status.colour(Instant::now().as_millis())))
            .await;
        ticker.next().await;
    }
}

/// GRB, most significant bit first.
fn frame(colour: Rgb) -> [PulseCode; 25] {
    let bits = (u32::from(colour.g) << 16) | (u32::from(colour.r) << 8) | u32::from(colour.b);
    let mut codes = [PulseCode::end_marker(); 25];
    for (bit, code) in codes[..24].iter_mut().enumerate() {
        *code = if bits & (1 << (23 - bit)) != 0 {
            ONE
        } else {
            ZERO
        };
    }
    codes
}
