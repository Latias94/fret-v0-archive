use super::*;

#[test]
fn action_invocation_runs_with_the_concrete_application_in_the_current_turn() {
    let mut app = crate::test_host::TestHost::new();
    let model = app.models_mut().insert(0u32);
    let weak_model = model.downgrade();
    let window = AppWindowId::default();
    let target = crate::GlobalElementId(0xAC71);
    let mut ui = UiTree::new();
    ui.set_window(window);

    let returned = ui.invoke_action(&mut app, window, target, |cx| {
        assert_eq!(cx.window(), window);
        assert_eq!(cx.target(), target);
        {
            let mut models = cx.model_context();
            assert_eq!(models.revision(&model), Some(0));
            assert_eq!(models.read(&model, |value| *value), Ok(0));
            assert_eq!(models.update(&model, |value| *value += 1), Ok(()));
            assert_eq!(models.revision(&model), Some(1));
        }
        assert_eq!(cx.read_model(&model, |value| *value), Some(1));
        assert_eq!(cx.read_weak_model(&weak_model, |value| *value), Some(1));
        assert_eq!(cx.update_model(&model, |value| *value += 1), Some(()));
        cx.request_redraw();
        7
    });

    assert_eq!(returned, 7);
    assert_eq!(app.models().read(&model, |value| *value), Ok(2));
    assert!(
        app.flush_effects()
            .contains(&fret_runtime::Effect::Redraw(window))
    );
}

#[test]
fn action_invocation_can_record_a_transient_event_for_an_explicit_target() {
    let mut app = crate::test_host::TestHost::new();
    let window = AppWindowId::default();
    let source = crate::GlobalElementId(0xAC72);
    let target = crate::GlobalElementId(0xAC73);
    let key = 0xAC74;
    let mut ui = UiTree::new();
    ui.set_window(window);

    ui.invoke_action(&mut app, window, source, |cx| {
        cx.record_transient_event_for(target, key);
    });

    crate::elements::with_window_state(&mut app, window, |state| {
        assert!(!state.take_transient_event(source, key));
        assert!(state.take_transient_event(target, key));
    });
}

#[test]
fn external_drag_action_releases_its_drop_token_through_a_typed_request() {
    let mut app = crate::test_host::TestHost::new();
    let window = AppWindowId::default();
    let target = crate::GlobalElementId(0xAC75);
    let token = fret_core::ExternalDropToken(0xAC76);
    {
        let mut cx =
            crate::action::ExternalDragActionCx::new(&mut app, window, target, None, None, None);
        cx.release_external_drop(token);
    }

    assert!(
        app.flush_effects()
            .contains(&fret_runtime::Effect::ExternalDropRelease { token })
    );
}

#[test]
fn focus_action_invocation_applies_the_requested_element_focus() {
    let mut app = crate::test_host::TestHost::new();
    let model = app.models_mut().insert(0u32);
    let window = AppWindowId::default();
    let source = crate::GlobalElementId(0xF0C0);
    let target = crate::GlobalElementId(0xF0C1);
    let mut ui = UiTree::new();
    ui.set_window(window);

    let root = ui.create_node(TestStack);
    let target_node = ui.create_node_for_element(target, TestStack);
    ui.set_root(root);
    ui.add_child(root, target_node);

    ui.invoke_focus_action(&mut app, window, source, |cx| {
        assert_eq!(cx.window(), window);
        assert_eq!(cx.target(), source);
        assert_eq!(cx.read_model(&model, |value| *value), Some(0));
        assert_eq!(
            cx.as_action().update_model(&model, |value| *value += 1),
            Some(())
        );
        cx.request_focus(target);
    });

    assert_eq!(ui.focus(), Some(target_node));
    assert_eq!(app.models().read(&model, |value| *value), Ok(1));
}

#[test]
fn command_availability_reads_models_without_mutation_capabilities() {
    let mut app = crate::test_host::TestHost::new();
    let model = app.models_mut().insert(17u32);
    let weak_model = model.downgrade();
    let window = AppWindowId::default();
    let target = crate::GlobalElementId(0xA7A1);
    let mut ui = UiTree::new();
    let node = ui.create_node_for_element(target, TestStack);
    let cx = crate::action::CommandAvailabilityActionCx::new(
        &app,
        window,
        target,
        node,
        None,
        false,
        fret_runtime::InputContext::default(),
    );

    assert_eq!(cx.read_model(&model, |value| *value), Some(17));
    assert_eq!(cx.read_weak_model(&weak_model, |value| *value), Some(17));
    let models = cx.model_read_context();
    assert_eq!(models.read(&model, |value| *value), Ok(17));
    assert_eq!(models.revision(&model), Some(0));
}
