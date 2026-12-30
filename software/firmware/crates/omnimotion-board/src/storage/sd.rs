//! The Lite's microSD slot (J6), wired for SPI, and the files in the top folder
//! of its card.

extern crate alloc;

use alloc::string::ToString;
use alloc::vec::Vec;

use embedded_hal_bus::spi::ExclusiveDevice;
use embedded_sdmmc::{
    Directory, Error, LfnBuffer, Mode, SdCard, SdCardError, TimeSource, Timestamp, VolumeIdx,
    VolumeManager,
};
use esp_hal::delay::Delay;
use esp_hal::gpio::{AnyPin, Level, Output, OutputConfig};
use esp_hal::peripherals::SPI2;
use esp_hal::spi::master::{Config, Spi};
use esp_hal::time::Rate;
use esp_hal::Blocking;

use crate::storage::card::{CardError, Listed};

/// The fastest clock the SD specification allows until a card is initialised.
const INIT_HZ: u32 = 400_000;
/// Every card takes 25 MHz; the slot's traces are short.
const RUN_HZ: u32 = 20_000_000;

pub struct SdSlot {
    spi: Spi<'static, Blocking>,
    /// Active low, and high from the start.
    cs: Output<'static>,
}

impl SdSlot {
    /// Called by [`crate::sd_slot!`], which ties every pin to the copper.
    #[doc(hidden)]
    pub fn new(
        spi: SPI2<'static>,
        miso: AnyPin<'static>,
        sck: AnyPin<'static>,
        mosi: AnyPin<'static>,
        cs: AnyPin<'static>,
    ) -> Self {
        Self {
            spi: Spi::new(
                spi,
                Config::default().with_frequency(Rate::from_hz(INIT_HZ)),
            )
            .expect("SPI2")
            .with_miso(miso)
            .with_sck(sck)
            .with_mosi(mosi),
            cs: Output::new(cs, Level::High, OutputConfig::default()),
        }
    }
}

type Device = ExclusiveDevice<Spi<'static, Blocking>, Output<'static>, Delay>;
type Sd = SdCard<Device, Delay>;
type Root<'a> = Directory<'a, Sd, NoClock, 4, 4, 1>;

/// The files are not dated.
struct NoClock;

impl TimeSource for NoClock {
    fn get_timestamp(&self) -> Timestamp {
        Timestamp::from_fat(0x21, 0)
    }
}

/// The card in the slot. Each call opens what it needs and closes it, so the
/// card may be taken out and changed between two. A call blocks for some
/// milliseconds, and for about a second when there is no card: make them from
/// the application's core, not the one that moves the motors.
pub struct Card {
    manager: VolumeManager<Sd, NoClock>,
    /// The card answered, and the clock is at its full speed.
    started: bool,
}

impl Card {
    pub fn new(slot: SdSlot) -> Self {
        let device = ExclusiveDevice::new(slot.spi, slot.cs, Delay::new())
            .expect("the select pin cannot fail");
        Self {
            manager: VolumeManager::new(SdCard::new(device, Delay::new()), NoClock),
            started: false,
        }
    }

    /// The files whose names end in `extension`, three capitals.
    pub fn list(&mut self, extension: &str) -> Result<Vec<Listed>, CardError> {
        self.again_if_changed(|root| {
            let mut files = Vec::new();
            let mut storage = [0; 256];
            let mut long = LfnBuffer::new(&mut storage);
            root.iterate_dir_lfn(&mut long, |entry, name| {
                let hidden = entry.attributes.is_hidden() || name.is_some_and(|n| n.starts_with('.'));
                let file = !entry.attributes.is_directory() && !entry.attributes.is_volume();
                if file && !hidden && entry.name.extension() == extension.as_bytes() {
                    files.push(Listed {
                        id: entry.name.to_string(),
                        name: name.map(Into::into),
                        size: entry.size,
                    });
                }
            })?;
            Ok(files)
        })
    }

