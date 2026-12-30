//! Startup survey of a board that is only ever partly populated.

#[cfg(not(feature = "lite"))]
use embedded_hal_async::i2c::I2c;
use esp_hal::analog::adc::{Adc, AdcCalCurve, AdcConfig, AdcPin, Attenuation};
#[cfg(not(feature = "lite"))]
use esp_hal::peripherals::GPIO3;
use esp_hal::peripherals::{ADC1, GPIO1};
pub use omnimotion::devices::inventory::{DriverPresence, Inventory};
use omnimotion::devices::power::Rails;
use omnimotion::devices::tmc2209::{Driver, ADDRESSES};
use omnimotion::AXES;

#[cfg(not(feature = "lite"))]
use crate::pins;
use crate::TmcBus;

type CalibratedPin<P> = AdcPin<P, ADC1<'static>, AdcCalCurve<ADC1<'static>>>;

/// ADC1 and its two inputs: the VMOTOR monitor, a 100 k / 10 k divider into
/// channel 0, and AIN on channel 2, which the Lite lacks.
pub struct Vmon {
    #[cfg_attr(feature = "virtual-hardware", allow(dead_code))]
    adc: Adc<'static, ADC1<'static>, esp_hal::Blocking>,
    #[cfg_attr(feature = "virtual-hardware", allow(dead_code))]
    pin: CalibratedPin<GPIO1<'static>>,
    #[cfg(not(feature = "lite"))]
    #[cfg_attr(feature = "virtual-hardware", allow(dead_code))]
    ain: CalibratedPin<GPIO3<'static>>,
}

impl Vmon {
    pub(crate) fn new(
        adc: ADC1<'static>,
        pin: GPIO1<'static>,
        #[cfg(not(feature = "lite"))] ain: GPIO3<'static>,
    ) -> Self {
        let mut config = AdcConfig::new();
        // The curve scheme reads the chip's eFuse calibration and hands back
        // millivolts at the pin rather than raw counts.
        let pin =
            config.enable_pin_with_cal::<_, AdcCalCurve<ADC1<'static>>>(pin, Attenuation::_11dB);
        #[cfg(not(feature = "lite"))]
        let ain =
            config.enable_pin_with_cal::<_, AdcCalCurve<ADC1<'static>>>(ain, Attenuation::_11dB);
        Self {
            adc: Adc::new(adc, config),
            pin,
            #[cfg(not(feature = "lite"))]
            ain,
        }
    }

    #[cfg(not(feature = "virtual-hardware"))]
    pub fn read(&mut self) -> Rails {
        Rails::from_pin_mv(i32::from(self.adc.read_blocking(&mut self.pin)))
    }

    #[cfg(all(not(feature = "lite"), not(feature = "virtual-hardware")))]
    pub(crate) fn read_ain_mv(&mut self) -> u16 {
        self.adc.read_blocking(&mut self.ain)
    }

    #[cfg(all(not(feature = "lite"), feature = "virtual-hardware"))]
    pub(crate) fn read_ain_mv(&mut self) -> u16 {
        0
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
#[cfg(not(feature = "lite"))]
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
