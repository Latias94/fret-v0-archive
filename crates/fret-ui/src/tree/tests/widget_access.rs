use super::*;

fn pointer_down_snapshot() -> PointerDownSnapshot {
    PointerDownSnapshot {
        position: fret_core::Point::default(),
        hit_is_text_input: true,
        hit_is_pressable: false,
        hit_pressable_target: None,
        hit_pressable_target_in_descendant_subtree: false,
    }
}

#[test]
fn terminal_cleanup_is_exact_by_button_and_pointer() {
    let mut ui = UiTree::new();
    let node = ui.create_node(TestStack);

    ui.pointer_gestures.record(
        node,
        fret_core::PointerId(1),
        fret_core::MouseButton::Left,
        pointer_down_snapshot(),
    );
    ui.pointer_gestures.record(
        node,
        fret_core::PointerId(1),
        fret_core::MouseButton::Right,
        PointerDownSnapshot {
            position: fret_core::Point::default(),
            hit_is_text_input: false,
            hit_is_pressable: true,
            hit_pressable_target: None,
            hit_pressable_target_in_descendant_subtree: false,
        },
    );
    ui.pointer_gestures.record(
        node,
        fret_core::PointerId(2),
        fret_core::MouseButton::Left,
        PointerDownSnapshot {
            position: fret_core::Point::default(),
            hit_is_text_input: false,
            hit_is_pressable: true,
            hit_pressable_target: None,
            hit_pressable_target_in_descendant_subtree: false,
        },
    );

    ui.pointer_gestures
        .finish_up(fret_core::PointerId(1), fret_core::MouseButton::Left);
    assert_eq!(ui.pointer_gestures.active_entry_count_for_node(node), 2);
    assert!(
        ui.pointer_gestures
            .take(node, fret_core::PointerId(1), fret_core::MouseButton::Left)
            .is_none()
    );
    assert!(
        ui.pointer_gestures
            .take(node, fret_core::PointerId(1), fret_core::MouseButton::Right)
            .is_some_and(|down| down.hit_is_pressable)
    );

    ui.pointer_gestures.finish_cancel(fret_core::PointerId(1));
    assert!(
        ui.pointer_gestures
            .take(node, fret_core::PointerId(1), fret_core::MouseButton::Right)
            .is_none()
    );
    assert!(
        ui.pointer_gestures
            .take(node, fret_core::PointerId(2), fret_core::MouseButton::Left)
            .is_some_and(|down| down.hit_is_pressable)
    );
}

#[test]
fn removing_an_owner_preserves_other_owners_of_the_same_gesture() {
    let mut ui = UiTree::new();
    let outer = ui.create_node(TestStack);
    let inner = ui.create_node(TestStack);

    ui.pointer_gestures.record(
        outer,
        fret_core::PointerId(3),
        fret_core::MouseButton::Left,
        pointer_down_snapshot(),
    );
    ui.pointer_gestures.record(
        inner,
        fret_core::PointerId(3),
        fret_core::MouseButton::Left,
        PointerDownSnapshot {
            position: fret_core::Point::default(),
            hit_is_text_input: false,
            hit_is_pressable: true,
            hit_pressable_target: None,
            hit_pressable_target_in_descendant_subtree: false,
        },
    );
    ui.pointer_gestures.remove_node(outer);

    assert_eq!(ui.pointer_gestures.active_entry_count_for_node(outer), 0);
    assert_eq!(ui.pointer_gestures.active_entry_count_for_node(inner), 1);
    assert!(
        ui.pointer_gestures
            .take(inner, fret_core::PointerId(3), fret_core::MouseButton::Left)
            .is_some_and(|down| down.hit_is_pressable)
    );
}

#[test]
fn touch_pan_tracks_threshold_delta_capture_and_terminal_cleanup() {
    let mut ui = UiTree::new();
    let outer = ui.create_node(TestStack);
    let inner = ui.create_node(TestStack);
    let pointer_id = fret_core::PointerId(4);

    ui.pointer_gestures.begin_touch_pan(
        outer,
        pointer_id,
        fret_core::Point::new(fret_core::Px(10.0), fret_core::Px(10.0)),
    );
    ui.pointer_gestures.begin_touch_pan(
        inner,
        pointer_id,
        fret_core::Point::new(fret_core::Px(10.0), fret_core::Px(10.0)),
    );

    assert_eq!(
        ui.pointer_gestures.update_touch_pan(
            inner,
            pointer_id,
            fret_core::Point::new(fret_core::Px(15.0), fret_core::Px(10.0)),
            6.0,
        ),
        None,
        "movement below the threshold must not start panning"
    );
    assert_eq!(
        ui.pointer_gestures.update_touch_pan(
            inner,
            pointer_id,
            fret_core::Point::new(fret_core::Px(18.0), fret_core::Px(10.0)),
            6.0,
        ),
        Some(fret_core::Point::new(
            fret_core::Px(3.0),
            fret_core::Px(0.0),
        )),
        "the first pan delta must start at the previous move position"
    );
    ui.pointer_gestures
        .mark_touch_pan_captured(inner, pointer_id);
    assert!(
        ui.pointer_gestures.finish_touch_pan(inner, pointer_id),
        "finishing an owner must report whether it acquired pointer capture"
    );
    assert_eq!(ui.pointer_gestures.active_entry_count_for_node(outer), 1);
    assert_eq!(ui.pointer_gestures.active_entry_count_for_node(inner), 0);

    ui.pointer_gestures.begin_touch_pan(
        inner,
        pointer_id,
        fret_core::Point::new(fret_core::Px(18.0), fret_core::Px(10.0)),
    );
    ui.pointer_gestures
        .mark_touch_pan_captured(inner, pointer_id);

    ui.pointer_gestures
        .finish_up(pointer_id, fret_core::MouseButton::Left);
    assert_eq!(ui.pointer_gestures.active_entry_count_for_node(outer), 0);
    assert_eq!(ui.pointer_gestures.active_entry_count_for_node(inner), 0);
    assert!(
        !ui.pointer_gestures.finish_touch_pan(inner, pointer_id),
        "terminal cleanup must remove captured touch-pan state even if an owner handler is skipped"
    );
}

