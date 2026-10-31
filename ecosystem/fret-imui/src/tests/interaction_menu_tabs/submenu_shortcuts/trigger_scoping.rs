use super::*;

#[test]
fn default_submenu_arrow_open_focuses_first_enabled_child_after_timer() {
    let window = AppWindowId::default();
    let bounds = Rect::new(Point::default(), Size::new(Px(420.0), Px(220.0)));
    let mut ui = UiTree::new();
    ui.set_window(window);
    let mut app = Application::new();
    app.set_global(PlatformCapabilities::default());
    let mut services = FakeTextService::default();
    let render = |cx: &mut ElementContext<'_>| {
        crate::imui_raw(cx, |ui| {
            ui.menu_bar_with_options(Default::default(), |ui| {
                ui.begin_menu_with_options(
                    "file",
                    "File",
                    fret_ui_kit::imui::BeginMenuOptions {
                        test_id: Some(Arc::from("submenu-keyboard.file")),
                        ..Default::default()
                    },
                    |ui| {
                        ui.begin_submenu_with_options(
                            "recent",
                            "Recent",
                            fret_ui_kit::imui::BeginSubmenuOptions {
                                test_id: Some(Arc::from("submenu-keyboard.recent")),
                                ..Default::default()
                            },
                            |ui| {
                                for (label, enabled, test_id) in [
                                    ("Disabled", false, "submenu-keyboard.disabled"),
                                    ("Project", true, "submenu-keyboard.project"),
                                ] {
                                    ui.menu_item_with_options(
                                        label,
                                        MenuItemOptions {
                                            enabled,
                                            test_id: Some(Arc::from(test_id)),
                                            ..Default::default()
                                        },
                                    );
                                }
                            },
                        );
                    },
                );
            });
        })
    };
    run_frame(
        &mut ui,
        &mut app,
        &mut services,
        window,
        bounds,
        "submenu-keyboard",
        render,
    );
    let file = point_for_test_id(
        &mut ui,
        &mut app,
        &mut services,
        bounds,
        "submenu-keyboard.file",
    );
    click_at(&mut ui, &mut app, &mut services, file);
    advance_and_run_frame(
        &mut ui,
        &mut app,
        &mut services,
        window,
        bounds,
        "submenu-keyboard",
        &render,
    );
    focus_test_id(
        &mut ui,
        &mut app,
        &mut services,
        bounds,
        "submenu-keyboard.recent",
    );
    key_down(
        &mut ui,
        &mut app,
        &mut services,
        KeyCode::ArrowRight,
        Modifiers::default(),
    );
    advance_and_run_frame(
        &mut ui,
        &mut app,
        &mut services,
        window,
        bounds,
        "submenu-keyboard",
        &render,
    );
    let child = node_for_test_id(
        &mut ui,
        &mut app,
        &mut services,
        bounds,
        "submenu-keyboard.project",
    );
    let disabled = node_for_test_id(
        &mut ui,
        &mut app,
        &mut services,
        bounds,
        "submenu-keyboard.disabled",
    );
    assert!(dispatch_all_timers(&mut ui, &mut app, &mut services) > 0);
    for _ in 0..3 {
        advance_and_run_frame(
            &mut ui,
            &mut app,
            &mut services,
            window,
            bounds,
            "submenu-keyboard",
            &render,
        );
        assert_eq!(ui.focus(), Some(child));
        assert_ne!(ui.focus(), Some(disabled));
    }
}

