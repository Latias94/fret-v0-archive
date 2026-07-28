use super::*;

impl UiTree {
    fn cancel_node_pointer_gesture(&mut self, node: NodeId) {
        self.pointer_gestures.remove_node(node);
        self.captured.retain(|_, captured| *captured != node);
    }

    pub(crate) fn paint_observed_deps_presence_contains(
        &self,
        element: GlobalElementId,
    ) -> Option<bool> {
        self.scratch_paint_observed_deps_presence_active
            .then(|| self.scratch_paint_observed_deps_presence.contains(&element))
    }

    pub(crate) fn request_redraw_coalesced(&mut self, app: &mut fret_runtime::Application) {
        let Some(window) = self.window else {
            return;
        };
        let tick = app.tick_id();
        if self.last_redraw_request_tick == Some(tick) {
            return;
        }
        self.last_redraw_request_tick = Some(tick);
        app.request_redraw(window);
    }

    /// Resolve the live attached node currently associated with `element` in this tree.
    ///
    /// This is the authoritative element-to-node query when callers already have access to the
    /// current `UiTree` and need a node that is still attached to an active layer tree.
    pub fn live_attached_node_for_element(
        &mut self,
        app: &mut fret_runtime::Application,
        element: GlobalElementId,
    ) -> Option<NodeId> {
        self.resolve_live_attached_node_for_element(app, self.window, element)
    }

    pub(crate) fn node_bounds(&self, node: NodeId) -> Option<Rect> {
        self.nodes.get(node).map(|n| n.bounds)
    }

    pub(crate) fn node_needs_layout(&self, node: NodeId) -> bool {
        self.nodes.get(node).is_some_and(|n| n.invalidation.layout)
    }

    pub(crate) fn node_exists(&self, node: NodeId) -> bool {
        self.nodes.contains_key(node)
    }

    #[cfg(test)]
    pub(crate) fn set_node_element(&mut self, node: NodeId, element: Option<GlobalElementId>) {
        let Some((old_element, new_element)) = self.nodes.get_mut(node).and_then(|n| {
            if n.element == element {
                return None;
            }
            let old = n.element;
            n.element = element;
            n.element_binding_generation = n.element_binding_generation.saturating_add(1);
            Some((old, n.element))
        }) else {
            return;
        };

        self.cancel_node_pointer_gesture(node);

        if let Some(old_element) = old_element {
            self.unindex_node_element_binding(node, old_element);
        }
        if let Some(new_element) = new_element
            && self.node_is_reachable_from_layer_forest(node)
        {
            self.index_node_element_binding(node, new_element);
        }
    }

    pub(crate) fn set_node_element_record(
        &mut self,
        node: NodeId,
        record: crate::declarative::ElementRecord,
    ) {
        let (old_element, new_element) = {
            let entry = self
                .nodes
                .get_mut(node)
                .unwrap_or_else(|| panic!("cannot install {record:?} on missing node {node:?}"));
            let current_record = entry
                .kernel
                .as_ref()
                .and_then(NodeKernel::element_record)
                .unwrap_or_else(|| {
                    panic!("cannot install {record:?} on non-element node {node:?}")
                });
            assert_eq!(
                entry.element,
                Some(current_record.element()),
                "node element index projection disagrees with retained record for {node:?}"
            );
            let previous_record = entry
                .kernel
                .as_mut()
                .and_then(|kernel| kernel.replace_element_record(record))
                .expect("validated element kernel must accept its replacement record");
            debug_assert_eq!(previous_record, current_record);
            let new_element = record.element();
            if entry.element == Some(new_element) {
                return;
            }
            let old_element = entry.element;
            entry.element = Some(new_element);
            entry.element_binding_generation = entry.element_binding_generation.saturating_add(1);
            (old_element, new_element)
        };

        self.cancel_node_pointer_gesture(node);

        if let Some(old_element) = old_element {
            self.unindex_node_element_binding(node, old_element);
        }
        if self.node_is_reachable_from_layer_forest(node) {
            self.index_node_element_binding(node, new_element);
        }
    }

    #[cfg(test)]
    pub(crate) fn node_element_record(
        &self,
        node: NodeId,
    ) -> Option<crate::declarative::ElementRecord> {
        self.nodes
            .get(node)
            .and_then(|entry| entry.kernel.as_ref())
            .and_then(NodeKernel::element_record)
    }

