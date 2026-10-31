use super::node_storage::ElementKernelStorage;
use super::*;
use crate::authoring::{AuthoringError, UiHandlerBinding};

impl UiTree {
    #[cfg(test)]
    pub(crate) fn fixed_physical_storage_identity_for_test(
        &self,
        node: NodeId,
    ) -> Option<(usize, usize, crate::layout::engine::LayoutId)> {
        let entry = self.nodes.get(node)?;
        Some((
            std::ptr::from_ref(entry) as usize,
            entry.children.as_ptr() as usize,
            self.layout_engine.layout_id_for_node(node)?,
        ))
    }

    pub(crate) fn fixed_physical_frame_matches(
        &self,
        frame: &crate::declarative::frame::WindowFrame,
    ) -> bool {
        self.nodes.len() == frame.instances.len()
            && self.nodes.len() == frame.children.len()
            && self.nodes.iter().all(|(node, entry)| {
                frame.instances.get(node).is_some_and(|record| {
                    self.node_element_record(node)
                        == Some(crate::declarative::ElementRecord::new(
                            record.element,
                            record.instance.kernel_kind(),
                        ))
                        && frame.instances.node_for_element(record.element) == Some(node)
                        && frame
                            .children
                            .get(node)
                            .is_some_and(|children| children.as_ref() == entry.children.as_slice())
                })
            })
    }

    pub(crate) fn fixed_physical_scratch_is_cold(&self) -> bool {
        self.retained_product_is_code_free(None)
            && self.deferred_cleanup.is_empty()
            && self.nodes.values().all(|node| {
                matches!(&node.kernel,
                    Some(NodeKernel::Element(ElementKernelStorage::Installed(kernel)))
                    if kernel.is_cold_shared_description_kernel())
            })
    }

    /// Checks the complete source, including slots outside the advertised dirty subtree.
    ///
    /// This is local storage admission, never publication authority. The caller authenticates
    /// the exact Window, heads, frame, occurrence membership and environment, and retains the
    /// complete source/combined-target census. Ordinary pointer transactions may exist here:
    /// they stay with the retired source and must never execute after the head swap.
    /// Traversal storage is reserved fallibly; allocation failure rejects admission.
    pub(crate) fn fixed_physical_owner_is_eligible(&self) -> bool {
        if !self.retained_product_is_code_free(None)
            || self.view_cache_enabled
            || self.inspection_active
            || self.layout_call_depth != 0
            || !self.measure_stack.is_empty()
            || !self.deferred_cleanup.is_empty()
            || !self.pending_barrier_relayouts.is_empty()
            || !self.pending_declarative_window_snapshot_roots.is_empty()
            || self.pending_post_layout_window_runtime_snapshot_refine
            || !self.dirty_view_frontier.is_empty()
            || self
                .view_boundaries
                .iter_live()
                .any(|(_, boundary)| boundary.frame_products.dirty.is_dirty())
        {
            return false;
        }
        let Some(base) = self.base_layer else {
            return false;
        };
        let Some(layer) = self.layers.get(base) else {
            return false;
        };
        if self.layers.len() != 1
            || self.nodes.is_empty()
            || self.element_node_index.len() != self.nodes.len()
            || self.layer_order.as_slice() != [base]
            || self.root_to_layer.len() != 1
            || self.root_to_layer.get(&layer.root) != Some(&base)
            || !layer.visible
            || layer.blocks_underlay_input
            || layer.blocks_underlay_focus
            || !layer.hit_testable
            || layer.pointer_occlusion != PointerOcclusion::None
            || layer.wants_pointer_down_outside_events
            || layer.consume_pointer_down_outside_events
            || layer.wants_escape_dismiss
            || !layer.pointer_down_outside_branches.is_empty()
            || !layer.scroll_observer_elements.is_empty()
            || layer.wants_pointer_move_events
            || !layer.wants_timer_events
        {
            return false;
        }

        // Walk actual child edges once. Insertion at enqueue rejects cycles and duplicate
        // parents without a separate reachability search for every retained node.
        let mut reached = HashSet::new();
        let mut elements = HashSet::new();
        let mut pending = Vec::new();
        if reached.try_reserve(self.nodes.len()).is_err()
            || elements.try_reserve(self.nodes.len()).is_err()
            || pending.try_reserve_exact(self.nodes.len()).is_err()
        {
            return false;
        }
        reached.insert(layer.root);
        pending.push((layer.root, None));
        while let Some((id, parent)) = pending.pop() {
            let Some(node) = self.nodes.get(id) else {
                return false;
            };
            let Some(NodeKernel::Element(ElementKernelStorage::Installed(kernel))) =
                node.kernel.as_ref()
            else {
                return false;
            };
            let record = kernel.record();
            let handle = StableNodeHandle::new(id, node.element_binding_generation);
            if node.parent != parent
                || !self.node_is_reachable_from_layer_forest(id)
                || self.live_topology.child_parent(id) != parent
                || node.element != Some(record.element())
                || !elements.insert(record.element())
                || self.element_node_index.handles_for(record.element()) != Some(&[handle][..])
                || !kernel.can_transfer_shared_description_kernel()
                || node.children_write_policy != ChildrenWritePolicy::Standard
                || node.view_cache.enabled
                || node.view_cache_needs_rerender
                || node.widget_prepaint_enabled
                || node.text_boundary_mode_override.is_some()
                || node.layout_dirty_children_suppressed
            {
                return false;
            }
            for &child in &node.children {
                if reached.len() == self.nodes.len() || !reached.insert(child) {
                    return false;
                }
                pending.push((child, Some(id)));
            }
        }
        reached.len() == self.nodes.len()
    }

