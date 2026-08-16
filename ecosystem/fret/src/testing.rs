//! Deterministic public test adapter over the shared Fret lifecycle.
//!
//! The adapter deliberately owns no second Application model. It only supplies a small
//! cooperative scheduler and a fail-safe platform/UI port to the runtime lifecycle kernel.

use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::mem;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Context, Poll, Wake, Waker};

use fret_core::{AppWindowId, Point, Px, Rect, Size};
use fret_runtime::execution::{
    DispatchPriority, Dispatcher, DispatcherHandle, FutureDrain, FutureDrainClaimed,
    FutureDriverFailure, FutureSpawnRejectReason, FutureSpawnRejected, FutureSpawner,
    FutureSpawnerHandle, Runnable, SendDriver, SendDriverPermit,
};
use fret_runtime::lifecycle::{
    ApplicationLifecycle, ApplicationLifecycleBootstrap, ApplicationLifecycleFinalExit,
    ApplicationLifecyclePort, LifecycleExtensionBatchInstallOutcome, LifecycleFinalExitOutcome,
    LifecycleInitialWindowStaticOpenOutcome, LifecyclePortError, LifecycleWindowId,
    LifecycleWindowPublication, LifecycleWindowRetirement, LifecycleWindowRetirementToken,
};
use fret_runtime::resource::ScopeKey;
use fret_runtime::window_publication::WindowUiAuthority;
use fret_runtime::{Application, AsyncWorkState, Extension};
use fret_ui::publication::{LifecycleWindowUiStore, PreparedLifecycleWindowUiRetirement};

use crate::application::{
    InitialWindowBinding, InitialWindows, InitialWindowsAdapter, Spec, StartupCx, WindowKey,
};
use crate::extension::Controller;

const TEST_WINDOW_BOUNDS: Rect = Rect::new(
    Point::new(Px(0.0), Px(0.0)),
    Size::new(Px(1_280.0), Px(800.0)),
);
const TEST_EXECUTOR_TASK_BUDGET: usize = 1_024;

/// Compact startup failure categories for the public test adapter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum TestStartError {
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
    UiAuthorityRejected,
    RootFactoryPanicked,
    WindowRejected {
        member: Option<usize>,
    },
    WindowRecoveryRequired {
        member: Option<usize>,
    },
    Protocol,
}

/// Typed value/custody disposition for one failed [`TestApp::start`] attempt.
#[must_use = "a failed TestApp startup retains a value or an explicit final-exit handle"]
pub enum TestStartFailure<F, W: InitialWindows> {
    /// The Extension batch was rejected before graph mutation. The complete author specification
    /// can be retried unchanged after the returned exit reaches a terminal state.
    RejectedSpec {
        spec: Spec<F>,
        error: TestStartError,
        exit: Box<TestExit>,
    },
    /// Window/root staging was rejected before publication. The exact public Window family is
    /// returned with its keys, titles, and concrete root values intact.
    RejectedWindows {
        windows: W,
        error: TestStartError,
        exit: Box<TestExit>,
    },
    /// A committed or otherwise uncertain boundary requires explicit final-exit teardown. Only
    /// values authenticated as still unowned are returned; missing positions remain absent.
    RecoveryRequired {
        factory: Option<F>,
        extensions: Vec<Extension>,
        windows: W::Recovery,
        error: TestStartError,
        exit: Box<TestExit>,
    },
}

impl<F, W: InitialWindows> std::fmt::Debug for TestStartFailure<F, W> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (variant, error) = match self {
            Self::RejectedSpec { error, .. } => ("RejectedSpec", error),
            Self::RejectedWindows { error, .. } => ("RejectedWindows", error),
            Self::RecoveryRequired { error, .. } => ("RecoveryRequired", error),
        };
        formatter
            .debug_struct("TestStartFailure")
            .field("variant", &variant)
            .field("error", error)
            .finish_non_exhaustive()
    }
}

/// Public identity for one lifecycle-owned test Window.
///
/// The underlying platform, scope, publication, and target identities are intentionally not
/// nameable or convertible from this type.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct TestWindow {
    key: WindowKey,
    id: LifecycleWindowId,
}

impl TestWindow {
    pub const fn key(self) -> WindowKey {
        self.key
    }
}

impl std::fmt::Debug for TestWindow {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("TestWindow")
            .field("key", &self.key)
            .finish_non_exhaustive()
    }
}

/// Compact result of one deterministic test scheduler boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum TestPollOutcome {
    Idle,
    Progress { needs_repoll: bool },
    RecoveryRequired,
}

/// Compact result of one Window close request or retry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum TestWindowCloseOutcome {
    Rejected,
    Pending,
    Closed,
    RecoveryRequired { closed: bool },
}

