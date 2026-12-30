//! Persistent storage in the ESP-IDF `nvs` partition.
//!
//! `esp-nvs` does the work. This wraps the parts every consumer would
//! otherwise repeat: locating the partition rather than hardcoding its offset,
//! and serialising flash access with the other partition handles.
//!
//! The NVS format caps keys and namespaces at 15 bytes and `esp-nvs` panics on
//! anything longer, so names are checked here and rejected as an error.
//!
//! NVS allocates while it walks its pages, so a global allocator has to exist
//! before [`Store::new`]. [`init_heap`] installs one for applications that do
//! not already have their own.

#[cfg(feature = "lite")]
pub mod card;
pub(crate) mod flash;
mod heap;
pub(crate) mod park;
#[cfg(feature = "lite")]
pub mod sd;

/// The step the last flash operation reached before a reset, for the boot log.
pub use flash::{last_step as last_flash_step, set_update_block};
pub use heap::{DEFAULT_HEAP, RECLAIMED_HEAP};
pub mod persistence;

extern crate alloc;

use alloc::vec;
use alloc::vec::Vec;

use esp_bootloader_esp_idf::partitions::{
    self, DataPartitionSubType, PartitionType, PARTITION_TABLE_MAX_LEN,
};
use esp_hal::peripherals::FLASH;
use esp_nvs::error::Error as NvsError;
use esp_nvs::{Key, Nvs};
use esp_storage::FlashStorage;
pub use omnimotion::machine::persistence::{names_fit, MAX_NAME_LEN};

/// The settings partition in `partitions.csv`. The web assets live in their own
/// `web` partition, so reflashing the UI never erases settings.
const PARTITION_LABEL: &str = "nvs";

/// Installs a global allocator. Call once, before [`Store::new`] or
/// [`crate::net::start`].
pub fn init_heap() {
    esp_alloc::heap_allocator!(#[esp_hal::ram(reclaimed)] size: RECLAIMED_HEAP);
    esp_alloc::heap_allocator!(size: DEFAULT_HEAP);
}

#[derive(Debug)]
pub enum StorageError {
    /// The partition table has no NVS data partition with the requested label.
    NoNvsPartition,
    /// A key or namespace was longer than [`MAX_NAME_LEN`].
    NameTooLong,
    /// Flash access stops the step ISR, so nothing is read or written while a
    /// move runs.
    Moving,
    PartitionTable(partitions::Error),
    Nvs(NvsError),
}

/// A handle on the NVS partition. One per board; `esp-nvs` keeps a page cache
/// that is expensive to rebuild, so hold onto it rather than reopening.
pub struct Store {
    nvs: Nvs<FlashStorage<'static>>,
}

impl Store {
    /// Finds the `nvs` partition in the table written by `espflash` and opens it.
    ///
    /// Writes park the other core for the duration of the erase, since it must
    /// not fetch from flash meanwhile. On the board's core that stalls the
    /// supervisor and the step ISR too, so every access is refused while a move
    /// runs.
    pub fn new(flash: FLASH<'static>) -> Result<Self, StorageError> {
        flash::exclusive(|| {
            let mut storage = park::storage(flash);
            let (offset, size) = nvs_partition(&mut storage, PARTITION_LABEL)?;
            Nvs::new(offset, size, storage).map_err(StorageError::Nvs)
        })
        .map(|nvs| Self { nvs })
    }

    /// Raw bytes, for content that is already encoded. Blobs may span pages and
    /// run to roughly 500 kB.
    pub fn write_blob(
        &mut self,
        namespace: &str,
        key: &str,
        bytes: &[u8],
    ) -> Result<(), StorageError> {
        let (namespace, key) = names(namespace, key)?;
        flash::between_moves(|| self.nvs.set(&namespace, &key, bytes))
            .ok_or(StorageError::Moving)?
            .map_err(StorageError::Nvs)
    }

    /// `Ok(None)` when nothing has been stored under this key yet.
    pub fn read_blob(
        &mut self,
        namespace: &str,
        key: &str,
    ) -> Result<Option<Vec<u8>>, StorageError> {
        let (namespace, key) = names(namespace, key)?;
        let read = flash::between_moves(|| self.nvs.get::<Vec<u8>>(&namespace, &key));
        match read.ok_or(StorageError::Moving)? {
            Ok(bytes) => Ok(Some(bytes)),
            Err(NvsError::KeyNotFound | NvsError::NamespaceNotFound) => Ok(None),
            Err(error) => Err(StorageError::Nvs(error)),
        }
    }
}

pub(crate) fn names(namespace: &str, key: &str) -> Result<(Key, Key), StorageError> {
    if !names_fit(namespace, key) {
        return Err(StorageError::NameTooLong);
    }
    Ok((Key::from_str(namespace), Key::from_str(key)))
}

/// Offset and size of the NVS partition labelled `label` in the table on `storage`.
pub(crate) fn nvs_partition(
    storage: &mut FlashStorage<'_>,
    label: &str,
) -> Result<(usize, usize), StorageError> {
    let mut buf = vec![0u8; PARTITION_TABLE_MAX_LEN];
    let table = partitions::read_partition_table(storage, &mut buf)
        .map_err(StorageError::PartitionTable)?;
    let entry = table
        .iter()
        .find(|entry| {
            entry.partition_type() == PartitionType::Data(DataPartitionSubType::Nvs)
                && entry.label_as_str() == label
        })
        .ok_or(StorageError::NoNvsPartition)?;
    Ok((entry.offset() as usize, entry.len() as usize))
}
