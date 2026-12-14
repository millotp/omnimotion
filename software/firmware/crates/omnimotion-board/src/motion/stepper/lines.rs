//! The STEP and DIR pins, as the GPIO bits the step ISR writes.

use esp_hal::gpio::{AnyPin, Level, Output, OutputConfig, Pin};
use esp_hal::peripherals::GPIO;
use omnimotion::{AxisMask, AXES};

use super::{aborting, Stepper, PULSE_HOLD_CYCLES};

/// One GPIO bit per axis, so a tick drives every axis with a single register
/// write and all three step edges land on the same cycle.
pub(super) struct Bits {
    pub(super) step: [u32; AXES],
    pub(super) dir: [u32; AXES],
    pub(super) dir_all: u32,
    /// Held only to keep the pins as outputs; the ISR writes the registers.
    _step: [Output<'static>; AXES],
    _dir: [Output<'static>; AXES],
}

impl Bits {
    pub(super) fn new(step: [AnyPin<'static>; AXES], dir: [AnyPin<'static>; AXES]) -> Self {
        let step_bits = core::array::from_fn(|axis| bit(&step[axis]));
        let dir_bits: [u32; AXES] = core::array::from_fn(|axis| bit(&dir[axis]));
        let config = OutputConfig::default();

        Self {
            step: step_bits,
            dir: dir_bits,
            dir_all: dir_bits.iter().fold(0, |all, bit| all | bit),
            _step: step.map(|pin| Output::new(pin, Level::Low, config)),
            _dir: dir.map(|pin| Output::new(pin, Level::Low, config)),
        }
    }

    #[inline(always)]
    pub(super) fn mask(bits: &[u32; AXES], axes: AxisMask) -> u32 {
        let mut mask = 0;
        for (axis, bit) in bits.iter().enumerate() {
            if axes & (1 << axis) != 0 {
                mask |= bit;
            }
        }
        mask
    }
}

fn bit(pin: &AnyPin<'static>) -> u32 {
    let number = pin.number();
    // Every step and dir pin on this board is GPIO4-9, which keeps the ISR to
    // the low bank and therefore to one register.
    assert!(number < 32, "GPIO{number} is outside the low bank");
    1 << number
}

/// `w1ts`/`w1tc` only act on the bits written, so these never disturb a pin the
/// rest of the firmware owns.
#[inline(always)]
pub(super) fn set(mask: u32) {
    if mask != 0 {
        GPIO::regs().out_w1ts().write(|w| unsafe { w.bits(mask) });
    }
}

#[inline(always)]
pub(super) fn clear(mask: u32) {
    if mask != 0 {
        GPIO::regs().out_w1tc().write(|w| unsafe { w.bits(mask) });
    }
}

#[inline(always)]
pub(super) fn hold_pulse() {
    use esp_hal::xtensa_lx::timer::get_cycle_count;
    let start = get_cycle_count();
    while get_cycle_count().wrapping_sub(start) < PULSE_HOLD_CYCLES {}
}

/// One axis's STEP and DIR, driven directly for a wiring check. Both go back to
/// their previous levels on drop, because the ISR assumes DIR still holds the
/// level it last wrote.
pub(crate) struct HeldLines<'a> {
    _stepper: &'a mut Stepper,
    #[cfg(feature = "virtual-hardware")]
    axis: usize,
    step: u32,
    dir: u32,
    saved: u32,
}

impl HeldLines<'_> {
    pub(crate) fn drive(&mut self, step: bool, dir: bool) {
        let high = if step { self.step } else { 0 } | if dir { self.dir } else { 0 };
        set(high);
        clear((self.step | self.dir) & !high);
        #[cfg(feature = "virtual-hardware")]
        crate::virtual_hardware::set_lines(self.axis, step, dir);
    }
}

impl Drop for HeldLines<'_> {
    fn drop(&mut self) {
        let lines = self.step | self.dir;
        set(self.saved & lines);
        clear(lines & !self.saved);
        #[cfg(feature = "virtual-hardware")]
        crate::virtual_hardware::set_lines(
            self.axis,
            self.saved & self.step != 0,
            self.saved & self.dir != 0,
        );
    }
}

impl Stepper {
    /// `None` unless the queue is drained and no abort is pending, so the ISR
    /// never writes these pins while they are held.
    pub(crate) fn hold_lines(&mut self, axis: usize) -> Option<HeldLines<'_>> {
        if axis >= AXES || !self.drained() || aborting() {
            return None;
        }
        let (step, dir) = (self.step_bits[axis], self.dir_bits[axis]);
        let saved = GPIO::regs().out().read().bits() & (step | dir);
        Some(HeldLines {
            _stepper: self,
            #[cfg(feature = "virtual-hardware")]
            axis,
            step,
            dir,
            saved,
        })
    }
}
