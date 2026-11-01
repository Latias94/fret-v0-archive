//! Required-hardware nested overlays through the authored native manifest and frame driver.

use super::*;
use crate::report::{OverlayDismissal, OverlaySnapshot};
use crate::workload::{Workbench, WorkloadSignals};
use fret_core::{
    Corners, DrawOrder, Edges, SceneChunkManifest, SceneChunkManifestEntry, SceneRecording,
    TextConstraints, TextInput, TextLineHeightPolicy, TextService, TextStyle,
};

const STEPS: [&str; 16] = [
    "open_parent_pointer",
    "activate_parent_focus",
    "open_child_pointer",
    "activate_child_focus",
    "escape_child",
    "reopen_child_restored_focus",
    "outside_child_blocks_parent_action",
    "reopen_child_after_outside",
    "close_child_control",
    "reopen_child_after_close",
    "escape_child_again",
    "escape_parent",
    "reopen_parent_restored_focus",
    "outside_parent_blocks_underlay",
    "reopen_parent_after_outside",
    "close_parent_control",
];

// Columns: parent/child open; parent/child actions, dismissals, explicit closes; last reasons.
// These are absolute states for both cycles, independent of the script's expected snapshots.
type StateRow = (
    bool,
    bool,
    [u64; 6],
    Option<OverlayDismissal>,
    Option<OverlayDismissal>,
);

const STATES: [StateRow; 32] = {
    use OverlayDismissal::{Escape, OutsidePress};
    [
        (true, false, [0, 0, 0, 0, 0, 0], None, None),
        (true, false, [1, 0, 0, 0, 0, 0], None, None),
        (true, true, [1, 0, 0, 0, 0, 0], None, None),
        (true, true, [1, 1, 0, 0, 0, 0], None, None),
        (true, false, [1, 1, 0, 1, 0, 0], None, Some(Escape)),
        (true, true, [1, 1, 0, 1, 0, 0], None, Some(Escape)),
        (true, false, [1, 1, 0, 2, 0, 0], None, Some(OutsidePress)),
        (true, true, [1, 1, 0, 2, 0, 0], None, Some(OutsidePress)),
        (true, false, [1, 1, 0, 2, 0, 1], None, Some(OutsidePress)),
        (true, true, [1, 1, 0, 2, 0, 1], None, Some(OutsidePress)),
        (true, false, [1, 1, 0, 3, 0, 1], None, Some(Escape)),
        (false, false, [1, 1, 1, 3, 0, 1], Some(Escape), Some(Escape)),
        (true, false, [1, 1, 1, 3, 0, 1], Some(Escape), Some(Escape)),
        (
            false,
            false,
            [1, 1, 2, 3, 0, 1],
            Some(OutsidePress),
            Some(Escape),
        ),
        (
            true,
            false,
            [1, 1, 2, 3, 0, 1],
            Some(OutsidePress),
            Some(Escape),
        ),
        (
            false,
            false,
            [1, 1, 2, 3, 1, 1],
            Some(OutsidePress),
            Some(Escape),
        ),
        (
            true,
            false,
            [1, 1, 2, 3, 1, 1],
            Some(OutsidePress),
            Some(Escape),
        ),
        (
            true,
            false,
            [2, 1, 2, 3, 1, 1],
            Some(OutsidePress),
            Some(Escape),
        ),
        (
            true,
            true,
            [2, 1, 2, 3, 1, 1],
            Some(OutsidePress),
            Some(Escape),
        ),
        (
            true,
            true,
            [2, 2, 2, 3, 1, 1],
            Some(OutsidePress),
            Some(Escape),
        ),
        (
            true,
            false,
            [2, 2, 2, 4, 1, 1],
            Some(OutsidePress),
            Some(Escape),
        ),
        (
            true,
            true,
            [2, 2, 2, 4, 1, 1],
            Some(OutsidePress),
            Some(Escape),
        ),
        (
            true,
            false,
            [2, 2, 2, 5, 1, 1],
            Some(OutsidePress),
            Some(OutsidePress),
        ),
        (
            true,
            true,
            [2, 2, 2, 5, 1, 1],
            Some(OutsidePress),
            Some(OutsidePress),
        ),
        (
            true,
            false,
            [2, 2, 2, 5, 1, 2],
            Some(OutsidePress),
            Some(OutsidePress),
        ),
        (
            true,
            true,
            [2, 2, 2, 5, 1, 2],
            Some(OutsidePress),
            Some(OutsidePress),
        ),
        (
            true,
            false,
            [2, 2, 2, 6, 1, 2],
            Some(OutsidePress),
            Some(Escape),
        ),
        (false, false, [2, 2, 3, 6, 1, 2], Some(Escape), Some(Escape)),
        (true, false, [2, 2, 3, 6, 1, 2], Some(Escape), Some(Escape)),
        (
            false,
            false,
            [2, 2, 4, 6, 1, 2],
            Some(OutsidePress),
            Some(Escape),
        ),
        (
            true,
            false,
            [2, 2, 4, 6, 1, 2],
            Some(OutsidePress),
            Some(Escape),
        ),
        (
            false,
            false,
            [2, 2, 4, 6, 2, 2],
            Some(OutsidePress),
            Some(Escape),
        ),
    ]
};