    /// Stages bindings already authenticated against the new publication and exact frame.
    ///
    /// Call only on the fresh precommit plan tree. The caller verifies handler kind, target
    /// frame/source membership and binding authority; this method does not resolve elements in
    /// an empty tree. `focus` is an authenticated source physical coordinate, retained until
    /// the core move. No overlay is admitted. Failure leaves both the map and focus untouched.
    pub(crate) fn stage_fixed_physical_interaction(
        &mut self,
        activation: Vec<(GlobalElementId, UiHandlerBinding)>,
        focus: Option<NodeId>,
    ) -> Result<(), AuthoringError> {
        if !self.fixed_physical_target_storage_is_empty()
            || !self.fixed_physical_target_metadata_is_fresh()
            || !self.activation_handlers.is_empty()
            || !self.overlay_dismiss_handlers.is_empty()
            || !self.text_edit_handlers.is_empty()
        {
            return Err(AuthoringError::HandlerBindingMismatch);
        }
        let mut handlers = HashMap::new();
        handlers
            .try_reserve(activation.len())
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        for (element, binding) in activation {
            if binding.target() != element || !binding.retained_product_is_code_free() {
                return Err(AuthoringError::HandlerBindingMismatch);
            }
            if handlers.insert(element, binding).is_some() {
                return Err(AuthoringError::DuplicateElementId { element });
            }
        }
        self.activation_handlers = handlers;
        self.focus = focus;
        Ok(())
    }

