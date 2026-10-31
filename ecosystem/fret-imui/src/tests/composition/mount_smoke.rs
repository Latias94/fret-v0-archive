use super::*;

#[test]
fn ui_writer_imui_facade_ext_compiles() {
    let window = AppWindowId::default();
    let bounds = Rect::new(
        Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(240.0), Px(120.0)),
    );

    let mut ui = UiTree::new();
    ui.set_window(window);

    let mut app = Application::new();
    app.set_global(PlatformCapabilities::default());
    let mut services = FakeTextService::default();

    let root = run_frame(
        &mut ui,
        &mut app,
        &mut services,
        window,
        bounds,
        "imui-ui-writer-facade-ext",
        |cx| {
            crate::imui_raw(cx, |ui| {
                ui_writer_imui_facade_ext_smoke(ui);
            })
        },
    );

    assert_eq!(ui.children(root).len(), 3);
}

#[test]
fn ui_kit_builder_can_be_rendered_from_imui() {
    let window = AppWindowId::default();
    let bounds = Rect::new(
        Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(240.0), Px(120.0)),
    );

    let mut ui = UiTree::new();
    ui.set_window(window);

    let mut app = Application::new();
    app.set_global(PlatformCapabilities::default());
    let mut services = FakeTextService::default();

    let root = run_frame(
        &mut ui,
        &mut app,
        &mut services,
        window,
        bounds,
        "imui-ui-kit-bridge",
        |cx| {
            crate::imui_raw(cx, |ui| {
                use fret_ui_kit::imui::UiWriterUiKitExt as _;

                let builder = fret_ui_kit::ui::text("Hello").text_sm();
                ui.add_ui(builder);
            })
        },
    );

    assert_eq!(ui.children(root).len(), 1);
}

#[test]
fn imui_default_mounts_with_stacked_host() {
    let window = AppWindowId::default();
    let bounds = Rect::new(
        Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(240.0), Px(120.0)),
    );

    let mut ui = UiTree::new();
    ui.set_window(window);

    let mut app = Application::new();
    app.set_global(PlatformCapabilities::default());
    let mut services = FakeTextService::default();

    let root = run_frame(
        &mut ui,
        &mut app,
        &mut services,
        window,
        bounds,
        "imui-default-stacked-host",
        |cx| {
            crate::imui(cx, |ui| {
                ui.menu_item_with_options(
                    "First",
                    MenuItemOptions {
                        test_id: Some(Arc::from("imui-default.first")),
                        ..Default::default()
                    },
                );
                ui.menu_item_with_options(
                    "Second",
                    MenuItemOptions {
                        test_id: Some(Arc::from("imui-default.second")),
                        ..Default::default()
                    },
                );
            })
        },
    );

    assert_eq!(ui.children(root).len(), 1);

    let host = ui.children(root)[0];
    assert_eq!(ui.children(host).len(), 2);

    let host_bounds = ui.debug_node_bounds(host).expect("host bounds");
    assert_eq!(host_bounds.size.width, bounds.size.width);
    assert_eq!(host_bounds.size.height, bounds.size.height);

    let first = point_for_test_id(
        &mut ui,
        &mut app,
        &mut services,
        bounds,
        "imui-default.first",
    );
    let second = point_for_test_id(
        &mut ui,
        &mut app,
        &mut services,
        bounds,
        "imui-default.second",
    );
    assert!(second.y.0 > first.y.0);
}

