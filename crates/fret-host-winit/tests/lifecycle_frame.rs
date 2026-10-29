mod support;

use fret_core::{AppWindowId, Event, Rect, TimerToken};
use fret_host_winit::{
    NativeFramePhase, NativeLifecycleFrameDriver, NativeLifecycleFrameFailure, NativeLifecyclePort,
};
use fret_render::SurfaceMetrics;
use fret_runtime::Application;
use fret_runtime::lifecycle::{
    ApplicationLifecycle, ApplicationLifecycleBootstrap, LifecycleInitialWindowBatchOpenOutcome,
    LifecycleInitialWindowRequest, LifecyclePortError, LifecycleWindowCloseOutcome,
    LifecycleWindowId, LifecycleWindowPresentOutcome, LifecycleWindowRenderOutcome,
    LifecycleWindowRequest,
};
use fret_runtime::platform_completion::{PlatformCompletion, PlatformCompletionPayload};
use fret_runtime::resource::ScopeKey;
use fret_ui::element::TextProps;
use fret_ui::publication::InitialWindowUiBatchMember;
use fret_ui::{IntoElement, View, ViewCx};

use support::{FrameMode, MockBackend};

struct RootView;

impl View for RootView {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        TextProps::new("native lifecycle frame")
    }
}

fn open_lifecycle(
    platform_window: AppWindowId,
) -> (
    ApplicationLifecycle<NativeLifecyclePort<MockBackend>>,
    LifecycleWindowId,
) {
    open_lifecycle_with_backend(platform_window, MockBackend::new(0))
}

fn open_lifecycle_with_backend(
    platform_window: AppWindowId,
    backend: MockBackend,
) -> (
    ApplicationLifecycle<NativeLifecyclePort<MockBackend>>,
    LifecycleWindowId,
) {
    let mut port = NativeLifecyclePort::new();
    port.register_opaque(
        platform_window,
        (),
        SurfaceMetrics::initial(640, 480),
        backend,
    )
    .expect("target registration");
    port.bind_registered_target(platform_window)
        .expect("renderer bind");
    let bootstrap = ApplicationLifecycleBootstrap::new(port);
    let mut lifecycle = bootstrap
        .attach_ui()
        .unwrap_or_else(|_| panic!("UI authority attaches once"));
    let request = LifecycleWindowRequest::new(
        platform_window,
        ScopeKey::from_u128(0x13_20),
        "native lifecycle frame",
        None,
    );
    let outcome = lifecycle.open_initial_window_batch(
        vec![LifecycleInitialWindowRequest::new(request, RootView)],
        |cx| {
            let window = cx.window(0).expect("staged Window");
            let root = cx.take_root(0).expect("staged root");
            let members = vec![InitialWindowUiBatchMember::new(
                window.platform_window(),
                Rect::new(
                    fret_core::Point::new(fret_core::Px(0.0), fret_core::Px(0.0)),
                    fret_core::Size::new(fret_core::Px(640.0), fret_core::Px(480.0)),
                ),
                "native-lifecycle-frame",
                root,
            )];
            let (port, authorization) = cx
                .take_port_and_ui_authorization()
                .expect("one exact UI authorization");
            port.ui_mut()
                .publish_initial_window_batch(authorization, members)
                .into_lifecycle_outcome(|_| LifecyclePortError::new(0x13_73))
        },
    );
    let window = match outcome {
        LifecycleInitialWindowBatchOpenOutcome::Committed { windows } => windows[0],
        _ => panic!("initial Window must commit"),
    };
    (lifecycle, window)
}