/// Compact public result of one explicit final-exit poll.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum TestExitOutcome {
    Pending {
        window: Option<TestWindow>,
        needs_repoll: bool,
    },
    Exited,
    ExitedWithFailure {
        leaked_unknown_targets: usize,
    },
    RetainedAtProcessBoundary {
        blocked_windows: usize,
        leaked_unknown_targets: usize,
    },
}

struct TestTarget {
    platform_window: AppWindowId,
}

struct TestRetirement {
    token: u64,
    window: LifecycleWindowId,
    publication: LifecycleWindowPublication,
    prepared: PreparedLifecycleWindowUiRetirement,
}

struct TestPort {
    ui: LifecycleWindowUiStore,
    retirements: HashMap<u64, TestRetirement>,
}

impl TestPort {
    fn new() -> Self {
        Self {
            ui: LifecycleWindowUiStore::new(),
            retirements: HashMap::new(),
        }
    }
}

impl ApplicationLifecyclePort for TestPort {
    type WindowTarget = TestTarget;

    fn prepare_window_target(
        &mut self,
        platform_window: AppWindowId,
    ) -> Result<Self::WindowTarget, LifecyclePortError> {
        Ok(TestTarget { platform_window })
    }

    fn release_window_target(
        &mut self,
        _target: &mut Self::WindowTarget,
    ) -> Result<(), LifecyclePortError> {
        Ok(())
    }

    fn begin_window_retirement(
        &mut self,
        app: &mut Application,
        authority: &WindowUiAuthority,
        target: &mut Self::WindowTarget,
        retirement: &LifecycleWindowRetirementToken,
        window: LifecycleWindowId,
        publication: LifecycleWindowPublication,
    ) -> Result<(), LifecyclePortError> {
        if target.platform_window != window.platform_window()
            || self.retirements.contains_key(&retirement.raw())
        {
            return Err(LifecyclePortError::new(0x5445_0001));
        }
        let LifecycleWindowPublication::Known(publication_id) = publication else {
            return Err(LifecyclePortError::new(0x5445_0002));
        };
        let prepared = self
            .ui
            .prepare_window_retirement(
                app,
                authority,
                window.platform_window(),
                window.scope(),
                publication_id,
            )
            .map_err(|_| LifecyclePortError::new(0x5445_0003))?;
        self.retirements.insert(
            retirement.raw(),
            TestRetirement {
                token: retirement.raw(),
                window,
                publication,
                prepared,
            },
        );
        Ok(())
    }

    fn poll_window_retirement(
        &mut self,
        app: &mut Application,
        authority: &WindowUiAuthority,
        target: &mut Self::WindowTarget,
        retirement: &LifecycleWindowRetirementToken,
        window: LifecycleWindowId,
        publication: LifecycleWindowPublication,
    ) -> LifecycleWindowRetirement<LifecyclePortError> {
        if target.platform_window != window.platform_window() {
            return LifecycleWindowRetirement::RecoveryRequired(LifecyclePortError::new(
                0x5445_0004,
            ));
        }
        let Some(mut active) = self.retirements.remove(&retirement.raw()) else {
            return LifecycleWindowRetirement::RecoveryRequired(LifecyclePortError::new(
                0x5445_0005,
            ));
        };
        if active.token != retirement.raw()
            || active.window != window
            || active.publication != publication
        {
            return LifecycleWindowRetirement::RecoveryRequired(LifecyclePortError::new(
                0x5445_0006,
            ));
        }
        match self
            .ui
            .poll_window_retirement(app, authority, &mut active.prepared)
        {
            Ok(None) => {
                self.retirements.insert(active.token, active);
                LifecycleWindowRetirement::Pending
            }
            Ok(Some(status)) => LifecycleWindowRetirement::Retired {
                recovery_required: status.recovery_required(),
            },
            Err(_) => {
                LifecycleWindowRetirement::RecoveryRequired(LifecyclePortError::new(0x5445_0007))
            }
        }
    }
}

#[derive(Default)]
struct TestExecutorState {
    main_queue: VecDeque<Runnable>,
    drivers: Vec<SendDriver>,
    driver_woken: bool,
    boundary_woken: bool,
    reservations: usize,
    admission_closed: bool,
    drain_claimed: bool,
    drain_waker: Option<Waker>,
}

#[derive(Clone)]
struct TestExecutor {
    state: Arc<Mutex<TestExecutorState>>,
}

impl TestExecutor {
    fn new() -> Self {
        Self {
            state: Arc::new(Mutex::new(TestExecutorState::default())),
        }
    }

    fn dispatcher(&self) -> DispatcherHandle {
        Arc::new(TestDispatcher {
            state: Arc::clone(&self.state),
        })
    }

    fn spawner(&self) -> FutureSpawnerHandle {
        Arc::new(TestSpawner {
            state: Arc::clone(&self.state),
        })
    }

