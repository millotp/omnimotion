use omnimotion::{
    decode_record, encoded_len, latest_slot, plan_write, seal_record, EncodeError, LifecycleState,
    LoadError, PendingWrite, RecordKind, RecordMeta, Slot, SlotSummary, WriteGate, WriteRefusal,
};

fn record(kind: RecordKind, schema: u16, generation: u64, payload: &[u8]) -> Vec<u8> {
    let mut bytes = vec![0; encoded_len(0).unwrap()];
    bytes.extend_from_slice(payload);
    let meta = RecordMeta {
        kind,
        schema_version: schema,
        generation,
    };
    seal_record(meta, &mut bytes).unwrap();
    bytes
}

fn plan(a: Option<&[u8]>, b: Option<&[u8]>, schema: u16) -> Result<PendingWrite, LoadError> {
    plan_write(
        SlotSummary::of(a),
        SlotSummary::of(b),
        RecordKind::SETTINGS,
        schema,
    )
}

#[test]
fn a_sealed_record_round_trips() {
    let bytes = record(RecordKind::SETTINGS, 2, 7, b"settings");
    let decoded = decode_record(&bytes, RecordKind::SETTINGS, 2).unwrap();
    assert_eq!(decoded.meta.generation, 7);
    assert_eq!(decoded.payload, b"settings");

    let mut short = vec![0; encoded_len(0).unwrap() - 1];
    let meta = decoded.meta;
    assert_eq!(
        seal_record(meta, &mut short),
        Err(EncodeError::BufferTooSmall)
    );
}

#[test]
fn corrupt_wrong_kind_and_unsupported_records_are_told_apart() {
    let mut corrupt = record(RecordKind::SETTINGS, 1, 1, b"value");
    corrupt[23] ^= 0x80;
    assert_eq!(
        decode_record(&corrupt, RecordKind::SETTINGS, 1),
        Err(LoadError::Corrupt)
    );

    let checkpoint = record(RecordKind::CHECKPOINT, 1, 1, b"value");
    assert_eq!(
        decode_record(&checkpoint, RecordKind::SETTINGS, 1),
        Err(LoadError::WrongKind {
            found: RecordKind::CHECKPOINT,
            expected: RecordKind::SETTINGS
        })
    );

    let future = record(RecordKind::SETTINGS, 3, 1, b"value");
    assert_eq!(
        decode_record(&future, RecordKind::SETTINGS, 2),
        Err(LoadError::UnsupportedSchema {
            found: 3,
            supported: 2
        })
    );
}

#[test]
fn the_latest_complete_slot_is_read_and_the_other_is_written() {
    let old = record(RecordKind::SETTINGS, 1, 10, b"old");
    let new = record(RecordKind::SETTINGS, 1, 11, b"new");
    let torn = &new[..new.len() - 2];
    let latest = |a: Option<&[u8]>, b: Option<&[u8]>| {
        latest_slot(SlotSummary::of(a), SlotSummary::of(b), RecordKind::SETTINGS)
            .map(|(slot, meta)| (slot, meta.generation))
    };

    assert_eq!(latest(Some(&old), Some(&new)), Ok((Slot::B, 11)));
    assert_eq!(latest(None, Some(&new)), Ok((Slot::B, 11)));
    // A write torn by a reset leaves the previous generation in charge.
    assert_eq!(latest(Some(&old), Some(torn)), Ok((Slot::A, 10)));
    assert_eq!(latest(Some(torn), None), Err(LoadError::Corrupt));
    assert_eq!(latest(None, None), Err(LoadError::Missing));

    for (a, b, slot, generation) in [
        (Some(&old[..]), Some(&new[..]), Slot::A, 12),
        (Some(&old[..]), Some(torn), Slot::B, 11),
        (None, None, Slot::A, 1),
    ] {
        assert_eq!(plan(a, b, 1), Ok(PendingWrite { slot, generation }));
    }
}

#[test]
fn a_migration_replaces_an_older_schema_but_never_a_newer_one() {
    let v1 = record(RecordKind::SETTINGS, 1, 5, b"v1");
    assert_eq!(
        plan(Some(&v1), None, 2),
        Ok(PendingWrite {
            slot: Slot::B,
            generation: 6
        })
    );

    let v2 = record(RecordKind::SETTINGS, 2, 4, b"v2");
    assert_eq!(
        plan(Some(&v2), None, 1),
        Err(LoadError::UnsupportedSchema {
            found: 2,
            supported: 1
        })
    );
}

#[test]
fn generation_exhaustion_is_reported_instead_of_wrapping() {
    let latest = record(RecordKind::SETTINGS, 1, u64::MAX, b"value");
    assert_eq!(
        plan(Some(&latest), None, 1),
        Err(LoadError::GenerationExhausted)
    );
}

#[test]
fn write_gate_rejects_every_unsafe_condition() {
    let safe = WriteGate {
        motion_drained: true,
        abort_pending: false,
        lifecycle: LifecycleState::Paused,
        safe_boundary: true,
    };
    assert_eq!(safe.check(), Ok(()));
    for (unsafe_gate, refusal) in [
        (
            WriteGate {
                motion_drained: false,
                ..safe
            },
            WriteRefusal::MotionActive,
        ),
        (
            WriteGate {
                abort_pending: true,
                ..safe
            },
            WriteRefusal::AbortPending,
        ),
        (
            WriteGate {
                lifecycle: LifecycleState::Running,
                ..safe
            },
            WriteRefusal::UnsafeLifecycle,
        ),
        (
            WriteGate {
                safe_boundary: false,
                ..safe
            },
            WriteRefusal::UnsafeLifecycle,
        ),
    ] {
        assert_eq!(unsafe_gate.check(), Err(refusal));
    }
}
