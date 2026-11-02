//! CPU composition tests of the production native runner boundary, without an OS event loop.

use super::*;
use crate::application::{Window, new};
use crate::authoring::container;
use crate::{IntoElement, Resource, View, ViewCx};
use std::cell::Cell;
use std::future::{Ready, ready};
use std::sync::Mutex;
use std::sync::mpsc;

use fret_core::{Point, Px, Rect, Size};
use fret_host_winit::{
    NativeEventLoopCore, NativeEventLoopDisposition, NativeInitialWindowStartup,
    NativeWindowEventState,
};
use fret_render::{
    BackendFailure, BorrowedSurfaceTarget, NullRenderServices, RenderCapabilities, RenderFrame,
    RenderServicePort, RenderTargetColorSpace, SurfaceMetrics, SurfaceMetricsRevision,
    SurfaceMetricsUpdate,
};
use fret_runtime::lifecycle::LifecycleFinalExitOutcome;
use fret_runtime::resource::{ResourceId, ResourceScopes};
use fret_runtime::{DispatchPriority, Dispatcher};
use slotmap::KeyData;

const WINDOW_VALUE: Resource<u32> = Resource::transient(
    ResourceId::from_u128(0x15b6_0001),
    "native-driver-window",
    ResourceScopes::WINDOW,
);

const WINDOW_CUSTODY: Resource<ResourceProbe> = Resource::transient(
    ResourceId::from_u128(0x15b6_0002),
    "native-driver-window-custody",
    ResourceScopes::WINDOW,
);

#[derive(Clone, Copy, Default)]
enum Release {
    #[default]
    Ready,
    Pending,
    Failed,
}

#[derive(Default)]
struct Observations {
    factory_calls: Cell<usize>,
    publication_calls: Cell<usize>,
    bounds: RefCell<Vec<Rect>>,
    roots: RefCell<Vec<u32>>,
    frames: RefCell<Vec<SurfaceMetrics>>,
    root_drops: Cell<usize>,
    releases: Cell<usize>,
    release: Cell<Release>,
    reject_second_render: Cell<bool>,
    resource_drops: RefCell<Vec<u32>>,
}

struct ResourceProbe {
    value: u32,
    observations: Rc<Observations>,
}

impl Drop for ResourceProbe {
    fn drop(&mut self) {
        self.observations
            .resource_drops
            .borrow_mut()
            .push(self.value);
    }
}

struct Backend {
    observations: Rc<Observations>,
    services: NullRenderServices,
}

// SAFETY: this backend never reads target handles, submits GPU work, or retains a native target.
unsafe impl RenderBackend for Backend {
    type Surface = ();
    type PreparedFrame = ();
    type Error = &'static str;

    fn capabilities(&self) -> RenderCapabilities {
        RenderCapabilities::default()
    }
    fn check_health(&mut self) -> Result<(), Self::Error> {
        Ok(())
    }
    fn services(&mut self) -> &mut dyn RenderServicePort {
        &mut self.services
    }
    fn create_surface(
        &mut self,
        _: &BorrowedSurfaceTarget<'_>,
        _: SurfaceMetrics,
    ) -> Result<(), Self::Error> {
        Ok(())
    }
    fn update_metrics(&mut self, _: &mut (), _: SurfaceMetricsUpdate) -> Result<(), Self::Error> {
        Ok(())
    }
    fn render(&mut self, _: &mut (), frame: RenderFrame<'_>) -> Result<(), Self::Error> {
        self.observations.frames.borrow_mut().push(frame.metrics());
        Ok(())
    }
    fn present(&mut self, _: &mut (), _: ()) -> Result<(), Self::Error> {
        Ok(())
    }
    fn discard(&mut self, _: ()) {}
    fn classify_error(&self, _: &Self::Error) -> BackendFailure {
        BackendFailure::Transient
    }
    fn begin_release(&mut self, _: &mut ()) -> Result<(), Self::Error> {
        Ok(())
    }
    fn poll_release(&mut self, _: &mut ()) -> Poll<Result<(), Self::Error>> {
        match self.observations.release.get() {
            Release::Pending => Poll::Pending,
            Release::Failed => Poll::Ready(Err("original CPU release failure")),
            Release::Ready => {
                self.observations
                    .releases
                    .set(self.observations.releases.get() + 1);
                Poll::Ready(Ok(()))
            }
        }
    }
}