    fn lock(&self) -> MutexGuard<'_, TestExecutorState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn poll_once(&self) -> bool {
        let mut did_work = {
            let mut state = self.lock();
            mem::take(&mut state.boundary_woken)
        };
        for _ in 0..TEST_EXECUTOR_TASK_BUDGET {
            let task = self.lock().main_queue.pop_front();
            let Some(task) = task else {
                break;
            };
            did_work = true;
            task();
        }

        let drivers = {
            let mut state = self.lock();
            if state.driver_woken {
                state.driver_woken = false;
                mem::take(&mut state.drivers)
            } else {
                Vec::new()
            }
        };
        did_work |= !drivers.is_empty();
        let driver_waker = Waker::from(Arc::new(TestDriverWake {
            state: Arc::clone(&self.state),
        }));
        let mut pending = Vec::with_capacity(drivers.len());
        for mut driver in drivers {
            let mut context = Context::from_waker(&driver_waker);
            match Pin::new(&mut driver).poll(&mut context) {
                Poll::Ready(()) => {}
                Poll::Pending => pending.push(driver),
            }
        }
        let mut wake = None;
        {
            let mut state = self.lock();
            let mut newly_submitted = mem::take(&mut state.drivers);
            pending.append(&mut newly_submitted);
            state.drivers = pending;
            if state.drivers.is_empty() && state.reservations == 0 {
                state.driver_woken = false;
                wake = state.drain_waker.take();
            }
        }
        if let Some(waker) = wake {
            waker.wake();
        }
        did_work
    }

    fn needs_poll(&self) -> bool {
        let state = self.lock();
        !state.main_queue.is_empty() || state.driver_woken || state.boundary_woken
    }
}

struct TestDriverWake {
    state: Arc<Mutex<TestExecutorState>>,
}

impl Wake for TestDriverWake {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .driver_woken = true;
    }
}

struct TestDispatcher {
    state: Arc<Mutex<TestExecutorState>>,
}

unsafe impl Dispatcher for TestDispatcher {
    fn dispatch_on_main_thread(&self, task: Runnable) {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .main_queue
            .push_back(task);
    }

    fn dispatch_background(&self, task: Runnable, _priority: DispatchPriority) {
        self.dispatch_on_main_thread(task);
    }

    fn dispatch_after(&self, _delay: std::time::Duration, task: Runnable) {
        self.dispatch_on_main_thread(task);
    }

    fn wake(&self, _window: Option<AppWindowId>) {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .boundary_woken = true;
    }

    fn exec_capabilities(&self) -> fret_runtime::ExecCapabilities {
        fret_runtime::ExecCapabilities::default()
    }
}

struct TestSpawner {
    state: Arc<Mutex<TestExecutorState>>,
}

unsafe impl FutureSpawner for TestSpawner {
    fn spawn_send(&self, driver: SendDriver) -> Result<(), FutureSpawnRejected<SendDriver>> {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if state.admission_closed {
            return Err(FutureSpawnRejected::new(
                FutureSpawnRejectReason::Closed,
                driver,
            ));
        }
        state.drivers.push(driver);
        state.driver_woken = true;
        Ok(())
    }

    fn reserve_send(&self) -> Result<SendDriverPermit, FutureSpawnRejectReason> {
        {
            let mut state = self
                .state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if state.admission_closed {
                return Err(FutureSpawnRejectReason::Closed);
            }
            state.reservations = state
                .reservations
                .checked_add(1)
                .ok_or(FutureSpawnRejectReason::Unavailable)?;
        }
        let state_for_submit = Arc::clone(&self.state);
        let state_for_abandon = Arc::clone(&self.state);
        Ok(unsafe {
            SendDriverPermit::new(
                move |driver| {
                    let mut state = state_for_submit
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    state.reservations = state.reservations.saturating_sub(1);
                    state.drivers.push(driver);
                    state.driver_woken = true;
                    let wake = (state.drivers.is_empty() && state.reservations == 0)
                        .then(|| state.drain_waker.take())
                        .flatten();
                    drop(state);
                    if let Some(waker) = wake {
                        waker.wake();
                    }
                },
                move || {
                    let mut state = state_for_abandon
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    state.reservations = state.reservations.saturating_sub(1);
                    let wake = (state.drivers.is_empty() && state.reservations == 0)
                        .then(|| state.drain_waker.take())
                        .flatten();
                    drop(state);
                    if let Some(waker) = wake {
                        waker.wake();
                    }
                },
            )
        })
    }

    fn begin_close(&self) -> Result<FutureDrain, FutureDrainClaimed> {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if state.drain_claimed {
            return Err(FutureDrainClaimed);
        }
        state.drain_claimed = true;
        state.admission_closed = true;
        Ok(Box::pin(TestDrain {
            state: Arc::clone(&self.state),
        }))
    }
}

struct TestDrain {
    state: Arc<Mutex<TestExecutorState>>,
}

impl Future for TestDrain {
    type Output = Result<(), FutureDriverFailure>;

    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if state.drivers.is_empty() && state.reservations == 0 {
            Poll::Ready(Ok(()))
        } else {
            state.drain_waker = Some(context.waker().clone());
            Poll::Pending
        }
    }
}

