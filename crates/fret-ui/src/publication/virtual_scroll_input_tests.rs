//! Placement-local input coverage for an ordinary published virtual list.

use super::*;
use crate::virtual_list::{VirtualListBinding, VirtualRowMembership};
use fret_core::{Event, PointerEvent, PointerId, PointerType};

const ROOT_NAME: &str = "virtual-scroll-input-owner";

struct TwoInputLists {
    list: Entity<PlacementVirtualList>,
}

impl View for TwoInputLists {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        ElementNode::new(crate::element::ElementKind::Stack(StackProps {
            layout: crate::element::LayoutStyle {
                size: crate::element::SizeStyle {
                    width: crate::element::Length::Px(Px(640.0)),
                    height: crate::element::Length::Px(Px(195.0)),
                    ..Default::default()
                },
                ..Default::default()
            },
        }))
        .keyed_child("first", self.list.clone())
        .keyed_child("second", self.list.clone())
    }
}

struct VirtualScrollInputFixture {
    root: Entity<TwoInputLists>,
    row_renders: Rc<Cell<usize>>,
    binding: VirtualListBinding,
    unrelated: VirtualListBinding,
    root_placement: ViewPlacementId,
    position: Point,
    membership: Arc<[VirtualRowMembership]>,
}

fn publish_warmed_virtual_scroll_input_fixture(
    app: &mut Application,
    window: AppWindowId,
    windows: &mut WindowUiRuntime,
    bounds: Rect,
) -> VirtualScrollInputFixture {
    let row_renders = Rc::new(Cell::new(0));
    let mut list_view = PlacementVirtualList::new(
        Arc::<[crate::ItemKey]>::from_iter(0..100),
        Rc::clone(&row_renders),
    );
    list_view.options = VirtualListOptions::fixed(Px(10.0), 0);
    let list = app.new_entity(list_view).unwrap();
    let root = app.new_entity(TwoInputLists { list }).unwrap();

    // The first layout discovers the viewport; the next publication authors its membership.
    for pass in 0..2 {
        if pass > 0 {
            app.advance_frame();
        }
        windows
            .publish_window(
                app,
                &mut FakeUiServices,
                window,
                bounds,
                ROOT_NAME,
                root.clone(),
            )
            .unwrap();
        windows
            .layout_window(app, window, &mut FakeUiServices, bounds, 1.0)
            .unwrap();
        if pass == 0 {
            app.take_invalidated_view_placements();
        }
    }

    let product = current_product(windows, app, window);
    assert_eq!(product.candidate.virtual_windows.len(), 2);
    assert_eq!(
        product.retained_field_inventory(None),
        WindowUiProductInventory::Complete
    );
    let unrelated_placement = coordinate_for_key(product, "first").placement;
    let unrelated = product
        .candidate
        .virtual_windows
        .values()
        .find(|list| list.binding.placement == unrelated_placement)
        .expect("the keyed first occurrence owns its own virtual window")
        .binding;
    // Stack child order places the second occurrence above the first for pointer dispatch.
    let target = product
        .candidate
        .virtual_windows
        .values()
        .find(|list| list.binding.placement != unrelated_placement)
        .expect("the topmost second occurrence owns a distinct virtual window");
    let binding = target.binding;
    let root_placement = coordinate_for_entity(product, &root).unwrap().placement;
    assert_ne!(binding.placement, unrelated.placement);
    assert_ne!(binding.placement, root_placement);

    for list in product.candidate.virtual_windows.values() {
        assert_eq!(list.binding.publication, product.id);
        let node = product
            .candidate
            .frame
            .instances
            .node_for_element(list.binding.element)
            .unwrap();
        let rect = product.candidate.tree.node_bounds(node).unwrap();
        assert_eq!(rect.size, Size::new(Px(640.0), Px(195.0)));
        let state = product
            ._element_state
            .virtual_list_state(list.binding.element)
            .expect("normal publication and layout create the exact receiver state");
        assert!(state.has_final_viewport);
        // The receiver retains only its scroll axis; the laid-out node owns cross-axis geometry.
        assert_eq!(state.viewport_h, Px(195.0));
        assert_eq!(state.offset_y, Px(0.0));
        let visible = state
            .metrics
            .visible_range(state.offset_y, state.viewport_h, 0)
            .unwrap();
        assert_eq!((visible.start_index, visible.end_index), (0, 19));
        assert!(list.membership_covers(Some(visible)));
        assert!(list.has_exact_rendered_membership());
        assert_eq!(list.active.len(), 20);
        let output = product
            .candidate
            .tree
            .virtual_list_prepaint_window(node)
            .expect("setup prepaint records the converged visible membership");
        assert_eq!(output.binding, Some(list.binding));
        assert!(output.membership_covers_requested_range);
    }

    let node = product
        .candidate
        .frame
        .instances
        .node_for_element(binding.element)
        .unwrap();
    let rect = product.candidate.tree.node_bounds(node).unwrap();
    assert!(rect.size.width.0 > 10.0 && rect.size.height.0 > 10.0);
    let fixture = VirtualScrollInputFixture {
        root,
        row_renders,
        binding,
        unrelated,
        root_placement,
        position: Point::new(rect.origin.x + Px(5.0), rect.origin.y + Px(5.0)),
        membership: Arc::clone(&target.active),
    };
    assert!(
        app.take_invalidated_view_placements().is_empty(),
        "the warmed setup must converge before input assertions begin"
    );
    fixture
}

