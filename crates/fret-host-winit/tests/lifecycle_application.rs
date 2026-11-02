mod support;

#[path = "lifecycle_application/native_text.rs"]
mod native_text;

#[path = "lifecycle_application/ime_feedback.rs"]
mod ime_feedback;

#[path = "lifecycle_application/native_pointer.rs"]
mod native_pointer;

#[path = "lifecycle_application/dynamic_windows.rs"]
mod dynamic_windows;

#[path = "lifecycle_application/occluded.rs"]
mod occluded;

use std::cell::Cell;
use std::future::{Future, Ready, ready};
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll};

use fret_core::AppWindowId;
use fret_host_winit::{
    NativeEventLoopApplication, NativeEventLoopCore, NativeEventLoopDisposition,
    NativeEventLoopOwner, NativeInitialWindowCleanup, NativeInitialWindowPublication,
    NativeInitialWindowPublicationDisposition, NativeInitialWindowStartupOutcome,
    NativeInitialWindowTarget, NativeLifecycleApplication, NativeLifecycleInitialWindow,
    NativeLifecyclePort, NativeOpaqueWindowTargetLease, NativeWindowBinding,
    NativeWindowEventState, NativeWindowRegistrationError,
};
use fret_render::{
    BorrowedSurfaceTarget, RenderBackendBootstrap, RenderTargetColorSpace, SurfaceMetrics,
    SurfaceMetricsRevision,
};
use fret_runtime::lifecycle::{
    ApplicationLifecycle, ApplicationLifecycleBootstrap, ApplicationLifecyclePort,
    LifecycleInitialWindowRequest, LifecycleInitialWindowStaticBatchOpenOutcome,
    LifecycleInitialWindowStaticOpenOutcome, LifecyclePortError, LifecycleWindowRequest,
};
use fret_runtime::resource::ScopeKey;
use fret_ui::element::TextProps;
use fret_ui::publication::InitialWindowUiBatchMember;
use fret_ui::{IntoElement, View, ViewCx};
use slotmap::KeyData;
use winit::dpi::{PhysicalSize, Size as WinitSize};
use winit::event::WindowEvent;
use winit::window::{WindowAttributes, WindowId};

use support::{FrameMode, MockBackend};

fn native(raw: usize) -> WindowId {
    WindowId::from_raw(raw)
}

fn application(raw: u64) -> AppWindowId {
    AppWindowId::from(KeyData::from_ffi(raw))
}

fn opaque_target_lease<A>(
    core: &NativeEventLoopCore<A>,
    binding: NativeWindowBinding,
) -> Result<NativeOpaqueWindowTargetLease, NativeWindowRegistrationError> {
    // SAFETY: these tests own a complete headless core and never substitute the opaque target for
    // a retained real winit Window.
    unsafe { core.opaque_target_lease_unchecked(binding) }
}

#[derive(Debug, Default)]
struct RejectingBootstrap;

impl RenderBackendBootstrap for RejectingBootstrap {
    type Backend = MockBackend;
    type Error = &'static str;
    type Future = Ready<Result<Self::Backend, Self::Error>>;

    fn begin(
        &mut self,
        _target: &BorrowedSurfaceTarget<'_>,
        _metrics: SurfaceMetrics,
    ) -> Result<Self::Future, Self::Error> {
        Ok(ready(Err("bootstrap rejected")))
    }
}

#[derive(Debug, Default)]
struct StartRejectingBootstrap;

impl RenderBackendBootstrap for StartRejectingBootstrap {
    type Backend = MockBackend;
    type Error = &'static str;
    type Future = Ready<Result<Self::Backend, Self::Error>>;

    fn begin(
        &mut self,
        _target: &BorrowedSurfaceTarget<'_>,
        _metrics: SurfaceMetrics,
    ) -> Result<Self::Future, Self::Error> {
        Err("bootstrap start rejected")
    }
}

#[derive(Debug, Default)]
struct PanickingBootstrap;

impl RenderBackendBootstrap for PanickingBootstrap {
    type Backend = MockBackend;
    type Error = &'static str;
    type Future = Ready<Result<Self::Backend, Self::Error>>;

    fn begin(
        &mut self,
        _target: &BorrowedSurfaceTarget<'_>,
        _metrics: SurfaceMetrics,
    ) -> Result<Self::Future, Self::Error> {
        panic!("bootstrap start panicked")
    }
}

#[derive(Debug)]
struct ObservedBootstrap {
    backend: Option<MockBackend>,
}

struct ObservedSignals {
    render_mode: Rc<Cell<FrameMode>>,
    render_occluded: Rc<Cell<bool>>,
    render_calls: Rc<Cell<usize>>,
    present_calls: Rc<Cell<usize>>,
    metrics_calls: Rc<Cell<usize>>,
    last_metrics: Rc<Cell<Option<SurfaceMetrics>>>,
}

impl ObservedBootstrap {
    fn new(release_polls: u8) -> (Self, ObservedSignals) {
        Self::with_backend(MockBackend::new(release_polls))
    }

    fn with_backend(backend: MockBackend) -> (Self, ObservedSignals) {
        let render_mode = Rc::clone(&backend.render_mode);
        let render_occluded = Rc::clone(&backend.render_occluded);
        let render_calls = Rc::clone(&backend.render_calls);
        let present_calls = Rc::clone(&backend.present_calls);
        let metrics_calls = Rc::clone(&backend.metrics_calls);
        let last_metrics = Rc::clone(&backend.last_metrics);
        (
            Self {
                backend: Some(backend),
            },
            ObservedSignals {
                render_mode,
                render_occluded,
                render_calls,
                present_calls,
                metrics_calls,
                last_metrics,
            },
        )
    }
}

impl RenderBackendBootstrap for ObservedBootstrap {
    type Backend = MockBackend;
    type Error = &'static str;
    type Future = Ready<Result<Self::Backend, Self::Error>>;

    fn begin(
        &mut self,
        _target: &BorrowedSurfaceTarget<'_>,
        _metrics: SurfaceMetrics,
    ) -> Result<Self::Future, Self::Error> {
        Ok(ready(
            self.backend
                .take()
                .ok_or("observed bootstrap already consumed"),
        ))
    }
}

#[derive(Debug, Clone)]
struct PendingOnceBootstrap {
    polls: Rc<Cell<usize>>,
}

impl PendingOnceBootstrap {
    fn new() -> (Self, Rc<Cell<usize>>) {
        let polls = Rc::new(Cell::new(0));
        (
            Self {
                polls: Rc::clone(&polls),
            },
            polls,
        )
    }
}

struct PendingOnceFuture {
    polls: Rc<Cell<usize>>,
}

impl Future for PendingOnceFuture {
    type Output = Result<MockBackend, &'static str>;

    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        let polls = self.polls.get();
        self.polls.set(polls.saturating_add(1));
        if polls == 0 {
            context.waker().wake_by_ref();
            Poll::Pending
        } else {
            Poll::Ready(Ok(MockBackend::new(0)))
        }
    }
}

impl RenderBackendBootstrap for PendingOnceBootstrap {
    type Backend = MockBackend;
    type Error = &'static str;
    type Future = PendingOnceFuture;

    fn begin(
        &mut self,
        _target: &BorrowedSurfaceTarget<'_>,
        _metrics: SurfaceMetrics,
    ) -> Result<Self::Future, Self::Error> {
        Ok(PendingOnceFuture {
            polls: Rc::clone(&self.polls),
        })
    }
}

struct RootView;

impl View for RootView {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        TextProps::new("event-loop lifecycle root")
    }
}

struct CountedRootView {
    drops: Rc<Cell<usize>>,
}

impl Drop for CountedRootView {
    fn drop(&mut self) {
        self.drops.set(self.drops.get().saturating_add(1));
    }
}

impl View for CountedRootView {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        TextProps::new("counted event-loop lifecycle root")
    }
}

struct PanickingDropRootView {
    drops: Rc<Cell<usize>>,
}

impl Drop for PanickingDropRootView {
    fn drop(&mut self) {
        self.drops.set(self.drops.get().saturating_add(1));
        panic!("initial native root destructor panicked")
    }
}

impl View for PanickingDropRootView {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        TextProps::new("panicking-drop event-loop lifecycle root")
    }
}

type RootStartup<R> = LifecycleInitialWindowStaticOpenOutcome<R, Option<R>, LifecyclePortError>;
type NativeTestLifecycle<B> = ApplicationLifecycle<NativeLifecyclePort<B>>;
type BootstrapLifecycle<S> = NativeTestLifecycle<<S as RenderBackendBootstrap>::Backend>;
type StartupApplication<S, F, T> = NativeLifecycleApplication<S, F, T>;
type RootApplication<R, S, F> = StartupApplication<S, F, RootStartup<R>>;
type InitialTargets = [NativeInitialWindowTarget];
type RootPublication<R> = NativeInitialWindowPublication<RootStartup<R>>;
type PairPublication = NativeInitialWindowPublication<PairStartup>;

fn single_application<R, S>(
    request: LifecycleWindowRequest,
    root: R,
    bootstrap: S,
) -> RootApplication<
    R,
    S,
    impl FnOnce(&mut BootstrapLifecycle<S>, &InitialTargets) -> RootPublication<R>,
>
where
    R: View + 'static,
    S: RenderBackendBootstrap,
{
    let attributes = WindowAttributes::default().with_title(request.name());
    let lifecycle = ApplicationLifecycleBootstrap::new(NativeLifecyclePort::new())
        .attach_ui()
        .unwrap_or_else(|_| panic!("one UI authority"));
    NativeLifecycleApplication::new(
        lifecycle,
        vec![NativeLifecycleInitialWindow::new(
            request.platform_window(),
            attributes,
        )],
        bootstrap,
        move |lifecycle, targets| {
            let outcome = lifecycle.open_initial_window_static_batch(
                LifecycleInitialWindowRequest::new(request, root),
                |cx| {
                    let window = cx.window(0).expect("one staged Window");
                    let root = cx
                        .take_static_roots::<LifecycleInitialWindowRequest<R>>()
                        .expect("one concrete root");
                    let (port, authorization) = cx
                        .take_port_and_ui_authorization()
                        .expect("one UI authorization");
                    port.ui_mut()
                        .publish_initial_window_static_batch(
                            authorization,
                            InitialWindowUiBatchMember::new(
                                window.platform_window(),
                                targets[0].bounds,
                                "root",
                                root,
                            ),
                            false,
                        )
                        .into_lifecycle_outcome(|_| LifecyclePortError::new(0x13_80))
                },
            );
            let disposition = match &outcome {
                LifecycleInitialWindowStaticOpenOutcome::Committed { windows } => {
                    NativeInitialWindowPublicationDisposition::Committed {
                        windows: windows.clone(),
                    }
                }
                LifecycleInitialWindowStaticOpenOutcome::Rejected { .. } => {
                    NativeInitialWindowPublicationDisposition::Rejected
                }
                LifecycleInitialWindowStaticOpenOutcome::RecoveryRequired { windows, .. } => {
                    NativeInitialWindowPublicationDisposition::RecoveryRequired {
                        windows: windows.clone(),
                    }
                }
            };
            NativeInitialWindowPublication {
                disposition,
                value: outcome,
            }
        },
    )
    .unwrap_or_else(|_| panic!("prepared native owner"))
    .0
}

#[test]
fn composition_is_the_application_owned_by_the_real_winit_handler() {
    fn assert_handler<T: winit::application::ApplicationHandler>(_: &T) {}
    let (bootstrap, _) = ObservedBootstrap::new(0);
    let request = LifecycleWindowRequest::new(
        application(30),
        ScopeKey::from_u128(0x1314),
        "handler",
        None,
    );
    let owner = NativeEventLoopOwner::new(single_application(request, RootView, bootstrap));
    assert_handler(&owner);
}

