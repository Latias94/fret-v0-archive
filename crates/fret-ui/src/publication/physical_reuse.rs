//! Fixed-shape publication reuse. Runtime authority remains in the ordinary head transaction.

use super::*;
use crate::declarative::{ElementInstance, ElementRecord, KernelElementKind};
use crate::element::{AnyElement, ElementKind, LayoutStyle, Length};
use crate::tree::{PreparedFixedTopologyPatch, RetiredKernelFragment};

#[cfg(test)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum PhysicalInstallFault {
    AfterCoreMove,
    AfterDirtyPatch,
}

#[cfg(test)]
std::thread_local! {
    static INSTALL_FAULT: std::cell::Cell<Option<PhysicalInstallFault>> = const { std::cell::Cell::new(None) };
}

#[cfg(test)]
pub(super) struct PhysicalInstallFaultGuard;

#[cfg(test)]
impl Drop for PhysicalInstallFaultGuard {
    fn drop(&mut self) {
        INSTALL_FAULT.set(None);
    }
}

#[cfg(test)]
pub(super) fn inject_install_fault(fault: PhysicalInstallFault) -> PhysicalInstallFaultGuard {
    assert!(INSTALL_FAULT.replace(Some(fault)).is_none());
    PhysicalInstallFaultGuard
}

#[cfg(test)]
fn check_install_fault(fault: PhysicalInstallFault) {
    assert!(
        INSTALL_FAULT.get() != Some(fault),
        "injected physical installation panic"
    );
}

pub(super) struct PreparedPhysicalPublication {
    source: WindowPublicationId,
    target: WindowPublicationId,
    window: AppWindowId,
    scope: fret_runtime::resource::ScopeId,
    root: NodeId,
    pairs: Vec<(NodeId, NodeId, ElementRecord)>,
    patch: Option<PreparedFixedTopologyPatch>,
    retired: RetiredKernelFragment,
    tree: UiTree,
    scratch_frame: WindowFrame,
}

fn authored_kind(element: &AnyElement) -> Option<KernelElementKind> {
    Some(match &element.kind {
        ElementKind::Container(_) => KernelElementKind::Container,
        ElementKind::Flex(_) => KernelElementKind::Flex,
        ElementKind::Stack(_) => KernelElementKind::Stack,
        ElementKind::Text(_) => KernelElementKind::Text,
        ElementKind::Pressable(props) if props.a11y.active_descendant.is_none() => {
            KernelElementKind::Pressable
        }
        _ => return None,
    })
}

fn boundary_layout(record: &ElementInstance) -> Option<LayoutStyle> {
    Some(match record {
        ElementInstance::Container(props) => props.layout,
        ElementInstance::Flex(props) => props.layout,
        ElementInstance::Stack(props) => props.layout,
        ElementInstance::Pressable(props) => props.layout,
        _ => return None,
    })
}

fn authored_layout(element: &AnyElement) -> Option<LayoutStyle> {
    Some(match &element.kind {
        ElementKind::Container(props) => props.layout,
        ElementKind::Flex(props) => props.layout,
        ElementKind::Stack(props) => props.layout,
        ElementKind::Pressable(props) => props.layout,
        _ => return None,
    })
}

fn definite(length: Length) -> bool {
    match length {
        Length::Px(value) => value.0.is_finite() && value.0 > 0.0,
        Length::Fraction(value) => value.is_finite() && value > 0.0,
        Length::Fill => true,
        Length::Auto => false,
    }
}

fn same_authored_shape(
    source: &DetachedWindowUiCandidate,
    node: NodeId,
    element: &AnyElement,
) -> bool {
    let Some(record) = source.frame.instances.get(node) else {
        return false;
    };
    let Some(kind) = authored_kind(element) else {
        return false;
    };
    let children = source.tree.children_ref(node);
    record.element == element.id
        && record.instance.kernel_kind() == kind
        && source.frame.instances.node_for_element(element.id) == Some(node)
        && source.tree.node_element_record(node) == Some(ElementRecord::new(element.id, kind))
        && record.supports_shared_description()
        && children.len() == element.children.len()
        && source
            .frame
            .children
            .get(node)
            .map_or(&[][..], AsRef::as_ref)
            == children
        && children
            .iter()
            .zip(&element.children)
            .all(|(&child, element)| same_authored_shape(source, child, element))
}

