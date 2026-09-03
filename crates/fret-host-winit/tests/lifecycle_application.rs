mod support;

use std::cell::Cell;
use std::future::{Future, Ready, ready};
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll};

use fret_core::AppWindowId;
use fret_host_winit::{
    NativeEventLoopApplication, NativeEventLoopCore, NativeEventLoopDisposition,
    NativeEventLoopOwner, NativeLifecycleApplication, NativeLifecycleInitialWindow,
    NativeOpaqueWindowTargetLease, NativeWindowBinding, NativeWindowEventState,
    NativeWindowRegistrationError,
};
use fret_render::{
    BorrowedSurfaceTarget, RenderBackendBootstrap, RenderTargetColorSpace, SurfaceMetrics,
    SurfaceMetricsRevision,
};
use fret_runtime::lifecycle::LifecycleWindowRequest;
use fret_runtime::resource::ScopeKey;
use fret_ui::element::TextProps;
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
        let render_calls = Rc::clone(&backend.render_calls);
        let present_calls = Rc::clone(&backend.present_calls);
        let metrics_calls = Rc::clone(&backend.metrics_calls);
        let last_metrics = Rc::clone(&backend.last_metrics);
        (
            Self {
                backend: Some(backend),
            },
            ObservedSignals {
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

#[test]
fn composition_is_the_application_owned_by_the_real_winit_handler() {
    fn assert_handler<T: winit::application::ApplicationHandler>() {}

    assert_handler::<NativeEventLoopOwner<NativeLifecycleApplication<RootView, ObservedBootstrap>>>(
    );
}

#[test]
fn initial_window_transfers_configured_native_attributes_once() {
    let platform_window = application(31);
    let request = LifecycleWindowRequest::new(
        platform_window,
        ScopeKey::from_u128(0x1315),
        "configured native lifecycle window",
        None,
    );
    let initial = NativeLifecycleInitialWindow::new(request, RootView).with_window_attributes(
        WindowAttributes::default()
            .with_title("hidden lifecycle smoke")
            .with_visible(false)
            .with_surface_size(PhysicalSize::new(360, 240)),
    );
    let mut application = NativeLifecycleApplication::new(
        initial,
        ObservedBootstrap {
            backend: Some(MockBackend::new(0)),
        },
    )
    .expect("the lifecycle composition must acquire one UI authority");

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
    let application = NativeLifecycleApplication::new(
        NativeLifecycleInitialWindow::new(request, RootView),
        bootstrap,
    )
    .expect("the lifecycle composition must acquire one UI authority");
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

    let installed = core.poll_host_turn();
    assert_eq!(installed.pending_installs(), 0);
    assert_eq!(installed.transitions().len(), 1);
    assert_eq!(
        installed.transitions()[0].disposition(),
        NativeEventLoopDisposition::InstallAccepted
    );
    assert!(core.application().lifecycle_window().is_some());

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
    assert!(core.application().lifecycle_window().is_none());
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
    let application = NativeLifecycleApplication::new(
        NativeLifecycleInitialWindow::new(request, RootView),
        bootstrap,
    )
    .expect("the lifecycle composition must acquire one UI authority");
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
    let application = NativeLifecycleApplication::new(
        NativeLifecycleInitialWindow::new(request, RootView),
        bootstrap,
    )
    .expect("the lifecycle composition must acquire one UI authority");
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
    assert!(core.application().lifecycle_window().is_none());

    let second_poll = core.poll_host_turn();
    assert_eq!(polls.get(), 2);
    assert_eq!(second_poll.pending_installs(), 0);
    assert_eq!(second_poll.transitions().len(), 1);
    assert_eq!(
        second_poll.transitions()[0].disposition(),
        NativeEventLoopDisposition::InstallAccepted
    );
    assert_eq!(core.state(binding), Some(NativeWindowEventState::Open));
    assert!(core.application().lifecycle_window().is_some());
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
    let application = NativeLifecycleApplication::new(
        NativeLifecycleInitialWindow::new(
            request,
            CountedRootView {
                drops: Rc::clone(&root_drops),
            },
        ),
        bootstrap,
    )
    .expect("the lifecycle composition must acquire one UI authority");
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

    let recovery = core.poll_host_turn();
    assert_eq!(recovery.transitions().len(), 1);
    assert_eq!(
        recovery.transitions()[0].disposition(),
        NativeEventLoopDisposition::InstallRecoveryRequired
    );
    assert!(!recovery.transitions()[0].releases_window());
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
    let application = NativeLifecycleApplication::new(
        NativeLifecycleInitialWindow::new(request, RootView),
        bootstrap,
    )
    .expect("the lifecycle composition must acquire one UI authority");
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
    let application = NativeLifecycleApplication::new(
        NativeLifecycleInitialWindow::new(request, RootView),
        bootstrap,
    )
    .expect("the lifecycle composition must acquire one UI authority");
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
    let application = NativeLifecycleApplication::new(
        NativeLifecycleInitialWindow::new(
            request,
            CountedRootView {
                drops: Rc::clone(&root_drops),
            },
        ),
        RejectingBootstrap,
    )
    .expect("the lifecycle composition must acquire one UI authority");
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
    assert!(core.application().lifecycle_window().is_none());
    assert!(!core.application().recovery_requested());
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
    let application = NativeLifecycleApplication::new(
        NativeLifecycleInitialWindow::new(
            request,
            CountedRootView {
                drops: Rc::clone(&root_drops),
            },
        ),
        StartRejectingBootstrap,
    )
    .expect("the lifecycle composition must acquire one UI authority");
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
    let application = NativeLifecycleApplication::new(
        NativeLifecycleInitialWindow::new(
            request,
            CountedRootView {
                drops: Rc::clone(&root_drops),
            },
        ),
        PanickingBootstrap,
    )
    .expect("the lifecycle composition must acquire one UI authority");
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
fn composition_contains_initial_root_drop_panic_during_clean_rejection() {
    let platform_window = application(37);
    let request = LifecycleWindowRequest::new(
        platform_window,
        ScopeKey::from_u128(0x1321),
        "drop-panicking lifecycle window",
        None,
    );
    let root_drops = Rc::new(Cell::new(0));
    let application = NativeLifecycleApplication::new(
        NativeLifecycleInitialWindow::new(
            request,
            PanickingDropRootView {
                drops: Rc::clone(&root_drops),
            },
        ),
        RejectingBootstrap,
    )
    .expect("the lifecycle composition must acquire one UI authority");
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
        NativeEventLoopDisposition::InstallRecoveryRequired
    );
    assert!(!recovery.transitions()[0].releases_window());
    assert!(recovery.transitions()[0].directive().exits());
    assert!(core.application().recovery_requested());
    assert_eq!(root_drops.get(), 1);
}
