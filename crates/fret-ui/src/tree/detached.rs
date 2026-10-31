use super::*;

/// Move-only custody for one sealed resource-free subtree removed from a retired publication.
///
/// The subtree keeps real mounted node kernels and their warm measurement state. Its topology is
/// addressed only by the original child-edge order; candidate parent pointers and node slots never
/// become transfer authority.
pub(crate) struct DetachedUiSubtree {
    nodes: Vec<DetachedUiSubtreeNode>,
}

struct DetachedUiSubtreeNode {
    original_node: NodeId,
    node: Node,
}

struct PreparedUiSubtreeShape {
    nodes: Vec<NodeId>,
    children: Vec<NodeId>,
    child_ranges: Vec<std::ops::Range<usize>>,
}

/// Allocation-complete authority to remove one exact subtree after the head swap.
pub(crate) struct PreparedUiSubtreeDetachment {
    shape: PreparedUiSubtreeShape,
    detached: Vec<DetachedUiSubtreeNode>,
}

impl PreparedUiSubtreeDetachment {
    pub(crate) fn nodes(&self) -> &[NodeId] {
        &self.shape.nodes
    }

    pub(crate) fn children_at(&self, index: usize) -> &[NodeId] {
        &self.shape.children[self.shape.child_ranges[index].clone()]
    }
}

/// Exact candidate-node mapping for one preflighted detached subtree.
pub(crate) struct PreparedUiSubtreeReattachment {
    shape: PreparedUiSubtreeShape,
}

impl PreparedUiSubtreeReattachment {
    pub(crate) fn targets(&self) -> &[NodeId] {
        &self.shape.nodes
    }

    pub(crate) fn children_at(&self, index: usize) -> &[NodeId] {
        &self.shape.children[self.shape.child_ranges[index].clone()]
    }
}

impl DetachedUiSubtree {
    pub(crate) fn original_root(&self) -> NodeId {
        self.nodes
            .first()
            .expect("a detached virtual row subtree retains one root")
            .original_node
    }

    pub(crate) fn element(&self) -> Option<GlobalElementId> {
        self.nodes.first().and_then(|entry| entry.node.element)
    }

    pub(crate) fn node_count(&self) -> usize {
        self.nodes.len()
    }

    pub(crate) fn retained_product_is_code_free(&self) -> bool {
        !self.nodes.is_empty()
            && self.nodes.iter().all(|entry| {
                let DetachedUiSubtreeNode {
                    original_node: _,
                    node,
                } = entry;
                node.retained_product_is_code_free()
            })
    }

    fn node_at(&self, index: usize) -> &DetachedUiSubtreeNode {
        &self.nodes[index]
    }

    #[cfg(test)]
    pub(crate) fn measured_size_for_element_for_test(
        &self,
        element: GlobalElementId,
    ) -> Option<Size> {
        self.nodes
            .iter()
            .find(|entry| entry.node.element == Some(element))
            .map(|entry| entry.node.measured_size)
    }
}

impl UiTree {
    fn virtual_row_subtree_node_is_eligible_at(&self, id: NodeId, node: &Node) -> bool {
        if self.root_to_layer.contains_key(&id)
            || self.focus == Some(id)
            || self.pending_focus_target == node.element
            || self.captured.values().any(|captured| *captured == id)
            || self.view_boundaries.contains_live_node(id)
            || node.view_cache.enabled
            || !node.retained_product_is_code_free()
        {
            return false;
        }
        let Some(kernel) = node.kernel.as_ref() else {
            return false;
        };
        let Some(record) = kernel.element_record() else {
            return false;
        };
        if !kernel.can_transfer_virtual_row_custody()
            || node.element != Some(record.element())
            || self.activation_handlers.contains_key(&record.element())
            || self.text_edit_handlers.contains_key(&record.element())
            || self
                .overlay_dismiss_handlers
                .contains_key(&record.element())
        {
            return false;
        }
        match record.kind() {
            crate::declarative::KernelElementKind::Stack => true,
            crate::declarative::KernelElementKind::Spacer => node.children.is_empty(),
            _ => false,
        }
    }

    fn prepare_virtual_row_subtree_shape(
        &self,
        root: NodeId,
    ) -> Result<Option<PreparedUiSubtreeShape>, ()> {
        if !self.pointer_gestures.is_empty() {
            return Ok(None);
        }

        let mut stack = Vec::new();
        stack.try_reserve_exact(1).map_err(|_| ())?;
        stack.push(root);
        let mut nodes = Vec::new();
        let mut children = Vec::new();
        let mut child_ranges = Vec::new();

        while let Some(id) = stack.pop() {
            if nodes.contains(&id) {
                return Ok(None);
            }
            let Some(node) = self.nodes.get(id) else {
                return Ok(None);
            };
            if !self.virtual_row_subtree_node_is_eligible_at(id, node) {
                return Ok(None);
            }

            nodes.try_reserve_exact(1).map_err(|_| ())?;
            child_ranges.try_reserve_exact(1).map_err(|_| ())?;
            children
                .try_reserve_exact(node.children.len())
                .map_err(|_| ())?;
            stack
                .try_reserve_exact(node.children.len())
                .map_err(|_| ())?;

            nodes.push(id);
            let child_start = children.len();
            children.extend_from_slice(&node.children);
            child_ranges.push(child_start..children.len());
            stack.extend(node.children.iter().rev().copied());
        }

        if nodes.is_empty() {
            return Ok(None);
        }
        Ok(Some(PreparedUiSubtreeShape {
            nodes,
            children,
            child_ranges,
        }))
    }

