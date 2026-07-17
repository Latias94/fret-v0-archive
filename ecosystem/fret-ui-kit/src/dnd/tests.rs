use super::*;

use std::sync::{Arc, Mutex};

use fret_core::{
    AppWindowId, Event, MaterialDescriptor, MaterialId, MaterialRegistrationError, MaterialService,
    Modifiers, MouseButton, MouseButtons, PathCommand, PathConstraints, PathId, PathMetrics,
    PathService, PathStyle, Point, PointerCancelEvent, PointerCancelReason, PointerEvent,
    PointerId, PointerType, Px, Rect, Size, SvgId, SvgService, TextBlobId, TextConstraints,
    TextInput, TextMetrics, TextService,
};
use fret_dnd::{Droppable, RegistrySnapshot, compute_dnd_frame};
use fret_runtime::{Application, DragKindId, FrameId, TickId};
use fret_ui::UiTree;
use fret_ui::element::{
    AnyElement, Length, PointerRegionProps, PressableProps, TextInputRegionProps,
};

fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::new(Point::new(Px(x), Px(y)), Size::new(Px(w), Px(h)))
}

fn mk_service(app: &mut Application) -> DndServiceModel {
    DndServiceModel {
        model: app.models_mut().insert(service::DndService::default()),
    }
}

#[derive(Default)]
struct FakeUiServices;

impl TextService for FakeUiServices {
    fn prepare(
        &mut self,
        _input: &TextInput,
        _constraints: TextConstraints,
    ) -> (TextBlobId, TextMetrics) {
        (
            TextBlobId::default(),
            TextMetrics {
                size: Size::new(Px(10.0), Px(10.0)),
                baseline: Px(8.0),
            },
        )
    }

    fn release(&mut self, _blob: TextBlobId) {}
}

impl PathService for FakeUiServices {
    fn prepare(
        &mut self,
        _commands: &[PathCommand],
        _style: PathStyle,
        _constraints: PathConstraints,
    ) -> (PathId, PathMetrics) {
        (PathId::default(), PathMetrics::default())
    }

    fn release(&mut self, _path: PathId) {}
}

impl SvgService for FakeUiServices {
    fn register_svg(&mut self, _bytes: &[u8]) -> SvgId {
        SvgId::default()
    }

    fn unregister_svg(&mut self, _svg: SvgId) -> bool {
        true
    }
}

impl MaterialService for FakeUiServices {
    fn register_material(
        &mut self,
        _desc: MaterialDescriptor,
    ) -> Result<MaterialId, MaterialRegistrationError> {
        Err(MaterialRegistrationError::Unsupported)
    }

    fn unregister_material(&mut self, _id: MaterialId) -> bool {
        true
    }
}

#[derive(Debug, Clone, Copy)]
enum ForwarderChild {
    None,
    TextInput,
    Pressable,
}

fn render_forwarder_harness(
    app: &mut Application,
    ui: &mut UiTree,
    services: &mut FakeUiServices,
    svc: DndServiceModel,
    frame_id: FrameId,
    cfg: DndPointerForwardersConfig,
    child: ForwarderChild,
) -> (fret_core::NodeId, Point) {
    let window = AppWindowId::default();
    let bounds = rect(0.0, 0.0, 120.0, 80.0);
    let forwarders = DndPointerForwarders::new(svc, frame_id, cfg);
    ui.set_window(window);

    let root = fret_ui::declarative::render_root(
        ui,
        app,
        services,
        window,
        bounds,
        "dnd-forwarder-test",
        |cx| {
            let mut region_props = PointerRegionProps::default();
            region_props.layout.size.width = Length::Fill;
            region_props.layout.size.height = Length::Fill;

            vec![cx.pointer_region(region_props, move |cx| {
                cx.pointer_region_on_pointer_down(forwarders.on_pointer_down());
                cx.pointer_region_on_pointer_move(forwarders.on_pointer_move());
                cx.pointer_region_on_pointer_up(forwarders.on_pointer_up());
                cx.pointer_region_on_pointer_cancel(forwarders.on_pointer_cancel());

                match child {
                    ForwarderChild::None => Vec::new(),
                    ForwarderChild::TextInput => {
                        let mut props = TextInputRegionProps::default();
                        props.layout.size.width = Length::Fill;
                        props.layout.size.height = Length::Fill;
                        vec![cx.text_input_region(props, |_cx| Vec::<AnyElement>::new())]
                    }
                    ForwarderChild::Pressable => {
                        let mut props = PressableProps::default();
                        props.layout.size.width = Length::Fill;
                        props.layout.size.height = Length::Fill;
                        vec![cx.pressable(props, |_cx, _state| Vec::<AnyElement>::new())]
                    }
                }
            })]
        },
    );
    ui.set_root(root);
    ui.layout_all(app, services, bounds, 1.0);

    let region = ui.children(root)[0];
    let region_bounds = ui
        .debug_node_bounds(region)
        .expect("pointer region should have bounds");
    let inside = Point::new(
        Px(region_bounds.origin.x.0 + 5.0),
        Px(region_bounds.origin.y.0 + 5.0),
    );
    (region, inside)
}

