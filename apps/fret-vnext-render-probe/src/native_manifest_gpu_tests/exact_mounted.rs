//! Exact full unchanged complements through the production Workbench and real GPU readbacks.
//!
//! Literal references own a separate renderer and use fixed geometry and expected strings, never
//! UI layout or observed content. They share the renderer, shaper and fonts with the UI, so common
//! implementation errors still need an external golden. All timings are diagnostic wall bounds;
//! this is not a native-surface, release-cost, physical-presentation or full-memory benchmark.

use super::*;
use crate::exact_mounted::{Observer, Scale};
use crate::workload::{Workbench, WorkloadSignals};
use fret_core::{
    Corners, DrawOrder, Edges, SceneChunkManifest, SceneChunkManifestEntry, SceneRecording,
    TextConstraints, TextInput, TextLineHeightPolicy, TextService, TextStyle, Transform2D,
};
use fret_render::MetricsUpdateOutcome;
use fret_render_wgpu::Renderer;
use fret_runtime::lifecycle::{ApplicationLifecycle, LifecycleWindowId};
use std::time::Instant;

fn heap_snapshot(observe_heap: bool) -> Option<crate::report::HeapSnapshot> {
    if !observe_heap {
        return None;
    }
    #[cfg(feature = "heap-profile")]
    {
        Some(crate::report::HeapSnapshot::from_stats(
            dhat::HeapStats::get(),
        ))
    }
    #[cfg(not(feature = "heap-profile"))]
    panic!("actual-GPU allocation observations require heap-profile")
}

fn heap_evidence(
    before: Option<crate::report::HeapSnapshot>,
    after: Option<crate::report::HeapSnapshot>,
) -> Option<serde_json::Value> {
    before.zip(after).map(|(before, after)| {
        assert!(after.total_bytes >= before.total_bytes);
        assert!(after.total_blocks >= before.total_blocks);
        serde_json::json!({
            "observation_version": 1,
            "before": before,
            "after": after,
            "delta": crate::report::HeapDelta::between(before, after),
        })
    })
}

const RESIZED: (u32, u32) = (384, 272);
// These expected row counts and heading strings are independent of the Scale implementation.
const SCALES: [(usize, usize, &str); 3] = [
    (100, 23, "23 result rows"),
    (1_000, 248, "248 result rows"),
    (10_000, 2_498, "2498 result rows"),
];

struct LiteralScene {
    title: &'static str,
    revision: &'static str,
    surface: u32,
    accent: u32,
    odd_rows: bool,
}

const SCENES: [LiteralScene; 3] = [
    LiteralScene {
        title: "Fret vNext — scene revision 0",
        revision: "0",
        surface: 0x171b24,
        accent: 0x3dbb99,
        odd_rows: false,
    },
    LiteralScene {
        title: "Fret vNext — scene revision 1",
        revision: "1",
        surface: 0x28241a,
        accent: 0xf2c36f,
        odd_rows: true,
    },
    LiteralScene {
        title: "Fret vNext — scene revision 2",
        revision: "2",
        surface: 0x171b24,
        accent: 0x3dbb99,
        odd_rows: false,
    },
];

struct LiteralState {
    scene: usize,
    panel: Option<&'static str>,
    size: (u32, u32),
}

const LITERALS: [LiteralState; 6] = [
    LiteralState {
        scene: 0,
        panel: None,
        size: SIZE,
    },
    LiteralState {
        scene: 0,
        panel: Some("Local panel revision 0 / scene 0"),
        size: SIZE,
    },
    LiteralState {
        scene: 0,
        panel: Some("Local panel revision 1 / scene 0"),
        size: SIZE,
    },
    LiteralState {
        scene: 1,
        panel: Some("Local panel revision 1 / scene 1"),
        size: SIZE,
    },
    LiteralState {
        scene: 2,
        panel: Some("Local panel revision 1 / scene 2"),
        size: SIZE,
    },
    LiteralState {
        scene: 2,
        panel: Some("Local panel revision 1 / scene 2"),
        size: RESIZED,
    },
];

#[derive(Clone, Copy)]
enum Input {
    None,
    Click(f32),
    Pointer,
    Resize,
}

struct Step {
    name: &'static str,
    input: Input,
    reference: usize,
    updates: u64,
    scene: u64,
    authored: (u64, u64),
    publishes: bool,
}

const STEPS: [Step; 9] = [
    Step {
        name: "startup",
        input: Input::None,
        reference: 0,
        updates: 0,
        scene: 0,
        authored: (0, 0),
        publishes: false,
    },
    Step {
        name: "setup",
        input: Input::Click(20.0),
        reference: 1,
        updates: 0,
        scene: 0,
        authored: (1, 1),
        publishes: true,
    },
    Step {
        name: "local_one",
        input: Input::Click(60.0),
        reference: 2,
        updates: 1,
        scene: 0,
        authored: (0, 1),
        publishes: true,
    },
    Step {
        name: "unchanged",
        input: Input::None,
        reference: 2,
        updates: 1,
        scene: 0,
        authored: (0, 0),
        publishes: false,
    },
    Step {
        name: "pointer",
        input: Input::Pointer,
        reference: 2,
        updates: 1,
        scene: 0,
        authored: (0, 0),
        publishes: false,
    },
    Step {
        name: "all_dirty_one",
        input: Input::Click(20.0),
        reference: 3,
        updates: 1,
        scene: 1,
        authored: (1, 1),
        publishes: true,
    },
    Step {
        name: "all_dirty_two",
        input: Input::Click(20.0),
        reference: 4,
        updates: 1,
        scene: 2,
        authored: (1, 1),
        publishes: true,
    },
    Step {
        name: "resize",
        input: Input::Resize,
        reference: 5,
        updates: 1,
        scene: 2,
        authored: (0, 0),
        publishes: false,
    },
    Step {
        name: "resized_unchanged",
        input: Input::None,
        reference: 5,
        updates: 1,
        scene: 2,
        authored: (0, 0),
        publishes: false,
    },
];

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

