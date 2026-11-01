//! Real managed Send Tasks through the same authored lifecycle and frame driver.
//! The injected and required-GPU runs share one fixed action/cancellation sequence.

use std::sync::Arc;
use std::task::{Context, Wake, Waker};
use std::time::{Duration, Instant};

use fret_core::{
    Corners, DrawOrder, Edges, SceneChunkManifest, SceneChunkManifestEntry, SceneRecording,
    TextConstraints, TextInput, TextLineHeightPolicy, TextService, TextStyle, Transform2D,
};
use fret_executor::TokioSpawner;
use fret_render_wgpu::Renderer;
use fret_runtime::lifecycle::{ApplicationLifecycle, LifecycleWindowId};

use super::*;
use crate::managed_validation_execution::ProbeDispatcher;
use crate::workload::managed_validation::{ManagedValidation, Signals, Status};
use crate::workload::{WorkloadSignals, cpu_tests::HeadlessBackend};

const VALIDATION_SIZE: (u32, u32) = (640, 480);
const WAIT_LIMIT: Duration = Duration::from_secs(5);

struct LiteralFrame {
    status: &'static str,
    marker: u32,
    workbench: bool,
    panel: Option<&'static str>,
}

// Fixed contract values: no View, publication inspection, Signals or actual frame supplies these.
const LITERALS: [LiteralFrame; 7] = [
    LiteralFrame {
        status: "Validation: Idle",
        marker: 0x334155,
        workbench: false,
        panel: None,
    },
    LiteralFrame {
        status: "Validation: Idle",
        marker: 0x334155,
        workbench: true,
        panel: None,
    },
    LiteralFrame {
        status: "Validation: Idle",
        marker: 0x334155,
        workbench: true,
        panel: Some("Local panel revision 0 / scene 0"),
    },
    LiteralFrame {
        status: "Validation: Idle",
        marker: 0x334155,
        workbench: true,
        panel: Some("Local panel revision 1 / scene 0"),
    },
    LiteralFrame {
        status: "Validation: Pending",
        marker: 0xc49a36,
        workbench: true,
        panel: Some("Local panel revision 1 / scene 0"),
    },
    LiteralFrame {
        status: "Validation: Cancelled",
        marker: 0xc56363,
        workbench: true,
        panel: Some("Local panel revision 1 / scene 0"),
    },
    LiteralFrame {
        status: "Validation: Valid 7",
        marker: 0x3dbb99,
        workbench: true,
        panel: Some("Local panel revision 1 / scene 0"),
    },
];

fn literal_quad(scene: &mut SceneRecording, y: f32, height: f32, srgb: u32) {
    scene.push(SceneOp::Quad {
        order: DrawOrder(0),
        rect: Rect::new(Point::new(Px(0.0), Px(y)), Size::new(Px(640.0), Px(height))),
        background: Color::from_srgb_hex_rgb(srgb).into(),
        border: Edges::all(Px(0.0)),
        border_paint: Color::TRANSPARENT.into(),
        corner_radii: Corners::all(Px(0.0)),
    });
}

fn literal_style() -> TextStyle {
    // Theme's ordinary text default, without copying a resolved style from the authored frame.
    TextStyle {
        size: Px(13.0),
        line_height: Some(Px(16.0)),
        line_height_policy: TextLineHeightPolicy::FixedFromStyle,
        ..Default::default()
    }
}

fn literal_label(
    renderer: &mut Renderer,
    scene: &mut SceneRecording,
    owned: &mut Vec<TextBlobId>,
    label: &str,
    origin: (f32, f32),
    srgb: u32,
) -> f32 {
    let input = TextInput::plain(label, literal_style());
    // ADR 0251 D4 allocates unconstrained Auto/Word text to ceil(natural width) at 1x.
    let width = renderer
        .measure(&input, TextConstraints::default())
        .size
        .width
        .0
        .ceil();
    assert!(width > 0.0 && origin.0 + width < 640.0);
    let (blob, metrics) = renderer.prepare(
        &input,
        TextConstraints {
            max_width: Some(Px(width)),
            ..Default::default()
        },
    );
    assert_eq!(
        metrics.size.height.0, 16.0,
        "literal label must occupy one natural line",
    );
    assert!(metrics.size.width.0 <= width);
    assert!(metrics.baseline.0 > 0.0 && metrics.baseline.0 <= 16.0);
    owned.push(blob);
    scene.push(SceneOp::PushClipRect {
        rect: Rect::new(
            Point::new(Px(origin.0), Px(origin.1)),
            Size::new(Px(width), Px(16.0)),
        ),
    });
    scene.push(SceneOp::PushTransform {
        transform: Transform2D::translation(Point::new(Px(origin.0), Px(origin.1))),
    });
    scene.push(SceneOp::Text {
        order: DrawOrder(0),
        origin: Point::new(Px(0.0), metrics.baseline),
        text: blob,
        paint: Color::from_srgb_hex_rgb(srgb).into(),
        outline: None,
        shadow: None,
    });
    scene.push(SceneOp::PopTransform);
    scene.push(SceneOp::PopClip);
    width
}