struct Bootstrap(Rc<Observations>);

impl RenderBackendBootstrap for Bootstrap {
    type Backend = Backend;
    type Error = &'static str;
    type Future = Ready<Result<Backend, &'static str>>;

    fn begin(
        &mut self,
        _: &BorrowedSurfaceTarget<'_>,
        _: SurfaceMetrics,
    ) -> Result<Self::Future, Self::Error> {
        Ok(ready(Ok(Backend {
            observations: Rc::clone(&self.0),
            services: NullRenderServices,
        })))
    }
}

struct Root {
    value: u32,
    observations: Rc<Observations>,
}

impl View for Root {
    fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        assert_eq!(cx.read_resource(WINDOW_VALUE, |value| *value)?, self.value);
        self.observations.roots.borrow_mut().push(self.value);
        Ok::<_, fret_ui::AuthoringError>(container().fill().test_id("native.first"))
    }
}

impl Drop for Root {
    fn drop(&mut self) {
        self.observations
            .root_drops
            .set(self.observations.root_drops.get() + 1);
    }
}

struct OtherRoot(Root);

impl View for OtherRoot {
    fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        assert_eq!(
            cx.read_resource(WINDOW_VALUE, |value| *value)?,
            self.0.value
        );
        self.0.observations.roots.borrow_mut().push(self.0.value);
        if self.0.observations.reject_second_render.get() {
            return Err(fret_ui::AuthoringError::UiRuntimeShutdown);
        }
        Ok::<_, fret_ui::AuthoringError>(container().fill().test_id("native.second"))
    }
}

type Windows = (Window<Root>, Window<OtherRoot>);
type CpuLifecycle = ApplicationLifecycle<NativeLifecyclePort<Backend>>;
type Publisher = Box<
    dyn FnOnce(
        &mut CpuLifecycle,
        &[NativeInitialWindowTarget],
    ) -> NativeInitialWindowPublication<Published<Windows>>,
>;
type Application = NativeApplication<Bootstrap, Publisher, Published<Windows>>;

fn initial_windows(cx: &mut StartupCx<'_>, observations: Rc<Observations>) -> Windows {
    observations
        .factory_calls
        .set(observations.factory_calls.get() + 1);
    (
        cx.window(
            WindowKey::new("first"),
            Root {
                value: 11,
                observations: Rc::clone(&observations),
            },
        )
        .title("First CPU native root")
        .resource(WINDOW_VALUE, 11)
        .resource(
            WINDOW_CUSTODY,
            ResourceProbe {
                value: 11,
                observations: Rc::clone(&observations),
            },
        ),
        cx.window(
            WindowKey::new("second"),
            OtherRoot(Root {
                value: 22,
                observations: Rc::clone(&observations),
            }),
        )
        .title("Second CPU native root")
        .resource(WINDOW_VALUE, 22)
        .resource(
            WINDOW_CUSTODY,
            ResourceProbe {
                value: 22,
                observations,
            },
        ),
    )
}

fn platform(index: usize) -> AppWindowId {
    AppWindowId::from(KeyData::from_ffi((1 << 32) | (index as u64 + 1)))
}

fn metrics(index: usize) -> SurfaceMetrics {
    SurfaceMetrics::new(
        SurfaceMetricsRevision::first(),
        [642, 1068][index],
        [402, 618][index],
        [2.0, 3.0][index],
        RenderTargetColorSpace::Srgb,
        true,
    )
    .unwrap()
}

struct Fixture {
    core: NativeEventLoopCore<Application>,
    startup: NativeInitialWindowStartup<Bootstrap, Publisher, Published<Windows>>,
    execution: Execution,
    observations: Rc<Observations>,
    state: Rc<RefCell<RunState>>,
}

