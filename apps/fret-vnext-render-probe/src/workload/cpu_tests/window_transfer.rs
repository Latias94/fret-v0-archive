use super::*;
use crate::workload::window_transfer as fixture;
use fret_runtime::lifecycle::{
    ApplicationLifecycle, LifecycleApplicationStartupOutcome, LifecycleWindowEventOutcome,
    LifecycleWindowId,
};
use slotmap::KeyData;

type Lifecycle = ApplicationLifecycle<NativeLifecyclePort<HeadlessBackend>>;

fn drive(
    lifecycle: &mut Lifecycle,
    frames: &mut NativeLifecycleFrameDriver,
    window: LifecycleWindowId,
    side: usize,
    signals: &fixture::Signals,
    sequence: &mut u64,
    input: bool,
) {
    let outcome = frames
        .drive_window(lifecycle, window)
        .expect("real lifecycle transfer frame");
    *sequence += 1;
    assert_eq!(outcome.frame_sequence(), *sequence);
    assert_eq!(outcome.report().input_progress(), input);
    assert!(outcome.report().render_progress() && outcome.report().present_progress());
    assert!(!outcome.needs_redraw() && !outcome.needs_poll());
    assert_eq!(outcome.dropped_stale_completions(), 0);
    assert_eq!(frames.pending_input_count(window), 0);
    assert!(!lifecycle.recovery_requested());
    let costs = frames
        .last_ui_frame_costs()
        .expect("enabled actual owner work");
    assert_eq!(costs.frame_sequence, *sequence);
    println!(
        "{}",
        serde_json::json!({"kind":"window-transfer-injected-frame","global_frame":sequence,"side":side,"views":[signals.snapshot(0),signals.snapshot(1)],"owner_work":UiWork::from(costs),"actual_gpu":false,"performance_verdict":false})
    );
}

fn click(frames: &mut NativeLifecycleFrameDriver, window: LifecycleWindowId, x: f32, y: f32) {
    for event in fixture::click(x, y) {
        frames.enqueue_window_event(window, event);
    }
}

