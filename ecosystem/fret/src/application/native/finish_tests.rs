//! Production finalization with the real empty native port and executor, without a GPU or OS loop.

use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;

use fret_runtime::execution::FutureSpawner;
use fret_runtime::recovery::{
    RecoveryCheckpointStatus, RecoveryShutdownDisposition, RecoveryTarget,
};
use fret_runtime::{DispatchPriority, Dispatcher, RuntimeRestartReason};

struct CommittedRoot;

impl crate::View for CommittedRoot {
    fn render(&self, _: &mut crate::ViewCx<Self>) -> impl crate::IntoElement + use<> {
        crate::authoring::container()
    }
}

type CommittedWindows = crate::application::Window<CommittedRoot>;

fn execution() -> Execution {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .build()
        .unwrap();
    let wake = NativeEventLoopWake::default();
    Execution {
        dispatcher: TokioDispatcher::new(runtime.handle().clone(), wake.waker()),
        spawner: Arc::new(TokioSpawner::new(runtime.handle().clone())),
        runtime,
        wake,
    }
}

fn empty_lifecycle(execution: &Execution) -> Lifecycle {
    ApplicationLifecycleBootstrap::new_with_execution_ports(
        Port::new(),
        execution.dispatcher.clone(),
        execution.spawner.clone(),
    )
    .attach_ui()
    .unwrap_or_else(|_| panic!("the real empty WgpuBackend port needs no GPU to attach UI"))
}

#[test]
fn normal_final_exit_finishes_and_releases_the_connected_execution_owners() {
    let execution = execution();
    let dispatcher = Arc::downgrade(&execution.dispatcher);
    let spawner = Arc::downgrade(&execution.spawner);
    let lifecycle = empty_lifecycle(&execution);
    let shutdown = finish(
        TerminalOwner::Exit(Box::new(lifecycle.begin_final_exit())),
        execution,
        Instant::now() + Duration::from_secs(5),
    );
    assert_eq!(shutdown.outcome(), RunShutdownOutcome::Exited);
    assert!(!shutdown.retains_custody());
    assert!(shutdown.recovery().is_none());
    assert!(shutdown.first_failure.is_none());
    assert!(dispatcher.upgrade().is_none());
    assert!(spawner.upgrade().is_none());
}

#[test]
fn operational_recovery_returns_the_original_native_coordinator_handoff() {
    let execution = execution();
    let mut lifecycle = empty_lifecycle(&execution);
    let session = lifecycle.request_recovery(
        RecoveryMode::NativeRestart,
        RecoveryTarget::Runtime,
        RuntimeRestartReason::UiPlacementWorkFailed,
    );
    assert_eq!(
        lifecycle.request_recovery(
            RecoveryMode::WebReload,
            RecoveryTarget::Runtime,
            RuntimeRestartReason::UiRuntimeAbandoned,
        ),
        session
    );
    let state = RunState {
        committed: true,
        explicit_exit: false,
        ..RunState::default()
    };
    let terminal = select_terminal(lifecycle, &state, None);
    assert!(matches!(&terminal, TerminalOwner::Recovery(_)));
    let shutdown = finish(terminal, execution, Instant::now() + Duration::from_secs(5));
    assert!(!shutdown.retains_custody());
    assert_eq!(shutdown.outcome(), RunShutdownOutcome::Exited);
    assert!(shutdown.recovery().unwrap().requests_restart());
    let result = resolve_run::<(), CommittedWindows, ()>(
        Some(NativeInitialWindowStartupOutcome::Completed {
            value: Published::Committed,
            cleanup: NativeInitialWindowCleanup::Released,
        }),
        &RefCell::new(None),
        None,
        shutdown,
    );
    let recovery = match result {
        Ok(RunOutcome::RecoveryRequired(recovery)) => recovery,
        other => panic!("the public result must preserve operational recovery: {other:?}"),
    };
    match recovery.into_native_handoff() {
        NativeRecoveryHandoff::SupervisedRestart {
            session: actual,
            target,
            checkpoint,
            shutdown,
            first_failure,
        } => {
            assert_eq!(actual, session);
            assert_eq!(target, RecoveryTarget::Runtime);
            assert_eq!(checkpoint.session(), session);
            assert_eq!(checkpoint.status(), RecoveryCheckpointStatus::Captured);
            assert_eq!(checkpoint.safe_point_ordinal(), Some(1));
            assert_eq!(
                shutdown.disposition(),
                RecoveryShutdownDisposition::CompletedWithFailure
            );
            assert_eq!(first_failure, RuntimeRestartReason::UiPlacementWorkFailed);
        }
        other => panic!("the native coordinator handoff must be preserved: {other:?}"),
    }
}

