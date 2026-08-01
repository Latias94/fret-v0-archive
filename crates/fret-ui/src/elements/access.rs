use std::any::Any;
use std::collections::HashSet;

use fret_core::{AppWindowId, NodeId};

use crate::action::LayerInteractionActionHooks;
use crate::widget::Invalidation;

use fret_runtime::{Application, LegacyGlobalId, ModelId, TimerToken};

use super::{ElementRuntime, GlobalElementId, WindowElementState};

fn update_element_target(
    current_element: &mut Option<GlobalElementId>,
    current_node: &mut Option<NodeId>,
    next_element: Option<GlobalElementId>,
    next_node: Option<NodeId>,
) -> (
    Option<GlobalElementId>,
    Option<NodeId>,
    Option<GlobalElementId>,
    Option<NodeId>,
) {
    let prev_element = *current_element;
    let prev_node = *current_node;

    if prev_element == next_element {
        *current_node = next_node;
        return (None, None, None, None);
    }

    *current_element = next_element;
    *current_node = next_node;
    (prev_element, prev_node, next_element, next_node)
}

pub(crate) fn with_observed_deps_for_element<R>(
    app: &mut Application,
    window: AppWindowId,
    element: GlobalElementId,
    f: impl FnOnce(&[(ModelId, Invalidation)], &[(LegacyGlobalId, Invalidation)]) -> R,
) -> R {
    let frame_id = app.frame_id();
    app.with_global_mut_untracked(ElementRuntime::new, |runtime, _app| {
        runtime.prepare_window_for_frame(window, frame_id);
        runtime
            .for_window_mut(window)
            .with_observed_deps_for_element(element, f)
    })
}

pub(crate) fn observed_deps_presence_copy_into(
    app: &mut Application,
    window: AppWindowId,
    out: &mut HashSet<GlobalElementId>,
) {
    let frame_id = app.frame_id();
    app.with_global_mut_untracked(ElementRuntime::new, |runtime, _app| {
        runtime.prepare_window_for_frame(window, frame_id);
        runtime
            .for_window(window)
            .map(|state| state.observed_deps_presence_copy_into(out))
            .unwrap_or_else(|| out.clear());
    });
}

pub(crate) fn with_element_state<S: Any, R>(
    app: &mut Application,
    window: AppWindowId,
    element: GlobalElementId,
    init: impl FnOnce() -> S,
    f: impl FnOnce(&mut S) -> R,
) -> R {
    let frame_id = app.frame_id();
    let state_kind = app.legacy_element_state_kind_id::<S>();
    app.with_global_mut_untracked(ElementRuntime::new, |runtime, _app| {
        runtime.prepare_window_for_frame(window, frame_id);
        let window_state = runtime.for_window_mut(window);
        window_state.with_state_mut(element, state_kind, init, f)
    })
}

pub(crate) fn with_selectable_text_state<R>(
    app: &mut Application,
    window: AppWindowId,
    element: GlobalElementId,
    f: impl FnOnce(&mut crate::element::SelectableTextState) -> R,
) -> R {
    with_window_state(app, window, |state| {
        state.with_selectable_text_state(element, f)
    })
}

pub(crate) fn with_virtual_list_state<R>(
    app: &mut Application,
    window: AppWindowId,
    element: GlobalElementId,
    f: impl FnOnce(&mut crate::virtual_list::VirtualListState) -> R,
) -> R {
    with_window_state(app, window, |state| {
        state.with_virtual_list_state(element, f)
    })
}

pub(crate) fn with_scroll_state<R>(
    app: &mut Application,
    window: AppWindowId,
    element: GlobalElementId,
    f: impl FnOnce(&mut crate::scroll::ScrollState) -> R,
) -> R {
    with_window_state(app, window, |state| state.with_scroll_state(element, f))
}

pub(crate) fn with_scrollbar_state<R>(
    app: &mut Application,
    window: AppWindowId,
    element: GlobalElementId,
    f: impl FnOnce(&mut crate::element::ScrollbarState) -> R,
) -> R {
    with_window_state(app, window, |state| state.with_scrollbar_state(element, f))
}