#[test]
fn initial_window_transfers_configured_native_attributes_once() {
    let platform_window = application(31);
    let initial = NativeLifecycleInitialWindow::new(
        platform_window,
        WindowAttributes::default()
            .with_title("hidden lifecycle smoke")
            .with_visible(false)
            .with_surface_size(PhysicalSize::new(360, 240)),
    );
    let lifecycle = ApplicationLifecycleBootstrap::new(NativeLifecyclePort::new())
        .attach_ui()
        .unwrap_or_else(|_| panic!("one UI authority"));
    let (mut application, _startup) = NativeLifecycleApplication::new(
        lifecycle,
        vec![initial],
        ObservedBootstrap {
            backend: Some(MockBackend::new(0)),
        },
        |_, _| NativeInitialWindowPublication {
            disposition: NativeInitialWindowPublicationDisposition::Rejected,
            value: (),
        },
    )
    .unwrap_or_else(|_| panic!("prepared native owner"));
    let requests = application.take_window_open_requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].application(), platform_window);
    assert_eq!(requests[0].attributes().title, "hidden lifecycle smoke");
    assert!(!requests[0].attributes().visible);
    assert_eq!(
        requests[0].attributes().surface_size,
        Some(WinitSize::Physical(PhysicalSize::new(360, 240)))
    );
    assert!(application.take_window_open_requests().is_empty());
}

#[test]
fn composition_owns_install_bootstrap_exact_redraw_and_release() {
    let platform_window = application(32);
    let request = LifecycleWindowRequest::new(
        platform_window,
        ScopeKey::from_u128(0x1316),
        "production-shaped lifecycle window",
        None,
    );
    let (bootstrap, signals) = ObservedBootstrap::new(1);
    let application = single_application(request, RootView, bootstrap);
    let mut core = NativeEventLoopCore::new(application);
    let requests = core.application_mut().take_window_open_requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].application(), platform_window);
    assert!(
        core.application_mut()
            .take_window_open_requests()
            .is_empty()
    );
    let binding = core
        .begin_window_install(native(10), platform_window)
        .expect("fresh native binding");
    let lease = opaque_target_lease(&core, binding).expect("exact opaque install authority");
    let pending = core.application_mut().begin_opaque_window_install(
        binding,
        lease,
        (),
        SurfaceMetrics::initial(320, 200),
    );
    let started = core.finish_window_install(binding, pending);
    assert_eq!(
        started.disposition(),
        NativeEventLoopDisposition::InstallPending
    );

    core.poll_host_turn();
    let installed = core.poll_host_turn();
    assert_eq!(installed.pending_installs(), 0);
    assert_eq!(installed.transitions().len(), 1);
    assert_eq!(
        installed.transitions()[0].disposition(),
        NativeEventLoopDisposition::InstallAccepted
    );
    assert!(
        core.application()
            .lifecycle_window(platform_window)
            .is_some()
    );

    let resize = core.handle_window_event(
        native(10),
        &WindowEvent::SurfaceResized(winit::dpi::PhysicalSize::new(640, 400)),
    );
    assert_eq!(
        resize.disposition(),
        NativeEventLoopDisposition::EventDispatched
    );
    assert!(resize.requests_redraw());
    assert_eq!(signals.metrics_calls.get(), 1);
    let metrics = signals
        .last_metrics
        .get()
        .expect("the accepted resize reaches the injected backend");
    assert_eq!(metrics.physical_size(), (640, 400));
    assert_eq!(metrics.revision().get(), 2);

    let duplicate_resize = core.handle_window_event(
        native(10),
        &WindowEvent::SurfaceResized(winit::dpi::PhysicalSize::new(640, 400)),
    );
    assert_eq!(
        duplicate_resize.disposition(),
        NativeEventLoopDisposition::EventDispatched
    );
    assert_eq!(signals.metrics_calls.get(), 1);

    let scale = core.handle_window_event(
        native(10),
        &WindowEvent::ScaleFactorChanged {
            scale_factor: 2.0,
            surface_size_writer: winit::event::SurfaceSizeWriter::new(std::sync::Weak::new()),
        },
    );
    assert_eq!(
        scale.disposition(),
        NativeEventLoopDisposition::EventDispatched
    );
    assert_eq!(signals.metrics_calls.get(), 2);
    let metrics = signals
        .last_metrics
        .get()
        .expect("the accepted scale update reaches the injected backend");
    assert_eq!(metrics.physical_size(), (640, 400));
    assert_eq!(metrics.scale_factor(), 2.0);
    assert_eq!(metrics.revision().get(), 3);

    let frame = core.handle_window_event(native(10), &WindowEvent::RedrawRequested);
    assert_eq!(frame.disposition(), NativeEventLoopDisposition::FrameDriven);
    assert!(!frame.directive().exits());
    assert_eq!(signals.render_calls.get(), 1);
    assert_eq!(signals.present_calls.get(), 1);

    let close = core.handle_window_event(native(10), &WindowEvent::CloseRequested);
    assert_eq!(
        close.disposition(),
        NativeEventLoopDisposition::ClosePending
    );
    let released = core.poll_host_turn();
    assert_eq!(released.transitions().len(), 1);
    assert_eq!(
        released.transitions()[0].disposition(),
        NativeEventLoopDisposition::ReleaseAwaitingDestroyed
    );
    let destroyed = core.handle_window_event(native(10), &WindowEvent::Destroyed);
    assert_eq!(
        destroyed.disposition(),
        NativeEventLoopDisposition::DestroyedAfterRelease
    );
    assert!(
        core.application()
            .lifecycle_window(platform_window)
            .is_none()
    );
}

#[test]
fn composition_defers_metrics_until_an_acknowledged_rebind() {
    let platform_window = application(321);
    let request = LifecycleWindowRequest::new(
        platform_window,
        ScopeKey::from_u128(0x13_40),
        "deferred rebind metrics lifecycle window",
        None,
    );
    let backend = MockBackend::new(0).with_render_mode(FrameMode::RebindOnce);
    let (bootstrap, signals) = ObservedBootstrap::with_backend(backend);
    let application = single_application(request, RootView, bootstrap);
    let mut core = NativeEventLoopCore::new(application);
    let request = core
        .application_mut()
        .take_window_open_requests()
        .pop()
        .expect("one initial Window request");
    assert_eq!(request.application(), platform_window);
    let binding = core
        .begin_window_install(native(321), platform_window)
        .expect("fresh native binding");
    let lease = opaque_target_lease(&core, binding).expect("exact opaque install authority");
    let pending = core.application_mut().begin_opaque_window_install(
        binding,
        lease,
        (),
        SurfaceMetrics::initial(320, 200),
    );
    core.finish_window_install(binding, pending);
    core.poll_host_turn();
    core.poll_host_turn();

    let first = core.handle_window_event(native(321), &WindowEvent::RedrawRequested);
    assert_eq!(first.disposition(), NativeEventLoopDisposition::FrameDriven);
    assert!(!first.directive().exits());
    assert_eq!(signals.render_calls.get(), 1);
    assert_eq!(signals.present_calls.get(), 0);
    assert!(!core.application().recovery_requested());

    let resize = core.handle_window_event(
        native(321),
        &WindowEvent::SurfaceResized(PhysicalSize::new(800, 600)),
    );
    assert_eq!(
        resize.disposition(),
        NativeEventLoopDisposition::EventDispatched
    );
    assert!(!resize.directive().exits());
    assert_eq!(signals.metrics_calls.get(), 0);

    let rebound = core.poll_host_turn();
    assert!(!rebound.directive().exits());
    assert_eq!(signals.metrics_calls.get(), 1);
    assert_eq!(
        signals
            .last_metrics
            .get()
            .expect("deferred resize reaches the new binding")
            .physical_size(),
        (800, 600)
    );

    let second = core.handle_window_event(native(321), &WindowEvent::RedrawRequested);
    assert_eq!(
        second.disposition(),
        NativeEventLoopDisposition::FrameDriven
    );
    assert!(!second.directive().exits());
    assert_eq!(signals.render_calls.get(), 2);
    assert_eq!(signals.present_calls.get(), 1);
    assert!(!core.application().recovery_requested());
}

#[test]
fn composition_retains_pending_bootstrap_until_the_same_binding_is_ready() {
    let platform_window = application(33);
    let request = LifecycleWindowRequest::new(
        platform_window,
        ScopeKey::from_u128(0x1317),
        "pending lifecycle window",
        None,
    );
    let (bootstrap, polls) = PendingOnceBootstrap::new();
    let application = single_application(request, RootView, bootstrap);
    let mut core = NativeEventLoopCore::new(application);
    let binding = core
        .begin_window_install(native(11), platform_window)
        .expect("fresh native binding");
    let lease = opaque_target_lease(&core, binding).expect("exact opaque install authority");
    let pending = core.application_mut().begin_opaque_window_install(
        binding,
        lease,
        (),
        SurfaceMetrics::initial(320, 200),
    );
    let started = core.finish_window_install(binding, pending);
    assert_eq!(
        started.disposition(),
        NativeEventLoopDisposition::InstallPending
    );

    let first_poll = core.poll_host_turn();
    assert_eq!(polls.get(), 1);
    assert_eq!(first_poll.pending_installs(), 1);
    assert_eq!(first_poll.transitions().len(), 1);
    assert_eq!(
        first_poll.transitions()[0].disposition(),
        NativeEventLoopDisposition::InstallPending
    );
    assert_eq!(
        core.state(binding),
        Some(NativeWindowEventState::Installing)
    );
    assert!(
        core.application()
            .lifecycle_window(platform_window)
            .is_none()
    );

    let second_poll = core.poll_host_turn();
    assert_eq!(polls.get(), 2);
    assert_eq!(second_poll.pending_installs(), 1);
    assert_eq!(
        second_poll.transitions()[0].disposition(),
        NativeEventLoopDisposition::InstallPending
    );
    let second_poll = core.poll_host_turn();
    assert_eq!(polls.get(), 2);
    assert_eq!(second_poll.pending_installs(), 0);
    assert_eq!(second_poll.transitions().len(), 1);
    assert_eq!(
        second_poll.transitions()[0].disposition(),
        NativeEventLoopDisposition::InstallAccepted
    );
    assert_eq!(core.state(binding), Some(NativeWindowEventState::Open));
    assert!(
        core.application()
            .lifecycle_window(platform_window)
            .is_some()
    );
}

#[test]
fn composition_fails_closed_when_surface_metrics_cannot_form_logical_bounds() {
    let platform_window = application(38);
    let request = LifecycleWindowRequest::new(
        platform_window,
        ScopeKey::from_u128(0x1322),
        "unrepresentable lifecycle window",
        None,
    );
    let root_drops = Rc::new(Cell::new(0));
    let (bootstrap, _) = ObservedBootstrap::new(0);
    let application = single_application(
        request,
        CountedRootView {
            drops: Rc::clone(&root_drops),
        },
        bootstrap,
    );
    let mut core = NativeEventLoopCore::new(application);
    let binding = core
        .begin_window_install(native(16), platform_window)
        .expect("fresh native binding");
    let lease = opaque_target_lease(&core, binding).expect("exact opaque install authority");
    let metrics = SurfaceMetrics::new(
        SurfaceMetricsRevision::new(2).expect("non-zero metrics revision"),
        320,
        200,
        f64::MAX,
        RenderTargetColorSpace::Srgb,
        true,
    )
    .expect("surface metrics retain the backend-neutral f64 scale contract");
    let pending = core
        .application_mut()
        .begin_opaque_window_install(binding, lease, (), metrics);
    let started = core.finish_window_install(binding, pending);
    assert_eq!(
        started.disposition(),
        NativeEventLoopDisposition::InstallPending
    );

    let pending = core.poll_host_turn();
    assert_eq!(pending.pending_installs(), 1);
    assert!(core.application().recovery_requested());
    assert_eq!(root_drops.get(), 0);
    let recovery = core.poll_host_turn();
    assert_eq!(recovery.transitions().len(), 1);
    assert_eq!(
        recovery.transitions()[0].disposition(),
        NativeEventLoopDisposition::InstallReleasedAfterInstall
    );
    assert!(recovery.transitions()[0].releases_window());
    assert!(recovery.transitions()[0].directive().exits());
    assert!(core.application().recovery_requested());
    assert_eq!(root_drops.get(), 0);
}

