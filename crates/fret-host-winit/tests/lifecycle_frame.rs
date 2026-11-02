mod support;

#[path = "lifecycle_frame/backend_health.rs"]
mod backend_health;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use fret_core::{
    AppWindowId, Event, MouseButton, Point, PointerEvent, PointerId, PointerType, Px, Rect, Size,
    TimerToken,
};
use fret_host_winit::{
    NativeFramePhase, NativeLifecycleFrameDriver, NativeLifecycleFrameFailure, NativeLifecyclePort,
};
use fret_render::SurfaceMetrics;
use fret_runtime::lifecycle::{
    ApplicationLifecycle, ApplicationLifecycleBootstrap, LifecycleApplicationStartupOutcome,
    LifecycleFinalExitOutcome, LifecycleInitialApplicationResources,
    LifecycleInitialWindowBatchOpenOutcome, LifecycleInitialWindowRequest, LifecyclePortError,
    LifecycleWindowCloseOutcome, LifecycleWindowId, LifecycleWindowPresentOutcome,
    LifecycleWindowRenderOutcome, LifecycleWindowRequest,
};
use fret_runtime::platform_completion::{PlatformCompletion, PlatformCompletionPayload};
use fret_runtime::resource::ScopeKey;
use fret_runtime::{Application, TextFontStackKey};
use fret_ui::action::ActivateReason;
use fret_ui::authoring::{ElementNode, pressable};
use fret_ui::element::{
    ContainerProps, ElementKind, LayoutStyle, Length, PressableProps, SizeStyle, TextProps,
};
use fret_ui::environment::TEXT_FONT_STACK;
use fret_ui::publication::InitialWindowUiBatchMember;
use fret_ui::{ActionFailure, ActivateOutcome, IntoElement, ParentElement, View, ViewCx};

use support::{FrameMode, MockBackend};

struct RootView;

impl View for RootView {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        TextProps::new("native lifecycle frame")
    }
}

struct EnvironmentUpdatingView {
    activations: Rc<Cell<usize>>,
    environment_values: Rc<RefCell<Vec<u64>>>,
    renders: Rc<Cell<usize>>,
}

impl View for EnvironmentUpdatingView {
    fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        self.renders.set(self.renders.get() + 1);
        pressable(PressableProps {
            layout: LayoutStyle {
                size: SizeStyle {
                    width: Length::Px(Px(120.0)),
                    height: Length::Px(Px(48.0)),
                    ..Default::default()
                },
                ..Default::default()
            },
            ..Default::default()
        })
        .on_activate(cx.listener(|view, reason, cx| {
            assert_eq!(reason, ActivateReason::Pointer);
            let next = cx
                .update_resource(TEXT_FONT_STACK, |key| {
                    key.0 += 1;
                    key.0
                })
                .map_err(ActionFailure::from_resource_error)?;
            view.activations.set(view.activations.get() + 1);
            view.environment_values.borrow_mut().push(next);
            Ok(ActivateOutcome::none())
        }))
        .child(TextProps::new("update native environment"))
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
    open_lifecycle_with_root(platform_window, backend, RootView)
}