    /// Moves only physical storage after the caller has exclusively acquired both trees.
    ///
    /// Consume at the post-head-swap seam, before any target phase or source cleanup. The target
    /// is the prebuilt fresh plan tree, with its new handlers, focus disposition and Window.
    /// These local checks do not replace complete target eligibility or publication authority.
    ///
    /// Dirty kernels and Node description projections are installed by the caller's prepared
    /// patch. All geometry consumers wait for the target's ordinary first layout/prepaint;
    /// transferred geometry and Taffy solved stamps grant no stable-frame shortcut. Old derived
    /// metadata, caches and gestures stay in the source, whose retention owns their destruction.
    /// The caller also owns displaced-kernel custody and same-namespace resource cleanup.
    pub(crate) fn move_fixed_physical_owner_into(&mut self, target: &mut UiTree) -> Result<(), ()> {
        if !self.fixed_physical_owner_is_eligible()
            || !target.fixed_physical_target_storage_is_empty()
            || !target.fixed_physical_target_metadata_is_fresh()
        {
            return Err(());
        }

        // Whole-batch validation precedes the first take. No Node/kernel is cloned, rebuilt,
        // executed or cleaned up, and no replacement NodeId or Taffy node is requested.
        target.nodes = std::mem::take(&mut self.nodes);
        target.element_node_index = std::mem::take(&mut self.element_node_index);
        target.live_topology = std::mem::take(&mut self.live_topology);
        target.layers = std::mem::take(&mut self.layers);
        target.layer_order = std::mem::take(&mut self.layer_order);
        target.root_to_layer = std::mem::take(&mut self.root_to_layer);
        target.base_layer = self.base_layer.take();
        target.layout_engine = std::mem::take(&mut self.layout_engine);
        target.layout_invalidations_count = std::mem::take(&mut self.layout_invalidations_count);
        target.invalidated_layout_nodes = std::mem::take(&mut self.invalidated_layout_nodes);
        target.invalidated_paint_nodes = std::mem::take(&mut self.invalidated_paint_nodes);
        target.invalidated_hit_test_nodes = std::mem::take(&mut self.invalidated_hit_test_nodes);
        Ok(())
    }

    fn fixed_physical_target_storage_is_empty(&self) -> bool {
        self.nodes.is_empty()
            && self.layers.is_empty()
            && self.layer_order.is_empty()
            && self.root_to_layer.is_empty()
            && self.base_layer.is_none()
            && self.live_topology_epoch() == LiveTopologyEpoch::default()
            && self.layout_engine.debug_independent_root_nodes().is_empty()
            && self.layout_engine.solve_count() == 0
            && self.layout_invalidations_count == 0
            && self.invalidated_layout_nodes == 0
            && self.invalidated_paint_nodes == 0
            && self.invalidated_hit_test_nodes == 0
    }

