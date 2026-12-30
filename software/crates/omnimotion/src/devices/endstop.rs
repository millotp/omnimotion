use crate::AXES;

/// One bit per connector: bit n is endstop En, and E0-E5 are J11-J16. The Lite
/// has none.
pub const ENDSTOPS: usize = if cfg!(feature = "lite") { 0 } else { 6 };

/// What is wired to a connector. Both sensor types idle high through the 10 k
/// pull-up and pull low when they mean something, so only the settling time
/// differs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndstopKind {
    /// Not fitted. Never reports triggered, whatever the pin reads.
    Unused,
    /// Dry contact between pin 3 (SIG) and pin 2 (GND).
    Switch,
    /// 3.3 V open-drain hall sensor, powered from pin 1.
    Hall,
}

/// What it means when a connector triggers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndstopRole {
    /// A hard limit at one end of an axis: latches `Fault::Endstop` and
    /// disarms, and while it is triggered the axis only moves away from it.
    Limit { axis: usize, end: TravelEnd },
    /// A datum the machine deliberately drives into. Debounced and readable,
    /// but never raises a fault, so a job may cross it as often as it likes.
    Reference,
}

/// The end of its travel an axis reaches moving in the negative (`Min`) or the
/// positive (`Max`) direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TravelEnd {
    Min,
    Max,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EndstopConfig {
    pub kind: EndstopKind,
    pub role: EndstopRole,
    /// True when a low input means triggered. False inverts it, so
    /// normally-closed wiring trips when the cable is cut.
    pub active_low: bool,
}

impl EndstopConfig {
    pub const UNUSED: Self = Self {
        kind: EndstopKind::Unused,
        role: EndstopRole::Reference,
        active_low: true,
    };

    pub const SWITCH_REFERENCE: Self = Self {
        kind: EndstopKind::Switch,
        ..Self::UNUSED
    };

    pub const HALL_REFERENCE: Self = Self {
        kind: EndstopKind::Hall,
        ..Self::UNUSED
    };

    pub const fn switch_limit(axis: usize, end: TravelEnd) -> Self {
        Self::SWITCH_REFERENCE.as_limit(axis, end)
    }

    pub const fn hall_limit(axis: usize, end: TravelEnd) -> Self {
        Self::HALL_REFERENCE.as_limit(axis, end)
    }

    const fn as_limit(self, axis: usize, end: TravelEnd) -> Self {
        assert!(axis < AXES, "a limit belongs to one of the board's axes");
        Self {
            role: EndstopRole::Limit { axis, end },
            ..self
        }
    }

    /// A contact bounces for a few milliseconds; a hall output is solid state
    /// and the 100 us input RC has already settled it.
    fn samples(self) -> u8 {
        match self.kind {
            EndstopKind::Unused => u8::MAX,
            EndstopKind::Switch => 3,
            EndstopKind::Hall => 1,
        }
    }
}

/// The fitted endstops that `inputs` (bit n is the level of En) read as
/// triggered, undebounced.
pub fn triggered(config: &[EndstopConfig; ENDSTOPS], inputs: u8) -> u8 {
    let mut mask = 0;
    for (endstop, config) in config.iter().enumerate() {
        if config.kind == EndstopKind::Unused {
            continue;
        }
        let low = inputs & (1 << endstop) == 0;
        if low == config.active_low {
            mask |= 1 << endstop;
        }
    }
    mask
}

/// The first limit triggered in `inputs` that a move of `delta` steps would
/// push further into.
pub fn limit_against(
    config: &[EndstopConfig; ENDSTOPS],
    inputs: u8,
    delta: &[i64; AXES],
) -> Option<usize> {
    let triggered = triggered(config, inputs);
    (0..ENDSTOPS).find(|&endstop| {
        triggered & (1 << endstop) != 0
            && match config[endstop].role {
                EndstopRole::Limit { axis, end } => match end {
                    TravelEnd::Min => delta[axis] < 0,
                    TravelEnd::Max => delta[axis] > 0,
                },
                EndstopRole::Reference => false,
            }
    })
}

/// Debounces the six endstop inputs against their configured sensor types.
pub struct EndstopBank {
    config: [EndstopConfig; ENDSTOPS],
    agreed: [u8; ENDSTOPS],
    ignored: u8,
}

impl EndstopBank {
    pub fn new(config: [EndstopConfig; ENDSTOPS]) -> Self {
        Self {
            config,
            agreed: [0; ENDSTOPS],
            ignored: 0,
        }
    }

    pub fn config(&self, endstop: usize) -> Option<EndstopConfig> {
        self.config.get(endstop).copied()
    }

    /// Bits for the fitted limits. Intersect with a `sample` result to separate
    /// faults from datums a job is expected to hit.
    pub fn limits(&self) -> u8 {
        let mut mask = 0;
        for (endstop, config) in self.config.iter().enumerate() {
            if config.kind != EndstopKind::Unused
                && matches!(config.role, EndstopRole::Limit { .. })
            {
                mask |= 1 << endstop;
            }
        }
        mask
    }

    pub fn triggered_now(&self, inputs: u8) -> u8 {
        triggered(&self.config, inputs)
    }

    /// Leaves the endstops in `mask` out of `faulting` until each has released
    /// once, so an axis can be driven off the limit it is parked on.
    pub fn ignore_until_released(&mut self, mask: u8) {
        self.ignored = mask;
    }

    /// Feeds one raw sample of the six inputs and returns the endstops that
    /// have been triggered for their configured number of samples.
    pub fn sample(&mut self, inputs: u8) -> u8 {
        let now = self.triggered_now(inputs);
        self.ignored &= now;
        let mut confirmed = 0;

        for endstop in 0..ENDSTOPS {
            let bit = 1 << endstop;
            if now & bit == 0 {
                self.agreed[endstop] = 0;
                continue;
            }
            self.agreed[endstop] = self.agreed[endstop].saturating_add(1);
            if self.agreed[endstop] >= self.config[endstop].samples() {
                confirmed |= bit;
            }
        }

        confirmed
    }

    /// The limits among `confirmed`, as `sample` returned it, that are a fault.
    pub fn faulting(&self, confirmed: u8) -> u8 {
        confirmed & self.limits() & !self.ignored
    }

    /// True while a level is part way through its debounce, which is when the
    /// caller must keep polling instead of waiting for the next interrupt.
    pub fn settling(&self) -> bool {
        self.agreed.iter().any(|&agreed| agreed > 0)
    }

    pub fn reset(&mut self) {
        self.agreed = [0; ENDSTOPS];
    }
}