fn literal_style() -> TextStyle {
    TextStyle {
        size: Px(13.0),
        line_height: Some(Px(16.0)),
        line_height_policy: TextLineHeightPolicy::FixedFromStyle,
        ..Default::default()
    }
}

fn natural_width(renderer: &mut Renderer, text: &str) -> f32 {
    renderer
        .measure(
            &TextInput::plain(text, literal_style()),
            TextConstraints::default(),
        )
        .size
        .width
        .0
        .round()
}

fn literal_label(
    renderer: &mut Renderer,
    scene: &mut SceneRecording,
    owned: &mut Vec<TextBlobId>,
    text: &str,
    bounds: [f32; 4],
    srgb: u32,
) {
    let [x, y, width, height] = bounds;
    let (blob, metrics) = renderer.prepare(
        &TextInput::plain(text, literal_style()),
        TextConstraints {
            max_width: Some(Px(width)),
            ..Default::default()
        },
    );
    assert_eq!(metrics.size.height.0, 16.0);
    assert!(
        metrics.size.width.0 <= width + 0.5,
        "literal label must not wrap"
    );
    assert!(metrics.baseline.0 > 0.0 && metrics.baseline.0 <= 16.0);
    owned.push(blob);
    scene.push(SceneOp::PushClipRect {
        rect: Rect::new(Point::new(Px(x), Px(y)), Size::new(Px(width), Px(height))),
    });
    scene.push(SceneOp::PushTransform {
        transform: Transform2D::translation(Point::new(Px(x), Px(y))),
    });
    scene.push(SceneOp::Text {
        order: DrawOrder(0),
        origin: Point::new(Px(0.0), Px((height - 16.0) * 0.5 + metrics.baseline.0)),
        text: blob,
        paint: Color::from_srgb_hex_rgb(srgb).into(),
        outline: None,
        shadow: None,
    });
    scene.push(SceneOp::PopTransform);
    scene.push(SceneOp::PopClip);
}

fn literal_frames(context: &WgpuContext, unchanged: usize, heading: &str) -> Vec<Vec<u8>> {
    let mut renderer = Renderer::new(&context.adapter, &context.device);
    let fonts = crate::font_environment::configure(&mut renderer).expect("fixed literal fonts");
    renderer.set_perf_enabled(true);
    println!(
        "{}",
        serde_json::json!({
            "kind": "exact-mounted-reference-fonts", "unchanged_records": unchanged, "fonts": fonts,
        })
    );
    let mut references = Vec::new();
    for (index, state) in LITERALS.iter().enumerate() {
        renderer.begin_text_diagnostics_frame();
        let spec = &SCENES[state.scene];
        let (width, height) = state.size;
        let bounds = Rect::new(
            Point::default(),
            Size::new(Px(width as f32), Px(height as f32)),
        );
        let mut scene = SceneRecording::default();
        let mut owned = Vec::new();
        literal_quad(&mut scene, bounds, spec.surface);
        let title_width = natural_width(&mut renderer, spec.title);
        literal_label(
            &mut renderer,
            &mut scene,
            &mut owned,
            spec.title,
            [0.0, 0.0, title_width, 16.0],
            spec.accent,
        );
        let collection_top = if let Some(panel) = state.panel {
            let panel_width = natural_width(&mut renderer, panel);
            literal_label(
                &mut renderer,
                &mut scene,
                &mut owned,
                panel,
                [0.0, 40.0, panel_width, 16.0],
                spec.accent,
            );
            80.0
        } else {
            40.0
        };
        for (offset, label) in [(0.0, "Retained results"), (22.0, heading)] {
            literal_label(
                &mut renderer,
                &mut scene,
                &mut owned,
                label,
                [0.0, collection_top + offset, width as f32, 22.0],
                spec.accent,
            );
        }
        let bullet_width = natural_width(&mut renderer, "●");
        assert!(bullet_width > 2.0 && bullet_width < 24.0);
        // Eight fixed prefix rows cover both target heights, including the partial final row.
        // Offviewport membership is verified separately from the actual publication graph.
        for row in 0_usize..8 {
            let top = collection_top + 44.0 + row as f32 * 22.0;
            literal_quad(
                &mut scene,
                Rect::new(
                    Point::new(Px(0.0), Px(top)),
                    Size::new(Px(width as f32), Px(22.0)),
                ),
                if row.is_multiple_of(2) != spec.odd_rows {
                    0x222936
                } else {
                    0x293140
                },
            );
            // A colored Container uses the ordinary overlay Grid with FlexStart alignment.
            // Its auto-height Row and Text retain 16px line boxes at the 22px row top.
            literal_label(
                &mut renderer,
                &mut scene,
                &mut owned,
                "●",
                [0.0, top, bullet_width, 16.0],
                spec.accent,
            );
            let label = format!("Retained row {row:05} — scene {}", spec.revision);
            let label_width = natural_width(&mut renderer, &label);
            literal_label(
                &mut renderer,
                &mut scene,
                &mut owned,
                &label,
                [bullet_width, top, label_width, 16.0],
                spec.accent,
            );
        }
        let mut manifest = SceneChunkManifest::default();
        manifest.push(SceneChunkManifestEntry::new(
            scene.into(),
            bounds,
            Point::default(),
        ));
        let surface = texture(&context.device, SurfaceMetrics::initial(width, height));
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
                // Freeze the backend-neutral RenderFrame default clear. It participates in
                // antialiased Window-quad edge pixels even when the authored root fills bounds.
                clear: fret_render_wgpu::ClearColor(wgpu::Color {
                    r: f64::from(0.08_f32),
                    g: f64::from(0.09_f32),
                    b: f64::from(0.10_f32),
                    a: 1.0,
                }),
                scale_factor: 1.0,
                viewport_size: state.size,
            },
        );
        let perf = renderer
            .take_last_frame_perf_snapshot()
            .expect("literal renderer counters");
        let rgba = submit_readback(context, &surface, commands, validation);
        drop(manifest);
        for blob in owned {
            renderer.release(blob);
        }
        let text = renderer.text_diagnostics_snapshot(FrameId(index as u64 + 1));
        println!(
            "{}",
            serde_json::json!({
                "kind": "exact-mounted-literal-reference", "unchanged_records": unchanged,
                "reference": index, "size": state.size, "scene": state.scene, "panel": state.panel,
                "renderer_submissions": 1, "readback_copy_submissions": 1, "completed_readbacks": 1,
                "lifecycle_frames": 0, "text_blobs_live_after_release": text.blobs_live,
                "missing_glyphs": text.frame_missing_glyphs,
                "renderer_work": crate::report::RendererWork::from(perf),
            })
        );
        assert_eq!(perf.render_scene_source_chunk_manifest_frames, 1);
        assert_eq!(perf.render_scene_source_flat_compat_frames, 0);
        assert_eq!(perf.text_scene_resource_missing_glyph_resources, 0);
        assert!(perf.text_draw_calls > 0);
        assert_eq!(text.frame_missing_glyphs, 0);
        assert_eq!(text.blobs_live, 0);
        references.push(rgba);
    }
    let panel_top = (40 * SIZE.0 * 4) as usize;
    let panel_end = (80 * SIZE.0 * 4) as usize;
    assert_ne!(
        references[1][panel_top..panel_end],
        references[2][panel_top..panel_end],
        "negative control: distinct literal local revisions need distinct glyph pixels"
    );
    for pair in [[2, 3], [3, 4], [2, 4]] {
        assert_ne!(
            references[pair[0]], references[pair[1]],
            "negative control: literal whole-scene revisions must not collapse to the same image"
        );
    }
    references
}