impl PreparedPhysicalPublication {
    pub(super) fn record_installed_work(
        &self,
        target: &WindowUiPublication,
        work: &mut WindowUiConstructionWork,
    ) {
        work.physical_owner_handoffs = work.physical_owner_handoffs.saturating_add(1);
        work.physical_reused_nodes = work.physical_reused_nodes.saturating_add(
            u64::try_from(target.candidate.frame.instances.len()).unwrap_or(u64::MAX),
        );
        work.physical_dirty_kernel_replacements = work
            .physical_dirty_kernel_replacements
            .saturating_add(u64::try_from(self.pairs.len()).unwrap_or(u64::MAX));
    }

    #[cfg(test)]
    pub(super) fn source_nodes_for_test(&self) -> HashSet<NodeId> {
        self.pairs.iter().map(|&(source, _, _)| source).collect()
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn prepare(
        source: &WindowUiPublication,
        target_publication: WindowPublicationId,
        build: &mut DetachedWindowUiBuild,
        hole: NodeId,
        element: &mut Option<AnyElement>,
        frame_id: FrameId,
        hooks: crate::declarative::AccessibilityHookKinds,
        theme: &crate::ThemeSnapshot,
        mut construction: Option<&mut WindowUiConstructionWork>,
    ) -> Result<Option<Self>, AuthoringError> {
        let Some(authored) = element.as_ref() else {
            return Ok(None);
        };
        if source.candidate.physical_pending
            || source.candidate.physical_geometry_pending
            || source.retained_field_inventory(None) != WindowUiProductInventory::Complete
            || !source.candidate.tree.fixed_physical_owner_is_eligible()
            || !source
                .candidate
                .tree
                .fixed_physical_frame_matches(&source.candidate.frame)
            || source.candidate.frame.instances.iter().any(|(node, _)| {
                node != source.root && !source.candidate.frame.instances.is_shared(node)
            })
            || !source.candidate.virtual_windows.is_empty()
            || !source.scroll_bindings.is_empty()
            || !source.overlay_focus_restores.is_empty()
            || !same_authored_shape(&source.candidate, hole, authored)
        {
            return Ok(None);
        }
        let Some(layout) = source
            .candidate
            .frame
            .instances
            .get(hole)
            .and_then(|record| boundary_layout(&record.instance))
        else {
            return Ok(None);
        };
        if authored_layout(authored) != Some(layout)
            || !definite(layout.size.width)
            || !definite(layout.size.height)
            || layout.flex.shrink != 0.0
            || source
                .candidate
                .tree
                .node_bounds(hole)
                .is_none_or(|bounds| bounds.size.width.0 <= 0.0 || bounds.size.height.0 <= 0.0)
        {
            return Ok(None);
        }
        // Only ordinary closed ancestors are admitted by whole-tree eligibility. The source
        // supplies the exact effective parent typography; no layout or service call runs here.
        let parent = source
            .candidate
            .tree
            .node_parent_in_layer_tree(hole)
            .ok_or(WindowPublicationError::PlacementPlanMismatch {
                publication: source.id,
            })?;
        let inherited = source
            .candidate
            .frame
            .instances
            .get(parent)
            .ok_or(WindowPublicationError::PlacementPlanMismatch {
                publication: source.id,
            })?
            .inherited_text_style
            .clone();
        let (candidate, state) = build.mount_parts();
        let child = element
            .take()
            .expect("read-only eligibility keeps the authored replacement");
        let (scratch_root, scroll) =
            crate::declarative::mount_detached_description_root_with_context(
                &mut candidate.tree,
                source.platform_window,
                source.bounds,
                &source.root_name,
                frame_id,
                state,
                hooks,
                &mut candidate.frame,
                vec![crate::declarative::DetachedMountElement::Authored(child)],
                theme,
                construction.as_deref_mut(),
                inherited,
            )
            .map_err(|error| AuthoringError::DuplicateElementId {
                element: error.element,
            })?;
        if !scroll.is_empty() || !candidate.tree.fixed_physical_scratch_is_cold() {
            return Err(AuthoringError::InvalidVirtualListSpec {
                reason: "closed physical replacement unexpectedly mounted a scroll owner",
            });
        }
        let [scratch_hole] = candidate.tree.children_ref(scratch_root) else {
            return Err(WindowPublicationError::PlacementPlanMismatch {
                publication: source.id,
            }
            .into());
        };
        let scratch_hole = *scratch_hole;
        let mut pairs = Vec::new();
        let mut pending = vec![(hole, scratch_hole)];
        pairs
            .try_reserve(candidate.frame.instances.len())
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        while let Some((old, new)) = pending.pop() {
            let record = candidate.tree.node_element_record(new).ok_or(
                WindowPublicationError::PlacementPlanMismatch {
                    publication: source.id,
                },
            )?;
            pairs.push((old, new, record));
            pending.extend(
                source
                    .candidate
                    .tree
                    .children_ref(old)
                    .iter()
                    .copied()
                    .zip(candidate.tree.children_ref(new).iter().copied()),
            );
        }
        let Some((patch, retired)) =
            PreparedFixedTopologyPatch::prepare(&source.candidate.tree, &candidate.tree, &pairs)
                .map_err(|_| AuthoringError::PublicationCapacity)?
        else {
            return Err(WindowPublicationError::PlacementPlanMismatch {
                publication: source.id,
            }
            .into());
        };
        let admitted = pairs.iter().map(|&(_, new, _)| new).collect::<HashSet<_>>();
        candidate
            .frame
            .staging_mut()
            .instances
            .seal_placement_descriptions(&candidate.view_placement_elements, &admitted)
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        let mapping = pairs
            .iter()
            .map(|&(old, new, _)| (old, new))
            .collect::<Vec<_>>();
        let Some(projected) = source
            .candidate
            .frame
            .project_fixed_topology_replacement(
                source.root,
                &candidate.frame,
                scratch_root,
                &mapping,
                frame_id,
                construction,
            )
            .map_err(|_| AuthoringError::PublicationCapacity)?
        else {
            return Err(WindowPublicationError::PlacementPlanMismatch {
                publication: source.id,
            }
            .into());
        };
        let scratch_frame = std::mem::replace(&mut candidate.frame, projected);
        for (node, record) in candidate.frame.instances.iter() {
            state.set_node_entry(
                record.element,
                crate::elements::NodeEntry {
                    node,
                    last_seen_frame: frame_id,
                    root: global_root(source.platform_window, &source.root_name),
                },
            );
            state.record_effective_opacity(record.element, 1.0);
            state.admit_declared_action_route_fallback_root(record.element);
            state.admit_declared_retained_subtree_boundary(record.element);
        }
        state.set_root_bounds(
            global_root(source.platform_window, &source.root_name),
            source.bounds,
        );
        candidate.physical_pending = true;
        candidate.physical_geometry_pending = true;
        let mut tree = UiTree::default();
        tree.set_window(source.platform_window);
        Ok(Some(Self {
            source: source.id,
            target: target_publication,
            window: source.platform_window,
            scope: source.window_scope,
            root: source.root,
            pairs,
            patch: Some(patch),
            retired,
            tree,
            scratch_frame,
        }))
    }

    pub(super) fn prepare_interaction(
        &mut self,
        source: &WindowUiPublication,
        target: &DetachedWindowUiPublication,
        snapshot: &InteractionSnapshot,
        advertisements: Vec<crate::authoring::UiHandlerAdvertisement>,
        bindings: &[fret_runtime::window_publication::PreparedWindowHandlerBinding],
        activation: Vec<(crate::GlobalElementId, crate::authoring::UiHandlerBinding)>,
        overlay: Vec<(crate::GlobalElementId, crate::authoring::UiHandlerBinding)>,
        text_edit: Vec<(crate::GlobalElementId, crate::authoring::UiHandlerBinding)>,
        replacements: &[fret_runtime::window_publication::WindowHandlerBindingReplacement],
    ) -> Result<(), AuthoringError> {
        use crate::authoring::{ACTIVATE_HANDLER_KIND, UiHandlerBinding, UiHandlerKind};
        if !overlay.is_empty()
            || !text_edit.is_empty()
            || advertisements.len() != bindings.len()
            || !self.matches(source, target)
            || !snapshot.source_coordinate_matches(self.window, self.scope, self.source)
        {
            return Err(AuthoringError::HandlerBindingMismatch);
        }
        let mut by_site = HashMap::new();
        by_site
            .try_reserve(bindings.len())
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        for binding in bindings {
            if by_site.insert(binding.site_id(), *binding).is_some() {
                return Err(AuthoringError::HandlerBindingMismatch);
            }
        }
        let mut handlers = Vec::new();
        handlers
            .try_reserve_exact(advertisements.len() + activation.len())
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        for advertisement in advertisements {
            let prepared = by_site
                .remove(&advertisement.site)
                .ok_or(AuthoringError::HandlerBindingMismatch)?;
            if !matches!(advertisement.kind, UiHandlerKind::Activate)
                || prepared.binding().kind() != ACTIVATE_HANDLER_KIND
                || prepared.binding().publication_id() != target.id
            {
                return Err(AuthoringError::HandlerBindingMismatch);
            }
            handlers.push((
                advertisement.element,
                UiHandlerBinding::from_prepared(prepared, advertisement.element),
            ));
        }
        if !by_site.is_empty() {
            return Err(AuthoringError::HandlerBindingMismatch);
        }
        let mut by_previous = HashMap::new();
        by_previous
            .try_reserve(replacements.len())
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        for replacement in replacements.iter().copied() {
            if replacement.replacement().publication_id() != target.id
                || by_previous
                    .insert(replacement.previous(), replacement)
                    .is_some()
            {
                return Err(AuthoringError::HandlerBindingMismatch);
            }
        }
        for (element, mut binding) in activation {
            let replacement = by_previous
                .remove(&binding.runtime_binding())
                .ok_or(AuthoringError::HandlerBindingMismatch)?;
            if !binding.rebind_runtime(replacement) {
                return Err(AuthoringError::HandlerBindingMismatch);
            }
            handlers.push((element, binding));
        }
        if !by_previous.is_empty() {
            return Err(AuthoringError::HandlerBindingMismatch);
        }
        for (element, _) in &handlers {
            let node = target
                .candidate
                .frame
                .instances
                .node_for_element(*element)
                .ok_or(AuthoringError::HandlerBindingMismatch)?;
            if source.candidate.tree.node_element_record(node)
                != Some(ElementRecord::new(*element, KernelElementKind::Pressable))
            {
                return Err(AuthoringError::HandlerBindingMismatch);
            }
        }
        let placements = || {
            target
                .placements
                .iter()
                .map(|(element, binding)| (*element, binding.entity, binding.placement))
        };
        let exact = |key: StableInteractionTarget| {
            if target
                .interaction_targets
                .transferable_provenance(key.element)
                != Some(key.provenance)
            {
                return None;
            }
            let node = target
                .candidate
                .frame
                .instances
                .node_for_element(key.element)?;
            let record = target.candidate.frame.instances.get(node)?;
            if record.instance.kernel_kind() != key.kind
                || !record.instance.allows_focus_only_interaction_patch_target()
                || !source
                    .candidate
                    .tree
                    .interaction_patch_target_is_in_active_focus_layer(node)
            {
                return None;
            }
            let mut ancestor = source.candidate.tree.node_parent_in_layer_tree(node);
            while let Some(parent) = ancestor {
                if !target
                    .candidate
                    .frame
                    .instances
                    .get(parent)?
                    .instance
                    .allows_interaction_patch_descendant()
                {
                    return None;
                }
                ancestor = source.candidate.tree.node_parent_in_layer_tree(parent);
            }
            Some(node)
        };
        let mut focus = snapshot
            .focus_for_candidate(self.window, self.scope, target.id, placements())
            .and_then(&exact)
            .or_else(|| {
                snapshot
                    .focus_fallback_for_candidate(self.window, self.scope, target.id, placements())
                    .and_then(exact)
            });
        if focus.is_none() && snapshot.should_fallback_focus_to_active_layer() {
            let mut pending = vec![self.root];
            while let Some(node) = pending.pop() {
                let record = target
                    .candidate
                    .frame
                    .instances
                    .get(node)
                    .ok_or(AuthoringError::HandlerBindingMismatch)?;
                if let ElementInstance::Pressable(props) = &record.instance {
                    if props.enabled && props.focusable {
                        focus = Some(node);
                        break;
                    }
                    if !props.enabled {
                        continue;
                    }
                }
                pending.extend(
                    source
                        .candidate
                        .tree
                        .children_ref(node)
                        .iter()
                        .rev()
                        .copied(),
                );
            }
        }
        self.tree.stage_fixed_physical_interaction(handlers, focus)
    }

    pub(super) fn retained_product_is_code_free(&self) -> bool {
        let Self {
            source,
            target,
            window,
            scope,
            root,
            pairs,
            patch,
            retired,
            tree,
            scratch_frame,
        } = self;
        let _: (
            &WindowPublicationId,
            &WindowPublicationId,
            &AppWindowId,
            &fret_runtime::resource::ScopeId,
            &NodeId,
        ) = (source, target, window, scope, root);
        pairs
            .iter()
            .all(|(_, _, record)| record.retained_product_is_code_free())
            && patch
                .as_ref()
                .is_some_and(PreparedFixedTopologyPatch::retained_product_is_code_free)
            && retired.retained_product_is_code_free()
            && tree.retained_product_is_code_free(None)
            && scratch_frame.retained_product_is_code_free(None)
    }

    fn matches_candidate(
        &self,
        source: &WindowUiPublication,
        candidate: &DetachedWindowUiCandidate,
    ) -> bool {
        let source_frame = &source.candidate.frame;
        let target_frame = &candidate.frame;
        let scratch_frame = &self.scratch_frame;
        if source.id != self.source
            || source.platform_window != self.window
            || source.window_scope != self.scope
            || source.root != self.root
            || source.candidate.physical_pending
            || source.candidate.physical_geometry_pending
            || source.candidate.tree.base_root() != Some(self.root)
            || source.retained_field_inventory(None) != WindowUiProductInventory::Complete
            || !source.candidate.tree.fixed_physical_owner_is_eligible()
            || !source
                .candidate
                .tree
                .fixed_physical_frame_matches(source_frame)
            || !candidate.physical_pending
            || !candidate.physical_geometry_pending
            || !candidate.virtual_windows.is_empty()
            || candidate.view_placement_elements != source.candidate.view_placement_elements
            || !candidate.tree.fixed_physical_frame_matches(scratch_frame)
            || !candidate.tree.fixed_physical_scratch_is_cold()
            || !self.retained_product_is_code_free()
            || source_frame.environment.as_ref().is_none_or(|environment| {
                environment.scope() != self.scope
                    || Some(environment.cache_key())
                        != target_frame
                            .environment
                            .as_ref()
                            .map(PublishedEnvironment::cache_key)
                    || Some(environment.cache_key())
                        != scratch_frame
                            .environment
                            .as_ref()
                            .map(PublishedEnvironment::cache_key)
            })
            || source_frame.instances.len() != target_frame.instances.len()
            || source_frame.children.len() != target_frame.children.len()
            || !self
                .patch
                .as_ref()
                .is_some_and(|patch| patch.matches(&source.candidate.tree, &candidate.tree))
        {
            return false;
        }
        for (node, source_record) in source_frame.instances.iter() {
            let Some(target_record) = target_frame.instances.get(node) else {
                return false;
            };
            let (Some(source_children), Some(target_children)) = (
                source_frame.children.get(node),
                target_frame.children.get(node),
            ) else {
                return false;
            };
            if target_record.element != source_record.element
                || target_record.instance.kernel_kind() != source_record.instance.kernel_kind()
                || target_frame
                    .instances
                    .node_for_element(target_record.element)
                    != Some(node)
                || !Arc::ptr_eq(source_children, target_children)
            {
                return false;
            }
            if node == self.root {
                if !matches!((&source_record.instance, &target_record.instance),
                    (ElementInstance::Stack(left), ElementInstance::Stack(right)) if left == right)
                    || source_record.inherited_foreground != target_record.inherited_foreground
                    || source_record.inherited_text_style != target_record.inherited_text_style
                    || source_record.semantics_decoration.is_some()
                    || target_record.semantics_decoration.is_some()
                    || source_record.key_context != target_record.key_context
                    || source_record.layout_direction != target_record.layout_direction
                    || source_frame.accessibility_hook_stamps.get(node)
                        != target_frame.accessibility_hook_stamps.get(node)
                {
                    return false;
                }
                continue;
            }
            let Some(placement) = candidate
                .view_placement_elements
                .placement_for_element(source_record.element)
            else {
                return false;
            };
            if source
                .candidate
                .view_placement_elements
                .placement_for_element(source_record.element)
                != Some(placement)
            {
                return false;
            }
            let (expected_frame, expected_node) = scratch_frame
                .instances
                .node_for_element(source_record.element)
                .map_or((source_frame, node), |dirty| (scratch_frame, dirty));
            if !target_frame.instances.shared_description_matches(
                node,
                &expected_frame.instances,
                expected_node,
                placement,
            ) || target_frame.accessibility_hook_stamps.get(node)
                != expected_frame.accessibility_hook_stamps.get(expected_node)
            {
                return false;
            }
        }
        self.pairs.len().checked_add(1) == Some(scratch_frame.instances.len())
            && self.pairs.iter().all(|&(old, new, record)| {
                source_frame.instances.node_for_element(record.element()) == Some(old)
                    && scratch_frame.instances.node_for_element(record.element()) == Some(new)
                    && source_frame.instances.get(old).is_some_and(|value| {
                        value.element == record.element()
                            && value.instance.kernel_kind() == record.kind()
                    })
                    && scratch_frame.instances.get(new).is_some_and(|value| {
                        value.element == record.element()
                            && value.instance.kernel_kind() == record.kind()
                    })
            })
    }

    pub(super) fn matches(
        &self,
        source: &WindowUiPublication,
        target: &DetachedWindowUiPublication,
    ) -> bool {
        target.root == self.root
            && target.id == self.target
            && target.id != source.id
            && target.platform_window == self.window
            && target.window_scope == self.scope
            && target.bounds == source.bounds
            && target.root_name == source.root_name
            && target.placements == source.placements
            && target.retained_field_inventory_with_physical_source(source)
                == WindowUiProductInventory::Complete
            && self.matches_candidate(source, &target.candidate)
    }

    pub(super) fn apply(
        &mut self,
        source: &mut WindowUiPublication,
        target: &mut WindowUiPublication,
    ) -> Result<(), ()> {
        // All authority, retained fields, Shared pins and actual kernels are revalidated as one
        // batch before the first move. Post-swap errors retain every owner for forward recovery.
        if target.id != self.target
            || target.id == source.id
            || target.platform_window != self.window
            || target.window_scope != self.scope
            || target.root != self.root
            || target.bounds != source.bounds
            || target.root_name != source.root_name
            || target.placements != source.placements
            || !self.matches_candidate(source, &target.candidate)
            || retained_product_inventory(
                target.id,
                target.window_scope,
                &target.candidate,
                &target.placements,
                &target.placement_authoring_seeds,
                &target.interaction_targets,
                &target.overlay_focus_restores,
                &target._element_state,
                &target.scroll_bindings,
                None,
                Some(source),
            ) != WindowUiProductInventory::Complete
        {
            return Err(());
        }
        source
            .candidate
            .tree
            .move_fixed_physical_owner_into(&mut self.tree)?;
        #[cfg(test)]
        check_install_fault(PhysicalInstallFault::AfterCoreMove);
        self.patch.take().ok_or(())?.apply_after_head_swap(
            &mut self.tree,
            &mut target.candidate.tree,
            &mut self.retired,
        )?;
        #[cfg(test)]
        check_install_fault(PhysicalInstallFault::AfterDirtyPatch);
        self.retired
            .move_into_retired_tree(&mut source.candidate.tree)?;
        std::mem::swap(&mut target.candidate.tree, &mut self.tree);
        target.candidate.physical_pending = false;
        // self.tree is now cold scratch custody; the caller keeps this plan until retirement.
        Ok(())
    }
}

impl DetachedWindowUiPublication {
    pub(super) fn retained_field_inventory_with_physical_source(
        &self,
        source: &WindowUiPublication,
    ) -> WindowUiProductInventory {
        if !self.candidate.physical_pending
            || source.id == self.id
            || source.window_scope != self.window_scope
            || source.platform_window != self.platform_window
            || !source.candidate.tree.fixed_physical_owner_is_eligible()
        {
            return WindowUiProductInventory::Incomplete(WindowUiProductInventoryGap::TreeField);
        }
        // Audit both owners. Pending is admitted only by this exact source-bound prepare seam.
        retained_product_inventory_with_pending(self, source)
    }
}

fn retained_product_inventory_with_pending(
    target: &DetachedWindowUiPublication,
    source: &WindowUiPublication,
) -> WindowUiProductInventory {
    if source.retained_field_inventory(None) != WindowUiProductInventory::Complete {
        return WindowUiProductInventory::Incomplete(WindowUiProductInventoryGap::TreeField);
    }
    retained_product_inventory(
        target.id,
        target.window_scope,
        &target.candidate,
        &target.placements,
        &target.placement_authoring_seeds,
        &target.interaction_targets,
        &target.overlay_focus_restores,
        &target.element_state,
        &target.scroll_bindings,
        None,
        Some(source),
    )
}
