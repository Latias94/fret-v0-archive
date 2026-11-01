//! Bounded required-M4/Metal virtual results through real native lifecycle/GPU frames.
//!
//! Literal windows use a separate renderer, fixed geometry, and its own font metrics. Shared
//! renderer/shaper/font implementation errors still require an external golden. Row callbacks
//! observe construction, not raw committed membership; owner work is reported without a timing
//! verdict. These checks cover offscreen textures, not OS surfaces, physical input, release
//! costs, full memory, recovery, or in-flight admission.

use super::*;
use crate::report::VirtualSnapshot;
use crate::workload::{Workbench, WorkloadSignals};
use fret_core::{
    Corners, DrawOrder, Edges, SceneChunkManifest, SceneChunkManifestEntry, SceneRecording,
    TextConstraints, TextInput, TextLineHeightPolicy, TextService, TextStyle,
};
use fret_host_winit::NativeLifecycleFrameOutcome;
use fret_render_wgpu::Renderer;

const TARGET_SIZE: (u32, u32) = (960, 640);
const FIRST_INDICES: [usize; 8] = [0, 10, 70, 80, 970, 980, 9970, 9980];
const GLYPH_BAND: [u32; 4] = [2, 122, 300, 558];
const BACKGROUND_STRIPE: [u32; 4] = [400, 120, 401, 558];
const STEPS: [&str; 8] = [
    "wheel_down_220",
    "local_edit_scrolled",
    "jump_end_control",
    "wheel_up_from_end_220",
    "jump_start_control",
    "wheel_down_220_again",
    "local_edit_again",
    "wheel_up_to_start_220",
];

fn literal_quad(scene: &mut SceneRecording, rect: Rect, color: u32) {
    scene.push(SceneOp::Quad {
        order: DrawOrder(0),
        rect,
        background: Color::from_srgb_hex_rgb(color).into(),
        border: Edges::all(Px(0.0)),
        border_paint: Color::TRANSPARENT.into(),
        corner_radii: Corners::all(Px(0.0)),
    });
}