fn assert_region(actual: &[u8], expected: &[u8], size: (u32, u32), bounds: [u32; 4], reason: &str) {
    assert_eq!(actual.len(), (size.0 * size.1 * 4) as usize);
    assert_eq!(actual.len(), expected.len());
    let [left, top, right, bottom] = bounds;
    assert!(left < right && top < bottom && right <= size.0 && bottom <= size.1);
    for y in top..bottom {
        for x in left..right {
            let offset = ((y * size.0 + x) * 4) as usize;
            if actual[offset..offset + 4] != expected[offset..offset + 4] {
                let suffix = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos();
                let directory = std::env::temp_dir().join(format!(
                    "fret-exact-pixel-failure-{}-{suffix}",
                    std::process::id()
                ));
                std::fs::create_dir(&directory).unwrap();
                std::fs::write(directory.join("actual.rgba"), actual).unwrap();
                std::fs::write(directory.join("expected.rgba"), expected).unwrap();
                std::fs::write(directory.join("failure.json"),serde_json::to_vec_pretty(&serde_json::json!({"size":size,"region":bounds,"phase":reason,"first_difference":[x,y]})).unwrap()).unwrap();
                eprintln!(
                    "exact pixel failure bytes retained: {}",
                    directory.display()
                );
            }
            assert_eq!(
                &actual[offset..offset + 4],
                &expected[offset..offset + 4],
                "{reason}: pixel ({x},{y}), region {bounds:?}"
            );
        }
    }
}

fn has_ink(rgba: &[u8], size: (u32, u32), bounds: [u32; 4]) -> bool {
    let [left, top, right, bottom] = bounds;
    (top..bottom).any(|y| {
        (left..right).any(|x| {
            let offset = ((y * size.0 + x) * 4) as usize;
            rgba[offset..offset + 3]
                .iter()
                .any(|&channel| channel > 140)
                && rgba[offset + 3] == 255
        })
    })
}

