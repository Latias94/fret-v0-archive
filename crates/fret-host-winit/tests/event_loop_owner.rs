mod support;

use std::collections::VecDeque;
use std::future::{Ready, ready};
use std::task::Poll;

use fret_core::AppWindowId;
use fret_host_winit::{
    NativeEventLoopApplication, NativeEventLoopCore, NativeEventLoopDirective,
    NativeEventLoopDisposition, NativeLifecyclePort, NativeOpaqueWindowTargetLease,
    NativeWindowBinding, NativeWindowCloseOutcome, NativeWindowDestroyedDisposition,
    NativeWindowEventState, NativeWindowInstallOutcome, NativeWindowInstalled,
    NativeWindowOpenRequest, NativeWindowRegistrationError, NativeWindowTargetLease,
};
use fret_render::{
    BorrowedSurfaceTarget, RenderBackendBootstrap, SurfaceClockTick, SurfaceMetrics,
    SurfaceReleaseDeadline, SurfaceReleaseDisposition,
};
use fret_runtime::lifecycle::{
    ApplicationLifecycle, ApplicationLifecycleBootstrap, ApplicationLifecyclePort,
    LifecycleInitialWindowBatchOpenOutcome, LifecycleInitialWindowRequest, LifecyclePortError,
    LifecycleTargetReleaseOutcome, LifecycleWindowCloseOutcome, LifecycleWindowId,
    LifecycleWindowRequest,
};
use fret_runtime::resource::ScopeKey;
use fret_ui::element::TextProps;
use fret_ui::publication::InitialWindowUiBatchMember;
use fret_ui::{IntoElement, View, ViewCx};
use slotmap::KeyData;
use winit::event::WindowEvent;
use winit::window::WindowId;

use support::{MockBackend, ReadyBootstrap, poll_once};

