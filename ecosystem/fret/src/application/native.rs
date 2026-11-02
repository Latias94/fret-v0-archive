//! Native composition of the same public specification and runtime lifecycle used by TestApp.

use std::cell::RefCell;
use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::thread;
use std::time::{Duration, Instant};

use fret_core::AppWindowId;
use fret_executor::{TokioDispatcher, TokioDrain, TokioSpawner};
use fret_host_winit::event_loop::{
    ImeRequest, ImeRequestError, RequestError, StartCause, WindowAttributes, WindowEvent, WindowId,
};
use fret_host_winit::recovery::{NativeRecoveryHandoff, into_native_recovery_handoff};
use fret_host_winit::{
    NativeEventLoop, NativeEventLoopApplication, NativeEventLoopDirective, NativeEventLoopWake,
    NativeInitialWindowCleanup, NativeInitialWindowPublication,
    NativeInitialWindowPublicationDisposition, NativeInitialWindowStartupOutcome,
    NativeInitialWindowTarget, NativeLifecycleApplication, NativeLifecycleApplicationOwner,
    NativeLifecycleInitialWindow, NativeLifecyclePort, NativeWindowBinding,
    NativeWindowCloseOutcome, NativeWindowDestroyedDisposition, NativeWindowInstallOutcome,
    NativeWindowOpenRejected, NativeWindowOpenRequest, NativeWindowRegistrationError,
    NativeWindowTargetLease,
};
use fret_render::{RenderBackend, RenderBackendBootstrap};
use fret_render_wgpu::{WgpuBackend, WgpuBackendBootstrap};
use fret_runtime::lifecycle::{
    ApplicationLifecycle, ApplicationLifecycleBootstrap, ApplicationLifecycleFinalExit,
    ApplicationRecovery, LifecycleFinalExitError, LifecycleFinalExitOutcome,
    LifecycleInitialWindowStaticOpenOutcome, LifecyclePortError, LifecycleRecoveryBegin,
};
use fret_runtime::recovery::{RecoveryMode, RecoveryPoll};
use fret_runtime::resource::ScopeKey;

use super::{
    InitialWindowBinding, InitialWindows, InitialWindowsAdapter, Spec, StartupCx, WindowKey,
    startup,
};
use crate::Extension;

mod driver;
use driver::{NativeApplication, RunState};

#[cfg(test)]
mod finish_tests;

const STARTUP_LIMIT: Duration = Duration::from_secs(30);
const CLEANUP_LIMIT: Duration = Duration::from_secs(30);
const REPOLL_INTERVAL: Duration = Duration::from_millis(2);

type Port = NativeLifecyclePort<WgpuBackend>;
type Lifecycle = ApplicationLifecycle<Port>;

/// Code-free failure category for native application execution.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum RunError {
    NativeEventLoop,
    Executor,
    EmptyWindowKey {
        member: usize,
    },
    DuplicateWindowKey {
        key: WindowKey,
        first_member: usize,
        duplicate_member: usize,
    },
    ExtensionRejected,
    ExtensionRecoveryRequired,
    ApplicationResourceRejected,
    ApplicationResourceRecoveryRequired,
    UiAuthorityRejected,
    RootFactoryPanicked,
    WindowRejected {
        member: Option<usize>,
    },
    WindowRecoveryRequired {
        member: Option<usize>,
    },
    NativeStartup,
    StartupTimedOut,
    ShutdownTimedOut,
    NativeCustodyRetained,
    Protocol,
    FinalExit,
    ExecutionDrain,
}

impl From<startup::StartError> for RunError {
    fn from(error: startup::StartError) -> Self {
        match error {
            startup::StartError::EmptyWindowKey { member } => Self::EmptyWindowKey { member },
            startup::StartError::DuplicateWindowKey {
                key,
                first_member,
                duplicate_member,
            } => Self::DuplicateWindowKey {
                key,
                first_member,
                duplicate_member,
            },
            startup::StartError::ExtensionRejected => Self::ExtensionRejected,
            startup::StartError::ExtensionRecoveryRequired => Self::ExtensionRecoveryRequired,
            startup::StartError::ApplicationResourceRejected => Self::ApplicationResourceRejected,
            startup::StartError::ApplicationResourceRecoveryRequired => {
                Self::ApplicationResourceRecoveryRequired
            }
            startup::StartError::UiAuthorityRejected => Self::UiAuthorityRejected,
            startup::StartError::RootFactoryPanicked => Self::RootFactoryPanicked,
        }
    }
}