fn wheel(position: Point, delta_y: f32) -> Event {
    Event::Pointer(PointerEvent::Wheel {
        pointer_id: PointerId(0),
        position,
        delta: Point::new(Px(0.0), Px(delta_y)),
        modifiers: Default::default(),
        pointer_type: PointerType::Mouse,
    })
}

#[test]
fn wheel_outside_published_membership_invalidates_only_its_current_list_before_prepaint() {
    let (mut app, window, mut windows, mut bounds) = setup();
    bounds.size.height = Px(195.0);
    let fixture =
        publish_warmed_virtual_scroll_input_fixture(&mut app, window, &mut windows, bounds);
    let renders_before_input = fixture.row_renders.get();

    windows
        .dispatch_window_event(
            &mut app,
            window,
            &mut FakeUiServices,
            &wheel(fixture.position, -220.0),
        )
        .unwrap();

    // Observe input's scheduling before any further layout, prepaint, or publication.
    let invalidated = app.take_invalidated_view_placements();
    assert_eq!(invalidated.len(), 1);
    assert_eq!(invalidated[0].publication_id(), fixture.binding.publication);
    assert_eq!(invalidated[0].placement_id(), fixture.binding.placement);
    assert_ne!(invalidated[0].placement_id(), fixture.unrelated.placement);
    assert_ne!(invalidated[0].placement_id(), fixture.root_placement);
    assert_eq!(fixture.row_renders.get(), renders_before_input);

    let requested = {
        let product = current_product(&windows, &app, window);
        assert_eq!(product.id, fixture.binding.publication);
        let list = &product.candidate.virtual_windows[&fixture.binding.element];
        assert_eq!(list.active.as_ref(), fixture.membership.as_ref());
        let state = product
            ._element_state
            .virtual_list_state(fixture.binding.element)
            .unwrap();
        assert_eq!(state.offset_y, Px(220.0));
        let requested = state
            .metrics
            .visible_range(state.offset_y, state.viewport_h, 0)
            .unwrap();
        assert_eq!((requested.start_index, requested.end_index), (22, 41));
        assert!(!list.membership_covers(Some(requested)));
        assert_eq!(
            product
                ._element_state
                .virtual_list_state(fixture.unrelated.element)
                .unwrap()
                .offset_y,
            Px(0.0)
        );
        requested
    };

    // A single normal republication must cover input's offset without a prepaint repair cycle.
    let replacement = windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            ROOT_NAME,
            fixture.root.clone(),
        )
        .unwrap();
    assert_ne!(replacement, fixture.binding.publication);
    let product = current_product(&windows, &app, window);
    let list = &product.candidate.virtual_windows[&fixture.binding.element];
    assert_eq!(list.binding.publication, replacement);
    assert_eq!(list.binding.placement, fixture.binding.placement);
    assert!(list.membership_covers(Some(requested)));
    assert!(list.has_exact_rendered_membership());
    assert_eq!(list.active.len(), 20);

    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
}

#[test]
fn wheel_within_published_membership_or_clamped_at_start_does_not_invalidate_authoring() {
    let (mut app, window, mut windows, mut bounds) = setup();
    bounds.size.height = Px(195.0);
    let fixture =
        publish_warmed_virtual_scroll_input_fixture(&mut app, window, &mut windows, bounds);
    let renders_before_input = fixture.row_renders.get();

    // Include both a consumed small movement and wheel input that cannot move at the edge.
    for (delta_y, expected_offset) in [(-1.0, 1.0), (40.0, 0.0), (40.0, 0.0)] {
        windows
            .dispatch_window_event(
                &mut app,
                window,
                &mut FakeUiServices,
                &wheel(fixture.position, delta_y),
            )
            .unwrap();

        assert!(
            app.take_invalidated_view_placements().is_empty(),
            "wheel delta {delta_y} needs no new visible membership"
        );
        assert_eq!(fixture.row_renders.get(), renders_before_input);
        let product = current_product(&windows, &app, window);
        assert_eq!(product.id, fixture.binding.publication);
        let list = &product.candidate.virtual_windows[&fixture.binding.element];
        assert_eq!(list.active.as_ref(), fixture.membership.as_ref());
        let state = product
            ._element_state
            .virtual_list_state(fixture.binding.element)
            .unwrap();
        assert_eq!(state.offset_y, Px(expected_offset));
        let visible = state
            .metrics
            .visible_range(state.offset_y, state.viewport_h, 0)
            .unwrap();
        assert!(list.membership_covers(Some(visible)));
        assert_eq!(
            product
                ._element_state
                .virtual_list_state(fixture.unrelated.element)
                .unwrap()
                .offset_y,
            Px(0.0)
        );
    }

    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
}