static_assertions::assert_not_impl_any!(NativeWindowTargetLease<'static>: Send, Sync, Clone, Copy);
static_assertions::assert_not_impl_any!(NativeOpaqueWindowTargetLease: Send, Sync, Clone, Copy);
static_assertions::assert_not_impl_any!(NativeWindowInstalled: Send, Sync, Clone, Copy);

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

struct RecordingApplication {
    port: NativeLifecyclePort<MockBackend>,
    dispatched: usize,
    frames: usize,
    poll_installs: usize,
    begin_closes: usize,
    poll_closes: usize,
    destroyed: Vec<NativeWindowDestroyedDisposition>,
    install_outcomes: VecDeque<NativeWindowInstallOutcome>,
    close_outcomes: VecDeque<NativeWindowCloseOutcome>,
}

impl Default for RecordingApplication {
    fn default() -> Self {
        Self {
            port: NativeLifecyclePort::new(),
            dispatched: 0,
            frames: 0,
            poll_installs: 0,
            begin_closes: 0,
            poll_closes: 0,
            destroyed: Vec::new(),
            install_outcomes: VecDeque::new(),
            close_outcomes: VecDeque::new(),
        }
    }
}

impl NativeEventLoopApplication for RecordingApplication {
    fn install_window(
        &mut self,
        _binding: NativeWindowBinding,
        target: NativeWindowTargetLease<'_>,
    ) -> NativeWindowInstallOutcome {
        match target.install(&mut self.port, MockBackend::new(0)) {
            Ok(installed) => {
                NativeWindowInstallOutcome::accepted(installed, NativeEventLoopDirective::WAIT)
            }
            Err(error) => {
                std::mem::forget(error);
                NativeWindowInstallOutcome::recovery_required(NativeEventLoopDirective::EXIT)
            }
        }
    }

    fn poll_window_install(&mut self, _binding: NativeWindowBinding) -> NativeWindowInstallOutcome {
        self.poll_installs = self.poll_installs.saturating_add(1);
        self.install_outcomes
            .pop_front()
            .unwrap_or_else(|| NativeWindowInstallOutcome::pending(NativeEventLoopDirective::POLL))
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
    let target = opaque_target_lease(core, binding).expect("exact headless install identity");
    let installed = target
        .install(
            &mut core.application_mut().port,
            (),
            SurfaceMetrics::initial(320, 200),
            MockBackend::new(0),
        )
        .expect("headless target registration");
    let transition = core.finish_window_install(
        binding,
        NativeWindowInstallOutcome::accepted(installed, NativeEventLoopDirective::WAIT),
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

#[test]
fn pending_bootstrap_authenticates_the_exact_target_before_opening() {
    let mut core = NativeEventLoopCore::new(RecordingApplication::default());
    let binding = core
        .begin_window_install(native(5), application(15))
        .expect("fresh native binding");
    let target = opaque_target_lease(&core, binding).expect("first exact install authority");
    assert_eq!(
        opaque_target_lease(&core, binding).expect_err("authority is linear"),
        NativeWindowRegistrationError::InstallAuthorityAlreadyIssued { binding }
    );

    let mut bootstrap = ReadyBootstrap::new(0);
    let mut pending = Box::pin(
        target
            .begin_bootstrap((), SurfaceMetrics::initial(320, 200), &mut bootstrap)
            .expect("headless bootstrap starts"),
    );
    let transition = core.finish_window_install(
        binding,
        NativeWindowInstallOutcome::pending(NativeEventLoopDirective::POLL),
    );
    assert_eq!(
        transition.disposition(),
        NativeEventLoopDisposition::InstallPending
    );
    assert_eq!(
        core.state(binding),
        Some(NativeWindowEventState::Installing)
    );

    let prepared = match poll_once(pending.as_mut()) {
        Poll::Ready(Ok(prepared)) => prepared,
        other => panic!("bootstrap must produce one prepared target: {other:?}"),
    };
    let repeated = match poll_once(pending.as_mut()) {
        Poll::Ready(Err(failure)) => failure,
        other => panic!("completed bootstrap must reject repeated polling: {other:?}"),
    };
    assert_eq!(repeated.binding(), binding);
    assert!(repeated.into_failure().is_none());
    let installed = prepared
        .install(&mut core.application_mut().port)
        .expect("prepared driver enters the lifecycle port");
    core.application_mut()
        .install_outcomes
        .push_back(NativeWindowInstallOutcome::accepted(
            installed,
            NativeEventLoopDirective::WAIT,
        ));

    let report = core.poll_host_turn();
    assert_eq!(report.pending_installs(), 0);
    assert_eq!(report.transitions().len(), 1);
    assert_eq!(
        report.transitions()[0].disposition(),
        NativeEventLoopDisposition::InstallAccepted
    );
    assert!(report.transitions()[0].requests_redraw());
    assert_eq!(core.state(binding), Some(NativeWindowEventState::Open));
    assert_eq!(core.application().poll_installs, 1);
    assert_eq!(core.application().port.pending_target_count(), 1);
}

#[test]
fn failed_bootstrap_preserves_binding_and_clean_target_reclamation() {
    let mut core = NativeEventLoopCore::new(RecordingApplication::default());
    let binding = core
        .begin_window_install(native(10), application(20))
        .expect("fresh native binding");
    let target = opaque_target_lease(&core, binding).expect("exact install authority");
    let mut bootstrap = RejectingBootstrap;
    let mut pending = Box::pin(
        target
            .begin_bootstrap((), SurfaceMetrics::initial(320, 200), &mut bootstrap)
            .expect("bootstrap future is issued"),
    );
    core.finish_window_install(
        binding,
        NativeWindowInstallOutcome::pending(NativeEventLoopDirective::POLL),
    );

    let failure = match poll_once(pending.as_mut()) {
        Poll::Ready(Err(failure)) => failure,
        other => panic!("backend rejection must retain target custody: {other:?}"),
    };
    assert_eq!(failure.binding(), binding);
    let render_failure = failure
        .into_failure()
        .expect("backend rejection carries the render failure");
    let reclaimed = render_failure
        .try_reclaim()
        .expect("ordinary backend rejection returns the exact target");
    drop(reclaimed);

    let rejected = core.finish_window_install(
        binding,
        NativeWindowInstallOutcome::rejected(NativeEventLoopDirective::WAIT),
    );
    assert_eq!(
        rejected.disposition(),
        NativeEventLoopDisposition::InstallRejected
    );
    assert!(rejected.releases_window());
    assert_eq!(
        core.state(binding),
        Some(NativeWindowEventState::ReleasedAwaitingDestroyed)
    );
}

#[test]
fn close_requested_while_installing_revokes_unissued_target_authority() {
    let recording = RecordingApplication {
        close_outcomes: VecDeque::from([NativeWindowCloseOutcome::released(
            NativeEventLoopDirective::WAIT,
        )]),
        ..RecordingApplication::default()
    };
    let mut core = NativeEventLoopCore::new(recording);
    let binding = core
        .begin_window_install(native(6), application(16))
        .expect("fresh native binding");
    let pending = core.finish_window_install(
        binding,
        NativeWindowInstallOutcome::pending(NativeEventLoopDirective::POLL),
    );
    assert_eq!(
        pending.disposition(),
        NativeEventLoopDisposition::InstallPending
    );

    let close = core.handle_window_event(binding.native(), &WindowEvent::CloseRequested);
    assert_eq!(
        close.disposition(),
        NativeEventLoopDisposition::ReleaseAwaitingDestroyed
    );
    assert!(close.releases_window());
    assert_eq!(core.application().begin_closes, 1);
    assert_eq!(
        opaque_target_lease(&core, binding).expect_err("closing invalidates install authority"),
        NativeWindowRegistrationError::InvalidInstallState { binding }
    );

    let report = core.poll_host_turn();
    assert_eq!(report.pending_installs(), 0);
    assert_eq!(core.application().poll_installs, 0);
}

#[test]
fn structurally_equal_foreign_install_proof_cannot_open_another_core() {
    let mut first = NativeEventLoopCore::new(RecordingApplication::default());
    let mut second = NativeEventLoopCore::new(RecordingApplication::default());
    let first_binding = first
        .begin_window_install(native(8), application(18))
        .expect("first binding");
    let second_binding = second
        .begin_window_install(native(8), application(18))
        .expect("second structurally equal binding");
    assert_eq!(first_binding, second_binding);

    let installed = opaque_target_lease(&first, first_binding)
        .expect("first install authority")
        .install(
            &mut first.application_mut().port,
            (),
            SurfaceMetrics::initial(320, 200),
            MockBackend::new(0),
        )
        .expect("first target registration");
    let rejected = second.finish_window_install(
        second_binding,
        NativeWindowInstallOutcome::accepted(installed, NativeEventLoopDirective::WAIT),
    );
    assert_eq!(
        rejected.disposition(),
        NativeEventLoopDisposition::InstallProofRejected
    );
    assert!(rejected.directive().exits());
    assert_eq!(
        second.state(second_binding),
        Some(NativeWindowEventState::Closing)
    );
    assert_eq!(
        first.state(first_binding),
        Some(NativeWindowEventState::Installing)
    );
}

#[test]
fn installed_target_cannot_be_downgraded_to_clean_rejection() {
    let mut core = NativeEventLoopCore::new(RecordingApplication::default());
    let binding = core
        .begin_window_install(native(9), application(19))
        .expect("fresh native binding");
    let installed = opaque_target_lease(&core, binding)
        .expect("exact install authority")
        .install(
            &mut core.application_mut().port,
            (),
            SurfaceMetrics::initial(320, 200),
            MockBackend::new(0),
        )
        .expect("target registration");
    drop(installed);

    let rejected = core.finish_window_install(
        binding,
        NativeWindowInstallOutcome::rejected(NativeEventLoopDirective::WAIT),
    );
    assert_eq!(
        rejected.disposition(),
        NativeEventLoopDisposition::InstallProofRejected
    );
    assert!(rejected.directive().exits());
    assert!(!rejected.releases_window());
    assert_eq!(core.state(binding), Some(NativeWindowEventState::Closing));
}

struct RootView;

impl View for RootView {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        TextProps::new("event-loop lifecycle root")
    }
}

#[derive(Default)]
struct LifecycleApplication {
    lifecycle: Option<ApplicationLifecycle<NativeLifecyclePort<MockBackend>>>,
    window: Option<LifecycleWindowId>,
    destroyed: Vec<NativeWindowDestroyedDisposition>,
}

impl LifecycleApplication {
    fn lifecycle_mut(&mut self) -> &mut ApplicationLifecycle<NativeLifecyclePort<MockBackend>> {
        self.lifecycle
            .as_mut()
            .expect("the test installs its lifecycle before opening native admission")
    }

    fn window(&self) -> LifecycleWindowId {
        self.window
            .expect("the test installs its Window before opening native admission")
    }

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
        NativeWindowInstallOutcome::recovery_required(NativeEventLoopDirective::EXIT)
    }

    fn poll_window_install(&mut self, _binding: NativeWindowBinding) -> NativeWindowInstallOutcome {
        NativeWindowInstallOutcome::recovery_required(NativeEventLoopDirective::EXIT)
    }

    fn dispatch_window_event(
        &mut self,
        _binding: NativeWindowBinding,
        _event: &WindowEvent,
    ) -> NativeEventLoopDirective {
        NativeEventLoopDirective::WAIT
    }

    fn drive_window_frame(&mut self, _binding: NativeWindowBinding) -> NativeEventLoopDirective {
        match self.lifecycle_mut().republish_invalidated_windows() {
            fret_runtime::lifecycle::LifecycleWindowFrameOutcome::RecoveryRequired { .. } => {
                NativeEventLoopDirective::EXIT
            }
            _ => NativeEventLoopDirective::WAIT,
        }
    }

    fn begin_window_close(&mut self, binding: NativeWindowBinding) -> NativeWindowCloseOutcome {
        let window = self.window();
        assert_eq!(binding.application(), window.platform_window());
        Self::map_close(self.lifecycle_mut().close_window(window))
    }

    fn poll_window_close(&mut self, binding: NativeWindowBinding) -> NativeWindowCloseOutcome {
        let window = self.window();
        assert_eq!(binding.application(), window.platform_window());
        Self::map_close(self.lifecycle_mut().poll_window_close(window))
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

fn open_lifecycle_application(
    mut port: NativeLifecyclePort<MockBackend>,
    platform_window: AppWindowId,
) -> (
    ApplicationLifecycle<NativeLifecyclePort<MockBackend>>,
    LifecycleWindowId,
) {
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

    (lifecycle, window)
}

#[test]
fn event_loop_close_waits_for_fake_renderer_release_before_destroy_admission() {
    let platform_window = application(31);
    let mut core = NativeEventLoopCore::new(LifecycleApplication::default());
    let binding = core
        .begin_window_install(native(7), platform_window)
        .expect("fresh native binding");
    let mut port = NativeLifecyclePort::new();
    let installed = opaque_target_lease(&core, binding)
        .expect("exact headless install authority")
        .install(
            &mut port,
            (),
            SurfaceMetrics::initial(320, 200),
            MockBackend::new(1),
        )
        .expect("target registration");
    let (lifecycle, window) = open_lifecycle_application(port, platform_window);
    core.application_mut().lifecycle = Some(lifecycle);
    core.application_mut().window = Some(window);
    let installed_transition = core.finish_window_install(
        binding,
        NativeWindowInstallOutcome::accepted(installed, NativeEventLoopDirective::WAIT),
    );
    assert_eq!(
        installed_transition.disposition(),
        NativeEventLoopDisposition::InstallAccepted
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

#[test]
fn released_installed_target_does_not_open_or_redraw_and_requires_its_own_receipt() {
    let mut core = NativeEventLoopCore::new(RecordingApplication::default());
    let binding = core
        .begin_window_install(native(810), application(810))
        .expect("binding");
    let installed = opaque_target_lease(&core, binding)
        .expect("lease")
        .install(
            &mut core.application_mut().port,
            (),
            SurfaceMetrics::initial(320, 200),
            MockBackend::new(0),
        )
        .expect("installed target");
    // This target was registered unbound; the existing port release protocol can release it
    // without manufacturing an acknowledgement for a backend surface that never existed.
    let mut target = fret_runtime::lifecycle::ApplicationLifecyclePort::prepare_window_target(
        &mut core.application_mut().port,
        binding.application(),
    )
    .expect("exact registered target");
    fret_runtime::lifecycle::ApplicationLifecyclePort::release_window_target(
        &mut core.application_mut().port,
        &mut target,
    )
    .expect("release target");
    drop(target);
    let transition = core.finish_window_install(
        binding,
        NativeWindowInstallOutcome::released_after_install(
            installed,
            NativeEventLoopDirective::WAIT,
        ),
    );
    assert_eq!(
        transition.disposition(),
        NativeEventLoopDisposition::InstallReleasedAfterInstall
    );
    assert!(transition.releases_window());
    assert!(!transition.requests_redraw());
    assert_eq!(
        core.state(binding),
        Some(NativeWindowEventState::ReleasedAwaitingDestroyed)
    );
    assert_eq!(
        core.handle_captured_window_event(binding, &WindowEvent::RedrawRequested)
            .disposition(),
        NativeEventLoopDisposition::RejectedWindowState
    );
}

#[test]
fn released_installed_target_cannot_release_a_sibling_with_a_foreign_receipt() {
    let mut core = NativeEventLoopCore::new(RecordingApplication::default());
    let first = core
        .begin_window_install(native(811), application(811))
        .expect("first binding");
    let second = core
        .begin_window_install(native(812), application(812))
        .expect("second binding");
    let installed = opaque_target_lease(&core, first)
        .expect("first lease")
        .install(
            &mut core.application_mut().port,
            (),
            SurfaceMetrics::initial(320, 200),
            MockBackend::new(0),
        )
        .expect("first target installed");
    let transition = core.finish_window_install(
        second,
        NativeWindowInstallOutcome::released_after_install(
            installed,
            NativeEventLoopDirective::WAIT,
        ),
    );
    assert_eq!(
        transition.disposition(),
        NativeEventLoopDisposition::InstallProofRejected
    );
    assert!(!transition.releases_window());
    assert!(!transition.requests_redraw());
    assert_eq!(core.state(first), Some(NativeWindowEventState::Installing));
    assert_eq!(core.state(second), Some(NativeWindowEventState::Closing));
}

#[test]
fn installation_receipt_cannot_certify_release_before_any_release_call() {
    for bind in [false, true] {
        let mut core = NativeEventLoopCore::new(RecordingApplication::default());
        let binding = core
            .begin_window_install(native(813), application(813))
            .expect("binding");
        let installed = opaque_target_lease(&core, binding)
            .expect("lease")
            .install(
                &mut core.application_mut().port,
                (),
                SurfaceMetrics::initial(320, 200),
                MockBackend::new(0),
            )
            .expect("installed");
        if bind {
            core.application_mut()
                .port
                .bind_registered_target(binding.application())
                .expect("bound");
        }
        let mut target = core
            .application_mut()
            .port
            .prepare_window_target(binding.application())
            .expect("exact target");
        assert!(!target.renderer().release_complete());
        // Construct the public variant directly: constructor visibility cannot enforce release.
        let transition = core.finish_window_install(
            binding,
            NativeWindowInstallOutcome::ReleasedAfterInstall {
                installed,
                directive: NativeEventLoopDirective::WAIT,
            },
        );
        assert_eq!(
            transition.disposition(),
            NativeEventLoopDisposition::InstallProofRejected
        );
        assert!(transition.directive().exits());
        assert!(!transition.releases_window());
        assert!(!transition.requests_redraw());
        assert_eq!(core.state(binding), Some(NativeWindowEventState::Closing));
        assert!(!target.renderer().release_complete());
        core.application_mut()
            .port
            .release_window_target(&mut target)
            .expect("event-loop rejection does not abandon target custody");
    }
}

#[test]
fn installation_receipt_cannot_certify_a_bound_target_while_release_is_pending() {
    let drops = std::rc::Rc::new(std::cell::Cell::new(0));
    let mut core = NativeEventLoopCore::new(RecordingApplication::default());
    let binding = core
        .begin_window_install(native(814), application(814))
        .expect("binding");
    let installed = opaque_target_lease(&core, binding)
        .expect("lease")
        .install(
            &mut core.application_mut().port,
            support::DropProbe(std::rc::Rc::clone(&drops)),
            SurfaceMetrics::initial(320, 200),
            MockBackend::new(1),
        )
        .expect("installed");
    core.application_mut()
        .port
        .bind_registered_target(binding.application())
        .expect("bound");
    let mut target = core
        .application_mut()
        .port
        .prepare_window_target(binding.application())
        .expect("exact target");
    assert!(
        core.application_mut()
            .port
            .release_window_target(&mut target)
            .is_err()
    );
    assert!(target.renderer().release_started());
    assert!(!target.renderer().release_complete());
    assert!(!target.renderer().can_drop_target());
    assert_eq!(drops.get(), 0);

    let transition = core.finish_window_install(
        binding,
        NativeWindowInstallOutcome::released_after_install(
            installed,
            NativeEventLoopDirective::WAIT,
        ),
    );
    assert_eq!(
        transition.disposition(),
        NativeEventLoopDisposition::InstallProofRejected
    );
    assert!(transition.directive().exits());
    assert!(!transition.releases_window());
    assert!(!transition.requests_redraw());
    assert_eq!(core.state(binding), Some(NativeWindowEventState::Closing));
    assert!(!target.renderer().release_complete());
    assert_eq!(drops.get(), 0);

    core.application_mut()
        .port
        .release_window_target(&mut target)
        .expect("same target can still consume its exact acknowledgement");
    drop(target);
    assert_eq!(drops.get(), 1);
}

#[test]
fn installed_target_release_is_authenticated_only_after_the_exact_close_ack() {
    let drops = std::rc::Rc::new(std::cell::Cell::new(0));
    let mut core = NativeEventLoopCore::new(RecordingApplication::default());
    let binding = core
        .begin_window_install(native(815), application(815))
        .expect("binding");
    let installed = opaque_target_lease(&core, binding)
        .expect("lease")
        .install(
            &mut core.application_mut().port,
            support::DropProbe(std::rc::Rc::clone(&drops)),
            SurfaceMetrics::initial(320, 200),
            MockBackend::new(1),
        )
        .expect("installed");
    core.application_mut()
        .port
        .bind_registered_target(binding.application())
        .expect("bound");
    let mut target = core
        .application_mut()
        .port
        .prepare_window_target(binding.application())
        .expect("exact target");
    assert!(
        core.application_mut()
            .port
            .release_window_target(&mut target)
            .is_err()
    );
    assert!(!target.renderer().release_complete());
    assert!(!target.renderer().can_drop_target());
    assert_eq!(drops.get(), 0);
    core.application_mut()
        .port
        .release_window_target(&mut target)
        .expect("exact CloseTarget acknowledgement");
    assert!(target.renderer().release_complete());
    assert!(target.renderer().can_drop_target());
    assert_eq!(drops.get(), 0);
    drop(target);
    assert_eq!(drops.get(), 1);

    let transition = core.finish_window_install(
        binding,
        NativeWindowInstallOutcome::released_after_install(
            installed,
            NativeEventLoopDirective::WAIT,
        ),
    );
    assert_eq!(
        transition.disposition(),
        NativeEventLoopDisposition::InstallReleasedAfterInstall
    );
    assert!(transition.releases_window());
    assert!(!transition.requests_redraw());
    assert_eq!(
        core.state(binding),
        Some(NativeWindowEventState::ReleasedAwaitingDestroyed)
    );
}

#[test]
fn rebind_ack_cannot_certify_close_even_when_the_driver_can_drop_its_old_binding() {
    let mut core = NativeEventLoopCore::new(RecordingApplication::default());
    let binding = core
        .begin_window_install(native(816), application(816))
        .expect("binding");
    let installed = opaque_target_lease(&core, binding)
        .expect("lease")
        .install(
            &mut core.application_mut().port,
            (),
            SurfaceMetrics::initial(320, 200),
            MockBackend::new(0),
        )
        .expect("installed");
    core.application_mut()
        .port
        .bind_registered_target(binding.application())
        .expect("bound");
    let mut target = core
        .application_mut()
        .port
        .prepare_window_target(binding.application())
        .expect("exact target");
    target
        .renderer_mut()
        .begin_release(
            SurfaceReleaseDisposition::Rebind,
            SurfaceReleaseDeadline::at(SurfaceClockTick::new(8)),
            SurfaceClockTick::new(0),
        )
        .expect("real Rebind ticket");
    assert!(matches!(
        target.renderer_mut().poll_release(SurfaceClockTick::new(1)),
        Poll::Ready(Ok(SurfaceReleaseDisposition::Rebind))
    ));
    assert!(target.renderer().release_complete());
    assert!(target.renderer().can_drop_target());
    assert!(
        core.application_mut()
            .port
            .release_window_target(&mut target)
            .is_err()
    );
    let transition = core.finish_window_install(
        binding,
        NativeWindowInstallOutcome::ReleasedAfterInstall {
            installed,
            directive: NativeEventLoopDirective::WAIT,
        },
    );
    assert_eq!(
        transition.disposition(),
        NativeEventLoopDisposition::InstallProofRejected
    );
    assert!(!transition.releases_window());
    assert!(!transition.requests_redraw());
    assert_eq!(core.state(binding), Some(NativeWindowEventState::Closing));
}

#[test]
fn released_receipt_from_another_core_cannot_certify_a_structurally_equal_binding() {
    let mut first = NativeEventLoopCore::new(RecordingApplication::default());
    let mut second = NativeEventLoopCore::new(RecordingApplication::default());
    let first_binding = first
        .begin_window_install(native(817), application(817))
        .expect("first binding");
    let second_binding = second
        .begin_window_install(native(817), application(817))
        .expect("second binding");
    assert_eq!(first_binding, second_binding);
    let installed = opaque_target_lease(&first, first_binding)
        .expect("first lease")
        .install(
            &mut first.application_mut().port,
            (),
            SurfaceMetrics::initial(320, 200),
            MockBackend::new(0),
        )
        .expect("installed");
    let mut target = first
        .application_mut()
        .port
        .prepare_window_target(first_binding.application())
        .expect("first target");
    first
        .application_mut()
        .port
        .release_window_target(&mut target)
        .expect("released");
    drop(target);

    let transition = second.finish_window_install(
        second_binding,
        NativeWindowInstallOutcome::released_after_install(
            installed,
            NativeEventLoopDirective::WAIT,
        ),
    );
    assert_eq!(
        transition.disposition(),
        NativeEventLoopDisposition::InstallProofRejected
    );
    assert!(!transition.releases_window());
    assert!(!transition.requests_redraw());
    assert_eq!(
        second.state(second_binding),
        Some(NativeWindowEventState::Closing)
    );
    assert_eq!(
        first.state(first_binding),
        Some(NativeWindowEventState::Installing)
    );
}

#[test]
fn released_receipt_cannot_certify_a_reused_native_generation() {
    let mut core = NativeEventLoopCore::new(RecordingApplication::default());
    let previous = core
        .begin_window_install(native(818), application(818))
        .expect("previous binding");
    let installed = opaque_target_lease(&core, previous)
        .expect("previous lease")
        .install(
            &mut core.application_mut().port,
            (),
            SurfaceMetrics::initial(320, 200),
            MockBackend::new(0),
        )
        .expect("installed");
    let mut target = core
        .application_mut()
        .port
        .prepare_window_target(previous.application())
        .expect("previous target");
    core.application_mut()
        .port
        .release_window_target(&mut target)
        .expect("released");
    drop(target);
    core.application_mut()
        .close_outcomes
        .push_back(NativeWindowCloseOutcome::released(
            NativeEventLoopDirective::WAIT,
        ));
    assert!(
        core.handle_window_event(previous.native(), &WindowEvent::CloseRequested)
            .releases_window()
    );
    assert_eq!(
        core.handle_window_event(previous.native(), &WindowEvent::Destroyed)
            .disposition(),
        NativeEventLoopDisposition::DestroyedAfterRelease,
    );
    let current = core
        .begin_window_install(previous.native(), previous.application())
        .expect("same native and application IDs with a new generation");
    assert!(current.generation() > previous.generation());

    let transition = core.finish_window_install(
        current,
        NativeWindowInstallOutcome::released_after_install(
            installed,
            NativeEventLoopDirective::WAIT,
        ),
    );
    assert_eq!(
        transition.disposition(),
        NativeEventLoopDisposition::InstallProofRejected
    );
    assert!(!transition.releases_window());
    assert!(!transition.requests_redraw());
    assert_eq!(core.state(current), Some(NativeWindowEventState::Closing));
}

#[test]
fn lifecycle_close_records_release_on_the_original_install_identity() {
    let drops = std::rc::Rc::new(std::cell::Cell::new(0));
    let mut core = NativeEventLoopCore::new(RecordingApplication::default());
    let binding = core
        .begin_window_install(native(819), application(819))
        .expect("binding");
    let mut port = NativeLifecyclePort::new();
    let installed = opaque_target_lease(&core, binding)
        .expect("lease")
        .install(
            &mut port,
            support::DropProbe(std::rc::Rc::clone(&drops)),
            SurfaceMetrics::initial(320, 200),
            MockBackend::new(1),
        )
        .expect("installed");
    let (mut lifecycle, window) = open_lifecycle_application(port, binding.application());
    assert!(matches!(
        lifecycle.close_window(window),
        LifecycleWindowCloseOutcome::Pending { .. }
    ));
    assert_eq!(drops.get(), 0);
    assert!(matches!(
        lifecycle.poll_window_close(window),
        LifecycleWindowCloseOutcome::Closed { .. }
    ));
    assert_eq!(drops.get(), 1);

    let transition = core.finish_window_install(
        binding,
        NativeWindowInstallOutcome::released_after_install(
            installed,
            NativeEventLoopDirective::WAIT,
        ),
    );
    assert_eq!(
        transition.disposition(),
        NativeEventLoopDisposition::InstallReleasedAfterInstall
    );
    assert!(transition.releases_window());
    assert!(!transition.requests_redraw());
}

#[test]
fn runtime_quarantine_retry_records_release_on_the_original_install_identity() {
    let drops = std::rc::Rc::new(std::cell::Cell::new(0));
    let mut core = NativeEventLoopCore::new(RecordingApplication::default());
    let binding = core
        .begin_window_install(native(820), application(820))
        .expect("binding");
    let installed = opaque_target_lease(&core, binding)
        .expect("lease")
        .install(
            &mut core.application_mut().port,
            support::DropProbe(std::rc::Rc::clone(&drops)),
            SurfaceMetrics::initial(320, 200),
            MockBackend::new(2),
        )
        .expect("installed");
    core.application_mut()
        .port
        .bind_registered_target(binding.application())
        .expect("bound");
    let port = std::mem::take(&mut core.application_mut().port);
    let mut lifecycle = match ApplicationLifecycleBootstrap::new(port).attach_ui() {
        Ok(lifecycle) => lifecycle,
        Err(_) => panic!("UI authority must attach once"),
    };
    let outcome = lifecycle.open_initial_window_batch(
        vec![
            LifecycleInitialWindowRequest::new(
                LifecycleWindowRequest::new(
                    binding.application(),
                    ScopeKey::from_u128(0x13_820),
                    "first",
                    None,
                ),
                RootView,
            ),
            LifecycleInitialWindowRequest::new(
                LifecycleWindowRequest::new(
                    application(821),
                    ScopeKey::from_u128(0x13_821),
                    "missing target",
                    None,
                ),
                RootView,
            ),
        ],
        |_| panic!("a missing second target must reject before publication"),
    );
    assert!(
        matches!(outcome, LifecycleInitialWindowBatchOpenOutcome::RecoveryRequired { windows, .. } if windows.is_empty())
    );
    assert_eq!(drops.get(), 0);
    assert!(matches!(
        lifecycle.retry_quarantined_target_release(binding.application()),
        LifecycleTargetReleaseOutcome::RecoveryRequired { .. },
    ));
    assert_eq!(drops.get(), 0);
    assert!(matches!(
        lifecycle.retry_quarantined_target_release(binding.application()),
        LifecycleTargetReleaseOutcome::Released { .. },
    ));
    assert_eq!(drops.get(), 1);
    let transition = core.finish_window_install(
        binding,
        NativeWindowInstallOutcome::released_after_install(
            installed,
            NativeEventLoopDirective::WAIT,
        ),
    );
    assert_eq!(
        transition.disposition(),
        NativeEventLoopDisposition::InstallReleasedAfterInstall
    );
    assert!(transition.releases_window());
    assert!(!transition.requests_redraw());
}

#[test]
fn a_replacement_driver_cannot_certify_release_of_the_original_installed_target() {
    let drops = std::rc::Rc::new(std::cell::Cell::new(0));
    let mut core = NativeEventLoopCore::new(RecordingApplication::default());
    let binding = core
        .begin_window_install(native(825), application(825))
        .expect("binding");
    let installed = opaque_target_lease(&core, binding)
        .expect("lease")
        .install(
            &mut core.application_mut().port,
            support::DropProbe(std::rc::Rc::clone(&drops)),
            SurfaceMetrics::initial(320, 200),
            MockBackend::new(0),
        )
        .expect("installed");
    core.application_mut()
        .port
        .bind_registered_target(binding.application())
        .expect("bound");
    let mut target = core
        .application_mut()
        .port
        .prepare_window_target(binding.application())
        .expect("target");
    let replacement = fret_host_winit::NativeRenderDriver::new_opaque(
        (),
        SurfaceMetrics::initial(320, 200),
        MockBackend::new(0),
    );
    let mut original = std::mem::replace(target.renderer_mut(), replacement);
    assert_ne!(target.renderer().target_id(), original.target_id());
    core.application_mut()
        .port
        .release_window_target(&mut target)
        .expect("only replacement released");
    assert!(!original.release_complete());
    assert!(!original.can_drop_target());
    assert_eq!(drops.get(), 0);

    let transition = core.finish_window_install(
        binding,
        NativeWindowInstallOutcome::released_after_install(
            installed,
            NativeEventLoopDirective::WAIT,
        ),
    );
    assert_eq!(
        transition.disposition(),
        NativeEventLoopDisposition::InstallProofRejected
    );
    assert!(!transition.releases_window());
    assert!(!transition.requests_redraw());
    assert_eq!(core.state(binding), Some(NativeWindowEventState::Closing));
    assert_eq!(drops.get(), 0);
    original
        .begin_release(
            SurfaceReleaseDisposition::CloseTarget,
            SurfaceReleaseDeadline::at(SurfaceClockTick::new(8)),
            SurfaceClockTick::new(0),
        )
        .expect("original target retains its own release protocol");
    assert!(matches!(
        original.poll_release(SurfaceClockTick::new(1)),
        Poll::Ready(Ok(SurfaceReleaseDisposition::CloseTarget))
    ));
    drop(original);
    assert_eq!(drops.get(), 1);
}
