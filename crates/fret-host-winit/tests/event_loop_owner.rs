mod support;

use std::collections::VecDeque;

use fret_core::AppWindowId;
use fret_host_winit::{
    NativeEventLoopApplication, NativeEventLoopCore, NativeEventLoopDirective,
    NativeEventLoopDisposition, NativeWindowBinding, NativeWindowCloseOutcome,
    NativeWindowDestroyedDisposition, NativeWindowEventState, NativeWindowInstallOutcome,
    NativeWindowOpenRequest, NativeWindowRegistrationError, NativeWindowTargetLease,
};
use fret_render::SurfaceMetrics;
use fret_runtime::lifecycle::{
    ApplicationLifecycle, ApplicationLifecycleBootstrap, LifecycleInitialWindowBatchOpenOutcome,
    LifecycleInitialWindowRequest, LifecyclePortError, LifecycleWindowCloseOutcome,
    LifecycleWindowId, LifecycleWindowRequest,
};
use fret_runtime::resource::ScopeKey;
use fret_ui::element::TextProps;
use fret_ui::publication::InitialWindowUiBatchMember;
use fret_ui::{IntoElement, View, ViewCx};
use slotmap::KeyData;
use winit::event::WindowEvent;
use winit::window::WindowId;

use support::MockBackend;