#[test]
fn imui_default_mount_paints_text_on_top_of_control_chrome() {
    let window = AppWindowId::default();
    let bounds = Rect::new(
        Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(240.0), Px(120.0)),
    );

    let mut ui = UiTree::new();
    ui.set_window(window);

    let mut app = Application::new();
    app.set_global(PlatformCapabilities::default());
    let mut services = FakeTextService::default();

    let _root = run_frame(
        &mut ui,
        &mut app,
        &mut services,
        window,
        bounds,
        "imui-default-text-paint-order",
        |cx| {
            crate::imui(cx, |ui| {
                ui.text("Count: 0");
                ui.button("Increment");
            })
        },
    );

    services.prepared.clear();
    let mut scene = fret_core::Scene::default();
    ui.paint_all(&mut app, &mut services, bounds, &mut scene, 1.0);

    let ops = scene.ops();
    let text_count = ops
        .iter()
        .filter(|op| matches!(op, fret_core::SceneOp::Text { .. }))
        .count();
    assert!(
        text_count >= 2,
        "expected IMUI text and button label text to paint, got scene ops: {ops:?}"
    );

    let first_chrome = ops
        .iter()
        .position(|op| matches!(op, fret_core::SceneOp::Quad { .. }))
        .expect("expected button chrome quad to paint");
    assert!(
        ops.iter()
            .skip(first_chrome + 1)
            .any(|op| matches!(op, fret_core::SceneOp::Text { .. })),
        "expected button label text to paint after control chrome, got scene ops: {ops:?}"
    );
}

