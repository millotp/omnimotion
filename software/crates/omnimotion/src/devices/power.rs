use core::fmt;

/// R63 100 k / R64 10 k divider on VMOTOR.
pub const MOTOR_RATIO: i32 = 11;

const MOTOR_PRESENT_MV: i32 = 1_000;

/// 12-24 V board. The ceiling clears a 24 V supply at +5 % with the divider's
/// and ADC's error on top, and stays under the 28.9 V where D1 starts to
/// conduct and the TMC2209's 29 V operating limit.
pub const MOTOR_MIN_MV: i32 = 11_000;
pub const MOTOR_MAX_MV: i32 = 28_000;

/// Whether the board is running off bulk supply or USB alone. Inferred from
/// VMOTOR because the TPS2116 gives the buck priority, so a live VMOTOR means
/// the buck owns 5V_SYS. The mux's own ST pin only reaches a test point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerSource {
    /// USB, so the whole board has a 500 mA budget: no motors, no outputs.
    UsbOnly,
    Bulk,
    BulkOutOfRange,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rails {
    pub motor_mv: i32,
}

impl Rails {
    pub fn from_pin_mv(pin_mv: i32) -> Self {
        Self {
            motor_mv: (pin_mv * MOTOR_RATIO).max(0),
        }
    }

    pub fn source(self) -> PowerSource {
        if self.motor_mv < MOTOR_PRESENT_MV {
            PowerSource::UsbOnly
        } else if (MOTOR_MIN_MV..=MOTOR_MAX_MV).contains(&self.motor_mv) {
            PowerSource::Bulk
        } else {
            PowerSource::BulkOutOfRange
        }
    }
}

/// Consecutive out-of-window VMOTOR readings required before latching a supply
/// fault, so a single noisy ADC conversion does not drop a running job.
pub const SUPPLY_FAULT_SAMPLES: u8 = 3;

/// Debounces VMOTOR readings against [`PowerSource::Bulk`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SupplyMonitor {
    bad_samples: u8,
}

impl SupplyMonitor {
    pub const fn new() -> Self {
        Self { bad_samples: 0 }
    }

    pub fn reset(&mut self) {
        self.bad_samples = 0;
    }

    /// Records `rails` and reports whether the supply has read outside the bulk
    /// window for [`SUPPLY_FAULT_SAMPLES`] consecutive samples.
    pub fn sample(&mut self, rails: Rails) -> bool {
        if rails.source() == PowerSource::Bulk {
            self.bad_samples = 0;
            false
        } else {
            self.bad_samples = self.bad_samples.saturating_add(1);
            self.bad_samples >= SUPPLY_FAULT_SAMPLES
        }
    }
}

pub struct Volts(pub i32);

impl fmt::Display for Volts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{:02} V", self.0 / 1_000, self.0 % 1_000 / 10)
    }
}
