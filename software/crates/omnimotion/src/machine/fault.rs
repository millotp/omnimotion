/// What the board's fault supervisor latches, one bit each, so a set of them
/// travels as the `u32` the supervisor's `latched` returns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Fault {
    EStop = 1 << 0,
    Endstop = 1 << 1,
    Diag = 1 << 2,
    Underrun = 1 << 3,
    MotionEngine = 1 << 4,
    Driver = 1 << 5,
    /// VMOTOR left the motor-ready window for three consecutive readings with
    /// the outputs on. The TMC2209s run their logic off it, so they come back
    /// with power-on defaults (strapped microsteps, full current) and must be
    /// configured again before another step; `Board::enable` does that.
    Supply = 1 << 6,
}

impl Fault {
    const ALL: [Self; 7] = [
        Self::EStop,
        Self::Endstop,
        Self::Diag,
        Self::Underrun,
        Self::MotionEngine,
        Self::Driver,
        Self::Supply,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::EStop => "emergency stop",
            Self::Endstop => "limit switch",
            Self::Diag => "driver diagnostic",
            Self::Underrun => "step underrun",
            Self::MotionEngine => "motion engine",
            Self::Driver => "motor driver",
            Self::Supply => "motor supply lost",
        }
    }

    pub fn is_in(self, bits: u32) -> bool {
        bits & self as u32 != 0
    }

    /// The faults in `bits`, in declaration order.
    pub fn all_in(bits: u32) -> impl Iterator<Item = Self> {
        Self::ALL.into_iter().filter(move |fault| fault.is_in(bits))
    }

    pub fn names(bits: u32) -> impl Iterator<Item = &'static str> {
        Self::all_in(bits).map(Self::name)
    }
}