#[test]
fn imui_default_mount_button_checkbox_publish_readouts_and_feedback() {
    use fret_ui::Invalidation;

    let window = AppWindowId::default();
    let bounds = Rect::new(
        Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(520.0), Px(240.0)),
    );
    let mut ui = UiTree::new();
    ui.set_window(window);
    let mut app = Application::new();
    app.set_global(PlatformCapabilities::default());
    let mut services = FakeTextService::default();
    let count_model = app.models_mut().insert(0_u32);
    let enabled_model = app.models_mut().insert(false);
    let root_name = "imui-hello-owner-composition";

    // Preserve the lesson's mixed emission and response timing using existing owner Models.
    let render = |cx: &mut ElementContext<'_>| {
        let count = cx
            .get_model_copied(&count_model, Invalidation::Layout)
            .unwrap();
        let enabled = cx
            .get_model_copied(&enabled_model, Invalidation::Paint)
            .unwrap();
        crate::imui_in(cx, |ui| {
            ui.mount(|cx| vec![cx.text(format!("Count: {count}")).test_id("hello.count")]);
            if ui.button("Increment").clicked() {
                ui.cx_mut()
                    .app
                    .models_mut()
                    .update(&count_model, |count| *count += 1)
                    .unwrap();
            }
            ui.separator();
            ui.mount(|cx| {
                vec![
                    cx.text(format!("Enabled: {enabled}"))
                        .test_id("hello.enabled"),
                ]
            });
            if ui.checkbox_model("Enabled", &enabled_model).changed() {
                let enabled = ui
                    .cx_mut()
                    .get_model_copied(&enabled_model, Invalidation::Paint)
                    .unwrap();
                ui.text(format!("Toggled to: {enabled}"));
            }
        })
    };
    let check = |ui: &mut UiTree,
                 app: &mut Application,
                 services: &mut FakeTextService,
                 count: u32,
                 enabled: bool,
                 feedback: bool| {
        ui.request_semantics_snapshot();
        ui.layout_all(app, services, bounds, 1.0);
        assert_eq!(app.models().get_copied(&count_model), Some(count));
        assert_eq!(app.models().get_copied(&enabled_model), Some(enabled));
        let snapshot = ui.semantics_snapshot().expect("composed hello semantics");
        for (id, expected) in [
            ("hello.count", format!("Count: {count}")),
            ("hello.enabled", format!("Enabled: {enabled}")),
        ] {
            let nodes: Vec<_> = snapshot
                .nodes
                .iter()
                .filter(|node| node.test_id.as_deref() == Some(id))
                .collect();
            assert_eq!(nodes.len(), 1, "one current readout for {id}");
            assert_eq!(nodes[0].role, SemanticsRole::Text);
            assert_eq!(nodes[0].label.as_deref(), Some(expected.as_str()));
            assert!(nodes[0].bounds.size.width.0 > 0.0 && nodes[0].bounds.size.height.0 > 0.0);
        }
        let checkboxes: Vec<_> = snapshot
            .nodes
            .iter()
            .filter(|node| {
                node.role == SemanticsRole::Checkbox && node.label.as_deref() == Some("Enabled")
            })
            .collect();
        assert_eq!(checkboxes.len(), 1);
        assert_eq!(checkboxes[0].flags.checked, Some(enabled));
        let reports: Vec<_> = snapshot
            .nodes
            .iter()
            .filter(|node| {
                node.label
                    .as_deref()
                    .is_some_and(|label| label.starts_with("Toggled to:"))
            })
            .collect();
        assert_eq!(
            reports.len(),
            usize::from(feedback),
            "feedback is emitted once per changed response"
        );
        if feedback {
            assert_eq!(reports[0].role, SemanticsRole::Text);
            assert_eq!(
                reports[0].label.as_deref(),
                Some(format!("Toggled to: {enabled}").as_str())
            );
        }
    };

    let root = run_frame(
        &mut ui,
        &mut app,
        &mut services,
        window,
        bounds,
        root_name,
        |cx| render(cx),
    );
    check(&mut ui, &mut app, &mut services, 0, false, false);
    assert_eq!(ui.children(root).len(), 1);
    let host = ui.children(root)[0];
    assert_eq!(ui.children(host).len(), 5);
    assert_eq!(ui.debug_node_bounds(host), Some(bounds));
    let snapshot = ui.semantics_snapshot().unwrap();
    let mut previous_bottom = 0.0_f32;
    for (role, label) in [
        (SemanticsRole::Text, "Count: 0"),
        (SemanticsRole::Button, "Increment"),
        (SemanticsRole::Text, "Enabled: false"),
        (SemanticsRole::Checkbox, "Enabled"),
    ] {
        let node = snapshot
            .nodes
            .iter()
            .find(|node| node.role == role && node.label.as_deref() == Some(label))
            .expect("mixed mounted control/readout");
        assert!(ui.is_descendant(host, node.id));
        assert!(node.bounds.origin.y.0 >= previous_bottom);
        previous_bottom = node.bounds.origin.y.0 + node.bounds.size.height.0;
        assert!(node.bounds.size.width.0 > 0.0 && node.bounds.size.height.0 > 0.0);
        assert!(previous_bottom <= bounds.size.height.0);
    }

    let button = snapshot
        .nodes
        .iter()
        .find(|node| {
            node.role == SemanticsRole::Button && node.label.as_deref() == Some("Increment")
        })
        .unwrap()
        .bounds;
    let button_point = Point::new(
        Px(button.origin.x.0 + button.size.width.0 * 0.5),
        Px(button.origin.y.0 + button.size.height.0 * 0.5),
    );
    pointer_down_at(&mut ui, &mut app, &mut services, button_point);
    for _ in 0..3 {
        advance_and_run_frame(
            &mut ui,
            &mut app,
            &mut services,
            window,
            bounds,
            root_name,
            &render,
        );
        check(&mut ui, &mut app, &mut services, 0, false, false);
    }
    pointer_up_at(&mut ui, &mut app, &mut services, button_point);
    // The count text is sampled before clicked() mutates the model; publish on the next frame.
    advance_and_run_frame(
        &mut ui,
        &mut app,
        &mut services,
        window,
        bounds,
        root_name,
        &render,
    );
    for _ in 0..3 {
        advance_and_run_frame(
            &mut ui,
            &mut app,
            &mut services,
            window,
            bounds,
            root_name,
            &render,
        );
        check(&mut ui, &mut app, &mut services, 1, false, false);
    }
    click_at(&mut ui, &mut app, &mut services, button_point);
    advance_and_run_frame(
        &mut ui,
        &mut app,
        &mut services,
        window,
        bounds,
        root_name,
        &render,
    );
    advance_and_run_frame(
        &mut ui,
        &mut app,
        &mut services,
        window,
        bounds,
        root_name,
        &render,
    );
    check(&mut ui, &mut app, &mut services, 2, false, false);

    for enabled in [true, false] {
        let snapshot = ui.semantics_snapshot().unwrap();
        let checkbox = snapshot
            .nodes
            .iter()
            .find(|node| {
                node.role == SemanticsRole::Checkbox && node.label.as_deref() == Some("Enabled")
            })
            .unwrap()
            .bounds;
        let at = Point::new(
            Px(checkbox.origin.x.0 + checkbox.size.width.0 * 0.5),
            Px(checkbox.origin.y.0 + checkbox.size.height.0 * 0.5),
        );
        click_at(&mut ui, &mut app, &mut services, at);
        advance_and_run_frame(
            &mut ui,
            &mut app,
            &mut services,
            window,
            bounds,
            root_name,
            &render,
        );
        check(&mut ui, &mut app, &mut services, 2, enabled, true);
        for _ in 0..3 {
            advance_and_run_frame(
                &mut ui,
                &mut app,
                &mut services,
                window,
                bounds,
                root_name,
                &render,
            );
            check(&mut ui, &mut app, &mut services, 2, enabled, false);
        }
    }
}

