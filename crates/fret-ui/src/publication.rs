use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::Arc;

use fret_core::{AppWindowId, Event, FrameId, NodeId, Rect, UiServices};
use fret_runtime::Application;
use fret_runtime::restart::UiWindowExecutionPhase;
use fret_runtime::window_publication::{
    ExtensionWindowUiRetiredProduct, ExtensionWindowUiRetirementFinish, PendingWindowHandler,
    PendingWindowSubscription, SealedViewRenderAttempt, WindowPublicationDraft,
    WindowPublicationError, WindowPublicationId, WindowPublicationPostCommit,
    WindowPublicationRetirementRequest, WindowPublicationSiblingCleanupGuard,
    WindowPublicationSiblingCleanupReporter, WindowSubscriptionActivationOutcome,
    WindowUiAuthority, WindowUiRetention, WindowUiRetentionFinish, WindowUiRetirementFinish,
};

use crate::authoring::{
    AuthoringError, IntoElement, UiHandlerAdvertisement, ViewPlacementBinding,
    WindowLoweringProduct, lower_window_root_at,
};
#[cfg(feature = "diagnostics")]
use crate::declarative::frame::{ElementInstance, layout_style_for_instance};
use crate::declarative::frame::{ScrollHandleBinding, WindowFrame};
use crate::elements::{ElementContext, WindowElementState, global_root};
use crate::interaction_snapshot::{
    ImePreeditDisposition, InteractionSnapshot, InteractionTargetCatalog, StableInteractionTarget,
};
use crate::{Theme, UiTree};

#[cfg(test)]
mod authoring_composition_tests;
#[cfg_attr(not(test), allow(dead_code))]
mod epoch_participant;

/// One complete detached Window UI product addressed by the runtime publication head.
struct WindowUiPublication {
    id: WindowPublicationId,
    platform_window: AppWindowId,
    window_scope: fret_runtime::resource::ScopeId,
    bounds: Rect,
    root_name: Arc<str>,
    candidate: DetachedWindowUiCandidate,
    root: NodeId,
    placements: HashMap<crate::GlobalElementId, ViewPlacementBinding>,
    interaction_targets: InteractionTargetCatalog,
    _element_state: WindowElementState,
    scroll_bindings: Vec<ScrollHandleBinding>,
    retention: WindowUiRetention,
}

struct DetachedWindowUiPublication {
    id: WindowPublicationId,
    platform_window: AppWindowId,
    window_scope: fret_runtime::resource::ScopeId,
    bounds: Rect,
    root_name: Arc<str>,
    candidate: DetachedWindowUiCandidate,
    root: NodeId,
    placements: HashMap<crate::GlobalElementId, ViewPlacementBinding>,
    interaction_targets: InteractionTargetCatalog,
    element_state: WindowElementState,
    scroll_bindings: Vec<ScrollHandleBinding>,
}

struct DetachedWindowUiBuild {
    cleanup_reporter: WindowPublicationSiblingCleanupReporter,
    cleanup_guard: Option<WindowPublicationSiblingCleanupGuard>,
    product: Option<DetachedWindowUiPublication>,
    candidate: Option<DetachedWindowUiCandidate>,
    element_state: Option<WindowElementState>,
    attempts: Option<Vec<SealedViewRenderAttempt>>,
    pending_handlers: Option<Vec<PendingWindowHandler>>,
    pending_subscriptions: Option<Vec<PendingWindowSubscription>>,
    handler_advertisements: Option<Vec<UiHandlerAdvertisement>>,
}

struct PreparedDetachedWindowUiBuild<R> {
    build: Option<DetachedWindowUiBuild>,
    runtime: Option<R>,
    cleanup_guard: Option<WindowPublicationSiblingCleanupGuard>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WindowUiProductInventory {
    Complete,
    Incomplete(WindowUiProductInventoryGap),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WindowUiProductInventoryGap {
    PublicationField,
    TreeField,
    FrameField,
    LegacyModelBinding,
    StaticPointer,
    LegacyTypedState,
}

fn retained_product_inventory(
    tree: &UiTree,
    frame: &WindowFrame,
    placements: &HashMap<crate::GlobalElementId, ViewPlacementBinding>,
    interaction_targets: &InteractionTargetCatalog,
    element_state: &WindowElementState,
    scroll_bindings: &[ScrollHandleBinding],
) -> WindowUiProductInventory {
    if !tree.retained_product_is_code_free() {
        return WindowUiProductInventory::Incomplete(WindowUiProductInventoryGap::TreeField);
    }
    if frame.contains_legacy_model_binding() {
        return WindowUiProductInventory::Incomplete(
            WindowUiProductInventoryGap::LegacyModelBinding,
        );
    }
    if frame.contains_unattributed_static_pointer() {
        return WindowUiProductInventory::Incomplete(WindowUiProductInventoryGap::StaticPointer);
    }
    if !frame.retained_product_is_code_free() {
        return WindowUiProductInventory::Incomplete(WindowUiProductInventoryGap::FrameField);
    }
    if !element_state.retained_product_is_code_free() {
        return WindowUiProductInventory::Incomplete(WindowUiProductInventoryGap::LegacyTypedState);
    }
    if !placements
        .values()
        .all(ViewPlacementBinding::retained_product_is_code_free)
        || !interaction_targets.retained_product_is_code_free()
        || !scroll_bindings
            .iter()
            .all(ScrollHandleBinding::retained_product_is_code_free)
    {
        return WindowUiProductInventory::Incomplete(WindowUiProductInventoryGap::PublicationField);
    }
    WindowUiProductInventory::Complete
}

impl DetachedWindowUiPublication {
    fn retained_field_inventory(&self) -> WindowUiProductInventory {
        let Self {
            id,
            platform_window,
            window_scope,
            bounds,
            root_name,
            candidate,
            root,
            placements,
            interaction_targets,
            element_state,
            scroll_bindings,
        } = self;
        let DetachedWindowUiCandidate { tree, frame } = candidate;
        let _ = (id, platform_window, window_scope, bounds, root);
        let _: &Arc<str> = root_name;
        retained_product_inventory(
            tree,
            frame,
            placements,
            interaction_targets,
            element_state,
            scroll_bindings,
        )
    }

    fn with_retention(self, retention: WindowUiRetention) -> WindowUiPublication {
        let Self {
            id,
            platform_window,
            window_scope,
            bounds,
            root_name,
            candidate,
            root,
            placements,
            interaction_targets,
            element_state,
            scroll_bindings,
        } = self;
        WindowUiPublication {
            id,
            platform_window,
            window_scope,
            bounds,
            root_name,
            candidate,
            root,
            placements,
            interaction_targets,
            _element_state: element_state,
            scroll_bindings,
            retention,
        }
    }
}

impl DetachedWindowUiBuild {
    fn new(cleanup_guard: WindowPublicationSiblingCleanupGuard, frame_id: FrameId) -> Self {
        let mut element_state = WindowElementState::default();
        element_state.prepare_detached_for_frame(frame_id);
        Self {
            cleanup_reporter: cleanup_guard.reporter(),
            cleanup_guard: Some(cleanup_guard),
            product: None,
            candidate: Some(DetachedWindowUiCandidate::default()),
            element_state: Some(element_state),
            attempts: None,
            pending_handlers: None,
            pending_subscriptions: None,
            handler_advertisements: None,
        }
    }

    fn element_state_mut(&mut self) -> &mut WindowElementState {
        self.element_state
            .as_mut()
            .expect("a detached Window UI build retains element state until mounting finishes")
    }

    fn mount_parts(&mut self) -> (&mut DetachedWindowUiCandidate, &mut WindowElementState) {
        let candidate = self
            .candidate
            .as_mut()
            .expect("a detached Window UI build retains its candidate until mounting finishes");
        let element_state = self
            .element_state
            .as_mut()
            .expect("a detached Window UI build retains element state until mounting finishes");
        (candidate, element_state)
    }

    fn install_runtime_parts(
        &mut self,
        attempts: Vec<SealedViewRenderAttempt>,
        pending_handlers: Vec<PendingWindowHandler>,
        pending_subscriptions: Vec<PendingWindowSubscription>,
        handler_advertisements: Vec<UiHandlerAdvertisement>,
    ) {
        debug_assert!(self.attempts.is_none());
        debug_assert!(self.pending_handlers.is_none());
        debug_assert!(self.pending_subscriptions.is_none());
        debug_assert!(self.handler_advertisements.is_none());
        self.attempts = Some(attempts);
        self.pending_handlers = Some(pending_handlers);
        self.pending_subscriptions = Some(pending_subscriptions);
        self.handler_advertisements = Some(handler_advertisements);
    }

    #[allow(clippy::too_many_arguments)]
    fn finish_product(
        &mut self,
        id: WindowPublicationId,
        platform_window: AppWindowId,
        window_scope: fret_runtime::resource::ScopeId,
        bounds: Rect,
        root_name: Arc<str>,
        root: NodeId,
        placements: HashMap<crate::GlobalElementId, ViewPlacementBinding>,
        interaction_targets: InteractionTargetCatalog,
        scroll_bindings: Vec<ScrollHandleBinding>,
    ) {
        debug_assert!(self.product.is_none());
        self.product = Some(DetachedWindowUiPublication {
            id,
            platform_window,
            window_scope,
            bounds,
            root_name,
            candidate: self
                .candidate
                .take()
                .expect("a mounted Window UI build retains its detached candidate"),
            root,
            placements,
            interaction_targets,
            element_state: self
                .element_state
                .take()
                .expect("a mounted Window UI build retains its element state"),
            scroll_bindings,
        });
    }

    fn product_mut(&mut self) -> &mut DetachedWindowUiPublication {
        self.product
            .as_mut()
            .expect("a detached Window UI build retains its product until transfer")
    }

    fn take_runtime_parts(
        &mut self,
    ) -> (
        Vec<SealedViewRenderAttempt>,
        Vec<PendingWindowHandler>,
        Vec<PendingWindowSubscription>,
        Vec<UiHandlerAdvertisement>,
    ) {
        (
            self.attempts
                .take()
                .expect("a detached Window UI build retains its render attempts"),
            self.pending_handlers
                .take()
                .expect("a detached Window UI build retains its pending handlers"),
            self.pending_subscriptions
                .take()
                .expect("a detached Window UI build retains its pending subscriptions"),
            self.handler_advertisements
                .take()
                .expect("a detached Window UI build retains its handler advertisements"),
        )
    }

    fn take_product(&mut self) -> DetachedWindowUiPublication {
        self.product
            .take()
            .expect("a detached Window UI build retains its product until transfer")
    }

    fn take_cleanup_guard(&mut self) -> WindowPublicationSiblingCleanupGuard {
        self.cleanup_guard
            .take()
            .expect("a detached Window UI build retains its cleanup lifetime until transfer")
    }

    fn cleanup_in_place(&mut self) -> bool {
        let mut panicked = false;
        if let Some(product) = self.product.take() {
            panicked |= destroy_detached_ui_publication(product);
        } else {
            if let Some(candidate) = self.candidate.take() {
                let DetachedWindowUiCandidate { tree, frame } = candidate;
                drop_ui_publication_field(tree, &mut panicked);
                drop_ui_publication_field(frame, &mut panicked);
            }
            if let Some(mut element_state) = self.element_state.take() {
                panicked |= element_state.drop_legacy_typed_values_isolated();
                drop_ui_publication_field(element_state, &mut panicked);
            }
        }
        if let Some(attempts) = self.attempts.take() {
            drop_ui_publication_field(attempts, &mut panicked);
        }
        if let Some(advertisements) = self.handler_advertisements.take() {
            drop_ui_publication_field(advertisements, &mut panicked);
        }
        if let Some(subscriptions) = self.pending_subscriptions.take() {
            drop_ui_publication_field(subscriptions, &mut panicked);
        }
        if let Some(handlers) = self.pending_handlers.take() {
            drop_ui_publication_field(handlers, &mut panicked);
        }
        panicked
    }
}

impl Drop for DetachedWindowUiBuild {
    fn drop(&mut self) {
        if self.cleanup_in_place() {
            self.cleanup_reporter.request_sibling_cleanup_restart();
        }
    }
}

impl<R> PreparedDetachedWindowUiBuild<R> {
    #[cfg(test)]
    fn new(mut build: DetachedWindowUiBuild, runtime: R) -> Self {
        let cleanup_guard = build.take_cleanup_guard();
        Self {
            build: Some(build),
            runtime: Some(runtime),
            cleanup_guard: Some(cleanup_guard),
        }
    }

    fn from_parts(
        build: DetachedWindowUiBuild,
        runtime: R,
        cleanup_guard: WindowPublicationSiblingCleanupGuard,
    ) -> Self {
        debug_assert!(build.cleanup_guard.is_none());
        Self {
            build: Some(build),
            runtime: Some(runtime),
            cleanup_guard: Some(cleanup_guard),
        }
    }

    fn split_mut(&mut self) -> (&mut DetachedWindowUiBuild, &mut R) {
        (
            self.build
                .as_mut()
                .expect("a prepared Window UI build retains its sibling product"),
            self.runtime
                .as_mut()
                .expect("a prepared Window UI build retains its runtime candidate"),
        )
    }

    fn build_mut(&mut self) -> &mut DetachedWindowUiBuild {
        self.build
            .as_mut()
            .expect("a prepared Window UI build retains its sibling product")
    }

    fn flush_owner_reaping(&self) -> Result<(), WindowPublicationError> {
        self.cleanup_guard
            .as_ref()
            .expect("a prepared Window UI build retains its cleanup lifetime")
            .flush_owner_reaping()
    }

    fn take_runtime(&mut self) -> R {
        self.runtime
            .take()
            .expect("a prepared Window UI build retains its runtime candidate")
    }

    fn into_parts(
        mut self,
    ) -> (
        DetachedWindowUiBuild,
        R,
        WindowPublicationSiblingCleanupGuard,
    ) {
        let build = self
            .build
            .take()
            .expect("a prepared Window UI build retains its sibling product");
        let runtime = self
            .runtime
            .take()
            .expect("a prepared Window UI build retains its runtime candidate");
        let cleanup_guard = self
            .cleanup_guard
            .take()
            .expect("a prepared Window UI build retains its cleanup lifetime");
        (build, runtime, cleanup_guard)
    }
}

impl<R> Drop for PreparedDetachedWindowUiBuild<R> {
    fn drop(&mut self) {
        let cleanup_panicked = self
            .build
            .as_mut()
            .is_some_and(DetachedWindowUiBuild::cleanup_in_place);
        if cleanup_panicked && let Some(build) = self.build.as_ref() {
            build.cleanup_reporter.request_sibling_cleanup_restart();
        }
        drop(self.build.take());
        drop(self.runtime.take());
        drop(self.cleanup_guard.take());
    }
}

#[derive(Default)]
struct DetachedWindowUiCandidate {
    tree: UiTree,
    frame: WindowFrame,
}

impl WindowUiPublication {
    fn retained_field_inventory(&self) -> WindowUiProductInventory {
        let Self {
            id,
            platform_window,
            window_scope,
            bounds,
            root_name,
            candidate,
            root,
            placements,
            interaction_targets,
            _element_state: element_state,
            scroll_bindings,
            retention,
        } = self;
        let DetachedWindowUiCandidate { tree, frame } = candidate;
        let _ = (id, platform_window, window_scope, bounds, root);
        let _: &Arc<str> = root_name;
        let _: &WindowUiRetention = retention;
        retained_product_inventory(
            tree,
            frame,
            placements,
            interaction_targets,
            element_state,
            scroll_bindings,
        )
    }

    fn into_detached_with_retention(self) -> (DetachedWindowUiPublication, WindowUiRetention) {
        let Self {
            id,
            platform_window,
            window_scope,
            bounds,
            root_name,
            candidate,
            root,
            placements,
            interaction_targets,
            _element_state: element_state,
            scroll_bindings,
            retention,
        } = self;
        (
            DetachedWindowUiPublication {
                id,
                platform_window,
                window_scope,
                bounds,
                root_name,
                candidate,
                root,
                placements,
                interaction_targets,
                element_state,
                scroll_bindings,
            },
            retention,
        )
    }

    fn capture_interaction_snapshot(
        &self,
        source_window: AppWindowId,
        source_scope: fret_runtime::resource::ScopeId,
        source_publication: WindowPublicationId,
    ) -> InteractionSnapshot {
        let focus = self.candidate.tree.focus().and_then(|node| {
            let retained = self.candidate.tree.node_element_record(node)?;
            let frame_record = self.candidate.frame.instances.get(node)?;
            if frame_record.element != retained.element()
                || frame_record.instance.kernel_kind() != retained.kind()
                || self
                    .candidate
                    .frame
                    .instances
                    .node_for_element(retained.element())
                    != Some(node)
                || !frame_record
                    .instance
                    .allows_focus_only_interaction_patch_target()
            {
                return None;
            }
            Some((retained.element(), retained.kind()))
        });
        let scroll = publication_owned_scroll_targets(
            &self.candidate,
            &self.interaction_targets,
            &self._element_state,
            &self.scroll_bindings,
        )
        .into_iter()
        .filter_map(|binding| {
            Some((
                binding.target?,
                binding.axis,
                self._element_state.scroll_offset(binding.element)?,
            ))
        });
        InteractionSnapshot::capture(
            source_window,
            source_scope,
            source_publication,
            ImePreeditDisposition::from_active(self.candidate.tree.ime_preedit_active()),
            focus,
            &self.interaction_targets,
            self.placements
                .iter()
                .map(|(element, binding)| (*element, binding.entity, binding.placement)),
            scroll,
        )
    }
}

struct PublicationOwnedScrollTarget {
    element: crate::GlobalElementId,
    axis: crate::element::ScrollAxis,
    target: Option<StableInteractionTarget>,
}

fn publication_owned_scroll_targets(
    candidate: &DetachedWindowUiCandidate,
    interaction_targets: &InteractionTargetCatalog,
    element_state: &WindowElementState,
    scroll_bindings: &[ScrollHandleBinding],
) -> Vec<PublicationOwnedScrollTarget> {
    use crate::declarative::frame::ScrollHandleBindingRole;

    let mut owner_counts = HashMap::<usize, usize>::new();
    let mut local_by_handle = HashMap::<usize, Vec<&ScrollHandleBinding>>::new();
    let mut handles_by_element = HashMap::<crate::GlobalElementId, HashMap<usize, ()>>::new();
    for binding in scroll_bindings {
        match binding.role {
            ScrollHandleBindingRole::Accessory => {}
            ScrollHandleBindingRole::PublicationOwnedScroll { .. } => {
                *owner_counts.entry(binding.handle_key).or_default() += 1;
                local_by_handle
                    .entry(binding.handle_key)
                    .or_default()
                    .push(binding);
                handles_by_element
                    .entry(binding.element)
                    .or_default()
                    .insert(binding.handle_key, ());
            }
            ScrollHandleBindingRole::ExternalScroll { .. }
            | ScrollHandleBindingRole::VirtualList => {
                *owner_counts.entry(binding.handle_key).or_default() += 1;
            }
        }
    }

    let mut local_by_handle = local_by_handle.into_iter().collect::<Vec<_>>();
    local_by_handle.sort_unstable_by_key(|(handle_key, _)| *handle_key);
    local_by_handle
        .into_iter()
        .map(|(handle_key, bindings)| {
            let binding = (bindings.len() == 1 && owner_counts.get(&handle_key) == Some(&1))
                .then(|| bindings[0]);
            let (element, axis) = bindings
                .first()
                .map(|binding| match binding.role {
                    ScrollHandleBindingRole::PublicationOwnedScroll { axis } => {
                        (binding.element, axis)
                    }
                    _ => unreachable!("the local owner map contains only local Scroll owners"),
                })
                .expect("a local handle group is never empty");
            let target = binding
                .filter(|binding| {
                    binding.handle.binding_key() == binding.handle_key
                        && element_state
                            .scroll_handle(binding.element)
                            .is_some_and(|handle| handle.binding_key() == binding.handle_key)
                        && handles_by_element
                            .get(&binding.element)
                            .is_some_and(|handles| {
                                handles.len() == 1 && handles.contains_key(&handle_key)
                            })
                })
                .and_then(|binding| {
                    prepare_exact_publication_scroll_target(
                        candidate,
                        interaction_targets,
                        binding.element,
                        axis,
                    )
                });
            PublicationOwnedScrollTarget {
                element,
                axis,
                target,
            }
        })
        .collect()
}

fn prepare_exact_publication_scroll_target(
    candidate: &DetachedWindowUiCandidate,
    interaction_targets: &InteractionTargetCatalog,
    element: crate::GlobalElementId,
    axis: crate::element::ScrollAxis,
) -> Option<StableInteractionTarget> {
    let provenance = interaction_targets.transferable_provenance(element)?;
    let node = candidate.frame.instances.node_for_element(element)?;
    if !candidate.tree.node_is_attached_to_layer_tree(node) {
        return None;
    }
    let retained = candidate.tree.node_element_record(node)?;
    let record = candidate.frame.instances.get(node)?;
    let crate::declarative::frame::ElementInstance::Scroll(props) = &record.instance else {
        return None;
    };
    if retained.element() != element
        || retained.kind() != crate::declarative::KernelElementKind::Scroll
        || record.element != element
        || props.scroll_handle.is_some()
        || props.axis != axis
    {
        return None;
    }
    Some(StableInteractionTarget {
        provenance,
        element,
        kind: crate::declarative::KernelElementKind::Scroll,
    })
}

impl DetachedWindowUiCandidate {
    fn prepare_exact_focus_target(
        &mut self,
        targets: &InteractionTargetCatalog,
        target: StableInteractionTarget,
    ) -> Option<NodeId> {
        if targets.transferable_provenance(target.element) != Some(target.provenance.clone()) {
            return None;
        }

        let node = self
            .tree
            .resolve_live_attached_node_for_element_seeded(target.element, None)?;
        if self.frame.instances.node_for_element(target.element) != Some(node) {
            return None;
        }
        let retained = self.tree.node_element_record(node)?;
        let record = self.frame.instances.get(node)?;
        if retained.element() != target.element
            || retained.kind() != target.kind
            || record.element != target.element
            || record.instance.kernel_kind() != target.kind
            || !record.instance.allows_focus_only_interaction_patch_target()
        {
            return None;
        }

        let mut ancestor = self.tree.node_parent_in_layer_tree(node);
        while let Some(ancestor_node) = ancestor {
            if self
                .frame
                .instances
                .get(ancestor_node)
                .is_some_and(|record| !record.instance.allows_interaction_patch_descendant())
            {
                return None;
            }
            ancestor = self.tree.node_parent_in_layer_tree(ancestor_node);
        }
        self.tree
            .interaction_patch_target_is_in_active_focus_layer(node)
            .then_some(node)
    }
}

/// Move-only patch prepared against one sealed candidate publication.
#[must_use = "a prepared interaction patch must be consumed before publishing its candidate"]
struct PreparedInteractionPatch<'product> {
    _source_publication: WindowPublicationId,
    _target_window: AppWindowId,
    _target_scope: fret_runtime::resource::ScopeId,
    _target_publication: WindowPublicationId,
    product: &'product mut DetachedWindowUiPublication,
    focus: Option<NodeId>,
    scroll: Vec<PreparedScrollWrite>,
}

struct PreparedScrollWrite {
    element: crate::GlobalElementId,
    offset: fret_core::Point,
}

impl<'product> PreparedInteractionPatch<'product> {
    fn prepare(
        snapshot: &InteractionSnapshot,
        source_publication: WindowPublicationId,
        target_window: AppWindowId,
        target_scope: fret_runtime::resource::ScopeId,
        target_publication: WindowPublicationId,
        product: &'product mut DetachedWindowUiPublication,
    ) -> Option<Self> {
        if source_publication == target_publication
            || !snapshot.source_coordinate_matches(target_window, target_scope, source_publication)
        {
            return None;
        }
        let focus = snapshot
            .focus_for_candidate(
                target_window,
                target_scope,
                target_publication,
                product
                    .placements
                    .iter()
                    .map(|(element, binding)| (*element, binding.entity, binding.placement)),
            )
            .and_then(|target| {
                product
                    .candidate
                    .prepare_exact_focus_target(&product.interaction_targets, target)
            });
        let source_scroll = snapshot.scroll_for_candidate(
            target_window,
            target_scope,
            target_publication,
            product
                .placements
                .iter()
                .map(|(element, binding)| (*element, binding.entity, binding.placement)),
        );
        let scroll = publication_owned_scroll_targets(
            &product.candidate,
            &product.interaction_targets,
            &product.element_state,
            &product.scroll_bindings,
        )
        .into_iter()
        .filter_map(|binding| {
            let target = binding.target?;
            let mut matches = source_scroll
                .iter()
                .filter(|source| source.target == target && source.axis == binding.axis);
            let source = matches.next()?;
            matches.next().is_none().then_some(PreparedScrollWrite {
                element: binding.element,
                offset: source.offset(),
            })
        })
        .collect();
        Some(Self {
            _source_publication: source_publication,
            _target_window: target_window,
            _target_scope: target_scope,
            _target_publication: target_publication,
            product,
            focus,
            scroll,
        })
    }