fn literal_frames(context: &WgpuContext) -> Vec<Vec<u8>> {
    // This renderer shares pinned fonts/shaping, but never authors a View or reads its output.
    // Common renderer/font defects still need an external golden; this is no native/cost proof.
    let mut renderer = Renderer::new(&context.adapter, &context.device);
    crate::font_environment::configure(&mut renderer).expect("fixed independent validation fonts");
    renderer.set_perf_enabled(true);
    let bounds = Rect::new(Point::default(), Size::new(Px(640.0), Px(480.0)));
    let mut frames = Vec::new();
    for (index, literal) in LITERALS.iter().enumerate() {
        renderer.begin_text_diagnostics_frame();
        let mut scene = SceneRecording::default();
        let mut owned = Vec::new();
        literal_quad(&mut scene, 0.0, 480.0, 0x171b24);
        literal_quad(&mut scene, 120.0, 40.0, literal.marker);
        literal_label(
            &mut renderer,
            &mut scene,
            &mut owned,
            literal.status,
            (0.0, 120.0),
            0xffffff,
        );
        if literal.workbench {
            literal_label(
                &mut renderer,
                &mut scene,
                &mut owned,
                "Fret vNext — scene revision 0",
                (0.0, 160.0),
                0x3dbb99,
            );
            let rows_top = if let Some(panel) = literal.panel {
                literal_label(
                    &mut renderer,
                    &mut scene,
                    &mut owned,
                    panel,
                    (0.0, 200.0),
                    0x3dbb99,
                );
                240.0
            } else {
                200.0
            };
            for row in 0_usize..32 {
                let top = rows_top + row as f32 * 22.0;
                if top >= 480.0 {
                    break;
                }
                literal_quad(
                    &mut scene,
                    top,
                    22.0,
                    if row.is_multiple_of(2) {
                        0x222936
                    } else {
                        0x293140
                    },
                );
                // Container's overlay Grid leaves its auto-height Row at 16px, top-aligned.
                // There is no SpaceBetween or 3px vertical centering in this ordinary workload.
                let bullet_width = literal_label(
                    &mut renderer,
                    &mut scene,
                    &mut owned,
                    "●",
                    (0.0, top),
                    0x3dbb99,
                );
                literal_label(
                    &mut renderer,
                    &mut scene,
                    &mut owned,
                    &format!("Retained row {row:05} — scene 0"),
                    (bullet_width, top),
                    0x3dbb99,
                );
            }
        }
        let mut manifest = SceneChunkManifest::default();
        manifest.push(SceneChunkManifestEntry::new(
            scene.into(),
            bounds,
            Point::default(),
        ));
        let surface = texture(&context.device, SurfaceMetrics::initial(640, 480));
        let view = surface.create_view(&Default::default());
        let validation = context
            .device
            .push_error_scope(wgpu::ErrorFilter::Validation);
        let commands = renderer.render_scene(
            &context.device,
            &context.queue,
            RenderSceneParams {
                format: FORMAT,
                target_view: &view,
                source: RenderSceneSourceSelection::chunk_manifest(&manifest, None),
                clear: fret_render_wgpu::ClearColor(wgpu::Color {
                    r: f64::from(0.08_f32),
                    g: f64::from(0.09_f32),
                    b: f64::from(0.10_f32),
                    a: 1.0,
                }),
                scale_factor: 1.0,
                viewport_size: VALIDATION_SIZE,
            },
        );
        let perf = renderer
            .take_last_frame_perf_snapshot()
            .expect("literal validation work");
        assert_eq!(perf.render_scene_source_chunk_manifest_frames, 1);
        assert_eq!(perf.render_scene_source_flat_compat_frames, 0);
        assert!(perf.text_draw_calls > 0);
        assert_eq!(perf.text_scene_resource_missing_glyph_resources, 0);
        frames.push(submit_readback(context, &surface, commands, validation));
        drop(manifest);
        for blob in owned {
            renderer.release(blob);
        }
        let text = renderer.text_diagnostics_snapshot(FrameId(index as u64 + 1));
        assert_eq!(text.frame_missing_glyphs, 0);
        assert_eq!(text.blobs_live, 0);
    }
    frames
}