fn open_lifecycle_with_root<V: View>(
    platform_window: AppWindowId,
    backend: MockBackend,
    root_view: V,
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
        vec![LifecycleInitialWindowRequest::new(request, root_view)],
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
fn lifecycle_frame_submits_the_complete_ui_manifest_without_a_diagnostic_scene() {
    let backend = MockBackend::new(0);
    let manifests = Rc::clone(&backend.chunk_manifests);
    let original_capacity = Rc::clone(&backend.last_manifest_capacity);
    let (mut lifecycle, window) = open_lifecycle_with_backend(AppWindowId::default(), backend);
    let mut frames = NativeLifecycleFrameDriver::default();
    frames.set_frame_timings_enabled(true);
    frames.drive_window(&mut lifecycle, window).unwrap();

    let observed = manifests.borrow();
    assert_eq!(
        observed.len(),
        1,
        "native frames must consume the UI manifest"
    );
    let manifest = &observed[0];
    assert_eq!(manifest.len(), 1);
    let entry = &manifest.entries()[0];
    assert_eq!(entry.order_index(), 0);
    assert_eq!(entry.scene_origin(), Point::new(Px(0.0), Px(0.0)));
    assert_eq!(
        entry.local_bounds(),
        Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(640.0), Px(480.0))
        )
    );
    assert!(
        entry
            .chunk()
            .closure()
            .scope_unsupported_reasons()
            .is_empty()
    );
    assert_eq!(
        entry.chunk().text_blob_ids().len(),
        1,
        "the root Text is included"
    );
    assert_eq!(
        entry
            .chunk()
            .ops()
            .iter()
            .filter(|op| matches!(op, fret_core::SceneOp::Text { .. }))
            .count(),
        1
    );
    let costs = frames.last_ui_frame_costs().unwrap();
    assert_eq!(costs.scene_assembly.operation.calls, 1);
    assert_eq!(costs.scene_assembly.operation.failures, 0);
    assert_eq!(costs.scene_assembly.entries, 1);
    assert_eq!(costs.scene_assembly.ops, manifest.ops_len() as u64);
    assert_eq!(costs.scene_assembly.text_blob_references, 1);
    let payload = (std::mem::size_of_val(entry.chunk().ops())
        + std::mem::size_of_val(entry.chunk().text_blob_ids())) as u64;
    assert_eq!(costs.scene_assembly.logical_payload_bytes, payload);
    let recorded = entry.chunk().recorded_buffer_capacities();
    assert_eq!(
        costs.scene_assembly.arc_slice_payload_bytes,
        if recorded.is_some() { 0 } else { payload }
    );
    assert_eq!(
        costs.scene_assembly.recorded_entries,
        u64::from(recorded.is_some())
    );
    assert_eq!(
        costs.scene_assembly.slice_entries,
        u64::from(recorded.is_none())
    );
    assert_eq!(
        costs.scene_assembly.manifest_entry_capacity,
        original_capacity.get().expect("capacity before mock clone") as u64
    );
    assert_eq!(
        costs.scene_assembly.manifest_entry_capacity_bytes,
        (original_capacity.get().unwrap()
            * std::mem::size_of::<fret_core::SceneChunkManifestEntry>()) as u64
    );
    assert_eq!(
        costs.scene_assembly.scene_chunk_size_bytes,
        std::mem::size_of::<fret_core::SceneChunk>() as u64
    );
    drop(observed);

    assert!(matches!(
        lifecycle.close_window(window),
        LifecycleWindowCloseOutcome::Closed { .. }
    ));
    let mut exit = lifecycle.begin_final_exit();
    assert!(matches!(exit.poll(), LifecycleFinalExitOutcome::Exited));
}

fn painted_container(color: fret_core::Color, width: f32, height: f32) -> ElementNode {
    ElementNode::new(ElementKind::Container(ContainerProps {
        background: Some(color),
        layout: LayoutStyle {
            size: SizeStyle {
                width: Length::Px(Px(width)),
                height: Length::Px(Px(height)),
                ..Default::default()
            },
            ..Default::default()
        },
        ..Default::default()
    }))
}

struct CompleteWindowView;

impl View for CompleteWindowView {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        use fret_core::Color;
        fret_ui::authoring::overlay::publication_overlay(
            true,
            painted_container(Color::from_srgb_hex_rgb(0xff0000), 640.0, 480.0).child(
                painted_container(Color::from_srgb_hex_rgb(0x0000ff), 160.0, 40.0)
                    .child(TextProps::new("base child")),
            ),
            painted_container(Color::from_srgb_hex_rgb(0x00ff00), 640.0, 480.0),
            painted_container(Color::from_srgb_hex_rgb(0xffff00), 240.0, 120.0)
                .child(TextProps::new("overlay content")),
        )
    }
}

#[test]
fn lifecycle_manifest_keeps_chrome_child_backdrop_and_overlay_paint_order() {
    use fret_core::Color;
    use fret_core::scene::Paint;
    let backend = MockBackend::new(0);
    let manifests = Rc::clone(&backend.chunk_manifests);
    let (mut lifecycle, window) =
        open_lifecycle_with_root(AppWindowId::default(), backend, CompleteWindowView);
    NativeLifecycleFrameDriver::default()
        .drive_window(&mut lifecycle, window)
        .unwrap();
    let observed = manifests.borrow();
    assert_eq!(observed.len(), 1);
    let manifest = &observed[0];
    assert_eq!(manifest.len(), 1);
    let chunk = manifest.entries()[0].chunk();
    assert!(chunk.closure().scope_unsupported_reasons().is_empty());
    let paints: Vec<_> = chunk
        .ops()
        .iter()
        .filter_map(|op| match op {
            fret_core::SceneOp::Quad { background, .. } => Some(match background.paint {
                Paint::Solid(color) if color == Color::from_srgb_hex_rgb(0xff0000) => "chrome",
                Paint::Solid(color) if color == Color::from_srgb_hex_rgb(0x0000ff) => "child",
                Paint::Solid(color) if color == Color::from_srgb_hex_rgb(0x00ff00) => "backdrop",
                Paint::Solid(color) if color == Color::from_srgb_hex_rgb(0xffff00) => "overlay",
                _ => panic!("unexpected painted chrome"),
            }),
            fret_core::SceneOp::Text { .. } => Some("text"),
            _ => None,
        })
        .collect();
    assert_eq!(
        paints,
        ["chrome", "child", "text", "backdrop", "overlay", "text"]
    );
    assert_eq!(chunk.text_blob_ids().len(), 2);
    drop(observed);
    assert!(matches!(
        lifecycle.close_window(window),
        LifecycleWindowCloseOutcome::Closed { .. }
    ));
    let mut exit = lifecycle.begin_final_exit();
    assert!(matches!(exit.poll(), LifecycleFinalExitOutcome::Exited));
}