#[test]
fn touch_pan_survives_same_owner_kind_and_cancels_on_direct_kind_transition() {
    let mut ui = UiTree::new();
    let node = ui.create_node(TestStack);
    let pointer_id = fret_core::PointerId(5);

    ui.pointer_gestures.begin_touch_pan(
        node,
        pointer_id,
        fret_core::Point::new(fret_core::Px(4.0), fret_core::Px(8.0)),
    );
    ui.sync_node_pointer_gesture_owner(
        node,
        Some(PointerGestureOwnerKind::Scroll),
        Some(PointerGestureOwnerKind::Scroll),
    );
    assert_eq!(ui.pointer_gestures.active_entry_count_for_node(node), 1);

    ui.sync_node_pointer_gesture_owner(
        node,
        Some(PointerGestureOwnerKind::Scroll),
        Some(PointerGestureOwnerKind::VirtualList),
    );
    assert_eq!(ui.pointer_gestures.active_entry_count_for_node(node), 0);
}

#[test]
fn widget_restores_before_panic_resumes() {
    let mut ui = UiTree::new();
    let node = ui.create_node(TestStack);

    let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _: () = ui.with_node_kernel_mut(node, |_widget, _tree| {
            panic!("injected widget event panic");
        });
    }));
    assert!(
        panic.is_err(),
        "the injected panic must resume to the caller"
    );

    assert!(ui.with_node_kernel_mut(node, |_widget, _tree| true));
}

#[test]
fn removing_a_node_prunes_its_pointer_gesture_owner() {
    let mut ui = UiTree::new();
    let root = ui.create_node(TestStack);
    let node = ui.create_node(TestStack);
    ui.set_root(root);
    ui.add_child(root, node);
    ui.pointer_gestures.record(
        node,
        fret_core::PointerId(15),
        fret_core::MouseButton::Left,
        pointer_down_snapshot(),
    );
    assert_eq!(ui.pointer_gestures.active_entry_count_for_node(node), 1);

    let mut services = FakeUiServices;
    assert_eq!(ui.remove_subtree(&mut services, node), vec![node]);
    assert_eq!(ui.pointer_gestures.active_entry_count_for_node(node), 0);
}

#[test]
fn element_rebind_prunes_its_pointer_gesture_owner() {
    let mut ui = UiTree::new();
    let node = ui.create_node(TestStack);
    let old_element = crate::elements::GlobalElementId(0xC0DE);
    let new_element = crate::elements::GlobalElementId(0xC0DF);

    ui.set_node_element(node, Some(old_element));
    ui.pointer_gestures.record(
        node,
        fret_core::PointerId(16),
        fret_core::MouseButton::Left,
        pointer_down_snapshot(),
    );

    ui.set_node_element(node, Some(old_element));
    assert_eq!(ui.pointer_gestures.active_entry_count_for_node(node), 1);

    ui.set_node_element(node, Some(new_element));
    assert_eq!(ui.pointer_gestures.active_entry_count_for_node(node), 0);
}

