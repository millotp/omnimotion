#![no_std]

//! Run `FaultSupervisor` continuously; nothing else disables the drivers.

mod board;
mod boot;
pub mod control;
pub mod diag;
pub mod motion;
pub mod net;
#[cfg(not(feature = "lite"))]
mod outputs;
pub mod pins;
pub mod storage;
#[cfg(feature = "virtual-hardware")]
pub mod virtual_hardware;

pub use atomic_waker::AtomicWaker;
pub use board::{Board, Config, StartError, TmcBus, TmcDriver, TmcError};
pub use boot::{boot, boot_on_second_core, Rtos};
pub use omnimotion::devices::endstop::{
    EndstopConfig, EndstopKind, EndstopRole, TravelEnd, ENDSTOPS,
};
pub use omnimotion::devices::tmc2209;
pub use omnimotion::devices::tmc2209::{DriverConfig, MicroStepResolution};
pub use omnimotion::{steps_per_mm, AxisConfig, StepTiming, Travel, AXES};
#[cfg(not(feature = "lite"))]
pub use outputs::PowerOutput;
pub use pins::BoardPins;
pub use storage::set_update_block;