/// Terminal result after the native event loop and execution producers have stopped.
#[derive(Debug)]
#[must_use = "a recovery handoff requires a supervisor decision"]
pub enum RunOutcome {
    Exited,
    /// The runtime selected this handoff; this result does not launch a replacement process.
    RecoveryRequired(RunRecovery),
}

/// The original code-free handoff from the runtime recovery coordinator.
#[derive(Debug)]
#[must_use = "a recovery handoff is not evidence that another child was launched"]
pub struct RunRecovery {
    handoff: Box<NativeRecoveryHandoff>,
}

impl RunRecovery {
    /// Whether the coordinator selected a supervised restart rather than retained custody.
    pub fn requests_restart(&self) -> bool {
        matches!(
            &*self.handoff,
            NativeRecoveryHandoff::SupervisedRestart { .. }
        )
    }

    /// Recover the original host-owned code-free supervisor message.
    #[doc(hidden)]
    pub fn into_native_handoff(self) -> NativeRecoveryHandoff {
        *self.handoff
    }
}

/// Final-exit disposition, separate from native execution and startup success.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum RunShutdownOutcome {
    Exited,
    ExitedWithFailure,
    RetainedAtProcessBoundary,
}

/// Teardown receipt retaining the connected original owner when release cannot be proved.
#[must_use = "retained native custody must not be interpreted as successful shutdown"]
pub struct RunShutdown {
    outcome: RunShutdownOutcome,
    recovery: Option<RunRecovery>,
    retained: Option<Box<RetainedRun>>,
    first_failure: Option<Rc<LifecycleFinalExitError>>,
}

impl RunShutdown {
    pub const fn outcome(&self) -> RunShutdownOutcome {
        self.outcome
    }

    pub fn recovery(&self) -> Option<&RunRecovery> {
        self.recovery.as_ref()
    }

    /// Take the original code-free supervisor message without discarding retained owner custody.
    pub fn take_recovery(&mut self) -> Option<RunRecovery> {
        self.recovery.take()
    }

    /// Whether the original runtime/target/executor unit remains owned at the process boundary.
    pub fn retains_custody(&self) -> bool {
        self.retained.is_some()
    }

    fn empty() -> Self {
        Self {
            outcome: RunShutdownOutcome::Exited,
            recovery: None,
            retained: None,
            first_failure: None,
        }
    }
}

impl fmt::Debug for RunShutdown {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RunShutdown")
            .field("outcome", &self.outcome)
            .field("recovery", &self.recovery)
            .field("retains_custody", &self.retains_custody())
            .field("first_failure", &self.first_failure)
            .finish()
    }
}

impl Drop for RunShutdown {
    fn drop(&mut self) {
        if let Some(retained) = self.retained.take() {
            // An unresolved connected unit cannot run arbitrary Drop glue as implicit rollback.
            std::mem::forget(retained);
        }
    }
}

/// Exact author-value and shutdown disposition for a failed native run.
#[must_use = "failed execution returns original author values or retained shutdown custody"]
pub enum RunFailure<F, W: InitialWindows> {
    RejectedSpec {
        spec: Spec<F>,
        error: RunError,
        shutdown: Box<RunShutdown>,
    },
    RejectedWindows {
        windows: W,
        error: RunError,
        shutdown: Box<RunShutdown>,
    },
    RecoveryRequired {
        spec: Option<Box<Spec<F>>>,
        factory: Option<F>,
        extensions: Vec<Extension>,
        windows: W::Recovery,
        error: RunError,
        shutdown: Box<RunShutdown>,
    },
    Stopped {
        error: RunError,
        shutdown: Box<RunShutdown>,
    },
}

impl<F, W: InitialWindows> fmt::Debug for RunFailure<F, W> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (variant, error, shutdown) = match self {
            Self::RejectedSpec {
                error, shutdown, ..
            } => ("RejectedSpec", error, shutdown),
            Self::RejectedWindows {
                error, shutdown, ..
            } => ("RejectedWindows", error, shutdown),
            Self::RecoveryRequired {
                error, shutdown, ..
            } => ("RecoveryRequired", error, shutdown),
            Self::Stopped { error, shutdown } => ("Stopped", error, shutdown),
        };
        formatter
            .debug_struct("RunFailure")
            .field("variant", &variant)
            .field("error", error)
            .field("shutdown", shutdown)
            .finish_non_exhaustive()
    }
}