    /// Apply this already-validated patch exactly once while the candidate is still detached.
    fn apply(self) {
        for write in self.scroll {
            let applied = self
                .product
                .element_state
                .apply_publication_scroll_offset(write.element, write.offset);
            debug_assert!(
                applied,
                "a prepared publication-local Scroll receiver remains in the exclusively borrowed product"
            );
        }
        self.product
            .candidate
            .tree
            .set_focus_unchecked(self.focus, "prepared interaction patch");
    }
}

/// Owned, code-free inspection data for one current Window publication.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowUiSnapshot {
    publication: WindowPublicationId,
    root: NodeId,
    children: Vec<NodeId>,
    child_elements: Vec<Option<crate::GlobalElementId>>,
}

impl WindowUiSnapshot {
    pub const fn publication_id(&self) -> WindowPublicationId {
        self.publication
    }

    pub const fn root(&self) -> NodeId {
        self.root
    }

    pub fn children(&self) -> &[NodeId] {
        &self.children
    }

    pub fn child_elements(&self) -> &[Option<crate::GlobalElementId>] {
        &self.child_elements
    }
}

/// Owned, code-free element inspection for one current Window publication.
#[cfg(feature = "diagnostics")]
#[derive(Debug, Clone)]
pub struct WindowUiElementInspection {
    publication: WindowPublicationId,
    roots: Vec<NodeId>,
    nodes: HashMap<NodeId, WindowUiElementInspectionNode>,
}

#[cfg(feature = "diagnostics")]
impl WindowUiElementInspection {
    pub const fn publication_id(&self) -> WindowPublicationId {
        self.publication
    }

    pub fn roots(&self) -> &[NodeId] {
        &self.roots
    }

    pub fn node(&self, node: NodeId) -> Option<&WindowUiElementInspectionNode> {
        self.nodes.get(&node)
    }
}

/// One code-free node in [`WindowUiElementInspection`].
#[cfg(feature = "diagnostics")]
#[derive(Debug, Clone)]
pub struct WindowUiElementInspectionNode {
    node: NodeId,
    element: crate::GlobalElementId,
    kind: &'static str,
    layout: crate::element::LayoutStyle,
    opacity: Option<f32>,
    children: Vec<NodeId>,
}

#[cfg(feature = "diagnostics")]
impl WindowUiElementInspectionNode {
    pub const fn node(&self) -> NodeId {
        self.node
    }

    pub const fn element(&self) -> crate::GlobalElementId {
        self.element
    }

    pub const fn kind(&self) -> &'static str {
        self.kind
    }

    pub const fn layout(&self) -> crate::element::LayoutStyle {
        self.layout
    }

    pub const fn opacity(&self) -> Option<f32> {
        self.opacity
    }

    pub fn children(&self) -> &[NodeId] {
        &self.children
    }
}

/// Detached Window UI product store coordinated by `Application` publication heads.
pub struct WindowUiRuntime {
    authority: Option<WindowUiAuthority>,
    publications: HashMap<WindowPublicationId, WindowUiPublication>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowCloseStatus {
    retired_publications: usize,
    recovery_required: bool,
}

impl WindowCloseStatus {
    pub const fn retired_publications(self) -> usize {
        self.retired_publications
    }

