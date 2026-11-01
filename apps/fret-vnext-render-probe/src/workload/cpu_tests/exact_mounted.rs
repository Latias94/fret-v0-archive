//! Complete exact-complement CPU journeys over the production Workbench and native lifecycle.
//! The existing injected backend supplies no GPU, OS-surface, or release-timing evidence.

use super::*;

use std::time::Instant;

use fret_render::{RenderTargetColorSpace, SurfaceCoordinates, SurfaceMetricsRevision};
use fret_runtime::lifecycle::{ApplicationLifecycle, LifecycleWindowId};

use crate::exact_mounted::{Observation, Observer, Scale};
use crate::report::PhaseTimings;

type CpuLifecycle = ApplicationLifecycle<NativeLifecyclePort<HeadlessBackend>>;

#[derive(serde::Serialize)]
struct Boundary {
    elapsed_ns: u128,
    heap: Option<FrameHeapEvidence>,
}

fn finish_boundary(started: Instant, before: Option<HeapSnapshot>, observe_heap: bool) -> Boundary {
    let after = heap_snapshot(observe_heap);
    Boundary {
        elapsed_ns: started.elapsed().as_nanos(),
        heap: frame_heap_evidence(before, after),
    }
}

struct TargetDrop(Rc<Cell<usize>>);

impl Drop for TargetDrop {
    fn drop(&mut self) {
        self.0.set(self.0.get() + 1);
    }
}

#[derive(serde::Serialize)]
struct ExactFrameEvidence {
    action: &'static str,
    frame_sequence: u64,
    input_packets: usize,
    target: u64,
    target_generation: u64,
    binding_generation: u64,
    metrics_revision: u64,
    physical_size: (u32, u32),
    root_views_authored: u64,
    local_views_authored: u64,
    drive: Boundary,
    diagnostic_inspection: Boundary,
    native_phases_us: PhaseTimings,
    owner_work: UiWork,
    exact_mounted: Observation,
    render_buffers: Option<crate::scene_buffer_tests::BufferObservation>,
    #[cfg(feature = "scene-storage-diagnostics")]
    recorded_at_render: Option<crate::recorded_storage_tests::Observation>,
    #[cfg(feature = "scene-storage-diagnostics")]
    recorded_after_drive: crate::recorded_storage_tests::Observation,
}

#[derive(serde::Serialize)]
struct ExactCycleEvidence {
    unchanged_records: usize,
    logical_rows: usize,
    initialization: Boundary,
    initial_publication: Boundary,
    initial_root_views_authored: u64,
    initial_local_views_authored: u64,
    initial_inspection: Boundary,
    initial_elements: Observation,
    frames: Vec<ExactFrameEvidence>,
    setup_projection_checks: ProjectionChecks,
    close: Boundary,
    final_exit: Boundary,
    final_exit_polls: usize,
    owner_drop: Boundary,
    whole_cycle: Boundary,
    injected_render_calls: usize,
    target_drops: usize,
    closed: bool,
    final_exited: bool,
    #[cfg(feature = "scene-storage-diagnostics")]
    recorded_storage: crate::recorded_storage_tests::CycleObservation,
}

struct Step {
    action: &'static str,
    scene: u64,
    local_updates: u64,
    authored: (u64, u64),
}

#[derive(serde::Serialize)]
struct ProjectionChecks {
    count_only: Observation,
    wrong_scale_rejected: bool,
    repeated_full_checks: usize,
    diagnostic_boundary: Boundary,
}

fn inspect_current(
    lifecycle: &mut CpuLifecycle,
    window: LifecycleWindowId,
    scale: Scale,
    observer: &mut Observer,
    expected: (bool, u64, u64),
    observe_heap: bool,
) -> (Observation, Boundary) {
    let before = heap_snapshot(observe_heap);
    let started = Instant::now();
    let publication = lifecycle
        .current_window_publication(window)
        .expect("the exact live Window must have an admissible current head");
    let elements = lifecycle
        .with_window_target(window, |port, _| {
            port.ui_mut().publication_elements(publication, true)
        })
        .expect("the same lifecycle must admit its original Window")
        .expect("the current head must select an actual UI publication");
    assert_eq!(elements.publication_id(), publication);
    assert_eq!(elements.platform_window(), window.platform_window());
    assert_eq!(elements.window_scope(), window.scope());
    let (panel, scene, local_updates) = expected;
    let observed = observer
        .observe(scale, &elements, panel, scene, local_updates)
        .unwrap_or_else(|error| {
            panic!(
                "N={} exact current-head census: {error:#}",
                scale.unchanged()
            )
        });
    assert_eq!(observed.actual_frame_records, scale.total(panel));
    assert_eq!(observed.actual_unchanged_records, Some(scale.unchanged()));
    assert_eq!(observed.expected_dirty_records, if panel { 2 } else { 0 });
    assert_eq!(
        observed.actual_dirty_records,
        Some(if panel { 2 } else { 0 })
    );
    assert!(observed.full_graph_verified);
    if panel {
        assert_eq!(observed.logical_membership_matches_setup, Some(true));
    }
    assert_eq!(
        lifecycle.current_window_publication(window),
        Some(publication),
        "inspection cannot select or change a different current head"
    );
    // Charge projection construction, full validation and projection destruction separately.
    // Observer baselines and returned scalar evidence remain live until their named teardown.
    drop(elements);
    let boundary = finish_boundary(started, before, observe_heap);
    (observed, boundary)
}

