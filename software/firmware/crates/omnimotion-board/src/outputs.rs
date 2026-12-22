//! OUT1 and OUT2. A latched fault switches both off and keeps them off, as
//! either may drive a heater, a pump or a tool.

use core::sync::atomic::{fence, AtomicU32, Ordering};

use esp_hal::gpio::{AnyPin, Level, Output, OutputConfig, Pin};
use esp_hal::peripherals::GPIO;

use crate::motion::supervisor;

/// The outputs' bits in the two GPIO output registers, GPIO0-31 and GPIO32-48.
static BITS: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];

/// A low-side switch: on sinks current through the terminal.
pub struct PowerOutput {
    pin: Output<'static>,
}

impl PowerOutput {
    pub(crate) fn new(pin: AnyPin<'static>) -> Self {
        let number = usize::from(pin.number());
        BITS[number / 32].fetch_or(1 << (number % 32), Ordering::Release);
        Self {
            pin: Output::new(pin, Level::Low, OutputConfig::default()),
        }
    }

    /// False, with the output left off, while a fault is latched. Clearing the
    /// fault does not switch it back on.
    #[must_use]
    pub fn set_on(&mut self) -> bool {
        self.pin.set_high();
        // A fault may latch on the other core meanwhile: either it sees this
        // pin high and switches it off, or this sees the fault.
        fence(Ordering::SeqCst);
        if supervisor::latched() != 0 {
            self.pin.set_low();
            return false;
        }
        true
    }

    pub fn set_off(&mut self) {
        self.pin.set_low();
    }

    pub fn is_on(&self) -> bool {
        self.pin.is_set_high()
    }
}

/// Called with the fault already latched. `w1tc` acts only on the bits written.
pub(crate) fn all_off() {
    fence(Ordering::SeqCst);
    let [low, high] = [0, 1].map(|bank: usize| BITS[bank].load(Ordering::Acquire));
    let gpio = GPIO::regs();
    gpio.out_w1tc().write(|w| unsafe { w.bits(low) });
    gpio.out1_w1tc().write(|w| unsafe { w.bits(high) });
}
