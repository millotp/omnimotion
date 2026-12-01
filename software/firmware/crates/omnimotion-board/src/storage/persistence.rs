extern crate alloc;

use alloc::vec;
use alloc::vec::Vec;
use core::fmt::Write as _;

use heapless::String;
use omnimotion::{
    encoded_len, latest_slot, plan_write, seal_record, select_latest, EncodeError, Lifecycle,
    LoadError, RecordKind, RecordMeta, Slot, SlotSummary, WriteRefusal,
};
use serde::de::DeserializeOwned;
use serde::Serialize;

use crate::motion::Motion;
use crate::storage::{StorageError, Store, MAX_NAME_LEN};

#[derive(Debug)]
pub enum PersistenceError {
    Storage(StorageError),
    Record(LoadError),
    Encode(EncodeError),
    WriteRefused(WriteRefusal),
    PayloadEncode,
    PayloadDecode,
}

impl From<StorageError> for PersistenceError {
    fn from(error: StorageError) -> Self {
        Self::Storage(error)
    }
}

impl From<LoadError> for PersistenceError {
    fn from(error: LoadError) -> Self {
        Self::Record(error)
    }
}

impl From<EncodeError> for PersistenceError {
    fn from(error: EncodeError) -> Self {
        Self::Encode(error)
    }
}

#[derive(Debug)]
pub struct StoredRecord<T> {
    pub meta: RecordMeta,
    pub value: T,
}

#[derive(Clone, Copy, Debug)]
pub struct RecordSpec<'a> {
    pub namespace: &'a str,
    pub base_key: &'a str,
    pub kind: RecordKind,
    pub schema_version: u16,
}

/// Versioned, two-slot records over the board's NVS store. A record may be a
/// large share of the heap (a long job's sequence), so no more than one stored
/// copy is held at a time.
pub struct TransactionalStore {
    store: Store,
}

impl TransactionalStore {
    pub fn new(store: Store) -> Self {
        Self { store }
    }

    /// The latest record's payload. When the older slot was read last, the
    /// latest is read again rather than kept while the other is read.
    pub fn load_bytes(
        &mut self,
        spec: RecordSpec<'_>,
    ) -> Result<StoredRecord<Vec<u8>>, PersistenceError> {
        let [key_a, key_b] = slot_keys(spec.base_key)?;
        let slot_a = self.summarise(spec, &key_a)?;
        let slot_b = self.store.read_blob(spec.namespace, &key_b)?;
        let (slot, _) = latest_slot(slot_a, SlotSummary::of(slot_b.as_deref()), spec.kind)?;
        let bytes = match slot {
            Slot::B => slot_b,
            Slot::A => {
                drop(slot_b);
                self.store.read_blob(spec.namespace, &key_a)?
            }
        }
        .ok_or(LoadError::Missing)?;
        let selected = select_latest(Some(&bytes), None, spec.kind, spec.schema_version)?;
        let meta = selected.record.meta;
        let mut payload = bytes;
        payload.drain(..encoded_len(0).expect("an empty payload fits"));
        Ok(StoredRecord {
            meta,
            value: payload,
        })
    }

    pub fn save_bytes(
        &mut self,
        motion: &Motion,
        lifecycle: &Lifecycle,
        spec: RecordSpec<'_>,
        payload: &[u8],
    ) -> Result<RecordMeta, PersistenceError> {
        let len = encoded_len(payload.len()).ok_or(EncodeError::PayloadTooLarge)?;
        let mut record = vec![0; len];
        record[len - payload.len()..].copy_from_slice(payload);
        self.save_record(motion, lifecycle, spec, &mut record)
    }

    pub fn load<T: DeserializeOwned>(
        &mut self,
        spec: RecordSpec<'_>,
    ) -> Result<StoredRecord<T>, PersistenceError> {
        let stored = self.load_bytes(spec)?;
        let value =
            postcard::from_bytes(&stored.value).map_err(|_| PersistenceError::PayloadDecode)?;
        Ok(StoredRecord {
            meta: stored.meta,
            value,
        })
    }

    /// Serialises `value` straight after the room for the record's header.
    pub fn save<T: Serialize + ?Sized>(
        &mut self,
        motion: &Motion,
        lifecycle: &Lifecycle,
        spec: RecordSpec<'_>,
        value: &T,
    ) -> Result<RecordMeta, PersistenceError> {
        let header = vec![0; encoded_len(0).expect("an empty payload fits")];
        let mut record =
            postcard::to_extend(value, header).map_err(|_| PersistenceError::PayloadEncode)?;
        self.save_record(motion, lifecycle, spec, &mut record)
    }

    pub fn into_inner(self) -> Store {
        self.store
    }

    /// Writes `record`, a payload behind room for its header, to the slot not
    /// holding the latest record.
    fn save_record(
        &mut self,
        motion: &Motion,
        lifecycle: &Lifecycle,
        spec: RecordSpec<'_>,
        record: &mut [u8],
    ) -> Result<RecordMeta, PersistenceError> {
        motion
            .persistence_gate(lifecycle)
            .check()
            .map_err(PersistenceError::WriteRefused)?;
        let [key_a, key_b] = slot_keys(spec.base_key)?;
        let slot_a = self.summarise(spec, &key_a)?;
        let slot_b = self.summarise(spec, &key_b)?;
        let pending = plan_write(slot_a, slot_b, spec.kind, spec.schema_version)?;
        let meta = RecordMeta {
            kind: spec.kind,
            schema_version: spec.schema_version,
            generation: pending.generation,
        };
        seal_record(meta, record)?;
        let key = match pending.slot {
            Slot::A => &key_a,
            Slot::B => &key_b,
        };
        self.store.write_blob(spec.namespace, key, record)?;
        Ok(meta)
    }

    /// What the slot under `key` holds, read and dropped.
    fn summarise(
        &mut self,
        spec: RecordSpec<'_>,
        key: &str,
    ) -> Result<SlotSummary, PersistenceError> {
        let bytes = self.store.read_blob(spec.namespace, key)?;
        Ok(SlotSummary::of(bytes.as_deref()))
    }
}

type SlotKey = String<MAX_NAME_LEN>;

fn slot_keys(base: &str) -> Result<[SlotKey; 2], StorageError> {
    if base.len() + 1 > MAX_NAME_LEN {
        return Err(StorageError::NameTooLong);
    }
    let mut a = String::new();
    let mut b = String::new();
    write!(&mut a, "{base}0").map_err(|_| StorageError::NameTooLong)?;
    write!(&mut b, "{base}1").map_err(|_| StorageError::NameTooLong)?;
    Ok([a, b])
}
