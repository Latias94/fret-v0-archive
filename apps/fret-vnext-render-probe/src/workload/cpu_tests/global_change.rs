use super::*;
use crate::global_change::Input;
use crate::report::GlobalSnapshot;
use fret_render::{RenderTargetColorSpace, SurfaceMetricsRevision};
use fret_runtime::lifecycle::{
    LifecycleApplicationStartupOutcome, LifecycleInitialApplicationResources,
};
use fret_ui::environment::THEME;

fn click(y: f32) -> [Event; 2] {
    let position = Point::new(Px(20.0), Px(y));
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
fn global_change_native_cycles_publish_actual_theme_and_resize_metrics() {
    assert!(WorkloadSignals::default().global_change.is_none());
    assert!(crate::global_change::request(0).is_err());
    let signals = Rc::new(WorkloadSignals {
        global_change: Some(Rc::default()),
        ..Default::default()
    });
    let observed = signals.global_change.as_ref().unwrap();
    let id = AppWindowId::default();
    let backend = HeadlessBackend::default();
    let backgrounds = Rc::clone(&backend.backgrounds);
    let mut port = NativeLifecyclePort::new();
    port.register_opaque(id, (), SurfaceMetrics::initial(960, 640), backend)
        .expect("register global CPU target");
    port.bind_registered_target(id)
        .expect("bind global CPU target");
    let mut bootstrap = ApplicationLifecycleBootstrap::new(port);
    let mut resources = LifecycleInitialApplicationResources::default();
    resources.push(THEME, super::super::global_change::initial_theme());
    assert!(matches!(
        bootstrap.install_application_resources_and_extensions(resources, Vec::new()),
        LifecycleApplicationStartupOutcome::Installed { change: None }
    ));
    let mut lifecycle = bootstrap
        .attach_ui()
        .unwrap_or_else(|_| panic!("attach global UI"));
    let opened = lifecycle.open_initial_window_batch(
        vec![LifecycleInitialWindowRequest::new(
            LifecycleWindowRequest::new(id, ScopeKey::from_u128(0x26_6101), "global CPU", None),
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
            let window = cx.window(0).expect("staged global Window");
            let root = cx.take_root(0).expect("staged global Workbench");
            let members = vec![InitialWindowUiBatchMember::new(
                window.platform_window(),
                Rect::new(Point::default(), Size::new(Px(960.0), Px(640.0))),
                "global-cpu",
                root,
            )];
            let (port, authorization) = cx.take_port_and_ui_authorization().unwrap();
            port.ui_mut()
                .publish_initial_window_batch(authorization, members)
                .into_lifecycle_outcome(|_| LifecyclePortError::new(0x26_6101))
        },
    );
    let window = match opened {
        LifecycleInitialWindowBatchOpenOutcome::Committed { windows } => {
            assert_eq!(windows.len(), 1);
            windows[0]
        }
        _ => panic!("global Workbench must commit"),
    };
    let mut frames = NativeLifecycleFrameDriver::default();
    assert_eq!(
        frames
            .drive_window(&mut lifecycle, window)
            .unwrap()
            .frame_sequence(),
        1
    );
    for event in click(20.0) {
        frames.enqueue_window_event(window, event);
    }
    assert_eq!(
        frames
            .drive_window(&mut lifecycle, window)
            .unwrap()
            .frame_sequence(),
        2
    );
    assert!(signals.panel_created.get());
    assert_eq!(
        observed.snapshot(),
        GlobalSnapshot {
            theme_revision: 2,
            theme_name: "probe-base".into(),
            font_size: 13.0,
            line_height: 16.0,
            foreground_srgb: 0xd7dee9,
            surface_srgb: 0x171b24,
            control_updates: 0
        }
    );
    let literal = [
        (true, 3, 1, (960, 640)),
        (true, 3, 1, (800, 560)),
        (false, 4, 2, (800, 560)),
        (false, 4, 2, (960, 640)),
        (true, 5, 3, (960, 640)),
        (true, 5, 3, (800, 560)),
        (false, 6, 4, (800, 560)),
        (false, 6, 4, (960, 640)),
    ];
    let mut metrics_revision = 1;
    for (index, &(large, revision, updates, size)) in literal.iter().enumerate() {
        let sequence = index as u64 + 1;
        let request = crate::global_change::request(sequence).unwrap();
        let expected = GlobalSnapshot {
            theme_revision: revision,
            theme_name: if large { "probe-large" } else { "probe-base" }.into(),
            font_size: if large { 19.0 } else { 13.0 },
            line_height: if large { 26.0 } else { 16.0 },
            foreground_srgb: if large { 0xf4cd82 } else { 0xd7dee9 },
            surface_srgb: if large { 0x34304b } else { 0x171b24 },
            control_updates: updates,
        };
        assert_eq!(
            request.expected, expected,
            "independent script expectation {sequence}"
        );
        assert_eq!(request.expected_size, size);
        let roots_before = signals.root_renders.get();
        let theme_change = matches!(request.input, Input::ThemeClick);
        match request.input {
            Input::ThemeClick => {
                for event in click(60.0) {
                    frames.enqueue_window_event(window, event);
                }
            }
            Input::Resize(requested) => {
                assert_eq!(requested, size);
                metrics_revision += 1;
                let metrics = SurfaceMetrics::new(
                    SurfaceMetricsRevision::new(metrics_revision).unwrap(),
                    size.0,
                    size.1,
                    1.0,
                    RenderTargetColorSpace::Srgb,
                    true,
                )
                .unwrap();
                lifecycle
                    .with_window_target(window, |_, target| {
                        target.renderer_mut().update_metrics(metrics).unwrap()
                    })
                    .unwrap();
                frames.enqueue_window_event(
                    window,
                    Event::WindowResized {
                        width: Px(size.0 as f32),
                        height: Px(size.1 as f32),
                    },
                );
            }
        }
        let frame = frames
            .drive_window(&mut lifecycle, window)
            .expect("complete global native frame");
        assert_eq!(frame.frame_sequence(), sequence + 2);
        assert!(
            frame.report().input_progress()
                && frame.report().render_progress()
                && frame.report().present_progress()
        );
        if theme_change {
            assert!(frame.report().publication_progress());
            assert_eq!(
                signals.root_renders.get(),
                roots_before + 1,
                "Theme Resource invalidates the root without mutating its Entity"
            );
        }
        assert_eq!(
            observed.snapshot(),
            expected,
            "actual authored Theme at request {sequence}"
        );
        let root_background = backgrounds.borrow().last().unwrap()[0];
        assert_eq!(
            root_background,
            fret_core::scene::PaintBindingV1::from(Color::from_srgb_hex_rgb(expected.surface_srgb))
        );
        assert_eq!(signals.local_updates.get(), 0);
        assert_eq!(signals.scene_updates.get(), 0);
        assert_eq!(frames.pending_input_count(window), 0);
        assert!(!lifecycle.recovery_requested());
    }
    assert!(matches!(
        lifecycle.close_window(window),
        LifecycleWindowCloseOutcome::Closed { .. }
    ));
    assert!(lifecycle.window_for_platform(id).is_none());
    let mut exit = lifecycle.begin_final_exit();
    assert!(matches!(exit.poll(), LifecycleFinalExitOutcome::Exited));
}