#[test]
fn response_lifecycle_counters_render_once_after_edit() {
    use fret_ui_kit::imui::{ButtonOptions, UiWriterUiKitExt as _};

    let window = AppWindowId::default();
    let bounds = Rect::new(
        Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(360.0), Px(240.0)),
    );

    let mut ui = UiTree::new();
    ui.set_window(window);

    let mut app = Application::new();
    app.set_global(PlatformCapabilities::default());
    let mut services = FakeTextService::default();

    let slider_model = app.models_mut().insert(24.0_f32);
    let text_model = app.models_mut().insert(String::new());
    let slider_after_edit = Cell::new(0_u32);
    let text_activations = Cell::new(0_u32);
    let text_deactivations = Cell::new(0_u32);
    let text_after_edit = Cell::new(0_u32);

    let render = |cx: &mut ElementContext<'_>| {
        crate::imui(cx, |ui| {
            let slider = ui.slider_f32_model_with_options(
                "Edited slider",
                &slider_model,
                SliderOptions {
                    min: 0.0,
                    max: 100.0,
                    step: 1.0,
                    test_id: Some(Arc::from("imui-response-lifecycle.slider")),
                    ..Default::default()
                },
            );
            if slider.deactivated_after_edit() {
                slider_after_edit.set(slider_after_edit.get() + 1);
            }

            let input = ui.input_text_model_with_options(
                &text_model,
                InputTextOptions {
                    test_id: Some(Arc::from("imui-response-lifecycle.text")),
                    ..Default::default()
                },
            );
            if input.activated() {
                text_activations.set(text_activations.get() + 1);
            }
            if input.deactivated() {
                text_deactivations.set(text_deactivations.get() + 1);
            }
            if input.deactivated_after_edit() {
                text_after_edit.set(text_after_edit.get() + 1);
            }

            ui.button_with_options(
                "Blur target",
                ButtonOptions {
                    test_id: Some(Arc::from("imui-response-lifecycle.blur-target")),
                    ..Default::default()
                },
            );
            ui.add_ui(
                fret_ui_kit::ui::text(format!("slider after edit: {}", slider_after_edit.get()))
                    .test_id("imui-response-lifecycle.slider-after-edit"),
            );
            ui.add_ui(
                fret_ui_kit::ui::text(format!(
                    "text a/d/after: {}/{}/{}",
                    text_activations.get(),
                    text_deactivations.get(),
                    text_after_edit.get()
                ))
                .test_id("imui-response-lifecycle.text-report"),
            );
            ui.add_ui(
                fret_ui_kit::ui::text(format!(
                    "lifecycle: slider after={} text a/d/after={}/{}/{}",
                    slider_after_edit.get(),
                    text_activations.get(),
                    text_deactivations.get(),
                    text_after_edit.get()
                ))
                .test_id("imui-response-lifecycle.report"),
            );
        })
    };

    let assert_readouts = |ui: &mut UiTree,
                           app: &mut Application,
                           services: &mut FakeTextService,
                           slider_after: u32,
                           text_counts: (u32, u32, u32)| {
        ui.request_semantics_snapshot();
        ui.layout_all(app, services, bounds, 1.0);
        let snapshot = ui.semantics_snapshot().expect("semantics snapshot");
        let (activated, deactivated, after_edit) = text_counts;
        for (test_id, expected) in [
            (
                "imui-response-lifecycle.slider-after-edit",
                format!("slider after edit: {slider_after}"),
            ),
            (
                "imui-response-lifecycle.text-report",
                format!("text a/d/after: {activated}/{deactivated}/{after_edit}"),
            ),
            (
                "imui-response-lifecycle.report",
                format!(
                    "lifecycle: slider after={slider_after} text a/d/after={activated}/{deactivated}/{after_edit}"
                ),
            ),
        ] {
            let readout = snapshot
                .nodes
                .iter()
                .find(|node| node.test_id.as_deref() == Some(test_id))
                .unwrap_or_else(|| panic!("expected readout with test_id={test_id}"));
            assert_eq!(readout.role, SemanticsRole::Text);
            assert_eq!(readout.label.as_deref(), Some(expected.as_str()));
            assert!(readout.bounds.size.width.0 > 0.0);
            assert!(readout.bounds.size.height.0 > 0.0);
        }
    };

    let root = run_frame(
        &mut ui,
        &mut app,
        &mut services,
        window,
        bounds,
        "imui-response-lifecycle-counters",
        |cx| render(cx),
    );
    assert_eq!(ui.children(root).len(), 1);
    assert_readouts(&mut ui, &mut app, &mut services, 0, (0, 0, 0));

    let slider_node = node_for_test_id(
        &mut ui,
        &mut app,
        &mut services,
        bounds,
        "imui-response-lifecycle.slider",
    );
    let slider_bounds = ui.debug_node_bounds(slider_node).expect("slider bounds");
    let start = Point::new(
        Px(slider_bounds.origin.x.0 + slider_bounds.size.width.0 * 0.1),
        Px(slider_bounds.origin.y.0 + slider_bounds.size.height.0 * 0.5),
    );
    let drag = Point::new(
        Px(slider_bounds.origin.x.0 + slider_bounds.size.width.0 * 0.9),
        Px(slider_bounds.origin.y.0 + slider_bounds.size.height.0 * 0.5),
    );
    pointer_down_at(&mut ui, &mut app, &mut services, start);
    let _root = advance_and_run_frame(
        &mut ui,
        &mut app,
        &mut services,
        window,
        bounds,
        "imui-response-lifecycle-counters",
        &render,
    );
    assert_readouts(&mut ui, &mut app, &mut services, 0, (0, 0, 0));

    pointer_move_at(
        &mut ui,
        &mut app,
        &mut services,
        drag,
        MouseButtons {
            left: true,
            ..Default::default()
        },
    );
    let _root = advance_and_run_frame(
        &mut ui,
        &mut app,
        &mut services,
        window,
        bounds,
        "imui-response-lifecycle-counters",
        &render,
    );
    assert_readouts(&mut ui, &mut app, &mut services, 0, (0, 0, 0));
    let committed_value = app
        .models()
        .get_copied(&slider_model)
        .expect("slider value");
    assert!(committed_value >= 70.0);

    pointer_up_at(&mut ui, &mut app, &mut services, drag);
    let _root = advance_and_run_frame(
        &mut ui,
        &mut app,
        &mut services,
        window,
        bounds,
        "imui-response-lifecycle-counters",
        &render,
    );
    assert_readouts(&mut ui, &mut app, &mut services, 1, (0, 0, 0));

    for _ in 0..3 {
        let _root = advance_and_run_frame(
            &mut ui,
            &mut app,
            &mut services,
            window,
            bounds,
            "imui-response-lifecycle-counters",
            &render,
        );
        assert_readouts(&mut ui, &mut app, &mut services, 1, (0, 0, 0));
        assert_eq!(
            app.models().get_copied(&slider_model),
            Some(committed_value)
        );
    }

    let input = point_for_test_id(
        &mut ui,
        &mut app,
        &mut services,
        bounds,
        "imui-response-lifecycle.text",
    );
    click_at(&mut ui, &mut app, &mut services, input);
    let _root = advance_and_run_frame(
        &mut ui,
        &mut app,
        &mut services,
        window,
        bounds,
        "imui-response-lifecycle-counters",
        &render,
    );
    assert_readouts(&mut ui, &mut app, &mut services, 1, (1, 0, 0));

    text_input_event(&mut ui, &mut app, &mut services, "typed");
    let _root = advance_and_run_frame(
        &mut ui,
        &mut app,
        &mut services,
        window,
        bounds,
        "imui-response-lifecycle-counters",
        &render,
    );
    assert_readouts(&mut ui, &mut app, &mut services, 1, (1, 0, 0));
    assert_eq!(
        app.models().get_cloned(&text_model).as_deref(),
        Some("typed")
    );

    for _ in 0..3 {
        let _root = advance_and_run_frame(
            &mut ui,
            &mut app,
            &mut services,
            window,
            bounds,
            "imui-response-lifecycle-counters",
            &render,
        );
        assert_readouts(&mut ui, &mut app, &mut services, 1, (1, 0, 0));
    }

    let blur_target = point_for_test_id(
        &mut ui,
        &mut app,
        &mut services,
        bounds,
        "imui-response-lifecycle.blur-target",
    );
    click_at(&mut ui, &mut app, &mut services, blur_target);
    let _root = advance_and_run_frame(
        &mut ui,
        &mut app,
        &mut services,
        window,
        bounds,
        "imui-response-lifecycle-counters",
        &render,
    );
    assert_readouts(&mut ui, &mut app, &mut services, 1, (1, 1, 1));

    for _ in 0..3 {
        let _root = advance_and_run_frame(
            &mut ui,
            &mut app,
            &mut services,
            window,
            bounds,
            "imui-response-lifecycle-counters",
            &render,
        );
        assert_readouts(&mut ui, &mut app, &mut services, 1, (1, 1, 1));
        assert_eq!(
            app.models().get_copied(&slider_model),
            Some(committed_value)
        );
        assert_eq!(
            app.models().get_cloned(&text_model).as_deref(),
            Some("typed")
        );
    }
}