#[test]
fn explicit_final_exit_with_an_existing_recovery_request_never_returns_a_restart() {
    let execution = execution();
    let mut lifecycle = empty_lifecycle(&execution);
    lifecycle.request_recovery(
        RecoveryMode::NativeRestart,
        RecoveryTarget::Runtime,
        RuntimeRestartReason::UiPlacementWorkFailed,
    );
    assert!(lifecycle.recovery_requested());
    let state = RunState {
        committed: true,
        explicit_exit: true,
        ..RunState::default()
    };
    let terminal = select_terminal(lifecycle, &state, None);
    assert!(matches!(&terminal, TerminalOwner::Exit(_)));
    let shutdown = finish(terminal, execution, Instant::now() + Duration::from_secs(5));
    let result = resolve_run::<(), CommittedWindows, ()>(
        Some(NativeInitialWindowStartupOutcome::Completed {
            value: Published::Committed,
            cleanup: NativeInitialWindowCleanup::Released,
        }),
        &RefCell::new(None),
        None,
        shutdown,
    );
    let shutdown = match result {
        Err(RunFailure::Stopped {
            error: RunError::FinalExit,
            shutdown,
        }) => shutdown,
        other => panic!("explicit exit must return the public final-exit failure: {other:?}"),
    };
    assert!(!shutdown.retains_custody());
    assert!(shutdown.recovery().is_none());
    assert_eq!(shutdown.outcome(), RunShutdownOutcome::ExitedWithFailure);
    assert!(matches!(
        shutdown.first_failure.as_deref(),
        Some(LifecycleFinalExitError::RuntimeRecovery(
            RuntimeRestartReason::UiPlacementWorkFailed
        ))
    ));
}

struct ReleaseGate(Option<mpsc::Sender<()>>);

impl Drop for ReleaseGate {
    fn drop(&mut self) {
        if let Some(release) = self.0.take() {
            let _ = release.send(());
        }
    }
}

struct CaptureDrop(Arc<AtomicUsize>);

impl Drop for CaptureDrop {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

#[test]
fn expired_finish_retains_running_blocking_custody_and_receipt_drop_keeps_the_owner_alive() {
    let execution = execution();
    let dispatcher = Arc::downgrade(&execution.dispatcher);
    let spawner = Arc::downgrade(&execution.spawner);
    let lifecycle = empty_lifecycle(&execution);
    let (started, started_rx) = mpsc::channel();
    let (release, release_rx) = mpsc::channel();
    let (finished, finished_rx) = mpsc::channel();
    let gate = ReleaseGate(Some(release));
    let drops = Arc::new(AtomicUsize::new(0));
    let captured = CaptureDrop(Arc::clone(&drops));
    execution.dispatcher.dispatch_background(
        Box::new(move || {
            started.send(thread::current().id()).unwrap();
            release_rx.recv_timeout(Duration::from_secs(5)).unwrap();
            drop(captured);
            finished.send(()).unwrap();
        }),
        DispatchPriority::Normal,
    );
    assert_ne!(
        started_rx.recv_timeout(Duration::from_secs(5)).unwrap(),
        thread::current().id()
    );
    let shutdown = finish(
        TerminalOwner::Exit(Box::new(lifecycle.begin_final_exit())),
        execution,
        Instant::now() - Duration::from_secs(1),
    );
    assert_eq!(
        shutdown.outcome(),
        RunShutdownOutcome::RetainedAtProcessBoundary
    );
    assert!(shutdown.retains_custody());
    assert!(shutdown.recovery().is_none());
    let retained = shutdown.retained.as_ref().unwrap();
    assert!(matches!(&retained._owner, TerminalOwner::Released));
    assert_eq!(retained._execution.dispatcher.outstanding_background(), 1);
    assert!(Arc::ptr_eq(
        &dispatcher.upgrade().unwrap(),
        &retained._execution.dispatcher
    ));
    assert!(Arc::ptr_eq(
        &spawner.upgrade().unwrap(),
        &retained._execution.spawner
    ));
    assert_eq!(drops.load(Ordering::SeqCst), 0);
    // The production receipt deliberately retains this connected execution unit for process exit.
    drop(shutdown);
    assert!(dispatcher.upgrade().is_some());
    assert!(spawner.upgrade().is_some());
    assert_eq!(drops.load(Ordering::SeqCst), 0);
    drop(gate);
    finished_rx.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(drops.load(Ordering::SeqCst), 1);
}

#[test]
fn expired_finish_retains_the_original_pending_managed_drain_until_its_reservation_is_released() {
    let execution = execution();
    let lifecycle = empty_lifecycle(&execution);
    let permit = execution.spawner.reserve_send().unwrap();
    assert_eq!(execution.spawner.retained_driver_count(), 1);
    let mut shutdown = finish(
        TerminalOwner::Exit(Box::new(lifecycle.begin_final_exit())),
        execution,
        Instant::now() - Duration::from_secs(1),
    );
    assert_eq!(
        shutdown.outcome(),
        RunShutdownOutcome::RetainedAtProcessBoundary
    );
    assert!(shutdown.retains_custody());
    assert!(shutdown.recovery().is_none());
    let retained = shutdown.retained.as_mut().unwrap();
    assert!(matches!(&retained._owner, TerminalOwner::Released));
    assert_eq!(retained._execution.dispatcher.outstanding_background(), 0);
    assert!(retained._execution.spawner.begin_close().is_err());
    let drain = retained
        ._drain
        .as_mut()
        .expect("cutoff must retain the original managed drain");
    let mut context = Context::from_waker(Waker::noop());
    assert!(matches!(drain.as_mut().poll(&mut context), Poll::Pending));
    drop(permit);
    assert!(matches!(
        drain.as_mut().poll(&mut context),
        Poll::Ready(Ok(()))
    ));
    assert_eq!(retained._execution.spawner.retained_driver_count(), 0);
    // The exact retained receipt has now certified release, so this test can reclaim its runtime.
    let RetainedRun {
        _owner: owner,
        _execution: execution,
        _drain: drain,
    } = *shutdown.retained.take().unwrap();
    drop(drain);
    drop(owner);
    assert!(execution.dispatcher.is_idle());
    execution.wake.disable();
    execution.runtime.shutdown_timeout(Duration::ZERO);
}