    /// Returns whether the Application requires recovery after the close completed.
    ///
    /// Recovery is sticky, so the reason may predate this close operation.
    pub const fn recovery_required(self) -> bool {
        self.recovery_required
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowShutdownStatus {
    closed_windows: usize,
    retired_publications: usize,
    recovery_required: bool,
}

impl WindowShutdownStatus {
    pub const fn closed_windows(self) -> usize {
        self.closed_windows
    }

    pub const fn retired_publications(self) -> usize {
        self.retired_publications
    }

    /// Returns whether the Application requires recovery after shutdown completed.
    ///
    /// Recovery is sticky, so the reason may predate this shutdown operation.
    pub const fn recovery_required(self) -> bool {
        self.recovery_required
    }
}

#[allow(clippy::too_many_arguments)]
fn build_detached_window_ui<R>(
    app: &mut Application,
    draft: &WindowPublicationDraft,
    window: AppWindowId,
    window_scope: fret_runtime::resource::ScopeId,
    bounds: Rect,
    root_name: &str,
    cleanup_guard: WindowPublicationSiblingCleanupGuard,
    root: R,
    current_placements: &HashMap<crate::GlobalElementId, ViewPlacementBinding>,
    current_key_identities: &HashMap<
        crate::GlobalElementId,
        crate::element_key::CanonicalElementKeyIdentity,
    >,
) -> Result<DetachedWindowUiBuild, AuthoringError>
where
    R: IntoElement,
{
    let publication = draft.id();
    let frame_id = app.frame_id();
    let theme = Theme::global(app).snapshot();
    let root_id = global_root(window, root_name);
    let mut build = DetachedWindowUiBuild::new(cleanup_guard, frame_id);
    let lowered = {
        let mut elements = ElementContext::new_for_window_publication(
            app,
            window,
            bounds,
            root_id,
            root_name,
            build.element_state_mut(),
        );
        lower_window_root_at(
            root,
            &mut elements,
            draft,
            current_placements,
            current_key_identities,
        )?
    };

    let WindowLoweringProduct {
        elements: lowered_elements,
        placements,
        interaction_targets,
        attempts,
        pending_handlers,
        pending_subscriptions,
        handler_advertisements,
    } = lowered;
    build.install_runtime_parts(
        attempts,
        pending_handlers,
        pending_subscriptions,
        handler_advertisements,
    );
    let accessibility_hook_kinds = crate::declarative::AccessibilityHookKinds::from_app(app);
    let (mounted_root, scroll_bindings) = {
        let (candidate, element_state) = build.mount_parts();
        crate::declarative::mount_detached_root(
            &mut candidate.tree,
            window,
            bounds,
            root_name,
            frame_id,
            element_state,
            accessibility_hook_kinds,
            &mut candidate.frame,
            lowered_elements,
            &theme,
        )
        .map_err(|error| AuthoringError::DuplicateElementId {
            element: error.element,
        })?
    };
    build.finish_product(
        publication,
        window,
        window_scope,
        bounds,
        Arc::from(root_name),
        mounted_root,
        placements,
        interaction_targets,
        scroll_bindings,
    );
    Ok(build)
}

impl WindowUiRuntime {
    pub fn attach(app: &mut Application) -> Result<Self, AuthoringError> {
        Ok(Self {
            authority: Some(app.acquire_window_ui_authority()?),
            publications: HashMap::new(),
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn publish_window<R>(
        &mut self,
        app: &mut Application,
        window: AppWindowId,
        bounds: Rect,
        root_name: &str,
        root: R,
    ) -> Result<WindowPublicationId, AuthoringError>
    where
        R: IntoElement,
    {
        let mut frame_scope = app.begin_window_publication_frame_scope();
        let result = catch_unwind(AssertUnwindSafe(|| {
            let authority = self
                .authority
                .as_ref()
                .ok_or(AuthoringError::UiRuntimeShutdown)?;
            authority.validate(app)?;
            let window_scope = app.window_scope_for_platform_window(window)?;
            let empty_placements = HashMap::new();
            let empty_key_identities = HashMap::new();
            let current_publication = app.window_publication_head(window_scope)?;
            let (current_placements, current_key_identities, interaction_snapshot) =
                match current_publication {
                    Some(current) => {
                        let product = self.publications.get(&current).ok_or(
                            AuthoringError::MissingWindowPublication {
                                publication: current,
                            },
                        )?;
                        (
                            &product.placements,
                            product._element_state.canonical_key_identities(),
                            Some(product.capture_interaction_snapshot(
                                window,
                                window_scope,
                                current,
                            )),
                        )
                    }
                    None => (&empty_placements, &empty_key_identities, None),
                };
            let draft = app.begin_window_publication(authority, window_scope)?;
            app.bind_window_publication_frame_scope(authority, &draft, &mut frame_scope)?;
            let cleanup_guard =
                draft.sibling_cleanup_guard_from_publication_frame(&mut frame_scope)?;
            let publication = draft.id();
            let mut build = build_detached_window_ui(
                app,
                &draft,
                window,
                window_scope,
                bounds,
                root_name,
                cleanup_guard,
                root,
                current_placements,
                current_key_identities,
            )?;
            self.publications
                .try_reserve(1)
                .map_err(|_| AuthoringError::PublicationCapacity)?;
            let (attempts, pending_handlers, pending_subscriptions, handler_advertisements) =
                build.take_runtime_parts();
            let cleanup_guard = build.take_cleanup_guard();
            let (runtime, build, cleanup_guard) = app
                .prepare_window_publication_with_sibling_cleanup(
                    authority,
                    draft,
                    attempts,
                    pending_handlers,
                    pending_subscriptions,
                    build,
                    cleanup_guard,
                )?;
            let mut prepared =
                PreparedDetachedWindowUiBuild::from_parts(build, runtime, cleanup_guard);
            prepared.flush_owner_reaping()?;
            {
                let (build, runtime) = prepared.split_mut();
                build
                    .product_mut()
                    .candidate
                    .tree
                    .seal_handler_bindings(handler_advertisements, runtime.handler_bindings())?;
            }
            if let Some(snapshot) = interaction_snapshot.as_ref() {
                let detached = prepared.build_mut().product_mut();
                let patch = PreparedInteractionPatch::prepare(
                    snapshot,
                    current_publication
                        .expect("an interaction snapshot comes from one current publication"),
                    window,
                    window_scope,
                    publication,
                    detached,
                );
                if let Some(patch) = patch {
                    patch.apply();
                }
            }
            let mut attribution = prepared
                .split_mut()
                .1
                .take_external_ui_product_attribution()?;
            if prepared
                .build_mut()
                .product_mut()
                .retained_field_inventory()
                == WindowUiProductInventory::Complete
            {
                // SAFETY: `retained_field_inventory` exhaustively classifies every field in the exact
                // detached product. Runtime-owned Entity, Resource, Handler, and Subscription origins
                // were already recorded in this publication-bound attribution.
                unsafe { attribution.mark_complete() };
            }
            // SAFETY: the attribution was issued by this exact prepared publication and the returned
            // receipt is moved into the audited detached product before either becomes reachable.
            let (build, runtime, cleanup_guard) = prepared.into_parts();
            let (runtime, retention, build, cleanup_guard) = unsafe {
                runtime.register_external_ui_retention_with_sibling_cleanup(
                    attribution,
                    build,
                    cleanup_guard,
                )
            }?;
            let mut prepared =
                PreparedDetachedWindowUiBuild::from_parts(build, runtime, cleanup_guard);
            prepared.flush_owner_reaping()?;
            let product = prepared
                .build_mut()
                .take_product()
                .with_retention(retention);
            let replaced = self.publications.insert(publication, product);
            debug_assert!(
                replaced.is_none(),
                "a runtime publication ID must address exactly one UI product"
            );
            let runtime = prepared.take_runtime();
            drop(prepared);
            let post_commit = runtime.publish()?;
            let activation = match post_commit {
                WindowPublicationPostCommit::Ready(activation) => activation,
                WindowPublicationPostCommit::RetirementRequired(mut runtime) => {
                    let retired_id = runtime.retired_publication_id();
                    let request = runtime.take_retirement_request();
                    let Some(retired) = self.publications.remove(&retired_id) else {
                        runtime.fail_missing_external_ui_retirement();
                        return Err(AuthoringError::WindowPublicationRetirementRestartRequired {
                            publication,
                            retired: retired_id,
                        });
                    };
                    match retire_ui_publication(retired, request) {
                        WindowUiRetirementFinish::Retired(proof) => {
                            match runtime.accept_retirement(proof) {
                                Ok(activation) => activation,
                                Err(error) => {
                                    return Err(post_commit_retirement_restart_required(
                                        publication,
                                        retired_id,
                                        &error,
                                    ));
                                }
                            }
                        }
                        WindowUiRetirementFinish::RestartRequired => {
                            drop(runtime);
                            return Err(
                                AuthoringError::WindowPublicationRetirementRestartRequired {
                                    publication,
                                    retired: retired_id,
                                },
                            );
                        }
                    }
                }
            };
            let activation = activation.complete();
            if matches!(
                activation,
                WindowSubscriptionActivationOutcome::RestartRequired
            ) {
                return Err(
                    AuthoringError::WindowSubscriptionActivationRestartRequired { publication },
                );
            }
            Ok(publication)
        }));
        match result {
            Ok(result) => {
                let preserves_committed_restart_outcome = result
                    .as_ref()
                    .err()
                    .is_some_and(AuthoringError::preserves_committed_restart_outcome);
                match frame_scope.finish() {
                    Ok(()) => result,
                    Err(_) if preserves_committed_restart_outcome => result,
                    Err(error) => Err(WindowPublicationError::Runtime(error).into()),
                }
            }
            Err(panic) => {
                frame_scope.fail_closed();
                resume_unwind(panic);
            }
        }
    }

    /// Drain every active placement-local source for the current Window publication.
    #[doc(hidden)]
    pub fn drain_subscriptions(
        &self,
        app: &mut Application,
        window: AppWindowId,
    ) -> Result<usize, AuthoringError> {
        let authority = self
            .authority
            .as_ref()
            .ok_or(AuthoringError::UiRuntimeShutdown)?;
        authority.validate(app)?;
        let window_scope = app.window_scope_for_platform_window(window)?;
        app.drain_window_subscriptions(window_scope)
            .map_err(Into::into)
    }

    /// Layout the product addressed by the current Window publication head.
    #[doc(hidden)]
    pub fn layout_window(
        &mut self,
        app: &mut Application,
        window: AppWindowId,
        services: &mut dyn UiServices,
        bounds: Rect,
        scale_factor: f32,
    ) -> Result<(), AuthoringError> {
        let laid_out = self.with_current_product_phase(
            app,
            window,
            UiWindowExecutionPhase::Layout,
            |tree, app, phase| {
                tree.layout_all_in_phase(app, services, phase, bounds, scale_factor);
            },
        )?;
        if laid_out.is_some()
            && let Some(product) = self.current_product_mut(app, window)?
        {
            product.bounds = bounds;
        }
        Ok(())
    }

    /// Paint the product addressed by the current Window publication head.
    #[doc(hidden)]
    pub fn paint_window(
        &mut self,
        app: &mut Application,
        window: AppWindowId,
        services: &mut dyn UiServices,
        bounds: Rect,
        scene: &mut fret_core::Scene,
        scale_factor: f32,
    ) -> Result<(), AuthoringError> {
        self.with_current_product_phase(
            app,
            window,
            UiWindowExecutionPhase::Paint,
            |tree, app, phase| {
                tree.paint_all_in_phase(app, services, phase, bounds, scene, scale_factor);
            },
        )?;
        Ok(())
    }

    /// Dispatch one event only through the product at the current Window publication head.
    #[doc(hidden)]
    pub fn dispatch_window_event(
        &mut self,
        app: &mut Application,
        window: AppWindowId,
        services: &mut dyn UiServices,
        event: &Event,
    ) -> Result<(), AuthoringError> {
        self.with_current_product_phase(
            app,
            window,
            UiWindowExecutionPhase::Dispatch,
            |tree, app, phase| {
                tree.dispatch_event_in_phase(app, services, event, phase);
            },
        )?;
        Ok(())
    }

    /// Query platform text state only through the current Window publication head.
    #[doc(hidden)]
    pub fn query_window_platform_text_input(
        &mut self,
        app: &mut Application,
        window: AppWindowId,
        services: &mut dyn UiServices,
        scale_factor: f32,
        query: &fret_runtime::PlatformTextInputQuery,
    ) -> Result<Option<fret_runtime::PlatformTextInputQueryResult>, AuthoringError> {
        self.with_current_product_phase(
            app,
            window,
            UiWindowExecutionPhase::PlatformTextInput,
            |tree, app, phase| {
                tree.platform_text_input_query_in_phase(app, services, phase, scale_factor, query)
            },
        )
    }

    /// Replace platform text only through the current Window publication head.
    #[doc(hidden)]
    pub fn replace_window_platform_text_input(
        &mut self,
        app: &mut Application,
        window: AppWindowId,
        services: &mut dyn UiServices,
        scale_factor: f32,
        range: fret_runtime::Utf16Range,
        text: &str,
    ) -> Result<Option<bool>, AuthoringError> {
        self.with_current_product_phase(
            app,
            window,
            UiWindowExecutionPhase::PlatformTextInput,
            |tree, app, phase| {
                tree.platform_text_input_replace_text_in_range_utf16_in_phase(
                    app,
                    services,
                    phase,
                    scale_factor,
                    range,
                    text,
                )
            },
        )
    }

    /// Replace and mark platform text only through the current Window publication head.
    #[allow(clippy::too_many_arguments)]
    #[doc(hidden)]
    pub fn replace_and_mark_window_platform_text_input(
        &mut self,
        app: &mut Application,
        window: AppWindowId,
        services: &mut dyn UiServices,
        scale_factor: f32,
        range: fret_runtime::Utf16Range,
        text: &str,
        marked: Option<fret_runtime::Utf16Range>,
        selected: Option<fret_runtime::Utf16Range>,
    ) -> Result<Option<bool>, AuthoringError> {
        self.with_current_product_phase(
            app,
            window,
            UiWindowExecutionPhase::PlatformTextInput,
            |tree, app, phase| {
                tree.platform_text_input_replace_and_mark_text_in_range_utf16_in_phase(
                    app,
                    services,
                    phase,
                    scale_factor,
                    range,
                    text,
                    marked,
                    selected,
                )
            },
        )
    }

    /// Dispatch one accessibility action only through the current Window publication head.
    #[doc(hidden)]
    pub fn dispatch_window_accessibility_action(
        &mut self,
        app: &mut Application,
        window: AppWindowId,
        request: fret_core::SemanticsActionRequest,
    ) -> Result<Option<fret_core::SemanticsActionOutcome>, AuthoringError> {
        self.with_current_product_phase(
            app,
            window,
            UiWindowExecutionPhase::Dispatch,
            |tree, app, phase| tree.dispatch_accessibility_action_in_phase(app, phase, request),
        )
    }

    /// Ask the current Window product to publish semantics during its next layout pass.
    #[doc(hidden)]
    pub fn request_window_semantics_snapshot(
        &mut self,
        app: &Application,
        window: AppWindowId,
    ) -> Result<bool, AuthoringError> {
        let Some(product) = self.current_product_mut(app, window)? else {
            return Ok(false);
        };
        product.candidate.tree.request_semantics_snapshot();
        Ok(true)
    }

    /// Return the semantics snapshot owned by the current Window publication head.
    #[doc(hidden)]
    pub fn current_window_semantics_snapshot(
        &self,
        app: &Application,
        window: AppWindowId,
    ) -> Result<Option<fret_core::PublishedSemanticsSnapshot>, AuthoringError> {
        Ok(self.current_product(app, window)?.and_then(|product| {
            product
                .candidate
                .tree
                .published_semantics_snapshot()
                .cloned()
        }))
    }

    pub fn current_snapshot(
        &self,
        app: &Application,
        window: AppWindowId,
    ) -> Result<Option<WindowUiSnapshot>, AuthoringError> {
        let Some(product) = self.current_product(app, window)? else {
            return Ok(None);
        };
        let children = product.candidate.tree.children(product.root);
        let child_elements = children
            .iter()
            .map(|node| product.candidate.tree.debug_node_element(*node))
            .collect();
        Ok(Some(WindowUiSnapshot {
            publication: product.id,
            root: product.root,
            children,
            child_elements,
        }))
    }

    /// Inspect the current typed element tree without exposing retained callbacks or runtime state.
    #[cfg(feature = "diagnostics")]
    pub fn current_element_inspection(
        &self,
        app: &Application,
        window: AppWindowId,
    ) -> Result<Option<WindowUiElementInspection>, AuthoringError> {
        let Some(product) = self.current_product(app, window)? else {
            return Ok(None);
        };
        let roots = product.candidate.tree.children(product.root);
        let mut nodes = HashMap::with_capacity(product.candidate.frame.instances.len());
        for (node, record) in product.candidate.frame.instances.iter() {
            let children = product
                .candidate
                .frame
                .children
                .get(node)
                .map(|children| children.to_vec())
                .unwrap_or_default();
            let opacity = match &record.instance {
                ElementInstance::Opacity(props) => Some(props.opacity),
                _ => None,
            };
            nodes.insert(
                node,
                WindowUiElementInspectionNode {
                    node,
                    element: record.element,
                    kind: record.instance.kind_name(),
                    layout: layout_style_for_instance(&record.instance),
                    opacity,
                    children,
                },
            );
        }
        Ok(Some(WindowUiElementInspection {
            publication: product.id,
            roots,
            nodes,
        }))
    }

    fn current_product<'a>(
        &'a self,
        app: &Application,
        window: AppWindowId,
    ) -> Result<Option<&'a WindowUiPublication>, AuthoringError> {
        let Some(publication) = self.current_publication_id(app, window)? else {
            return Ok(None);
        };
        let product = self
            .publications
            .get(&publication)
            .ok_or(AuthoringError::MissingWindowPublication { publication })?;
        Ok(Some(product))
    }

    fn current_product_mut<'a>(
        &'a mut self,
        app: &Application,
        window: AppWindowId,
    ) -> Result<Option<&'a mut WindowUiPublication>, AuthoringError> {
        let Some(publication) = self.current_publication_id(app, window)? else {
            return Ok(None);
        };
        let product = self
            .publications
            .get_mut(&publication)
            .ok_or(AuthoringError::MissingWindowPublication { publication })?;
        Ok(Some(product))
    }

    fn current_publication_id(
        &self,
        app: &Application,
        window: AppWindowId,
    ) -> Result<Option<WindowPublicationId>, AuthoringError> {
        let authority = self
            .authority
            .as_ref()
            .ok_or(AuthoringError::UiRuntimeShutdown)?;
        authority.validate(app)?;
        let window_scope = app.window_scope_for_platform_window(window)?;
        app.window_publication_head(window_scope)
            .map_err(Into::into)
    }

    fn with_current_product_phase<R>(
        &mut self,
        app: &mut Application,
        window: AppWindowId,
        execution_phase: UiWindowExecutionPhase,
        run: impl FnOnce(
            &mut UiTree,
            &mut Application,
            &mut crate::window_phase::WindowUiPhase<'_>,
        ) -> R,
    ) -> Result<Option<R>, AuthoringError> {
        let authority = self
            .authority
            .as_ref()
            .ok_or(AuthoringError::UiRuntimeShutdown)?;
        let window_scope = app.window_scope_for_platform_window(window)?;
        let Some(publication) = app.window_publication_head(window_scope)? else {
            return Ok(None);
        };
        let first_fault = authority.begin_current_head_execution_first_fault(
            app,
            window_scope,
            publication,
            execution_phase,
        )?;
        let (result, dispatch_error, first_fault) = {
            let product = self
                .publications
                .get_mut(&publication)
                .ok_or(AuthoringError::MissingWindowPublication { publication })?;
            let WindowUiPublication {
                id,
                window_scope: product_window_scope,
                candidate,
                _element_state: elements,
                ..
            } = product;
            let DetachedWindowUiCandidate { tree, frame } = candidate;
            debug_assert_eq!(*id, publication);
            debug_assert_eq!(*product_window_scope, window_scope);
            let mut dispatch_error = None;
            let result = {
                let mut phase = crate::window_phase::WindowUiPhase::published(
                    window,
                    publication,
                    frame,
                    elements,
                    &mut dispatch_error,
                );
                catch_unwind(AssertUnwindSafe(|| {
                    phase.prepare_for_execution(app.frame_id());
                    run(tree, app, &mut phase)
                }))
            };
            if result.is_err() {
                first_fault.commit_captured_primary();
            }
            (result, dispatch_error, first_fault)
        };
        let inventory_result = {
            let product = self
                .publications
                .get_mut(&publication)
                .ok_or(AuthoringError::MissingWindowPublication { publication })?;
            if product.retained_field_inventory() == WindowUiProductInventory::Complete {
                Ok(())
            } else {
                product.retention.mark_incomplete()
            }
        };
        let _first_fault = first_fault;
        match result {
            Ok(value) => {
                inventory_result?;
                match dispatch_error {
                    Some(error) => Err(error),
                    None => Ok(Some(value)),
                }
            }
            Err(primary) => resume_unwind(primary),
        }
    }

    pub fn close_window(
        &mut self,
        app: &mut Application,
        window: AppWindowId,
    ) -> Result<WindowCloseStatus, AuthoringError> {
        let authority = self
            .authority
            .as_ref()
            .ok_or(AuthoringError::UiRuntimeShutdown)?;
        authority.validate(app)?;
        let window_scope = app.close_ui_managed_platform_window(authority, window)?;
        let publications = self
            .publications
            .iter()
            .filter_map(|(publication, product)| {
                (product.window_scope == window_scope).then_some(*publication)
            })
            .collect::<Vec<_>>();

        let mut recovery_required = app.restart_reason().is_some();
        for publication in &publications {
            let product = self
                .publications
                .remove(publication)
                .expect("a collected Window UI publication must remain installed until close");
            recovery_required |= matches!(
                drop_ui_publication(product),
                WindowUiRetentionFinish::RestartRequired
            );
        }
        recovery_required |= app.restart_reason().is_some();
        Ok(WindowCloseStatus {
            retired_publications: publications.len(),
            recovery_required,
        })
    }

    pub fn shutdown(
        &mut self,
        app: &mut Application,
    ) -> Result<WindowShutdownStatus, AuthoringError> {
        let authority = self
            .authority
            .as_ref()
            .ok_or(AuthoringError::UiRuntimeShutdown)?;
        let scopes = authority.managed_window_scopes(app)?;
        let mut targets = scopes
            .iter()
            .copied()
            .map(|scope| Ok((app.scope_key(scope)?, scope)))
            .collect::<Result<Vec<_>, WindowPublicationError>>()?;
        targets.sort_by_key(|(key, _)| *key);
        let scopes = targets.iter().map(|(_, scope)| *scope).collect::<Vec<_>>();
        let retirements = targets
            .iter()
            .map(|(_, scope)| {
                let publications = self
                    .publications
                    .iter()
                    .filter_map(|(publication, product)| {
                        (product.window_scope == *scope).then_some(*publication)
                    })
                    .collect::<Vec<_>>();
                (*scope, publications)
            })
            .collect::<Vec<_>>();
        app.shutdown_ui_managed_window_scopes(authority, &scopes)?;

        let mut retired_publications = 0;
        let mut recovery_required = app.restart_reason().is_some();
        for (_scope, publications) in retirements {
            for publication in &publications {
                let product = self
                    .publications
                    .remove(publication)
                    .expect("a planned Window UI publication must remain installed until shutdown");
                recovery_required |= matches!(
                    drop_ui_publication(product),
                    WindowUiRetentionFinish::RestartRequired
                );
            }
            retired_publications += publications.len();
        }
        drop(self.authority.take());
        recovery_required |= app.restart_reason().is_some();
        Ok(WindowShutdownStatus {
            closed_windows: scopes.len(),
            retired_publications,
            recovery_required,
        })
    }
}

impl Drop for WindowUiRuntime {
    fn drop(&mut self) {
        let publications = std::mem::take(&mut self.publications);
        if publications.is_empty() {
            drop(self.authority.take());
            return;
        }
        if let Some(authority) = self.authority.as_mut() {
            authority.abandon();
        }
        for publication in publications.into_values() {
            let _ = drop_ui_publication(publication);
        }
        drop(self.authority.take());
    }
}

fn drop_ui_publication(publication: WindowUiPublication) -> WindowUiRetentionFinish {
    let Ok(retention) = destroy_ui_publication(publication) else {
        return WindowUiRetentionFinish::RestartRequired;
    };
    // SAFETY: every code-bearing field in the publication was consumed by `destroy_ui_publication`.
    unsafe { retention.release_after_cleanup() }
}

fn retire_ui_publication(
    publication: WindowUiPublication,
    request: WindowPublicationRetirementRequest,
) -> WindowUiRetirementFinish {
    let Ok(retention) = destroy_ui_publication(publication) else {
        return WindowUiRetirementFinish::RestartRequired;
    };
    // SAFETY: every code-bearing field in the publication was consumed by `destroy_ui_publication`.
    unsafe { retention.release_after_cleanup_for_retirement(request) }
}

fn post_commit_retirement_restart_required(
    publication: WindowPublicationId,
    retired: WindowPublicationId,
    error: &WindowPublicationError,
) -> AuthoringError {
    tracing::error!(
        ?error,
        ?publication,
        ?retired,
        "post-commit Window retirement proof acceptance failed"
    );
    AuthoringError::WindowPublicationRetirementRestartRequired {
        publication,
        retired,
    }
}

fn retire_ui_publication_for_extension(
    publication: WindowUiPublication,
    retired: ExtensionWindowUiRetiredProduct,
) -> ExtensionWindowUiRetirementFinish {
    let Ok(retention) = destroy_ui_publication(publication) else {
        return ExtensionWindowUiRetirementFinish::RestartRequired;
    };
    // SAFETY: every code-bearing field in the publication was consumed by `destroy_ui_publication`.
    unsafe { retention.release_after_cleanup_for_extension_retirement(retired) }
}

fn destroy_ui_publication(
    publication: WindowUiPublication,
) -> Result<WindowUiRetention, WindowUiRetentionFinish> {
    let (publication, retention) = publication.into_detached_with_retention();
    if destroy_detached_ui_publication(publication) {
        drop(retention);
        Err(WindowUiRetentionFinish::RestartRequired)
    } else {
        Ok(retention)
    }
}

fn destroy_detached_ui_publication(publication: DetachedWindowUiPublication) -> bool {
    let DetachedWindowUiPublication {
        id: _,
        platform_window: _,
        window_scope: _,
        bounds: _,
        root_name: _,
        candidate,
        root: _,
        placements,
        interaction_targets,
        mut element_state,
        scroll_bindings,
    } = publication;
    let DetachedWindowUiCandidate { tree, frame } = candidate;
    let mut panicked = false;
    drop_ui_publication_field(tree, &mut panicked);
    drop_ui_publication_field(placements, &mut panicked);
    drop_ui_publication_field(interaction_targets, &mut panicked);
    drop_ui_publication_field(frame, &mut panicked);
    panicked |= element_state.drop_legacy_typed_values_isolated();
    drop_ui_publication_field(element_state, &mut panicked);
    drop_ui_publication_field(scroll_bindings, &mut panicked);
    panicked
}

fn drop_ui_publication_field<T>(value: T, panicked: &mut bool) {
    if let Err(payload) = catch_unwind(AssertUnwindSafe(|| drop(value))) {
        *panicked = true;
        crate::elements::drop_panic_payload_isolated(payload);
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::collections::HashMap;
    use std::panic::{AssertUnwindSafe, catch_unwind, panic_any};
    use std::rc::Rc;
    use std::sync::{Arc, Mutex};

    use fret_core::{
        AppWindowId, MaterialDescriptor, MaterialId, MaterialRegistrationError, MouseButton,
        NodeId, PathCommand, PathConstraints, PathId, PathMetrics, PathStyle, Point, PointerEvent,
        PointerId, PointerType, Px, Rect, Scene, Size, SvgId, TextBlobId, TextConstraints,
        TextInput, TextMetrics,
    };
    use fret_runtime::census::CodeCarrierKind;
    use fret_runtime::execution::{
        DispatchPriority, Dispatcher, FutureDrain, FutureDrainClaimed, FutureSpawnRejectReason,
        FutureSpawnRejected, FutureSpawner, Runnable, SendDriver, SendDriverPermit,
    };
    use fret_runtime::handler::{HandlerCategory, HandlerProtocolId, HandlerRoute, HandlerTarget};
    use fret_runtime::owner::{OwnerError, OwnerState};
    use fret_runtime::resource::{Resource, ResourceId, ResourceScopes, ScopeKey};
    use fret_runtime::restart::{RuntimeEntryError, RuntimeRestartReason, UiWindowExecutionPhase};
    use fret_runtime::subscription::SubscriptionUnregisterError;
    use fret_runtime::subscription::source::{SourceActivationReceipt, SourceDecodeError};
    use fret_runtime::window_publication::{WindowHandlerKindId, WindowPublicationError};
    use fret_runtime::{
        Application, CommandDispatchSourceKindV1, CommandId, Effect, Entity, ExtensionId,
        ExtensionManifest, ExtensionRegistrar, ExtensionScopeTarget, ExtensionVersion,
        LocalContributionKey, PlatformTextInputQuery, PlatformTextInputQueryResult, Utf16Range,
    };

    use crate::action::{ActivateReason, TextInputRegionActionHooks};
    use crate::authoring::{
        ActivateOutcome, AuthoringError, Element, ElementLoweringCx, ElementNode, ElementOutput,
        Listener, UiHandlerAdvertisement, UiHandlerKind, pressable,
    };
    use crate::canvas::CanvasPaintHooks;
    use crate::declarative::frame::{ElementInstance, WindowFrame};
    use crate::declarative::{ElementRecord, KernelElementKind};
    use crate::element::{
        CanvasProps, ElementKind, InteractivityGateProps, LayoutStyle, Length, ManagedSurfaceProps,
        PressableProps, ScrollAxis, ScrollProps, SizeStyle, SpacerProps, StackProps,
        TextInputProps, TextInputRegionProps, TextProps, VirtualListKeyCacheMode,
        VirtualListMeasureMode, VirtualListProps,
    };
    use crate::elements::{ElementRuntime, WindowElementState};
    use crate::interaction_snapshot::{
        InteractionIdentityLineage, InteractionIdentitySegment, InteractionPlacement,
        InteractionTargetCatalog,
    };
    use crate::managed_surface::ManagedSurfaceHooks;
    use crate::scroll::{ScrollHandle, VirtualListScrollHandle};
    use crate::window_subscription::{
        SourceActivationError, SourceCodec, SourceDriverKind, SourceKindId,
        WindowSubscriptionActivation, WindowSubscriptionSource,
    };
    use crate::{
        ComponentCx, Fragment, GlobalElementId, IntoElement, ParentElement, RenderOnce, UiTree,
        View, ViewCx,
    };

    use super::{
        DetachedWindowUiBuild, DetachedWindowUiCandidate, DetachedWindowUiPublication,
        PreparedDetachedWindowUiBuild, WindowUiProductInventory, WindowUiProductInventoryGap,
        WindowUiPublication, WindowUiRetentionFinish, WindowUiRuntime, drop_ui_publication,
        drop_ui_publication_field,
    };

    fn handler_tree(
        elements: &[(GlobalElementId, KernelElementKind)],
    ) -> (UiTree, HashMap<GlobalElementId, NodeId>) {
        let mut tree = UiTree::new();
        let root = tree.create_element_node(ElementRecord::new(
            GlobalElementId(u64::MAX),
            KernelElementKind::Stack,
        ));
        tree.set_root(root);
        let mut nodes = HashMap::new();
        for &(element, kind) in elements {
            let node = tree.create_element_node(ElementRecord::new(element, kind));
            tree.add_child(root, node);
            nodes.insert(element, node);
        }
        (tree, nodes)
    }

    struct FieldDropProbe {
        label: &'static str,
        drops: Rc<RefCell<Vec<&'static str>>>,
        panics: bool,
    }

    impl Drop for FieldDropProbe {
        fn drop(&mut self) {
            self.drops.borrow_mut().push(self.label);
            if self.panics {
                panic!("isolated publication field destructor panic");
            }
        }
    }

    fn detached_inventory_product(
        app: &mut Application,
        window_scope: fret_runtime::resource::ScopeId,
        element_state: WindowElementState,
    ) -> DetachedWindowUiPublication {
        let authority = app.acquire_window_ui_authority().unwrap();
        let draft = app
            .begin_window_publication(&authority, window_scope)
            .unwrap();
        let id = draft.id();
        drop(draft);
        drop(authority);
        DetachedWindowUiPublication {
            id,
            platform_window: AppWindowId::default(),
            window_scope,
            bounds: Rect::default(),
            root_name: Arc::from("inventory-root"),
            candidate: DetachedWindowUiCandidate {
                tree: Default::default(),
                frame: Default::default(),
            },
            root: NodeId::default(),
            placements: HashMap::new(),
            interaction_targets: InteractionTargetCatalog::default(),
            element_state,
            scroll_bindings: Vec::new(),
        }
    }

    #[test]
    fn retained_field_inventory_completes_only_for_sealed_product_fields() {
        let mut app = Application::new();
        let window_scope = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_4f01),
                "complete product inventory",
                None,
            )
            .unwrap();
        let product =
            detached_inventory_product(&mut app, window_scope, WindowElementState::default());

        let expected = if cfg!(feature = "diagnostics") {
            WindowUiProductInventory::Incomplete(WindowUiProductInventoryGap::TreeField)
        } else {
            WindowUiProductInventory::Complete
        };
        assert_eq!(product.retained_field_inventory(), expected);
    }

    #[test]
    fn debug_enabled_tree_keeps_the_retained_field_inventory_incomplete() {
        let mut app = Application::new();
        let window_scope = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_4f03),
                "debug product inventory",
                None,
            )
            .unwrap();
        let mut product =
            detached_inventory_product(&mut app, window_scope, WindowElementState::default());
        product.candidate.tree.set_debug_enabled(true);
        product.candidate.tree.set_debug_enabled(false);