static_assertions::assert_not_impl_any!(NativeWindowTargetLease<'static>: Send, Sync, Clone, Copy);

fn native(raw: usize) -> WindowId {
    WindowId::from_raw(raw)
}

fn application(raw: u64) -> AppWindowId {
    AppWindowId::from(KeyData::from_ffi(raw))
}

#[derive(Default)]
struct RecordingApplication {
    dispatched: usize,
    frames: usize,
    begin_closes: usize,
    poll_closes: usize,
    destroyed: Vec<NativeWindowDestroyedDisposition>,
    close_outcomes: VecDeque<NativeWindowCloseOutcome>,
}

impl NativeEventLoopApplication for RecordingApplication {
    fn install_window(
        &mut self,
        _binding: NativeWindowBinding,
        _target: NativeWindowTargetLease<'_>,
    ) -> NativeWindowInstallOutcome {
        NativeWindowInstallOutcome::accepted(NativeEventLoopDirective::WAIT)
    }

    fn dispatch_window_event(
        &mut self,
        _binding: NativeWindowBinding,
        _event: &WindowEvent,
    ) -> NativeEventLoopDirective {
        self.dispatched += 1;
        NativeEventLoopDirective::WAIT
    }

    fn drive_window_frame(&mut self, _binding: NativeWindowBinding) -> NativeEventLoopDirective {
        self.frames += 1;
        NativeEventLoopDirective::WAIT
    }

    fn begin_window_close(&mut self, _binding: NativeWindowBinding) -> NativeWindowCloseOutcome {
        self.begin_closes += 1;
        self.close_outcomes
            .pop_front()
            .unwrap_or_else(|| NativeWindowCloseOutcome::pending(NativeEventLoopDirective::POLL))
    }

    fn poll_window_close(&mut self, _binding: NativeWindowBinding) -> NativeWindowCloseOutcome {
        self.poll_closes += 1;
        self.close_outcomes
            .pop_front()
            .unwrap_or_else(|| NativeWindowCloseOutcome::pending(NativeEventLoopDirective::POLL))
    }

    fn window_destroyed(
        &mut self,
        _binding: NativeWindowBinding,
        disposition: NativeWindowDestroyedDisposition,
    ) -> NativeEventLoopDirective {
        self.destroyed.push(disposition);
        NativeEventLoopDirective::WAIT
    }
}

fn accept_recording_window(
    core: &mut NativeEventLoopCore<RecordingApplication>,
    native: WindowId,
    application: AppWindowId,
) -> NativeWindowBinding {
    let binding = core
        .begin_window_install(native, application)
        .expect("fresh native binding");
    let transition = core.finish_window_install(
        binding,
        NativeWindowInstallOutcome::accepted(NativeEventLoopDirective::WAIT),
    );
    assert_eq!(
        transition.disposition(),
        NativeEventLoopDisposition::InstallAccepted
    );
    assert!(transition.requests_redraw());
    binding
}

#[test]
fn only_redraw_requested_drives_the_complete_frame_callback() {
    let mut core = NativeEventLoopCore::new(RecordingApplication::default());

    let unknown = core.handle_window_event(native(99), &WindowEvent::Focused(true));
    assert_eq!(
        unknown.disposition(),
        NativeEventLoopDisposition::RejectedUnknownWindow
    );
    assert_eq!(core.application().dispatched, 0);

    let binding = accept_recording_window(&mut core, native(1), application(11));
    let input = core.handle_window_event(binding.native(), &WindowEvent::Focused(true));
    assert_eq!(
        input.disposition(),
        NativeEventLoopDisposition::EventDispatched
    );
    assert!(input.requests_redraw());
    assert_eq!(core.application().dispatched, 1);
    assert_eq!(core.application().frames, 0);

    let redraw = core.handle_window_event(binding.native(), &WindowEvent::RedrawRequested);
    assert_eq!(
        redraw.disposition(),
        NativeEventLoopDisposition::FrameDriven
    );
    assert!(!redraw.requests_redraw());
    assert_eq!(core.application().dispatched, 1);
    assert_eq!(core.application().frames, 1);
}

#[test]
fn close_waits_for_release_then_for_the_exact_destroyed_event() {
    let recording = RecordingApplication {
        close_outcomes: VecDeque::from([
            NativeWindowCloseOutcome::pending(NativeEventLoopDirective::WAIT),
            NativeWindowCloseOutcome::released(NativeEventLoopDirective::WAIT),
        ]),
        ..RecordingApplication::default()
    };
    let mut core = NativeEventLoopCore::new(recording);
    let binding = accept_recording_window(&mut core, native(1), application(11));

    let close = core.handle_window_event(binding.native(), &WindowEvent::CloseRequested);
    assert_eq!(
        close.disposition(),
        NativeEventLoopDisposition::ClosePending
    );
    assert!(!close.releases_window());
    assert_eq!(core.state(binding), Some(NativeWindowEventState::Closing));

    let fenced = core.handle_window_event(binding.native(), &WindowEvent::Focused(true));
    assert_eq!(
        fenced.disposition(),
        NativeEventLoopDisposition::RejectedWindowState
    );
    assert_eq!(core.application().dispatched, 0);

    let report = core.poll_host_turn();
    assert_eq!(report.pending_closes(), 0);
    assert_eq!(report.transitions().len(), 1);
    assert_eq!(
        report.transitions()[0].disposition(),
        NativeEventLoopDisposition::ReleaseAwaitingDestroyed
    );
    assert!(report.transitions()[0].releases_window());
    assert_eq!(
        core.state(binding),
        Some(NativeWindowEventState::ReleasedAwaitingDestroyed)
    );
    assert!(core.registry().resolve_native(binding.native()).is_some());

    let destroyed = core.handle_window_event(binding.native(), &WindowEvent::Destroyed);
    assert_eq!(
        destroyed.disposition(),
        NativeEventLoopDisposition::DestroyedAfterRelease
    );
    assert!(core.registry().resolve_native(binding.native()).is_none());
    assert_eq!(
        core.application().destroyed,
        vec![NativeWindowDestroyedDisposition::AfterRelease]
    );
}

#[test]
fn reused_native_id_rejects_an_event_captured_for_the_destroyed_generation() {
    let mut core = NativeEventLoopCore::new(RecordingApplication::default());
    let first = accept_recording_window(&mut core, native(1), application(11));
    let destroyed = core.handle_window_event(first.native(), &WindowEvent::Destroyed);
    assert_eq!(
        destroyed.disposition(),
        NativeEventLoopDisposition::DestroyedBeforeRelease
    );
    assert!(core.application_is_recovery_blocked(application(11)));
    assert_eq!(
        core.begin_window_install(native(2), application(11)),
        Err(NativeWindowRegistrationError::RecoveryBlockedApplication {
            application: application(11)
        })
    );

    let second = accept_recording_window(&mut core, native(1), application(12));
    assert!(second.generation() > first.generation());

    let stale = core.handle_captured_window_event(first, &WindowEvent::Focused(true));
    assert_eq!(
        stale.disposition(),
        NativeEventLoopDisposition::RejectedStaleBinding
    );
    assert_eq!(core.application().dispatched, 0);

    let current = core.handle_captured_window_event(second, &WindowEvent::Focused(true));
    assert_eq!(
        current.disposition(),
        NativeEventLoopDisposition::EventDispatched
    );
    assert_eq!(core.application().dispatched, 1);
}

struct RootView;

impl View for RootView {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        TextProps::new("event-loop lifecycle root")
    }
}