#[test]
fn lifecycle_frame_orders_completion_before_the_next_turn_input() {
    let platform_window = AppWindowId::default();
    let (mut lifecycle, window) = open_lifecycle(platform_window);
    let origin = lifecycle.origin();
    lifecycle
        .enqueue_platform_completion(PlatformCompletion::for_window(
            origin,
            platform_window,
            PlatformCompletionPayload::Timer {
                token: TimerToken(7),
            },
        ))
        .expect("native port accepts one exact completion");

    let mut frames = NativeLifecycleFrameDriver::new(4);
    frames.set_frame_timings_enabled(true);
    let first = frames
        .drive_window(&mut lifecycle, window)
        .expect("first native lifecycle frame");
    let first_report = first.report();
    assert_eq!(first.frame_sequence(), 1);
    assert!(!first_report.input_progress());
    assert!(first_report.render_progress());
    assert!(first_report.present_progress());
    assert!(first_report.completion_progress());
    assert!(first.needs_redraw());
    assert_eq!(frames.pending_input_count(window), 1);
    assert!(frames.last_frame_timings().is_some());
    assert_eq!(frames.last_frame_timings(), first_report.timings());
    let ui_costs = frames
        .last_ui_frame_costs()
        .expect("enabled native timing includes the actual UI-owner costs");
    assert_eq!(ui_costs.frame_sequence, first.frame_sequence());
    assert_eq!(ui_costs.layout.calls, 1);
    assert_eq!(ui_costs.paint.calls, 1);
    assert_eq!(ui_costs.dispatch.calls, 0);
    assert_eq!(ui_costs.phase_retained_inventory.calls, 2);
    assert!(ui_costs.mounted_frame_elements > 0);
    assert!(ui_costs.node_work.layout_calls > 0);
    assert!(ui_costs.node_work.layout_performed > 0);
    assert!(ui_costs.node_work.prepaint_calls > 0);
    assert!(ui_costs.node_work.paint_calls > 0);
    assert!(ui_costs.node_work.paint_performed > 0);

    frames.set_frame_timings_enabled(false);
    assert!(frames.last_frame_timings().is_none());
    assert!(frames.last_ui_frame_costs().is_none());

    let second = frames
        .drive_window(&mut lifecycle, window)
        .expect("completion is dispatched on the next frame");
    let second_report = second.report();
    assert_eq!(second.frame_sequence(), 2);
    assert!(second_report.input_progress());
    assert!(second_report.render_progress());
    assert!(second_report.present_progress());
    assert!(!second_report.completion_progress());
    assert!(!second.needs_redraw());
    assert_eq!(frames.pending_input_count(window), 0);
    assert!(second_report.timings().is_none());
    assert!(frames.last_frame_timings().is_none());

    assert!(matches!(
        lifecycle.close_window(window),
        fret_runtime::lifecycle::LifecycleWindowCloseOutcome::Closed { .. }
    ));
}

#[test]
fn lifecycle_frame_keeps_foreign_completions_sealed() {
    let platform_window = AppWindowId::default();
    let (mut lifecycle, window) = open_lifecycle(platform_window);
    let foreign = Application::new();
    lifecycle
        .enqueue_platform_completion(PlatformCompletion::for_window(
            foreign.origin(),
            platform_window,
            PlatformCompletionPayload::Timer {
                token: TimerToken(8),
            },
        ))
        .expect("native port accepts a still-sealed completion");

    let mut frames = NativeLifecycleFrameDriver::default();
    let outcome = frames
        .drive_window(&mut lifecycle, window)
        .expect("foreign completion does not corrupt the frame");
    assert!(outcome.report().completion_progress());
    assert_eq!(frames.rejected_completion_count(), 1);
    let rejected = frames.take_rejected_completions();
    assert_eq!(rejected.len(), 1);
    assert_eq!(rejected[0].origin(), foreign.origin());
    assert_eq!(frames.pending_input_count(window), 0);
}

