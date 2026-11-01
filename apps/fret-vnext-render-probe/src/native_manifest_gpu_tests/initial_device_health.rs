//! Reported Device destruction must fence a bound target's first CPU publication.
//! Actual offscreen GPU completion is established by A; B has no publication or GPU frame.

use super::*;
use crate::workload::window_transfer as fixture;
use fret_host_winit::recovery::{NativeRecoveryHandoff, into_native_recovery_handoff};
use fret_runtime::RuntimeRestartReason;
use fret_runtime::lifecycle::{
    LifecycleApplicationStartupOutcome, LifecycleInitialWindowStaticOpenOutcome,
    LifecycleRecoveryBegin, LifecycleWindowOpenError,
};
use fret_runtime::recovery::{RecoveryMode, RecoveryPoll, RecoveryShutdownDisposition};
use std::cell::Cell;
use std::time::{Duration, Instant};

const B_LABEL: &str = "Pending B must never author after reported device loss";

#[derive(Default)]
struct AuthoringCounts {
    callbacks: Cell<usize>,
    renders: Cell<usize>,
    drops: Cell<usize>,
}

struct PendingRoot {
    label: &'static str,
    counts: Rc<AuthoringCounts>,
}

impl View for PendingRoot {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        self.counts.renders.set(self.counts.renders.get() + 1);
        container(Color::from_srgb_hex_rgb(0x30291f), 320.0, 240.0).child(TextProps {
            color: Some(Color::from_srgb_hex_rgb(0xffffff)),
            ..TextProps::new(self.label)
        })
    }
}

impl Drop for PendingRoot {
    fn drop(&mut self) {
        self.counts.drops.set(self.counts.drops.get() + 1);
    }
}

fn assert_unpublished_target_retained(observed: &Observations) {
    assert_eq!(observed.render_calls, 0);
    assert!(observed.frames.is_empty());
    assert_eq!(observed.live_text_blobs, 0);
    assert_eq!(observed.release_started, 0);
    assert_eq!(observed.release_acknowledged, 0);
    assert_eq!(observed.targets_dropped, 0);
    assert_eq!(observed.renderers_dropped, 0);
}

