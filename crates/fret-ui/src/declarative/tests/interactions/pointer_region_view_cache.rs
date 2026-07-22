use super::*;

use std::sync::atomic::{AtomicUsize, Ordering};

fn render_pointer_kind_frame(
    ui: &mut UiTree,
    app: &mut TestHost,
    services: &mut FakeTextService,
    window: AppWindowId,
    bounds: Rect,
    pointer_region: bool,
    on_up: crate::action::OnPointerUp,
) -> fret_core::NodeId {
    let kind_callsite = std::panic::Location::caller();
    render_root_for_frame(
        ui,
        app,
        services,
        window,
        bounds,
        "pointer-region-kind-transition",
        move |cx| {
            let mut layout = crate::element::LayoutStyle::default();
            layout.size.width = Length::Fill;
            layout.size.height = Length::Fill;

            vec![cx.scope_at(kind_callsite, move |cx| {
                let id = cx.root_id();
                if pointer_region {
                    cx.pointer_region_clear_on_pointer_down();
                    cx.pointer_region_clear_on_pointer_move();
                    cx.pointer_region_clear_on_pointer_up();
                    cx.pointer_region_clear_on_wheel();
                    cx.pointer_region_clear_on_pinch_gesture();
                    cx.pointer_region_on_pointer_up(on_up);

                    let mut input_props = crate::element::TextInputRegionProps::default();
                    input_props.layout = layout;
                    let input = cx.text_input_region(input_props, |_cx| Vec::<AnyElement>::new());
                    cx.new_any_element(
                        id,
                        crate::element::ElementKind::PointerRegion(
                            crate::element::PointerRegionProps {
                                layout,
                                ..Default::default()
                            },
                        ),
                        vec![input],
                    )
                } else {
                    cx.new_any_element(
                        id,
                        crate::element::ElementKind::Container(crate::element::ContainerProps {
                            layout,
                            ..Default::default()
                        }),
                        Vec::new(),
                    )
                }
            })]
        },
    )
}

#[test]
fn pointer_down_snapshot_survives_consecutive_view_cache_hits() {
    let mut app = TestHost::new();
    let mut ui = UiTree::new();
    let window = AppWindowId::default();
    ui.set_window(window);
    ui.set_view_cache_enabled(true);

    let bounds = Rect::new(
        fret_core::Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(120.0), Px(60.0)),
    );
    let mut services = FakeTextService::default();
    let mut scene = Scene::default();
    let renders = Arc::new(AtomicUsize::new(0));
    let up_saw_text_input_down = Arc::new(std::sync::Mutex::new(None));
    let mut inside = None;

    let up_saw_text_input_down_for_handler = up_saw_text_input_down.clone();
    let on_up = Arc::new(
        move |_action_cx: &mut crate::action::PointerActionCx<'_>,
              up: crate::action::PointerUpCx| {
            *up_saw_text_input_down_for_handler
                .lock()
                .expect("pointer-up observation") = Some(up.down_hit_is_text_input);
            false
        },
    );

    for frame in 0..3 {
        let renders_for_frame = renders.clone();
        let on_up = on_up.clone();
        let root = render_root_for_frame(
            &mut ui,
            &mut app,
            &mut services,
            window,
            bounds,
            "pointer-region-view-cache-down-snapshot",
            move |cx| {
                vec![
                    cx.view_cache(crate::element::ViewCacheProps::default(), move |cx| {
                        renders_for_frame.fetch_add(1, Ordering::SeqCst);

                        let mut region_props = crate::element::PointerRegionProps::default();
                        region_props.layout.size.width = Length::Fill;
                        region_props.layout.size.height = Length::Fill;

                        let mut input_props = crate::element::TextInputRegionProps::default();
                        input_props.layout.size.width = Length::Fill;
                        input_props.layout.size.height = Length::Fill;

                        vec![cx.pointer_region(region_props, move |cx| {
                            cx.pointer_region_on_pointer_up(on_up);
                            vec![cx.text_input_region(input_props, |_cx| Vec::<AnyElement>::new())]
                        })]
                    }),
                ]
            },
        );
        layout_frame(&mut ui, &mut app, &mut services, bounds);
        paint_frame(&mut ui, &mut app, &mut services, bounds, &mut scene);

        if frame == 0 {
            let cache = ui.children(root)[0];
            let region = ui.children(cache)[0];
            let input = ui.children(region)[0];
            let input_bounds = ui
                .debug_node_bounds(input)
                .expect("text-input region bounds");
            let position = Point::new(
                Px(input_bounds.origin.x.0 + 5.0),
                Px(input_bounds.origin.y.0 + 5.0),
            );
            inside = Some(position);
            ui.dispatch_event(
                &mut app,
                &mut services,
                &fret_core::Event::Pointer(fret_core::PointerEvent::Down {
                    position,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                    pointer_id: fret_core::PointerId(0),
                    pointer_type: fret_core::PointerType::Mouse,
                }),
            );
        }

        app.advance_frame();
    }

    assert_eq!(
        renders.load(Ordering::SeqCst),
        1,
        "the pointer-region subtree must remain on the cache-hit path"
    );

    let position = inside.expect("pointer position from the mounted input");
    ui.dispatch_event(
        &mut app,
        &mut services,
        &fret_core::Event::Pointer(fret_core::PointerEvent::Up {
            position,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
            is_click: true,
            click_count: 1,
            pointer_id: fret_core::PointerId(0),
            pointer_type: fret_core::PointerType::Mouse,
        }),
    );

    assert_eq!(
        *up_saw_text_input_down
            .lock()
            .expect("pointer-up observation"),
        Some(true),
        "pointer-up must retain the exact pointer-down hit classification across cache hits"
    );

    *up_saw_text_input_down
        .lock()
        .expect("pointer-up observation") = None;
    ui.dispatch_event(
        &mut app,
        &mut services,
        &fret_core::Event::Pointer(fret_core::PointerEvent::Up {
            position,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
            is_click: true,
            click_count: 1,
            pointer_id: fret_core::PointerId(0),
            pointer_type: fret_core::PointerType::Mouse,
        }),
    );
    assert_eq!(
        *up_saw_text_input_down
            .lock()
            .expect("pointer-up observation"),
        Some(false),
        "a matching pointer-up must consume its pointer-down classification"
    );
}

