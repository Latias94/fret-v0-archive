//! Occlusion injection through the real native composition and authentic opaque installation.
//! These counters do not prove OS drawable readiness or GPU presentation.

use super::*;

use fret_host_winit::NativeEventLoopDirective;
use fret_runtime::lifecycle::LifecycleFinalExitOutcome;

#[test]
fn installing_false_survives_acceptance_for_one_retry_then_waits_for_a_real_signal() {
    let platform = application(380);
    let request = LifecycleWindowRequest::new(
        platform,
        ScopeKey::from_u128(0x26_11_02_26_01),
        "saved installing visibility",
        None,
    );
    let backend = MockBackend::new(0);
    let discards = Rc::clone(&backend.discard_calls);
    let begin_release = Rc::clone(&backend.begin_release_calls);
    let target_drops = Rc::new(Cell::new(0));
    let root_drops = Rc::new(Cell::new(0));
    let (bootstrap, signals) = ObservedBootstrap::with_backend(backend);
    signals.render_occluded.set(true);
    let app = single_application(
        request,
        CountedRootView {
            drops: Rc::clone(&root_drops),
        },
        bootstrap,
    );
    let startup = app.startup_custody();
    let mut core = NativeEventLoopCore::new(app);
    core.application_mut().set_frame_timings_enabled(true);
    assert_eq!(core.application_mut().take_window_open_requests().len(), 1);
    let binding = core.begin_window_install(native(380), platform).unwrap();
    let lease = opaque_target_lease(&core, binding).unwrap();
    let pending = core.application_mut().begin_opaque_window_install(
        binding,
        lease,
        support::DropProbe(Rc::clone(&target_drops)),
        SurfaceMetrics::initial(320, 200),
    );
    assert_eq!(
        core.finish_window_install(binding, pending).disposition(),
        NativeEventLoopDisposition::InstallPending
    );

    // Duplicate real observations coalesce, and neither visibility nor author input is
    // dispatched while the lifecycle target still awaits authenticated native acceptance.
    for event in [
        WindowEvent::Occluded(false),
        WindowEvent::Occluded(false),
        WindowEvent::Focused(true),
        WindowEvent::RedrawRequested,
    ] {
        let fenced = core.handle_captured_window_event(binding, &event);
        assert_eq!(
            fenced.disposition(),
            NativeEventLoopDisposition::RejectedWindowState
        );
        assert_eq!(fenced.directive(), NativeEventLoopDirective::WAIT);
        assert!(!fenced.requests_redraw());
    }
    assert!(core.application().lifecycle_window(platform).is_none());
    assert_eq!(signals.render_calls.get(), 0);
    assert_eq!(signals.present_calls.get(), 0);

    let published = core.poll_host_turn();
    assert_eq!(published.pending_installs(), 1);
    assert_eq!(
        core.state(binding),
        Some(NativeWindowEventState::Installing)
    );
    assert_eq!(
        core.application().pending_window_input_count(binding),
        Some(0)
    );
    let fenced = core.handle_captured_window_event(binding, &WindowEvent::Focused(true));
    assert_eq!(
        fenced.disposition(),
        NativeEventLoopDisposition::RejectedWindowState
    );
    assert_eq!(
        core.application().pending_window_input_count(binding),
        Some(0)
    );
    let accepted = core.poll_host_turn();
    assert_eq!(accepted.pending_installs(), 0);
    assert_eq!(accepted.transitions().len(), 1);
    assert_eq!(
        accepted.transitions()[0].disposition(),
        NativeEventLoopDisposition::InstallAccepted
    );
    assert!(accepted.transitions()[0].requests_redraw());
    assert_eq!(accepted.directive(), NativeEventLoopDirective::WAIT);
    let window = core.application().lifecycle_window(platform).unwrap();
    let publication = core
        .application()
        .lifecycle()
        .current_window_publication(window)
        .expect("accepted exact publication");

    let initial = core.handle_captured_window_event(binding, &WindowEvent::RedrawRequested);
    assert_eq!(
        initial.disposition(),
        NativeEventLoopDisposition::FrameDriven
    );
    assert_eq!(initial.directive(), NativeEventLoopDirective::POLL);
    assert_eq!(signals.render_calls.get(), 1);
    assert_eq!(signals.present_calls.get(), 0);
    assert_eq!(discards.get(), 0);
    assert_eq!(begin_release.get(), 0);
    assert!(!core.application().recovery_requested());
    assert_eq!(
        core.application()
            .last_ui_frame_costs()
            .unwrap()
            .frame_sequence,
        1
    );
    assert_eq!(
        core.application().last_frame_timings().unwrap().present(),
        std::time::Duration::ZERO
    );
    assert_eq!(
        core.application_mut().take_window_redraw_requests(),
        [platform],
        "the saved Installing false requests exactly one extra probe without another callback"
    );
    assert!(
        core.application_mut()
            .take_window_redraw_requests()
            .is_empty()
    );
    assert_eq!(
        core.poll_host_turn().directive(),
        NativeEventLoopDirective::WAIT
    );
    assert_eq!(signals.render_calls.get(), 1);

    let retry = core.handle_captured_window_event(binding, &WindowEvent::RedrawRequested);
    assert_eq!(retry.disposition(), NativeEventLoopDisposition::FrameDriven);
    assert_eq!(retry.directive(), NativeEventLoopDirective::WAIT);
    assert_eq!(signals.render_calls.get(), 2);
    assert_eq!(signals.present_calls.get(), 0);
    assert_eq!(
        core.application()
            .last_ui_frame_costs()
            .unwrap()
            .frame_sequence,
        2
    );
    assert!(
        core.application_mut()
            .take_window_redraw_requests()
            .is_empty()
    );
    assert_eq!(
        core.application()
            .lifecycle()
            .current_window_publication(window),
        Some(publication)
    );

    // Backend readiness, input, host maintenance and unsolicited redraws cannot renew a permit.
    signals.render_occluded.set(false);
    let input = core.handle_captured_window_event(binding, &WindowEvent::Focused(true));
    assert_eq!(
        input.disposition(),
        NativeEventLoopDisposition::EventDispatched
    );
    assert!(input.requests_redraw());
    assert_eq!(
        core.application().pending_window_input_count(binding),
        Some(1)
    );
    for _ in 0..2 {
        assert_eq!(
            core.poll_host_turn().directive(),
            NativeEventLoopDirective::WAIT
        );
        let maintenance = core.handle_captured_window_event(binding, &WindowEvent::RedrawRequested);
        assert_eq!(
            maintenance.disposition(),
            NativeEventLoopDisposition::FrameDriven
        );
        assert_eq!(maintenance.directive(), NativeEventLoopDirective::WAIT);
        let costs = core.application().last_ui_frame_costs().unwrap();
        assert_eq!(
            costs.frame_sequence, 3,
            "parked turns spend no render sequence"
        );
        assert_eq!(costs.scene_assembly.operation.calls, 0);
        assert_eq!(
            core.application().pending_window_input_count(binding),
            Some(0)
        );
        assert_eq!(signals.render_calls.get(), 2);
        assert_eq!(signals.present_calls.get(), 0);
        assert_eq!(
            core.application().last_frame_timings().unwrap().present(),
            std::time::Duration::ZERO
        );
        assert!(
            core.application_mut()
                .take_window_redraw_requests()
                .is_empty()
        );
    }
    assert!(
        core.application()
            .lifecycle()
            .current_window_publication(window)
            .is_some()
    );
    assert_eq!(target_drops.get(), 0);
    assert_eq!(root_drops.get(), 0);
    assert_eq!(begin_release.get(), 0);
    assert_eq!(discards.get(), 0);
    assert!(!core.application().recovery_requested());

    let visible = core.handle_captured_window_event(binding, &WindowEvent::Occluded(false));
    assert_eq!(
        visible.disposition(),
        NativeEventLoopDisposition::EventDispatched
    );
    assert!(visible.requests_redraw());
    assert_eq!(visible.directive(), NativeEventLoopDirective::WAIT);
    let resumed = core.handle_captured_window_event(binding, &WindowEvent::RedrawRequested);
    assert_eq!(
        resumed.disposition(),
        NativeEventLoopDisposition::FrameDriven
    );
    assert_eq!(resumed.directive(), NativeEventLoopDirective::WAIT);
    assert_eq!(signals.render_calls.get(), 3);
    assert_eq!(signals.present_calls.get(), 1);
    assert_eq!(
        core.application()
            .last_ui_frame_costs()
            .unwrap()
            .frame_sequence,
        3
    );
    assert!(
        core.application_mut()
            .take_window_redraw_requests()
            .is_empty()
    );
    assert_eq!(
        core.poll_host_turn().directive(),
        NativeEventLoopDirective::WAIT
    );
    assert_eq!(signals.present_calls.get(), 1);
    assert!(!core.application().recovery_requested());

    let close = core.handle_captured_window_event(binding, &WindowEvent::CloseRequested);
    assert!(!close.directive().exits());
    assert_eq!(
        core.state(binding),
        Some(NativeWindowEventState::ReleasedAwaitingDestroyed)
    );
    assert_eq!(begin_release.get(), 1);
    assert_eq!(target_drops.get(), 1);
    assert_eq!(root_drops.get(), 1);
    assert_eq!(
        core.handle_captured_window_event(binding, &WindowEvent::Destroyed)
            .disposition(),
        NativeEventLoopDisposition::DestroyedAfterRelease
    );
    drop(core);
    assert!(matches!(
        startup.take(),
        Some(NativeInitialWindowStartupOutcome::Completed {
            value: LifecycleInitialWindowStaticOpenOutcome::Committed { .. },
            cleanup: NativeInitialWindowCleanup::Released,
        })
    ));
    let lifecycle = startup
        .take_owner()
        .expect("same native owner after release")
        .into_lifecycle()
        .unwrap_or_else(|_| panic!("all exact native targets released"));
    assert!(matches!(
        lifecycle.begin_final_exit().poll(),
        LifecycleFinalExitOutcome::Exited
    ));
}