#[cfg(test)]
pub(crate) fn try_with_element_state<S: Any, R>(
    app: &mut Application,
    window: AppWindowId,
    element: GlobalElementId,
    f: impl FnOnce(&mut S) -> R,
) -> Option<R> {
    let frame_id = app.frame_id();
    let state_kind = app.legacy_element_state_kind_id_if_registered::<S>();
    app.with_global_mut_untracked(ElementRuntime::new, |runtime, _app| {
        runtime.prepare_window_for_frame(window, frame_id);
        let state_kind = state_kind?;
        let window_state = runtime.for_window_mut(window);
        window_state.try_with_state_mut(element, state_kind, f)
    })
}

pub(crate) fn mark_retained_virtual_list_needs_reconcile_if_present_in_phase(
    phase: &mut crate::window_phase::WindowUiPhase<'_>,
    app: &mut Application,
    window: AppWindowId,
    element: GlobalElementId,
    kind: crate::tree::UiDebugRetainedVirtualListReconcileKind,
) -> bool {
    phase.with_window_state(app, window, |state| {
        if !state.has_retained_virtual_list_host_state(element) {
            return false;
        }
        state.mark_retained_virtual_list_needs_reconcile(element, kind);
        true
    })
}

#[cfg(test)]
pub(crate) fn has_retained_virtual_list_host_state(
    app: &mut Application,
    window: AppWindowId,
    element: GlobalElementId,
) -> bool {
    with_window_state(app, window, |state| {
        state.has_retained_virtual_list_host_state(element)
    })
}

pub(crate) fn with_window_state<R>(
    app: &mut Application,
    window: AppWindowId,
    f: impl FnOnce(&mut WindowElementState) -> R,
) -> R {
    let frame_id = app.frame_id();
    app.with_global_mut_untracked(ElementRuntime::new, |runtime, _app| {
        runtime.prepare_window_for_frame(window, frame_id);
        let window_state = runtime.for_window_mut(window);
        f(window_state)
    })
}

#[cfg(test)]
pub(crate) fn action_route_fallback_roots(
    app: &mut Application,
    window: AppWindowId,
) -> Vec<GlobalElementId> {
    with_window_state(app, window, |st| st.action_route_fallback_roots())
}

pub(crate) fn record_timer_target(
    app: &mut Application,
    window: AppWindowId,
    token: TimerToken,
    target: GlobalElementId,
) {
    let mut phase = crate::window_phase::WindowUiPhase::legacy(Some(window));
    record_timer_target_in_phase(&mut phase, app, window, token, target);
}

pub(crate) fn record_timer_target_in_phase(
    phase: &mut crate::window_phase::WindowUiPhase<'_>,
    app: &mut Application,
    window: AppWindowId,
    token: TimerToken,
    target: GlobalElementId,
) {
    phase.with_window_state(app, window, |st| {
        st.timer_targets.insert(
            token,
            crate::elements::runtime::TimerTarget::Element(target),
        );
    });
}

pub(crate) fn record_timer_target_node(
    app: &mut Application,
    window: AppWindowId,
    token: TimerToken,
    node: NodeId,
) {
    let mut phase = crate::window_phase::WindowUiPhase::legacy(Some(window));
    record_timer_target_node_in_phase(&mut phase, app, window, token, node);
}

pub(crate) fn record_timer_target_node_in_phase(
    phase: &mut crate::window_phase::WindowUiPhase<'_>,
    app: &mut Application,
    window: AppWindowId,
    token: TimerToken,
    node: NodeId,
) {
    phase.with_window_state(app, window, |st| {
        st.timer_targets
            .insert(token, crate::elements::runtime::TimerTarget::Node(node));
    });
}

pub(crate) fn clear_timer_target(app: &mut Application, window: AppWindowId, token: TimerToken) {
    let mut phase = crate::window_phase::WindowUiPhase::legacy(Some(window));
    clear_timer_target_in_phase(&mut phase, app, window, token);
}