fn literal_windows(context: &WgpuContext) -> [Vec<u8>; 8] {
    // No request, Workbench, actual layout, handle, or observation enters this reference.
    let mut renderer = Renderer::new(&context.adapter, &context.device);
    let fonts = crate::font_environment::configure(&mut renderer)
        .expect("fixed independent virtual results fonts");
    renderer.set_perf_enabled(true);
    let style = TextStyle {
        size: Px(13.0),
        line_height: Some(Px(16.0)),
        line_height_policy: TextLineHeightPolicy::FixedFromStyle,
        ..Default::default()
    };
    let bounds = Rect::new(Point::default(), Size::new(Px(960.0), Px(640.0)));
    let windows = std::array::from_fn(|index| {
        renderer.begin_text_diagnostics_frame();
        let mut owned = Vec::with_capacity(20);
        let mut scene = SceneRecording::default();
        literal_quad(&mut scene, bounds, 0x171b24);
        scene.push(SceneOp::PushClipRect {
            rect: Rect::new(
                Point::new(Px(0.0), Px(120.0)),
                Size::new(Px(960.0), Px(440.0)),
            ),
        });
        for visible_row in 0..20 {
            let row_index = FIRST_INDICES[index] + visible_row;
            let top = (120 + visible_row * 22) as f32;
            literal_quad(
                &mut scene,
                Rect::new(Point::new(Px(0.0), Px(top)), Size::new(Px(960.0), Px(22.0))),
                if row_index.is_multiple_of(2) {
                    0x222936
                } else {
                    0x293140
                },
            );
            let input = TextInput::plain(format!("Virtual row {row_index:05}"), style.clone());
            let natural = renderer.measure(&input, TextConstraints::default());
            // flow::build_flow_subtree keeps a wrapper's passive text child at its natural
            // size and FlexStart, even in a definite 22px row. Taffy rounds that line box;
            // host_widget::paint centers the prepared 16px metrics inside that 16px box.
            // Unlike a filled Flex child, this text therefore starts at the row top.
            let text_width = natural.size.width.0.round();
            let text_height = natural.size.height.0.round();
            assert!(text_width > 2.0 && text_width < 300.0);
            assert_eq!(text_height, 16.0);
            let (blob, metrics) = renderer.prepare(
                &input,
                TextConstraints {
                    max_width: Some(Px(text_width)),
                    ..Default::default()
                },
            );
            assert!((metrics.size.height.0 - 16.0).abs() <= 0.01);
            assert!(metrics.baseline.0 > 0.0 && metrics.baseline.0 <= 16.0);
            let vertical_offset = ((text_height - metrics.size.height.0) * 0.5).max(0.0);
            owned.push(blob);
            scene.push(SceneOp::Text {
                order: DrawOrder(0),
                origin: Point::new(Px(0.0), Px(top + vertical_offset + metrics.baseline.0)),
                text: blob,
                paint: Color::from_srgb_hex_rgb(0x3dbb99).into(),
                outline: None,
                shadow: None,
            });
        }
        scene.push(SceneOp::PopClip);
        let mut manifest = SceneChunkManifest::default();
        manifest.push(SceneChunkManifestEntry::new(
            scene.into(),
            bounds,
            Point::default(),
        ));
        let surface = texture(&context.device, SurfaceMetrics::initial(960, 640));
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
                clear: fret_render_wgpu::ClearColor(wgpu::Color::BLACK),
                scale_factor: 1.0,
                viewport_size: TARGET_SIZE,
            },
        );
        let perf = renderer
            .take_last_frame_perf_snapshot()
            .expect("literal virtual GPU work");
        assert_eq!(perf.render_scene_source_chunk_manifest_frames, 1);
        assert_eq!(perf.render_scene_source_flat_compat_frames, 0);
        assert!(perf.text_draw_calls > 0);
        assert_eq!(perf.text_scene_resource_missing_glyph_resources, 0);
        assert_eq!(
            renderer
                .text_diagnostics_snapshot(FrameId(index as u64 + 1))
                .frame_missing_glyphs,
            0,
        );
        let rgba = submit_readback(context, &surface, commands, validation);
        drop(manifest);
        for blob in owned {
            renderer.release(blob);
        }
        assert_eq!(renderer.text_diagnostics_snapshot(FrameId(0)).blobs_live, 0);
        assert_glyph_ink(&rgba);
        println!(
            "{}",
            serde_json::json!({
                "kind": "virtual-results-literal-reference",
                "first_index": FIRST_INDICES[index],
                "visible_rows": 20,
                "renderer_submissions": 1,
                "readback_copy_submissions": 1,
                "completed_readbacks": 1,
                "lifecycle_frames": 0,
                "text_blobs_live_after_release": 0,
                "renderer_work": crate::report::RendererWork::from(perf),
            })
        );
        rgba
    });
    // Every first index is even: the literal stripes are identical. Distinct interior pixels
    // across all eight windows must therefore include changed row-number glyphs.
    for index in 1..windows.len() {
        assert_region_equal(
            &windows[index],
            &windows[0],
            BACKGROUND_STRIPE,
            [400, 120],
            "literal stripe parity",
        );
        for previous in 0..index {
            let different = (122..558).any(|y| {
                let start = ((y * TARGET_SIZE.0 + 2) * 4) as usize;
                let end = ((y * TARGET_SIZE.0 + 300) * 4) as usize;
                windows[index][start..end] != windows[previous][start..end]
            });
            assert!(
                different,
                "literal windows {} and {} require different glyph pixels",
                FIRST_INDICES[previous], FIRST_INDICES[index]
            );
        }
    }
    println!(
        "{}",
        serde_json::json!({
            "kind": "virtual-results-literal-reference-accounting",
            "first_indices": FIRST_INDICES,
            "independent_renderer_submissions": 8,
            "independent_readback_copy_submissions": 8,
            "independent_completed_readbacks": 8,
            "lifecycle_frames": 0,
            "all_window_pairs_have_distinct_glyph_pixels": true,
            "fonts": fonts,
        })
    );
    windows
}