#[test]
fn latest_installing_true_and_sibling_without_false_stay_parked_through_close() {
    let first_backend = MockBackend::new(1);
    let second_backend = MockBackend::new(0);
    first_backend.render_occluded.set(true);
    second_backend.render_occluded.set(true);
    let first_renders = Rc::clone(&first_backend.render_calls);
    let first_presents = Rc::clone(&first_backend.present_calls);
    let first_release = Rc::clone(&first_backend.begin_release_calls);
    let first_release_polls = Rc::clone(&first_backend.poll_release_calls);
    let first_discards = Rc::clone(&first_backend.discard_calls);
    let second_renders = Rc::clone(&second_backend.render_calls);
    let second_presents = Rc::clone(&second_backend.present_calls);
    let second_occluded = Rc::clone(&second_backend.render_occluded);
    let first_target_drops = Rc::new(Cell::new(0));
    let second_target_drops = Rc::new(Cell::new(0));
    let first_root_drops = Rc::new(Cell::new(0));
    let second_root_drops = Rc::new(Cell::new(0));
    let app = pair_application(
        FamilyBootstrap {
            members: [
                (first_backend, Rc::new(Cell::new(true)), false),
                (second_backend, Rc::new(Cell::new(true)), false),
            ]
            .into(),
        },
        Rc::new(Cell::new(0)),
        Rc::clone(&first_root_drops),
        Rc::clone(&second_root_drops),
        false,
    );
    let startup = app.startup_custody();
    let mut core = NativeEventLoopCore::new(app);
    assert_eq!(core.application_mut().take_window_open_requests().len(), 2);
    let first = core
        .begin_window_install(native(381), application(101))
        .unwrap();
    let second = core
        .begin_window_install(native(382), application(102))
        .unwrap();
    for (binding, drops) in [(first, &first_target_drops), (second, &second_target_drops)] {
        let lease = opaque_target_lease(&core, binding).unwrap();
        let pending = core.application_mut().begin_opaque_window_install(
            binding,
            lease,
            support::DropProbe(Rc::clone(drops)),
            SurfaceMetrics::initial(320, 200),
        );
        assert_eq!(
            core.finish_window_install(binding, pending).disposition(),
            NativeEventLoopDisposition::InstallPending
        );
    }
    for occluded in [false, true] {
        let observation =
            core.handle_captured_window_event(first, &WindowEvent::Occluded(occluded));
        assert_eq!(
            observation.disposition(),
            NativeEventLoopDisposition::RejectedWindowState
        );
        assert_eq!(observation.directive(), NativeEventLoopDirective::WAIT);
        assert!(!observation.requests_redraw());
    }
    core.poll_host_turn();
    let accepted = core.poll_host_turn();
    assert_eq!(accepted.pending_installs(), 0);
    assert_eq!(accepted.transitions().len(), 2);
    assert_eq!(accepted.directive(), NativeEventLoopDirective::WAIT);
    assert!(accepted.transitions().iter().all(|transition| {
        transition.disposition() == NativeEventLoopDisposition::InstallAccepted
            && transition.requests_redraw()
    }));
    for binding in [first, second] {
        let initial = core.handle_captured_window_event(binding, &WindowEvent::RedrawRequested);
        assert_eq!(
            initial.disposition(),
            NativeEventLoopDisposition::FrameDriven
        );
        assert_eq!(initial.directive(), NativeEventLoopDirective::WAIT);
        assert!(
            core.application_mut()
                .take_window_redraw_requests()
                .is_empty()
        );
    }
    assert_eq!(first_renders.get(), 1);
    assert_eq!(second_renders.get(), 1);
    assert_eq!(first_presents.get(), 0);
    assert_eq!(second_presents.get(), 0);
    assert_eq!(first_discards.get(), 0);
    assert!(!core.application().recovery_requested());

    // B must remain parked while A's real permit is still unused, even with a ready backend.
    second_occluded.set(false);
    let visible = core.handle_captured_window_event(first, &WindowEvent::Occluded(false));
    assert_eq!(
        visible.disposition(),
        NativeEventLoopDisposition::EventDispatched
    );
    assert!(visible.requests_redraw());
    let sibling = core.handle_captured_window_event(second, &WindowEvent::RedrawRequested);
    assert_eq!(
        sibling.disposition(),
        NativeEventLoopDisposition::FrameDriven
    );
    assert_eq!(sibling.directive(), NativeEventLoopDirective::WAIT);
    assert_eq!(second_renders.get(), 1, "B cannot spend A's saved false");
    assert_eq!(second_presents.get(), 0);

    let hidden = core.handle_captured_window_event(first, &WindowEvent::Occluded(true));
    assert_eq!(
        hidden.disposition(),
        NativeEventLoopDisposition::EventDispatched
    );
    assert!(!hidden.requests_redraw());
    let maintenance = core.handle_captured_window_event(first, &WindowEvent::RedrawRequested);
    assert_eq!(
        maintenance.disposition(),
        NativeEventLoopDisposition::FrameDriven
    );
    assert_eq!(maintenance.directive(), NativeEventLoopDirective::WAIT);
    assert_eq!(
        first_renders.get(),
        1,
        "latest true revoked A's unused false"
    );
    assert_eq!(
        second_renders.get(),
        1,
        "B received no real false of its own"
    );
    assert_eq!(second_presents.get(), 0);
    let visible = core.handle_captured_window_event(first, &WindowEvent::Occluded(false));
    assert!(visible.requests_redraw());
    let retry = core.handle_captured_window_event(first, &WindowEvent::RedrawRequested);
    assert_eq!(retry.directive(), NativeEventLoopDirective::WAIT);
    assert_eq!(first_renders.get(), 2);
    assert_eq!(first_presents.get(), 0);
    assert!(
        core.application_mut()
            .take_window_redraw_requests()
            .is_empty()
    );

    let retired = core
        .application()
        .lifecycle_window(first.application())
        .unwrap();
    assert_eq!(first_release.get(), 0);
    let close = core.handle_captured_window_event(first, &WindowEvent::CloseRequested);
    assert_eq!(
        close.disposition(),
        NativeEventLoopDisposition::ClosePending
    );
    assert!(!close.directive().exits());
    assert_eq!(first_release.get(), 1);
    assert!(first_release_polls.get() > 0);
    assert_eq!(
        first_target_drops.get(),
        0,
        "pending release retains the actual target"
    );
    let late = core.handle_captured_window_event(first, &WindowEvent::Occluded(false));
    assert_eq!(
        late.disposition(),
        NativeEventLoopDisposition::RejectedWindowState
    );
    assert!(!late.requests_redraw());
    for _ in 0..4 {
        let release = core.poll_host_turn();
        assert!(!release.directive().exits());
        if core.state(first) == Some(NativeWindowEventState::ReleasedAwaitingDestroyed) {
            break;
        }
    }
    assert_eq!(
        core.state(first),
        Some(NativeWindowEventState::ReleasedAwaitingDestroyed)
    );
    assert_eq!(first_release.get(), 1);
    assert!(first_release_polls.get() >= 2);
    assert_eq!(first_target_drops.get(), 1);
    assert_eq!(first_root_drops.get(), 1);
    assert_eq!(first_discards.get(), 0);
    assert!(
        core.application()
            .lifecycle_window(first.application())
            .is_none()
    );
    assert!(
        core.application()
            .lifecycle()
            .window_for_platform(first.application())
            .is_none()
    );
    assert!(
        core.application()
            .lifecycle()
            .current_window_publication(retired)
            .is_none()
    );
    assert_eq!(
        core.handle_captured_window_event(first, &WindowEvent::Destroyed)
            .disposition(),
        NativeEventLoopDisposition::DestroyedAfterRelease
    );
    assert_eq!(
        core.handle_captured_window_event(first, &WindowEvent::Occluded(false))
            .disposition(),
        NativeEventLoopDisposition::RejectedStaleBinding
    );
    assert_eq!(
        core.poll_host_turn().directive(),
        NativeEventLoopDirective::WAIT
    );
    let sibling = core.handle_captured_window_event(second, &WindowEvent::RedrawRequested);
    assert_eq!(sibling.directive(), NativeEventLoopDirective::WAIT);
    assert_eq!(first_renders.get(), 2);
    assert_eq!(
        second_renders.get(),
        1,
        "retired A cannot hand a permit to B"
    );
    assert_eq!(second_presents.get(), 0);
    assert_eq!(second_target_drops.get(), 0);
    assert_eq!(second_root_drops.get(), 0);
    assert!(
        core.application()
            .lifecycle_window(second.application())
            .is_some()
    );
    assert!(!core.application().recovery_requested());

    let close = core.handle_captured_window_event(second, &WindowEvent::CloseRequested);
    assert!(!close.directive().exits());
    assert_eq!(
        core.state(second),
        Some(NativeWindowEventState::ReleasedAwaitingDestroyed)
    );
    assert_eq!(second_target_drops.get(), 1);
    assert_eq!(second_root_drops.get(), 1);
    assert_eq!(
        core.handle_captured_window_event(second, &WindowEvent::Destroyed)
            .disposition(),
        NativeEventLoopDisposition::DestroyedAfterRelease
    );
    drop(core);
    assert!(matches!(
        startup.take(),
        Some(NativeInitialWindowStartupOutcome::Completed {
            value: LifecycleInitialWindowStaticOpenOutcome::Committed { .. },
            cleanup: NativeInitialWindowCleanup::Released,
        })
    ));
    let lifecycle = startup
        .take_owner()
        .expect("same native lifecycle after both parked closes")
        .into_lifecycle()
        .unwrap_or_else(|_| panic!("both original targets released"));
    assert!(matches!(
        lifecycle.begin_final_exit().poll(),
        LifecycleFinalExitOutcome::Exited
    ));
}
