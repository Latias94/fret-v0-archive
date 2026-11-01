use super::*;
use crate::report::{OverlayDismissal, OverlaySnapshot};

#[test]
fn nested_overlay_native_cycles_restore_focus_and_block_obscured_controls() {
    assert!(WorkloadSignals::default().nested_overlay.is_none());
    assert!(crate::overlay::request(0).is_err());
    let signals = Rc::new(WorkloadSignals {
        nested_overlay: Some(Rc::default()),
        ..Default::default()
    });
    let id = AppWindowId::default();
    let mut port = NativeLifecyclePort::new();
    port.register_opaque(
        id,
        (),
        SurfaceMetrics::initial(320, 240),
        HeadlessBackend::default(),
    )
    .expect("register nested overlay CPU target");
    port.bind_registered_target(id)
        .expect("bind nested overlay CPU target");
    let mut lifecycle = ApplicationLifecycleBootstrap::new(port)
        .attach_ui()
        .unwrap_or_else(|_| panic!("attach nested overlay UI"));
    let opened = lifecycle.open_initial_window_batch(
        vec![LifecycleInitialWindowRequest::new(
            LifecycleWindowRequest::new(
                id,
                ScopeKey::from_u128(0x26_0e01),
                "nested overlay CPU",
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
            let window = cx.window(0).expect("staged nested overlay Window");
            let root = cx.take_root(0).expect("staged Workbench");
            let members = vec![InitialWindowUiBatchMember::new(
                window.platform_window(),
                Rect::new(Point::default(), Size::new(Px(320.0), Px(240.0))),
                "nested-overlay-cpu",
                root,
            )];
            let (port, authorization) = cx.take_port_and_ui_authorization().unwrap();
            port.ui_mut()
                .publish_initial_window_batch(authorization, members)
                .into_lifecycle_outcome(|_| LifecyclePortError::new(0x26_0e01))
        },
    );
    let window = match opened {
        LifecycleInitialWindowBatchOpenOutcome::Committed { windows } => {
            assert_eq!(windows.len(), 1);
            windows[0]
        }
        _ => panic!("nested overlay Workbench must commit"),
    };
    let mut frames = NativeLifecycleFrameDriver::default();
    let initial = frames
        .drive_window(&mut lifecycle, window)
        .expect("initial layout");
    assert_eq!(initial.frame_sequence(), 1);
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
    let setup = frames
        .drive_window(&mut lifecycle, window)
        .expect("create LocalPanel");
    assert_eq!(setup.frame_sequence(), 2);
    assert!(signals.panel_created.get());
    // Literal state deltas are independent of both the script oracle and the View handlers.
    // Columns: parent/child open, actions, dismissals and explicit closes for each level.
    let states = [
        (true, false, 0, 0, 0, 0, 0, 0),
        (true, false, 1, 0, 0, 0, 0, 0),
        (true, true, 1, 0, 0, 0, 0, 0),
        (true, true, 1, 1, 0, 0, 0, 0),
        (true, false, 1, 1, 0, 1, 0, 0),
        (true, true, 1, 1, 0, 1, 0, 0),
        (true, false, 1, 1, 0, 2, 0, 0),
        (true, true, 1, 1, 0, 2, 0, 0),
        (true, false, 1, 1, 0, 2, 0, 1),
        (true, true, 1, 1, 0, 2, 0, 1),
        (true, false, 1, 1, 0, 3, 0, 1),
        (false, false, 1, 1, 1, 3, 0, 1),
        (true, false, 1, 1, 1, 3, 0, 1),
        (false, false, 1, 1, 2, 3, 0, 1),
        (true, false, 1, 1, 2, 3, 0, 1),
        (false, false, 1, 1, 2, 3, 1, 1),
    ];
    use OverlayDismissal::{Escape, OutsidePress};
    let parent_reasons = [
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        Some(Escape),
        Some(Escape),
        Some(OutsidePress),
        Some(OutsidePress),
        Some(OutsidePress),
    ];
    let child_reasons = [
        None,
        None,
        None,
        None,
        Some(Escape),
        Some(Escape),
        Some(OutsidePress),
        Some(OutsidePress),
        Some(OutsidePress),
        Some(OutsidePress),
        Some(Escape),
        Some(Escape),
        Some(Escape),
        Some(Escape),
        Some(Escape),
        Some(Escape),
    ];
    for cycle in 0..2 {
        for (index, &(parent_open, child_open, pa, ca, pd, cd, pc, cc)) in states.iter().enumerate()
        {
            let sequence = cycle * 16 + index as u64 + 1;
            let request = crate::overlay::request(sequence).expect("valid overlay request");
            let expected = OverlaySnapshot {
                parent_open,
                child_open,
                parent_actions: cycle + pa,
                child_actions: cycle + ca,
                parent_dismissals: cycle * 2 + pd,
                child_dismissals: cycle * 3 + cd,
                parent_closes: cycle + pc,
                child_closes: cycle + cc,
                parent_last_dismissal: parent_reasons[index]
                    .or((cycle > 0).then_some(OutsidePress)),
                child_last_dismissal: child_reasons[index].or((cycle > 0).then_some(Escape)),
            };
            assert_eq!(
                request.expected, expected,
                "independent script check {sequence}"
            );
            for event in request.events {
                frames.enqueue_window_event(window, event);
            }
            let frame = frames
                .drive_window(&mut lifecycle, window)
                .expect("complete overlay request");
            assert_eq!(frame.frame_sequence(), sequence + 2);
            assert!(
                frame.report().input_progress() && frame.report().publication_progress(),
                "request {sequence}: {} input={} publication={} observed={:?} expected={expected:?}",
                request.step,
                frame.report().input_progress(),
                frame.report().publication_progress(),
                *signals.nested_overlay.as_ref().unwrap().borrow()
            );
            assert!(frame.report().render_progress() && frame.report().present_progress());
            assert_eq!(
                *signals.nested_overlay.as_ref().unwrap().borrow(),
                expected,
                "request {sequence}: {}",
                request.step
            );
            assert_eq!(signals.local_updates.get(), 0);
            assert_eq!(signals.scene_updates.get(), 0);
            assert_eq!(frames.pending_input_count(window), 0);
            assert!(!lifecycle.recovery_requested());
        }
    }
    assert!(matches!(
        lifecycle.close_window(window),
        LifecycleWindowCloseOutcome::Closed { .. }
    ));
    assert!(lifecycle.window_for_platform(id).is_none());
    let mut exit = lifecycle.begin_final_exit();
    let mut exited = false;
    for _ in 0..32 {
        match exit.poll() {
            LifecycleFinalExitOutcome::Exited => {
                exited = true;
                break;
            }
            LifecycleFinalExitOutcome::Pending { .. } => {}
            _ => panic!("nested overlay final exit must finish"),
        }
    }
    assert!(exited);
}
