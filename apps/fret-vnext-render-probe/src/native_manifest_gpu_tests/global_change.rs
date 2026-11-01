//! Prospective contract-v2 GPU checks; literal submissions are separate from lifecycle frames.
//!
//! The reference owns its renderer and derives metrics only from its own fixed font service.
//! It still shares renderer/shaper/font implementations with the UI: common errors need an
//! external golden. These checks do not establish OS-surface, timing, memory, or recovery results.

use super::*;
use crate::global_change::Input;
use crate::report::GlobalSnapshot;
use crate::workload::{Workbench, WorkloadSignals};
use fret_core::{
    Corners, DrawOrder, Edges, SceneChunkManifest, SceneChunkManifestEntry, SceneRecording,
    TextConstraints, TextInput, TextLineHeightPolicy, TextMetrics, TextService, TextStyle,
};
use fret_host_winit::NativeLifecycleFrameOutcome;
use fret_render::MetricsUpdateOutcome;
use fret_render_wgpu::Renderer;
use fret_runtime::lifecycle::{
    LifecycleApplicationStartupOutcome, LifecycleInitialApplicationResources,
};
use fret_ui::environment::THEME;

struct LiteralTheme {
    name: &'static str,
    font_size: f32,
    line_height: f32,
    foreground: u32,
    surface: u32,
    row_height: u32,
}

const BASE: LiteralTheme = LiteralTheme {
    name: "probe-base",
    font_size: 13.0,
    line_height: 16.0,
    foreground: 0xd7dee9,
    surface: 0x171b24,
    row_height: 22,
};
const LARGE: LiteralTheme = LiteralTheme {
    name: "probe-large",
    font_size: 19.0,
    line_height: 26.0,
    foreground: 0xf4cd82,
    surface: 0x34304b,
    row_height: 32,
};
const STEPS: [&str; 4] = ["theme_large", "resize_narrow", "theme_base", "resize_wide"];

