use omnimotion::{JobProgress, Lifecycle, LifecycleError, LifecycleState, WriteGate};

fn persistence_allowed(job: &Lifecycle) -> bool {
    WriteGate {
        motion_drained: true,
        abort_pending: false,
        lifecycle: job.state(),
        safe_boundary: job.at_safe_boundary(),
    }
    .check()
    .is_ok()
}

#[test]
fn progress_advances_only_for_complete_operations() {
    let mut job = Lifecycle::default();
    assert!(persistence_allowed(&job));
    job.start(2).unwrap();
    assert_eq!(job.begin_operation(), Ok(0));
    assert_eq!(
        job.begin_operation(),
        Err(LifecycleError::InvalidTransition)
    );
    assert_eq!(
        job.progress(),
        Some(JobProgress {
            completed: 0,
            total: 2
        })
    );

    job.complete_operation().unwrap();
    assert_eq!(job.begin_operation(), Ok(1));
    job.complete_operation().unwrap();
    assert_eq!(job.state(), LifecycleState::Completed);
    assert_eq!(
        job.progress(),
        Some(JobProgress {
            completed: 2,
            total: 2
        })
    );

    job.reset_completed().unwrap();
    assert_eq!(job.state(), LifecycleState::Idle);
    assert_eq!(job.progress(), None);
    job.start(3).unwrap();
}

#[test]
fn pause_and_stop_report_whether_an_operation_needs_interrupting() {
    for interrupted in [false, true] {
        let mut job = Lifecycle::new();
        job.start(2).unwrap();
        if interrupted {
            job.begin_operation().unwrap();
        }
        assert_eq!(job.request_pause(), Ok(interrupted));
        assert_eq!(job.state(), LifecycleState::Pausing);
        if interrupted {
            assert_eq!(job.pause(), Err(LifecycleError::InvalidTransition));
            job.pause_interrupted().unwrap();
        } else {
            job.pause().unwrap();
        }
        assert_eq!(job.state(), LifecycleState::Paused);
        assert_eq!(job.progress().unwrap().completed, 0);
        assert!(persistence_allowed(&job));

        job.resume().unwrap();
        if interrupted {
            assert_eq!(job.begin_operation(), Ok(0));
        }
        assert_eq!(job.request_stop(), Ok(interrupted));
        job.stop_interrupted().unwrap();
        assert_eq!(job.state(), LifecycleState::Idle);
        assert_eq!(job.progress(), None);
    }
}

#[test]
fn faults_cannot_be_resumed_and_recovery_clears_progress() {
    let mut job = Lifecycle::new();
    job.start(2).unwrap();
    job.begin_operation().unwrap();
    job.fault();
    assert_eq!(job.state(), LifecycleState::Faulted);
    assert_eq!(job.resume(), Err(LifecycleError::InvalidTransition));
    assert!(!persistence_allowed(&job));

    job.recover_fault().unwrap();
    assert_eq!(job.state(), LifecycleState::Idle);
    assert_eq!(job.progress(), None);
}

#[test]
fn a_restored_job_runs_from_its_checkpoint() {
    let mut job = Lifecycle::new();
    let checkpoint = JobProgress {
        completed: 3,
        total: 5,
    };
    job.restore(checkpoint).unwrap();
    assert_eq!(job.state(), LifecycleState::Running);
    assert_eq!(job.progress(), Some(checkpoint));
    assert_eq!(job.begin_operation(), Ok(3));
    assert_eq!(
        job.restore(checkpoint),
        Err(LifecycleError::InvalidTransition)
    );

    let finished = JobProgress {
        completed: 5,
        total: 5,
    };
    assert_eq!(
        Lifecycle::new().restore(finished),
        Err(LifecycleError::InvalidProgress)
    );
}

#[test]
fn invalid_transitions_are_rejected() {
    let mut job = Lifecycle::new();
    assert_eq!(job.start(0), Err(LifecycleError::InvalidProgress));
    assert_eq!(job.resume(), Err(LifecycleError::InvalidTransition));
    assert_eq!(
        job.complete_operation(),
        Err(LifecycleError::InvalidTransition)
    );
    assert_eq!(
        job.stop_interrupted(),
        Err(LifecycleError::InvalidTransition)
    );
    assert_eq!(
        job.reset_completed(),
        Err(LifecycleError::InvalidTransition)
    );

    job.start(1).unwrap();
    assert_eq!(job.start(1), Err(LifecycleError::InvalidTransition));
    assert_eq!(
        job.pause_interrupted(),
        Err(LifecycleError::InvalidTransition)
    );
}