struct LifecycleApplication {
    lifecycle: ApplicationLifecycle<fret_host_winit::NativeLifecyclePort<MockBackend>>,
    window: LifecycleWindowId,
    destroyed: Vec<NativeWindowDestroyedDisposition>,
}

impl LifecycleApplication {
    fn map_close(
        outcome: LifecycleWindowCloseOutcome<LifecyclePortError>,
    ) -> NativeWindowCloseOutcome {
        match outcome {
            LifecycleWindowCloseOutcome::Pending { .. } => {
                NativeWindowCloseOutcome::pending(NativeEventLoopDirective::POLL)
            }
            LifecycleWindowCloseOutcome::Closed { .. } => {
                NativeWindowCloseOutcome::released(NativeEventLoopDirective::WAIT)
            }
            LifecycleWindowCloseOutcome::RecoveryRequired { closed, .. } => {
                NativeWindowCloseOutcome::recovery_required(closed, NativeEventLoopDirective::EXIT)
            }
            LifecycleWindowCloseOutcome::Rejected { .. } => {
                NativeWindowCloseOutcome::recovery_required(false, NativeEventLoopDirective::EXIT)
            }
        }
    }
}

impl NativeEventLoopApplication for LifecycleApplication {
    fn install_window(
        &mut self,
        _binding: NativeWindowBinding,
        _target: NativeWindowTargetLease<'_>,
    ) -> NativeWindowInstallOutcome {
        NativeWindowInstallOutcome::accepted(NativeEventLoopDirective::WAIT)
    }

    fn dispatch_window_event(
        &mut self,
        _binding: NativeWindowBinding,
        _event: &WindowEvent,
    ) -> NativeEventLoopDirective {
        NativeEventLoopDirective::WAIT
    }

    fn drive_window_frame(&mut self, _binding: NativeWindowBinding) -> NativeEventLoopDirective {
        match self.lifecycle.republish_invalidated_windows() {
            fret_runtime::lifecycle::LifecycleWindowFrameOutcome::RecoveryRequired { .. } => {
                NativeEventLoopDirective::EXIT
            }
            _ => NativeEventLoopDirective::WAIT,
        }
    }

    fn begin_window_close(&mut self, binding: NativeWindowBinding) -> NativeWindowCloseOutcome {
        assert_eq!(binding.application(), self.window.platform_window());
        Self::map_close(self.lifecycle.close_window(self.window))
    }

    fn poll_window_close(&mut self, binding: NativeWindowBinding) -> NativeWindowCloseOutcome {
        assert_eq!(binding.application(), self.window.platform_window());
        Self::map_close(self.lifecycle.poll_window_close(self.window))
    }

    fn window_destroyed(
        &mut self,
        _binding: NativeWindowBinding,
        disposition: NativeWindowDestroyedDisposition,
    ) -> NativeEventLoopDirective {
        self.destroyed.push(disposition);
        NativeEventLoopDirective::WAIT
    }
}