/// Public test application backed by the shared runtime lifecycle.
pub struct TestApp {
    lifecycle: ApplicationLifecycle<TestPort>,
    executor: TestExecutor,
    windows: Vec<TestWindow>,
}

/// Consuming final-exit handle for [`TestApp`].
#[must_use = "poll TestExit until Exited or RetainedAtProcessBoundary"]
pub struct TestExit {
    lifecycle: Option<ApplicationLifecycleFinalExit<TestPort>>,
    executor: TestExecutor,
    windows: Vec<TestWindow>,
}

impl TestApp {
    /// Start one public application specification through the shared lifecycle.
    #[allow(private_bounds)]
    pub fn start<F, W>(spec: Spec<F>) -> Result<Self, TestStartFailure<F, W>>
    where
        F: FnOnce(&mut StartupCx<'_>) -> W,
        W: InitialWindows
            + InitialWindowsAdapter<Windows = W, Recovery = <W as InitialWindows>::Recovery>,
    {
        let (extensions, factory) = spec.into_parts();
        let executor = TestExecutor::new();
        let mut bootstrap = ApplicationLifecycleBootstrap::new_with_execution_ports(
            TestPort::new(),
            executor.dispatcher(),
            executor.spawner(),
        );
        if !extensions.is_empty() {
            match bootstrap.install_extensions(extensions) {
                LifecycleExtensionBatchInstallOutcome::Rejected { extensions, .. } => {
                    let spec = Spec::from_parts(extensions, factory);
                    let exit = TestExit::from_bootstrap(bootstrap, executor, Vec::new());
                    return Err(TestStartFailure::RejectedSpec {
                        spec,
                        error: TestStartError::ExtensionRejected,
                        exit: Box::new(exit),
                    });
                }
                LifecycleExtensionBatchInstallOutcome::Installed { .. } => {}
                LifecycleExtensionBatchInstallOutcome::RecoveryRequired { extensions, .. } => {
                    let exit = TestExit::from_recovery_bootstrap(bootstrap, executor, Vec::new());
                    return Err(TestStartFailure::RecoveryRequired {
                        factory: Some(factory),
                        extensions,
                        windows: <W as InitialWindowsAdapter>::empty_recovery(),
                        error: TestStartError::ExtensionRecoveryRequired,
                        exit: Box::new(exit),
                    });
                }
            }
        }

        let mut lifecycle = match bootstrap.attach_ui() {
            Ok(lifecycle) => lifecycle,
            Err(failure) => {
                let (bootstrap, _) = failure.into_parts();
                let exit = TestExit::from_bootstrap(bootstrap, executor, Vec::new());
                return Err(TestStartFailure::RecoveryRequired {
                    factory: Some(factory),
                    extensions: Vec::new(),
                    windows: <W as InitialWindowsAdapter>::empty_recovery(),
                    error: TestStartError::UiAuthorityRejected,
                    exit: Box::new(exit),
                });
            }
        };

        let windows = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut context = StartupCx::new();
            factory(&mut context)
        })) {
            Ok(windows) => windows,
            Err(payload) => {
                mem::forget(payload);
                let exit = TestExit::from_lifecycle(lifecycle, executor, Vec::new());
                return Err(TestStartFailure::RecoveryRequired {
                    factory: None,
                    extensions: Vec::new(),
                    windows: <W as InitialWindowsAdapter>::empty_recovery(),
                    error: TestStartError::RootFactoryPanicked,
                    exit: Box::new(exit),
                });
            }
        };

        let keys = match windows.validate() {
            Ok(keys) => keys,
            Err(error) => {
                let mapped = match error {
                    crate::application::InitialWindowSpecError::EmptyKey { member } => {
                        TestStartError::EmptyWindowKey { member }
                    }
                    crate::application::InitialWindowSpecError::DuplicateKey {
                        key,
                        first_member,
                        duplicate_member,
                    } => TestStartError::DuplicateWindowKey {
                        key,
                        first_member,
                        duplicate_member,
                    },
                };
                let exit = TestExit::from_lifecycle(lifecycle, executor, Vec::new());
                return Err(TestStartFailure::RejectedWindows {
                    windows,
                    error: mapped,
                    exit: Box::new(exit),
                });
            }
        };
        let metadata_and_requests = {
            let mut ids = slotmap::SlotMap::<AppWindowId, ()>::with_key();
            let mut bind = |index: usize, _key: WindowKey, _title: &str| {
                let raw = ids.insert(());
                InitialWindowBinding::new(
                    raw,
                    ScopeKey::from_u128((index as u128).saturating_add(1)),
                    None,
                    TEST_WINDOW_BOUNDS,
                )
            };
            windows.into_runtime_batch(&mut bind)
        };
        let (requests, metadata) = metadata_and_requests;
        let ui_metadata = metadata.clone();
        type RuntimeBatch<W> = <W as InitialWindowsAdapter>::RuntimeBatch;
        let opened = lifecycle.open_initial_window_static_batch::<RuntimeBatch<W>, _>(
            requests,
            move |context| {
                let roots = context
                    .take_static_roots::<RuntimeBatch<W>>()
                    .expect("the lifecycle authorizes the exact static root family once");
                let members = <W as InitialWindowsAdapter>::into_ui_batch(ui_metadata, roots);
                let (port, authorization) = context
                    .take_port_and_ui_authorization()
                    .expect("one lifecycle authorization covers the startup family");
                <W as InitialWindowsAdapter>::publish_ui_batch(
                    &mut port.ui,
                    authorization,
                    members,
                    LifecyclePortError::new(0x5445_0100),
                )
            },
        );

        match opened {
            LifecycleInitialWindowStaticOpenOutcome::Rejected { values, error } => {
                let windows = <W as InitialWindowsAdapter>::rebuild(metadata, values);
                let exit = TestExit::from_lifecycle(lifecycle, executor, Vec::new());
                Err(TestStartFailure::RejectedWindows {
                    windows,
                    error: TestStartError::WindowRejected {
                        member: error.member(),
                    },
                    exit: Box::new(exit),
                })
            }
            LifecycleInitialWindowStaticOpenOutcome::RecoveryRequired {
                windows: committed,
                values,
                error,
            } => {
                let recovery = <W as InitialWindowsAdapter>::rebuild_recovery(metadata, values);
                let exit_windows = keys
                    .iter()
                    .copied()
                    .zip(committed.iter().copied())
                    .map(|(key, id)| TestWindow { key, id })
                    .collect();
                let exit = TestExit::from_lifecycle(lifecycle, executor, exit_windows);
                Err(TestStartFailure::RecoveryRequired {
                    factory: None,
                    extensions: Vec::new(),
                    windows: recovery,
                    error: TestStartError::WindowRecoveryRequired {
                        member: error.member(),
                    },
                    exit: Box::new(exit),
                })
            }
            LifecycleInitialWindowStaticOpenOutcome::Committed { windows: committed } => {
                if committed.len() != keys.len() {
                    let exit_windows = keys
                        .iter()
                        .copied()
                        .zip(committed.iter().copied())
                        .map(|(key, id)| TestWindow { key, id })
                        .collect();
                    let exit = TestExit::from_lifecycle(lifecycle, executor, exit_windows);
                    return Err(TestStartFailure::RecoveryRequired {
                        factory: None,
                        extensions: Vec::new(),
                        windows: <W as InitialWindowsAdapter>::empty_recovery(),
                        error: TestStartError::Protocol,
                        exit: Box::new(exit),
                    });
                }
                let windows = keys
                    .into_iter()
                    .zip(committed)
                    .map(|(key, id)| TestWindow { key, id })
                    .collect();
                Ok(Self {
                    lifecycle,
                    executor,
                    windows,
                })
            }
        }
    }

    /// Borrow the focused Extension controller that native and web adapters must also project.
    pub fn extensions(&mut self) -> Controller<'_> {
        self.lifecycle.extension_controller()
    }

    /// Return the currently admitted Window handles in deterministic startup order.
    pub fn windows(&self) -> &[TestWindow] {
        &self.windows
    }

    pub fn window(&self, key: WindowKey) -> Option<TestWindow> {
        self.windows
            .iter()
            .copied()
            .find(|window| window.key == key)
    }

    /// Poll the deterministic executor and runtime async fixed point once.
    pub fn poll(&mut self) -> TestPollOutcome {
        let executor_progress = self.executor.poll_once();
        let runtime = self.lifecycle.poll_async_work();
        if matches!(runtime.state(), AsyncWorkState::RestartRequired) {
            return TestPollOutcome::RecoveryRequired;
        }
        let needs_repoll = runtime.needs_repoll() || self.executor.needs_poll();
        if executor_progress || runtime.made_progress() {
            TestPollOutcome::Progress { needs_repoll }
        } else {
            TestPollOutcome::Idle
        }
    }

    pub fn close_window(&mut self, window: TestWindow) -> TestWindowCloseOutcome {
        let outcome = self.lifecycle.close_window(window.id);
        self.map_window_close(window, outcome)
    }

    pub fn poll_window_close(&mut self, window: TestWindow) -> TestWindowCloseOutcome {
        let outcome = self.lifecycle.poll_window_close(window.id);
        self.map_window_close(window, outcome)
    }

    pub fn begin_final_exit(self) -> TestExit {
        TestExit::from_lifecycle(self.lifecycle, self.executor, self.windows)
    }

    fn map_window_close(
        &mut self,
        window: TestWindow,
        outcome: fret_runtime::lifecycle::LifecycleWindowCloseOutcome<LifecyclePortError>,
    ) -> TestWindowCloseOutcome {
        match outcome {
            fret_runtime::lifecycle::LifecycleWindowCloseOutcome::Rejected { .. } => {
                TestWindowCloseOutcome::Rejected
            }
            fret_runtime::lifecycle::LifecycleWindowCloseOutcome::Pending { .. } => {
                TestWindowCloseOutcome::Pending
            }
            fret_runtime::lifecycle::LifecycleWindowCloseOutcome::Closed { .. } => {
                self.windows.retain(|candidate| *candidate != window);
                TestWindowCloseOutcome::Closed
            }
            fret_runtime::lifecycle::LifecycleWindowCloseOutcome::RecoveryRequired {
                closed,
                ..
            } => {
                if closed {
                    self.windows.retain(|candidate| *candidate != window);
                }
                TestWindowCloseOutcome::RecoveryRequired { closed }
            }
        }
    }
}

