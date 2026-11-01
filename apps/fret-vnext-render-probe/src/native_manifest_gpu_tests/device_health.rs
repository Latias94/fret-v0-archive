//! Actual intentional Device destruction reaches the same lifecycle's retained recovery handoff.
//! This does not claim a physical driver reset, OS surface, or replacement supervisor child.

use super::*;
use crate::workload::window_transfer as fixture;
use fret_host_winit::NativeLifecycleFrameFailure;
use fret_host_winit::recovery::{NativeRecoveryHandoff, into_native_recovery_handoff};
use fret_runtime::RuntimeRestartReason;
use fret_runtime::lifecycle::{LifecycleApplicationStartupOutcome, LifecycleRecoveryBegin};
use fret_runtime::recovery::{RecoveryMode, RecoveryPoll, RecoveryShutdownDisposition};
use fret_runtime::restart::UiWindowExecutionPhase;
use std::time::{Duration, Instant};

fn backend(context: &WgpuContext, observed: &Rc<RefCell<Observations>>) -> OffscreenBackend {
    let mut inner = WgpuBackend::from_context(context.clone());
    configure_manifest_fixture_renderer(inner.renderer_mut());
    crate::font_environment::configure(inner.renderer_mut())
        .expect("bundled lost-device fixture fonts");
    inner.renderer_mut().set_perf_enabled(true);
    OffscreenBackend {
        inner,
        unrelated_image: None,
        observed: Rc::clone(observed),
        _renderer_drop_observation: RendererDropObservation(Rc::clone(observed)),
    }
}