#[test]
fn lifecycle_frame_dispatches_two_environment_mutations_before_republication() {
    let platform_window = AppWindowId::default();
    let backend = MockBackend::new(0);
    let render_calls = Rc::clone(&backend.render_calls);
    let present_calls = Rc::clone(&backend.present_calls);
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
    let mut bootstrap = ApplicationLifecycleBootstrap::new(port);
    let mut resources = LifecycleInitialApplicationResources::default();
    resources.push(TEXT_FONT_STACK, TextFontStackKey(7));
    assert!(matches!(
        bootstrap.install_application_resources_and_extensions(resources, Vec::new()),
        LifecycleApplicationStartupOutcome::Installed { change: None }
    ));
    let mut lifecycle = bootstrap
        .attach_ui()
        .unwrap_or_else(|_| panic!("UI authority attaches once"));
    let activations = Rc::new(Cell::new(0));
    let environment_values = Rc::new(RefCell::new(Vec::new()));
    let renders = Rc::new(Cell::new(0));
    let bounds = Rect::new(
        Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(640.0), Px(480.0)),
    );
    let request = LifecycleWindowRequest::new(
        platform_window,
        ScopeKey::from_u128(0x13_21),
        "native lifecycle environment input",
        None,
    );
    let outcome = lifecycle.open_initial_window_batch(
        vec![LifecycleInitialWindowRequest::new(
            request,
            EnvironmentUpdatingView {
                activations: Rc::clone(&activations),
                environment_values: Rc::clone(&environment_values),
                renders: Rc::clone(&renders),
            },
        )],
        |cx| {
            let window = cx.window(0).expect("staged Window");
            let root = cx.take_root(0).expect("staged root");
            let members = vec![InitialWindowUiBatchMember::new(
                window.platform_window(),
                bounds,
                "native-lifecycle-environment-input",
                root,
            )];
            let (port, authorization) = cx
                .take_port_and_ui_authorization()
                .expect("one exact UI authorization");
            port.ui_mut()
                .publish_initial_window_batch(authorization, members)
                .into_lifecycle_outcome(|_| LifecyclePortError::new(0x13_74))
        },
    );
    let window = match outcome {
        LifecycleInitialWindowBatchOpenOutcome::Committed { windows } => windows[0],
        _ => panic!("the environment-backed initial Window must commit"),
    };
    let mut frames = NativeLifecycleFrameDriver::default();
    frames.set_frame_timings_enabled(true);

    let startup = frames
        .drive_window(&mut lifecycle, window)
        .expect("startup must finish native layout, paint, render, and present");
    assert!(!startup.report().input_progress());
    assert!(startup.report().render_progress());
    assert!(startup.report().present_progress());
    let startup_costs = frames.last_ui_frame_costs().expect("startup UI costs");
    assert_eq!(startup_costs.layout.calls, 1);
    assert_eq!(startup_costs.paint.calls, 1);
    assert_eq!(startup_costs.layout.failures, 0);
    assert_eq!(startup_costs.paint.failures, 0);
    assert_eq!(render_calls.get(), 1);
    assert_eq!(present_calls.get(), 1);
    assert_eq!(activations.get(), 0);
    assert_eq!(frames.pending_input_count(window), 0);
    assert!(!lifecycle.recovery_requested());
    let startup_renders = renders.get();
    assert!(startup_renders > 0);

    // All four events belong to one input phase. The first Up changes the environment before
    // the second Down/Up, while publication and strict layout/paint follow the drained batch.
    let position = Point::new(Px(24.0), Px(24.0));
    for click_count in [1, 2] {
        frames.enqueue_window_event(
            window,
            Event::Pointer(PointerEvent::Down {
                position,
                button: MouseButton::Left,
                modifiers: Default::default(),
                click_count,
                pointer_id: PointerId(1),
                pointer_type: PointerType::Mouse,
            }),
        );
        frames.enqueue_window_event(
            window,
            Event::Pointer(PointerEvent::Up {
                position,
                button: MouseButton::Left,
                modifiers: Default::default(),
                is_click: true,
                click_count,
                pointer_id: PointerId(1),
                pointer_type: PointerType::Mouse,
            }),
        );
    }
    assert_eq!(frames.pending_input_count(window), 4);

    let input = frames
        .drive_window(&mut lifecycle, window)
        .expect("the whole input batch must dispatch before the new environment is published");
    assert_eq!(input.frame_sequence(), startup.frame_sequence() + 1);
    assert!(input.report().input_progress());
    assert!(input.report().publication_progress());
    assert!(input.report().render_progress());
    assert!(input.report().present_progress());
    assert_eq!(activations.get(), 2);
    assert_eq!(&*environment_values.borrow(), &[8, 9]);
    assert_eq!(frames.pending_input_count(window), 0);
    assert!(!input.needs_redraw());
    assert_eq!(renders.get(), startup_renders + 1);
    assert_eq!(render_calls.get(), 2);
    assert_eq!(present_calls.get(), 2);
    assert!(!lifecycle.recovery_requested());
    let input_costs = frames.last_ui_frame_costs().expect("input UI costs");
    assert_eq!(input_costs.dispatch.calls, 4);
    assert_eq!(input_costs.dispatch.failures, 0);
    assert_eq!(input_costs.publication.calls, 1);
    assert_eq!(input_costs.publication.failures, 0);
    assert_eq!(input_costs.layout.calls, 1);
    assert_eq!(input_costs.layout.failures, 0);
    assert_eq!(input_costs.paint.calls, 1);
    assert_eq!(input_costs.paint.failures, 0);

    assert!(matches!(
        lifecycle.close_window(window),
        LifecycleWindowCloseOutcome::Closed { .. }
    ));
    assert_eq!(lifecycle.window_for_platform(platform_window), None);
    assert!(!lifecycle.recovery_requested());
    let mut exit = lifecycle.begin_final_exit();
    for _ in 0..32 {
        match exit.poll() {
            LifecycleFinalExitOutcome::Pending { first_failure, .. } => {
                assert!(first_failure.is_none());
            }
            LifecycleFinalExitOutcome::Exited => {
                assert_eq!(activations.get(), 2);
                assert_eq!(&*environment_values.borrow(), &[8, 9]);
                return;
            }
            _ => panic!("explicit final exit must complete without recovery"),
        }
    }
    panic!("explicit final exit did not complete");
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
fn occluded_lifecycle_frame_parks_without_presentation_or_timer_reacquire_and_can_close() {
    let backend = MockBackend::new(0);
    backend.render_occluded.set(true);
    let occluded = backend.render_occluded.clone();
    let renders = backend.render_calls.clone();
    let presents = backend.present_calls.clone();
    let discards = backend.discard_calls.clone();
    let (mut lifecycle, window) = open_lifecycle_with_backend(AppWindowId::default(), backend);
    let publication = lifecycle.current_window_publication(window);
    let mut frames = NativeLifecycleFrameDriver::default();
    let first = frames
        .drive_window(&mut lifecycle, window)
        .expect("occlusion is not failure");
    assert!(!first.report().render_progress() && !first.report().present_progress());
    assert!(!first.needs_redraw() && !first.needs_poll());
    assert_eq!(renders.get(), 1);
    assert_eq!(presents.get(), 0);
    assert_eq!(discards.get(), 0);
    assert!(!lifecycle.recovery_requested());
    assert_eq!(lifecycle.current_window_publication(window), publication);

    occluded.set(false);
    let second = frames
        .drive_window(&mut lifecycle, window)
        .expect("parked maintenance completes");
    let third = frames
        .drive_window(&mut lifecycle, window)
        .expect("another host turn grants no visibility");
    assert_eq!(second.frame_sequence(), third.frame_sequence());
    assert_eq!(renders.get(), 1);
    assert_eq!(presents.get(), 0);
    assert!(!third.report().render_progress() && !third.report().present_progress());
    assert!(!third.needs_redraw() && !third.needs_poll());
    assert!(matches!(
        lifecycle.close_window(window),
        LifecycleWindowCloseOutcome::Closed { .. }
    ));
    let mut exit = lifecycle.begin_final_exit();
    assert!(matches!(exit.poll(), LifecycleFinalExitOutcome::Exited));
}

#[test]
fn fatal_backend_health_still_requests_recovery_while_drawable_is_parked() {
    let backend = MockBackend::new(0);
    backend.render_occluded.set(true);
    let health = backend.health_mode.clone();
    let renders = backend.render_calls.clone();
    let presents = backend.present_calls.clone();
    let (mut lifecycle, window) = open_lifecycle_with_backend(AppWindowId::default(), backend);
    let mut frames = NativeLifecycleFrameDriver::default();
    frames
        .drive_window(&mut lifecycle, window)
        .expect("initial explicit occlusion");
    health.set(FrameMode::Fatal);
    let error = frames
        .drive_window(&mut lifecycle, window)
        .expect_err("parking must not hide device health");
    assert_eq!(
        *error.source(),
        NativeLifecycleFrameFailure::RecoveryRequired
    );
    assert!(lifecycle.recovery_requested());
    assert_eq!(renders.get(), 1);
    assert_eq!(presents.get(), 0);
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