impl TestExit {
    fn from_bootstrap(
        bootstrap: ApplicationLifecycleBootstrap<TestPort>,
        executor: TestExecutor,
        windows: Vec<TestWindow>,
    ) -> Self {
        Self::from_final_exit(bootstrap.begin_cancelled_final_exit(), executor, windows)
    }

    fn from_recovery_bootstrap(
        bootstrap: ApplicationLifecycleBootstrap<TestPort>,
        executor: TestExecutor,
        windows: Vec<TestWindow>,
    ) -> Self {
        let lifecycle = match bootstrap.begin_final_exit() {
            Ok(lifecycle) => lifecycle,
            Err(rejected) => rejected.into_bootstrap().begin_cancelled_final_exit(),
        };
        Self::from_final_exit(lifecycle, executor, windows)
    }

    fn from_lifecycle(
        lifecycle: ApplicationLifecycle<TestPort>,
        executor: TestExecutor,
        windows: Vec<TestWindow>,
    ) -> Self {
        Self::from_final_exit(lifecycle.begin_final_exit(), executor, windows)
    }

    fn from_final_exit(
        lifecycle: ApplicationLifecycleFinalExit<TestPort>,
        executor: TestExecutor,
        windows: Vec<TestWindow>,
    ) -> Self {
        Self {
            lifecycle: Some(lifecycle),
            executor,
            windows,
        }
    }