fn dispatch_pointer_down(
    ui: &mut UiTree,
    app: &mut Application,
    services: &mut FakeUiServices,
    pointer_id: PointerId,
    pointer_type: PointerType,
    tick_id: TickId,
    position: Point,
) {
    app.set_tick_id(tick_id);
    ui.dispatch_event(
        app,
        services,
        &Event::Pointer(PointerEvent::Down {
            position,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
            click_count: 1,
            pointer_id,
            pointer_type,
        }),
    );
}

fn dispatch_pointer_move(
    ui: &mut UiTree,
    app: &mut Application,
    services: &mut FakeUiServices,
    pointer_id: PointerId,
    pointer_type: PointerType,
    tick_id: TickId,
    position: Point,
) {
    app.set_tick_id(tick_id);
    ui.dispatch_event(
        app,
        services,
        &Event::Pointer(PointerEvent::Move {
            position,
            buttons: MouseButtons {
                left: true,
                ..MouseButtons::default()
            },
            modifiers: Modifiers::default(),
            pointer_id,
            pointer_type,
        }),
    );
}

fn dispatch_pointer_up(
    ui: &mut UiTree,
    app: &mut Application,
    services: &mut FakeUiServices,
    pointer_id: PointerId,
    pointer_type: PointerType,
    tick_id: TickId,
    position: Point,
) {
    app.set_tick_id(tick_id);
    ui.dispatch_event(
        app,
        services,
        &Event::Pointer(PointerEvent::Up {
            position,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
            is_click: false,
            click_count: 1,
            pointer_id,
            pointer_type,
        }),
    );
}

fn dispatch_pointer_cancel(
    ui: &mut UiTree,
    app: &mut Application,
    services: &mut FakeUiServices,
    pointer_id: PointerId,
    pointer_type: PointerType,
    tick_id: TickId,
    position: Point,
) {
    app.set_tick_id(tick_id);
    ui.dispatch_event(
        app,
        services,
        &Event::PointerCancel(PointerCancelEvent {
            pointer_id,
            position: Some(position),
            buttons: MouseButtons::default(),
            modifiers: Modifiers::default(),
            pointer_type,
            reason: PointerCancelReason::LeftWindow,
        }),
    );
}

#[test]
fn activation_probe_starts_on_threshold_and_clears_tracking() {
    let mut app = Application::new();
    let svc = mk_service(&mut app);
    let window = fret_core::AppWindowId::default();
    let pointer = PointerId(0);
    let probe = DndActivationProbe::new(
        svc.clone(),
        DndActivationProbeConfig::for_kind(DragKindId(77))
            .scope(DndScopeId(5))
            .activation_constraint(ActivationConstraint::Distance { px: 6.0 }),
    );

    let start = Point::new(Px(0.0), Px(0.0));
    let pending = probe.move_or_init(
        app.models_mut(),
        window,
        pointer,
        TickId(0),
        start,
        Point::new(Px(5.0), Px(0.0)),
        TickId(1),
    );
    assert!(matches!(pending, SensorOutput::Pending));
    assert!(pointer_is_tracking_any_sensor(
        app.models(),
        &svc,
        window,
        pointer
    ));

    let activated = probe.move_or_init(
        app.models_mut(),
        window,
        pointer,
        TickId(0),
        start,
        Point::new(Px(6.0), Px(0.0)),
        TickId(2),
    );
    assert!(matches!(
        activated,
        SensorOutput::DragStart { .. } | SensorOutput::DragMove { .. }
    ));

    probe.clear(app.models_mut(), window, pointer);
    assert!(!pointer_is_tracking_any_sensor(
        app.models(),
        &svc,
        window,
        pointer
    ));
}