#[test]
fn window_transfer_preserves_one_entity_rebinds_window_resources_and_survives_sibling_close() {
    let signals = Rc::new(fixture::Signals::default());
    let ids = [31u64, 32].map(|n| AppWindowId::from(KeyData::from_ffi((1 << 32) | n)));
    let mut port = NativeLifecyclePort::new();
    port.register_opaque(
        ids[0],
        (),
        SurfaceMetrics::initial(320, 240),
        HeadlessBackend::default(),
    )
    .unwrap_or_else(|_| panic!("register first CPU target"));
    port.bind_registered_target(ids[0])
        .unwrap_or_else(|_| panic!("bind first CPU target"));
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
    let mut frames = NativeLifecycleFrameDriver::default();
    frames.set_frame_timings_enabled(true);
    let mut sequence = 0;
    drive(
        &mut lifecycle,
        &mut frames,
        a,
        0,
        &signals,
        &mut sequence,
        false,
    );
    assert!(!signals.snapshot(0).initialized);
    click(&mut frames, a, 20.0, 60.0);
    drive(
        &mut lifecycle,
        &mut frames,
        a,
        0,
        &signals,
        &mut sequence,
        true,
    );
    let child = signals
        .child_id
        .get()
        .expect("ordinary setup creates one child");
    assert!(signals.snapshot(0).movable_present);
    assert_eq!(
        signals.snapshot(0).last_authored_movable_scope,
        Some(fixture::ScopeStamp { side: 0, value: 11 })
    );
    let a_publication = lifecycle.current_window_publication(a);
    let a_renders = signals.snapshot(0).root_renders;

    // The second target/Window does not exist until after A has rendered and handled input.
    lifecycle
        .with_window_target_install(ids[1], |port| {
            port.register_opaque(
                ids[1],
                (),
                SurfaceMetrics::initial(320, 240),
                HeadlessBackend::default(),
            )
            .unwrap_or_else(|_| panic!("register dynamic CPU target"));
            port.bind_registered_target(ids[1])
                .unwrap_or_else(|_| panic!("bind dynamic CPU target"));
        })
        .expect("install second target only while its platform Window is unopened");
    let b = fixture::open(&mut lifecycle, ids[1], 1, Rc::clone(&signals));
    assert_ne!(a.scope(), b.scope());
    assert_eq!(lifecycle.current_window_publication(a), a_publication);
    assert_eq!(signals.snapshot(0).root_renders, a_renders);
    drive(
        &mut lifecycle,
        &mut frames,
        b,
        1,
        &signals,
        &mut sequence,
        false,
    );
    assert!(!signals.snapshot(1).initialized && !signals.snapshot(1).movable_present);
    click(&mut frames, b, 20.0, 60.0);
    drive(
        &mut lifecycle,
        &mut frames,
        b,
        1,
        &signals,
        &mut sequence,
        true,
    );
    assert_eq!(sequence, 4);
    assert_eq!(signals.child_id.get(), Some(child));

    let windows = [a, b];
    let mut local = [0u64; 2];
    let mut scopes = [11u64, 22];
    let mut count = 0;
    let mut location = 0;
    let mut moves = 0;
    for cycle in 0..2 {
        for step in 0..8 {
            let (target, x, y) = match step {
                0 => {
                    count += 1;
                    (0, 20.0, 140.0)
                }
                1 => {
                    local[0] += 1;
                    (0, 20.0, 100.0)
                }
                2 => {
                    location = 1;
                    moves += 1;
                    (0, 20.0, 60.0)
                }
                3 => (0, 20.0, 140.0),
                4 => {
                    count += 1;
                    (1, 20.0, 140.0)
                }
                5 => {
                    scopes[0] += 1;
                    (0, 180.0, 60.0)
                }
                6 => {
                    local[1] += 1;
                    (1, 20.0, 100.0)
                }
                7 => {
                    location = 0;
                    moves += 1;
                    (1, 20.0, 60.0)
                }
                _ => unreachable!(),
            };
            click(&mut frames, windows[target], x, y);
            for side in [target, 1 - target] {
                drive(
                    &mut lifecycle,
                    &mut frames,
                    windows[side],
                    side,
                    &signals,
                    &mut sequence,
                    side == target,
                );
            }
            assert_eq!(signals.child_id.get(), Some(child));
            assert_eq!(signals.child_count.get(), count, "cycle{cycle} step{step}");
            assert_eq!(signals.child_drops.get(), 0);
            if step == 0 || step == 4 {
                assert_eq!(
                    signals.last_child_action_scope.get(),
                    Some(fixture::ScopeStamp {
                        side: target,
                        value: scopes[target]
                    }),
                    "the actual activation handler must resolve its current Window Resource",
                );
            }
            for side in 0..2 {
                let actual = signals.snapshot(side);
                assert!(actual.initialized);
                assert_eq!(
                    actual.movable_present,
                    side == location,
                    "cycle{cycle} step{step} side{side}: {actual:?}"
                );
                assert_eq!(actual.local_count, local[side]);
                assert_eq!(
                    actual.local_scope,
                    Some(fixture::ScopeStamp {
                        side,
                        value: scopes[side]
                    })
                );
                assert_eq!(actual.move_revision, moves);
                if side == location {
                    assert_eq!(
                        actual.last_authored_movable_scope,
                        Some(fixture::ScopeStamp {
                            side,
                            value: scopes[side]
                        })
                    );
                }
            }
        }
    }
    assert_eq!(sequence, 36);
    assert_eq!(signals.child_count.get(), 4);
    assert!(matches!(
        lifecycle.close_window(b),
        LifecycleWindowCloseOutcome::Closed { .. }
    ));
    assert!(lifecycle.window_for_platform(ids[1]).is_none());
    assert_eq!(signals.local_drops[1].get(), 1);
    assert_eq!(signals.local_drops[0].get(), 0);
    assert_eq!(signals.child_drops.get(), 0);
    assert!(matches!(
        lifecycle.dispatch_window_event(b, &fixture::click(20.0, 140.0)[0]),
        LifecycleWindowEventOutcome::Rejected
    ));
    assert!(!lifecycle.recovery_requested());
    click(&mut frames, a, 20.0, 140.0);
    drive(
        &mut lifecycle,
        &mut frames,
        a,
        0,
        &signals,
        &mut sequence,
        true,
    );
    assert_eq!(sequence, 37);
    assert_eq!(signals.child_count.get(), 5);
    assert_eq!(
        signals.last_child_action_scope.get(),
        Some(fixture::ScopeStamp { side: 0, value: 13 })
    );
    assert_eq!(signals.child_id.get(), Some(child));
    assert!(matches!(
        lifecycle.close_window(a),
        LifecycleWindowCloseOutcome::Closed { .. }
    ));
    assert_eq!(signals.local_drops[0].get(), 1);
    let mut exit = lifecycle.begin_final_exit();
    assert!(matches!(exit.poll(), LifecycleFinalExitOutcome::Exited));
    drop(exit);
    assert_eq!(signals.child_drops.get(), 1);
    println!(
        "{}",
        serde_json::json!({"kind":"window-transfer-injected-accounting","global_ui_frames":sequence,"logical_requests":16,"frames_per_request":2,"setup_frames":4,"post_close_frames":1,"child_state_preserved":true,"local_drops":[signals.local_drops[0].get(),signals.local_drops[1].get()],"child_drops":signals.child_drops.get(),"final_exited":true,"actual_gpu":false,"performance_verdict":false})
    );
}