impl Fixture {
    fn new(startup_deadline: Instant) -> Self {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .build()
            .unwrap();
        let wake = NativeEventLoopWake::default();
        let dispatcher = TokioDispatcher::new(runtime.handle().clone(), wake.waker());
        let spawner = Arc::new(TokioSpawner::new(runtime.handle().clone()));
        let observations = Rc::new(Observations::default());
        let spec = new({
            let observations = Rc::clone(&observations);
            move |cx| initial_windows(cx, observations)
        });
        let prepared = startup::prepare(
            spec,
            ApplicationLifecycleBootstrap::new_with_execution_ports(
                NativeLifecyclePort::<Backend>::new().with_release_grace_ticks(128),
                dispatcher.clone(),
                spawner.clone(),
            ),
        )
        .unwrap_or_else(|_| panic!("the concrete CPU root family must prepare"));
        let publication_observations = Rc::clone(&observations);
        let publisher: Publisher = Box::new(move |lifecycle, targets| {
            assert_eq!(targets.len(), 2);
            assert!(targets.iter().all(|target| {
                lifecycle
                    .window_for_platform(target.platform_window())
                    .is_none()
            }));
            publication_observations
                .bounds
                .borrow_mut()
                .extend(targets.iter().map(|target| target.bounds));
            publication_observations
                .publication_calls
                .set(publication_observations.publication_calls.get() + 1);
            let publication =
                super::super::publish::<Bootstrap, Windows>(lifecycle, prepared.windows, targets);
            if publication_observations.reject_second_render.get() {
                assert!(matches!(
                    &publication.disposition,
                    NativeInitialWindowPublicationDisposition::Rejected
                ));
                assert!(!lifecycle.recovery_requested());
                assert!(targets.iter().all(|target| {
                    lifecycle
                        .window_for_platform(target.platform_window())
                        .is_none()
                }));
                return publication;
            }
            let NativeInitialWindowPublicationDisposition::Committed { windows } =
                &publication.disposition
            else {
                panic!("the entire heterogeneous family must commit");
            };
            assert_eq!(windows.len(), 2);
            assert!(
                windows
                    .iter()
                    .all(|window| { lifecycle.current_window_publication(*window).is_some() })
            );
            publication
        });
        let descriptions = (0..2)
            .map(|index| {
                NativeLifecycleInitialWindow::new(platform(index), WindowAttributes::default())
            })
            .collect();
        let (native, startup) = NativeLifecycleApplication::new(
            prepared.lifecycle,
            descriptions,
            Bootstrap(Rc::clone(&observations)),
            publisher,
        )
        .unwrap_or_else(|_| panic!("the actual native owner must accept the CPU family"));
        let state = Rc::new(RefCell::new(RunState::default()));
        let application = NativeApplication::new(
            native,
            vec![platform(0), platform(1)],
            dispatcher.clone(),
            spawner.clone(),
            wake.clone(),
            Rc::clone(&state),
            startup_deadline,
        );
        let mut core = NativeEventLoopCore::new(application);
        assert_eq!(core.application_mut().take_window_open_requests().len(), 2);
        Self {
            core,
            startup,
            execution: Execution {
                runtime,
                dispatcher,
                spawner,
                wake,
            },
            observations,
            state,
        }
    }

    fn install(&mut self, index: usize) -> NativeWindowBinding {
        let binding = self
            .core
            .begin_window_install(WindowId::from_raw(index + 1), platform(index))
            .unwrap();
        // SAFETY: this fixture owns the entire CPU composition and never accepts an OS Window.
        let lease = unsafe { self.core.opaque_target_lease_unchecked(binding) }.unwrap();
        let outcome = self
            .core
            .application_mut()
            .native
            .begin_opaque_window_install(binding, lease, (), metrics(index));
        self.core.finish_window_install(binding, outcome);
        binding
    }

    fn open(&mut self) -> [NativeWindowBinding; 2] {
        let bindings = [self.install(0), self.install(1)];
        for _ in 0..8 {
            let report = self.core.poll_host_turn();
            assert!(!report.directive().exits());
            if report.pending_installs() == 0 {
                assert!(self.state.borrow().committed);
                return bindings;
            }
        }
        panic!("ready CPU targets must cross the native barrier");
    }