fn click(y: f32) -> Vec<Event> {
    let position = Point::new(Px(20.0), Px(y));
    vec![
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

struct Journey {
    lifecycle: ApplicationLifecycle<NativeLifecyclePort<OffscreenBackend>>,
    driver: NativeLifecycleFrameDriver,
    window: LifecycleWindowId,
    observed: Rc<RefCell<Observations>>,
    signals: Rc<WorkloadSignals>,
    observer: Observer,
    scale: Scale,
    records: Vec<serde_json::Value>,
    observe_heap: bool,
}

impl Journey {
    fn drive(&mut self, step: &Step, reference: &[u8]) {
        let sequence = self.records.len() as u64 + 1;
        let previous_head = self
            .lifecycle
            .current_window_publication(self.window)
            .unwrap();
        let roots_before = self.signals.root_renders.get();
        let locals_before = self.signals.local_renders.get();
        assert_eq!(self.driver.pending_input_count(self.window), 0);
        let heap_before = heap_snapshot(self.observe_heap);
        let turn_started = Instant::now();
        let events = match step.input {
            Input::None => Vec::new(),
            Input::Click(y) => click(y),
            Input::Pointer => vec![Event::Pointer(PointerEvent::Move {
                pointer_id: PointerId(1),
                position: Point::new(Px(20.0), Px(100.0)),
                buttons: Default::default(),
                modifiers: Default::default(),
                pointer_type: PointerType::Mouse,
            })],
            Input::Resize => {
                let next = SurfaceMetrics::new(
                    SurfaceMetricsRevision::new(2).unwrap(),
                    RESIZED.0,
                    RESIZED.1,
                    1.0,
                    RenderTargetColorSpace::Srgb,
                    true,
                )
                .unwrap();
                self.lifecycle
                    .with_window_target(self.window, |_, target| {
                        assert_eq!(target.renderer().metrics().physical_size(), SIZE);
                        assert!(
                            matches!(target.renderer_mut().update_metrics(next).unwrap(),
                        MetricsUpdateOutcome::Applied(update) if update.metrics() == next)
                        );
                    })
                    .expect("replace the actual bound GPU texture and metrics");
                vec![Event::WindowResized {
                    width: Px(RESIZED.0 as f32),
                    height: Px(RESIZED.1 as f32),
                }]
            }
        };
        let input_count = events.len();
        for event in events {
            self.driver.enqueue_window_event(self.window, event);
        }
        assert_eq!(self.driver.pending_input_count(self.window), input_count);
        let outcome = self
            .driver
            .drive_window(&mut self.lifecycle, self.window)
            .expect("one exact GPU frame, completed readback, no retry or catch-up frame");
        let drive_us = crate::report::micros(turn_started.elapsed());
        let heap_after = heap_snapshot(self.observe_heap);
        let head = self
            .lifecycle
            .current_window_publication(self.window)
            .unwrap();
        let projection_started = Instant::now();
        let (projection, coordinates) = self
            .lifecycle
            .with_window_target(self.window, |port, target| {
                assert_eq!(port.pending_target_count(), 0);
                assert_eq!(port.pending_platform_completion_count(), 0);
                (
                    port.ui_mut().publication_elements(head, true),
                    target.renderer().coordinates().unwrap(),
                )
            })
            .expect("exact live Window target, without borrowing the Application");
        let elements = projection.expect("full projection of the exact current publication");
        let projection_us = crate::report::micros(projection_started.elapsed());
        let panel = step.reference != 0;
        let membership =
            self.observer
                .observe(self.scale, &elements, panel, step.scene, step.updates);
        let costs = self
            .driver
            .last_ui_frame_costs()
            .expect("actual UI-owner frame costs");
        let observed = self.observed.borrow();
        let current = observed.frames.last().expect("completed actual GPU pixels");
        let authored = (
            self.signals.root_renders.get() - roots_before,
            self.signals.local_renders.get() - locals_before,
        );
        let mut record = serde_json::json!({
            "kind": "exact-mounted-required-gpu-frame", "schema_version": crate::exact_mounted::SCHEMA_VERSION,
            "workload_version": crate::exact_mounted::WORKLOAD_VERSION,
            "phase": step.name, "request_sequence": sequence - 1,
            "expected_frame": sequence, "actual_frame": current.sequence,
            "lifecycle_frame": outcome.frame_sequence(), "publication": format!("{head:?}"),
            "window": format!("{:?}", self.window), "window_scope": format!("{:?}", self.window.scope()),
            "requested_unchanged_records": self.scale.unchanged(), "logical_rows": self.scale.rows(),
            "actual_frame_records": elements.record_count(), "panel": self.signals.panel_created.get(),
            "actual_local_updates": self.signals.local_updates.get(), "actual_scene": self.signals.scene_updates.get(),
            "membership": membership.as_ref().ok(), "membership_error": membership.as_ref().err().map(|e|format!("{e:#}")),
            "projection_cpu_us": projection_us, "drive_through_completed_readback_cpu_us": drive_us,
            "target": current.coordinates.target().get(),
            "target_generation": current.coordinates.target_generation().get(),
            "binding_generation": current.coordinates.binding_generation().get(),
            "metrics_revision": current.metrics.revision().get(), "size": current.metrics.physical_size(),
        });
        let work = serde_json::json!({
            "root_views_authored": authored.0, "local_views_authored": authored.1,
            "input_events": input_count, "publication_progress": outcome.report().publication_progress(),
            "owner_work": crate::report::UiWork::from(costs),
            "render_buffers": current.buffers,
            "renderer_work": crate::report::RendererWork::from(current.perf),
            "host_phase_timings_us": crate::report::PhaseTimings::from(self.driver.last_frame_timings().unwrap()),
            "chunk_count": current.chunk_count, "text_ops": current.text_ops,
            "distinct_text_blob_ids": current.text_blob_ids.len(), "retained_rgba_bytes": current.rgba.len(),
            "ui_renderer_submissions": observed.render_calls, "ui_readback_copy_submissions": observed.frames.len(),
            "ui_completed_readbacks": observed.frames.len(), "reference_submissions_during_lifecycle": 0,
            "performance_verdict": false, "physical_continuity_from_ids": false,
        });
        record
            .as_object_mut()
            .unwrap()
            .extend(work.as_object().unwrap().clone());
        if let Some(heap) = heap_evidence(heap_before, heap_after) {
            record["drive_heap"] = heap;
        }
        let failed_blobs = (current.rgba != reference)
            .then(|| current.text_blob_ids.iter().copied().collect::<Vec<_>>());
        drop(observed);
        if let Some(blobs) = failed_blobs {
            self.lifecycle.with_window_target(self.window, |_,target| {
                let text=target.renderer_mut().services().ui().text();
                for blob in blobs {
                    let mut rectangles=Vec::new();
                    text.selection_rects(blob,(0,usize::MAX),&mut rectangles);
                    eprintln!("exact failed-frame blob {blob:?} whole-text line rectangles: {rectangles:?}");
                }
            }).expect("failed-frame read-only text service diagnostics");
        }
        let observed = self.observed.borrow();
        let current = observed.frames.last().expect("completed actual GPU pixels");
        // Emit real work and failed membership observations before asserting acceptance.
        println!("{record}");
        self.records.push(record);
        let membership =
            membership.expect("actual full complement, topology, content and retained logical IDs");
        assert!(membership.full_graph_verified);
        assert_eq!(membership.actual_frame_records, self.scale.total(panel));
        assert_eq!(
            membership.actual_unchanged_records,
            Some(self.scale.unchanged())
        );
        if panel {
            assert_eq!(membership.logical_membership_matches_setup, Some(true));
        }
        assert_eq!(elements.publication_id(), head);
        assert_eq!(elements.platform_window(), self.window.platform_window());
        assert_eq!(elements.window_scope(), self.window.scope());
        assert_eq!(
            self.lifecycle.current_window_publication(self.window),
            Some(head)
        );
        assert_eq!(outcome.frame_sequence(), sequence);
        assert_eq!(current.sequence, sequence);
        assert_eq!(costs.frame_sequence, sequence);
        assert_eq!(
            costs.mounted_frame_elements as usize,
            elements.record_count()
        );
        assert_eq!(outcome.report().input_progress(), input_count != 0);
        assert!(outcome.report().render_progress() && outcome.report().present_progress());
        assert_eq!(outcome.report().publication_progress(), step.publishes);
        assert_eq!(head != previous_head, step.publishes);
        assert!(!outcome.needs_redraw());
        assert_eq!(outcome.dropped_stale_completions(), 0);
        assert_eq!(self.driver.pending_input_count(self.window), 0);
        assert_eq!(self.driver.rejected_completion_count(), 0);
        assert!(!self.lifecycle.recovery_requested());
        assert_eq!(observed.render_calls, sequence as usize);
        assert_eq!(observed.frames.len(), sequence as usize);
        assert_eq!(self.records.len(), sequence as usize);
        assert_eq!(current.coordinates, coordinates);
        assert_eq!(current.coordinates, observed.frames[0].coordinates);
        let size = LITERALS[step.reference].size;
        assert_eq!(current.metrics.physical_size(), size);
        assert_eq!(
            current.metrics.revision().get(),
            if size == SIZE { 1 } else { 2 }
        );
        assert_eq!(current.metrics.scale_factor(), 1.0);
        assert_eq!(
            authored, step.authored,
            "{}: exact root/child authoring deltas",
            step.name
        );
        assert_eq!(self.signals.panel_created.get(), panel);
        assert_eq!(self.signals.local_updates.get(), step.updates);
        assert_eq!(self.signals.scene_updates.get(), step.scene);
        assert_eq!(costs.phase_retained_inventory.incomplete, 0);
        current.buffers.assert_matches(&costs.scene_assembly);
        assert_eq!(costs.scene_assembly.entries, current.chunk_count as u64);
        assert_eq!(
            costs.scene_assembly.text_blob_references,
            current.text_ops as u64
        );
        assert_eq!(
            costs.scene_assembly.recorded_entries + costs.scene_assembly.slice_entries,
            current.chunk_count as u64
        );
        assert!(costs.scene_assembly.manifest_entry_capacity >= current.chunk_count as u64);
        assert_eq!(current.perf.render_scene_source_chunk_manifest_frames, 1);
        assert_eq!(current.perf.render_scene_source_flat_compat_frames, 0);
        assert_eq!(current.perf.text_scene_resource_missing_glyph_resources, 0);
        assert_eq!(current.perf.gpu_images_live, 0);
        assert_eq!(current.perf.gpu_render_targets_live, 0);
        assert!(current.image_observed.is_none() && current.image_rgba.is_none());
        assert_eq!(observed.release_started, 0);
        assert_region(
            &current.rgba,
            reference,
            size,
            [0, 0, size.0, size.1],
            step.name,
        );
        let top = if panel { 80 } else { 40 };
        for band in [
            [0, 0, size.0, 16],
            [0, top, size.0, top + 22],
            [0, top + 22, size.0, top + 44],
            [0, top + 44, size.0, top + 60],
        ] {
            assert!(
                has_ink(&current.rgba, size, band),
                "{}: literal text band {band:?}",
                step.name
            );
        }
        if matches!(step.input, Input::Click(y) if y == 60.0) {
            let previous = &observed.frames[observed.frames.len() - 2];
            assert_eq!(previous.metrics, current.metrics);
            assert_region(
                &current.rgba,
                &previous.rgba,
                size,
                [0, 0, size.0, 40],
                "local preserves entire header",
            );
            assert_region(
                &current.rgba,
                &previous.rgba,
                size,
                [0, 80, size.0, size.1],
                "local preserves every pixel outside the 40px panel",
            );
            let first = (40 * size.0 * 4) as usize;
            let last = (80 * size.0 * 4) as usize;
            assert_ne!(
                current.rgba[first..last],
                previous.rgba[first..last],
                "local revision must change actual glyph pixels"
            );
            assert_eq!(costs.full_rebuild_lower_mount.calls, 0);
            assert_eq!(costs.construction.physical_owner_handoffs, 1);
            assert_eq!(costs.construction.physical_dirty_kernel_replacements, 2);
            assert_eq!(
                costs.construction.physical_reused_nodes,
                costs.mounted_frame_elements
            );
        } else if sequence > 1 && matches!(step.input, Input::None | Input::Pointer) {
            let previous = &observed.frames[observed.frames.len() - 2];
            assert_region(
                &current.rgba,
                &previous.rgba,
                size,
                [0, 0, size.0, size.1],
                "unchanged/pointer preserves the complete Window",
            );
        }
        if step.name.starts_with("all_dirty") {
            let previous = &observed.frames[observed.frames.len() - 2];
            for bounds in [
                [0, 0, size.0, 40],
                [0, 80, size.0, 124],
                [0, 124, size.0, size.1],
            ] {
                let differs = (bounds[1]..bounds[3]).any(|y| {
                    let first = ((y * size.0 + bounds[0]) * 4) as usize;
                    let last = ((y * size.0 + bounds[2]) * 4) as usize;
                    current.rgba[first..last] != previous.rgba[first..last]
                });
                assert!(
                    differs,
                    "{}: actual chrome, headings and mixed-row bands must change: {bounds:?}",
                    step.name
                );
            }
            assert_eq!(costs.construction.physical_owner_handoffs, 0);
            // Ordinary prepared root publication counts construction, not explicit full-build fallback.
            assert_eq!(costs.full_rebuild_lower_mount.calls, 0);
            assert_eq!(costs.full_rebuild_frame_elements, 0);
            assert_eq!(
                costs.construction.node_constructions as usize,
                self.scale.total(true)
            );
            assert_eq!(
                costs.construction.frame_record_writes as usize,
                self.scale.total(true)
            );
            assert_eq!(costs.construction.pending_kernel_constructions, 0);
            assert_eq!(costs.construction.preserved_record_clones, 0);
        }
    }
}

fn run(
    scale: Scale,
    logical_rows: usize,
    context: &WgpuContext,
    references: &[Vec<u8>],
    observe_heap: bool,
) {
    assert_eq!(scale.rows(), logical_rows);
    assert_eq!(references.len(), LITERALS.len());
    let journey_started = Instant::now();
    let observed = Rc::new(RefCell::new(Observations::default()));
    let signals = Rc::new(WorkloadSignals {
        exact_mounted: Some(scale),
        ..Default::default()
    });
    let mut inner = WgpuBackend::from_context(context.clone());
    configure_manifest_fixture_renderer(inner.renderer_mut());
    let fonts =
        crate::font_environment::configure(inner.renderer_mut()).expect("fixed Workbench fonts");
    inner.renderer_mut().set_perf_enabled(true);
    let id = AppWindowId::from(KeyData::from_ffi((1 << 32) | scale.unchanged() as u64));
    let mut port = NativeLifecyclePort::new();
    port.register_opaque(
        id,
        OpaqueTarget(Rc::clone(&observed)),
        SurfaceMetrics::initial(SIZE.0, SIZE.1),
        OffscreenBackend {
            unrelated_image: None,
            inner,
            observed: Rc::clone(&observed),
            _renderer_drop_observation: RendererDropObservation(Rc::clone(&observed)),
        },
    )
    .unwrap_or_else(|_| panic!("register exact mounted GPU target"));
    port.bind_registered_target(id)
        .unwrap_or_else(|_| panic!("bind exact GPU target"));
    let mut lifecycle = ApplicationLifecycleBootstrap::new(port)
        .attach_ui()
        .unwrap_or_else(|_| panic!("attach exact GPU UI"));
    println!(
        "{}",
        serde_json::json!({
            "kind": "exact-mounted-initial-publication-begin", "unchanged_records": scale.unchanged(),
            "logical_rows": logical_rows, "ui_renderer_submissions": observed.borrow().render_calls,
            "wall_boundary": "immediately before open_initial_window_batch; includes root authoring/publication",
        })
    );
    let publication_heap_before = heap_snapshot(observe_heap);
    let publication_started = Instant::now();
    let opened = lifecycle.open_initial_window_batch(
        vec![LifecycleInitialWindowRequest::new(
            LifecycleWindowRequest::new(
                id,
                ScopeKey::from_u128(0x26_e001 + scale.unchanged() as u128),
                "exact-mounted GPU",
                None,
            ),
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
            let window = cx.window(0).expect("staged exact Window");
            let root = cx.take_root(0).expect("staged production Workbench");
            let members = vec![InitialWindowUiBatchMember::new(
                window.platform_window(),
                Rect::new(
                    Point::default(),
                    Size::new(Px(SIZE.0 as f32), Px(SIZE.1 as f32)),
                ),
                "exact-mounted-gpu",
                root,
            )];
            let (port, authorization) = cx.take_port_and_ui_authorization().unwrap();
            port.ui_mut()
                .publish_initial_window_batch(authorization, members)
                .into_lifecycle_outcome(|_| LifecyclePortError::new(0x26_e001))
        },
    );
    let initial_publication_us = crate::report::micros(publication_started.elapsed());
    let publication_heap_after = heap_snapshot(observe_heap);
    let window = match opened {
        LifecycleInitialWindowBatchOpenOutcome::Committed { windows } => {
            assert_eq!(windows.len(), 1);
            windows[0]
        }
        _ => panic!("exact Workbench initial publication must commit"),
    };
    let head = lifecycle.current_window_publication(window).unwrap();
    let inspection_started = Instant::now();
    let initial_elements = lifecycle
        .with_window_target(window, |port, _| {
            port.ui_mut().publication_elements(head, true)
        })
        .unwrap()
        .expect("actual initial publication, before the first GPU frame");
    let mut observer = Observer::default();
    let initial_membership = observer.observe(scale, &initial_elements, false, 0, 0);
    let mut initial_record = serde_json::json!({
        "kind": "exact-mounted-initial-publication-end", "unchanged_records": scale.unchanged(),
        "publication": format!("{head:?}"), "initial_publication_wall_us": initial_publication_us,
        "projection_and_census_wall_us": crate::report::micros(inspection_started.elapsed()),
        "actual_frame_records": initial_elements.record_count(),
        "membership": initial_membership.as_ref().ok(),
        "membership_error": initial_membership.as_ref().err().map(|error|format!("{error:#}")),
        "root_renders": signals.root_renders.get(), "local_renders": signals.local_renders.get(),
        "ui_renderer_submissions": observed.borrow().render_calls,
        "phase_costs": null, "phase_cost_scope": "initial publication has only this inclusive wall boundary",
    });
    if let Some(heap) = heap_evidence(publication_heap_before, publication_heap_after) {
        initial_record["publication_heap"] = heap;
    }
    println!("{initial_record}");
    assert!(initial_membership.unwrap().full_graph_verified);
    assert_eq!(initial_elements.record_count(), scale.unchanged());
    assert_eq!(initial_elements.publication_id(), head);
    assert_eq!(initial_elements.platform_window(), window.platform_window());
    assert_eq!(initial_elements.window_scope(), window.scope());
    assert_eq!(signals.root_renders.get(), 1);
    assert_eq!(signals.local_renders.get(), 0);
    assert_eq!(observed.borrow().render_calls, 0);
    // The initial projection is temporary diagnostic data, not another retained UI product.
    drop(initial_elements);
    let mut driver = NativeLifecycleFrameDriver::default();
    driver.set_frame_timings_enabled(true);
    let mut journey = Journey {
        lifecycle,
        driver,
        window,
        observed,
        signals,
        observer,
        scale,
        records: Vec::new(),
        observe_heap,
    };
    for step in &STEPS {
        journey.drive(step, &references[step.reference]);
    }
    let frames_before_close = journey.observed.borrow().frames.len();
    println!(
        "{}",
        serde_json::json!({
            "kind": "exact-mounted-close-begin", "unchanged_records": scale.unchanged(),
            "ui_completed_readbacks": frames_before_close, "pending_input": journey.driver.pending_input_count(window),
            "wall_boundary": "all actual GPU readbacks drained before close_window",
        })
    );
    let close_heap_before = heap_snapshot(observe_heap);
    let close_started = Instant::now();
    let closed = journey.lifecycle.close_window(window);
    let close_us = crate::report::micros(close_started.elapsed());
    let close_heap_after = heap_snapshot(observe_heap);
    let mut close_record = serde_json::json!({
        "kind": "exact-mounted-close-end", "unchanged_records": scale.unchanged(),
        "close_wall_us": close_us, "closed": matches!(&closed, LifecycleWindowCloseOutcome::Closed { .. }),
        "release_started": journey.observed.borrow().release_started,
        "release_acknowledged": journey.observed.borrow().release_acknowledged,
        "text_blobs_live_at_release": journey.observed.borrow().text_blobs_live_at_release,
    });
    if let Some(heap) = heap_evidence(close_heap_before, close_heap_after) {
        close_record["close_heap"] = heap;
    }
    println!("{close_record}");
    assert!(matches!(closed, LifecycleWindowCloseOutcome::Closed { .. }));
    assert!(journey.lifecycle.window_for_platform(id).is_none());
    assert!(!journey.lifecycle.recovery_requested());
    let exit_heap_before = heap_snapshot(observe_heap);
    let exit_started = Instant::now();
    let mut exit = journey.lifecycle.begin_final_exit();
    let final_outcome = exit.poll();
    let exit_us = crate::report::micros(exit_started.elapsed());
    let exit_heap_after = heap_snapshot(observe_heap);
    let mut exit_record = serde_json::json!({
        "kind": "exact-mounted-final-exit", "unchanged_records": scale.unchanged(),
        "final_exit_wall_us": exit_us, "exited": matches!(&final_outcome, LifecycleFinalExitOutcome::Exited),
    });
    if let Some(heap) = heap_evidence(exit_heap_before, exit_heap_after) {
        exit_record["final_exit_heap"] = heap;
    }
    println!("{exit_record}");
    assert!(matches!(final_outcome, LifecycleFinalExitOutcome::Exited));
    drop(exit);
    drop(journey.driver);
    let observed = journey.observed.borrow();
    println!(
        "{}",
        serde_json::json!({
            "kind": "exact-mounted-required-gpu-accounting", "schema_version": crate::exact_mounted::SCHEMA_VERSION,
            "workload_version": crate::exact_mounted::WORKLOAD_VERSION,
            "unchanged_records": scale.unchanged(), "logical_rows": logical_rows,
            "initial_publication_wall_us": initial_publication_us, "close_wall_us": close_us,
            "final_exit_wall_us": exit_us, "journey_wall_us": crate::report::micros(journey_started.elapsed()),
            "journey_wall_scope": "backend/runtime construction through consuming final exit and driver drop; excludes references and shared Device construction",
            "ui_renderer_submissions": observed.render_calls, "ui_readback_copy_submissions": observed.frames.len(),
            "ui_completed_readbacks": observed.frames.len(), "frame_records": journey.records,
            "reference_renderer_submissions": references.len(), "reference_readback_copy_submissions": references.len(),
            "reference_completed_readbacks": references.len(), "reference_submissions_during_lifecycle": 0,
            "release_started": observed.release_started, "release_acknowledged": observed.release_acknowledged,
            "services_during_release": observed.services_during_release,
            "text_blobs_live_at_release": observed.text_blobs_live_at_release, "text_blobs_live": observed.live_text_blobs,
            "targets_dropped": observed.targets_dropped, "renderers_dropped": observed.renderers_dropped,
            "closed": true, "final_exited": true, "actual_gpu": true, "raw_committed_membership_observed": true,
            "performance_verdict": false, "os_surface": false, "physical_display": false,
            "full_memory_verdict": false, "release_cost_verdict": false, "in_flight_admission": false,
            "physical_continuity_from_ids": false, "fonts": fonts,
        })
    );
    assert_eq!(observed.frames.len(), STEPS.len());
    assert_eq!(observed.frames.len(), frames_before_close);
    assert_eq!(observed.render_calls, STEPS.len());
    assert_eq!(observed.release_started, 1);
    assert_eq!(observed.release_acknowledged, 1);
    assert!(observed.services_during_release > 0);
    assert_eq!(observed.text_blobs_live_at_release, Some(0));
    assert_eq!(observed.live_text_blobs, 0);
    assert_eq!(observed.targets_dropped, 1);
    assert_eq!(observed.renderers_dropped, 1);
}

#[test]
#[ignore = "manual required-M4/Metal exact full-complement scales; real offscreen UI and literal readbacks"]
fn native_manifest_exact_mounted_complements_preserve_members_and_pixels_through_full_cycles() {
    assert_eq!(std::env::var("FRET_TEXT_SYSTEM_FONTS").as_deref(), Ok("0"));
    assert_eq!(
        std::env::var("FRET_TEXT_RELEASED_BLOB_CACHE_ENTRIES").as_deref(),
        Ok("0")
    );
    let context = required_hardware_context();
    let info = context.adapter.get_info();
    assert_eq!(info.backend, wgpu::Backend::Metal, "required Metal adapter");
    assert!(
        info.name.contains("M4"),
        "required M4 hardware; observed {info:?}"
    );
    println!(
        "{}",
        serde_json::json!({
            "kind": "exact-mounted-required-gpu-adapter", "name": info.name,
            "backend": format!("{:?}", info.backend), "device_type": format!("{:?}", info.device_type),
            "contract_base": "22705117003604620a21f5c6295b4a61e2eb16f2", "contract_revision": 2,
            "performance_verdict": false,
        })
    );
    for (unchanged, rows, heading) in SCALES {
        let scale = Scale::new(unchanged).expect("one frozen exact complement scale");
        let references = literal_frames(&context, unchanged, heading);
        run(scale, rows, &context, &references, false);
    }
}

#[cfg(all(feature = "heap-profile", feature = "scene-encoding-reference"))]
#[test]
#[ignore = "manual one-scale actual-GPU allocation evidence; explicit scale/mode and fixed fonts required"]
fn native_manifest_exact_mounted_full_cycle_heap_evidence() {
    assert_eq!(std::env::var("FRET_TEXT_SYSTEM_FONTS").as_deref(), Ok("0"));
    assert_eq!(
        std::env::var("FRET_TEXT_RELEASED_BLOB_CACHE_ENTRIES").as_deref(),
        Ok("0")
    );
    let requested = std::env::var("FRET_EXACT_MOUNTED_SCALE")
        .expect("explicit FRET_EXACT_MOUNTED_SCALE required");
    let scale = Scale::new(requested.parse().expect("exact scale must be an integer"))
        .expect("exact scale must be 100, 1000 or 10000");
    let direct_requested = match std::env::var("FRET_U28_DIRECT_COMPACT_REFERENCE").as_deref() {
        Ok("0") => false,
        Ok("1") => true,
        _ => panic!("explicit FRET_U28_DIRECT_COMPACT_REFERENCE=0 or 1 required"),
    };
    let (_, rows, heading) = SCALES
        .into_iter()
        .find(|(unchanged, _, _)| *unchanged == scale.unchanged())
        .expect("independent authored row count and heading");
    let context = required_hardware_context();
    let info = context.adapter.get_info();
    assert_eq!(info.backend, wgpu::Backend::Metal, "required Metal adapter");
    assert!(info.name.contains("M4"), "required M4; observed {info:?}");
    let references = literal_frames(&context, scale.unchanged(), heading);
    let suffix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock after Unix epoch")
        .as_nanos();
    let directory = std::env::temp_dir().join(format!(
        "fret-exact-gpu-heap-{}-{}-{suffix}",
        scale.unchanged(),
        std::process::id(),
    ));
    std::fs::create_dir(&directory).expect("unique profile directory");
    let profile_path = directory.join("dhat-heap.json");
    println!(
        "{}",
        serde_json::json!({
            "kind": "exact-mounted-gpu-heap-begin", "observation_version": 1,
            "unchanged_records": scale.unchanged(), "direct_requested": direct_requested,
            "profile_path": profile_path, "reference_completed_readbacks": references.len(),
            "adapter": format!("{info:?}"), "native_os_surface": false,
        })
    );
    let profiler = dhat::Profiler::builder().file_name(&profile_path).build();
    let before_cycle = heap_snapshot(true).unwrap();
    run(scale, rows, &context, &references, true);
    // All run-local owners are gone; the borrowed Device and literal references remain outside.
    let after_cycle = heap_snapshot(true).unwrap();
    drop(profiler);
    let profile_bytes = std::fs::read(&profile_path).expect("standard DHAT profile written");
    let profile: serde_json::Value =
        serde_json::from_slice(&profile_bytes).expect("valid standard DHAT JSON");
    assert!(profile.get("pps").is_some_and(serde_json::Value::is_array));
    assert!(after_cycle.total_bytes > before_cycle.total_bytes);
    assert!(after_cycle.total_blocks > before_cycle.total_blocks);
    println!(
        "{}",
        serde_json::json!({
            "kind": "exact-mounted-gpu-full-cycle-heap", "observation_version": 1,
            "fixture_schema_version": crate::exact_mounted::SCHEMA_VERSION,
            "workload_version": crate::exact_mounted::WORKLOAD_VERSION,
            "unchanged_records": scale.unchanged(), "logical_rows": rows,
            "direct_requested": direct_requested, "expected_ui_frames": STEPS.len(),
            "actual_route_evidence": "each original frame's renderer_work and executed-route assertions",
            "profile_path": profile_path, "profile_json_valid": true,
            "heap_before_cycle": before_cycle, "heap_after_cycle": after_cycle,
            "cycle_delta": crate::report::HeapDelta::between(before_cycle, after_cycle),
            "cycle_scope": "prepared Device and six completed literal references before profiling; signals/backend/runtime construction, initial publication, nine UI GPU readbacks, diagnostics/assertions/JSON, close/final exit and all run-local drops included",
            "drive_scope": "before input construction or texture/metrics resize through actual completed-readback driver return; following full projection/census/JSON is separate and remains whole-cycle cost",
            "heap_scope": "process-wide Rust requested/reallocated and tracked-window live/peak bytes, including background threads, readback/sentinel and nine retained RGBA/JSON records; inclusive intervals overlap; peak is profile-wide",
            "preexisting_storage": "initially untracked, deallocations ignored; reallocations during profiling import the new allocation; context/literal storage stays alive outside",
            "limits": "native allocator/Metal memory, RSS, machine copies, exclusive owner roles and deferred process writers are not measured; final tracked nonzero is not an owner leak verdict",
            "actual_gpu": true, "native_os_surface": false, "timing_baseline": false,
            "performance_verdict": false, "full_owner_live_set_verdict": false,
            "copied_bytes_measured": false, "iterations_per_tuple": 1,
        })
    );
}
