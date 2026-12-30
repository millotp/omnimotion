use core::marker::PhantomData;

use crate::gpio::{AnyPin, Level};
use crate::peripherals::RMT;
use crate::time::Rate;

#[derive(Debug)]
pub struct ConfigError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PulseCode(u32);

impl PulseCode {
    pub const fn new(level1: Level, length1: u16, level2: Level, length2: u16) -> Self {
        Self(
            (level2 as u32) << 31 | (length2 as u32) << 16 | (level1 as u32) << 15 | length1 as u32,
        )
    }

    pub const fn end_marker() -> Self {
        Self(0)
    }
}

#[derive(Clone, Copy, Default)]
pub struct TxChannelConfig {
    _private: (),
}

impl TxChannelConfig {
    pub fn with_clk_divider(self, _divider: u8) -> Self {
        self
    }
    pub fn with_memsize(self, _blocks: u8) -> Self {
        self
    }
    pub fn with_idle_output(self, _enabled: bool) -> Self {
        self
    }
    pub fn with_idle_output_level(self, _level: Level) -> Self {
        self
    }
}

pub trait TxChannelCreator<'ch, Dm> {
    fn configure_tx(self, config: &TxChannelConfig) -> Result<Channel<'ch, Dm>, ConfigError>;
}

pub struct ChannelCreator<'ch, Dm> {
    _p: PhantomData<(&'ch mut (), Dm)>,
}

impl<'ch, Dm> TxChannelCreator<'ch, Dm> for ChannelCreator<'ch, Dm> {
    fn configure_tx(self, _config: &TxChannelConfig) -> Result<Channel<'ch, Dm>, ConfigError> {
        Ok(Channel { _p: PhantomData })
    }
}

/// Its frames set the world's pixels.
pub struct Channel<'ch, Dm> {
    _p: PhantomData<(&'ch mut (), Dm)>,
}

impl<'ch, Dm> Channel<'ch, Dm> {
    pub fn with_pin(self, _pin: impl Into<AnyPin<'ch>>) -> Self {
        self
    }
}

/// A one is high for more than half of its bit.
fn bit(code: &PulseCode) -> bool {
    code.0 & 0x7FFF > code.0 >> 16 & 0x7FFF
}

impl<'ch> Channel<'ch, crate::Blocking> {
    pub fn transmit(self, data: &[PulseCode]) -> Result<TxTransaction<'ch>, (Error, Self)> {
        let byte = |bits: &[PulseCode]| {
            bits.iter()
                .fold(0, |byte, code| byte << 1 | u8::from(bit(code)))
        };
        omnimotion_sim::with(|world| {
            for (i, pixel) in data.as_chunks::<24>().0.iter().enumerate() {
                let colour = [byte(&pixel[8..16]), byte(&pixel[..8]), byte(&pixel[16..])];
                if i == world.pixels.len() {
                    world.pixels.push(colour);
                } else {
                    world.pixels[i] = colour;
                }
            }
        });
        Ok(TxTransaction(self))
    }
}

pub struct TxTransaction<'ch>(Channel<'ch, crate::Blocking>);

impl<'ch> TxTransaction<'ch> {
    pub fn wait(
        self,
    ) -> Result<Channel<'ch, crate::Blocking>, (Error, Channel<'ch, crate::Blocking>)> {
        Ok(self.0)
    }
}

pub struct Rmt<'d, Dm> {
    pub channel0: ChannelCreator<'d, Dm>,
}

impl<'d> Rmt<'d, crate::Blocking> {
    pub fn new(_rmt: RMT<'d>, _frequency: Rate) -> Result<Self, ConfigError> {
        Ok(Self {
            channel0: ChannelCreator { _p: PhantomData },
        })
    }
}