#[test]
fn lifecycle_frame_rejects_retired_window_input_without_consuming_it() {
    let platform_window = AppWindowId::default();
    let (mut lifecycle, window) = open_lifecycle(platform_window);
    let mut frames = NativeLifecycleFrameDriver::default();
    frames.set_frame_timings_enabled(true);
    frames
        .drive_window(&mut lifecycle, window)
        .expect("the live Window produces a timing sample before retirement");
    assert!(frames.last_frame_timings().is_some());
    assert!(frames.last_ui_frame_costs().is_some());
    assert!(matches!(
        lifecycle.close_window(window),
        fret_runtime::lifecycle::LifecycleWindowCloseOutcome::Closed { .. }
    ));

    frames.enqueue_window_event(window, Event::WindowFocusChanged(true));
    let error = frames
        .drive_window(&mut lifecycle, window)
        .expect_err("a retired Window cannot consume queued input");
    assert_eq!(error.phase(), NativeFramePhase::Input);
    assert_eq!(
        error.into_source(),
        NativeLifecycleFrameFailure::WindowRejected
    );
    assert_eq!(frames.pending_input_count(window), 1);
    assert!(frames.last_frame_timings().is_none());
    assert!(frames.last_ui_frame_costs().is_none());
}

#[test]
fn lifecycle_frame_render_failure_stops_before_present_and_requests_recovery() {
    let platform_window = AppWindowId::default();
    let backend = MockBackend::new(0).with_render_mode(FrameMode::Reject);
    let render_calls = backend.render_calls.clone();
    let present_calls = backend.present_calls.clone();
    let (mut lifecycle, window) = open_lifecycle_with_backend(platform_window, backend);

    let mut frames = NativeLifecycleFrameDriver::default();
    let error = frames
        .drive_window(&mut lifecycle, window)
        .expect_err("a renderer failure must stop the frame");
    assert_eq!(error.phase(), NativeFramePhase::Render);
    assert_eq!(
        error.into_source(),
        NativeLifecycleFrameFailure::RecoveryRequired
    );
    assert_eq!(render_calls.get(), 1);
    assert_eq!(present_calls.get(), 0);
    assert!(lifecycle.recovery_requested());
}

#[test]
fn lifecycle_frame_render_rebind_stops_before_present_without_runtime_recovery() {
    let platform_window = AppWindowId::default();
    let backend = MockBackend::new(0).with_render_mode(FrameMode::RebindRequired);
    let render_calls = backend.render_calls.clone();
    let present_calls = backend.present_calls.clone();
    let (mut lifecycle, window) = open_lifecycle_with_backend(platform_window, backend);

    let mut frames = NativeLifecycleFrameDriver::default();
    let error = frames
        .drive_window(&mut lifecycle, window)
        .expect_err("a rebind-required renderer failure must stop the frame");
    assert_eq!(error.phase(), NativeFramePhase::Render);
    assert_eq!(
        error.into_source(),
        NativeLifecycleFrameFailure::RebindRequired
    );
    assert_eq!(render_calls.get(), 1);
    assert_eq!(present_calls.get(), 0);
    assert!(!lifecycle.recovery_requested());
    assert_eq!(lifecycle.window_for_platform(platform_window), Some(window));
}

#[test]
fn abandoned_rendered_presentation_quarantines_before_window_close() {
    let platform_window = AppWindowId::default();
    let backend = MockBackend::new(0);
    let render_calls = backend.render_calls.clone();
    let present_calls = backend.present_calls.clone();
    let (mut lifecycle, window) = open_lifecycle_with_backend(platform_window, backend);

    let presentation = match lifecycle.render_window_frame(window, 1) {
        LifecycleWindowRenderOutcome::Rendered(presentation) => presentation,
        _ => panic!("the injected renderer must produce one presentation"),
    };
    lifecycle.abandon_window_presentation(presentation);

    assert_eq!(render_calls.get(), 1);
    assert_eq!(present_calls.get(), 0);
    assert!(lifecycle.recovery_requested());
    assert_eq!(lifecycle.window_for_platform(platform_window), None);
    assert!(matches!(
        lifecycle.close_window(window),
        LifecycleWindowCloseOutcome::RecoveryRequired {
            window: blocked,
            closed: false,
            ..
        } if blocked == window
    ));
}