    pub fn poll(&mut self) -> TestExitOutcome {
        let Some(lifecycle) = self.lifecycle.as_mut() else {
            return TestExitOutcome::Exited;
        };
        let mut outcome = lifecycle.poll();
        if matches!(outcome, LifecycleFinalExitOutcome::Pending { .. }) && self.executor.poll_once()
        {
            outcome = lifecycle.poll();
        }
        match outcome {
            LifecycleFinalExitOutcome::Pending {
                window,
                needs_repoll,
                ..
            } => TestExitOutcome::Pending {
                window: window.and_then(|id| {
                    self.windows
                        .iter()
                        .copied()
                        .find(|candidate| candidate.id == id)
                }),
                needs_repoll: needs_repoll || self.executor.needs_poll(),
            },
            LifecycleFinalExitOutcome::Exited => TestExitOutcome::Exited,
            LifecycleFinalExitOutcome::ExitedWithFailure {
                leaked_unknown_targets,
                ..
            } => TestExitOutcome::ExitedWithFailure {
                leaked_unknown_targets,
            },
            LifecycleFinalExitOutcome::RetainedAtProcessBoundary {
                blocked_windows,
                leaked_unknown_targets,
                ..
            } => TestExitOutcome::RetainedAtProcessBoundary {
                blocked_windows,
                leaked_unknown_targets,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::future::poll_fn;
    use std::rc::Rc;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::task::Poll;

    use super::{
        TestApp, TestExit, TestExitOutcome, TestPollOutcome, TestStartError, TestStartFailure,
        TestWindowCloseOutcome,
    };
    use crate::application::{WindowKey, new};
    use crate::extension::{ExtensionId, LocalContributionKey, Version, subscription, task};
    use crate::sources::{SourceSubmitErrorKind, byte_channel};
    use crate::{Extension, IntoElement, View, ViewCx};

    struct CountingView {
        renders: Rc<Cell<usize>>,
    }

    impl View for CountingView {
        fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            self.renders.set(self.renders.get().saturating_add(1));
            "counting"
        }
    }

    struct DroppingView {
        drops: Rc<Cell<usize>>,
    }

    impl Drop for DroppingView {
        fn drop(&mut self) {
            self.drops.set(self.drops.get().saturating_add(1));
        }
    }

    impl View for DroppingView {
        fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            "dropping"
        }
    }

    struct TaskFutureDropProbe(Arc<AtomicBool>);

    impl Drop for TaskFutureDropProbe {
        fn drop(&mut self) {
            self.0.store(true, Ordering::SeqCst);
        }
    }

    fn assert_clean_exit(mut exit: TestExit) {
        for _ in 0..32 {
            match exit.poll() {
                TestExitOutcome::Pending { .. } => {}
                TestExitOutcome::Exited => return,
                outcome => panic!("expected a clean TestApp exit, got {outcome:?}"),
            }
        }
        panic!("TestApp final exit did not reach a terminal state");
    }

    #[test]
    fn test_app_uses_the_shared_lifecycle_for_multi_window_start_close_and_exit() {
        let first_renders = Rc::new(Cell::new(0));
        let second_renders = Rc::new(Cell::new(0));
        let spec = new({
            let first_renders = Rc::clone(&first_renders);
            let second_renders = Rc::clone(&second_renders);
            move |cx| {
                (
                    cx.window(
                        WindowKey::new("main"),
                        CountingView {
                            renders: first_renders,
                        },
                    )
                    .title("Fret"),
                    cx.window(
                        WindowKey::new("logs"),
                        CountingView {
                            renders: second_renders,
                        },
                    ),
                )
            }
        });

        let mut app = TestApp::start(spec)
            .unwrap_or_else(|failure| panic!("TestApp startup failed: {failure:?}"));

        assert_eq!(first_renders.get(), 1);
        assert_eq!(second_renders.get(), 1);
        assert_eq!(app.windows().len(), 2);
        let main = app
            .window(WindowKey::new("main"))
            .expect("the main Window is lifecycle-owned");
        assert_eq!(main.key(), WindowKey::new("main"));

        let mut close = app.close_window(main);
        for _ in 0..8 {
            match close {
                TestWindowCloseOutcome::Pending => close = app.poll_window_close(main),
                TestWindowCloseOutcome::Closed => break,
                outcome => panic!("expected a clean Window close, got {outcome:?}"),
            }
        }
        assert!(matches!(close, TestWindowCloseOutcome::Closed));
        assert!(app.window(WindowKey::new("main")).is_none());
        assert_eq!(app.windows().len(), 1);

        assert_clean_exit(app.begin_final_exit());
    }

    #[test]
    fn duplicate_window_key_returns_complete_public_window_values() {
        let drops = Rc::new(Cell::new(0));
        let spec = new({
            let drops = Rc::clone(&drops);
            move |cx| {
                (
                    cx.window(
                        WindowKey::new("duplicate"),
                        DroppingView {
                            drops: Rc::clone(&drops),
                        },
                    )
                    .title("First"),
                    cx.window(
                        WindowKey::new("duplicate"),
                        DroppingView {
                            drops: Rc::clone(&drops),
                        },
                    )
                    .title("Second"),
                )
            }
        });

        let failure = match TestApp::start(spec) {
            Ok(_) => panic!("duplicate keys must reject before intake"),
            Err(failure) => failure,
        };
        let (first, second, exit) = match failure {
            TestStartFailure::RejectedWindows {
                windows: (first, second),
                error:
                    TestStartError::DuplicateWindowKey {
                        key,
                        first_member: 0,
                        duplicate_member: 1,
                    },
                exit,
            } => {
                assert_eq!(key, WindowKey::new("duplicate"));
                (first, second, exit)
            }
            failure => panic!("unexpected duplicate-key disposition: {failure:?}"),
        };
        assert_eq!(first.title_text(), "First");
        assert_eq!(second.title_text(), "Second");
        assert_eq!(drops.get(), 0);
        assert_clean_exit(*exit);
        drop(first);
        drop(second);
        assert_eq!(drops.get(), 2);
    }

    #[test]
    fn empty_window_key_returns_the_complete_public_window_value() {
        let drops = Rc::new(Cell::new(0));
        let spec = new({
            let drops = Rc::clone(&drops);
            move |cx| {
                cx.window(
                    WindowKey::new(""),
                    DroppingView {
                        drops: Rc::clone(&drops),
                    },
                )
                .title("Untitled")
            }
        });

        let failure = match TestApp::start(spec) {
            Ok(_) => panic!("an empty Window key must reject before intake"),
            Err(failure) => failure,
        };
        let (window, exit) = match failure {
            TestStartFailure::RejectedWindows {
                windows,
                error: TestStartError::EmptyWindowKey { member: 0 },
                exit,
            } => (windows, exit),
            failure => panic!("unexpected empty-key disposition: {failure:?}"),
        };
        assert_eq!(window.key(), WindowKey::new(""));
        assert_eq!(window.title_text(), "Untitled");
        assert_eq!(drops.get(), 0);
        assert_clean_exit(*exit);
        drop(window);
        assert_eq!(drops.get(), 1);
    }

    #[test]
    fn extension_preflight_rejection_returns_the_complete_spec_and_cancelled_lifecycle() {
        const EXTENSION: ExtensionId =
            ExtensionId::from_u128(0x5445_5354_0000_0000_0000_0000_0000_0001);

        fn extension() -> Extension {
            Extension::builder(EXTENSION, "duplicate-test-extension", Version::new(1, 0, 0))
                .expect("the test Extension identity is valid")
                .finish()
                .expect("an empty managed Extension has no unbound slots")
        }

        let factory_calls = Rc::new(Cell::new(0_usize));
        let spec = new({
            let factory_calls = Rc::clone(&factory_calls);
            move |cx| {
                factory_calls.set(factory_calls.get().saturating_add(1));
                cx.window(
                    WindowKey::new("main"),
                    CountingView {
                        renders: Rc::new(Cell::new(0)),
                    },
                )
            }
        })
        .extensions([extension(), extension()]);

        let failure = match TestApp::start(spec) {
            Ok(_) => panic!("duplicate Extension IDs must reject"),
            Err(failure) => failure,
        };
        let (spec, exit) = match failure {
            TestStartFailure::RejectedSpec {
                spec,
                error: TestStartError::ExtensionRejected,
                exit,
            } => (spec, exit),
            failure => panic!("unexpected Extension rejection disposition: {failure:?}"),
        };
        let (extensions, factory) = spec.into_parts();
        assert_eq!(extensions.len(), 2);
        assert_eq!(factory_calls.get(), 0);
        drop(extensions);
        drop(factory);
        assert_clean_exit(*exit);
    }

    #[test]
    fn managed_async_work_runs_and_final_exit_cancels_through_test_executor() {
        const EXTENSION: ExtensionId =
            ExtensionId::from_u128(0x5445_5354_0000_0000_0000_0000_0000_0010);
        const TASK: LocalContributionKey =
            LocalContributionKey::from_u128(0x5445_5354_0000_0000_0000_0000_0000_0011);
        const SUBSCRIPTION: LocalContributionKey =
            LocalContributionKey::from_u128(0x5445_5354_0000_0000_0000_0000_0000_0012);

        let task_started = Arc::new(AtomicBool::new(false));
        let task_released = Arc::new(AtomicBool::new(false));
        let events = Arc::new(AtomicUsize::new(0));
        let mut builder = Extension::builder(
            EXTENSION,
            "test-app-managed-async-work",
            Version::new(1, 0, 0),
        )
        .expect("the managed-work Extension identity is valid");
        let task_started_by_driver = Arc::clone(&task_started);
        let task_released_by_driver = Arc::clone(&task_released);
        builder
            .task(TASK)
            .expect("the test Extension declares one managed Task")
            .bind(task::run(
                "TestApp managed Task",
                move |_cancellation| async move {
                    task_started_by_driver.store(true, Ordering::SeqCst);
                    let _drop_probe = TaskFutureDropProbe(task_released_by_driver);
                    poll_fn(|_| Poll::<()>::Pending).await
                },
            ))
            .expect("the managed Task recipe belongs to its declared slot");
        let (sender, source) = byte_channel();
        let events_by_callback = Arc::clone(&events);
        builder
            .subscription(SUBSCRIPTION)
            .expect("the test Extension declares one managed Subscription")
            .bind(subscription::listen(
                "TestApp managed Subscription",
                source,
                move |event, _cx| {
                    assert_eq!(&*event, b"event");
                    events_by_callback.fetch_add(1, Ordering::SeqCst);
                    Ok(())
                },
            ))
            .expect("the managed Subscription recipe belongs to its declared slot");
        let extension = builder
            .finish()
            .expect("every managed declaration has one recipe");
        let spec = new(|cx| {
            cx.window(
                WindowKey::new("main"),
                CountingView {
                    renders: Rc::new(Cell::new(0)),
                },
            )
        })
        .extension(extension);

        let mut app = TestApp::start(spec)
            .unwrap_or_else(|failure| panic!("managed-work TestApp startup failed: {failure:?}"));
        assert!(!task_started.load(Ordering::SeqCst));
        assert_eq!(
            app.poll(),
            TestPollOutcome::Progress {
                needs_repoll: false,
            }
        );
        assert!(task_started.load(Ordering::SeqCst));
        assert!(!task_released.load(Ordering::SeqCst));
        assert_eq!(app.poll(), TestPollOutcome::Idle);

        sender
            .try_send(Arc::<[u8]>::from(&b"event"[..]))
            .expect("the active managed Subscription accepts one event");
        for _ in 0..8 {
            assert!(!matches!(app.poll(), TestPollOutcome::RecoveryRequired));
            if events.load(Ordering::SeqCst) == 1 {
                break;
            }
        }
        assert_eq!(events.load(Ordering::SeqCst), 1);

        assert_clean_exit(app.begin_final_exit());
        assert!(task_released.load(Ordering::SeqCst));
        assert_eq!(
            sender
                .try_send(Arc::<[u8]>::from(&b"late"[..]))
                .expect_err("final exit closes the managed source")
                .kind(),
            SourceSubmitErrorKind::Closed
        );
    }
}