fn check_setup_projection_modes(
    lifecycle: &mut CpuLifecycle,
    window: LifecycleWindowId,
    scale: Scale,
    observer: &mut Observer,
    observe_heap: bool,
) -> ProjectionChecks {
    let before = heap_snapshot(observe_heap);
    let started = Instant::now();
    let publication = lifecycle.current_window_publication(window).unwrap();
    let (count_only, full) = lifecycle
        .with_window_target(window, |port, _| {
            let ui = port.ui_mut();
            (
                ui.publication_elements(publication, false).unwrap(),
                ui.publication_elements(publication, true).unwrap(),
            )
        })
        .expect("both projections observe the same admitted setup head");
    assert_eq!(count_only.publication_id(), publication);
    assert_eq!(full.publication_id(), publication);
    assert!(count_only.inspection().is_none());
    assert!(full.inspection().is_some());

    // The same Observer already has a full setup baseline; count-only must not borrow its proof.
    let observed_count = observer.observe(scale, &count_only, true, 0, 0).unwrap();
    assert_eq!(observed_count.actual_frame_records, scale.total(true));
    assert_eq!(observed_count.expected_dirty_records, 2);
    assert_eq!(observed_count.actual_dirty_records, None);
    assert_eq!(observed_count.actual_unchanged_records, None);
    assert!(!observed_count.full_graph_verified);
    assert_eq!(observed_count.logical_membership_matches_setup, None);
    assert_eq!(observed_count.node_ids_match_previous_layout, None);

    let wrong_scale = Scale::new(if scale.unchanged() == 100 { 1000 } else { 100 }).unwrap();
    assert!(
        observer
            .observe(wrong_scale, &count_only, true, 0, 0)
            .is_err()
    );
    assert!(observer.observe(wrong_scale, &full, true, 0, 0).is_err());
    for _ in 0..2 {
        let repeated = observer.observe(scale, &full, true, 0, 0).unwrap();
        assert_eq!(repeated.actual_frame_records, scale.total(true));
        assert_eq!(repeated.actual_dirty_records, Some(2));
        assert_eq!(repeated.actual_unchanged_records, Some(scale.unchanged()));
        assert!(repeated.full_graph_verified);
        assert_eq!(repeated.logical_membership_matches_setup, Some(true));
        assert_eq!(repeated.node_ids_match_previous_layout, Some(true));
    }
    assert_eq!(
        lifecycle.current_window_publication(window),
        Some(publication)
    );
    drop(count_only);
    drop(full);
    ProjectionChecks {
        count_only: observed_count,
        wrong_scale_rejected: true,
        repeated_full_checks: 2,
        diagnostic_boundary: finish_boundary(started, before, observe_heap),
    }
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

fn drive_frame(
    lifecycle: &mut CpuLifecycle,
    driver: &mut NativeLifecycleFrameDriver,
    window: LifecycleWindowId,
    observer: &mut Observer,
    signals: &WorkloadSignals,
    step: Step,
    observe_heap: bool,
) -> (ExactFrameEvidence, SurfaceCoordinates) {
    let scale = signals
        .exact_mounted
        .expect("the same exact Workbench fixture");
    let previous_head = lifecycle
        .current_window_publication(window)
        .expect("a current head precedes every driven frame");
    let authored_before = (signals.root_renders.get(), signals.local_renders.get());
    assert_eq!(driver.pending_input_count(window), 0);
    let before = heap_snapshot(observe_heap);
    let started = Instant::now();
    let events = match step.action {
        "startup" | "unchanged" => Vec::new(),
        "setup" | "all-dirty" | "all-dirty-again" => click(20.0),
        "local-update" | "local-after-all-dirty" => click(60.0),
        "pointer-only" => vec![Event::Pointer(PointerEvent::Move {
            pointer_id: PointerId(1),
            position: Point::new(Px(24.0), Px(100.0)),
            buttons: Default::default(),
            modifiers: Default::default(),
            pointer_type: PointerType::Mouse,
        })],
        "resize" => {
            let metrics = SurfaceMetrics::new(
                SurfaceMetricsRevision::new(2).unwrap(),
                800,
                560,
                1.0,
                RenderTargetColorSpace::Srgb,
                true,
            )
            .unwrap();
            lifecycle
                .with_window_target(window, |_, target| {
                    target.renderer_mut().update_metrics(metrics).unwrap()
                })
                .expect("resize the same exact target");
            vec![Event::WindowResized {
                width: Px(800.0),
                height: Px(560.0),
            }]
        }
        _ => panic!("unexpected bounded CPU step"),
    };
    let input_packets = events.len();
    for event in events {
        driver.enqueue_window_event(window, event);
    }
    assert_eq!(driver.pending_input_count(window), input_packets);
    let frame = driver
        .drive_window(lifecycle, window)
        .unwrap_or_else(|error| panic!("{} must complete without retry: {error:?}", step.action));
    #[cfg(feature = "scene-storage-diagnostics")]
    let recorded_after_drive = crate::recorded_storage_tests::Observation::capture();
    let drive = finish_boundary(started, before, observe_heap);
    assert_eq!(driver.pending_input_count(window), 0);
    assert!(!lifecycle.recovery_requested());
    assert!(frame.report().render_progress() && frame.report().present_progress());
    assert_eq!(frame.report().input_progress(), input_packets != 0);
    let publishes = matches!(
        step.action,
        "setup" | "local-update" | "all-dirty" | "all-dirty-again" | "local-after-all-dirty"
    );
    assert_eq!(frame.report().publication_progress(), publishes);
    let current_head = lifecycle
        .current_window_publication(window)
        .expect("successful presentation leaves one exact current head");
    if publishes {
        assert_ne!(current_head, previous_head);
    } else {
        assert_eq!(current_head, previous_head);
    }
    let authored = (
        signals.root_renders.get() - authored_before.0,
        signals.local_renders.get() - authored_before.1,
    );
    assert_eq!(authored, step.authored, "{} authoring", step.action);
    let panel = step.action != "startup";
    assert_eq!(signals.panel_created.get(), panel);
    assert_eq!(signals.scene_updates.get(), step.scene);
    assert_eq!(signals.local_updates.get(), step.local_updates);
    let (costs, coordinates, metrics) = lifecycle
        .with_window_target(window, |port, target| {
            assert!(
                port.ui_mut()
                    .frame_measurements(window.platform_window(), frame.frame_sequence() + 1)
                    .is_none()
            );
            (
                port.ui_mut()
                    .frame_measurements(window.platform_window(), frame.frame_sequence())
                    .expect("the exact successful UI frame has its own costs"),
                target.renderer().coordinates().unwrap(),
                target.renderer().metrics(),
            )
        })
        .expect("read actual costs and target coordinates through the original lifecycle");
    assert_eq!(driver.last_ui_frame_costs(), Some(costs));
    assert_eq!(costs.frame_sequence, frame.frame_sequence());
    assert_eq!(costs.mounted_frame_elements, scale.total(panel) as u64);
    assert_eq!(costs.dispatch.calls, input_packets as u64);
    assert_eq!(costs.dispatch.failures, 0);
    assert_eq!(costs.publication.calls, u64::from(publishes));
    assert_eq!(costs.publication.failures, 0);
    assert_eq!(costs.layout.calls, 1);
    assert_eq!(costs.layout.failures, 0);
    assert_eq!(costs.paint.calls, 1);
    assert_eq!(costs.paint.failures, 0);
    assert_eq!(costs.scene_assembly.operation.calls, 1);
    assert_eq!(costs.scene_assembly.operation.failures, 0);
    assert_eq!(costs.scene_assembly.entries, 1);
    assert!(costs.scene_assembly.ops > 0);
    let assembly = costs.scene_assembly;
    assert_eq!(
        assembly.logical_payload_bytes,
        assembly.ops * std::mem::size_of::<SceneOp>() as u64
            + assembly.text_blob_references * std::mem::size_of::<fret_core::TextBlobId>() as u64
    );
    assert_eq!(assembly.recorded_entries + assembly.slice_entries, 1);
    assert!(assembly.recording_ops_capacity >= assembly.ops);
    assert!(assembly.recording_text_capacity >= assembly.text_blob_references);
    assert_eq!(
        assembly.retained_recording_capacity_bytes,
        assembly.retained_recording_ops_capacity * std::mem::size_of::<SceneOp>() as u64
            + assembly.retained_recording_text_capacity
                * std::mem::size_of::<fret_core::TextBlobId>() as u64
    );
    if assembly.recorded_entries == 1 {
        assert_eq!(assembly.arc_slice_payload_bytes, 0);
        assert_eq!(
            assembly.retained_recording_ops_capacity,
            assembly.recording_ops_capacity
        );
        assert_eq!(
            assembly.retained_recording_text_capacity,
            assembly.recording_text_capacity
        );
        assert!(assembly.retained_recording_ops_capacity <= 2 * assembly.ops);
        assert!(assembly.retained_recording_text_capacity <= 2 * assembly.text_blob_references);
        assert_eq!(
            assembly.retained_recording_spare_bytes + assembly.logical_payload_bytes,
            assembly.retained_recording_capacity_bytes
        );
    } else {
        assert_eq!(
            assembly.arc_slice_payload_bytes,
            assembly.logical_payload_bytes
        );
        assert_eq!(assembly.retained_recording_capacity_bytes, 0);
        assert_eq!(assembly.retained_recording_spare_bytes, 0);
    }
    assert_eq!(
        assembly.scene_chunk_size_bytes,
        std::mem::size_of::<fret_core::SceneChunk>() as u64
    );
    assert_eq!(
        assembly.manifest_entry_size_bytes,
        std::mem::size_of::<fret_core::SceneChunkManifestEntry>() as u64
    );
    assert!(assembly.manifest_entry_capacity >= assembly.entries);
    assert_eq!(
        costs.phase_retained_inventory.calls,
        input_packets as u64 + 2
    );
    assert_eq!(costs.phase_retained_inventory.incomplete, 0);
    if matches!(step.action, "local-update" | "local-after-all-dirty") {
        assert_eq!(costs.full_rebuild_lower_mount.calls, 0);
        assert_eq!(costs.full_rebuild_runtime_prepare.calls, 0);
        assert_eq!(costs.full_rebuild_retirement.calls, 0);
        assert_eq!(costs.full_rebuild_frame_elements, 0);
        assert_eq!(costs.construction.node_constructions, 3);
        assert_eq!(costs.construction.pending_kernel_constructions, 0);
        assert_eq!(costs.construction.physical_owner_handoffs, 1);
        assert_eq!(
            costs.construction.physical_reused_nodes,
            costs.mounted_frame_elements
        );
        assert_eq!(costs.construction.physical_dirty_kernel_replacements, 2);
        assert_eq!(costs.construction.preserved_record_clones, 1);
        assert_eq!(costs.construction.shell_probe_kind_clones, 0);
        assert_eq!(costs.construction.shell_lower_kind_clones, 0);
        assert_eq!(
            costs.construction.frame_record_writes,
            costs.mounted_frame_elements + 3
        );
        let committed = costs.storage.current_at_commit.unwrap();
        assert_eq!(committed.publication, current_head);
        assert_eq!(
            committed.frame.records.retained_records,
            costs.mounted_frame_elements
        );
        assert_eq!(
            committed.frame.records.shared_records,
            costs.mounted_frame_elements - 1
        );
    }
    if matches!(step.action, "all-dirty" | "all-dirty-again") {
        assert!(costs.construction.frame_record_writes > 0);
        assert_eq!(costs.construction.physical_owner_handoffs, 0);
    }
    if matches!(step.action, "unchanged" | "pointer-only") {
        assert_eq!(costs.construction.node_constructions, 0);
        assert_eq!(costs.construction.frame_record_writes, 0);
        assert_eq!(costs.construction.physical_owner_handoffs, 0);
    }
    let resized = step.action == "resize";
    assert_eq!(
        metrics.physical_size(),
        if resized { (800, 560) } else { (960, 640) }
    );
    assert_eq!(metrics.revision().get(), if resized { 2 } else { 1 });
    let (observation, diagnostic_inspection) = inspect_current(
        lifecycle,
        window,
        scale,
        observer,
        (panel, step.scene, step.local_updates),
        observe_heap,
    );
    assert_eq!(
        observation.actual_frame_records as u64,
        costs.mounted_frame_elements
    );
    if matches!(step.action, "all-dirty" | "all-dirty-again") {
        assert_eq!(observation.node_ids_match_previous_layout, None);
    }
    if matches!(
        step.action,
        "local-update" | "local-after-all-dirty" | "unchanged" | "pointer-only"
    ) {
        assert_eq!(observation.node_ids_match_previous_layout, Some(true));
    }
    let evidence = ExactFrameEvidence {
        action: step.action,
        frame_sequence: frame.frame_sequence(),
        input_packets,
        target: coordinates.target().get(),
        target_generation: coordinates.target_generation().get(),
        binding_generation: coordinates.binding_generation().get(),
        metrics_revision: metrics.revision().get(),
        physical_size: metrics.physical_size(),
        root_views_authored: authored.0,
        local_views_authored: authored.1,
        drive,
        diagnostic_inspection,
        native_phases_us: driver.last_frame_timings().unwrap().into(),
        owner_work: costs.into(),
        exact_mounted: observation,
        render_buffers: None,
        #[cfg(feature = "scene-storage-diagnostics")]
        recorded_at_render: None,
        #[cfg(feature = "scene-storage-diagnostics")]
        recorded_after_drive,
    };
    (evidence, coordinates)
}

fn run_complete_cycle(scale: Scale, observe_heap: bool) -> ExactCycleEvidence {
    let whole_before = heap_snapshot(observe_heap);
    let whole_started = Instant::now();
    #[cfg(feature = "scene-storage-diagnostics")]
    let recorded_before_owners = crate::recorded_storage_tests::Observation::capture();
    let initialization_before = heap_snapshot(observe_heap);
    let initialization_started = Instant::now();
    let signals = Rc::new(WorkloadSignals {
        exact_mounted: Some(scale),
        ..Default::default()
    });
    let target_drops = Rc::new(Cell::new(0));
    let platform_window = AppWindowId::default();
    #[cfg(not(feature = "scene-storage-diagnostics"))]
    let backend = HeadlessBackend::default();
    #[cfg(feature = "scene-storage-diagnostics")]
    let recorded_storage = Rc::new(Cell::new(None));
    #[cfg(feature = "scene-storage-diagnostics")]
    let backend = HeadlessBackend {
        recorded_storage: Some(Rc::clone(&recorded_storage)),
        ..Default::default()
    };
    let backgrounds = Rc::clone(&backend.backgrounds);
    let buffers = Rc::clone(&backend.buffers);
    let mut port = NativeLifecyclePort::new();
    port.register_opaque(
        platform_window,
        TargetDrop(Rc::clone(&target_drops)),
        SurfaceMetrics::initial(960, 640),
        backend,
    )
    .expect("register the original exact CPU target");
    port.bind_registered_target(platform_window)
        .expect("bind the original exact CPU target");
    let mut lifecycle = ApplicationLifecycleBootstrap::new(port)
        .attach_ui()
        .unwrap_or_else(|_| panic!("attach one exact Workbench UI authority"));
    let mut driver = NativeLifecycleFrameDriver::default();
    driver.set_frame_timings_enabled(true);
    let mut observer = Observer::default();
    let mut frames = Vec::with_capacity(9);
    let mut setup_projection_checks = None;
    let initialization =
        finish_boundary(initialization_started, initialization_before, observe_heap);

    let publication_before = heap_snapshot(observe_heap);
    let publication_started = Instant::now();
    let opened = lifecycle.open_initial_window_batch(
        vec![LifecycleInitialWindowRequest::new(
            LifecycleWindowRequest::new(
                platform_window,
                ScopeKey::from_u128(0x26_8201),
                "exact mounted CPU cycle",
                None,
            ),
            Workbench {
                rows: scale.rows(),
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
            let window = cx.window(0).expect("one staged exact Window");
            let root = cx.take_root(0).expect("the production Workbench root");
            let members = vec![InitialWindowUiBatchMember::new(
                window.platform_window(),
                Rect::new(Point::default(), Size::new(Px(960.0), Px(640.0))),
                "exact-mounted-cpu",
                root,
            )];
            let (port, authorization) = cx.take_port_and_ui_authorization().unwrap();
            port.ui_mut()
                .publish_initial_window_batch(authorization, members)
                .into_lifecycle_outcome(|_| LifecyclePortError::new(0x26_8201))
        },
    );
    let window = match opened {
        LifecycleInitialWindowBatchOpenOutcome::Committed { windows } => {
            assert_eq!(windows.len(), 1);
            windows[0]
        }
        _ => panic!("the exact initial Workbench must commit without retry"),
    };
    let initial_publication =
        finish_boundary(publication_started, publication_before, observe_heap);
    #[cfg(feature = "scene-storage-diagnostics")]
    let recorded_after_initial_publication = crate::recorded_storage_tests::Observation::capture();
    let initial_root_views_authored = signals.root_renders.get();
    let initial_local_views_authored = signals.local_renders.get();
    assert_eq!(initial_root_views_authored, 1);
    assert_eq!(initial_local_views_authored, 0);
    assert!(backgrounds.borrow().is_empty());
    assert_eq!(target_drops.get(), 0);
    let (initial_elements, initial_inspection) = inspect_current(
        &mut lifecycle,
        window,
        scale,
        &mut observer,
        (false, 0, 0),
        observe_heap,
    );
    let original_coordinates = lifecycle
        .with_window_target(window, |_, target| target.renderer().coordinates().unwrap())
        .unwrap();
    for step in [
        Step {
            action: "startup",
            scene: 0,
            local_updates: 0,
            authored: (0, 0),
        },
        Step {
            action: "setup",
            scene: 0,
            local_updates: 0,
            authored: (1, 1),
        },
        Step {
            action: "local-update",
            scene: 0,
            local_updates: 1,
            authored: (0, 1),
        },
        Step {
            action: "unchanged",
            scene: 0,
            local_updates: 1,
            authored: (0, 0),
        },
        Step {
            action: "pointer-only",
            scene: 0,
            local_updates: 1,
            authored: (0, 0),
        },
        Step {
            action: "all-dirty",
            scene: 1,
            local_updates: 1,
            authored: (1, 1),
        },
        Step {
            action: "all-dirty-again",
            scene: 2,
            local_updates: 1,
            authored: (1, 1),
        },
        Step {
            action: "local-after-all-dirty",
            scene: 2,
            local_updates: 2,
            authored: (0, 1),
        },
        Step {
            action: "resize",
            scene: 2,
            local_updates: 2,
            authored: (0, 0),
        },
    ] {
        let (mut evidence, coordinates) = drive_frame(
            &mut lifecycle,
            &mut driver,
            window,
            &mut observer,
            &signals,
            step,
            observe_heap,
        );
        let (render_sequence, render_buffers) = buffers.get().expect("actual render-time buffers");
        assert_eq!(render_sequence, evidence.frame_sequence);
        render_buffers.assert_matches(&driver.last_ui_frame_costs().unwrap().scene_assembly);
        evidence.render_buffers = Some(render_buffers);
        #[cfg(feature = "scene-storage-diagnostics")]
        {
            let (sequence, storage) = recorded_storage
                .get()
                .expect("actual Recorded render sample");
            assert_eq!(sequence, evidence.frame_sequence);
            evidence.recorded_at_render = Some(storage);
        }
        assert_eq!(evidence.frame_sequence, frames.len() as u64 + 1);
        assert_eq!(coordinates, original_coordinates);
        assert_eq!(target_drops.get(), 0);
        if evidence.action == "setup" {
            setup_projection_checks = Some(check_setup_projection_modes(
                &mut lifecycle,
                window,
                scale,
                &mut observer,
                observe_heap,
            ));
        }
        let rendered = backgrounds.borrow();
        assert_eq!(rendered.len(), frames.len() + 1);
        if matches!(evidence.action, "all-dirty" | "all-dirty-again") {
            let current = rendered.last().unwrap();
            let previous = &rendered[rendered.len() - 2];
            assert!(!current.is_empty());
            assert_eq!(current.len(), previous.len());
            assert!(current.iter().zip(previous).all(|(new, old)| new != old));
        }
        frames.push(evidence);
    }
    assert_eq!(frames.len(), 9);
    let injected_render_calls = backgrounds.borrow().len();
    let close_before = heap_snapshot(observe_heap);
    let close_started = Instant::now();
    assert!(matches!(
        lifecycle.close_window(window),
        LifecycleWindowCloseOutcome::Closed { .. }
    ));
    #[cfg(feature = "scene-storage-diagnostics")]
    let recorded_after_close = crate::recorded_storage_tests::Observation::capture();
    assert!(!lifecycle.recovery_requested());
    assert!(lifecycle.window_for_platform(platform_window).is_none());
    assert!(lifecycle.current_window_publication(window).is_none());
    assert_eq!(driver.pending_input_count(window), 0);
    assert_eq!(target_drops.get(), 1);
    let close = finish_boundary(close_started, close_before, observe_heap);
    let exit_before = heap_snapshot(observe_heap);
    let exit_started = Instant::now();
    let mut exit = lifecycle.begin_final_exit();
    let mut final_exit_polls = 0;
    let mut final_exited = false;
    for _ in 0..32 {
        final_exit_polls += 1;
        match exit.poll() {
            LifecycleFinalExitOutcome::Pending { .. } => {}
            LifecycleFinalExitOutcome::Exited => {
                final_exited = true;
                break;
            }
            LifecycleFinalExitOutcome::ExitedWithFailure { .. }
            | LifecycleFinalExitOutcome::RetainedAtProcessBoundary { .. } => {
                panic!("the exact CPU cycle must consume a clean final exit");
            }
        }
    }
    assert!(final_exited, "final exit must settle within 32 polls");
    #[cfg(feature = "scene-storage-diagnostics")]
    let recorded_after_final_exit = crate::recorded_storage_tests::Observation::capture();
    let final_exit = finish_boundary(exit_started, exit_before, observe_heap);
    let drop_before = heap_snapshot(observe_heap);
    let drop_started = Instant::now();
    drop(exit);
    drop(driver);
    drop(observer);
    drop(backgrounds);
    drop(buffers);
    #[cfg(feature = "scene-storage-diagnostics")]
    drop(recorded_storage);
    drop(signals);
    let actual_target_drops = target_drops.get();
    assert_eq!(actual_target_drops, 1);
    drop(target_drops);
    #[cfg(feature = "scene-storage-diagnostics")]
    let recorded_after_owner_drop = crate::recorded_storage_tests::Observation::capture();
    let owner_drop = finish_boundary(drop_started, drop_before, observe_heap);
    let whole_cycle = finish_boundary(whole_started, whole_before, observe_heap);
    ExactCycleEvidence {
        unchanged_records: scale.unchanged(),
        logical_rows: scale.rows(),
        initialization,
        initial_publication,
        initial_root_views_authored,
        initial_local_views_authored,
        initial_inspection,
        initial_elements,
        frames,
        setup_projection_checks: setup_projection_checks
            .expect("setup checks ran on the exact head"),
        close,
        final_exit,
        final_exit_polls,
        owner_drop,
        whole_cycle,
        injected_render_calls,
        target_drops: actual_target_drops,
        closed: true,
        final_exited,
        #[cfg(feature = "scene-storage-diagnostics")]
        recorded_storage: crate::recorded_storage_tests::CycleObservation {
            observation_version: 1,
            before_owners: recorded_before_owners,
            after_initial_publication: recorded_after_initial_publication,
            after_close: recorded_after_close,
            after_final_exit: recorded_after_final_exit,
            after_owner_drop: recorded_after_owner_drop,
        },
    }
}

#[cfg(feature = "scene-storage-diagnostics")]
#[test]
#[ignore = "manual one-scale isolated Recorded lifetime evidence; set FRET_EXACT_MOUNTED_SCALE"]
fn exact_mounted_full_cycle_recorded_storage_evidence() {
    let requested = std::env::var("FRET_EXACT_MOUNTED_SCALE")
        .expect("set FRET_EXACT_MOUNTED_SCALE explicitly to 100, 1000 or 10000");
    let scale = Scale::new(requested.parse().expect("the scale must be an integer"))
        .expect("the scale must be 100, 1000 or 10000");
    let cycle = run_complete_cycle(scale, false);
    // Export before assertions about residuals: a failure must not erase measured live storage.
    println!(
        "{}",
        serde_json::json!({
            "kind": "exact-mounted-injected-recorded-storage-lifetime",
            "observation_version": 1,
            "fixture_schema_version": crate::exact_mounted::SCHEMA_VERSION,
            "workload_version": crate::exact_mounted::WORKLOAD_VERSION,
            "scene_storage_diagnostics_enabled": true,
            "heap_feature_compiled": cfg!(feature = "heap-profile"),
            "actual_gpu": false,
            "native_os_surface": false,
            "performance_verdict": false,
            "full_owner_live_set_verdict": false,
            "copied_bytes_measured": false,
            "scene_op_size_bytes": std::mem::size_of::<SceneOp>(),
            "text_blob_id_size_bytes": std::mem::size_of::<fret_core::TextBlobId>(),
            "sampling_scope": "one selected test in an isolated process; synchronous fixture creator/destructor activity is quiescent at each sample; multiple atomic loads are not a transaction or a concurrent census",
            "storage_scope": "unique registered Recorded two-Vec payload groups and actual live capacities; destroyed means both Vec destructors completed, not Arc control/closure/shared-slice/renderer/GPU storage release",
            "limits": "no exclusive current/candidate/in-flight/cache classification, group peak, allocator/RSS/GPU bytes, machine copies, native presentation, release timing or complete U26-U29 admission",
            "cycle": cycle,
        })
    );
    let storage = &cycle.recorded_storage;
    let baseline = storage.before_owners;
    for sample in [
        storage.after_close,
        storage.after_final_exit,
        storage.after_owner_drop,
    ] {
        sample.assert_same_live_storage(baseline);
        assert_eq!(
            sample.created.checked_sub(baseline.created),
            sample.destroyed.checked_sub(baseline.destroyed)
        );
    }
    for frame in &cycle.frames {
        let at_render = frame
            .recorded_at_render
            .expect("one actual render observation");
        let after_drive = frame.recorded_after_drive;
        let buffers = frame.render_buffers.unwrap();
        assert!(at_render.live_backings >= buffers.recorded_entries as usize);
        assert!(at_render.live_ops_capacity >= buffers.retained_recording_ops_capacity as usize);
        assert!(at_render.live_text_capacity >= buffers.retained_recording_text_capacity as usize);
        assert!(after_drive.created >= at_render.created);
        assert!(after_drive.destroyed >= at_render.destroyed);
    }
}

#[test]
fn exact_mounted_100_complete_injected_cycle() {
    let _ = run_complete_cycle(Scale::new(100).unwrap(), false);
}

#[test]
fn exact_mounted_1000_complete_injected_cycle() {
    let _ = run_complete_cycle(Scale::new(1000).unwrap(), false);
}

#[test]
fn exact_mounted_10000_complete_injected_cycle() {
    let _ = run_complete_cycle(Scale::new(10000).unwrap(), false);
}

#[cfg(feature = "heap-profile")]
#[test]
#[ignore = "manual one-scale whole-cycle DHAT evidence; set FRET_EXACT_MOUNTED_SCALE explicitly"]
fn exact_mounted_full_cycle_heap_evidence() {
    let requested = std::env::var("FRET_EXACT_MOUNTED_SCALE")
        .expect("set FRET_EXACT_MOUNTED_SCALE to 100, 1000 or 10000; no default scale");
    let scale = Scale::new(
        requested
            .parse()
            .expect("FRET_EXACT_MOUNTED_SCALE must be an integer"),
    )
    .expect("FRET_EXACT_MOUNTED_SCALE must be 100, 1000 or 10000");
    let suffix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("system clock must be after the Unix epoch")
        .as_nanos();
    let directory = std::env::temp_dir().join(format!(
        "fret-exact-mounted-{}-{}-{suffix}",
        scale.unchanged(),
        std::process::id(),
    ));
    std::fs::create_dir(&directory).expect("each scale process gets a new profile directory");
    let profile_path = directory.join("dhat-heap.json");
    // Start before the signals, backend, Runtime and initial publication are constructed.
    // Exactly one complete scale is measured; do not derive per-scale peaks from one mixed run.
    let profiler = dhat::Profiler::builder().file_name(&profile_path).build();
    let cycle = run_complete_cycle(scale, true);
    let after_cycle = HeapSnapshot::from_stats(dhat::HeapStats::get());
    drop(profiler);

    // Profile parsing, JSON construction and stdout are outside the profiling interval.
    let profile_bytes =
        std::fs::read(&profile_path).expect("the standard DHAT profile was written");
    let profile: serde_json::Value =
        serde_json::from_slice(&profile_bytes).expect("the DHAT output is valid JSON");
    assert!(profile.get("pps").is_some_and(serde_json::Value::is_array));
    println!(
        "{}",
        serde_json::json!({
            "kind": "exact-mounted-injected-full-cycle-heap",
            "schema_version": crate::exact_mounted::SCHEMA_VERSION,
            "workload_version": crate::exact_mounted::WORKLOAD_VERSION,
            "actual_gpu": false,
            "native_os_surface": false,
            "timing_baseline": false,
            "performance_verdict": false,
            "full_owner_live_set_verdict": false,
            "copied_bytes_measured": false,
            "iterations_per_scale": 1,
            "profile_path": profile_path,
            "profile_json_valid": true,
            "heap_after_complete_cycle": after_cycle,
            "cycle_scope": "before signals/backend/runtime construction through initial publication, all nine actual driven frames including local after all-dirty, setup count-only/wrong-scale/repeated-full checks, exact diagnostics and assertions, Window close, consuming final exit and owner/observer/backend-oracle handle destruction; returned code-free frame evidence remains live",
            "drive_scope": "before input packet construction or resize/metrics update through successful native driver return; actual injected render/present, completion and safe-point work included; following full projection and validation separately recorded",
            "initial_publication_scope": "actual open_initial_window_batch including root creation, authoring, preparation, commit and returned-outcome validation; not just the first driven frame",
            "diagnostic_scope": "every full projection, complete graph census and Observer identity/content validation is included in whole-cycle work; retained observer baselines are destroyed before the cycle ends",
            "clock_scope": "monotonic injected-process wall intervals with diagnostics/profiler/harness overhead; inclusive intervals overlap and must not be summed",
            "heap_scope": "process-wide Rust requested/reallocated and tracked live/peak bytes including harness/receipt data; one isolated scale per invocation; peak is profile-wide, not per-edit",
            "limits": "no actual GPU, native surface, release percentiles or five-pair campaign; shallow owner counters are not deep exclusive current/candidate/in-flight/cache bytes, machine copies, RSS or native/GPU memory; tree-local IDs do not prove physical no-remount",
            "cycle": cycle,
        })
    );
}
