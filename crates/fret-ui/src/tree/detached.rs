use super::*;

/// Move-only custody for one sealed leaf removed from a retired Window publication.
///
/// The first U9c transfer slice deliberately admits only leaf rows whose complete retained state
/// lives in the production node kernel plus one exact frame record. Keeping the concrete `Node`
/// here proves this is real mounted-state custody rather than a key-only cache entry.
pub(crate) struct DetachedUiLeaf {
    original_node: NodeId,
    node: Node,
}

impl DetachedUiLeaf {
    pub(crate) fn original_node(&self) -> NodeId {
        self.original_node
    }

    pub(crate) fn element(&self) -> Option<GlobalElementId> {
        self.node.element
    }

    pub(crate) fn retained_product_is_code_free(&self) -> bool {
        self.node.retained_product_is_code_free()
    }

    fn element_record(&self) -> Option<crate::declarative::ElementRecord> {
        self.node
            .kernel
            .as_ref()
            .and_then(NodeKernel::element_record)
    }

    fn into_node(self) -> Node {
        self.node
    }

    #[cfg(test)]
    pub(crate) fn measured_size_for_test(&self) -> Size {
        self.node.measured_size
    }
}

impl UiTree {
    /// Whether one exact row root can be moved into the initial detached-row implementation.
    ///
    /// Interactive, stateful, boundary-owning, resource-bearing, and multi-node rows remain
    /// active-only until their exact transfer and release receipts are added. Spacer is the first
    /// eligible production kind because its complete warm state lives in `Node` and its frame
    /// record without requiring `UiServices` during eviction.
    pub(crate) fn can_detach_virtual_row_leaf(&self, root: NodeId) -> bool {
        let Some(node) = self.nodes.get(root) else {
            return false;
        };
        if !node.children.is_empty()
            || self.root_to_layer.contains_key(&root)
            || self.focus == Some(root)
            || self.pending_focus_target == node.element
            || self.captured.values().any(|captured| *captured == root)
            || !self.pointer_gestures.is_empty()
            || self.view_boundaries.contains_live_node(root)
            || node.view_cache.enabled
            || !node.retained_product_is_code_free()
        {
            return false;
        }
        let Some(record) = node.kernel.as_ref().and_then(NodeKernel::element_record) else {
            return false;
        };
        if node.element != Some(record.element())
            || self.activation_handlers.contains_key(&record.element())
            || self
                .overlay_dismiss_handlers
                .contains_key(&record.element())
        {
            return false;
        }
        matches!(record.kind(), crate::declarative::KernelElementKind::Spacer)
    }

    /// Move one previously validated leaf out of the retiring tree without cleaning its kernel.
    ///
    /// The retiring publication is no longer observable after the head swap, so its auxiliary
    /// indexes may die with the old tree. The moved node becomes self-contained and is owned only
    /// by the replacement publication's detached membership bucket.
    pub(crate) fn take_detached_virtual_row_leaf(&mut self, root: NodeId) -> DetachedUiLeaf {
        assert!(
            self.can_detach_virtual_row_leaf(root),
            "a detached virtual row must still match its prepared sealed-leaf proof"
        );
        let mut node = self
            .nodes
            .remove(root)
            .expect("a prepared detached virtual row leaf remains in the retiring tree");
        node.parent = None;
        DetachedUiLeaf {
            original_node: root,
            node,
        }
    }

    /// Whether one exact candidate leaf can accept the warm state of a detached sealed row.
    ///
    /// The current candidate has already run the row builder and therefore owns the authoritative
    /// frame props, topology, and invalidation state. Reattachment only transfers state whose
    /// compatibility is completely described by the sealed node record.
    pub(crate) fn can_reattach_virtual_row_leaf(
        &self,
        root: NodeId,
        detached: &DetachedUiLeaf,
    ) -> bool {
        let Some(current) = self.nodes.get(root) else {
            return false;
        };
        self.can_detach_virtual_row_leaf(root)
            && detached.retained_product_is_code_free()
            && current.element == detached.element()
            && current.kernel.as_ref().and_then(NodeKernel::element_record)
                == detached.element_record()
    }

    /// Transfer one previously validated detached leaf into the current candidate node.
    ///
    /// The candidate node identity, parent, frame props, and dirty state stay authoritative. Only
    /// the sealed kernel-local and measurement state moves, so the next layout/prepaint pass still
    /// observes the new publication while retaining compatible warm data.
    pub(crate) fn reattach_virtual_row_leaf(&mut self, root: NodeId, detached: DetachedUiLeaf) {
        assert!(
            self.can_reattach_virtual_row_leaf(root, &detached),
            "a detached virtual row must still match its prepared reattachment proof"
        );
        let mut detached = detached.into_node();
        let current = self
            .nodes
            .get_mut(root)
            .expect("a prepared virtual row target remains in the committed candidate");
        let current_record = current
            .kernel
            .as_ref()
            .and_then(NodeKernel::element_record)
            .expect("a sealed virtual row target retains one element record");
        let mut kernel = detached
            .kernel
            .take()
            .expect("a detached sealed virtual row retains one production kernel");
        assert_eq!(
            kernel.replace_element_record(current_record),
            Some(current_record),
            "a prepared virtual row reattachment retains the same sealed element record"
        );

        current.kernel = Some(kernel);
        current.measured_size = detached.measured_size;
        current.measure_cache = detached.measure_cache.take();
        current.text_wrap_none_measure_cache = detached.text_wrap_none_measure_cache.take();
        current.text_wrapped_measure_cache = detached.text_wrapped_measure_cache.take();
    }

    #[cfg(test)]
    pub(crate) fn set_virtual_row_measured_size_for_test(&mut self, root: NodeId, size: Size) {
        assert!(self.can_detach_virtual_row_leaf(root));
        self.nodes
            .get_mut(root)
            .expect("a test virtual row node remains live")
            .measured_size = size;
    }

    #[cfg(test)]
    pub(crate) fn virtual_row_measured_size_for_test(&self, root: NodeId) -> Option<Size> {
        self.nodes.get(root).map(|node| node.measured_size)
    }
}