#[test]
fn pointer_down_snapshot_resets_across_retained_kind_transition() {
    let mut app = TestHost::new();
    let mut ui = UiTree::new();
    let window = AppWindowId::default();
    ui.set_window(window);

    let bounds = Rect::new(
        fret_core::Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(120.0), Px(60.0)),
    );
    let mut services = FakeTextService::default();
    let observed = Arc::new(std::sync::Mutex::new(None));
    let observed_for_up = observed.clone();
    let on_up = Arc::new(
        move |_action_cx: &mut crate::action::PointerActionCx<'_>,
              up: crate::action::PointerUpCx| {
            *observed_for_up.lock().expect("pointer-up observation") =
                Some(up.down_hit_is_text_input);
            false
        },
    );

    let first_root = render_pointer_kind_frame(
        &mut ui,
        &mut app,
        &mut services,
        window,
        bounds,
        true,
        on_up.clone(),
    );
    layout_frame(&mut ui, &mut app, &mut services, bounds);
    let first_region = ui.children(first_root)[0];
    let input = ui.children(first_region)[0];
    let input_bounds = ui
        .debug_node_bounds(input)
        .expect("text-input region bounds");
    let position = Point::new(
        Px(input_bounds.origin.x.0 + 5.0),
        Px(input_bounds.origin.y.0 + 5.0),
    );
    ui.dispatch_event(
        &mut app,
        &mut services,
        &fret_core::Event::Pointer(fret_core::PointerEvent::Down {
            position,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
            click_count: 1,
            pointer_id: fret_core::PointerId(0),
            pointer_type: fret_core::PointerType::Mouse,
        }),
    );

    app.advance_frame();
    let plain_root = render_pointer_kind_frame(
        &mut ui,
        &mut app,
        &mut services,
        window,
        bounds,
        false,
        on_up.clone(),
    );
    layout_frame(&mut ui, &mut app, &mut services, bounds);
    assert_eq!(
        ui.children(plain_root)[0],
        first_region,
        "the kind transition must exercise the same retained node"
    );

    app.advance_frame();
    let final_root = render_pointer_kind_frame(
        &mut ui,
        &mut app,
        &mut services,
        window,
        bounds,
        true,
        on_up,
    );
    layout_frame(&mut ui, &mut app, &mut services, bounds);
    assert_eq!(
        ui.children(final_root)[0],
        first_region,
        "the PointerRegion must reuse the transitioned node"
    );

    ui.dispatch_event(
        &mut app,
        &mut services,
        &fret_core::Event::Pointer(fret_core::PointerEvent::Up {
            position,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
            is_click: true,
            click_count: 1,
            pointer_id: fret_core::PointerId(0),
            pointer_type: fret_core::PointerType::Mouse,
        }),
    );

    assert_eq!(
        *observed.lock().expect("pointer-up observation"),
        Some(false),
        "a node-kind transition must discard the previous PointerRegion gesture"
    );
}
