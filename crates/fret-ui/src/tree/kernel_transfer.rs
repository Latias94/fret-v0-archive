use super::node_storage::ElementKernelStorage;
use super::*;
use crate::declarative::ElementRecord;

/// Move-only local validation for one shared-description kernel transfer.
///
/// This is not publication authority: the caller authenticates the exact trees, Window, current
/// head, occurrence, shared description, and environment. Consume it only at the existing
/// post-head-swap retirement seam, before source cleanup or target phase admission.
#[must_use]
pub(crate) struct PreparedKernelTransfer {
    source_node: NodeId,
    target_node: NodeId,
    expected: ElementRecord,
}

fn kernel_transfer_source_matches(source: &Node, expected: ElementRecord) -> bool {
    if source.element != Some(expected.element()) {
        return false;
    }
    match source.kernel.as_ref() {
        Some(NodeKernel::Element(ElementKernelStorage::Installed(element))) => {
            element.record() == expected && element.can_transfer_shared_description_kernel()
        }
        _ => false,
    }
}

fn kernel_transfer_pair_matches(source: &Node, target: &Node, expected: ElementRecord) -> bool {
    target.element == Some(expected.element())
        && matches!(
            target.kernel.as_ref(),
            Some(NodeKernel::Element(ElementKernelStorage::Pending(record))) if *record == expected
        )
        && kernel_transfer_source_matches(source, expected)
}

impl UiTree {
    pub(crate) const fn element_storage_sizes() -> (usize, usize) {
        (
            size_of::<Node>(),
            size_of::<crate::declarative::ElementKernelState>(),
        )
    }

    #[cfg(test)]
    pub(crate) fn installed_element_kernel_address(&self, node: NodeId) -> Option<usize> {
        match self.nodes.get(node)?.kernel.as_ref()? {
            NodeKernel::Element(ElementKernelStorage::Installed(element)) => {
                Some(std::ptr::from_ref(&**element) as usize)
            }
            _ => None,
        }
    }

    /// Checks local source eligibility before choosing a pending candidate node.
    ///
    /// Window, head, occurrence, shared-description, and environment checks remain caller-owned.
    pub(crate) fn can_prepare_kernel_transfer_from_source(
        &self,
        source_node: NodeId,
        expected: ElementRecord,
    ) -> bool {
        self.nodes
            .get(source_node)
            .is_some_and(|source| kernel_transfer_source_matches(source, expected))
    }

    pub(crate) fn pending_element_kernel_nodes(&self) -> impl Iterator<Item = NodeId> + '_ {
        self.nodes.iter().filter_map(|(node, entry)| {
            matches!(
                entry.kernel.as_ref(),
                Some(NodeKernel::Element(ElementKernelStorage::Pending(_)))
            )
            .then_some(node)
        })
    }

    /// Computes authoritative child-edge attachment once for an entire handoff batch.
    ///
    /// Parent pointers alone do not prove attachment. Keeping this traversal outside the pair
    /// loop avoids repeating a whole-forest reachability search for every preserved kernel.
    pub(crate) fn attached_nodes_for_kernel_handoff(
        &self,
    ) -> Result<HashSet<NodeId>, std::collections::TryReserveError> {
        let mut attached = HashSet::new();
        let mut pending = Vec::new();
        attached.try_reserve(self.nodes.len())?;
        pending.try_reserve_exact(self.nodes.len())?;
        for &layer in &self.layer_order {
            if let Some(entry) = self.layers.get(layer)
                && self.root_to_layer.get(&entry.root) == Some(&layer)
                && self.nodes.contains_key(entry.root)
                && attached.insert(entry.root)
            {
                pending.push(entry.root);
            }
        }
        while let Some(node) = pending.pop() {
            for &child in &self.nodes[node].children {
                if self.nodes.contains_key(child) && attached.insert(child) {
                    pending.push(child);
                }
            }
        }
        Ok(attached)
    }

    /// Preflights local storage without moving the source or allocating a replacement kernel.
    pub(crate) fn prepare_one_kernel_transfer(
        &self,
        source_node: NodeId,
        target: &UiTree,
        target_node: NodeId,
        expected: ElementRecord,
    ) -> Option<PreparedKernelTransfer> {
        let source = self.nodes.get(source_node)?;
        let target = target.nodes.get(target_node)?;
        kernel_transfer_pair_matches(source, target, expected).then_some(PreparedKernelTransfer {
            source_node,
            target_node,
            expected,
        })
    }
}