#[test]
fn composition_rejects_unrepresentable_scale_before_backend_metrics_mutation() {
    let platform_window = application(39);
    let request = LifecycleWindowRequest::new(
        platform_window,
        ScopeKey::from_u128(0x1323),
        "invalid-scale lifecycle window",
        None,
    );
    let (bootstrap, signals) = ObservedBootstrap::new(0);
    let application = single_application(request, RootView, bootstrap);
    let mut core = NativeEventLoopCore::new(application);
    let binding = core
        .begin_window_install(native(17), platform_window)
        .expect("fresh native binding");
    let lease = opaque_target_lease(&core, binding).expect("exact opaque install authority");
    let pending = core.application_mut().begin_opaque_window_install(
        binding,
        lease,
        (),
        SurfaceMetrics::initial(320, 200),
    );
    let started = core.finish_window_install(binding, pending);
    assert_eq!(
        started.disposition(),
        NativeEventLoopDisposition::InstallPending
    );
    core.poll_host_turn();
    let installed = core.poll_host_turn();
    assert_eq!(installed.pending_installs(), 0);
    assert_eq!(
        installed.transitions()[0].disposition(),
        NativeEventLoopDisposition::InstallAccepted
    );

    let invalid = core.handle_window_event(
        native(17),
        &WindowEvent::ScaleFactorChanged {
            scale_factor: 1.0e-40,
            surface_size_writer: winit::event::SurfaceSizeWriter::new(std::sync::Weak::new()),
        },
    );

    assert_eq!(
        invalid.disposition(),
        NativeEventLoopDisposition::EventDispatched
    );
    assert!(invalid.directive().exits());
    assert!(core.application().recovery_requested());
    assert_eq!(signals.metrics_calls.get(), 0);
    assert_eq!(signals.last_metrics.get(), None);
}

#[test]
fn composition_enters_recovery_when_backend_rejects_metrics() {
    let platform_window = application(40);
    let request = LifecycleWindowRequest::new(
        platform_window,
        ScopeKey::from_u128(0x1324),
        "metrics-rejection lifecycle window",
        None,
    );
    let (bootstrap, signals) =
        ObservedBootstrap::with_backend(MockBackend::new(0).with_metrics_mode(FrameMode::Reject));
    let application = single_application(request, RootView, bootstrap);
    let mut core = NativeEventLoopCore::new(application);
    let binding = core
        .begin_window_install(native(18), platform_window)
        .expect("fresh native binding");
    let lease = opaque_target_lease(&core, binding).expect("exact opaque install authority");
    let pending = core.application_mut().begin_opaque_window_install(
        binding,
        lease,
        (),
        SurfaceMetrics::initial(320, 200),
    );
    let started = core.finish_window_install(binding, pending);
    assert_eq!(
        started.disposition(),
        NativeEventLoopDisposition::InstallPending
    );
    core.poll_host_turn();
    let installed = core.poll_host_turn();
    assert_eq!(installed.pending_installs(), 0);
    assert_eq!(
        installed.transitions()[0].disposition(),
        NativeEventLoopDisposition::InstallAccepted
    );

    let rejected = core.handle_window_event(
        native(18),
        &WindowEvent::SurfaceResized(winit::dpi::PhysicalSize::new(640, 400)),
    );

    assert_eq!(
        rejected.disposition(),
        NativeEventLoopDisposition::EventDispatched
    );
    assert!(rejected.directive().exits());
    assert!(core.application().recovery_requested());
    assert_eq!(signals.metrics_calls.get(), 1);
    assert_eq!(
        signals
            .last_metrics
            .get()
            .expect("the backend receives the exact rejected revision")
            .revision()
            .get(),
        2
    );
}

#[test]
fn composition_cleanly_rejects_a_reclaimable_backend_failure() {
    let platform_window = application(34);
    let request = LifecycleWindowRequest::new(
        platform_window,
        ScopeKey::from_u128(0x1318),
        "rejected lifecycle window",
        None,
    );
    let root_drops = Rc::new(Cell::new(0));
    let application = single_application(
        request,
        CountedRootView {
            drops: Rc::clone(&root_drops),
        },
        RejectingBootstrap,
    );
    let mut core = NativeEventLoopCore::new(application);
    let binding = core
        .begin_window_install(native(12), platform_window)
        .expect("fresh native binding");
    let lease = opaque_target_lease(&core, binding).expect("exact opaque install authority");
    let pending = core.application_mut().begin_opaque_window_install(
        binding,
        lease,
        (),
        SurfaceMetrics::initial(320, 200),
    );
    let started = core.finish_window_install(binding, pending);
    assert_eq!(
        started.disposition(),
        NativeEventLoopDisposition::InstallPending
    );

    let rejected = core.poll_host_turn();
    assert_eq!(rejected.pending_installs(), 0);
    assert_eq!(rejected.transitions().len(), 1);
    assert_eq!(
        rejected.transitions()[0].disposition(),
        NativeEventLoopDisposition::InstallRejected
    );
    assert!(rejected.transitions()[0].releases_window());
    assert!(rejected.transitions()[0].directive().exits());
    assert_eq!(
        core.state(binding),
        Some(NativeWindowEventState::ReleasedAwaitingDestroyed)
    );
    assert!(
        core.application()
            .lifecycle_window(platform_window)
            .is_none()
    );
    assert!(!core.application().recovery_requested());
    assert_eq!(root_drops.get(), 0);
    core.application_mut().event_loop_exited();
    let custody = core.application().startup_custody();
    match custody.take().expect("uncalled startup custody") {
        NativeInitialWindowStartupOutcome::Uncalled { continuation, .. } => drop(continuation),
        _ => panic!("backend rejection must not invoke publication"),
    }
    assert_eq!(root_drops.get(), 1);

    let destroyed = core.handle_window_event(native(12), &WindowEvent::Destroyed);
    assert_eq!(
        destroyed.disposition(),
        NativeEventLoopDisposition::DestroyedAfterRelease
    );
}

#[test]
fn composition_cleanly_rejects_a_reclaimable_bootstrap_start_failure() {
    let platform_window = application(35);
    let request = LifecycleWindowRequest::new(
        platform_window,
        ScopeKey::from_u128(0x1319),
        "start-rejected lifecycle window",
        None,
    );
    let root_drops = Rc::new(Cell::new(0));
    let application = single_application(
        request,
        CountedRootView {
            drops: Rc::clone(&root_drops),
        },
        StartRejectingBootstrap,
    );
    let mut core = NativeEventLoopCore::new(application);
    let binding = core
        .begin_window_install(native(13), platform_window)
        .expect("fresh native binding");
    let lease = opaque_target_lease(&core, binding).expect("exact opaque install authority");
    let outcome = core.application_mut().begin_opaque_window_install(
        binding,
        lease,
        (),
        SurfaceMetrics::initial(320, 200),
    );
    let rejected = core.finish_window_install(binding, outcome);

    assert_eq!(
        rejected.disposition(),
        NativeEventLoopDisposition::InstallRejected
    );
    assert!(rejected.releases_window());
    assert!(rejected.directive().exits());
    assert!(!core.application().recovery_requested());
    assert_eq!(root_drops.get(), 0);
    core.application_mut().event_loop_exited();
    let custody = core.application().startup_custody();
    match custody.take().expect("uncalled startup custody") {
        NativeInitialWindowStartupOutcome::Uncalled { continuation, .. } => drop(continuation),
        _ => panic!("backend rejection must not invoke publication"),
    }
    assert_eq!(root_drops.get(), 1);
}

#[test]
fn composition_quarantines_an_unrecoverable_bootstrap_panic() {
    let platform_window = application(36);
    let request = LifecycleWindowRequest::new(
        platform_window,
        ScopeKey::from_u128(0x1320),
        "panicking lifecycle window",
        None,
    );
    let root_drops = Rc::new(Cell::new(0));
    let application = single_application(
        request,
        CountedRootView {
            drops: Rc::clone(&root_drops),
        },
        PanickingBootstrap,
    );
    let mut core = NativeEventLoopCore::new(application);
    let binding = core
        .begin_window_install(native(14), platform_window)
        .expect("fresh native binding");
    let lease = opaque_target_lease(&core, binding).expect("exact opaque install authority");
    let outcome = core.application_mut().begin_opaque_window_install(
        binding,
        lease,
        (),
        SurfaceMetrics::initial(320, 200),
    );
    let recovery = core.finish_window_install(binding, outcome);

    assert_eq!(
        recovery.disposition(),
        NativeEventLoopDisposition::InstallRecoveryRequired
    );
    assert!(!recovery.releases_window());
    assert!(recovery.directive().exits());
    assert_eq!(core.state(binding), Some(NativeWindowEventState::Closing));
    assert!(core.application().recovery_requested());
    assert_eq!(root_drops.get(), 0);
}

#[test]
fn composition_retains_panicking_root_drop_custody_during_clean_rejection() {
    let platform_window = application(37);
    let request = LifecycleWindowRequest::new(
        platform_window,
        ScopeKey::from_u128(0x1321),
        "drop-panicking lifecycle window",
        None,
    );
    let root_drops = Rc::new(Cell::new(0));
    let application = single_application(
        request,
        PanickingDropRootView {
            drops: Rc::clone(&root_drops),
        },
        RejectingBootstrap,
    );
    let mut core = NativeEventLoopCore::new(application);
    let binding = core
        .begin_window_install(native(15), platform_window)
        .expect("fresh native binding");
    let lease = opaque_target_lease(&core, binding).expect("exact opaque install authority");
    let pending = core.application_mut().begin_opaque_window_install(
        binding,
        lease,
        (),
        SurfaceMetrics::initial(320, 200),
    );
    let started = core.finish_window_install(binding, pending);
    assert_eq!(
        started.disposition(),
        NativeEventLoopDisposition::InstallPending
    );

    let recovery = core.poll_host_turn();
    assert_eq!(recovery.transitions().len(), 1);
    assert_eq!(
        recovery.transitions()[0].disposition(),
        NativeEventLoopDisposition::InstallRejected
    );
    assert!(recovery.transitions()[0].releases_window());
    assert!(recovery.transitions()[0].directive().exits());
    assert!(!core.application().recovery_requested());
    assert_eq!(root_drops.get(), 0);
    core.application_mut().event_loop_exited();
    let custody = core.application().startup_custody();
    match custody.take().expect("uncalled startup custody") {
        NativeInitialWindowStartupOutcome::Uncalled { continuation, .. } => {
            let dropped =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(continuation)));
            assert!(dropped.is_err());
        }
        _ => panic!("backend rejection must not invoke publication"),
    }
    assert_eq!(root_drops.get(), 1);
}

struct FirstBatchRoot {
    tag: u64,
    drops: Rc<Cell<usize>>,
}

impl View for FirstBatchRoot {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        TextProps::new("first heterogeneous root")
    }
}

impl Drop for FirstBatchRoot {
    fn drop(&mut self) {
        self.drops.set(self.drops.get() + 1);
    }
}

struct SecondBatchRoot {
    label: &'static str,
    drops: Rc<Cell<usize>>,
}

impl View for SecondBatchRoot {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        TextProps::new("second heterogeneous root")
    }
}

impl Drop for SecondBatchRoot {
    fn drop(&mut self) {
        self.drops.set(self.drops.get() + 1);
    }
}

type PairBatch = (
    LifecycleInitialWindowRequest<FirstBatchRoot>,
    LifecycleInitialWindowRequest<SecondBatchRoot>,
);
type PairStartup = LifecycleInitialWindowStaticBatchOpenOutcome<PairBatch, LifecyclePortError>;

struct FamilyBootstrap {
    members: std::collections::VecDeque<(MockBackend, Rc<Cell<bool>>, bool)>,
}

struct FamilyFuture {
    backend: Option<MockBackend>,
    ready: Rc<Cell<bool>>,
    reject: bool,
}

impl Future for FamilyFuture {
    type Output = Result<MockBackend, &'static str>;

    fn poll(self: Pin<&mut Self>, _context: &mut Context<'_>) -> Poll<Self::Output> {
        let this = self.get_mut();
        if !this.ready.get() {
            return Poll::Pending;
        }
        if this.reject {
            return Poll::Ready(Err("member bootstrap rejected"));
        }
        Poll::Ready(this.backend.take().ok_or("family member already polled"))
    }
}

impl RenderBackendBootstrap for FamilyBootstrap {
    type Backend = MockBackend;
    type Error = &'static str;
    type Future = FamilyFuture;

