use super::*;

impl UiTree {
    pub(in crate::tree) fn mark_node_invalidation_state(
        node: &mut Node,
        inv: Invalidation,
        local: bool,
    ) {
        match inv {
            Invalidation::HitTestOnly => {
                if local && !node.invalidation.paint {
                    node.paint_invalidated_by_hit_test_only = true;
                } else if !local {
                    node.paint_invalidated_by_hit_test_only = false;
                }
            }
            Invalidation::Paint | Invalidation::Layout | Invalidation::HitTest => {
                node.paint_invalidated_by_hit_test_only = false;
            }
        }
        node.invalidation.mark(inv);
    }

    pub(in crate::tree) fn update_invalidation_counters(
        &mut self,
        prev: InvalidationFlags,
        next: InvalidationFlags,
    ) {
        if prev.layout != next.layout {
            if next.layout {
                self.invalidated_layout_nodes = self.invalidated_layout_nodes.saturating_add(1);
            } else {
                self.invalidated_layout_nodes = self.invalidated_layout_nodes.saturating_sub(1);
            }
        }
        if prev.paint != next.paint {
            if next.paint {
                self.invalidated_paint_nodes = self.invalidated_paint_nodes.saturating_add(1);
            } else {
                self.invalidated_paint_nodes = self.invalidated_paint_nodes.saturating_sub(1);
            }
        }
        if prev.hit_test != next.hit_test {
            if next.hit_test {
                self.invalidated_hit_test_nodes = self.invalidated_hit_test_nodes.saturating_add(1);
            } else {
                self.invalidated_hit_test_nodes = self.invalidated_hit_test_nodes.saturating_sub(1);
            }
        }
        self.debug_refresh_dirty_frontier_max();
    }

    pub(in crate::tree) fn bump_command_availability_revision(&mut self) {
        self.command_routing_snapshots
            .bump_command_availability_revision();
    }

    pub(in crate::tree) fn mark_invalidation_local_with_detail(
        &mut self,
        node: NodeId,
        inv: Invalidation,
        detail: UiDebugInvalidationDetail,
    ) {
        self.mark_invalidation_local_with_source_and_detail(
            node,
            inv,
            UiDebugInvalidationSource::Other,
            detail,
        );
    }

    pub(in crate::tree) fn mark_invalidation_local_with_source_and_detail(
        &mut self,
        node: NodeId,
        inv: Invalidation,
        source: UiDebugInvalidationSource,
        detail: UiDebugInvalidationDetail,
    ) {
        let node_exists = self.nodes.contains_key(node);
        if node_exists && Self::invalidation_may_affect_command_availability(source, inv, detail) {
            self.bump_command_availability_revision();
        }
        if node_exists && Self::invalidation_may_affect_semantics(source, inv, detail) {
            self.mark_semantics_dirty_for_node(node);
        }

        let (prev, next, layout_before, layout_after) = {
            let Some(n) = self.nodes.get_mut(node) else {
                return;
            };
            let prev = n.invalidation;
            let layout_before = n.invalidation.layout;
            Self::mark_node_invalidation_state(n, inv, true);
            let next = n.invalidation;
            let layout_after = n.invalidation.layout;
            (prev, next, layout_before, layout_after)
        };

        record_layout_invalidation_transition(
            &mut self.layout_invalidations_count,
            layout_before,
            layout_after,
        );
        self.note_layout_invalidation_transition_for_subtree_aggregation(
            node,
            layout_before,
            layout_after,
        );
        if !layout_before && layout_after {
            self.debug_note_layout_dirty_source(node, node, source, detail);
        } else if layout_before && !layout_after {
            self.debug_clear_layout_dirty_source(node);
        }
        self.update_invalidation_counters(prev, next);
    }

    pub(in crate::tree) fn mark_subtree_invalidation_local_with_detail(
        &mut self,
        root: NodeId,
        inv: Invalidation,
        detail: UiDebugInvalidationDetail,
    ) {
        if !self.nodes.contains_key(root) {
            return;
        }

        self.scratch_node_stack.clear();
        self.scratch_node_stack.push(root);
        while let Some(node) = self.scratch_node_stack.pop() {
            let children: Vec<NodeId> = self
                .nodes
                .get(node)
                .map(|entry| entry.children.to_vec())
                .unwrap_or_default();
            self.mark_invalidation_local_with_detail(node, inv, detail);
            self.scratch_node_stack.extend(children);
        }
    }

    pub(in crate::tree) fn begin_prepaint_products_for_node(
        &mut self,
        node: NodeId,
        key: PaintCacheKey,
    ) {
        let Some(boundary) = self.ensure_view_boundary_state(node) else {
            return;
        };
        boundary.frame_products.prepaint.begin_outputs(key);
    }

    pub(in crate::tree) fn begin_scene_fragment_for_node(
        &mut self,
        node: NodeId,
        key: PaintCacheKey,
    ) {
        let Some(boundary) = self.ensure_view_boundary_state(node) else {
            return;
        };
        boundary.frame_products.scene_fragment.begin_fragment(key);
    }

    pub(crate) fn set_virtual_list_prepaint_window(
        &mut self,
        node: NodeId,
        value: super::prepaint::VirtualListPrepaintWindowOutput,
    ) {
        let Some(boundary) = self.ensure_view_boundary_state(node) else {
            return;
        };
        boundary
            .frame_products
            .prepaint
            .set_virtual_list_window(value);
    }

    pub(crate) fn virtual_list_prepaint_window(
        &self,
        node: NodeId,
    ) -> Option<&super::prepaint::VirtualListPrepaintWindowOutput> {
        self.view_boundaries
            .get_live(node)?
            .frame_products
            .prepaint
            .virtual_list_window()
    }

    pub(crate) fn publish_scene_fragment_product(
        &mut self,
        node: NodeId,
        product: super::view_boundary::BoundarySceneFragmentProduct,
    ) {
        let Some(boundary) = self.ensure_view_boundary_state(node) else {
            return;
        };
        boundary
            .frame_products
            .scene_fragment
            .publish_product(product);
    }

    pub(crate) fn clear_scene_fragment_product(&mut self, node: NodeId) {
        let Some(boundary) = self.view_boundaries.get_live_mut(node) else {
            return;
        };
        boundary.frame_products.scene_fragment.clear_product();
    }

    pub(crate) fn boundary_scene_fragment_entry(
        &self,
        node: NodeId,
        id: super::view_boundary::BoundarySceneFragmentId,
    ) -> Option<&super::view_boundary::BoundarySceneFragmentEntry> {
        self.view_boundaries
            .get_live(node)?
            .frame_products
            .scene_fragment
            .entry(id)
    }

    pub(crate) fn record_scene_fragment_used_entries(&mut self, node: NodeId, count: usize) {
        let Some(boundary) = self.view_boundaries.get_live_mut(node) else {
            return;
        };
        boundary
            .frame_products
            .scene_fragment
            .record_used_entries(count);
    }

    pub(crate) fn record_scene_fragment_rejected_entries(
        &mut self,
        node: NodeId,
        count: usize,
        reason: super::view_boundary::BoundarySceneFragmentRejectReason,
    ) {
        let Some(boundary) = self.view_boundaries.get_live_mut(node) else {
            return;
        };
        boundary
            .frame_products
            .scene_fragment
            .record_rejected_entries(count, reason);
    }
}
