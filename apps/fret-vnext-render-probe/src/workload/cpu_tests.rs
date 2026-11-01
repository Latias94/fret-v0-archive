use std::cell::RefCell;
use std::convert::Infallible;
use std::path::Path;
use std::task::Poll;

use fret_core::scene::PaintBindingV1;
use fret_core::{
    AppWindowId, Event, MouseButton, Point, PointerEvent, PointerId, PointerType, Rect, SceneOp,
    Size,
};
use fret_host_winit::{NativeLifecycleFrameDriver, NativeLifecyclePort};
use fret_render::{
    BackendFailure, BorrowedSurfaceTarget, NullRenderServices, RenderBackend, RenderCapabilities,
    RenderFrame, RenderServicePort, SurfaceMetrics, SurfaceMetricsUpdate,
};
use fret_runtime::lifecycle::{
    ApplicationLifecycleBootstrap, LifecycleFinalExitOutcome,
    LifecycleInitialWindowBatchOpenOutcome, LifecycleInitialWindowRequest, LifecyclePortError,
    LifecycleWindowCloseOutcome, LifecycleWindowRequest,
};
use fret_runtime::resource::ScopeKey;
use fret_ui::publication::{InitialWindowUiBatchMember, WindowUiFrameCosts};

use super::*;
use crate::report::{HeapDelta, HeapSnapshot, UiWork};

#[path = "cpu_tests/nested_overlay.rs"]
mod nested_overlay;

#[path = "cpu_tests/global_change.rs"]
mod global_change;

#[path = "cpu_tests/virtual_results.rs"]
mod virtual_results;

#[path = "cpu_tests/window_transfer.rs"]
mod window_transfer;

// TestApp has no public paint boundary. Keep native publication, layout, and paint real;
// only GPU submission is replaced, using the existing headless resource services.
#[derive(Debug, Default)]
pub(crate) struct HeadlessBackend {
    services: NullRenderServices,
    backgrounds: Rc<RefCell<Vec<Vec<PaintBindingV1>>>>,
    buffers: Rc<Cell<Option<(u64, crate::scene_buffer_tests::BufferObservation)>>>,
    #[cfg(feature = "scene-storage-diagnostics")]
    recorded_storage: Option<crate::recorded_storage_tests::RenderObservationCell>,
}

// SAFETY: the backend retains no raw target handles and owns no external resources.
unsafe impl RenderBackend for HeadlessBackend {
    type Surface = ();
    type PreparedFrame = ();
    type Error = Infallible;

    fn check_health(&mut self) -> Result<(), Self::Error> {
        Ok(())
    }

    fn capabilities(&self) -> RenderCapabilities {
        RenderCapabilities::default()
    }

    fn services(&mut self) -> &mut dyn RenderServicePort {
        &mut self.services
    }

    fn create_surface(
        &mut self,
        _target: &BorrowedSurfaceTarget<'_>,
        _metrics: SurfaceMetrics,
    ) -> Result<Self::Surface, Self::Error> {
        Ok(())
    }

    fn update_metrics(
        &mut self,
        _surface: &mut Self::Surface,
        _update: SurfaceMetricsUpdate,
    ) -> Result<(), Self::Error> {
        Ok(())
    }

    fn render(
        &mut self,
        _surface: &mut Self::Surface,
        frame: RenderFrame<'_>,
    ) -> Result<Self::PreparedFrame, Self::Error> {
        let fret_render::RenderFrameSource::ChunkManifest {
            manifest,
            debug_scene,
        } = frame.source()
        else {
            panic!("the native workload must submit its complete UI-owned manifest");
        };
        assert!(debug_scene.is_none());
        self.buffers.set(Some((
            frame.frame_id().get(),
            crate::scene_buffer_tests::BufferObservation::capture(manifest),
        )));
        #[cfg(feature = "scene-storage-diagnostics")]
        if let Some(observations) = &self.recorded_storage {
            observations.set(Some((
                frame.frame_id().get(),
                crate::recorded_storage_tests::Observation::capture(),
            )));
        }
        self.backgrounds.borrow_mut().push(
            manifest
                .entries()
                .iter()
                .flat_map(|entry| entry.chunk().ops())
                .filter_map(|op| match op {
                    SceneOp::Quad { background, .. } => Some(*background),
                    _ => None,
                })
                .collect(),
        );
        Ok(())
    }

    fn present(
        &mut self,
        _surface: &mut Self::Surface,
        _prepared: Self::PreparedFrame,
    ) -> Result<(), Self::Error> {
        Ok(())
    }

    fn discard(&mut self, _prepared: Self::PreparedFrame) {}

    fn classify_error(&self, error: &Self::Error) -> BackendFailure {
        match *error {}
    }

    fn begin_release(&mut self, _surface: &mut Self::Surface) -> Result<(), Self::Error> {
        Ok(())
    }

    fn poll_release(&mut self, _surface: &mut Self::Surface) -> Poll<Result<(), Self::Error>> {
        Poll::Ready(Ok(()))
    }
}

// These results retain only scalar observations, never UI products or executable payloads.
#[derive(serde::Serialize)]
struct FrameHeapEvidence {
    before: HeapSnapshot,
    after: HeapSnapshot,
    delta: HeapDelta,
}

struct FrameEvidence {
    action: &'static str,
    drive_elapsed: std::time::Duration,
    costs: Option<WindowUiFrameCosts>,
    root_renders: u64,
    local_renders: u64,
    root_views_authored: u64,
    local_views_authored: u64,
    heap_frame: Option<FrameHeapEvidence>,
}

struct CycleEvidence {
    requested_rows: usize,
    owner_measurements_enabled: bool,
    frames: Vec<FrameEvidence>,
    closed: bool,
    final_exited: bool,
    heap: Option<(HeapSnapshot, HeapSnapshot)>,
}

