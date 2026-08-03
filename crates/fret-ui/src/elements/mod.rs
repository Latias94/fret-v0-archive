mod access;
mod cx;
mod hash;
mod id;
mod queries;
mod runtime;

pub use access::layer_interaction_has_pointer_move_handler;
pub use cx::{ElementContext, ElementContextAccess};
pub use hash::global_root;
pub use id::GlobalElementId;
pub use queries::{
    bounds_for_element, current_bounds_for_element, current_visual_bounds_for_element,
    element_identity_is_live_in_current_frame, element_is_live_in_current_frame,
    live_node_for_element, node_for_element, peek_node_for_element, root_bounds_for_element,
    visual_bounds_for_element, with_element_cx,
};
pub use runtime::{ContinuousFrames, ElementRuntime, WindowElementState};
#[cfg(feature = "diagnostics")]
pub use runtime::{
    EnvironmentQueryDiagnosticsSnapshot, IdentityDiagnosticsRecord, NodeEntryRootOverwrite,
    OverlayAnchoredPanelPlacementDiagnosticsRecord, OverlayPlacedRectDiagnosticsRecord,
    OverlayPlacementDiagnosticsRecord, WindowElementDiagnosticsSnapshot,
};

#[cfg(test)]
pub(crate) use access::{
    action_route_fallback_roots, has_retained_virtual_list_host_state, is_pressed_pressable,
    record_timer_target_node_in_phase, timer_target, update_hovered_pressable,
    update_hovered_pressable_with_node,
};
pub(crate) use access::{
    clear_timer_target, clear_timer_target_in_phase, is_pressed_pressable_in_phase,
    mark_retained_virtual_list_needs_reconcile_if_present_in_phase,
    observed_deps_presence_copy_into, record_timer_target, record_timer_target_node,
    record_transient_event, set_pressed_pressable_in_phase,
    set_pressed_pressable_with_node_in_phase, timer_target_in_phase,
    update_hovered_hover_region_in_phase, update_hovered_hover_region_with_node_in_phase,
    update_hovered_pressable_in_phase,
    update_hovered_pressable_raw_below_barrier_with_node_in_phase,
    update_hovered_pressable_raw_with_node_in_phase, update_hovered_pressable_with_node_in_phase,
    with_element_state, with_observed_deps_for_element, with_scroll_state, with_scrollbar_state,
    with_selectable_text_state, with_virtual_list_state, with_window_state,
};
pub(crate) use queries::{record_bounds_for_element, record_visual_bounds_for_element};
pub(crate) use runtime::{
    ActiveTextSelection, NodeEntry, TimerTarget, WindowCommandActionAvailabilityDemand,
    drop_panic_payload_isolated,
};