        assert_eq!(
            product.retained_field_inventory(),
            WindowUiProductInventory::Incomplete(WindowUiProductInventoryGap::TreeField)
        );
    }

    #[test]
    fn legacy_typed_state_keeps_the_retained_field_inventory_incomplete() {
        let mut app = Application::new();
        let window_scope = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_4f02),
                "incomplete product inventory",
                None,
            )
            .unwrap();
        let kind = app.legacy_element_state_kind_id::<u32>();
        let mut element_state = WindowElementState::default();
        element_state.with_state_mut(GlobalElementId(1), kind, || 7_u32, |_| {});
        let product = detached_inventory_product(&mut app, window_scope, element_state);

        assert_eq!(
            product.retained_field_inventory(),
            WindowUiProductInventory::Incomplete(WindowUiProductInventoryGap::LegacyTypedState)
        );
    }

    #[derive(Default)]
    struct InlineDispatcher;

    unsafe impl Dispatcher for InlineDispatcher {
        fn dispatch_on_main_thread(&self, task: Runnable) {
            task();
        }

        fn dispatch_background(&self, task: Runnable, _priority: DispatchPriority) {
            task();
        }

        fn dispatch_after(&self, _delay: std::time::Duration, task: Runnable) {
            task();
        }

        fn wake(&self, _window: Option<AppWindowId>) {}

        fn exec_capabilities(&self) -> fret_runtime::ExecCapabilities {
            fret_runtime::ExecCapabilities::default()
        }
    }

    struct DropDriverSpawner;

    unsafe impl FutureSpawner for DropDriverSpawner {
        fn spawn_send(&self, _driver: SendDriver) -> Result<(), FutureSpawnRejected<SendDriver>> {
            Ok(())
        }

        fn reserve_send(&self) -> Result<SendDriverPermit, FutureSpawnRejectReason> {
            Ok(unsafe { SendDriverPermit::new(|_driver| {}, || {}) })
        }

        fn begin_close(&self) -> Result<FutureDrain, FutureDrainClaimed> {
            Ok(Box::pin(std::future::ready(Ok(()))))
        }
    }

    #[derive(Default)]
    struct RetainedDriverSpawner {
        drivers: Arc<Mutex<Vec<SendDriver>>>,
    }

    unsafe impl FutureSpawner for RetainedDriverSpawner {
        fn spawn_send(&self, driver: SendDriver) -> Result<(), FutureSpawnRejected<SendDriver>> {
            self.drivers
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push(driver);
            Ok(())
        }

        fn reserve_send(&self) -> Result<SendDriverPermit, FutureSpawnRejectReason> {
            let drivers = self.drivers.clone();
            Ok(unsafe {
                SendDriverPermit::new(
                    move |driver| {
                        drivers
                            .lock()
                            .unwrap_or_else(|poisoned| poisoned.into_inner())
                            .push(driver);
                    },
                    || {},
                )
            })
        }

        fn begin_close(&self) -> Result<FutureDrain, FutureDrainClaimed> {
            Ok(Box::pin(std::future::ready(Ok(()))))
        }
    }

    const ACTIVATION_PROBE_SOURCE: SourceKindId = SourceKindId::from_u128(0x3444_5008);
    const INACTIVE_SIBLING_PROBE_SOURCE: SourceKindId = SourceKindId::from_u128(0x3444_501b);

    #[derive(Clone)]
    struct ActivationProbeSource {
        activations: Rc<Cell<u32>>,
        order: Option<Rc<RefCell<Vec<&'static str>>>>,
    }

    impl SourceCodec for ActivationProbeSource {
        type Event = u8;
        const KIND: SourceKindId = ACTIVATION_PROBE_SOURCE;
        const SCHEMA: u32 = 1;

        fn decode(payload: Arc<[u8]>) -> Result<Self::Event, SourceDecodeError> {
            payload
                .first()
                .copied()
                .ok_or_else(|| SourceDecodeError::new("expected one activation-probe byte"))
        }
    }

    unsafe impl WindowSubscriptionSource for ActivationProbeSource {
        fn driver_kind(&self) -> SourceDriverKind {
            SourceDriverKind::Send
        }

        fn canonical_config(&self) -> Arc<[u8]> {
            Arc::from([])
        }

        fn activate(
            self,
            activation: WindowSubscriptionActivation,
        ) -> Result<SourceActivationReceipt, SourceActivationError> {
            if let Some(order) = self.order {
                order.borrow_mut().push("new-source");
            }
            self.activations.set(self.activations.get() + 1);
            let activated = activation
                .into_send()?
                .submit_unregister(|| async { Ok::<_, SubscriptionUnregisterError>(()) })?;
            Ok(activated.finish())
        }
    }

    struct ActivationProbeView {
        activations: Rc<Cell<u32>>,
        order: Option<Rc<RefCell<Vec<&'static str>>>>,
    }

    struct PublishedActionStateButton {
        calls: Rc<Cell<u32>>,
    }

    struct RuntimeFailureButton {
        calls: Rc<Cell<u32>>,
    }

    struct RuntimeFailureThenPanicButton {
        calls: Rc<Cell<u32>>,
    }

    #[derive(Debug)]
    struct RuntimeFailurePanicMarker;

    struct DrainFailureButton;

    const ACTION_FAILURE_PROBE: Resource<u64> = Resource::transient(
        ResourceId::from_u128(0x3444_4f10),
        "tests.stateless-action-failure-probe",
        ResourceScopes::APP,
    )
    .provided_by_extension(ACTION_FAILURE_EXTENSION);
    const ACTION_FAILURE_EXTENSION: ExtensionId = ExtensionId::from_u128(0x3444_4f11);
    const ACTION_FAILURE_CONTRIBUTION: LocalContributionKey =
        LocalContributionKey::from_u128(0x3444_4f12);

    fn install_action_failure_probe(app: &mut Application) {
        let mut registrar = ExtensionRegistrar::new(ExtensionManifest::new(
            ACTION_FAILURE_EXTENSION,
            "stateless-action-failure-probe",
            ExtensionVersion::new(1, 0, 0),
        ))
        .unwrap();
        registrar
            .provide_resource(
                ACTION_FAILURE_CONTRIBUTION,
                ExtensionScopeTarget::App,
                ACTION_FAILURE_PROBE,
                7_u64,
            )
            .unwrap();
        let _commit = app.install_extension(registrar.finish()).unwrap();
    }

    fn poison_action_failure_probe(app: &mut Application) -> fret_runtime::resource::ResourceError {
        let panic = catch_unwind(AssertUnwindSafe(|| {
            let _ = app.update_resource(app.app_scope(), ACTION_FAILURE_PROBE, |_, _| -> () {
                panic!("poison stateless action Resource probe")
            });
        }));
        assert!(panic.is_err());
        assert_eq!(app.restart_reason(), None);
        app.read_resource(app.app_scope(), ACTION_FAILURE_PROBE, |_| ())
            .unwrap_err()
    }

    impl RenderOnce for PublishedActionStateButton {
        fn render_once(self, cx: &mut ComponentCx<'_>) -> impl IntoElement + use<> {
            let calls = self.calls;
            pressable(PressableProps {
                layout: LayoutStyle {
                    size: SizeStyle {
                        width: Length::Px(Px(120.0)),
                        height: Length::Px(Px(48.0)),
                        ..Default::default()
                    },
                    ..Default::default()
                },
                ..Default::default()
            })
            .on_activate(cx.listener(move |_reason, action_cx| {
                calls.set(calls.get() + 1);
                action_cx.dispatch("tests.current-head-stateless-outcome");
                action_cx.focus_self();
                Ok(ActivateOutcome::none())
            }))
        }
    }

    impl RenderOnce for RuntimeFailureButton {
        fn render_once(self, cx: &mut ComponentCx<'_>) -> impl IntoElement + use<> {
            let calls = self.calls;
            pressable(PressableProps {
                layout: LayoutStyle {
                    size: SizeStyle {
                        width: Length::Px(Px(120.0)),
                        height: Length::Px(Px(48.0)),
                        ..Default::default()
                    },
                    ..Default::default()
                },
                ..Default::default()
            })
            .on_activate(cx.listener(move |_reason, action_cx| {
                calls.set(calls.get() + 1);
                action_cx.dispatch("tests.must-not-escape-runtime-failure");
                action_cx.focus_self();
                let failure = action_cx
                    .read_resource(ACTION_FAILURE_PROBE, |_| ())
                    .expect_err("the Extension-owned Resource must remain poisoned");
                Err(failure)
            }))
        }
    }

    impl RenderOnce for RuntimeFailureThenPanicButton {
        fn render_once(self, cx: &mut ComponentCx<'_>) -> impl IntoElement + use<> {
            let calls = self.calls;
            pressable(PressableProps {
                layout: LayoutStyle {
                    size: SizeStyle {
                        width: Length::Px(Px(120.0)),
                        height: Length::Px(Px(48.0)),
                        ..Default::default()
                    },
                    ..Default::default()
                },
                ..Default::default()
            })
            .on_activate(cx.listener(move |_reason, action_cx| {
                calls.set(calls.get() + 1);
                let _ = action_cx.read_resource(ACTION_FAILURE_PROBE, |_| ());
                panic_any(RuntimeFailurePanicMarker)
            }))
        }
    }

    impl RenderOnce for DrainFailureButton {
        fn render_once(self, cx: &mut ComponentCx<'_>) -> impl IntoElement + use<> {
            pressable(PressableProps {
                layout: LayoutStyle {
                    size: SizeStyle {
                        width: Length::Px(Px(120.0)),
                        height: Length::Px(Px(48.0)),
                        ..Default::default()
                    },
                    ..Default::default()
                },
                ..Default::default()
            })
            .on_activate(cx.listener(|_reason, _action_cx| {
                Ok(ActivateOutcome::dispatch("tests.typed-outcome-drain-prefix").focus_self())
            }))
        }
    }

    impl View for ActivationProbeView {
        fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            cx.subscribe(
                "retirement-order-probe",
                ActivationProbeSource {
                    activations: self.activations.clone(),
                    order: self.order.clone(),
                },
                |_view, _event, _cx| {},
            );
            TextProps::new("activation probe")
        }
    }

    struct InactiveSiblingProbeSource {
        activations: Rc<Cell<u32>>,
        _drop_probe: FieldDropProbe,
    }

    impl SourceCodec for InactiveSiblingProbeSource {
        type Event = u8;
        const KIND: SourceKindId = INACTIVE_SIBLING_PROBE_SOURCE;
        const SCHEMA: u32 = 1;

        fn decode(payload: Arc<[u8]>) -> Result<Self::Event, SourceDecodeError> {
            payload
                .first()
                .copied()
                .ok_or_else(|| SourceDecodeError::new("expected one inactive-sibling probe byte"))
        }
    }

    unsafe impl WindowSubscriptionSource for InactiveSiblingProbeSource {
        fn driver_kind(&self) -> SourceDriverKind {
            SourceDriverKind::Send
        }

        fn canonical_config(&self) -> Arc<[u8]> {
            Arc::from([])
        }

        fn activate(
            self,
            activation: WindowSubscriptionActivation,
        ) -> Result<SourceActivationReceipt, SourceActivationError> {
            self.activations.set(self.activations.get() + 1);
            let activated = activation
                .into_send()?
                .submit_unregister(|| async { Ok::<_, SubscriptionUnregisterError>(()) })?;
            Ok(activated.finish())
        }
    }

    struct InactiveSiblingProbeView {
        activations: Rc<Cell<u32>>,
        drops: Rc<RefCell<Vec<&'static str>>>,
    }

    impl View for InactiveSiblingProbeView {
        fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            let subscription_callback_drop = FieldDropProbe {
                label: "runtime-subscription-callback",
                drops: Rc::clone(&self.drops),
                panics: false,
            };
            cx.subscribe(
                "inactive-sibling-probe",
                InactiveSiblingProbeSource {
                    activations: Rc::clone(&self.activations),
                    _drop_probe: FieldDropProbe {
                        label: "runtime-source",
                        drops: Rc::clone(&self.drops),
                        panics: false,
                    },
                },
                move |_view, _event, _cx| {
                    let _ = &subscription_callback_drop;
                },
            );
            let handler_drop = FieldDropProbe {
                label: "runtime-handler",
                drops: Rc::clone(&self.drops),
                panics: false,
            };
            pressable(PressableProps::default()).on_activate(cx.listener(
                move |_view, _reason, _cx| {
                    let _ = &handler_drop;
                    Ok(ActivateOutcome::none())
                },
            ))
        }
    }

    struct PanickingReleasedEntity(Rc<Cell<u32>>);

    impl Drop for PanickingReleasedEntity {
        fn drop(&mut self) {
            self.0.set(self.0.get() + 1);
            panic!("owner-reap checkpoint entity drop panic");
        }
    }

    struct OwnerReapCheckpointView {
        released: RefCell<Option<Entity<PanickingReleasedEntity>>>,
    }

    impl View for OwnerReapCheckpointView {
        fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            let released = self.released.borrow_mut().take();
            drop(released);
            TextProps::new("owner-reap checkpoint")
        }
    }

    #[derive(Debug)]
    struct LayoutPanicMarker;

    #[derive(Debug)]
    struct PaintPanicMarker;

    struct PhaseCarrierDropProbe(Rc<Cell<u32>>);

    impl Drop for PhaseCarrierDropProbe {
        fn drop(&mut self) {
            self.0.set(self.0.get() + 1);
            panic!("current-head phase carrier cleanup panic");
        }
    }

    #[derive(Debug)]
    struct PlatformTextInputPanicMarker;

    #[derive(Debug)]
    struct TypedStateDropPanicMarker;

    struct TypedStateDropProbe {
        drops: Rc<Cell<u32>>,
    }

    impl Drop for TypedStateDropProbe {
        fn drop(&mut self) {
            self.drops.set(self.drops.get() + 1);
            panic_any(TypedStateDropPanicMarker);
        }
    }

    struct LayoutPanicServices;

    impl fret_core::TextService for LayoutPanicServices {
        fn prepare(
            &mut self,
            _input: &TextInput,
            _constraints: TextConstraints,
        ) -> (TextBlobId, TextMetrics) {
            panic_any(LayoutPanicMarker)
        }

        fn release(&mut self, _blob: TextBlobId) {}
    }

    impl fret_core::PathService for LayoutPanicServices {
        fn prepare(
            &mut self,
            _commands: &[PathCommand],
            _style: PathStyle,
            _constraints: PathConstraints,
        ) -> (PathId, PathMetrics) {
            (PathId::default(), PathMetrics::default())
        }

        fn release(&mut self, _path: PathId) {}
    }

    impl fret_core::SvgService for LayoutPanicServices {
        fn register_svg(&mut self, _bytes: &[u8]) -> SvgId {
            SvgId::default()
        }

        fn unregister_svg(&mut self, _svg: SvgId) -> bool {
            false
        }
    }

    impl fret_core::MaterialService for LayoutPanicServices {
        fn register_material(
            &mut self,
            _desc: MaterialDescriptor,
        ) -> Result<MaterialId, MaterialRegistrationError> {
            Err(MaterialRegistrationError::Unsupported)
        }

        fn unregister_material(&mut self, _id: MaterialId) -> bool {
            false
        }
    }

    fn is_layout_restart_pending(error: AuthoringError) -> bool {
        matches!(
            error,
            AuthoringError::WindowPublication(WindowPublicationError::Runtime(
                RuntimeEntryError::RestartPending {
                    reason: RuntimeRestartReason::UiWindowExecutionPanicked {
                        phase: UiWindowExecutionPhase::Layout,
                        ..
                    },
                },
            ))
        )
    }

    fn is_platform_text_input_restart_pending(error: AuthoringError) -> bool {
        matches!(
            error,
            AuthoringError::WindowPublication(WindowPublicationError::Runtime(
                RuntimeEntryError::RestartPending {
                    reason: RuntimeRestartReason::UiWindowExecutionPanicked {
                        phase: UiWindowExecutionPhase::PlatformTextInput,
                        ..
                    },
                },
            ))
        )
    }

    fn is_paint_restart_pending(error: AuthoringError) -> bool {
        matches!(
            error,
            AuthoringError::WindowPublication(WindowPublicationError::Runtime(
                RuntimeEntryError::RestartPending {
                    reason: RuntimeRestartReason::UiWindowExecutionPanicked {
                        phase: UiWindowExecutionPhase::Paint,
                        ..
                    },
                },
            ))
        )
    }

    fn interaction_publication_setup() -> (Application, AppWindowId, WindowUiRuntime, Rect) {
        let mut app = Application::new();
        let window = AppWindowId::default();
        let scope = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_5010),
                "interaction publication",
                None,
            )
            .unwrap();
        app.bind_platform_window(window, scope).unwrap();
        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(320.0), Px(180.0)),
        );
        let windows = WindowUiRuntime::attach(&mut app).unwrap();
        (app, window, windows, bounds)
    }

    fn structural_element_root(kind: ElementKind) -> impl IntoElement {
        Fragment::new().child(ElementNode::new(kind))
    }

    fn structural_pressable_root(enabled: bool, focusable: bool) -> impl IntoElement {
        let mut props = PressableProps::default();
        props.enabled = enabled;
        props.focusable = focusable;
        props.layout.size.width = Length::Px(Px(120.0));
        props.layout.size.height = Length::Px(Px(48.0));
        structural_element_root(ElementKind::Pressable(props))
    }

    fn structural_spacer_root() -> impl IntoElement {
        structural_element_root(ElementKind::Spacer(SpacerProps::default()))
    }

    fn static_pressable_batch(labels: [&'static str; 2]) -> impl IntoElement {
        Fragment::new().children(
            labels.map(|label| pressable(PressableProps::default()).child(TextProps::new(label))),
        )
    }

    fn structural_gated_pressable_root(interactive: bool, traverse: bool) -> impl IntoElement {
        let mut gate = InteractivityGateProps::default();
        gate.present = true;
        gate.interactive = interactive;
        let traversal = crate::element::FocusTraversalGateProps {
            traverse,
            ..Default::default()
        };
        Fragment::new().child(
            ElementNode::new(ElementKind::InteractivityGate(gate)).child(
                ElementNode::new(ElementKind::FocusTraversalGate(traversal)).child(
                    ElementNode::new(ElementKind::Pressable(PressableProps::default())),
                ),
            ),
        )
    }

    fn structural_internal_scroll_root(axis: ScrollAxis) -> impl IntoElement {
        let props = ScrollProps {
            axis,
            ..Default::default()
        };
        Fragment::new().child(
            ElementNode::new(ElementKind::Scroll(props)).child(ElementNode::new(
                ElementKind::Spacer(SpacerProps::default()),
            )),
        )
    }

    fn alternate_structural_internal_scroll_root(axis: ScrollAxis) -> impl IntoElement {
        let props = ScrollProps {
            axis,
            ..Default::default()
        };
        Fragment::new().child(
            ElementNode::new(ElementKind::Scroll(props)).child(ElementNode::new(
                ElementKind::Spacer(SpacerProps::default()),
            )),
        )
    }

    fn structural_external_scroll_root(handle: ScrollHandle) -> impl IntoElement {
        let props = ScrollProps {
            scroll_handle: Some(handle),
            ..Default::default()
        };
        Fragment::new().child(
            ElementNode::new(ElementKind::Scroll(props)).child(ElementNode::new(
                ElementKind::Spacer(SpacerProps::default()),
            )),
        )
    }

    fn current_publication_owned_scroll(
        windows: &WindowUiRuntime,
        app: &Application,
        window: AppWindowId,
    ) -> (GlobalElementId, ScrollHandle) {
        use crate::declarative::frame::ScrollHandleBindingRole;

        let product = windows.current_product(app, window).unwrap().unwrap();
        let binding = product
            .scroll_bindings
            .iter()
            .find(|binding| {
                matches!(
                    binding.role,
                    ScrollHandleBindingRole::PublicationOwnedScroll { .. }
                )
            })
            .expect("the current publication contains one publication-owned Scroll");
        let handle = product
            ._element_state
            .scroll_handle(binding.element)
            .expect("the publication-owned Scroll has a mounted state slot")
            .clone();
        assert_eq!(handle.binding_key(), binding.handle_key);
        (binding.element, handle)
    }

    fn focus_current_pressable(
        windows: &mut WindowUiRuntime,
        app: &Application,
        window: AppWindowId,
    ) -> GlobalElementId {
        let product = windows.current_product_mut(app, window).unwrap().unwrap();
        let (node, element) = product
            .candidate
            .frame
            .instances
            .iter()
            .find_map(|(node, record)| {
                matches!(&record.instance, ElementInstance::Pressable(_))
                    .then_some((node, record.element))
            })
            .expect("the current publication contains a Pressable");
        product.candidate.tree.set_focus(Some(node));
        assert_eq!(product.candidate.tree.focus(), Some(node));
        element
    }

    fn current_focus_record(
        windows: &WindowUiRuntime,
        app: &Application,
        window: AppWindowId,
    ) -> Option<ElementRecord> {
        let product = windows.current_product(app, window).unwrap().unwrap();
        product
            .candidate
            .tree
            .focus()
            .and_then(|node| product.candidate.tree.node_element_record(node))
    }

    #[test]
    fn ordinary_republication_restores_exact_structural_focus_before_head_swap() {
        let (mut app, window, mut windows, bounds) = interaction_publication_setup();
        windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "interaction-root",
                structural_pressable_root(true, true),
            )
            .unwrap();
        let focused_element = focus_current_pressable(&mut windows, &app, window);

        windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "interaction-root",
                structural_pressable_root(true, true),
            )
            .unwrap();

        let restored = current_focus_record(&windows, &app, window)
            .expect("the exact fixed-structure target should retain focus");
        assert_eq!(restored.element(), focused_element);
        assert_eq!(restored.kind(), KernelElementKind::Pressable);
        windows.shutdown(&mut app).unwrap();
    }

    #[test]
    fn ordinary_republication_restores_publication_owned_scroll_and_clamps_to_new_geometry() {
        let (mut app, window, mut windows, bounds) = interaction_publication_setup();
        windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "interaction-root",
                structural_internal_scroll_root(ScrollAxis::Y),
            )
            .unwrap();
        let (source_element, source_handle) =
            current_publication_owned_scroll(&windows, &app, window);
        source_handle.set_viewport_size(Size::new(Px(100.0), Px(100.0)));
        source_handle.set_content_size(Size::new(Px(100.0), Px(400.0)));
        source_handle.set_offset(Point::new(Px(0.0), Px(80.0)));

        windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "interaction-root",
                structural_internal_scroll_root(ScrollAxis::Y),
            )
            .unwrap();

        let (target_element, target_handle) =
            current_publication_owned_scroll(&windows, &app, window);
        assert_eq!(target_element, source_element);
        assert_ne!(target_handle.binding_key(), source_handle.binding_key());
        assert_eq!(target_handle.offset(), Point::new(Px(0.0), Px(80.0)));
        target_handle.set_viewport_size(Size::new(Px(100.0), Px(100.0)));
        target_handle.set_content_size(Size::new(Px(100.0), Px(120.0)));
        assert_eq!(target_handle.offset(), Point::new(Px(0.0), Px(20.0)));
        assert_eq!(source_handle.offset(), Point::new(Px(0.0), Px(80.0)));
        windows.shutdown(&mut app).unwrap();
    }

    #[test]
    fn incompatible_publication_owned_scroll_keeps_the_candidate_baseline() {
        let (mut app, window, mut windows, bounds) = interaction_publication_setup();
        windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "interaction-root",
                structural_internal_scroll_root(ScrollAxis::Y),
            )
            .unwrap();
        let (_, source_handle) = current_publication_owned_scroll(&windows, &app, window);
        source_handle.set_offset(Point::new(Px(0.0), Px(60.0)));

        windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "interaction-root",
                structural_internal_scroll_root(ScrollAxis::X),
            )
            .unwrap();

        let (_, target_handle) = current_publication_owned_scroll(&windows, &app, window);
        assert_eq!(target_handle.offset(), Point::default());
        assert_eq!(source_handle.offset(), Point::new(Px(0.0), Px(60.0)));
        target_handle.set_offset(Point::new(Px(30.0), Px(0.0)));

        windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "interaction-root",
                alternate_structural_internal_scroll_root(ScrollAxis::X),
            )
            .unwrap();
        let (_, unmatched_handle) = current_publication_owned_scroll(&windows, &app, window);
        assert_eq!(unmatched_handle.offset(), Point::default());
        windows.shutdown(&mut app).unwrap();
    }

    #[test]
    fn ordinary_republication_preserves_distinct_external_scroll_handle_baselines() {
        let (mut app, window, mut windows, bounds) = interaction_publication_setup();
        let source_handle = ScrollHandle::default();
        source_handle.set_offset(Point::new(Px(0.0), Px(55.0)));
        windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "interaction-root",
                structural_external_scroll_root(source_handle.clone()),
            )
            .unwrap();

        let candidate_handle = ScrollHandle::default();
        candidate_handle.set_offset(Point::new(Px(0.0), Px(13.0)));
        windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "interaction-root",
                structural_external_scroll_root(candidate_handle.clone()),
            )
            .unwrap();

        assert_eq!(source_handle.offset(), Point::new(Px(0.0), Px(55.0)));
        assert_eq!(candidate_handle.offset(), Point::new(Px(0.0), Px(13.0)));
        windows.shutdown(&mut app).unwrap();
    }

    #[test]
    fn publication_owned_scroll_alias_classification_fails_closed() {
        use crate::declarative::frame::ScrollHandleBindingRole;

        let (mut app, window, mut windows, bounds) = interaction_publication_setup();
        windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "interaction-root",
                structural_internal_scroll_root(ScrollAxis::Y),
            )
            .unwrap();

        let product = windows.current_product(&app, window).unwrap().unwrap();
        let owner = product
            .scroll_bindings
            .iter()
            .find(|binding| {
                matches!(
                    binding.role,
                    ScrollHandleBindingRole::PublicationOwnedScroll { .. }
                )
            })
            .expect("the current publication contains one publication-owned Scroll")
            .clone();
        let eligible_count = |bindings: Vec<super::ScrollHandleBinding>| {
            super::publication_owned_scroll_targets(
                &product.candidate,
                &product.interaction_targets,
                &product._element_state,
                &bindings,
            )
            .into_iter()
            .filter(|target| target.target.is_some())
            .count()
        };

        assert_eq!(eligible_count(vec![owner.clone()]), 1);

        let mut accessory = owner.clone();
        accessory.role = ScrollHandleBindingRole::Accessory;
        assert_eq!(eligible_count(vec![owner.clone(), accessory]), 1);

        let mut external_owner = owner.clone();
        external_owner.role = ScrollHandleBindingRole::ExternalScroll {
            axis: ScrollAxis::Y,
        };
        assert_eq!(eligible_count(vec![owner.clone(), external_owner]), 0);

        let mut virtual_list_owner = owner.clone();
        virtual_list_owner.role = ScrollHandleBindingRole::VirtualList;
        assert_eq!(eligible_count(vec![owner.clone(), virtual_list_owner]), 0);

        assert_eq!(eligible_count(vec![owner.clone(), owner]), 0);
        windows.shutdown(&mut app).unwrap();
    }

    #[test]
    fn same_structural_identity_with_a_different_kind_does_not_inherit_focus() {
        let (mut app, window, mut windows, bounds) = interaction_publication_setup();
        windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "interaction-root",
                structural_pressable_root(true, true),
            )
            .unwrap();
        focus_current_pressable(&mut windows, &app, window);

        windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "interaction-root",
                structural_spacer_root(),
            )
            .unwrap();

        assert_eq!(current_focus_record(&windows, &app, window), None);
        windows.shutdown(&mut app).unwrap();
    }

    #[test]
    fn disabled_candidate_target_clears_focus_instead_of_forcing_it() {
        let (mut app, window, mut windows, bounds) = interaction_publication_setup();
        windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "interaction-root",
                structural_pressable_root(true, true),
            )
            .unwrap();
        focus_current_pressable(&mut windows, &app, window);

        windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "interaction-root",
                structural_pressable_root(false, true),
            )
            .unwrap();

        assert_eq!(current_focus_record(&windows, &app, window), None);
        windows.shutdown(&mut app).unwrap();
    }

    #[test]
    fn inert_candidate_ancestor_blocks_focus_restore() {
        let (mut app, window, mut windows, bounds) = interaction_publication_setup();
        windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "interaction-root",
                structural_gated_pressable_root(true, true),
            )
            .unwrap();
        focus_current_pressable(&mut windows, &app, window);

        windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "interaction-root",
                structural_gated_pressable_root(false, true),
            )
            .unwrap();

        assert_eq!(current_focus_record(&windows, &app, window), None);
        windows.shutdown(&mut app).unwrap();
    }

    #[test]
    fn traversal_only_gate_does_not_block_programmatic_focus_restore() {
        let (mut app, window, mut windows, bounds) = interaction_publication_setup();
        windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "interaction-root",
                structural_gated_pressable_root(true, true),
            )
            .unwrap();
        let focused_element = focus_current_pressable(&mut windows, &app, window);

        windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "interaction-root",
                structural_gated_pressable_root(true, false),
            )
            .unwrap();

        let restored = current_focus_record(&windows, &app, window)
            .expect("a traversal-only gate must not block programmatic focus");
        assert_eq!(restored.element(), focused_element);
        windows.shutdown(&mut app).unwrap();
    }

    #[test]
    fn roving_pressable_remains_eligible_for_programmatic_focus_restore() {
        let (mut app, window, mut windows, bounds) = interaction_publication_setup();
        windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "interaction-root",
                structural_pressable_root(true, false),
            )
            .unwrap();
        let focused_element = focus_current_pressable(&mut windows, &app, window);

        windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "interaction-root",
                structural_pressable_root(true, false),
            )
            .unwrap();

        let restored = current_focus_record(&windows, &app, window)
            .expect("focusable=false removes a traversal stop, not programmatic focus");
        assert_eq!(restored.element(), focused_element);
        windows.shutdown(&mut app).unwrap();
    }

    #[test]
    fn focus_patch_does_not_transfer_pointer_capture() {
        let (mut app, window, mut windows, bounds) = interaction_publication_setup();
        windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "interaction-root",
                structural_pressable_root(true, true),
            )
            .unwrap();
        let focused_element = focus_current_pressable(&mut windows, &app, window);
        let pointer_id = PointerId(1);
        let mut services = LayoutPanicServices;
        app.with_global_mut_untracked(ElementRuntime::new, |_legacy, app| {
            windows
                .layout_window(app, window, &mut services, bounds, 1.0)
                .unwrap();
            windows
                .dispatch_window_event(
                    app,
                    window,
                    &mut services,
                    &fret_core::Event::Pointer(PointerEvent::Down {
                        position: Point::new(Px(24.0), Px(24.0)),
                        button: MouseButton::Left,
                        modifiers: Default::default(),
                        click_count: 1,
                        pointer_id,
                        pointer_type: PointerType::Mouse,
                    }),
                )
                .unwrap();
        });
        assert!(
            windows
                .current_product(&app, window)
                .unwrap()
                .unwrap()
                .candidate
                .tree
                .captured_for(pointer_id)
                .is_some()
        );

        windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "interaction-root",
                structural_pressable_root(true, true),
            )
            .unwrap();

        let product = windows.current_product(&app, window).unwrap().unwrap();
        assert_eq!(product.candidate.tree.captured_for(pointer_id), None);
        let restored = product
            .candidate
            .tree
            .focus()
            .and_then(|node| product.candidate.tree.node_element_record(node))
            .expect("eligible focus should transfer independently of transient pointer state");
        assert_eq!(restored.element(), focused_element);
        windows.shutdown(&mut app).unwrap();
    }

    #[test]
    fn fixed_array_children_preserve_positional_focus() {
        let (mut app, window, mut windows, bounds) = interaction_publication_setup();
        windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "interaction-root",
                static_pressable_batch(["first", "second"]),
            )
            .unwrap();
        let focused_element = focus_current_pressable(&mut windows, &app, window);

        windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "interaction-root",
                static_pressable_batch(["second", "first"]),
            )
            .unwrap();

        assert_eq!(
            current_focus_record(&windows, &app, window)
                .expect("fixed child position should remain focus eligible")
                .element(),
            focused_element
        );
        windows.shutdown(&mut app).unwrap();
    }

    struct StaticBatchView {
        labels: [&'static str; 2],
    }

    impl View for StaticBatchView {
        fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            let labels = self.labels;
            Fragment::new().children(
                labels
                    .map(|label| pressable(PressableProps::default()).child(TextProps::new(label))),
            )
        }
    }

    #[test]
    fn view_placement_and_fixed_children_preserve_focus() {
        let (mut app, window, mut windows, bounds) = interaction_publication_setup();
        let view = app
            .new_entity(StaticBatchView {
                labels: ["first", "second"],
            })
            .unwrap();
        windows
            .publish_window(&mut app, window, bounds, "interaction-root", view.clone())
            .unwrap();
        let focused_element = focus_current_pressable(&mut windows, &app, window);

        view.update(&mut app, |view, _cx| {
            view.labels = ["second", "first"];
        })
        .unwrap();
        windows
            .publish_window(&mut app, window, bounds, "interaction-root", view.clone())
            .unwrap();

        assert_eq!(
            current_focus_record(&windows, &app, window)
                .expect("fixed child position should transfer through a stable View placement")
                .element(),
            focused_element
        );
        windows.shutdown(&mut app).unwrap();
    }

    struct CanonicalKeyView;

    impl View for CanonicalKeyView {
        fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            Fragment::new().keyed_child(
                "canonical-key",
                pressable(PressableProps::default()).child(TextProps::new("keyed target")),
            )
        }
    }

    #[test]
    fn canonical_key_preserves_focus_across_republication() {
        let (mut app, window, mut windows, bounds) = interaction_publication_setup();
        let view = app.new_entity(CanonicalKeyView).unwrap();
        windows
            .publish_window(&mut app, window, bounds, "interaction-root", view.clone())
            .unwrap();
        let focused_element = focus_current_pressable(&mut windows, &app, window);

        windows
            .publish_window(&mut app, window, bounds, "interaction-root", view.clone())
            .unwrap();

        assert_eq!(
            current_focus_record(&windows, &app, window)
                .expect("canonical key should transfer eligible focus")
                .element(),
            focused_element
        );
        windows.shutdown(&mut app).unwrap();
    }

    struct PlacementFocusView;

    impl View for PlacementFocusView {
        fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            pressable(PressableProps::default()).child(TextProps::new("placement target"))
        }
    }

    #[test]
    fn stable_view_placement_restores_focus_without_an_author_key() {
        let (mut app, window, mut windows, bounds) = interaction_publication_setup();
        let view = app.new_entity(PlacementFocusView).unwrap();
        windows
            .publish_window(&mut app, window, bounds, "interaction-root", view.clone())
            .unwrap();
        let focused_element = focus_current_pressable(&mut windows, &app, window);

        windows
            .publish_window(&mut app, window, bounds, "interaction-root", view.clone())
            .unwrap();

        let restored = current_focus_record(&windows, &app, window)
            .expect("the same View placement should retain focus");
        assert_eq!(restored.element(), focused_element);
        assert_eq!(restored.kind(), KernelElementKind::Pressable);
        windows.shutdown(&mut app).unwrap();
    }

    #[test]
    fn view_placement_preserves_outer_provenance_under_element_id_collision() {
        let (mut app, window, mut windows, bounds) = interaction_publication_setup();
        let view = app.new_entity(PlacementFocusView).unwrap();
        windows
            .publish_window(&mut app, window, bounds, "interaction-root", view.clone())
            .unwrap();
        let placement = windows
            .current_product(&app, window)
            .unwrap()
            .unwrap()
            .placements
            .values()
            .next()
            .expect("the View publication records one placement")
            .placement;
        let target_lineage = |outer_name: &str| {
            InteractionIdentityLineage::window_root("interaction-root")
                .stable_name(InteractionIdentitySegment::NamedCallsite {
                    file: Arc::from("collision.rs"),
                    line: 10,
                    column: 20,
                    name: Arc::from(outer_name),
                })
                .view_placement(placement)
                .inherit(InteractionIdentitySegment::Framework(Arc::from(
                    "fret-ui.view-output.v1",
                )))
                .stable_name(InteractionIdentitySegment::NamedCallsite {
                    file: Arc::from("view.rs"),
                    line: 30,
                    column: 40,
                    name: Arc::from("focus-target"),
                })
        };
        let element_collision = GlobalElementId(0x3444_501b);
        let placement_coordinate = InteractionPlacement::View(placement);
        let mut source = InteractionTargetCatalog::default();
        source.record(
            element_collision,
            placement_coordinate,
            &target_lineage("left-occurrence"),
        );
        let mut candidate = InteractionTargetCatalog::default();
        candidate.record(
            element_collision,
            placement_coordinate,
            &target_lineage("right-occurrence"),
        );

        assert_ne!(
            source.transferable_provenance(element_collision),
            candidate.transferable_provenance(element_collision),
            "a reused placement must not erase exact outer occurrence provenance"
        );
        windows.shutdown(&mut app).unwrap();
    }

    struct PanickingInteractionRoot;

    struct EarlyRootDropPanic {
        drops: Rc<Cell<usize>>,
    }

    struct LoweringFrameCarrierComponent {
        entered: Rc<Cell<bool>>,
        observed: Rc<Cell<usize>>,
        emit: bool,
    }

    struct LoweringFrameCarrierProbe {
        observed: Rc<Cell<usize>>,
        emit: bool,
    }

    impl RenderOnce for LoweringFrameCarrierComponent {
        fn render_once(self, _cx: &mut ComponentCx<'_>) -> impl IntoElement + use<> {
            self.entered.set(true);
            LoweringFrameCarrierProbe {
                observed: self.observed,
                emit: self.emit,
            }
        }
    }

    impl IntoElement for LoweringFrameCarrierProbe {
        type Element = Self;

        fn into_element(self) -> Self::Element {
            self
        }
    }

    impl Element for LoweringFrameCarrierProbe {
        fn lower(self, cx: &mut ElementLoweringCx<'_, '_, '_>, output: &mut ElementOutput<'_>) {
            let count = {
                let app = cx.application_mut_for_test();
                let origin = app.origin();
                app.census().count(origin, CodeCarrierKind::FrameLocal)
            };
            self.observed.set(count);
            if self.emit {
                output.emit(cx.element(
                    ElementKind::Text(TextProps::new("frame-carrier-probe")),
                    Vec::new(),
                ));
            }
        }
    }

    impl IntoElement for PanickingInteractionRoot {
        type Element = Self;

        fn into_element(self) -> Self::Element {
            self
        }
    }

    impl Element for PanickingInteractionRoot {
        fn lower(self, _cx: &mut ElementLoweringCx<'_, '_, '_>, _output: &mut ElementOutput<'_>) {
            panic!("interaction candidate lowering panic");
        }
    }

    impl Drop for EarlyRootDropPanic {
        fn drop(&mut self) {
            self.drops.set(self.drops.get() + 1);
            panic!("early root drop panic");
        }
    }

    impl IntoElement for EarlyRootDropPanic {
        type Element = Self;

        fn into_element(self) -> Self::Element {
            self
        }
    }

    impl Element for EarlyRootDropPanic {
        fn lower(self, _cx: &mut ElementLoweringCx<'_, '_, '_>, _output: &mut ElementOutput<'_>) {
            unreachable!("the early-error root must never reach lowering");
        }
    }

    #[test]
    fn first_window_render_once_and_advanced_lowering_share_one_outer_frame_carrier() {
        let (mut app, window, mut windows, bounds) = interaction_publication_setup();
        let origin = app.origin();
        let entered = Rc::new(Cell::new(false));
        let observed = Rc::new(Cell::new(0));

        assert_eq!(app.census().count(origin, CodeCarrierKind::FrameLocal), 0);
        windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "frame-carrier-root",
                LoweringFrameCarrierComponent {
                    entered: Rc::clone(&entered),
                    observed: Rc::clone(&observed),
                    emit: true,
                },
            )
            .unwrap();

        assert!(entered.get());
        assert_eq!(observed.get(), 1);
        assert_eq!(app.census().count(origin, CodeCarrierKind::FrameLocal), 0);
        windows.shutdown(&mut app).unwrap();
    }

    #[test]
    fn failed_first_window_lowering_releases_the_outer_frame_carrier() {
        let (mut app, window, mut windows, bounds) = interaction_publication_setup();
        let window_scope = app.window_scope_for_platform_window(window).unwrap();
        let origin = app.origin();
        let entered = Rc::new(Cell::new(false));
        let observed = Rc::new(Cell::new(0));

        let error = windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "failed-frame-carrier-root",
                LoweringFrameCarrierComponent {
                    entered: Rc::clone(&entered),
                    observed: Rc::clone(&observed),
                    emit: false,
                },
            )
            .unwrap_err();

        assert!(matches!(error, AuthoringError::MissingElementOutput { .. }));
        assert!(entered.get());
        assert_eq!(observed.get(), 1);
        assert_eq!(app.census().count(origin, CodeCarrierKind::FrameLocal), 0);
        assert!(windows.current_snapshot(&app, window).unwrap().is_none());
        windows.shutdown(&mut app).unwrap();
        app.close_window_scope(window_scope).unwrap();
    }

    #[test]
    fn early_root_drop_panic_keeps_the_outer_frame_scope_counted() {
        let (mut app, window, mut windows, bounds) = interaction_publication_setup();
        let drops = Rc::new(Cell::new(0));
        windows.shutdown(&mut app).unwrap();

        let panic = catch_unwind(AssertUnwindSafe(|| {
            let _ = windows.publish_window(
                &mut app,
                window,
                bounds,
                "early-root-drop-panic",
                EarlyRootDropPanic {
                    drops: Rc::clone(&drops),
                },
            );
        }));

        assert!(panic.is_err());
        assert_eq!(drops.get(), 1);
        assert_eq!(
            app.census()
                .count(app.origin(), CodeCarrierKind::FrameLocal),
            1
        );
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::UiPlacementWorkFailed)
        );
    }

    #[test]
    fn candidate_panic_leaves_current_focus_and_head_unchanged() {
        let (mut app, window, mut windows, bounds) = interaction_publication_setup();
        windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "interaction-root",
                structural_pressable_root(true, true),
            )
            .unwrap();
        focus_current_pressable(&mut windows, &app, window);
        let before_snapshot = windows.current_snapshot(&app, window).unwrap().unwrap();
        let before_focus = current_focus_record(&windows, &app, window);
        let window_scope = app.window_scope_for_platform_window(window).unwrap();

        let panic = catch_unwind(AssertUnwindSafe(|| {
            let _ = windows.publish_window(
                &mut app,
                window,
                bounds,
                "interaction-root",
                PanickingInteractionRoot,
            );
        }));

        assert!(panic.is_err());
        assert_eq!(
            app.census()
                .count(app.origin(), CodeCarrierKind::FrameLocal),
            1
        );
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::UiPlacementWorkFailed)
        );
        let publication = before_snapshot.publication_id();
        assert_eq!(
            app.window_publication_head(window_scope).unwrap(),
            Some(publication)
        );
        let product = windows
            .publications
            .get(&publication)
            .expect("the old current product remains installed after candidate panic");
        let children = product.candidate.tree.children(product.root);
        let after_snapshot = super::WindowUiSnapshot {
            publication: product.id,
            root: product.root,
            child_elements: children
                .iter()
                .map(|node| product.candidate.tree.debug_node_element(*node))
                .collect(),
            children,
        };
        let after_focus = product
            .candidate
            .tree
            .focus()
            .and_then(|node| product.candidate.tree.node_element_record(node));
        assert_eq!(after_snapshot, before_snapshot);
        assert_eq!(after_focus, before_focus);
        drop(windows);
        assert_eq!(
            app.census()
                .count(app.origin(), CodeCarrierKind::FrameLocal),
            1
        );
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::UiPlacementWorkFailed)
        );
    }

    #[test]
    fn current_head_layout_panic_fences_runtime_and_resumes_primary_payload() {
        let mut app = Application::new();
        let window = AppWindowId::default();
        let scope = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_5004),
                "current-head layout panic",
                None,
            )
            .unwrap();
        app.bind_platform_window(window, scope).unwrap();
        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(320.0), Px(180.0)),
        );
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        let publication = windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "layout-panic-root",
                TextProps::new("current product"),
            )
            .unwrap();
        let mut services = LayoutPanicServices;

        let panic = catch_unwind(AssertUnwindSafe(|| {
            let _ = windows.layout_window(&mut app, window, &mut services, bounds, 1.0);
        }))
        .expect_err("the current-head boundary must resume the primary panic");
        assert!(panic.downcast_ref::<LayoutPanicMarker>().is_some());
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::UiWindowExecutionPanicked {
                window: scope,
                publication,
                phase: UiWindowExecutionPhase::Layout,
            })
        );

        let error = windows
            .layout_window(&mut app, window, &mut services, bounds, 1.0)
            .unwrap_err();
        assert!(is_layout_restart_pending(error));
        assert!(is_layout_restart_pending(
            windows.current_snapshot(&app, window).unwrap_err()
        ));
        assert!(is_layout_restart_pending(
            windows
                .publish_window(
                    &mut app,
                    window,
                    bounds,
                    "rejected-after-layout-panic",
                    TextProps::new("rejected"),
                )
                .unwrap_err()
        ));
        assert!(is_layout_restart_pending(
            windows.close_window(&mut app, window).unwrap_err()
        ));

        let status = windows.shutdown(&mut app).unwrap();
        assert_eq!(status.closed_windows(), 1);
        assert_eq!(status.retired_publications(), 1);
    }

    #[test]
    fn current_head_paint_uses_only_the_published_product_after_replacement() {
        let mut app = Application::new();
        let window = AppWindowId::default();
        let scope = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_5018),
                "current-head paint replacement",
                None,
            )
            .unwrap();
        app.bind_platform_window(window, scope).unwrap();
        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(320.0), Px(180.0)),
        );
        let root = || ElementNode::new(ElementKind::Canvas(CanvasProps::default()));
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        windows
            .publish_window(&mut app, window, bounds, "paint-replacement-root", root())
            .unwrap();
        let old_calls = Rc::new(Cell::new(0));
        let new_calls = Rc::new(Cell::new(0));
        let hooks_kind = app.legacy_element_state_kind_id::<CanvasPaintHooks>();
        let old_element;
        {
            let product = windows.current_product_mut(&app, window).unwrap().unwrap();
            let node = product.candidate.tree.children_ref(product.root)[0];
            let element = product
                .candidate
                .tree
                .node_element(node)
                .expect("published canvas");
            old_element = element;
            let old_calls = old_calls.clone();
            product._element_state.with_state_mut(
                element,
                hooks_kind,
                CanvasPaintHooks::default,
                |hooks| {
                    hooks.on_paint = Some(Arc::new(move |_| {
                        old_calls.set(old_calls.get() + 1);
                    }));
                },
            );
        }
        let mut services = LayoutPanicServices;
        let layout_bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(480.0), Px(240.0)),
        );
        windows
            .layout_window(&mut app, window, &mut services, layout_bounds, 1.0)
            .unwrap();
        assert_eq!(
            windows
                .current_product(&app, window)
                .unwrap()
                .unwrap()
                .bounds,
            layout_bounds
        );
        let mut scene = Scene::default();
        app.with_global_mut_untracked(ElementRuntime::new, |_legacy, app| {
            windows
                .paint_window(app, window, &mut services, layout_bounds, &mut scene, 1.0)
                .unwrap();
        });
        assert_eq!(old_calls.get(), 1);

        windows
            .publish_window(&mut app, window, bounds, "paint-replacement-root", root())
            .unwrap();
        {
            let product = windows.current_product_mut(&app, window).unwrap().unwrap();
            let node = product.candidate.tree.children_ref(product.root)[0];
            let element = product
                .candidate
                .tree
                .node_element(node)
                .expect("replacement canvas");
            assert_eq!(element, old_element);
            let new_calls = new_calls.clone();
            product._element_state.with_state_mut(
                element,
                hooks_kind,
                CanvasPaintHooks::default,
                |hooks| {
                    hooks.on_paint = Some(Arc::new(move |_| {
                        new_calls.set(new_calls.get() + 1);
                    }));
                },
            );
        }
        windows
            .layout_window(&mut app, window, &mut services, bounds, 1.0)
            .unwrap();
        let mut scene = Scene::default();
        app.with_global_mut_untracked(ElementRuntime::new, |_legacy, app| {
            windows
                .paint_window(app, window, &mut services, bounds, &mut scene, 1.0)
                .unwrap();
        });
        assert_eq!(old_calls.get(), 1);
        assert_eq!(new_calls.get(), 1);

        windows.close_window(&mut app, window).unwrap();
    }

    #[test]
    fn current_head_stateless_typed_outcome_uses_published_product_and_root_effect_queue() {
        let mut app = Application::new();
        let window = AppWindowId::default();
        let scope = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_501a),
                "current-head stateless action state",
                None,
            )
            .unwrap();
        app.bind_platform_window(window, scope).unwrap();
        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(320.0), Px(180.0)),
        );
        let calls = Rc::new(Cell::new(0));
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "stateless-action-state-root",
                PublishedActionStateButton {
                    calls: calls.clone(),
                },
            )
            .unwrap();
        let element = windows
            .current_snapshot(&app, window)
            .unwrap()
            .unwrap()
            .child_elements()[0]
            .expect("published Pressable element");
        let mut services = LayoutPanicServices;
        let position = Point::new(Px(24.0), Px(24.0));

        app.with_global_mut_untracked(ElementRuntime::new, |_legacy, app| {
            windows
                .layout_window(app, window, &mut services, bounds, 1.0)
                .unwrap();
            windows
                .dispatch_window_event(
                    app,
                    window,
                    &mut services,
                    &fret_core::Event::Pointer(PointerEvent::Down {
                        position,
                        button: MouseButton::Left,
                        modifiers: Default::default(),
                        click_count: 1,
                        pointer_id: PointerId(1),
                        pointer_type: PointerType::Mouse,
                    }),
                )
                .unwrap();
            windows
                .dispatch_window_event(
                    app,
                    window,
                    &mut services,
                    &fret_core::Event::Pointer(PointerEvent::Up {
                        position,
                        button: MouseButton::Left,
                        modifiers: Default::default(),
                        is_click: true,
                        click_count: 1,
                        pointer_id: PointerId(1),
                        pointer_type: PointerType::Mouse,
                    }),
                )
                .unwrap();
        });

        assert_eq!(calls.get(), 1);
        assert!(app.flush_effects().into_iter().any(|effect| {
            matches!(
                effect,
                Effect::Command {
                    window: Some(effect_window),
                    command,
                } if effect_window == window
                    && command.as_str() == "tests.current-head-stateless-outcome"
            )
        }));
        let product = windows.current_product_mut(&app, window).unwrap().unwrap();
        let focused = product
            .candidate
            .tree
            .focus()
            .expect("the typed focus-self request must be applied");
        assert_eq!(
            product
                .candidate
                .frame
                .instances
                .get(focused)
                .unwrap()
                .element,
            element
        );

        windows.close_window(&mut app, window).unwrap();
    }

    #[test]
    fn drain_failure_preserves_command_prefix_and_exact_first_fault() {
        let (mut app, window, mut windows, bounds) = interaction_publication_setup();
        let window_scope = app.window_scope_for_platform_window(window).unwrap();
        let publication = windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "typed-outcome-drain-failure-root",
                DrainFailureButton,
            )
            .unwrap();
        let element = windows
            .current_snapshot(&app, window)
            .unwrap()
            .unwrap()
            .child_elements()[0]
            .expect("published Pressable element");
        let applied_prefix = Rc::new(RefCell::new(Vec::new()));

        let applied_prefix_for_probe = Rc::clone(&applied_prefix);
        let (error, requested_focus_target) = windows
            .with_current_product_phase(
                &mut app,
                window,
                UiWindowExecutionPhase::Dispatch,
                |tree, app, phase| {
                    let node = phase
                        .current_published_node_for_element(window, element)
                        .expect("the current frame must contain the Pressable");
                    let binding = tree
                        .activation_handler_for_node(node)
                        .expect("the Pressable must retain its activation binding");
                    let mut requested_focus_target = None;
                    let error = binding
                        .invoke_activate_in_phase_with_test_drain_probe(
                            app,
                            phase.reborrow(),
                            window,
                            element,
                            ActivateReason::Pointer,
                            ActivateOutcome::none(),
                            &mut requested_focus_target,
                            move |app| {
                                applied_prefix_for_probe
                                    .borrow_mut()
                                    .extend(app.flush_effects());
                                Err(())
                            },
                        )
                        .unwrap_err();
                    (error, requested_focus_target)
                },
            )
            .unwrap()
            .unwrap();

        assert!(matches!(
            error,
            AuthoringError::ActionRequestDrainRestartRequired {
                publication: failed_publication,
                target,
                ..
            } if failed_publication == publication && target == element
        ));
        assert_eq!(
            requested_focus_target, None,
            "later focus work must remain unapplied after the command prefix fails",
        );
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::UiActionRequestDrainFailed {
                window: window_scope,
                publication,
            })
        );

        let command = CommandId::from("tests.typed-outcome-drain-prefix");
        let emitted_commands = applied_prefix
            .borrow()
            .iter()
            .filter(|effect| {
                matches!(
                    effect,
                    Effect::Command {
                        window: Some(effect_window),
                        command: effect_command,
                    } if *effect_window == window && effect_command == &command
                )
            })
            .count();
        assert_eq!(
            emitted_commands, 1,
            "the accepted command prefix remains applied after drain failure",
        );
        let source = app.with_global_mut(
            fret_runtime::WindowPendingCommandDispatchSourceService::default,
            |service, app| service.consume(window, app.tick_id(), &command),
        );
        let source = source.expect("the applied command prefix must retain exact provenance");
        assert_eq!(source.kind, CommandDispatchSourceKindV1::Pointer);
        assert_eq!(source.element, Some(element.0));

        let status = windows.shutdown(&mut app).unwrap();
        assert_eq!(status.closed_windows(), 1);
        assert_eq!(status.retired_publications(), 1);
    }

    #[test]
    fn recovery_grade_action_failure_is_not_reported_as_an_author_failure() {
        let (mut app, window, mut windows, bounds) = interaction_publication_setup();
        install_action_failure_probe(&mut app);
        let expected_error = poison_action_failure_probe(&mut app);
        let window_scope = app.window_scope_for_platform_window(window).unwrap();
        let calls = Rc::new(Cell::new(0));
        let publication = windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "runtime-action-failure-root",
                RuntimeFailureButton {
                    calls: Rc::clone(&calls),
                },
            )
            .unwrap();
        let mut services = LayoutPanicServices;
        windows
            .layout_window(&mut app, window, &mut services, bounds, 1.0)
            .unwrap();
        let position = Point::new(Px(24.0), Px(24.0));
        windows
            .dispatch_window_event(
                &mut app,
                window,
                &mut services,
                &fret_core::Event::Pointer(PointerEvent::Down {
                    position,
                    button: MouseButton::Left,
                    modifiers: Default::default(),
                    click_count: 1,
                    pointer_id: PointerId(1),
                    pointer_type: PointerType::Mouse,
                }),
            )
            .unwrap();
        let error = windows
            .dispatch_window_event(
                &mut app,
                window,
                &mut services,
                &fret_core::Event::Pointer(PointerEvent::Up {
                    position,
                    button: MouseButton::Left,
                    modifiers: Default::default(),
                    is_click: true,
                    click_count: 1,
                    pointer_id: PointerId(1),
                    pointer_type: PointerType::Mouse,
                }),
            )
            .unwrap_err();

        assert_eq!(calls.get(), 1);
        assert!(matches!(
            error,
            AuthoringError::ActionResourceRuntimeRestartRequired {
                publication: failed_publication,
                error,
                ..
            } if failed_publication == publication && error == expected_error
        ));
        assert!(matches!(
            expected_error,
            fret_runtime::resource::ResourceError::Owner(OwnerError::Poisoned { .. })
                | fret_runtime::resource::ResourceError::PoisonedSlot { .. }
        ));
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::UiActionRuntimeFailed {
                window: window_scope,
                publication,
            })
        );
        assert!(!app.flush_effects().into_iter().any(|effect| {
            matches!(
                effect,
                Effect::Command { command, .. }
                    if command.as_str() == "tests.must-not-escape-runtime-failure"
            )
        }));

        let status = windows.shutdown(&mut app).unwrap();
        assert_eq!(status.closed_windows(), 1);
        assert_eq!(status.retired_publications(), 1);
    }

    #[test]
    fn stateless_runtime_failure_wins_before_a_later_callback_panic() {
        let (mut app, window, mut windows, bounds) = interaction_publication_setup();
        install_action_failure_probe(&mut app);
        let _expected_error = poison_action_failure_probe(&mut app);
        let window_scope = app.window_scope_for_platform_window(window).unwrap();
        let calls = Rc::new(Cell::new(0));
        let publication = windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "runtime-failure-then-panic-root",
                RuntimeFailureThenPanicButton {
                    calls: Rc::clone(&calls),
                },
            )
            .unwrap();
        let mut services = LayoutPanicServices;
        windows
            .layout_window(&mut app, window, &mut services, bounds, 1.0)
            .unwrap();
        let position = Point::new(Px(24.0), Px(24.0));
        windows
            .dispatch_window_event(
                &mut app,
                window,
                &mut services,
                &fret_core::Event::Pointer(PointerEvent::Down {
                    position,
                    button: MouseButton::Left,
                    modifiers: Default::default(),
                    click_count: 1,
                    pointer_id: PointerId(1),
                    pointer_type: PointerType::Mouse,
                }),
            )
            .unwrap();
        let panic = catch_unwind(AssertUnwindSafe(|| {
            let _ = windows.dispatch_window_event(
                &mut app,
                window,
                &mut services,
                &fret_core::Event::Pointer(PointerEvent::Up {
                    position,
                    button: MouseButton::Left,
                    modifiers: Default::default(),
                    is_click: true,
                    click_count: 1,
                    pointer_id: PointerId(1),
                    pointer_type: PointerType::Mouse,
                }),
            );
        }))
        .unwrap_err();

        assert!(panic.downcast_ref::<RuntimeFailurePanicMarker>().is_some());
        assert_eq!(calls.get(), 1);
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::UiActionRuntimeFailed {
                window: window_scope,
                publication,
            })
        );

        let status = windows.shutdown(&mut app).unwrap();
        assert_eq!(status.closed_windows(), 1);
        assert_eq!(status.retired_publications(), 1);
    }

    #[test]
    fn current_head_paint_panic_fences_runtime_and_resumes_primary_payload() {
        let mut app = Application::new();
        let window = AppWindowId::default();
        let scope = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_5019),
                "current-head paint panic",
                None,
            )
            .unwrap();
        app.bind_platform_window(window, scope).unwrap();
        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(320.0), Px(180.0)),
        );
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        let publication = windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "paint-panic-root",
                ElementNode::new(ElementKind::Canvas(CanvasProps::default())),
            )
            .unwrap();
        let hooks_kind = app.legacy_element_state_kind_id::<CanvasPaintHooks>();
        {
            let product = windows.current_product_mut(&app, window).unwrap().unwrap();
            let node = product.candidate.tree.children_ref(product.root)[0];
            let element = product
                .candidate
                .tree
                .node_element(node)
                .expect("published canvas");
            product._element_state.with_state_mut(
                element,
                hooks_kind,
                CanvasPaintHooks::default,
                |hooks| {
                    hooks.on_paint = Some(Arc::new(|_| panic_any(PaintPanicMarker)));
                },
            );
        }
        let mut services = LayoutPanicServices;
        windows
            .layout_window(&mut app, window, &mut services, bounds, 1.0)
            .unwrap();
        let mut scene = Scene::default();

        let panic = catch_unwind(AssertUnwindSafe(|| {
            let _ = windows.paint_window(&mut app, window, &mut services, bounds, &mut scene, 1.0);
        }))
        .expect_err("the current-head boundary must resume the primary panic");
        assert!(panic.downcast_ref::<PaintPanicMarker>().is_some());
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::UiWindowExecutionPanicked {
                window: scope,
                publication,
                phase: UiWindowExecutionPhase::Paint,
            })
        );

        assert!(is_paint_restart_pending(
            windows
                .paint_window(&mut app, window, &mut services, bounds, &mut scene, 1.0)
                .unwrap_err()
        ));
        assert!(is_paint_restart_pending(
            windows.current_snapshot(&app, window).unwrap_err()
        ));
        assert!(is_paint_restart_pending(
            windows
                .publish_window(
                    &mut app,
                    window,
                    bounds,
                    "rejected-after-paint-panic",
                    TextProps::new("rejected"),
                )
                .unwrap_err()
        ));
        assert!(is_paint_restart_pending(
            windows.close_window(&mut app, window).unwrap_err()
        ));

        let status = windows.shutdown(&mut app).unwrap();
        assert_eq!(status.closed_windows(), 1);
        assert_eq!(status.retired_publications(), 1);
    }

    #[test]
    fn current_head_primary_panic_wins_over_frame_carrier_cleanup_panic() {
        let mut app = Application::new();
        let window = AppWindowId::default();
        let scope = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_5022),
                "current-head first-fault reservation",
                None,
            )
            .unwrap();
        app.bind_platform_window(window, scope).unwrap();
        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(320.0), Px(180.0)),
        );
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        let publication = windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "current-head-first-fault-root",
                TextProps::new("current"),
            )
            .unwrap();
        let origin = app.origin();
        let drops = Rc::new(Cell::new(0));
        let carrier = app
            .bind_frame_carrier(
                origin,
                "current-head first-fault cleanup carrier",
                PhaseCarrierDropProbe(Rc::clone(&drops)),
            )
            .unwrap();

        let panic = catch_unwind(AssertUnwindSafe(|| {
            let _ = windows.with_current_product_phase(
                &mut app,
                window,
                UiWindowExecutionPhase::Paint,
                move |_tree, _app, _phase| -> () {
                    let _carrier = carrier;
                    panic_any(PaintPanicMarker);
                },
            );
        }))
        .expect_err("the current-head primary panic must escape");

        assert!(panic.is::<PaintPanicMarker>());
        assert_eq!(drops.get(), 1);
        assert_eq!(app.census().count(origin, CodeCarrierKind::FrameLocal), 1);
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::UiWindowExecutionPanicked {
                window: scope,
                publication,
                phase: UiWindowExecutionPhase::Paint,
            })
        );

        let status = windows.shutdown(&mut app).unwrap();
        assert_eq!(status.closed_windows(), 1);
        assert_eq!(status.retired_publications(), 1);
    }

    #[test]
    fn current_head_handler_primary_commits_before_captured_value_cleanup() {
        struct HandlerCallbackPanic;
        struct HandlerCaptureDropPanic;

        impl Drop for HandlerCaptureDropPanic {
            fn drop(&mut self) {
                panic!("current-head handler capture drop panic");
            }
        }

        const PROTOCOL: HandlerProtocolId =
            HandlerProtocolId::from_u128(0x3444_5023_0000_0000_0000_0000_0000_0001);

        let mut app = Application::new();
        let window = AppWindowId::default();
        let scope = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_5023),
                "current-head handler captured cleanup",
                None,
            )
            .unwrap();
        app.bind_platform_window(window, scope).unwrap();
        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(320.0), Px(180.0)),
        );
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        let publication = windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "current-head-handler-cleanup-root",
                TextProps::new("current"),
            )
            .unwrap();

        let entity = app.new_entity(()).unwrap();
        let origin = app.entity_origin(entity.id()).unwrap();
        let retained = Rc::new(RefCell::new(Some(entity.clone())));
        let retained_in_handler = Rc::clone(&retained);
        let route = HandlerRoute::new(HandlerCategory::Action, HandlerTarget::Application)
            .with_protocol(PROTOCOL);
        let capture = HandlerCaptureDropPanic;
        let handler = app
            .register_typed_handler::<(), ()>(origin, route, move |_, ()| {
                let _capture = &capture;
                drop(retained_in_handler.borrow_mut().take());
                panic_any(HandlerCallbackPanic);
            })
            .unwrap();
        drop(entity);

        let panic = catch_unwind(AssertUnwindSafe(|| {
            let _ = windows.with_current_product_phase(
                &mut app,
                window,
                UiWindowExecutionPhase::Dispatch,
                |_tree, app, _phase| {
                    let _ = app.invoke_typed_handler::<(), ()>(handler, route, ());
                },
            );
        }))
        .expect_err("the handler callback panic must escape the current-head boundary");

        assert!(panic.is::<HandlerCallbackPanic>());
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::UiWindowExecutionPanicked {
                window: scope,
                publication,
                phase: UiWindowExecutionPhase::Dispatch,
            })
        );
        assert_eq!(app.census().count(origin, CodeCarrierKind::CodeRegistry), 1);
        assert_eq!(
            app.census().count(origin, CodeCarrierKind::ActiveExecution),
            0
        );

        let status = windows.shutdown(&mut app).unwrap();
        assert_eq!(status.closed_windows(), 1);
        assert_eq!(status.retired_publications(), 1);
    }

    #[test]
    fn current_head_post_layout_snapshot_refinement_keeps_the_published_phase() {
        let mut app = Application::new();
        let window = AppWindowId::default();
        let scope = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_5005),
                "current-head snapshot refinement",
                None,
            )
            .unwrap();
        app.bind_platform_window(window, scope).unwrap();
        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(320.0), Px(180.0)),
        );
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "snapshot-refinement-root",
                ElementNode::new(ElementKind::Stack(StackProps::default())),
            )
            .unwrap();
        windows
            .current_product_mut(&app, window)
            .unwrap()
            .unwrap()
            .candidate
            .tree
            .request_post_layout_window_runtime_snapshot_refine();
        let mut services = LayoutPanicServices;

        app.with_global_mut_untracked(ElementRuntime::new, |_legacy, app| {
            windows
                .layout_window(app, window, &mut services, bounds, 1.0)
                .unwrap();
        });

        windows.close_window(&mut app, window).unwrap();
    }

    #[test]
    fn stale_published_typed_state_drop_panic_fences_window_execution() {
        let mut app = Application::new();
        let window = AppWindowId::default();
        let scope = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_5006),
                "published typed-state drop panic",
                None,
            )
            .unwrap();
        app.bind_platform_window(window, scope).unwrap();
        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(320.0), Px(180.0)),
        );
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        let publication = windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "typed-state-drop-root",
                ElementNode::new(ElementKind::Stack(StackProps::default())),
            )
            .unwrap();
        let drops = Rc::new(Cell::new(0));
        let kind = app.legacy_element_state_kind_id::<TypedStateDropProbe>();
        windows
            .current_product_mut(&app, window)
            .unwrap()
            .unwrap()
            ._element_state
            .with_state_mut(
                GlobalElementId(1),
                kind,
                || TypedStateDropProbe {
                    drops: drops.clone(),
                },
                |_| {},
            );
        let mut services = LayoutPanicServices;

        app.advance_frame();
        windows
            .layout_window(&mut app, window, &mut services, bounds, 1.0)
            .unwrap();
        app.advance_frame();
        let panic = catch_unwind(AssertUnwindSafe(|| {
            let _ = windows.layout_window(&mut app, window, &mut services, bounds, 1.0);
        }))
        .expect_err("stale typed-state destructor panic must fence published execution");

        assert!(panic.downcast_ref::<TypedStateDropPanicMarker>().is_some());
        assert_eq!(drops.get(), 1);
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::UiWindowExecutionPanicked {
                window: scope,
                publication,
                phase: UiWindowExecutionPhase::Layout,
            })
        );
        assert!(is_layout_restart_pending(
            windows
                .layout_window(&mut app, window, &mut services, bounds, 1.0)
                .unwrap_err()
        ));

        let status = windows.shutdown(&mut app).unwrap();
        assert_eq!(status.closed_windows(), 1);
        assert_eq!(status.retired_publications(), 1);
    }

    #[test]
    fn published_managed_surface_and_debug_virtual_list_do_not_reenter_legacy_state() {
        let mut app = Application::new();
        let window = AppWindowId::default();
        let scope = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_5007),
                "published layout state authority",
                None,
            )
            .unwrap();
        app.bind_platform_window(window, scope).unwrap();
        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(320.0), Px(180.0)),
        );
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "managed-surface-root",
                ManagedSurfaceProps::default(),
            )
            .unwrap();
        let layout_calls = Rc::new(Cell::new(0));
        let hooks_kind = app.legacy_element_state_kind_id::<ManagedSurfaceHooks>();
        {
            let product = windows.current_product_mut(&app, window).unwrap().unwrap();
            let managed_surface = product.candidate.tree.children_ref(product.root)[0];
            let element = product
                .candidate
                .tree
                .node_element(managed_surface)
                .expect("managed surface root element");
            let layout_calls = layout_calls.clone();
            product._element_state.with_state_mut(
                element,
                hooks_kind,
                ManagedSurfaceHooks::default,
                |hooks| {
                    hooks.on_layout = Some(Arc::new(move |_| {
                        layout_calls.set(layout_calls.get() + 1);
                    }));
                },
            );
        }
        let mut services = LayoutPanicServices;

        app.with_global_mut_untracked(ElementRuntime::new, |_legacy, app| {
            windows
                .layout_window(app, window, &mut services, bounds, 1.0)
                .unwrap();
        });
        assert_eq!(layout_calls.get(), 1);

        let list_layout = LayoutStyle {
            size: SizeStyle {
                width: Length::Px(Px(160.0)),
                height: Length::Px(Px(80.0)),
                ..Default::default()
            },
            ..Default::default()
        };
        windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "debug-virtual-list-root",
                ElementNode::new(ElementKind::VirtualList(VirtualListProps {
                    layout: list_layout,
                    axis: fret_core::Axis::Vertical,
                    len: 0,
                    items_revision: 0,
                    estimate_row_height: Px(20.0),
                    measure_mode: VirtualListMeasureMode::Fixed,
                    key_cache: VirtualListKeyCacheMode::VisibleOnly,
                    overscan: 0,
                    effective_overscan: 0,
                    keep_alive: 0,
                    scroll_margin: Px(0.0),
                    gap: Px(0.0),
                    scroll_handle: VirtualListScrollHandle::new(),
                    visible_items: Vec::new(),
                })),
            )
            .unwrap();
        windows
            .current_product_mut(&app, window)
            .unwrap()
            .unwrap()
            .candidate
            .tree
            .set_debug_enabled(true);

        app.with_global_mut_untracked(ElementRuntime::new, |_legacy, app| {
            windows
                .layout_window(app, window, &mut services, bounds, 1.0)
                .unwrap();
        });

        windows.close_window(&mut app, window).unwrap();
    }

    #[test]
    fn current_head_platform_text_input_uses_only_the_published_product_state() {
        let mut app = Application::new();
        let window = AppWindowId::default();
        let scope = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_5012),
                "published platform text input state authority",
                None,
            )
            .unwrap();
        app.bind_platform_window(window, scope).unwrap();
        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(320.0), Px(180.0)),
        );
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        let root = || {
            ElementNode::new(ElementKind::TextInputRegion(TextInputRegionProps {
                a11y_value: Some(Arc::from("published")),
                a11y_text_selection: Some((0, 0)),
                ..TextInputRegionProps::default()
            }))
        };
        windows
            .publish_window(&mut app, window, bounds, "platform-text-input-root", root())
            .unwrap();

        let query_calls = Rc::new(Cell::new(0));
        let replace_calls = Rc::new(Cell::new(0));
        let replace_and_mark_calls = Rc::new(Cell::new(0));
        let hooks_kind = app.legacy_element_state_kind_id::<TextInputRegionActionHooks>();
        let first_element;
        {
            let product = windows.current_product_mut(&app, window).unwrap().unwrap();
            let node = product.candidate.tree.children_ref(product.root)[0];
            let element = product
                .candidate
                .tree
                .node_element(node)
                .expect("published text input element");
            first_element = element;
            product.candidate.tree.set_focus(Some(node));
            product._element_state.with_state_mut(
                element,
                hooks_kind,
                TextInputRegionActionHooks::default,
                |hooks| {
                    let query_calls = query_calls.clone();
                    hooks.on_platform_text_input_query = Some(Arc::new(move |_cx, _query| {
                        query_calls.set(query_calls.get() + 1);
                        Some(PlatformTextInputQueryResult::Index(Some(7)))
                    }));
                    let replace_calls = replace_calls.clone();
                    hooks.on_platform_text_input_replace_text_in_range_utf16 =
                        Some(Arc::new(move |_cx, _range, _text| {
                            replace_calls.set(replace_calls.get() + 1);
                            true
                        }));
                    let replace_and_mark_calls = replace_and_mark_calls.clone();
                    hooks.on_platform_text_input_replace_and_mark_text_in_range_utf16 =
                        Some(Arc::new(move |_cx, _range, _text, _marked, _selected| {
                            replace_and_mark_calls.set(replace_and_mark_calls.get() + 1);
                            true
                        }));
                },
            );
        }
        let mut services = LayoutPanicServices;
        let query = PlatformTextInputQuery::CharacterIndexForPoint {
            point: Point::new(Px(4.0), Px(8.0)),
        };
        let range = Utf16Range::new(0, 0);

        app.with_global_mut_untracked(ElementRuntime::new, |_legacy, app| {
            assert_eq!(
                windows
                    .query_window_platform_text_input(app, window, &mut services, 1.0, &query)
                    .unwrap(),
                Some(PlatformTextInputQueryResult::Index(Some(7)))
            );
            assert_eq!(
                windows
                    .replace_window_platform_text_input(
                        app,
                        window,
                        &mut services,
                        1.0,
                        range,
                        "x",
                    )
                    .unwrap(),
                Some(true)
            );
            assert_eq!(
                windows
                    .replace_and_mark_window_platform_text_input(
                        app,
                        window,
                        &mut services,
                        1.0,
                        range,
                        "y",
                        Some(range),
                        Some(range),
                    )
                    .unwrap(),
                Some(true)
            );
        });
        assert_eq!(query_calls.get(), 1);
        assert_eq!(replace_calls.get(), 1);
        assert_eq!(replace_and_mark_calls.get(), 1);

        windows
            .publish_window(&mut app, window, bounds, "platform-text-input-root", root())
            .unwrap();
        {
            let product = windows.current_product_mut(&app, window).unwrap().unwrap();
            let node = product.candidate.tree.children_ref(product.root)[0];
            let element = product
                .candidate
                .tree
                .node_element(node)
                .expect("replacement text input element");
            assert_eq!(element, first_element);
            product.candidate.tree.set_focus(Some(node));
        }
        app.with_global_mut_untracked(ElementRuntime::new, |_legacy, app| {
            assert_eq!(
                windows
                    .query_window_platform_text_input(app, window, &mut services, 1.0, &query)
                    .unwrap(),
                Some(PlatformTextInputQueryResult::Index(None))
            );
        });
        assert_eq!(query_calls.get(), 1);

        windows.close_window(&mut app, window).unwrap();
    }

    #[test]
    fn current_head_bound_platform_text_input_syncs_and_rejects_stale_model() {
        let mut app = Application::new();
        let window = AppWindowId::default();
        let scope = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_5015),
                "published bound platform text input model",
                None,
            )
            .unwrap();
        app.bind_platform_window(window, scope).unwrap();
        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(320.0), Px(180.0)),
        );
        let model = app.models_mut().insert(String::from("initial"));
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "bound-platform-text-input-root",
                ElementNode::new(ElementKind::TextInput(TextInputProps::new(model.id()))),
            )
            .unwrap();
        {
            let product = windows.current_product_mut(&app, window).unwrap().unwrap();
            let node = product.candidate.tree.children_ref(product.root)[0];
            product.candidate.tree.set_focus(Some(node));
        }

        let mut services = LayoutPanicServices;
        let query = PlatformTextInputQuery::TextForRange {
            range: Utf16Range::new(0, u32::MAX),
        };
        app.with_global_mut_untracked(ElementRuntime::new, |_legacy, app| {
            assert_eq!(
                windows
                    .query_window_platform_text_input(app, window, &mut services, 1.0, &query)
                    .unwrap(),
                Some(PlatformTextInputQueryResult::Text(Some(String::from(
                    "initial"
                ))))
            );
        });

        model
            .update(&mut app, |value, _cx| *value = String::from("updated"))
            .unwrap();
        app.with_global_mut_untracked(ElementRuntime::new, |_legacy, app| {
            assert_eq!(
                windows
                    .query_window_platform_text_input(app, window, &mut services, 1.0, &query)
                    .unwrap(),
                Some(PlatformTextInputQueryResult::Text(Some(String::from(
                    "updated"
                ))))
            );
        });

        drop(model);
        app.with_global_mut_untracked(ElementRuntime::new, |_legacy, app| {
            assert_eq!(
                windows
                    .query_window_platform_text_input(app, window, &mut services, 1.0, &query)
                    .unwrap(),
                Some(PlatformTextInputQueryResult::Text(None))
            );
            assert_eq!(
                windows
                    .replace_window_platform_text_input(
                        app,
                        window,
                        &mut services,
                        1.0,
                        Utf16Range::new(0, 0),
                        "ignored",
                    )
                    .unwrap(),
                Some(false)
            );
        });

        windows.close_window(&mut app, window).unwrap();
    }

    #[test]
    fn current_head_platform_text_input_panic_fences_runtime_and_resumes_primary_payload() {
        let mut app = Application::new();
        let window = AppWindowId::default();
        let scope = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_5013),
                "current-head platform text input panic",
                None,
            )
            .unwrap();
        app.bind_platform_window(window, scope).unwrap();
        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(320.0), Px(180.0)),
        );
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        let publication = windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "platform-text-input-panic-root",
                ElementNode::new(ElementKind::TextInputRegion(TextInputRegionProps {
                    a11y_value: Some(Arc::from("published")),
                    a11y_text_selection: Some((0, 0)),
                    ..TextInputRegionProps::default()
                })),
            )
            .unwrap();
        let hooks_kind = app.legacy_element_state_kind_id::<TextInputRegionActionHooks>();
        {
            let product = windows.current_product_mut(&app, window).unwrap().unwrap();
            let node = product.candidate.tree.children_ref(product.root)[0];
            let element = product
                .candidate
                .tree
                .node_element(node)
                .expect("published text input element");
            product.candidate.tree.set_focus(Some(node));
            product._element_state.with_state_mut(
                element,
                hooks_kind,
                TextInputRegionActionHooks::default,
                |hooks| {
                    hooks.on_platform_text_input_query = Some(Arc::new(move |_cx, _query| {
                        panic_any(PlatformTextInputPanicMarker)
                    }));
                },
            );
        }
        let mut services = LayoutPanicServices;
        let query = PlatformTextInputQuery::CharacterIndexForPoint {
            point: Point::new(Px(4.0), Px(8.0)),
        };

        let panic = catch_unwind(AssertUnwindSafe(|| {
            let _ = windows.query_window_platform_text_input(
                &mut app,
                window,
                &mut services,
                1.0,
                &query,
            );
        }))
        .expect_err("the current-head boundary must resume the primary panic");
        assert!(
            panic
                .downcast_ref::<PlatformTextInputPanicMarker>()
                .is_some()
        );
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::UiWindowExecutionPanicked {
                window: scope,
                publication,
                phase: UiWindowExecutionPhase::PlatformTextInput,
            })
        );
        assert!(is_platform_text_input_restart_pending(
            windows
                .query_window_platform_text_input(&mut app, window, &mut services, 1.0, &query,)
                .unwrap_err()
        ));

        let status = windows.shutdown(&mut app).unwrap();
        assert_eq!(status.closed_windows(), 1);
        assert_eq!(status.retired_publications(), 1);
    }

    #[test]
    fn sequential_field_drop_isolation_continues_after_a_panic() {
        let drops = Rc::new(RefCell::new(Vec::new()));
        let mut panicked = false;

        for (label, field_panics) in [("tree", true), ("frame", false), ("state", false)] {
            drop_ui_publication_field(
                FieldDropProbe {
                    label,
                    drops: drops.clone(),
                    panics: field_panics,
                },
                &mut panicked,
            );
        }

        assert!(panicked);
        assert_eq!(*drops.borrow(), ["tree", "frame", "state"]);
    }

    #[test]
    fn isolated_candidate_cleanup_panic_keeps_outer_attempt_counted() {
        let drops = Rc::new(RefCell::new(Vec::new()));
        let activations = Rc::new(Cell::new(0));
        let mut app = Application::new();
        let authority = app.acquire_window_ui_authority().unwrap();
        let platform_window = AppWindowId::default();
        let window = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_5020),
                "isolated candidate cleanup panic",
                None,
            )
            .unwrap();
        app.bind_platform_window(platform_window, window).unwrap();
        let entity = app
            .new_entity(InactiveSiblingProbeView {
                activations: Rc::clone(&activations),
                drops: Rc::clone(&drops),
            })
            .unwrap();
        let mut frame_scope = app.begin_window_publication_frame_scope();
        let draft = app.begin_window_publication(&authority, window).unwrap();
        app.bind_window_publication_frame_scope(&authority, &draft, &mut frame_scope)
            .unwrap();
        let publication = draft.id();
        let cleanup_guard = draft
            .sibling_cleanup_guard_from_publication_frame(&mut frame_scope)
            .unwrap();
        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(320.0), Px(180.0)),
        );
        let mut build = super::build_detached_window_ui(
            &mut app,
            &draft,
            platform_window,
            window,
            bounds,
            "isolated-candidate-cleanup-root",
            cleanup_guard,
            entity.clone(),
            &HashMap::new(),
            &HashMap::new(),
        )
        .unwrap();
        let state_kind = app.legacy_element_state_kind_id::<FieldDropProbe>();
        build.product_mut().element_state.with_state_mut(
            GlobalElementId(0x3444_5020),
            state_kind,
            || FieldDropProbe {
                label: "isolated-ui",
                drops: Rc::clone(&drops),
                panics: true,
            },
            |_| {},
        );

        drop(build);
        drop(draft);
        let error = frame_scope
            .finish()
            .expect_err("isolated sibling cleanup failure must fence the outer attempt");

        assert!(matches!(
            error,
            RuntimeEntryError::RestartPending {
                reason: RuntimeRestartReason::UiPublicationRetirementFailed {
                    window: failed_window,
                    publication: failed_publication,
                },
            } if failed_window == window && failed_publication == publication
        ));
        assert_eq!(
            app.census()
                .count(app.origin(), CodeCarrierKind::FrameLocal),
            1
        );
        assert!(drops.borrow().contains(&"isolated-ui"));
        assert_eq!(activations.get(), 0);
        drop(entity);
    }

    #[test]
    fn primary_candidate_unwind_wins_over_isolated_cleanup_panic() {
        struct PrimaryCandidateUnwind;

        let drops = Rc::new(RefCell::new(Vec::new()));
        let mut app = Application::new();
        let authority = app.acquire_window_ui_authority().unwrap();
        let platform_window = AppWindowId::default();
        let window = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_5021),
                "primary candidate unwind",
                None,
            )
            .unwrap();
        app.bind_platform_window(platform_window, window).unwrap();
        let origin = app.origin();
        let mut frame_scope = app.begin_window_publication_frame_scope();
        let draft = app.begin_window_publication(&authority, window).unwrap();
        app.bind_window_publication_frame_scope(&authority, &draft, &mut frame_scope)
            .unwrap();
        let cleanup_guard = draft
            .sibling_cleanup_guard_from_publication_frame(&mut frame_scope)
            .unwrap();
        let mut build = DetachedWindowUiBuild::new(cleanup_guard, app.frame_id());
        let state_kind = app.legacy_element_state_kind_id::<FieldDropProbe>();
        build.element_state_mut().with_state_mut(
            GlobalElementId(0x3444_5021),
            state_kind,
            || FieldDropProbe {
                label: "secondary-cleanup",
                drops: Rc::clone(&drops),
                panics: true,
            },
            |_| {},
        );

        let panic = catch_unwind(AssertUnwindSafe(|| {
            let _build = build;
            panic_any(PrimaryCandidateUnwind);
        }))
        .expect_err("the primary candidate marker must unwind");
        frame_scope.fail_closed();

        assert!(panic.is::<PrimaryCandidateUnwind>());
        assert!(drops.borrow().contains(&"secondary-cleanup"));
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::UiPlacementWorkFailed)
        );
        assert_eq!(app.census().count(origin, CodeCarrierKind::FrameLocal), 1);
        drop(draft);
    }

    #[test]
    fn handler_seal_failure_destroys_sibling_ui_before_runtime_candidate() {
        let drops = Rc::new(RefCell::new(Vec::new()));
        let mut app = Application::new();
        let authority = app.acquire_window_ui_authority().unwrap();
        let window = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_5012),
                "prepared sibling cleanup order",
                None,
            )
            .unwrap();
        let entity = app.new_entity(ListenerTarget::default()).unwrap();
        let mut frame_scope = app.begin_window_publication_frame_scope();
        let draft = app.begin_window_publication(&authority, window).unwrap();
        app.bind_window_publication_frame_scope(&authority, &draft, &mut frame_scope)
            .unwrap();
        let publication = draft.id();
        let cleanup_guard = draft
            .sibling_cleanup_guard_from_publication_frame(&mut frame_scope)
            .unwrap();
        let mut build = DetachedWindowUiBuild::new(cleanup_guard, app.frame_id());
        let state_kind = app.legacy_element_state_kind_id::<FieldDropProbe>();
        build.element_state_mut().with_state_mut(
            GlobalElementId(1),
            state_kind,
            || FieldDropProbe {
                label: "ui",
                drops: Rc::clone(&drops),
                panics: true,
            },
            |_| {},
        );
        build.finish_product(
            publication,
            AppWindowId::default(),
            window,
            Rect::default(),
            Arc::from("prepared-sibling-cleanup-root"),
            NodeId::default(),
            HashMap::new(),
            InteractionTargetCatalog::default(),
            Vec::new(),
        );

        let placement = app.create_view_placement(&draft, entity.id()).unwrap();
        let attempt = app.begin_view_render(&draft, placement).unwrap();
        let handler_drop = FieldDropProbe {
            label: "runtime-handler",
            drops: Rc::clone(&drops),
            panics: false,
        };
        let listener = Listener::new(attempt.listener(
            move |_target: &mut ListenerTarget, _reason: ActivateReason, _cx| {
                let _ = &handler_drop;
                Ok(ActivateOutcome::none())
            },
        ));
        build.install_runtime_parts(
            vec![attempt.seal()],
            vec![listener.bind_activate()],
            Vec::new(),
            Vec::new(),
        );
        let (attempts, pending_handlers, pending_subscriptions, advertisements) =
            build.take_runtime_parts();
        assert!(advertisements.is_empty());
        let runtime = app
            .prepare_window_publication_with_handlers_and_subscriptions(
                &authority,
                draft,
                attempts,
                pending_handlers,
                pending_subscriptions,
            )
            .unwrap();
        let mut prepared = PreparedDetachedWindowUiBuild::new(build, runtime);

        let error = {
            let (build, runtime) = prepared.split_mut();
            build
                .product_mut()
                .candidate
                .tree
                .seal_handler_bindings(Vec::new(), runtime.handler_bindings())
                .unwrap_err()
        };
        assert!(matches!(error, AuthoringError::HandlerBindingMismatch));

        let cleanup = catch_unwind(AssertUnwindSafe(|| drop(prepared)));
        let _ = frame_scope.finish();

        assert!(cleanup.is_ok());
        assert_eq!(drops.borrow().as_slice(), ["ui", "runtime-handler"]);
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::UiPublicationRetirementFailed {
                window,
                publication,
            })
        );
        drop(entity);
    }

    #[test]
    fn prepare_failure_destroys_view_sibling_before_pending_handler_and_subscription() {
        let drops = Rc::new(RefCell::new(Vec::new()));
        let activations = Rc::new(Cell::new(0));
        let mut app = Application::new();
        let authority = app.acquire_window_ui_authority().unwrap();
        let platform_window = AppWindowId::default();
        let window = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_501c),
                "prepare failure sibling order",
                None,
            )
            .unwrap();
        app.bind_platform_window(platform_window, window).unwrap();
        let entity = app
            .new_entity(InactiveSiblingProbeView {
                activations: Rc::clone(&activations),
                drops: Rc::clone(&drops),
            })
            .unwrap();
        let mut frame_scope = app.begin_window_publication_frame_scope();
        let draft = app.begin_window_publication(&authority, window).unwrap();
        app.bind_window_publication_frame_scope(&authority, &draft, &mut frame_scope)
            .unwrap();
        let publication = draft.id();
        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(320.0), Px(180.0)),
        );
        let mut build = super::build_detached_window_ui(
            &mut app,
            &draft,
            platform_window,
            window,
            bounds,
            "prepare-failure-sibling-root",
            draft
                .sibling_cleanup_guard_from_publication_frame(&mut frame_scope)
                .unwrap(),
            entity.clone(),
            &HashMap::new(),
            &HashMap::new(),
        )
        .unwrap();
        let state_kind = app.legacy_element_state_kind_id::<FieldDropProbe>();
        build.product_mut().element_state.with_state_mut(
            GlobalElementId(0x3444_501c),
            state_kind,
            || FieldDropProbe {
                label: "ui",
                drops: Rc::clone(&drops),
                panics: true,
            },
            |_| {},
        );
        let (attempts, pending_handlers, pending_subscriptions, _) = build.take_runtime_parts();
        let cleanup_guard = build.take_cleanup_guard();

        let error = match app.prepare_window_publication_with_sibling_cleanup(
            &authority,
            draft,
            attempts,
            pending_handlers,
            pending_subscriptions,
            build,
            cleanup_guard,
        ) {
            Ok(_) => panic!("a Subscription candidate without execution ports must be rejected"),
            Err(error) => error,
        };
        let _ = frame_scope.finish();

        assert!(matches!(
            error,
            WindowPublicationError::SubscriptionExecutionUnavailable
        ));
        assert_eq!(activations.get(), 0);
        let drops = drops.borrow();
        assert_eq!(drops.first(), Some(&"ui"));
        assert!(drops.contains(&"runtime-handler"));
        assert!(drops.contains(&"runtime-subscription-callback"));
        assert!(drops.contains(&"runtime-source"));
        drop(drops);
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::UiPublicationRetirementFailed {
                window,
                publication,
            })
        );
        drop(entity);
    }

    #[test]
    fn registration_rejection_destroys_inactive_view_sibling_before_runtime_code() {
        let drops = Rc::new(RefCell::new(Vec::new()));
        let activations = Rc::new(Cell::new(0));
        let mismatched_attribution = {
            let mut other_app = Application::new();
            let other_authority = other_app.acquire_window_ui_authority().unwrap();
            let other_window = other_app
                .create_window_scope(
                    ScopeKey::from_u128(0x3444_501e),
                    "foreign attribution source",
                    None,
                )
                .unwrap();
            let other_draft = other_app
                .begin_window_publication(&other_authority, other_window)
                .unwrap();
            let mut other_prepared = other_app
                .prepare_window_publication(&other_authority, other_draft, Vec::new())
                .unwrap();
            other_prepared
                .take_external_ui_product_attribution()
                .unwrap()
        };
        let mut app = fret_runtime::execution::integration::new_application_with_execution_ports(
            Arc::new(InlineDispatcher),
            Arc::new(RetainedDriverSpawner::default()),
        );
        let root_carriers_before = app.census().owner_total(app.owner());
        let authority = app.acquire_window_ui_authority().unwrap();
        let platform_window = AppWindowId::default();
        let window = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_501d),
                "registration rejection sibling order",
                None,
            )
            .unwrap();
        app.bind_platform_window(platform_window, window).unwrap();
        let entity = app
            .new_entity(InactiveSiblingProbeView {
                activations: Rc::clone(&activations),
                drops: Rc::clone(&drops),
            })
            .unwrap();
        let mut frame_scope = app.begin_window_publication_frame_scope();
        let draft = app.begin_window_publication(&authority, window).unwrap();
        app.bind_window_publication_frame_scope(&authority, &draft, &mut frame_scope)
            .unwrap();
        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(320.0), Px(180.0)),
        );
        let mut build = super::build_detached_window_ui(
            &mut app,
            &draft,
            platform_window,
            window,
            bounds,
            "registration-rejection-sibling-root",
            draft
                .sibling_cleanup_guard_from_publication_frame(&mut frame_scope)
                .unwrap(),
            entity.clone(),
            &HashMap::new(),
            &HashMap::new(),
        )
        .unwrap();
        let state_kind = app.legacy_element_state_kind_id::<FieldDropProbe>();
        build.product_mut().element_state.with_state_mut(
            GlobalElementId(0x3444_501d),
            state_kind,
            || FieldDropProbe {
                label: "ui",
                drops: Rc::clone(&drops),
                panics: false,
            },
            |_| {},
        );
        let (attempts, pending_handlers, pending_subscriptions, _) = build.take_runtime_parts();
        let cleanup_guard = build.take_cleanup_guard();
        let (runtime, build, cleanup_guard) = app
            .prepare_window_publication_with_sibling_cleanup(
                &authority,
                draft,
                attempts,
                pending_handlers,
                pending_subscriptions,
                build,
                cleanup_guard,
            )
            .unwrap();

        assert_eq!(activations.get(), 0);
        let error = match unsafe {
            runtime.register_external_ui_retention_with_sibling_cleanup(
                mismatched_attribution,
                build,
                cleanup_guard,
            )
        } {
            Ok(_) => panic!("a foreign attribution must not register a sibling UI product"),
            Err(error) => error,
        };
        let _ = frame_scope.finish();

        assert!(matches!(
            error,
            WindowPublicationError::UiProductAttributionPublicationMismatch { .. }
        ));
        assert_eq!(activations.get(), 0);
        let drops = drops.borrow();
        assert_eq!(drops.first(), Some(&"ui"));
        assert!(drops.contains(&"runtime-handler"));
        assert!(drops.contains(&"runtime-subscription-callback"));
        assert!(drops.contains(&"runtime-source"));
        drop(drops);
        assert_eq!(app.census().owner_total(app.owner()), root_carriers_before);
        assert_eq!(app.restart_reason(), None);
        drop(entity);
    }

    #[test]
    fn owner_reap_checkpoint_rejects_candidate_before_head_publication() {
        let (mut app, window, mut windows, bounds) = interaction_publication_setup();
        let window_scope = app.window_scope_for_platform_window(window).unwrap();
        let drops = Rc::new(Cell::new(0));
        let released = app
            .new_entity(PanickingReleasedEntity(Rc::clone(&drops)))
            .unwrap();
        let released_origin = app.entity_origin(released.id()).unwrap();
        let root = app
            .new_entity(OwnerReapCheckpointView {
                released: RefCell::new(Some(released)),
            })
            .unwrap();

        let error = windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "owner-reap-checkpoint-root",
                root.clone(),
            )
            .unwrap_err();

        assert!(matches!(
            error,
            AuthoringError::WindowPublication(WindowPublicationError::Runtime(
                RuntimeEntryError::RestartPending {
                    reason: RuntimeRestartReason::AsyncWorkAccounting { owner },
                },
            )) if owner == released_origin.owner()
        ));
        assert_eq!(drops.get(), 1);
        assert_eq!(app.window_publication_head(window_scope).unwrap(), None);
        assert!(windows.publications.is_empty());
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::AsyncWorkAccounting {
                owner: released_origin.owner(),
            })
        );
        drop(root);
        windows.shutdown(&mut app).unwrap();
    }

    #[test]
    fn full_publication_drop_isolates_multiple_panicking_typed_values() {
        let drops = Rc::new(RefCell::new(Vec::new()));
        let mut app = Application::new();
        let authority = app.acquire_window_ui_authority().unwrap();
        let window_scope = app
            .create_window_scope(ScopeKey::from_u128(0x3444_5000), "drop isolation", None)
            .unwrap();
        let draft = app
            .begin_window_publication(&authority, window_scope)
            .unwrap();
        let publication = draft.id();
        let prepared = app
            .prepare_window_publication(&authority, draft, Vec::new())
            .unwrap();
        let (prepared, retention) = prepared.register_external_ui_retention().unwrap();
        drop(prepared.publish().unwrap());
        let kind = app.legacy_element_state_kind_id::<FieldDropProbe>();
        let mut element_state = WindowElementState::default();
        for (index, (label, panics)) in [("first", true), ("second", true), ("third", false)]
            .into_iter()
            .enumerate()
        {
            element_state.with_state_mut(
                GlobalElementId(index as u64 + 1),
                kind,
                || FieldDropProbe {
                    label,
                    drops: drops.clone(),
                    panics,
                },
                |_| {},
            );
        }
        let product = WindowUiPublication {
            id: publication,
            platform_window: AppWindowId::default(),
            window_scope,
            bounds: Rect::default(),
            root_name: Arc::from("drop-isolation-root"),
            candidate: Default::default(),
            root: NodeId::default(),
            placements: HashMap::new(),
            interaction_targets: Default::default(),
            _element_state: element_state,
            scroll_bindings: Vec::new(),
            retention,
        };

        assert_eq!(
            drop_ui_publication(product),
            WindowUiRetentionFinish::RestartRequired
        );
        let mut observed = drops.borrow().clone();
        observed.sort_unstable();
        assert_eq!(observed, ["first", "second", "third"]);
    }

    #[test]
    fn typed_state_retirement_panic_keeps_publication_blocker_and_continues_cleanup() {
        let drops = Rc::new(RefCell::new(Vec::new()));
        let mut app = Application::new();
        let window = AppWindowId::default();
        let window_scope = app
            .create_window_scope(ScopeKey::from_u128(0x3444_5007), "retirement blocker", None)
            .unwrap();
        app.bind_platform_window(window, window_scope).unwrap();
        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(320.0), Px(180.0)),
        );
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        let publication = windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "retirement-blocker-root",
                ElementNode::new(ElementKind::Stack(StackProps::default())),
            )
            .unwrap();
        let epoch = app.code_epoch();
        let kind = app.legacy_element_state_kind_id::<FieldDropProbe>();
        let product = windows.current_product_mut(&app, window).unwrap().unwrap();
        for (index, (label, panics)) in [("panicking", true), ("ordinary", false)]
            .into_iter()
            .enumerate()
        {
            product._element_state.with_state_mut(
                GlobalElementId(index as u64 + 1),
                kind,
                || FieldDropProbe {
                    label,
                    drops: drops.clone(),
                    panics,
                },
                |_| {},
            );
        }

        let close = catch_unwind(AssertUnwindSafe(|| windows.close_window(&mut app, window)));
        let status = close
            .expect("publication cleanup must isolate typed-state destructor panic")
            .expect("publication cleanup must complete after isolating the panic");

        assert_eq!(status.retired_publications(), 1);
        assert!(status.recovery_required());
        let mut observed = drops.borrow().clone();
        observed.sort_unstable();
        assert_eq!(observed, ["ordinary", "panicking"]);
        assert_eq!(app.owner_state(app.owner()), Ok(OwnerState::Poisoned));
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::UiPublicationRetirementFailed {
                window: window_scope,
                publication,
            })
        );
        let error = app.check_epoch_empty(epoch).unwrap_err();
        let blockers = error.blockers();
        assert_eq!(blockers.len(), 1);
        assert_eq!(blockers[0].owner(), app.owner());
        assert_eq!(blockers[0].kind(), CodeCarrierKind::ExternalRegistration);
        assert!(blockers[0].label().contains(&format!("{window_scope:?}")));
        assert!(blockers[0].label().contains(&format!("{publication:?}")));
    }

    #[test]
    fn successful_retirement_proof_precedes_new_source_activation() {
        let mut app = fret_runtime::execution::integration::new_application_with_execution_ports(
            Arc::new(InlineDispatcher),
            Arc::new(RetainedDriverSpawner::default()),
        );
        let window = AppWindowId::default();
        let window_scope = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_5010),
                "successful retirement activation ordering",
                None,
            )
            .unwrap();
        app.bind_platform_window(window, window_scope).unwrap();
        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(320.0), Px(180.0)),
        );
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "retired-root",
                TextProps::new("retired"),
            )
            .unwrap();
        let order = Rc::new(RefCell::new(Vec::new()));
        let kind = app.legacy_element_state_kind_id::<FieldDropProbe>();
        windows
            .current_product_mut(&app, window)
            .unwrap()
            .unwrap()
            ._element_state
            .with_state_mut(
                GlobalElementId(1),
                kind,
                || FieldDropProbe {
                    label: "retired-ui",
                    drops: order.clone(),
                    panics: false,
                },
                |_| {},
            );
        let activations = Rc::new(Cell::new(0));
        let replacement = app
            .new_entity(ActivationProbeView {
                activations: activations.clone(),
                order: Some(order.clone()),
            })
            .unwrap();

        windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "replacement-root",
                replacement.clone(),
            )
            .unwrap();

        assert_eq!(activations.get(), 1);
        assert_eq!(order.borrow().as_slice(), ["retired-ui", "new-source"]);
        assert_eq!(app.restart_reason(), None);
    }

    #[test]
    fn application_and_window_ui_runtime_share_retirement_lifetime_anchor() {
        let mut app = Application::new();
        let window = AppWindowId::default();
        let window_scope = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_5011),
                "shared Window UI lifetime anchor",
                None,
            )
            .unwrap();
        app.bind_platform_window(window, window_scope).unwrap();
        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(320.0), Px(180.0)),
        );
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "anchored-root",
                TextProps::new("anchored"),
            )
            .unwrap();
        let drops = Rc::new(RefCell::new(Vec::new()));
        let kind = app.legacy_element_state_kind_id::<FieldDropProbe>();
        windows
            .current_product_mut(&app, window)
            .unwrap()
            .unwrap()
            ._element_state
            .with_state_mut(
                GlobalElementId(1),
                kind,
                || FieldDropProbe {
                    label: "anchored-ui",
                    drops: drops.clone(),
                    panics: false,
                },
                |_| {},
            );

        drop(app);
        drop(windows);

        assert_eq!(drops.borrow().as_slice(), ["anchored-ui"]);
    }

    #[test]
    fn retirement_failure_skips_new_source_activation_and_preserves_first_restart_reason() {
        let mut app = fret_runtime::execution::integration::new_application_with_execution_ports(
            Arc::new(InlineDispatcher),
            Arc::new(DropDriverSpawner),
        );
        let window = AppWindowId::default();
        let window_scope = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_5009),
                "retirement activation ordering",
                None,
            )
            .unwrap();
        app.bind_platform_window(window, window_scope).unwrap();
        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(320.0), Px(180.0)),
        );
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        let retired = windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "retired-root",
                TextProps::new("retired"),
            )
            .unwrap();
        let epoch = app.code_epoch();
        let kind = app.legacy_element_state_kind_id::<FieldDropProbe>();
        windows
            .current_product_mut(&app, window)
            .unwrap()
            .unwrap()
            ._element_state
            .with_state_mut(
                GlobalElementId(1),
                kind,
                || FieldDropProbe {
                    label: "retired panic",
                    drops: Rc::new(RefCell::new(Vec::new())),
                    panics: true,
                },
                |_| {},
            );
        let activations = Rc::new(Cell::new(0));
        let replacement = app
            .new_entity(ActivationProbeView {
                activations: activations.clone(),
                order: None,
            })
            .unwrap();

        let error = windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "replacement-root",
                replacement.clone(),
            )
            .unwrap_err();
        let AuthoringError::WindowPublicationRetirementRestartRequired {
            publication,
            retired: failed_retirement,
        } = error
        else {
            panic!("retirement failure returned the wrong authoring error: {error:?}");
        };

        assert_eq!(failed_retirement, retired);
        assert_eq!(activations.get(), 0);
        assert_eq!(
            app.window_publication_head(window_scope).unwrap(),
            Some(publication)
        );
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::UiPublicationRetirementFailed {
                window: window_scope,
                publication: retired,
            })
        );
        let blockers = app.check_epoch_empty(epoch).unwrap_err();
        assert!(blockers.blockers().iter().any(|blocker| {
            blocker.kind() == CodeCarrierKind::ExternalRegistration
                && blocker.label().contains(&format!("{window_scope:?}"))
                && blocker.label().contains(&format!("{retired:?}"))
        }));
    }

    #[test]
    fn post_commit_retirement_error_names_the_committed_and_retired_publications() {
        let mut app = Application::new();
        let authority = app.acquire_window_ui_authority().unwrap();
        let window = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_5024),
                "post-commit retirement error coordinates",
                None,
            )
            .unwrap();
        let first = app.begin_window_publication(&authority, window).unwrap();
        let retired = first.id();
        drop(first);
        let second = app.begin_window_publication(&authority, window).unwrap();
        let committed = second.id();
        drop(second);
        assert_ne!(committed, retired);
        let error = WindowPublicationError::PublicationRetirementProofMismatch {
            publication: retired,
        };

        assert!(matches!(
            super::post_commit_retirement_restart_required(committed, retired, &error),
            AuthoringError::WindowPublicationRetirementRestartRequired {
                publication,
                retired: failed_retired,
            } if publication == committed && failed_retired == retired
        ));

        app.close_window_scope(window).unwrap();
    }

    #[derive(Default)]
    struct ListenerTarget {
        last_handler: u8,
    }

    #[test]
    fn handler_sealing_uses_listener_identity_instead_of_vector_position() {
        let mut app = Application::new();
        let authority = app.acquire_window_ui_authority().unwrap();
        let window = app
            .create_window_scope(ScopeKey::from_u128(0x3444_5001), "handler order", None)
            .unwrap();
        let entity = app.new_entity(ListenerTarget::default()).unwrap();
        let draft = app.begin_window_publication(&authority, window).unwrap();
        let placement = app.create_view_placement(&draft, entity.id()).unwrap();
        let attempt = app.begin_view_render(&draft, placement).unwrap();
        let first = Listener::new(attempt.listener(
            |target: &mut ListenerTarget, _reason: ActivateReason, _cx| {
                target.last_handler = 1;
                Ok(ActivateOutcome::none())
            },
        ));
        let second = Listener::new(attempt.listener(
            |target: &mut ListenerTarget, _reason: ActivateReason, _cx| {
                target.last_handler = 2;
                Ok(ActivateOutcome::none())
            },
        ));
        let first_site = first.site_id();
        let second_site = second.site_id();
        let prepared = app
            .prepare_window_publication_with_handlers(
                &authority,
                draft,
                vec![attempt.seal()],
                vec![first.bind_activate(), second.bind_activate()],
            )
            .unwrap();
        let mut bindings = prepared.handler_bindings().to_vec();
        bindings.reverse();
        let first_element = GlobalElementId(1);
        let second_element = GlobalElementId(2);
        let (mut tree, nodes) = handler_tree(&[
            (first_element, KernelElementKind::Pressable),
            (second_element, KernelElementKind::Pressable),
        ]);

        tree.seal_handler_bindings(
            vec![
                UiHandlerAdvertisement {
                    element: first_element,
                    kind: UiHandlerKind::Activate,
                    site: first_site,
                },
                UiHandlerAdvertisement {
                    element: second_element,
                    kind: UiHandlerKind::Activate,
                    site: second_site,
                },
            ],
            &bindings,
        )
        .unwrap();
        // SAFETY: this local tree contains closed node records and opaque runtime binding IDs;
        // listener closures remain counted in the runtime, and no sibling code-bearing UI product
        // exists for this publication.
        drop(unsafe { prepared.publish_code_free() });

        let first_binding = tree
            .activation_handler_for_node(nodes[&first_element])
            .expect("the first Pressable must retain its sealed binding");
        let platform_window = fret_core::AppWindowId::default();
        let mut requested_focus_target = None;
        let stale_phase = first_binding
            .invoke_activate_in_phase(
                &mut app,
                crate::window_phase::WindowUiPhase::legacy(Some(platform_window)),
                platform_window,
                first_element,
                ActivateReason::Pointer,
                ActivateOutcome::none(),
                &mut requested_focus_target,
            )
            .unwrap_err();
        assert!(matches!(
            stale_phase,
            AuthoringError::WindowPublication(WindowPublicationError::StaleHandlerBinding { .. })
        ));
        assert_eq!(
            entity.read(&app, |target| target.last_handler).unwrap(),
            0,
            "a stale phase must reject before executing the listener",
        );

        let publication = app.window_publication_head(window).unwrap().unwrap();
        let frame_without_target = WindowFrame::default();
        let mut retained_element_state = WindowElementState::default();
        let mut dispatch_error = None;
        let missing_current_member = first_binding
            .invoke_activate_in_phase(
                &mut app,
                crate::window_phase::WindowUiPhase::published(
                    platform_window,
                    publication,
                    &frame_without_target,
                    &mut retained_element_state,
                    &mut dispatch_error,
                ),
                platform_window,
                first_element,
                ActivateReason::Pointer,
                ActivateOutcome::none(),
                &mut requested_focus_target,
            )
            .unwrap_err();
        assert!(matches!(
            missing_current_member,
            AuthoringError::WindowPublication(WindowPublicationError::StaleHandlerBinding { .. })
        ));
        assert_eq!(
            entity.read(&app, |target| target.last_handler).unwrap(),
            0,
            "retained element state cannot admit a target missing from the current frame",
        );

        let mismatch = first_binding
            .invoke_activate(
                &mut app,
                platform_window,
                second_element,
                ActivateReason::Pointer,
            )
            .unwrap_err();
        assert!(matches!(
            mismatch,
            WindowPublicationError::StaleHandlerBinding { .. }
        ));
        assert_eq!(
            entity.read(&app, |target| target.last_handler).unwrap(),
            0,
            "a handler must reject another live element before executing its callback",
        );

        let outcome = first_binding
            .invoke_activate(
                &mut app,
                platform_window,
                first_element,
                ActivateReason::Pointer,
            )
            .unwrap()
            .unwrap();
        drop(outcome);
        assert_eq!(
            entity.read(&app, |target| target.last_handler).unwrap(),
            1,
            "the first UI site must remain bound to the first listener even when runtime bindings are reordered",
        );

        let first_node = nodes[&first_element];
        tree.set_node_element_record(
            first_node,
            ElementRecord::new(GlobalElementId(3), KernelElementKind::Pressable),
        );
        assert!(
            tree.activation_handler_for_node(first_node).is_none(),
            "rebinding a retained node must not route the old element's typed handler"
        );
    }

    #[test]
    fn handler_sealing_rejects_incomplete_duplicate_and_wrong_kind_associations() {
        const OTHER_KIND: WindowHandlerKindId =
            WindowHandlerKindId::from_u128(0xf4e7_0000_0000_0000_0000_0000_0000_00f1);
        const OTHER_PROTOCOL: HandlerProtocolId =
            HandlerProtocolId::from_u128(0xf4e7_0000_0000_0000_0000_0000_0000_00f2);

        let mut app = Application::new();
        let authority = app.acquire_window_ui_authority().unwrap();
        let window = app
            .create_window_scope(ScopeKey::from_u128(0x3444_5002), "invalid handlers", None)
            .unwrap();
        let entity = app.new_entity(ListenerTarget::default()).unwrap();
        let draft = app.begin_window_publication(&authority, window).unwrap();
        let placement = app.create_view_placement(&draft, entity.id()).unwrap();
        let attempt = app.begin_view_render(&draft, placement).unwrap();
        let first =
            Listener::new(attempt.listener(
                |_target: &mut ListenerTarget, _reason: ActivateReason, _cx| {
                    Ok(ActivateOutcome::none())
                },
            ));
        let second =
            Listener::new(attempt.listener(
                |_target: &mut ListenerTarget, _reason: ActivateReason, _cx| {
                    Ok(ActivateOutcome::none())
                },
            ));
        let wrong_kind =
            attempt.listener(|_target: &mut ListenerTarget, _reason: ActivateReason, _cx| {});
        let first_site = first.site_id();
        let second_site = second.site_id();
        let wrong_kind_site = wrong_kind.site_id();
        let prepared = app
            .prepare_window_publication_with_handlers(
                &authority,
                draft,
                vec![attempt.seal()],
                vec![
                    first.bind_activate(),
                    second.bind_activate(),
                    wrong_kind.bind(OTHER_KIND, HandlerCategory::Event, OTHER_PROTOCOL),
                ],
            )
            .unwrap();
        let binding_for = |site| {
            prepared
                .handler_bindings()
                .iter()
                .copied()
                .find(|binding| binding.site_id() == site)
                .unwrap()
        };
        let first_binding = binding_for(first_site);
        let second_binding = binding_for(second_site);
        let wrong_kind_binding = binding_for(wrong_kind_site);
        let advertisement = |element, site| UiHandlerAdvertisement {
            element: GlobalElementId(element),
            kind: UiHandlerKind::Activate,
            site,
        };

        let cases = [
            (
                "count mismatch",
                vec![advertisement(1, first_site)],
                vec![first_binding, second_binding],
                vec![(GlobalElementId(1), KernelElementKind::Pressable)],
            ),
            (
                "duplicate binding site",
                vec![advertisement(1, first_site), advertisement(2, second_site)],
                vec![first_binding, first_binding],
                vec![
                    (GlobalElementId(1), KernelElementKind::Pressable),
                    (GlobalElementId(2), KernelElementKind::Pressable),
                ],
            ),
            (
                "missing advertisement site",
                vec![
                    advertisement(1, first_site),
                    advertisement(2, wrong_kind_site),
                ],
                vec![first_binding, second_binding],
                vec![
                    (GlobalElementId(1), KernelElementKind::Pressable),
                    (GlobalElementId(2), KernelElementKind::Pressable),
                ],
            ),
            (
                "wrong binding kind",
                vec![advertisement(1, wrong_kind_site)],
                vec![wrong_kind_binding],
                vec![(GlobalElementId(1), KernelElementKind::Pressable)],
            ),
            (
                "duplicate element binding",
                vec![advertisement(1, first_site), advertisement(1, second_site)],
                vec![first_binding, second_binding],
                vec![(GlobalElementId(1), KernelElementKind::Pressable)],
            ),
            (
                "wrong target kind",
                vec![advertisement(1, first_site)],
                vec![first_binding],
                vec![(GlobalElementId(1), KernelElementKind::Spacer)],
            ),
        ];

        for (label, advertisements, bindings, elements) in cases {
            let (mut tree, _) = handler_tree(&elements);
            assert!(
                matches!(
                    tree.seal_handler_bindings(advertisements, &bindings),
                    Err(crate::authoring::AuthoringError::HandlerBindingMismatch)
                ),
                "{label}",
            );
        }
    }
}