fn assert_literal_region(frame: &PixelFrame, expected: &[u8], band: [u32; 4], reason: &str) {
    let [left, top, right, bottom] = band;
    assert_eq!(frame.rgba.len(), (640 * 480 * 4) as usize);
    assert_eq!(expected.len(), frame.rgba.len());
    assert!(left < right && top < bottom && right <= 640 && bottom <= 480);
    for y in top..bottom {
        for x in left..right {
            let offset = ((y * 640 + x) * 4) as usize;
            assert_eq!(
                &frame.rgba[offset..offset + 4],
                &expected[offset..offset + 4],
                "frame {} {reason}: literal pixel ({x},{y})",
                frame.sequence,
            );
        }
    }
}

struct MainWake(std::thread::Thread);

impl Wake for MainWake {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        self.0.unpark();
    }
}

struct Journey<B: RenderBackend> {
    lifecycle: ApplicationLifecycle<NativeLifecyclePort<B>>,
    driver: NativeLifecycleFrameDriver,
    window: LifecycleWindowId,
    signals: Rc<Signals>,
    workbench: Rc<WorkloadSignals>,
    dispatcher: Arc<ProbeDispatcher>,
    spawner: Arc<TokioSpawner>,
}

impl<B: RenderBackend + 'static> Journey<B> {
    fn drive(&mut self, y: Option<f32>, expected: Status, panel: Option<&str>) {
        self.dispatcher.drain_main();
        if let Some(y) = y {
            let position = Point::new(Px(20.0), Px(y));
            for event in [
                PointerEvent::Down {
                    pointer_id: PointerId(17),
                    position,
                    button: MouseButton::Left,
                    modifiers: Default::default(),
                    click_count: 1,
                    pointer_type: PointerType::Mouse,
                },
                PointerEvent::Up {
                    pointer_id: PointerId(17),
                    position,
                    button: MouseButton::Left,
                    modifiers: Default::default(),
                    is_click: true,
                    click_count: 1,
                    pointer_type: PointerType::Mouse,
                },
            ] {
                self.driver
                    .enqueue_window_event(self.window, Event::Pointer(event));
            }
        }
        let frame = self
            .driver
            .drive_window(&mut self.lifecycle, self.window)
            .expect("managed validation must publish and present through the real frame driver");
        assert!(frame.report().render_progress());
        assert!(frame.report().present_progress());
        if y.is_some() {
            assert!(frame.report().input_progress());
        }
        assert_eq!(self.driver.pending_input_count(self.window), 0);
        assert_eq!(self.signals.snapshot().status, expected);
        self.assert_publication(expected, panel);
    }

    fn assert_publication(&mut self, expected: Status, expected_panel: Option<&str>) {
        let head = self
            .lifecycle
            .current_window_publication(self.window)
            .unwrap();
        let elements = self
            .lifecycle
            .with_window_target(self.window, |port, _| {
                port.ui_mut().publication_elements(head, true)
            })
            .unwrap()
            .expect("current managed validation publication");
        let inspection = elements.inspection().expect("explicit complete inspection");
        let mut pending = inspection.roots().to_vec();
        let mut status = None;
        let mut panel = None;
        let mut rows = 0;
        while let Some(id) = pending.pop() {
            let node = inspection.node(id).expect("every attached child exists");
            assert!(node.actual_tree_matches());
            assert!(node.is_attached());
            if node.test_id() == Some("probe.validation.status") {
                assert!(status.is_none(), "one current status label");
                status = node.text();
            }
            if let Some(label) = node
                .text()
                .filter(|label| label.starts_with("Local panel revision "))
            {
                assert!(panel.is_none(), "one current LocalPanel label");
                panel = Some(label);
            }
            if node
                .text()
                .is_some_and(|text| text.starts_with("Retained row "))
            {
                rows += 1;
            }
            pending.extend_from_slice(node.children());
        }
        let label = match expected {
            Status::Idle => "Validation: Idle",
            Status::Pending => "Validation: Pending",
            Status::Cancelled => "Validation: Cancelled",
            Status::Valid(7) => "Validation: Valid 7",
            Status::Valid(_) => panic!("the frozen input is seven characters"),
        };
        assert_eq!(status, Some(label));
        assert_eq!(panel, expected_panel, "independent LocalPanel publication");
        if self.workbench.root_renders.get() > 0 {
            assert_eq!(rows, 32, "the connected dense Workbench remains mounted");
        }
    }

    fn settle(&mut self, predicate: impl Fn(&Signals) -> bool) {
        let deadline = Instant::now() + WAIT_LIMIT;
        loop {
            self.dispatcher.drain_main();
            self.dispatcher.take_wake();
            let progress = self.lifecycle.poll_async_work();
            assert_ne!(
                progress.state(),
                fret_runtime::AsyncWorkState::RestartRequired
            );
            self.spawner.reap_finished();
            if predicate(&self.signals) {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "managed progress deadline: {:?}",
                self.signals.snapshot()
            );
            std::thread::park_timeout(Duration::from_millis(5));
        }
    }
}