    fn begin(
        &mut self,
        _target: &BorrowedSurfaceTarget<'_>,
        _metrics: SurfaceMetrics,
    ) -> Result<Self::Future, Self::Error> {
        let (backend, ready, reject) =
            self.members.pop_front().ok_or("unexpected family target")?;
        Ok(FamilyFuture {
            backend: Some(backend),
            ready,
            reject,
        })
    }
}

fn pair_application<S: RenderBackendBootstrap<Backend = MockBackend>>(
    bootstrap: S,
    calls: Rc<Cell<usize>>,
    first_drops: Rc<Cell<usize>>,
    second_drops: Rc<Cell<usize>>,
    reject_second_scope: bool,
) -> StartupApplication<
    S,
    impl FnOnce(&mut NativeTestLifecycle<MockBackend>, &InitialTargets) -> PairPublication,
    PairStartup,
> {
    pair_application_with_projection(
        bootstrap,
        calls,
        first_drops,
        second_drops,
        reject_second_scope,
        |_, publication| publication,
    )
}

fn pair_application_with_projection<S, G>(
    bootstrap: S,
    calls: Rc<Cell<usize>>,
    first_drops: Rc<Cell<usize>>,
    second_drops: Rc<Cell<usize>>,
    reject_second_scope: bool,
    project: G,
) -> StartupApplication<
    S,
    impl FnOnce(&mut NativeTestLifecycle<MockBackend>, &InitialTargets) -> PairPublication,
    PairStartup,
>
where
    S: RenderBackendBootstrap<Backend = MockBackend>,
    G: FnOnce(
        &mut ApplicationLifecycle<NativeLifecyclePort<MockBackend>>,
        NativeInitialWindowPublication<PairStartup>,
    ) -> NativeInitialWindowPublication<PairStartup>,
{
    let first = application(101);
    let second = application(102);
    let first_request =
        LifecycleWindowRequest::new(first, ScopeKey::from_u128(0x15_b1), "first", None);
    let second_request = LifecycleWindowRequest::new(
        second,
        ScopeKey::from_u128(if reject_second_scope {
            0x15_b1
        } else {
            0x15_b2
        }),
        "second",
        None,
    );
    let roots = (
        FirstBatchRoot {
            tag: 741,
            drops: first_drops,
        },
        SecondBatchRoot {
            label: "member-two",
            drops: second_drops,
        },
    );
    let lifecycle = ApplicationLifecycleBootstrap::new(NativeLifecyclePort::new())
        .attach_ui()
        .unwrap_or_else(|_| panic!("one prepared UI authority"));
    NativeLifecycleApplication::new(
        lifecycle,
        vec![
            NativeLifecycleInitialWindow::new(
                first,
                WindowAttributes::default().with_title("first"),
            ),
            NativeLifecycleInitialWindow::new(
                second,
                WindowAttributes::default().with_title("second"),
            ),
        ],
        bootstrap,
        move |lifecycle, targets| {
            calls.set(calls.get() + 1);
            assert_eq!(targets.len(), 2);
            assert_eq!(targets[0].platform_window(), first);
            assert_eq!(targets[1].platform_window(), second);
            let value = lifecycle.open_initial_window_static_batch(
                (
                    LifecycleInitialWindowRequest::new(first_request, roots.0),
                    LifecycleInitialWindowRequest::new(second_request, roots.1),
                ),
                |cx| {
                    let first = cx.window(0).expect("first staged Window");
                    let second = cx.window(1).expect("second staged Window");
                    let roots = cx
                        .take_static_roots::<PairBatch>()
                        .expect("two concrete root types");
                    let (port, authorization) = cx
                        .take_port_and_ui_authorization()
                        .expect("one pair authorization");
                    port.ui_mut()
                        .publish_initial_window_static_batch(
                            authorization,
                            (
                                InitialWindowUiBatchMember::new(
                                    first.platform_window(),
                                    targets[0].bounds,
                                    "first",
                                    roots.0,
                                ),
                                InitialWindowUiBatchMember::new(
                                    second.platform_window(),
                                    targets[1].bounds,
                                    "second",
                                    roots.1,
                                ),
                            ),
                            false,
                        )
                        .into_lifecycle_outcome(|_| LifecyclePortError::new(0x15_b0))
                },
            );
            let disposition = match &value {
                LifecycleInitialWindowStaticOpenOutcome::Committed { windows } => {
                    NativeInitialWindowPublicationDisposition::Committed {
                        windows: windows.clone(),
                    }
                }
                LifecycleInitialWindowStaticOpenOutcome::Rejected { .. } => {
                    NativeInitialWindowPublicationDisposition::Rejected
                }
                LifecycleInitialWindowStaticOpenOutcome::RecoveryRequired { windows, .. } => {
                    NativeInitialWindowPublicationDisposition::RecoveryRequired {
                        windows: windows.clone(),
                    }
                }
            };
            project(
                lifecycle,
                NativeInitialWindowPublication { disposition, value },
            )
        },
    )
    .unwrap_or_else(|_| panic!("bounded pair owner"))
    .0
}

#[test]
fn heterogeneous_pair_waits_for_every_target_and_each_poll_takes_its_own_installed_receipt() {
    let second_ready = Rc::new(Cell::new(false));
    let first_backend = MockBackend::new(0);
    let first_renders = Rc::clone(&first_backend.render_calls);
    let second_backend = MockBackend::new(0);
    let second_renders = Rc::clone(&second_backend.render_calls);
    let second_metrics = Rc::clone(&second_backend.last_metrics);
    let bootstrap = FamilyBootstrap {
        members: [
            (first_backend, Rc::new(Cell::new(true)), false),
            (second_backend, Rc::clone(&second_ready), false),
        ]
        .into(),
    };
    let calls = Rc::new(Cell::new(0));
    let app = pair_application(
        bootstrap,
        Rc::clone(&calls),
        Rc::new(Cell::new(0)),
        Rc::new(Cell::new(0)),
        false,
    );
    let startup = app.startup_custody();
    let mut core = NativeEventLoopCore::new(app);
    assert_eq!(core.application_mut().take_window_open_requests().len(), 2);
    let first = core
        .begin_window_install(native(101), application(101))
        .expect("first binding");
    let second = core
        .begin_window_install(native(102), application(102))
        .expect("second binding");
    for binding in [first, second] {
        let lease = opaque_target_lease(&core, binding).expect("member install lease");
        let outcome = core.application_mut().begin_opaque_window_install(
            binding,
            lease,
            (),
            SurfaceMetrics::initial(320, 200),
        );
        assert_eq!(
            core.finish_window_install(binding, outcome).disposition(),
            NativeEventLoopDisposition::InstallPending
        );
    }
    let pending = core.poll_host_turn();
    assert_eq!(pending.pending_installs(), 2);
    assert_eq!(calls.get(), 0);
    assert!(startup.take().is_none());
    assert!(
        core.application()
            .lifecycle_window(application(101))
            .is_none()
    );
    assert_eq!(
        core.handle_captured_window_event(first, &WindowEvent::RedrawRequested)
            .disposition(),
        NativeEventLoopDisposition::RejectedWindowState
    );
    second_ready.set(true);
    let barrier = core.poll_host_turn();
    assert_eq!(calls.get(), 1);
    assert_eq!(barrier.pending_installs(), 2);
    assert!(
        startup.take().is_none(),
        "typed result stays host-owned until loop exit"
    );
    assert!(barrier.transitions().iter().all(|t| !t.requests_redraw()));
    for binding in [first, second] {
        assert_eq!(
            core.state(binding),
            Some(NativeWindowEventState::Installing)
        );
        assert!(
            core.application()
                .lifecycle_window(binding.application())
                .is_some()
        );
    }
    // Poll in reverse order: the last-ready target must not have taken the first receipt.
    for binding in [second, first] {
        let outcome = core.application_mut().poll_window_install(binding);
        let fret_host_winit::NativeWindowInstallOutcome::Accepted {
            installed,
            directive,
        } = outcome
        else {
            panic!("each committed member owns one receipt")
        };
        assert_eq!(installed.binding(), binding);
        let accepted = core.finish_window_install(
            binding,
            fret_host_winit::NativeWindowInstallOutcome::accepted(installed, directive),
        );
        assert_eq!(
            accepted.disposition(),
            NativeEventLoopDisposition::InstallAccepted
        );
        assert!(accepted.requests_redraw());
    }
    assert_eq!(calls.get(), 1);
    for binding in [first, second] {
        assert!(
            !core
                .handle_captured_window_event(binding, &WindowEvent::RedrawRequested)
                .directive()
                .exits()
        );
    }
    assert_eq!(first_renders.get(), 1);
    assert_eq!(second_renders.get(), 1);
    let close = core.handle_captured_window_event(first, &WindowEvent::CloseRequested);
    assert!(
        close.releases_window() || close.disposition() == NativeEventLoopDisposition::ClosePending
    );
    for _ in 0..4 {
        if core.state(first) == Some(NativeWindowEventState::ReleasedAwaitingDestroyed) {
            break;
        }
        core.poll_host_turn();
    }
    assert_eq!(
        core.state(first),
        Some(NativeWindowEventState::ReleasedAwaitingDestroyed)
    );
    assert_eq!(
        core.handle_captured_window_event(first, &WindowEvent::Destroyed)
            .disposition(),
        NativeEventLoopDisposition::DestroyedAfterRelease
    );
    assert!(
        !core
            .handle_captured_window_event(
                second,
                &WindowEvent::SurfaceResized(PhysicalSize::new(900, 600))
            )
            .directive()
            .exits()
    );
    assert!(
        !core
            .handle_captured_window_event(second, &WindowEvent::RedrawRequested)
            .directive()
            .exits()
    );
    assert_eq!(first_renders.get(), 1);
    assert_eq!(second_renders.get(), 2);
    assert_eq!(
        second_metrics.get().expect("B's metrics").physical_size(),
        (900, 600)
    );
    assert!(
        !core
            .application_mut()
            .enqueue_window_event(first, fret_core::Event::WindowFocusChanged(true))
    );
    assert!(
        core.application_mut()
            .enqueue_window_event(second, fret_core::Event::WindowFocusChanged(true))
    );
    // Reuse the old native ID under a new registry generation. Captured old callbacks fail closed.
    let replacement = core
        .begin_window_install(first.native(), application(103))
        .expect("new registry generation");
    assert_ne!(replacement.generation(), first.generation());
    assert_eq!(
        core.handle_captured_window_event(first, &WindowEvent::RedrawRequested)
            .disposition(),
        NativeEventLoopDisposition::RejectedStaleBinding
    );
    assert_eq!(calls.get(), 1);
    core.application_mut().event_loop_exited();
    match startup.take().expect("typed pair result") {
        NativeInitialWindowStartupOutcome::Completed {
            value: LifecycleInitialWindowStaticOpenOutcome::Committed { windows },
            cleanup,
        } => {
            assert_eq!(cleanup, NativeInitialWindowCleanup::RetainedForRecovery);
            assert_eq!(windows.len(), 2);
        }
        _ => panic!("the pair commits once"),
    }
    assert!(startup.take().is_none());
}