    /// Fills `buffer` from `offset` on. Returns how much it read, 0 at the end,
    /// and the length of the file.
    pub fn read_at(
        &mut self,
        id: &str,
        offset: u32,
        buffer: &mut [u8],
    ) -> Result<(usize, u32), CardError> {
        self.again_if_changed(|root| {
            let file = root.open_file_in_dir(id, Mode::ReadOnly)?;
            let length = file.length();
            if offset >= length {
                return Ok((0, length));
            }
            file.seek_from_start(offset)?;
            Ok((file.read(buffer)?, length))
        })
    }

    /// Makes an empty file, in place of the one of that name.
    pub fn create(&mut self, id: &str) -> Result<(), CardError> {
        self.again_if_changed(|root| {
            root.open_file_in_dir(id, Mode::ReadWriteCreateOrTruncate)?
                .close()
        })
    }

    pub fn append(&mut self, id: &str, bytes: &[u8]) -> Result<(), CardError> {
        self.start()?;
        self.with_root(&mut |root| {
            let file = root.open_file_in_dir(id, Mode::ReadWriteAppend)?;
            file.write(bytes)?;
            file.close()
        })
    }

    pub fn remove(&mut self, id: &str) -> Result<(), CardError> {
        self.again_if_changed(|root| root.delete_file_in_dir(id))
    }

    /// Tries a second time with a card that was just put in.
    fn again_if_changed<R>(
        &mut self,
        mut work: impl FnMut(&Root) -> Result<R, Error<SdCardError>>,
    ) -> Result<R, CardError> {
        let was_started = self.started;
        self.start()?;
        match self.with_root(&mut work) {
            Err(_) if was_started && !self.started => {
                self.start()?;
                self.with_root(&mut work)
            }
            result => result,
        }
    }

    fn start(&mut self) -> Result<(), CardError> {
        if self.started {
            return Ok(());
        }
        let mut answer = Err(CardError::NoCard);
        // The closure can only return the clock's type.
        self.manager.device(|card| {
            answer = wake(card);
            NoClock
        });
        answer?;
        self.started = true;
        Ok(())
    }

    fn with_root<R>(
        &mut self,
        work: &mut impl FnMut(&Root) -> Result<R, Error<SdCardError>>,
    ) -> Result<R, CardError> {
        let mut opened = false;
        let result = self.manager.open_volume(VolumeIdx(0)).and_then(|volume| {
            let root = volume.open_root_dir()?;
            opened = true;
            work(&root)
        });
        result.map_err(|error| match error {
            Error::NotFound => CardError::NotFound,
            Error::FilenameError(_) => CardError::BadName,
            Error::DiskFull | Error::NotEnoughSpace => CardError::Full,
            Error::DeviceError(_) => {
                self.started = false;
                CardError::Failed
            }
            _ if !opened => CardError::NoFileSystem,
            _ => CardError::Failed,
        })
    }
}

fn wake(card: &Sd) -> Result<(), CardError> {
    card.mark_card_uninit();
    clock(card, INIT_HZ);
    // It takes commands after 74 clocks without being selected.
    card.spi(|device| device.bus_mut().write(&[0xFF; 10]))
        .map_err(|_| CardError::Failed)?;
    card.num_bytes().map_err(|_| CardError::NoCard)?;
    clock(card, RUN_HZ);
    Ok(())
}

fn clock(card: &Sd, hz: u32) {
    card.spi(|device| {
        device
            .bus_mut()
            .apply_config(&Config::default().with_frequency(Rate::from_hz(hz)))
            .expect("a clock the SPI can make");
    });
}

/// Moves the microSD slot's peripherals out of a local `Peripherals` binding,
/// before or after [`crate::split!`], and returns the [`SdSlot`]. It is apart
/// from the `Board` so that the card can be read from the application's core.
#[macro_export]
macro_rules! sd_slot {
    ($peripherals:ident) => {
        $crate::storage::sd::SdSlot::new(
            $peripherals.SPI2,
            $peripherals.GPIO38.into(),
            $peripherals.GPIO39.into(),
            $peripherals.GPIO40.into(),
            $peripherals.GPIO41.into(),
        )
    };
}
