//! What the status pixel (D5) shows, as a colour for each moment.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// Up and idle: green, slowly fading in and out.
    Alive,
    /// The application has a job running: two short cyan pulses a second.
    Running,
    /// WiFi cannot connect: red, blinking once a second.
    Offline,
    /// A firmware or web image is arriving: blue, blinking fast.
    Updating,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const BLACK: Self = Self { r: 0, g: 0, b: 0 };
}

/// The WS2812B-V5 is 780 mcd green at full drive, far brighter than the rail
/// LEDs beside it.
pub const PEAK: u8 = 24;

pub const BREATH_MS: u64 = 3_000;
pub const BLINK_MS: u64 = 200;
pub const PULSE_MS: u64 = 1_000;

impl Status {
    /// An update outranks offline, which outranks a running job, which outranks idle.
    pub fn of(updating: bool, offline: bool, running: bool) -> Self {
        if updating {
            Self::Updating
        } else if offline {
            Self::Offline
        } else if running {
            Self::Running
        } else {
            Self::Alive
        }
    }

    pub fn colour(self, ms: u64) -> Rgb {
        match self {
            Self::Alive => Rgb {
                g: breath(ms),
                ..Rgb::default()
            },
            Self::Running => {
                let level = double_pulse(ms);
                Rgb {
                    r: 0,
                    g: level,
                    b: level,
                }
            }
            Self::Offline => Rgb {
                r: if ms % PULSE_MS < PULSE_MS / 2 {
                    PEAK
                } else {
                    0
                },
                ..Rgb::default()
            },
            Self::Updating => Rgb {
                b: if ms % BLINK_MS < BLINK_MS / 2 {
                    PEAK
                } else {
                    0
                },
                ..Rgb::default()
            },
        }
    }
}

/// A triangle wave, squared because the eye reads brightness roughly as its
/// square root: a linear ramp looks like it lingers near full.
fn breath(ms: u64) -> u8 {
    let half = BREATH_MS / 2;
    let phase = ms % BREATH_MS;
    let rise = if phase < half {
        phase
    } else {
        BREATH_MS - phase
    };
    (u64::from(PEAK) * rise * rise / (half * half)) as u8
}

fn double_pulse(ms: u64) -> u8 {
    match ms % PULSE_MS {
        0..100 | 200..300 => PEAK,
        _ => 0,
    }
}