#[test]
fn second_member_rejection_returns_both_exact_root_types_and_releases_installed_targets() {
    let first_drops = Rc::new(Cell::new(0));
    let second_drops = Rc::new(Cell::new(0));
    let calls = Rc::new(Cell::new(0));
    let app = pair_application(
        support::ReadyBootstrap::new(0),
        Rc::clone(&calls),
        Rc::clone(&first_drops),
        Rc::clone(&second_drops),
        true,
    );
    let startup = app.startup_custody();
    let mut core = NativeEventLoopCore::new(app);
    let mut bindings = Vec::new();
    for id in [101, 102] {
        let binding = core
            .begin_window_install(native(id as usize), application(id))
            .expect("pair binding");
        let lease = opaque_target_lease(&core, binding).expect("pair lease");
        let outcome = core.application_mut().begin_opaque_window_install(
            binding,
            lease,
            support::DropProbe(Rc::new(Cell::new(0))),
            SurfaceMetrics::initial(320, 200),
        );
        core.finish_window_install(binding, outcome);
        bindings.push(binding);
    }
    let ready = core.poll_host_turn();
    assert!(ready.transitions().iter().all(|t| !t.requests_redraw()));
    assert_eq!(calls.get(), 1);
    assert_eq!(first_drops.get(), 0);
    assert_eq!(second_drops.get(), 0);
    let cleanup = core.poll_host_turn();
    assert_eq!(cleanup.pending_installs(), 0);
    assert!(cleanup.transitions().iter().all(|t| {
        t.disposition() == NativeEventLoopDisposition::InstallReleasedAfterInstall
            && t.releases_window()
    }));
    assert_eq!(startup.cleanup(), NativeInitialWindowCleanup::Released);
    core.application_mut().event_loop_exited();
    match startup.take().expect("typed rejected family") {
        NativeInitialWindowStartupOutcome::Completed {
            value: LifecycleInitialWindowStaticOpenOutcome::Rejected { values, error },
            cleanup,
        } => {
            assert_eq!(values.0.tag, 741);
            assert_eq!(values.1.label, "member-two");
            assert_eq!(error.member(), Some(1));
            assert_eq!(cleanup, NativeInitialWindowCleanup::Released);
            drop(values);
        }
        _ => panic!("member two must return both exact typed values"),
    }
    assert_eq!(first_drops.get(), 1);
    assert_eq!(second_drops.get(), 1);
    for binding in bindings {
        assert!(
            core.application()
                .lifecycle_window(binding.application())
                .is_none()
        );
    }
}

#[test]
fn second_backend_reject_retains_uncalled_family_while_first_installed_target_drains() {
    let first_backend = MockBackend::new(2);
    let release_polls = Rc::clone(&first_backend.release_polls);
    let first_target_drops = Rc::new(Cell::new(0));
    let first_drops = Rc::new(Cell::new(0));
    let second_drops = Rc::new(Cell::new(0));
    let calls = Rc::new(Cell::new(0));
    let app = pair_application(
        FamilyBootstrap {
            members: [
                (first_backend, Rc::new(Cell::new(true)), false),
                (MockBackend::new(0), Rc::new(Cell::new(true)), true),
            ]
            .into(),
        },
        Rc::clone(&calls),
        Rc::clone(&first_drops),
        Rc::clone(&second_drops),
        false,
    );
    let startup = app.startup_custody();
    let mut core = NativeEventLoopCore::new(app);
    for id in [101, 102] {
        let binding = core
            .begin_window_install(native(id as usize), application(id))
            .expect("binding");
        let lease = opaque_target_lease(&core, binding).expect("lease");
        let target_drops = if id == 101 {
            Rc::clone(&first_target_drops)
        } else {
            Rc::new(Cell::new(0))
        };
        let outcome = core.application_mut().begin_opaque_window_install(
            binding,
            lease,
            support::DropProbe(target_drops),
            SurfaceMetrics::initial(320, 200),
        );
        core.finish_window_install(binding, outcome);
    }
    let failed = core.poll_host_turn();
    assert!(!failed.directive().exits());
    assert_eq!(calls.get(), 0);
    assert_eq!(first_target_drops.get(), 0);
    assert!(release_polls.get() < 2);
    assert!(startup.take().is_none());
    for _ in 0..8 {
        if core.poll_host_turn().directive().exits() {
            break;
        }
    }
    assert_eq!(first_target_drops.get(), 1);
    assert_eq!(first_drops.get(), 0);
    assert_eq!(second_drops.get(), 0);
    assert!(!core.application().recovery_requested());
    core.application_mut().event_loop_exited();
    match startup.take().expect("uncalled pair handback") {
        NativeInitialWindowStartupOutcome::Uncalled {
            continuation,
            cleanup,
            ..
        } => {
            assert_eq!(cleanup, NativeInitialWindowCleanup::Released);
            drop(continuation);
        }
        _ => panic!("backend rejection must retain the uncalled concrete family"),
    }
    assert_eq!(first_drops.get(), 1);
    assert_eq!(second_drops.get(), 1);
}

struct ArityRoot<const N: usize>;

impl<const N: usize> View for ArityRoot<N> {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<N> {
        TextProps::new("maximum native static family")
    }
}

macro_rules! family {
    ($last:expr) => { $last };
    ($head:expr, $($tail:expr),+) => { ($head, family!($($tail),+)) };
}

macro_rules! family_type {
    ($last:ty) => { LifecycleInitialWindowRequest<$last> };
    ($head:ty, $($tail:ty),+) => { (LifecycleInitialWindowRequest<$head>, family_type!($($tail),+)) };
}

#[test]
fn maximum_eight_concrete_roots_share_one_native_static_batch_and_final_exit_lifecycle() {
    type Eight = family_type!(
        ArityRoot<1>,
        ArityRoot<2>,
        ArityRoot<3>,
        ArityRoot<4>,
        ArityRoot<5>,
        ArityRoot<6>,
        ArityRoot<7>,
        ArityRoot<8>
    );
    let calls = Rc::new(Cell::new(0));
    let publication_calls = Rc::clone(&calls);
    let lifecycle = ApplicationLifecycleBootstrap::new(NativeLifecyclePort::new())
        .attach_ui()
        .unwrap_or_else(|_| panic!("one prepared lifecycle"));
    let initial = (1..=8)
        .map(|id| {
            NativeLifecycleInitialWindow::new(
                application(200 + id),
                WindowAttributes::default().with_title(format!("member {id}")),
            )
        })
        .collect();
    let (app, startup) = NativeLifecycleApplication::new(
        lifecycle,
        initial,
        support::ReadyBootstrap::new(1),
        move |lifecycle, targets| {
            publication_calls.set(publication_calls.get() + 1);
            macro_rules! request {
                ($id:literal) => {
                    LifecycleInitialWindowRequest::new(
                        LifecycleWindowRequest::new(
                            application(200 + $id),
                            ScopeKey::from_u128(0x15_b000 + $id),
                            "arity",
                            None,
                        ),
                        ArityRoot::<$id>,
                    )
                };
            }
            let value = lifecycle.open_initial_window_static_batch(
                family!(
                    request!(1),
                    request!(2),
                    request!(3),
                    request!(4),
                    request!(5),
                    request!(6),
                    request!(7),
                    request!(8)
                ),
                |cx| {
                    let (r1, (r2, (r3, (r4, (r5, (r6, (r7, r8))))))) = cx
                        .take_static_roots::<Eight>()
                        .expect("eight concrete roots");
                    let (port, authorization) = cx
                        .take_port_and_ui_authorization()
                        .expect("one authorization for eight");
                    macro_rules! member {
                        ($index:literal, $root:ident) => {
                            InitialWindowUiBatchMember::new(
                                targets[$index].platform_window(),
                                targets[$index].bounds,
                                "arity-root",
                                $root,
                            )
                        };
                    }
                    port.ui_mut()
                        .publish_initial_window_static_batch(
                            authorization,
                            family!(
                                member!(0, r1),
                                member!(1, r2),
                                member!(2, r3),
                                member!(3, r4),
                                member!(4, r5),
                                member!(5, r6),
                                member!(6, r7),
                                member!(7, r8)
                            ),
                            false,
                        )
                        .into_lifecycle_outcome(|_| LifecyclePortError::new(0x15_b8))
                },
            );
            let disposition = match &value {
                LifecycleInitialWindowStaticOpenOutcome::Committed { windows } => {
                    NativeInitialWindowPublicationDisposition::Committed {
                        windows: windows.clone(),
                    }
                }
                LifecycleInitialWindowStaticOpenOutcome::Rejected { .. } => {
                    NativeInitialWindowPublicationDisposition::Rejected
                }
                LifecycleInitialWindowStaticOpenOutcome::RecoveryRequired { windows, .. } => {
                    NativeInitialWindowPublicationDisposition::RecoveryRequired {
                        windows: windows.clone(),
                    }
                }
            };
            NativeInitialWindowPublication { disposition, value }
        },
    )
    .unwrap_or_else(|_| panic!("eight-member owner"));
    let mut core = NativeEventLoopCore::new(app);
    assert_eq!(core.application_mut().take_window_open_requests().len(), 8);
    let mut bindings = Vec::new();
    for id in 1..=8 {
        let binding = core
            .begin_window_install(native(200 + id), application(200 + id as u64))
            .expect("arity binding");
        let lease = opaque_target_lease(&core, binding).expect("arity lease");
        let outcome = core.application_mut().begin_opaque_window_install(
            binding,
            lease,
            (),
            SurfaceMetrics::initial(320, 200),
        );
        core.finish_window_install(binding, outcome);
        bindings.push(binding);
    }
    assert_eq!(core.poll_host_turn().pending_installs(), 8);
    assert_eq!(calls.get(), 1);
    assert_eq!(core.poll_host_turn().pending_installs(), 0);
    assert_eq!(calls.get(), 1);
    for binding in &bindings {
        assert_eq!(core.state(*binding), Some(NativeWindowEventState::Open));
        assert!(
            !core
                .handle_captured_window_event(*binding, &WindowEvent::RedrawRequested)
                .directive()
                .exits()
        );
    }
    for binding in &bindings {
        let transition = core.handle_captured_window_event(*binding, &WindowEvent::CloseRequested);
        assert!(!transition.directive().exits());
    }
    for _ in 0..6 {
        let polled = core.poll_host_turn();
        assert!(!polled.directive().exits());
        assert!(!core.application().recovery_requested());
        if polled.pending_closes() == 0 {
            break;
        }
    }
    for binding in bindings {
        assert_eq!(
            core.state(binding),
            Some(NativeWindowEventState::ReleasedAwaitingDestroyed)
        );
        assert_eq!(
            core.handle_captured_window_event(binding, &WindowEvent::Destroyed)
                .disposition(),
            NativeEventLoopDisposition::DestroyedAfterRelease
        );
    }
    core.application_mut().event_loop_exited();
    match startup.take().expect("typed maximum family outcome") {
        NativeInitialWindowStartupOutcome::Completed {
            value: LifecycleInitialWindowStaticOpenOutcome::Committed { windows },
            ..
        } => assert_eq!(windows.len(), 8),
        _ => panic!("eight roots commit together"),
    }
    let app = core.into_application();
    let lifecycle = app
        .into_lifecycle()
        .unwrap_or_else(|_| panic!("all exact targets released"));
    let mut exit = lifecycle.begin_final_exit();
    assert!(matches!(
        exit.poll(),
        fret_runtime::lifecycle::LifecycleFinalExitOutcome::Exited
    ));
}

#[test]
fn uncertain_release_retains_targets_and_uncalled_typed_roots_without_false_rollback() {
    let target_drops = Rc::new(Cell::new(0));
    let first_drops = Rc::new(Cell::new(0));
    let second_drops = Rc::new(Cell::new(0));
    let app = pair_application(
        FamilyBootstrap {
            members: [
                (MockBackend::new(u8::MAX), Rc::new(Cell::new(true)), false),
                (MockBackend::new(0), Rc::new(Cell::new(true)), true),
            ]
            .into(),
        },
        Rc::new(Cell::new(0)),
        Rc::clone(&first_drops),
        Rc::clone(&second_drops),
        false,
    );
    let startup = app.startup_custody();
    let mut core = NativeEventLoopCore::new(app);
    for id in [101, 102] {
        let binding = core
            .begin_window_install(native(id as usize), application(id))
            .expect("binding");
        let lease = opaque_target_lease(&core, binding).expect("lease");
        let outcome = core.application_mut().begin_opaque_window_install(
            binding,
            lease,
            support::DropProbe(if id == 101 {
                Rc::clone(&target_drops)
            } else {
                Rc::new(Cell::new(0))
            }),
            SurfaceMetrics::initial(320, 200),
        );
        core.finish_window_install(binding, outcome);
    }
    for _ in 0..20 {
        if core.poll_host_turn().directive().exits() {
            break;
        }
    }
    assert!(core.application().recovery_requested());
    assert_eq!(target_drops.get(), 0);
    assert_eq!(first_drops.get(), 0);
    assert_eq!(second_drops.get(), 0);
    core.application_mut().event_loop_exited();
    match startup.take().expect("retained failure disposition") {
        NativeInitialWindowStartupOutcome::Uncalled {
            continuation,
            cleanup,
            ..
        } => {
            assert_eq!(cleanup, NativeInitialWindowCleanup::RetainedForRecovery);
            drop(continuation);
        }
        _ => panic!("no publication or root erasure on backend failure"),
    }
    assert_eq!(first_drops.get(), 1);
    assert_eq!(second_drops.get(), 1);
    drop(core);
    assert_eq!(target_drops.get(), 0);
}

