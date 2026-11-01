//! Frozen contract-v1 Window transfer through ordinary Views and real lifecycle/GPU frames.
//!
//! Every request drives the input Window first and its sibling second. Both intermediate frame
//! records survive; acceptance after the pair does not imply cross-Window atomic publication.
//! Literal references share renderer/shaper/font implementations, but never UI layout or signals.
//! This is offscreen M4/Metal evidence, not native-surface, recovery, timing, or full-memory proof.

use super::*;
use crate::workload::window_transfer::{self as fixture, ScopeStamp, Signals, Snapshot};
use fret_core::{
    Corners, DrawOrder, Edges, SceneChunkManifest, SceneChunkManifestEntry, SceneRecording,
    TextConstraints, TextInput, TextLineHeightPolicy, TextService, TextStyle, Transform2D,
};
use fret_render_wgpu::Renderer;
use fret_runtime::entity::EntityId;
use fret_runtime::lifecycle::{
    ApplicationLifecycle, LifecycleApplicationStartupOutcome, LifecycleWindowEventOutcome,
    LifecycleWindowId,
};

const CONTRACT_BASE: &str = "281975b046cc7fe5bdf3019e06187ec27de2eb83";

// Side, Local label (None before setup), Movable label (None at an empty source).
// These are finite, hand-authored strings, not formatted from observed counts or scopes.
type LiteralState = (usize, Option<&'static str>, Option<&'static str>);
const LITERAL_STATES: [LiteralState; 23] = [
    (0, None, None),                                               // 0: initial A
    (0, Some("Local A 0 / scope 11"), Some("Moved 0 / scope 11")), // 1: setup A
    (1, None, None),                                               // 2: initial B
    (1, Some("Local B 0 / scope 22"), None),                       // 3: setup B
    (0, Some("Local A 0 / scope 11"), Some("Moved 1 / scope 11")), // 4
    (0, Some("Local A 1 / scope 11"), Some("Moved 1 / scope 11")), // 5
    (0, Some("Local A 1 / scope 11"), None),                       // 6
    (1, Some("Local B 0 / scope 22"), Some("Moved 1 / scope 22")), // 7
    (1, Some("Local B 0 / scope 22"), Some("Moved 2 / scope 22")), // 8
    (0, Some("Local A 1 / scope 12"), None),                       // 9
    (1, Some("Local B 1 / scope 22"), Some("Moved 2 / scope 22")), // 10
    (1, Some("Local B 1 / scope 22"), None),                       // 11
    (0, Some("Local A 1 / scope 12"), Some("Moved 2 / scope 12")), // 12
    (0, Some("Local A 1 / scope 12"), Some("Moved 3 / scope 12")), // 13
    (0, Some("Local A 2 / scope 12"), Some("Moved 3 / scope 12")), // 14
    (0, Some("Local A 2 / scope 12"), None),                       // 15
    (1, Some("Local B 1 / scope 22"), Some("Moved 3 / scope 22")), // 16
    (1, Some("Local B 1 / scope 22"), Some("Moved 4 / scope 22")), // 17
    (0, Some("Local A 2 / scope 13"), None),                       // 18
    (1, Some("Local B 2 / scope 22"), Some("Moved 4 / scope 22")), // 19
    (1, Some("Local B 2 / scope 22"), None),                       // 20
    (0, Some("Local A 2 / scope 13"), Some("Moved 4 / scope 13")), // 21
    (0, Some("Local A 2 / scope 13"), Some("Moved 5 / scope 13")), // 22: frame 37
];

// Active side, child count, Local counts, A scope, move revision, last-authored scopes.
// The scopes are public read outcomes, not a claim about raw Resource slot identities.
type ExpectedState = (usize, u64, [u64; 2], u64, u64, [Option<u64>; 2]);
const SETUP_STATE: ExpectedState = (0, 0, [0, 0], 11, 0, [Some(11), None]);
const PAIR_STATES: [ExpectedState; 16] = [
    (0, 1, [0, 0], 11, 0, [Some(11), None]),
    (0, 1, [1, 0], 11, 0, [Some(11), None]),
    (1, 1, [1, 0], 11, 1, [Some(11), Some(22)]),
    (1, 1, [1, 0], 11, 1, [Some(11), Some(22)]),
    (1, 2, [1, 0], 11, 1, [Some(11), Some(22)]),
    (1, 2, [1, 0], 12, 1, [Some(11), Some(22)]),
    (1, 2, [1, 1], 12, 1, [Some(11), Some(22)]),
    (0, 2, [1, 1], 12, 2, [Some(12), Some(22)]),
    (0, 3, [1, 1], 12, 2, [Some(12), Some(22)]),
    (0, 3, [2, 1], 12, 2, [Some(12), Some(22)]),
    (1, 3, [2, 1], 12, 3, [Some(12), Some(22)]),
    (1, 3, [2, 1], 12, 3, [Some(12), Some(22)]),
    (1, 4, [2, 1], 12, 3, [Some(12), Some(22)]),
    (1, 4, [2, 1], 13, 3, [Some(12), Some(22)]),
    (1, 4, [2, 2], 13, 3, [Some(12), Some(22)]),
    (0, 4, [2, 2], 13, 4, [Some(13), Some(22)]),
];
const PAIR_REFERENCES: [[usize; 2]; 16] = [
    [4, 3],
    [5, 3],
    [6, 7],
    [6, 7],
    [6, 8],
    [9, 8],
    [9, 10],
    [12, 11],
    [13, 11],
    [14, 11],
    [15, 16],
    [15, 16],
    [15, 17],
    [18, 17],
    [18, 19],
    [21, 20],
];
// Last actual Movable handler read, retained across moves and unrelated/empty-source inputs.
const PAIR_ACTION_SCOPES: [(usize, u64); 16] = [
    (0, 11),
    (0, 11),
    (0, 11),
    (0, 11),
    (1, 22),
    (1, 22),
    (1, 22),
    (1, 22),
    (0, 12),
    (0, 12),
    (0, 12),
    (0, 12),
    (1, 22),
    (1, 22),
    (1, 22),
    (1, 22),
];
const INPUTS: [(&str, usize, f32, f32); 8] = [
    ("child_A", 0, 20.0, 140.0),
    ("local_A", 0, 20.0, 100.0),
    ("move_A_to_B", 0, 20.0, 60.0),
    ("empty_source_A", 0, 20.0, 140.0),
    ("child_B", 1, 20.0, 140.0),
    ("scope_A_only", 0, 180.0, 60.0),
    ("local_B", 1, 20.0, 100.0),
    ("move_B_to_A", 1, 20.0, 60.0),
];
const REGIONS: [(&str, [u32; 4]); 6] = [
    ("header glyphs and background", [0, 0, 320, 40]),
    ("setup/move glyphs and background", [0, 40, 160, 80]),
    ("scope-control glyphs and background", [160, 40, 320, 80]),
    ("Local glyphs and background", [0, 80, 320, 120]),
    ("Movable or complete blank source", [0, 120, 320, 160]),
    ("complete blank tail", [0, 160, 320, 240]),
];