#[test]
#[ignore = "manual required-M4/Metal completed GPU readback, actual Device::destroy and pending initial-publication recovery"]
fn native_manifest_device_destroy_fences_pending_initial_publication_before_cpu_authoring() {
    assert_eq!(std::env::var("FRET_TEXT_SYSTEM_FONTS").as_deref(), Ok("0"));
    assert_eq!(
        std::env::var("FRET_TEXT_RELEASED_BLOB_CACHE_ENTRIES").as_deref(),
        Ok("0")
    );
    let context = required_hardware_context();
    let info = context.adapter.get_info();
    assert_eq!(info.backend, wgpu::Backend::Metal);
    assert!(info.name.contains("M4"), "required M4 adapter: {info:?}");
    let sibling_context = context.clone();
    assert!(std::sync::Arc::ptr_eq(
        &context.device,
        &sibling_context.device
    ));
    assert!(std::sync::Arc::ptr_eq(
        &context.queue,
        &sibling_context.queue
    ));
    let observed: [_; 2] = std::array::from_fn(|_| Rc::new(RefCell::new(Observations::default())));
    let ids = [81u64, 82].map(|raw| AppWindowId::from(KeyData::from_ffi((1 << 32) | raw)));
    let mut port = NativeLifecyclePort::new();
    for (side, shared) in [&context, &sibling_context].into_iter().enumerate() {
        let mut inner = WgpuBackend::from_context(shared.clone());
        configure_manifest_fixture_renderer(inner.renderer_mut());
        crate::font_environment::configure(inner.renderer_mut())
            .expect("fixed initial-health fixture fonts");
        inner.renderer_mut().set_perf_enabled(true);
        let backend = OffscreenBackend {
            inner,
            unrelated_image: None,
            observed: Rc::clone(&observed[side]),
            _renderer_drop_observation: RendererDropObservation(Rc::clone(&observed[side])),
        };
        port.register_opaque(
            ids[side],
            OpaqueTarget(Rc::clone(&observed[side])),
            SurfaceMetrics::initial(320, 240),
            backend,
        )
        .unwrap_or_else(|_| panic!("register healthy shared-device initial target {side}"));
        port.bind_registered_target(ids[side])
            .unwrap_or_else(|_| panic!("bind healthy shared-device initial target {side}"));
    }
    assert_eq!(port.pending_target_count(), 2);
    let mut bootstrap = ApplicationLifecycleBootstrap::new(port);
    assert!(matches!(
        bootstrap
            .install_application_resources_and_extensions(fixture::app_resources(), Vec::new()),
        LifecycleApplicationStartupOutcome::Installed { change: None }
    ));
    let mut lifecycle = bootstrap
        .attach_ui()
        .unwrap_or_else(|_| panic!("attach the same initial-health lifecycle"));
    let signals = Rc::new(fixture::Signals::default());
    // Only healthy A uses the established fixture opener. B's failure is captured directly below.
    let window_a = fixture::open(&mut lifecycle, ids[0], 0, Rc::clone(&signals));
    let mut driver = NativeLifecycleFrameDriver::default();
    driver
        .drive_window(&mut lifecycle, window_a)
        .expect("A must complete its real initial GPU submission and readback before destroy");
    let publication_a = lifecycle.current_window_publication(window_a).unwrap();
    let authored_a = serde_json::to_value(signals.snapshot(0)).unwrap();
    {
        let a = observed[0].borrow();
        assert_eq!(a.render_calls, 1);
        assert_eq!(a.frames.len(), 1);
        let frame = &a.frames[0];
        assert!(frame.text_ops > 0);
        assert_eq!(frame.perf.text_scene_resource_missing_glyph_resources, 0);
        assert_eq!(frame.rgba.len(), (320 * 240 * 4) as usize);
        assert!(
            frame
                .rgba
                .chunks_exact(4)
                .any(|p| p[0] != p[1] || p[1] != p[2])
        );
        assert_eq!(a.release_acknowledged, 0);
        assert_eq!(a.targets_dropped, 0);
    }
    assert_unpublished_target_retained(&observed[1].borrow());
    assert_eq!(lifecycle.window_for_platform(ids[1]), None);
    assert!(!lifecycle.recovery_requested());
    assert_eq!(context.device_loss_reason(), None);

    // OffscreenBackend::present has waited for actual submission completion and map/readback.
    // Observe the real callback without executing any lifecycle/frame health guard afterward.
    context.device.destroy();
    let deadline = Instant::now() + Duration::from_secs(5);
    while context.device_loss_reason().is_none() {
        context
            .device
            .poll(wgpu::PollType::Poll)
            .expect("bounded destroyed-device callback polling");
        assert!(
            Instant::now() < deadline,
            "the actual Destroyed callback must arrive within the finite deadline",
        );
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(
        context.device_loss_reason(),
        Some(wgpu::DeviceLostReason::Destroyed)
    );
    assert_eq!(
        sibling_context.device_loss_reason(),
        Some(wgpu::DeviceLostReason::Destroyed)
    );
    assert!(
        !lifecycle.recovery_requested(),
        "no frame guard has run after destruction"
    );
    assert_eq!(
        lifecycle.current_window_publication(window_a),
        Some(publication_a)
    );
    assert_eq!(lifecycle.window_for_platform(ids[1]), None);

    type Request = LifecycleInitialWindowRequest<PendingRoot>;
    let counts = Rc::new(AuthoringCounts::default());
    let request = Request::new(
        LifecycleWindowRequest::new(
            ids[1],
            ScopeKey::from_u128(0x0026_1101_7382),
            "Pending device-health B",
            None,
        ),
        PendingRoot {
            label: B_LABEL,
            counts: Rc::clone(&counts),
        },
    );
    let outcome = lifecycle.open_initial_window_static_batch(request, |cx| {
        counts.callbacks.set(counts.callbacks.get() + 1);
        let window = cx.window(0).expect("one staged pending B Window");
        let root = cx
            .take_static_roots::<Request>()
            .expect("the original typed pending B root");
        let (port, authorization) = cx.take_port_and_ui_authorization().unwrap();
        let member = InitialWindowUiBatchMember::<PendingRoot>::new(
            window.platform_window(),
            Rect::new(Point::default(), Size::new(Px(320.0), Px(240.0))),
            "initial-device-health-b",
            root,
        );
        port.ui_mut()
            .publish_initial_window_static_batch(authorization, member, false)
            .into_lifecycle_outcome(|_| LifecyclePortError::new(0x26_7382))
    });
    // These assertions must also run unchanged against the pre-guard production baseline.
    assert_eq!(
        counts.callbacks.get(),
        0,
        "known loss must prevent initial CPU publication entry"
    );
    assert_eq!(counts.renders.get(), 0, "B View authoring must never begin");
    assert_eq!(
        counts.drops.get(),
        0,
        "the original unallocated B root must be returned intact"
    );
    let returned_root = match outcome {
        LifecycleInitialWindowStaticOpenOutcome::RecoveryRequired {
            windows,
            values,
            error,
        } => {
            assert!(
                windows.is_empty(),
                "early failure cannot fabricate a Window/publication"
            );
            assert_eq!(error.member(), Some(0));
            match error.cause() {
                LifecycleWindowOpenError::TargetPreparation(error) => {
                    assert_eq!(*error, LifecyclePortError::fatal(0x13_0f));
                }
                other => panic!("preserve the exact Fatal target-preparation cause: {other:?}"),
            }
            values.expect("early health failure must return the original pending B root")
        }
        LifecycleInitialWindowStaticOpenOutcome::Rejected { error, .. } => {
            panic!("real Fatal device loss must not become a reversible rejection: {error:?}")
        }
        LifecycleInitialWindowStaticOpenOutcome::Committed { windows } => {
            panic!("reported device loss must not commit B's first publication: {windows:?}")
        }
    };
    assert_eq!(returned_root.label, B_LABEL);
    assert!(Rc::ptr_eq(&returned_root.counts, &counts));
    drop(returned_root);
    assert_eq!(counts.drops.get(), 1);
    assert!(lifecycle.recovery_requested());
    assert_eq!(
        serde_json::to_value(signals.snapshot(0)).unwrap(),
        authored_a
    );
    assert_unpublished_target_retained(&observed[1].borrow());
    assert_eq!(observed[0].borrow().render_calls, 1);
    assert_eq!(observed[0].borrow().frames.len(), 1);

    let mut recovery = match lifecycle.begin_recovery(RecoveryMode::NativeRestart) {
        LifecycleRecoveryBegin::Coordinating(recovery) => recovery,
        LifecycleRecoveryBegin::Continue(_) => {
            panic!("the original lifecycle must require recovery")
        }
    };
    let mut terminal = None;
    for _ in 0..64 {
        match recovery.poll() {
            RecoveryPoll::Pending { .. } => {}
            RecoveryPoll::Outcome(outcome) => {
                terminal = Some(*outcome);
                break;
            }
        }
    }
    let handoff = into_native_recovery_handoff(
        terminal.expect("bounded pending-target recovery must reach an honest disposition"),
    )
    .expect("native recovery must use the existing typed handoff");
    let (first_failure, shutdown) = match handoff {
        NativeRecoveryHandoff::RetainedAtProcessBoundary {
            first_failure,
            shutdown,
            ..
        } => (first_failure, shutdown),
        NativeRecoveryHandoff::SupervisedRestart { .. } => {
            panic!("quarantined pending B cannot certify complete teardown")
        }
    };
    assert_eq!(first_failure, RuntimeRestartReason::UiPlacementWorkFailed);
    assert_eq!(
        shutdown.disposition(),
        RecoveryShutdownDisposition::RetainedAtProcessBoundary
    );
    assert!(shutdown.first_teardown_failure().is_some());
    drop(recovery);
    // A was never health-quarantined: its original services can release UI resources and its
    // completed offscreen target can acknowledge close. B's exact target must remain retained.
    {
        let a = observed[0].borrow();
        assert_eq!(a.render_calls, 1);
        assert_eq!(a.frames.len(), 1);
        assert_eq!(a.release_started, 1);
        assert_eq!(a.release_acknowledged, 1);
        assert_eq!(a.targets_dropped, 1);
        assert_eq!(a.renderers_dropped, 1);
        assert_eq!(a.text_blobs_live_at_release, Some(0));
    }
    assert_unpublished_target_retained(&observed[1].borrow());
    assert_eq!(counts.callbacks.get(), 0);
    assert_eq!(counts.renders.get(), 0);
    assert_eq!(counts.drops.get(), 1);
    println!(
        "{}",
        serde_json::json!({
            "kind": "actual-device-destroy-pending-initial-publication",
            "adapter": info.name,
            "actual_gpu": true,
            "shared_device": true,
            "device_loss_reason": "Destroyed",
            "startup_ui_readbacks": 1,
            "pending_b_startup_readbacks": 0,
            "recovery_before_initial_attempt": false,
            "initial_member": 0,
            "initial_error": "TargetPreparation(Fatal(0x130f))",
            "initial_authoring_callbacks": counts.callbacks.get(),
            "pending_b_view_renders": counts.renders.get(),
            "returned_b_root_drops": counts.drops.get(),
            "post_loss_renderer_calls": 0,
            "same_lifecycle_recovery": true,
            "first_failure": format!("{first_failure:?}"),
            "handoff": "RetainedAtProcessBoundary",
            "blocked_windows": shutdown.blocked_windows(),
            "secondary_teardown_failure": format!("{:?}", shutdown.first_teardown_failure()),
            "release_acknowledgments": [observed[0].borrow().release_acknowledged, observed[1].borrow().release_acknowledged],
            "targets_dropped": [observed[0].borrow().targets_dropped, observed[1].borrow().targets_dropped],
            "physical_driver_reset": false,
            "os_surface": false,
            "supervisor_restart_executed": false,
            "replacement_child_first_frame": false,
            "performance_verdict": false,
            "full_memory_verdict": false,
        })
    );
}