#[test]
fn constructor_rejection_returns_the_same_prepared_lifecycle_and_uncalled_input() {
    for ids in [Vec::new(), (0..9).collect(), vec![1, 1]] {
        let lifecycle =
            ApplicationLifecycleBootstrap::new(NativeLifecyclePort::<MockBackend>::new())
                .attach_ui()
                .unwrap_or_else(|_| panic!("prepared lifecycle"));
        let origin = lifecycle.origin();
        let calls = Rc::new(Cell::new(0));
        let observed = Rc::clone(&calls);
        let initial = ids
            .iter()
            .map(|id| {
                NativeLifecycleInitialWindow::new(
                    application(1000 + id),
                    WindowAttributes::default(),
                )
            })
            .collect();
        let rejected = match NativeLifecycleApplication::new(
            lifecycle,
            initial,
            support::ReadyBootstrap::new(0),
            move |_, _| {
                observed.set(observed.get() + 1);
                NativeInitialWindowPublication {
                    disposition: NativeInitialWindowPublicationDisposition::Rejected,
                    value: (),
                }
            },
        ) {
            Ok(_) => panic!("empty, nine, or duplicate families must reject"),
            Err(rejected) => rejected,
        };
        assert_eq!(
            rejected.reason,
            fret_host_winit::NativeInitialWindowFailure::InvalidFamily
        );
        assert_eq!(rejected.lifecycle.origin(), origin);
        assert_eq!(rejected.initial_windows.len(), ids.len());
        assert_eq!(calls.get(), 0);
        let mut exit = rejected.lifecycle.begin_final_exit();
        assert!(matches!(
            exit.poll(),
            fret_runtime::lifecycle::LifecycleFinalExitOutcome::Exited
        ));
    }
}

#[test]
fn actual_static_commit_cannot_be_reclassified_by_rejected_or_wrong_recovery_projection() {
    for projection in 0..4 {
        let first_drops = Rc::new(Cell::new(0));
        let second_drops = Rc::new(Cell::new(0));
        let target_drops = Rc::new(Cell::new(0));
        let app = pair_application_with_projection(
            support::ReadyBootstrap::new(0),
            Rc::new(Cell::new(0)),
            Rc::clone(&first_drops),
            Rc::clone(&second_drops),
            false,
            move |lifecycle, mut publication| {
                let NativeInitialWindowPublicationDisposition::Committed { windows } =
                    &publication.disposition
                else {
                    panic!("the real static batch must commit before the projection bug")
                };
                let mut reported = windows.clone();
                match projection {
                    0 => {
                        publication.disposition =
                            NativeInitialWindowPublicationDisposition::Rejected
                    }
                    1 => {
                        publication.disposition =
                            NativeInitialWindowPublicationDisposition::RecoveryRequired {
                                windows: Vec::new(),
                            }
                    }
                    2 | 3 => {
                        reported[1] = reported[0];
                        if projection == 3 {
                            lifecycle.request_recovery(
                                fret_runtime::recovery::RecoveryMode::NativeRestart,
                                fret_runtime::recovery::RecoveryTarget::Runtime,
                                fret_runtime::RuntimeRestartReason::UiPlacementWorkFailed,
                            );
                            assert!(lifecycle.window_for_platform(application(101)).is_none());
                        }
                        publication.disposition =
                            NativeInitialWindowPublicationDisposition::RecoveryRequired {
                                windows: reported,
                            };
                    }
                    _ => unreachable!(),
                }
                publication
            },
        );
        let origin = app.lifecycle().origin();
        let startup = app.startup_custody();
        let mut core = NativeEventLoopCore::new(app);
        let mut bindings = Vec::new();
        for id in [101, 102] {
            let binding = core
                .begin_window_install(native(id as usize), application(id))
                .expect("exact member");
            let lease = opaque_target_lease(&core, binding).expect("exact lease");
            let outcome = core.application_mut().begin_opaque_window_install(
                binding,
                lease,
                support::DropProbe(Rc::clone(&target_drops)),
                SurfaceMetrics::initial(320, 200),
            );
            core.finish_window_install(binding, outcome);
            bindings.push(binding);
        }
        core.poll_host_turn();
        let failed = core.poll_host_turn();
        assert!(core.application().recovery_requested());
        assert_eq!(
            startup.cleanup(),
            NativeInitialWindowCleanup::RetainedForRecovery
        );
        assert!(
            failed
                .transitions()
                .iter()
                .all(|transition| !transition.releases_window())
        );
        assert_eq!(target_drops.get(), 0);
        for binding in &bindings {
            assert_eq!(core.state(*binding), Some(NativeWindowEventState::Closing));
            if projection != 3 {
                let actual = core
                    .application()
                    .lifecycle_window(binding.application())
                    .expect("actual Window retained");
                assert_eq!(actual.platform_window(), binding.application());
            }
        }
        // A consuming runner destroys the handler before composition observes either return slot.
        drop(core);
        assert_eq!(target_drops.get(), 0);
        match startup.take().expect("unchanged concrete committed result") {
            NativeInitialWindowStartupOutcome::Completed {
                value: LifecycleInitialWindowStaticOpenOutcome::Committed { windows },
                cleanup,
            } => {
                assert_eq!(windows.len(), 2);
                assert_eq!(cleanup, NativeInitialWindowCleanup::RetainedForRecovery);
            }
            _ => panic!("the host must retain T even when its independent projection is wrong"),
        }
        let owner = startup
            .take_owner()
            .expect("original lifecycle survives consuming Drop");
        assert_eq!(owner.lifecycle().origin(), origin);
        let lifecycle = owner
            .into_lifecycle()
            .unwrap_or_else(|_| panic!("all target custody is runtime-owned"));
        let mut exit = lifecycle.begin_final_exit();
        for _ in 0..8 {
            match exit.poll() {
                fret_runtime::lifecycle::LifecycleFinalExitOutcome::Pending { .. } => {}
                fret_runtime::lifecycle::LifecycleFinalExitOutcome::Exited
                | fret_runtime::lifecycle::LifecycleFinalExitOutcome::ExitedWithFailure {
                    ..
                } => break,
                _ => panic!("known committed targets must remain available to existing teardown"),
            }
        }
        assert_eq!(target_drops.get(), 2);
        assert_eq!(first_drops.get(), 1);
        assert_eq!(second_drops.get(), 1);
        assert!(startup.take_owner().is_none());
        assert!(startup.take().is_none());
    }
}

#[test]
fn callback_panic_after_real_commit_preserves_the_original_lifecycle_for_teardown() {
    let target_drops = Rc::new(Cell::new(0));
    let app = pair_application_with_projection(
        support::ReadyBootstrap::new(0),
        Rc::new(Cell::new(0)),
        Rc::new(Cell::new(0)),
        Rc::new(Cell::new(0)),
        false,
        |_, publication| {
            assert!(matches!(
                publication.value,
                LifecycleInitialWindowStaticOpenOutcome::Committed { .. }
            ));
            panic!("panic after actual publication")
        },
    );
    let startup = app.startup_custody();
    let mut core = NativeEventLoopCore::new(app);
    for id in [101, 102] {
        let binding = core
            .begin_window_install(native(id as usize), application(id))
            .expect("member");
        let lease = opaque_target_lease(&core, binding).expect("lease");
        let outcome = core.application_mut().begin_opaque_window_install(
            binding,
            lease,
            support::DropProbe(Rc::clone(&target_drops)),
            SurfaceMetrics::initial(320, 200),
        );
        core.finish_window_install(binding, outcome);
    }
    core.poll_host_turn();
    let failed = core.poll_host_turn();
    assert!(
        failed
            .transitions()
            .iter()
            .all(|transition| !transition.releases_window())
    );
    drop(core);
    assert!(matches!(
        startup.take(),
        Some(NativeInitialWindowStartupOutcome::Panicked {
            cleanup: NativeInitialWindowCleanup::RetainedForRecovery,
        })
    ));
    assert_eq!(target_drops.get(), 0);
    let owner = startup
        .take_owner()
        .expect("same lifecycle, despite callback unwind");
    let lifecycle = owner
        .into_lifecycle()
        .unwrap_or_else(|_| panic!("known runtime-owned targets"));
    let mut exit = lifecycle.begin_final_exit();
    for _ in 0..8 {
        if !matches!(
            exit.poll(),
            fret_runtime::lifecycle::LifecycleFinalExitOutcome::Pending { .. }
        ) {
            break;
        }
    }
    assert_eq!(target_drops.get(), 2);
}

#[test]
fn consuming_drop_preserves_unpublished_registry_cleanup_after_callback_panic() {
    let target_drops = Rc::new(Cell::new(0));
    let lifecycle = ApplicationLifecycleBootstrap::new(NativeLifecyclePort::new())
        .attach_ui()
        .unwrap_or_else(|_| panic!("one prepared lifecycle"));
    let origin = lifecycle.origin();
    let (app, startup) = NativeLifecycleApplication::new(
        lifecycle,
        [601, 602]
            .map(|id| {
                NativeLifecycleInitialWindow::new(application(id), WindowAttributes::default())
            })
            .into(),
        support::ReadyBootstrap::new(2),
        |lifecycle, targets| -> NativeInitialWindowPublication<()> {
            for target in targets {
                lifecycle
                    .with_window_target_install(target.platform_window(), |port| {
                        assert_eq!(port.pending_target_count(), 2);
                    })
                    .expect("no runtime Window has been published");
            }
            panic!("callback panics before runtime publication")
        },
    )
    .unwrap_or_else(|_| panic!("prepared pair"));
    let mut core = NativeEventLoopCore::new(app);
    let mut bindings = Vec::new();
    for id in [601, 602] {
        let binding = core
            .begin_window_install(native(id as usize), application(id))
            .expect("original binding");
        let lease = opaque_target_lease(&core, binding).expect("original lease");
        let outcome = core.application_mut().begin_opaque_window_install(
            binding,
            lease,
            support::DropProbe(Rc::clone(&target_drops)),
            SurfaceMetrics::initial(320, 200),
        );
        core.finish_window_install(binding, outcome);
        bindings.push(binding);
    }
    core.poll_host_turn();
    assert!(core.application().recovery_requested());
    drop(core);
    assert!(matches!(
        startup.take(),
        Some(NativeInitialWindowStartupOutcome::Panicked {
            cleanup: NativeInitialWindowCleanup::RetainedForRecovery,
        })
    ));
    let owner = startup.take_owner().expect("same native cleanup owner");
    assert_eq!(owner.lifecycle().origin(), origin);
    let mut owner = owner
        .into_lifecycle()
        .err()
        .expect("unpublished registered targets must retain the cleanup owner");
    assert_eq!(target_drops.get(), 0);
    assert!(owner.lifecycle().recovery_requested());
    for (index, binding) in bindings.into_iter().enumerate() {
        assert!(owner.poll_unpublished_target_release(binding).is_pending());
        assert_eq!(target_drops.get(), index);
        let mut released = false;
        for _ in 0..8 {
            match owner.poll_unpublished_target_release(binding) {
                Poll::Pending => {}
                Poll::Ready(Ok(())) => {
                    released = true;
                    break;
                }
                Poll::Ready(Err(_)) => panic!("exact original renderer release must drain"),
            }
        }
        assert!(released);
        assert_eq!(target_drops.get(), index + 1);
        assert_eq!(
            owner.poll_unpublished_target_release(binding),
            Poll::Ready(Ok(()))
        );
    }
    let lifecycle = owner
        .into_lifecycle()
        .unwrap_or_else(|_| panic!("the original registry is empty after real release"));
    assert_eq!(lifecycle.origin(), origin);
    let mut exit = lifecycle.begin_final_exit();
    assert!(matches!(
        exit.poll(),
        fret_runtime::lifecycle::LifecycleFinalExitOutcome::Exited
            | fret_runtime::lifecycle::LifecycleFinalExitOutcome::ExitedWithFailure { .. }
    ));
}

