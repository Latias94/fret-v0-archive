//! Deterministic public test adapter over the shared Fret lifecycle.
//!
//! The adapter deliberately owns no second Application model. It only supplies a small
//! cooperative scheduler and a fail-safe platform/UI port to the runtime lifecycle kernel.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::mem;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Context, Poll, Wake, Waker};

use fret_core::{
    AppWindowId, Event, KeyCode, MaterialDescriptor, MaterialId, MaterialRegistrationError,
    Modifiers, MouseButton, PathCommand, PathConstraints, PathId, PathMetrics, PathStyle, Point,
    PointerEvent, PointerId, PointerType, Px, Rect, Size, SvgId, TextBlobId, TextConstraints,
    TextInput, TextMetrics,
};
use fret_runtime::execution::{
    DispatchPriority, Dispatcher, DispatcherHandle, FutureDrain, FutureDrainClaimed,
    FutureDriverFailure, FutureSpawnRejectReason, FutureSpawnRejected, FutureSpawner,
    FutureSpawnerHandle, Runnable, SendDriver, SendDriverPermit,
};
use fret_runtime::lifecycle::{
    ApplicationLifecycle, ApplicationLifecycleBootstrap, ApplicationLifecycleFinalExit,
    ApplicationLifecycleInputPort, ApplicationLifecyclePort, LifecycleApplicationStartupError,
    LifecycleApplicationStartupOutcome, LifecycleFinalExitOutcome,
    LifecycleInitialWindowStaticOpenOutcome, LifecyclePortError, LifecycleWindowEventOutcome,
    LifecycleWindowFrameOutcome, LifecycleWindowId, LifecycleWindowInvalidationBatch,
    LifecycleWindowPublication, LifecycleWindowRetirement, LifecycleWindowRetirementToken,
};
use fret_runtime::resource::ScopeKey;
use fret_runtime::window_publication::WindowUiAuthority;
use fret_runtime::{Application, AsyncWorkState, CommandId, Effect, Extension};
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
    Protocol,
}

/// Typed value/custody disposition for one failed [`TestApp::start`] attempt.
#[must_use = "a failed TestApp startup retains a value or an explicit final-exit handle"]
pub enum TestStartFailure<F, W: InitialWindows> {
    /// The App Resource or Extension startup batch was rejected before committed mutation. The
    /// complete author specification can be retried unchanged after the returned exit reaches a
    /// terminal state.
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
        /// The complete specification when every startup value remained caller-owned.
        spec: Option<Box<Spec<F>>>,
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

/// Compact result of rebuilding every currently invalidated test Window once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
#[must_use = "a rejected frame must be retried and recovery must be handled"]
pub enum TestFrameOutcome {
    Idle,
    Published {
        windows: usize,
    },
    Rejected {
        window: TestWindow,
        published: usize,
    },
    RecoveryRequired {
        window: Option<TestWindow>,
        published: usize,
    },
}

/// Compact result of one complete pointer or key press routed through the current Window publication.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum TestPressOutcome {
    Pressed,
    Rejected,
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

#[derive(Default)]
struct TestPortObservations {
    commands: HashMap<AppWindowId, VecDeque<CommandId>>,
    focused_test_ids: HashMap<AppWindowId, Arc<str>>,
    published_test_ids: HashMap<AppWindowId, Vec<Arc<str>>>,
}

pub(crate) struct TestUiServices;

impl fret_core::TextService for TestUiServices {
    fn prepare(
        &mut self,
        _input: &TextInput,
        _constraints: TextConstraints,
    ) -> (TextBlobId, TextMetrics) {
        (
            TextBlobId::default(),
            TextMetrics {
                size: Size::new(Px(10.0), Px(10.0)),
                baseline: Px(8.0),
            },
        )
    }

    fn release(&mut self, _blob: TextBlobId) {}
}

impl fret_core::PathService for TestUiServices {
    fn prepare(
        &mut self,
        _commands: &[PathCommand],
        _style: PathStyle,
        _constraints: PathConstraints,
    ) -> (PathId, PathMetrics) {
        (PathId::default(), PathMetrics::default())
    }

    fn release(&mut self, _path: PathId) {}
}

impl fret_core::SvgService for TestUiServices {
    fn register_svg(&mut self, _bytes: &[u8]) -> SvgId {
        SvgId::default()
    }

    fn unregister_svg(&mut self, _svg: SvgId) -> bool {
        false
    }
}

impl fret_core::MaterialService for TestUiServices {
    fn register_material(
        &mut self,
        _descriptor: MaterialDescriptor,
    ) -> Result<MaterialId, MaterialRegistrationError> {
        Err(MaterialRegistrationError::Unsupported)
    }

    fn unregister_material(&mut self, _material: MaterialId) -> bool {
        false
    }
}

struct TestPort {
    ui: LifecycleWindowUiStore,
    services: TestUiServices,
    retirements: HashMap<u64, TestRetirement>,
    observations: Rc<RefCell<TestPortObservations>>,
}

impl TestPort {
    fn new() -> (Self, Rc<RefCell<TestPortObservations>>) {
        let observations = Rc::new(RefCell::new(TestPortObservations::default()));
        (
            Self {
                ui: LifecycleWindowUiStore::new(),
                services: TestUiServices,
                retirements: HashMap::new(),
                observations: Rc::clone(&observations),
            },
            observations,
        )
    }
}

impl ApplicationLifecyclePort for TestPort {
    type WindowTarget = TestTarget;

