mod element_record;
pub(crate) mod frame;
mod host_widget;
mod layout_helpers;
mod mount;
mod paint_helpers;
mod prelude;
pub(crate) mod taffy_layout;
pub(crate) use element_record::{
    ElementRecord, KernelCommandRoute, KernelElementKind, KernelPlatformTextInputRoute,
};
pub(crate) use frame::{ElementInstance, frame_element_record_for_node};
#[cfg(feature = "diagnostics")]
pub use frame::{LiveTestIdMatch, live_test_id_matches_for_window};
pub(crate) use host_widget::{
    ElementKernelState, PlatformTextInputFrame, text_input_props_text_change_invalidation,
};
pub(crate) use mount::node_contains_in_window_frame;
pub(crate) use mount::node_for_element_in_window_frame;
pub(crate) use mount::with_window_frame;
pub(crate) use mount::{
    AccessibilityHookKinds, DetachedMountElement, DetachedOverlayRootKind, SharedDescriptionParent,
    mount_detached_description_root, mount_detached_description_root_with_context,
    mount_detached_overlay_root,
};
pub use mount::{RenderRootContext, render_layer_interaction_root_with_hooks, render_root};

#[cfg(test)]
mod tests;
