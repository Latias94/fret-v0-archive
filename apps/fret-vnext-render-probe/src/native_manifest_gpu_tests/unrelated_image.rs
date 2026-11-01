//! Required-adapter image replacements with independent source copies and unchanged UI pixels.
//!
//! Source texture copies are separate queue work after each completed UI readback. They add no
//! lifecycle frames or Renderer calls and establish no OS-surface, timing, in-flight, memory,
//! cache-locality, or cost-benefit result.

use super::*;
use crate::report::ImageSnapshot;
use crate::unrelated_image::{CYCLE_REQUESTS, Control, GpuFixture, request};
use crate::workload::{Workbench, WorkloadSignals};
use fret_host_winit::NativeLifecycleFrameOutcome;

// Step, dimensions, payload/upload bytes, and every source pixel are literal acceptance values.
// Neither request() nor the observed snapshot supplies an oracle.
type LiteralReplacement = (&'static str, (u32, u32), u64, [u8; 4]);
const REPLACEMENTS: [LiteralReplacement; 4] = [
    ("replace_green_128x32", (128, 32), 16_384, [0, 255, 0, 255]),
    ("replace_red_64x32", (64, 32), 8_192, [255, 0, 0, 255]),
    ("replace_green_128x32", (128, 32), 16_384, [0, 255, 0, 255]),
    ("replace_red_64x32", (64, 32), 8_192, [255, 0, 0, 255]),
];
const INITIAL_SNAPSHOT: ImageSnapshot = ImageSnapshot {
    input_id: 0,
    sequence: 0,
    image_size: (64, 32),
    source_bytes: 0,
    upload_bytes: 0,
    image_generation_delta: Some(0),
    target_generation_delta: Some(0),
};

fn assert_turn(outcome: NativeLifecycleFrameOutcome, sequence: u64, has_input: bool) {
    assert_eq!(outcome.frame_sequence(), sequence);
    assert_eq!(outcome.report().input_progress(), has_input);
    assert!(outcome.report().render_progress() && outcome.report().present_progress());
    assert!(!outcome.needs_redraw());
    assert_eq!(outcome.dropped_stale_completions(), 0);
}

fn assert_uniform_rgba(rgba: &[u8], bytes: usize, color: [u8; 4]) {
    assert_eq!(rgba.len(), bytes, "all source bytes must be read back");
    let first_mismatch = rgba.chunks_exact(4).position(|pixel| pixel != color);
    assert_eq!(
        first_mismatch, None,
        "every RGBA source pixel must equal the independent literal {color:?}"
    );
}

fn assert_fixed_viewport(frame: &PixelFrame) {
    // Fixed interior samples of the 64x32 target stretched into the y=80..120 UI row.
    // Linear 0/1 channels remain exact through the final sRGB transfer.
    for (x, y, color) in [
        (20, 90, [0, 255, 255, 255]),
        (300, 90, [255, 255, 0, 255]),
        (20, 110, [0, 0, 255, 255]),
        (300, 110, [255, 255, 255, 255]),
    ] {
        assert_eq!(
            pixel(frame, x, y),
            color,
            "actual frame {}: fixed viewport sample ({x},{y})",
            frame.sequence
        );
    }
}

fn assert_readback_counts(observed: &Observations, expected: usize) {
    let ui_readbacks = observed.frames.len();
    let source_image_copy_witnesses = observed
        .frames
        .iter()
        .filter(|frame| frame.image_rgba.is_some())
        .count();
    let image_snapshots = observed
        .frames
        .iter()
        .filter(|frame| frame.image_observed.is_some())
        .count();
    assert_eq!(observed.render_calls, expected, "native UI render calls");
    assert_eq!(ui_readbacks, expected, "completed UI readbacks");
    assert_eq!(
        source_image_copy_witnesses, expected,
        "direct source texture copies are counted separately from UI readbacks"
    );
    assert_eq!(
        image_snapshots, expected,
        "one actual snapshot per UI frame"
    );
}

#[test]
#[ignore = "manual required-adapter unrelated image replacements and fixed viewport pixels; offscreen GPU"]
fn native_manifest_unrelated_image_updates_preserve_workbench_and_fixed_viewport_pixels() {
    assert_eq!(std::env::var("FRET_TEXT_SYSTEM_FONTS").as_deref(), Ok("0"));
    assert_eq!(
        std::env::var("FRET_TEXT_RELEASED_BLOB_CACHE_ENTRIES").as_deref(),
        Ok("0")
    );
    assert_eq!(SIZE, (320, 240));
    assert_eq!(CYCLE_REQUESTS, 2);
    assert_eq!(REPLACEMENTS.len(), 4, "two independent two-request cycles");

    let observed = Rc::new(RefCell::new(Observations::default()));
    let control = Rc::new(RefCell::new(Control::new(true)));
    let signals = Rc::new(WorkloadSignals {
        unrelated_image: Some(Rc::clone(&control)),
        ..Default::default()
    });
    let mut inner = WgpuBackend::from_context(required_hardware_context());
    configure_manifest_fixture_renderer(inner.renderer_mut());
    crate::font_environment::configure(inner.renderer_mut()).expect("fixed bundled image fonts");
    inner.renderer_mut().set_perf_enabled(true);
    let fixture = GpuFixture::new(&mut inner, Rc::clone(&control))
        .expect("register the owned image and fixed external target before UI bootstrap");
    let fixed_target = control.borrow().target().expect("registered fixed target");
    assert!(!control.borrow().released);
    assert!(control.borrow().latest.is_none());

    let id = AppWindowId::from(KeyData::from_ffi((1 << 32) | 31));
    let metrics = SurfaceMetrics::initial(320, 240);
    let mut port = NativeLifecyclePort::new();
    port.register_opaque(
        id,
        OpaqueTarget(Rc::clone(&observed)),
        metrics,
        OffscreenBackend {
            unrelated_image: Some(fixture),
            inner,
            observed: Rc::clone(&observed),
            _renderer_drop_observation: RendererDropObservation(Rc::clone(&observed)),
        },
    )
    .unwrap_or_else(|_| panic!("register unrelated image offscreen target"));
    port.bind_registered_target(id)
        .unwrap_or_else(|_| panic!("bind unrelated image offscreen target"));
    let mut lifecycle = ApplicationLifecycleBootstrap::new(port)
        .attach_ui()
        .unwrap_or_else(|_| panic!("attach unrelated image UI"));
    let opened = lifecycle.open_initial_window_batch(
        vec![LifecycleInitialWindowRequest::new(
            LifecycleWindowRequest::new(
                id,
                ScopeKey::from_u128(0x26_1a02),
                "unrelated image offscreen",
                None,
            ),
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
            let window = cx.window(0).expect("staged unrelated image Window");
            let root = cx.take_root(0).expect("staged image Workbench");
            let members = vec![InitialWindowUiBatchMember::new(
                window.platform_window(),
                Rect::new(Point::default(), Size::new(Px(320.0), Px(240.0))),
                "unrelated-image-offscreen",
                root,
            )];
            let (port, authorization) = cx.take_port_and_ui_authorization().unwrap();
            port.ui_mut()
                .publish_initial_window_batch(authorization, members)
                .into_lifecycle_outcome(|_| LifecyclePortError::new(0x26_1a02))
        },
    );
    let window = match opened {
        LifecycleInitialWindowBatchOpenOutcome::Committed { windows } => {
            assert_eq!(windows.len(), 1);
            windows[0]
        }
        _ => panic!("the real unrelated image Workbench must commit"),
    };

    let mut frames = NativeLifecycleFrameDriver::default();
    let initial = frames
        .drive_window(&mut lifecycle, window)
        .expect("initial image workload submission, completion and readbacks");
    assert_turn(initial, 1, false);
    assert_eq!(frames.pending_input_count(window), 0);
    assert_eq!(frames.rejected_completion_count(), 0);
    assert!(!lifecycle.recovery_requested());
    assert!(!signals.panel_created.get());
    let initial_image_rgba = {
        let o = observed.borrow();
        assert_readback_counts(&o, 1);
        let first = &o.frames[0];
        assert_eq!(first.sequence, 1);
        assert_eq!(first.metrics, metrics);
        assert_eq!(first.image_observed, Some(INITIAL_SNAPSHOT));
        assert_eq!(control.borrow().latest, Some(INITIAL_SNAPSHOT));
        assert!(first.perf.gpu_images_live > 0);
        assert!(first.perf.gpu_render_targets_live > 0);
        let rgba = first.image_rgba.as_ref().expect("initial source copy");
        assert_uniform_rgba(rgba, 8_192, [255, 0, 0, 255]);
        rgba.clone()
    };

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
    assert_eq!(frames.pending_input_count(window), 2);
    let setup = frames
        .drive_window(&mut lifecycle, window)
        .expect("create the real LocalPanel and read back the complete setup baseline");
    assert_turn(setup, 2, true);
    assert!(setup.report().publication_progress());
    assert_eq!(frames.pending_input_count(window), 0);
    assert_eq!(frames.rejected_completion_count(), 0);
    assert!(!lifecycle.recovery_requested());
    assert!(signals.panel_created.get());
    assert_eq!(signals.local_updates.get(), 0);
    assert_eq!(signals.scene_updates.get(), 0);
    let authoring_baseline = (signals.root_renders.get(), signals.local_renders.get());
    assert!(authoring_baseline.0 > 0 && authoring_baseline.1 > 0);
    let baseline_rgba = {
        let o = observed.borrow();
        assert_readback_counts(&o, 2);
        let first = &o.frames[0];
        let baseline = &o.frames[1];
        assert_eq!(baseline.sequence, 2);
        assert_eq!(baseline.coordinates, first.coordinates);
        assert_eq!(baseline.metrics, metrics);
        assert_eq!(baseline.metrics.scale_factor(), 1.0);
        assert_eq!(baseline.rgba.len(), 307_200);
        assert_eq!(baseline.chunk_count, 1, "complete authored Window manifest");
        assert!(baseline.text_ops > 0 && !baseline.text_blob_ids.is_empty());
        assert_eq!(baseline.image_observed, Some(INITIAL_SNAPSHOT));
        assert_eq!(control.borrow().latest, Some(INITIAL_SNAPSHOT));
        assert_eq!(control.borrow().target(), Some(fixed_target));
        assert_eq!(
            baseline.perf.gpu_image_registry_generation,
            first.perf.gpu_image_registry_generation
        );
        assert_eq!(
            baseline.perf.gpu_render_target_registry_generation,
            first.perf.gpu_render_target_registry_generation
        );
        assert_eq!(baseline.perf.gpu_images_live, first.perf.gpu_images_live);
        assert_eq!(
            baseline.perf.gpu_render_targets_live,
            first.perf.gpu_render_targets_live
        );
        assert!(baseline.perf.viewport_draw_calls > 0);
        let source = baseline.image_rgba.as_ref().expect("setup source copy");
        assert_uniform_rgba(source, 8_192, [255, 0, 0, 255]);
        assert!(source == &initial_image_rgba);
        assert_fixed_viewport(baseline);
        baseline.rgba.clone()
    };

    for (index, &(step, size, bytes, color)) in REPLACEMENTS.iter().enumerate() {
        let sequence = index as u64 + 1;
        // Setup occupies input 1; the four admitted replacement IDs are independently fixed.
        let input_id = [2, 3, 4, 5][index];
        let script = request(sequence).expect("fixed unrelated image request");
        assert_eq!(script.step, step);
        assert_eq!(script.size, size);
        assert_uniform_rgba(&script.bytes, bytes as usize, color);
        let expected = ImageSnapshot {
            input_id,
            sequence,
            image_size: size,
            source_bytes: bytes,
            upload_bytes: bytes,
            image_generation_delta: Some(sequence),
            target_generation_delta: Some(0),
        };

        let before = control.borrow().latest;
        assert_eq!(frames.pending_input_count(window), 0);
        control
            .borrow_mut()
            .queue(input_id, sequence, script)
            .expect("queue one actual replacement in the backend owner");
        assert_eq!(
            control.borrow().latest,
            before,
            "queueing alone uploads nothing"
        );
        // No portable event, Entity update, or extra Renderer call drives these requests.
        let outcome = frames
            .drive_window(&mut lifecycle, window)
            .expect("requested image replacement, UI render and both independent readbacks");
        assert_turn(outcome, sequence + 2, false);
        assert!(!outcome.report().publication_progress());
        assert_eq!(frames.pending_input_count(window), 0);
        assert_eq!(frames.rejected_completion_count(), 0);
        assert!(!lifecycle.recovery_requested());
        assert!(signals.panel_created.get());
        assert_eq!(
            (signals.root_renders.get(), signals.local_renders.get()),
            authoring_baseline,
            "request {sequence}: image replacement must not reauthor either Entity"
        );
        assert_eq!(signals.local_updates.get(), 0);
        assert_eq!(
            signals.scene_updates.get(),
            0,
            "setup scene revision remains zero"
        );
        assert_eq!(control.borrow().latest, Some(expected));
        assert_eq!(control.borrow().target(), Some(fixed_target));
        assert!(!control.borrow().released);

        let o = observed.borrow();
        assert_readback_counts(&o, index + 3);
        assert_eq!(
            (
                o.release_started,
                o.release_acknowledged,
                o.targets_dropped,
                o.renderers_dropped
            ),
            (0, 0, 0, 0)
        );
        assert!(!o.image_resources_released);
        let first = &o.frames[0];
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
        assert_eq!(current.rgba.len(), 307_200);
        assert!(
            current.rgba == baseline_rgba,
            "request {sequence}: every Workbench RGBA byte, including the fixed viewport, must equal setup"
        );
        assert_fixed_viewport(current);
        assert_eq!(current.chunk_count, baseline.chunk_count);
        assert_eq!(current.text_ops, baseline.text_ops);
        assert_eq!(current.text_blob_ids, baseline.text_blob_ids);
        assert_eq!(current.image_observed, Some(expected));
        let image_observed = current.image_observed.expect("actual image snapshot");
        let source = current
            .image_rgba
            .as_ref()
            .expect("actual source texture copy");
        assert_uniform_rgba(source, bytes as usize, color);
        assert!(
            source != previous.image_rgba.as_ref().expect("previous source copy"),
            "request {sequence}: the complete current source must change from the previous copy"
        );
        if index.is_multiple_of(2) {
            assert!(
                source != &initial_image_rgba,
                "green must differ from initial red"
            );
        } else {
            // Red deliberately restores initial bytes; the owner generation still advances.
            assert!(
                source == &initial_image_rgba,
                "red must restore every initial byte"
            );
        }
        let perf = &current.perf;
        assert_eq!(
            perf.gpu_image_registry_generation,
            baseline.perf.gpu_image_registry_generation + sequence,
            "request {sequence}: current owner generation advances once per replacement"
        );
        assert_eq!(
            perf.gpu_image_registry_generation - first.perf.gpu_image_registry_generation,
            sequence,
            "the diagnostic delta is measured from the actual startup owner state"
        );
        assert_eq!(
            perf.gpu_render_target_registry_generation,
            baseline.perf.gpu_render_target_registry_generation,
            "the fixed target owner generation must stay unchanged"
        );
        assert_eq!(perf.gpu_images_live, baseline.perf.gpu_images_live);
        assert_eq!(
            perf.gpu_render_targets_live,
            baseline.perf.gpu_render_targets_live
        );
        assert!(perf.viewport_draw_calls > 0);

        // Observe existing global-key/chunk work without assuming a selective-cache fix.
        // Process-global upload counters retain their best-effort attribution scope.
        eprintln!(
            "unrelated-image request {sequence} frame {}: generations(image={}, target={}) \
             live(images={}, targets={}); whole_encoding(hits={}, misses={}, reasons={:#x}); \
             chunk_keys(entries={}, hits={}, misses={}, stale={}); \
             chunk_payload(entries={}, hits={}, misses={}, encoded={}); \
             work_us(encode={}, plan={}, upload={}); \
             encoded_ops(quad={}, text={}, image={}, viewport={}); \
             uploads(image_count={}, image_bytes={}, text_count={}, text_bytes={}); \
             fixture(source_bytes={}, upload_bytes={}); geometry_upload={:?}",
            current.sequence,
            perf.gpu_image_registry_generation,
            perf.gpu_render_target_registry_generation,
            perf.gpu_images_live,
            perf.gpu_render_targets_live,
            perf.scene_encoding_cache_hits,
            perf.scene_encoding_cache_misses,
            perf.scene_encoding_cache_last_miss_reasons,
            perf.scene_chunk_encoding_key_cache_entries,
            perf.scene_chunk_encoding_key_cache_hits,
            perf.scene_chunk_encoding_key_cache_misses,
            perf.scene_chunk_encoding_key_cache_stale_entries,
            perf.scene_chunk_encoding_payload_entries_live,
            perf.scene_chunk_encoding_payload_cache_hits,
            perf.scene_chunk_encoding_payload_cache_misses,
            perf.scene_chunk_encoding_payload_chunks_encoded,
            perf.encode_scene_us,
            perf.plan_compile_us,
            perf.upload_us,
            perf.encode_scene_quad_ops,
            perf.encode_scene_text_ops,
            perf.encode_scene_image_ops,
            perf.encode_scene_viewport_ops,
            perf.image_uploads,
            perf.image_upload_bytes,
            perf.text_atlas_uploads,
            perf.text_atlas_upload_bytes,
            image_observed.source_bytes,
            image_observed.upload_bytes,
            perf.geometry_upload
        );
    }

    // A separate unchanged presentation is a counterfactual control, not a fifth replacement.
    let unchanged = frames
        .drive_window(&mut lifecycle, window)
        .expect("unchanged presentation control");
    assert_turn(unchanged, 7, false);
    assert!(!unchanged.report().publication_progress());
    assert_eq!(
        (signals.root_renders.get(), signals.local_renders.get()),
        authoring_baseline
    );
    {
        let o = observed.borrow();
        assert_readback_counts(&o, 7);
        let before = &o.frames[5];
        let control = &o.frames[6];
        assert_eq!(control.sequence, 7);
        assert_eq!(control.rgba, baseline_rgba);
        assert_eq!(control.image_rgba, before.image_rgba);
        assert_eq!(control.image_observed, before.image_observed);
        assert_eq!(
            control.perf.gpu_image_registry_generation,
            before.perf.gpu_image_registry_generation
        );
        assert_eq!(
            control.perf.gpu_render_target_registry_generation,
            before.perf.gpu_render_target_registry_generation
        );
        assert_fixed_viewport(control);
        eprintln!(
            "unrelated-image unchanged control frame 7: whole_encoding(hits={}, misses={}, reasons={:#x}); encoded_ops(quad={}, text={}, image={}, viewport={}); geometry_upload={:?}",
            control.perf.scene_encoding_cache_hits,
            control.perf.scene_encoding_cache_misses,
            control.perf.scene_encoding_cache_last_miss_reasons,
            control.perf.encode_scene_quad_ops,
            control.perf.encode_scene_text_ops,
            control.perf.encode_scene_image_ops,
            control.perf.encode_scene_viewport_ops,
            control.perf.geometry_upload,
        );
    }
    assert_eq!(frames.pending_input_count(window), 0);
    assert!(!lifecycle.recovery_requested());
    assert!(matches!(
        lifecycle.close_window(window),
        LifecycleWindowCloseOutcome::Closed { .. }
    ));
    assert!(lifecycle.window_for_platform(id).is_none());
    assert!(!lifecycle.recovery_requested());
    assert!(control.borrow().released);
    {
        let o = observed.borrow();
        assert_readback_counts(&o, 7);
        assert!(o.image_resources_released);
        assert_eq!(o.images_live_at_release, Some(0));
        assert_eq!(o.render_targets_live_at_release, Some(0));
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
    assert_readback_counts(&o, 7);
    assert_eq!(
        o.frames
            .iter()
            .map(|frame| frame.sequence)
            .collect::<Vec<_>>(),
        [1, 2, 3, 4, 5, 6, 7]
    );
    assert_eq!(o.release_started, 1);
    assert_eq!(o.release_acknowledged, 1);
    assert_eq!(o.targets_dropped, 1);
    assert_eq!(o.renderers_dropped, 1);
    assert!(control.borrow().released);
    println!(
        "unrelated-image: 7 native UI frames, 7 completed UI readbacks, and separately 7 direct \
         source image copy witnesses; two green/red replacement cycles, actual image owner \
         generation deltas 1..4 and fixed target delta 0, every setup UI byte and fixed quadrant \
         sample preserved, stable authored text/chunks, explicit image/target unregister and zero \
         text blobs before one release acknowledgment; final unchanged presentation is a separate control, \
         offscreen behavior only, no OS surface, \
         performance, in-flight, complete-memory, cache-locality or cost-benefit claim"
    );
}

#[test]
#[ignore = "manual required-adapter registered ImageId view sampling; separate from UI cache evidence"]
fn unrelated_image_registered_id_samples_each_actual_replacement_view() {
    use fret_core::scene::ImageSamplingHint;
    use fret_core::{
        DrawOrder, SceneChunkManifest, SceneChunkManifestEntry, SceneRecording, UvRect,
    };
    let mut inner = WgpuBackend::from_context(required_hardware_context());
    configure_manifest_fixture_renderer(inner.renderer_mut());
    inner.renderer_mut().set_perf_enabled(true);
    let control = Rc::new(RefCell::new(Control::new(true)));
    let mut fixture =
        GpuFixture::new(&mut inner, Rc::clone(&control)).expect("registered image witness");
    let image = fixture.image_id();
    let metrics = SurfaceMetrics::initial(64, 32);
    let surface = texture(&inner.context().device, metrics);
    let view = surface.create_view(&Default::default());
    for index in 0..=4 {
        let (expected_size, expected_color) = if index == 0 {
            ((64, 32), [255, 0, 0, 255])
        } else {
            let (_, size, bytes, color) = REPLACEMENTS[index - 1];
            let script = request(index as u64).unwrap();
            assert_eq!(script.size, size);
            assert_uniform_rgba(&script.bytes, bytes as usize, color);
            control
                .borrow_mut()
                .queue(index as u64, index as u64, script)
                .unwrap();
            assert!(fixture.apply_pending(&mut inner).unwrap());
            (size, color)
        };
        assert_eq!(
            fixture.image_id(),
            image,
            "same registered ImageId at every replacement"
        );
        let bounds = Rect::new(Point::default(), Size::new(Px(64.0), Px(32.0)));
        let mut scene = SceneRecording::default();
        scene.push(SceneOp::ImageRegion {
            order: DrawOrder(0),
            rect: bounds,
            image,
            uv: UvRect::FULL,
            sampling: ImageSamplingHint::Nearest,
            opacity: 1.0,
        });
        let mut manifest = SceneChunkManifest::default();
        manifest.push(SceneChunkManifestEntry::new(
            scene.into(),
            bounds,
            Point::default(),
        ));
        let device = inner.context().device.clone();
        let queue = inner.context().queue.clone();
        let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let commands = inner.renderer_mut().render_scene(
            &device,
            &queue,
            RenderSceneParams {
                format: FORMAT,
                target_view: &view,
                source: RenderSceneSourceSelection::chunk_manifest(&manifest, None),
                clear: fret_render_wgpu::ClearColor(wgpu::Color {
                    r: 1.0,
                    g: 0.0,
                    b: 1.0,
                    a: 1.0,
                }),
                scale_factor: 1.0,
                viewport_size: (64, 32),
            },
        );
        let perf = inner
            .renderer_mut()
            .take_last_frame_perf_snapshot()
            .expect("registered-view owner diagnostics");
        assert_manifest_fixture_encoding_route(inner.renderer(), &perf);
        assert!(perf.image_draw_calls > 0);
        assert_eq!(perf.render_scene_source_chunk_manifest_frames, 1);
        let observed = fixture.observe(Some(&perf)).unwrap();
        assert_eq!(observed.sequence, index as u64);
        assert_eq!(observed.image_size, expected_size);
        assert_eq!(observed.image_generation_delta, Some(index as u64));
        assert_eq!(observed.target_generation_delta, Some(0));
        let rgba = submit_readback(inner.context(), &surface, commands, validation);
        assert_eq!(rgba.len(), 64 * 32 * 4);
        for y in 2..30 {
            for x in 2..62 {
                let offset = (y * 64 + x) * 4;
                assert_eq!(
                    rgba[offset..offset + 4],
                    expected_color,
                    "registered image replacement {index} pixel({x},{y})"
                );
            }
        }
        drop(manifest);
    }
    fixture
        .release(&mut inner)
        .expect("registered-view witness resources retire after readback");
    assert!(control.borrow().released);
    let perf = inner.renderer_mut().take_perf_snapshot().unwrap();
    assert_eq!(perf.gpu_images_live, 0);
    assert_eq!(perf.gpu_render_targets_live, 0);
    println!(
        "registered ImageId witness: five separate Renderer projections/readbacks prove actual registry view selection across four replacements; outside the seven UI/cache frames and seven source copies, no native lifecycle/input latency or performance claim"
    );
}