fn lifecycle_application() -> LifecycleApplication {
    let platform_window = application(31);
    let mut port = fret_host_winit::NativeLifecyclePort::new();
    port.register_opaque(
        platform_window,
        (),
        SurfaceMetrics::initial(320, 200),
        MockBackend::new(1),
    )
    .expect("target registration");
    port.bind_registered_target(platform_window)
        .expect("renderer bind");

    let bootstrap = ApplicationLifecycleBootstrap::new(port);
    let mut lifecycle = match bootstrap.attach_ui() {
        Ok(lifecycle) => lifecycle,
        Err(_) => panic!("UI authority must attach once"),
    };
    let request = LifecycleWindowRequest::new(
        platform_window,
        ScopeKey::from_u128(0x13_15),
        "event-loop lifecycle window",
        None,
    );
    let outcome = lifecycle.open_initial_window_batch(
        vec![LifecycleInitialWindowRequest::new(request, RootView)],
        |cx| {
            let window = cx.window(0).expect("staged window");
            let root = cx.take_root(0).expect("staged root");
            let members = vec![InitialWindowUiBatchMember::new(
                window.platform_window(),
                fret_core::Rect::new(
                    fret_core::Point::new(fret_core::Px(0.0), fret_core::Px(0.0)),
                    fret_core::Size::new(fret_core::Px(320.0), fret_core::Px(200.0)),
                ),
                "event-loop-root",
                root,
            )];
            let (port, authorization) = cx
                .take_port_and_ui_authorization()
                .expect("one exact UI authorization");
            port.ui_mut()
                .publish_initial_window_batch(authorization, members)
                .into_lifecycle_outcome(|_| LifecyclePortError::new(0x13_72))
        },
    );
    let window = match outcome {
        LifecycleInitialWindowBatchOpenOutcome::Committed { windows } => windows[0],
        _ => panic!("startup must commit"),
    };

    LifecycleApplication {
        lifecycle,
        window,
        destroyed: Vec::new(),
    }
}

#[test]
fn event_loop_close_waits_for_fake_renderer_release_before_destroy_admission() {
    let application = lifecycle_application();
    let platform_window = application.window.platform_window();
    let mut core = NativeEventLoopCore::new(application);
    let binding = core
        .begin_window_install(native(7), platform_window)
        .expect("fresh native binding");
    core.finish_window_install(
        binding,
        NativeWindowInstallOutcome::accepted(NativeEventLoopDirective::WAIT),
    );

    let close = core.handle_window_event(binding.native(), &WindowEvent::CloseRequested);
    assert_eq!(
        close.disposition(),
        NativeEventLoopDisposition::ClosePending
    );
    assert!(!close.releases_window());

    let report = core.poll_host_turn();
    assert_eq!(report.pending_closes(), 0);
    assert_eq!(report.transitions().len(), 1);
    assert_eq!(
        report.transitions()[0].disposition(),
        NativeEventLoopDisposition::ReleaseAwaitingDestroyed
    );
    assert!(report.transitions()[0].releases_window());

    let stale_input = core.handle_window_event(binding.native(), &WindowEvent::Focused(true));
    assert_eq!(
        stale_input.disposition(),
        NativeEventLoopDisposition::RejectedWindowState
    );

    let destroyed = core.handle_window_event(binding.native(), &WindowEvent::Destroyed);
    assert_eq!(
        destroyed.disposition(),
        NativeEventLoopDisposition::DestroyedAfterRelease
    );
    assert!(core.registry().is_empty());
    assert_eq!(
        core.application().destroyed,
        vec![NativeWindowDestroyedDisposition::AfterRelease]
    );
}

#[test]
fn real_owner_type_implements_the_winit_application_handler_contract() {
    fn assert_handler<T: winit::application::ApplicationHandler>() {}
    assert_handler::<fret_host_winit::NativeEventLoopOwner<RecordingApplication>>();

    let mut owner = fret_host_winit::NativeEventLoopOwner::new(RecordingApplication::default());
    let request = NativeWindowOpenRequest::new(application(41), Default::default());
    owner.queue_window(request).expect("first request");
    let duplicate = owner
        .queue_window(NativeWindowOpenRequest::new(
            application(41),
            Default::default(),
        ))
        .expect_err("duplicate application request");
    assert_eq!(duplicate.request().application(), application(41));
    assert_eq!(owner.window_count(), 0);
}