#[test]
fn activation_probe_action_context_starts_on_threshold_and_clears_tracking() {
    let mut app = Application::new();
    let svc = mk_service(&mut app);
    let window = AppWindowId::default();
    let pointer = PointerId(17);
    let probe = DndActivationProbe::new(
        svc.clone(),
        DndActivationProbeConfig::for_kind(DragKindId(79))
            .scope(DndScopeId(7))
            .activation_constraint(ActivationConstraint::Distance { px: 6.0 }),
    );
    let start = Point::new(Px(0.0), Px(0.0));
    let mut ui = UiTree::new();
    ui.set_window(window);

    let pending = ui.invoke_action(
        &mut app,
        window,
        fret_ui::elements::GlobalElementId(1),
        |action_cx| {
            probe.move_or_init_action(
                action_cx,
                pointer,
                TickId(0),
                start,
                Point::new(Px(5.0), Px(0.0)),
                TickId(1),
            )
        },
    );
    assert!(matches!(pending, SensorOutput::Pending));

    let tracking = ui.invoke_action(
        &mut app,
        window,
        fret_ui::elements::GlobalElementId(1),
        |action_cx| pointer_is_tracking_any_sensor_action(action_cx, &svc, pointer),
    );
    assert!(tracking);

    let activated = ui.invoke_action(
        &mut app,
        window,
        fret_ui::elements::GlobalElementId(1),
        |action_cx| {
            probe.move_or_init_action(
                action_cx,
                pointer,
                TickId(0),
                start,
                Point::new(Px(6.0), Px(0.0)),
                TickId(2),
            )
        },
    );
    assert!(matches!(
        activated,
        SensorOutput::DragStart { .. } | SensorOutput::DragMove { .. }
    ));

    ui.invoke_action(
        &mut app,
        window,
        fret_ui::elements::GlobalElementId(1),
        |action_cx| probe.clear_action(action_cx, pointer),
    );
    let tracking = ui.invoke_action(
        &mut app,
        window,
        fret_ui::elements::GlobalElementId(1),
        |action_cx| pointer_is_tracking_any_sensor_action(action_cx, &svc, pointer),
    );
    assert!(!tracking);
}

#[test]
fn activation_handoff_starts_runtime_drag_and_clears_probe_tracking() {
    let mut app = Application::new();
    let svc = mk_service(&mut app);
    let window = fret_core::AppWindowId::default();
    let pointer = PointerId(0);
    let kind = DragKindId(78);
    let probe = DndActivationProbe::new(
        svc.clone(),
        DndActivationProbeConfig::for_kind(kind)
            .scope(DndScopeId(6))
            .activation_constraint(ActivationConstraint::Distance { px: 6.0 }),
    );

    let start = Point::new(Px(0.0), Px(0.0));
    let pending = try_begin_cross_window_drag_on_activation(
        &mut app,
        &probe,
        window,
        pointer,
        TickId(0),
        start,
        Point::new(Px(5.0), Px(0.0)),
        TickId(1),
        |app| {
            app.begin_cross_window_drag_with_kind(pointer, kind, window, start, ());
        },
    );
    assert!(matches!(pending, SensorOutput::Pending));
    assert!(pointer_is_tracking_any_sensor(
        app.models(),
        &svc,
        window,
        pointer
    ));
    assert!(app.drag(pointer).is_none());

    let activated = try_begin_cross_window_drag_on_activation(
        &mut app,
        &probe,
        window,
        pointer,
        TickId(0),
        start,
        Point::new(Px(6.0), Px(0.0)),
        TickId(2),
        |app| {
            app.begin_cross_window_drag_with_kind(pointer, kind, window, start, ());
        },
    );
    assert!(matches!(activated, SensorOutput::DragStart { .. }));
    assert!(!pointer_is_tracking_any_sensor(
        app.models(),
        &svc,
        window,
        pointer
    ));

    let drag = app.drag(pointer).expect("drag session should be created");
    assert_eq!(drag.kind, kind);
    assert!(drag.dragging);
}

