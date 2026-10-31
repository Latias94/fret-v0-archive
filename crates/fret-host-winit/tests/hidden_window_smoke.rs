#[path = "hidden_window_smoke/backend.rs"]
mod backend;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::thread;
use std::time::{Duration, Instant};

use fret_core::AppWindowId;
use fret_host_winit::{
    NativeEventLoopOwner, NativeInitialWindowPublication,
    NativeInitialWindowPublicationDisposition, NativeInitialWindowTarget,
    NativeLifecycleApplication, NativeLifecycleInitialWindow, NativeLifecyclePort,
    NativeWindowBinding, NativeWindowEventState, NativeWindowSurfaceSizeRequestError,
    NativeWindowSurfaceSizeRequestOutcome,
};
use fret_runtime::lifecycle::{
    ApplicationLifecycle, ApplicationLifecycleBootstrap, LifecycleInitialWindowRequest,
    LifecycleInitialWindowStaticBatchOpenOutcome, LifecycleInitialWindowStaticOpenOutcome,
    LifecyclePortError, LifecycleWindowRequest,
};
use fret_runtime::resource::ScopeKey;
use fret_ui::element::TextProps;
use fret_ui::publication::InitialWindowUiBatchMember;
use fret_ui::{IntoElement, View, ViewCx};
use slotmap::KeyData;
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::{DeviceEvent, DeviceId, StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{WindowAttributes, WindowId};

use backend::{BackendSignals, SmokeBackend, SmokeBootstrap};

const RUN_ENV: &str = "FRET_RUN_DISPLAY_SMOKE";
const SMOKE_TIMEOUT: Duration = Duration::from_secs(15);
const INITIAL_SIZE: PhysicalSize<u32> = PhysicalSize::new(320, 240);
const REQUESTED_SIZE: PhysicalSize<u32> = PhysicalSize::new(480, 320);

struct RootView;

impl View for RootView {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        TextProps::new("display-backed hidden-window smoke")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ResizeDelivery {
    EventLoopCallback,
    AppliedImmediately,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SmokeKind {
    SuccessfulClose,
    ReleaseTimeout,
    DeviceLoss,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SmokePhase {
    AwaitFirstPresent,
    AwaitResize { metrics_before: usize },
    AwaitResizedPresent { presents_before: usize },
    AwaitDestroyed,
    AwaitTimeoutRecovery,
    AwaitDeviceLossRecovery,
    AwaitReboundPresent { presents_before: usize },
    Complete,
}

#[derive(Debug, Default)]
struct SmokeResult {
    completed: Cell<bool>,
    failure: RefCell<Option<String>>,
    resize_delivery: Cell<Option<ResizeDelivery>>,
    retained_while_release_pending: Cell<bool>,
    release_ack_before_window_drop: Cell<bool>,
    timeout_recovery_observed: Cell<bool>,
    device_loss_recovery_observed: Cell<bool>,
    device_loss_rebind_observed: Cell<bool>,
}

type PreparedLifecycle = ApplicationLifecycle<NativeLifecyclePort<SmokeBackend>>;
type SmokeStartup = LifecycleInitialWindowStaticBatchOpenOutcome<
    LifecycleInitialWindowRequest<RootView>,
    LifecyclePortError,
>;

struct HiddenWindowSmoke<F>
where
    F: FnOnce(
        &mut PreparedLifecycle,
        &[NativeInitialWindowTarget],
    ) -> NativeInitialWindowPublication<SmokeStartup>,
{
    owner: NativeEventLoopOwner<NativeLifecycleApplication<SmokeBootstrap, F, SmokeStartup>>,
    application: AppWindowId,
    signals: Rc<BackendSignals>,
    result: Rc<SmokeResult>,
    kind: SmokeKind,
    phase: SmokePhase,
    deadline: Instant,
    binding: Option<NativeWindowBinding>,
}

impl<F> HiddenWindowSmoke<F>
where
    F: FnOnce(
        &mut PreparedLifecycle,
        &[NativeInitialWindowTarget],
    ) -> NativeInitialWindowPublication<SmokeStartup>,
{
    fn fail(&self, event_loop: &dyn ActiveEventLoop, message: impl Into<String>) {
        let mut failure = self.result.failure.borrow_mut();
        if failure.is_none() {
            *failure = Some(message.into());
        }
        event_loop.exit();
    }

    fn check_timeout(&self, event_loop: &dyn ActiveEventLoop) -> bool {
        if self.phase != SmokePhase::Complete && Instant::now() >= self.deadline {
            self.fail(
                event_loop,
                format!("hidden-window smoke timed out in phase {:?}", self.phase),
            );
            true
        } else {
            false
        }
    }

    fn arm_deadline(&self, event_loop: &dyn ActiveEventLoop) {
        if event_loop.exiting() {
            return;
        }
        let control_flow = match event_loop.control_flow() {
            ControlFlow::Poll => ControlFlow::Poll,
            ControlFlow::Wait => ControlFlow::WaitUntil(self.deadline),
            ControlFlow::WaitUntil(existing) => ControlFlow::WaitUntil(existing.min(self.deadline)),
        };
        event_loop.set_control_flow(control_flow);
    }

    fn observe_release_custody(&self, event_loop: &dyn ActiveEventLoop) {
        if self.phase != SmokePhase::AwaitDestroyed {
            return;
        }
        let polls = self.signals.poll_release_calls.get();
        let windows = self.owner.window_count();
        if polls < 2 && windows == 0 {
            self.fail(
                event_loop,
                "native Window dropped before renderer release acknowledgement",
            );
        } else if polls == 1 && windows == 1 {
            self.result.retained_while_release_pending.set(true);
        } else if polls >= 2 && windows == 0 {
            self.result.release_ack_before_window_drop.set(true);
        }
    }

    fn observe_timeout_recovery(&mut self, event_loop: &dyn ActiveEventLoop) {
        if self.kind != SmokeKind::ReleaseTimeout
            || self.phase != SmokePhase::AwaitTimeoutRecovery
            || !self.owner.application().recovery_requested()
        {
            return;
        }
        if self.owner.window_count() != 1 {
            self.fail(
                event_loop,
                "release timeout dropped the native Window before recovery handoff",
            );
            return;
        }
        if self
            .owner
            .binding_for_application(self.application)
            .is_none()
        {
            self.fail(
                event_loop,
                "release timeout removed the native binding before recovery handoff",
            );
            return;
        }
        if self
            .owner
            .application()
            .lifecycle_window(self.application)
            .is_none()
        {
            self.fail(
                event_loop,
                "release timeout cleared the lifecycle Window despite closed=false",
            );
            return;
        }
        if self.signals.begin_release_calls.get() != 1 || self.signals.poll_release_calls.get() == 0
        {
            self.fail(
                event_loop,
                format!(
                    "release timeout did not observe one started release and one pending poll: begin={}, poll={}",
                    self.signals.begin_release_calls.get(),
                    self.signals.poll_release_calls.get()
                ),
            );
            return;
        }
        self.result.timeout_recovery_observed.set(true);
        self.result.completed.set(true);
        self.phase = SmokePhase::Complete;
        event_loop.exit();
    }

    fn observe_device_loss_recovery(&mut self, event_loop: &dyn ActiveEventLoop) {
        if self.kind != SmokeKind::DeviceLoss
            || self.phase != SmokePhase::AwaitDeviceLossRecovery
            || !self.owner.application().recovery_requested()
        {
            return;
        }
        if self.owner.window_count() != 1
            || self
                .owner
                .binding_for_application(self.application)
                .is_none()
            || self
                .owner
                .application()
                .lifecycle_window(self.application)
                .is_none()
        {
            self.fail(
                event_loop,
                "device-loss recovery released Window custody before rebind/restart disposition",
            );
            return;
        }
        if self.signals.render_calls.get() != 2
            || self.signals.present_calls.get() != 1
            || self.signals.begin_release_calls.get() != 0
            || self.signals.poll_release_calls.get() != 0
        {
            self.fail(
                event_loop,
                format!(
                    "device-loss recovery crossed the wrong renderer boundary: render={}, present={}, begin_release={}, poll_release={}",
                    self.signals.render_calls.get(),
                    self.signals.present_calls.get(),
                    self.signals.begin_release_calls.get(),
                    self.signals.poll_release_calls.get()
                ),
            );
            return;
        }
        self.result.device_loss_recovery_observed.set(true);
        self.result.completed.set(true);
        self.phase = SmokePhase::Complete;
        event_loop.exit();
    }

    fn observe_device_loss_rebind(&mut self, event_loop: &dyn ActiveEventLoop) {
        if self.kind != SmokeKind::DeviceLoss
            || self.phase != SmokePhase::AwaitDeviceLossRecovery
            || self.owner.application().recovery_requested()
            || self.signals.create_surface_calls.get() != 2
            || self.signals.begin_release_calls.get() != 1
            || self.signals.poll_release_calls.get() == 0
            || self.owner.window_count() != 1
            || self
                .owner
                .binding_for_application(self.application)
                .is_none()
        {
            return;
        }
        self.result.device_loss_rebind_observed.set(true);
        self.phase = SmokePhase::AwaitReboundPresent {
            presents_before: self.signals.present_calls.get(),
        };
        if self
            .owner
            .application()
            .lifecycle_window(self.application)
            .is_none()
        {
            self.fail(
                event_loop,
                "successful native rebind lost the lifecycle Window before redraw",
            );
        }
    }

    fn finish_callback(&mut self, event_loop: &dyn ActiveEventLoop) {
        self.observe_timeout_recovery(event_loop);
        self.observe_device_loss_recovery(event_loop);
        self.observe_device_loss_rebind(event_loop);
        self.observe_release_custody(event_loop);
        if event_loop.exiting()
            && self.phase != SmokePhase::Complete
            && self.result.failure.borrow().is_none()
        {
            *self.result.failure.borrow_mut() = Some(format!(
                "native owner requested early exit in phase {:?}",
                self.phase
            ));
        }
        self.arm_deadline(event_loop);
    }

    fn accept_resize(
        &mut self,
        event_loop: &dyn ActiveEventLoop,
        size: PhysicalSize<u32>,
        metrics_before: usize,
        delivery: ResizeDelivery,
    ) {
        if size.width == 0 || size.height == 0 {
            self.fail(
                event_loop,
                "winit resolved the smoke resize to a zero-sized surface",
            );
            return;
        }
        if size != REQUESTED_SIZE {
            self.fail(
                event_loop,
                format!("winit resolved {REQUESTED_SIZE:?} to unexpected size {size:?}"),
            );
            return;
        }
        let metrics_calls = self.signals.metrics_calls.get();
        if metrics_calls <= metrics_before {
            return;
        }
        let Some(metrics) = self.signals.last_metrics.get() else {
            self.fail(
                event_loop,
                "renderer observed a metrics call without retained metrics",
            );
            return;
        };
        if metrics.physical_size() != (size.width, size.height) {
            self.fail(
                event_loop,
                format!(
                    "renderer metrics {:?} do not match admitted resize {size:?}",
                    metrics.physical_size()
                ),
            );
            return;
        }
        self.result.resize_delivery.set(Some(delivery));
        self.phase = SmokePhase::AwaitResizedPresent {
            presents_before: self.signals.present_calls.get(),
        };
    }

    fn request_resize(&mut self, event_loop: &dyn ActiveEventLoop, window_id: WindowId) {
        let Some(binding) = self.owner.binding_for_application(self.application) else {
            self.fail(
                event_loop,
                "first present completed without an exact native binding",
            );
            return;
        };
        if binding.native() != window_id {
            self.fail(
                event_loop,
                "first present arrived for a foreign native Window",
            );
            return;
        }
        self.binding = Some(binding);
        let metrics_before = self.signals.metrics_calls.get();
        self.phase = SmokePhase::AwaitResize { metrics_before };
        match self
            .owner
            .request_window_surface_size(binding, REQUESTED_SIZE)
        {
            Ok(NativeWindowSurfaceSizeRequestOutcome::Deferred) => {}
            Ok(NativeWindowSurfaceSizeRequestOutcome::AppliedImmediately { size }) => {
                self.owner
                    .window_event(event_loop, window_id, WindowEvent::SurfaceResized(size));
                if event_loop.exiting() {
                    self.fail(
                        event_loop,
                        "synchronous resize admission requested recovery",
                    );
                    return;
                }
                self.accept_resize(
                    event_loop,
                    size,
                    metrics_before,
                    ResizeDelivery::AppliedImmediately,
                );
            }
            Err(error) => self.fail(
                event_loop,
                format!("exact native resize request was rejected: {error:?}"),
            ),
        }
    }

    fn begin_close(&mut self, event_loop: &dyn ActiveEventLoop, window_id: WindowId) {
        let metrics_before = self.signals.metrics_calls.get();
        self.phase = match self.kind {
            SmokeKind::SuccessfulClose => SmokePhase::AwaitDestroyed,
            SmokeKind::ReleaseTimeout => SmokePhase::AwaitTimeoutRecovery,
            SmokeKind::DeviceLoss if self.result.device_loss_rebind_observed.get() => {
                SmokePhase::AwaitDestroyed
            }
            SmokeKind::DeviceLoss => {
                self.fail(
                    event_loop,
                    "device-loss smoke reached close before a successful rebind",
                );
                return;
            }
        };
        self.owner
            .window_event(event_loop, window_id, WindowEvent::CloseRequested);
        let expected_release_starts = match self.kind {
            SmokeKind::DeviceLoss => 2,
            SmokeKind::SuccessfulClose | SmokeKind::ReleaseTimeout => 1,
        };
        if self.signals.begin_release_calls.get() != expected_release_starts {
            self.fail(
                event_loop,
                format!(
                    "close began {} renderer releases instead of {expected_release_starts}",
                    self.signals.begin_release_calls.get(),
                ),
            );
            return;
        }
        if self.owner.window_count() != 1 {
            self.fail(
                event_loop,
                "native Window was not retained when renderer release began",
            );
            return;
        }
        let Some(binding) = self.binding else {
            self.fail(
                event_loop,
                "close began without the admitted native binding",
            );
            return;
        };
        match self
            .owner
            .request_window_surface_size(binding, INITIAL_SIZE)
        {
            Err(NativeWindowSurfaceSizeRequestError::WindowNotOpen {
                binding: rejected,
                state: NativeWindowEventState::Closing,
            }) if rejected == binding => {}
            outcome => {
                self.fail(
                    event_loop,
                    format!("closing Window resize did not fail closed: {outcome:?}"),
                );
                return;
            }
        }
        if self.signals.metrics_calls.get() != metrics_before {
            self.fail(event_loop, "closing Window resize reached renderer metrics");
            return;
        }
        if self.kind == SmokeKind::ReleaseTimeout {
            self.observe_timeout_recovery(event_loop);
            return;
        }
        self.observe_release_custody(event_loop);
    }

    fn complete_destroyed(&mut self, event_loop: &dyn ActiveEventLoop) {
        if !matches!(
            self.kind,
            SmokeKind::SuccessfulClose | SmokeKind::DeviceLoss
        ) || self.phase != SmokePhase::AwaitDestroyed
        {
            self.fail(
                event_loop,
                format!("native Window was destroyed in phase {:?}", self.phase),
            );
            return;
        }
        if self.signals.poll_release_calls.get() < 2 {
            self.fail(
                event_loop,
                "native destruction arrived before one pending and one ready release poll",
            );
            return;
        }
        if self.owner.window_count() != 0 {
            self.fail(
                event_loop,
                "destroyed callback retained an owner Window reference",
            );
            return;
        }
        if self
            .owner
            .binding_for_application(self.application)
            .is_some()
        {
            self.fail(event_loop, "destroyed callback retained the native binding");
            return;
        }
        let Some(binding) = self.binding else {
            self.fail(
                event_loop,
                "destroyed Window lost its captured native binding proof",
            );
            return;
        };
        match self
            .owner
            .request_window_surface_size(binding, INITIAL_SIZE)
        {
            Err(NativeWindowSurfaceSizeRequestError::StaleBinding { binding: rejected })
                if rejected == binding => {}
            outcome => {
                self.fail(
                    event_loop,
                    format!("destroyed Window resize was not rejected as stale: {outcome:?}"),
                );
                return;
            }
        }
        if self.owner.application().recovery_requested() {
            self.fail(
                event_loop,
                "successful hidden-window journey requested recovery",
            );
            return;
        }
        self.result.release_ack_before_window_drop.set(true);
        self.result.completed.set(true);
        self.phase = SmokePhase::Complete;
        event_loop.exit();
    }

    fn handle_window_event(
        &mut self,
        event_loop: &dyn ActiveEventLoop,
        window_id: WindowId,
        event: WindowEvent,
    ) {
        let redraw = matches!(&event, WindowEvent::RedrawRequested);
        let resized = match &event {
            WindowEvent::SurfaceResized(size) => Some(*size),
            _ => None,
        };
        let destroyed = matches!(&event, WindowEvent::Destroyed);
        let phase_before = self.phase;

        // Once recovery has been observed, the event loop is already exiting.  Platform teardown
        // callbacks after that point are not part of the release proof and must not be mistaken
        // for a successful `Released` transition.
        if self.kind != SmokeKind::SuccessfulClose && phase_before == SmokePhase::Complete {
            return;
        }

        if redraw
            && self.kind == SmokeKind::DeviceLoss
            && matches!(self.phase, SmokePhase::AwaitResizedPresent { .. })
        {
            self.phase = SmokePhase::AwaitDeviceLossRecovery;
        }

        self.owner.window_event(event_loop, window_id, event);

        if destroyed {
            if phase_before != SmokePhase::AwaitDestroyed {
                self.fail(
                    event_loop,
                    format!("native Window was destroyed before close: {phase_before:?}"),
                );
            } else {
                self.complete_destroyed(event_loop);
            }
            return;
        }
        if event_loop.exiting()
            && self.kind == SmokeKind::DeviceLoss
            && self.phase == SmokePhase::AwaitDeviceLossRecovery
        {
            self.observe_device_loss_recovery(event_loop);
            if self.phase == SmokePhase::Complete {
                return;
            }
        }
        if event_loop.exiting() {
            self.fail(
                event_loop,
                format!(
                    "native owner rejected a Window event in phase {:?}",
                    self.phase
                ),
            );
            return;
        }

        if let (Some(size), SmokePhase::AwaitResize { metrics_before }) = (resized, self.phase) {
            self.accept_resize(
                event_loop,
                size,
                metrics_before,
                ResizeDelivery::EventLoopCallback,
            );
        }

        if redraw {
            match self.phase {
                SmokePhase::AwaitFirstPresent if self.signals.present_calls.get() >= 1 => {
                    if self.signals.bootstrap_target_calls.get() != 1
                        || self.signals.create_surface_calls.get() != 1
                        || self.signals.render_calls.get() < 1
                    {
                        self.fail(
                            event_loop,
                            "first present did not cross both real raw-handle callbacks and render",
                        );
                        return;
                    }
                    self.request_resize(event_loop, window_id);
                }
                SmokePhase::AwaitResizedPresent { presents_before }
                    if self.signals.present_calls.get() > presents_before =>
                {
                    self.begin_close(event_loop, window_id);
                }
                SmokePhase::AwaitReboundPresent { presents_before }
                    if self.signals.present_calls.get() > presents_before =>
                {
                    self.begin_close(event_loop, window_id);
                }
                _ => {}
            }
        }
    }
}

impl<F> ApplicationHandler for HiddenWindowSmoke<F>
where
    F: FnOnce(
        &mut PreparedLifecycle,
        &[NativeInitialWindowTarget],
    ) -> NativeInitialWindowPublication<SmokeStartup>,
{
    fn new_events(&mut self, event_loop: &dyn ActiveEventLoop, cause: StartCause) {
        if self.check_timeout(event_loop) {
            return;
        }
        self.owner.new_events(event_loop, cause);
        self.finish_callback(event_loop);
    }

    fn resumed(&mut self, event_loop: &dyn ActiveEventLoop) {
        self.owner.resumed(event_loop);
        self.finish_callback(event_loop);
    }

    fn can_create_surfaces(&mut self, event_loop: &dyn ActiveEventLoop) {
        self.owner.can_create_surfaces(event_loop);
        self.finish_callback(event_loop);
    }

    fn proxy_wake_up(&mut self, event_loop: &dyn ActiveEventLoop) {
        self.owner.proxy_wake_up(event_loop);
        self.finish_callback(event_loop);
    }

    fn window_event(
        &mut self,
        event_loop: &dyn ActiveEventLoop,
        window_id: WindowId,
        event: WindowEvent,
    ) {
        self.handle_window_event(event_loop, window_id, event);
        self.finish_callback(event_loop);
    }

    fn device_event(
        &mut self,
        event_loop: &dyn ActiveEventLoop,
        device_id: Option<DeviceId>,
        event: DeviceEvent,
    ) {
        self.owner.device_event(event_loop, device_id, event);
        self.finish_callback(event_loop);
    }

    fn about_to_wait(&mut self, event_loop: &dyn ActiveEventLoop) {
        self.owner.about_to_wait(event_loop);
        self.finish_callback(event_loop);
    }

    fn suspended(&mut self, event_loop: &dyn ActiveEventLoop) {
        self.owner.suspended(event_loop);
        self.finish_callback(event_loop);
    }

    fn destroy_surfaces(&mut self, event_loop: &dyn ActiveEventLoop) {
        self.owner.destroy_surfaces(event_loop);
        self.finish_callback(event_loop);
    }

    fn memory_warning(&mut self, event_loop: &dyn ActiveEventLoop) {
        self.owner.memory_warning(event_loop);
        self.finish_callback(event_loop);
    }
}

fn application(raw: u64) -> AppWindowId {
    AppWindowId::from(KeyData::from_ffi(raw))
}

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
fn run_smoke_with_config(
    kind: SmokeKind,
    release_pending_polls: usize,
    release_grace_ticks: u64,
    render_failure_after: Option<usize>,
) {
    let expected_thread = thread::current().id();
    let signals = Rc::new(BackendSignals::default());
    let result = Rc::new(SmokeResult::default());
    let platform_window = application(0x13_50);
    let request = LifecycleWindowRequest::new(
        platform_window,
        ScopeKey::from_u128(0x13_50),
        match kind {
            SmokeKind::SuccessfulClose => "Fret hidden-window smoke",
            SmokeKind::ReleaseTimeout => "Fret hidden-window release-timeout smoke",
            SmokeKind::DeviceLoss => "Fret hidden-window device-loss smoke",
        },
        None,
    );
    let initial = NativeLifecycleInitialWindow::new(
        platform_window,
        WindowAttributes::default()
            .with_title(match kind {
                SmokeKind::SuccessfulClose => "Fret hidden-window smoke",
                SmokeKind::ReleaseTimeout => "Fret hidden-window release-timeout smoke",
                SmokeKind::DeviceLoss => "Fret hidden-window device-loss smoke",
            })
            .with_visible(false)
            .with_surface_size(INITIAL_SIZE),
    );
    let lifecycle = ApplicationLifecycleBootstrap::new(
        NativeLifecyclePort::new().with_release_grace_ticks(release_grace_ticks),
    )
    .attach_ui()
    .unwrap_or_else(|_| panic!("one smoke UI authority"));
    let (application, startup) = NativeLifecycleApplication::new(
        lifecycle,
        vec![initial],
        SmokeBootstrap::new(
            Rc::clone(&signals),
            expected_thread,
            release_pending_polls,
            render_failure_after,
            kind == SmokeKind::DeviceLoss,
        ),
        move |lifecycle, targets| {
            let value = lifecycle.open_initial_window_static_batch(
                LifecycleInitialWindowRequest::new(request, RootView),
                |cx| {
                    let window = cx.window(0).expect("one staged smoke Window");
                    let root = cx
                        .take_static_roots::<LifecycleInitialWindowRequest<RootView>>()
                        .expect("one concrete smoke root");
                    let (port, authorization) = cx
                        .take_port_and_ui_authorization()
                        .expect("one smoke authorization");
                    port.ui_mut()
                        .publish_initial_window_static_batch(
                            authorization,
                            InitialWindowUiBatchMember::new(
                                window.platform_window(),
                                targets[0].bounds,
                                "smoke-root",
                                root,
                            ),
                            false,
                        )
                        .into_lifecycle_outcome(|_| LifecyclePortError::new(0x13_80))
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
    .unwrap_or_else(|_| panic!("prepared smoke lifecycle owner"));
    let smoke = HiddenWindowSmoke {
        owner: NativeEventLoopOwner::new(application),
        application: platform_window,
        signals: Rc::clone(&signals),
        result: Rc::clone(&result),
        kind,
        phase: SmokePhase::AwaitFirstPresent,
        deadline: Instant::now() + SMOKE_TIMEOUT,
        binding: None,
    };

    EventLoop::new()
        .expect("display-backed smoke requires an available native display")
        .run_app(smoke)
        .expect("display-backed hidden-window event loop failed");
    let _startup_outcome = startup.take();

    if let Some(failure) = result.failure.borrow().as_ref() {
        panic!("{failure}");
    }
    assert!(
        result.completed.get(),
        "hidden-window journey did not complete"
    );
    assert_eq!(signals.bootstrap_target_calls.get(), 1);
    let expected_surface_creations = match kind {
        SmokeKind::DeviceLoss => 2,
        SmokeKind::SuccessfulClose | SmokeKind::ReleaseTimeout => 1,
    };
    assert_eq!(
        signals.create_surface_calls.get(),
        expected_surface_creations
    );
    assert!(signals.metrics_calls.get() >= 1);
    let delivery = result
        .resize_delivery
        .get()
        .expect("the requested resize must enter the lifecycle");
    match kind {
        SmokeKind::SuccessfulClose => {
            assert!(signals.render_calls.get() >= 2);
            assert!(signals.present_calls.get() >= 2);
            assert_eq!(signals.begin_release_calls.get(), 1);
            assert!(signals.poll_release_calls.get() >= 2);
            assert!(result.retained_while_release_pending.get());
            assert!(result.release_ack_before_window_drop.get());
            println!(
                "[hidden-window-smoke] passed: resize={delivery:?}, metrics={}, presents={}, release_polls={}",
                signals.metrics_calls.get(),
                signals.present_calls.get(),
                signals.poll_release_calls.get()
            );
        }
        SmokeKind::ReleaseTimeout => {
            assert!(signals.render_calls.get() >= 2);
            assert!(signals.present_calls.get() >= 2);
            assert_eq!(signals.begin_release_calls.get(), 1);
            assert!(result.timeout_recovery_observed.get());
            assert!(signals.poll_release_calls.get() >= 1);
            assert!(!result.release_ack_before_window_drop.get());
            println!(
                "[hidden-window-timeout-smoke] passed: resize={delivery:?}, metrics={}, presents={}, pending_release_polls={}, window_retained=true, recovery=true",
                signals.metrics_calls.get(),
                signals.present_calls.get(),
                signals.poll_release_calls.get()
            );
        }
        SmokeKind::DeviceLoss => {
            assert!(result.device_loss_rebind_observed.get());
            assert!(!result.device_loss_recovery_observed.get());
            assert!(signals.render_calls.get() >= 3);
            assert!(signals.present_calls.get() >= 2);
            assert_eq!(signals.begin_release_calls.get(), 2);
            assert!(signals.poll_release_calls.get() >= 2);
            assert!(result.release_ack_before_window_drop.get());
            println!(
                "[hidden-window-device-loss-rebind-smoke] passed: resize={delivery:?}, metrics={}, renders={}, presents={}, release_polls={}, window_retained=true, recovery=false",
                signals.metrics_calls.get(),
                signals.render_calls.get(),
                signals.present_calls.get(),
                signals.poll_release_calls.get()
            );
        }
    }
}

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
fn run_smoke() {
    run_smoke_with_config(SmokeKind::SuccessfulClose, 1, 8, None);
}

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
fn run_timeout_smoke() {
    run_smoke_with_config(SmokeKind::ReleaseTimeout, 64, 2, None);
}

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
fn run_device_loss_smoke() {
    run_smoke_with_config(SmokeKind::DeviceLoss, 1, 8, Some(2));
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
fn run_smoke() {
    panic!("display-backed hidden-window smoke is supported only on desktop native targets");
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
fn run_timeout_smoke() {
    panic!("display-backed hidden-window smoke is supported only on desktop native targets");
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
fn run_device_loss_smoke() {
    panic!("display-backed hidden-window smoke is supported only on desktop native targets");
}

fn main() {
    match std::env::var(RUN_ENV).as_deref() {
        Ok("1") => run_smoke(),
        Ok("timeout") => run_timeout_smoke(),
        Ok("device-loss") => run_device_loss_smoke(),
        _ => {
            eprintln!(
                "[hidden-window-smoke] skipped; set {RUN_ENV}=1, {RUN_ENV}=timeout, or {RUN_ENV}=device-loss to require a real native display"
            );
        }
    }
}