// Absolute Theme revision, control count, typography/colors, physical size, metrics revision.
// Neither request.expected nor request.expected_size supplies any acceptance value.
type StateRow = (u64, u64, &'static LiteralTheme, (u32, u32), u64);
const STATES: [StateRow; 8] = [
    (3, 1, &LARGE, (960, 640), 1),
    (3, 1, &LARGE, (800, 560), 2),
    (4, 2, &BASE, (800, 560), 2),
    (4, 2, &BASE, (960, 640), 3),
    (5, 3, &LARGE, (960, 640), 3),
    (5, 3, &LARGE, (800, 560), 4),
    (6, 4, &BASE, (800, 560), 4),
    (6, 4, &BASE, (960, 640), 5),
];
const FIXTURES: [(&LiteralTheme, (u32, u32)); 4] = [
    (&BASE, (960, 640)),
    (&BASE, (800, 560)),
    (&LARGE, (960, 640)),
    (&LARGE, (800, 560)),
];

fn snapshot(theme: &LiteralTheme, revision: u64, updates: u64) -> GlobalSnapshot {
    GlobalSnapshot {
        theme_revision: revision,
        theme_name: theme.name.into(),
        font_size: theme.font_size,
        line_height: theme.line_height,
        foreground_srgb: theme.foreground,
        surface_srgb: theme.surface,
        control_updates: updates,
    }
}

fn click(y: f32) -> [Event; 2] {
    let position = Point::new(Px(20.0), Px(y));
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

fn assert_turn(outcome: NativeLifecycleFrameOutcome, sequence: u64, has_input: bool) {
    assert_eq!(outcome.frame_sequence(), sequence);
    assert_eq!(outcome.report().input_progress(), has_input);
    assert!(outcome.report().render_progress() && outcome.report().present_progress());
    assert!(!outcome.needs_redraw());
    assert_eq!(outcome.dropped_stale_completions(), 0);
}

fn is_ink(pixel: &[u8]) -> bool {
    pixel[0] > 150 && pixel[1] > 140 && pixel[2] > 80 && pixel[3] == 255
}

fn assert_region_equal(
    actual: (&[u8], (u32, u32)),
    expected: (&[u8], (u32, u32)),
    bounds: [u32; 4],
    expected_origin: (u32, u32),
    reason: &str,
) {
    let (actual, size) = actual;
    let (expected, expected_size) = expected;
    let [left, top, right, bottom] = bounds;
    assert_eq!(actual.len(), (size.0 * size.1 * 4) as usize);
    assert_eq!(
        expected.len(),
        (expected_size.0 * expected_size.1 * 4) as usize
    );
    assert!(left < right && top < bottom && right <= size.0 && bottom <= size.1);
    let (expected_x, expected_y) = expected_origin;
    assert!(expected_x + right - left <= expected_size.0);
    assert!(expected_y + bottom - top <= expected_size.1);
    let mut count = 0;
    let mut mismatch_bounds = (right, bottom, 0, 0);
    let mut first = None;
    for y in top..bottom {
        let a_start = ((y * size.0 + left) * 4) as usize;
        let b_start = (((expected_y + y - top) * expected_size.0 + expected_x) * 4) as usize;
        let length = ((right - left) * 4) as usize;
        for (column, (a, b)) in actual[a_start..a_start + length]
            .chunks_exact(4)
            .zip(expected[b_start..b_start + length].chunks_exact(4))
            .enumerate()
        {
            if a != b {
                let x = left + column as u32;
                count += 1;
                mismatch_bounds.0 = mismatch_bounds.0.min(x);
                mismatch_bounds.1 = mismatch_bounds.1.min(y);
                mismatch_bounds.2 = mismatch_bounds.2.max(x);
                mismatch_bounds.3 = mismatch_bounds.3.max(y);
                first.get_or_insert((x, y, a, b));
            }
        }
    }
    assert_eq!(
        count, 0,
        "{reason}: byte-exact region {bounds:?} against origin {expected_origin:?}; differing pixels={count}, inclusive bounds={mismatch_bounds:?}, first={first:?}"
    );
}

fn region_has_ink(rgba: &[u8], size: (u32, u32), bounds: [u32; 4]) -> bool {
    let [left, top, right, bottom] = bounds;
    (top..bottom).any(|y| {
        let start = ((y * size.0 + left) * 4) as usize;
        let end = ((y * size.0 + right) * 4) as usize;
        rgba[start..end].chunks_exact(4).any(is_ink)
    })
}

pub(super) fn assert_solid(frame: &PixelFrame, x: u32, y: u32, srgb: u32) {
    // The linear 8-bit intermediate is quantized before the explicit final sRGB transfer.
    let linear = Color::from_srgb_hex_rgb(srgb);
    let quantized = Color {
        r: (linear.r * 255.0).round() / 255.0,
        g: (linear.g * 255.0).round() / 255.0,
        b: (linear.b * 255.0).round() / 255.0,
        a: 1.0,
    };
    let [_, r, g, b] = quantized.to_srgb_hex_rgb().to_be_bytes();
    let actual = pixel(frame, x, y);
    assert_eq!(actual[3], 255);
    assert!(
        actual
            .iter()
            .zip([r, g, b, 255])
            .all(|(&a, b)| a.abs_diff(b) <= 1),
        "GPU frame {}: solid ({x},{y})={actual:?}, expected #{srgb:06x} after linear quantization",
        frame.sequence
    );
}

fn literal_quad(scene: &mut SceneRecording, rect: Rect, srgb: u32) {
    scene.push(SceneOp::Quad {
        order: DrawOrder(0),
        rect,
        background: Color::from_srgb_hex_rgb(srgb).into(),
        border: Edges::all(Px(0.0)),
        border_paint: Color::TRANSPARENT.into(),
        corner_radii: Corners::all(Px(0.0)),
    });
}

fn literal_text(scene: &mut SceneRecording, blob: TextBlobId, x: f32, y: f32, srgb: u32) {
    scene.push(SceneOp::Text {
        order: DrawOrder(0),
        origin: Point::new(Px(x), Px(y)),
        text: blob,
        paint: Color::from_srgb_hex_rgb(srgb).into(),
        outline: None,
        shadow: None,
    });
}

fn literal_run(
    renderer: &mut Renderer,
    owned: &mut Vec<TextBlobId>,
    text: &str,
    style: &TextStyle,
    max_width: f32,
) -> (TextBlobId, TextMetrics) {
    let (blob, metrics) = renderer.prepare(
        &TextInput::plain(text, style.clone()),
        TextConstraints {
            max_width: Some(Px(max_width)),
            ..Default::default()
        },
    );
    assert!((metrics.size.height.0 - style.line_height.unwrap().0).abs() <= 0.01);
    assert!(metrics.baseline.0 > 0.0 && metrics.baseline.0 <= metrics.size.height.0);
    owned.push(blob);
    (blob, metrics)
}

fn literal_frames(context: &WgpuContext) -> [Vec<u8>; 4] {
    // No Workbench, script, actual Theme, UI bounds, or observation enters this renderer.
    let mut renderer = Renderer::new(&context.adapter, &context.device);
    crate::font_environment::configure(&mut renderer).expect("fixed independent global fonts");
    renderer.set_perf_enabled(true);
    std::array::from_fn(|index| {
        let (theme, size) = FIXTURES[index];
        let style = TextStyle {
            size: Px(theme.font_size),
            line_height: Some(Px(theme.line_height)),
            line_height_policy: TextLineHeightPolicy::FixedFromStyle,
            ..Default::default()
        };
        renderer.begin_text_diagnostics_frame();
        let mut owned = Vec::new();
        let bounds = Rect::new(
            Point::default(),
            Size::new(Px(size.0 as f32), Px(size.1 as f32)),
        );
        let mut scene = SceneRecording::default();
        literal_quad(&mut scene, bounds, theme.surface);
        let (chrome, chrome_metrics) = literal_run(
            &mut renderer,
            &mut owned,
            "Fret vNext — scene revision 0",
            &style,
            size.0 as f32,
        );
        // The pressable's passive label retains its natural line box, starting at y=0.
        literal_text(
            &mut scene,
            chrome,
            0.0,
            chrome_metrics.baseline.0,
            theme.foreground,
        );
        let bullet_width = renderer
            .measure(
                &TextInput::plain("●", style.clone()),
                TextConstraints::default(),
            )
            .size
            .width
            .0
            .ceil();
        assert!(bullet_width > 2.0 && bullet_width < 24.0);
        let (bullet, bullet_metrics) =
            literal_run(&mut renderer, &mut owned, "●", &style, bullet_width);
        for row in 0..32 {
            let top = (80 + row * theme.row_height) as f32;
            literal_quad(
                &mut scene,
                Rect::new(
                    Point::new(Px(0.0), Px(top)),
                    Size::new(Px(size.0 as f32), Px(theme.row_height as f32)),
                ),
                if row.is_multiple_of(2) {
                    0x222936
                } else {
                    0x293140
                },
            );
            let label = format!("Retained row {row:05} — scene 0");
            let natural = renderer.measure(
                &TextInput::plain(label.as_str(), style.clone()),
                TextConstraints::default(),
            );
            // ADR 0251 D4 covers unconstrained Auto/Word allocation to a device pixel.
            // At this fixed 1x scale, SpaceBetween anchors the ceil-width label at W - width.
            let label_allocation_width = natural.size.width.0.ceil();
            let left = size.0 as f32 - label_allocation_width;
            assert!(left >= size.0 as f32 - 320.0 && left >= 480.0);
            let (label, metrics) = literal_run(
                &mut renderer,
                &mut owned,
                &label,
                &style,
                label_allocation_width,
            );
            // The filled row stretches both line boxes to 22/32; center placement adds 3px.
            literal_text(
                &mut scene,
                bullet,
                0.0,
                top + 3.0 + bullet_metrics.baseline.0,
                theme.foreground,
            );
            literal_text(
                &mut scene,
                label,
                left,
                top + 3.0 + metrics.baseline.0,
                theme.foreground,
            );
        }
        let mut manifest = SceneChunkManifest::default();
        manifest.push(SceneChunkManifestEntry::new(
            scene.into(),
            bounds,
            Point::default(),
        ));
        let surface = texture(&context.device, SurfaceMetrics::initial(size.0, size.1));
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
                viewport_size: size,
            },
        );
        let perf = renderer
            .take_last_frame_perf_snapshot()
            .expect("literal global renderer counters");
        assert_eq!(perf.render_scene_source_chunk_manifest_frames, 1);
        assert_eq!(perf.render_scene_source_flat_compat_frames, 0);
        assert!(perf.text_draw_calls > 0);
        assert_eq!(perf.text_scene_resource_missing_glyph_resources, 0);
        assert_eq!(
            renderer
                .text_diagnostics_snapshot(FrameId(index as u64 + 1))
                .frame_missing_glyphs,
            0
        );
        let rgba = submit_readback(context, &surface, commands, validation);
        drop(manifest);
        for blob in owned {
            renderer.release(blob);
        }
        assert_eq!(
            renderer
                .text_diagnostics_snapshot(FrameId(index as u64 + 1))
                .blobs_live,
            0
        );
        rgba
    })
}