const ACTION_LABELS: [&str; 6] = [
    "Parent action 0",
    "Parent action 1",
    "Parent action 2",
    "Child action 0",
    "Child action 1",
    "Child action 2",
];
const ACTION_WIDTHS: [u32; 6] = [240, 240, 240, 120, 120, 120];

fn action_band(rgba: &[u8], width: u32) -> Vec<u8> {
    assert_eq!(rgba.len(), (SIZE.0 * SIZE.1 * 4) as usize);
    // Contract coordinates, excluding the outer two pixels of the 40px action control.
    // No actual UI bounds, ink bounding box, or observed state determines this crop.
    let mut band = Vec::with_capacity(((width - 4) * 36 * 4) as usize);
    for y in 2..38 {
        let start = ((y * SIZE.0 + 2) * 4) as usize;
        let end = ((y * SIZE.0 + width - 2) * 4) as usize;
        band.extend_from_slice(&rgba[start..end]);
    }
    band
}

fn is_action_ink(pixel: &[u8]) -> bool {
    pixel[0] > 150 && pixel[1] > 150 && pixel[2] > 150 && pixel[3] == 255
}

fn literal_action_bands(context: &WgpuContext) -> [Vec<u8>; 6] {
    // This renderer never receives a Workbench, UI geometry, or any script/owner observation.
    let mut renderer = fret_render_wgpu::Renderer::new(&context.adapter, &context.device);
    crate::font_environment::configure(&mut renderer).expect("fixed literal action fonts");
    renderer.set_perf_enabled(true);
    let bands = std::array::from_fn(|index| {
        let width = ACTION_WIDTHS[index];
        let (blob, metrics) = renderer.prepare(
            &TextInput::plain(
                ACTION_LABELS[index],
                TextStyle {
                    size: Px(13.0),
                    line_height: Some(Px(16.0)),
                    line_height_policy: TextLineHeightPolicy::FixedFromStyle,
                    ..Default::default()
                },
            ),
            TextConstraints {
                max_width: Some(Px(width as f32)),
                ..Default::default()
            },
        );
        assert!(metrics.size.width.0 > 0.0 && metrics.size.width.0 < width as f32 - 2.0);
        assert!((metrics.size.height.0 - 16.0).abs() <= 0.01);
        assert!(metrics.baseline.0 > 0.0 && metrics.baseline.0 <= 16.0);
        let mut scene = SceneRecording::default();
        scene.push(SceneOp::Quad {
            order: DrawOrder(0),
            rect: Rect::new(Point::default(), Size::new(Px(width as f32), Px(40.0))),
            background: Color::from_srgb_hex_rgb(if index < 3 { 0x234369 } else { 0x246345 })
                .into(),
            border: Edges::all(Px(0.0)),
            border_paint: Color::TRANSPARENT.into(),
            corner_radii: Corners::all(Px(0.0)),
        });
        // A passive label's natural 16px line box starts at (0,0); the pressable adds no padding.
        // Only the independent text service's metrics supply this literal run's baseline.
        scene.push(SceneOp::Text {
            order: DrawOrder(0),
            origin: Point::new(Px(0.0), metrics.baseline),
            text: blob,
            paint: Color::from_srgb_hex_rgb(0xd7dee9).into(),
            outline: None,
            shadow: None,
        });
        let bounds = Rect::new(Point::default(), Size::new(Px(320.0), Px(240.0)));
        let mut manifest = SceneChunkManifest::default();
        manifest.push(SceneChunkManifestEntry::new(
            scene.into(),
            bounds,
            Point::default(),
        ));
        let surface = texture(&context.device, SurfaceMetrics::initial(320, 240));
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
                viewport_size: SIZE,
            },
        );
        let perf = renderer
            .take_last_frame_perf_snapshot()
            .expect("literal action draw counters");
        assert_eq!(perf.render_scene_source_chunk_manifest_frames, 1);
        assert_eq!(perf.render_scene_source_flat_compat_frames, 0);
        assert!(perf.text_draw_calls > 0);
        assert_eq!(perf.text_scene_resource_missing_glyph_resources, 0);
        let frame_id = FrameId(index as u64 + 1);
        assert_eq!(
            renderer
                .text_diagnostics_snapshot(frame_id)
                .frame_missing_glyphs,
            0
        );
        let rgba = submit_readback(context, &surface, commands, validation);
        let band = action_band(&rgba, width);
        assert!(
            band.chunks_exact(4).any(is_action_ink),
            "literal {} needs real glyph ink",
            ACTION_LABELS[index]
        );
        drop(manifest);
        renderer.release(blob);
        assert_eq!(renderer.text_diagnostics_snapshot(frame_id).blobs_live, 0);
        band
    });
    for base in [0, 3] {
        for a in base..base + 3 {
            for b in a + 1..base + 3 {
                assert!(
                    bands[a]
                        .chunks_exact(4)
                        .zip(bands[b].chunks_exact(4))
                        .any(|(a, b)| is_action_ink(a) != is_action_ink(b)),
                    "literal {} and {} must have distinct digit footprints inside the compared band",
                    ACTION_LABELS[a],
                    ACTION_LABELS[b]
                );
            }
        }
    }
    bands
}

