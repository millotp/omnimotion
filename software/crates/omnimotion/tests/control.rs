use embassy_sync::blocking_mutex::raw::NoopRawMutex;
use omnimotion::{
    AbortState, CommandCompletion, CommandError, ControlPlane, JobProgress, LifecycleState,
    MachineCommand, RequestId, StandardCommand, StatusSnapshot, SubmitError, KEPT_COMPLETIONS,
};

type TestPlane = ControlPlane<NoopRawMutex, u16, 2>;

#[test]
fn command_capacity_and_request_ids_are_explicit() {
    let plane = TestPlane::new(StatusSnapshot::default());
    let (client, machine) = plane.split();

    let first = client
        .submit(MachineCommand::Standard(StandardCommand::Pause))
        .unwrap();
    let second = client.submit(MachineCommand::Application(7)).unwrap();
    assert_eq!(
        client.submit(MachineCommand::Standard(StandardCommand::Resume)),
        Err(SubmitError::QueueFull)
    );
    assert_ne!(first, second);
    assert_eq!(machine.try_next().unwrap().id, first);
    assert_eq!(machine.try_next().unwrap().id, second);
    assert!(machine.try_next().is_none());
}

#[test]
fn a_stop_passes_a_full_queue_and_cancels_what_came_before_it() {
    let plane = TestPlane::new(StatusSnapshot::default());
    let (client, machine) = plane.split();
    let submit = |command| client.submit(command).unwrap();

    let before = [1, 2].map(|jog| submit(MachineCommand::Application(jog)));
    let stop = submit(MachineCommand::Standard(StandardCommand::Stop));

    let first = machine.try_next().unwrap();
    assert_eq!((first.id, first.cancelled), (stop, false));
    for id in before {
        let request = pollster::block_on(machine.next());
        assert_eq!((request.id, request.cancelled), (id, true));
    }

    let after = submit(MachineCommand::Application(3));
    let request = machine.try_next().unwrap();
    assert_eq!((request.id, request.cancelled), (after, false));
}

#[test]
fn completions_are_collected_by_request_id_once() {
    let plane = TestPlane::new(StatusSnapshot::default());
    let (client, machine) = plane.split();
    let old = client
        .submit(MachineCommand::Standard(StandardCommand::Pause))
        .unwrap();
    let current = client
        .submit(MachineCommand::Standard(StandardCommand::Stop))
        .unwrap();
    machine.try_next();
    machine.try_next();

    machine.complete(CommandCompletion {
        id: old,
        result: Ok(()),
        reason: None,
    });
    let refused = CommandCompletion {
        id: current,
        result: Err(CommandError::InvalidState),
        reason: Some("the guide may be outside the nails"),
    };
    machine.complete(refused);

    assert_eq!(client.take_completion(current), Some(refused));
    assert_eq!(client.take_completion(current), None);
    assert_eq!(client.take_completion(old).unwrap().result, Ok(()));
}

#[test]
fn the_oldest_completion_gives_way() {
    let plane = TestPlane::new(StatusSnapshot::default());
    let (client, machine) = plane.split();
    let complete = |id| {
        machine.complete(CommandCompletion {
            id: RequestId(id),
            result: Ok(()),
            reason: None,
        })
    };
    for id in 0..=KEPT_COMPLETIONS as u32 {
        complete(id);
    }
    assert_eq!(client.take_completion(RequestId(0)), None);
    assert!(client.take_completion(RequestId(1)).is_some());
    assert!(client
        .take_completion(RequestId(KEPT_COMPLETIONS as u32))
        .is_some());
}

#[test]
fn status_is_published_as_one_coherent_value() {
    let plane = TestPlane::new(StatusSnapshot::default());
    let (client, machine) = plane.split();
    let snapshot = StatusSnapshot {
        lifecycle: LifecycleState::Running,
        raw_position: [10, -20, 30],
        origin: [5, 0, 0],
        available_axes: 0b011,
        homed_axes: 0b001,
        drivers_enabled: true,
        active_request: Some(RequestId(42)),
        abort: AbortState::default(),
        latched_fault: None,
        job: Some(JobProgress {
            completed: 4,
            total: 10,
        }),
    };
    machine.publish(snapshot);

    assert_eq!(client.status(), snapshot);
}

#[test]
fn handles_copy_even_when_the_mutex_and_command_types_do_not() {
    struct NotCopy;
    let plane = ControlPlane::<NoopRawMutex, NotCopy, 2>::new(StatusSnapshot::default());
    let (client, machine) = plane.split();
    let (other_client, other_machine) = (client, machine);

    client.submit(MachineCommand::Application(NotCopy)).unwrap();
    other_client
        .submit(MachineCommand::Application(NotCopy))
        .unwrap();
    assert!(machine.try_next().is_some());
    assert!(other_machine.try_next().is_some());
}
