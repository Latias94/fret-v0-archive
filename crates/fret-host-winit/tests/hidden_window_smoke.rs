#[path = "hidden_window_smoke/backend.rs"]
mod backend;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::thread;
use std::time::{Duration, Instant};

use fret_core::AppWindowId;
use fret_host_winit::{
    NativeEventLoopOwner, NativeLifecycleApplication, NativeLifecycleInitialWindow,
    NativeWindowBinding, NativeWindowEventState, NativeWindowSurfaceSizeRequestError,
    NativeWindowSurfaceSizeRequestOutcome,
};
use fret_runtime::lifecycle::LifecycleWindowRequest;
use fret_runtime::resource::ScopeKey;
use fret_ui::element::TextProps;
use fret_ui::{IntoElement, View, ViewCx};
use slotmap::KeyData;
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::{DeviceEvent, DeviceId, StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{WindowAttributes, WindowId};

use backend::{BackendSignals, SmokeBootstrap};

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
enum SmokePhase {
    AwaitFirstPresent,
    AwaitResize { metrics_before: usize },
    AwaitResizedPresent { presents_before: usize },
    AwaitDestroyed,
    Complete,
}

#[derive(Debug, Default)]
struct SmokeResult {
    completed: Cell<bool>,
    failure: RefCell<Option<String>>,
    resize_delivery: Cell<Option<ResizeDelivery>>,
    retained_while_release_pending: Cell<bool>,
    release_ack_before_window_drop: Cell<bool>,
}

type LifecycleApplication = NativeLifecycleApplication<RootView, SmokeBootstrap>;

struct HiddenWindowSmoke {
    owner: NativeEventLoopOwner<LifecycleApplication>,
    application: AppWindowId,
    signals: Rc<BackendSignals>,
    result: Rc<SmokeResult>,
    phase: SmokePhase,
    deadline: Instant,
    binding: Option<NativeWindowBinding>,
}

impl HiddenWindowSmoke {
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

    fn finish_callback(&self, event_loop: &dyn ActiveEventLoop) {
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
        self.phase = SmokePhase::AwaitDestroyed;
        self.owner
            .window_event(event_loop, window_id, WindowEvent::CloseRequested);
        if self.signals.begin_release_calls.get() != 1 {
            self.fail(
                event_loop,
                format!(
                    "close began {} renderer releases instead of one",
                    self.signals.begin_release_calls.get()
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
        self.observe_release_custody(event_loop);
    }

    fn complete_destroyed(&mut self, event_loop: &dyn ActiveEventLoop) {
        if self.phase != SmokePhase::AwaitDestroyed {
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
                _ => {}
            }
        }
    }
}

impl ApplicationHandler for HiddenWindowSmoke {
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
fn run_smoke() {
    let expected_thread = thread::current().id();
    let signals = Rc::new(BackendSignals::default());
    let result = Rc::new(SmokeResult::default());
    let platform_window = application(0x13_50);
    let request = LifecycleWindowRequest::new(
        platform_window,
        ScopeKey::from_u128(0x13_50),
        "Fret hidden-window smoke",
        None,
    );
    let initial = NativeLifecycleInitialWindow::new(request, RootView).with_window_attributes(
        WindowAttributes::default()
            .with_title("Fret hidden-window smoke")
            .with_visible(false)
            .with_surface_size(INITIAL_SIZE),
    );
    let application = NativeLifecycleApplication::new(
        initial,
        SmokeBootstrap::new(Rc::clone(&signals), expected_thread),
    )
    .expect("hidden-window smoke must acquire one lifecycle UI authority");
    let smoke = HiddenWindowSmoke {
        owner: NativeEventLoopOwner::new(application),
        application: platform_window,
        signals: Rc::clone(&signals),
        result: Rc::clone(&result),
        phase: SmokePhase::AwaitFirstPresent,
        deadline: Instant::now() + SMOKE_TIMEOUT,
        binding: None,
    };

    EventLoop::new()
        .expect("display-backed smoke requires an available native display")
        .run_app(smoke)
        .expect("display-backed hidden-window event loop failed");

    if let Some(failure) = result.failure.borrow().as_ref() {
        panic!("{failure}");
    }
    assert!(
        result.completed.get(),
        "hidden-window journey did not complete"
    );
    assert_eq!(signals.bootstrap_target_calls.get(), 1);
    assert_eq!(signals.create_surface_calls.get(), 1);
    assert!(signals.metrics_calls.get() >= 1);
    assert!(signals.render_calls.get() >= 2);
    assert!(signals.present_calls.get() >= 2);
    assert_eq!(signals.begin_release_calls.get(), 1);
    assert!(signals.poll_release_calls.get() >= 2);
    assert!(result.retained_while_release_pending.get());
    assert!(result.release_ack_before_window_drop.get());
    let delivery = result
        .resize_delivery
        .get()
        .expect("the requested resize must enter the lifecycle");
    println!(
        "[hidden-window-smoke] passed: resize={delivery:?}, metrics={}, presents={}, release_polls={}",
        signals.metrics_calls.get(),
        signals.present_calls.get(),
        signals.poll_release_calls.get()
    );
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
fn run_smoke() {
    panic!("display-backed hidden-window smoke is supported only on desktop native targets");
}

fn main() {
    if !matches!(std::env::var(RUN_ENV).as_deref(), Ok("1")) {
        eprintln!(
            "[hidden-window-smoke] skipped; set {RUN_ENV}=1 to require a real native display"
        );
        return;
    }
    run_smoke();
}