    fn shutdown(self) {
        let mut application = self.core.into_application();
        application.native.event_loop_exited();
        drop(application);
        drop(self.startup.take());
        let owner = self
            .startup
            .take_owner()
            .expect("the original native owner is handed back");
        let lifecycle = owner.into_lifecycle().unwrap_or_else(|_| {
            panic!("runtime-owned CPU targets remain in the original lifecycle")
        });
        let mut exit = lifecycle.begin_final_exit();
        for _ in 0..32 {
            match exit.poll() {
                LifecycleFinalExitOutcome::Pending { .. } => continue,
                LifecycleFinalExitOutcome::Exited
                | LifecycleFinalExitOutcome::ExitedWithFailure { .. }
                | LifecycleFinalExitOutcome::RetainedAtProcessBoundary { .. } => break,
            }
        }
        // A negative test keeps unresolved lifecycle custody through its own fail-closed Drop.
        drop(exit);
        self.execution.dispatcher.close();
        let mut drain = Box::pin(self.execution.spawner.begin_close().unwrap());
        let waker = self.execution.wake.waker();
        assert!(matches!(
            drain.as_mut().poll(&mut Context::from_waker(&waker)),
            Poll::Ready(Ok(()))
        ));
        self.execution.wake.disable();
        self.execution
            .runtime
            .shutdown_timeout(Duration::from_secs(1));
    }
}

#[test]
fn heterogeneous_roots_publish_once_at_accepted_bounds_and_last_release_exits_without_destroyed() {
    let mut fixture = Fixture::new(Instant::now() + STARTUP_LIMIT);
    let first = fixture.install(0);
    assert!(!fixture.core.poll_host_turn().directive().exits());
    assert_eq!(fixture.observations.publication_calls.get(), 0);
    assert!(fixture.observations.roots.borrow().is_empty());
    assert!(!fixture.state.borrow().committed);
    let second = fixture.install(1);
    for _ in 0..8 {
        if fixture.core.poll_host_turn().pending_installs() == 0 {
            break;
        }
    }
    assert!(fixture.state.borrow().committed);
    assert_eq!(fixture.observations.factory_calls.get(), 1);
    assert_eq!(fixture.observations.publication_calls.get(), 1);
    assert_eq!(*fixture.observations.roots.borrow(), [11, 22]);
    assert_eq!(
        *fixture.observations.bounds.borrow(),
        [
            Rect::new(
                Point::new(Px(0.0), Px(0.0)),
                Size::new(Px(321.0), Px(201.0))
            ),
            Rect::new(
                Point::new(Px(0.0), Px(0.0)),
                Size::new(Px(356.0), Px(206.0))
            ),
        ],
    );
    for binding in [first, second] {
        assert_eq!(
            fixture.core.state(binding),
            Some(NativeWindowEventState::Open)
        );
        assert!(
            !fixture
                .core
                .handle_captured_window_event(binding, &WindowEvent::RedrawRequested)
                .directive()
                .exits()
        );
    }
    assert_eq!(
        *fixture.observations.frames.borrow(),
        [metrics(0), metrics(1)]
    );
    fixture
        .core
        .handle_captured_window_event(first, &WindowEvent::CloseRequested);
    for _ in 0..8 {
        assert!(!fixture.core.poll_host_turn().directive().exits());
        if fixture.core.state(first) == Some(NativeWindowEventState::ReleasedAwaitingDestroyed) {
            break;
        }
    }
    assert_eq!(
        fixture.core.state(first),
        Some(NativeWindowEventState::ReleasedAwaitingDestroyed)
    );
    assert_eq!(
        fixture.core.state(second),
        Some(NativeWindowEventState::Open)
    );
    assert_eq!(fixture.observations.releases.get(), 1);
    assert!(!fixture.state.borrow().explicit_exit);
    assert!(fixture.state.borrow().exit_deadline.is_none());
    fixture
        .core
        .handle_captured_window_event(second, &WindowEvent::CloseRequested);
    assert!(fixture.state.borrow().explicit_exit);
    let original_deadline = fixture
        .state
        .borrow()
        .exit_deadline
        .expect("one final close budget");
    for _ in 0..8 {
        if fixture.core.poll_host_turn().directive().exits() {
            break;
        }
    }
    assert_eq!(
        fixture.core.state(second),
        Some(NativeWindowEventState::ReleasedAwaitingDestroyed)
    );
    assert_eq!(
        fixture.core.application_mut().poll_host(),
        NativeEventLoopDirective::EXIT
    );
    assert_eq!(
        fixture.state.borrow().exit_deadline,
        Some(original_deadline)
    );
    assert_eq!(fixture.observations.releases.get(), 2);
    assert_eq!(fixture.observations.root_drops.get(), 2);
    assert_eq!(
        fixture.startup.cleanup(),
        NativeInitialWindowCleanup::Released
    );
    assert!(fixture.state.borrow().error.is_none());
    fixture.shutdown();
}

