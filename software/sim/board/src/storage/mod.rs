//! The `nvs` partition, held by the simulated flash (it survives resets). The flash lock and the
//! transactional persistence layer are the production sources.

// Only the flash lock is used; the simulated NVS replaces the production flash leases.
#[allow(dead_code)]
#[path = "../../../../firmware/crates/omnimotion-board/src/storage/flash.rs"]
pub(crate) mod flash;

/// One host thread runs both cores, so neither ever has to be held.
pub(crate) mod park {
    pub(crate) fn with_other_core_held<R>(operation: impl FnOnce() -> R) -> R {
        operation()
    }
}

/// The step the last flash operation reached before a reset, for the boot log.
pub use flash::{last_step as last_flash_step, set_update_block};
#[cfg(feature = "lite")]
#[path = "../../../../firmware/crates/omnimotion-board/src/storage/card.rs"]
pub mod card;
#[path = "../../../../firmware/crates/omnimotion-board/src/storage/persistence.rs"]
pub mod persistence;
#[cfg(feature = "lite")]
pub mod sd;

use alloc::vec::Vec;

use esp_hal::peripherals::FLASH;
pub use omnimotion::machine::persistence::{names_fit, MAX_NAME_LEN};

/// The host's allocator is already in place.
pub fn init_heap() {}

#[derive(Debug)]
pub enum StorageError {
    NameTooLong,
    Moving,
}

pub struct Store(());

impl Store {
    pub fn new(_flash: FLASH<'static>) -> Result<Self, StorageError> {
        Ok(Self(()))
    }

    pub fn write_blob(
        &mut self,
        namespace: &str,
        key: &str,
        bytes: &[u8],
    ) -> Result<(), StorageError> {
        names(namespace, key)?;
        flash::between_moves(|| omnimotion_sim::hal::nvs_set(namespace, key, bytes))
            .ok_or(StorageError::Moving)
    }

    pub fn read_blob(
        &mut self,
        namespace: &str,
        key: &str,
    ) -> Result<Option<Vec<u8>>, StorageError> {
        names(namespace, key)?;
        flash::between_moves(|| omnimotion_sim::hal::nvs_get(namespace, key))
            .ok_or(StorageError::Moving)
    }
}

fn names(namespace: &str, key: &str) -> Result<(), StorageError> {
    if !names_fit(namespace, key) {
        return Err(StorageError::NameTooLong);
    }
    Ok(())
}