fn assert_action_pixels(current: &PixelFrame, literal: &[u8], index: usize, sequence: u64) {
    let width = ACTION_WIDTHS[index];
    let actual = action_band(&current.rgba, width);
    assert_eq!(actual.len(), literal.len());
    let mut count = 0;
    let mut bounds = (width, 40, 0, 0);
    let mut first = None;
    for (offset, (a, b)) in actual
        .chunks_exact(4)
        .zip(literal.chunks_exact(4))
        .enumerate()
    {
        if a != b {
            let x = offset as u32 % (width - 4) + 2;
            let y = offset as u32 / (width - 4) + 2;
            count += 1;
            bounds.0 = bounds.0.min(x);
            bounds.1 = bounds.1.min(y);
            bounds.2 = bounds.2.max(x);
            bounds.3 = bounds.3.max(y);
            first.get_or_insert((x, y, a, b));
        }
    }
    assert_eq!(
        count,
        0,
        "request {sequence}: {} must match every literal RGBA pixel in x=2..{}, y=2..38; mismatch bounds (inclusive)={bounds:?}, first={first:?}",
        ACTION_LABELS[index],
        width - 2
    );
    assert!(
        actual.chunks_exact(4).any(is_action_ink),
        "request {sequence}: visible action needs real ink"
    );
}

fn assert_solid_pixel(frame: &PixelFrame, x: u32, y: u32, srgb: u32, sequence: u64) {
    // Match the linear 8-bit intermediate followed by the final sRGB blit, as documented by
    // fret-render-wgpu/tests/output_srgb_transfer_conformance.rs. These samples contain no ink.
    let linear = Color::from_srgb_hex_rgb(srgb);
    let quantized = Color {
        r: (linear.r * 255.0).round() / 255.0,
        g: (linear.g * 255.0).round() / 255.0,
        b: (linear.b * 255.0).round() / 255.0,
        a: 1.0,
    };
    let [_, r, g, b] = quantized.to_srgb_hex_rgb().to_be_bytes();
    let expected = [r, g, b, 255];
    let actual = pixel(frame, x, y);
    assert_eq!(
        actual[3], 255,
        "request {sequence}: opaque sample ({x},{y})"
    );
    assert!(
        actual
            .iter()
            .zip(expected)
            .all(|(&a, b)| a.abs_diff(b) <= 1),
        "request {sequence}: ordered sample ({x},{y})={actual:?}, expected {expected:?} from #{srgb:06x}"
    );
}