#[test]
fn imui_raw_preserves_direct_sibling_emission() {
    let window = AppWindowId::default();
    let bounds = Rect::new(
        Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(240.0), Px(120.0)),
    );

    let mut ui = UiTree::new();
    ui.set_window(window);

    let mut app = Application::new();
    app.set_global(PlatformCapabilities::default());
    let mut services = FakeTextService::default();

    let root = run_frame(
        &mut ui,
        &mut app,
        &mut services,
        window,
        bounds,
        "imui-raw-direct-siblings",
        |cx| {
            crate::imui_raw(cx, |ui| {
                ui.menu_item_with_options(
                    "First",
                    MenuItemOptions {
                        test_id: Some(Arc::from("imui-raw.first")),
                        ..Default::default()
                    },
                );
                ui.menu_item_with_options(
                    "Second",
                    MenuItemOptions {
                        test_id: Some(Arc::from("imui-raw.second")),
                        ..Default::default()
                    },
                );
            })
        },
    );

    assert_eq!(ui.children(root).len(), 2);
    assert!(has_test_id(
        &mut ui,
        &mut app,
        &mut services,
        bounds,
        "imui-raw.first",
    ));
    assert!(has_test_id(
        &mut ui,
        &mut app,
        &mut services,
        bounds,
        "imui-raw.second",
    ));
}