#[test]
fn pointer_is_tracking_any_sensor_reflects_sensor_lifecycle() {
    let mut app = Application::new();
    let svc = mk_service(&mut app);
    let window = fret_core::AppWindowId::default();
    let frame = FrameId(1);

    let kind = DragKindId(1);
    let scope = DndScopeId(1);
    let pointer = PointerId(0);

    assert!(!pointer_is_tracking_any_sensor(
        app.models(),
        &svc,
        window,
        pointer
    ));

    let _ = handle_pointer_down_in_scope(
        app.models_mut(),
        &svc,
        window,
        frame,
        kind,
        scope,
        pointer,
        Point::new(Px(0.0), Px(0.0)),
        TickId(0),
        ActivationConstraint::None,
        CollisionStrategy::ClosestCenter,
        None,
    );

    assert!(pointer_is_tracking_any_sensor(
        app.models(),
        &svc,
        window,
        pointer
    ));

    let _ = handle_pointer_up_in_scope(
        app.models_mut(),
        &svc,
        window,
        frame,
        kind,
        scope,
        pointer,
        Point::new(Px(1.0), Px(0.0)),
        TickId(1),
        ActivationConstraint::None,
        CollisionStrategy::ClosestCenter,
        None,
    );

    assert!(!pointer_is_tracking_any_sensor(
        app.models(),
        &svc,
        window,
        pointer
    ));
}

#[test]
fn registry_isolated_by_scope() {
    let mut app = Application::new();
    let svc = mk_service(&mut app);
    let window = fret_core::AppWindowId::default();
    let frame = FrameId(1);

    register_droppable_rect_in_scope(
        app.models_mut(),
        &svc,
        window,
        frame,
        DndScopeId(1),
        DndItemId(1),
        rect(0.0, 0.0, 10.0, 10.0),
        0,
        false,
    );
    register_droppable_rect_in_scope(
        app.models_mut(),
        &svc,
        window,
        frame,
        DndScopeId(2),
        DndItemId(2),
        rect(100.0, 0.0, 10.0, 10.0),
        0,
        false,
    );

    let out = handle_pointer_down_in_scope(
        app.models_mut(),
        &svc,
        window,
        frame,
        DragKindId(1),
        DndScopeId(1),
        PointerId(0),
        Point::new(Px(0.0), Px(0.0)),
        TickId(0),
        ActivationConstraint::None,
        CollisionStrategy::ClosestCenter,
        None,
    );
    assert_eq!(out.over, Some(DndItemId(1)));

    let out = handle_pointer_move_in_scope(
        app.models_mut(),
        &svc,
        window,
        frame,
        DragKindId(1),
        DndScopeId(1),
        PointerId(0),
        Point::new(Px(105.0), Px(5.0)),
        TickId(1),
        ActivationConstraint::None,
        CollisionStrategy::ClosestCenter,
        None,
    );
    assert_eq!(out.over, Some(DndItemId(1)));
}

#[test]
fn action_context_reads_droppable_rect_in_current_window_scope() {
    let mut app = Application::new();
    let svc = mk_service(&mut app);
    let window = AppWindowId::default();
    let frame = FrameId(7);
    let scope = DndScopeId(9);
    let item = DndItemId(11);
    let expected = rect(12.0, 18.0, 24.0, 30.0);
    register_droppable_rect_in_scope(
        app.models_mut(),
        &svc,
        window,
        frame,
        scope,
        item,
        expected,
        0,
        false,
    );

    let mut ui = UiTree::new();
    ui.set_window(window);
    let found = ui.invoke_action(
        &mut app,
        window,
        fret_ui::elements::GlobalElementId(1),
        |action_cx| droppable_rect_in_scope_action(action_cx, &svc, frame, scope, item),
    );

    assert_eq!(found, Some(expected));
}