#[test]
fn dropped_rendered_presentation_requests_recovery_and_blocks_close() {
    let platform_window = AppWindowId::default();
    let (mut lifecycle, window) = open_lifecycle(platform_window);

    let presentation = match lifecycle.render_window_frame(window, 1) {
        LifecycleWindowRenderOutcome::Rendered(presentation) => presentation,
        _ => panic!("the injected renderer must produce one presentation"),
    };
    assert!(matches!(
        lifecycle.render_window_frame(window, 2),
        LifecycleWindowRenderOutcome::Rejected
    ));
    drop(presentation);

    assert!(lifecycle.recovery_requested());
    assert_eq!(lifecycle.window_for_platform(platform_window), None);
    assert!(matches!(
        lifecycle.close_window(window),
        LifecycleWindowCloseOutcome::RecoveryRequired {
            window: blocked,
            closed: false,
            ..
        } if blocked == window
    ));
}

#[test]
fn forgotten_rendered_presentation_is_detected_by_window_close() {
    let platform_window = AppWindowId::default();
    let (mut lifecycle, window) = open_lifecycle(platform_window);

    let presentation = match lifecycle.render_window_frame(window, 1) {
        LifecycleWindowRenderOutcome::Rendered(presentation) => presentation,
        _ => panic!("the injected renderer must produce one presentation"),
    };
    std::mem::forget(presentation);

    assert!(!lifecycle.recovery_requested());
    assert_eq!(lifecycle.window_for_platform(platform_window), None);
    assert!(matches!(
        lifecycle.close_window(window),
        LifecycleWindowCloseOutcome::RecoveryRequired {
            window: blocked,
            closed: false,
            ..
        } if blocked == window
    ));
    assert!(lifecycle.recovery_requested());
}

#[test]
fn foreign_lifecycle_cannot_consume_a_rendered_presentation() {
    let platform_window = AppWindowId::default();
    let (mut first, window) = open_lifecycle(platform_window);
    let (mut second, _) = open_lifecycle(platform_window);
    let presentation = match first.render_window_frame(window, 1) {
        LifecycleWindowRenderOutcome::Rendered(presentation) => presentation,
        _ => panic!("the first lifecycle must render one presentation"),
    };
    let mut presentation = Some(presentation);

    assert_eq!(
        second.present_window_frame(window, &mut presentation),
        LifecycleWindowPresentOutcome::RecoveryRequired
    );
    assert!(presentation.is_none());
    assert!(first.recovery_requested());
    assert!(second.recovery_requested());
    assert!(matches!(
        first.close_window(window),
        LifecycleWindowCloseOutcome::RecoveryRequired {
            window: blocked,
            closed: false,
            ..
        } if blocked == window
    ));
}

#[test]
fn lifecycle_frame_present_panic_is_bounded_by_recovery() {
    let platform_window = AppWindowId::default();
    let backend = MockBackend::new(0).with_present_mode(FrameMode::Panic);
    let render_calls = backend.render_calls.clone();
    let present_calls = backend.present_calls.clone();
    let (mut lifecycle, window) = open_lifecycle_with_backend(platform_window, backend);

    let mut frames = NativeLifecycleFrameDriver::default();
    let error = frames
        .drive_window(&mut lifecycle, window)
        .expect_err("a presentation panic must be contained");
    assert_eq!(error.phase(), NativeFramePhase::Present);
    assert_eq!(
        error.into_source(),
        NativeLifecycleFrameFailure::RecoveryRequired
    );
    assert_eq!(render_calls.get(), 1);
    assert_eq!(present_calls.get(), 1);
    assert!(lifecycle.recovery_requested());
    assert!(matches!(
        lifecycle.close_window(window),
        LifecycleWindowCloseOutcome::Rejected {
            window: rejected,
            ..
        } if rejected == window
    ));
    assert_eq!(lifecycle.window_for_platform(platform_window), None);
}