    fn check_initial_window_target(
        &mut self,
        _target: &mut Self::WindowTarget,
    ) -> Result<(), LifecyclePortError> {
        Ok(())
    }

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
        match self.ui.poll_window_retirement(
            app,
            &mut self.services,
            authority,
            &mut active.prepared,
        ) {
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

impl ApplicationLifecycleInputPort for TestPort {
    fn republish_window(
        &mut self,
        app: &mut Application,
        authority: &WindowUiAuthority,
        target: &mut Self::WindowTarget,
        window: LifecycleWindowId,
        invalidations: &LifecycleWindowInvalidationBatch,
    ) -> Result<fret_runtime::window_publication::WindowPublicationId, LifecyclePortError> {
        if target.platform_window != window.platform_window() {
            return Err(LifecyclePortError::new(0x5445_0010));
        }
        let publication = self
            .ui
            .republish_window(
                app,
                &mut self.services,
                authority,
                window.platform_window(),
                invalidations,
            )
            .map_err(|_| LifecyclePortError::new(0x5445_0012))?;
        let snapshot = self
            .ui
            .current_snapshot(app, authority, window.platform_window())
            .map_err(|_| LifecyclePortError::new(0x5445_0013))?
            .ok_or(LifecyclePortError::new(0x5445_0014))?;
        let mut observations = self.observations.borrow_mut();
        observations.published_test_ids.insert(
            window.platform_window(),
            snapshot.published_test_ids().to_vec(),
        );
        match snapshot.focused_test_id() {
            Some(test_id) => {
                observations
                    .focused_test_ids
                    .insert(window.platform_window(), Arc::from(test_id));
            }
            None => {
                observations
                    .focused_test_ids
                    .remove(&window.platform_window());
            }
        }
        Ok(publication)
    }

    fn dispatch_window_event(
        &mut self,
        app: &mut Application,
        authority: &WindowUiAuthority,
        target: &mut Self::WindowTarget,
        window: LifecycleWindowId,
        publication: LifecycleWindowPublication,
        event: &Event,
    ) -> Result<(), LifecyclePortError> {
        if target.platform_window != window.platform_window() {
            return Err(LifecyclePortError::new(0x5445_0008));
        }
        authority
            .validate(app)
            .map_err(|_| LifecyclePortError::new(0x5445_0009))?;
        let LifecycleWindowPublication::Known(expected_publication) = publication else {
            return Err(LifecyclePortError::new(0x5445_000a));
        };
        let current = self
            .ui
            .current_snapshot(app, authority, window.platform_window())
            .map_err(|_| LifecyclePortError::new(0x5445_000b))?;
        if current.as_ref().map(|snapshot| snapshot.publication_id()) != Some(expected_publication)
        {
            return Err(LifecyclePortError::new(0x5445_000c));
        }
        if matches!(
            event,
            Event::Pointer(PointerEvent::Down { .. }) | Event::KeyDown { .. }
        ) {
            self.ui
                .layout_window_for_input(
                    app,
                    authority,
                    window.platform_window(),
                    &mut self.services,
                    TEST_WINDOW_BOUNDS,
                    1.0,
                )
                .map_err(|_| LifecyclePortError::new(0x5445_000d))?;
        }
        self.ui
            .dispatch_window_event(
                app,
                authority,
                window.platform_window(),
                &mut self.services,
                event,
            )
            .map_err(|_| LifecyclePortError::new(0x5445_000e))?;

        let focused_test_id = self
            .ui
            .current_snapshot(app, authority, window.platform_window())
            .map_err(|_| LifecyclePortError::new(0x5445_000f))?
            .and_then(|snapshot| snapshot.focused_test_id().map(Arc::<str>::from));
        let effects = app.flush_effects();
        let mut observations = self.observations.borrow_mut();
        match focused_test_id {
            Some(test_id) => {
                observations
                    .focused_test_ids
                    .insert(window.platform_window(), test_id);
            }
            None => {
                observations
                    .focused_test_ids
                    .remove(&window.platform_window());
            }
        }
        for effect in effects {
            if let Effect::Command {
                window: Some(window),
                command,
            } = effect
            {
                observations
                    .commands
                    .entry(window)
                    .or_default()
                    .push_back(command);
            }
        }
        Ok(())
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
    observations: Rc<RefCell<TestPortObservations>>,
    next_pointer_id: u64,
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
        let (resources, extensions, factory) = spec.into_parts();
        let executor = TestExecutor::new();
        let (port, observations) = TestPort::new();
        let mut bootstrap = ApplicationLifecycleBootstrap::new_with_execution_ports(
            port,
            executor.dispatcher(),
            executor.spawner(),
        );
        match bootstrap.install_application_resources_and_extensions(resources, extensions) {
            LifecycleApplicationStartupOutcome::Rejected {
                resources,
                extensions,
                error,
            } => {
                let error = match error {
                    LifecycleApplicationStartupError::Resource(_) => {
                        TestStartError::ApplicationResourceRejected
                    }
                    LifecycleApplicationStartupError::Extension(_) => {
                        TestStartError::ExtensionRejected
                    }
                    LifecycleApplicationStartupError::ResourcePanic => {
                        TestStartError::ApplicationResourceRecoveryRequired
                    }
                    LifecycleApplicationStartupError::ExtensionPanic => {
                        TestStartError::ExtensionRecoveryRequired
                    }
                };
                let spec = Spec::from_parts(resources, extensions, factory);
                let exit = TestExit::from_bootstrap(bootstrap, executor, Vec::new());
                return Err(TestStartFailure::RejectedSpec {
                    spec,
                    error,
                    exit: Box::new(exit),
                });
            }
            LifecycleApplicationStartupOutcome::Installed { .. } => {}
            LifecycleApplicationStartupOutcome::RecoveryRequired {
                resources,
                extensions,
                error,
            } => {
                let mapped_error = match error {
                    LifecycleApplicationStartupError::Resource(_)
                    | LifecycleApplicationStartupError::ResourcePanic => {
                        TestStartError::ApplicationResourceRecoveryRequired
                    }
                    LifecycleApplicationStartupError::Extension(_)
                    | LifecycleApplicationStartupError::ExtensionPanic => {
                        TestStartError::ExtensionRecoveryRequired
                    }
                };
                let (spec, factory, extensions) = match resources {
                    Some(resources) => (
                        Some(Box::new(Spec::from_parts(resources, extensions, factory))),
                        None,
                        Vec::new(),
                    ),
                    None => (None, Some(factory), extensions),
                };
                let exit = TestExit::from_recovery_bootstrap(bootstrap, executor, Vec::new());
                return Err(TestStartFailure::RecoveryRequired {
                    spec,
                    factory,
                    extensions,
                    windows: <W as InitialWindowsAdapter>::empty_recovery(),
                    error: mapped_error,
                    exit: Box::new(exit),
                });
            }
        }

        let mut lifecycle = match bootstrap.attach_ui() {
            Ok(lifecycle) => lifecycle,
            Err(failure) => {
                let (bootstrap, _) = failure.into_parts();
                let exit = TestExit::from_bootstrap(bootstrap, executor, Vec::new());
                return Err(TestStartFailure::RecoveryRequired {
                    spec: None,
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
                    spec: None,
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
                let (outcome, initial_test_ids) = <W as InitialWindowsAdapter>::publish_ui_batch(
                    &mut port.ui,
                    authorization,
                    members,
                    LifecyclePortError::new(0x5445_0100),
                    true,
                );
                if let Some(initial_test_ids) = initial_test_ids {
                    port.observations
                        .borrow_mut()
                        .published_test_ids
                        .extend(initial_test_ids);
                }
                outcome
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
                    spec: None,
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
                        spec: None,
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
                    observations,
                    next_pointer_id: 1,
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

    /// Rebuild every Window invalidated by accepted Entity or Resource updates.
    ///
    /// A reversible authoring rejection remains retryable on the next call. A failed rebuild that
    /// crossed a head commit or runtime first fault is reported as recovery-required.
    pub fn frame(&mut self) -> TestFrameOutcome {
        match self.lifecycle.republish_invalidated_windows() {
            LifecycleWindowFrameOutcome::Idle => TestFrameOutcome::Idle,
            LifecycleWindowFrameOutcome::Published { windows } => {
                TestFrameOutcome::Published { windows }
            }
            LifecycleWindowFrameOutcome::Rejected { window, published } => {
                let window = self
                    .windows
                    .iter()
                    .copied()
                    .find(|candidate| candidate.id == window)
                    .expect("a rejected lifecycle frame names one admitted test Window");
                TestFrameOutcome::Rejected { window, published }
            }
            LifecycleWindowFrameOutcome::RecoveryRequired { window, published } => {
                let window = window.and_then(|window| {
                    self.windows
                        .iter()
                        .copied()
                        .find(|candidate| candidate.id == window)
                });
                TestFrameOutcome::RecoveryRequired { window, published }
            }
        }
    }

    /// Dispatch one complete primary-button press at a logical-pixel position.
    ///
    /// Both pointer events traverse the current published UI product. The adapter performs the
    /// deterministic layout required for hit testing before the pointer-down event.
    pub fn press_at(&mut self, window: TestWindow, x: f32, y: f32) -> TestPressOutcome {
        if !x.is_finite() || !y.is_finite() {
            return TestPressOutcome::Rejected;
        }
        let pointer_id = PointerId(self.next_pointer_id);
        self.next_pointer_id = self.next_pointer_id.wrapping_add(1).max(1);
        let position = Point::new(Px(x), Px(y));
        let down = Event::Pointer(PointerEvent::Down {
            pointer_id,
            position,
            button: MouseButton::Left,
            modifiers: Default::default(),
            click_count: 1,
            pointer_type: PointerType::Mouse,
        });
        match self.lifecycle.dispatch_window_event(window.id, &down) {
            LifecycleWindowEventOutcome::Dispatched => {}
            LifecycleWindowEventOutcome::Rejected => return TestPressOutcome::Rejected,
            LifecycleWindowEventOutcome::RecoveryRequired => {
                return TestPressOutcome::RecoveryRequired;
            }
        }
        let up = Event::Pointer(PointerEvent::Up {
            pointer_id,
            position,
            button: MouseButton::Left,
            modifiers: Default::default(),
            is_click: true,
            click_count: 1,
            pointer_type: PointerType::Mouse,
        });
        match self.lifecycle.dispatch_window_event(window.id, &up) {
            LifecycleWindowEventOutcome::Dispatched => TestPressOutcome::Pressed,
            LifecycleWindowEventOutcome::Rejected => TestPressOutcome::Rejected,
            LifecycleWindowEventOutcome::RecoveryRequired => TestPressOutcome::RecoveryRequired,
        }
    }

    /// Dispatch one non-repeating key-down followed by key-up through the current publication.
    ///
    /// Use [`crate::commands::KeyCode`] and [`crate::commands::Modifiers`] without importing an
    /// internal owner crate. Layout precedes key-down so first-input focus and modal routing use
    /// current geometry. `Pressed` means both events were admitted; it does not imply activation.
    pub fn press_key(
        &mut self,
        window: TestWindow,
        key: KeyCode,
        modifiers: Modifiers,
    ) -> TestPressOutcome {
        for event in [
            Event::KeyDown {
                key,
                modifiers,
                repeat: false,
            },
            Event::KeyUp { key, modifiers },
        ] {
            match self.lifecycle.dispatch_window_event(window.id, &event) {
                LifecycleWindowEventOutcome::Dispatched => {}
                LifecycleWindowEventOutcome::Rejected => return TestPressOutcome::Rejected,
                LifecycleWindowEventOutcome::RecoveryRequired => {
                    return TestPressOutcome::RecoveryRequired;
                }
            }
        }
        TestPressOutcome::Pressed
    }

    /// Drain commands observed while routing input for one live Window since the previous call.
    pub fn take_commands(&mut self, window: TestWindow) -> Vec<CommandId> {
        if !self.windows.contains(&window) {
            return Vec::new();
        }
        self.observations
            .borrow_mut()
            .commands
            .remove(&window.id.platform_window())
            .map(|commands| commands.into_iter().collect())
            .unwrap_or_default()
    }

    /// Return the stable `test_id` observed after the most recent routed input or frame rebuild.
    ///
    /// The adapter intentionally does not expose the underlying element identity.
    pub fn focused_test_id(&self, window: TestWindow) -> Option<Arc<str>> {
        if !self.windows.contains(&window) {
            return None;
        }
        self.observations
            .borrow()
            .focused_test_ids
            .get(&window.id.platform_window())
            .cloned()
    }

    /// Return stable test identities from the initial publication or latest successful frame rebuild.
    ///
    /// Initial identities are available immediately after [`Self::start`] without extra rendering.
    pub fn published_test_ids(&self, window: TestWindow) -> Vec<Arc<str>> {
        if !self.windows.contains(&window) {
            return Vec::new();
        }
        self.observations
            .borrow()
            .published_test_ids
            .get(&window.id.platform_window())
            .cloned()
            .unwrap_or_default()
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
                self.clear_window_observations(window);
                TestWindowCloseOutcome::Closed
            }
            fret_runtime::lifecycle::LifecycleWindowCloseOutcome::RecoveryRequired {
                closed,
                ..
            } => {
                if closed {
                    self.windows.retain(|candidate| *candidate != window);
                    self.clear_window_observations(window);
                }
                TestWindowCloseOutcome::RecoveryRequired { closed }
            }
        }
    }

    fn clear_window_observations(&self, window: TestWindow) {
        let mut observations = self.observations.borrow_mut();
        observations.commands.remove(&window.id.platform_window());
        observations
            .focused_test_ids
            .remove(&window.id.platform_window());
        observations
            .published_test_ids
            .remove(&window.id.platform_window());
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
    use std::cell::{Cell, RefCell};
    use std::future::poll_fn;
    use std::rc::Rc;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::task::Poll;

    use fret_core::Px;
    use fret_runtime::Entity;
    use fret_runtime::entity::EntityId;
    use fret_ui::action::ActivateReason;
    use fret_ui::authoring::ElementNode;
    use fret_ui::authoring::pressable;
    use fret_ui::element::{
        ColumnProps, ElementKind, LayoutStyle, Length, PressableProps, SizeStyle, TextProps,
    };
    use fret_ui::{ActivateOutcome, AuthoringError, ParentElement};

    use super::{
        LifecycleFinalExitOutcome, TestApp, TestExit, TestExitOutcome, TestFrameOutcome,
        TestPollOutcome, TestPressOutcome, TestStartError, TestStartFailure,
        TestWindowCloseOutcome,
    };
    use crate::application::{WindowKey, new};
    use crate::extension::{
        ExtensionId, LocalContributionKey, Version, scoped_resource, subscription, task,
    };
    use crate::resource::{Mutation, ResourceId, ResourceScopes};
    use crate::sources::{SourceSubmitErrorKind, byte_channel};
    use crate::{Extension, IntoElement, Resource, View, ViewCx};

    const WINDOW_COUNTER: Resource<u64> = Resource::transient(
        ResourceId::from_u128(0x5445_5354_0000_0000_0000_0000_0000_0022),
        "test-app-window-counter",
        ResourceScopes::WINDOW,
    );
    const APP_COUNTER: Resource<u64> = Resource::transient(
        ResourceId::from_u128(0x5445_5354_0000_0000_0000_0000_0000_0023),
        "test-app-shared-counter",
        ResourceScopes::APP,
    );
    const MUTATION_EXTENSION: ExtensionId =
        ExtensionId::from_u128(0x5445_5354_0000_0000_0000_0000_0000_0024);
    const MUTATION_FACTORY: LocalContributionKey =
        LocalContributionKey::from_u128(0x5445_5354_0000_0000_0000_0000_0000_0025);
    const MUTATION_OPERATION: LocalContributionKey =
        LocalContributionKey::from_u128(0x5445_5354_0000_0000_0000_0000_0000_0026);
    const EXTENSION_WINDOW_COUNTER: Resource<u64> = Resource::transient(
        ResourceId::from_u128(0x5445_5354_0000_0000_0000_0000_0000_0027),
        "test-app-extension-window-counter",
        ResourceScopes::WINDOW,
    )
    .provided_by_extension(MUTATION_EXTENSION);
    const EXTENSION_WINDOW_INCREMENT: Mutation<u64> = Mutation::new(
        MUTATION_OPERATION,
        MUTATION_FACTORY,
        EXTENSION_WINDOW_COUNTER,
    );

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

    struct DynamicTabView {
        label: u64,
        drops: Rc<Cell<usize>>,
    }

    impl Drop for DynamicTabView {
        fn drop(&mut self) {
            self.drops.set(self.drops.get().saturating_add(1));
        }
    }

    impl View for DynamicTabView {
        fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            let mut props = test_pressable_props();
            props.enabled = false;
            props.focusable = false;
            props.a11y.test_id = Some(Arc::from(format!("test.workspace.tab.{}", self.label)));
            pressable(props).child(TextProps::new(format!("tab {}", self.label)))
        }
    }

    struct DynamicWorkspaceView {
        tabs: Vec<(u64, Entity<DynamicTabView>)>,
        next_label: u64,
        operation: usize,
        snapshots: Rc<RefCell<Vec<Vec<EntityId>>>>,
        child_drops: Rc<Cell<usize>>,
    }

    fn test_pressable_props() -> PressableProps {
        PressableProps {
            layout: LayoutStyle {
                size: SizeStyle {
                    width: Length::Px(Px(120.0)),
                    height: Length::Px(Px(48.0)),
                    ..Default::default()
                },
                ..Default::default()
            },
            ..Default::default()
        }
    }

    impl View for DynamicWorkspaceView {
        fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            let control = pressable(test_pressable_props())
                .on_activate(cx.listener(|view, reason, cx| {
                    assert_eq!(reason, ActivateReason::Pointer);
                    match view.operation {
                        0 | 1 => {
                            let label = view.next_label;
                            view.next_label = view.next_label.saturating_add(1);
                            let tab = cx
                                .try_new_entity(DynamicTabView {
                                    label,
                                    drops: Rc::clone(&view.child_drops),
                                })
                                .expect("the owner-bound press can allocate one child Entity");
                            view.tabs.push((label, tab));
                        }
                        2 => {
                            let child = view.tabs[0].1.clone();
                            cx.update(&child, |_, _| ())
                                .expect("one press can invalidate a nested child placement");
                            view.tabs.swap(0, 1);
                        }
                        3 => {
                            drop(view.tabs.remove(1));
                        }
                        _ => {}
                    }
                    view.snapshots
                        .borrow_mut()
                        .push(view.tabs.iter().map(|(_, tab)| tab.id()).collect());
                    view.operation = view.operation.saturating_add(1);
                    Ok(ActivateOutcome::none())
                }))
                .child(TextProps::new("mutate tabs"));
            let tabs = self
                .tabs
                .iter()
                .map(|(label, tab)| (*label, tab.clone()))
                .collect::<Vec<_>>();
            ElementNode::new(ElementKind::Column(ColumnProps::default()))
                .child(control)
                .keyed_children(tabs)
        }
    }

    struct StateCommandFocusView {
        activations: Rc<Cell<usize>>,
        conflicting_command: bool,
    }

    struct RetryFrameView {
        reject_next_render: Rc<Cell<bool>>,
        renders: Rc<Cell<usize>>,
        activations: Rc<Cell<usize>>,
        revision: usize,
    }

    impl View for RetryFrameView {
        fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            self.renders.set(self.renders.get().saturating_add(1));
            let element = pressable(test_pressable_props())
                .on_activate(cx.listener(|view, reason, _cx| {
                    assert_eq!(reason, ActivateReason::Pointer);
                    view.activations
                        .set(view.activations.get().saturating_add(1));
                    view.revision = view.revision.saturating_add(1);
                    Ok(ActivateOutcome::none())
                }))
                .child(TextProps::new(format!("revision {}", self.revision)));
            if self.reject_next_render.get() {
                Err(AuthoringError::MissingElementOutput {
                    element: fret_ui::GlobalElementId(0x5445_5354_0000_0001),
                })
            } else {
                Ok(element)
            }
        }
    }

    impl View for StateCommandFocusView {
        fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            let mut props = test_pressable_props();
            // Disable default Pointer-Down focus so this test exercises `focus_self` itself.
            props.focusable = false;
            props.a11y.test_id = Some(Arc::from("test.workspace.receiver"));
            pressable(props)
                .on_activate(cx.listener(|view, reason, _cx| {
                    assert_eq!(reason, ActivateReason::Pointer);
                    view.activations
                        .set(view.activations.get().saturating_add(1));
                    let outcome = ActivateOutcome::dispatch("test.workspace.activate").focus_self();
                    if view.conflicting_command {
                        Ok(outcome.and_dispatch("test.workspace.conflict"))
                    } else {
                        Ok(outcome)
                    }
                }))
                .child(TextProps::new("activate workspace"))
        }
    }

    struct PanickingPressView {
        activations: Rc<Cell<usize>>,
    }

    struct KeyboardActivationView {
        activations: Rc<Cell<usize>>,
    }

    struct KeyboardDismissView {
        open: bool,
        dismissals: Rc<Cell<usize>>,
        panic_on_dismiss: bool,
    }

    impl View for KeyboardDismissView {
        fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            let mut trigger = test_pressable_props();
            trigger.a11y.test_id = Some(Arc::from("test.keyboard.trigger"));
            let mut content = test_pressable_props();
            content.a11y.test_id = Some(Arc::from("test.keyboard.modal"));
            fret_ui::authoring::overlay::publication_overlay(
                self.open,
                pressable(trigger).child("trigger"),
                ElementNode::new(ElementKind::Spacer(Default::default())),
                pressable(content).child("modal action"),
            )
            .on_dismiss(cx.listener(|view, reason, _| {
                assert_eq!(reason, fret_ui::authoring::OverlayDismissReason::Escape);
                view.dismissals.set(view.dismissals.get() + 1);
                if view.panic_on_dismiss {
                    panic!("test dismiss handler panicked");
                }
                view.open = false;
                Ok(ActivateOutcome::none())
            }))
        }
    }

    impl View for KeyboardActivationView {
        fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            let mut props = test_pressable_props();
            props.a11y.test_id = Some(Arc::from("test.keyboard.receiver"));
            pressable(props)
                .on_activate(cx.listener(|view, reason, _| {
                    assert_eq!(reason, ActivateReason::Keyboard);
                    view.activations.set(view.activations.get() + 1);
                    Ok(ActivateOutcome::none())
                }))
                .child(TextProps::new("keyboard activation"))
        }
    }