#[test]
fn sensors_are_scoped_to_avoid_constraint_cross_talk() {
    let mut app = Application::new();
    let svc = mk_service(&mut app);
    let window = fret_core::AppWindowId::default();
    let frame = FrameId(1);

    let p0 = PointerId(0);
    let p1 = PointerId(1);

    let start = Point::new(Px(0.0), Px(0.0));
    let move_small = Point::new(Px(1.0), Px(0.0));

    let _ = handle_pointer_down_in_scope(
        app.models_mut(),
        &svc,
        window,
        frame,
        DragKindId(1),
        DndScopeId(1),
        p0,
        start,
        TickId(0),
        ActivationConstraint::DelayTicks { ticks: 10 },
        CollisionStrategy::ClosestCenter,
        None,
    );
    let _ = handle_pointer_move_in_scope(
        app.models_mut(),
        &svc,
        window,
        frame,
        DragKindId(1),
        DndScopeId(1),
        p0,
        move_small,
        TickId(1),
        ActivationConstraint::DelayTicks { ticks: 10 },
        CollisionStrategy::ClosestCenter,
        None,
    );

    let _ = handle_pointer_down_in_scope(
        app.models_mut(),
        &svc,
        window,
        frame,
        DragKindId(1),
        DndScopeId(2),
        p1,
        start,
        TickId(0),
        ActivationConstraint::None,
        CollisionStrategy::ClosestCenter,
        None,
    );
    let out_p1 = handle_pointer_move_in_scope(
        app.models_mut(),
        &svc,
        window,
        frame,
        DragKindId(1),
        DndScopeId(2),
        p1,
        move_small,
        TickId(1),
        ActivationConstraint::None,
        CollisionStrategy::ClosestCenter,
        None,
    );
    assert!(matches!(
        out_p1.sensor,
        SensorOutput::DragStart { .. } | SensorOutput::DragMove { .. }
    ));

    let out_p0 = handle_pointer_move_in_scope(
        app.models_mut(),
        &svc,
        window,
        frame,
        DragKindId(1),
        DndScopeId(1),
        p0,
        move_small,
        TickId(2),
        ActivationConstraint::DelayTicks { ticks: 10 },
        CollisionStrategy::ClosestCenter,
        None,
    );

    assert!(matches!(out_p0.sensor, SensorOutput::Pending));
}

#[test]
fn controller_reports_collisions_in_deterministic_order() {
    let mut app = Application::new();
    let svc = mk_service(&mut app);
    let window = fret_core::AppWindowId::default();
    let frame = FrameId(1);
    let scope = DndScopeId(7);

    register_droppable_rect_in_scope(
        app.models_mut(),
        &svc,
        window,
        frame,
        scope,
        DndItemId(2),
        rect(0.0, 0.0, 10.0, 10.0),
        10,
        false,
    );
    register_droppable_rect_in_scope(
        app.models_mut(),
        &svc,
        window,
        frame,
        scope,
        DndItemId(1),
        rect(0.0, 0.0, 10.0, 10.0),
        0,
        false,
    );

    let out = handle_pointer_down_in_scope(
        app.models_mut(),
        &svc,
        window,
        frame,
        DragKindId(3),
        scope,
        PointerId(0),
        Point::new(Px(5.0), Px(5.0)),
        TickId(0),
        ActivationConstraint::None,
        CollisionStrategy::PointerWithin,
        None,
    );

    assert_eq!(out.over, Some(DndItemId(2)));
    assert_eq!(out.collisions.len(), 2);
    assert_eq!(out.collisions[0].id, DndItemId(2));
    assert_eq!(out.collisions[1].id, DndItemId(1));
}