fn assert_region_equal(
    actual: &[u8],
    expected: &[u8],
    bounds: [u32; 4],
    expected_origin: [u32; 2],
    reason: &str,
) {
    let [left, top, right, bottom] = bounds;
    let [expected_x, expected_y] = expected_origin;
    assert_eq!(actual.len(), (TARGET_SIZE.0 * TARGET_SIZE.1 * 4) as usize);
    assert_eq!(expected.len(), actual.len());
    assert!(left < right && top < bottom && right <= 960 && bottom <= 640);
    assert!(expected_x + right - left <= 960 && expected_y + bottom - top <= 640);
    let mut differences = 0;
    let mut mismatch_bounds = (right, bottom, 0, 0);
    let mut first = None;
    for y in top..bottom {
        for x in left..right {
            let a = ((y * 960 + x) * 4) as usize;
            let b = (((expected_y + y - top) * 960 + expected_x + x - left) * 4) as usize;
            if actual[a..a + 4] != expected[b..b + 4] {
                differences += 1;
                mismatch_bounds.0 = mismatch_bounds.0.min(x);
                mismatch_bounds.1 = mismatch_bounds.1.min(y);
                mismatch_bounds.2 = mismatch_bounds.2.max(x);
                mismatch_bounds.3 = mismatch_bounds.3.max(y);
                first.get_or_insert((x, y, &actual[a..a + 4], &expected[b..b + 4]));
            }
        }
    }
    assert_eq!(
        differences, 0,
        "{reason}: every RGBA byte in {bounds:?} against {expected_origin:?}; differing pixels={differences}, inclusive bounds={mismatch_bounds:?}, first={first:?}"
    );
}

fn assert_glyph_ink(rgba: &[u8]) {
    assert_eq!(rgba.len(), (960 * 640 * 4) as usize);
    for row in 0..20 {
        let top = 122 + row * 22;
        let ink = (top..top + 14).any(|y| {
            let start = ((y * 960 + 2) * 4) as usize;
            let end = ((y * 960 + 300) * 4) as usize;
            rgba[start..end]
                .chunks_exact(4)
                .any(|p| p[1] > 100 && p[1] > p[0] && p[2] > p[0] && p[3] == 255)
        });
        assert!(ink, "visible row {row} must contain real accent glyph ink");
    }
}

fn setup_click() -> [Event; 2] {
    let position = Point::new(Px(20.0), Px(20.0));
    [
        Event::Pointer(PointerEvent::Down {
            pointer_id: PointerId(1),
            position,
            button: MouseButton::Left,
            modifiers: Default::default(),
            click_count: 1,
            pointer_type: PointerType::Mouse,
        }),
        Event::Pointer(PointerEvent::Up {
            pointer_id: PointerId(1),
            position,
            button: MouseButton::Left,
            modifiers: Default::default(),
            is_click: true,
            click_count: 1,
            pointer_type: PointerType::Mouse,
        }),
    ]
}

fn assert_turn(outcome: NativeLifecycleFrameOutcome, sequence: u64, input: bool, settled: bool) {
    assert_eq!(outcome.frame_sequence(), sequence);
    assert_eq!(outcome.report().input_progress(), input);
    assert!(outcome.report().render_progress() && outcome.report().present_progress());
    assert!(!outcome.needs_redraw());
    assert_eq!(outcome.dropped_stale_completions(), 0);
    if settled {
        assert!(
            !outcome.needs_poll(),
            "requested frame must settle without catch-up drives"
        );
    }
}

fn record_frame(
    frames: &NativeLifecycleFrameDriver,
    observed: &Observations,
    signals: &WorkloadSignals,
    virtual_signals: &crate::workload::virtual_results::Signals,
    phase: &str,
    request: Option<u64>,
    row_calls_before: u64,
) -> serde_json::Value {
    let current = observed
        .frames
        .last()
        .expect("completed virtual GPU readback");
    let costs = frames
        .last_ui_frame_costs()
        .expect("actual virtual UI-owner costs");
    assert_eq!(costs.frame_sequence, current.sequence);
    assert_eq!(observed.render_calls, observed.frames.len());
    assert_eq!(observed.frames.len() as u64, current.sequence);
    assert_eq!(current.metrics.physical_size(), TARGET_SIZE);
    assert_eq!(current.metrics.scale_factor(), 1.0);
    assert!(current.image_observed.is_none() && current.image_rgba.is_none());
    let snapshot: VirtualSnapshot = virtual_signals.snapshot(signals.local_updates.get());
    let record = serde_json::json!({
        "kind": "virtual-results-required-gpu-frame",
        "phase": phase,
        "request_sequence": request,
        "actual_frame": current.sequence,
        "logical_rows": virtual_signals.logical_rows,
        "physical_size": TARGET_SIZE,
        "scale_factor": current.metrics.scale_factor(),
        "snapshot": snapshot,
        "row_builder_calls_this_drive": virtual_signals.row_builds_total.get() - row_calls_before,
        "root_renders": signals.root_renders.get(),
        "local_renders": signals.local_renders.get(),
        "virtual_renders": virtual_signals.renders.get(),
        "scene_updates": signals.scene_updates.get(),
        "chunk_count": current.chunk_count,
        "text_ops": current.text_ops,
        "distinct_text_blob_ids": current.text_blob_ids.len(),
        "owner_work": crate::report::UiWork::from(costs),
        "renderer_work": crate::report::RendererWork::from(current.perf),
        "host_phase_timings_us": crate::report::PhaseTimings::from(
            frames.last_frame_timings().expect("enabled actual native frame timings")
        ),
        "performance_verdict": false,
        "raw_committed_membership_observed": false,
    });
    // Emit before the boundedness assertion so owner costs remain visible on a failing frame.
    println!("{record}");
    assert!(
        costs.mounted_frame_elements < 200,
        "bounded actual mounted records: {costs:?}"
    );
    record
}