#[test]
#[ignore = "manual required-M4/Metal actual Device::destroy callback, early UI admission and retained lifecycle handoff"]
fn native_manifest_device_destroy_stops_before_input_and_keeps_the_same_recovery_owner() {
    assert_eq!(std::env::var("FRET_TEXT_SYSTEM_FONTS").as_deref(), Ok("0"));
    assert_eq!(
        std::env::var("FRET_TEXT_RELEASED_BLOB_CACHE_ENTRIES").as_deref(),
        Ok("0")
    );
    let context = required_hardware_context();
    let info = context.adapter.get_info();
    assert_eq!(info.backend, wgpu::Backend::Metal);
    assert!(info.name.contains("M4"));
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
    let signals = Rc::new(fixture::Signals::default());
    let ids = [71u64, 72].map(|n| AppWindowId::from(KeyData::from_ffi((1 << 32) | n)));
    let mut port = NativeLifecyclePort::new();
    for side in 0..2 {
        port.register_opaque(
            ids[side],
            OpaqueTarget(Rc::clone(&observed[side])),
            SurfaceMetrics::initial(320, 240),
            backend(&context, &observed[side]),
        )
        .unwrap_or_else(|_| panic!("register actual shared-device target"));
        port.bind_registered_target(ids[side])
            .unwrap_or_else(|_| panic!("bind actual shared-device target"));
    }
    let mut bootstrap = ApplicationLifecycleBootstrap::new(port);
    assert!(matches!(
        bootstrap
            .install_application_resources_and_extensions(fixture::app_resources(), Vec::new()),
        LifecycleApplicationStartupOutcome::Installed { change: None }
    ));
    let mut lifecycle = bootstrap
        .attach_ui()
        .unwrap_or_else(|_| panic!("attach same lost-device lifecycle"));
    let windows = [
        fixture::open(&mut lifecycle, ids[0], 0, Rc::clone(&signals)),
        fixture::open(&mut lifecycle, ids[1], 1, Rc::clone(&signals)),
    ];
    let mut driver = NativeLifecycleFrameDriver::default();
    driver.set_frame_timings_enabled(true);
    for (side, &window) in windows.iter().enumerate() {
        let initial = driver
            .drive_window(&mut lifecycle, window)
            .expect("actual initial GPU frame before destruction");
        assert_eq!(initial.frame_sequence(), side as u64 + 1);
        let o = observed[side].borrow();
        assert_eq!(o.render_calls, 1);
        assert_eq!(o.frames.len(), 1);
        assert!(o.frames[0].text_ops > 0);
        assert_eq!(
            o.frames[0].perf.text_scene_resource_missing_glyph_resources,
            0
        );
        assert!(
            o.frames[0]
                .rgba
                .chunks_exact(4)
                .any(|p| p[0] != p[1] || p[1] != p[2])
        );
    }
    let before = [signals.snapshot(0), signals.snapshot(1)];
    let publications = windows.map(|window| lifecycle.current_window_publication(window).unwrap());
    assert_eq!(context.device_loss_reason(), None);
    // Both startup readbacks above completed synchronously. No borrowed or in-flight frame is
    // used as a health query; the real callback is observed before admitting the next UI turn.
    context.device.destroy();
    let deadline = Instant::now() + Duration::from_secs(5);
    while context.device_loss_reason().is_none() && Instant::now() < deadline {
        context
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(Duration::from_millis(100)),
            })
            .expect("bounded real destroyed-device callback delivery");
    }
    assert_eq!(
        context.device_loss_reason(),
        Some(wgpu::DeviceLostReason::Destroyed)
    );
    assert_eq!(
        sibling_context.device_loss_reason(),
        Some(wgpu::DeviceLostReason::Destroyed)
    );
    for event in fixture::click(20.0, 60.0) {
        driver.enqueue_window_event(windows[0], event);
    }
    let error = driver
        .drive_window(&mut lifecycle, windows[0])
        .expect_err("known Device loss must fence the input phase");
    assert_eq!(
        *error.source(),
        NativeLifecycleFrameFailure::RecoveryRequired
    );
    assert_eq!(
        driver.pending_input_count(windows[0]),
        2,
        "no normal handler may consume pending input after the loss observation"
    );
    assert!(driver.last_ui_frame_costs().is_none());
    assert!(lifecycle.recovery_requested());
    assert_eq!(
        [
            serde_json::to_value(signals.snapshot(0)).unwrap(),
            serde_json::to_value(signals.snapshot(1)).unwrap()
        ],
        before.map(|s| serde_json::to_value(s).unwrap())
    );
    for observation in &observed {
        let o = observation.borrow();
        assert_eq!(o.render_calls, 1);
        assert_eq!(o.frames.len(), 1);
        assert_eq!(o.release_acknowledged, 0);
        assert_eq!(o.targets_dropped, 0);
        assert_eq!(o.renderers_dropped, 0);
    }
    // Consume recovery from the very lifecycle that opened/rendered both targets. Fatal
    // quarantine deliberately cannot certify surface release; retain at the process boundary.
    let mut recovery = match lifecycle.begin_recovery(RecoveryMode::NativeRestart) {
        LifecycleRecoveryBegin::Coordinating(recovery) => recovery,
        LifecycleRecoveryBegin::Continue(_) => {
            panic!("the same lifecycle must retain its first failure")
        }
    };
    let mut outcome = None;
    for _ in 0..64 {
        match recovery.poll() {
            RecoveryPoll::Pending { .. } => {}
            RecoveryPoll::Outcome(value) => {
                outcome = Some(*value);
                break;
            }
        }
    }
    let handoff =
        into_native_recovery_handoff(outcome.expect("bounded typed recovery disposition"))
            .expect("native mode must translate through the existing handoff");
    let (first_failure, shutdown) = match handoff {
        NativeRecoveryHandoff::RetainedAtProcessBoundary {
            first_failure,
            shutdown,
            ..
        } => (first_failure, shutdown),
        NativeRecoveryHandoff::SupervisedRestart { .. } => {
            panic!("quarantined custody must not be reported as acknowledged cleanup")
        }
    };
    assert!(
        matches!(first_failure, RuntimeRestartReason::UiWindowExecutionFailed { window, publication, phase: UiWindowExecutionPhase::Dispatch, port_code: 0x13_0f } if window == windows[0].scope() && publication == publications[0])
    );
    assert_eq!(
        shutdown.disposition(),
        RecoveryShutdownDisposition::RetainedAtProcessBoundary
    );
    assert!(shutdown.blocked_windows() > 0);
    println!(
        "{}",
        serde_json::json!({"kind":"actual-device-destroy-retained-handoff","adapter":info.name,"actual_gpu":true,"shared_device":true,"device_loss_reason":"Destroyed","physical_driver_reset":false,"startup_ui_readbacks":2,"startup_readback_copy_submissions":2,"post_loss_renderer_calls":0,"pending_input_retained":2,"same_lifecycle_recovery":true,"handoff":"RetainedAtProcessBoundary","blocked_windows":shutdown.blocked_windows(),"first_failure":format!("{first_failure:?}"),"release_acknowledgments":[observed[0].borrow().release_acknowledged,observed[1].borrow().release_acknowledged],"supervisor_restart_executed":false,"replacement_child_first_frame":false,"os_surface":false,"performance_verdict":false,"full_memory_verdict":false})
    );
}