#[test]
fn consuming_drop_at_the_initial_barrier_retains_registered_target_cleanup() {
    let calls = Rc::new(Cell::new(0));
    let target_drops = Rc::new(Cell::new(0));
    let app = pair_application(
        support::ReadyBootstrap::new(0),
        Rc::clone(&calls),
        Rc::new(Cell::new(0)),
        Rc::new(Cell::new(0)),
        false,
    );
    let origin = app.lifecycle().origin();
    let startup = app.startup_custody();
    let mut core = NativeEventLoopCore::new(app);
    let binding = core
        .begin_window_install(native(101), application(101))
        .expect("first member");
    let lease = opaque_target_lease(&core, binding).expect("first lease");
    let outcome = core.application_mut().begin_opaque_window_install(
        binding,
        lease,
        support::DropProbe(Rc::clone(&target_drops)),
        SurfaceMetrics::initial(320, 200),
    );
    core.finish_window_install(binding, outcome);
    assert_eq!(core.poll_host_turn().pending_installs(), 1);
    assert_eq!(calls.get(), 0);
    assert!(startup.take().is_none());
    drop(core);
    assert!(matches!(
        startup.take(),
        Some(NativeInitialWindowStartupOutcome::Uncalled {
            cleanup: NativeInitialWindowCleanup::RetainedForRecovery,
            ..
        })
    ));
    let owner = startup.take_owner().expect("original barrier owner");
    let mut owner = owner
        .into_lifecycle()
        .err()
        .expect("an installed first member still owns native cleanup");
    assert_eq!(owner.lifecycle().origin(), origin);
    assert_eq!(target_drops.get(), 0);
    assert_eq!(
        owner.poll_unpublished_target_release(binding),
        Poll::Ready(Ok(()))
    );
    assert_eq!(target_drops.get(), 1);
    let lifecycle = owner
        .into_lifecycle()
        .unwrap_or_else(|_| panic!("the original registered target is terminally released"));
    assert_eq!(lifecycle.origin(), origin);
    let mut exit = lifecycle.begin_final_exit();
    assert!(matches!(
        exit.poll(),
        fret_runtime::lifecycle::LifecycleFinalExitOutcome::Exited
    ));
}

#[test]
fn consuming_drop_hands_back_uncalled_input_and_same_clean_rejection_lifecycle() {
    let root_drops = Rc::new(Cell::new(0));
    let app = single_application(
        LifecycleWindowRequest::new(
            application(501),
            ScopeKey::from_u128(0x15_c1),
            "clean rejection",
            None,
        ),
        CountedRootView {
            drops: Rc::clone(&root_drops),
        },
        StartRejectingBootstrap,
    );
    let origin = app.lifecycle().origin();
    let startup = app.startup_custody();
    let mut core = NativeEventLoopCore::new(app);
    let binding = core
        .begin_window_install(native(501), application(501))
        .expect("binding");
    let lease = opaque_target_lease(&core, binding).expect("lease");
    let outcome = core.application_mut().begin_opaque_window_install(
        binding,
        lease,
        (),
        SurfaceMetrics::initial(320, 200),
    );
    assert!(
        core.finish_window_install(binding, outcome)
            .releases_window()
    );
    assert!(startup.take().is_none());
    assert!(startup.take_owner().is_none());
    drop(core);
    assert_eq!(root_drops.get(), 0);
    let owner = startup
        .take_owner()
        .expect("handler transferred the sole lifecycle");
    assert_eq!(owner.lifecycle().origin(), origin);
    assert!(
        !owner.lifecycle().recovery_requested(),
        "handler Drop must not drop the lifecycle"
    );
    match startup.take().expect("exact uncalled input") {
        NativeInitialWindowStartupOutcome::Uncalled {
            continuation,
            cleanup,
            ..
        } => {
            assert_eq!(cleanup, NativeInitialWindowCleanup::Released);
            drop(continuation);
        }
        _ => panic!("bootstrap never invoked publication"),
    }
    assert_eq!(root_drops.get(), 1);
    let lifecycle = owner
        .into_lifecycle()
        .unwrap_or_else(|_| panic!("clean native release"));
    let mut exit = lifecycle.begin_final_exit();
    assert!(matches!(
        exit.poll(),
        fret_runtime::lifecycle::LifecycleFinalExitOutcome::Exited
    ));
}

#[test]
fn consuming_drop_hands_back_completed_value_and_same_normally_released_lifecycle() {
    let app = pair_application(
        support::ReadyBootstrap::new(0),
        Rc::new(Cell::new(0)),
        Rc::new(Cell::new(0)),
        Rc::new(Cell::new(0)),
        false,
    );
    let origin = app.lifecycle().origin();
    let startup = app.startup_custody();
    let mut core = NativeEventLoopCore::new(app);
    let mut bindings = Vec::new();
    for id in [101, 102] {
        let binding = core
            .begin_window_install(native(id as usize), application(id))
            .expect("binding");
        let lease = opaque_target_lease(&core, binding).expect("lease");
        let outcome = core.application_mut().begin_opaque_window_install(
            binding,
            lease,
            (),
            SurfaceMetrics::initial(320, 200),
        );
        core.finish_window_install(binding, outcome);
        bindings.push(binding);
    }
    core.poll_host_turn();
    core.poll_host_turn();
    for binding in bindings {
        core.handle_captured_window_event(binding, &WindowEvent::CloseRequested);
    }
    for _ in 0..8 {
        if core.poll_host_turn().pending_closes() == 0 {
            break;
        }
    }
    assert_eq!(startup.cleanup(), NativeInitialWindowCleanup::Released);
    drop(core);
    assert!(matches!(
        startup.take(),
        Some(NativeInitialWindowStartupOutcome::Completed {
            value: LifecycleInitialWindowStaticOpenOutcome::Committed { .. },
            cleanup: NativeInitialWindowCleanup::Released,
        })
    ));
    let owner = startup
        .take_owner()
        .expect("same lifecycle after normal close");
    assert_eq!(owner.lifecycle().origin(), origin);
    assert!(!owner.lifecycle().recovery_requested());
    let lifecycle = owner
        .into_lifecycle()
        .unwrap_or_else(|_| panic!("normal release"));
    let mut exit = lifecycle.begin_final_exit();
    assert!(matches!(
        exit.poll(),
        fret_runtime::lifecycle::LifecycleFinalExitOutcome::Exited
    ));
}

#[test]
fn consuming_drop_keeps_pending_bootstrap_with_the_same_owner() {
    let ready = Rc::new(Cell::new(false));
    let target_drops = Rc::new(Cell::new(0));
    let app = pair_application(
        FamilyBootstrap {
            members: [
                (MockBackend::new(0), Rc::clone(&ready), false),
                (MockBackend::new(0), Rc::new(Cell::new(true)), true),
            ]
            .into(),
        },
        Rc::new(Cell::new(0)),
        Rc::new(Cell::new(0)),
        Rc::new(Cell::new(0)),
        false,
    );
    let origin = app.lifecycle().origin();
    let startup = app.startup_custody();
    let mut core = NativeEventLoopCore::new(app);
    let first = core
        .begin_window_install(native(101), application(101))
        .expect("first");
    let second = core
        .begin_window_install(native(102), application(102))
        .expect("second");
    for binding in [first, second] {
        let lease = opaque_target_lease(&core, binding).expect("lease");
        let outcome = core.application_mut().begin_opaque_window_install(
            binding,
            lease,
            support::DropProbe(Rc::clone(&target_drops)),
            SurfaceMetrics::initial(320, 200),
        );
        core.finish_window_install(binding, outcome);
    }
    core.poll_host_turn();
    assert_eq!(target_drops.get(), 1);
    drop(core);
    assert_eq!(target_drops.get(), 1);
    assert!(matches!(
        startup.take(),
        Some(NativeInitialWindowStartupOutcome::Uncalled {
            cleanup: NativeInitialWindowCleanup::RetainedForRecovery,
            ..
        })
    ));
    let owner = startup
        .take_owner()
        .expect("pending bootstrap stays accessible");
    assert_eq!(owner.lifecycle().origin(), origin);
    let mut owner = owner
        .into_lifecycle()
        .err()
        .expect("pending bootstrap prevents custody loss");
    let mut pending = owner
        .take_pending_bootstrap(first)
        .expect("the exact first pending operation");
    assert!(owner.take_pending_bootstrap(first).is_none());
    ready.set(true);
    let Poll::Ready(Ok(prepared)) = pending
        .as_mut()
        .poll(&mut Context::from_waker(std::task::Waker::noop()))
    else {
        panic!("composition can resume the same recovered bootstrap")
    };
    let mut lifecycle = owner
        .into_lifecycle()
        .unwrap_or_else(|_| panic!("pending custody explicitly taken"));
    lifecycle
        .with_window_target_install(first.application(), |port| {
            let _installed = prepared
                .install(port)
                .unwrap_or_else(|_| panic!("original exact target"));
            let mut target = port
                .prepare_window_target(first.application())
                .expect("same registered target");
            assert!(port.release_window_target(&mut target).is_ok());
            drop(target);
        })
        .expect("same healthy lifecycle accepts target cleanup");
    assert_eq!(
        target_drops.get(),
        2,
        "the recovered target crossed real renderer release"
    );
    let mut exit = lifecycle.begin_final_exit();
    assert!(matches!(
        exit.poll(),
        fret_runtime::lifecycle::LifecycleFinalExitOutcome::Exited
    ));
}

#[test]
fn consuming_drop_keeps_typed_bootstrap_failure_accessible_with_the_same_lifecycle() {
    let app = single_application(
        LifecycleWindowRequest::new(
            application(502),
            ScopeKey::from_u128(0x15_c2),
            "uncertain start",
            None,
        ),
        RootView,
        PanickingBootstrap,
    );
    let origin = app.lifecycle().origin();
    let startup = app.startup_custody();
    let mut core = NativeEventLoopCore::new(app);
    let binding = core
        .begin_window_install(native(502), application(502))
        .expect("binding");
    let lease = opaque_target_lease(&core, binding).expect("lease");
    let outcome = core.application_mut().begin_opaque_window_install(
        binding,
        lease,
        (),
        SurfaceMetrics::initial(320, 200),
    );
    core.finish_window_install(binding, outcome);
    drop(core);
    assert!(matches!(
        startup.take(),
        Some(NativeInitialWindowStartupOutcome::Uncalled {
            cleanup: NativeInitialWindowCleanup::RetainedForRecovery,
            ..
        })
    ));
    let mut owner = startup.take_owner().expect("typed failure owner");
    assert_eq!(owner.lifecycle().origin(), origin);
    assert!(owner.target_failure(binding).is_some());
    let failure = owner
        .take_target_failure(binding)
        .expect("original concrete failure");
    match failure {
        fret_host_winit::NativeLifecycleTargetFailure::Start(failure) => {
            assert!(matches!(
                failure.error(),
                fret_render::RenderBootstrapStartError::Panicked { .. }
            ));
            // The existing target/lease contract retains unknown backend custody on explicit
            // composition disposal. The owner handback itself ran no destructor or new recovery.
            drop(failure);
        }
        _ => panic!("the exact typed start failure survives handler Drop"),
    }
    let lifecycle = owner
        .into_lifecycle()
        .unwrap_or_else(|_| panic!("failure custody explicitly taken"));
    let mut exit = lifecycle.begin_final_exit();
    match exit.poll() {
        fret_runtime::lifecycle::LifecycleFinalExitOutcome::ExitedWithFailure {
            first_failure,
            leaked_unknown_targets,
        } => {
            assert!(matches!(
                *first_failure,
                fret_runtime::lifecycle::LifecycleFinalExitError::RuntimeRecovery(
                    fret_runtime::RuntimeRestartReason::UiPlacementWorkFailed
                )
            ));
            assert_eq!(leaked_unknown_targets, 0);
        }
        fret_runtime::lifecycle::LifecycleFinalExitOutcome::RetainedAtProcessBoundary {
            first_failure,
            runtime_blocker,
            ..
        } => panic!("unexpected runtime retention: {first_failure:?}, {runtime_blocker:?}"),
        _ => panic!("the existing operational failure must survive final exit"),
    }
}