pub(crate) fn clear_timer_target_in_phase(
    phase: &mut crate::window_phase::WindowUiPhase<'_>,
    app: &mut Application,
    window: AppWindowId,
    token: TimerToken,
) {
    phase.with_window_state(app, window, |st| {
        st.timer_targets.remove(&token);
    });
}

pub(crate) fn record_transient_event(
    app: &mut Application,
    window: AppWindowId,
    element: GlobalElementId,
    key: u64,
) {
    with_window_state(app, window, |st| {
        st.record_transient_event(element, key);
    });
}

#[cfg(test)]
pub(crate) fn timer_target(
    app: &mut Application,
    window: AppWindowId,
    token: TimerToken,
) -> Option<crate::elements::runtime::TimerTarget> {
    let mut phase = crate::window_phase::WindowUiPhase::legacy(Some(window));
    timer_target_in_phase(&mut phase, app, window, token)
}

pub(crate) fn timer_target_in_phase(
    phase: &mut crate::window_phase::WindowUiPhase<'_>,
    app: &mut Application,
    window: AppWindowId,
    token: TimerToken,
) -> Option<crate::elements::runtime::TimerTarget> {
    phase.with_window_state(app, window, |st| st.timer_targets.get(&token).copied())
}

#[cfg(test)]
pub(crate) fn update_hovered_pressable_with_node(
    app: &mut Application,
    window: AppWindowId,
    next: Option<(GlobalElementId, NodeId)>,
) -> (
    Option<GlobalElementId>,
    Option<NodeId>,
    Option<GlobalElementId>,
    Option<NodeId>,
) {
    let mut phase = crate::window_phase::WindowUiPhase::legacy(Some(window));
    update_hovered_pressable_with_node_in_phase(&mut phase, app, window, next)
}

pub(crate) fn update_hovered_pressable_with_node_in_phase(
    phase: &mut crate::window_phase::WindowUiPhase<'_>,
    app: &mut Application,
    window: AppWindowId,
    next: Option<(GlobalElementId, NodeId)>,
) -> (
    Option<GlobalElementId>,
    Option<NodeId>,
    Option<GlobalElementId>,
    Option<NodeId>,
) {
    phase.with_window_state(app, window, |st| {
        let next_element = next.map(|(element, _)| element);
        let next_node = next.map(|(_, node)| node);
        update_element_target(
            &mut st.hovered_pressable,
            &mut st.hovered_pressable_node,
            next_element,
            next_node,
        )
    })
}

#[cfg(test)]
pub(crate) fn update_hovered_pressable(
    app: &mut Application,
    window: AppWindowId,
    next: Option<GlobalElementId>,
) -> (
    Option<GlobalElementId>,
    Option<NodeId>,
    Option<GlobalElementId>,
    Option<NodeId>,
) {
    let mut phase = crate::window_phase::WindowUiPhase::legacy(Some(window));
    update_hovered_pressable_in_phase(&mut phase, app, window, next)
}

pub(crate) fn update_hovered_pressable_in_phase(
    phase: &mut crate::window_phase::WindowUiPhase<'_>,
    app: &mut Application,
    window: AppWindowId,
    next: Option<GlobalElementId>,
) -> (
    Option<GlobalElementId>,
    Option<NodeId>,
    Option<GlobalElementId>,
    Option<NodeId>,
) {
    phase.with_window_state(app, window, |st| {
        update_element_target(
            &mut st.hovered_pressable,
            &mut st.hovered_pressable_node,
            next,
            None,
        )
    })
}

pub(crate) fn update_hovered_pressable_raw_with_node_in_phase(
    phase: &mut crate::window_phase::WindowUiPhase<'_>,
    app: &mut Application,
    window: AppWindowId,
    next: Option<(GlobalElementId, NodeId)>,
) -> (
    Option<GlobalElementId>,
    Option<NodeId>,
    Option<GlobalElementId>,
    Option<NodeId>,
) {
    phase.with_window_state(app, window, |st| {
        let next_element = next.map(|(element, _)| element);
        let next_node = next.map(|(_, node)| node);
        update_element_target(
            &mut st.hovered_pressable_raw,
            &mut st.hovered_pressable_raw_node,
            next_element,
            next_node,
        )
    })
}

