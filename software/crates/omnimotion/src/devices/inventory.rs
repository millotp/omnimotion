//! Startup survey of a board that is only ever partly populated.

use core::fmt;

use crate::devices::power::{PowerSource, Rails, Volts};
use crate::devices::tmc2209::VERSION;
use crate::AXES;

/// What one of the driver sockets had to say over the shared UART.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DriverPresence {
    /// Replied with the 0x21 a TMC2209 reports in `IOIN.version`.
    Responding,
    Mismatched(u8),
    /// No reply: either the driver is not fitted or VMOTOR is down, which the
    /// UART alone cannot tell apart.
    Missing,
}

impl DriverPresence {
    /// From the version a socket replied with, `None` for no reply.
    pub fn of(version: Option<u8>) -> Self {
        match version {
            Some(VERSION) => Self::Responding,
            Some(version) => Self::Mismatched(version),
            None => Self::Missing,
        }
    }
}

/// Everything the board could work out about itself at startup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Inventory {
    /// The address a display answered on, since SSD1306 modules strap either.
    pub oled: Option<u8>,
    pub rails: Rails,
    pub estop_closed: bool,
    pub drivers: [DriverPresence; AXES],
}

impl Inventory {
    pub fn source(&self) -> PowerSource {
        self.rails.source()
    }

    pub fn drivers_responding(&self) -> usize {
        self.responding_axes().count_ones() as usize
    }

    pub fn responding_axes(&self) -> u8 {
        self.drivers
            .iter()
            .enumerate()
            .fold(0, |mask, (axis, driver)| {
                mask | u8::from(*driver == DriverPresence::Responding) << axis
            })
    }

    pub fn can_run_motors(&self) -> bool {
        self.rails.source() == PowerSource::Bulk && self.estop_closed
    }
}

impl fmt::Display for DriverPresence {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Responding => f.write_str("tmc2209"),
            Self::Mismatched(version) => write!(f, "version {version:#04x}"),
            Self::Missing => f.write_str("silent"),
        }
    }
}

impl fmt::Display for Inventory {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "board inventory")?;

        write!(f, "  power      ")?;
        match self.rails.source() {
            PowerSource::UsbOnly => writeln!(f, "USB only, no VMOTOR")?,
            PowerSource::Bulk => writeln!(f, "bulk {}", Volts(self.rails.motor_mv))?,
            PowerSource::BulkOutOfRange => writeln!(
                f,
                "bulk {} outside motor-ready window",
                Volts(self.rails.motor_mv)
            )?,
        }

        let estop = if self.estop_closed { "closed" } else { "open" };
        writeln!(f, "  e-stop     {estop}")?;

        match self.oled {
            Some(address) => writeln!(f, "  oled       {address:#04x} responding")?,
            None => writeln!(f, "  oled       not fitted")?,
        }

        write!(f, "  drivers    ")?;
        for (axis, driver) in self.drivers.iter().enumerate() {
            if axis > 0 {
                write!(f, ", ")?;
            }
            write!(f, "M{axis} {driver}")?;
        }
        writeln!(f)
    }
}