#[test]
fn last_pending_close_latches_explicit_exit_before_a_release_failure() {
    let mut fixture = Fixture::new(Instant::now() + STARTUP_LIMIT);
    let [first, last] = fixture.open();
    fixture
        .core
        .handle_captured_window_event(first, &WindowEvent::CloseRequested);
    for _ in 0..8 {
        if fixture.core.poll_host_turn().pending_closes() == 0 {
            break;
        }
    }
    assert_eq!(
        fixture.core.state(first),
        Some(NativeWindowEventState::ReleasedAwaitingDestroyed)
    );
    assert!(!fixture.state.borrow().explicit_exit);
    fixture.observations.release.set(Release::Pending);
    let closing = fixture
        .core
        .handle_captured_window_event(last, &WindowEvent::CloseRequested);
    assert_eq!(
        closing.disposition(),
        NativeEventLoopDisposition::ClosePending
    );
    assert_eq!(
        fixture.core.state(last),
        Some(NativeWindowEventState::Closing)
    );
    assert!(fixture.state.borrow().explicit_exit);
    let deadline = fixture
        .state
        .borrow()
        .exit_deadline
        .expect("deadline is latched while Pending");
    fixture.observations.release.set(Release::Failed);
    let failed = fixture.core.poll_host_turn();
    assert!(failed.directive().exits());
    assert!(failed.transitions().iter().any(|transition| {
        transition.disposition() == NativeEventLoopDisposition::CloseRecoveryRequired
    }));
    assert!(
        fixture
            .core
            .application()
            .native
            .lifecycle()
            .recovery_requested()
    );
    assert!(fixture.state.borrow().committed);
    assert!(fixture.state.borrow().explicit_exit);
    assert_eq!(fixture.state.borrow().exit_deadline, Some(deadline));
    assert_eq!(fixture.observations.releases.get(), 1);
    assert_eq!(
        fixture.core.state(last),
        Some(NativeWindowEventState::Closing)
    );
    fixture.shutdown();
}