pub(crate) fn update_hovered_pressable_raw_below_barrier_with_node_in_phase(
    phase: &mut crate::window_phase::WindowUiPhase<'_>,
    app: &mut Application,
    window: AppWindowId,
    next: Option<(GlobalElementId, NodeId)>,
) -> (
    Option<GlobalElementId>,
    Option<NodeId>,
    Option<GlobalElementId>,
    Option<NodeId>,
) {
    phase.with_window_state(app, window, |st| {
        let next_element = next.map(|(element, _)| element);
        let next_node = next.map(|(_, node)| node);
        update_element_target(
            &mut st.hovered_pressable_raw_below_barrier,
            &mut st.hovered_pressable_raw_below_barrier_node,
            next_element,
            next_node,
        )
    })
}

pub(crate) fn update_hovered_hover_region_in_phase(
    phase: &mut crate::window_phase::WindowUiPhase<'_>,
    app: &mut Application,
    window: AppWindowId,
    next: Option<GlobalElementId>,
) -> (
    Option<GlobalElementId>,
    Option<NodeId>,
    Option<GlobalElementId>,
    Option<NodeId>,
) {
    phase.with_window_state(app, window, |st| {
        update_element_target(
            &mut st.hovered_hover_region,
            &mut st.hovered_hover_region_node,
            next,
            None,
        )
    })
}

#[cfg(test)]
pub(crate) fn update_hovered_hover_region_with_node(
    app: &mut Application,
    window: AppWindowId,
    next: Option<(GlobalElementId, NodeId)>,
) -> (
    Option<GlobalElementId>,
    Option<NodeId>,
    Option<GlobalElementId>,
    Option<NodeId>,
) {
    let mut phase = crate::window_phase::WindowUiPhase::legacy(Some(window));
    update_hovered_hover_region_with_node_in_phase(&mut phase, app, window, next)
}

pub(crate) fn update_hovered_hover_region_with_node_in_phase(
    phase: &mut crate::window_phase::WindowUiPhase<'_>,
    app: &mut Application,
    window: AppWindowId,
    next: Option<(GlobalElementId, NodeId)>,
) -> (
    Option<GlobalElementId>,
    Option<NodeId>,
    Option<GlobalElementId>,
    Option<NodeId>,
) {
    phase.with_window_state(app, window, |st| {
        let next_element = next.map(|(element, _)| element);
        let next_node = next.map(|(_, node)| node);
        update_element_target(
            &mut st.hovered_hover_region,
            &mut st.hovered_hover_region_node,
            next_element,
            next_node,
        )
    })
}

#[cfg(test)]
pub(crate) fn set_pressed_pressable_with_node(
    app: &mut Application,
    window: AppWindowId,
    pressed: Option<(GlobalElementId, NodeId)>,
) -> Option<NodeId> {
    let mut phase = crate::window_phase::WindowUiPhase::legacy(Some(window));
    set_pressed_pressable_with_node_in_phase(&mut phase, app, window, pressed)
}

pub(crate) fn set_pressed_pressable_with_node_in_phase(
    phase: &mut crate::window_phase::WindowUiPhase<'_>,
    app: &mut Application,
    window: AppWindowId,
    pressed: Option<(GlobalElementId, NodeId)>,
) -> Option<NodeId> {
    phase.with_window_state(app, window, |st| {
        let next_element = pressed.map(|(element, _)| element);
        let next_node = pressed.map(|(_, node)| node);
        let prev_element = st.pressed_pressable;
        let prev_node = st.pressed_pressable_node;
        if prev_element == next_element {
            st.pressed_pressable_node = next_node;
            return None;
        }
        st.pressed_pressable = next_element;
        st.pressed_pressable_node = next_node;
        prev_node
    })
}

