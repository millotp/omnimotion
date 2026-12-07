//! Startup survey of a board that is only ever partly populated.

use embedded_hal_async::i2c::I2c;
use esp_hal::analog::adc::{Adc, AdcCalCurve, AdcConfig, AdcPin, Attenuation};
use esp_hal::peripherals::{ADC1, GPIO1};
pub use omnimotion::devices::inventory::{DriverPresence, Inventory};
use omnimotion::devices::power::Rails;
use omnimotion::devices::tmc2209::{Driver, ADDRESSES};
use omnimotion::AXES;

use crate::pins;
use crate::TmcBus;

type VmonPin = AdcPin<GPIO1<'static>, ADC1<'static>, AdcCalCurve<ADC1<'static>>>;

/// The VMOTOR monitor: a 100 k / 10 k divider into ADC1_CH0.
pub struct Vmon {
    #[cfg_attr(feature = "virtual-hardware", allow(dead_code))]
    adc: Adc<'static, ADC1<'static>, esp_hal::Blocking>,
    #[cfg_attr(feature = "virtual-hardware", allow(dead_code))]
    pin: VmonPin,
}

impl Vmon {
    pub(crate) fn new(adc: ADC1<'static>, pin: GPIO1<'static>) -> Self {
        let mut config = AdcConfig::new();
        // The curve scheme reads the chip's eFuse calibration and hands back
        // millivolts at the pin rather than raw counts.
        let pin =
            config.enable_pin_with_cal::<_, AdcCalCurve<ADC1<'static>>>(pin, Attenuation::_11dB);
        Self {
            adc: Adc::new(adc, config),
            pin,
        }
    }

    #[cfg(not(feature = "virtual-hardware"))]
    pub fn read(&mut self) -> Rails {
        Rails::from_pin_mv(i32::from(self.adc.read_blocking(&mut self.pin)))
    }

    /// A 24 V supply, whatever the pin floats at.
    #[cfg(feature = "virtual-hardware")]
    pub fn read(&mut self) -> Rails {
        Rails {
            motor_mv: crate::virtual_hardware::MOTOR_MV,
        }
    }
}

/// An address-only write is all the evidence an SSD1306 can give: it has no
/// register worth reading.
pub(crate) async fn find_oled<I: I2c>(i2c: &mut I) -> Option<u8> {
    for address in pins::OLED_ADDRESSES {
        if i2c.write(address, &[]).await.is_ok() {
            return Some(address);
        }
    }
    None
}

pub(crate) async fn survey_drivers(tmc: &mut TmcBus) -> [DriverPresence; AXES] {
    let mut drivers = [DriverPresence::Missing; AXES];
    for (driver, address) in drivers.iter_mut().zip(ADDRESSES) {
        *driver = probe(tmc, address).await;
    }
    drivers
}

/// Asks the driver on `address` what it is.
pub(crate) async fn probe(tmc: &mut TmcBus, address: u8) -> DriverPresence {
    DriverPresence::of(Driver::new(tmc, address).version().await.ok())
}