#[test]
fn idle_worker_wake_is_consumed_before_main_poll_and_callback_wake_survives_for_redraw() {
    let mut fixture = Fixture::new(Instant::now() + STARTUP_LIMIT);
    fixture.open();
    fixture.core.application_mut().take_window_redraw_requests();
    assert_eq!(
        fixture.core.poll_host_turn().directive(),
        NativeEventLoopDirective::WAIT
    );
    assert!(
        fixture
            .core
            .application_mut()
            .take_window_redraw_requests()
            .is_empty()
    );
    let constructor_thread = thread::current().id();
    let callbacks = Arc::new(Mutex::new(Vec::new()));
    let recorded = Arc::clone(&callbacks);
    let dispatcher = fixture.execution.dispatcher.clone();
    let (sent, received) = mpsc::channel();
    fixture.execution.dispatcher.dispatch_background(
        Box::new(move || {
            let worker = thread::current().id();
            let on_main = dispatcher.clone();
            dispatcher.dispatch_on_main_thread(Box::new(move || {
                recorded
                    .lock()
                    .unwrap()
                    .push((thread::current().id(), on_main.take_wake()));
                on_main.wake(None);
            }));
            sent.send(worker).unwrap();
        }),
        DispatchPriority::Normal,
    );
    assert_ne!(
        received.recv_timeout(Duration::from_secs(5)).unwrap(),
        constructor_thread
    );
    assert!(callbacks.lock().unwrap().is_empty());
    assert_eq!(
        fixture.core.poll_host_turn().directive(),
        NativeEventLoopDirective::WAIT
    );
    assert_eq!(*callbacks.lock().unwrap(), [(constructor_thread, false)]);
    assert_eq!(
        fixture.core.application_mut().take_window_redraw_requests(),
        [platform(0), platform(1)]
    );
    assert_eq!(
        fixture.core.poll_host_turn().directive(),
        NativeEventLoopDirective::WAIT
    );
    assert_eq!(
        fixture.core.application_mut().take_window_redraw_requests(),
        [platform(0), platform(1)]
    );
    for _ in 0..3 {
        assert_eq!(
            fixture.core.poll_host_turn().directive(),
            NativeEventLoopDirective::WAIT
        );
        assert!(
            fixture
                .core
                .application_mut()
                .take_window_redraw_requests()
                .is_empty()
        );
    }
    assert!(!fixture.execution.dispatcher.failed());
    assert!(!fixture.execution.wake.failed());
    fixture.shutdown();
}

#[test]
fn real_main_delayed_deadline_runs_on_the_constructor_thread_and_returns_to_idle_wait() {
    let mut fixture = Fixture::new(Instant::now() + STARTUP_LIMIT);
    fixture.open();
    fixture.core.application_mut().take_window_redraw_requests();
    let delay = Duration::from_millis(250);
    let earliest = Instant::now() + delay;
    let calls = Arc::new(Mutex::new(Vec::new()));
    let recorded = Arc::clone(&calls);
    fixture.execution.dispatcher.dispatch_after(
        delay,
        Box::new(move || {
            recorded.lock().unwrap().push(thread::current().id());
        }),
    );
    let latest = Instant::now() + delay;
    let directive = fixture.core.poll_host_turn().directive();
    let deadline = fixture
        .core
        .application()
        .main_deadline
        .expect("real scheduler deadline");
    assert!(earliest <= deadline && deadline <= latest);
    assert_eq!(directive, NativeEventLoopDirective::wait_until(deadline));
    assert!(calls.lock().unwrap().is_empty());
    assert_eq!(
        fixture.core.application_mut().take_window_redraw_requests(),
        [platform(0), platform(1)]
    );
    // Park against the actual dispatcher deadline; tolerate spurious wakeups without busy polling.
    while Instant::now() < deadline {
        thread::park_timeout(deadline.saturating_duration_since(Instant::now()));
    }
    assert!(!fixture.execution.dispatcher.take_wake());
    assert_eq!(
        fixture.core.poll_host_turn().directive(),
        NativeEventLoopDirective::WAIT
    );
    assert_eq!(*calls.lock().unwrap(), [thread::current().id()]);
    assert!(fixture.core.application().main_deadline.is_none());
    assert_eq!(
        fixture.core.application_mut().take_window_redraw_requests(),
        [platform(0), platform(1)]
    );
    assert_eq!(
        fixture.core.poll_host_turn().directive(),
        NativeEventLoopDirective::WAIT
    );
    assert!(
        fixture
            .core
            .application_mut()
            .take_window_redraw_requests()
            .is_empty()
    );
    fixture.shutdown();
}

#[test]
fn expired_startup_deadline_is_not_replaced_by_another_poll() {
    let expired = Instant::now() - Duration::from_secs(1);
    let mut fixture = Fixture::new(expired);
    for _ in 0..3 {
        assert_eq!(
            fixture.core.poll_host_turn().directive(),
            NativeEventLoopDirective::EXIT
        );
        assert_eq!(fixture.core.application().startup_deadline, expired);
        assert_eq!(
            fixture.state.borrow().error,
            Some(RunError::StartupTimedOut)
        );
        assert!(!fixture.state.borrow().explicit_exit);
    }
    assert_eq!(fixture.observations.publication_calls.get(), 0);
    fixture.shutdown();
}

