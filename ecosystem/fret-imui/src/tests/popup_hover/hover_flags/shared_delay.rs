use super::*;

#[test]
fn no_shared_delay_disables_window_scoped_hover_delay_sharing() {
    let window = AppWindowId::default();
    let bounds = Rect::new(
        Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(360.0), Px(220.0)),
    );

    let mut ui = UiTree::new();
    ui.set_window(window);

    let mut app = Application::new();
    app.set_global(PlatformCapabilities::default());
    let mut services = FakeTextService::default();

    let hovered_b_shared = Rc::new(Cell::new(false));
    let hovered_b_no_shared = Rc::new(Cell::new(false));
    let b_stationary_met = Rc::new(Cell::new(false));
    let b_delay_short_met = Rc::new(Cell::new(false));
    let b_delay_short_shared_met = Rc::new(Cell::new(false));
    let id_a: Rc<Cell<Option<fret_ui::elements::GlobalElementId>>> = Rc::new(Cell::new(None));
    let id_b: Rc<Cell<Option<fret_ui::elements::GlobalElementId>>> = Rc::new(Cell::new(None));

    ui.request_semantics_snapshot();
    let _root = run_frame(
        &mut ui,
        &mut app,
        &mut services,
        window,
        bounds,
        "imui-shared-hover-delay",
        |cx| {
            render_imui_shared_hover_delay_scene(
                cx,
                id_a.clone(),
                hovered_b_shared.clone(),
                hovered_b_no_shared.clone(),
                b_stationary_met.clone(),
                b_delay_short_met.clone(),
                b_delay_short_shared_met.clone(),
                id_b.clone(),
            )
        },
    );

    let id_a_value = id_a.get().expect("expected A to have a GlobalElementId");
    let id_b_value = id_b.get().expect("expected B to have a GlobalElementId");
    assert_ne!(
        id_a_value, id_b_value,
        "expected A and B to have distinct ids"
    );

    let a_bounds = bounds_for_test_id(&ui, "imui-shared-delay-a");
    let a_center = Point::new(
        Px(a_bounds.origin.x.0 + a_bounds.size.width.0 * 0.5),
        Px(a_bounds.origin.y.0 + a_bounds.size.height.0 * 0.5),
    );
    let b_bounds = bounds_for_test_id(&ui, "imui-shared-delay-b");
    let b_center = Point::new(
        Px(b_bounds.origin.x.0 + b_bounds.size.width.0 * 0.5),
        Px(b_bounds.origin.y.0 + b_bounds.size.height.0 * 0.5),
    );

    // Hover A long enough to meet the shared short-delay timer.
    pointer_move_at(
        &mut ui,
        &mut app,
        &mut services,
        a_center,
        MouseButtons::default(),
    );
    advance_app_frame(&mut app);
    ui.request_semantics_snapshot();
    let _root = run_frame(
        &mut ui,
        &mut app,
        &mut services,
        window,
        bounds,
        "imui-shared-hover-delay",
        |cx| {
            render_imui_shared_hover_delay_scene(
                cx,
                id_a.clone(),
                hovered_b_shared.clone(),
                hovered_b_no_shared.clone(),
                b_stationary_met.clone(),
                b_delay_short_met.clone(),
                b_delay_short_shared_met.clone(),
                id_b.clone(),
            )
        },
    );

    let dispatched_a = dispatch_all_timers(&mut ui, &mut app, &mut services);
    assert!(
        dispatched_a >= 5,
        "expected A local and shared hover timers to be scheduled"
    );

    advance_app_frame(&mut app);
    ui.request_semantics_snapshot();
    let _root = run_frame(
        &mut ui,
        &mut app,
        &mut services,
        window,
        bounds,
        "imui-shared-hover-delay",
        |cx| {
            render_imui_shared_hover_delay_scene(
                cx,
                id_a.clone(),
                hovered_b_shared.clone(),
                hovered_b_no_shared.clone(),
                b_stationary_met.clone(),
                b_delay_short_met.clone(),
                b_delay_short_shared_met.clone(),
                id_b.clone(),
            )
        },
    );

    // Move to B: with shared delay enabled, B should only need the stationary timer to fire.
    pointer_move_at(
        &mut ui,
        &mut app,
        &mut services,
        b_center,
        MouseButtons::default(),
    );
    advance_app_frame(&mut app);
    ui.request_semantics_snapshot();
    let _root = run_frame(
        &mut ui,
        &mut app,
        &mut services,
        window,
        bounds,
        "imui-shared-hover-delay",
        |cx| {
            render_imui_shared_hover_delay_scene(
                cx,
                id_a.clone(),
                hovered_b_shared.clone(),
                hovered_b_no_shared.clone(),
                b_stationary_met.clone(),
                b_delay_short_met.clone(),
                b_delay_short_shared_met.clone(),
                id_b.clone(),
            )
        },
    );

    assert!(
        !hovered_b_shared.get() && !hovered_b_no_shared.get(),
        "expected B hovered query to be false before the stationary timer fires"
    );

    let short_delay = std::time::Duration::from_millis(150);
    let short_tokens = pending_nonrepeating_timer_tokens_with_delay(&mut app, short_delay);
    assert_eq!(
        short_tokens.len(),
        2,
        "expected B stationary and local delay-short timers"
    );
    let stationary_token_b = short_tokens[0];
    let delay_short_token_b = short_tokens[1];

    let dispatched = dispatch_timer_tokens(&mut ui, &mut app, &mut services, &[stationary_token_b]);
    assert_eq!(
        dispatched, 1,
        "expected to dispatch exactly the stationary timer for B"
    );
    assert!(
        pending_nonrepeating_timer_tokens(&mut app).contains(&delay_short_token_b),
        "expected B local delay-short timer to remain pending"
    );

    advance_app_frame(&mut app);
    ui.request_semantics_snapshot();
    let _root = run_frame(
        &mut ui,
        &mut app,
        &mut services,
        window,
        bounds,
        "imui-shared-hover-delay",
        |cx| {
            render_imui_shared_hover_delay_scene(
                cx,
                id_a.clone(),
                hovered_b_shared.clone(),
                hovered_b_no_shared.clone(),
                b_stationary_met.clone(),
                b_delay_short_met.clone(),
                b_delay_short_shared_met.clone(),
                id_b.clone(),
            )
        },
    );

    assert!(
        hovered_b_shared.get(),
        "expected shared delay to allow DELAY_SHORT hover after stationary is met"
    );
    assert!(
        !hovered_b_no_shared.get(),
        "expected NO_SHARED_DELAY to require the local delay-short timer"
    );
}