#[cfg(test)]
pub(crate) fn set_pressed_pressable(
    app: &mut Application,
    window: AppWindowId,
    pressed: Option<GlobalElementId>,
) -> Option<NodeId> {
    let mut phase = crate::window_phase::WindowUiPhase::legacy(Some(window));
    set_pressed_pressable_in_phase(&mut phase, app, window, pressed)
}

pub(crate) fn set_pressed_pressable_in_phase(
    phase: &mut crate::window_phase::WindowUiPhase<'_>,
    app: &mut Application,
    window: AppWindowId,
    pressed: Option<GlobalElementId>,
) -> Option<NodeId> {
    phase.with_window_state(app, window, |st| {
        let prev = st.pressed_pressable;
        if prev == pressed {
            return None;
        }
        let prev_node = st.pressed_pressable_node;
        st.pressed_pressable = pressed;
        st.pressed_pressable_node = None;
        prev_node
    })
}

#[cfg(test)]
pub(crate) fn is_pressed_pressable(
    app: &mut Application,
    window: AppWindowId,
    element: GlobalElementId,
) -> bool {
    let mut phase = crate::window_phase::WindowUiPhase::legacy(Some(window));
    is_pressed_pressable_in_phase(&mut phase, app, window, element)
}

pub(crate) fn is_pressed_pressable_in_phase(
    phase: &mut crate::window_phase::WindowUiPhase<'_>,
    app: &mut Application,
    window: AppWindowId,
    element: GlobalElementId,
) -> bool {
    phase.with_window_state(app, window, |st| st.pressed_pressable == Some(element))
}