#[test]
fn controller_update_matches_headless_frame_output() {
    let mut app = Application::new();
    let svc = mk_service(&mut app);
    let window = fret_core::AppWindowId::default();
    let frame = FrameId(1);
    let scope = DndScopeId(9);
    let kind = DragKindId(4);
    let pointer = PointerId(0);
    let pointer_position = Point::new(Px(95.0), Px(5.0));
    let autoscroll = Some((
        rect(0.0, 0.0, 100.0, 20.0),
        AutoScrollConfig {
            margin_px: 10.0,
            min_speed_px_per_tick: 0.0,
            max_speed_px_per_tick: 10.0,
        },
    ));

    register_droppable_rect_in_scope(
        app.models_mut(),
        &svc,
        window,
        frame,
        scope,
        DndItemId(1),
        rect(0.0, 0.0, 10.0, 10.0),
        0,
        false,
    );
    register_droppable_rect_in_scope(
        app.models_mut(),
        &svc,
        window,
        frame,
        scope,
        DndItemId(2),
        rect(90.0, 0.0, 10.0, 10.0),
        0,
        false,
    );

    let _ = handle_pointer_down_in_scope(
        app.models_mut(),
        &svc,
        window,
        frame,
        kind,
        scope,
        pointer,
        Point::new(Px(0.0), Px(0.0)),
        TickId(0),
        ActivationConstraint::None,
        CollisionStrategy::ClosestCenter,
        autoscroll,
    );

    let out = handle_pointer_move_in_scope(
        app.models_mut(),
        &svc,
        window,
        frame,
        kind,
        scope,
        pointer,
        pointer_position,
        TickId(1),
        ActivationConstraint::None,
        CollisionStrategy::ClosestCenter,
        autoscroll,
    );

    let expected = compute_dnd_frame(
        &RegistrySnapshot {
            draggables: vec![],
            droppables: vec![
                Droppable {
                    id: DndItemId(1),
                    rect: rect(0.0, 0.0, 10.0, 10.0),
                    disabled: false,
                    z_index: 0,
                },
                Droppable {
                    id: DndItemId(2),
                    rect: rect(90.0, 0.0, 10.0, 10.0),
                    disabled: false,
                    z_index: 0,
                },
            ],
        },
        pointer_position,
        CollisionStrategy::ClosestCenter,
        autoscroll,
    );

    assert_eq!(out.over, expected.over);
    assert_eq!(out.collisions, expected.collisions);
    assert_eq!(out.autoscroll, expected.autoscroll);
}