impl CycleEvidence {
    // Export only after profiling ends. Reuse the report's UI schema verbatim.
    fn export(self) -> serde_json::Value {
        let frames: Vec<_> = self
            .frames
            .into_iter()
            .map(|frame| {
                serde_json::json!({
                    "action": frame.action,
                    "drive_elapsed_ns": frame.drive_elapsed.as_nanos(),
                    "requested_rows": self.requested_rows,
                    "root_renders": frame.root_renders,
                    "local_renders": frame.local_renders,
                    "root_views_authored": frame.root_views_authored,
                    "local_views_authored": frame.local_views_authored,
                    "ui_work": frame.costs.map(UiWork::from),
                    "heap_frame": frame.heap_frame,
                })
            })
            .collect();
        serde_json::json!({
            "requested_rows": self.requested_rows,
            "owner_measurements_enabled": self.owner_measurements_enabled,
            "startup_publication_costs": null,
            "frames": frames,
            "closed": self.closed,
            "final_exited": self.final_exited,
            "heap_cycle": self.heap.map(|(before, after)| serde_json::json!({
                "before": before,
                "after": after,
                "delta": HeapDelta::between(before, after),
            })),
        })
    }
}

#[cfg(feature = "heap-profile")]
fn heap_snapshot(observe_heap: bool) -> Option<HeapSnapshot> {
    observe_heap.then(|| HeapSnapshot::from_stats(dhat::HeapStats::get()))
}

#[cfg(not(feature = "heap-profile"))]
fn heap_snapshot(_observe_heap: bool) -> Option<HeapSnapshot> {
    None
}

fn frame_heap_evidence(
    before: Option<HeapSnapshot>,
    after: Option<HeapSnapshot>,
) -> Option<FrameHeapEvidence> {
    before.zip(after).map(|(before, after)| FrameHeapEvidence {
        before,
        after,
        delta: HeapDelta::between(before, after),
    })
}

fn run_workload_cycle(
    requested_rows: usize,
    observe_heap: bool,
    local_profile_path: Option<&Path>,
) -> CycleEvidence {
    run_workload_cycle_with_owner_measurements(
        requested_rows,
        observe_heap,
        local_profile_path,
        true,
        false,
    )
}