/// Returns `true` if the given element currently has an `on_pointer_move` hook installed for
/// `LayerInteractionRoot`.
///
/// This is intended for diagnostics and cross-crate UI policy tests.
pub fn layer_interaction_has_pointer_move_handler(
    app: &mut Application,
    window: AppWindowId,
    element: GlobalElementId,
) -> bool {
    let state_kind =
        app.legacy_element_state_kind_id_if_registered::<LayerInteractionActionHooks>();
    with_window_state(app, window, |st| {
        let Some(state_kind) = state_kind else {
            return false;
        };
        st.state_any_ref(element, state_kind)
            .and_then(|any| any.downcast_ref::<LayerInteractionActionHooks>())
            .is_some_and(|hooks| hooks.on_pointer_move.is_some())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::strict_runtime::strict_runtime_enabled;
    use slotmap::KeyData;
    #[test]
    fn with_element_state_recovers_from_type_mismatch_in_non_strict_mode() {
        if strict_runtime_enabled() {
            return;
        }

        let mut app = crate::test_host::TestHost::new();
        let window = AppWindowId::default();
        let element = GlobalElementId(1);
        let state_kind = app.legacy_element_state_kind_id::<u32>();

        with_window_state(&mut app, window, |st| {
            st.insert_test_state_box(element, state_kind, Box::new("corrupt".to_string()));
        });

        let out = with_element_state(
            &mut app,
            window,
            element,
            || 0u32,
            |v| {
                *v = 9;
                *v
            },
        );
        assert_eq!(out, 9);

        let out = with_element_state(&mut app, window, element, || 0u32, |v| *v);
        assert_eq!(out, 9);
    }

    #[test]
    fn with_element_state_restores_state_on_panic() {
        let mut app = crate::test_host::TestHost::new();
        let window = AppWindowId::default();
        let element = GlobalElementId(2);

        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            with_element_state(
                &mut app,
                window,
                element,
                || 1u32,
                |v| {
                    *v = 2;
                    panic!("boom");
                },
            );
        }));
        assert!(result.is_err());

        let out = with_element_state(&mut app, window, element, || 0u32, |v| *v);
        assert_eq!(out, 2);
    }

    #[test]
    fn try_with_element_state_miss_does_not_register_a_state_kind() {
        let mut app = crate::test_host::TestHost::new();
        let window = AppWindowId::default();
        let element = GlobalElementId(3);

        assert_eq!(
            app.legacy_element_state_kind_id_if_registered::<u32>(),
            None
        );
        assert_eq!(
            try_with_element_state::<u32, _>(&mut app, window, element, |_| ()),
            None
        );
        assert_eq!(
            app.legacy_element_state_kind_id_if_registered::<u32>(),
            None
        );
    }

    #[test]
    fn unregistered_state_query_still_advances_two_frame_state_aging() {
        let mut app = crate::test_host::TestHost::new();
        let window = AppWindowId::default();
        let element = GlobalElementId(4);

        with_element_state(&mut app, window, element, || 7_u32, |_| {});

        app.advance_frame();
        assert_eq!(
            try_with_element_state::<u64, _>(&mut app, window, element, |_| ()),
            None
        );

        app.advance_frame();
        assert_eq!(
            try_with_element_state::<u64, _>(&mut app, window, element, |_| ()),
            None
        );

        assert_eq!(
            try_with_element_state::<u32, _>(&mut app, window, element, |value| *value),
            None,
            "an unregistered probe must not delay unrelated element-state expiry"
        );
    }

    #[test]
    fn hovered_hover_region_tracks_node_id_for_redraw_on_exit() {
        let mut app = crate::test_host::TestHost::new();
        let window = AppWindowId::default();
        let element = GlobalElementId(1);
        let node = NodeId::from(KeyData::from_ffi(1));

        let (prev_element, prev_node, next_element, next_node) =
            update_hovered_hover_region_with_node(&mut app, window, Some((element, node)));
        assert_eq!(prev_element, None);
        assert_eq!(prev_node, None);
        assert_eq!(next_element, Some(element));
        assert_eq!(next_node, Some(node));

        let (prev_element, prev_node, next_element, next_node) =
            update_hovered_hover_region_with_node(&mut app, window, None);
        assert_eq!(prev_element, Some(element));
        assert_eq!(prev_node, Some(node));
        assert_eq!(next_element, None);
        assert_eq!(next_node, None);
    }

    #[test]
    fn hovered_pressable_clear_uses_latest_node_for_same_element() {
        let mut app = crate::test_host::TestHost::new();
        let window = AppWindowId::default();
        let element = GlobalElementId(11);
        let node_a = NodeId::from(KeyData::from_ffi(11));
        let node_b = NodeId::from(KeyData::from_ffi(12));

        let (_prev_element, _prev_node, next_element, next_node) =
            update_hovered_pressable_with_node(&mut app, window, Some((element, node_a)));
        assert_eq!(next_element, Some(element));
        assert_eq!(next_node, Some(node_a));

        let (prev_element, prev_node, next_element, next_node) =
            update_hovered_pressable_with_node(&mut app, window, Some((element, node_b)));
        assert_eq!(
            (prev_element, prev_node, next_element, next_node),
            (None, None, None, None)
        );

        let (prev_element, prev_node, next_element, next_node) =
            update_hovered_pressable(&mut app, window, None);
        assert_eq!(prev_element, Some(element));
        assert_eq!(prev_node, Some(node_b));
        assert_eq!(next_element, None);
        assert_eq!(next_node, None);
    }

    #[test]
    fn pressed_pressable_clear_uses_latest_node_for_same_element() {
        let mut app = crate::test_host::TestHost::new();
        let window = AppWindowId::default();
        let element = GlobalElementId(21);
        let node_a = NodeId::from(KeyData::from_ffi(21));
        let node_b = NodeId::from(KeyData::from_ffi(22));

        assert_eq!(
            set_pressed_pressable_with_node(&mut app, window, Some((element, node_a))),
            None
        );
        assert_eq!(
            set_pressed_pressable_with_node(&mut app, window, Some((element, node_b))),
            None
        );
        assert_eq!(
            set_pressed_pressable(&mut app, window, None),
            Some(node_b),
            "expected clearing the pressed target to invalidate the latest authoritative node for the element"
        );
    }
}