fn run<B: RenderBackend + 'static>(
    backend: B,
    target: impl std::any::Any,
    mut observe_frame: impl FnMut(&str, Status),
) {
    // One actual worker runs the existing opaque driver; this fixture does not poll futures itself.
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .build()
        .expect("one bounded validation worker");
    let waker = Waker::from(Arc::new(MainWake(std::thread::current())));
    let dispatcher = ProbeDispatcher::new(runtime.handle().clone(), waker.clone());
    let spawner = Arc::new(TokioSpawner::new(runtime.handle().clone()));
    let signals = Rc::new(Signals::default());
    let workbench = Rc::new(WorkloadSignals::default());
    let id = AppWindowId::default();
    let mut port = NativeLifecyclePort::new();
    port.register_opaque(id, target, SurfaceMetrics::initial(640, 480), backend)
        .unwrap_or_else(|_| panic!("register validation target"));
    port.bind_registered_target(id)
        .unwrap_or_else(|_| panic!("bind validation target"));
    let mut lifecycle = ApplicationLifecycleBootstrap::new_with_execution_ports(
        port,
        dispatcher.clone(),
        spawner.clone(),
    )
    .attach_ui()
    .unwrap_or_else(|_| panic!("attach managed validation UI"));
    let opened = lifecycle.open_initial_window_batch(
        vec![LifecycleInitialWindowRequest::new(
            LifecycleWindowRequest::new(
                id,
                ScopeKey::from_u128(0x26_a510),
                "managed validation",
                None,
            ),
            ManagedValidation::new(Rc::clone(&signals), Rc::clone(&workbench)),
        )],
        |cx| {
            let window = cx.window(0).unwrap();
            let root = cx.take_root(0).unwrap();
            let (port, authorization) = cx.take_port_and_ui_authorization().unwrap();
            port.ui_mut()
                .publish_initial_window_batch(
                    authorization,
                    vec![InitialWindowUiBatchMember::new(
                        window.platform_window(),
                        Rect::new(Point::default(), Size::new(Px(640.0), Px(480.0))),
                        "managed-validation",
                        root,
                    )],
                )
                .into_lifecycle_outcome(|_| LifecyclePortError::new(0x26_a510))
        },
    );
    let window = match opened {
        LifecycleInitialWindowBatchOpenOutcome::Committed { windows } => windows[0],
        _ => panic!("managed validation initial publication must commit"),
    };
    let mut journey = Journey {
        lifecycle,
        driver: NativeLifecycleFrameDriver::default(),
        window,
        signals: Rc::clone(&signals),
        workbench: Rc::clone(&workbench),
        dispatcher: Arc::clone(&dispatcher),
        spawner: Arc::clone(&spawner),
    };
    journey.drive(None, Status::Idle, None);
    observe_frame("startup", Status::Idle);
    journey.drive(Some(20.0), Status::Idle, None);
    observe_frame("create-workbench", Status::Idle);
    journey.drive(
        Some(180.0),
        Status::Idle,
        Some("Local panel revision 0 / scene 0"),
    );
    observe_frame("create-local-panel", Status::Idle);
    journey.drive(
        Some(220.0),
        Status::Idle,
        Some("Local panel revision 1 / scene 0"),
    );
    assert_eq!(workbench.local_updates.get(), 1);
    observe_frame("independent-local-edit", Status::Idle);
    let dense_renders = workbench.root_renders.get();

    journey.drive(
        Some(60.0),
        Status::Pending,
        Some("Local panel revision 1 / scene 0"),
    );
    journey.settle(|s| s.snapshot().future_started == 1);
    assert_eq!(signals.snapshot().callbacks, 0);
    observe_frame("start-one", Status::Pending);
    journey.drive(
        Some(60.0),
        Status::Pending,
        Some("Local panel revision 1 / scene 0"),
    );
    journey.settle(|s| s.snapshot().future_started == 2 && s.snapshot().future_dropped == 1);
    assert_eq!(signals.snapshot().superseded, 1);
    observe_frame("supersede-one", Status::Pending);
    journey.drive(
        Some(100.0),
        Status::Cancelled,
        Some("Local panel revision 1 / scene 0"),
    );
    journey.settle(|s| s.snapshot().future_dropped == 2);
    assert!(signals.release_gate(1));
    assert!(signals.release_gate(0));
    journey.settle(|_| spawner.retained_driver_count() == 0);
    assert_eq!(signals.snapshot().callbacks, 0);
    assert_eq!(signals.snapshot().future_computed, 0);
    observe_frame("cancel-two", Status::Cancelled);

    journey.drive(
        Some(60.0),
        Status::Pending,
        Some("Local panel revision 1 / scene 0"),
    );
    journey.settle(|s| s.snapshot().future_started == 3);
    observe_frame("start-three", Status::Pending);
    assert!(signals.release_gate(2));
    journey.settle(|s| s.snapshot().accepted_callbacks == 1);
    journey.drive(
        None,
        Status::Valid(7),
        Some("Local panel revision 1 / scene 0"),
    );
    assert_eq!(signals.snapshot().callbacks, 1);
    assert_eq!(signals.snapshot().stale_callbacks, 0);
    assert_eq!(
        signals.callback_thread.get(),
        Some(std::thread::current().id())
    );
    assert_eq!(signals.snapshot().future_computed, 1);
    assert_eq!(workbench.root_renders.get(), dense_renders);
    assert_eq!(workbench.local_updates.get(), 1);
    observe_frame("accepted-three", Status::Valid(7));

    journey.drive(
        Some(60.0),
        Status::Pending,
        Some("Local panel revision 1 / scene 0"),
    );
    journey.settle(|s| s.snapshot().future_started == 4);
    observe_frame("close-pending-four", Status::Pending);
    assert_eq!(signals.gate_count(), 4);
    let deadline = Instant::now() + WAIT_LIMIT;
    let mut close = journey.lifecycle.close_window(window);
    loop {
        match close {
            LifecycleWindowCloseOutcome::Closed { .. } => break,
            LifecycleWindowCloseOutcome::Pending { .. } => {
                assert!(
                    Instant::now() < deadline,
                    "pending validation close deadline"
                );
                dispatcher.drain_main();
                let _ = journey.lifecycle.poll_async_work();
                spawner.reap_finished();
                std::thread::park_timeout(Duration::from_millis(5));
                close = journey.lifecycle.poll_window_close(window);
            }
            _ => panic!("managed owner close rejected"),
        }
    }
    // The controls Entity has an App lifetime; Window Closed is only the root's receipt.
    journey.settle(|s| s.snapshot().future_dropped == 4);
    assert!(signals.release_gate(3));
    assert_eq!(signals.snapshot().root_dropped, 1);
    assert_eq!(signals.snapshot().callbacks, 1);
    assert_eq!(signals.snapshot().accepted_callbacks, 1);
    assert_eq!(signals.snapshot().future_dropped, 4);
    let mut exit = journey.lifecycle.begin_final_exit();
    loop {
        match exit.poll() {
            LifecycleFinalExitOutcome::Exited => break,
            LifecycleFinalExitOutcome::Pending { .. } => {
                assert!(Instant::now() < deadline, "managed final exit deadline");
                dispatcher.drain_main();
                std::thread::park_timeout(Duration::from_millis(5));
            }
            _ => panic!("managed final exit did not quiesce"),
        }
    }
    // Runtime owner teardown and executor JoinSet drainage are independent receipts.
    let mut drain = Box::pin(
        spawner
            .begin_close()
            .expect("claim the sole executor drain"),
    );
    loop {
        match std::future::Future::poll(drain.as_mut(), &mut Context::from_waker(&waker)) {
            Poll::Ready(result) => {
                result.expect("all accepted Tokio drivers exited without scheduler failure");
                break;
            }
            Poll::Pending => {
                assert!(Instant::now() < deadline, "Tokio driver drain deadline");
                std::thread::park_timeout(Duration::from_millis(5));
            }
        }
    }
    assert_eq!(spawner.retained_driver_count(), 0);
    dispatcher.close();
    assert!(dispatcher.is_idle());
    assert_eq!(dispatcher.outstanding_background(), 0);
    assert!(!dispatcher.failed());
    let final_state = signals.snapshot();
    assert_eq!(final_state.generation, 4);
    assert_eq!(final_state.starts, 4);
    assert_eq!(final_state.superseded, 1);
    assert_eq!(final_state.cancels, 1);
    assert_eq!(final_state.callbacks, 1);
    assert_eq!(final_state.accepted_callbacks, 1);
    assert_eq!(final_state.stale_callbacks, 0);
    assert_eq!(final_state.future_started, 4);
    assert_eq!(final_state.future_computed, 1);
    assert_eq!(final_state.future_dropped, 4);
    println!(
        "{}",
        serde_json::json!({
            "kind":"managed-validation-complete", "actual_tokio_worker":true,
            "generation":final_state.generation,"starts":final_state.starts,
            "superseded":final_state.superseded,"cancels":final_state.cancels,
            "callbacks":final_state.callbacks,"accepted_callbacks":final_state.accepted_callbacks,
            "cancelled_callbacks":final_state.stale_callbacks,
            "future_started":final_state.future_started,
            "future_computed":final_state.future_computed,
            "future_dropped":final_state.future_dropped,
            "dense_rows":32,"independent_local_updates":workbench.local_updates.get(),
            "window_closed":true,"final_exited":true,"executor_drained":true,
            "os_surface":false,"performance_verdict":false,"full_memory_verdict":false
        })
    );
}