#[derive(Default, serde::Serialize)]
struct ReferenceAccounting {
    renderer_submissions: usize,
    readback_copy_submissions: usize,
    completed_readbacks: usize,
}

struct Literals {
    rgba: [Vec<u8>; 23],
    accounting: ReferenceAccounting,
}

fn literal_quad(scene: &mut SceneRecording, bounds: [f32; 4], srgb: u32) {
    let [x, y, width, height] = bounds;
    scene.push(SceneOp::Quad {
        order: DrawOrder(0),
        rect: Rect::new(Point::new(Px(x), Px(y)), Size::new(Px(width), Px(height))),
        background: Color::from_srgb_hex_rgb(srgb).into(),
        border: Edges::all(Px(0.0)),
        border_paint: Color::TRANSPARENT.into(),
        corner_radii: Corners::all(Px(0.0)),
    });
}

fn literal_label(
    renderer: &mut Renderer,
    scene: &mut SceneRecording,
    owned: &mut Vec<TextBlobId>,
    text: &str,
    bounds: [f32; 3],
    srgb: u32,
) {
    let [x, y, width] = bounds;
    let (blob, metrics) = renderer.prepare(
        &TextInput::plain(
            text,
            TextStyle {
                size: Px(13.0),
                line_height: Some(Px(16.0)),
                line_height_policy: TextLineHeightPolicy::FixedFromStyle,
                ..Default::default()
            },
        ),
        TextConstraints {
            max_width: Some(Px(width)),
            ..Default::default()
        },
    );
    assert_eq!(metrics.size.height.0, 16.0, "literal fixed line box");
    assert!(metrics.baseline.0 > 0.0 && metrics.baseline.0 <= 16.0);
    assert!(metrics.size.width.0 <= width, "no literal label wraps");
    owned.push(blob);
    // Each label is top=0 in an explicitly 16px-high parent-local line box. Only this
    // independent font service supplies its baseline; no UI bounds or handles enter here.
    scene.push(SceneOp::PushTransform {
        transform: Transform2D::translation(Point::new(Px(x), Px(y))),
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
}

fn literal_frames(context: &WgpuContext) -> Literals {
    // Finish and drop this renderer before constructing either actual UI renderer. Reference
    // shaping, atlas uploads, render calls and copies cannot warm either actual renderer's cache.
    let mut renderer = Renderer::new(&context.adapter, &context.device);
    let fonts = crate::font_environment::configure(&mut renderer)
        .expect("fixed independent Window-transfer fonts");
    renderer.set_perf_enabled(true);
    let mut accounting = ReferenceAccounting::default();
    let rgba = std::array::from_fn(|index| {
        let (side, local, movable) = LITERAL_STATES[index];
        renderer.begin_text_diagnostics_frame();
        let mut scene = SceneRecording::default();
        let mut owned = Vec::new();
        literal_quad(
            &mut scene,
            [0.0, 0.0, 320.0, 240.0],
            [0x171b24, 0x241b17][side],
        );
        literal_label(
            &mut renderer,
            &mut scene,
            &mut owned,
            ["Window A", "Window B"][side],
            [0.0, 0.0, 320.0],
            0xd7dee9,
        );
        literal_label(
            &mut renderer,
            &mut scene,
            &mut owned,
            if local.is_some() {
                "Move child"
            } else {
                "Set up"
            },
            [0.0, 40.0, 160.0],
            0xd7dee9,
        );
        literal_label(
            &mut renderer,
            &mut scene,
            &mut owned,
            "Scope +1",
            [160.0, 40.0, 160.0],
            0xd7dee9,
        );
        if let Some(label) = local {
            literal_quad(
                &mut scene,
                [0.0, 80.0, 320.0, 40.0],
                [0x222936, 0x30291f][side],
            );
            literal_label(
                &mut renderer,
                &mut scene,
                &mut owned,
                label,
                [0.0, 80.0, 320.0],
                0x6fc3f2,
            );
        }
        if let Some(label) = movable {
            literal_quad(
                &mut scene,
                [0.0, 120.0, 320.0, 40.0],
                [0x294333, 0x433829][side],
            );
            literal_label(
                &mut renderer,
                &mut scene,
                &mut owned,
                label,
                [0.0, 120.0, 320.0],
                [0x3dbb99, 0xf2c36f][side],
            );
        }
        let mut manifest = SceneChunkManifest::default();
        manifest.push(SceneChunkManifestEntry::new(
            scene.into(),
            Rect::new(Point::default(), Size::new(Px(320.0), Px(240.0))),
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
                // NativeLifecyclePort constructs RenderFrame with the backend-neutral default
                // clear (frame.rs), which participates in root-quad edge antialiasing. Freeze
                // those literal f32 values here; no actual frame or observed pixel supplies them.
                clear: fret_render_wgpu::ClearColor(wgpu::Color {
                    r: f64::from(0.08_f32),
                    g: f64::from(0.09_f32),
                    b: f64::from(0.10_f32),
                    a: 1.0,
                }),
                scale_factor: 1.0,
                viewport_size: (320, 240),
            },
        );
        accounting.renderer_submissions += 1;
        let perf = renderer
            .take_last_frame_perf_snapshot()
            .expect("actual independent reference renderer work");
        assert_eq!(perf.render_scene_source_chunk_manifest_frames, 1);
        assert_eq!(perf.render_scene_source_flat_compat_frames, 0);
        assert!(perf.text_draw_calls > 0);
        assert_eq!(perf.text_scene_resource_missing_glyph_resources, 0);
        assert_eq!(
            renderer
                .text_diagnostics_snapshot(FrameId(0))
                .frame_missing_glyphs,
            0
        );
        // submit_readback submits one render command buffer and one separately encoded copy.
        accounting.readback_copy_submissions += 1;
        let pixels = submit_readback(context, &surface, commands, validation);
        accounting.completed_readbacks += 1;
        drop(manifest);
        for blob in owned {
            renderer.release(blob);
        }
        assert_eq!(renderer.text_diagnostics_snapshot(FrameId(0)).blobs_live, 0);
        assert_literal_ink(&pixels, index);
        println!(
            "{}",
            serde_json::json!({
                "kind": "window-transfer-literal-reference",
                "literal_index": index,
                "side": side,
                "local_label": local,
                "movable_label": movable,
                "renderer_submissions": 1,
                "readback_copy_submissions": 1,
                "completed_readbacks": 1,
                "renderer_work": crate::report::RendererWork::from(perf),
                "rgba_bytes": pixels.len(),
                "ui_lifecycle_frames": 0,
            })
        );
        pixels
    });
    assert_eq!(accounting.renderer_submissions, 23);
    assert_eq!(accounting.readback_copy_submissions, 23);
    assert_eq!(accounting.completed_readbacks, 23);
    println!(
        "{}",
        serde_json::json!({
            "kind": "window-transfer-reference-accounting",
            "accounting": accounting,
            "fonts": fonts,
            "generated_before_ui_lifecycles": true,
            "same_renderer_shaper_fonts_common_error_limit": true,
        })
    );
    Literals { rgba, accounting }
}

fn ink(pixel: &[u8]) -> bool {
    pixel[3] == 255 && pixel[..3].iter().any(|&channel| channel > 100)
}

fn region_has_ink(rgba: &[u8], bounds: [u32; 4]) -> bool {
    let [left, top, right, bottom] = bounds;
    (top..bottom).any(|y| {
        let start = ((y * 320 + left) * 4) as usize;
        let end = ((y * 320 + right) * 4) as usize;
        rgba[start..end].chunks_exact(4).any(ink)
    })
}

fn assert_literal_ink(rgba: &[u8], index: usize) {
    assert_eq!(rgba.len(), 320 * 240 * 4);
    let (_, local, movable) = LITERAL_STATES[index];
    for band in [[0, 0, 320, 16], [0, 40, 160, 56], [160, 40, 320, 56]] {
        assert!(
            region_has_ink(rgba, band),
            "literal {index}: real ink in {band:?}"
        );
    }
    assert_eq!(region_has_ink(rgba, [0, 80, 320, 96]), local.is_some());
    assert_eq!(region_has_ink(rgba, [0, 120, 320, 136]), movable.is_some());
    assert!(!region_has_ink(rgba, [0, 160, 320, 240]));
}

fn assert_region(actual: &[u8], expected: &[u8], bounds: [u32; 4], reason: &str) {
    assert_eq!(actual.len(), 320 * 240 * 4);
    assert_eq!(expected.len(), actual.len());
    let [left, top, right, bottom] = bounds;
    assert!(left < right && top < bottom && right <= 320 && bottom <= 240);
    let mut different = 0;
    let mut first = None;
    let mut extent = [right, bottom, 0, 0];
    for y in top..bottom {
        for x in left..right {
            let offset = ((y * 320 + x) * 4) as usize;
            let a: [u8; 4] = actual[offset..offset + 4].try_into().unwrap();
            let b: [u8; 4] = expected[offset..offset + 4].try_into().unwrap();
            if a != b {
                different += 1;
                first.get_or_insert((x, y, a, b));
                extent[0] = extent[0].min(x);
                extent[1] = extent[1].min(y);
                extent[2] = extent[2].max(x);
                extent[3] = extent[3].max(y);
            }
        }
    }
    assert_eq!(
        different, 0,
        "{reason}: exact RGBA in {bounds:?}; differing pixels={different}, inclusive bounds={extent:?}, first={first:?}"
    );
}

fn assert_numeric_ink_changed(before: &[u8], after: &[u8], top: u32, reason: &str) {
    // In these transitions the hand-authored labels differ only in their numeric contents.
    // A changed ink mask rejects an unchanged glyph with merely a different tint/background.
    assert!(region_has_ink(before, [0, top, 320, top + 16]));
    assert!(region_has_ink(after, [0, top, 320, top + 16]));
    assert!(
        (top..top + 16).any(|y| (0..320).any(|x| {
            let offset = ((y * 320 + x) * 4) as usize;
            ink(&before[offset..offset + 4]) != ink(&after[offset..offset + 4])
        })),
        "{reason}: the numeric glyph footprint must change"
    );
}

fn shared_context(context: &WgpuContext) -> WgpuContext {
    WgpuContext {
        instance: context.instance.clone(),
        adapter: context.adapter.clone(),
        device: context.device.clone(),
        queue: context.queue.clone(),
        init_diagnostics: context.init_diagnostics.clone(),
    }
}

fn backend(context: &WgpuContext, observed: &Rc<RefCell<Observations>>) -> OffscreenBackend {
    // Each call constructs a new renderer/text atlas over handles from the exact same Device.
    let mut inner = WgpuBackend::from_context(shared_context(context));
    assert_eq!(inner.context().device, context.device);
    assert_eq!(inner.context().queue, context.queue);
    let fonts = crate::font_environment::configure(inner.renderer_mut())
        .expect("fixed actual Window-transfer fonts");
    inner.renderer_mut().set_perf_enabled(true);
    println!(
        "{}",
        serde_json::json!({"kind": "window-transfer-ui-fonts", "fonts": fonts})
    );
    OffscreenBackend {
        inner,
        observed: Rc::clone(observed),
        unrelated_image: None,
        _renderer_drop_observation: RendererDropObservation(Rc::clone(observed)),
    }
}

fn stamp(side: usize, value: u64) -> ScopeStamp {
    ScopeStamp { side, value }
}

fn assert_state(signals: &Signals, child_id: EntityId, expected: ExpectedState) {
    let (active, child, locals, scope_a, moves, last) = expected;
    assert_eq!(
        signals.child_id.get(),
        Some(child_id),
        "the exact same Entity survives"
    );
    assert_eq!(signals.child_count.get(), child);
    assert_eq!(
        signals.local_counts.each_ref().map(|count| count.get()),
        locals
    );
    for side in 0..2 {
        let snapshot = signals.snapshot(side);
        assert!(snapshot.initialized, "side {side}: {snapshot:?}");
        assert_eq!(snapshot.movable_present, side == active, "side {side}");
        assert_eq!(snapshot.child_count, child, "side {side}");
        assert_eq!(snapshot.local_count, locals[side], "side {side}");
        assert_eq!(snapshot.move_revision, moves, "side {side}");
        assert_eq!(snapshot.local_scope, Some(stamp(side, [scope_a, 22][side])));
        assert_eq!(
            snapshot.last_authored_movable_scope,
            last[side].map(|value| stamp(side, value))
        );
        assert!(snapshot.root_renders > 0 && snapshot.local_renders > 0);
        if side == active {
            assert!(snapshot.movable_renders > 0);
        }
    }
}

fn assert_drops(signals: &Signals, local: [u64; 2], child: u64) {
    assert_eq!(
        signals.local_drops.each_ref().map(|count| count.get()),
        local
    );
    assert_eq!(signals.child_drops.get(), child);
}

fn assert_action_scope(signals: &Signals, expected: Option<ScopeStamp>) {
    assert_eq!(signals.last_child_action_scope.get(), expected);
    for side in 0..2 {
        assert_eq!(signals.snapshot(side).last_movable_action_scope, expected);
    }
}

fn assert_live(observed: &Observations, frames: usize) {
    assert_eq!(observed.frames.len(), frames);
    assert_eq!(observed.render_calls, frames);
    assert_eq!(observed.release_started, 0);
    assert_eq!(observed.release_acknowledged, 0);
    assert_eq!(observed.targets_dropped, 0);
    assert_eq!(observed.renderers_dropped, 0);
    assert!(observed.live_text_blobs > 0);
}

fn assert_released(observed: &Observations, frames: usize) {
    assert_eq!(observed.frames.len(), frames);
    assert_eq!(observed.render_calls, frames);
    assert_eq!(observed.release_started, 1);
    assert_eq!(observed.release_acknowledged, 1);
    assert!(observed.services_during_release > 0);
    assert_eq!(observed.text_blobs_live_at_release, Some(0));
    assert_eq!(observed.live_text_blobs, 0);
    assert_eq!(observed.targets_dropped, 1);
    assert_eq!(observed.renderers_dropped, 1);
}

struct Journey {
    lifecycle: ApplicationLifecycle<NativeLifecyclePort<OffscreenBackend>>,
    driver: NativeLifecycleFrameDriver,
    observed: [Rc<RefCell<Observations>>; 2],
    signals: Rc<Signals>,
    windows: [Option<LifecycleWindowId>; 2],
    // Independent expectations advance exactly once per authorized drive, never from outcomes.
    frame_count: u64,
    per_window: [usize; 2],
    records: Vec<serde_json::Value>,
}

impl Journey {
    fn drive(&mut self, side: usize, events: Vec<Event>, phase: &str, request: Option<usize>) {
        let window = self.windows[side].expect("opened exact lifecycle Window");
        let sequence = self.frame_count + 1;
        let input = !events.is_empty();
        let input_events = events.len();
        assert_eq!(self.driver.pending_input_count(window), 0);
        for event in events {
            self.driver.enqueue_window_event(window, event);
        }
        assert_eq!(self.driver.pending_input_count(window), input_events);
        let outcome = self
            .driver
            .drive_window(&mut self.lifecycle, window)
            .expect("exact lifecycle GPU submission, completion and readback; no retry");
        self.frame_count += 1;
        self.per_window[side] += 1;
        let costs = self
            .driver
            .last_ui_frame_costs()
            .expect("actual UI-owner costs for every frame");
        let coordinates = self
            .lifecycle
            .with_window_target(window, |port, target| {
                assert_eq!(port.pending_target_count(), 0);
                assert_eq!(port.pending_platform_completion_count(), 0);
                target
                    .renderer()
                    .coordinates()
                    .expect("live exact target coordinates")
            })
            .expect("owner-scoped target observation without Application access");
        let snapshots = [self.signals.snapshot(0), self.signals.snapshot(1)];
        let observed = self.observed[side].borrow();
        let current = observed
            .frames
            .last()
            .expect("retained complete intermediate pixels");
        let record = serde_json::json!({
            "kind": "window-transfer-required-gpu-frame",
            "phase": phase,
            "request_sequence": request,
            "expected_global_frame": sequence,
            "actual_global_frame": outcome.frame_sequence(),
            "actual_render_frame": current.sequence,
            "side": side,
            "lifecycle_window": format!("{window:?}"),
            "window_scope": format!("{:?}", window.scope()),
            "target": current.coordinates.target().get(),
            "target_generation": current.coordinates.target_generation().get(),
            "binding_generation": current.coordinates.binding_generation().get(),
            "metrics_revision": current.metrics.revision().get(),
            "physical_size": current.metrics.physical_size(),
            "scale_factor": current.metrics.scale_factor(),
            "snapshots": snapshots,
            "child_id": format!("{:?}", self.signals.child_id.get()),
            "last_child_action_scope": self.signals.last_child_action_scope.get(),
            "local_drops": self.signals.local_drops.each_ref().map(|count| count.get()),
            "child_drops": self.signals.child_drops.get(),
            "owner_work": crate::report::UiWork::from(costs),
            "renderer_work": crate::report::RendererWork::from(current.perf),
            "host_phase_timings_us": crate::report::PhaseTimings::from(
                self.driver.last_frame_timings().expect("enabled actual host timings")
            ),
            "input_events": input_events,
            "publication_progress": outcome.report().publication_progress(),
            "runtime_turns": outcome.report().runtime_turns(),
            "needs_poll": outcome.needs_poll(),
            "chunk_count": current.chunk_count,
            "text_ops": current.text_ops,
            "distinct_text_blob_ids": current.text_blob_ids.len(),
            "renderer_submissions_this_window": observed.render_calls,
            "readback_copy_submissions_this_window": observed.frames.len(),
            "completed_readbacks_this_window": observed.frames.len(),
            "retained_pixel_frame_index": observed.frames.len() - 1,
            "retained_rgba_bytes": current.rgba.len(),
            "reference_submissions_during_lifecycle": 0,
            "performance_verdict": false,
            "cross_window_atomicity": false,
        });
        // Emit before acceptance so the first frame's actual work remains visible on failure.
        println!("{record}");
        self.records.push(record);
        assert_eq!(outcome.frame_sequence(), sequence);
        assert_eq!(current.sequence, sequence);
        assert_eq!(costs.frame_sequence, sequence);
        assert_eq!(outcome.report().input_progress(), input);
        assert!(outcome.report().render_progress() && outcome.report().present_progress());
        assert!(!outcome.needs_redraw());
        assert_eq!(outcome.dropped_stale_completions(), 0);
        assert_eq!(self.driver.pending_input_count(window), 0);
        assert_eq!(self.driver.rejected_completion_count(), 0);
        assert!(!self.lifecycle.recovery_requested());
        assert_eq!(current.coordinates, coordinates);
        assert_eq!(current.coordinates, observed.frames[0].coordinates);
        assert_eq!(current.metrics, SurfaceMetrics::initial(320, 240));
        assert_eq!(current.metrics.physical_size(), SIZE);
        assert_eq!(current.metrics.scale_factor(), 1.0);
        assert_eq!(current.perf.render_scene_source_chunk_manifest_frames, 1);
        assert_eq!(current.perf.render_scene_source_flat_compat_frames, 0);
        assert_eq!(current.perf.text_scene_resource_missing_glyph_resources, 0);
        assert!(current.perf.text_draw_calls > 0);
        assert!(!current.text_blob_ids.is_empty());
        assert!(current.image_observed.is_none() && current.image_rgba.is_none());
        for side in 0..2 {
            let o = self.observed[side].borrow();
            assert_eq!(o.render_calls, self.per_window[side]);
            assert_eq!(o.frames.len(), self.per_window[side]);
        }
        assert_eq!(
            self.per_window.iter().sum::<usize>(),
            self.frame_count as usize
        );
        assert_eq!(self.records.len(), self.frame_count as usize);
    }

    fn assert_pixels(&self, side: usize, reference: usize, literals: &Literals) {
        assert_eq!(LITERAL_STATES[reference].0, side);
        let observed = self.observed[side].borrow();
        let frame = observed.frames.last().expect("completed authored pixels");
        for (name, bounds) in REGIONS {
            assert_region(
                &frame.rgba,
                &literals.rgba[reference],
                bounds,
                &format!(
                    "frame {} side {side} literal {reference}: {name}",
                    frame.sequence
                ),
            );
        }
        assert_literal_ink(&frame.rgba, reference);
    }
}

#[test]
#[ignore = "manual required-M4/Metal Window transfer; fixed bundled fonts; 37 offscreen UI frames"]
fn native_manifest_window_transfer_preserves_entity_rebinds_window_scope_and_retires_pixels() {
    assert_eq!(std::env::var("FRET_TEXT_SYSTEM_FONTS").as_deref(), Ok("0"));
    assert_eq!(
        std::env::var("FRET_TEXT_RELEASED_BLOB_CACHE_ENTRIES").as_deref(),
        Ok("0")
    );
    assert_eq!(SIZE, (320, 240));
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
            "kind": "window-transfer-required-gpu-adapter",
            "name": info.name,
            "backend": format!("{:?}", info.backend),
            "device_type": format!("{:?}", info.device_type),
            "contract_base": CONTRACT_BASE,
            "contract": "contract-v1.json",
        })
    );
    let literals = literal_frames(&context);
    let observed: [_; 2] = std::array::from_fn(|_| Rc::new(RefCell::new(Observations::default())));
    let signals = Rc::new(Signals::default());
    let ids = [41u64, 42].map(|raw| AppWindowId::from(KeyData::from_ffi((1 << 32) | raw)));
    let mut port = NativeLifecyclePort::new();
    port.register_opaque(
        ids[0],
        OpaqueTarget(Rc::clone(&observed[0])),
        SurfaceMetrics::initial(320, 240),
        backend(&context, &observed[0]),
    )
    .unwrap_or_else(|_| panic!("register only initial A target"));
    port.bind_registered_target(ids[0])
        .unwrap_or_else(|_| panic!("bind initial A target"));
    assert_eq!(port.pending_target_count(), 1);
    let mut bootstrap = ApplicationLifecycleBootstrap::new(port);
    assert!(matches!(
        bootstrap
            .install_application_resources_and_extensions(fixture::app_resources(), Vec::new()),
        LifecycleApplicationStartupOutcome::Installed { change: None }
    ));
    let mut lifecycle = bootstrap
        .attach_ui()
        .unwrap_or_else(|_| panic!("attach transfer UI"));
    let a = fixture::open(&mut lifecycle, ids[0], 0, Rc::clone(&signals));
    assert!(lifecycle.window_for_platform(ids[1]).is_none());
    let mut driver = NativeLifecycleFrameDriver::default();
    driver.set_frame_timings_enabled(true);
    let mut journey = Journey {
        lifecycle,
        driver,
        observed,
        signals,
        windows: [Some(a), None],
        frame_count: 0,
        per_window: [0, 0],
        records: Vec::with_capacity(37),
    };
    journey.drive(0, Vec::new(), "initial_A", None);
    journey.assert_pixels(0, 0, &literals);
    let initial = journey.signals.snapshot(0);
    assert!(!initial.initialized && !initial.movable_present);
    assert_eq!(initial.local_scope, None);
    assert_eq!(initial.last_authored_movable_scope, None);
    assert_eq!(
        (
            initial.local_renders,
            initial.movable_renders,
            initial.move_revision
        ),
        (0, 0, 0)
    );
    assert_eq!(journey.signals.child_id.get(), None);
    assert_action_scope(&journey.signals, None);
    assert_drops(&journey.signals, [0, 0], 0);
    assert_eq!(journey.observed[1].borrow().render_calls, 0);

    journey.drive(0, fixture::click(20.0, 60.0), "setup_A", None);
    journey.assert_pixels(0, 1, &literals);
    let child_id: EntityId = journey
        .signals
        .child_id
        .get()
        .expect("setup creates one real Entity");
    let a_setup = journey.signals.snapshot(0);
    assert!(a_setup.initialized && a_setup.movable_present);
    assert_eq!(a_setup.child_count, 0);
    assert_eq!(a_setup.local_count, 0);
    assert_eq!(a_setup.local_scope, Some(stamp(0, 11)));
    assert_eq!(a_setup.last_authored_movable_scope, Some(stamp(0, 11)));
    assert_eq!(a_setup.move_revision, 0);
    assert!(a_setup.local_renders > 0 && a_setup.movable_renders > 0);
    assert_eq!(journey.signals.snapshot(1).root_renders, 0);
    assert_action_scope(&journey.signals, None);
    assert_drops(&journey.signals, [0, 0], 0);

    // B has no target/renderer until A has actually completed its initial and setup frames.
    journey
        .lifecycle
        .with_window_target_install(ids[1], |port| {
            assert_eq!(port.pending_target_count(), 0);
            port.register_opaque(
                ids[1],
                OpaqueTarget(Rc::clone(&journey.observed[1])),
                SurfaceMetrics::initial(320, 240),
                backend(&context, &journey.observed[1]),
            )
            .unwrap_or_else(|_| panic!("dynamically register B through its lifecycle owner"));
            port.bind_registered_target(ids[1])
                .unwrap_or_else(|_| panic!("bind dynamic B target"));
            assert_eq!(port.pending_target_count(), 1);
        })
        .expect("install only the not-yet-open B target");
    let b = fixture::open(
        &mut journey.lifecycle,
        ids[1],
        1,
        Rc::clone(&journey.signals),
    );
    assert_ne!(
        a.scope(),
        b.scope(),
        "distinct real lifecycle Window scopes"
    );
    journey.windows[1] = Some(b);
    journey.drive(1, Vec::new(), "initial_B", None);
    journey.assert_pixels(1, 2, &literals);
    let b_initial = journey.signals.snapshot(1);
    assert!(!b_initial.initialized && !b_initial.movable_present);
    assert_eq!(b_initial.local_scope, None);
    assert_eq!(b_initial.last_authored_movable_scope, None);
    assert_eq!(journey.signals.child_id.get(), Some(child_id));
    journey.drive(1, fixture::click(20.0, 60.0), "setup_B", None);
    journey.assert_pixels(1, 3, &literals);
    journey.assert_pixels(0, 1, &literals);
    assert_state(&journey.signals, child_id, SETUP_STATE);
    assert_action_scope(&journey.signals, None);
    assert_drops(&journey.signals, [0, 0], 0);
    assert_eq!(
        serde_json::to_value(journey.signals.snapshot(0)).unwrap(),
        serde_json::to_value(&a_setup).unwrap(),
        "opening/setup B neither authors A nor recreates/moves its child"
    );
    assert_eq!(journey.per_window, [2, 2]);
    assert_ne!(
        journey.observed[0].borrow().frames[0].coordinates.target(),
        journey.observed[1].borrow().frames[0].coordinates.target()
    );

    for index in 0..16 {
        let step = index % 8;
        let (name, input_side, x, y) = INPUTS[step];
        let action_before = journey.signals.last_child_action_scope.get();
        let before_indices = journey.per_window.map(|count| count - 1);
        // Exactly two synchronous drives, no stabilization. Preserve the first frame's costs,
        // snapshots and pixels before the second frame can change any Window's observations.
        journey.drive(input_side, fixture::click(x, y), name, Some(index + 1));
        assert_eq!(journey.frame_count, 5 + index as u64 * 2);
        assert_eq!(journey.signals.child_id.get(), Some(child_id));
        let (action_side, action_value) = PAIR_ACTION_SCOPES[index];
        assert_action_scope(&journey.signals, Some(stamp(action_side, action_value)));
        journey.drive(
            1 - input_side,
            Vec::new(),
            "paired_other_window",
            Some(index + 1),
        );
        assert_eq!(journey.frame_count, 6 + index as u64 * 2);
        assert_state(&journey.signals, child_id, PAIR_STATES[index]);
        assert_action_scope(&journey.signals, Some(stamp(action_side, action_value)));
        assert_drops(&journey.signals, [0, 0], 0);
        for (side, &literal) in PAIR_REFERENCES[index].iter().enumerate() {
            assert_live(&journey.observed[side].borrow(), journey.per_window[side]);
            journey.assert_pixels(side, literal, &literals);
        }
        if matches!(step, 0 | 1 | 4 | 5 | 6) {
            let top = if matches!(step, 0 | 4) { 120 } else { 80 };
            let o = journey.observed[input_side].borrow();
            assert_numeric_ink_changed(
                &o.frames[before_indices[input_side]].rgba,
                &o.frames.last().unwrap().rgba,
                top,
                name,
            );
        }
        if step == 3 {
            // The empty old coordinate is exercised through real dispatch. This does not call
            // a retired HandlerId directly; owner-fencing tests provide that separate evidence.
            assert_action_scope(&journey.signals, action_before);
            for (side, &before_index) in before_indices.iter().enumerate() {
                let o = journey.observed[side].borrow();
                assert_region(
                    &o.frames.last().unwrap().rgba,
                    &o.frames[before_index].rgba,
                    [0, 0, 320, 240],
                    "inert old-source click preserves all pixels",
                );
            }
        }
        if step == 5 {
            assert_eq!(
                journey.signals.snapshot(1).last_authored_movable_scope,
                Some(stamp(1, 22))
            );
            let o = journey.observed[1].borrow();
            assert_region(
                &o.frames.last().unwrap().rgba,
                &o.frames[before_indices[1]].rgba,
                [0, 0, 320, 240],
                "A-only scope update preserves every B pixel",
            );
        }
    }

    assert_eq!(journey.frame_count, 36);
    assert_eq!(journey.per_window, [18, 18]);
    let a_coordinates = journey.observed[0].borrow().frames[0].coordinates;
    let before_close: [Snapshot; 2] = std::array::from_fn(|side| journey.signals.snapshot(side));
    assert!(matches!(
        journey.lifecycle.close_window(b),
        LifecycleWindowCloseOutcome::Closed { .. }
    ));
    assert!(journey.lifecycle.window_for_platform(ids[1]).is_none());
    assert!(!journey.lifecycle.recovery_requested());
    assert_released(&journey.observed[1].borrow(), 18);
    assert_live(&journey.observed[0].borrow(), 18);
    assert_state(&journey.signals, child_id, PAIR_STATES[15]);
    assert_action_scope(&journey.signals, Some(stamp(1, 22)));
    assert_drops(&journey.signals, [0, 1], 0);

    // Reject the closed exact Window directly at lifecycle admission, without a frame-driver
    // shortcut that might merely discard its queued input. No extra UI drive is permitted.
    for event in fixture::click(20.0, 140.0) {
        assert_eq!(
            journey.lifecycle.dispatch_window_event(b, &event),
            LifecycleWindowEventOutcome::Rejected
        );
    }
    for (side, before) in before_close.iter().enumerate() {
        assert_eq!(
            serde_json::to_value(journey.signals.snapshot(side)).unwrap(),
            serde_json::to_value(before).unwrap(),
            "close and rejected closed-Window input leave the recorded model unchanged"
        );
        assert_eq!(journey.observed[side].borrow().render_calls, 18);
    }
    assert_drops(&journey.signals, [0, 1], 0);
    assert_eq!(journey.signals.child_id.get(), Some(child_id));
    assert_action_scope(&journey.signals, Some(stamp(1, 22)));
    assert_eq!(journey.driver.rejected_completion_count(), 0);
    assert_eq!(journey.driver.pending_input_count(b), 0);
    assert!(!journey.lifecycle.recovery_requested());
    assert_eq!(journey.frame_count, 36);
    println!(
        "{}",
        serde_json::json!({
            "kind": "window-transfer-close-B",
            "closed_window_input": "Rejected",
            "local_drops": [journey.signals.local_drops[0].get(), journey.signals.local_drops[1].get()],
            "child_drops": journey.signals.child_drops.get(),
            "child_id": format!("{child_id:?}"),
            "last_child_action_scope": journey.signals.last_child_action_scope.get(),
            "ui_frames": journey.frame_count,
            "text_blobs_live_at_release": journey.observed[1].borrow().text_blobs_live_at_release,
            "target_drops": journey.observed[1].borrow().targets_dropped,
            "renderer_drops": journey.observed[1].borrow().renderers_dropped,
        })
    );

    journey.drive(
        0,
        fixture::click(20.0, 140.0),
        "child_A_after_close_B",
        None,
    );
    assert_eq!(journey.frame_count, 37);
    assert_eq!(journey.per_window, [19, 18]);
    assert_state(
        &journey.signals,
        child_id,
        (0, 5, [2, 2], 13, 4, [Some(13), Some(22)]),
    );
    assert_action_scope(&journey.signals, Some(stamp(0, 13)));
    assert_drops(&journey.signals, [0, 1], 0);
    journey.assert_pixels(0, 22, &literals);
    {
        let o = journey.observed[0].borrow();
        assert_eq!(o.frames.last().unwrap().sequence, 37);
        assert_eq!(o.frames.last().unwrap().coordinates, a_coordinates);
        assert_numeric_ink_changed(
            &o.frames[17].rgba,
            &o.frames[18].rgba,
            120,
            "surviving child 4 -> 5 after B close",
        );
    }
    assert_released(&journey.observed[1].borrow(), 18);
    assert!(journey.driver.windows_with_pending_input().is_empty());
    assert_eq!(journey.driver.rejected_completion_count(), 0);
    assert!(matches!(
        journey.lifecycle.close_window(a),
        LifecycleWindowCloseOutcome::Closed { .. }
    ));
    assert!(journey.lifecycle.window_for_platform(ids[0]).is_none());
    assert!(journey.lifecycle.window_for_platform(ids[1]).is_none());
    assert!(!journey.lifecycle.recovery_requested());
    for (side, count) in [19, 18].into_iter().enumerate() {
        assert_released(&journey.observed[side].borrow(), count);
    }
    // Both Window authorities are gone. This bounded port-only borrow checks remaining owner
    // inventories; it neither installs a target nor exposes an Application/executor bridge.
    journey
        .lifecycle
        .with_window_target_install(ids[0], |port| {
            assert_eq!(port.pending_target_count(), 0);
            assert_eq!(port.pending_platform_completion_count(), 0);
            assert!(port.ui_is_empty());
        })
        .expect("empty target/completion/UI inventories before consuming final exit");
    let mut exit = journey.lifecycle.begin_final_exit();
    assert!(matches!(exit.poll(), LifecycleFinalExitOutcome::Exited));
    drop(exit);
    assert_drops(&journey.signals, [1, 1], 1);
    assert_eq!(journey.records.len(), 37);
    for (index, record) in journey.records.iter().enumerate() {
        assert_eq!(
            record["actual_global_frame"].as_u64(),
            Some(index as u64 + 1)
        );
    }
    for (side, count) in [19, 18].into_iter().enumerate() {
        assert_released(&journey.observed[side].borrow(), count);
    }
    println!(
        "{}",
        serde_json::json!({
            "kind": "window-transfer-required-gpu-accounting",
            "contract_base": CONTRACT_BASE,
            "startup_ui_frames": 4,
            "request_pairs": 16,
            "requested_ui_frames": 32,
            "post_close_ui_frames": 1,
            "actual_ui_frames": journey.frame_count,
            "recorded_intermediate_frames": journey.records.len(),
            "actual_renderer_submissions_by_window": journey.observed.each_ref().map(|o| o.borrow().render_calls),
            "actual_readback_copy_submissions_by_window": journey.observed.each_ref().map(|o| o.borrow().frames.len()),
            "actual_completed_readbacks_by_window": journey.observed.each_ref().map(|o| o.borrow().frames.len()),
            "all_renderer_submissions_including_references": journey.observed.iter().map(|o| o.borrow().render_calls).sum::<usize>() + literals.accounting.renderer_submissions,
            "all_readback_copy_submissions_including_references": journey.observed.iter().map(|o| o.borrow().frames.len()).sum::<usize>() + literals.accounting.readback_copy_submissions,
            "all_completed_readbacks_including_references": journey.observed.iter().map(|o| o.borrow().frames.len()).sum::<usize>() + literals.accounting.completed_readbacks,
            "reference_accounting_outside_lifecycle": literals.accounting,
            "reference_submissions_during_lifecycle": 0,
            "local_drops": journey.signals.local_drops.each_ref().map(|count| count.get()),
            "child_drops": journey.signals.child_drops.get(),
            "last_child_action_scope": journey.signals.last_child_action_scope.get(),
            "release_acknowledgements": journey.observed.each_ref().map(|o| o.borrow().release_acknowledged),
            "target_drops": journey.observed.each_ref().map(|o| o.borrow().targets_dropped),
            "renderer_drops": journey.observed.each_ref().map(|o| o.borrow().renderers_dropped),
            "live_text_blobs": journey.observed.each_ref().map(|o| o.borrow().live_text_blobs),
            "final_exited": true,
            "actual_gpu": true,
            "shared_device": true,
            "shared_text_atlas": false,
            "cross_window_atomicity": false,
            "raw_resource_slot_identity_proven": false,
            "direct_retired_handler_invocation": false,
            "os_surface": false,
            "physical_input": false,
            "device_recovery": false,
            "in_flight_admission": false,
            "performance_verdict": false,
            "release_cost_verdict": false,
            "full_memory_verdict": false,
            "same_renderer_shaper_fonts_common_error_limit": true,
        })
    );
}