#[test]
#[ignore = "manual required-M4/Metal virtual results literal glyphs at three logical scales; offscreen GPU"]
fn native_manifest_virtual_results_cycles_bound_rows_clip_translate_and_restore_pixels() {
    assert_eq!(std::env::var("FRET_TEXT_SYSTEM_FONTS").as_deref(), Ok("0"));
    assert_eq!(
        std::env::var("FRET_TEXT_RELEASED_BLOB_CACHE_ENTRIES").as_deref(),
        Ok("0")
    );
    assert_eq!(crate::virtual_results::CYCLE_REQUESTS, 8);
    let context = required_hardware_context();
    let info = context.adapter.get_info();
    assert_eq!(info.backend, wgpu::Backend::Metal, "required Metal adapter");
    assert!(
        info.name.contains("M4"),
        "required M4 hardware, observed {info:?}"
    );
    println!(
        "{}",
        serde_json::json!({
            "kind": "virtual-results-required-gpu-adapter",
            "name": info.name,
            "backend": format!("{:?}", info.backend),
            "device_type": format!("{:?}", info.device_type),
            "contract_base": "1c0e1a4b9db373727d1622bea4a173e0e66e3dd4",
        })
    );
    let literals = literal_windows(&context);
    for logical_rows in [100, 1000, 10000] {
        run(logical_rows, &context, &literals);
    }
}