#[test]
fn forwarders_can_prevent_activation_for_text_inputs_and_nested_pressables() {
    for (pointer, child) in [
        (PointerId(41), ForwarderChild::TextInput),
        (PointerId(42), ForwarderChild::Pressable),
    ] {
        let mut app = Application::new();
        let svc = mk_service(&mut app);
        let mut ui = UiTree::new();
        let mut services = FakeUiServices;
        let (region, inside) = render_forwarder_harness(
            &mut app,
            &mut ui,
            &mut services,
            svc.clone(),
            FrameId(1),
            DndPointerForwardersConfig::for_kind(DragKindId(21))
                .prevent_activation_on_text_input(true)
                .prevent_activation_on_pressable_descendant(true),
            child,
        );

        let child_node = ui
            .children(region)
            .into_iter()
            .next()
            .expect("text-input and pressable fixtures should mount one child node");
        let hit = ui
            .debug_hit_test(inside)
            .hit
            .expect("fixture point should hit the mounted child subtree");
        assert!(
            ui.debug_node_path(hit).contains(&child_node),
            "fixture point should route through the declared {child:?} child; region={region:?} child_node={child_node:?} hit={hit:?} path={:?}",
            ui.debug_node_path(hit)
        );

        dispatch_pointer_down(
            &mut ui,
            &mut app,
            &mut services,
            pointer,
            PointerType::Mouse,
            TickId(1),
            inside,
        );
        let hit_path = ui.debug_node_path(hit);
        let hit_elements = hit_path
            .iter()
            .map(|node| (*node, ui.debug_node_element(*node)))
            .collect::<Vec<_>>();

        let captured = ui.captured_for(pointer);
        match child {
            ForwarderChild::TextInput => assert_eq!(
                captured, None,
                "text-input descendants should prevent DnD pointer capture; region={region:?} child_node={child_node:?} hit={hit:?} path={hit_path:?} elements={hit_elements:?}"
            ),
            ForwarderChild::Pressable => assert_eq!(
                captured,
                Some(child_node),
                "pressable descendants should retain their own click-lifecycle capture without giving capture to the DnD region; region={region:?} child_node={child_node:?} hit={hit:?} path={hit_path:?} elements={hit_elements:?}"
            ),
            ForwarderChild::None => unreachable!("this loop only exercises interactive children"),
        }
        assert_ne!(
            captured,
            Some(region),
            "prevented DnD activation must not capture the pointer on the forwarder region"
        );
        assert!(!pointer_is_tracking_any_sensor(
            app.models(),
            &svc,
            AppWindowId::default(),
            pointer
        ));
    }

    let mut app = Application::new();
    let svc = mk_service(&mut app);
    let updates = Arc::new(Mutex::new(Vec::new()));
    let updates_for_handler = updates.clone();
    let mut ui = UiTree::new();
    let mut services = FakeUiServices;
    let (region, inside) = render_forwarder_harness(
        &mut app,
        &mut ui,
        &mut services,
        svc.clone(),
        FrameId(1),
        DndPointerForwardersConfig::for_kind(DragKindId(21))
            .prevent_activation_on_text_input(true)
            .prevent_activation_on_pressable_descendant(true)
            .on_update(Arc::new(move |action_cx, update| {
                updates_for_handler
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .push((action_cx.window(), update.sensor));
            })),
        ForwarderChild::None,
    );

    let pointer_up = PointerId(43);
    dispatch_pointer_down(
        &mut ui,
        &mut app,
        &mut services,
        pointer_up,
        PointerType::Mouse,
        TickId(2),
        inside,
    );
    assert_eq!(ui.captured_for(pointer_up), Some(region));
    assert!(pointer_is_tracking_any_sensor(
        app.models(),
        &svc,
        AppWindowId::default(),
        pointer_up
    ));

    dispatch_pointer_up(
        &mut ui,
        &mut app,
        &mut services,
        pointer_up,
        PointerType::Mouse,
        TickId(3),
        inside,
    );
    assert_eq!(ui.captured_for(pointer_up), None);
    assert!(!pointer_is_tracking_any_sensor(
        app.models(),
        &svc,
        AppWindowId::default(),
        pointer_up
    ));

    let pointer_cancel = PointerId(44);
    dispatch_pointer_down(
        &mut ui,
        &mut app,
        &mut services,
        pointer_cancel,
        PointerType::Mouse,
        TickId(4),
        inside,
    );
    assert_eq!(ui.captured_for(pointer_cancel), Some(region));
    dispatch_pointer_cancel(
        &mut ui,
        &mut app,
        &mut services,
        pointer_cancel,
        PointerType::Mouse,
        TickId(5),
        inside,
    );
    assert_eq!(ui.captured_for(pointer_cancel), None);
    assert!(!pointer_is_tracking_any_sensor(
        app.models(),
        &svc,
        AppWindowId::default(),
        pointer_cancel
    ));

    let updates = updates.lock().unwrap_or_else(|error| error.into_inner());
    assert!(!updates.is_empty());
    assert!(
        updates
            .iter()
            .all(|(window, _)| *window == AppWindowId::default())
    );
}