    // Guard the fresh-target contract at its observable phase/cache gates, without building a
    // second retained-product census. The caller constructs it with Default before commit and
    // authenticates all target products. Handler/focus/Window staging is deliberately allowed.
    fn fixed_physical_target_metadata_is_fresh(&self) -> bool {
        !self.view_cache_enabled
            && !self.inspection_active
            && !self.debug_enabled
            && !self.debug_retained_state_ever_used
            && self.captured.is_empty()
            && self.pointer_gestures.is_empty()
            && self.active_touch_drag_target.is_empty()
            && self.last_pointer_move_hit.is_empty()
            && self.touch_pointer_down_outside_candidates.is_empty()
            && self.last_internal_drag_target.is_none()
            && !self.ime_allowed
            && !self.ime_composing
            && self.suppress_text_input_until_key_up.is_none()
            && self.pending_shortcut.keystrokes.is_empty()
            && self.pending_shortcut.focus.is_none()
            && self.pending_shortcut.barrier_root.is_none()
            && self.pending_shortcut.fallback.is_none()
            && self.pending_shortcut.timer.is_none()
            && self.pending_shortcut.capture_next_text_input_key.is_none()
            && self.pending_shortcut.key_contexts.is_empty()
            && !self.replaying_pending_shortcut
            && self.alt_menu_bar_arm_key.is_none()
            && !self.alt_menu_bar_canceled
            && self.observed_in_layout.retained_product_is_code_free()
            && self.observed_in_paint.retained_product_is_code_free()
            && self
                .observed_globals_in_layout
                .retained_product_is_code_free()
            && self
                .observed_globals_in_paint
                .retained_product_is_code_free()
            && self.measure_stack.is_empty()
            && self.measure_cache_this_frame.is_empty()
            && self.paint_pass == 0
            && self.scratch_pending_invalidations.is_empty()
            && self.scratch_node_stack.is_empty()
            && self.scratch_element_nodes.is_empty()
            && self.scratch_paint_observed_deps_presence.is_empty()
            && !self.scratch_paint_observed_deps_presence_active
            && self.scratch_bounds_records.is_empty()
            && self.scratch_element_root_bounds_records.is_empty()
            && self.scratch_prev_element_root_bounds_records.is_empty()
            && self.scratch_visual_bounds_records.is_empty()
            && self.layout_call_depth == 0
            && self.layout_performed_nodes.is_empty()
            && self.last_layout_frame_id.is_none()
            && self.last_layout_bounds.is_none()
            && self.last_layout_scale_factor.is_none()
            && !self.interactive_resize_active
            && !self.interactive_resize_needs_full_rebuild
            && self.interactive_resize_stable_frames == 0
            && self.interactive_resize_last_updated_frame.is_none()
            && self.interactive_resize_last_bounds_delta.is_none()
            && self
                .clean_geometry_scroll_side_effect_fallback_nodes
                .is_empty()
            && self.viewport_roots.is_empty()
            && self.current_frame_viewport_roots.is_empty()
            && self.retained_viewport_root_bounds.is_empty()
            && self.pending_barrier_relayouts.is_empty()
            && self.pending_declarative_window_snapshot_roots.is_empty()
            && !self.pending_post_layout_window_runtime_snapshot_refine
            && self.dispatch_snapshot_products.generation() == 0
            && self.command_routing_snapshots.command_availability_revision == 0
            && self
                .command_routing_snapshots
                .action_availability_signature
                .is_none()
            && self
                .command_routing_snapshots
                .focus_traversal_availability
                .is_none()
            && self
                .command_routing_snapshots
                .command_availability_interest
                .is_none()
            && self.window_paint_replay.source_generation() == 0
            && self.window_paint_replay.target_generation() == 0
            && self.window_paint_replay.stats() == paint_cache::WindowPaintReplayStats::default()
            && self.interaction_cache.prev_records.is_empty()
            && self.interaction_cache.records.is_empty()
            && self.interaction_cache.source_generation == 0
            && self.interaction_cache.target_generation == 0
            && self.view_boundaries.is_empty()
            && self.retained_paint_cache_entries.is_empty()
            && self.dirty_view_frontier.is_empty()
            && self.last_redraw_request_tick.is_none()
            && self.propagation_depth_generation == 0
            && self.propagation_depth_cache.is_empty()
            && self.propagation_chain.is_empty()
            && self.propagation_entries.is_empty()
            && self.semantics.is_none()
            && self.accessibility.publication().is_none()
            && self.semantics_dirty
            && self.semantics_dirty_all
            && !self.semantics_requested
            && self.layout_node_profile.is_none()
            && self.measure_node_profile.is_none()
            && self.scroll_layout_kind_profile_stack.is_empty()
            && self.deferred_cleanup.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::action::ActivateReason;
    use crate::authoring::{ActivateOutcome, Listener};
    use crate::declarative::{ElementRecord, KernelElementKind};
    use fret_core::{MouseButton, TextBlobId, TextMetrics};
    use fret_runtime::resource::ScopeKey;

    fn record(element: u64, kind: KernelElementKind) -> ElementRecord {
        ElementRecord::new(GlobalElementId(element), kind)
    }

    fn fixture() -> (UiTree, [NodeId; 5]) {
        let mut source = UiTree::default();
        let root = source.create_element_node(record(1, KernelElementKind::Stack));
        let flex = source.create_element_node(record(2, KernelElementKind::Flex));
        let container = source.create_element_node(record(3, KernelElementKind::Container));
        let text = source.create_element_node(record(4, KernelElementKind::Text));
        let pressable = source.create_element_node(record(5, KernelElementKind::Pressable));
        source.set_children(container, vec![text]);
        source.set_children(flex, vec![container]);
        source.set_children(root, vec![flex, pressable]);
        source.set_root(root);
        let nodes = [root, flex, container, text, pressable];
        source.layout_engine.begin_frame(FrameId(27));
        for node in nodes {
            source
                .layout_engine
                .request_layout_node(node)
                .expect("fixture must allocate a real Taffy node");
        }
        source.layout_engine.set_children(root, &[flex, pressable]);
        source.layout_engine.set_children(flex, &[container]);
        source.layout_engine.set_children(container, &[text]);
        assert!(source.fixed_physical_owner_is_eligible());
        (source, nodes)
    }

    #[test]
    fn core_move_preserves_physical_identity_and_staged_interaction() {
        struct HandlerTarget;
        let mut app = fret_runtime::Application::new();
        let authority = crate::publication::acquire_window_ui_authority_for_test(&mut app);
        let window = app
            .create_window_scope(ScopeKey::from_u128(0xf4e7_2701), "physical owner", None)
            .unwrap();
        let entity = app.new_entity(HandlerTarget).unwrap();
        let draft = app.begin_window_publication(&authority, window).unwrap();
        let placement = app.create_view_placement(&draft, entity.id()).unwrap();
        let attempt = app.begin_view_render(&draft, placement).unwrap();
        let listener = Listener::new(
            attempt.listener(|_: &mut HandlerTarget, _: ActivateReason, _| {
                Ok(ActivateOutcome::none())
            }),
        );
        let prepared = app
            .prepare_window_publication_with_handlers(
                &authority,
                draft,
                vec![attempt.seal()],
                vec![listener.bind_activate()],
            )
            .unwrap();
        let element = GlobalElementId(5);
        let binding = UiHandlerBinding::from_prepared(prepared.handler_bindings()[0], element);
        let (mut source, nodes) = fixture();
        let pointer = PointerId(27);
        source.captured.insert(pointer, nodes[4]);
        source.pointer_gestures.record(
            nodes[4],
            pointer,
            MouseButton::Left,
            PointerDownSnapshot {
                position: Point::default(),
                hit_is_text_input: false,
                hit_is_pressable: true,
                hit_pressable_target: Some(element),
                hit_pressable_target_in_descendant_subtree: false,
            },
        );
        source.last_layout_frame_id = Some(FrameId(27));
        source.last_layout_bounds = Some(Rect::default());
        source.last_layout_scale_factor = Some(2.0);
        source.paint_pass = 9;
        let _ = source.cached_dispatch_snapshot_for_layer_roots(FrameId(27), &[nodes[0]], None);
        let addresses = nodes.map(|node| source.installed_element_kernel_address(node).unwrap());
        let node_addresses = nodes.map(|node| std::ptr::from_ref(&source.nodes[node]));
        let child_addresses = nodes.map(|node| source.nodes[node].children.as_ptr());
        let children = nodes.map(|node| source.nodes[node].children.clone());
        let layout_ids = nodes.map(|node| {
            source
                .layout_engine
                .layout_id_for_node(node)
                .expect("fixture must retain its real layout ID")
        });
        let handles = nodes.map(|node| source.stable_node_handle_for_node(node).unwrap());
        let epoch = source.live_topology_epoch();
        let base = source.base_layer;
        let counters = source.test_invalidation_counters();
        let hit_test_count = source.invalidated_hit_test_nodes;
        let subtree_counts = nodes.map(|node| source.nodes[node].subtree_layout_dirty_count);

        let mut target = UiTree::default();
        target.set_window(AppWindowId::default());
        assert!(matches!(
            target.stage_fixed_physical_interaction(
                vec![(element, binding), (element, binding)],
                Some(nodes[4]),
            ),
            Err(AuthoringError::DuplicateElementId { .. })
        ));
        assert!(matches!(
            target.stage_fixed_physical_interaction(
                vec![(GlobalElementId(4), binding)],
                Some(nodes[4]),
            ),
            Err(AuthoringError::HandlerBindingMismatch)
        ));
        assert!(target.activation_handlers.is_empty());
        assert_eq!(target.focus, None);
        target
            .stage_fixed_physical_interaction(vec![(element, binding)], Some(nodes[4]))
            .unwrap();
        assert!(target.nodes.is_empty());
        assert!(
            target
                .stage_fixed_physical_interaction(Vec::new(), None)
                .is_err()
        );
        assert_eq!(target.activation_handlers.get(&element), Some(&binding));
        assert_eq!(target.focus, Some(nodes[4]));

        source.move_fixed_physical_owner_into(&mut target).unwrap();
        assert_eq!(target.window, Some(AppWindowId::default()));
        assert_eq!(target.focus, Some(nodes[4]));
        assert_eq!(target.activation_handlers.get(&element), Some(&binding));
        assert!(target.overlay_dismiss_handlers.is_empty());
        assert_eq!(target.base_layer, base);
        assert_eq!(target.live_topology_epoch(), epoch);
        assert_eq!(target.test_invalidation_counters(), counters);
        assert_eq!(target.invalidated_hit_test_nodes, hit_test_count);
        for (index, node) in nodes.into_iter().enumerate() {
            assert_eq!(
                target.installed_element_kernel_address(node),
                Some(addresses[index])
            );
            assert_eq!(
                std::ptr::from_ref(&target.nodes[node]),
                node_addresses[index]
            );
            assert_eq!(target.nodes[node].children.as_ptr(), child_addresses[index]);
            assert_eq!(target.nodes[node].children, children[index]);
            assert_eq!(
                target.nodes[node].subtree_layout_dirty_count,
                subtree_counts[index]
            );
            assert_eq!(
                target.layout_engine.layout_id_for_node(node),
                Some(layout_ids[index])
            );
            assert_eq!(
                target.layout_engine.node_for_layout_id(layout_ids[index]),
                Some(node)
            );
            assert!(handles[index].is_current(&target));
            assert_eq!(
                target
                    .element_node_index
                    .handles_for(GlobalElementId(index as u64 + 1)),
                Some(&[handles[index]][..])
            );
            assert!(
                source
                    .element_node_index
                    .handles_for(GlobalElementId(index as u64 + 1))
                    .is_none()
            );
            assert!(source.layout_engine.layout_id_for_node(node).is_none());
            assert!(!source.node_is_reachable_from_layer_forest(node));
        }
        assert!(source.fixed_physical_target_storage_is_empty());
        assert!(target.captured.is_empty());
        assert!(target.pointer_gestures.is_empty());
        assert_eq!(source.captured.get(&pointer), Some(&nodes[4]));
        assert_eq!(
            source
                .pointer_gestures
                .active_entry_count_for_node(nodes[4]),
            1
        );
        assert_eq!(source.paint_pass, 9);
        assert_eq!(
            source.test_dispatch_snapshot_frame_product_cached_entries(),
            1
        );
        assert_eq!(target.paint_pass, 0);
        assert_eq!(target.last_layout_frame_id, None);
        assert_eq!(target.last_layout_bounds, None);
        assert_eq!(target.last_layout_scale_factor, None);
        assert_eq!(
            target.test_dispatch_snapshot_frame_product_cached_entries(),
            0
        );
        assert!(target.fixed_physical_owner_is_eligible());
    }

    #[test]
    fn ineligible_source_or_nonfresh_target_rejects_before_any_storage_move() {
        struct Behavior;
        impl TestNodeBehavior for Behavior {}
        for case in 0..34 {
            let (mut source, nodes) = fixture();
            let mut target = UiTree::default();
            match case {
                0 => source.nodes[nodes[3]].kernel = None,
                1 => {
                    source.nodes[nodes[3]].kernel = Some(NodeKernel::pending_element(record(
                        4,
                        KernelElementKind::Text,
                    )));
                }
                2 => source.nodes[nodes[3]].kernel = Some(NodeKernel::test_behavior(Behavior)),
                3 => source.nodes[nodes[3]].view_cache.enabled = true,
                4 => source.nodes[nodes[3]].widget_prepaint_enabled = true,
                5 => {
                    source.nodes[nodes[3]].text_boundary_mode_override =
                        Some(fret_runtime::TextBoundaryMode::Identifier);
                }
                6 => source.nodes[nodes[2]].children_write_policy = ChildrenWritePolicy::Barrier,
                7 => source
                    .deferred_cleanup
                    .push(NodeKernel::element(record(6, KernelElementKind::Text))),
                8 => source.nodes[nodes[2]].children.push(NodeId::default()),
                9 => source.nodes[nodes[3]].parent = Some(nodes[0]),
                10 => source.nodes[nodes[0]].children.push(nodes[1]),
                11 => source.nodes[nodes[3]].children.push(nodes[0]),
                12 => {
                    source.create_element_node(record(6, KernelElementKind::Text));
                }
                13 => {
                    source.nodes[nodes[0]].children.pop();
                    source.nodes[nodes[4]].parent = None;
                }
                14 => {
                    source.replace_child_parent_index(nodes[2], &[nodes[3]], &[]);
                }
                15 => source.view_cache_enabled = true,
                16 => source.pending_barrier_relayouts.push(nodes[2]),
                17 => {
                    source
                        .pending_declarative_window_snapshot_roots
                        .insert(nodes[0]);
                }
                18 => source.pending_post_layout_window_runtime_snapshot_refine = true,
                19 => {
                    source.dirty_view_frontier.mark_view(ViewId::from_raw(27));
                }
                20 => source.layout_call_depth = 1,
                21 => source.nodes[nodes[3]].view_cache_needs_rerender = true,
                22 => {
                    let base = source.base_layer.unwrap();
                    source.layers[base].blocks_underlay_input = true;
                }
                23 => {
                    source.layers[source.base_layer.unwrap()].wants_timer_events = false;
                }
                24 => {
                    source.set_node_element_record(
                        nodes[3],
                        record(4, KernelElementKind::ManagedSurface),
                    );
                }
                25 => source.nodes[nodes[3]].element = Some(GlobalElementId(99)),
                26 => {
                    target.create_element_node(record(1, KernelElementKind::Stack));
                }
                27 => target.last_layout_bounds = Some(Rect::default()),
                28 => {
                    target.captured.insert(PointerId(27), nodes[4]);
                }
                29 => {
                    source
                        .observed_in_layout
                        .by_subscriber
                        .insert(ObservationSubscriber::node(nodes[3]), Vec::new());
                }
                30 => {
                    source
                        .observed_in_paint
                        .by_subscriber
                        .insert(ObservationSubscriber::node(nodes[3]), Vec::new());
                }
                31 => {
                    source
                        .observed_globals_in_layout
                        .by_subscriber
                        .insert(ObservationSubscriber::node(nodes[3]), Vec::new());
                }
                32 => {
                    source
                        .observed_globals_in_paint
                        .by_subscriber
                        .insert(ObservationSubscriber::node(nodes[3]), Vec::new());
                }
                _ => {
                    target
                        .layout_engine
                        .request_layout_node(nodes[0])
                        .expect("occupied target must retain a real Taffy node");
                }
            }
            let source_addresses = nodes.map(|node| source.installed_element_kernel_address(node));
            let source_layout_ids = nodes.map(|node| source.layout_engine.layout_id_for_node(node));
            let source_nodes = source.nodes.len();
            let target_nodes = target.nodes.len();
            let epoch = source.live_topology_epoch();
            let counters = source.test_invalidation_counters();
            assert_eq!(
                source.move_fixed_physical_owner_into(&mut target),
                Err(()),
                "case {case}"
            );
            assert_eq!(source.nodes.len(), source_nodes, "case {case}");
            assert_eq!(target.nodes.len(), target_nodes, "case {case}");
            assert_eq!(source.live_topology_epoch(), epoch, "case {case}");
            assert_eq!(source.test_invalidation_counters(), counters, "case {case}");
            assert_eq!(
                nodes.map(|node| source.installed_element_kernel_address(node)),
                source_addresses,
                "case {case}"
            );
            assert_eq!(
                nodes.map(|node| source.layout_engine.layout_id_for_node(node)),
                source_layout_ids,
                "case {case}"
            );
        }
    }

    #[derive(Default)]
    struct TextServices {
        live: SlotMap<TextBlobId, ()>,
        released: Vec<TextBlobId>,
    }

    impl fret_core::TextService for TextServices {
        fn prepare(
            &mut self,
            _: &fret_core::TextInput,
            _: TextConstraints,
        ) -> (TextBlobId, TextMetrics) {
            panic!("physical transfer must not prepare text")
        }

        fn release(&mut self, blob: TextBlobId) {
            assert!(
                self.live.remove(blob).is_some(),
                "duplicate or foreign release"
            );
            self.released.push(blob);
        }
    }

    impl fret_core::PathService for TextServices {
        fn prepare(
            &mut self,
            _: &[fret_core::PathCommand],
            _: fret_core::PathStyle,
            _: fret_core::PathConstraints,
        ) -> (fret_core::PathId, fret_core::PathMetrics) {
            panic!("physical transfer must not prepare paths")
        }

        fn release(&mut self, _: fret_core::PathId) {
            panic!("unexpected path release")
        }
    }

    impl fret_core::SvgService for TextServices {
        fn register_svg(&mut self, _: &[u8]) -> fret_core::SvgId {
            panic!("unexpected SVG registration")
        }

        fn unregister_svg(&mut self, _: fret_core::SvgId) -> bool {
            panic!("unexpected SVG release")
        }
    }

    impl fret_core::MaterialService for TextServices {
        fn register_material(
            &mut self,
            _: fret_core::MaterialDescriptor,
        ) -> Result<fret_core::MaterialId, fret_core::MaterialRegistrationError> {
            panic!("unexpected material registration")
        }

        fn unregister_material(&mut self, _: fret_core::MaterialId) -> bool {
            panic!("unexpected material release")
        }
    }

    #[test]
    fn warm_text_custody_moves_once_and_source_cleanup_cannot_release_target_blobs() {
        let (mut source, nodes) = fixture();
        let mut services = TextServices::default();
        let blobs = [
            services.live.insert(()),
            services.live.insert(()),
            services.live.insert(()),
        ];
        match source.nodes[nodes[3]].kernel.as_mut().unwrap() {
            NodeKernel::Element(ElementKernelStorage::Installed(kernel)) => {
                kernel.test_seed_shared_description_text_resources(blobs);
            }
            _ => panic!("fixture must contain an installed Text kernel"),
        }
        // Historical derived records contain node coordinates, without separate release custody.
        let _ = source.cached_dispatch_snapshot_for_layer_roots(FrameId(27), &[nodes[0]], None);
        let _ = source.ensure_view_boundary_state(nodes[3]);
        let address = source.installed_element_kernel_address(nodes[3]).unwrap();
        let mut target = UiTree::default();
        source.move_fixed_physical_owner_into(&mut target).unwrap();
        assert_eq!(
            target.installed_element_kernel_address(nodes[3]),
            Some(address)
        );
        assert!(services.released.is_empty());
        assert!(blobs.iter().all(|blob| services.live.contains_key(*blob)));
        source.cleanup_all_resources(&mut services);
        assert!(services.released.is_empty());
        assert!(blobs.iter().all(|blob| services.live.contains_key(*blob)));
        assert!(!source.view_boundaries.is_empty());
        assert!(target.view_boundaries.is_empty());
        drop(source);
        assert!(services.released.is_empty());
        target.cleanup_all_resources(&mut services);
        assert!(services.live.is_empty());
        assert_eq!(services.released.len(), 3);
        assert!(blobs.iter().all(|blob| services.released.contains(blob)));
        target.cleanup_all_resources(&mut services);
        assert_eq!(services.released.len(), 3);
    }
}