fn run(logical_rows: usize, context: &WgpuContext, literals: &[Vec<u8>; 8]) {
    let observed = Rc::new(RefCell::new(Observations::default()));
    let virtual_signals = Rc::new(crate::workload::virtual_results::Signals::new(logical_rows));
    let signals = Rc::new(WorkloadSignals {
        virtual_results: Some(Rc::clone(&virtual_signals)),
        ..Default::default()
    });
    let mut inner = WgpuBackend::from_context(WgpuContext {
        instance: context.instance.clone(),
        adapter: context.adapter.clone(),
        device: context.device.clone(),
        queue: context.queue.clone(),
        init_diagnostics: context.init_diagnostics.clone(),
    });
    let fonts = crate::font_environment::configure(inner.renderer_mut())
        .expect("fixed virtual Workbench fonts");
    inner.renderer_mut().set_perf_enabled(true);
    let id = AppWindowId::from(KeyData::from_ffi((1 << 32) | logical_rows as u64));
    let scope = ScopeKey::from_u128(0x26_7102 + logical_rows as u128);
    let metrics = SurfaceMetrics::initial(960, 640);
    let mut port = NativeLifecyclePort::new();
    port.register_opaque(
        id,
        OpaqueTarget(Rc::clone(&observed)),
        metrics,
        OffscreenBackend {
            unrelated_image: None,
            inner,
            observed: Rc::clone(&observed),
            _renderer_drop_observation: RendererDropObservation(Rc::clone(&observed)),
        },
    )
    .unwrap_or_else(|_| panic!("register virtual offscreen target"));
    port.bind_registered_target(id)
        .unwrap_or_else(|_| panic!("bind virtual offscreen target"));
    let mut lifecycle = ApplicationLifecycleBootstrap::new(port)
        .attach_ui()
        .unwrap_or_else(|_| panic!("attach virtual GPU UI"));
    let opened = lifecycle.open_initial_window_batch(
        vec![LifecycleInitialWindowRequest::new(
            LifecycleWindowRequest::new(id, scope, "virtual-results GPU", None),
            Workbench {
                rows: logical_rows,
                signals: Rc::clone(&signals),
                panel: None,
                overlay_panel: None,
                global_panel: None,
                virtual_panel: None,
                scene_revision: 0,
                draft: String::new(),
            },
        )],
        |cx| {
            let window = cx.window(0).expect("staged virtual Window");
            let root = cx.take_root(0).expect("staged virtual Workbench");
            let members = vec![InitialWindowUiBatchMember::new(
                window.platform_window(),
                Rect::new(Point::default(), Size::new(Px(960.0), Px(640.0))),
                "virtual-gpu",
                root,
            )];
            let (port, authorization) = cx.take_port_and_ui_authorization().unwrap();
            port.ui_mut()
                .publish_initial_window_batch(authorization, members)
                .into_lifecycle_outcome(|_| LifecyclePortError::new(0x26_7102))
        },
    );
    let window = match opened {
        LifecycleInitialWindowBatchOpenOutcome::Committed { windows } => {
            assert_eq!(windows.len(), 1);
            windows[0]
        }
        _ => panic!("virtual GPU Workbench must commit"),
    };
    let mut frames = NativeLifecycleFrameDriver::default();
    frames.set_frame_timings_enabled(true);
    let mut records = Vec::new();
    let initial = frames
        .drive_window(&mut lifecycle, window)
        .expect("initial virtual GPU frame");
    assert_turn(initial, 1, false, false);
    records.push(record_frame(
        &frames,
        &observed.borrow(),
        &signals,
        &virtual_signals,
        "initial",
        None,
        0,
    ));
    assert!(!signals.panel_created.get());
    assert!(virtual_signals.authored_indices.borrow().is_empty());
    assert_eq!(virtual_signals.row_builds_total.get(), 0);
    assert_eq!(
        observed.borrow().frames[0].text_ops,
        1,
        "initial Workbench has only its setup label and no static retained rows"
    );
    assert_eq!(signals.scene_updates.get(), 0);
    assert_eq!(frames.pending_input_count(window), 0);
    assert_eq!(frames.rejected_completion_count(), 0);
    assert!(!lifecycle.recovery_requested());

    for event in setup_click() {
        frames.enqueue_window_event(window, event);
    }
    assert_eq!(frames.pending_input_count(window), 2);
    let setup = frames
        .drive_window(&mut lifecycle, window)
        .expect("real setup creates local and virtual panels");
    assert_turn(setup, 2, true, false);
    assert!(setup.report().publication_progress());
    let mut setup_sequence = 2;
    records.push(record_frame(
        &frames,
        &observed.borrow(),
        &signals,
        &virtual_signals,
        "setup",
        None,
        0,
    ));
    assert!(signals.panel_created.get());
    for additional in 0..=16 {
        let snapshot = virtual_signals.snapshot(signals.local_updates.get());
        assert_eq!(signals.scene_updates.get(), 0);
        assert_eq!(signals.local_updates.get(), 0);
        assert_eq!(frames.pending_input_count(window), 0);
        assert_eq!(frames.rejected_completion_count(), 0);
        assert!(!lifecycle.recovery_requested());
        if snapshot.ready_at_start() {
            break;
        }
        assert!(
            additional < 16,
            "N={logical_rows}: startup must converge within 16 additional setup frames; actual={snapshot:?}"
        );
        let before = virtual_signals.row_builds_total.get();
        let catch_up = frames
            .drive_window(&mut lifecycle, window)
            .expect("bounded empty setup frame");
        setup_sequence += 1;
        assert_turn(catch_up, setup_sequence, false, false);
        records.push(record_frame(
            &frames,
            &observed.borrow(),
            &signals,
            &virtual_signals,
            "setup_stabilization",
            None,
            before,
        ));
    }
    virtual_signals
        .snapshot(signals.local_updates.get())
        .validate(logical_rows, 0.0, 0)
        .expect("ready initial virtual range");
    let baseline = {
        let o = observed.borrow();
        let current = o.frames.last().unwrap();
        assert_eq!(current.sequence, setup_sequence);
        assert_region_equal(
            &current.rgba,
            &literals[0],
            GLYPH_BAND,
            [2, 122],
            "initial literal virtual glyph window",
        );
        assert_region_equal(
            &current.rgba,
            &literals[0],
            BACKGROUND_STRIPE,
            [400, 120],
            "initial literal stripe including boundary AA",
        );
        assert_glyph_ink(&current.rgba);
        assert_region_equal(
            &current.rgba,
            &o.frames[0].rgba,
            [0, 0, 960, 40],
            [0, 0],
            "setup preserves chrome",
        );
        assert_region_equal(
            &current.rgba,
            &o.frames[0].rgba,
            [0, 560, 960, 640],
            [0, 560],
            "setup clips every bottom pixel",
        );
        current.rgba.clone()
    };

    // Literal acceptance values are independent of request.expected_* and of every observation.
    let offsets = [
        220.0,
        220.0,
        logical_rows as f32 * 22.0 - 440.0,
        logical_rows as f32 * 22.0 - 660.0,
        0.0,
        220.0,
        220.0,
        0.0,
    ];
    let panel_deltas = [0, 1, 1, 1, 1, 1, 2, 2];
    let first_indices = [10, 10, logical_rows - 20, logical_rows - 30, 0, 10, 10, 0];
    let mut largest_mounted = 0;
    for sequence in 1..=16 {
        let step = (sequence - 1) as usize % 8;
        let request = crate::virtual_results::request(sequence, logical_rows)
            .expect("fixed portable virtual request");
        assert_eq!(request.step, STEPS[step]);
        let expected_panel_updates = ((sequence - 1) / 8) * 2 + panel_deltas[step];
        let before = virtual_signals.row_builds_total.get();
        let event_count = request.events.len();
        assert!(event_count > 0);
        for event in request.events {
            frames.enqueue_window_event(window, event);
        }
        assert_eq!(frames.pending_input_count(window), event_count);
        // No request gets a second drive: later state cannot repair this presented frame.
        let outcome = frames
            .drive_window(&mut lifecycle, window)
            .expect("exact requested virtual GPU frame");
        records.push(record_frame(
            &frames,
            &observed.borrow(),
            &signals,
            &virtual_signals,
            "requested",
            Some(sequence),
            before,
        ));
        assert_turn(outcome, setup_sequence + sequence, true, true);
        let snapshot = virtual_signals.snapshot(signals.local_updates.get());
        snapshot
            .validate(logical_rows, offsets[step], expected_panel_updates)
            .unwrap_or_else(|error| {
                panic!(
                    "N={logical_rows} request={sequence} {} frame={}: {error:#}; actual={snapshot:?}",
                    STEPS[step],
                    outcome.frame_sequence()
                )
            });
        assert_eq!(signals.scene_updates.get(), 0);
        assert_eq!(frames.pending_input_count(window), 0);
        assert_eq!(frames.rejected_completion_count(), 0);
        assert!(!lifecycle.recovery_requested());
        largest_mounted =
            largest_mounted.max(frames.last_ui_frame_costs().unwrap().mounted_frame_elements);
        let o = observed.borrow();
        assert_eq!(o.frames.len() as u64, setup_sequence + sequence);
        let current = o.frames.last().unwrap();
        assert_eq!(
            current.sequence,
            setup_sequence + sequence,
            "exact RenderFrame identity"
        );
        assert_eq!(current.metrics, metrics);
        let reference = &literals[FIRST_INDICES
            .iter()
            .position(|&first| first == first_indices[step])
            .expect("one of eight frozen literal windows")];
        let reason = format!(
            "N={logical_rows} request={sequence} {} literal first={}",
            STEPS[step], first_indices[step]
        );
        assert_region_equal(&current.rgba, reference, GLYPH_BAND, [2, 122], &reason);
        // Compare actual rasterized literal quads at every scanline, including AA edges.
        assert_region_equal(
            &current.rgba,
            reference,
            BACKGROUND_STRIPE,
            [400, 120],
            &reason,
        );
        assert_glyph_ink(&current.rgba);
        assert_region_equal(&current.rgba, &baseline, [0, 0, 960, 40], [0, 0], &reason);
        assert_region_equal(
            &current.rgba,
            &baseline,
            [0, 560, 960, 640],
            [0, 560],
            &reason,
        );
        let previous = &o.frames[o.frames.len() - 2].rgba;
        match step {
            0 | 5 => assert_region_equal(
                &current.rgba,
                previous,
                [2, 122, 300, 338],
                [2, 342],
                "220px downward wheel glyph overlap",
            ),
            3 | 7 => assert_region_equal(
                &current.rgba,
                previous,
                [2, 342, 300, 558],
                [2, 122],
                "220px upward wheel glyph overlap",
            ),
            1 | 6 => assert_region_equal(
                &current.rgba,
                previous,
                [0, 120, 960, 560],
                [0, 120],
                "independent local edit preserves every viewport byte",
            ),
            _ => {}
        }
        if step == 7 {
            assert_region_equal(
                &current.rgba,
                &baseline,
                [0, 120, 960, 560],
                [0, 120],
                "complete round-trip viewport restoration",
            );
        }
    }
    let actual_frames = setup_sequence + 16;
    assert_eq!(
        records.len() as u64,
        actual_frames,
        "retain every setup and requested observation"
    );
    assert_eq!(signals.local_updates.get(), 4);
    assert_eq!(signals.scene_updates.get(), 0);
    assert_eq!(frames.pending_input_count(window), 0);
    assert_eq!(frames.rejected_completion_count(), 0);
    assert!(!lifecycle.recovery_requested());
    assert!(matches!(
        lifecycle.close_window(window),
        LifecycleWindowCloseOutcome::Closed { .. }
    ));
    assert!(lifecycle.window_for_platform(id).is_none());
    assert!(!lifecycle.recovery_requested());
    {
        let o = observed.borrow();
        assert_eq!(o.frames.len() as u64, actual_frames);
        assert_eq!(o.render_calls as u64, actual_frames);
        assert_eq!(o.release_started, 1);
        assert_eq!(o.release_acknowledged, 1);
        assert!(o.services_during_release > 0);
        assert_eq!(o.text_blobs_live_at_release, Some(0));
        assert_eq!(o.live_text_blobs, 0);
        assert_eq!(o.targets_dropped, 1);
        assert_eq!(o.renderers_dropped, 1);
    }
    let mut exit = lifecycle.begin_final_exit();
    assert!(matches!(exit.poll(), LifecycleFinalExitOutcome::Exited));
    let o = observed.borrow();
    assert_eq!(o.frames.len() as u64, actual_frames);
    assert_eq!(o.render_calls as u64, actual_frames);
    assert_eq!(o.release_acknowledged, 1);
    assert_eq!(o.targets_dropped, 1);
    assert_eq!(o.renderers_dropped, 1);
    assert_eq!(o.live_text_blobs, 0);
    println!(
        "{}",
        serde_json::json!({
            "kind": "virtual-results-required-gpu-accounting",
            "logical_rows": logical_rows,
            "fixed_visible_rows": 20,
            "setup_frames": setup_sequence,
            "setup_stabilization_frames": setup_sequence - 2,
            "requested_frames": 16,
            "actual_lifecycle_renderer_submissions": o.render_calls,
            "actual_lifecycle_readback_copy_submissions": o.frames.len(),
            "actual_lifecycle_completed_readbacks": o.frames.len(),
            "recorded_frame_observations": records.len(),
            "cached_literal_windows_used": [0, 10, logical_rows - 30, logical_rows - 20],
            "reference_submissions_during_this_lifecycle": 0,
            "largest_mounted_records": largest_mounted,
            "total_row_builder_calls": virtual_signals.row_builds_total.get(),
            "release_started": o.release_started,
            "release_acknowledged": o.release_acknowledged,
            "services_during_release": o.services_during_release,
            "text_blobs_live_at_release": o.text_blobs_live_at_release,
            "targets_dropped": o.targets_dropped,
            "renderers_dropped": o.renderers_dropped,
            "closed": true,
            "final_exited": true,
            "actual_gpu": true,
            "performance_verdict": false,
            "os_surface": false,
            "physical_input": false,
            "release_cost_verdict": false,
            "full_memory_verdict": false,
            "in_flight_admission": false,
            "raw_committed_membership_observed": false,
            "fonts": fonts,
        })
    );
}