impl PreparedKernelTransfer {
    pub(crate) fn matches(&self, source: &UiTree, target: &UiTree) -> bool {
        source
            .nodes
            .get(self.source_node)
            .zip(target.nodes.get(self.target_node))
            .is_some_and(|(source, target)| {
                kernel_transfer_pair_matches(source, target, self.expected)
            })
    }

    /// Revalidates before the only destructive operation; rejection leaves both kernels intact.
    ///
    /// The exclusive borrows cover validation through installation. No allocation or fallible
    /// operation separates the source take from installation into the resource-free target.
    pub(crate) fn apply(self, source: &mut UiTree, target: &mut UiTree) -> Result<(), ()> {
        let source = source.nodes.get_mut(self.source_node).ok_or(())?;
        let target = target.nodes.get_mut(self.target_node).ok_or(())?;
        if !kernel_transfer_pair_matches(source, target, self.expected) {
            return Err(());
        }
        target.kernel = source.kernel.take();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::declarative::{ElementKernelState, KernelElementKind};
    use fret_core::{TextBlobId, TextMetrics};

    #[derive(Default)]
    struct TextCustodyServices {
        live: SlotMap<TextBlobId, ()>,
        released: Vec<TextBlobId>,
    }

    impl TextCustodyServices {
        fn warm_blobs(&mut self) -> [TextBlobId; 3] {
            [
                self.live.insert(()),
                self.live.insert(()),
                self.live.insert(()),
            ]
        }
    }

    impl fret_core::TextService for TextCustodyServices {
        fn prepare(
            &mut self,
            _input: &fret_core::TextInput,
            _constraints: TextConstraints,
        ) -> (TextBlobId, TextMetrics) {
            panic!("kernel transfer must not prepare text")
        }

        fn release(&mut self, blob: TextBlobId) {
            assert!(
                self.live.remove(blob).is_some(),
                "duplicate or foreign text release"
            );
            self.released.push(blob);
        }
    }

    impl fret_core::PathService for TextCustodyServices {
        fn prepare(
            &mut self,
            _commands: &[fret_core::PathCommand],
            _style: fret_core::PathStyle,
            _constraints: fret_core::PathConstraints,
        ) -> (fret_core::PathId, fret_core::PathMetrics) {
            panic!("kernel transfer must not prepare paths")
        }

        fn release(&mut self, _path: fret_core::PathId) {
            panic!("kernel transfer must not release paths")
        }
    }

    impl fret_core::SvgService for TextCustodyServices {
        fn register_svg(&mut self, _bytes: &[u8]) -> fret_core::SvgId {
            panic!("kernel transfer must not register SVGs")
        }

        fn unregister_svg(&mut self, _svg: fret_core::SvgId) -> bool {
            panic!("kernel transfer must not unregister SVGs")
        }
    }

    impl fret_core::MaterialService for TextCustodyServices {
        fn register_material(
            &mut self,
            _desc: fret_core::MaterialDescriptor,
        ) -> Result<fret_core::MaterialId, fret_core::MaterialRegistrationError> {
            panic!("kernel transfer must not register materials")
        }

        fn unregister_material(&mut self, _id: fret_core::MaterialId) -> bool {
            panic!("kernel transfer must not unregister materials")
        }
    }

    fn text_record() -> ElementRecord {
        ElementRecord::new(GlobalElementId(0x2701), KernelElementKind::Text)
    }

    fn installed(tree: &UiTree, node: NodeId) -> &ElementKernelState {
        match tree.nodes[node].kernel.as_ref().unwrap() {
            NodeKernel::Element(ElementKernelStorage::Installed(element)) => element,
            _ => panic!("expected an installed production kernel"),
        }
    }

    fn warm_source(services: &mut TextCustodyServices) -> (UiTree, NodeId, [TextBlobId; 3]) {
        let mut tree = UiTree::default();
        let node = tree.create_element_node(text_record());
        let blobs = services.warm_blobs();
        match tree.nodes[node].kernel.as_mut().unwrap() {
            NodeKernel::Element(ElementKernelStorage::Installed(element)) => {
                element.test_seed_shared_description_text_resources(blobs);
            }
            _ => panic!("expected an installed production kernel"),
        }
        (tree, node, blobs)
    }

    fn assert_live(services: &TextCustodyServices, blobs: [TextBlobId; 3]) {
        assert_eq!(services.live.len(), blobs.len());
        assert!(
            blobs
                .into_iter()
                .all(|blob| services.live.contains_key(blob))
        );
        assert!(services.released.is_empty());
    }

    fn assert_pending(tree: &UiTree, node: NodeId, expected: ElementRecord) {
        assert!(matches!(
            tree.nodes[node].kernel.as_ref(),
            Some(NodeKernel::Element(ElementKernelStorage::Pending(record))) if *record == expected
        ));
    }

    #[test]
    fn whole_tree_retirement_cleans_unattached_and_deferred_owners_once() {
        let mut services = TextCustodyServices::default();
        let (mut tree, root, root_blobs) = warm_source(&mut services);
        tree.set_root(root);
        let address = tree.installed_element_kernel_address(root).unwrap();
        let mut all_blobs = root_blobs.to_vec();
        for (id, deferred) in [(28, false), (29, true)] {
            let record = ElementRecord::new(GlobalElementId(id), KernelElementKind::Text);
            let node = tree.create_element_node(record);
            let blobs = services.warm_blobs();
            match tree.nodes[node].kernel.as_mut().unwrap() {
                NodeKernel::Element(ElementKernelStorage::Installed(element)) => {
                    element.test_seed_shared_description_text_resources(blobs);
                }
                _ => panic!("expected an installed production kernel"),
            }
            all_blobs.extend(blobs);
            if deferred {
                let kernel = tree.nodes[node].kernel.take().unwrap();
                tree.deferred_cleanup.push(kernel);
            }
        }
        tree.create_pending_element_node(text_record());
        tree.cleanup_all_resources(&mut services);
        assert!(services.live.is_empty());
        assert_eq!(services.released.len(), all_blobs.len());
        assert!(
            all_blobs
                .iter()
                .all(|blob| services.released.contains(blob))
        );
        assert_eq!(tree.installed_element_kernel_address(root), Some(address));
        assert_eq!(tree.deferred_cleanup.len(), 1);
        tree.cleanup_all_resources(&mut services);
        assert_eq!(services.released.len(), all_blobs.len());
    }

    #[test]
    fn batch_attachment_uses_child_edges_and_covers_hidden_layers_without_repeated_visits() {
        let mut tree = UiTree::default();
        let root = tree.create_element_node(text_record());
        tree.set_root(root);
        let child = tree.create_pending_element_node(text_record());
        tree.set_children(root, vec![child]);
        let unattached = tree.create_element_node(text_record());
        tree.nodes[unattached].parent = Some(root);
        let overlay = tree.create_element_node(text_record());
        let layer = tree.push_overlay_root(overlay, false);
        tree.set_layer_visible(layer, false);
        let attached = tree.attached_nodes_for_kernel_handoff().unwrap();
        assert_eq!(attached, HashSet::from([root, child, overlay]));
        assert!(!attached.contains(&unattached));
        // A repeated edge/cycle must not duplicate work or accept the parent-only node.
        tree.nodes[child].children = vec![root, child];
        assert_eq!(tree.attached_nodes_for_kernel_handoff().unwrap(), attached);
    }

    #[test]
    fn source_only_preflight_checks_eligibility_and_rejects_stale_generations() {
        let mut services = TextCustodyServices::default();
        let (mut source, source_node, blobs) = warm_source(&mut services);
        let address = std::ptr::from_ref(installed(&source, source_node));
        assert!(source.can_prepare_kernel_transfer_from_source(source_node, text_record()));

        let container = ElementRecord::new(text_record().element(), KernelElementKind::Container);
        assert!(!source.can_prepare_kernel_transfer_from_source(source_node, container));
        source.nodes[source_node]
            .kernel
            .as_mut()
            .unwrap()
            .replace_element_record(container);
        assert_eq!(installed(&source, source_node).record(), container);
        assert!(!source.can_prepare_kernel_transfer_from_source(source_node, container));
        assert_eq!(address, std::ptr::from_ref(installed(&source, source_node)));
        assert_live(&services, blobs);

        let pending = source.create_pending_element_node(text_record());
        assert!(!source.can_prepare_kernel_transfer_from_source(pending, text_record()));
        source.remove_subtree(&mut services, source_node);
        let replacement = source.create_element_node(text_record());
        assert_ne!(source_node, replacement);
        assert!(!source.can_prepare_kernel_transfer_from_source(source_node, text_record()));
        assert!(source.can_prepare_kernel_transfer_from_source(replacement, text_record()));
        assert!(services.live.is_empty());
        assert_eq!(services.released.len(), blobs.len());
    }

    #[test]
    fn dropping_prepared_plan_and_candidate_preserves_source_box_and_warm_resources() {
        let mut services = TextCustodyServices::default();
        let (mut source, source_node, blobs) = warm_source(&mut services);
        let address = std::ptr::from_ref(installed(&source, source_node));
        {
            let mut target = UiTree::default();
            let target_node = target.create_pending_element_node(text_record());
            {
                let _plan = source
                    .prepare_one_kernel_transfer(source_node, &target, target_node, text_record())
                    .unwrap();
                assert_pending(&target, target_node, text_record());
                assert_live(&services, blobs);
            }
            target.cleanup_subtree(&mut services, target_node);
            target.flush_deferred_cleanup(&mut services);
        }
        assert_eq!(address, std::ptr::from_ref(installed(&source, source_node)));
        assert_live(&services, blobs);
        source.cleanup_subtree(&mut services, source_node);
        assert!(services.live.is_empty());
        assert_eq!(services.released.len(), blobs.len());
    }

    #[test]
    fn apply_moves_same_box_and_only_new_owner_releases_warm_text_resources() {
        let mut services = TextCustodyServices::default();
        let (mut source, source_node, blobs) = warm_source(&mut services);
        let address = std::ptr::from_ref(installed(&source, source_node));
        let mut target = UiTree::default();
        let target_node = target.create_pending_element_node(text_record());
        // Generational node values are tree-local, so equal values must remain admissible.
        assert_eq!(source_node, target_node);
        let plan = source
            .prepare_one_kernel_transfer(source_node, &target, target_node, text_record())
            .unwrap();

        plan.apply(&mut source, &mut target).unwrap();

        assert!(source.nodes[source_node].kernel.is_none());
        assert_eq!(address, std::ptr::from_ref(installed(&target, target_node)));
        source.cleanup_subtree(&mut services, source_node);
        source.remove_subtree(&mut services, source_node);
        source.flush_deferred_cleanup(&mut services);
        assert_live(&services, blobs);
        target.cleanup_subtree(&mut services, target_node);
        target.cleanup_subtree(&mut services, target_node);
        target.remove_subtree(&mut services, target_node);
        target.flush_deferred_cleanup(&mut services);
        assert!(services.live.is_empty());
        assert_eq!(services.released.len(), blobs.len());
        assert!(
            blobs
                .into_iter()
                .all(|blob| services.released.contains(&blob))
        );
    }

    #[test]
    fn wrong_record_or_installed_target_is_rejected_before_source_move() {
        let mut services = TextCustodyServices::default();
        let (mut source, source_node, blobs) = warm_source(&mut services);
        let address = std::ptr::from_ref(installed(&source, source_node));
        let mut target = UiTree::default();
        let target_node = target.create_pending_element_node(text_record());
        let other_element = ElementRecord::new(GlobalElementId(0x2702), KernelElementKind::Text);
        let other_kind = ElementRecord::new(text_record().element(), KernelElementKind::Stack);
        for wrong in [other_element, other_kind] {
            assert!(
                source
                    .prepare_one_kernel_transfer(source_node, &target, target_node, wrong)
                    .is_none()
            );
            let plan = source
                .prepare_one_kernel_transfer(source_node, &target, target_node, text_record())
                .unwrap();
            target.nodes[target_node].kernel = Some(NodeKernel::pending_element(wrong));
            assert_eq!(plan.apply(&mut source, &mut target), Err(()));
            assert_eq!(address, std::ptr::from_ref(installed(&source, source_node)));
            assert_pending(&target, target_node, wrong);
            target.nodes[target_node].kernel = Some(NodeKernel::pending_element(text_record()));
        }
        let plan = source
            .prepare_one_kernel_transfer(source_node, &target, target_node, text_record())
            .unwrap();
        target.nodes[target_node].kernel = Some(NodeKernel::element(text_record()));
        let target_address = std::ptr::from_ref(installed(&target, target_node));
        assert_eq!(plan.apply(&mut source, &mut target), Err(()));
        assert_eq!(address, std::ptr::from_ref(installed(&source, source_node)));
        assert_eq!(
            target_address,
            std::ptr::from_ref(installed(&target, target_node))
        );
        assert!(
            source
                .prepare_one_kernel_transfer(source_node, &target, target_node, text_record())
                .is_none()
        );
        assert_live(&services, blobs);
        source.cleanup_subtree(&mut services, source_node);
        target.cleanup_subtree(&mut services, target_node);
    }

    #[test]
    fn stale_target_generation_and_missing_kernel_leave_source_untouched() {
        let mut services = TextCustodyServices::default();
        let (mut source, source_node, blobs) = warm_source(&mut services);
        let address = std::ptr::from_ref(installed(&source, source_node));
        let mut target = UiTree::default();
        let target_node = target.create_pending_element_node(text_record());
        let plan = source
            .prepare_one_kernel_transfer(source_node, &target, target_node, text_record())
            .unwrap();
        target.remove_subtree(&mut services, target_node);
        let replacement = target.create_pending_element_node(text_record());
        assert_ne!(target_node, replacement);
        assert_eq!(plan.apply(&mut source, &mut target), Err(()));
        assert_pending(&target, replacement, text_record());
        assert!(
            source
                .prepare_one_kernel_transfer(source_node, &target, target_node, text_record())
                .is_none()
        );

        let plan = source
            .prepare_one_kernel_transfer(source_node, &target, replacement, text_record())
            .unwrap();
        target.nodes[replacement].kernel = None;
        assert_eq!(plan.apply(&mut source, &mut target), Err(()));
        assert!(target.nodes[replacement].kernel.is_none());
        assert_eq!(address, std::ptr::from_ref(installed(&source, source_node)));
        assert_live(&services, blobs);
        source.cleanup_subtree(&mut services, source_node);
    }

    #[test]
    fn stale_source_generation_cannot_move_a_replacement_kernel() {
        let mut services = TextCustodyServices::default();
        let mut source = UiTree::default();
        let source_node = source.create_element_node(text_record());
        let mut target = UiTree::default();
        let target_node = target.create_pending_element_node(text_record());
        let plan = source
            .prepare_one_kernel_transfer(source_node, &target, target_node, text_record())
            .unwrap();
        source.remove_subtree(&mut services, source_node);
        let replacement = source.create_element_node(text_record());
        let address = std::ptr::from_ref(installed(&source, replacement));
        assert_ne!(source_node, replacement);
        assert_eq!(plan.apply(&mut source, &mut target), Err(()));
        assert_eq!(address, std::ptr::from_ref(installed(&source, replacement)));
        assert_pending(&target, target_node, text_record());
    }

    #[test]
    fn apply_rechecks_source_kind_before_moving_warm_resources() {
        let mut services = TextCustodyServices::default();
        let (mut source, source_node, blobs) = warm_source(&mut services);
        let address = std::ptr::from_ref(installed(&source, source_node));
        let mut target = UiTree::default();
        let target_node = target.create_pending_element_node(text_record());
        let plan = source
            .prepare_one_kernel_transfer(source_node, &target, target_node, text_record())
            .unwrap();
        let wrong = ElementRecord::new(text_record().element(), KernelElementKind::Stack);
        source.nodes[source_node]
            .kernel
            .as_mut()
            .unwrap()
            .replace_element_record(wrong);
        assert_eq!(plan.apply(&mut source, &mut target), Err(()));
        assert_eq!(address, std::ptr::from_ref(installed(&source, source_node)));
        assert_pending(&target, target_node, text_record());
        assert_live(&services, blobs);
        source.cleanup_subtree(&mut services, source_node);
    }

    #[test]
    fn apply_rechecks_actual_source_record_while_its_new_kind_remains_eligible() {
        let initial = ElementRecord::new(text_record().element(), KernelElementKind::Stack);
        let changed = ElementRecord::new(text_record().element(), KernelElementKind::Flex);
        let mut source = UiTree::default();
        let source_node = source.create_element_node(initial);
        let address = source
            .installed_element_kernel_address(source_node)
            .unwrap();
        let mut target = UiTree::default();
        let target_node = target.create_pending_element_node(initial);
        let plan = source
            .prepare_one_kernel_transfer(source_node, &target, target_node, initial)
            .unwrap();
        source.nodes[source_node]
            .kernel
            .as_mut()
            .unwrap()
            .replace_element_record(changed);
        assert!(source.can_prepare_kernel_transfer_from_source(source_node, changed));
        assert_eq!(plan.apply(&mut source, &mut target), Err(()));
        assert_eq!(
            source.installed_element_kernel_address(source_node),
            Some(address)
        );
        assert_pending(&target, target_node, initial);
    }

    #[test]
    fn apply_rechecks_resource_eligibility_even_when_record_is_unchanged() {
        let mut services = TextCustodyServices::default();
        let record = ElementRecord::new(text_record().element(), KernelElementKind::Container);
        let mut source = UiTree::default();
        let source_node = source.create_element_node(record);
        let address = std::ptr::from_ref(installed(&source, source_node));
        let mut target = UiTree::default();
        let target_node = target.create_pending_element_node(record);
        let plan = source
            .prepare_one_kernel_transfer(source_node, &target, target_node, record)
            .unwrap();
        let blobs = services.warm_blobs();
        match source.nodes[source_node].kernel.as_mut().unwrap() {
            NodeKernel::Element(ElementKernelStorage::Installed(element)) => {
                element.replace_record(text_record());
                element.test_seed_shared_description_text_resources(blobs);
                element.replace_record(record);
            }
            _ => panic!("expected an installed production kernel"),
        }
        assert_eq!(installed(&source, source_node).record(), record);
        assert_eq!(plan.apply(&mut source, &mut target), Err(()));
        assert_eq!(address, std::ptr::from_ref(installed(&source, source_node)));
        assert_pending(&target, target_node, record);
        assert_live(&services, blobs);
        source.cleanup_subtree(&mut services, source_node);
    }

    #[test]
    fn pending_phase_routes_panic_and_cleanup_releases_nothing() {
        let mut services = TextCustodyServices::default();
        let mut target = UiTree::default();
        let target_node = target.create_pending_element_node(text_record());
        assert!(target.retained_product_is_code_free(None));
        assert_eq!(target.node_element_record(target_node), Some(text_record()));
        let kernel = target.nodes[target_node].kernel.as_ref().unwrap();
        assert_eq!(kernel.debug_type_name(), "PendingElementKernel");
        assert!(!kernel.can_transfer_virtual_row_custody());
        assert!(catch_unwind(AssertUnwindSafe(|| kernel.semantics_present())).is_err());
        assert!(
            catch_unwind(AssertUnwindSafe(|| {
                kernel.hit_test(Rect::default(), Point::default())
            }))
            .is_err()
        );
        assert!(
            catch_unwind(AssertUnwindSafe(|| {
                target.with_node_kernel_mut(target_node, |kernel, _| {
                    kernel.sync_hit_test_gate(true);
                });
            }))
            .is_err()
        );
        let mut app = fret_runtime::Application::new();
        assert!(
            catch_unwind(AssertUnwindSafe(|| {
                target.with_node_kernel_mut(target_node, |kernel, tree| {
                    let mut observe_model = |_, _| {};
                    let mut observe_global = |_, _| {};
                    let mut cx = LayoutCx {
                        app: &mut app,
                        tree,
                        node: target_node,
                        phase: crate::window_phase::WindowUiPhase::legacy(None),
                        window: None,
                        focus: None,
                        children: &[],
                        bounds: Rect::default(),
                        available: Size::default(),
                        pass_kind: crate::layout_pass::LayoutPassKind::Probe,
                        overflow_ctx: crate::layout::overflow::LayoutOverflowContext::default(),
                        scale_factor: 1.0,
                        services: &mut services,
                        observe_model: &mut observe_model,
                        observe_global: &mut observe_global,
                    };
                    kernel.layout(&mut cx)
                });
            }))
            .is_err()
        );
        assert_pending(&target, target_node, text_record());
        target.cleanup_subtree(&mut services, target_node);
        target.remove_subtree(&mut services, target_node);
        target.flush_deferred_cleanup(&mut services);
        assert!(services.released.is_empty());
    }

    #[test]
    fn pending_platform_text_input_routes_fail_before_frame_lookup() {
        let mut app = fret_runtime::Application::new();
        let phase = crate::window_phase::WindowUiPhase::legacy(None);
        let mut target = UiTree::default();
        let target_node = target.create_pending_element_node(text_record());
        let storage = match target.nodes[target_node].kernel.as_ref().unwrap() {
            NodeKernel::Element(storage) => storage,
            _ => panic!("expected a production kernel"),
        };
        assert!(
            catch_unwind(AssertUnwindSafe(|| {
                storage.platform_text_input_frame_in_phase(
                    &phase,
                    &mut app,
                    AppWindowId::default(),
                    target_node,
                )
            }))
            .is_err()
        );
        assert!(
            catch_unwind(AssertUnwindSafe(|| {
                storage.platform_text_input_is_live_in_phase(
                    &phase,
                    &mut app,
                    AppWindowId::default(),
                    target_node,
                )
            }))
            .is_err()
        );
    }

    #[test]
    fn pending_kernel_storage_is_bounded_by_identity_and_two_words() {
        let budget = std::mem::size_of::<ElementRecord>() + 2 * std::mem::size_of::<usize>();
        assert!(
            std::mem::size_of::<Option<NodeKernel>>() <= budget,
            "pending must not inline a full kernel: node={}, kernel={}, storage={}, record={}",
            std::mem::size_of::<Node>(),
            std::mem::size_of::<NodeKernel>(),
            std::mem::size_of::<ElementKernelStorage>(),
            std::mem::size_of::<ElementRecord>(),
        );
    }
}