    impl View for PanickingPressView {
        fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            pressable(test_pressable_props())
                .on_activate(cx.listener(|view, _, _| -> Result<ActivateOutcome, _> {
                    view.activations.set(view.activations.get() + 1);
                    panic!("test press handler panicked")
                }))
                .child(TextProps::new("panic"))
        }
    }

    struct RuntimeResourceView {
        resource: Resource<u64>,
        test_id_prefix: &'static str,
        renders: Rc<RefCell<Vec<u64>>>,
        presses: Rc<RefCell<Vec<u64>>>,
    }

    struct ProviderMutationView {
        resource: Resource<u64>,
        mutation: Mutation<u64>,
        test_id_prefix: &'static str,
        renders: Rc<RefCell<Vec<u64>>>,
        presses: Rc<RefCell<Vec<u64>>>,
    }

    impl View for ProviderMutationView {
        fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            let current = cx.read_resource(self.resource, |value| *value)?;
            self.renders.borrow_mut().push(current);
            let mut props = test_pressable_props();
            props.a11y.test_id = Some(Arc::from(format!("{}.{current}", self.test_id_prefix)));
            Ok(pressable(props)
                .on_activate(cx.listener(|view, reason, cx| {
                    assert_eq!(reason, ActivateReason::Pointer);
                    cx.mutate_resource(view.mutation)
                        .map_err(fret_ui::ActionFailure::from_resource_mutation_error)?;
                    let updated = cx
                        .read_resource(view.resource, |value| *value)
                        .map_err(fret_ui::ActionFailure::from_resource_error)?;
                    view.presses.borrow_mut().push(updated);
                    Ok(ActivateOutcome::none())
                }))
                .child(TextProps::new(format!("counter {current}"))))
        }
    }

    impl View for RuntimeResourceView {
        fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            let current = cx.read_resource(self.resource, |value| *value)?;
            self.renders.borrow_mut().push(current);
            let mut props = test_pressable_props();
            props.a11y.test_id = Some(Arc::from(format!("{}.{current}", self.test_id_prefix)));
            Ok(pressable(props)
                .on_activate(cx.listener(|view, reason, cx| {
                    assert_eq!(reason, ActivateReason::Pointer);
                    let updated = cx
                        .update_resource(view.resource, |value| {
                            *value = value.saturating_add(1);
                            *value
                        })
                        .map_err(fret_ui::ActionFailure::from_resource_error)?;
                    view.presses.borrow_mut().push(updated);
                    Ok(ActivateOutcome::none())
                }))
                .child(TextProps::new(format!("counter {current}"))))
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
                TestExitOutcome::RetainedAtProcessBoundary { .. } => {
                    let detail = exit
                        .lifecycle
                        .as_mut()
                        .expect("a retained TestExit keeps the shared lifecycle")
                        .poll();
                    match detail {
                        LifecycleFinalExitOutcome::RetainedAtProcessBoundary {
                            first_failure,
                            runtime_blocker,
                            ..
                        } => panic!(
                            "expected a clean TestApp exit, got first failure {first_failure:?} and runtime blocker {runtime_blocker:?}"
                        ),
                        _ => unreachable!("a terminal retained exit remains stable"),
                    }
                }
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
        assert_eq!(app.press_at(main, 24.0, 24.0), TestPressOutcome::Rejected);
        assert!(app.take_commands(main).is_empty());
        assert_eq!(app.focused_test_id(main), None);

        assert_clean_exit(app.begin_final_exit());
    }

    #[test]
    fn real_press_creates_reorders_and_releases_dynamic_child_entities() {
        let snapshots = Rc::new(RefCell::new(Vec::new()));
        let child_drops = Rc::new(Cell::new(0));
        let spec = new({
            let snapshots = Rc::clone(&snapshots);
            let child_drops = Rc::clone(&child_drops);
            move |cx| {
                cx.window(
                    WindowKey::new("main"),
                    DynamicWorkspaceView {
                        tabs: Vec::new(),
                        next_label: 1,
                        operation: 0,
                        snapshots,
                        child_drops,
                    },
                )
            }
        });
        let mut app = TestApp::start(spec)
            .unwrap_or_else(|failure| panic!("dynamic TestApp startup failed: {failure:?}"));
        let window = app
            .window(WindowKey::new("main"))
            .expect("the dynamic workspace Window is lifecycle-owned");

        assert_eq!(app.frame(), TestFrameOutcome::Idle);
        let expected_test_ids = [
            vec!["test.workspace.tab.1"],
            vec!["test.workspace.tab.1", "test.workspace.tab.2"],
            vec!["test.workspace.tab.2", "test.workspace.tab.1"],
            vec!["test.workspace.tab.2"],
        ];
        for expected in expected_test_ids {
            assert_eq!(app.press_at(window, 24.0, 24.0), TestPressOutcome::Pressed);
            assert_eq!(app.frame(), TestFrameOutcome::Published { windows: 1 });
            let actual = app
                .published_test_ids(window)
                .into_iter()
                .filter(|test_id| test_id.starts_with("test.workspace.tab."))
                .collect::<Vec<_>>();
            assert_eq!(
                actual.iter().map(AsRef::as_ref).collect::<Vec<_>>(),
                expected
            );
        }

        let snapshots = snapshots.borrow();
        assert_eq!(snapshots.len(), 4);
        assert_eq!(snapshots[0].len(), 1);
        assert_eq!(snapshots[1].len(), 2);
        assert_eq!(snapshots[1][0], snapshots[0][0]);
        assert_eq!(snapshots[2], vec![snapshots[1][1], snapshots[1][0]]);
        assert_eq!(snapshots[3], vec![snapshots[1][1]]);
        drop(snapshots);
        assert_eq!(child_drops.get(), 1);

        assert_clean_exit(app.begin_final_exit());
        assert_eq!(child_drops.get(), 2);
    }

    #[test]
    fn rejected_frame_keeps_the_same_invalidation_retryable() {
        let reject_next_render = Rc::new(Cell::new(false));
        let renders = Rc::new(Cell::new(0));
        let activations = Rc::new(Cell::new(0));
        let spec = new({
            let reject_next_render = Rc::clone(&reject_next_render);
            let renders = Rc::clone(&renders);
            let activations = Rc::clone(&activations);
            move |cx| {
                cx.window(
                    WindowKey::new("main"),
                    RetryFrameView {
                        reject_next_render,
                        renders,
                        activations,
                        revision: 0,
                    },
                )
            }
        });
        let mut app = TestApp::start(spec)
            .unwrap_or_else(|failure| panic!("retry-frame TestApp startup failed: {failure:?}"));
        let window = app
            .window(WindowKey::new("main"))
            .expect("the retry-frame Window is lifecycle-owned");
        assert_eq!(renders.get(), 1);

        reject_next_render.set(true);
        assert_eq!(app.press_at(window, 24.0, 24.0), TestPressOutcome::Pressed);
        assert_eq!(activations.get(), 1);
        assert_eq!(
            app.frame(),
            TestFrameOutcome::Rejected {
                window,
                published: 0,
            }
        );
        assert_eq!(renders.get(), 2);

        reject_next_render.set(false);
        assert_eq!(app.frame(), TestFrameOutcome::Published { windows: 1 });
        assert_eq!(renders.get(), 3);
        assert_eq!(app.frame(), TestFrameOutcome::Idle);

        assert_clean_exit(app.begin_final_exit());
    }

    #[test]
    fn real_press_mutates_state_dispatches_command_and_focuses_receiver() {
        let activations = Rc::new(Cell::new(0));
        let spec = new({
            let activations = Rc::clone(&activations);
            move |cx| {
                (
                    cx.window(
                        WindowKey::new("main"),
                        StateCommandFocusView {
                            activations,
                            conflicting_command: false,
                        },
                    ),
                    cx.window(
                        WindowKey::new("logs"),
                        CountingView {
                            renders: Rc::new(Cell::new(0)),
                        },
                    ),
                )
            }
        });
        let mut app = TestApp::start(spec)
            .unwrap_or_else(|failure| panic!("typed-outcome TestApp startup failed: {failure:?}"));
        let window = app
            .window(WindowKey::new("main"))
            .expect("the typed-outcome Window is lifecycle-owned");
        let logs = app
            .window(WindowKey::new("logs"))
            .expect("the disjoint Window is lifecycle-owned");

        assert_eq!(activations.get(), 0);
        assert!(app.take_commands(window).is_empty());
        assert_eq!(app.focused_test_id(window), None);
        assert_eq!(app.press_at(window, 24.0, 24.0), TestPressOutcome::Pressed);
        assert_eq!(activations.get(), 1);

        let commands = app.take_commands(window);
        assert_eq!(commands.len(), 1);
        assert_eq!(commands[0].as_str(), "test.workspace.activate");
        assert!(app.take_commands(window).is_empty());
        assert!(app.take_commands(logs).is_empty());
        assert_eq!(
            app.focused_test_id(window).as_deref(),
            Some("test.workspace.receiver")
        );
        assert_eq!(app.focused_test_id(logs), None);

        assert_clean_exit(app.begin_final_exit());
    }

    #[test]
    fn public_key_press_focuses_and_activates_the_current_publication() {
        use crate::commands::{KeyCode, Modifiers};
        use fret_runtime::keymap::Binding;
        use fret_runtime::{KeyChord, Keymap, KeymapService, PlatformFilter};

        let activations = Rc::new(Cell::new(0));
        let mut keymap = Keymap::empty();
        keymap.push_binding(Binding {
            platform: PlatformFilter::All,
            sequence: vec![KeyChord::new(KeyCode::Tab, Modifiers::default())],
            when: None,
            command: Some("focus.next".into()),
        });
        let spec = new({
            let activations = Rc::clone(&activations);
            move |cx| {
                cx.window(
                    WindowKey::new("main"),
                    KeyboardActivationView { activations },
                )
            }
        })
        .resource(fret_runtime::ui_resources::KEYMAP, KeymapService { keymap });
        let mut app = TestApp::start(spec)
            .unwrap_or_else(|failure| panic!("keyboard startup failed: {failure:?}"));
        let window = app.window(WindowKey::new("main")).unwrap();
        assert_eq!(app.focused_test_id(window), None);
        assert_eq!(
            app.press_key(window, KeyCode::Tab, Modifiers::default()),
            TestPressOutcome::Pressed
        );
        assert_eq!(
            app.focused_test_id(window).as_deref(),
            Some("test.keyboard.receiver")
        );
        assert_eq!(activations.get(), 0);
        for (key, expected) in [(KeyCode::Enter, 1), (KeyCode::Space, 2)] {
            assert_eq!(
                app.press_key(window, key, Modifiers::default()),
                TestPressOutcome::Pressed
            );
            assert_eq!(activations.get(), expected);
            assert_eq!(app.frame(), TestFrameOutcome::Published { windows: 1 });
        }
        assert_eq!(app.close_window(window), TestWindowCloseOutcome::Closed);
        assert_eq!(
            app.press_key(window, KeyCode::Enter, Modifiers::default()),
            TestPressOutcome::Rejected
        );
        assert_eq!(activations.get(), 2);
        assert_clean_exit(app.begin_final_exit());
    }

    #[test]
    fn public_escape_dismisses_an_overlay_without_a_keymap() {
        use crate::commands::{KeyCode, Modifiers};

        let dismissals = Rc::new(Cell::new(0));
        let spec = new({
            let dismissals = Rc::clone(&dismissals);
            move |cx| {
                cx.window(
                    WindowKey::new("main"),
                    KeyboardDismissView {
                        open: true,
                        dismissals,
                        panic_on_dismiss: false,
                    },
                )
            }
        });
        let mut app = TestApp::start(spec)
            .unwrap_or_else(|failure| panic!("modal startup failed: {failure:?}"));
        let window = app.window(WindowKey::new("main")).unwrap();
        assert_eq!(
            app.press_key(window, KeyCode::Escape, Modifiers::default()),
            TestPressOutcome::Pressed
        );
        assert_eq!(dismissals.get(), 1);
        assert_eq!(app.frame(), TestFrameOutcome::Published { windows: 1 });
        assert!(
            !app.published_test_ids(window)
                .iter()
                .any(|id| id.as_ref() == "test.keyboard.modal")
        );
        assert_eq!(
            app.press_key(window, KeyCode::Escape, Modifiers::default()),
            TestPressOutcome::Pressed
        );
        assert_eq!(dismissals.get(), 1);
        assert_eq!(
            app.focused_test_id(window).as_deref(),
            Some("test.keyboard.trigger")
        );
        assert_eq!(app.frame(), TestFrameOutcome::Idle);
        assert_clean_exit(app.begin_final_exit());
    }

    #[test]
    fn typed_outcome_conflict_preserves_mutation_without_command_or_focus() {
        let activations = Rc::new(Cell::new(0));
        let spec = new({
            let activations = Rc::clone(&activations);
            move |cx| {
                cx.window(
                    WindowKey::new("main"),
                    StateCommandFocusView {
                        activations,
                        conflicting_command: true,
                    },
                )
            }
        });
        let mut app = TestApp::start(spec).unwrap_or_else(|failure| {
            panic!("conflicting typed-outcome TestApp startup failed: {failure:?}")
        });
        let window = app
            .window(WindowKey::new("main"))
            .expect("the conflicting typed-outcome Window is lifecycle-owned");

        assert_eq!(app.press_at(window, 24.0, 24.0), TestPressOutcome::Rejected);
        assert_eq!(activations.get(), 1);
        assert!(app.take_commands(window).is_empty());
        assert_eq!(app.focused_test_id(window), None);

        assert_clean_exit(app.begin_final_exit());
    }

    #[test]
    fn press_handler_panic_enters_recovery_without_escaping_test_app() {
        use crate::commands::{KeyCode, Modifiers};
        use fret_runtime::keymap::Binding;
        use fret_runtime::{KeyChord, Keymap, KeymapService, PlatformFilter};

        for keyboard in [false, true] {
            let activations = Rc::new(Cell::new(0));
            let spec = new({
                let activations = Rc::clone(&activations);
                move |cx| cx.window(WindowKey::new("main"), PanickingPressView { activations })
            });
            let spec = if keyboard {
                let mut keymap = Keymap::empty();
                keymap.push_binding(Binding {
                    platform: PlatformFilter::All,
                    sequence: vec![KeyChord::new(KeyCode::Tab, Modifiers::default())],
                    when: None,
                    command: Some("focus.next".into()),
                });
                spec.resource(fret_runtime::ui_resources::KEYMAP, KeymapService { keymap })
            } else {
                spec
            };
            let mut app = TestApp::start(spec)
                .unwrap_or_else(|failure| panic!("panicking TestApp startup failed: {failure:?}"));
            let window = app.window(WindowKey::new("main")).unwrap();
            let outcome = if keyboard {
                assert_eq!(
                    app.press_key(window, KeyCode::Tab, Modifiers::default()),
                    TestPressOutcome::Pressed
                );
                app.press_key(window, KeyCode::Enter, Modifiers::default())
            } else {
                app.press_at(window, 24.0, 24.0)
            };
            assert_eq!(outcome, TestPressOutcome::RecoveryRequired);
            assert_eq!(activations.get(), 1);
            assert_eq!(
                app.press_key(window, KeyCode::Enter, Modifiers::default()),
                TestPressOutcome::RecoveryRequired
            );
            assert_eq!(activations.get(), 1);
            assert_recovery_exit(app.begin_final_exit());
        }
    }

    #[test]
    fn public_escape_callback_panic_reports_recovery_without_reentry() {
        use crate::commands::{KeyCode, Modifiers};

        let dismissals = Rc::new(Cell::new(0));
        let spec = new({
            let dismissals = Rc::clone(&dismissals);
            move |cx| {
                cx.window(
                    WindowKey::new("main"),
                    KeyboardDismissView {
                        open: true,
                        dismissals,
                        panic_on_dismiss: true,
                    },
                )
            }
        });
        let mut app = TestApp::start(spec)
            .unwrap_or_else(|failure| panic!("panicking modal startup failed: {failure:?}"));
        let window = app.window(WindowKey::new("main")).unwrap();
        for _ in 0..2 {
            assert_eq!(
                app.press_key(window, KeyCode::Escape, Modifiers::default()),
                TestPressOutcome::RecoveryRequired
            );
            assert_eq!(dismissals.get(), 1);
        }
        assert_recovery_exit(app.begin_final_exit());
    }

    fn assert_recovery_exit(mut exit: TestExit) {
        for _ in 0..32 {
            match exit.poll() {
                TestExitOutcome::Pending { .. } => {}
                TestExitOutcome::ExitedWithFailure {
                    leaked_unknown_targets: 0,
                } => return,
                outcome => panic!("expected a contained recovery exit, got {outcome:?}"),
            }
        }
        panic!("recovery final exit did not reach a terminal state");
    }

    #[test]
    fn real_press_mutates_only_the_exact_window_scoped_resource() {
        let main_renders = Rc::new(RefCell::new(Vec::new()));
        let main_presses = Rc::new(RefCell::new(Vec::new()));
        let secondary_renders = Rc::new(RefCell::new(Vec::new()));
        let secondary_presses = Rc::new(RefCell::new(Vec::new()));
        let spec = new({
            let main_renders = Rc::clone(&main_renders);
            let main_presses = Rc::clone(&main_presses);
            let secondary_renders = Rc::clone(&secondary_renders);
            let secondary_presses = Rc::clone(&secondary_presses);
            move |cx| {
                (
                    cx.window(
                        WindowKey::new("main"),
                        RuntimeResourceView {
                            resource: WINDOW_COUNTER,
                            test_id_prefix: "test.workspace.main-counter",
                            renders: main_renders,
                            presses: main_presses,
                        },
                    )
                    .resource(WINDOW_COUNTER, 10),
                    cx.window(
                        WindowKey::new("secondary"),
                        RuntimeResourceView {
                            resource: WINDOW_COUNTER,
                            test_id_prefix: "test.workspace.secondary-counter",
                            renders: secondary_renders,
                            presses: secondary_presses,
                        },
                    )
                    .resource(WINDOW_COUNTER, 10),
                )
            }
        });
        let mut app = TestApp::start(spec)
            .unwrap_or_else(|failure| panic!("scoped Resource startup failed: {failure:?}"));
        let window = app
            .window(WindowKey::new("main"))
            .expect("the scoped Resource Window is lifecycle-owned");
        let secondary = app
            .window(WindowKey::new("secondary"))
            .expect("the second scoped Resource Window is lifecycle-owned");

        assert_eq!(&*main_renders.borrow(), &[10]);
        assert_eq!(&*secondary_renders.borrow(), &[10]);
        assert_eq!(
            app.published_test_ids(window),
            [Arc::from("test.workspace.main-counter.10")]
        );
        assert_eq!(
            app.published_test_ids(secondary),
            [Arc::from("test.workspace.secondary-counter.10")]
        );
        assert_eq!(app.frame(), TestFrameOutcome::Idle);
        assert_eq!(&*main_renders.borrow(), &[10]);
        assert_eq!(&*secondary_renders.borrow(), &[10]);

        assert_eq!(app.press_at(window, 24.0, 24.0), TestPressOutcome::Pressed);
        assert_eq!(&*main_presses.borrow(), &[11]);
        assert!(secondary_presses.borrow().is_empty());
        assert_eq!(app.frame(), TestFrameOutcome::Published { windows: 1 });
        assert_eq!(&*main_renders.borrow(), &[10, 11]);
        assert_eq!(&*secondary_renders.borrow(), &[10]);
        assert_eq!(
            app.published_test_ids(window),
            [Arc::from("test.workspace.main-counter.11")]
        );
        assert_eq!(
            app.published_test_ids(secondary),
            [Arc::from("test.workspace.secondary-counter.10")]
        );

        assert_eq!(
            app.press_at(secondary, 24.0, 24.0),
            TestPressOutcome::Pressed
        );
        assert_eq!(&*secondary_presses.borrow(), &[11]);
        assert_eq!(app.frame(), TestFrameOutcome::Published { windows: 1 });
        assert_eq!(&*main_renders.borrow(), &[10, 11]);
        assert_eq!(&*secondary_renders.borrow(), &[10, 11]);
        assert_eq!(
            app.published_test_ids(secondary),
            [Arc::from("test.workspace.secondary-counter.11")]
        );

        assert_clean_exit(app.begin_final_exit());
    }

    #[test]
    fn real_press_invokes_the_provider_defined_operation_for_the_exact_window() {
        let callback_count = Rc::new(Cell::new(0usize));
        let callback_count_for_extension = Rc::clone(&callback_count);
        let mut builder = Extension::builder(
            MUTATION_EXTENSION,
            "test-app-provider-defined-resource-operation",
            Version::new(1, 0, 0),
        )
        .expect("the provider Extension identity is valid");
        builder
            .each_window_resource(MUTATION_FACTORY, EXTENSION_WINDOW_COUNTER)
            .expect("the provider declares one exact Window Resource factory")
            .bind(scoped_resource::provide(|| Ok(10)))
            .expect("the Window Resource recipe belongs to its declaration");
        builder
            .resource_mutation(EXTENSION_WINDOW_INCREMENT)
            .expect("the operation names the exact provider Resource factory")
            .bind(scoped_resource::replace(move |value: &u64| {
                callback_count_for_extension
                    .set(callback_count_for_extension.get().saturating_add(1));
                Ok(value.saturating_add(1))
            }))
            .expect("the provider operation recipe belongs to its declaration");
        let extension = builder
            .finish()
            .expect("every provider declaration has one activation recipe");

        let main_renders = Rc::new(RefCell::new(Vec::new()));
        let main_presses = Rc::new(RefCell::new(Vec::new()));
        let secondary_renders = Rc::new(RefCell::new(Vec::new()));
        let secondary_presses = Rc::new(RefCell::new(Vec::new()));
        let spec = new({
            let main_renders = Rc::clone(&main_renders);
            let main_presses = Rc::clone(&main_presses);
            let secondary_renders = Rc::clone(&secondary_renders);
            let secondary_presses = Rc::clone(&secondary_presses);
            move |cx| {
                (
                    cx.window(
                        WindowKey::new("main"),
                        ProviderMutationView {
                            resource: EXTENSION_WINDOW_COUNTER,
                            mutation: EXTENSION_WINDOW_INCREMENT,
                            test_id_prefix: "test.workspace.provider-counter",
                            renders: main_renders,
                            presses: main_presses,
                        },
                    ),
                    cx.window(
                        WindowKey::new("secondary"),
                        ProviderMutationView {
                            resource: EXTENSION_WINDOW_COUNTER,
                            mutation: EXTENSION_WINDOW_INCREMENT,
                            test_id_prefix: "test.workspace.provider-counter",
                            renders: secondary_renders,
                            presses: secondary_presses,
                        },
                    ),
                )
            }
        })
        .extension(extension);
        let mut app = TestApp::start(spec)
            .unwrap_or_else(|failure| panic!("provider operation startup failed: {failure:?}"));
        let main = app
            .window(WindowKey::new("main"))
            .expect("the provider operation main Window is lifecycle-owned");
        let secondary = app
            .window(WindowKey::new("secondary"))
            .expect("the provider operation secondary Window is lifecycle-owned");

        assert_eq!(&*main_renders.borrow(), &[10]);
        assert_eq!(&*secondary_renders.borrow(), &[10]);
        assert_eq!(app.press_at(main, 24.0, 24.0), TestPressOutcome::Pressed);
        assert_eq!(callback_count.get(), 1);
        assert_eq!(&*main_presses.borrow(), &[11]);
        assert!(secondary_presses.borrow().is_empty());
        assert_eq!(app.frame(), TestFrameOutcome::Published { windows: 1 });
        assert_eq!(&*main_renders.borrow(), &[10, 11]);
        assert_eq!(&*secondary_renders.borrow(), &[10]);

        assert_eq!(
            app.press_at(secondary, 24.0, 24.0),
            TestPressOutcome::Pressed
        );
        assert_eq!(callback_count.get(), 2);
        assert_eq!(&*secondary_presses.borrow(), &[11]);
        assert_eq!(app.frame(), TestFrameOutcome::Published { windows: 1 });
        assert_eq!(&*main_renders.borrow(), &[10, 11]);
        assert_eq!(&*secondary_renders.borrow(), &[10, 11]);

        assert_clean_exit(app.begin_final_exit());
    }

    #[test]
    fn real_press_mutates_the_shared_application_resource_for_every_window() {
        let main_renders = Rc::new(RefCell::new(Vec::new()));
        let main_presses = Rc::new(RefCell::new(Vec::new()));
        let secondary_renders = Rc::new(RefCell::new(Vec::new()));
        let secondary_presses = Rc::new(RefCell::new(Vec::new()));
        let spec = new({
            let main_renders = Rc::clone(&main_renders);
            let main_presses = Rc::clone(&main_presses);
            let secondary_renders = Rc::clone(&secondary_renders);
            let secondary_presses = Rc::clone(&secondary_presses);
            move |cx| {
                (
                    cx.window(
                        WindowKey::new("main"),
                        RuntimeResourceView {
                            resource: APP_COUNTER,
                            test_id_prefix: "test.workspace.app-counter",
                            renders: main_renders,
                            presses: main_presses,
                        },
                    ),
                    cx.window(
                        WindowKey::new("secondary"),
                        RuntimeResourceView {
                            resource: APP_COUNTER,
                            test_id_prefix: "test.workspace.app-counter",
                            renders: secondary_renders,
                            presses: secondary_presses,
                        },
                    ),
                )
            }
        })
        .resource(APP_COUNTER, 10);
        let mut app = TestApp::start(spec)
            .unwrap_or_else(|failure| panic!("App Resource startup failed: {failure:?}"));
        let window = app
            .window(WindowKey::new("main"))
            .expect("the App Resource Window is lifecycle-owned");
        let secondary = app
            .window(WindowKey::new("secondary"))
            .expect("the second App Resource Window is lifecycle-owned");

        assert_eq!(&*main_renders.borrow(), &[10]);
        assert_eq!(&*secondary_renders.borrow(), &[10]);

        assert_eq!(app.press_at(window, 24.0, 24.0), TestPressOutcome::Pressed);
        assert_eq!(&*main_presses.borrow(), &[11]);
        assert!(secondary_presses.borrow().is_empty());
        assert_eq!(app.frame(), TestFrameOutcome::Published { windows: 2 });
        assert_eq!(&*main_renders.borrow(), &[10, 11]);
        assert_eq!(&*secondary_renders.borrow(), &[10, 11]);
        assert_eq!(
            app.published_test_ids(window),
            [Arc::from("test.workspace.app-counter.11")]
        );
        assert_eq!(
            app.published_test_ids(secondary),
            [Arc::from("test.workspace.app-counter.11")]
        );

        assert_eq!(
            app.press_at(secondary, 24.0, 24.0),
            TestPressOutcome::Pressed
        );
        assert_eq!(&*secondary_presses.borrow(), &[12]);
        assert_eq!(app.frame(), TestFrameOutcome::Published { windows: 2 });
        assert_eq!(&*main_renders.borrow(), &[10, 11, 12]);
        assert_eq!(&*secondary_renders.borrow(), &[10, 11, 12]);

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
        let (_resources, extensions, factory) = spec.into_parts();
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