#[test]
fn managed_validation_real_worker_preserves_cancel_result_publication_and_close() {
    run(HeadlessBackend::default(), (), |_, _| {});
}

#[test]
#[ignore = "manual required-M4/Metal managed Task result pixels and completed readback; no OS surface"]
fn managed_validation_real_worker_publishes_visible_gpu_result_and_preserves_dense_workbench() {
    assert_eq!(std::env::var("FRET_TEXT_SYSTEM_FONTS").as_deref(), Ok("0"));
    assert_eq!(
        std::env::var("FRET_TEXT_RELEASED_BLOB_CACHE_ENTRIES").as_deref(),
        Ok("0")
    );
    let context = required_hardware_context();
    let literals = literal_frames(&context);
    // Same-background references must distinguish the edited panel's actual glyph footprint.
    assert_ne!(
        literals[2][(200 * 640 * 4)..(240 * 640 * 4)],
        literals[3][(200 * 640 * 4)..(240 * 640 * 4)],
        "literal LocalPanel revisions zero and one must have different pixels",
    );
    let mut inner = WgpuBackend::from_context(context);
    configure_manifest_fixture_renderer(inner.renderer_mut());
    inner.renderer_mut().set_perf_enabled(true);
    crate::font_environment::configure(inner.renderer_mut()).expect("fixed validation fonts");
    let observed = Rc::new(RefCell::new(Observations::default()));
    let backend = OffscreenBackend {
        inner,
        unrelated_image: None,
        observed: Rc::clone(&observed),
        _renderer_drop_observation: RendererDropObservation(Rc::clone(&observed)),
    };
    let mut dense_baseline = None;
    let mut pending_pixels = None;
    run(
        backend,
        OpaqueTarget(Rc::clone(&observed)),
        |step, status| {
            let observations = observed.borrow();
            let frame = observations
                .frames
                .last()
                .expect("actual completed validation readback");
            assert_eq!(frame.metrics.physical_size(), VALIDATION_SIZE);
            assert!(frame.text_ops > 0);
            assert!(frame.perf.text_draw_calls > 0);
            assert_eq!(frame.perf.text_scene_resource_missing_glyph_resources, 0);
            let reference = match step {
                "startup" => 0,
                "create-workbench" => 1,
                "create-local-panel" => 2,
                "independent-local-edit" => 3,
                "start-one" | "supersede-one" | "start-three" | "close-pending-four" => 4,
                "cancel-two" => 5,
                "accepted-three" => 6,
                _ => panic!("unknown frozen managed-validation step: {step}"),
            };
            let expected = &literals[reference];
            assert!(
                expected[(120 * 640 * 4)..(136 * 640 * 4)]
                    .chunks_exact(4)
                    .any(|pixel| pixel[..3].iter().all(|channel| *channel > 230)),
                "independent status reference needs visible white glyph ink: {step}",
            );
            // Fixed before the first run: exclude only the 2px outer/band edges. No tolerance.
            assert_literal_region(
                frame,
                expected,
                [2, 122, 638, 158],
                "status/result glyphs and marker",
            );
            if LITERALS[reference].workbench {
                assert_literal_region(
                    frame,
                    expected,
                    [2, 162, 638, 198],
                    "unchanged Workbench title",
                );
                if LITERALS[reference].panel.is_some() {
                    assert_literal_region(
                        frame,
                        expected,
                        [2, 202, 638, 238],
                        "independent LocalPanel revision",
                    );
                }
                let rows_top = if LITERALS[reference].panel.is_some() {
                    240
                } else {
                    200
                };
                assert_literal_region(
                    frame,
                    expected,
                    [2, rows_top, 638, 478],
                    "visible literal dense rows",
                );
            }
            let srgb = match status {
                Status::Idle => 0x334155,
                Status::Pending => 0xc49a36,
                Status::Cancelled => 0xc56363,
                Status::Valid(7) => 0x3dbb99,
                _ => unreachable!(),
            };
            global_change::assert_solid(frame, 620, 140, srgb);
            let dense = frame.rgba[(240 * 640 * 4)..].to_vec();
            if step == "independent-local-edit" {
                global_change::assert_solid(frame, 620, 250, 0x222936);
                assert!(
                    dense.chunks_exact(4).any(|pixel| {
                        pixel[1] > 140
                            && pixel[1].saturating_sub(pixel[0]) > 40
                            && pixel[2] > 60
                            && pixel[3] == 255
                    }),
                    "the dense result region must contain actual accent-colored glyph pixels"
                );
                dense_baseline = Some(dense.clone());
            } else if let Some(expected) = &dense_baseline {
                assert_eq!(
                    &dense, expected,
                    "validation must preserve visible dense Workbench pixels: {step}"
                );
            }
            let status_pixels = frame.rgba[(120 * 640 * 4)..(160 * 640 * 4)].to_vec();
            if step == "start-three" {
                pending_pixels = Some(status_pixels);
            } else if step == "accepted-three" {
                assert_ne!(
                    Some(status_pixels),
                    pending_pixels,
                    "accepted result changes visible status output"
                );
            }
            println!(
                "{}",
                serde_json::json!({"kind":"managed-validation-gpu-frame","step":step,"sequence":frame.sequence,"status":format!("{status:?}"),"text_ops":frame.text_ops,"completed_rgba_bytes":frame.rgba.len()})
            );
        },
    );
    let observed = observed.borrow();
    assert_eq!(observed.frames.len(), 10);
    assert_eq!(observed.render_calls, 10);
    assert_eq!(observed.release_acknowledged, 1);
    assert_eq!(observed.targets_dropped, 1);
    assert_eq!(observed.renderers_dropped, 1);
    assert_eq!(observed.text_blobs_live_at_release, Some(0));
    assert_eq!(observed.live_text_blobs, 0);
}