    /// Prepare one exact Stack/Spacer subtree for post-commit move-only custody.
    pub(crate) fn prepare_detached_virtual_row_subtree(
        &self,
        root: NodeId,
    ) -> Result<Option<PreparedUiSubtreeDetachment>, ()> {
        let Some(shape) = self.prepare_virtual_row_subtree_shape(root)? else {
            return Ok(None);
        };
        let mut detached = Vec::new();
        detached
            .try_reserve_exact(shape.nodes.len())
            .map_err(|_| ())?;
        Ok(Some(PreparedUiSubtreeDetachment { shape, detached }))
    }

    /// Prepare an exact current subtree mapping for one archived Stack/Spacer row.
    pub(crate) fn prepare_virtual_row_subtree_reattachment(
        &self,
        root: NodeId,
        detached: &DetachedUiSubtree,
    ) -> Result<Option<PreparedUiSubtreeReattachment>, ()> {
        let Some(shape) = self.prepare_virtual_row_subtree_shape(root)? else {
            return Ok(None);
        };
        if shape.nodes.len() != detached.nodes.len() {
            return Ok(None);
        }
        for (index, &target) in shape.nodes.iter().enumerate() {
            let current = self
                .nodes
                .get(target)
                .expect("a prepared virtual row shape retains each candidate node");
            let previous = &detached.node_at(index).node;
            if current.element != previous.element
                || current.children.len() != previous.children.len()
                || current.kernel.as_ref().and_then(NodeKernel::element_record)
                    != previous
                        .kernel
                        .as_ref()
                        .and_then(NodeKernel::element_record)
            {
                return Ok(None);
            }
        }
        Ok(Some(PreparedUiSubtreeReattachment { shape }))
    }

    fn prepared_detachment_still_matches(&self, prepared: &PreparedUiSubtreeDetachment) -> bool {
        prepared.nodes().iter().enumerate().all(|(index, &id)| {
            self.nodes.get(id).is_some_and(|node| {
                self.virtual_row_subtree_node_is_eligible_at(id, node)
                    && node.children == prepared.children_at(index)
            })
        })
    }

    /// Remove one preallocated subtree from the retiring publication without service cleanup.
    pub(crate) fn take_detached_virtual_row_subtree(
        &mut self,
        prepared: PreparedUiSubtreeDetachment,
    ) -> DetachedUiSubtree {
        assert!(
            self.prepared_detachment_still_matches(&prepared),
            "a detached virtual row subtree must still match its prepared proof"
        );
        let PreparedUiSubtreeDetachment {
            shape,
            mut detached,
        } = prepared;
        for id in shape.nodes {
            let mut node = self
                .nodes
                .remove(id)
                .expect("a prepared detached virtual row node remains in the retiring tree");
            if detached.is_empty() {
                node.parent = None;
            }
            detached.push(DetachedUiSubtreeNode {
                original_node: id,
                node,
            });
        }
        DetachedUiSubtree { nodes: detached }
    }

    fn prepared_reattachment_still_matches(
        &self,
        prepared: &PreparedUiSubtreeReattachment,
        detached: &DetachedUiSubtree,
    ) -> bool {
        prepared.targets().len() == detached.nodes.len()
            && prepared
                .targets()
                .iter()
                .enumerate()
                .all(|(index, &target)| {
                    let Some(current) = self.nodes.get(target) else {
                        return false;
                    };
                    let previous = &detached.node_at(index).node;
                    self.virtual_row_subtree_node_is_eligible_at(target, current)
                        && current.element == previous.element
                        && current.children.len() == previous.children.len()
                        && current.kernel.as_ref().and_then(NodeKernel::element_record)
                            == previous
                                .kernel
                                .as_ref()
                                .and_then(NodeKernel::element_record)
                })
    }

    /// Move only sealed kernel and measurement state into the current candidate subtree.
    pub(crate) fn reattach_virtual_row_subtree(
        &mut self,
        prepared: PreparedUiSubtreeReattachment,
        detached: DetachedUiSubtree,
    ) {
        assert!(
            self.prepared_reattachment_still_matches(&prepared, &detached),
            "a detached virtual row subtree must still match its prepared reattachment proof"
        );
        for (target, mut detached) in prepared.shape.nodes.into_iter().zip(detached.nodes) {
            let current = self
                .nodes
                .get_mut(target)
                .expect("a prepared virtual row target remains in the committed candidate");
            let current_record = current
                .kernel
                .as_ref()
                .and_then(NodeKernel::element_record)
                .expect("a sealed virtual row target retains one element record");
            let mut kernel = detached
                .node
                .kernel
                .take()
                .expect("a detached sealed virtual row retains one production kernel");
            assert_eq!(
                kernel.replace_element_record(current_record),
                Some(current_record),
                "a prepared virtual row reattachment retains the same sealed element record"
            );

            current.kernel = Some(kernel);
            current.measured_size = detached.node.measured_size;
            current.measure_cache = detached.node.measure_cache.take();
            current.text_wrap_none_measure_cache =
                detached.node.text_wrap_none_measure_cache.take();
            current.text_wrapped_measure_cache = detached.node.text_wrapped_measure_cache.take();
        }
    }

    #[cfg(test)]
    pub(crate) fn set_virtual_row_measured_size_for_test(&mut self, node: NodeId, size: Size) {
        let entry = self
            .nodes
            .get(node)
            .expect("a test virtual row node remains live");
        assert!(self.virtual_row_subtree_node_is_eligible_at(node, entry));
        self.nodes
            .get_mut(node)
            .expect("a test virtual row node remains live")
            .measured_size = size;
    }

    #[cfg(test)]
    pub(crate) fn virtual_row_measured_size_for_test(&self, node: NodeId) -> Option<Size> {
        self.nodes.get(node).map(|node| node.measured_size)
    }
}
