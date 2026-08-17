use super::super::*;

slotmap::new_key_type! {
    pub struct UiLayerId;
}

/// Stable mechanism contract for installing an overlay root into a window-scoped [`UiTree`].
///
/// The runtime only owns the layer/root substrate. Higher-level overlay policy stays in
/// `ecosystem/*` and can refine the layer after installation (for example by changing focus or
/// pointer-occlusion behavior).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OverlayRootOptions {
    /// Whether this layer blocks input to underlay roots when visible.
    ///
    /// On install, this also seeds `blocks_underlay_focus` to the same value. Policy code can
    /// diverge the focus barrier later via `UiTree::set_layer_blocks_underlay_focus(...)`.
    pub blocks_underlay_input: bool,
    /// Whether this layer participates in hit testing inside its own subtree.
    pub hit_testable: bool,
}

impl OverlayRootOptions {
    pub const fn new(blocks_underlay_input: bool) -> Self {
        Self {
            blocks_underlay_input,
            hit_testable: true,
        }
    }
}

impl Default for OverlayRootOptions {
    fn default() -> Self {
        Self::new(false)
    }
}

#[derive(Debug, Clone)]
pub(in crate::tree) struct UiLayer {
    pub(in crate::tree) root: NodeId,
    pub(in crate::tree) visible: bool,
    pub(in crate::tree) blocks_underlay_input: bool,
    pub(in crate::tree) blocks_underlay_focus: bool,
    pub(in crate::tree) hit_testable: bool,
    pub(in crate::tree) pointer_occlusion: PointerOcclusion,
    pub(in crate::tree) wants_pointer_down_outside_events: bool,
    pub(in crate::tree) consume_pointer_down_outside_events: bool,
    pub(in crate::tree) wants_escape_dismiss: bool,
    pub(in crate::tree) pointer_down_outside_branches: Vec<NodeId>,
    /// Elements observed by this layer's scroll hook when they are inside the scroll-event target.
    ///
    /// The runtime owns only the observation mechanism; component-layer policy decides whether a
    /// matching scroll observation closes an overlay or performs another action.
    pub(in crate::tree) scroll_observer_elements: Vec<crate::GlobalElementId>,
    pub(in crate::tree) wants_pointer_move_events: bool,
    pub(in crate::tree) wants_timer_events: bool,
}

impl UiLayer {
    pub(crate) fn retained_product_is_code_free(&self) -> bool {
        let Self {
            root,
            visible,
            blocks_underlay_input,
            blocks_underlay_focus,
            hit_testable,
            pointer_occlusion,
            wants_pointer_down_outside_events,
            consume_pointer_down_outside_events,
            wants_escape_dismiss,
            pointer_down_outside_branches,
            scroll_observer_elements,
            wants_pointer_move_events,
            wants_timer_events,
        } = self;
        let _: &NodeId = root;
        let _: &bool = visible;
        let _: &bool = blocks_underlay_input;
        let _: &bool = blocks_underlay_focus;
        let _: &bool = hit_testable;
        let _: &bool = wants_pointer_down_outside_events;
        let _: &bool = consume_pointer_down_outside_events;
        let _: &bool = wants_escape_dismiss;
        let _: &bool = wants_pointer_move_events;
        let _: &bool = wants_timer_events;

        let pointer_occlusion_is_code_free = match pointer_occlusion {
            PointerOcclusion::None
            | PointerOcclusion::BlockMouse
            | PointerOcclusion::BlockMouseExceptScroll => true,
        };
        pointer_occlusion_is_code_free
            && pointer_down_outside_branches.iter().all(|node| {
                let _: &NodeId = node;
                true
            })
            && scroll_observer_elements.iter().all(|element| {
                let _: &crate::GlobalElementId = element;
                true
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use slotmap::KeyData;

    fn node(raw: u64) -> NodeId {
        NodeId::from(KeyData::from_ffi(raw))
    }

    #[test]
    fn populated_ui_layer_retained_inventory_is_code_free() {
        let layer = UiLayer {
            root: node(1),
            visible: true,
            blocks_underlay_input: true,
            blocks_underlay_focus: true,
            hit_testable: true,
            pointer_occlusion: PointerOcclusion::BlockMouseExceptScroll,
            wants_pointer_down_outside_events: true,
            consume_pointer_down_outside_events: true,
            wants_escape_dismiss: true,
            pointer_down_outside_branches: vec![node(2), node(3)],
            scroll_observer_elements: vec![crate::GlobalElementId(0x1e_01)],
            wants_pointer_move_events: true,
            wants_timer_events: true,
        };

        assert!(layer.retained_product_is_code_free());
    }
}