#[test]
fn begin_submenu_activate_shortcut_is_scoped_to_focused_trigger() {
    let window = AppWindowId::default();
    let bounds = Rect::new(
        Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(420.0), Px(220.0)),
    );

    let mut ui = UiTree::new();
    ui.set_window(window);

    let mut app = Application::new();
    app.set_global(PlatformCapabilities::default());
    let mut services = FakeTextService::default();

    let shortcut = ctrl_shortcut(KeyCode::KeyK);

    let render = |cx: &mut ElementContext<'_>| {
        crate::imui_raw(cx, |ui| {
            ui.menu_bar_with_options(
                fret_ui_kit::imui::MenuBarOptions {
                    test_id: Some(Arc::from("imui-begin-submenu-shortcut.root")),
                    ..Default::default()
                },
                |ui| {
                    let _ = ui.begin_menu_with_options(
                        "file",
                        "File",
                        fret_ui_kit::imui::BeginMenuOptions {
                            test_id: Some(Arc::from("imui-begin-submenu-shortcut.file")),
                            ..Default::default()
                        },
                        |ui| {
                            let _ = ui.begin_submenu_with_options(
                                "recent",
                                "Recent",
                                fret_ui_kit::imui::BeginSubmenuOptions {
                                    test_id: Some(Arc::from(
                                        "imui-begin-submenu-shortcut.file.recent",
                                    )),
                                    activate_shortcut: Some(shortcut),
                                    ..Default::default()
                                },
                                |ui| {
                                    let _ = ui.menu_item_with_options(
                                        "Alpha",
                                        MenuItemOptions {
                                            test_id: Some(Arc::from(
                                                "imui-begin-submenu-shortcut.file.recent.alpha",
                                            )),
                                            ..Default::default()
                                        },
                                    );
                                },
                            );
                            let _ = ui.begin_submenu_with_options(
                                "history",
                                "History",
                                fret_ui_kit::imui::BeginSubmenuOptions {
                                    test_id: Some(Arc::from(
                                        "imui-begin-submenu-shortcut.file.history",
                                    )),
                                    ..Default::default()
                                },
                                |ui| {
                                    let _ = ui.menu_item_with_options(
                                        "Yesterday",
                                        MenuItemOptions {
                                            test_id: Some(Arc::from(
                                                "imui-begin-submenu-shortcut.file.history.yesterday",
                                            )),
                                            ..Default::default()
                                        },
                                    );
                                },
                            );
                        },
                    );
                },
            );
        })
    };

    let _root = run_frame(
        &mut ui,
        &mut app,
        &mut services,
        window,
        bounds,
        "imui-begin-submenu-shortcut",
        render,
    );

    let file_trigger = point_for_test_id(
        &mut ui,
        &mut app,
        &mut services,
        bounds,
        "imui-begin-submenu-shortcut.file",
    );
    click_at(&mut ui, &mut app, &mut services, file_trigger);

    advance_app_frame(&mut app);
    let _root = run_frame(
        &mut ui,
        &mut app,
        &mut services,
        window,
        bounds,
        "imui-begin-submenu-shortcut",
        render,
    );
    assert!(has_test_id(
        &mut ui,
        &mut app,
        &mut services,
        bounds,
        "imui-begin-submenu-shortcut.file.recent",
    ));
    assert!(has_test_id(
        &mut ui,
        &mut app,
        &mut services,
        bounds,
        "imui-begin-submenu-shortcut.file.history",
    ));

    let _history_node = focus_test_id(
        &mut ui,
        &mut app,
        &mut services,
        bounds,
        "imui-begin-submenu-shortcut.file.history",
    );

    key_down_ctrl(&mut ui, &mut app, &mut services, KeyCode::KeyK);

    let _root = advance_and_run_frame(
        &mut ui,
        &mut app,
        &mut services,
        window,
        bounds,
        "imui-begin-submenu-shortcut",
        &render,
    );
    assert!(!has_test_id(
        &mut ui,
        &mut app,
        &mut services,
        bounds,
        "imui-begin-submenu-shortcut.file.recent.alpha",
    ));
    assert!(!has_test_id(
        &mut ui,
        &mut app,
        &mut services,
        bounds,
        "imui-begin-submenu-shortcut.file.history.yesterday",
    ));

    let _recent_node = focus_test_id(
        &mut ui,
        &mut app,
        &mut services,
        bounds,
        "imui-begin-submenu-shortcut.file.recent",
    );

    key_down_ctrl(&mut ui, &mut app, &mut services, KeyCode::KeyK);

    let _root = advance_and_run_frame(
        &mut ui,
        &mut app,
        &mut services,
        window,
        bounds,
        "imui-begin-submenu-shortcut",
        &render,
    );
    assert!(has_test_id(
        &mut ui,
        &mut app,
        &mut services,
        bounds,
        "imui-begin-submenu-shortcut.file.recent.alpha",
    ));
    assert!(!has_test_id(
        &mut ui,
        &mut app,
        &mut services,
        bounds,
        "imui-begin-submenu-shortcut.file.history.yesterday",
    ));
}