struct QueuedTailBootstrap {
    ready: Rc<Cell<bool>>,
    starts: Rc<Cell<usize>>,
}

impl RenderBackendBootstrap for QueuedTailBootstrap {
    type Backend = MockBackend;
    type Error = &'static str;
    type Future = FamilyFuture;

    fn begin(
        &mut self,
        _target: &BorrowedSurfaceTarget<'_>,
        _metrics: SurfaceMetrics,
    ) -> Result<Self::Future, Self::Error> {
        let started = self.starts.get();
        self.starts.set(started + 1);
        match started {
            0 => Ok(FamilyFuture {
                backend: Some(MockBackend::new(2)),
                ready: Rc::clone(&self.ready),
                reject: false,
            }),
            1 => Err("second member synchronously rejects before issuing a future"),
            _ => panic!("a queued cancelled target must never start bootstrap"),
        }
    }
}

#[test]
fn queued_tail_after_synchronous_start_rejection_cancels_without_interrupting_pending_sibling() {
    let ready = Rc::new(Cell::new(false));
    let starts = Rc::new(Cell::new(0));
    let calls = Rc::new(Cell::new(0));
    let observed_calls = Rc::clone(&calls);
    let lifecycle = ApplicationLifecycleBootstrap::new(NativeLifecyclePort::new())
        .attach_ui()
        .unwrap_or_else(|_| panic!("prepared lifecycle"));
    let (app, startup) = NativeLifecycleApplication::new(
        lifecycle,
        (601..=603)
            .map(|id| {
                NativeLifecycleInitialWindow::new(application(id), WindowAttributes::default())
            })
            .collect(),
        QueuedTailBootstrap {
            ready: Rc::clone(&ready),
            starts: Rc::clone(&starts),
        },
        move |_, _| {
            observed_calls.set(observed_calls.get() + 1);
            NativeInitialWindowPublication {
                disposition: NativeInitialWindowPublicationDisposition::Rejected,
                value: (),
            }
        },
    )
    .unwrap_or_else(|_| panic!("three-member owner"));
    let target_drops: Vec<_> = (0..3).map(|_| Rc::new(Cell::new(0))).collect();
    let mut core = NativeEventLoopCore::new(app);
    assert_eq!(core.application_mut().take_window_open_requests().len(), 3);
    let mut bindings = Vec::new();
    for (index, id) in (601..=603).enumerate() {
        let binding = core
            .begin_window_install(native(id as usize), application(id))
            .expect("queued binding");
        let lease = opaque_target_lease(&core, binding).expect("queued lease");
        let outcome = core.application_mut().begin_opaque_window_install(
            binding,
            lease,
            support::DropProbe(Rc::clone(&target_drops[index])),
            SurfaceMetrics::initial(320, 200),
        );
        let transition = core.finish_window_install(binding, outcome);
        assert!(
            !transition.directive().exits(),
            "A still needs its pending cleanup turns"
        );
        if index != 0 {
            assert_eq!(
                transition.disposition(),
                NativeEventLoopDisposition::InstallRejected
            );
            assert!(transition.releases_window());
        }
        bindings.push(binding);
    }
    assert_eq!(starts.get(), 2);
    assert_eq!(target_drops[0].get(), 0);
    assert_eq!(target_drops[1].get(), 1);
    assert_eq!(target_drops[2].get(), 1);
    assert!(!core.application().recovery_requested());
    assert!(
        !core
            .handle_captured_window_event(bindings[2], &WindowEvent::Destroyed)
            .directive()
            .exits()
    );
    assert!(!core.poll_host_turn().directive().exits());
    ready.set(true);
    for _ in 0..8 {
        if core.poll_host_turn().directive().exits() {
            break;
        }
    }
    assert_eq!(calls.get(), 0);
    assert_eq!(target_drops[0].get(), 1);
    assert_eq!(
        core.state(bindings[0]),
        Some(NativeWindowEventState::ReleasedAwaitingDestroyed)
    );
    assert!(!core.application().recovery_requested());
    drop(core);
    assert!(matches!(
        startup.take(),
        Some(NativeInitialWindowStartupOutcome::Uncalled {
            cleanup: NativeInitialWindowCleanup::Released,
            ..
        })
    ));
    let owner = startup.take_owner().expect("same clean lifecycle");
    let lifecycle = owner
        .into_lifecycle()
        .unwrap_or_else(|_| panic!("exact targets released"));
    let mut exit = lifecycle.begin_final_exit();
    assert!(matches!(
        exit.poll(),
        fret_runtime::lifecycle::LifecycleFinalExitOutcome::Exited
    ));
}

#[test]
fn queued_tail_after_os_creation_failure_is_cleanly_cancelled_without_bootstrap() {
    let calls = Rc::new(Cell::new(0));
    let app = pair_application(
        StartRejectingBootstrap,
        Rc::clone(&calls),
        Rc::new(Cell::new(0)),
        Rc::new(Cell::new(0)),
        false,
    );
    let startup = app.startup_custody();
    let mut core = NativeEventLoopCore::new(app);
    assert_eq!(core.application_mut().take_window_open_requests().len(), 2);
    let error = winit::error::RequestError::NotSupported(winit::error::NotSupportedError::new(
        "OS creation failed",
    ));
    assert!(
        !core
            .application_mut()
            .window_creation_failed(application(101), &error)
            .exits()
    );
    let binding = core
        .begin_window_install(native(102), application(102))
        .expect("original queued tail");
    let lease = opaque_target_lease(&core, binding).expect("tail lease");
    let drops = Rc::new(Cell::new(0));
    let outcome = core.application_mut().begin_opaque_window_install(
        binding,
        lease,
        support::DropProbe(Rc::clone(&drops)),
        SurfaceMetrics::initial(320, 200),
    );
    let transition = core.finish_window_install(binding, outcome);
    assert_eq!(
        transition.disposition(),
        NativeEventLoopDisposition::InstallRejected
    );
    assert!(transition.releases_window());
    assert!(!core.application().recovery_requested());
    assert_eq!(drops.get(), 1);
    assert_eq!(calls.get(), 0);
    assert_eq!(
        core.handle_captured_window_event(binding, &WindowEvent::Destroyed)
            .disposition(),
        NativeEventLoopDisposition::DestroyedAfterRelease
    );
    drop(core);
    assert!(matches!(
        startup.take(),
        Some(NativeInitialWindowStartupOutcome::Uncalled {
            cleanup: NativeInitialWindowCleanup::Released,
            ..
        })
    ));
    let owner = startup
        .take_owner()
        .expect("same lifecycle after OS failure");
    let lifecycle = owner
        .into_lifecycle()
        .unwrap_or_else(|_| panic!("no bootstrap entered"));
    let mut exit = lifecycle.begin_final_exit();
    assert!(matches!(
        exit.poll(),
        fret_runtime::lifecycle::LifecycleFinalExitOutcome::Exited
    ));
}

#[test]
fn close_during_actual_pending_rebind_keeps_sibling_admitted_and_preserves_real_failure() {
    for reject_rebind in [false, true] {
        let first_backend = MockBackend::new(4)
            .with_render_mode(FrameMode::RebindOnce)
            .with_rebind_mode(if reject_rebind {
                support::BindMode::Reject
            } else {
                support::BindMode::Accept
            });
        let release_polls = Rc::clone(&first_backend.release_polls);
        let create_calls = Rc::clone(&first_backend.create_surface_calls);
        let first_metrics = Rc::clone(&first_backend.last_metrics);
        let second_backend = MockBackend::new(0);
        let second_renders = Rc::clone(&second_backend.render_calls);
        let second_metrics = Rc::clone(&second_backend.last_metrics);
        let first_target_drops = Rc::new(Cell::new(0));
        let app = pair_application(
            FamilyBootstrap {
                members: [
                    (first_backend, Rc::new(Cell::new(true)), false),
                    (second_backend, Rc::new(Cell::new(true)), false),
                ]
                .into(),
            },
            Rc::new(Cell::new(0)),
            Rc::new(Cell::new(0)),
            Rc::new(Cell::new(0)),
            false,
        );
        let startup = app.startup_custody();
        let mut core = NativeEventLoopCore::new(app);
        let first = core
            .begin_window_install(native(101), application(101))
            .expect("A");
        let second = core
            .begin_window_install(native(102), application(102))
            .expect("B");
        for binding in [first, second] {
            let lease = opaque_target_lease(&core, binding).expect("exact lease");
            let drops = if binding == first {
                Rc::clone(&first_target_drops)
            } else {
                Rc::new(Cell::new(0))
            };
            let outcome = core.application_mut().begin_opaque_window_install(
                binding,
                lease,
                support::DropProbe(drops),
                SurfaceMetrics::initial(320, 200),
            );
            core.finish_window_install(binding, outcome);
        }
        core.poll_host_turn();
        core.poll_host_turn();
        assert!(
            !core
                .handle_captured_window_event(first, &WindowEvent::RedrawRequested)
                .directive()
                .exits()
        );
        assert_eq!(create_calls.get(), 1);
        assert!(
            release_polls.get() > 0,
            "A has a real unresolved renderer release"
        );
        core.handle_captured_window_event(
            first,
            &WindowEvent::SurfaceResized(PhysicalSize::new(800, 600)),
        );
        let close = core.handle_captured_window_event(first, &WindowEvent::CloseRequested);
        assert_eq!(
            close.disposition(),
            NativeEventLoopDisposition::ClosePending
        );
        assert!(!close.directive().exits());
        assert!(!core.application().recovery_requested());
        assert_eq!(first_target_drops.get(), 0);
        assert!(
            core.application_mut()
                .enqueue_window_event(second, fret_core::Event::WindowFocusChanged(true))
        );
        assert!(
            !core
                .handle_captured_window_event(
                    second,
                    &WindowEvent::SurfaceResized(PhysicalSize::new(900, 700))
                )
                .directive()
                .exits()
        );
        assert!(
            !core
                .handle_captured_window_event(second, &WindowEvent::RedrawRequested)
                .directive()
                .exits()
        );
        assert_eq!(second_renders.get(), 1);
        assert_eq!(
            second_metrics
                .get()
                .expect("B metrics while A closes")
                .physical_size(),
            (900, 700)
        );
        for _ in 0..12 {
            let report = core.poll_host_turn();
            if reject_rebind && report.directive().exits() {
                break;
            }
            assert!(!report.directive().exits());
            if core.state(first) == Some(NativeWindowEventState::ReleasedAwaitingDestroyed) {
                break;
            }
        }
        assert_eq!(
            create_calls.get(),
            2,
            "resume the exact rebind before lifecycle close"
        );
        if reject_rebind {
            assert!(
                core.application().recovery_requested(),
                "actual rebind failure remains a global fault"
            );
            assert!(
                !core
                    .application_mut()
                    .enqueue_window_event(second, fret_core::Event::WindowFocusChanged(true))
            );
            assert_eq!(first_target_drops.get(), 0);
        } else {
            assert_eq!(
                first_metrics
                    .get()
                    .expect("A's deferred metrics")
                    .physical_size(),
                (800, 600)
            );
            assert_eq!(
                core.state(first),
                Some(NativeWindowEventState::ReleasedAwaitingDestroyed)
            );
            assert_eq!(first_target_drops.get(), 1);
            assert!(!core.application().recovery_requested());
            assert!(
                core.application_mut()
                    .enqueue_window_event(second, fret_core::Event::WindowFocusChanged(false))
            );
            assert!(
                !core
                    .handle_captured_window_event(second, &WindowEvent::RedrawRequested)
                    .directive()
                    .exits()
            );
            assert_eq!(second_renders.get(), 2);
        }
        drop(core);
        assert!(startup.take().is_some());
        let owner = startup.take_owner().expect("native terminal owner");
        let lifecycle = owner
            .into_lifecycle()
            .unwrap_or_else(|_| panic!("runtime retains all remaining targets"));
        let mut exit = lifecycle.begin_final_exit();
        for _ in 0..12 {
            if !matches!(
                exit.poll(),
                fret_runtime::lifecycle::LifecycleFinalExitOutcome::Pending { .. }
            ) {
                break;
            }
        }
    }
}