struct Execution {
    runtime: tokio::runtime::Runtime,
    dispatcher: Arc<TokioDispatcher>,
    spawner: Arc<TokioSpawner>,
    wake: NativeEventLoopWake,
}

// All alternatives retain original owner objects; none reconstructs an Application.
enum TerminalOwner {
    Native {
        _owner: Box<NativeLifecycleApplicationOwner<WgpuBackendBootstrap>>,
    },
    Exit(Box<ApplicationLifecycleFinalExit<Port>>),
    Recovery(Box<ApplicationRecovery<Port>>),
    Released,
    Missing,
}

struct RetainedRun {
    _owner: TerminalOwner,
    _execution: Execution,
    _drain: Option<Pin<Box<TokioDrain>>>,
}

struct ThreadWake(thread::Thread);

impl Wake for ThreadWake {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }
    fn wake_by_ref(self: &Arc<Self>) {
        self.0.unpark();
    }
}

impl<F> Spec<F> {
    /// Run this specification on the native desktop host with the wgpu renderer.
    ///
    /// Call on the process main thread. The same factory and atomic initial root family used by
    /// TestApp enter the shared lifecycle once. Closing the last Window performs explicit final
    /// exit; operational faults return the runtime's structured recovery handoff.
    #[allow(private_bounds)]
    pub fn run<W>(self) -> Result<RunOutcome, RunFailure<F, W>>
    where
        F: FnOnce(&mut StartupCx<'_>) -> W,
        W: InitialWindows
            + InitialWindowsAdapter<Windows = W, Recovery = <W as InitialWindows>::Recovery>
            + 'static,
    {
        run(self)
    }
}

enum Published<W: InitialWindows> {
    Committed,
    Rejected(W, Option<usize>),
    Recovery(<W as InitialWindows>::Recovery, Option<usize>),
}

fn publish<S, W>(
    lifecycle: &mut ApplicationLifecycle<NativeLifecyclePort<S::Backend>>,
    windows: W,
    targets: &[NativeInitialWindowTarget],
) -> NativeInitialWindowPublication<Published<W>>
where
    S: RenderBackendBootstrap,
    W: InitialWindows
        + InitialWindowsAdapter<Windows = W, Recovery = <W as InitialWindows>::Recovery>,
{
    let (requests, metadata) = windows.into_runtime_batch(&mut |index, _, _| {
        InitialWindowBinding::new(
            targets[index].platform_window(),
            ScopeKey::from_u128(index as u128 + 1),
            None,
            targets[index].bounds,
        )
    });
    let ui_metadata = metadata.clone();
    let value = lifecycle.open_initial_window_static_batch::<W::RuntimeBatch, _>(
        requests,
        move |context| {
            let roots = context
                .take_static_roots::<W::RuntimeBatch>()
                .expect("one exact static root family");
            let members = W::into_ui_batch(ui_metadata, roots);
            let (port, authorization) = context
                .take_port_and_ui_authorization()
                .expect("one initial publication authorization");
            W::publish_ui_batch(
                port.ui_mut(),
                authorization,
                members,
                LifecyclePortError::new(0x15b0_0001),
                false,
            )
            .0
        },
    );
    match value {
        LifecycleInitialWindowStaticOpenOutcome::Committed { windows } => {
            NativeInitialWindowPublication {
                disposition: NativeInitialWindowPublicationDisposition::Committed { windows },
                value: Published::Committed,
            }
        }
        LifecycleInitialWindowStaticOpenOutcome::Rejected { values, error } => {
            NativeInitialWindowPublication {
                disposition: NativeInitialWindowPublicationDisposition::Rejected,
                value: Published::Rejected(W::rebuild(metadata, values), error.member()),
            }
        }
        LifecycleInitialWindowStaticOpenOutcome::RecoveryRequired {
            windows,
            values,
            error,
        } => NativeInitialWindowPublication {
            disposition: NativeInitialWindowPublicationDisposition::RecoveryRequired { windows },
            value: Published::Recovery(W::rebuild_recovery(metadata, values), error.member()),
        },
    }
}

fn run<F, W>(spec: Spec<F>) -> Result<RunOutcome, RunFailure<F, W>>
where
    F: FnOnce(&mut StartupCx<'_>) -> W,
    W: InitialWindows
        + InitialWindowsAdapter<Windows = W, Recovery = <W as InitialWindows>::Recovery>
        + 'static,
{
    let event_loop = match NativeEventLoop::new() {
        Ok(event_loop) => event_loop,
        Err(_) => {
            return Err(RunFailure::RejectedSpec {
                spec,
                error: RunError::NativeEventLoop,
                shutdown: Box::new(RunShutdown::empty()),
            });
        }
    };
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .build()
    {
        Ok(runtime) => runtime,
        Err(_) => {
            return Err(RunFailure::RejectedSpec {
                spec,
                error: RunError::Executor,
                shutdown: Box::new(RunShutdown::empty()),
            });
        }
    };
    let wake = event_loop.wake_handle();
    let dispatcher = TokioDispatcher::new(runtime.handle().clone(), wake.waker());
    let spawner = Arc::new(TokioSpawner::new(runtime.handle().clone()));
    let execution = Execution {
        runtime,
        dispatcher,
        spawner,
        wake,
    };
    let bootstrap = ApplicationLifecycleBootstrap::new_with_execution_ports(
        NativeLifecyclePort::new(),
        execution.dispatcher.clone(),
        execution.spawner.clone(),
    );
    let startup::Prepared {
        lifecycle,
        windows,
        keys,
    } = match startup::prepare(spec, bootstrap) {
        Ok(prepared) => prepared,
        Err(failure) => {
            let deadline = Instant::now() + CLEANUP_LIMIT;
            return Err(match *failure {
                startup::Failure::RejectedSpec { spec, error, exit } => RunFailure::RejectedSpec {
                    spec,
                    error: error.into(),
                    shutdown: Box::new(finish(
                        TerminalOwner::Exit(Box::new(exit)),
                        execution,
                        deadline,
                    )),
                },
                startup::Failure::RejectedWindows {
                    windows,
                    error,
                    exit,
                } => RunFailure::RejectedWindows {
                    windows,
                    error: error.into(),
                    shutdown: Box::new(finish(
                        TerminalOwner::Exit(Box::new(exit)),
                        execution,
                        deadline,
                    )),
                },
                startup::Failure::RecoveryRequired {
                    spec,
                    factory,
                    extensions,
                    windows,
                    error,
                    exit,
                } => RunFailure::RecoveryRequired {
                    spec,
                    factory,
                    extensions,
                    windows,
                    error: error.into(),
                    shutdown: Box::new(finish(
                        TerminalOwner::Exit(Box::new(exit)),
                        execution,
                        deadline,
                    )),
                },
            });
        }
    };
    let mut ids = slotmap::SlotMap::<AppWindowId, ()>::with_key();
    let platforms: Vec<_> = keys.iter().map(|_| ids.insert(())).collect();
    let descriptions = windows
        .titles()
        .into_iter()
        .zip(platforms.iter().copied())
        .map(|(title, platform)| {
            NativeLifecycleInitialWindow::new(
                platform,
                WindowAttributes::default().with_title(title),
            )
        })
        .collect();
    let windows = Rc::new(RefCell::new(Some(windows)));
    let intake = Rc::clone(&windows);
    let continuation = move |lifecycle: &mut Lifecycle, targets: &[NativeInitialWindowTarget]| {
        let windows = intake.borrow_mut().take().expect("one native root intake");
        publish::<WgpuBackendBootstrap, W>(lifecycle, windows, targets)
    };
    let (native, startup) = match NativeLifecycleApplication::new(
        lifecycle,
        descriptions,
        WgpuBackendBootstrap,
        continuation,
    ) {
        Ok(started) => started,
        Err(rejected) => {
            let shutdown = finish(
                TerminalOwner::Exit(Box::new(rejected.lifecycle.begin_final_exit())),
                execution,
                Instant::now() + CLEANUP_LIMIT,
            );
            drop(rejected.continuation);
            return Err(RunFailure::RejectedWindows {
                windows: windows.borrow_mut().take().expect("uncalled root intake"),
                error: RunError::NativeStartup,
                shutdown: Box::new(shutdown),
            });
        }
    };
    let state = Rc::new(RefCell::new(RunState::default()));
    let application = NativeApplication::new(
        native,
        platforms,
        execution.dispatcher.clone(),
        execution.spawner.clone(),
        execution.wake.clone(),
        Rc::clone(&state),
        Instant::now() + STARTUP_LIMIT,
    );
    let loop_error = event_loop.run(application).err();
    let startup_result = startup.take();
    let owner = startup.take_owner();
    let state = state.borrow();
    let deadline = state
        .exit_deadline
        .unwrap_or_else(|| Instant::now() + CLEANUP_LIMIT);
    let mut error = state
        .error
        .or(loop_error.map(|_| RunError::NativeEventLoop));
    let terminal = match owner {
        Some(owner) => match owner.into_lifecycle() {
            Ok(lifecycle) => select_terminal(lifecycle, &state, error),
            Err(owner) => TerminalOwner::Native { _owner: owner },
        },
        None => {
            error.get_or_insert(RunError::Protocol);
            TerminalOwner::Missing
        }
    };
    let shutdown = finish(terminal, execution, deadline);
    resolve_run(startup_result, &windows, error, shutdown)
}

fn select_terminal(
    mut lifecycle: Lifecycle,
    state: &RunState,
    error: Option<RunError>,
) -> TerminalOwner {
    if !state.explicit_exit
        && (lifecycle.recovery_requested() || state.committed && error.is_some())
    {
        if !lifecycle.recovery_requested() {
            lifecycle.request_recovery(
                RecoveryMode::NativeRestart,
                fret_runtime::recovery::RecoveryTarget::Runtime,
                fret_runtime::RuntimeRestartReason::UiPlacementWorkFailed,
            );
        }
        match lifecycle.begin_recovery(RecoveryMode::NativeRestart) {
            LifecycleRecoveryBegin::Coordinating(recovery) => TerminalOwner::Recovery(recovery),
            LifecycleRecoveryBegin::Continue(lifecycle) => {
                TerminalOwner::Exit(Box::new(lifecycle.begin_final_exit()))
            }
        }
    } else {
        TerminalOwner::Exit(Box::new(lifecycle.begin_final_exit()))
    }
}

fn resolve_run<F, W, C>(
    startup_result: Option<NativeInitialWindowStartupOutcome<C, Published<W>>>,
    uncalled: &RefCell<Option<W>>,
    error: Option<RunError>,
    mut shutdown: RunShutdown,
) -> Result<RunOutcome, RunFailure<F, W>>
where
    W: InitialWindows,
{
    match startup_result {
        Some(NativeInitialWindowStartupOutcome::Uncalled { continuation, .. }) => {
            drop(continuation);
            if let Some(windows) = uncalled.borrow_mut().take() {
                return Err(RunFailure::RejectedWindows {
                    windows,
                    error: error.unwrap_or(RunError::NativeStartup),
                    shutdown: Box::new(shutdown),
                });
            }
        }
        Some(NativeInitialWindowStartupOutcome::Completed {
            value: Published::Rejected(windows, member),
            ..
        }) => {
            return Err(RunFailure::RejectedWindows {
                windows,
                error: RunError::WindowRejected { member },
                shutdown: Box::new(shutdown),
            });
        }
        Some(NativeInitialWindowStartupOutcome::Completed {
            value: Published::Recovery(windows, member),
            ..
        }) => {
            return Err(RunFailure::RecoveryRequired {
                spec: None,
                factory: None,
                extensions: Vec::new(),
                windows,
                error: RunError::WindowRecoveryRequired { member },
                shutdown: Box::new(shutdown),
            });
        }
        Some(NativeInitialWindowStartupOutcome::Completed {
            value: Published::Committed,
            ..
        }) if error.is_none() && !shutdown.retains_custody() => {
            if let Some(recovery) = shutdown.recovery.take() {
                return Ok(RunOutcome::RecoveryRequired(recovery));
            }
            if shutdown.outcome == RunShutdownOutcome::Exited {
                return Ok(RunOutcome::Exited);
            }
        }
        Some(NativeInitialWindowStartupOutcome::Panicked { .. })
        | Some(NativeInitialWindowStartupOutcome::Completed {
            value: Published::Committed,
            ..
        })
        | None => {}
    }
    Err(RunFailure::Stopped {
        error: error.unwrap_or(if shutdown.retains_custody() {
            RunError::NativeCustodyRetained
        } else {
            RunError::FinalExit
        }),
        shutdown: Box::new(shutdown),
    })
}

fn pause(next_deadline: Option<Instant>, deadline: Instant) {
    let now = Instant::now();
    let next = next_deadline.unwrap_or(deadline).min(deadline);
    // Renderer release has no Waker argument. Preserve bounded native service even when the
    // runtime ledger reports no immediate repoll, and never postpone an earlier ledger deadline.
    thread::park_timeout(next.saturating_duration_since(now).min(REPOLL_INTERVAL));
}

fn finish(mut owner: TerminalOwner, execution: Execution, deadline: Instant) -> RunShutdown {
    let mut outcome = RunShutdownOutcome::Exited;
    let mut handoff = None;
    let mut first_failure = None;
    loop {
        execution.dispatcher.take_wake();
        let main = execution.dispatcher.drain_main();
        match &mut owner {
            TerminalOwner::Exit(exit) => match exit.poll() {
                LifecycleFinalExitOutcome::Pending { next_deadline, .. }
                    if Instant::now() < deadline =>
                {
                    pause(
                        [next_deadline, main.next_deadline]
                            .into_iter()
                            .flatten()
                            .min(),
                        deadline,
                    );
                    continue;
                }
                LifecycleFinalExitOutcome::Exited => owner = TerminalOwner::Released,
                LifecycleFinalExitOutcome::ExitedWithFailure {
                    first_failure: failure,
                    ..
                } => {
                    first_failure = Some(failure);
                    outcome = RunShutdownOutcome::ExitedWithFailure;
                    owner = TerminalOwner::Released;
                }
                LifecycleFinalExitOutcome::Pending {
                    first_failure: failure,
                    ..
                } => {
                    first_failure = failure;
                    outcome = RunShutdownOutcome::RetainedAtProcessBoundary;
                }
                LifecycleFinalExitOutcome::RetainedAtProcessBoundary {
                    first_failure: failure,
                    ..
                } => {
                    first_failure = Some(failure);
                    outcome = RunShutdownOutcome::RetainedAtProcessBoundary;
                }
            },
            TerminalOwner::Recovery(recovery) => match recovery.poll() {
                RecoveryPoll::Pending { next_deadline, .. } if Instant::now() < deadline => {
                    pause(
                        [next_deadline, main.next_deadline]
                            .into_iter()
                            .flatten()
                            .min(),
                        deadline,
                    );
                    continue;
                }
                RecoveryPoll::Outcome(recovery) => match into_native_recovery_handoff(*recovery) {
                    Ok(recovery) => {
                        let retained = matches!(
                            recovery,
                            NativeRecoveryHandoff::RetainedAtProcessBoundary { .. }
                        );
                        handoff = Some(RunRecovery {
                            handoff: Box::new(recovery),
                        });
                        if retained {
                            outcome = RunShutdownOutcome::RetainedAtProcessBoundary;
                        } else {
                            owner = TerminalOwner::Released;
                        }
                    }
                    Err(_) => outcome = RunShutdownOutcome::RetainedAtProcessBoundary,
                },
                _ => outcome = RunShutdownOutcome::RetainedAtProcessBoundary,
            },
            TerminalOwner::Native { .. } | TerminalOwner::Missing => {
                outcome = RunShutdownOutcome::RetainedAtProcessBoundary;
            }
            TerminalOwner::Released => {}
        }
        break;
    }

    let waker = Waker::from(Arc::new(ThreadWake(thread::current())));
    let mut executor_drained = false;
    let mut pending_drain = None;
    if let Ok(drain) = execution.spawner.begin_close() {
        let mut drain = Box::pin(drain);
        loop {
            execution.dispatcher.take_wake();
            let main = execution.dispatcher.drain_main();
            match drain.as_mut().poll(&mut Context::from_waker(&waker)) {
                Poll::Ready(Ok(())) => {
                    executor_drained = true;
                    break;
                }
                Poll::Pending if Instant::now() < deadline => pause(main.next_deadline, deadline),
                _ => {
                    pending_drain = Some(drain);
                    break;
                }
            }
        }
    }
    execution.dispatcher.close();
    while execution.dispatcher.outstanding_background() != 0 && Instant::now() < deadline {
        thread::park_timeout(REPOLL_INTERVAL);
    }
    if executor_drained && execution.dispatcher.outstanding_background() == 0 {
        execution.wake.disable();
    }
    let released = matches!(&owner, TerminalOwner::Released)
        && executor_drained
        && execution.dispatcher.is_idle()
        && !execution.dispatcher.failed()
        && !execution.wake.failed();
    let retained = if released {
        execution.runtime.shutdown_timeout(Duration::ZERO);
        None
    } else {
        outcome = RunShutdownOutcome::RetainedAtProcessBoundary;
        Some(Box::new(RetainedRun {
            _owner: owner,
            _execution: execution,
            _drain: pending_drain,
        }))
    };
    RunShutdown {
        outcome,
        recovery: handoff,
        retained,
        first_failure,
    }
}
