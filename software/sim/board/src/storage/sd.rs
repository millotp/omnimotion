//! The microSD card's files, held by the simulated world.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use super::card::{CardError, Listed};

pub struct SdSlot(());

impl SdSlot {
    #[doc(hidden)]
    pub fn simulated() -> Self {
        Self(())
    }
}

#[macro_export]
macro_rules! sd_slot {
    ($peripherals:ident) => {
        $crate::storage::sd::SdSlot::simulated()
    };
}

pub struct Card(());

type Files = BTreeMap<String, Vec<u8>>;

/// What `work` returns must not be allocated by it: the world's memory is not the firmware's.
fn with<R>(work: impl FnOnce(&mut Files) -> Result<R, CardError>) -> Result<R, CardError> {
    omnimotion_sim::with(|world| work(world.card.as_mut().ok_or(CardError::NoCard)?))
}

fn check(id: &str) -> Result<(), CardError> {
    let (name, extension) = id.split_once('.').unwrap_or((id, ""));
    let fits = (1..=8).contains(&name.len()) && extension.len() <= 3 && !extension.contains('.');
    if fits && id.is_ascii() {
        Ok(())
    } else {
        Err(CardError::BadName)
    }
}

impl Card {
    pub fn new(_slot: SdSlot) -> Self {
        Self(())
    }

    pub fn list(&mut self, extension: &str) -> Result<Vec<Listed>, CardError> {
        let caller = omnimotion_sim::heap::counting();
        with(|files| {
            Ok(omnimotion_sim::heap::run(caller, || {
                files
                    .iter()
                    .filter(|(id, _)| id.split_once('.').is_some_and(|(_, e)| e == extension))
                    .map(|(id, bytes)| Listed {
                        id: id.clone(),
                        name: None,
                        size: bytes.len() as u32,
                    })
                    .collect()
            }))
        })
    }

    pub fn read_at(
        &mut self,
        id: &str,
        offset: u32,
        buffer: &mut [u8],
    ) -> Result<(usize, u32), CardError> {
        check(id)?;
        with(|files| {
            let bytes = files.get(id).ok_or(CardError::NotFound)?;
            let left = bytes.get(offset as usize..).unwrap_or(&[]);
            let count = left.len().min(buffer.len());
            buffer[..count].copy_from_slice(&left[..count]);
            Ok((count, bytes.len() as u32))
        })
    }

    pub fn create(&mut self, id: &str) -> Result<(), CardError> {
        check(id)?;
        with(|files| {
            files.insert(id.into(), Vec::new());
            Ok(())
        })
    }

    pub fn append(&mut self, id: &str, bytes: &[u8]) -> Result<(), CardError> {
        with(|files| {
            let file = files.get_mut(id).ok_or(CardError::NotFound)?;
            file.extend_from_slice(bytes);
            Ok(())
        })
    }

    pub fn remove(&mut self, id: &str) -> Result<(), CardError> {
        with(|files| files.remove(id).map(drop).ok_or(CardError::NotFound))
    }
}