#[test]
fn final_close_preserves_an_existing_expired_deadline() {
    let mut fixture = Fixture::new(Instant::now() + STARTUP_LIMIT);
    let [first, last] = fixture.open();
    fixture
        .core
        .handle_captured_window_event(first, &WindowEvent::CloseRequested);
    for _ in 0..8 {
        if fixture.core.poll_host_turn().pending_closes() == 0 {
            break;
        }
    }
    fixture.observations.release.set(Release::Pending);
    let expired = Instant::now() - Duration::from_secs(1);
    fixture.state.borrow_mut().exit_deadline = Some(expired);
    fixture
        .core
        .handle_captured_window_event(last, &WindowEvent::CloseRequested);
    assert!(fixture.state.borrow().explicit_exit);
    for _ in 0..3 {
        assert_eq!(
            fixture.core.application_mut().poll_host(),
            NativeEventLoopDirective::EXIT
        );
        assert_eq!(fixture.state.borrow().exit_deadline, Some(expired));
        assert_eq!(
            fixture.state.borrow().error,
            Some(RunError::ShutdownTimedOut)
        );
    }
    fixture.observations.release.set(Release::Ready);
    fixture.shutdown();
}

#[test]
fn production_publish_rejects_the_whole_heterogeneous_family_and_returns_its_original_values() {
    let mut fixture = Fixture::new(Instant::now() + STARTUP_LIMIT);
    fixture.observations.reject_second_render.set(true);
    fixture.install(0);
    fixture.install(1);
    for _ in 0..8 {
        if fixture.core.poll_host_turn().directive().exits() {
            break;
        }
    }
    assert_eq!(fixture.observations.publication_calls.get(), 1);
    assert_eq!(*fixture.observations.roots.borrow(), [11, 22]);
    assert!(!fixture.state.borrow().committed);
    assert!(
        !fixture
            .core
            .application()
            .native
            .lifecycle()
            .recovery_requested()
    );
    assert_eq!(
        fixture.startup.cleanup(),
        NativeInitialWindowCleanup::Released
    );
    assert_eq!(fixture.observations.root_drops.get(), 0);
    assert!(fixture.observations.resource_drops.borrow().is_empty());
    fixture.core.application_mut().native.event_loop_exited();
    let windows = match fixture.startup.take() {
        Some(NativeInitialWindowStartupOutcome::Completed {
            value: Published::Rejected(windows, None),
            cleanup: NativeInitialWindowCleanup::Released,
        }) => windows,
        _ => panic!("a clean render rejection must return the entire original typed family"),
    };
    assert_eq!(windows.0.key(), WindowKey::new("first"));
    assert_eq!(windows.1.key(), WindowKey::new("second"));
    assert_eq!(windows.0.title_text(), "First CPU native root");
    assert_eq!(windows.1.title_text(), "Second CPU native root");
    assert_eq!(windows.0.root.value, 11);
    assert_eq!(windows.1.root.0.value, 22);
    assert!(Rc::ptr_eq(
        &windows.0.root.observations,
        &fixture.observations
    ));
    assert!(Rc::ptr_eq(
        &windows.1.root.0.observations,
        &fixture.observations
    ));
    let observations = Rc::clone(&fixture.observations);
    fixture.shutdown();
    assert_eq!(observations.root_drops.get(), 0);
    assert!(observations.resource_drops.borrow().is_empty());
    drop(windows);
    assert_eq!(observations.root_drops.get(), 2);
    let mut resource_drops = observations.resource_drops.borrow().clone();
    resource_drops.sort_unstable();
    assert_eq!(resource_drops, [11, 22]);
}