#[test]
fn forwarders_support_custom_prevent_activation_hooks() {
    let mut app = Application::new();
    let svc = mk_service(&mut app);
    let pointer = PointerId(52);
    let seen_context = Arc::new(Mutex::new(None));
    let seen_context_for_handler = seen_context.clone();
    let mut ui = UiTree::new();
    let mut services = FakeUiServices;
    let (region, inside) = render_forwarder_harness(
        &mut app,
        &mut ui,
        &mut services,
        svc.clone(),
        FrameId(1),
        DndPointerForwardersConfig::for_kind(DragKindId(22)).prevent_activation(Arc::new(
            move |action_cx, down| {
                *seen_context_for_handler
                    .lock()
                    .unwrap_or_else(|error| error.into_inner()) =
                    Some((action_cx.window(), action_cx.bounds()));
                down.pointer_type == PointerType::Pen
            },
        )),
        ForwarderChild::None,
    );

    dispatch_pointer_down(
        &mut ui,
        &mut app,
        &mut services,
        pointer,
        PointerType::Pen,
        TickId(1),
        inside,
    );

    assert_eq!(ui.captured_for(pointer), None);
    assert!(!pointer_is_tracking_any_sensor(
        app.models(),
        &svc,
        AppWindowId::default(),
        pointer
    ));
    let region_bounds = ui
        .debug_node_bounds(region)
        .expect("pointer region should have bounds");
    assert_eq!(
        *seen_context
            .lock()
            .unwrap_or_else(|error| error.into_inner()),
        Some((AppWindowId::default(), region_bounds))
    );
}

#[test]
fn forwarders_resolve_pointer_specific_activation_constraints() {
    let mut app = Application::new();
    let svc = mk_service(&mut app);
    let update_model = app.models_mut().insert(DndUpdate::pending());
    let mut ui = UiTree::new();
    let mut services = FakeUiServices;
    let (_region, inside) = render_forwarder_harness(
        &mut app,
        &mut ui,
        &mut services,
        svc,
        FrameId(1),
        DndPointerForwardersConfig::for_kind(DragKindId(23))
            .activation_constraint(ActivationConstraint::None)
            .touch_activation_constraint(ActivationConstraint::DelayTicks { ticks: 3 })
            .update_model(update_model.clone()),
        ForwarderChild::None,
    );

    let mouse_pointer = PointerId(61);
    dispatch_pointer_down(
        &mut ui,
        &mut app,
        &mut services,
        mouse_pointer,
        PointerType::Mouse,
        TickId(10),
        inside,
    );
    dispatch_pointer_move(
        &mut ui,
        &mut app,
        &mut services,
        mouse_pointer,
        PointerType::Mouse,
        TickId(11),
        inside,
    );
    let mouse_update = app
        .models()
        .read(&update_model, |value| value.clone())
        .expect("mouse update should be recorded");
    assert!(matches!(
        mouse_update.sensor,
        SensorOutput::DragStart { .. } | SensorOutput::DragMove { .. }
    ));
    dispatch_pointer_up(
        &mut ui,
        &mut app,
        &mut services,
        mouse_pointer,
        PointerType::Mouse,
        TickId(12),
        inside,
    );
    assert_eq!(ui.captured_for(mouse_pointer), None);

    let touch_pointer = PointerId(62);
    dispatch_pointer_down(
        &mut ui,
        &mut app,
        &mut services,
        touch_pointer,
        PointerType::Touch,
        TickId(20),
        inside,
    );
    dispatch_pointer_move(
        &mut ui,
        &mut app,
        &mut services,
        touch_pointer,
        PointerType::Touch,
        TickId(21),
        inside,
    );
    let pending_touch_update = app
        .models()
        .read(&update_model, |value| value.clone())
        .expect("touch update should be recorded");
    assert!(matches!(pending_touch_update.sensor, SensorOutput::Pending));

    dispatch_pointer_move(
        &mut ui,
        &mut app,
        &mut services,
        touch_pointer,
        PointerType::Touch,
        TickId(23),
        inside,
    );
    let activated_touch_update = app
        .models()
        .read(&update_model, |value| value.clone())
        .expect("touch activation update should be recorded");
    assert!(matches!(
        activated_touch_update.sensor,
        SensorOutput::DragStart { .. } | SensorOutput::DragMove { .. }
    ));
    dispatch_pointer_cancel(
        &mut ui,
        &mut app,
        &mut services,
        touch_pointer,
        PointerType::Touch,
        TickId(24),
        inside,
    );
    assert_eq!(ui.captured_for(touch_pointer), None);
}
