//! The Lite's microSD slot (J6), wired for SPI. `spi` and `cs` are what a card
//! driver such as `embedded-sdmmc` takes; the file system is the application's.

use esp_hal::gpio::{AnyPin, Level, Output, OutputConfig};
use esp_hal::peripherals::SPI2;
use esp_hal::spi::master::{Config, Spi};
use esp_hal::time::Rate;
use esp_hal::Blocking;

/// The fastest clock the SD specification allows until a card is initialised.
const INIT_HZ: u32 = 400_000;

pub struct SdSlot {
    /// Starts at 400 kHz; raise it with `apply_config` once the card is initialised.
    pub spi: Spi<'static, Blocking>,
    /// Active low, and high from the start.
    pub cs: Output<'static>,
}

impl SdSlot {
    /// Called by [`crate::sd_slot!`], which ties every pin to the copper.
    #[doc(hidden)]
    pub fn new(
        spi: SPI2<'static>,
        miso: AnyPin<'static>,
        sck: AnyPin<'static>,
        mosi: AnyPin<'static>,
        cs: AnyPin<'static>,
    ) -> Self {
        Self {
            spi: Spi::new(
                spi,
                Config::default().with_frequency(Rate::from_hz(INIT_HZ)),
            )
            .expect("SPI2")
            .with_miso(miso)
            .with_sck(sck)
            .with_mosi(mosi),
            cs: Output::new(cs, Level::High, OutputConfig::default()),
        }
    }
}

/// Moves the microSD slot's peripherals out of a local `Peripherals` binding,
/// before or after [`crate::split!`], and returns the [`SdSlot`]. It is apart
/// from the `Board` so that the card can be read from the application's core.
#[macro_export]
macro_rules! sd_slot {
    ($peripherals:ident) => {
        $crate::storage::sd::SdSlot::new(
            $peripherals.SPI2,
            $peripherals.GPIO38.into(),
            $peripherals.GPIO39.into(),
            $peripherals.GPIO40.into(),
            $peripherals.GPIO41.into(),
        )
    };
}