#[test]
fn actual_uncalled_startup_resolves_to_original_typed_windows_before_any_root_or_resource_drop() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .build()
        .unwrap();
    let wake = NativeEventLoopWake::default();
    let execution = Execution {
        dispatcher: TokioDispatcher::new(runtime.handle().clone(), wake.waker()),
        spawner: Arc::new(TokioSpawner::new(runtime.handle().clone())),
        runtime,
        wake,
    };
    let observations = Rc::new(Observations::default());
    let spec = new({
        let observations = Rc::clone(&observations);
        move |cx| initial_windows(cx, observations)
    });
    let prepared = startup::prepare(
        spec,
        ApplicationLifecycleBootstrap::new_with_execution_ports(
            Port::new(),
            execution.dispatcher.clone(),
            execution.spawner.clone(),
        ),
    )
    .unwrap_or_else(|_| panic!("the real unbound Wgpu port must prepare without a GPU"));
    let descriptions = prepared
        .windows
        .titles()
        .into_iter()
        .enumerate()
        .map(|(index, title)| {
            NativeLifecycleInitialWindow::new(
                platform(index),
                WindowAttributes::default().with_title(title),
            )
        })
        .collect();
    let uncalled = Rc::new(RefCell::new(Some(prepared.windows)));
    let intake = Rc::clone(&uncalled);
    let continuation = move |lifecycle: &mut Lifecycle, targets: &[NativeInitialWindowTarget]| {
        super::super::publish::<WgpuBackendBootstrap, Windows>(
            lifecycle,
            intake
                .borrow_mut()
                .take()
                .expect("one original root intake"),
            targets,
        )
    };
    let (native, startup) = NativeLifecycleApplication::new(
        prepared.lifecycle,
        descriptions,
        WgpuBackendBootstrap,
        continuation,
    )
    .unwrap_or_else(|_| panic!("unbound native startup owns the original continuation"));
    drop(native);
    let startup_result = startup.take();
    assert!(matches!(
        &startup_result,
        Some(NativeInitialWindowStartupOutcome::Uncalled {
            cleanup: NativeInitialWindowCleanup::Released,
            ..
        })
    ));
    let lifecycle = startup
        .take_owner()
        .expect("the same unbound native owner")
        .into_lifecycle()
        .unwrap_or_else(|_| panic!("no target was bound before native handback"));
    let error = Some(RunError::NativeEventLoop);
    let shutdown = super::super::finish(
        super::super::select_terminal(lifecycle, &RunState::default(), error),
        execution,
        Instant::now() + Duration::from_secs(5),
    );
    assert_eq!(shutdown.outcome(), RunShutdownOutcome::Exited);
    assert!(!shutdown.retains_custody());
    let result =
        super::super::resolve_run::<(), Windows, _>(startup_result, &uncalled, error, shutdown);
    let windows = match result {
        Err(RunFailure::RejectedWindows {
            windows,
            error: RunError::NativeEventLoop,
            shutdown,
        }) => {
            assert_eq!(shutdown.outcome(), RunShutdownOutcome::Exited);
            assert!(!shutdown.retains_custody());
            assert!(shutdown.recovery().is_none());
            windows
        }
        other => panic!("the public failure must return the original uncalled family: {other:?}"),
    };
    assert!(uncalled.borrow().is_none());
    assert_eq!(observations.factory_calls.get(), 1);
    assert!(observations.roots.borrow().is_empty());
    assert_eq!(observations.root_drops.get(), 0);
    assert!(observations.resource_drops.borrow().is_empty());
    assert_eq!(windows.0.key(), WindowKey::new("first"));
    assert_eq!(windows.1.key(), WindowKey::new("second"));
    assert_eq!(windows.0.title_text(), "First CPU native root");
    assert_eq!(windows.1.title_text(), "Second CPU native root");
    assert_eq!(windows.0.root.value, 11);
    assert_eq!(windows.1.root.0.value, 22);
    assert!(Rc::ptr_eq(&windows.0.root.observations, &observations));
    assert!(Rc::ptr_eq(&windows.1.root.0.observations, &observations));
    drop(windows);
    assert_eq!(observations.root_drops.get(), 2);
    let mut resource_drops = observations.resource_drops.borrow().clone();
    resource_drops.sort_unstable();
    assert_eq!(resource_drops, [11, 22]);
}