fn run_workload_cycle_with_owner_measurements(
    requested_rows: usize,
    observe_heap: bool,
    local_profile_path: Option<&Path>,
    owner_measurements_enabled: bool,
    scroll_results: bool,
) -> CycleEvidence {
    assert!(
        local_profile_path.is_none() || (cfg!(feature = "heap-profile") && !observe_heap),
        "local profiling requires heap-profile and must not overlap full-cycle heap observation"
    );
    let signals = Rc::new(WorkloadSignals {
        results_scroll: scroll_results.then(ScrollHandle::default),
        results_viewport_height: if scroll_results { 440.0 } else { 0.0 },
        ..Default::default()
    });
    let height = if scroll_results { 640 } else { 480 };
    let platform_window = AppWindowId::default();
    let bounds = Rect::new(
        Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(640.0), Px(height as f32)),
    );
    let mut port = NativeLifecyclePort::new();
    let backend = HeadlessBackend::default();
    let backgrounds = Rc::clone(&backend.backgrounds);
    port.register_opaque(
        platform_window,
        (),
        SurfaceMetrics::initial(640, height),
        backend,
    )
    .expect("register the headless native target");
    port.bind_registered_target(platform_window)
        .expect("bind the headless renderer");
    let mut lifecycle = ApplicationLifecycleBootstrap::new(port)
        .attach_ui()
        .unwrap_or_else(|_| panic!("attach the lifecycle UI authority"));
    let request = LifecycleWindowRequest::new(
        platform_window,
        ScopeKey::from_u128(0x0070_726f_6265),
        "workload publication regression",
        None,
    );
    let opened = lifecycle.open_initial_window_batch(
        vec![LifecycleInitialWindowRequest::new(
            request,
            Workbench {
                rows: requested_rows,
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
            let window = cx.window(0).expect("staged Window");
            let root = cx.take_root(0).expect("staged Workbench");
            let members = vec![InitialWindowUiBatchMember::new(
                window.platform_window(),
                bounds,
                "workload-regression",
                root,
            )];
            let (port, authorization) = cx
                .take_port_and_ui_authorization()
                .expect("one exact UI authorization");
            port.ui_mut()
                .publish_initial_window_batch(authorization, members)
                .into_lifecycle_outcome(|_| LifecyclePortError::new(0x7072_0001))
        },
    );
    let window = match opened {
        LifecycleInitialWindowBatchOpenOutcome::Committed { windows } => {
            assert_eq!(windows.len(), 1);
            windows[0]
        }
        LifecycleInitialWindowBatchOpenOutcome::Rejected { error, .. } => {
            panic!(
                "initial Workbench publication rejected: {:?}",
                error.cause()
            );
        }
        LifecycleInitialWindowBatchOpenOutcome::RecoveryRequired { error, .. } => {
            panic!(
                "initial Workbench publication needs recovery: {:?}",
                error.cause()
            );
        }
    };

    let mut evidence = CycleEvidence {
        requested_rows,
        owner_measurements_enabled,
        frames: Vec::with_capacity(7),
        closed: false,
        final_exited: false,
        heap: None,
    };
    let mut frames = NativeLifecycleFrameDriver::default();
    frames.set_frame_timings_enabled(owner_measurements_enabled);
    let heap_before = heap_snapshot(observe_heap);
    let drive_started = std::time::Instant::now();
    let initial = frames
        .drive_window(&mut lifecycle, window)
        .expect("initial Workbench must layout and paint before the setup click");
    let drive_elapsed = drive_started.elapsed();
    let heap_frame = frame_heap_evidence(heap_before, heap_snapshot(observe_heap));
    assert!(initial.report().render_progress());
    assert!(initial.report().present_progress());
    let costs = frames.last_ui_frame_costs();
    assert_eq!(costs.is_some(), owner_measurements_enabled);
    if let Some(costs) = costs {
        assert_eq!(costs.frame_sequence, initial.frame_sequence());
        assert_eq!(costs.layout.calls, 1);
        assert_eq!(costs.paint.calls, 1);
    }
    evidence.frames.push(FrameEvidence {
        action: "startup",
        drive_elapsed,
        costs,
        root_renders: signals.root_renders.get(),
        local_renders: signals.local_renders.get(),
        // Startup includes initial authoring before the first driven frame.
        root_views_authored: signals.root_renders.get(),
        local_views_authored: signals.local_renders.get(),
        heap_frame,
    });

    // The second click dirties only LocalPanel, beside the already painted keyed row.
    // Do not clear handlers or bypass the retained-product audit before publishing.
    for (y, action, expected_updates, expected_scene) in [
        (20.0, "create-panel", 0, 0),
        (60.0, "local-update", 1, 0),
        (20.0, "all-dirty", 1, 1),
        (20.0, "all-dirty-again", 1, 2),
    ] {
        let authored_before = (signals.root_renders.get(), signals.local_renders.get());
        let position = Point::new(Px(20.0), Px(y));
        // Start only after startup and the setup click have published, laid out and painted.
        #[cfg(feature = "heap-profile")]
        let local_profiler = local_profile_path
            .filter(|_| action == "local-update")
            .map(|path| dhat::Profiler::builder().file_name(path).build());
        #[cfg(feature = "heap-profile")]
        let observe_frame_heap = observe_heap || local_profiler.is_some();
        #[cfg(not(feature = "heap-profile"))]
        let observe_frame_heap = observe_heap;
        let heap_before = heap_snapshot(observe_frame_heap);
        let drive_started = std::time::Instant::now();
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

        let frame = frames
            .drive_window(&mut lifecycle, window)
            .unwrap_or_else(|error| panic!("{action} must publish, layout and paint: {error:?}"));
        let drive_elapsed = drive_started.elapsed();
        let heap_after = heap_snapshot(observe_frame_heap);
        // Stop before assertions, evidence storage, subsequent actions or lifecycle cleanup.
        #[cfg(feature = "heap-profile")]
        drop(local_profiler);
        let heap_frame = frame_heap_evidence(heap_before, heap_after);
        assert!(frame.report().input_progress(), "{action} must dispatch");
        assert!(
            frame.report().publication_progress(),
            "{action} must publish"
        );
        assert!(frame.report().render_progress(), "{action} must render");
        assert!(frame.report().present_progress(), "{action} must present");
        assert_eq!(frames.pending_input_count(window), 0);
        // Reading after drive preserves dispatch/publication AND actual layout/paint work.
        let sequence = frame.frame_sequence();
        let costs = lifecycle
            .with_window_target(window, |port, _| {
                let ui = port.ui_mut();
                assert!(
                    ui.frame_measurements(platform_window, sequence + 1)
                        .is_none()
                );
                ui.frame_measurements(platform_window, sequence)
            })
            .expect("the admitted Window remains current");
        assert_eq!(costs.is_some(), owner_measurements_enabled);
        if action == "local-update" {
            assert_eq!(signals.root_renders.get(), authored_before.0);
            assert_eq!(signals.local_renders.get(), authored_before.1 + 1);
        }
        if let Some(costs) = costs {
            assert_eq!(costs.dispatch.calls, 2);
            assert_eq!(costs.publication.calls, 1);
            assert_eq!(costs.layout.calls, 1);
            assert_eq!(costs.paint.calls, 1);
            // Two dispatch inventories plus the layout and paint inventories.
            assert_eq!(costs.phase_retained_inventory.calls, 4);
            assert_eq!(costs.phase_retained_inventory.incomplete, 0);
            assert_eq!(
                costs
                    .phase_retained_inventory
                    .visits
                    .element_state_normal_calls,
                4
            );
            assert_eq!(
                costs
                    .phase_retained_inventory
                    .visits
                    .element_state_full_calls,
                0
            );
            assert_eq!(
                costs
                    .phase_retained_inventory
                    .visits
                    .element_state_catalog_entries,
                0
            );
            if action == "local-update" {
                assert_eq!(costs.full_rebuild_lower_mount.calls, 0);
                assert_eq!(costs.full_rebuild_runtime_prepare.calls, 0);
                assert_eq!(costs.full_rebuild_retirement.calls, 0);
                assert_eq!(costs.full_rebuild_frame_elements, 0);
                if scroll_results {
                    // Bound Scroll owners are excluded from the fixed physical handoff.
                    // Keep reconstruction costs in the exported observations, without a budget.
                    assert_eq!(costs.construction.physical_owner_handoffs, 0);
                } else {
                    // Mount only LocalPanel's pressable/text and a synthetic Window root.
                    // The existing physical owner is installed with two dirty kernel replacements.
                    assert_eq!(costs.construction.node_constructions, 3);
                    assert_eq!(costs.construction.pending_kernel_constructions, 0);
                    assert_eq!(costs.construction.physical_owner_handoffs, 1);
                    assert_eq!(
                        costs.construction.physical_reused_nodes,
                        costs.mounted_frame_elements
                    );
                    assert_eq!(costs.construction.physical_dirty_kernel_replacements, 2);
                    // Every non-synthetic description is shared; only the owned Window root is cloned.
                    assert_eq!(costs.construction.preserved_record_clones, 1);
                    assert_eq!(costs.construction.shell_probe_kind_clones, 0);
                    assert_eq!(costs.construction.shell_lower_kind_clones, 0);
                    let committed = costs
                        .storage
                        .current_at_commit
                        .expect("the local update must observe its accepted publication");
                    assert_eq!(
                        committed.frame.records.shared_records,
                        costs.mounted_frame_elements - 1,
                        "only the synthetic Window root remains an owned description",
                    );
                    assert_eq!(
                        committed.frame.records.retained_records, costs.mounted_frame_elements,
                        "this unchanged shape retains no unindexed block payloads",
                    );
                    assert_eq!(
                        costs.construction.frame_record_writes,
                        // Dirty scratch records (D + 1) plus the complete N-entry frame directory.
                        costs.mounted_frame_elements + costs.construction.node_constructions
                    );
                }
            }
            if expected_scene > 0 {
                assert!(costs.construction.frame_record_writes > 0);
                assert_eq!(
                    costs.construction.physical_owner_handoffs, 0,
                    "{action} must not hand off a physical owner"
                );
            }
        }
        assert!(
            signals.panel_created.get(),
            "the setup click must create LocalPanel"
        );
        assert_eq!(signals.local_updates.get(), expected_updates, "{action}");
        assert_eq!(signals.scene_updates.get(), expected_scene, "{action}");
        if expected_scene > 0 {
            let scenes = backgrounds.borrow();
            let current = &scenes[scenes.len() - 1];
            let previous = &scenes[scenes.len() - 2];
            assert!(
                !current.is_empty(),
                "the oracle must see actual painted quads"
            );
            if requested_rows == 3 {
                assert_eq!(
                    current.len(),
                    4,
                    "paint the Window and all three visible rows"
                );
            }
            assert_eq!(
                current.len(),
                previous.len(),
                "the scene topology stays fixed"
            );
            assert!(
                current.iter().zip(previous).all(|(a, b)| a != b),
                "{action} must change every painted background"
            );
        }
        if let Some(handle) = &signals.results_scroll {
            let current = crate::report::ScrollSnapshot::capture(handle);
            assert!(
                current.is_scrollable(),
                "layout must compute real scroll extents: {current:?}"
            );
            assert!((current.viewport_size.1 - 440.0).abs() <= 0.01);
            assert!((current.content_size.1 - requested_rows as f32 * 22.0).abs() <= 0.01);
            let expected_y = if action == "local-update" { 64.0 } else { 0.0 };
            assert!(
                (current.offset.1 - expected_y).abs() <= 0.01,
                "a real panel edit must preserve the scroll offset"
            );
        }
        evidence.frames.push(FrameEvidence {
            action,
            drive_elapsed,
            costs,
            root_renders: signals.root_renders.get(),
            local_renders: signals.local_renders.get(),
            root_views_authored: signals.root_renders.get() - authored_before.0,
            local_views_authored: signals.local_renders.get() - authored_before.1,
            heap_frame,
        });
        if let Some(handle) = &signals.results_scroll
            && matches!(action, "create-panel" | "local-update")
        {
            let before = crate::report::ScrollSnapshot::capture(handle);
            let revisions = (signals.local_updates.get(), signals.scene_updates.get());
            let authored_before = (signals.root_renders.get(), signals.local_renders.get());
            let (delta_y, expected_y) = if action == "create-panel" {
                (-64.0, 64.0)
            } else {
                (64.0, 0.0)
            };
            let started = std::time::Instant::now();
            frames.enqueue_window_event(
                window,
                Event::Pointer(PointerEvent::Wheel {
                    pointer_id: PointerId(1),
                    position: Point::new(Px(20.0), Px(120.0)),
                    delta: Point::new(Px(0.0), Px(delta_y)),
                    modifiers: Default::default(),
                    pointer_type: PointerType::Mouse,
                }),
            );
            let frame = frames
                .drive_window(&mut lifecycle, window)
                .expect("real wheel frame");
            let drive_elapsed = started.elapsed();
            let observed = crate::report::ScrollSnapshot::capture(handle);
            assert!(frame.report().input_progress());
            assert!(frame.report().render_progress() && frame.report().present_progress());
            assert_eq!(frames.pending_input_count(window), 0);
            assert_eq!(observed.revision, before.revision + 1);
            assert!((observed.offset.0).abs() <= 0.01);
            assert!((observed.offset.1 - expected_y).abs() <= 0.01);
            assert_eq!(observed.viewport_size, before.viewport_size);
            assert_eq!(observed.content_size, before.content_size);
            assert_eq!(observed.max_offset, before.max_offset);
            assert_eq!(
                (signals.local_updates.get(), signals.scene_updates.get()),
                revisions
            );
            // Observe authoring deltas without assuming a zero-authoring performance gate.
            evidence.frames.push(FrameEvidence {
                action: if delta_y < 0.0 {
                    "scroll-down"
                } else {
                    "scroll-up"
                },
                drive_elapsed,
                costs: frames.last_ui_frame_costs(),
                root_renders: signals.root_renders.get(),
                local_renders: signals.local_renders.get(),
                root_views_authored: signals.root_renders.get() - authored_before.0,
                local_views_authored: signals.local_renders.get() - authored_before.1,
                heap_frame: None,
            });
        }
    }

    let authored_before = (signals.root_renders.get(), signals.local_renders.get());
    for pointer in [false, true] {
        let heap_before = heap_snapshot(observe_heap);
        let drive_started = std::time::Instant::now();
        if pointer {
            frames.enqueue_window_event(
                window,
                Event::Pointer(PointerEvent::Move {
                    pointer_id: PointerId(1),
                    position: Point::new(Px(24.0), Px(100.0)),
                    buttons: Default::default(),
                    modifiers: Default::default(),
                    pointer_type: PointerType::Mouse,
                }),
            );
        }
        let frame = frames
            .drive_window(&mut lifecycle, window)
            .expect("unchanged and pointer-only frames must present");
        let drive_elapsed = drive_started.elapsed();
        let heap_frame = frame_heap_evidence(heap_before, heap_snapshot(observe_heap));
        assert!(frame.report().render_progress());
        assert!(frame.report().present_progress());
        assert_eq!(frame.report().input_progress(), pointer);
        assert!(!frame.report().publication_progress());
        assert_eq!(frames.pending_input_count(window), 0);
        assert_eq!(signals.local_updates.get(), 1);
        assert_eq!(signals.scene_updates.get(), 2);
        assert_eq!(
            (signals.root_renders.get(), signals.local_renders.get()),
            authored_before
        );
        let costs = frames.last_ui_frame_costs();
        assert_eq!(costs.is_some(), owner_measurements_enabled);
        if let Some(costs) = costs {
            assert_eq!(costs.frame_sequence, frame.frame_sequence());
            assert_eq!(costs.dispatch.calls, u64::from(pointer));
            assert_eq!(costs.publication.calls, 0);
            assert_eq!(costs.layout.calls, 1);
            assert_eq!(costs.paint.calls, 1);
        }
        evidence.frames.push(FrameEvidence {
            action: if pointer { "pointer-only" } else { "unchanged" },
            drive_elapsed,
            costs,
            root_renders: signals.root_renders.get(),
            local_renders: signals.local_renders.get(),
            root_views_authored: signals.root_renders.get() - authored_before.0,
            local_views_authored: signals.local_renders.get() - authored_before.1,
            heap_frame,
        });
    }

    assert!(matches!(
        lifecycle.close_window(window),
        LifecycleWindowCloseOutcome::Closed { .. }
    ));
    assert!(!lifecycle.recovery_requested());
    assert!(lifecycle.window_for_platform(platform_window).is_none());
    evidence.closed = true;
    // Dropping an active lifecycle deliberately retains connected state for recovery.
    // Consume the final-exit transaction before observing this cycle's retired heap.
    let mut exit = lifecycle.begin_final_exit();
    for _ in 0..32 {
        match exit.poll() {
            LifecycleFinalExitOutcome::Pending { .. } => {}
            LifecycleFinalExitOutcome::Exited => {
                evidence.final_exited = true;
                break;
            }
            LifecycleFinalExitOutcome::ExitedWithFailure { .. }
            | LifecycleFinalExitOutcome::RetainedAtProcessBoundary { .. } => {
                panic!("the structural cycle must complete final exit without retention");
            }
        }
    }
    assert!(
        evidence.final_exited,
        "final exit must settle within 32 polls"
    );
    drop(exit);
    evidence
}

#[test]
fn local_panel_click_republishes_after_layout_and_paint_with_keyed_sibling() {
    let _ = run_workload_cycle(3, false, None);
}

#[test]
fn local_panel_cycle_keeps_behavior_when_owner_measurements_are_disabled() {
    let cycle = run_workload_cycle_with_owner_measurements(3, false, None, false, false);
    assert_eq!(cycle.frames.len(), 7);
    assert!(cycle.frames.iter().all(|frame| frame.costs.is_none()));
    assert!(cycle.closed && cycle.final_exited);
}

#[test]
fn scroll_results_wheels_preserve_the_independently_editable_panel() {
    let cycle = run_workload_cycle_with_owner_measurements(32, false, None, true, true);
    assert!(cycle.closed && cycle.final_exited);
    assert_eq!(cycle.frames.len(), 9);
    let actions: Vec<_> = cycle.frames.iter().map(|frame| frame.action).collect();
    assert_eq!(
        &actions[1..6],
        &[
            "create-panel",
            "scroll-down",
            "local-update",
            "scroll-up",
            "all-dirty"
        ]
    );
    println!(
        "{}",
        serde_json::json!({
            "evidence": "injected scroll-results correctness and authoring observations",
            "actual_gpu": false, "workload_version": 4, "performance_verdict": false,
            "cycle": cycle.export(),
        })
    );
}

#[test]
fn connected_text_native_lifecycle_preserves_reverse_selection_and_active_preedit() {
    use fret_core::{ImeEvent, KeyCode, Modifiers};
    use fret_runtime::lifecycle::{ApplicationLifecycle, LifecycleExtensionOperationOutcome};

    assert!(!WorkloadSignals::default().connected_text);
    let signals = Rc::new(WorkloadSignals {
        connected_text: true,
        ..Default::default()
    });
    let platform_window = AppWindowId::default();
    let bounds = Rect::new(Point::default(), Size::new(Px(640.0), Px(480.0)));
    let mut port = NativeLifecyclePort::new();
    port.register_opaque(
        platform_window,
        (),
        SurfaceMetrics::initial(640, 480),
        HeadlessBackend::default(),
    )
    .expect("register the connected Workbench target");
    port.bind_registered_target(platform_window)
        .expect("bind the connected Workbench renderer");
    let mut lifecycle = ApplicationLifecycleBootstrap::new(port)
        .attach_ui()
        .unwrap_or_else(|_| panic!("attach the connected Workbench UI"));
    let opened = lifecycle.open_initial_window_batch(
        vec![LifecycleInitialWindowRequest::new(
            LifecycleWindowRequest::new(
                platform_window,
                ScopeKey::from_u128(0x26_7e17_0010),
                "connected Workbench CPU regression",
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
            let window = cx.window(0).expect("staged connected Window");
            let root = cx.take_root(0).expect("staged connected Workbench");
            let members = vec![InitialWindowUiBatchMember::new(
                window.platform_window(),
                bounds,
                "connected-workbench-cpu",
                root,
            )];
            let (port, authorization) = cx.take_port_and_ui_authorization().unwrap();
            port.ui_mut()
                .publish_initial_window_batch(authorization, members)
                .into_lifecycle_outcome(|_| LifecyclePortError::new(0x267e_0010))
        },
    );
    let window = match opened {
        LifecycleInitialWindowBatchOpenOutcome::Committed { windows } => {
            assert_eq!(windows.len(), 1);
            windows[0]
        }
        _ => panic!("the connected Workbench must commit"),
    };
    let mut frames = NativeLifecycleFrameDriver::default();
    let startup = frames
        .drive_window(&mut lifecycle, window)
        .expect("layout and paint the actual Workbench before input");
    assert!(startup.report().render_progress() && startup.report().present_progress());
    let mut drive = |lifecycle: &mut ApplicationLifecycle<NativeLifecyclePort<HeadlessBackend>>,
                     events: Vec<Event>,
                     publish: bool| {
        let input = !events.is_empty();
        for event in events {
            frames.enqueue_window_event(window, event);
        }
        let frame = frames
            .drive_window(lifecycle, window)
            .expect("complete the connected native lifecycle frame");
        assert_eq!(frame.report().input_progress(), input);
        assert_eq!(frame.report().publication_progress(), publish);
        assert!(frame.report().render_progress() && frame.report().present_progress());
        assert_eq!(frames.pending_input_count(window), 0);
        assert!(!lifecycle.recovery_requested());
    };
    let click = |y| {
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
    };
    drive(&mut lifecycle, click(20.0), true);
    assert!(signals.panel_created.get());
    // Setup and LocalPanel occupy 80px; the bounded field occupies the next 40px.
    drive(&mut lifecycle, click(100.0), false);
    drive(
        &mut lifecycle,
        vec![
            Event::TextInput("a".into()),
            Event::TextInput("😀z".into()),
            Event::SetTextSelection {
                anchor: 6,
                focus: 1,
            },
        ],
        true,
    );
    assert_eq!(signals.text_edits.get(), 2, "both edits precede their echo");
    assert_eq!(signals.draft_observed.borrow().as_str(), "a😀z");
    assert_eq!(signals.mirror_observed.borrow().as_str(), "a😀z");
    // The preceding publication must preserve direction, not just the sorted range.
    // Shift+Right moves focus from byte 1 to byte 5, leaving only z selected.
    drive(
        &mut lifecycle,
        vec![Event::KeyDown {
            key: KeyCode::ArrowRight,
            modifiers: Modifiers {
                shift: true,
                ..Default::default()
            },
            repeat: false,
        }],
        false,
    );
    drive(
        &mut lifecycle,
        vec![Event::Ime(ImeEvent::Preedit {
            text: "文".into(),
            cursor: Some((0, 3)),
        })],
        false,
    );
    assert_eq!(
        signals.text_edits.get(),
        2,
        "preedit is not a committed edit"
    );
    let authored = (signals.root_renders.get(), signals.local_renders.get());
    assert!(matches!(
        lifecycle.install_extension(connected_panel_publication()),
        LifecycleExtensionOperationOutcome::Committed { .. }
    ));
    // This public lifecycle operation supplies a previously absent scalar Resource. Only
    // LocalPanel observes it; no raw Entity mutation, focus-changing click, or UI bridge runs.
    drive(&mut lifecycle, Vec::new(), true);
    assert_eq!(signals.root_renders.get(), authored.0);
    assert_eq!(signals.local_renders.get(), authored.1 + 1);
    assert_eq!(signals.independent_panel_revision.get(), 1);
    assert_eq!(signals.local_updates.get(), 0);
    assert_eq!(signals.scene_updates.get(), 0);
    assert_eq!(signals.mirror_observed.borrow().as_str(), "a😀z");
    drive(
        &mut lifecycle,
        vec![Event::TextInput("must stay uncommitted".into())],
        false,
    );
    assert_eq!(signals.text_edits.get(), 2);
    assert_eq!(signals.draft_observed.borrow().as_str(), "a😀z");
    // Ignoring ordinary input after the independent publication proves composition is still
    // active. Commit must then replace the directed selection and deduplicate its text echo.
    drive(
        &mut lifecycle,
        vec![
            Event::Ime(ImeEvent::Commit("文".into())),
            Event::TextInput("文".into()),
        ],
        true,
    );
    assert_eq!(signals.text_edits.get(), 3);
    assert_eq!(signals.draft_observed.borrow().as_str(), "a😀文");
    assert_eq!(signals.mirror_observed.borrow().as_str(), "a😀文");
    assert_eq!(signals.independent_panel_revision.get(), 1);

    // Begin the fixed CLI cycle with an empty real draft after the independent-publication
    // journey. Expected snapshots are assertions only; all mutations use ordinary input.
    drive(
        &mut lifecycle,
        vec![
            Event::SetTextSelection {
                anchor: 0,
                focus: 8,
            },
            Event::KeyDown {
                key: KeyCode::Backspace,
                modifiers: Modifiers::default(),
                repeat: false,
            },
        ],
        true,
    );
    let edits_before_cycles = signals.text_edits.get();
    assert_eq!(edits_before_cycles, 4);
    assert!(signals.draft_observed.borrow().is_empty());
    for sequence in 1..=crate::typing::CYCLE_REQUESTS * 2 {
        let request = crate::typing::request(sequence).expect("fixed typing sequence");
        let publishes = matches!(
            request.step,
            "type" | "commit_echo" | "post_cancel_input" | "clear"
        );
        drive(&mut lifecycle, request.events, publishes);
        assert_eq!(
            signals.draft_observed.borrow().as_str(),
            request.expected.draft,
            "actual committed draft at typing request {sequence} ({})",
            request.step
        );
        assert_eq!(
            signals.mirror_observed.borrow().as_str(),
            request.expected.mirror,
            "authored mirror at typing request {sequence}"
        );
        assert_eq!(
            signals.text_edits.get(),
            edits_before_cycles + request.expected.edits,
            "accepted edits at typing request {sequence}"
        );
    }
    assert!(signals.draft_observed.borrow().is_empty());
    assert!(matches!(
        lifecycle.close_window(window),
        LifecycleWindowCloseOutcome::Closed { .. }
    ));
    assert!(!lifecycle.recovery_requested());
    assert!(lifecycle.window_for_platform(platform_window).is_none());
    let mut exit = lifecycle.begin_final_exit();
    let mut exited = false;
    for _ in 0..32 {
        match exit.poll() {
            LifecycleFinalExitOutcome::Pending { .. } => {}
            LifecycleFinalExitOutcome::Exited => {
                exited = true;
                break;
            }
            _ => panic!("connected Workbench final exit must finish without retention"),
        }
    }
    assert!(exited, "connected Workbench final exit must settle");
}

#[cfg(not(feature = "heap-profile"))]
#[test]
#[ignore = "manual unprofiled U27 prototype total-cycle observation; not a U26 release gate"]
fn u27_injected_backend_unprofiled_total_cycle_evidence() {
    let requested_rows = match std::env::var("FRET_U27_COST_ROWS") {
        Ok(rows) => rows
            .parse::<usize>()
            .expect("FRET_U27_COST_ROWS must be an integer in 1..=10000"),
        Err(std::env::VarError::NotPresent) => 1_000,
        Err(error) => panic!("FRET_U27_COST_ROWS must be valid Unicode: {error}"),
    };
    assert!((1..=10_000).contains(&requested_rows));
    let owner_measurements_enabled = match std::env::var("FRET_U27_OWNER_MEASUREMENTS") {
        Ok(value) if value == "0" => false,
        Ok(value) if value == "1" => true,
        Err(std::env::VarError::NotPresent) => true,
        _ => panic!("FRET_U27_OWNER_MEASUREMENTS must be 0 or 1"),
    };

    // Keep the existing assertions and full close/final-exit sequence in both runs. The first
    // cycle warms process caches; its exclusion from the one measured sample is explicit.
    let warmup = run_workload_cycle_with_owner_measurements(
        requested_rows,
        false,
        None,
        owner_measurements_enabled,
        false,
    );
    assert!(warmup.closed && warmup.final_exited);
    drop(warmup);
    let started = std::time::Instant::now();
    let cycle = run_workload_cycle_with_owner_measurements(
        requested_rows,
        false,
        None,
        owner_measurements_enabled,
        false,
    );
    let elapsed = started.elapsed();
    assert!(cycle.closed && cycle.final_exited);
    println!(
        "{}",
        serde_json::json!({
            "evidence": "U27 unprofiled injected-backend prototype total-cycle cost",
            "actual_gpu": false,
            "timing_baseline": false,
            "u26_gate_closed": false,
            "u27_gate_closed": false,
            "workload_version": 3,
            "warmup_cycles": 1,
            "measured_cycles": 1,
            "owner_measurements_enabled": owner_measurements_enabled,
            "cycle_elapsed_ns": elapsed.as_nanos(),
            "cycle_scope": "construction and initial publication, all seven driven actions, assertions and injected-backend observations, Window close, final exit, and cycle-local handle destruction; retained scalar evidence remains alive; JSON/stdout excluded",
            "frame_scope": "before event enqueue (startup: before drive) through successful native drive_window return; includes mutation, ordinary inventory, publication, retirement, layout, paint, full manifest assembly and injected render/present/completion/safe-point handling; excludes later assertions and evidence storage",
            "limitations": "one process cache-warm sample; owner timing and work counters follow the explicit flag; injected-backend background capture and semantic/harness assertions remain enabled; no physical input, GPU, copy/live-set, percentile or actual-host release claim; compare only matched sources, workload, lockfile, toolchain, profile and environment",
            "cycle": cycle.export(),
        })
    );
}

#[cfg(feature = "heap-profile")]
#[test]
#[ignore = "manual U27 single warmed local-update allocation-stack evidence"]
fn u27_injected_backend_warmed_local_update_heap_profile() {
    let requested_rows = match std::env::var("FRET_U26_LOCAL_PROFILE_ROWS") {
        Ok(rows) => rows
            .parse::<usize>()
            .expect("FRET_U26_LOCAL_PROFILE_ROWS must be an integer in 1..=10000"),
        Err(std::env::VarError::NotPresent) => 1_000,
        Err(error) => panic!("FRET_U26_LOCAL_PROFILE_ROWS must be valid Unicode: {error}"),
    };
    assert!(
        (1..=10_000).contains(&requested_rows),
        "FRET_U26_LOCAL_PROFILE_ROWS must be in 1..=10000"
    );
    let suffix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("system clock must be after the Unix epoch")
        .as_nanos();
    let directory = std::env::temp_dir().join(format!(
        "fret-u27-local-update-{}-{suffix}",
        std::process::id()
    ));
    std::fs::create_dir(&directory).expect("profile directory must be independently new");
    let profile_path = directory.join("dhat-heap.json");

    let cycle = run_workload_cycle(requested_rows, false, Some(&profile_path));
    assert!(
        profile_path.is_file(),
        "the stopped profiler must write its stack profile"
    );
    assert_eq!(
        cycle
            .frames
            .iter()
            .filter(|frame| frame.heap_frame.is_some())
            .count(),
        1,
        "only the warmed local-update frame may observe the local profiler"
    );
    let local = cycle
        .frames
        .iter()
        .find(|frame| frame.action == "local-update")
        .expect("the unchanged workload must contain one local-update action");
    let heap_frame = local
        .heap_frame
        .as_ref()
        .expect("local-update snapshots must be captured while its profiler is active");
    let costs = local
        .costs
        .expect("the allocation workload retains its enabled owner measurements");

    // The reused cycle also checks later actions, close and final exit, outside this profile.
    let evidence = serde_json::json!({
        "evidence": "U27 single warmed local-update allocation stacks",
        "backend": "injected NativeLifecyclePort + NullRenderServices",
        "actual_gpu": false,
        "timing_baseline": false,
        "u26_gate_closed": false,
        "u27_gate_closed": false,
        "workload_version": 3,
        "frame_input": "complete UI-owned Window manifest; assembly is separate from paint and included in the driven frame",
        "requested_rows": cycle.requested_rows,
        "profiled_actions": 1,
        "source_path": file!(),
        "workload_source_path": "apps/fret-vnext-render-probe/src/workload.rs",
        "heap_profile_path": profile_path,
        "heap_scope": "one warmed local-update, from before its first event enqueue through successful drive_window return; input/runtime/publication/layout/paint/injected render/present/completions/safe point; process-wide allocation requests including reallocations and injected backend/harness work",
        "heap_limitations": "startup and preexisting live allocations are untracked; reallocations of preexisting buffers count as allocations when first tracked; snapshots and profile peaks describe only tracked blocks, not a complete live set, copied bytes, exclusive owners, allocator metadata/RSS or profiler observer overhead; no performance conclusions",
        "construction_scope": "bounded LocalPanel mount constructs pressable, text and a synthetic Window root; frame_record_writes includes these three scratch records plus the full mounted frame directory; physical_* counters record successful post-head-swap installation: one owner handoff, all mounted nodes reused and two dirty kernel replacements",
        "ui_work_timing_scope": "existing elapsed fields are retained under DHAT instrumentation, not timing evidence",
        "lifecycle_scope": "subsequent actions, Window close and explicit final exit run after the profiler stops; their existing assertions and outcomes are separate correctness evidence, not profiled cleanup/live-set evidence",
        "target_frame": {
            "action": local.action,
            "actual_mounted_records": costs.mounted_frame_elements,
            "root_renders": local.root_renders,
            "local_renders": local.local_renders,
            "root_views_authored": local.root_views_authored,
            "local_views_authored": local.local_views_authored,
            "ui_work": UiWork::from(costs),
            "heap_frame": heap_frame,
        },
        "closed_after_profile": cycle.closed,
        "final_exited_after_profile": cycle.final_exited,
    });
    println!("{evidence}");
}

#[test]
#[ignore = "manual U26 injected-backend structural scaling evidence"]
fn u26_injected_backend_structural_scaling_evidence() {
    let mut cycles = Vec::with_capacity(3);
    #[cfg(feature = "heap-profile")]
    let profile_path = {
        let suffix = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("system clock must be after the Unix epoch")
            .as_nanos();
        let directory = std::env::temp_dir().join(format!(
            "fret-u26-injected-cpu-{}-{suffix}",
            std::process::id()
        ));
        std::fs::create_dir(&directory).expect("profile directory must be independently new");
        directory.join("dhat-heap.json")
    };
    #[cfg(feature = "heap-profile")]
    let profiler = dhat::Profiler::builder().file_name(&profile_path).build();

    for requested_rows in [100, 1_000, 10_000] {
        #[cfg(feature = "heap-profile")]
        let before = HeapSnapshot::from_stats(dhat::HeapStats::get());
        let cycle = run_workload_cycle(requested_rows, cfg!(feature = "heap-profile"), None);
        #[cfg(feature = "heap-profile")]
        let cycle = {
            let after = HeapSnapshot::from_stats(dhat::HeapStats::get());
            CycleEvidence {
                heap: Some((before, after)),
                ..cycle
            }
        };
        cycles.push(cycle);
    }

    #[cfg(feature = "heap-profile")]
    drop(profiler);
    #[cfg(feature = "heap-profile")]
    let profile_path = Some(profile_path);
    #[cfg(not(feature = "heap-profile"))]
    let profile_path: Option<std::path::PathBuf> = None;

    // JSON construction and stdout are deliberately outside DHAT's profiling interval.
    let evidence = serde_json::json!({
        "evidence": "U26 injected-backend CPU structural scaling",
        "workload_version": 3,
        "frame_input": "complete UI-owned Window manifest; assembly is separate from paint and included in the driven frame",
        "backend": "injected NativeLifecyclePort + NullRenderServices",
        "actual_gpu": false,
        "timing_baseline": false,
        "u26_gate_closed": false,
        "iterations_per_scale": 1,
        "observation_boundary": "frame UI costs read after actual layout, paint and injected present",
        "startup_publication_costs": null,
        "startup_publication_scope": "initial batch publication runs before the first driven frame and is not instrumented by the current owner API; startup ui_work covers layout/paint/scene assembly only",
        "render_counts": "actual View::render counters and per-step deltas; startup authoring includes initial publication",
        "construction_scope": "local-update mounts only LocalPanel's pressable/text and a synthetic Window root while rewriting the full frame directory; physical_* counters record successful post-head-swap owner installation; all-dirty actions require zero physical_owner_handoffs",
        "storage_scope": "named ownership-boundary snapshots, not a simultaneous live set or heap peak",
        "elapsed_us_scope": "exported by the existing UiWork schema; no timing conclusions",
        "heap_scope": "process allocations including the harness; after Window close, explicit final-exit Exited and handle drop; retained scalar evidence included; peaks are profile-wide",
        "heap_frame_scope": "before event enqueue (startup: before the first drive, after initial batch publication) through successful drive_window return, before assertions and evidence storage; includes input/runtime/publication/layout/paint/injected render/present/completion/safe-point work and injected backend/harness allocations",
        "heap_frame_limitations": "U26 per-update process allocation upper bound, not per-owner attribution, per-edit peak or timing evidence; max_bytes/max_blocks remain profile-wide; does not close the full memory gate",
        "heap_profile_path": profile_path,
        "cycles": cycles.into_iter().map(CycleEvidence::export).collect::<Vec<_>>(),
    });
    println!("{evidence}");
}

#[path = "cpu_tests/exact_mounted.rs"]
mod exact_mounted;