fn assert_scene(frame: &PixelFrame, literal: &[u8], theme: &LiteralTheme, size: (u32, u32)) {
    assert_eq!(frame.metrics.physical_size(), size);
    assert_eq!(frame.metrics.scale_factor(), 1.0);
    // Rows fill the viewport: these fixed control-band samples expose the root surface.
    assert_solid(frame, 500, 20, theme.surface);
    assert_solid(frame, 500, 60, theme.surface);
    assert_region_equal(
        (&frame.rgba, size),
        (literal, size),
        [2, 2, 480, 38],
        (2, 2),
        "literal chrome typography/foreground",
    );
    // Boundary antialiasing blends with the surface; compare its literal quad, not solid paint.
    assert_region_equal(
        (&frame.rgba, size),
        (literal, size),
        [300, 80, 301, size.1 - 2],
        (300, 80),
        "literal row background at every scanline, including antialiased boundaries",
    );
    for y in 80..size.1 - 2 {
        let row = (y - 80) / theme.row_height;
        if (y - 80) % theme.row_height == theme.row_height / 2 {
            assert_solid(
                frame,
                300,
                y,
                if row.is_multiple_of(2) {
                    0x222936
                } else {
                    0x293140
                },
            );
        }
    }
    for row in 0..32 {
        let top = 80 + row * theme.row_height;
        let bottom = top + theme.row_height;
        if bottom > size.1 {
            break;
        }
        // Predeclared interiors: row zero is y=82..100 (A) or y=82..110 (B).
        // All fully visible rows use the same literal translation, never observed bounds.
        for band in [
            [2, top + 2, 24, bottom - 2],
            [size.0 - 320, top + 2, size.0 - 2, bottom - 2],
        ] {
            assert!(
                region_has_ink(literal, size, band),
                "literal row {row}: visible glyphs in {band:?}"
            );
            assert_region_equal(
                (&frame.rgba, size),
                (literal, size),
                band,
                (band[0], band[1]),
                &format!(
                    "GPU frame {}: literal row {row} glyph/color/line box",
                    frame.sequence
                ),
            );
            assert!(region_has_ink(&frame.rgba, size, band));
        }
    }
}

