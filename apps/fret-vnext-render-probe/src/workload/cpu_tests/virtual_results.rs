use super::*;

fn setup_click() -> [Event; 2] {
    let position = Point::new(Px(20.0), Px(20.0));
    [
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

#[test]
fn virtual_results_native_cycles_bound_authored_rows_at_three_logical_scales() {
    assert!(WorkloadSignals::default().virtual_results.is_none());
    for logical_rows in [100, 1000, 10000] {
        run(logical_rows);
    }
}

fn run(logical_rows: usize) {
    let virtual_signals = Rc::new(super::super::virtual_results::Signals::new(logical_rows));
    let signals = Rc::new(WorkloadSignals {
        virtual_results: Some(Rc::clone(&virtual_signals)),
        ..Default::default()
    });
    let id = AppWindowId::default();
    let mut port = NativeLifecyclePort::new();
    port.register_opaque(
        id,
        (),
        SurfaceMetrics::initial(960, 640),
        HeadlessBackend::default(),
    )
    .expect("register virtual CPU target");
    port.bind_registered_target(id)
        .expect("bind virtual CPU target");
    let mut lifecycle = ApplicationLifecycleBootstrap::new(port)
        .attach_ui()
        .unwrap_or_else(|_| panic!("attach virtual UI"));
    let opened = lifecycle.open_initial_window_batch(
        vec![LifecycleInitialWindowRequest::new(
            LifecycleWindowRequest::new(
                id,
                ScopeKey::from_u128(0x26_7101),
                "virtual-results CPU",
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
            let window = cx.window(0).expect("staged virtual Window");
            let root = cx.take_root(0).expect("staged virtual Workbench");
            let members = vec![InitialWindowUiBatchMember::new(
                window.platform_window(),
                Rect::new(Point::default(), Size::new(Px(960.0), Px(640.0))),
                "virtual-cpu",
                root,
            )];
            let (port, authorization) = cx.take_port_and_ui_authorization().unwrap();
            port.ui_mut()
                .publish_initial_window_batch(authorization, members)
                .into_lifecycle_outcome(|_| LifecyclePortError::new(0x26_7101))
        },
    );
    let window = match opened {
        LifecycleInitialWindowBatchOpenOutcome::Committed { windows } => {
            assert_eq!(windows.len(), 1);
            windows[0]
        }
        _ => panic!("virtual Workbench must commit"),
    };
    let mut frames = NativeLifecycleFrameDriver::default();
    frames.set_frame_timings_enabled(true);
    assert_eq!(
        frames
            .drive_window(&mut lifecycle, window)
            .unwrap()
            .frame_sequence(),
        1
    );
    for event in setup_click() {
        frames.enqueue_window_event(window, event);
    }
    let mut setup_sequence = frames
        .drive_window(&mut lifecycle, window)
        .expect("create local/virtual panel")
        .frame_sequence();
    assert_eq!(setup_sequence, 2);
    assert!(signals.panel_created.get());
    for redraw in 0..=16 {
        let snapshot = virtual_signals.snapshot(signals.local_updates.get());
        eprintln!(
            "virtual CPU initial N={logical_rows} frame={setup_sequence} redraw={redraw}: {snapshot:?}"
        );
        if snapshot.ready_at_start() {
            break;
        }
        assert!(
            redraw < 16,
            "initial virtual range must converge with every setup frame retained"
        );
        setup_sequence = frames
            .drive_window(&mut lifecycle, window)
            .expect("initial range catch-up")
            .frame_sequence();
    }
    let initial = virtual_signals.snapshot(0);
    initial
        .validate(logical_rows, 0.0, 0)
        .expect("ready fixed visible range");
    let roots_before = signals.root_renders.get();
    let offsets = [
        220.0,
        220.0,
        logical_rows as f32 * 22.0 - 440.0,
        logical_rows as f32 * 22.0 - 660.0,
        0.0,
        220.0,
        220.0,
        0.0,
    ];
    let panel_deltas = [0, 1, 1, 1, 1, 1, 2, 2];
    let mut largest_mounted = 0;
    let mut observed_frames = Vec::new();
    for sequence in 1..=16 {
        let request = crate::virtual_results::request(sequence, logical_rows).unwrap();
        let index = (sequence - 1) as usize % 8;
        let expected_panel = ((sequence - 1) / 8) * 2 + panel_deltas[index];
        assert_eq!(request.expected_offset_y, offsets[index]);
        assert_eq!(request.expected_panel_updates, expected_panel);
        let row_calls_before = virtual_signals.row_builds_total.get();
        for event in request.events {
            frames.enqueue_window_event(window, event);
        }
        let outcome = frames
            .drive_window(&mut lifecycle, window)
            .expect("virtual requested lifecycle frame");
        assert_eq!(outcome.frame_sequence(), setup_sequence + sequence);
        assert!(
            outcome.report().input_progress()
                && outcome.report().render_progress()
                && outcome.report().present_progress()
        );
        let snapshot = virtual_signals.snapshot(signals.local_updates.get());
        snapshot
            .validate(logical_rows, offsets[index], expected_panel)
            .unwrap_or_else(|error| {
                panic!(
                    "N={logical_rows} request{sequence} {} frame{}: {error:#}; actual={snapshot:?}",
                    request.step,
                    outcome.frame_sequence()
                )
            });
        assert_eq!(signals.scene_updates.get(), 0);
        assert_eq!(frames.pending_input_count(window), 0);
        assert!(!lifecycle.recovery_requested());
        let costs = frames
            .last_ui_frame_costs()
            .expect("actual virtual owner frame costs");
        assert_eq!(costs.frame_sequence, outcome.frame_sequence());
        assert!(
            costs.mounted_frame_elements < 200,
            "bounded actual mounted records independent of logical scale: {costs:?}"
        );
        largest_mounted = largest_mounted.max(costs.mounted_frame_elements);
        observed_frames.push(serde_json::json!({ "request":sequence,"step":request.step,"actual_frame":outcome.frame_sequence(),"snapshot":snapshot,"row_calls_this_turn":virtual_signals.row_builds_total.get()-row_calls_before,"root_renders":signals.root_renders.get(),"virtual_renders":virtual_signals.renders.get(),"owner_work":crate::report::UiWork::from(costs) }));
    }
    assert_eq!(signals.local_updates.get(), 4);
    assert!(signals.root_renders.get() >= roots_before);
    assert!(matches!(
        lifecycle.close_window(window),
        LifecycleWindowCloseOutcome::Closed { .. }
    ));
    assert!(lifecycle.window_for_platform(id).is_none());
    let mut exit = lifecycle.begin_final_exit();
    assert!(matches!(exit.poll(), LifecycleFinalExitOutcome::Exited));
    println!(
        "{}",
        serde_json::json!({"kind":"virtual-results-injected","logical_rows":logical_rows,"fixed_visible_rows":20,"setup_frames":setup_sequence,"requested_frames":16,"largest_mounted_records":largest_mounted,"total_row_builder_calls":virtual_signals.row_builds_total.get(),"frames":observed_frames,"actual_gpu":false,"performance_verdict":false,"closed":true,"final_exited":true})
    );
}