    pub(crate) fn sync_node_pointer_gesture_owner(
        &mut self,
        node: NodeId,
        previous: Option<crate::tree::PointerGestureOwnerKind>,
        current: Option<crate::tree::PointerGestureOwnerKind>,
    ) {
        if previous != current {
            self.cancel_node_pointer_gesture(node);
        }
    }

    pub(in crate::tree) fn finish_terminal_pointer_gesture(&mut self, event: &Event) {
        // Capture-switch cancellation is delivered through a node chain while the physical
        // pointer stream continues. Only a top-level terminal event finishes this ledger.
        match event {
            Event::Pointer(PointerEvent::Up {
                pointer_id, button, ..
            }) => self.pointer_gestures.finish_up(*pointer_id, *button),
            Event::PointerCancel(cancel) => self.pointer_gestures.finish_cancel(cancel.pointer_id),
            _ => {}
        }
    }

    pub(in crate::tree) fn abort_terminal_pointer_capture(&mut self, event: &Event) {
        // Normal pointer-up handlers own their capture lifetime. A panic bypasses that handler's
        // cleanup, so the terminal stream must not leave a capture behind for its pointer.
        match event {
            Event::Pointer(PointerEvent::Up { pointer_id, .. }) => {
                self.captured.remove(pointer_id);
            }
            Event::PointerCancel(cancel) => {
                self.captured.remove(&cancel.pointer_id);
            }
            _ => {}
        }
    }

    #[cfg(test)]
    pub(crate) fn debug_pointer_gesture_down_count(&self, node: NodeId) -> Option<usize> {
        self.nodes
            .contains_key(node)
            .then(|| self.pointer_gestures.active_entry_count_for_node(node))
    }

    pub(crate) fn set_node_widget_prepaint_enabled(&mut self, node: NodeId, enabled: bool) {
        if let Some(n) = self.nodes.get_mut(node) {
            n.widget_prepaint_enabled = enabled;
        }
        self.sync_view_boundary_state_for_node(node);
    }

    pub(crate) fn set_node_inherited_text_style_fingerprint(
        &mut self,
        node: NodeId,
        fingerprint: Option<u64>,
    ) {
        if let Some(n) = self.nodes.get_mut(node) {
            n.inherited_text_style_fingerprint = fingerprint;
        }
    }

    pub(crate) fn set_node_paint_passthrough(
        &mut self,
        node: NodeId,
        passthrough: Option<NodePaintPassthrough>,
    ) {
        if let Some(n) = self.nodes.get_mut(node) {
            n.paint_passthrough = passthrough;
        }
    }

    pub(crate) fn node_element(&self, node: NodeId) -> Option<GlobalElementId> {
        self.nodes.get(node).and_then(|n| n.element)
    }

    pub(crate) fn node_layout_invalidated(&self, node: NodeId) -> bool {
        self.nodes
            .get(node)
            .map(|n| n.invalidation.layout)
            .unwrap_or(false)
    }

    #[cfg(test)]
    pub(crate) fn node_paint_invalidated(&self, node: NodeId) -> bool {
        self.nodes
            .get(node)
            .map(|n| n.invalidation.paint)
            .unwrap_or(false)
    }

    pub(crate) fn node_measured_size(&self, node: NodeId) -> Option<Size> {
        self.nodes.get(node).map(|n| n.measured_size)
    }

    pub(crate) fn node_text_wrap_none_measure_cache(&self, node: NodeId) -> Option<(u64, Size)> {
        self.nodes.get(node).and_then(|n| {
            n.text_wrap_none_measure_cache
                .map(|cache| (cache.fingerprint, cache.size))
        })
    }

    pub(crate) fn node_text_wrapped_measure_cache_for(
        &self,
        node: NodeId,
        fingerprint: u64,
        constraints_max_width: Option<Px>,
    ) -> Option<(Size, Size)> {
        self.nodes
            .get(node)
            .and_then(|n| n.text_wrapped_measure_cache.as_ref())
            .and_then(|cache| cache.get(fingerprint, constraints_max_width))
            .map(|cache| (cache.measured_size, cache.clamped_size))
    }

    pub(crate) fn node_latest_text_wrapped_measure_cache(
        &self,
        node: NodeId,
        fingerprint: u64,
    ) -> Option<(Option<Px>, Size, Size)> {
        self.nodes
            .get(node)
            .and_then(|n| n.text_wrapped_measure_cache.as_ref())
            .and_then(|cache| cache.latest_for_fingerprint(fingerprint))
            .map(|cache| {
                (
                    cache.constraints_max_width,
                    cache.measured_size,
                    cache.clamped_size,
                )
            })
    }
}