#[test]
#[ignore = "manual required-hardware global Theme/resize literal pixels at 960x640/800x560; offscreen GPU"]
fn native_manifest_global_change_cycles_update_theme_and_responsive_row_pixels() {
    assert_eq!(std::env::var("FRET_TEXT_SYSTEM_FONTS").as_deref(), Ok("0"));
    assert_eq!(
        std::env::var("FRET_TEXT_RELEASED_BLOB_CACHE_ENTRIES").as_deref(),
        Ok("0")
    );
    let observed = Rc::new(RefCell::new(Observations::default()));
    let signals = Rc::new(WorkloadSignals {
        global_change: Some(Rc::default()),
        ..Default::default()
    });
    let global = signals
        .global_change
        .as_ref()
        .expect("opted-in global observations");
    let context = required_hardware_context();
    let literals = literal_frames(&context);
    let mut inner = WgpuBackend::from_context(context);
    configure_manifest_fixture_renderer(inner.renderer_mut());
    crate::font_environment::configure(inner.renderer_mut()).expect("fixed authored global fonts");
    inner.renderer_mut().set_perf_enabled(true);
    let id = AppWindowId::from(KeyData::from_ffi((1 << 32) | 30));
    let mut port = NativeLifecyclePort::new();
    let mut metrics = SurfaceMetrics::initial(960, 640);
    port.register_opaque(
        id,
        OpaqueTarget(Rc::clone(&observed)),
        metrics,
        OffscreenBackend {
            inner,
            observed: Rc::clone(&observed),
            unrelated_image: None,
            _renderer_drop_observation: RendererDropObservation(Rc::clone(&observed)),
        },
    )
    .unwrap_or_else(|_| panic!("register global offscreen target"));
    port.bind_registered_target(id)
        .unwrap_or_else(|_| panic!("bind global offscreen target"));
    let mut bootstrap = ApplicationLifecycleBootstrap::new(port);
    let mut resources = LifecycleInitialApplicationResources::default();
    resources.push(THEME, crate::workload::global_change::initial_theme());
    assert!(matches!(
        bootstrap.install_application_resources_and_extensions(resources, Vec::new()),
        LifecycleApplicationStartupOutcome::Installed { change: None }
    ));
    let mut lifecycle = bootstrap
        .attach_ui()
        .unwrap_or_else(|_| panic!("attach global UI"));
    let opened = lifecycle.open_initial_window_batch(
        vec![LifecycleInitialWindowRequest::new(
            LifecycleWindowRequest::new(id, ScopeKey::from_u128(0x26_6102), "global GPU", None),
            Workbench {
                rows: 32,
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
            let window = cx.window(0).expect("staged global Window");
            let root = cx.take_root(0).expect("staged global Workbench");
            let members = vec![InitialWindowUiBatchMember::new(
                window.platform_window(),
                Rect::new(Point::default(), Size::new(Px(960.0), Px(640.0))),
                "global-gpu",
                root,
            )];
            let (port, authorization) = cx.take_port_and_ui_authorization().unwrap();
            port.ui_mut()
                .publish_initial_window_batch(authorization, members)
                .into_lifecycle_outcome(|_| LifecyclePortError::new(0x26_6102))
        },
    );
    let window = match opened {
        LifecycleInitialWindowBatchOpenOutcome::Committed { windows } => {
            assert_eq!(windows.len(), 1);
            windows[0]
        }
        _ => panic!("global Workbench must commit"),
    };
    let mut frames = NativeLifecycleFrameDriver::default();
    for sequence in 1..=2 {
        if sequence == 2 {
            for event in click(20.0) {
                frames.enqueue_window_event(window, event);
            }
            assert_eq!(frames.pending_input_count(window), 2);
        }
        let outcome = frames
            .drive_window(&mut lifecycle, window)
            .expect("initial/setup global GPU submission, completion and readback");
        assert_turn(outcome, sequence, sequence == 2);
        if sequence == 2 {
            assert!(outcome.report().publication_progress());
        }
        assert_eq!(frames.pending_input_count(window), 0);
        assert_eq!(frames.rejected_completion_count(), 0);
        assert!(!lifecycle.recovery_requested());
        assert_eq!(signals.panel_created.get(), sequence == 2);
        assert_eq!(global.snapshot(), snapshot(&BASE, 2, 0));
        let o = observed.borrow();
        assert_eq!(o.render_calls, sequence as usize);
        assert_eq!(o.frames.len(), sequence as usize);
        let current = o.frames.last().unwrap();
        assert_eq!(current.sequence, sequence);
        assert_eq!(current.metrics, metrics);
        assert_solid(current, 500, 20, 0x171b24);
        if sequence == 2 {
            assert_scene(current, &literals[0], &BASE, (960, 640));
        }
    }

    for (index, &(revision, updates, theme, size, metrics_revision)) in STATES.iter().enumerate() {
        let sequence = index as u64 + 1;
        let request = crate::global_change::request(sequence).expect("fixed global input request");
        assert_eq!(request.step, STEPS[index % 4]);
        let roots_before = signals.root_renders.get();
        let theme_change = index.is_multiple_of(2);
        let input_count = if theme_change { 2 } else { 1 };
        // Only the input enters the owners; script expected values are deliberately unused.
        match request.input {
            Input::ThemeClick => {
                assert!(theme_change, "literal input order");
                for event in click(60.0) {
                    frames.enqueue_window_event(window, event);
                }
            }
            Input::Resize(requested) => {
                assert!(!theme_change, "literal input order");
                assert_eq!(requested, size);
                let next = SurfaceMetrics::new(
                    SurfaceMetricsRevision::new(metrics.revision().get() + 1).unwrap(),
                    requested.0,
                    requested.1,
                    1.0,
                    RenderTargetColorSpace::Srgb,
                    true,
                )
                .unwrap();
                assert_eq!(next.revision().get(), metrics_revision);
                lifecycle
                    .with_window_target(window, |_, target| {
                        assert_eq!(target.renderer_mut().metrics(), metrics);
                        let applied = target.renderer_mut().update_metrics(next).unwrap();
                        assert!(matches!(
                            applied,
                            MetricsUpdateOutcome::Applied(update) if update.metrics() == next
                        ));
                    })
                    .expect("update the actual bound renderer metrics");
                metrics = next;
                frames.enqueue_window_event(
                    window,
                    Event::WindowResized {
                        width: Px(requested.0 as f32),
                        height: Px(requested.1 as f32),
                    },
                );
            }
        }
        assert_eq!(frames.pending_input_count(window), input_count);
        let outcome = frames
            .drive_window(&mut lifecycle, window)
            .expect("requested global GPU submission, completion and readback");
        assert_turn(outcome, sequence + 2, true);
        if theme_change {
            assert!(outcome.report().publication_progress());
            assert_eq!(
                signals.root_renders.get(),
                roots_before + 1,
                "Theme dependency invalidates the root without a root Entity update"
            );
        }
        assert_eq!(
            global.snapshot(),
            snapshot(theme, revision, updates),
            "request {sequence}: literal state at its completed GPU frame"
        );
        assert_eq!(signals.local_updates.get(), 0);
        assert_eq!(signals.scene_updates.get(), 0);
        assert_eq!(frames.pending_input_count(window), 0);
        assert_eq!(frames.rejected_completion_count(), 0);
        assert!(!lifecycle.recovery_requested());
        let o = observed.borrow();
        assert_eq!(o.render_calls, index + 3);
        assert_eq!(
            o.frames.len(),
            index + 3,
            "one completed readback per lifecycle render"
        );
        assert_eq!(
            (
                o.release_started,
                o.release_acknowledged,
                o.targets_dropped,
                o.renderers_dropped
            ),
            (0, 0, 0, 0)
        );
        let baseline = &o.frames[1];
        let previous = &o.frames[o.frames.len() - 2];
        let current = o.frames.last().unwrap();
        assert_eq!(
            current.sequence,
            sequence + 2,
            "actual RenderFrame identity"
        );
        assert_eq!(current.coordinates, baseline.coordinates);
        assert_eq!(current.metrics, metrics);
        assert_eq!(current.metrics.revision().get(), metrics_revision);
        assert_eq!(current.metrics.physical_size(), size);
        assert_eq!(current.chunk_count, 1, "complete authored Window manifest");
        assert!(current.text_ops > 0 && !current.text_blob_ids.is_empty());
        let literal_index = FIXTURES
            .iter()
            .position(|(t, s)| t.name == theme.name && *s == size)
            .unwrap();
        assert_scene(current, &literals[literal_index], theme, size);
        if theme_change {
            // Ink membership rejects a tint-only change with stale size/baseline/glyph coverage.
            assert!(
                (82..100).any(|y| (2..24)
                    .any(|x| is_ink(&pixel(current, x, y)) != is_ink(&pixel(previous, x, y)))),
                "request {sequence}: the bullet footprint must change with 13px/19px typography"
            );
        } else {
            let previous_size = previous.metrics.physical_size();
            assert_eq!(previous_size.0.abs_diff(size.0), 160);
            // Contract v2 fixed this crop before any execution. Never move it after a mismatch.
            assert_region_equal(
                (&current.rgba, size),
                (&previous.rgba, previous_size),
                [0, 80, 480, 550],
                (0, 80),
                &format!("request {sequence}: unchanged same-Theme bullet/background overlap"),
            );
            // A stale 960-wide UI merely clipped to 800 cannot satisfy this 160px translation.
            for row in 0..32 {
                let top = 82 + row * theme.row_height;
                let bottom = 78 + (row + 1) * theme.row_height;
                if bottom > 550 {
                    break;
                }
                assert_region_equal(
                    (&current.rgba, size),
                    (&previous.rgba, previous_size),
                    [size.0 - 320, top, size.0 - 2, bottom],
                    (previous_size.0 - 320, top),
                    &format!("request {sequence}: row {row} right glyphs translate exactly 160px"),
                );
            }
        }
        if matches!(index, 3 | 7) {
            assert_eq!(size, (960, 640));
            let below_controls = (80 * 960 * 4) as usize;
            assert!(
                current.rgba[below_controls..] == baseline.rgba[below_controls..],
                "request {sequence}: base-wide restoration must preserve every RGBA byte at y>=80"
            );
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
        assert_eq!(o.render_calls, 10);
        assert_eq!(o.frames.len(), 10);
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
    assert_eq!(o.frames.len(), 10);
    assert_eq!(o.release_acknowledged, 1);
    assert_eq!(o.targets_dropped, 1);
    assert_eq!(o.renderers_dropped, 1);
}