#[test]
#[ignore = "manual required-adapter nested overlay focus/barrier/glyph pixels; offscreen GPU, no OS surface"]
fn native_manifest_nested_overlay_cycles_preserve_focus_barriers_and_ordered_pixels() {
    assert_eq!(std::env::var("FRET_TEXT_SYSTEM_FONTS").as_deref(), Ok("0"));
    assert_eq!(
        std::env::var("FRET_TEXT_RELEASED_BLOB_CACHE_ENTRIES").as_deref(),
        Ok("0")
    );
    assert_eq!(SIZE, (320, 240));
    assert_eq!(crate::overlay::CYCLE_REQUESTS, 16);
    let observed = Rc::new(RefCell::new(Observations::default()));
    let signals = Rc::new(WorkloadSignals {
        nested_overlay: Some(Rc::default()),
        ..Default::default()
    });
    let context = required_hardware_context();
    let literals = literal_action_bands(&context);
    let mut inner = WgpuBackend::from_context(context);
    configure_manifest_fixture_renderer(inner.renderer_mut());
    crate::font_environment::configure(inner.renderer_mut()).expect("fixed bundled overlay fonts");
    inner.renderer_mut().set_perf_enabled(true);
    let id = AppWindowId::from(KeyData::from_ffi((1 << 32) | 29));
    let mut port = NativeLifecyclePort::new();
    port.register_opaque(
        id,
        OpaqueTarget(Rc::clone(&observed)),
        SurfaceMetrics::initial(320, 240),
        OffscreenBackend {
            inner,
            observed: Rc::clone(&observed),
            unrelated_image: None,
            _renderer_drop_observation: RendererDropObservation(Rc::clone(&observed)),
        },
    )
    .unwrap_or_else(|_| panic!("register nested overlay offscreen target"));
    port.bind_registered_target(id)
        .unwrap_or_else(|_| panic!("bind nested overlay offscreen target"));
    let mut lifecycle = ApplicationLifecycleBootstrap::new(port)
        .attach_ui()
        .unwrap_or_else(|_| panic!("attach nested overlay UI"));
    let opened = lifecycle.open_initial_window_batch(
        vec![LifecycleInitialWindowRequest::new(
            LifecycleWindowRequest::new(
                id,
                ScopeKey::from_u128(0x26_0e02),
                "nested overlay offscreen",
                None,
            ),
            Workbench {
                rows: 3,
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
            let window = cx.window(0).expect("staged nested overlay Window");
            let root = cx.take_root(0).expect("staged Workbench");
            let members = vec![InitialWindowUiBatchMember::new(
                window.platform_window(),
                Rect::new(Point::default(), Size::new(Px(320.0), Px(240.0))),
                "nested-overlay-offscreen",
                root,
            )];
            let (port, authorization) = cx.take_port_and_ui_authorization().unwrap();
            port.ui_mut()
                .publish_initial_window_batch(authorization, members)
                .into_lifecycle_outcome(|_| LifecyclePortError::new(0x26_0e02))
        },
    );
    let window = match opened {
        LifecycleInitialWindowBatchOpenOutcome::Committed { windows } => {
            assert_eq!(windows.len(), 1);
            windows[0]
        }
        _ => panic!("nested overlay Workbench must commit"),
    };
    let mut frames = NativeLifecycleFrameDriver::default();
    let initial = frames
        .drive_window(&mut lifecycle, window)
        .expect("initial overlay workload GPU pixels");
    assert_eq!(initial.frame_sequence(), 1);
    assert!(!initial.report().input_progress());
    assert!(initial.report().render_progress() && initial.report().present_progress());
    assert_eq!(frames.pending_input_count(window), 0);
    assert!(!lifecycle.recovery_requested());
    {
        let o = observed.borrow();
        assert_eq!(o.frames.len(), 1);
        assert_eq!(o.render_calls, 1);
        assert_eq!(o.frames[0].sequence, 1);
        assert_eq!(o.frames[0].metrics, SurfaceMetrics::initial(320, 240));
        assert!(!signals.panel_created.get());
    }
    let position = Point::new(Px(20.0), Px(20.0));
    for event in [
        PointerEvent::Down {
            pointer_id: PointerId(1),
            position,
            button: MouseButton::Left,
            modifiers: Default::default(),
            click_count: 1,
            pointer_type: PointerType::Mouse,
        },
        PointerEvent::Up {
            pointer_id: PointerId(1),
            position,
            button: MouseButton::Left,
            modifiers: Default::default(),
            is_click: true,
            click_count: 1,
            pointer_type: PointerType::Mouse,
        },
    ] {
        frames.enqueue_window_event(window, Event::Pointer(event));
    }
    let setup = frames
        .drive_window(&mut lifecycle, window)
        .expect("create the real LocalPanel and read back baseline");
    assert_eq!(setup.frame_sequence(), 2);
    assert!(setup.report().input_progress() && setup.report().publication_progress());
    assert!(setup.report().render_progress() && setup.report().present_progress());
    assert_eq!(frames.pending_input_count(window), 0);
    assert!(!lifecycle.recovery_requested());
    assert!(signals.panel_created.get());
    assert_eq!(
        *signals
            .nested_overlay
            .as_ref()
            .expect("opted-in overlay observations")
            .borrow(),
        OverlaySnapshot::default()
    );
    assert_eq!(signals.local_updates.get(), 0);
    assert_eq!(signals.scene_updates.get(), 0);
    {
        let o = observed.borrow();
        assert_eq!(o.frames.len(), 2);
        assert_eq!(o.render_calls, 2);
        assert_eq!(o.frames[1].sequence, 2);
        assert_eq!(o.frames[1].coordinates, o.frames[0].coordinates);
        assert_eq!(o.frames[1].metrics, o.frames[0].metrics);
        assert_solid_pixel(&o.frames[1], 100, 70, 0x171b24, 0);
        assert_solid_pixel(&o.frames[1], 200, 140, 0x222936, 0);
        assert_solid_pixel(&o.frames[1], 300, 220, 0x171b24, 0);
    }

    for (index, &(parent_open, child_open, counts, parent_reason, child_reason)) in
        STATES.iter().enumerate()
    {
        let sequence = index as u64 + 1;
        let step = index % 16;
        let expected = OverlaySnapshot {
            parent_open,
            child_open,
            parent_actions: counts[0],
            child_actions: counts[1],
            parent_dismissals: counts[2],
            child_dismissals: counts[3],
            parent_closes: counts[4],
            child_closes: counts[5],
            parent_last_dismissal: parent_reason,
            child_last_dismissal: child_reason,
        };
        let request =
            crate::overlay::request(sequence).expect("fixed nested overlay input request");
        assert_eq!(
            request.step, STEPS[step],
            "request {sequence}: fixed input order"
        );
        // Pointer and Enter packets include Down/Up; Escape dismisses on its single KeyDown.
        let input_count = if matches!(step, 4 | 10 | 11) { 1 } else { 2 };
        assert_eq!(
            request.events.len(),
            input_count,
            "request {sequence}: portable event packet"
        );
        // Only portable script events enter the owner. Neither expected nor observed state does.
        for event in request.events {
            frames.enqueue_window_event(window, event);
        }
        assert_eq!(frames.pending_input_count(window), input_count);
        let outcome = frames
            .drive_window(&mut lifecycle, window)
            .expect("nested overlay GPU submission, completion and readback");
        assert_eq!(outcome.frame_sequence(), sequence + 2);
        assert!(outcome.report().input_progress() && outcome.report().publication_progress());
        assert!(outcome.report().render_progress() && outcome.report().present_progress());
        assert!(!outcome.needs_redraw());
        assert_eq!(outcome.dropped_stale_completions(), 0);
        assert_eq!(frames.pending_input_count(window), 0);
        assert_eq!(frames.rejected_completion_count(), 0);
        assert!(!lifecycle.recovery_requested());
        assert_eq!(
            *signals
                .nested_overlay
                .as_ref()
                .expect("opted-in overlay observations")
                .borrow(),
            expected,
            "request {sequence}: {} at its completed GPU frame",
            STEPS[step]
        );
        // OutsidePress must not activate the parent action or the all-dirty Workbench underlay.
        // The complete literal table also rejects unintended parent/child counter increments.
        assert_eq!(
            signals.local_updates.get(),
            0,
            "request {sequence}: blocked local control"
        );
        assert_eq!(
            signals.scene_updates.get(),
            0,
            "request {sequence}: blocked all-dirty underlay"
        );
        let o = observed.borrow();
        assert_eq!(o.render_calls, index + 3, "one render per native turn");
        assert_eq!(
            o.frames.len(),
            index + 3,
            "one physically completed readback per render"
        );
        assert_eq!(o.release_started, 0);
        assert_eq!(o.release_acknowledged, 0);
        assert_eq!(o.targets_dropped, 0);
        assert_eq!(o.renderers_dropped, 0);
        let baseline = &o.frames[1];
        let current = o.frames.last().expect("completed overlay pixels");
        assert_eq!(current.sequence, sequence + 2, "exact RenderFrame identity");
        assert_eq!(current.coordinates, baseline.coordinates);
        assert_eq!(current.metrics, SurfaceMetrics::initial(320, 240));
        assert_eq!(current.metrics.scale_factor(), 1.0);
        assert_eq!(current.chunk_count, 1, "complete authored Window manifest");
        assert!(current.text_ops > 0 && !current.text_blob_ids.is_empty());
        if child_open {
            assert!(parent_open);
            assert_solid_pixel(current, 100, 70, 0x246345, sequence);
            assert_solid_pixel(current, 200, 140, 0x302018, sequence);
            assert_solid_pixel(current, 300, 220, 0x302018, sequence);
        } else if parent_open {
            assert_solid_pixel(current, 100, 70, 0x234369, sequence);
            assert_solid_pixel(current, 200, 140, 0x234369, sequence);
            assert_solid_pixel(current, 300, 220, 0x101820, sequence);
        } else {
            for (x, y) in [(100, 70), (200, 140), (300, 220)] {
                assert_eq!(
                    pixel(current, x, y),
                    pixel(baseline, x, y),
                    "request {sequence}: restored sample ({x},{y})"
                );
            }
            let below_controls = (80 * SIZE.0 * 4) as usize;
            assert!(
                current.rgba[below_controls..] == baseline.rgba[below_controls..],
                "request {sequence}: closing the parent must restore every RGBA byte at y>=80; only the focus-control band is excluded"
            );
            assert_eq!(
                current.text_ops, baseline.text_ops,
                "closed overlays retire their scene text"
            );
        }
        if parent_open {
            // Reference selection uses only this test's absolute literal counter table.
            let literal = if child_open {
                3 + counts[1] as usize
            } else {
                counts[0] as usize
            };
            assert_action_pixels(current, &literals[literal], literal, sequence);
            if matches!(step, 1 | 3) {
                let previous = &o.frames[o.frames.len() - 2];
                let before = action_band(&previous.rgba, ACTION_WIDTHS[literal]);
                let after = action_band(&current.rgba, ACTION_WIDTHS[literal]);
                assert!(
                    before
                        .chunks_exact(4)
                        .zip(after.chunks_exact(4))
                        .any(|(a, b)| is_action_ink(a) != is_action_ink(b)),
                    "request {sequence}: focused Enter must visibly change the {} counter glyph",
                    STEPS[step]
                );
            }
        }
    }

    assert_eq!(frames.pending_input_count(window), 0);
    assert!(!lifecycle.recovery_requested());
    assert!(matches!(
        lifecycle.close_window(window),
        LifecycleWindowCloseOutcome::Closed { .. }
    ));
    assert!(lifecycle.window_for_platform(id).is_none());
    assert!(!lifecycle.recovery_requested());
    {
        let o = observed.borrow();
        assert_eq!(o.frames.len(), 34);
        assert_eq!(o.render_calls, 34);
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
    assert_eq!(o.release_acknowledged, 1);
    assert_eq!(o.targets_dropped, 1);
    assert_eq!(o.renderers_dropped, 1);
    println!(
        "nested-overlay: authored Workbench, 32 portable requests, exact native/GPU frame IDs, focused Enter actions and restored triggers, topmost Escape/OutsidePress barriers, ordered opaque content/backdrop pixels, strict independent literal action glyphs, exact y>=80 close restoration and zero blobs before one release acknowledgment; hardware completion/readback on offscreen textures, no OS surface, physical input, external focus golden, recovery or timing/memory verdict"
    );
}