#[test]
fn retained_element_record_updates_kind_without_rebinding_identity() {
    let mut ui = UiTree::new();
    let element = crate::elements::GlobalElementId(0xD001);
    let initial = crate::declarative::ElementRecord::new(
        element,
        crate::declarative::KernelElementKind::Spacer,
    );
    let node = ui.create_element_node(initial);
    ui.set_root(node);
    let stable = ui
        .stable_node_handle_for_node(node)
        .expect("the mounted element node has a stable identity handle");

    let changed_kind = crate::declarative::ElementRecord::new(
        element,
        crate::declarative::KernelElementKind::Text,
    );
    ui.set_node_element_record(node, changed_kind);

    assert_eq!(ui.node_element_record(node), Some(changed_kind));
    assert!(
        stable.is_current(&ui),
        "changing a sealed behavior kind must not impersonate an element identity rebind"
    );

    let rebound = crate::declarative::ElementRecord::new(
        crate::elements::GlobalElementId(0xD002),
        crate::declarative::KernelElementKind::Text,
    );
    ui.set_node_element_record(node, rebound);

    assert_eq!(ui.node_element_record(node), Some(rebound));
    assert!(
        !stable.is_current(&ui),
        "changing retained element identity must invalidate the old stable binding"
    );

    ui.set_node_element(node, Some(crate::elements::GlobalElementId(0xD003)));
    let rejected = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        ui.set_node_element_record(
            node,
            crate::declarative::ElementRecord::new(
                crate::elements::GlobalElementId(0xD004),
                crate::declarative::KernelElementKind::Stack,
            ),
        );
    }));
    assert!(
        rejected.is_err(),
        "a split record/index projection must panic"
    );
    assert_eq!(
        ui.node_element_record(node),
        Some(rebound),
        "validation must run before mutating the retained record"
    );
}

#[test]
#[should_panic(expected = "cannot install")]
fn retained_element_record_rejects_a_non_element_node() {
    let mut ui = UiTree::new();
    let node = ui.create_node(TestStack);
    ui.set_node_element_record(
        node,
        crate::declarative::ElementRecord::new(
            crate::elements::GlobalElementId(0xD003),
            crate::declarative::KernelElementKind::Spacer,
        ),
    );
}

#[test]
fn rebinding_a_tree_to_a_new_window_clears_pointer_gesture_owners() {
    let mut ui = UiTree::new();
    let node = ui.create_node(TestStack);
    let window_a = fret_core::AppWindowId::from(slotmap::KeyData::from_ffi(0x901));
    let window_b = fret_core::AppWindowId::from(slotmap::KeyData::from_ffi(0x902));

    ui.set_window(window_a);
    ui.pointer_gestures.record(
        node,
        fret_core::PointerId(17),
        fret_core::MouseButton::Left,
        pointer_down_snapshot(),
    );
    assert_eq!(ui.pointer_gestures.active_entry_count_for_node(node), 1);

    ui.set_window(window_b);

    assert_eq!(ui.pointer_gestures.active_entry_count_for_node(node), 0);
    assert!(
        ui.pointer_gestures
            .take(node, fret_core::PointerId(17), fret_core::MouseButton::Left)
            .is_none(),
        "a terminal event in a new window must not consume the prior window's down snapshot"
    );
}

#[test]
fn detached_or_inactive_input_owners_cannot_reuse_pointer_gestures() {
    let mut ui = UiTree::new();
    let base_root = ui.create_node(TestStack);
    let base_child = ui.create_node(TestStack);
    let replacement_root = ui.create_node(TestStack);
    let overlay_root = ui.create_node(TestStack);
    let overlay_child = ui.create_node(TestStack);

    ui.set_children(base_root, vec![base_child]);
    ui.set_children(overlay_root, vec![overlay_child]);
    ui.set_root(base_root);

    ui.pointer_gestures.record(
        base_child,
        fret_core::PointerId(18),
        fret_core::MouseButton::Left,
        pointer_down_snapshot(),
    );
    ui.set_children(base_root, Vec::new());
    assert_eq!(
        ui.pointer_gestures.active_entry_count_for_node(base_child),
        0
    );

    ui.set_children(base_root, vec![base_child]);
    ui.pointer_gestures.record(
        base_child,
        fret_core::PointerId(19),
        fret_core::MouseButton::Left,
        pointer_down_snapshot(),
    );
    ui.set_root(replacement_root);
    assert_eq!(
        ui.pointer_gestures.active_entry_count_for_node(base_child),
        0
    );

    let overlay = ui.push_overlay_root(overlay_root, false);
    ui.pointer_gestures.record(
        overlay_child,
        fret_core::PointerId(20),
        fret_core::MouseButton::Left,
        pointer_down_snapshot(),
    );
    ui.set_layer_visible(overlay, false);
    assert_eq!(
        ui.pointer_gestures
            .active_entry_count_for_node(overlay_child),
        0
    );

    ui.set_layer_visible(overlay, true);
    ui.pointer_gestures.record(
        overlay_child,
        fret_core::PointerId(21),
        fret_core::MouseButton::Left,
        pointer_down_snapshot(),
    );
    ui.set_layer_hit_testable(overlay, false);
    assert_eq!(
        ui.pointer_gestures
            .active_entry_count_for_node(overlay_child),
        0
    );

    ui.set_layer_hit_testable(overlay, true);
    ui.pointer_gestures.record(
        replacement_root,
        fret_core::PointerId(22),
        fret_core::MouseButton::Left,
        pointer_down_snapshot(),
    );
    let blocking_root = ui.create_node(TestStack);
    let _blocking = ui.push_overlay_root(blocking_root, true);
    assert_eq!(
        ui.pointer_gestures
            .active_entry_count_for_node(replacement_root),
        0,
        "a newly active input barrier invalidates underlay gesture ownership"
    );
}
