//! Pin map, assigned in `crate::split`.
//!
//! GPIO33-37 never appear: 35/36/37 are the N16R8's octal PSRAM and 33/34 are
//! not bonded out on the WROOM-1. GPIO0 is the boot strap, GPIO19/20 are USB
//! and GPIO43/44 are the debug UART, so none of them are available either.
//! GPIO15, GPIO45 and GPIO46 are the only spare pins left on the full board.
//!
//! The Lite wires every signal it keeps to the same GPIO, so only the last
//! column says what it lacks. Its microSD slot takes E0-E3's pins: see
//! `storage::sd`.
//!
//! | Signal        | GPIO           | Lite |
//! |---------------|----------------|------|
//! | STEP 0-2      | 4, 5, 6        | M0, M1 |
//! | DIR 0-2       | 7, 8, 9        | M0, M1 |
//! | DIAG 0-2      | 10, 11, 12 (R57-R59 pull-downs) | M0, M1, no pull-downs |
//! | E0-E5         | 38, 39, 40, 41, 13, 14 | no |
//! | DRV_EN        | 21             | yes |
//! | TMC UART TX/RX| 16, 47         | yes |
//! | I2C SDA/SCL   | 17, 18         | no |
//! | VMON          | 1 (ADC1_CH0)   | yes |
//! | OUT1_EN       | 42             | no |
//! | OUT2_EN       | 2              | no |
//! | AIN           | 3 (ADC1_CH2)   | no |
//! | RGB_DATA      | 48 (status pixel D5, then J20) | yes, then J4 |

use esp_hal::gpio::AnyPin;
use esp_hal::peripherals::{ADC1, GPIO1, RMT, TIMG0, UART1};
#[cfg(not(feature = "lite"))]
use esp_hal::peripherals::{GPIO3, I2C0};
use omnimotion::{AXES, ENDSTOPS};

/// SSD1306 modules strap either address, so the survey tries both.
#[cfg(not(feature = "lite"))]
pub const OLED_ADDRESSES: [u8; 2] = [0x3C, 0x3D];

#[cfg(not(feature = "lite"))]
pub const I2C_HZ: u32 = 400_000;

/// Everything `Board::new` claims, bundled so it can be moved onto whichever
/// core runs the board. Built by [`crate::split!`], which ties every field to the copper.
pub struct BoardPins {
    #[cfg(not(feature = "lite"))]
    #[doc(hidden)]
    pub i2c0: I2C0<'static>,
    #[cfg(not(feature = "lite"))]
    #[doc(hidden)]
    pub sda: AnyPin<'static>,
    #[cfg(not(feature = "lite"))]
    #[doc(hidden)]
    pub scl: AnyPin<'static>,
    #[doc(hidden)]
    pub uart1: UART1<'static>,
    #[doc(hidden)]
    pub tx: AnyPin<'static>,
    #[doc(hidden)]
    pub rx: AnyPin<'static>,
    #[doc(hidden)]
    pub adc1: ADC1<'static>,
    #[doc(hidden)]
    pub vmon: GPIO1<'static>,
    #[cfg(not(feature = "lite"))]
    #[doc(hidden)]
    pub ain: GPIO3<'static>,
    #[doc(hidden)]
    pub timg0: TIMG0<'static>,
    #[doc(hidden)]
    pub step: [AnyPin<'static>; AXES],
    #[doc(hidden)]
    pub dir: [AnyPin<'static>; AXES],
    #[doc(hidden)]
    pub diag: [AnyPin<'static>; AXES],
    #[doc(hidden)]
    pub endstops: [AnyPin<'static>; ENDSTOPS],
    #[doc(hidden)]
    pub drv_en: AnyPin<'static>,
    #[cfg(not(feature = "lite"))]
    #[doc(hidden)]
    pub out1: AnyPin<'static>,
    #[cfg(not(feature = "lite"))]
    #[doc(hidden)]
    pub out2: AnyPin<'static>,
    #[doc(hidden)]
    pub rmt: RMT<'static>,
    #[doc(hidden)]
    pub rgb: AnyPin<'static>,
}

/// Moves the scheduler's and the board's peripherals out of a local
/// `Peripherals` binding, returning `(Rtos, BoardPins)`. Everything else stays
/// in the binding for the application: FLASH and WIFI. It is a macro because
/// only a local binding can be partially moved out of.
///
/// Splitting here rather than inside `Board::new` is what lets the board be
/// built on a core other than the one that ran `esp_hal::init`.
#[cfg(not(feature = "lite"))]
#[macro_export]
macro_rules! split {
    ($peripherals:ident) => {
        (
            $crate::Rtos {
                systimer: $peripherals.SYSTIMER,
                software_interrupt: $peripherals.SW_INTERRUPT,
                cpu_control: $peripherals.CPU_CTRL,
            },
            $crate::BoardPins {
                i2c0: $peripherals.I2C0,
                sda: $peripherals.GPIO17.into(),
                scl: $peripherals.GPIO18.into(),
                uart1: $peripherals.UART1,
                tx: $peripherals.GPIO16.into(),
                rx: $peripherals.GPIO47.into(),
                adc1: $peripherals.ADC1,
                vmon: $peripherals.GPIO1,
                ain: $peripherals.GPIO3,
                timg0: $peripherals.TIMG0,
                step: [
                    $peripherals.GPIO4.into(),
                    $peripherals.GPIO5.into(),
                    $peripherals.GPIO6.into(),
                ],
                dir: [
                    $peripherals.GPIO7.into(),
                    $peripherals.GPIO8.into(),
                    $peripherals.GPIO9.into(),
                ],
                diag: [
                    $peripherals.GPIO10.into(),
                    $peripherals.GPIO11.into(),
                    $peripherals.GPIO12.into(),
                ],
                endstops: [
                    $peripherals.GPIO38.into(),
                    $peripherals.GPIO39.into(),
                    $peripherals.GPIO40.into(),
                    $peripherals.GPIO41.into(),
                    $peripherals.GPIO13.into(),
                    $peripherals.GPIO14.into(),
                ],
                drv_en: $peripherals.GPIO21.into(),
                out1: $peripherals.GPIO42.into(),
                out2: $peripherals.GPIO2.into(),
                rmt: $peripherals.RMT,
                rgb: $peripherals.GPIO48.into(),
            },
        )
    };
}

/// As on the full board. The microSD slot's peripherals stay in the binding, for
/// [`crate::sd_slot!`].
#[cfg(feature = "lite")]
#[macro_export]
macro_rules! split {
    ($peripherals:ident) => {
        (
            $crate::Rtos {
                systimer: $peripherals.SYSTIMER,
                software_interrupt: $peripherals.SW_INTERRUPT,
                cpu_control: $peripherals.CPU_CTRL,
            },
            $crate::BoardPins {
                uart1: $peripherals.UART1,
                tx: $peripherals.GPIO16.into(),
                rx: $peripherals.GPIO47.into(),
                adc1: $peripherals.ADC1,
                vmon: $peripherals.GPIO1,
                timg0: $peripherals.TIMG0,
                step: [$peripherals.GPIO4.into(), $peripherals.GPIO5.into()],
                dir: [$peripherals.GPIO7.into(), $peripherals.GPIO8.into()],
                diag: [$peripherals.GPIO10.into(), $peripherals.GPIO11.into()],
                endstops: [],
                drv_en: $peripherals.GPIO21.into(),
                rmt: $peripherals.RMT,
                rgb: $peripherals.GPIO48.into(),
            },
        )
    };
}
