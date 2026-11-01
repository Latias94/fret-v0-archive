use std::collections::{HashMap, HashSet};
use std::marker::PhantomData;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::Arc;

use fret_core::{AppWindowId, Event, FrameId, NodeId, Rect, UiServices};
use fret_runtime::entity::EntityId;
use fret_runtime::lifecycle::{
    LifecycleInitialWindowBatchPublishAuthorization, LifecycleInitialWindowBatchPublishOutcome,
    LifecycleInitialWindowBatchPublishReceipt, LifecycleInitialWindowRequest,
    LifecycleInitialWindowRootAdapter, LifecycleInitialWindowStaticBatch,
    LifecycleInitialWindowStaticPublishOutcome, LifecyclePortError,
    LifecycleTypedInitialWindowRoot, LifecycleWindowInvalidationBatch,
};
use fret_runtime::restart::UiWindowExecutionPhase;
use fret_runtime::window_publication::{
    AcceptedInitialWindowPublicationBatch, CommittedInitialWindowPublicationBatch,
    ExtensionWindowUiRetiredProduct, ExtensionWindowUiRetirementFinish,
    InitialWindowPublicationBatchCommitOutcome, InitialWindowRootPlacement,
    InitialWindowRootReifier, PendingWindowHandler, PendingWindowSubscription,
    PreparedInitialWindowPublication, PreparedInitialWindowPublicationBatch,
    RejectedInitialWindowPublicationBatch, SealedViewRenderAttempt,
    UnpublishedWindowUiCleanupFinish, UnpublishedWindowUiCleanupProof,
    UnpublishedWindowUiCleanupRequest, ViewPlacementId, WindowPublicationDraft,
    WindowPublicationError, WindowPublicationFrameScope, WindowPublicationId,
    WindowPublicationPostCommit, WindowPublicationRetirementRequest,
    WindowPublicationSiblingCleanupGuard, WindowPublicationSiblingCleanupReporter,
    WindowRootAuthoringRoute, WindowSubscriptionActivationOutcome, WindowUiAuthority,
    WindowUiRetention, WindowUiRetentionFinish, WindowUiRetirementFinish,
};
use fret_runtime::{Application, Entity};

use crate::authoring::{
    AuthoringError, CompleteWindowPlacementLowering, CountedViewPlacementAuthoringRoute,
    CurrentPlacementAuthoringSnapshot, Element, ElementLoweringCx, ElementOutput, IntoElement,
    PartialWindowPlacementLowering, PreparedPlacementAuthoringPatch, UiHandlerAdvertisement,
    ViewPlacementAuthoringSeed, ViewPlacementBinding, WindowLoweringProduct, WindowOverlayLowering,
    lower_initial_window_root_at, lower_window_root_at, placement_authoring_catalog_is_exact,
};
use crate::declarative::frame::{ElementInstance, layout_style_for_instance};
use crate::declarative::frame::{FrameDataProof, ScrollHandleBinding, WindowFrame};
use crate::elements::{ElementContext, WindowElementState, global_root};
use crate::environment::PublishedEnvironment;
use crate::interaction_snapshot::{
    ImePreeditDisposition, InteractionSnapshot, InteractionTargetCatalog, StableInteractionTarget,
    ViewPlacementElementIndex,
};
use crate::virtual_list::{
    DetachedVirtualRow, VirtualRowMembership, VirtualWindowProduct, VirtualWindowRenderSeed,
};
use crate::{UiTree, View};
use text_continuation::PreparedControlledTextContinuation;

fn validate_window_environment(
    app: &Application,
    window: AppWindowId,
    window_scope: fret_runtime::resource::ScopeId,
    environment: &PublishedEnvironment,
    allow_stale_input_snapshot: bool,
) -> Result<(), AuthoringError> {
    // Input is dispatched against the current immutable product snapshot. A Resource mutation
    // from an earlier input event may make that snapshot stale before a coalesced event batch is
    // drained; rejecting dispatch or its input-only layout would leave the queued event ahead of
    // the next publication phase forever. Presentation layout/paint remain strict and reject stale
    // captures before callbacks. The frame publishes queued invalidation before those phases.
    if environment.scope() != window_scope
        || (!allow_stale_input_snapshot
            && environment
                .is_stale(app)
                .map_err(WindowPublicationError::from)?)
    {
        return Err(AuthoringError::StaleWindowEnvironment { window });
    }
    Ok(())
}

fn validate_publication_environment(
    app: &Application,
    window: AppWindowId,
    draft: &WindowPublicationDraft,
    environment: &PublishedEnvironment,
) -> Result<(), AuthoringError> {
    if environment.is_stale_for_publication(app, draft)? {
        return Err(AuthoringError::StaleWindowEnvironment { window });
    }
    Ok(())
}

#[cfg(test)]
mod authoring_composition_tests;
#[cfg(test)]
mod environment_tests;
#[cfg_attr(not(test), allow(dead_code))]
mod epoch_participant;
mod kernel_handoff;
mod physical_reuse;
mod text_continuation;
mod text_feedback;
use physical_reuse::PreparedPhysicalPublication;
pub use text_feedback::{WindowTextInputFeedback, WindowTextInputFocus, WindowUiPaintOutput};
#[cfg(test)]
mod controlled_text_tests;
mod measurements;
#[cfg(test)]
mod storage_safety_tests;
use kernel_handoff::{PreparedSharedKernelHandoff, SharedKernelSource};
use measurements::FrameMeasurements;
pub use measurements::{
    WindowUiConstructionWork, WindowUiFrameCosts, WindowUiFrameRecordStorage, WindowUiFrameStorage,
    WindowUiInventoryCosts, WindowUiInventoryVisits, WindowUiNodeWork, WindowUiOperationCosts,
    WindowUiPublicationStorage, WindowUiSceneAssemblyCosts, WindowUiStorageObservations,
    WindowUiStoreStorage,
};

/// One complete detached Window UI product addressed by the runtime publication head.
struct WindowUiPublication {
    id: WindowPublicationId,
    code_epoch: fret_runtime::code_epoch::CodeEpoch,
    platform_window: AppWindowId,
    window_scope: fret_runtime::resource::ScopeId,
    bounds: Rect,
    root_name: Arc<str>,
    candidate: DetachedWindowUiCandidate,
    root: NodeId,
    placements: HashMap<crate::GlobalElementId, ViewPlacementBinding>,
    placement_authoring_seeds: HashMap<ViewPlacementId, ViewPlacementAuthoringSeed>,
    interaction_targets: InteractionTargetCatalog,
    overlay_focus_restores: Vec<OverlayFocusRestore>,
    _element_state: WindowElementState,
    scroll_bindings: Vec<ScrollHandleBinding>,
    retention: WindowUiRetention,
}

/// Unforgeable owner-crate authorization for constructing a current-product authoring snapshot.
///
/// The type is nameable only so the authoring module can accept it; only this publication owner can
/// construct a value, preventing unrelated mechanism code from assembling independent maps into a
/// production patch authority.
pub(crate) struct PlacementAuthoringSnapshotSeal {
    _private: (),
}

impl PlacementAuthoringSnapshotSeal {
    const fn new() -> Self {
        Self { _private: () }
    }
}

struct DetachedWindowUiPublication {
    id: WindowPublicationId,
    code_epoch: fret_runtime::code_epoch::CodeEpoch,
    platform_window: AppWindowId,
    window_scope: fret_runtime::resource::ScopeId,
    bounds: Rect,
    root_name: Arc<str>,
    candidate: DetachedWindowUiCandidate,
    root: NodeId,
    placements: HashMap<crate::GlobalElementId, ViewPlacementBinding>,
    placement_authoring_seeds: HashMap<ViewPlacementId, ViewPlacementAuthoringSeed>,
    interaction_targets: InteractionTargetCatalog,
    overlay_focus_restores: Vec<OverlayFocusRestore>,
    element_state: WindowElementState,
    scroll_bindings: Vec<ScrollHandleBinding>,
}

fn virtual_list_scroll_receiver_command_id(
    publication: WindowPublicationId,
    candidate: &DetachedWindowUiCandidate,
    element: crate::GlobalElementId,
    product: &VirtualWindowProduct,
) -> Option<crate::scroll::VirtualListScrollCommandId> {
    if product.binding.publication != publication
        || product.binding.element != element
        || !product.has_exact_rendered_membership()
        || !candidate
            .view_placement_elements
            .contains(product.binding.placement, element)
    {
        return None;
    }
    let node = candidate.frame.instances.node_for_element(element)?;
    let record = candidate.frame.instances.get(node)?;
    match &record.instance {
        crate::declarative::frame::ElementInstance::VirtualList(props)
            if record.element == element =>
        {
            Some(props.scroll_handle.current_command_id())
        }
        _ => None,
    }
}

fn finalize_virtual_list_scroll_receivers(
    publication: WindowPublicationId,
    candidate: &DetachedWindowUiCandidate,
    element_state: &mut WindowElementState,
) -> Result<(), AuthoringError> {
    for (&element, product) in &candidate.virtual_windows {
        let valid =
            virtual_list_scroll_receiver_command_id(publication, candidate, element, product)
                .is_some()
                && element_state.virtual_list_state(element).is_some_and(
                    crate::virtual_list::VirtualListState::can_finalize_scroll_receiver,
                );
        if !valid {
            return Err(AuthoringError::VirtualListReceiverStateMismatch {
                placement: product.binding.placement,
            });
        }
    }

    for (&element, product) in &candidate.virtual_windows {
        let command_watermark =
            virtual_list_scroll_receiver_command_id(publication, candidate, element, product)
                .expect("a validated virtual-list receiver retains its exact command handle");
        let state = element_state
            .virtual_list_state_mut(element)
            .expect("a validated virtual-list receiver retains exact kernel state");
        let finalized = state.finalize_scroll_receiver(command_watermark);
        debug_assert!(
            finalized,
            "a validated receiver must finalize without fallback"
        );
    }
    Ok(())
}

impl DetachedWindowUiPublication {
    fn finalize_virtual_list_scroll_receivers(&mut self) -> Result<(), AuthoringError> {
        finalize_virtual_list_scroll_receivers(self.id, &self.candidate, &mut self.element_state)
    }
}

impl WindowUiPublication {
    fn storage_measurements(&self) -> WindowUiPublicationStorage {
        let (node, kernel) = UiTree::element_storage_sizes();
        WindowUiPublicationStorage {
            publication: self.id,
            frame: self.candidate.frame.storage_measurements(),
            placements: u64::try_from(self.placements.len()).unwrap_or(u64::MAX),
            placement_capacity: u64::try_from(self.placements.capacity()).unwrap_or(u64::MAX),
            node_inline_size_bytes: node as u64,
            element_kernel_size_bytes: kernel as u64,
        }
    }

    fn finalize_virtual_list_scroll_receivers(&mut self) -> Result<(), AuthoringError> {
        finalize_virtual_list_scroll_receivers(self.id, &self.candidate, &mut self._element_state)
    }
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
    placement_authoring_routes:
        Option<HashMap<ViewPlacementId, CountedViewPlacementAuthoringRoute>>,
}

/// One complete detached candidate composed from an exact current root-placement patch.
///
/// The current root route remains exclusively borrowed and source-anchored. This candidate owns
/// only the freshly rendered nested routes and UI state; a later publication transaction must
/// consume the runtime placement plan before it may reanchor the reused route.
#[must_use = "a complete placement candidate must be prepared for publication or discarded"]
#[cfg_attr(not(test), allow(dead_code))]
struct PreparedCompletePlacementWindowUiBuild<'source, 'route, 'draft> {
    _source: &'source WindowUiPublication,
    source_publication: WindowPublicationId,
    target_publication: WindowPublicationId,
    window_scope: fret_runtime::resource::ScopeId,
    root_element: crate::GlobalElementId,
    root_binding: ViewPlacementBinding,
    rebuilt: Vec<ViewPlacementId>,
    new: Vec<ViewPlacementId>,
    retired: Vec<ViewPlacementId>,
    root_route: &'route mut CountedViewPlacementAuthoringRoute,
    _draft: &'draft WindowPublicationDraft,
    build: DetachedWindowUiBuild,
}

struct PreparedCompletePlacementWindowUiParts<'route> {
    source_publication: WindowPublicationId,
    target_publication: WindowPublicationId,
    window_scope: fret_runtime::resource::ScopeId,
    root_element: crate::GlobalElementId,
    root_binding: ViewPlacementBinding,
    rebuilt: Vec<ViewPlacementId>,
    new: Vec<ViewPlacementId>,
    retired: Vec<ViewPlacementId>,
    root_route: &'route mut CountedViewPlacementAuthoringRoute,
    build: DetachedWindowUiBuild,
}

/// One code-free current Window shell with an exact placement-owned hole.
///
/// Capturing this shell runs no author code and mutates no current product. The shell owns fresh
/// data pins or owned copies of sealed records plus the preserved publication metadata needed to
/// build a complete detached candidate around one later placement patch. Temporary kernel source
/// coordinates convey no execution authority and remain outside immutable description blocks.
struct PreparedPreservedWindowUiShell {
    source_publication: WindowPublicationId,
    target_publication: WindowPublicationId,
    platform_window: AppWindowId,
    window_scope: fret_runtime::resource::ScopeId,
    bounds: Rect,
    root_name: Arc<str>,
    environment: PublishedEnvironment,
    root_element: crate::GlobalElementId,
    root_binding: ViewPlacementBinding,
    source_placements: Vec<ViewPlacementId>,
    preserved_placements: Vec<ViewPlacementId>,
    preserved_elements: HashSet<crate::GlobalElementId>,
    preserved_key_identities:
        HashMap<crate::GlobalElementId, crate::element_key::CanonicalElementKeyIdentity>,
    base_children: Vec<PreservedWindowElementShell>,
    hole_node: NodeId,
    placements: HashMap<crate::GlobalElementId, ViewPlacementBinding>,
    placement_authoring_seeds: HashMap<ViewPlacementId, ViewPlacementAuthoringSeed>,
    interaction_targets: InteractionTargetCatalog,
    view_placement_elements: ViewPlacementElementIndex,
    virtual_windows: HashMap<crate::GlobalElementId, VirtualWindowProduct>,
    virtual_window_seeds: HashMap<crate::GlobalElementId, VirtualWindowRenderSeed>,
    virtual_list_states: HashMap<crate::GlobalElementId, crate::virtual_list::VirtualListState>,
    activation_handlers: Vec<(crate::GlobalElementId, crate::authoring::UiHandlerBinding)>,
    overlay_dismiss_handlers: Vec<(crate::GlobalElementId, crate::authoring::UiHandlerBinding)>,
    text_edit_handlers: Vec<(crate::GlobalElementId, crate::authoring::UiHandlerBinding)>,
}

// Keeping the large sealed record inline lets the surrounding child vectors reserve all temporary
// shell storage through the fallible `PublicationCapacity` path. Boxing this variant would add an
// unreported allocation at every preserved node.
#[allow(clippy::large_enum_variant)]
enum PreservedWindowElementShell {
    Hole,
    Element {
        record: crate::declarative::frame::FrameRecordHandle,
        parent: Option<crate::declarative::SharedDescriptionParent>,
        kernel_source: Option<NodeId>,
        children: Vec<PreservedWindowElementShell>,
    },
}

struct PreparedPartialPlacementWindowUiBuild<'route, 'draft> {
    source_publication: WindowPublicationId,
    target_publication: WindowPublicationId,
    window_scope: fret_runtime::resource::ScopeId,
    root_element: crate::GlobalElementId,
    root_binding: ViewPlacementBinding,
    rebuilt: Vec<ViewPlacementId>,
    new: Vec<ViewPlacementId>,
    retired: Vec<ViewPlacementId>,
    preserved: Vec<ViewPlacementId>,
    source_route_ids: Vec<ViewPlacementId>,
    activation_handlers: Vec<(crate::GlobalElementId, crate::authoring::UiHandlerBinding)>,
    overlay_dismiss_handlers: Vec<(crate::GlobalElementId, crate::authoring::UiHandlerBinding)>,
    text_edit_handlers: Vec<(crate::GlobalElementId, crate::authoring::UiHandlerBinding)>,
    root_route: &'route mut CountedViewPlacementAuthoringRoute,
    kernel_sources: Vec<SharedKernelSource>,
    physical: Option<PreparedPhysicalPublication>,
    _draft: &'draft WindowPublicationDraft,
    build: DetachedWindowUiBuild,
}

struct PreparedPartialPlacementWindowUiParts<'route> {
    source_publication: WindowPublicationId,
    target_publication: WindowPublicationId,
    window_scope: fret_runtime::resource::ScopeId,
    root_element: crate::GlobalElementId,
    root_binding: ViewPlacementBinding,
    rebuilt: Vec<ViewPlacementId>,
    new: Vec<ViewPlacementId>,
    retired: Vec<ViewPlacementId>,
    preserved: Vec<ViewPlacementId>,
    source_route_ids: Vec<ViewPlacementId>,
    activation_handlers: Vec<(crate::GlobalElementId, crate::authoring::UiHandlerBinding)>,
    overlay_dismiss_handlers: Vec<(crate::GlobalElementId, crate::authoring::UiHandlerBinding)>,
    text_edit_handlers: Vec<(crate::GlobalElementId, crate::authoring::UiHandlerBinding)>,
    root_route: &'route mut CountedViewPlacementAuthoringRoute,
    kernel_sources: Vec<SharedKernelSource>,
    physical: Option<PreparedPhysicalPublication>,
    build: DetachedWindowUiBuild,
}

impl<'route> PreparedPartialPlacementWindowUiBuild<'route, '_> {
    fn into_parts(self) -> PreparedPartialPlacementWindowUiParts<'route> {
        PreparedPartialPlacementWindowUiParts {
            source_publication: self.source_publication,
            target_publication: self.target_publication,
            window_scope: self.window_scope,
            root_element: self.root_element,
            root_binding: self.root_binding,
            rebuilt: self.rebuilt,
            new: self.new,
            retired: self.retired,
            preserved: self.preserved,
            source_route_ids: self.source_route_ids,
            activation_handlers: self.activation_handlers,
            overlay_dismiss_handlers: self.overlay_dismiss_handlers,
            text_edit_handlers: self.text_edit_handlers,
            root_route: self.root_route,
            kernel_sources: self.kernel_sources,
            physical: self.physical,
            build: self.build,
        }
    }
}

impl PreparedPreservedWindowUiShell {
    fn compose<'route, 'draft>(
        self,
        app: &Application,
        frame_scope: &mut WindowPublicationFrameScope,
        patch: PreparedPlacementAuthoringPatch<'route, 'draft>,
        physical_source: Option<&WindowUiPublication>,
        mut construction: Option<&mut WindowUiConstructionWork>,
    ) -> Result<PreparedPartialPlacementWindowUiBuild<'route, 'draft>, AuthoringError> {
        let partial = patch.into_partial_window_lowering(&self.source_placements)?;
        if partial.source_publication != self.source_publication
            || partial.target_publication != self.target_publication
            || partial.window_scope != self.window_scope
            || partial.bounds != self.bounds
            || partial.root_element != self.root_element
            || partial.root_binding != self.root_binding
            || partial.draft.id() != partial.target_publication
        {
            return Err(WindowPublicationError::PlacementPlanMismatch {
                publication: partial.target_publication,
            }
            .into());
        }
        if partial.environment.cache_key() != self.environment.cache_key() {
            return Err(AuthoringError::StaleWindowEnvironment {
                window: self.platform_window,
            });
        }
        let cleanup_guard = partial
            .draft
            .sibling_cleanup_guard_from_publication_frame(frame_scope)?;

        let PreparedPreservedWindowUiShell {
            source_publication,
            target_publication,
            platform_window,
            window_scope,
            bounds,
            root_name,
            environment,
            root_element,
            root_binding,
            source_placements,
            preserved_placements,
            preserved_elements,
            preserved_key_identities,
            base_children,
            hole_node,
            placements: mut complete_placements,
            placement_authoring_seeds: mut complete_seeds,
            interaction_targets: mut complete_interaction_targets,
            view_placement_elements: mut complete_view_placement_elements,
            virtual_windows: mut complete_virtual_windows,
            virtual_window_seeds,
            virtual_list_states,
            activation_handlers,
            overlay_dismiss_handlers,
            text_edit_handlers,
        } = self;
        let PartialWindowPlacementLowering {
            root_route,
            draft,
            source_publication: _,
            target_publication: _,
            window_scope: _,
            environment: _,
            bounds: _,
            root_element: _,
            root_binding: _,
            source_placements: patch_source_placements,
            rebuilt,
            new,
            retired,
            mut element_state,
            lowering,
        } = partial;
        debug_assert_eq!(patch_source_placements, source_placements);
        let WindowLoweringProduct {
            mut elements,
            overlays,
            placements: patch_placements,
            virtual_windows: patch_virtual_windows,
            view_placement_elements: mut patch_view_placement_elements,
            interaction_targets: mut patch_interaction_targets,
            attempts,
            pending_handlers,
            pending_subscriptions,
            handler_advertisements,
            placement_authoring_seeds: patch_seeds,
            placement_authoring_routes,
        } = lowering;

        if elements.len() != 1
            || patch_placements.len() != rebuilt.len() + new.len()
            || patch_placements.get(&root_element) != Some(&root_binding)
        {
            return Err(WindowPublicationError::PlacementPlanMismatch {
                publication: target_publication,
            }
            .into());
        }
        let exact_interaction_boundary = complete_interaction_targets
            .discard_exact_duplicate_from(&mut patch_interaction_targets, root_element);
        let exact_placement_boundary = complete_view_placement_elements
            .discard_exact_duplicate_from(&mut patch_view_placement_elements, root_element)
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        if !exact_interaction_boundary || !exact_placement_boundary {
            return Err(WindowPublicationError::PlacementPlanMismatch {
                publication: target_publication,
            }
            .into());
        }
        let mut preserved_set = HashSet::new();
        preserved_set
            .try_reserve(preserved_placements.len())
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        preserved_set.extend(preserved_placements.iter().copied());
        let duplicate_preserved = preserved_set.len() != preserved_placements.len();
        let placement_overlap = patch_placements
            .values()
            .any(|binding| preserved_set.contains(&binding.placement));
        let seed_overlap = patch_seeds
            .keys()
            .any(|placement| preserved_set.contains(placement));
        let interaction_overlap = complete_interaction_targets.overlaps(&patch_interaction_targets);
        let element_overlap =
            complete_view_placement_elements.overlaps(&patch_view_placement_elements);
        if duplicate_preserved
            || placement_overlap
            || seed_overlap
            || interaction_overlap
            || element_overlap
        {
            return Err(WindowPublicationError::PlacementPlanMismatch {
                publication: target_publication,
            }
            .into());
        }

        complete_placements
            .try_reserve(patch_placements.len())
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        if patch_placements
            .keys()
            .any(|element| complete_placements.contains_key(element))
        {
            return Err(WindowPublicationError::PlacementPlanMismatch {
                publication: target_publication,
            }
            .into());
        }
        complete_placements.extend(patch_placements);

        complete_seeds
            .try_reserve(patch_seeds.len())
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        if patch_seeds
            .keys()
            .any(|placement| complete_seeds.contains_key(placement))
        {
            return Err(WindowPublicationError::PlacementPlanMismatch {
                publication: target_publication,
            }
            .into());
        }
        complete_seeds.extend(patch_seeds);
        complete_interaction_targets
            .extend_exact(patch_interaction_targets)
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        complete_view_placement_elements
            .extend_exact(patch_view_placement_elements)
            .map_err(|_| AuthoringError::PublicationCapacity)?;

        complete_virtual_windows
            .try_reserve(patch_virtual_windows.len())
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        if patch_virtual_windows
            .keys()
            .any(|element| complete_virtual_windows.contains_key(element))
        {
            return Err(WindowPublicationError::PlacementPlanMismatch {
                publication: target_publication,
            }
            .into());
        }
        complete_virtual_windows.extend(patch_virtual_windows);
        for (&element, seed) in &virtual_window_seeds {
            let Some(product) = complete_virtual_windows.get(&element) else {
                return Err(WindowPublicationError::PlacementPlanMismatch {
                    publication: target_publication,
                }
                .into());
            };
            if product.binding.publication != target_publication
                || !seed.matches_binding(element, product.binding.placement)
            {
                return Err(WindowPublicationError::PlacementPlanMismatch {
                    publication: target_publication,
                }
                .into());
            }
        }
        if !placement_authoring_catalog_is_exact(
            target_publication,
            window_scope,
            &complete_placements,
            &complete_seeds,
            &complete_interaction_targets,
        ) {
            return Err(WindowPublicationError::PlacementPlanMismatch {
                publication: target_publication,
            }
            .into());
        }

        element_state
            .seed_preserved_authoring_identities(&preserved_key_identities, &preserved_elements)
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        for (element, state) in virtual_list_states {
            element_state
                .seed_preserved_virtual_list_state(element, state)
                .map_err(|_| WindowPublicationError::PlacementPlanMismatch {
                    publication: target_publication,
                })?;
        }
        let frame_id = app.frame_id();
        let theme = environment.theme().snapshot();
        let mut build =
            DetachedWindowUiBuild::with_prepared_element_state(cleanup_guard, element_state);
        build.install_runtime_parts(
            attempts,
            pending_handlers,
            pending_subscriptions,
            handler_advertisements,
        );
        build.install_placement_authoring_routes(placement_authoring_routes);
        build.install_virtual_windows(complete_virtual_windows);
        build.install_view_placement_elements(complete_view_placement_elements);
        validate_publication_environment(app, platform_window, draft, &environment)?;
        build.install_environment(environment);
        let accessibility_hook_kinds = crate::declarative::AccessibilityHookKinds::from_app(app);
        let mut replacement = elements.pop();
        let mut kernel_sources = Vec::new();
        let physical =
            if overlays.is_empty() && rebuilt.len() == 1 && new.is_empty() && retired.is_empty() {
                if let (Some(source), Some(_)) = (physical_source, replacement.as_ref()) {
                    PreparedPhysicalPublication::prepare(
                        source,
                        target_publication,
                        &mut build,
                        hole_node,
                        &mut replacement,
                        frame_id,
                        accessibility_hook_kinds,
                        &theme,
                        construction.as_deref_mut(),
                    )?
                } else {
                    None
                }
            } else {
                None
            };
        let (mounted_root, overlay_focus_restores, scroll_bindings) = if physical.is_some() {
            // The independent cold dirty build consumed no source state. Its projected target
            // directory uses the source physical IDs, while phases remain explicitly closed.
            drop(replacement.take());
            (
                physical_source
                    .expect("physical preparation authenticates its source")
                    .root,
                Vec::new(),
                Vec::new(),
            )
        } else {
            kernel_sources
                .try_reserve_exact(preserved_elements.len())
                .map_err(|_| AuthoringError::PublicationCapacity)?;
            let mut lowered_elements = Vec::new();
            lowered_elements
                .try_reserve_exact(base_children.len())
                .map_err(|_| AuthoringError::PublicationCapacity)?;
            for child in base_children {
                lowered_elements.push(child.into_element(
                    &mut replacement,
                    &mut kernel_sources,
                    construction.as_deref_mut(),
                )?);
            }
            if replacement.is_some() {
                return Err(WindowPublicationError::PlacementPlanMismatch {
                    publication: target_publication,
                }
                .into());
            }
            mount_detached_window_lowering(
                &mut build,
                platform_window,
                bounds,
                root_name.as_ref(),
                frame_id,
                accessibility_hook_kinds,
                lowered_elements,
                overlays,
                &theme,
                construction.as_deref_mut(),
            )?
        };
        for (element, seed) in virtual_window_seeds {
            let state = build
                .element_state_mut()
                .virtual_list_state(element)
                .ok_or(AuthoringError::VirtualListReceiverStateMismatch {
                    placement: complete_placements
                        .get(&element)
                        .map_or(root_binding.placement, |binding| binding.placement),
                })?;
            if !seed.matches_preserved_state(state) {
                return Err(AuthoringError::VirtualListReceiverStateMismatch {
                    placement: complete_placements
                        .get(&element)
                        .map_or(root_binding.placement, |binding| binding.placement),
                });
            }
        }
        build.finish_product(
            target_publication,
            app.code_epoch(),
            platform_window,
            window_scope,
            bounds,
            root_name,
            mounted_root,
            complete_placements,
            complete_seeds,
            complete_interaction_targets,
            overlay_focus_restores,
            scroll_bindings,
            construction,
        );
        let inventory = if physical.is_some() {
            build
                .product_mut()
                .retained_field_inventory_with_physical_source(
                    physical_source.expect("the prepared physical plan has one exact source"),
                )
        } else {
            build.product_mut().retained_field_inventory(None)
        };
        if inventory != WindowUiProductInventory::Complete {
            return Err(WindowPublicationError::PublicationRetentionFailed {
                publication: target_publication,
            }
            .into());
        }

        let mut source_route_ids = Vec::new();
        source_route_ids
            .try_reserve_exact(source_placements.len() + preserved_placements.len())
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        source_route_ids.extend(source_placements.iter().copied());
        source_route_ids.extend(preserved_placements.iter().copied());
        Ok(PreparedPartialPlacementWindowUiBuild {
            source_publication,
            target_publication,
            window_scope,
            root_element,
            root_binding,
            rebuilt,
            new,
            retired,
            preserved: preserved_placements,
            source_route_ids,
            activation_handlers,
            overlay_dismiss_handlers,
            text_edit_handlers,
            root_route,
            kernel_sources,
            physical,
            _draft: draft,
            build,
        })
    }
}

impl PreservedWindowElementShell {
    fn into_element(
        self,
        replacement: &mut Option<crate::element::AnyElement>,
        kernel_sources: &mut Vec<SharedKernelSource>,
        mut construction: Option<&mut WindowUiConstructionWork>,
    ) -> Result<crate::declarative::DetachedMountElement, AuthoringError> {
        match self {
            Self::Hole => replacement
                .take()
                .map(crate::declarative::DetachedMountElement::Authored)
                .ok_or(AuthoringError::InvalidVirtualListSpec {
                    reason: "a placement shell consumed its replacement more than once",
                }),
            Self::Element {
                record,
                parent,
                kernel_source,
                children,
            } => {
                if record.is_shared() {
                    let mut mounted = Vec::new();
                    mounted
                        .try_reserve_exact(children.len())
                        .map_err(|_| AuthoringError::PublicationCapacity)?;
                    for child in children {
                        mounted.push(child.into_element(
                            replacement,
                            kernel_sources,
                            construction.as_deref_mut(),
                        )?);
                    }
                    if let Some(node) = kernel_source {
                        kernel_sources.push(SharedKernelSource {
                            node,
                            record: record.clone(),
                        });
                    }
                    return Ok(crate::declarative::DetachedMountElement::Shared {
                        record,
                        parent: parent.expect("a shared shell captures its enclosing data"),
                        pending_kernel: kernel_source.is_some(),
                        children: mounted,
                    });
                }
                let record = record.into_owned();
                let kind = record.instance.clone_publication_shell_kind().ok_or(
                    AuthoringError::InvalidVirtualListSpec {
                        reason: "an internal overlay root cannot enter the base publication shell",
                    },
                )?;
                if let Some(work) = construction.as_deref_mut() {
                    work.shell_lower_kind_clones = work.shell_lower_kind_clones.saturating_add(1);
                }
                let mut lowered = Vec::new();
                lowered
                    .try_reserve_exact(children.len())
                    .map_err(|_| AuthoringError::PublicationCapacity)?;
                for child in children {
                    lowered.push(child.into_element(
                        replacement,
                        kernel_sources,
                        construction.as_deref_mut(),
                    )?);
                }
                Ok(crate::declarative::DetachedMountElement::OwnedShell {
                    element: crate::element::AnyElement {
                        id: record.element,
                        kind,
                        children: Vec::new(),
                        inherited_foreground: record.inherited_foreground,
                        inherited_text_style: record.inherited_text_style,
                        semantics_decoration: record.semantics_decoration,
                        key_context: record.key_context,
                        component_slot: None,
                        layout_direction: record.layout_direction,
                    },
                    children: lowered,
                })
            }
        }
    }
}

impl<'route> PreparedCompletePlacementWindowUiBuild<'_, 'route, '_> {
    fn into_parts(self) -> PreparedCompletePlacementWindowUiParts<'route> {
        PreparedCompletePlacementWindowUiParts {
            source_publication: self.source_publication,
            target_publication: self.target_publication,
            window_scope: self.window_scope,
            root_element: self.root_element,
            root_binding: self.root_binding,
            rebuilt: self.rebuilt,
            new: self.new,
            retired: self.retired,
            root_route: self.root_route,
            build: self.build,
        }
    }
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

#[derive(Debug, Clone, Copy)]
struct OverlayFocusRestore {
    content_root: NodeId,
    restore_focus_scope: crate::GlobalElementId,
}

impl OverlayFocusRestore {
    const fn retained_product_is_code_free(&self) -> bool {
        let Self {
            content_root,
            restore_focus_scope,
        } = self;
        let _ = (content_root, restore_focus_scope);
        true
    }
}

#[derive(Clone, Copy)]
enum RetainedInventoryMode {
    Full,
    NormalPhase,
}

fn retained_product_inventory(
    publication: WindowPublicationId,
    window_scope: fret_runtime::resource::ScopeId,
    candidate: &DetachedWindowUiCandidate,
    placements: &HashMap<crate::GlobalElementId, ViewPlacementBinding>,
    placement_authoring_seeds: &HashMap<ViewPlacementId, ViewPlacementAuthoringSeed>,
    interaction_targets: &InteractionTargetCatalog,
    overlay_focus_restores: &[OverlayFocusRestore],
    element_state: &WindowElementState,
    scroll_bindings: &[ScrollHandleBinding],
    visits: Option<&mut WindowUiInventoryVisits>,
    physical_source: Option<&WindowUiPublication>,
) -> WindowUiProductInventory {
    retained_product_inventory_with_frame_proof(
        publication,
        window_scope,
        candidate,
        placements,
        placement_authoring_seeds,
        interaction_targets,
        overlay_focus_restores,
        element_state,
        scroll_bindings,
        visits,
        physical_source,
        None,
        RetainedInventoryMode::Full,
    )
}

fn retained_product_inventory_with_frame_proof(
    publication: WindowPublicationId,
    window_scope: fret_runtime::resource::ScopeId,
    candidate: &DetachedWindowUiCandidate,
    placements: &HashMap<crate::GlobalElementId, ViewPlacementBinding>,
    placement_authoring_seeds: &HashMap<ViewPlacementId, ViewPlacementAuthoringSeed>,
    interaction_targets: &InteractionTargetCatalog,
    overlay_focus_restores: &[OverlayFocusRestore],
    element_state: &WindowElementState,
    scroll_bindings: &[ScrollHandleBinding],
    mut visits: Option<&mut WindowUiInventoryVisits>,
    physical_source: Option<&WindowUiPublication>,
    frame_proof: Option<FrameDataProof<'_>>,
    mode: RetainedInventoryMode,
) -> WindowUiProductInventory {
    let DetachedWindowUiCandidate {
        tree,
        frame,
        virtual_windows,
        view_placement_elements,
        physical_pending,
        physical_geometry_pending: _,
        controlled_text_layout_pending: _,
    } = candidate;
    if *physical_pending {
        let Some(source) = physical_source else {
            return WindowUiProductInventory::Incomplete(WindowUiProductInventoryGap::TreeField);
        };
        if source.id == publication
            || source.window_scope != window_scope
            || source.candidate.physical_pending
            || source.retained_field_inventory(None) != WindowUiProductInventory::Complete
            || source
                .candidate
                .frame
                .environment
                .as_ref()
                .map(PublishedEnvironment::cache_key)
                != frame
                    .environment
                    .as_ref()
                    .map(PublishedEnvironment::cache_key)
        {
            return WindowUiProductInventory::Incomplete(WindowUiProductInventoryGap::TreeField);
        }
    }
    if !tree
        .retained_product_is_code_free(visits.as_deref_mut().map(|visits| &mut visits.tree_nodes))
    {
        return WindowUiProductInventory::Incomplete(WindowUiProductInventoryGap::TreeField);
    }
    if frame_proof.is_some_and(|proof| proof.matches(frame)) {
        if let Some(visits) = visits.as_deref_mut() {
            visits.frame_data_proof_uses = visits.frame_data_proof_uses.saturating_add(1);
        }
    } else {
        if let Some(visits) = visits.as_deref_mut() {
            visits.frame_data_full_audits = visits.frame_data_full_audits.saturating_add(1);
        }
        if frame.contains_legacy_model_binding(
            visits
                .as_deref_mut()
                .map(|visits| &mut visits.frame_legacy_binding_records),
        ) {
            return WindowUiProductInventory::Incomplete(
                WindowUiProductInventoryGap::LegacyModelBinding,
            );
        }
        if frame.contains_unattributed_static_pointer(
            visits
                .as_deref_mut()
                .map(|visits| &mut visits.frame_static_pointer_records),
        ) {
            return WindowUiProductInventory::Incomplete(
                WindowUiProductInventoryGap::StaticPointer,
            );
        }
        if !frame.retained_product_is_code_free(
            visits
                .as_deref_mut()
                .map(|visits| &mut visits.frame_code_free_records),
        ) {
            return WindowUiProductInventory::Incomplete(WindowUiProductInventoryGap::FrameField);
        }
    }
    if let Some(visits) = visits.as_deref_mut() {
        match mode {
            RetainedInventoryMode::Full => {
                visits.element_state_full_calls = visits.element_state_full_calls.saturating_add(1);
            }
            RetainedInventoryMode::NormalPhase => {
                visits.element_state_normal_calls =
                    visits.element_state_normal_calls.saturating_add(1);
            }
        }
    }
    let catalog_visits = visits.map(|visits| &mut visits.element_state_catalog_entries);
    let element_state_is_code_free = match mode {
        RetainedInventoryMode::Full => match catalog_visits {
            Some(visits) => {
                element_state.retained_product_is_code_free_with_catalog_visits(Some(visits))
            }
            None => element_state.retained_product_is_code_free(),
        },
        RetainedInventoryMode::NormalPhase => {
            element_state.retained_product_is_code_free_for_normal_phase(catalog_visits)
        }
    };
    if !element_state_is_code_free {
        return WindowUiProductInventory::Incomplete(WindowUiProductInventoryGap::LegacyTypedState);
    }
    if !placements
        .values()
        .all(ViewPlacementBinding::retained_product_is_code_free)
        || !placement_authoring_catalog_is_exact(
            publication,
            window_scope,
            placements,
            placement_authoring_seeds,
            interaction_targets,
        )
        || !placement_authoring_seeds
            .values()
            .all(ViewPlacementAuthoringSeed::retained_product_is_code_free)
        || !interaction_targets.retained_product_is_code_free()
        || !overlay_focus_restores
            .iter()
            .all(OverlayFocusRestore::retained_product_is_code_free)
        || !scroll_bindings
            .iter()
            .all(ScrollHandleBinding::retained_product_is_code_free)
        || !virtual_windows
            .values()
            .all(VirtualWindowProduct::retained_product_is_code_free)
        || !view_placement_elements.retained_product_is_code_free()
    {
        return WindowUiProductInventory::Incomplete(WindowUiProductInventoryGap::PublicationField);
    }
    WindowUiProductInventory::Complete
}

impl DetachedWindowUiPublication {
    fn retained_field_inventory(
        &self,
        visits: Option<&mut WindowUiInventoryVisits>,
    ) -> WindowUiProductInventory {
        let Self {
            id,
            code_epoch,
            platform_window,
            window_scope,
            bounds,
            root_name,
            candidate,
            root,
            placements,
            placement_authoring_seeds,
            interaction_targets,
            overlay_focus_restores,
            element_state,
            scroll_bindings,
        } = self;
        let _ = (id, code_epoch, platform_window, window_scope, bounds, root);
        let _: &Arc<str> = root_name;
        retained_product_inventory(
            *id,
            *window_scope,
            candidate,
            placements,
            placement_authoring_seeds,
            interaction_targets,
            overlay_focus_restores,
            element_state,
            scroll_bindings,
            visits,
            None,
        )
    }

    fn with_retention(self, retention: WindowUiRetention) -> WindowUiPublication {
        let Self {
            id,
            code_epoch,
            platform_window,
            window_scope,
            bounds,
            root_name,
            candidate,
            root,
            placements,
            placement_authoring_seeds,
            interaction_targets,
            overlay_focus_restores,
            element_state,
            scroll_bindings,
        } = self;
        WindowUiPublication {
            id,
            code_epoch,
            platform_window,
            window_scope,
            bounds,
            root_name,
            candidate,
            root,
            placements,
            placement_authoring_seeds,
            interaction_targets,
            overlay_focus_restores,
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
        Self::with_prepared_element_state(cleanup_guard, element_state)
    }

    fn with_prepared_element_state(
        cleanup_guard: WindowPublicationSiblingCleanupGuard,
        element_state: WindowElementState,
    ) -> Self {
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
            placement_authoring_routes: None,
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

    fn install_placement_authoring_routes(
        &mut self,
        routes: HashMap<ViewPlacementId, CountedViewPlacementAuthoringRoute>,
    ) {
        debug_assert!(self.placement_authoring_routes.is_none());
        self.placement_authoring_routes = Some(routes);
    }

    fn install_virtual_windows(
        &mut self,
        virtual_windows: HashMap<crate::GlobalElementId, VirtualWindowProduct>,
    ) {
        let candidate = self
            .candidate
            .as_mut()
            .expect("a detached Window UI build retains its candidate until mounting finishes");
        debug_assert!(candidate.virtual_windows.is_empty());
        candidate.virtual_windows = virtual_windows;
    }

    fn install_view_placement_elements(&mut self, index: ViewPlacementElementIndex) {
        let candidate = self
            .candidate
            .as_mut()
            .expect("a detached Window UI build retains its candidate until mounting finishes");
        debug_assert_eq!(
            candidate.view_placement_elements,
            ViewPlacementElementIndex::default()
        );
        candidate.view_placement_elements = index;
    }

    fn install_environment(&mut self, environment: PublishedEnvironment) {
        let candidate = self
            .candidate
            .as_mut()
            .expect("a detached build retains its candidate before mounting");
        assert!(candidate.frame.environment.is_none());
        candidate.frame.staging_mut().environment = Some(environment);
    }

    #[allow(clippy::too_many_arguments)]
    fn finish_product(
        &mut self,
        id: WindowPublicationId,
        code_epoch: fret_runtime::code_epoch::CodeEpoch,
        platform_window: AppWindowId,
        window_scope: fret_runtime::resource::ScopeId,
        bounds: Rect,
        root_name: Arc<str>,
        root: NodeId,
        placements: HashMap<crate::GlobalElementId, ViewPlacementBinding>,
        placement_authoring_seeds: HashMap<ViewPlacementId, ViewPlacementAuthoringSeed>,
        interaction_targets: InteractionTargetCatalog,
        overlay_focus_restores: Vec<OverlayFocusRestore>,
        scroll_bindings: Vec<ScrollHandleBinding>,
        construction: Option<&mut WindowUiConstructionWork>,
    ) {
        debug_assert!(self.product.is_none());
        self.candidate
            .as_mut()
            .expect("a mounted Window UI build retains its detached candidate")
            .frame
            .seal_for_normal_phases(root, construction);
        self.product = Some(DetachedWindowUiPublication {
            id,
            code_epoch,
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
            placement_authoring_seeds,
            interaction_targets,
            overlay_focus_restores,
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

    fn take_placement_authoring_routes(
        &mut self,
    ) -> HashMap<ViewPlacementId, CountedViewPlacementAuthoringRoute> {
        self.placement_authoring_routes
            .take()
            .expect("a detached Window UI build retains its placement authoring routes")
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
                let DetachedWindowUiCandidate {
                    tree,
                    frame,
                    virtual_windows,
                    view_placement_elements,
                    physical_pending: _,
                    physical_geometry_pending: _,
                    controlled_text_layout_pending: _,
                } = candidate;
                drop_ui_publication_field(tree, &mut panicked);
                drop_ui_publication_field(virtual_windows, &mut panicked);
                drop_ui_publication_field(view_placement_elements, &mut panicked);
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
        if let Some(routes) = self.placement_authoring_routes.take() {
            drop_ui_publication_field(routes, &mut panicked);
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
    virtual_windows: HashMap<crate::GlobalElementId, VirtualWindowProduct>,
    view_placement_elements: ViewPlacementElementIndex,
    physical_pending: bool,
    physical_geometry_pending: bool,
    controlled_text_layout_pending: Option<f32>,
}

#[derive(Default)]
struct PreparedVirtualRowHandoff {
    lists: Vec<PreparedVirtualListRowHandoff>,
}

struct PreparedVirtualListRowHandoff {
    element: crate::GlobalElementId,
    reattachments: Vec<PreparedVirtualRowReattachment>,
    rows: Vec<PreparedVirtualRowSource>,
}

struct PreparedVirtualRowReattachment {
    membership: VirtualRowMembership,
    tree: crate::tree::PreparedUiSubtreeReattachment,
}

impl PreparedVirtualRowReattachment {
    fn overlaps_targets(&self, targets: &[NodeId]) -> bool {
        self.tree
            .targets()
            .iter()
            .any(|target| targets.contains(target))
    }
}

enum PreparedVirtualRowSource {
    Archived(VirtualRowMembership),
    Active {
        membership: VirtualRowMembership,
        tree: crate::tree::PreparedUiSubtreeDetachment,
        frame: crate::declarative::frame::PreparedFrameSubtreeDetachment,
    },
}

impl PreparedVirtualRowSource {
    fn overlaps_retired_nodes(&self, nodes: &[NodeId]) -> bool {
        match self {
            Self::Archived(_) => false,
            Self::Active { tree, .. } => tree
                .nodes()
                .iter()
                .any(|candidate| nodes.contains(candidate)),
        }
    }
}

impl PreparedVirtualRowHandoff {
    /// Prepare every allocation and eligibility decision before the runtime head swap.
    ///
    /// Applying this plan after the infallible swap only moves already-authenticated values. A
    /// rejected or panicking candidate never reaches `apply`, so the current publication's active
    /// and detached membership remains byte-for-byte untouched.
    fn prepare(
        retired: &WindowUiPublication,
        replacement: &mut DetachedWindowUiPublication,
    ) -> Result<Self, AuthoringError> {
        // Environment changes rebuild all baked text/layout products. Reuse across different
        // slot generations must not move archived kernels even when numeric values are equal.
        if retired
            .candidate
            .frame
            .environment
            .as_ref()
            .map(PublishedEnvironment::cache_key)
            != replacement
                .candidate
                .frame
                .environment
                .as_ref()
                .map(PublishedEnvironment::cache_key)
        {
            return Ok(Self { lists: Vec::new() });
        }
        let DetachedWindowUiCandidate {
            tree: retired_tree,
            frame: retired_frame,
            virtual_windows: retired_windows,
            view_placement_elements: _,
            physical_pending: _,
            physical_geometry_pending: _,
            controlled_text_layout_pending: _,
        } = &retired.candidate;
        let DetachedWindowUiCandidate {
            tree: replacement_tree,
            frame: replacement_frame,
            virtual_windows: replacement_windows,
            view_placement_elements: _,
            physical_pending: _,
            physical_geometry_pending: _,
            controlled_text_layout_pending: _,
        } = &mut replacement.candidate;
        let mut elements = Vec::new();
        elements
            .try_reserve_exact(retired_windows.len())
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        elements.extend(
            retired_windows
                .keys()
                .copied()
                .filter(|element| replacement_windows.contains_key(element)),
        );
        elements.sort_unstable_by_key(|element| element.0);

        let mut lists: Vec<PreparedVirtualListRowHandoff> = Vec::new();
        lists
            .try_reserve_exact(elements.len())
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        for element in elements {
            let retired_window = retired_windows
                .get(&element)
                .expect("a prepared virtual handoff element comes from the retired product");
            let replacement_window = replacement_windows
                .get_mut(&element)
                .expect("a prepared virtual handoff element exists in the replacement product");
            if !retired_window.can_transfer_detached_rows_to(replacement_window) {
                continue;
            }

            let mut reattachments: Vec<PreparedVirtualRowReattachment> = Vec::new();
            reattachments
                .try_reserve_exact(retired_window.detached_archive().len())
                .map_err(|_| AuthoringError::PublicationCapacity)?;
            for row in retired_window.detached_archive().iter() {
                let membership = row.membership();
                if !replacement_window.active_contains_exact(membership) {
                    continue;
                }
                let Some(target) = replacement_frame
                    .instances
                    .node_for_element(membership.element)
                else {
                    continue;
                };
                let Some(tree) = replacement_tree
                    .prepare_virtual_row_subtree_reattachment(target, row.tree())
                    .map_err(|_| AuthoringError::PublicationCapacity)?
                else {
                    continue;
                };
                if reattachments
                    .iter()
                    .any(|prepared| prepared.overlaps_targets(tree.targets()))
                    || lists.iter().any(|list| {
                        list.reattachments
                            .iter()
                            .any(|prepared| prepared.overlaps_targets(tree.targets()))
                    })
                {
                    continue;
                }
                if replacement_frame.can_reattach_virtual_row_subtree(&tree, row.frame()) {
                    reattachments.push(PreparedVirtualRowReattachment { membership, tree });
                }
            }

            let mut rows = Vec::new();
            rows.try_reserve_exact(
                retired_window
                    .detached_archive()
                    .len()
                    .saturating_add(retired_window.active.len()),
            )
            .map_err(|_| AuthoringError::PublicationCapacity)?;
            rows.extend(
                retired_window
                    .detached_archive()
                    .iter()
                    .filter(|row| !replacement_window.active_contains_exact(row.membership()))
                    .map(|row| PreparedVirtualRowSource::Archived(row.membership())),
            );
            for membership in retired_window.active.iter() {
                if replacement_window.active_contains_exact(*membership) {
                    continue;
                }
                let Some(node) = retired_frame.instances.node_for_element(membership.element)
                else {
                    continue;
                };
                let Some(tree) = retired_tree
                    .prepare_detached_virtual_row_subtree(node)
                    .map_err(|_| AuthoringError::PublicationCapacity)?
                else {
                    continue;
                };
                let Some(frame) = retired_frame
                    .prepare_detached_virtual_row_subtree(&tree)
                    .map_err(|_| AuthoringError::PublicationCapacity)?
                else {
                    continue;
                };
                if rows
                    .iter()
                    .any(|prepared| prepared.overlaps_retired_nodes(tree.nodes()))
                    || lists.iter().any(|list| {
                        list.rows
                            .iter()
                            .any(|prepared| prepared.overlaps_retired_nodes(tree.nodes()))
                    })
                {
                    continue;
                }
                rows.push(PreparedVirtualRowSource::Active {
                    membership: *membership,
                    tree,
                    frame,
                });
            }
            let keep_from = rows
                .len()
                .saturating_sub(replacement_window.keep_alive_budget);
            if keep_from > 0 {
                rows.drain(..keep_from);
            }
            if reattachments.is_empty() && rows.is_empty() {
                continue;
            }
            if !rows.is_empty() {
                replacement_window
                    .prepare_detached_capacity(rows.len())
                    .map_err(|_| AuthoringError::PublicationCapacity)?;
            }
            lists.push(PreparedVirtualListRowHandoff {
                element,
                reattachments,
                rows,
            });
        }
        Ok(Self { lists })
    }

    fn apply(self, retired: &mut WindowUiPublication, replacement: &mut WindowUiPublication) {
        let DetachedWindowUiCandidate {
            tree: retired_tree,
            frame: retired_frame,
            virtual_windows: retired_windows,
            view_placement_elements: _,
            physical_pending: _,
            physical_geometry_pending: _,
            controlled_text_layout_pending: _,
        } = &mut retired.candidate;
        let DetachedWindowUiCandidate {
            tree: replacement_tree,
            frame: replacement_frame,
            virtual_windows: replacement_windows,
            view_placement_elements: _,
            physical_pending: _,
            physical_geometry_pending: _,
            controlled_text_layout_pending: _,
        } = &mut replacement.candidate;
        for prepared in self.lists {
            let retired_window = retired_windows
                .get_mut(&prepared.element)
                .expect("a committed virtual handoff retains the retired list product");
            let replacement_window = replacement_windows
                .get_mut(&prepared.element)
                .expect("a committed virtual handoff retains the replacement list product");
            for prepared in prepared.reattachments {
                let row = retired_window
                    .detached_archive_mut()
                    .take_exact(prepared.membership)
                    .expect("a prepared reattached row remains in exact retired custody");
                let (membership, tree, frame) = row.into_parts();
                assert_eq!(
                    membership, prepared.membership,
                    "a prepared reattachment consumes its exact row membership"
                );
                assert!(
                    replacement_frame.can_reattach_virtual_row_subtree(&prepared.tree, &frame),
                    "a committed virtual row frame target retains its prepared compatibility"
                );
                replacement_tree.reattach_virtual_row_subtree(prepared.tree, tree);
                drop(frame);
            }
            for source in prepared.rows {
                let row = match source {
                    PreparedVirtualRowSource::Archived(membership) => retired_window
                        .detached_archive_mut()
                        .take_exact(membership)
                        .expect("a prepared archived row remains in exact retired custody"),
                    PreparedVirtualRowSource::Active {
                        membership,
                        tree,
                        frame,
                    } => {
                        let tree = retired_tree.take_detached_virtual_row_subtree(tree);
                        let frame = retired_frame.take_detached_virtual_row_subtree(frame);
                        DetachedVirtualRow::new(membership, tree, frame)
                    }
                };
                replacement_window.detached_archive_mut().push_prepared(row);
            }
            debug_assert!(
                replacement_window.detached_archive().len() <= replacement_window.keep_alive_budget
            );
        }
    }
}

impl WindowUiPublication {
    #[allow(dead_code)]
    fn capture_placement_authoring_snapshot(
        &self,
    ) -> Result<CurrentPlacementAuthoringSnapshot<'_>, AuthoringError> {
        CurrentPlacementAuthoringSnapshot::new(
            self.id,
            self.window_scope,
            &self.placements,
            &self.placement_authoring_seeds,
            &self.interaction_targets,
            self._element_state.canonical_key_identities(),
            self.capture_virtual_window_render_seeds()?,
            PlacementAuthoringSnapshotSeal::new(),
        )
    }

    fn prepare_preserved_window_ui_shell(
        &self,
        app: &Application,
        target_publication: WindowPublicationId,
        root_binding: ViewPlacementBinding,
        source_placements: Vec<ViewPlacementId>,
        mut construction: Option<&mut WindowUiConstructionWork>,
    ) -> Result<Option<PreparedPreservedWindowUiShell>, AuthoringError> {
        if target_publication == self.id || self.candidate.tree.base_root() != Some(self.root) {
            return Err(WindowPublicationError::PlacementPlanMismatch {
                publication: target_publication,
            }
            .into());
        }
        let Some(environment) = self.candidate.frame.environment.as_ref() else {
            return Ok(None);
        };
        if environment
            .is_stale(app)
            .map_err(WindowPublicationError::from)?
        {
            return Ok(None);
        }
        if self.retained_field_inventory(None) != WindowUiProductInventory::Complete {
            return Ok(None);
        }
        if !self.overlay_focus_restores.is_empty()
            || self.candidate.tree.layer_ids_in_paint_order().len() != 1
        {
            return Ok(None);
        }
        let mut source_set = HashSet::new();
        source_set
            .try_reserve(source_placements.len())
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        source_set.extend(source_placements.iter().copied());
        if source_set.len() != source_placements.len()
            || !source_set.contains(&root_binding.placement)
        {
            return Err(WindowPublicationError::PlacementPlanMismatch {
                publication: target_publication,
            }
            .into());
        }

        let mut source_elements = HashSet::new();
        for placement in &source_placements {
            let Some(elements) = self.candidate.view_placement_elements.members(*placement) else {
                return Err(WindowPublicationError::PlacementPlanMismatch {
                    publication: target_publication,
                }
                .into());
            };
            source_elements
                .try_reserve(elements.len())
                .map_err(|_| AuthoringError::PublicationCapacity)?;
            for &element in elements {
                if !source_elements.insert(element) {
                    return Err(WindowPublicationError::PlacementPlanMismatch {
                        publication: target_publication,
                    }
                    .into());
                }
            }
        }

        let mut physical_elements = HashSet::new();
        physical_elements
            .try_reserve(self.candidate.frame.instances.iter().count())
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        physical_elements.extend(
            self.candidate
                .frame
                .instances
                .iter()
                .map(|(_, record)| record.element),
        );
        let mut logical_source_elements = HashSet::new();
        logical_source_elements
            .try_reserve(source_placements.len())
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        for placement in &source_placements {
            let Some(seed) = self.placement_authoring_seeds.get(placement) else {
                return Err(WindowPublicationError::PlacementPlanMismatch {
                    publication: target_publication,
                }
                .into());
            };
            logical_source_elements.insert(seed.element);
        }
        if source_elements.iter().any(|element| {
            !physical_elements.contains(element) && !logical_source_elements.contains(element)
        }) {
            return Ok(None);
        }
        let mut physical_source_elements = HashSet::new();
        physical_source_elements
            .try_reserve(source_elements.len())
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        physical_source_elements.extend(
            source_elements
                .iter()
                .copied()
                .filter(|element| physical_elements.contains(element)),
        );

        let root_children = self.candidate.tree.children_ref(self.root);
        let frame_root_children = self
            .candidate
            .frame
            .children
            .get(self.root)
            .map_or(&[][..], AsRef::as_ref);
        if root_children != frame_root_children {
            return Err(WindowPublicationError::PlacementPlanMismatch {
                publication: target_publication,
            }
            .into());
        }
        let mut preserved_elements = HashSet::new();
        preserved_elements
            .try_reserve(self.candidate.frame.instances.iter().count())
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        let mut holes = 0_usize;
        let mut hole_node = None;
        let mut base_children = Vec::new();
        base_children
            .try_reserve_exact(root_children.len())
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        for &child in root_children {
            base_children.push(self.candidate.capture_preserved_window_element_shell(
                child,
                &physical_source_elements,
                &mut preserved_elements,
                &mut holes,
                &mut hole_node,
                construction.as_deref_mut(),
            )?);
        }
        let Some(hole_node) = hole_node else {
            return Ok(None);
        };
        if holes != 1 {
            return Ok(None);
        }
        let mut attached_source_elements = HashSet::new();
        attached_source_elements
            .try_reserve(physical_source_elements.len())
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        self.candidate
            .collect_attached_subtree_elements(hole_node, &mut attached_source_elements)?;
        if attached_source_elements != physical_source_elements {
            return Ok(None);
        }

        let mut preserved_key_identities = HashMap::new();
        preserved_key_identities
            .try_reserve(preserved_elements.len())
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        for &element in &preserved_elements {
            if let Some(identity) = self._element_state.canonical_key_identities().get(&element) {
                preserved_key_identities.insert(element, identity.clone());
            }
        }
        let (activation_handlers, overlay_dismiss_handlers, text_edit_handlers) = self
            .candidate
            .tree
            .capture_handler_bindings_excluding_elements(&source_elements)?;

        let mut preserved_placements_by_element = Vec::new();
        preserved_placements_by_element
            .try_reserve_exact(self.placements.len().saturating_sub(source_set.len()))
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        preserved_placements_by_element.extend(self.placements.iter().filter_map(
            |(element, binding)| {
                (!source_set.contains(&binding.placement)).then_some((element.0, binding.placement))
            },
        ));
        preserved_placements_by_element.sort_unstable_by_key(|(element, _)| *element);
        let mut preserved_placements = Vec::new();
        preserved_placements
            .try_reserve_exact(preserved_placements_by_element.len())
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        preserved_placements.extend(
            preserved_placements_by_element
                .into_iter()
                .map(|(_, placement)| placement),
        );
        preserved_placements.dedup();

        let mut placements = HashMap::new();
        placements
            .try_reserve(preserved_placements.len())
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        placements.extend(self.placements.iter().filter_map(|(&element, &binding)| {
            (!source_set.contains(&binding.placement)).then_some((element, binding))
        }));

        let mut placement_authoring_seeds = HashMap::new();
        placement_authoring_seeds
            .try_reserve(preserved_placements.len())
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        for (&placement, seed) in &self.placement_authoring_seeds {
            if source_set.contains(&placement) {
                continue;
            }
            let mut seed = seed.clone();
            seed.publication = target_publication;
            placement_authoring_seeds.insert(placement, seed);
        }

        let interaction_targets = self
            .interaction_targets
            .excluding_elements(&source_elements)
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        let view_placement_elements = self
            .candidate
            .view_placement_elements
            .preserving_placements(&source_set)
            .map_err(|_| AuthoringError::PublicationCapacity)?;

        let current_virtual_window_seeds = self.capture_virtual_window_render_seeds()?;
        let mut virtual_windows = HashMap::new();
        let mut virtual_window_seeds = HashMap::new();
        let mut virtual_list_states = HashMap::new();
        virtual_windows
            .try_reserve(self.candidate.virtual_windows.len())
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        virtual_window_seeds
            .try_reserve(current_virtual_window_seeds.len())
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        virtual_list_states
            .try_reserve(current_virtual_window_seeds.len())
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        for (&element, product) in &self.candidate.virtual_windows {
            if source_set.contains(&product.binding.placement) {
                continue;
            }
            virtual_windows.insert(element, product.fork_for_publication(target_publication));
            let seed = current_virtual_window_seeds.get(&element).ok_or(
                AuthoringError::VirtualListReceiverStateMismatch {
                    placement: product.binding.placement,
                },
            )?;
            virtual_window_seeds.insert(element, seed.clone());
            let state = self._element_state.virtual_list_state(element).ok_or(
                AuthoringError::VirtualListReceiverStateMismatch {
                    placement: product.binding.placement,
                },
            )?;
            virtual_list_states.insert(element, state.clone());
        }

        Ok(Some(PreparedPreservedWindowUiShell {
            source_publication: self.id,
            target_publication,
            platform_window: self.platform_window,
            window_scope: self.window_scope,
            bounds: self.bounds,
            root_name: Arc::clone(&self.root_name),
            environment: environment.clone(),
            root_element: self
                .placement_authoring_seeds
                .get(&root_binding.placement)
                .ok_or(WindowPublicationError::PlacementPlanMismatch {
                    publication: target_publication,
                })?
                .element,
            root_binding,
            source_placements,
            preserved_placements,
            preserved_elements,
            preserved_key_identities,
            base_children,
            hole_node,
            placements,
            placement_authoring_seeds,
            interaction_targets,
            view_placement_elements,
            virtual_windows,
            virtual_window_seeds,
            virtual_list_states,
            activation_handlers,
            overlay_dismiss_handlers,
            text_edit_handlers,
        }))
    }

    /// Compose a complete detached Window candidate from a root placement patch.
    ///
    /// This deliberately accepts only a patch whose source closure covers every current
    /// placement. A nested patch cannot be mounted as a complete Window because doing so would
    /// silently discard preserved siblings. The returned candidate keeps the reused root route
    /// and target draft borrowed until a later publication seam consumes the runtime plan.
    #[allow(dead_code)]
    fn compose_complete_placement_patch<'source, 'route, 'draft>(
        &'source self,
        app: &Application,
        frame_scope: &mut WindowPublicationFrameScope,
        patch: PreparedPlacementAuthoringPatch<'route, 'draft>,
        mut construction: Option<&mut WindowUiConstructionWork>,
    ) -> Result<PreparedCompletePlacementWindowUiBuild<'source, 'route, 'draft>, AuthoringError>
    {
        let complete = patch.into_complete_window_lowering(self.placements.len())?;
        if complete.source_publication != self.id
            || complete.window_scope != self.window_scope
            || complete.draft.id() != complete.target_publication
        {
            return Err(WindowPublicationError::PlacementPlanMismatch {
                publication: complete.target_publication,
            }
            .into());
        }

        let Some(source_seed) = self
            .placement_authoring_seeds
            .get(&complete.root_binding.placement)
        else {
            return Err(WindowPublicationError::PlacementPlanMismatch {
                publication: complete.target_publication,
            }
            .into());
        };
        if source_seed.publication != self.id
            || source_seed.window_scope != self.window_scope
            || source_seed.element != complete.root_element
            || source_seed.binding != complete.root_binding
            || source_seed.context_placement
                != crate::interaction_snapshot::InteractionPlacement::WindowRoot
        {
            return Err(WindowPublicationError::PlacementPlanMismatch {
                publication: complete.target_publication,
            }
            .into());
        }
        let cleanup_guard = complete
            .draft
            .sibling_cleanup_guard_from_publication_frame(frame_scope)?;

        let CompleteWindowPlacementLowering {
            root_route,
            draft,
            source_publication,
            target_publication,
            window_scope,
            environment,
            bounds,
            root_element,
            root_binding,
            rebuilt,
            new,
            retired,
            element_state,
            lowering,
        } = complete;
        let WindowLoweringProduct {
            elements: lowered_elements,
            overlays,
            placements,
            virtual_windows,
            view_placement_elements,
            interaction_targets,
            attempts,
            pending_handlers,
            pending_subscriptions,
            handler_advertisements,
            placement_authoring_seeds,
            placement_authoring_routes,
        } = lowering;

        if placements.len() != rebuilt.len() + new.len()
            || !placements.values().any(|binding| *binding == root_binding)
        {
            return Err(WindowPublicationError::PlacementPlanMismatch {
                publication: target_publication,
            }
            .into());
        }

        let frame_id = app.frame_id();
        let theme = environment.theme().snapshot();
        let mut build =
            DetachedWindowUiBuild::with_prepared_element_state(cleanup_guard, element_state);
        build.install_runtime_parts(
            attempts,
            pending_handlers,
            pending_subscriptions,
            handler_advertisements,
        );
        build.install_placement_authoring_routes(placement_authoring_routes);
        build.install_virtual_windows(virtual_windows);
        build.install_view_placement_elements(view_placement_elements);
        validate_publication_environment(app, self.platform_window, draft, &environment)?;
        build.install_environment(environment);
        let accessibility_hook_kinds = crate::declarative::AccessibilityHookKinds::from_app(app);
        let (mounted_root, overlay_focus_restores, scroll_bindings) =
            mount_detached_window_lowering(
                &mut build,
                self.platform_window,
                bounds,
                self.root_name.as_ref(),
                frame_id,
                accessibility_hook_kinds,
                lowered_elements
                    .into_iter()
                    .map(crate::declarative::DetachedMountElement::Authored)
                    .collect(),
                overlays,
                &theme,
                construction.as_deref_mut(),
            )?;
        build.finish_product(
            target_publication,
            app.code_epoch(),
            self.platform_window,
            window_scope,
            bounds,
            Arc::clone(&self.root_name),
            mounted_root,
            placements,
            placement_authoring_seeds,
            interaction_targets,
            overlay_focus_restores,
            scroll_bindings,
            construction,
        );
        if build.product_mut().retained_field_inventory(None) != WindowUiProductInventory::Complete
        {
            return Err(WindowPublicationError::PublicationRetentionFailed {
                publication: target_publication,
            }
            .into());
        }

        Ok(PreparedCompletePlacementWindowUiBuild {
            _source: self,
            source_publication,
            target_publication,
            window_scope,
            root_element,
            root_binding,
            rebuilt,
            new,
            retired,
            root_route,
            _draft: draft,
            build,
        })
    }

    fn capture_virtual_window_render_seeds(
        &self,
    ) -> Result<HashMap<crate::GlobalElementId, VirtualWindowRenderSeed>, AuthoringError> {
        let mut seeds = HashMap::new();
        seeds
            .try_reserve(self.candidate.virtual_windows.len())
            .map_err(|_| AuthoringError::PublicationCapacity)?;

        for (&element, product) in &self.candidate.virtual_windows {
            if product.binding.publication != self.id
                || product.binding.element != element
                || !product.has_exact_rendered_membership()
                || !self
                    .candidate
                    .view_placement_elements
                    .contains(product.binding.placement, element)
            {
                continue;
            }
            let Some(node) = self.candidate.frame.instances.node_for_element(element) else {
                continue;
            };
            let is_current_virtual_list =
                self.candidate
                    .frame
                    .instances
                    .get(node)
                    .is_some_and(|record| {
                        matches!(
                            &record.instance,
                            crate::declarative::frame::ElementInstance::VirtualList(_)
                                if record.element == element
                        )
                    });
            if !is_current_virtual_list {
                continue;
            }
            let Some(state) = self
                ._element_state
                .virtual_list_state(element)
                .filter(|state| {
                    state.items_revision == product.items_revision
                        && state.key_cache == product.geometry.key_cache
                        && state.metrics.mode() == product.geometry.measure_mode
                        && state.metrics.count() == product.item_count
                        && state.metrics.estimate() == product.geometry.estimate_row_height
                        && state.metrics.gap() == product.geometry.gap
                        && state.metrics.scroll_margin() == product.geometry.scroll_margin
                })
            else {
                return Err(AuthoringError::VirtualListReceiverStateMismatch {
                    placement: product.binding.placement,
                });
            };
            let extent = state.extent_snapshot();
            let Some(placement) =
                state.placement_seed(product.geometry.axis, product.keys.as_ref())
            else {
                return Err(AuthoringError::VirtualListReceiverStateMismatch {
                    placement: product.binding.placement,
                });
            };
            let output = self
                .candidate
                .frame
                .instances
                .get(node)
                .and_then(|_| self.candidate.tree.virtual_list_prepaint_window(node))
                .filter(|output| {
                    let expected_effective_overscan = product
                        .geometry
                        .rendered_range
                        .map(|range| range.overscan)
                        .unwrap_or(product.geometry.requested_overscan);
                    output.element == element
                        && output.binding == Some(product.binding)
                        && output.axis == product.geometry.axis
                        && output.len == product.item_count
                        && output.items_revision == product.items_revision
                        && output.measure_mode == product.geometry.measure_mode
                        && output.render_extent_revision == product.geometry.extent_revision
                        && output.extent_revision == extent.extent_revision()
                        && output.overscan == expected_effective_overscan
                        && output.estimate_row_height == product.geometry.estimate_row_height
                        && output.gap == product.geometry.gap
                        && output.scroll_margin == product.geometry.scroll_margin
                        && output.rendered_range == product.geometry.rendered_range
                })
                .copied();
            let requested_range = output.and_then(|output| {
                output.window_range.map(|range| {
                    crate::virtual_list::SealedVirtualRange::new(
                        range,
                        output.items_revision,
                        output.extent_revision,
                    )
                })
            });
            seeds.insert(
                element,
                product
                    .render_seed(requested_range, extent, placement)
                    .with_environment(
                        self.candidate
                            .frame
                            .environment
                            .as_ref()
                            .map(PublishedEnvironment::cache_key),
                    ),
            );
        }
        Ok(seeds)
    }

    fn retained_field_inventory(
        &self,
        visits: Option<&mut WindowUiInventoryVisits>,
    ) -> WindowUiProductInventory {
        self.retained_field_inventory_with_frame_proof(visits, None, RetainedInventoryMode::Full)
    }

    fn retained_field_inventory_for_normal_phase(
        &self,
        visits: Option<&mut WindowUiInventoryVisits>,
    ) -> WindowUiProductInventory {
        self.retained_field_inventory_with_frame_proof(
            visits,
            self.candidate.frame.data_proof(),
            RetainedInventoryMode::NormalPhase,
        )
    }

    fn retained_field_inventory_with_frame_proof(
        &self,
        visits: Option<&mut WindowUiInventoryVisits>,
        frame_proof: Option<FrameDataProof<'_>>,
        mode: RetainedInventoryMode,
    ) -> WindowUiProductInventory {
        let Self {
            id,
            code_epoch,
            platform_window,
            window_scope,
            bounds,
            root_name,
            candidate,
            root,
            placements,
            placement_authoring_seeds,
            interaction_targets,
            overlay_focus_restores,
            _element_state: element_state,
            scroll_bindings,
            retention,
        } = self;
        let _ = (id, code_epoch, platform_window, window_scope, bounds, root);
        let _: &Arc<str> = root_name;
        let _: &WindowUiRetention = retention;
        retained_product_inventory_with_frame_proof(
            *id,
            *window_scope,
            candidate,
            placements,
            placement_authoring_seeds,
            interaction_targets,
            overlay_focus_restores,
            element_state,
            scroll_bindings,
            visits,
            None,
            frame_proof,
            mode,
        )
    }

    fn into_detached_with_retention(self) -> (DetachedWindowUiPublication, WindowUiRetention) {
        let Self {
            id,
            code_epoch,
            platform_window,
            window_scope,
            bounds,
            root_name,
            candidate,
            root,
            placements,
            placement_authoring_seeds,
            interaction_targets,
            overlay_focus_restores,
            _element_state: element_state,
            scroll_bindings,
            retention,
        } = self;
        (
            DetachedWindowUiPublication {
                id,
                code_epoch,
                platform_window,
                window_scope,
                bounds,
                root_name,
                candidate,
                root,
                placements,
                placement_authoring_seeds,
                interaction_targets,
                overlay_focus_restores,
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
        let focused_node = self.candidate.tree.focus();
        let focus = focused_node.and_then(|node| self.candidate.exact_focus_target_at_node(node));
        let restore = focused_node.and_then(|focus| {
            self.overlay_focus_restores.iter().rev().find(|restore| {
                self.candidate
                    .tree
                    .is_descendant(restore.content_root, focus)
            })
        });
        let focus_fallback = restore.and_then(|restore| {
            self.candidate
                .stable_focusable_descendant_for_scope(restore.restore_focus_scope)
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
            focus_fallback,
            restore.is_some(),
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
    fn capture_preserved_window_element_shell(
        &self,
        node: NodeId,
        source_elements: &HashSet<crate::GlobalElementId>,
        preserved_elements: &mut HashSet<crate::GlobalElementId>,
        holes: &mut usize,
        hole_node: &mut Option<NodeId>,
        mut construction: Option<&mut WindowUiConstructionWork>,
    ) -> Result<PreservedWindowElementShell, AuthoringError> {
        let record =
            self.frame
                .instances
                .get(node)
                .ok_or(AuthoringError::InvalidVirtualListSpec {
                    reason: "the current tree and frame disagree while capturing a placement shell",
                })?;
        if source_elements.contains(&record.element) {
            *holes = holes.saturating_add(1);
            if hole_node.replace(node).is_some() {
                return Err(AuthoringError::InvalidVirtualListSpec {
                    reason: "one placement closure cannot occupy multiple base-tree holes",
                });
            }
            return Ok(PreservedWindowElementShell::Hole);
        }
        if (!self.frame.instances.is_shared(node)
            && record
                .instance
                .clone_publication_shell_kind()
                .inspect(|_| {
                    if let Some(work) = construction.as_deref_mut() {
                        work.shell_probe_kind_clones =
                            work.shell_probe_kind_clones.saturating_add(1);
                    }
                })
                .is_none())
            || !preserved_elements.insert(record.element)
        {
            return Err(AuthoringError::InvalidVirtualListSpec {
                reason: "the current placement shell is not uniquely reconstructible",
            });
        }
        let tree_children = self.tree.children_ref(node);
        let frame_children = self.frame.children.get(node).map_or(&[][..], AsRef::as_ref);
        if tree_children != frame_children {
            return Err(AuthoringError::InvalidVirtualListSpec {
                reason: "the current tree and frame child topology disagree",
            });
        }
        let mut children = Vec::new();
        children
            .try_reserve_exact(tree_children.len())
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        for &child in tree_children {
            children.push(self.capture_preserved_window_element_shell(
                child,
                source_elements,
                preserved_elements,
                holes,
                hole_node,
                construction.as_deref_mut(),
            )?);
        }
        let record = self
            .frame
            .instances
            .pin(node)
            .expect("the captured frame record remains present");
        if !record.is_shared()
            && let Some(work) = construction
        {
            work.preserved_record_clones = work.preserved_record_clones.saturating_add(1);
        }
        let parent = if record.is_shared() {
            let parent_node = self.tree.node_parent_in_layer_tree(node).ok_or(
                AuthoringError::InvalidVirtualListSpec {
                    reason: "a shared description has no enclosing context",
                },
            )?;
            if self.tree.base_root() == Some(parent_node) {
                let parent_record = self.frame.instances.get(parent_node).ok_or(
                    AuthoringError::InvalidVirtualListSpec {
                        reason: "the enclosing Window root has no record",
                    },
                )?;
                let mut expected = crate::element::StackProps::default();
                expected.layout.size.width = crate::element::Length::Fill;
                expected.layout.size.height = crate::element::Length::Fill;
                if !matches!(&parent_record.instance, crate::declarative::ElementInstance::Stack(props) if *props == expected)
                    || parent_record.inherited_foreground.is_some()
                    || parent_record.inherited_text_style.is_some()
                    || parent_record.semantics_decoration.is_some()
                    || parent_record.key_context.is_some()
                    || parent_record.layout_direction != fret_core::LayoutDirection::default()
                {
                    return Err(AuthoringError::InvalidVirtualListSpec {
                        reason: "a shared description requires the unchanged synthetic Window root",
                    });
                }
                Some(crate::declarative::SharedDescriptionParent::WindowRoot(
                    parent_record.element,
                ))
            } else {
                let parent = self.frame.instances.pin(parent_node).ok_or(
                    AuthoringError::InvalidVirtualListSpec {
                        reason: "the enclosing shared description is missing",
                    },
                )?;
                if !parent.is_shared() {
                    return Err(AuthoringError::InvalidVirtualListSpec {
                        reason: "a shared description cannot cross an owned enclosing context",
                    });
                }
                Some(crate::declarative::SharedDescriptionParent::Description(
                    parent,
                ))
            }
        } else {
            None
        };
        Ok(PreservedWindowElementShell::Element {
            kernel_source: (record.is_shared()
                && self.tree.can_prepare_kernel_transfer_from_source(
                    node,
                    crate::declarative::ElementRecord::new(
                        record.element,
                        record.instance.kernel_kind(),
                    ),
                ))
            .then_some(node),
            record,
            parent,
            children,
        })
    }

    fn collect_attached_subtree_elements(
        &self,
        node: NodeId,
        elements: &mut HashSet<crate::GlobalElementId>,
    ) -> Result<(), AuthoringError> {
        let record = self.frame.instances.get(node).ok_or(
            AuthoringError::InvalidVirtualListSpec {
                reason: "the current tree and frame disagree while validating a placement shell",
            },
        )?;
        if !elements.insert(record.element) {
            return Err(AuthoringError::InvalidVirtualListSpec {
                reason: "the current placement shell contains a duplicate element identity",
            });
        }
        let tree_children = self.tree.children_ref(node);
        let frame_children = self.frame.children.get(node).map_or(&[][..], AsRef::as_ref);
        if tree_children != frame_children {
            return Err(AuthoringError::InvalidVirtualListSpec {
                reason: "the current tree and frame child topology disagree",
            });
        }
        for &child in tree_children {
            self.collect_attached_subtree_elements(child, elements)?;
        }
        Ok(())
    }

    fn detached_focus_traversal_state(&self, node: NodeId) -> (bool, bool) {
        if let Some(record) = self.frame.instances.get(node) {
            let focusable = match &record.instance {
                crate::declarative::frame::ElementInstance::TextInput(_)
                | crate::declarative::frame::ElementInstance::TextArea(_)
                | crate::declarative::frame::ElementInstance::TextInputRegion(_) => true,
                crate::declarative::frame::ElementInstance::Pressable(props) => {
                    props.enabled && props.focusable
                }
                crate::declarative::frame::ElementInstance::Semantics(props) => {
                    props.focusable && !props.disabled && !props.hidden
                }
                _ => false,
            };
            let traverse_children = match &record.instance {
                crate::declarative::frame::ElementInstance::Pressable(props) => props.enabled,
                crate::declarative::frame::ElementInstance::InteractivityGate(props) => {
                    props.present && props.interactive
                }
                crate::declarative::frame::ElementInstance::Spinner(_) => false,
                _ => true,
            };
            return (focusable, traverse_children);
        }

        (false, true)
    }

    fn first_focusable_descendant_in_detached_frame(&self, root: NodeId) -> Option<NodeId> {
        let mut stack = vec![root];
        while let Some(node) = stack.pop() {
            let (focusable, traverse_children) = self.detached_focus_traversal_state(node);
            if focusable {
                return Some(node);
            }
            if traverse_children {
                stack.extend(self.tree.children_ref(node).iter().rev().copied());
            }
        }
        None
    }

    fn first_focusable_in_active_focus_layers(&self) -> Option<NodeId> {
        self.tree
            .active_focus_layer_roots_for_publication()
            .into_iter()
            .find_map(|root| self.first_focusable_descendant_in_detached_frame(root))
    }

    fn exact_focus_target_at_node(
        &self,
        node: NodeId,
    ) -> Option<(
        crate::GlobalElementId,
        crate::declarative::KernelElementKind,
    )> {
        if !self.tree.node_is_attached_to_layer_tree(node) {
            return None;
        }
        let retained = self.tree.node_element_record(node)?;
        let frame_record = self.frame.instances.get(node)?;
        if frame_record.element != retained.element()
            || frame_record.instance.kernel_kind() != retained.kind()
            || self.frame.instances.node_for_element(retained.element()) != Some(node)
            || !frame_record
                .instance
                .allows_focus_only_interaction_patch_target()
        {
            return None;
        }
        Some((retained.element(), retained.kind()))
    }

    fn stable_focusable_descendant_for_scope(
        &self,
        scope: crate::GlobalElementId,
    ) -> Option<(
        crate::GlobalElementId,
        crate::declarative::KernelElementKind,
    )> {
        let scope = self.frame.instances.node_for_element(scope)?;
        let focus = self.first_focusable_descendant_in_detached_frame(scope)?;
        self.exact_focus_target_at_node(focus)
    }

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
    focus: PreparedFocusPatch,
    scroll: Vec<PreparedScrollWrite>,
}

enum PreparedFocusPatch {
    PreserveCandidate,
    Set(Option<NodeId>),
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
        let focus = if let Some(focus) = focus {
            PreparedFocusPatch::Set(Some(focus))
        } else if let Some(fallback) = snapshot
            .focus_fallback_for_candidate(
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
            })
        {
            PreparedFocusPatch::Set(Some(fallback))
        } else if snapshot.should_fallback_focus_to_active_layer() {
            PreparedFocusPatch::Set(product.candidate.first_focusable_in_active_focus_layers())
        } else {
            PreparedFocusPatch::PreserveCandidate
        };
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
        match self.focus {
            PreparedFocusPatch::PreserveCandidate => {}
            PreparedFocusPatch::Set(focus) => self
                .product
                .candidate
                .tree
                .set_focus_unchecked(focus, "prepared interaction patch"),
        }
    }
}

/// Owned, code-free inspection data for one current Window publication.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowUiSnapshot {
    publication: WindowPublicationId,
    root: NodeId,
    children: Vec<NodeId>,
    child_elements: Vec<Option<crate::GlobalElementId>>,
    focused_test_id: Option<Arc<str>>,
    published_test_ids: Vec<Arc<str>>,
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

    /// Return the stable author-facing test identity of the focused element, when present.
    pub fn focused_test_id(&self) -> Option<&str> {
        self.focused_test_id.as_deref()
    }

    /// Return stable author-facing test identities in published tree pre-order.
    pub fn published_test_ids(&self) -> &[Arc<str>] {
        &self.published_test_ids
    }
}

/// Owned, code-free observations of one explicitly selected UI publication.
///
/// Selection by ID does not authenticate a current head or grant execution authority. The
/// count-only projection contains no borrowed product or retained description pins.
#[doc(hidden)]
#[derive(Debug, Clone)]
pub struct WindowUiPublicationElements {
    publication: WindowPublicationId,
    platform_window: AppWindowId,
    window_scope: fret_runtime::resource::ScopeId,
    root: NodeId,
    record_count: usize,
    inspection: Option<WindowUiElementInspection>,
}

impl WindowUiPublicationElements {
    pub const fn publication_id(&self) -> WindowPublicationId {
        self.publication
    }

    pub const fn platform_window(&self) -> AppWindowId {
        self.platform_window
    }

    pub const fn window_scope(&self) -> fret_runtime::resource::ScopeId {
        self.window_scope
    }

    /// The synthetic Window scaffold, included in the occupied record count and full inspection.
    pub const fn root(&self) -> NodeId {
        self.root
    }

    /// Actual occupied frame records, including retained records not attached to a layer root.
    /// A diagnostic graph walk must establish mounted membership separately.
    pub const fn record_count(&self) -> usize {
        self.record_count
    }

    pub fn inspection(&self) -> Option<&WindowUiElementInspection> {
        self.inspection.as_ref()
    }
}

/// Owned, code-free element inspection for one selected Window publication.
#[doc(hidden)]
#[derive(Debug, Clone)]
pub struct WindowUiElementInspection {
    publication: WindowPublicationId,
    roots: Vec<NodeId>,
    nodes: HashMap<NodeId, WindowUiElementInspectionNode>,
}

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
#[doc(hidden)]
#[derive(Debug, Clone)]
pub struct WindowUiElementInspectionNode {
    node: NodeId,
    element: crate::GlobalElementId,
    kind: &'static str,
    layout: crate::element::LayoutStyle,
    opacity: Option<f32>,
    test_id: Option<Arc<str>>,
    text: Option<Arc<str>>,
    text_color: Option<fret_core::Color>,
    children: Vec<NodeId>,
    actual_tree_matches: bool,
    is_attached: bool,
}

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

    pub fn test_id(&self) -> Option<&str> {
        self.test_id.as_deref()
    }

    /// Plain Text content from the occupied frame record, without resolving inherited style.
    pub fn text(&self) -> Option<&str> {
        self.text.as_deref()
    }

    /// The explicit plain Text color, if set; other element kinds return None.
    pub const fn text_color(&self) -> Option<fret_core::Color> {
        self.text_color
    }

    /// Ordered children in the selected publication's frame directory.
    pub fn children(&self) -> &[NodeId] {
        &self.children
    }

    /// The actual tree node and kernel match this element/kind and its complete child slice.
    /// This is an observation, not physical storage identity or execution authority.
    pub const fn actual_tree_matches(&self) -> bool {
        self.actual_tree_matches
    }

    /// Reachable through actual child edges from an installed layer root, including hidden layers.
    pub const fn is_attached(&self) -> bool {
        self.is_attached
    }
}

fn publication_element_inspection(
    product: &WindowUiPublication,
) -> Result<WindowUiElementInspection, AuthoringError> {
    let tree = &product.candidate.tree;
    let frame = &product.candidate.frame;
    let base_root = tree.base_root();
    let mut roots = tree.children(product.root);
    roots.extend(
        tree.visible_layer_roots_in_paint_order()
            .into_iter()
            .filter(|root| Some(*root) != base_root),
    );
    // Traverse the actual layer forest once. Parent pointers or the frame directory alone do
    // not establish attachment, and repeating a root walk per record would be quadratic.
    let attached = tree
        .attached_nodes_for_kernel_handoff()
        .map_err(|_| AuthoringError::PublicationCapacity)?;
    let mut nodes = HashMap::new();
    nodes
        .try_reserve(frame.instances.len())
        .map_err(|_| AuthoringError::PublicationCapacity)?;
    for (node, record) in frame.instances.iter() {
        let frame_children = frame.children.get(node);
        let mut children = Vec::new();
        children
            .try_reserve_exact(frame_children.map_or(0, |children| children.len()))
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        if let Some(frame_children) = frame_children {
            children.extend_from_slice(frame_children);
        }
        let opacity = match &record.instance {
            ElementInstance::Opacity(props) => Some(props.opacity),
            _ => None,
        };
        let (text, text_color) = match &record.instance {
            ElementInstance::Text(props) => (Some(Arc::clone(&props.text)), props.color),
            _ => (None, None),
        };
        let actual_tree_matches = tree.debug_node_element(node) == Some(record.element)
            && tree.node_element_record(node).is_some_and(|actual| {
                actual.element() == record.element && actual.kind() == record.instance.kernel_kind()
            })
            && frame_children.is_some_and(|children| tree.children_ref(node) == children.as_ref());
        nodes.insert(
            node,
            WindowUiElementInspectionNode {
                node,
                element: record.element,
                kind: record.instance.kind_name(),
                layout: layout_style_for_instance(&record.instance),
                opacity,
                test_id: crate::declarative::frame::effective_test_id_arc_for_record(record)
                    .cloned(),
                text,
                text_color,
                children,
                actual_tree_matches,
                is_attached: attached.contains(&node),
            },
        );
    }
    Ok(WindowUiElementInspection {
        publication: product.id,
        roots,
        nodes,
    })
}

/// Detached Window UI product store coordinated by `Application` publication heads.
pub struct WindowUiRuntime {
    authority: Option<WindowUiAuthority>,
    publications: HashMap<WindowPublicationId, WindowUiPublication>,
    placement_authoring_routes: HashMap<ViewPlacementId, CountedViewPlacementAuthoringRoute>,
    placement_routes_released_scopes: HashSet<fret_runtime::resource::ScopeId>,
    resource_cleanup_failure: Option<(fret_runtime::resource::ScopeId, WindowPublicationId)>,
}

/// Move-only custody for the source UI product of a selective publication.
///
/// The source is removed from the publication map only while this guard owns it.  Dropping the
/// guard before the head swap restores the exact source product; consuming it after the swap is
/// the only way to hand the product to retirement.  The map reserves one extra slot up front so
/// the restoration path does not need a fallible allocation.
#[must_use = "a source UI product transfer must be restored or consumed after the head swap"]
struct SourceWindowUiProductTransfer<'a> {
    publications: &'a mut HashMap<WindowPublicationId, WindowUiPublication>,
    publication: WindowPublicationId,
    product: Option<WindowUiPublication>,
    committed: bool,
}

impl<'a> SourceWindowUiProductTransfer<'a> {
    fn take(
        publications: &'a mut HashMap<WindowPublicationId, WindowUiPublication>,
        publication: WindowPublicationId,
        platform_window: AppWindowId,
        window_scope: fret_runtime::resource::ScopeId,
    ) -> Result<Self, AuthoringError> {
        publications
            .try_reserve(1)
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        let Some(product) = publications.remove(&publication) else {
            return Err(AuthoringError::MissingWindowPublication { publication });
        };
        if product.platform_window != platform_window || product.window_scope != window_scope {
            let replaced = publications.insert(publication, product);
            debug_assert!(replaced.is_none());
            if let Some(replaced) = replaced {
                // The map was authenticated before this transfer; a replacement here means the
                // internal publication invariant was already broken.  Do not run unknown UI
                // destructors while reporting that invariant failure.
                std::mem::forget(replaced);
            }
            return Err(WindowPublicationError::PlacementPlanMismatch { publication }.into());
        }
        Ok(Self {
            publications,
            publication,
            product: Some(product),
            committed: false,
        })
    }

    fn source(&self) -> &WindowUiPublication {
        self.product
            .as_ref()
            .expect("a live source transfer retains its source product")
    }

    fn publications_mut(&mut self) -> &mut HashMap<WindowPublicationId, WindowUiPublication> {
        self.publications
    }

    /// Consume the source only after the runtime head swap has completed.
    fn take_after_head_swap(mut self) -> WindowUiPublication {
        self.committed = true;
        self.product
            .take()
            .expect("a source transfer can be consumed exactly once")
    }
}

impl Drop for SourceWindowUiProductTransfer<'_> {
    fn drop(&mut self) {
        if self.committed {
            return;
        }
        let Some(product) = self.product.take() else {
            return;
        };
        let replaced = self.publications.insert(self.publication, product);
        debug_assert!(
            replaced.is_none(),
            "a precommit source transfer must restore the exact vacant publication slot"
        );
        if let Some(replaced) = replaced {
            // The replacement would be an internal ABA violation.  The source product must not
            // run arbitrary Drop glue while the recovery path is still being established.
            std::mem::forget(replaced);
        }
    }
}

/// Lifecycle-owned Window UI products that borrow the application's sole UI authority.
///
/// The host lifecycle owns this store alongside its platform targets. It never acquires or drops
/// a second authority lease; every operation receives the exact lifecycle-owned authority.
#[doc(hidden)]
pub struct LifecycleWindowUiStore {
    publications: HashMap<WindowPublicationId, WindowUiPublication>,
    recovery_reporters: Vec<(WindowPublicationId, WindowPublicationSiblingCleanupReporter)>,
    root_authoring_routes: HashMap<AppWindowId, CountedWindowRootAuthoringRoute>,
    placement_authoring_routes: HashMap<ViewPlacementId, CountedViewPlacementAuthoringRoute>,
    frame_measurements: Option<FrameMeasurements>,
}

type CountedWindowRootAuthoringRoute =
    WindowRootAuthoringRoute<Box<dyn LifecycleWindowRootAuthoring>>;

trait LifecycleWindowRootAuthoring {
    #[allow(clippy::too_many_arguments)]
    fn publish(
        &mut self,
        publications: &mut HashMap<WindowPublicationId, WindowUiPublication>,
        recovery_reporters: &mut Vec<(
            WindowPublicationId,
            WindowPublicationSiblingCleanupReporter,
        )>,
        placement_authoring_routes: &mut HashMap<
            ViewPlacementId,
            CountedViewPlacementAuthoringRoute,
        >,
        app: &mut Application,
        services: &mut dyn UiServices,
        authority: &WindowUiAuthority,
        window: AppWindowId,
        bounds: Rect,
        root_name: &str,
        measurements: Option<&mut WindowUiFrameCosts>,
    ) -> Result<WindowPublicationId, AuthoringError>;
}

struct TypedLifecycleWindowRootAuthoring<V: View> {
    root: EntityId,
    _view: PhantomData<fn() -> V>,
}

struct LifecycleWindowRootElement<V: View> {
    root: EntityId,
    _view: PhantomData<fn() -> V>,
}

impl<V: View> IntoElement for LifecycleWindowRootElement<V> {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl<V: View> Element for LifecycleWindowRootElement<V> {
    fn lower(self, cx: &mut ElementLoweringCx<'_, '_, '_>, output: &mut ElementOutput<'_>) {
        cx.lower_lifecycle_root_view::<V>(self.root, output);
    }
}

impl<V: View> LifecycleWindowRootAuthoring for TypedLifecycleWindowRootAuthoring<V> {
    fn publish(
        &mut self,
        publications: &mut HashMap<WindowPublicationId, WindowUiPublication>,
        recovery_reporters: &mut Vec<(
            WindowPublicationId,
            WindowPublicationSiblingCleanupReporter,
        )>,
        placement_authoring_routes: &mut HashMap<
            ViewPlacementId,
            CountedViewPlacementAuthoringRoute,
        >,
        app: &mut Application,
        services: &mut dyn UiServices,
        authority: &WindowUiAuthority,
        window: AppWindowId,
        bounds: Rect,
        root_name: &str,
        measurements: Option<&mut WindowUiFrameCosts>,
    ) -> Result<WindowPublicationId, AuthoringError> {
        publish_window_into(
            publications,
            Some(recovery_reporters),
            placement_authoring_routes,
            app,
            services,
            Some(authority),
            window,
            bounds,
            root_name,
            measurements,
            LifecycleWindowRootElement::<V> {
                root: self.root,
                _view: PhantomData,
            },
        )
    }
}

/// Exact UI-product set prepared before one lifecycle-owned Window crosses runtime retirement.
///
/// The plan is move-only and retains no callbacks. A host port keeps it beside the lifecycle's
/// retirement token while runtime cleanup is pending, then consumes the same coordinates when
/// retirement completes.
#[doc(hidden)]
#[must_use = "a prepared lifecycle Window UI retirement must be polled or retained for recovery"]
pub struct PreparedLifecycleWindowUiRetirement {
    platform_window: AppWindowId,
    window_scope: fret_runtime::resource::ScopeId,
    expected_head: WindowPublicationId,
    publications: Vec<WindowPublicationId>,
    runtime_started: bool,
    root_route_released: bool,
    placement_routes_released: bool,
    ui_products_released: bool,
    resource_cleanup_failed: bool,
    recovery_required: bool,
    completed: bool,
}

/// One lifecycle-owned root and its code-free initial Window mounting inputs.
#[doc(hidden)]
#[must_use = "an initial Window UI member must enter one atomic batch or be returned"]
pub struct InitialWindowUiBatchMember<V: View, R = V, A = LifecycleTypedInitialWindowRoot<R>> {
    window: AppWindowId,
    bounds: Rect,
    root_name: Arc<str>,
    root: Entity<V>,
    _lifecycle: PhantomData<fn() -> (R, A)>,
}

impl<V: View, R, A> InitialWindowUiBatchMember<V, R, A> {
    pub fn new(
        window: AppWindowId,
        bounds: Rect,
        root_name: impl Into<Arc<str>>,
        root: Entity<V>,
    ) -> Self {
        Self {
            window,
            bounds,
            root_name: root_name.into(),
            root,
            _lifecycle: PhantomData,
        }
    }
}

mod initial_window_ui_static_batch_sealed {
    pub trait Sealed {}
}

/// Sealed static family accepted by the owner-crate heterogeneous startup publisher.
///
/// A single [`InitialWindowUiBatchMember`] is the terminal member. A heterogeneous prefix is
/// represented as `(head, tail)`, matching the runtime startup family without exposing dynamic
/// View erasure or another public root trait.
#[doc(hidden)]
pub trait InitialWindowUiStaticBatch: initial_window_ui_static_batch_sealed::Sealed {
    type RuntimeBatch: LifecycleInitialWindowStaticBatch;
    type Roots;
}

trait InitialWindowUiStaticBatchImplementation: initial_window_ui_static_batch_sealed::Sealed {
    type Roots;
    type Prepared: PreparedInitialWindowUiStaticBatch<Roots = Self::Roots>;

    const LEN: usize;

    fn matches(
        &self,
        authorization: &LifecycleInitialWindowBatchPublishAuthorization<'_>,
        offset: usize,
    ) -> bool;

    fn collect_windows(&self, windows: &mut Vec<AppWindowId>);

    fn into_roots(self) -> Self::Roots;

    fn prepare(
        self,
        app: &mut Application,
        authority: &WindowUiAuthority,
        products: &mut InitialWindowUiProductLedger,
        offset: usize,
    ) -> InitialWindowUiStaticPrepareOutcome<Self::Prepared, Self::Roots>;
}

impl<V, R, A> initial_window_ui_static_batch_sealed::Sealed for InitialWindowUiBatchMember<V, R, A>
where
    V: View,
    R: 'static,
    A: LifecycleInitialWindowRootAdapter<R, Root = Entity<V>>,
{
}

impl<V, R, A> InitialWindowUiStaticBatch for InitialWindowUiBatchMember<V, R, A>
where
    V: View,
    R: 'static,
    A: LifecycleInitialWindowRootAdapter<R, Root = Entity<V>>,
{
    type RuntimeBatch = LifecycleInitialWindowRequest<R, A>;
    type Roots = Entity<V>;
}

impl<H, R, A, T> initial_window_ui_static_batch_sealed::Sealed
    for (InitialWindowUiBatchMember<H, R, A>, T)
where
    H: View,
    R: 'static,
    A: LifecycleInitialWindowRootAdapter<R, Root = Entity<H>>,
    T: InitialWindowUiStaticBatch,
{
}

impl<H, R, A, T> InitialWindowUiStaticBatch for (InitialWindowUiBatchMember<H, R, A>, T)
where
    H: View,
    R: 'static,
    A: LifecycleInitialWindowRootAdapter<R, Root = Entity<H>>,
    T: InitialWindowUiStaticBatch,
{
    type RuntimeBatch = (LifecycleInitialWindowRequest<R, A>, T::RuntimeBatch);
    type Roots = (Entity<H>, T::Roots);
}

enum InitialWindowUiStaticBatchOutcome<R> {
    Rejected {
        roots: R,
        error: AuthoringError,
    },
    PrecommitRecoveryRequired {
        member: Option<usize>,
        error: AuthoringError,
    },
    Accepted(AcceptedInitialWindowPublicationBatch),
    RecoveryRequired(CommittedInitialWindowPublicationBatch),
}

/// Exact lifecycle receipt and UI-owned result for one sealed static heterogeneous batch.
#[doc(hidden)]
#[must_use = "the lifecycle must consume this exact static initial Window UI outcome"]
pub struct LifecycleInitialWindowUiStaticBatchOutcome<S>
where
    S: InitialWindowUiStaticBatch,
    S::RuntimeBatch: LifecycleInitialWindowStaticBatch<Roots = S::Roots>,
{
    receipt: Option<LifecycleInitialWindowBatchPublishReceipt>,
    outcome: Option<InitialWindowUiStaticBatchOutcome<S::Roots>>,
    published_test_ids: Option<Vec<(AppWindowId, Vec<Arc<str>>)>>,
}

struct FailClosedInitialWindowUiStaticRoots<S>
where
    S: InitialWindowUiStaticBatch,
    S::RuntimeBatch: LifecycleInitialWindowStaticBatch<Roots = S::Roots>,
{
    roots: Option<S::Roots>,
}

impl<S> FailClosedInitialWindowUiStaticRoots<S>
where
    S: InitialWindowUiStaticBatch,
    S::RuntimeBatch: LifecycleInitialWindowStaticBatch<Roots = S::Roots>,
{
    fn new(roots: S::Roots) -> Self {
        Self { roots: Some(roots) }
    }

    fn take(&mut self) -> S::Roots {
        self.roots
            .take()
            .expect("an active static initial Window transfer retains every typed root")
    }
}

impl<S> Drop for FailClosedInitialWindowUiStaticRoots<S>
where
    S: InitialWindowUiStaticBatch,
    S::RuntimeBatch: LifecycleInitialWindowStaticBatch<Roots = S::Roots>,
{
    fn drop(&mut self) {
        let Some(roots) = self.roots.take() else {
            return;
        };
        for root in S::RuntimeBatch::encode_roots(roots) {
            std::mem::forget(root);
        }
    }
}

impl<S> LifecycleInitialWindowUiStaticBatchOutcome<S>
where
    S: InitialWindowUiStaticBatch,
    S::RuntimeBatch: LifecycleInitialWindowStaticBatch<Roots = S::Roots>,
{
    /// Take optional stable test identities captured from this exact accepted initial batch.
    pub fn take_published_test_ids(&mut self) -> Option<Vec<(AppWindowId, Vec<Arc<str>>)>> {
        self.published_test_ids.take()
    }

    pub fn into_lifecycle_outcome(
        mut self,
        mut map_error: impl FnMut(AuthoringError) -> LifecyclePortError,
    ) -> LifecycleInitialWindowStaticPublishOutcome<S::RuntimeBatch> {
        let receipt = self
            .receipt
            .take()
            .expect("an active static initial Window UI outcome retains its lifecycle receipt");
        let outcome = self
            .outcome
            .take()
            .expect("an active static initial Window UI outcome retains its disposition");
        match outcome {
            InitialWindowUiStaticBatchOutcome::Rejected { roots, error } => {
                let mut roots = FailClosedInitialWindowUiStaticRoots::<S>::new(roots);
                let error = map_error(error);
                let roots = S::RuntimeBatch::encode_roots(roots.take());
                // SAFETY: the sealed family encodes only the exact typed roots authenticated by
                // this receipt and preserves their original input order.
                unsafe {
                    LifecycleInitialWindowStaticPublishOutcome::<S::RuntimeBatch>::precommit_rejected_unchecked(
                        receipt, roots, error,
                    )
                }
            }
            InitialWindowUiStaticBatchOutcome::PrecommitRecoveryRequired { member, error } => {
                let error = map_error(error);
                // SAFETY: this wrapper keeps the exact receipt paired with the recovery
                // disposition from the same owner-crate publication attempt.
                unsafe {
                    LifecycleInitialWindowStaticPublishOutcome::<S::RuntimeBatch>::precommit_recovery_required_unchecked(
                        receipt, member, error,
                    )
                }
            }
            InitialWindowUiStaticBatchOutcome::Accepted(batch) => {
                // SAFETY: the accepted batch and receipt were produced by one indivisible static
                // UI publication wrapper.
                unsafe {
                    LifecycleInitialWindowStaticPublishOutcome::<S::RuntimeBatch>::accepted_unchecked(
                        receipt, batch,
                    )
                }
            }
            InitialWindowUiStaticBatchOutcome::RecoveryRequired(batch) => {
                // SAFETY: the committed batch and receipt were produced by one indivisible static
                // UI publication wrapper.
                unsafe {
                    LifecycleInitialWindowStaticPublishOutcome::<S::RuntimeBatch>::recovery_required_unchecked(
                        receipt, batch,
                    )
                }
            }
        }
    }
}

impl<S> Drop for LifecycleInitialWindowUiStaticBatchOutcome<S>
where
    S: InitialWindowUiStaticBatch,
    S::RuntimeBatch: LifecycleInitialWindowStaticBatch<Roots = S::Roots>,
{
    fn drop(&mut self) {
        drop(self.receipt.take());
        let Some(outcome) = self.outcome.take() else {
            return;
        };
        match outcome {
            InitialWindowUiStaticBatchOutcome::Rejected { roots, .. } => {
                for root in S::RuntimeBatch::encode_roots(roots) {
                    std::mem::forget(root);
                }
            }
            outcome => drop(outcome),
        }
    }
}

/// UI-owned result of preparing and atomically publishing one initial Window batch.
///
/// Clean precommit rejection returns every exact root. Accepted and recovery states stay opaque
/// so only the lifecycle owner may take custody of their runtime-issued roots and source handoff.
#[doc(hidden)]
#[must_use = "the initial Window UI batch must enter lifecycle custody or return every root"]
pub enum InitialWindowUiBatchOutcome<V: View> {
    Rejected {
        roots: Vec<Entity<V>>,
        error: AuthoringError,
    },
    PrecommitRecoveryRequired {
        member: Option<usize>,
        error: AuthoringError,
    },
    Accepted(AcceptedInitialWindowPublicationBatch),
    RecoveryRequired(CommittedInitialWindowPublicationBatch),
}

/// Exact lifecycle receipt and UI-owned outcome for one initial Window batch.
///
/// The fields remain private so owner integrations cannot pair a receipt from one lifecycle batch
/// with publication custody produced by another batch.
#[doc(hidden)]
#[must_use = "the lifecycle must consume this exact initial Window UI outcome"]
pub struct LifecycleInitialWindowUiBatchOutcome<V: View> {
    receipt: Option<LifecycleInitialWindowBatchPublishReceipt>,
    outcome: Option<InitialWindowUiBatchOutcome<V>>,
}

impl<V: View> LifecycleInitialWindowUiBatchOutcome<V> {
    pub fn into_lifecycle_outcome(
        mut self,
        mut map_error: impl FnMut(AuthoringError) -> LifecyclePortError,
    ) -> LifecycleInitialWindowBatchPublishOutcome<V> {
        let receipt = self
            .receipt
            .take()
            .expect("an active initial Window UI outcome retains its lifecycle receipt");
        let outcome = self
            .outcome
            .take()
            .expect("an active initial Window UI outcome retains its publication disposition");
        match outcome {
            InitialWindowUiBatchOutcome::Rejected { roots, error } => {
                let mut roots = FailClosedInitialWindowUiRoots::new(roots);
                let error = map_error(error);
                let roots = roots.take();
                // SAFETY: this wrapper keeps the exact receipt paired with the roots produced by
                // the same lifecycle-authorized UI batch.
                unsafe {
                    LifecycleInitialWindowBatchPublishOutcome::precommit_rejected_unchecked(
                        receipt, roots, error,
                    )
                }
            }
            InitialWindowUiBatchOutcome::PrecommitRecoveryRequired { member, error } => {
                let error = map_error(error);
                // SAFETY: this wrapper keeps the exact receipt paired with the recovery
                // disposition produced by the same lifecycle-authorized UI batch.
                unsafe {
                    LifecycleInitialWindowBatchPublishOutcome::precommit_recovery_required_unchecked(
                        receipt, member, error,
                    )
                }
            }
            InitialWindowUiBatchOutcome::Accepted(batch) => {
                // SAFETY: the accepted batch and receipt were produced by one indivisible UI
                // publication wrapper and cannot be replaced through this safe API.
                unsafe {
                    LifecycleInitialWindowBatchPublishOutcome::accepted_unchecked(receipt, batch)
                }
            }
            InitialWindowUiBatchOutcome::RecoveryRequired(batch) => {
                // SAFETY: the committed recovery batch and receipt were produced by one
                // indivisible UI publication wrapper and cannot be replaced through this safe API.
                unsafe {
                    LifecycleInitialWindowBatchPublishOutcome::recovery_required_unchecked(
                        receipt, batch,
                    )
                }
            }
        }
    }
}

impl<V: View> Drop for LifecycleInitialWindowUiBatchOutcome<V> {
    fn drop(&mut self) {
        // Reserve the lifecycle recovery disposition before any UI product cleanup can run user
        // destructors or publish a less precise secondary failure.
        drop(self.receipt.take());
        let Some(outcome) = self.outcome.take() else {
            return;
        };
        match outcome {
            InitialWindowUiBatchOutcome::Rejected { roots, .. } => {
                for root in roots {
                    std::mem::forget(root);
                }
            }
            outcome => drop(outcome),
        }
    }
}

struct FailClosedInitialWindowUiRoots<V: View> {
    roots: Option<Vec<Entity<V>>>,
}

impl<V: View> FailClosedInitialWindowUiRoots<V> {
    fn new(roots: Vec<Entity<V>>) -> Self {
        Self { roots: Some(roots) }
    }

    fn take(&mut self) -> Vec<Entity<V>> {
        self.roots
            .take()
            .expect("an active initial Window root transfer retains its roots")
    }
}

impl<V: View> Drop for FailClosedInitialWindowUiRoots<V> {
    fn drop(&mut self) {
        if let Some(roots) = self.roots.take() {
            for root in roots {
                std::mem::forget(root);
            }
        }
    }
}

struct PreparedInitialWindowUiMember<V: View> {
    runtime: Option<PreparedInitialWindowPublication>,
    root_reifier: Option<InitialWindowRootReifier<V>>,
    root_authoring_route: Option<CountedWindowRootAuthoringRoute>,
    product: Option<WindowUiPublication>,
    cleanup_reporter: Option<WindowPublicationSiblingCleanupReporter>,
    placement_authoring_routes:
        Option<HashMap<ViewPlacementId, CountedViewPlacementAuthoringRoute>>,
    frame_scope: Option<WindowPublicationFrameScope>,
}

impl<V: View> PreparedInitialWindowUiMember<V> {
    fn publication(&self) -> WindowPublicationId {
        self.runtime
            .as_ref()
            .expect("a prepared initial Window sibling retains its runtime candidate")
            .id()
    }

    fn finish_frame(&mut self) -> Result<(), WindowPublicationError> {
        match self.frame_scope.take() {
            Some(frame_scope) => frame_scope.finish().map_err(Into::into),
            None => Ok(()),
        }
    }

    fn into_parts(
        mut self,
    ) -> (
        PreparedInitialWindowPublication,
        InitialWindowRootReifier<V>,
        CountedWindowRootAuthoringRoute,
        WindowUiPublication,
        WindowPublicationSiblingCleanupReporter,
        HashMap<ViewPlacementId, CountedViewPlacementAuthoringRoute>,
    ) {
        debug_assert!(self.frame_scope.is_none());
        (
            self.runtime
                .take()
                .expect("a prepared initial Window sibling retains its runtime candidate"),
            self.root_reifier
                .take()
                .expect("a prepared initial Window sibling retains its exact root reifier"),
            self.root_authoring_route
                .take()
                .expect("a prepared initial Window sibling retains its counted root route"),
            self.product
                .take()
                .expect("a prepared initial Window sibling retains its unpublished UI product"),
            self.cleanup_reporter
                .take()
                .expect("a prepared initial Window sibling retains its cleanup reporter"),
            self.placement_authoring_routes
                .take()
                .expect("a prepared initial Window sibling retains its placement authoring routes"),
        )
    }
}

impl<V: View> Drop for PreparedInitialWindowUiMember<V> {
    fn drop(&mut self) {
        if let Some(frame_scope) = self.frame_scope.take() {
            frame_scope.fail_closed();
        }
        let Some(product) = self.product.take() else {
            if let Some(routes) = self.placement_authoring_routes.take() {
                drop(routes);
            }
            return;
        };
        if let Some(routes) = self.placement_authoring_routes.take() {
            drop(routes);
        }
        let reporter = self.cleanup_reporter.take();
        if let Ok(retention) = destroy_ui_publication_with_reporter(product, reporter.as_ref()) {
            drop(retention);
        }
        if let Some(reporter) = reporter {
            reporter.request_sibling_cleanup_restart_no_unwind();
        }
    }
}

enum InitialWindowUiStaticPrepareOutcome<P, R> {
    Prepared(P),
    Rejected {
        roots: R,
        error: AuthoringError,
    },
    RecoveryRequired {
        member: Option<usize>,
        error: AuthoringError,
    },
}

trait PreparedInitialWindowUiStaticBatch {
    type Roots;
    type Restorer: InitialWindowUiRootRestorer<Roots = Self::Roots>;

    const LEN: usize;

    fn finish_frames(&mut self, first_error: &mut Option<WindowPublicationError>);

    fn into_runtime_parts(
        self,
        runtime_members: &mut Vec<PreparedInitialWindowPublication>,
        products: &mut InitialWindowUiProductLedger,
    ) -> Self::Restorer;
}

// Keep each concrete prepared sibling behind one owner allocation. Recursive static families
// otherwise retain and move the large UI products in every parent stack frame during preparation.
impl<V: View> PreparedInitialWindowUiStaticBatch for Box<PreparedInitialWindowUiMember<V>> {
    type Roots = Entity<V>;
    type Restorer = InitialWindowRootReifier<V>;

    const LEN: usize = 1;

    fn finish_frames(&mut self, first_error: &mut Option<WindowPublicationError>) {
        if let Err(error) = self.finish_frame()
            && first_error.is_none()
        {
            *first_error = Some(error);
        }
    }

    fn into_runtime_parts(
        self,
        runtime_members: &mut Vec<PreparedInitialWindowPublication>,
        products: &mut InitialWindowUiProductLedger,
    ) -> Self::Restorer {
        let publication = self.publication();
        let (runtime, reifier, route, product, reporter, placement_routes) = (*self).into_parts();
        runtime_members.push(runtime);
        products.insert(publication, route, product, reporter, placement_routes);
        reifier
    }
}

impl<V, T> PreparedInitialWindowUiStaticBatch for (Box<PreparedInitialWindowUiMember<V>>, T)
where
    V: View,
    T: PreparedInitialWindowUiStaticBatch,
{
    type Roots = (Entity<V>, T::Roots);
    type Restorer = (InitialWindowRootReifier<V>, T::Restorer);

    const LEN: usize = 1 + T::LEN;

    fn finish_frames(&mut self, first_error: &mut Option<WindowPublicationError>) {
        self.0.finish_frames(first_error);
        self.1.finish_frames(first_error);
    }

    fn into_runtime_parts(
        self,
        runtime_members: &mut Vec<PreparedInitialWindowPublication>,
        products: &mut InitialWindowUiProductLedger,
    ) -> Self::Restorer {
        let (head, tail) = self;
        (
            head.into_runtime_parts(runtime_members, products),
            tail.into_runtime_parts(runtime_members, products),
        )
    }
}

fn forget_initial_window_ui_static_roots<S>(roots: S::Roots)
where
    S: InitialWindowUiStaticBatch,
    S::RuntimeBatch: LifecycleInitialWindowStaticBatch<Roots = S::Roots>,
{
    for root in S::RuntimeBatch::encode_roots(roots) {
        std::mem::forget(root);
    }
}

impl<V, R, A> InitialWindowUiStaticBatchImplementation for InitialWindowUiBatchMember<V, R, A>
where
    V: View,
    R: 'static,
    A: LifecycleInitialWindowRootAdapter<R, Root = Entity<V>>,
{
    type Roots = Entity<V>;
    type Prepared = Box<PreparedInitialWindowUiMember<V>>;

    const LEN: usize = 1;

    fn matches(
        &self,
        authorization: &LifecycleInitialWindowBatchPublishAuthorization<'_>,
        offset: usize,
    ) -> bool {
        authorization.matches_member(offset, self.window, self.root.id())
    }

    fn collect_windows(&self, windows: &mut Vec<AppWindowId>) {
        windows.push(self.window);
    }

    fn into_roots(self) -> Self::Roots {
        self.root
    }

    fn prepare(
        self,
        app: &mut Application,
        authority: &WindowUiAuthority,
        _products: &mut InitialWindowUiProductLedger,
        _offset: usize,
    ) -> InitialWindowUiStaticPrepareOutcome<Self::Prepared, Self::Roots> {
        let InitialWindowUiBatchMember {
            window,
            bounds,
            root_name,
            root,
            _lifecycle: _,
        } = self;
        let mut root = Some(root);
        match prepare_initial_window_ui_member(app, authority, window, bounds, root_name, &mut root)
        {
            Ok(prepared) => InitialWindowUiStaticPrepareOutcome::Prepared(Box::new(prepared)),
            Err(error) => InitialWindowUiStaticPrepareOutcome::Rejected {
                roots: root.expect("a rejected static initial Window member returns its root"),
                error,
            },
        }
    }
}

impl<H, R, A, T> InitialWindowUiStaticBatchImplementation
    for (InitialWindowUiBatchMember<H, R, A>, T)
where
    H: View,
    R: 'static,
    A: LifecycleInitialWindowRootAdapter<R, Root = Entity<H>>,
    T: InitialWindowUiStaticBatch<Roots = <T as InitialWindowUiStaticBatchImplementation>::Roots>
        + InitialWindowUiStaticBatchImplementation,
    T::RuntimeBatch:
        LifecycleInitialWindowStaticBatch<Roots = <T as InitialWindowUiStaticBatch>::Roots>,
{
    type Roots = (Entity<H>, <T as InitialWindowUiStaticBatch>::Roots);
    type Prepared = (
        Box<PreparedInitialWindowUiMember<H>>,
        <T as InitialWindowUiStaticBatchImplementation>::Prepared,
    );

    const LEN: usize = 1 + <T as InitialWindowUiStaticBatchImplementation>::LEN;

    fn matches(
        &self,
        authorization: &LifecycleInitialWindowBatchPublishAuthorization<'_>,
        offset: usize,
    ) -> bool {
        authorization.matches_member(offset, self.0.window, self.0.root.id())
            && <T as InitialWindowUiStaticBatchImplementation>::matches(
                &self.1,
                authorization,
                offset + 1,
            )
    }

    fn collect_windows(&self, windows: &mut Vec<AppWindowId>) {
        windows.push(self.0.window);
        <T as InitialWindowUiStaticBatchImplementation>::collect_windows(&self.1, windows);
    }

    fn into_roots(self) -> Self::Roots {
        (
            self.0.root,
            <T as InitialWindowUiStaticBatchImplementation>::into_roots(self.1),
        )
    }

    fn prepare(
        self,
        app: &mut Application,
        authority: &WindowUiAuthority,
        products: &mut InitialWindowUiProductLedger,
        offset: usize,
    ) -> InitialWindowUiStaticPrepareOutcome<Self::Prepared, Self::Roots> {
        let (head, tail) = self;
        let head = match <InitialWindowUiBatchMember<H, R, A> as InitialWindowUiStaticBatchImplementation>::prepare(
            head,
            app,
            authority,
            products,
            offset,
        ) {
            InitialWindowUiStaticPrepareOutcome::Prepared(head) => head,
            InitialWindowUiStaticPrepareOutcome::Rejected { roots, error } => {
                return InitialWindowUiStaticPrepareOutcome::Rejected {
                    roots: (
                        roots,
                        <T as InitialWindowUiStaticBatchImplementation>::into_roots(
                            tail,
                        ),
                    ),
                    error,
                };
            }
            InitialWindowUiStaticPrepareOutcome::RecoveryRequired { member, error } => {
                forget_initial_window_ui_static_roots::<T>(
                    <T as InitialWindowUiStaticBatchImplementation>::into_roots(tail),
                );
                return InitialWindowUiStaticPrepareOutcome::RecoveryRequired { member, error };
            }
        };

        match <T as InitialWindowUiStaticBatchImplementation>::prepare(
            tail,
            app,
            authority,
            products,
            offset + 1,
        ) {
            InitialWindowUiStaticPrepareOutcome::Prepared(tail) => {
                InitialWindowUiStaticPrepareOutcome::Prepared((head, tail))
            }
            InitialWindowUiStaticPrepareOutcome::Rejected { roots, error } => {
                match abort_prepared_initial_window_ui_static_batch(head, products) {
                    Ok(head) => InitialWindowUiStaticPrepareOutcome::Rejected {
                        roots: (head, roots),
                        error,
                    },
                    Err(cleanup_error) => {
                        forget_initial_window_ui_static_roots::<T>(roots);
                        InitialWindowUiStaticPrepareOutcome::RecoveryRequired {
                            member: Some(offset),
                            error: cleanup_error.into(),
                        }
                    }
                }
            }
            InitialWindowUiStaticPrepareOutcome::RecoveryRequired { member, error } => {
                match abort_prepared_initial_window_ui_static_batch(head, products) {
                    Ok(head) => {
                        std::mem::forget(head);
                    }
                    Err(_cleanup_error) => {}
                }
                // The tail crossed recovery first. Aborting an earlier prepared head is secondary
                // cleanup and must not replace that exact disposition.
                InitialWindowUiStaticPrepareOutcome::RecoveryRequired { member, error }
            }
        }
    }
}

struct InitialWindowUiProductLedger {
    products: HashMap<WindowPublicationId, WindowUiPublication>,
    root_authoring_routes: HashMap<AppWindowId, CountedWindowRootAuthoringRoute>,
    placement_authoring_routes: HashMap<ViewPlacementId, CountedViewPlacementAuthoringRoute>,
    reporters: Vec<(WindowPublicationId, WindowPublicationSiblingCleanupReporter)>,
}

impl InitialWindowUiProductLedger {
    fn with_capacity(capacity: usize) -> Result<Self, AuthoringError> {
        let mut products = HashMap::new();
        products
            .try_reserve(capacity)
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        let mut reporters = Vec::new();
        reporters
            .try_reserve_exact(capacity)
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        let mut root_authoring_routes = HashMap::new();
        root_authoring_routes
            .try_reserve(capacity)
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        let mut placement_authoring_routes = HashMap::new();
        placement_authoring_routes
            .try_reserve(capacity)
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        Ok(Self {
            products,
            root_authoring_routes,
            placement_authoring_routes,
            reporters,
        })
    }

    fn insert(
        &mut self,
        publication: WindowPublicationId,
        route: CountedWindowRootAuthoringRoute,
        product: WindowUiPublication,
        reporter: WindowPublicationSiblingCleanupReporter,
        placement_routes: HashMap<ViewPlacementId, CountedViewPlacementAuthoringRoute>,
    ) {
        let platform_window = product.platform_window;
        debug_assert_eq!(route.window_scope(), product.window_scope);
        for &placement in placement_routes.keys() {
            debug_assert!(
                product
                    .placements
                    .values()
                    .any(|binding| binding.placement == placement),
                "every counted placement route must belong to the initial UI product"
            );
        }
        let replaced = self.products.insert(publication, product);
        debug_assert!(
            replaced.is_none(),
            "one initial runtime publication must address exactly one sibling UI product"
        );
        debug_assert!(
            !self
                .reporters
                .iter()
                .any(|(candidate, _)| *candidate == publication),
            "one initial runtime publication must retain exactly one cleanup reporter"
        );
        let replaced = self.root_authoring_routes.insert(platform_window, route);
        debug_assert!(
            replaced.is_none(),
            "one initial Window must retain exactly one counted root authoring route"
        );
        for (placement, route) in placement_routes {
            let replaced = self.placement_authoring_routes.insert(placement, route);
            debug_assert!(replaced.is_none());
        }
        self.reporters.push((publication, reporter));
    }

    fn finalize_virtual_list_scroll_receivers(&mut self) -> Result<(), AuthoringError> {
        for product in self.products.values_mut() {
            product.finalize_virtual_list_scroll_receivers()?;
        }
        Ok(())
    }

    fn placement_route_count(&self) -> usize {
        self.placement_authoring_routes.len()
    }

    fn cleanup_unpublished(
        &mut self,
        installed: Option<&mut HashMap<WindowPublicationId, WindowUiPublication>>,
        publication: WindowPublicationId,
        request: UnpublishedWindowUiCleanupRequest,
    ) -> Result<UnpublishedWindowUiCleanupProof, WindowPublicationError> {
        let product = self
            .products
            .remove(&publication)
            .or_else(|| installed.and_then(|publications| publications.remove(&publication)));
        let Some(product) = product else {
            if let Some(reporter) =
                take_initial_window_ui_reporter(&mut self.reporters, publication)
            {
                reporter.request_sibling_cleanup_restart();
            }
            return Err(WindowPublicationError::PublicationRetentionFailed { publication });
        };
        let route = self.root_authoring_routes.remove(&product.platform_window);
        if !route
            .as_ref()
            .is_some_and(|route| route.window_scope() == product.window_scope)
        {
            if let Some(reporter) =
                take_initial_window_ui_reporter(&mut self.reporters, publication)
            {
                reporter.request_sibling_cleanup_restart();
            }
            if let Some(route) = route {
                drop(route);
            }
            let _ = destroy_ui_publication(product);
            return Err(WindowPublicationError::PublicationRetentionFailed { publication });
        }
        drop(route);
        for binding in product.placements.values() {
            if let Some(route) = self.placement_authoring_routes.remove(&binding.placement) {
                drop(route);
            }
        }
        cleanup_unpublished_ui_product(
            product,
            take_initial_window_ui_reporter(&mut self.reporters, publication),
            publication,
            request,
        )
    }

    fn install_into(
        &mut self,
        publications: &mut HashMap<WindowPublicationId, WindowUiPublication>,
    ) {
        for (publication, product) in self.products.drain() {
            let replaced = publications.insert(publication, product);
            debug_assert!(
                replaced.is_none(),
                "an initial runtime publication ID must not replace another UI product"
            );
        }
    }

    fn install_routes_into(
        &mut self,
        routes: &mut HashMap<AppWindowId, CountedWindowRootAuthoringRoute>,
    ) {
        for (window, route) in self.root_authoring_routes.drain() {
            let replaced = routes.insert(window, route);
            debug_assert!(
                replaced.is_none(),
                "an initial Window must not replace another root authoring route"
            );
        }
    }

    fn install_placement_routes_into(
        &mut self,
        routes: &mut HashMap<ViewPlacementId, CountedViewPlacementAuthoringRoute>,
    ) {
        for (placement, route) in self.placement_authoring_routes.drain() {
            let replaced = routes.insert(placement, route);
            debug_assert!(replaced.is_none());
        }
    }

    fn install_reporters_into(
        &mut self,
        reporters: &mut Vec<(WindowPublicationId, WindowPublicationSiblingCleanupReporter)>,
    ) {
        for (publication, _) in &self.reporters {
            debug_assert!(
                !reporters
                    .iter()
                    .any(|(candidate, _)| candidate == publication),
                "an initial runtime publication ID must not replace another recovery reporter"
            );
        }
        reporters.append(&mut self.reporters);
    }

    fn disarm(mut self) {
        debug_assert!(self.products.is_empty());
        debug_assert!(self.root_authoring_routes.is_empty());
        debug_assert!(self.placement_authoring_routes.is_empty());
        self.reporters.clear();
    }
}

impl Drop for InitialWindowUiProductLedger {
    fn drop(&mut self) {
        for (publication, reporter) in std::mem::take(&mut self.reporters) {
            if let Some(product) = self.products.remove(&publication) {
                let _ = destroy_ui_publication_with_reporter(product, Some(&reporter));
            }
            reporter.request_sibling_cleanup_restart_no_unwind();
        }
        debug_assert!(
            self.products.is_empty(),
            "every initial UI product must retain an exact cleanup reporter"
        );
        self.root_authoring_routes.clear();
        for (_, route) in self.placement_authoring_routes.drain() {
            drop(route);
        }
        for (_, product) in self.products.drain() {
            let _ = destroy_ui_publication(product);
        }
    }
}

fn take_initial_window_ui_reporter(
    reporters: &mut Vec<(WindowPublicationId, WindowPublicationSiblingCleanupReporter)>,
    publication: WindowPublicationId,
) -> Option<WindowPublicationSiblingCleanupReporter> {
    let index = reporters
        .iter()
        .position(|(candidate, _)| *candidate == publication)?;
    Some(reporters.remove(index).1)
}

fn finish_initial_window_ui_frames<V>(
    members: &mut [PreparedInitialWindowUiMember<V>],
) -> Result<(), WindowPublicationError>
where
    V: View,
{
    let mut first_error = None;
    for member in members {
        if let Err(error) = member.finish_frame()
            && first_error.is_none()
        {
            first_error = Some(error);
        }
    }
    match first_error {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

fn split_initial_window_ui_members<V>(
    members: Vec<PreparedInitialWindowUiMember<V>>,
    runtime_members: &mut Vec<PreparedInitialWindowPublication>,
    root_reifiers: &mut Vec<InitialWindowRootReifier<V>>,
    products: &mut InitialWindowUiProductLedger,
) where
    V: View,
{
    for member in members {
        let publication = member.publication();
        let (runtime, root_reifier, route, product, reporter, placement_routes) =
            member.into_parts();
        runtime_members.push(runtime);
        root_reifiers.push(root_reifier);
        products.insert(publication, route, product, reporter, placement_routes);
    }
}

fn restore_initial_window_ui_roots<V>(
    roots: Vec<Entity<()>>,
    root_reifiers: Vec<InitialWindowRootReifier<V>>,
) -> Result<Vec<Entity<V>>, WindowPublicationError>
where
    V: View,
{
    let exact = roots.len() == root_reifiers.len()
        && roots
            .iter()
            .zip(&root_reifiers)
            .all(|(root, reifier)| root.id() == reifier.id());
    if !exact {
        for root in roots {
            std::mem::forget(root);
        }
        return Err(WindowPublicationError::FreshWindowPublicationBatchMismatch);
    }

    Ok(roots
        .into_iter()
        .zip(root_reifiers)
        .map(|(root, reifier)| {
            reifier.restore(root).unwrap_or_else(|root| {
                std::mem::forget(root);
                unreachable!("prevalidated initial Window root identity changed")
            })
        })
        .collect())
}

trait InitialWindowUiRootRestorer {
    type Roots;

    fn restore(self, roots: Vec<Entity<()>>) -> Result<Self::Roots, WindowPublicationError>;
}

impl<V: View> InitialWindowUiRootRestorer for InitialWindowRootReifier<V> {
    type Roots = Entity<V>;

    fn restore(self, roots: Vec<Entity<()>>) -> Result<Self::Roots, WindowPublicationError> {
        let [root]: [Entity<()>; 1] = match roots.try_into() {
            Ok(roots) => roots,
            Err(roots) => {
                for root in roots {
                    std::mem::forget(root);
                }
                return Err(WindowPublicationError::FreshWindowPublicationBatchMismatch);
            }
        };
        if root.id() != self.id() {
            std::mem::forget(root);
            return Err(WindowPublicationError::FreshWindowPublicationBatchMismatch);
        }
        self.restore(root).map_err(|root| {
            std::mem::forget(root);
            WindowPublicationError::FreshWindowPublicationBatchMismatch
        })
    }
}

impl<V, T> InitialWindowUiRootRestorer for (InitialWindowRootReifier<V>, T)
where
    V: View,
    T: InitialWindowUiRootRestorer,
{
    type Roots = (Entity<V>, T::Roots);

    fn restore(self, roots: Vec<Entity<()>>) -> Result<Self::Roots, WindowPublicationError> {
        let (head_reifier, tail_reifier) = self;
        let mut roots = roots.into_iter();
        let Some(head) = roots.next() else {
            return Err(WindowPublicationError::FreshWindowPublicationBatchMismatch);
        };
        if head.id() != head_reifier.id() {
            std::mem::forget(head);
            for root in roots {
                std::mem::forget(root);
            }
            return Err(WindowPublicationError::FreshWindowPublicationBatchMismatch);
        }
        let head = match head_reifier.restore(head) {
            Ok(head) => head,
            Err(head) => {
                std::mem::forget(head);
                for root in roots {
                    std::mem::forget(root);
                }
                return Err(WindowPublicationError::FreshWindowPublicationBatchMismatch);
            }
        };
        match tail_reifier.restore(roots.collect()) {
            Ok(tail) => Ok((head, tail)),
            Err(error) => {
                std::mem::forget(head);
                Err(error)
            }
        }
    }
}

struct HomogeneousInitialWindowUiRootRestorer<V: View> {
    reifiers: Vec<InitialWindowRootReifier<V>>,
}

impl<V: View> InitialWindowUiRootRestorer for HomogeneousInitialWindowUiRootRestorer<V> {
    type Roots = Vec<Entity<V>>;

    fn restore(self, roots: Vec<Entity<()>>) -> Result<Self::Roots, WindowPublicationError> {
        restore_initial_window_ui_roots(roots, self.reifiers)
    }
}

enum PreparedInitialWindowUiBatchOutcome<R> {
    Rejected {
        roots: R,
        error: AuthoringError,
    },
    PrecommitRecoveryRequired {
        member: Option<usize>,
        error: AuthoringError,
    },
    Accepted(AcceptedInitialWindowPublicationBatch),
    RecoveryRequired(CommittedInitialWindowPublicationBatch),
}

fn abort_rejected_initial_window_ui_batch_erased(
    rejected: RejectedInitialWindowPublicationBatch,
    products: &mut InitialWindowUiProductLedger,
    installed: Option<&mut HashMap<WindowPublicationId, WindowUiPublication>>,
) -> Result<(WindowPublicationError, Vec<Entity<()>>), WindowPublicationError> {
    match installed {
        Some(publications) => {
            rejected.abort_after_unpublished_ui_cleanup(|publication, request| {
                products.cleanup_unpublished(Some(&mut *publications), publication, request)
            })
        }
        None => rejected.abort_after_unpublished_ui_cleanup(|publication, request| {
            products.cleanup_unpublished(None, publication, request)
        }),
    }
}

fn abort_rejected_initial_window_ui_batch<R>(
    rejected: RejectedInitialWindowPublicationBatch,
    restorer: R,
    products: &mut InitialWindowUiProductLedger,
    installed: Option<&mut HashMap<WindowPublicationId, WindowUiPublication>>,
) -> Result<(WindowPublicationError, R::Roots), WindowPublicationError>
where
    R: InitialWindowUiRootRestorer,
{
    let (error, roots) =
        abort_rejected_initial_window_ui_batch_erased(rejected, products, installed)?;
    Ok((error, restorer.restore(roots)?))
}

fn abort_prepared_initial_window_ui_members<V>(
    mut members: Vec<PreparedInitialWindowUiMember<V>>,
    products: &mut InitialWindowUiProductLedger,
) -> Result<Vec<Entity<V>>, WindowPublicationError>
where
    V: View,
{
    if members.is_empty() {
        return Ok(Vec::new());
    }
    finish_initial_window_ui_frames(&mut members)?;
    let mut runtime_members = Vec::with_capacity(members.len());
    let mut root_reifiers = Vec::with_capacity(members.len());
    split_initial_window_ui_members(members, &mut runtime_members, &mut root_reifiers, products);
    let first = runtime_members.remove(0);
    match PreparedInitialWindowPublicationBatch::new(first, runtime_members) {
        Ok(batch) => restore_initial_window_ui_roots(
            batch.abort_after_unpublished_ui_cleanup(|publication, request| {
                products.cleanup_unpublished(None, publication, request)
            })?,
            root_reifiers,
        ),
        Err(rejected) => abort_rejected_initial_window_ui_batch(
            rejected,
            HomogeneousInitialWindowUiRootRestorer {
                reifiers: root_reifiers,
            },
            products,
            None,
        )
        .map(|(_, roots)| roots),
    }
}

fn abort_prepared_initial_window_ui_static_batch<S>(
    mut prepared: S,
    products: &mut InitialWindowUiProductLedger,
) -> Result<S::Roots, WindowPublicationError>
where
    S: PreparedInitialWindowUiStaticBatch,
{
    let mut first_error = None;
    prepared.finish_frames(&mut first_error);
    if let Some(error) = first_error {
        return Err(error);
    }

    let mut runtime_members = Vec::with_capacity(S::LEN);
    let restorer = prepared.into_runtime_parts(&mut runtime_members, products);
    let first = runtime_members.remove(0);
    match PreparedInitialWindowPublicationBatch::new(first, runtime_members) {
        Ok(batch) => restorer.restore(batch.abort_after_unpublished_ui_cleanup(
            |publication, request| products.cleanup_unpublished(None, publication, request),
        )?),
        Err(rejected) => abort_rejected_initial_window_ui_batch(rejected, restorer, products, None)
            .map(|(_, roots)| roots),
    }
}

#[allow(clippy::too_many_arguments)]
fn publish_prepared_initial_window_ui_batch<R, F>(
    publications: &mut HashMap<WindowPublicationId, WindowUiPublication>,
    installed_routes: &mut HashMap<AppWindowId, CountedWindowRootAuthoringRoute>,
    installed_placement_routes: &mut HashMap<ViewPlacementId, CountedViewPlacementAuthoringRoute>,
    mut installed_reporters: Option<
        &mut Vec<(WindowPublicationId, WindowPublicationSiblingCleanupReporter)>,
    >,
    app: &mut Application,
    authority: &WindowUiAuthority,
    mut runtime_members: Vec<PreparedInitialWindowPublication>,
    restorer: R,
    mut products: InitialWindowUiProductLedger,
    before_head_commit: F,
) -> PreparedInitialWindowUiBatchOutcome<R::Roots>
where
    R: InitialWindowUiRootRestorer,
    F: FnOnce(&mut HashMap<WindowPublicationId, WindowUiPublication>, &Application),
{
    let first = runtime_members.remove(0);
    let batch = match PreparedInitialWindowPublicationBatch::new(first, runtime_members) {
        Ok(batch) => batch,
        Err(rejected) => {
            let (error, roots) = match abort_rejected_initial_window_ui_batch(
                rejected,
                restorer,
                &mut products,
                None,
            ) {
                Ok(rejected) => rejected,
                Err(cleanup_error) => {
                    return PreparedInitialWindowUiBatchOutcome::PrecommitRecoveryRequired {
                        member: None,
                        error: cleanup_error.into(),
                    };
                }
            };
            products.disarm();
            return PreparedInitialWindowUiBatchOutcome::Rejected {
                roots,
                error: error.into(),
            };
        }
    };
    if let Err(error) = products.finalize_virtual_list_scroll_receivers() {
        let roots = match batch.abort_after_unpublished_ui_cleanup(|publication, request| {
            products.cleanup_unpublished(None, publication, request)
        }) {
            Ok(roots) => match restorer.restore(roots) {
                Ok(roots) => roots,
                Err(cleanup_error) => {
                    return PreparedInitialWindowUiBatchOutcome::PrecommitRecoveryRequired {
                        member: None,
                        error: cleanup_error.into(),
                    };
                }
            },
            Err(cleanup_error) => {
                return PreparedInitialWindowUiBatchOutcome::PrecommitRecoveryRequired {
                    member: None,
                    error: cleanup_error.into(),
                };
            }
        };
        products.disarm();
        return PreparedInitialWindowUiBatchOutcome::Rejected { roots, error };
    }
    if installed_placement_routes
        .try_reserve(products.placement_route_count())
        .is_err()
    {
        let roots = match batch.abort_after_unpublished_ui_cleanup(|publication, request| {
            products.cleanup_unpublished(None, publication, request)
        }) {
            Ok(roots) => match restorer.restore(roots) {
                Ok(roots) => roots,
                Err(cleanup_error) => {
                    return PreparedInitialWindowUiBatchOutcome::PrecommitRecoveryRequired {
                        member: None,
                        error: cleanup_error.into(),
                    };
                }
            },
            Err(cleanup_error) => {
                return PreparedInitialWindowUiBatchOutcome::PrecommitRecoveryRequired {
                    member: None,
                    error: cleanup_error.into(),
                };
            }
        };
        products.disarm();
        return PreparedInitialWindowUiBatchOutcome::Rejected {
            roots,
            error: AuthoringError::PublicationCapacity,
        };
    }
    let commit = match batch.reserve_head_commit(app, authority) {
        Ok(commit) => commit,
        Err(rejected) => {
            let (error, roots) = match abort_rejected_initial_window_ui_batch(
                rejected,
                restorer,
                &mut products,
                None,
            ) {
                Ok(rejected) => rejected,
                Err(cleanup_error) => {
                    return PreparedInitialWindowUiBatchOutcome::PrecommitRecoveryRequired {
                        member: None,
                        error: cleanup_error.into(),
                    };
                }
            };
            products.disarm();
            return PreparedInitialWindowUiBatchOutcome::Rejected {
                roots,
                error: error.into(),
            };
        }
    };

    products.install_into(publications);
    before_head_commit(publications, app);
    match commit.publish_and_accept() {
        InitialWindowPublicationBatchCommitOutcome::Rejected(rejected) => {
            let (error, roots) = match abort_rejected_initial_window_ui_batch(
                rejected,
                restorer,
                &mut products,
                Some(publications),
            ) {
                Ok(rejected) => rejected,
                Err(cleanup_error) => {
                    if let Some(reporters) = installed_reporters.take() {
                        products.install_reporters_into(reporters);
                    }
                    return PreparedInitialWindowUiBatchOutcome::PrecommitRecoveryRequired {
                        member: None,
                        error: cleanup_error.into(),
                    };
                }
            };
            products.disarm();
            PreparedInitialWindowUiBatchOutcome::Rejected {
                roots,
                error: error.into(),
            }
        }
        InitialWindowPublicationBatchCommitOutcome::Accepted(accepted) => {
            products.install_routes_into(installed_routes);
            products.install_placement_routes_into(installed_placement_routes);
            if let Some(reporters) = installed_reporters.take() {
                products.install_reporters_into(reporters);
            }
            products.disarm();
            PreparedInitialWindowUiBatchOutcome::Accepted(accepted)
        }
        InitialWindowPublicationBatchCommitOutcome::RecoveryRequired(committed) => {
            products.install_routes_into(installed_routes);
            products.install_placement_routes_into(installed_placement_routes);
            if let Some(reporters) = installed_reporters.take() {
                products.install_reporters_into(reporters);
            }
            products.disarm();
            PreparedInitialWindowUiBatchOutcome::RecoveryRequired(committed)
        }
    }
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
fn mount_detached_window_lowering(
    build: &mut DetachedWindowUiBuild,
    window: AppWindowId,
    bounds: Rect,
    root_name: &str,
    frame_id: FrameId,
    accessibility_hook_kinds: crate::declarative::AccessibilityHookKinds,
    lowered_elements: Vec<crate::declarative::DetachedMountElement>,
    overlays: Vec<WindowOverlayLowering>,
    theme: &crate::ThemeSnapshot,
    mut construction: Option<&mut WindowUiConstructionWork>,
) -> Result<(NodeId, Vec<OverlayFocusRestore>, Vec<ScrollHandleBinding>), AuthoringError> {
    let (candidate, element_state) = build.mount_parts();
    let (mounted_root, mut scroll_bindings) = crate::declarative::mount_detached_description_root(
        &mut candidate.tree,
        window,
        bounds,
        root_name,
        frame_id,
        element_state,
        accessibility_hook_kinds,
        &mut candidate.frame,
        lowered_elements,
        theme,
        construction.as_deref_mut(),
    )
    .map_err(|error| AuthoringError::DuplicateElementId {
        element: error.element,
    })?;

    let mut focus_restores = Vec::with_capacity(overlays.len());
    for overlay in overlays {
        let WindowOverlayLowering {
            backdrop_root,
            backdrop_elements,
            content_root,
            content_elements,
            restore_focus_scope,
            dismiss_on_escape,
            dismiss_on_outside_press,
        } = overlay;
        let (_, _, backdrop_scroll) = crate::declarative::mount_detached_overlay_root(
            &mut candidate.tree,
            window,
            bounds,
            backdrop_root,
            frame_id,
            element_state,
            accessibility_hook_kinds,
            &mut candidate.frame,
            backdrop_elements,
            theme,
            crate::declarative::DetachedOverlayRootKind::Backdrop,
            crate::tree::OverlayRootOptions::new(true),
            false,
            false,
            construction.as_deref_mut(),
        )
        .map_err(|error| AuthoringError::DuplicateElementId {
            element: error.element,
        })?;
        scroll_bindings.extend(backdrop_scroll);

        let (content_root, _, content_scroll) = crate::declarative::mount_detached_overlay_root(
            &mut candidate.tree,
            window,
            bounds,
            content_root,
            frame_id,
            element_state,
            accessibility_hook_kinds,
            &mut candidate.frame,
            content_elements,
            theme,
            crate::declarative::DetachedOverlayRootKind::Interaction,
            crate::tree::OverlayRootOptions::new(false),
            dismiss_on_outside_press,
            dismiss_on_escape,
            construction.as_deref_mut(),
        )
        .map_err(|error| AuthoringError::DuplicateElementId {
            element: error.element,
        })?;
        scroll_bindings.extend(content_scroll);
        focus_restores.push(OverlayFocusRestore {
            content_root,
            restore_focus_scope,
        });
        let focus = candidate.first_focusable_descendant_in_detached_frame(content_root);
        candidate
            .tree
            .set_focus_unchecked(focus, "publication overlay initial focus");
    }

    // Only paths made entirely of immutable eligible descriptions enter this first slice.
    // An unsupported ancestor (in particular VirtualList) keeps its complete subtree owned.
    let mut admitted = HashSet::new();
    admitted
        .try_reserve(candidate.frame.instances.len())
        .map_err(|_| AuthoringError::PublicationCapacity)?;
    let mut pending = Vec::new();
    pending
        .try_reserve_exact(candidate.frame.instances.len())
        .map_err(|_| AuthoringError::PublicationCapacity)?;
    pending.extend(candidate.tree.children_ref(mounted_root).iter().copied());
    while let Some(node) = pending.pop() {
        let record =
            candidate
                .frame
                .instances
                .get(node)
                .ok_or(AuthoringError::InvalidVirtualListSpec {
                    reason: "candidate topology is missing its description before sealing",
                })?;
        if !record.supports_shared_description()
            || candidate
                .view_placement_elements
                .placement_for_element(record.element)
                .is_none()
        {
            continue;
        }
        admitted.insert(node);
        pending.extend(candidate.tree.children_ref(node).iter().copied());
    }
    candidate.frame.staging_mut().instances.seal_placement_descriptions(&candidate.view_placement_elements, &admitted)
        .map_err(|error| match error {
            crate::declarative::frame::DescriptionSealError::Capacity => AuthoringError::PublicationCapacity,
            crate::declarative::frame::DescriptionSealError::Membership => AuthoringError::InvalidVirtualListSpec {
                reason: "a preserved description lost its exact candidate occurrence membership",
            },
        })?;
    Ok((mounted_root, focus_restores, scroll_bindings))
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
    current_virtual_window_seeds: &HashMap<crate::GlobalElementId, VirtualWindowRenderSeed>,
    mut construction: Option<&mut WindowUiConstructionWork>,
) -> Result<DetachedWindowUiBuild, AuthoringError>
where
    R: IntoElement,
{
    let publication = draft.id();
    let frame_id = app.frame_id();
    let environment = PublishedEnvironment::capture_for_publication(app, draft)?;
    let theme = environment.theme().snapshot();
    let root_id = global_root(window, root_name);
    let mut build = DetachedWindowUiBuild::new(cleanup_guard, frame_id);
    build.install_environment(environment.clone());
    let lowered = {
        let mut elements = ElementContext::new_for_window_publication(
            app,
            window,
            bounds,
            root_id,
            root_name,
            build.element_state_mut(),
        );
        elements.set_published_environment(environment.clone());
        elements.set_virtual_window_render_seeds(current_virtual_window_seeds);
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
        overlays,
        placements,
        virtual_windows,
        view_placement_elements,
        interaction_targets,
        attempts,
        pending_handlers,
        pending_subscriptions,
        handler_advertisements,
        placement_authoring_seeds,
        placement_authoring_routes,
    } = lowered;
    build.install_runtime_parts(
        attempts,
        pending_handlers,
        pending_subscriptions,
        handler_advertisements,
    );
    build.install_placement_authoring_routes(placement_authoring_routes);
    build.install_virtual_windows(virtual_windows);
    build.install_view_placement_elements(view_placement_elements);
    validate_publication_environment(app, window, draft, &environment)?;
    let accessibility_hook_kinds = crate::declarative::AccessibilityHookKinds::from_app(app);
    let (mounted_root, overlay_focus_restores, scroll_bindings) = mount_detached_window_lowering(
        &mut build,
        window,
        bounds,
        root_name,
        frame_id,
        accessibility_hook_kinds,
        lowered_elements
            .into_iter()
            .map(crate::declarative::DetachedMountElement::Authored)
            .collect(),
        overlays,
        &theme,
        construction.as_deref_mut(),
    )?;
    build.finish_product(
        publication,
        app.code_epoch(),
        window,
        window_scope,
        bounds,
        Arc::from(root_name),
        mounted_root,
        placements,
        placement_authoring_seeds,
        interaction_targets,
        overlay_focus_restores,
        scroll_bindings,
        construction,
    );
    Ok(build)
}

#[allow(clippy::too_many_arguments)]
fn build_detached_initial_window_ui<V>(
    app: &mut Application,
    draft: &WindowPublicationDraft,
    window: AppWindowId,
    window_scope: fret_runtime::resource::ScopeId,
    bounds: Rect,
    root_name: &str,
    cleanup_guard: WindowPublicationSiblingCleanupGuard,
    root: &Entity<V>,
) -> Result<(DetachedWindowUiBuild, InitialWindowRootPlacement), AuthoringError>
where
    V: View,
{
    let publication = draft.id();
    let frame_id = app.frame_id();
    let environment = PublishedEnvironment::capture_for_publication(app, draft)?;
    let theme = environment.theme().snapshot();
    let root_id = global_root(window, root_name);
    let mut build = DetachedWindowUiBuild::new(cleanup_guard, frame_id);
    build.install_environment(environment.clone());
    let (lowered, root_placement) = {
        let mut elements = ElementContext::new_for_window_publication(
            app,
            window,
            bounds,
            root_id,
            root_name,
            build.element_state_mut(),
        );
        elements.set_published_environment(environment.clone());
        lower_initial_window_root_at(root, &mut elements, draft, &HashMap::new(), &HashMap::new())?
    };

    let WindowLoweringProduct {
        elements: lowered_elements,
        overlays,
        placements,
        virtual_windows,
        view_placement_elements,
        interaction_targets,
        attempts,
        pending_handlers,
        pending_subscriptions,
        handler_advertisements,
        placement_authoring_seeds,
        placement_authoring_routes,
    } = lowered;
    build.install_runtime_parts(
        attempts,
        pending_handlers,
        pending_subscriptions,
        handler_advertisements,
    );
    build.install_placement_authoring_routes(placement_authoring_routes);
    build.install_virtual_windows(virtual_windows);
    build.install_view_placement_elements(view_placement_elements);
    validate_publication_environment(app, window, draft, &environment)?;
    let accessibility_hook_kinds = crate::declarative::AccessibilityHookKinds::from_app(app);
    let (mounted_root, overlay_focus_restores, scroll_bindings) = mount_detached_window_lowering(
        &mut build,
        window,
        bounds,
        root_name,
        frame_id,
        accessibility_hook_kinds,
        lowered_elements
            .into_iter()
            .map(crate::declarative::DetachedMountElement::Authored)
            .collect(),
        overlays,
        &theme,
        None,
    )?;
    build.finish_product(
        publication,
        app.code_epoch(),
        window,
        window_scope,
        bounds,
        Arc::from(root_name),
        mounted_root,
        placements,
        placement_authoring_seeds,
        interaction_targets,
        overlay_focus_restores,
        scroll_bindings,
        None,
    );
    Ok((build, root_placement))
}

fn cleanup_unpublished_ui_product(
    product: WindowUiPublication,
    reporter: Option<WindowPublicationSiblingCleanupReporter>,
    publication: WindowPublicationId,
    request: UnpublishedWindowUiCleanupRequest,
) -> Result<UnpublishedWindowUiCleanupProof, WindowPublicationError> {
    let retention = match destroy_ui_publication_with_reporter(product, reporter.as_ref()) {
        Ok(retention) => retention,
        Err(_) => {
            return Err(WindowPublicationError::PublicationRetentionFailed { publication });
        }
    };
    // SAFETY: `destroy_ui_publication` consumed every code-bearing field of this exact
    // unpublished sibling before the request is converted into a runtime proof.
    match unsafe { retention.release_after_unpublished_cleanup(request) } {
        UnpublishedWindowUiCleanupFinish::Cleaned(proof) => Ok(proof),
        UnpublishedWindowUiCleanupFinish::RestartRequired => {
            if let Some(reporter) = reporter {
                reporter.request_sibling_cleanup_restart_no_unwind();
            }
            Err(WindowPublicationError::PublicationRetentionFailed { publication })
        }
    }
}

fn prepare_initial_window_ui_member<V>(
    app: &mut Application,
    authority: &WindowUiAuthority,
    window: AppWindowId,
    bounds: Rect,
    root_name: Arc<str>,
    root: &mut Option<Entity<V>>,
) -> Result<PreparedInitialWindowUiMember<V>, AuthoringError>
where
    V: View,
{
    let mut frame_scope = Some(app.begin_window_publication_frame_scope());
    let preparation = catch_unwind(AssertUnwindSafe(|| {
        (|| {
            authority.validate(app)?;
            let window_scope = app.window_scope_for_platform_window(window)?;
            let draft = app.begin_window_publication(authority, window_scope)?;
            app.bind_window_publication_frame_scope(
                authority,
                &draft,
                frame_scope
                    .as_mut()
                    .expect("an initial Window sibling retains its outer frame"),
            )?;
            let cleanup_guard = draft.sibling_cleanup_guard_from_publication_frame(
                frame_scope
                    .as_mut()
                    .expect("an initial Window sibling retains its outer frame"),
            )?;
            let (mut build, root_placement) = build_detached_initial_window_ui(
                app,
                &draft,
                window,
                window_scope,
                bounds,
                root_name.as_ref(),
                cleanup_guard,
                root.as_ref()
                    .expect("an initial Window sibling retains its author root until transfer"),
            )?;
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
            let mut attribution = prepared
                .split_mut()
                .1
                .take_external_ui_product_attribution()?;
            if prepared
                .build_mut()
                .product_mut()
                .retained_field_inventory(None)
                == WindowUiProductInventory::Complete
            {
                // SAFETY: the inventory covers every field retained by this exact detached UI
                // sibling. Runtime-owned origins were already recorded by the preparation.
                unsafe { attribution.mark_complete() };
            }
            let cleanup_reporter = prepared.build_mut().cleanup_reporter.clone();
            // SAFETY: the attribution and cleanup guard belong to this exact sibling, and the
            // returned receipt is installed before the sibling leaves this transaction.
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
            let recovery_reporter = prepared.split_mut().1.cleanup_reporter();
            let placement_authoring_routes = prepared.build_mut().take_placement_authoring_routes();
            let product = prepared
                .build_mut()
                .take_product()
                .with_retention(retention);
            let runtime = prepared.take_runtime();
            drop(prepared);
            let publication = runtime.id();
            let root_authoring: Box<dyn LifecycleWindowRootAuthoring> =
                Box::new(TypedLifecycleWindowRootAuthoring::<V> {
                    root: root
                        .as_ref()
                        .expect("an initial Window sibling retains its typed root")
                        .id(),
                    _view: PhantomData,
                });
            // SAFETY: `product` owns the exact retention receipt and remains reachable only from
            // this stack-owned startup transaction until every sibling is installed together.
            let (runtime, root_reifier) = match unsafe {
                runtime.into_retained_initial_window_batch_candidate(
                    root.take()
                        .expect("an initial Window sibling root is transferred exactly once"),
                    root_placement,
                )
            } {
                Ok(runtime) => runtime,
                Err(rejected) => {
                    let (reason, mut runtime, rejected_root, _) = rejected.into_parts();
                    let request = runtime.take_unpublished_ui_cleanup_request()?;
                    let proof = cleanup_unpublished_ui_product(
                        product,
                        Some(cleanup_reporter),
                        publication,
                        request,
                    )?;
                    runtime.abort_after_unpublished_ui_cleanup(proof)?;
                    *root = Some(rejected_root);
                    return Err(reason.into());
                }
            };
            let root_authoring_route = match runtime.bind_root_authoring_route(root_authoring) {
                Ok(route) => route,
                Err(rejected) => {
                    let (error, route) = rejected.into_parts();
                    drop(route);
                    return Err(error.into());
                }
            };
            Ok::<_, AuthoringError>((
                runtime,
                root_reifier,
                root_authoring_route,
                product,
                recovery_reporter,
                placement_authoring_routes,
            ))
        })()
    }));

    match preparation {
        Ok(Ok((
            runtime,
            root_reifier,
            root_authoring_route,
            product,
            cleanup_reporter,
            placement_authoring_routes,
        ))) => Ok(PreparedInitialWindowUiMember {
            runtime: Some(runtime),
            root_reifier: Some(root_reifier),
            root_authoring_route: Some(root_authoring_route),
            product: Some(product),
            cleanup_reporter: Some(cleanup_reporter),
            placement_authoring_routes: Some(placement_authoring_routes),
            frame_scope,
        }),
        Ok(Err(error)) => {
            let error = match frame_scope
                .take()
                .expect("a rejected initial Window sibling retains its outer frame")
                .finish()
            {
                Ok(()) => error,
                Err(frame_error) => WindowPublicationError::Runtime(frame_error).into(),
            };
            debug_assert!(
                root.is_some(),
                "a clean initial Window rejection restores the exact author root"
            );
            Err(error)
        }
        Err(panic) => {
            frame_scope
                .take()
                .expect("a panicking initial Window sibling retains its outer frame")
                .fail_closed();
            resume_unwind(panic)
        }
    }
}

impl WindowUiRuntime {
    /// Attaches the legacy maintainer-owned Window UI runtime outside `ApplicationLifecycle`.
    ///
    /// # Safety
    ///
    /// The caller must exclusively own the `Application`, every platform Window target, and the
    /// complete publication/retirement/final-exit sequence. Publication, close, and shutdown must
    /// receive the services that own the affected products' resources; shutdown requires one
    /// shared resource namespace for every managed Window. This seam exists for mechanism tests
    /// and owner-crate migration only; it must not be wrapped by a safe application-author API.
    #[doc(hidden)]
    pub unsafe fn attach_unchecked(app: &mut Application) -> Result<Self, AuthoringError> {
        // SAFETY: the caller accepts the complete parallel-lifecycle ownership contract above.
        let authority = unsafe { app.acquire_window_ui_authority_unchecked()? };
        Ok(Self {
            authority: Some(authority),
            publications: HashMap::new(),
            placement_authoring_routes: HashMap::new(),
            placement_routes_released_scopes: HashSet::new(),
            resource_cleanup_failure: None,
        })
    }

    #[cfg(test)]
    pub(crate) fn attach(app: &mut Application) -> Result<Self, AuthoringError> {
        // SAFETY: crate-local mechanism tests retain the complete Application/Window lifecycle and
        // explicitly close or shut down the returned runtime.
        unsafe { Self::attach_unchecked(app) }
    }

    /// Publishes one homogeneous set of first-Window roots at a single runtime head boundary.
    ///
    /// This owner-crate seam deliberately returns opaque runtime custody. Lifecycle integration
    /// must consume accepted or recovery batches before any source activation is attempted.
    #[doc(hidden)]
    #[cfg(test)]
    pub(crate) fn publish_initial_window_batch<V>(
        &mut self,
        app: &mut Application,
        members: Vec<InitialWindowUiBatchMember<V>>,
    ) -> InitialWindowUiBatchOutcome<V>
    where
        V: View,
    {
        if self.authority.is_none() {
            return InitialWindowUiBatchOutcome::Rejected {
                roots: members.into_iter().map(|member| member.root).collect(),
                error: AuthoringError::UiRuntimeShutdown,
            };
        }
        let mut root_authoring_routes = HashMap::new();
        let outcome = publish_initial_window_batch_into(
            &mut self.publications,
            &mut root_authoring_routes,
            &mut self.placement_authoring_routes,
            None,
            app,
            self.authority
                .as_ref()
                .expect("an attached Window UI runtime retains its authority"),
            members,
            |_, _| {},
        );
        drop(root_authoring_routes);
        outcome
    }
}

#[cfg(test)]
pub(crate) fn acquire_window_ui_authority_for_test(app: &mut Application) -> WindowUiAuthority {
    // SAFETY: crate-local mechanism tests retain the complete Application/Window lifecycle.
    unsafe { app.acquire_window_ui_authority_unchecked() }.unwrap()
}

impl LifecycleWindowUiStore {
    fn storage_measurements(&self) -> WindowUiStoreStorage {
        WindowUiStoreStorage {
            publications: u64::try_from(self.publications.len()).unwrap_or(u64::MAX),
            publication_capacity: u64::try_from(self.publications.capacity()).unwrap_or(u64::MAX),
            root_routes: u64::try_from(self.root_authoring_routes.len()).unwrap_or(u64::MAX),
            root_route_capacity: u64::try_from(self.root_authoring_routes.capacity())
                .unwrap_or(u64::MAX),
            placement_routes: u64::try_from(self.placement_authoring_routes.len())
                .unwrap_or(u64::MAX),
            placement_route_capacity: u64::try_from(self.placement_authoring_routes.capacity())
                .unwrap_or(u64::MAX),
            recovery_reporters: u64::try_from(self.recovery_reporters.len()).unwrap_or(u64::MAX),
            recovery_reporter_capacity: u64::try_from(self.recovery_reporters.capacity())
                .unwrap_or(u64::MAX),
        }
    }

    pub fn new() -> Self {
        Self {
            publications: HashMap::new(),
            recovery_reporters: Vec::new(),
            root_authoring_routes: HashMap::new(),
            placement_authoring_routes: HashMap::new(),
            frame_measurements: None,
        }
    }

    /// Observe one exact publication without admitting current-head work.
    ///
    /// The count-only branch performs a map lookup and scalar reads, with no scan, allocation or
    /// observation clock. Full inspection explicitly copies every occupied frame record and
    /// traverses the actual tree for attachment; it is expensive diagnostic observer work.
    #[doc(hidden)]
    pub fn publication_elements(
        &self,
        publication: WindowPublicationId,
        full_inspection: bool,
    ) -> Result<WindowUiPublicationElements, AuthoringError> {
        let product = self
            .publications
            .get(&publication)
            .ok_or(AuthoringError::MissingWindowPublication { publication })?;
        let inspection = if full_inspection {
            Some(publication_element_inspection(product)?)
        } else {
            None
        };
        Ok(WindowUiPublicationElements {
            publication: product.id,
            platform_window: product.platform_window,
            window_scope: product.window_scope,
            root: product.root,
            record_count: product.candidate.frame.instances.len(),
            inspection,
        })
    }

    /// Start scalar cost observations for one host frame, without enabling tree debug telemetry.
    /// A disabled frame discards the previous sample and never reads an observation clock.
    #[doc(hidden)]
    pub fn begin_frame_measurements(
        &mut self,
        window: AppWindowId,
        frame_sequence: u64,
        enabled: bool,
    ) {
        self.frame_measurements = enabled.then(|| FrameMeasurements::new(window, frame_sequence));
    }

    /// Return observations only for the exact Window and host frame that started them.
    #[doc(hidden)]
    pub fn frame_measurements(
        &self,
        window: AppWindowId,
        frame_sequence: u64,
    ) -> Option<WindowUiFrameCosts> {
        self.frame_measurements
            .as_ref()
            .filter(|sample| {
                sample.window == window && sample.costs.frame_sequence == frame_sequence
            })
            .map(|sample| sample.costs)
    }

    /// Layout the current lifecycle-owned Window publication through the exact shared authority.
    #[doc(hidden)]
    pub fn layout_window(
        &mut self,
        app: &mut Application,
        authority: &WindowUiAuthority,
        window: AppWindowId,
        services: &mut dyn UiServices,
        bounds: Rect,
        scale_factor: f32,
    ) -> Result<(), AuthoringError> {
        self.layout_window_for_phase(
            app,
            authority,
            window,
            services,
            bounds,
            scale_factor,
            false,
        )
    }

    /// Prepare input geometry against the current immutable publication snapshot.
    ///
    /// Input may follow a Resource mutation in the same coalesced batch before publication. This
    /// path keeps its environment coherent with that current product; presentation layout remains
    /// strict through `layout_window` and requires the invalidation to be published first.
    #[doc(hidden)]
    pub fn layout_window_for_input(
        &mut self,
        app: &mut Application,
        authority: &WindowUiAuthority,
        window: AppWindowId,
        services: &mut dyn UiServices,
        bounds: Rect,
        scale_factor: f32,
    ) -> Result<(), AuthoringError> {
        self.layout_window_for_phase(app, authority, window, services, bounds, scale_factor, true)
    }

    fn layout_window_for_phase(
        &mut self,
        app: &mut Application,
        authority: &WindowUiAuthority,
        window: AppWindowId,
        services: &mut dyn UiServices,
        bounds: Rect,
        scale_factor: f32,
        allow_stale_input_snapshot: bool,
    ) -> Result<(), AuthoringError> {
        let laid_out = with_current_product_phase_environment(
            &mut self.publications,
            app,
            authority,
            window,
            UiWindowExecutionPhase::Layout,
            allow_stale_input_snapshot,
            self.frame_measurements
                .as_mut()
                .filter(|sample| sample.window == window)
                .map(|sample| &mut sample.costs),
            |tree, app, phase| {
                tree.layout_all_in_phase(app, services, phase, bounds, scale_factor);
                tree.prepare_controlled_text_geometry_in_phase(app, services, phase, scale_factor);
            },
        )?;
        if laid_out.is_some()
            && let Some(product) =
                current_product_mut(&mut self.publications, app, authority, window)?
        {
            product.bounds = bounds;
        }
        Ok(())
    }

    /// Paint the complete lifecycle-owned Window and return its authoritative frame directory.
    #[doc(hidden)]
    pub fn paint_window(
        &mut self,
        app: &mut Application,
        authority: &WindowUiAuthority,
        window: AppWindowId,
        services: &mut dyn UiServices,
        bounds: Rect,
        scale_factor: f32,
    ) -> Result<WindowUiPaintOutput, AuthoringError> {
        let mut scene = fret_core::Scene::default();
        prepare_controlled_text_layout(
            &mut self.publications,
            app,
            authority,
            window,
            services,
            Some(scale_factor),
            self.frame_measurements
                .as_mut()
                .filter(|sample| sample.window == window)
                .map(|sample| &mut sample.costs),
        )?;
        let text_input = with_current_product_phase(
            &mut self.publications,
            app,
            authority,
            window,
            UiWindowExecutionPhase::Paint,
            self.frame_measurements
                .as_mut()
                .filter(|sample| sample.window == window)
                .map(|sample| &mut sample.costs),
            |tree, app, phase| {
                tree.paint_all_in_phase(app, services, phase, bounds, &mut scene, scale_factor);
                text_feedback::PaintedTextInput::capture(tree, app, phase)
            },
        )?
        .flatten();
        let mut costs = self
            .frame_measurements
            .as_mut()
            .filter(|sample| sample.window == window)
            .map(|sample| &mut sample.costs.scene_assembly);
        let recording_capacities = costs.as_ref().map(|_| scene.buffer_capacities());
        let (operation, mut compact_conversions) = match costs.as_deref_mut() {
            Some(costs) => (
                Some(&mut costs.operation),
                Some(&mut costs.compact_recording_conversions),
            ),
            None => (None, None),
        };
        let output = measurements::measure_result(operation, || {
            let mut manifest = fret_core::SceneChunkManifest::default();
            let chunk = fret_core::SceneChunk::from(scene);
            if let Some(count) = compact_conversions.as_mut()
                && chunk.recorded_buffer_capacities().is_none()
            {
                **count = count.saturating_add(1);
            }
            manifest.push(fret_core::SceneChunkManifestEntry::new(
                chunk,
                bounds,
                fret_core::Point::default(),
            ));
            let feedback = text_feedback::finish_capture(
                &self.publications,
                app,
                authority,
                window,
                text_input,
            )?;
            Ok::<_, AuthoringError>(WindowUiPaintOutput::new(manifest, feedback))
        })?;
        if let Some(costs) = costs {
            let manifest = output.manifest();
            let (op_capacity, text_capacity) = recording_capacities.unwrap();
            costs.recording_ops_capacity = costs
                .recording_ops_capacity
                .saturating_add(op_capacity as u64);
            costs.recording_text_capacity = costs
                .recording_text_capacity
                .saturating_add(text_capacity as u64);
            costs.recording_buffer_capacity_bytes =
                costs.recording_buffer_capacity_bytes.saturating_add(
                    (op_capacity * std::mem::size_of::<fret_core::SceneOp>()) as u64
                        + (text_capacity * std::mem::size_of::<fret_core::TextBlobId>()) as u64,
                );
            costs.scene_chunk_size_bytes = std::mem::size_of::<fret_core::SceneChunk>() as u64;
            costs.manifest_entry_size_bytes =
                std::mem::size_of::<fret_core::SceneChunkManifestEntry>() as u64;
            costs.boundary_fragment_entry_size_bytes =
                std::mem::size_of::<crate::tree::BoundarySceneFragmentEntry>() as u64;
            costs.manifest_entry_capacity = costs
                .manifest_entry_capacity
                .saturating_add(manifest.entries_capacity() as u64);
            costs.manifest_entry_capacity_bytes =
                costs.manifest_entry_capacity_bytes.saturating_add(
                    (manifest.entries_capacity()
                        * std::mem::size_of::<fret_core::SceneChunkManifestEntry>())
                        as u64,
                );
            costs.entries = costs.entries.saturating_add(manifest.len() as u64);
            for entry in manifest.entries() {
                let chunk = entry.chunk();
                costs.ops = costs.ops.saturating_add(chunk.ops_len() as u64);
                costs.text_blob_references = costs
                    .text_blob_references
                    .saturating_add(chunk.text_blob_ids().len() as u64);
                let payload = std::mem::size_of_val(chunk.ops()) as u64
                    + std::mem::size_of_val(chunk.text_blob_ids()) as u64;
                costs.logical_payload_bytes = costs.logical_payload_bytes.saturating_add(payload);
                if let Some((ops, text)) = chunk.recorded_buffer_capacities() {
                    let capacity = (ops * std::mem::size_of::<fret_core::SceneOp>()) as u64
                        + (text * std::mem::size_of::<fret_core::TextBlobId>()) as u64;
                    costs.recorded_entries = costs.recorded_entries.saturating_add(1);
                    costs.retained_recording_ops_capacity = costs
                        .retained_recording_ops_capacity
                        .saturating_add(ops as u64);
                    costs.retained_recording_text_capacity = costs
                        .retained_recording_text_capacity
                        .saturating_add(text as u64);
                    costs.retained_recording_capacity_bytes = costs
                        .retained_recording_capacity_bytes
                        .saturating_add(capacity);
                    costs.retained_recording_spare_bytes = costs
                        .retained_recording_spare_bytes
                        .saturating_add(capacity.saturating_sub(payload));
                } else {
                    costs.slice_entries = costs.slice_entries.saturating_add(1);
                    costs.arc_slice_payload_bytes =
                        costs.arc_slice_payload_bytes.saturating_add(payload);
                }
            }
        }
        Ok(output)
    }

    /// Dispatch one event only through the current lifecycle-owned Window publication.
    #[doc(hidden)]
    pub fn dispatch_window_event(
        &mut self,
        app: &mut Application,
        authority: &WindowUiAuthority,
        window: AppWindowId,
        services: &mut dyn UiServices,
        event: &Event,
    ) -> Result<(), AuthoringError> {
        prepare_controlled_text_layout(
            &mut self.publications,
            app,
            authority,
            window,
            services,
            None,
            self.frame_measurements
                .as_mut()
                .filter(|sample| sample.window == window)
                .map(|sample| &mut sample.costs),
        )?;
        with_current_product_phase(
            &mut self.publications,
            app,
            authority,
            window,
            UiWindowExecutionPhase::Dispatch,
            self.frame_measurements
                .as_mut()
                .filter(|sample| sample.window == window)
                .map(|sample| &mut sample.costs),
            |tree, app, phase| {
                tree.dispatch_event_in_phase(app, services, event, phase);
            },
        )?;
        Ok(())
    }

    /// Return code-free inspection data for the current lifecycle-owned Window publication.
    #[doc(hidden)]
    pub fn current_snapshot(
        &self,
        app: &Application,
        authority: &WindowUiAuthority,
        window: AppWindowId,
    ) -> Result<Option<WindowUiSnapshot>, AuthoringError> {
        current_snapshot(&self.publications, app, authority, window)
    }

    /// Rebuild one exact current Window from its counted authoring routes.
    ///
    /// The smallest current placement closure covering the batch is preferred. A complete
    /// Window-root closure republishes directly; a nested closure composes its fresh patch into a
    /// sealed preserved-sibling shell. Unsupported current overlay shapes fall back before any
    /// placement author code runs. Every removed route is restored or replaced before this method
    /// returns or resumes an author panic.
    /// `services` must belong to this exact Window's renderer and remain usable for retirement.
    #[doc(hidden)]
    pub fn republish_window(
        &mut self,
        app: &mut Application,
        services: &mut dyn UiServices,
        authority: &WindowUiAuthority,
        window: AppWindowId,
        invalidations: &LifecycleWindowInvalidationBatch,
    ) -> Result<WindowPublicationId, AuthoringError> {
        let measured = self
            .frame_measurements
            .as_ref()
            .is_some_and(|sample| sample.window == window);
        if !measured {
            return self.republish_window_exact(
                app,
                services,
                authority,
                window,
                invalidations.publication_id(),
                invalidations.placements(),
            );
        }
        let store_before = self.storage_measurements();
        if let Some(sample) = &mut self.frame_measurements {
            sample.costs.store_before_publication = Some(store_before);
        }
        let started = fret_core::time::Instant::now();
        let result = catch_unwind(AssertUnwindSafe(|| {
            self.republish_window_exact(
                app,
                services,
                authority,
                window,
                invalidations.publication_id(),
                invalidations.placements(),
            )
        }));
        let elapsed = started.elapsed();
        let store_after = self.storage_measurements();
        if let Some(sample) = &mut self.frame_measurements {
            sample.costs.store_after_publication = Some(store_after);
            sample
                .costs
                .publication
                .record(elapsed, !matches!(&result, Ok(Ok(_))));
        }
        match result {
            Ok(result) => result,
            Err(panic) => resume_unwind(panic),
        }
    }

    fn republish_window_exact(
        &mut self,
        app: &mut Application,
        services: &mut dyn UiServices,
        authority: &WindowUiAuthority,
        window: AppWindowId,
        expected_publication: WindowPublicationId,
        invalidated_placements: &[ViewPlacementId],
    ) -> Result<WindowPublicationId, AuthoringError> {
        authority.validate(app)?;
        app.validate_current_view_placement_batch_for_ui(
            expected_publication,
            invalidated_placements,
        )?;
        let window_scope = app.window_scope_for_platform_window(window)?;
        if app.window_publication_head(window_scope)? != Some(expected_publication) {
            return Err(WindowPublicationError::StalePublication {
                publication: expected_publication,
            }
            .into());
        }
        let current = self.publications.get(&expected_publication).ok_or(
            AuthoringError::MissingWindowPublication {
                publication: expected_publication,
            },
        )?;
        if current.platform_window != window || current.window_scope != window_scope {
            return Err(WindowPublicationError::PlatformWindowBindingMismatch {
                platform_window: window,
                expected: window_scope,
                actual: current.window_scope,
            }
            .into());
        }
        if invalidated_placements.iter().copied().any(|placement| {
            !current
                .placements
                .values()
                .any(|binding| binding.placement == placement)
        }) {
            return Err(WindowPublicationError::StalePublication {
                publication: expected_publication,
            }
            .into());
        }
        if let Some(sample) = self
            .frame_measurements
            .as_mut()
            .filter(|sample| sample.window == window)
        {
            sample.costs.storage.current_before = Some(current.storage_measurements());
        }
        let bounds = current.bounds;
        let root_name = Arc::clone(&current.root_name);
        let placement_closure = {
            let snapshot = current.capture_placement_authoring_snapshot()?;
            snapshot
                .smallest_covering_source_closure(invalidated_placements)?
                .and_then(|(placement, source)| {
                    let seed = current.placement_authoring_seeds.get(&placement)?;
                    Some((
                        placement,
                        source,
                        seed.context_placement
                            == crate::interaction_snapshot::InteractionPlacement::WindowRoot,
                    ))
                })
        };
        if let Some((placement, source, window_root)) = placement_closure {
            if window_root && source.len() == current.placements.len() {
                return self.republish_complete_root_placement(
                    app,
                    services,
                    authority,
                    window,
                    window_scope,
                    expected_publication,
                    invalidated_placements,
                    placement,
                );
            }
            if !window_root
                && let Some(publication) = self.republish_partial_placement(
                    app,
                    services,
                    authority,
                    window,
                    window_scope,
                    expected_publication,
                    invalidated_placements,
                    placement,
                    source,
                )?
            {
                return Ok(publication);
            }
        }
        let mut route = self.root_authoring_routes.remove(&window).ok_or(
            WindowPublicationError::PublicationRetentionFailed {
                publication: expected_publication,
            },
        )?;
        if route.window_scope() != window_scope {
            let replaced = self.root_authoring_routes.insert(window, route);
            debug_assert!(replaced.is_none());
            return Err(WindowPublicationError::PublicationRetentionFailed {
                publication: expected_publication,
            }
            .into());
        }

        let published = catch_unwind(AssertUnwindSafe(|| {
            route.with_active(app, authority, window_scope, |authoring, app| {
                authoring.publish(
                    &mut self.publications,
                    &mut self.recovery_reporters,
                    &mut self.placement_authoring_routes,
                    app,
                    services,
                    authority,
                    window,
                    bounds,
                    root_name.as_ref(),
                    self.frame_measurements
                        .as_mut()
                        .filter(|sample| sample.window == window)
                        .map(|sample| &mut sample.costs),
                )
            })
        }));
        let replaced = self.root_authoring_routes.insert(window, route);
        debug_assert!(
            replaced.is_none(),
            "one lifecycle Window retains exactly one counted root authoring route"
        );
        match published {
            Ok(Ok(result)) => result,
            Ok(Err(error)) => Err(error.into()),
            Err(panic) => resume_unwind(panic),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn republish_complete_root_placement(
        &mut self,
        app: &mut Application,
        services: &mut dyn UiServices,
        authority: &WindowUiAuthority,
        window: AppWindowId,
        window_scope: fret_runtime::resource::ScopeId,
        source_publication: WindowPublicationId,
        invalidated_placements: &[ViewPlacementId],
        placement: ViewPlacementId,
    ) -> Result<WindowPublicationId, AuthoringError> {
        let bounds = self
            .publications
            .get(&source_publication)
            .ok_or(AuthoringError::MissingWindowPublication {
                publication: source_publication,
            })?
            .bounds;
        let mut route = self
            .placement_authoring_routes
            .remove(&placement)
            .ok_or(WindowPublicationError::PlacementAuthoringRouteMismatch { placement })?;
        if route.window_scope() != window_scope
            || route.anchor_publication() != source_publication
            || route.placement_id() != placement
        {
            let replaced = self.placement_authoring_routes.insert(placement, route);
            debug_assert!(replaced.is_none());
            return Err(
                WindowPublicationError::PlacementAuthoringRouteMismatch { placement }.into(),
            );
        }

        let mut frame_scope = app.begin_window_publication_frame_scope();
        let published = catch_unwind(AssertUnwindSafe(|| {
            let draft = app.begin_window_publication(authority, window_scope)?;
            app.bind_window_publication_frame_scope(authority, &draft, &mut frame_scope)?;
            let parts = {
                let current = self.publications.get(&source_publication).ok_or(
                    AuthoringError::MissingWindowPublication {
                        publication: source_publication,
                    },
                )?;
                let snapshot = current.capture_placement_authoring_snapshot()?;
                let attempt = app.begin_view_render(&draft, placement)?;
                let patch = crate::authoring::prepare_window_placement_authoring_patch(
                    &mut route, attempt, app, window, bounds, &draft, &snapshot,
                )?;
                current
                    .compose_complete_placement_patch(
                        app,
                        &mut frame_scope,
                        patch,
                        self.frame_measurements
                            .as_mut()
                            .filter(|sample| sample.window == window)
                            .map(|sample| &mut sample.costs.construction),
                    )?
                    .into_parts()
            };
            publish_complete_placement_patch_into(
                &mut self.publications,
                &mut self.recovery_reporters,
                &mut self.placement_authoring_routes,
                app,
                services,
                authority,
                window,
                source_publication,
                invalidated_placements,
                draft,
                parts,
                self.frame_measurements
                    .as_mut()
                    .filter(|sample| sample.window == window)
                    .map(|sample| &mut sample.costs),
            )
        }));

        let current_head = app.window_publication_head(window_scope).ok().flatten();
        if current_head == Some(route.anchor_publication()) {
            let replaced = self.placement_authoring_routes.insert(placement, route);
            debug_assert!(
                replaced.is_none(),
                "one committed placement retains exactly one counted authoring route"
            );
        } else {
            drop(route);
        }

        match published {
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
                resume_unwind(panic)
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn republish_partial_placement(
        &mut self,
        app: &mut Application,
        services: &mut dyn UiServices,
        authority: &WindowUiAuthority,
        window: AppWindowId,
        window_scope: fret_runtime::resource::ScopeId,
        source_publication: WindowPublicationId,
        invalidated_placements: &[ViewPlacementId],
        placement: ViewPlacementId,
        source_placements: Vec<ViewPlacementId>,
    ) -> Result<Option<WindowPublicationId>, AuthoringError> {
        let mut frame_scope = app.begin_window_publication_frame_scope();
        let staged = catch_unwind(AssertUnwindSafe(|| {
            let draft = app.begin_window_publication(authority, window_scope)?;
            app.bind_window_publication_frame_scope(authority, &draft, &mut frame_scope)?;
            let shell = {
                let current = self.publications.get(&source_publication).ok_or(
                    AuthoringError::MissingWindowPublication {
                        publication: source_publication,
                    },
                )?;
                let root_binding = current
                    .placement_authoring_seeds
                    .get(&placement)
                    .filter(|seed| seed.binding.placement == placement)
                    .map(|seed| seed.binding)
                    .ok_or(WindowPublicationError::PlacementPlanMismatch {
                        publication: draft.id(),
                    })?;
                current.prepare_preserved_window_ui_shell(
                    app,
                    draft.id(),
                    root_binding,
                    source_placements,
                    self.frame_measurements
                        .as_mut()
                        .filter(|sample| sample.window == window)
                        .map(|sample| &mut sample.costs.construction),
                )?
            };
            Ok::<_, AuthoringError>((draft, shell))
        }));
        let (draft, shell) = match staged {
            Ok(Ok(staged)) => staged,
            Ok(Err(error)) => {
                return match frame_scope.finish() {
                    Ok(()) => Err(error),
                    Err(error) => Err(WindowPublicationError::Runtime(error).into()),
                };
            }
            Err(panic) => {
                frame_scope.fail_closed();
                resume_unwind(panic)
            }
        };
        let Some(shell) = shell else {
            drop(draft);
            return match frame_scope.finish() {
                Ok(()) => Ok(None),
                Err(error) => Err(WindowPublicationError::Runtime(error).into()),
            };
        };

        let mut route = match self.placement_authoring_routes.remove(&placement) {
            Some(route) => route,
            None => {
                drop(draft);
                let error = WindowPublicationError::PlacementAuthoringRouteMismatch { placement };
                return match frame_scope.finish() {
                    Ok(()) => Err(error.into()),
                    Err(error) => Err(WindowPublicationError::Runtime(error).into()),
                };
            }
        };
        if route.window_scope() != window_scope
            || route.anchor_publication() != source_publication
            || route.placement_id() != placement
        {
            let replaced = self.placement_authoring_routes.insert(placement, route);
            debug_assert!(replaced.is_none());
            drop(draft);
            let error = WindowPublicationError::PlacementAuthoringRouteMismatch { placement };
            return match frame_scope.finish() {
                Ok(()) => Err(error.into()),
                Err(error) => Err(WindowPublicationError::Runtime(error).into()),
            };
        }

        let published = catch_unwind(AssertUnwindSafe(|| {
            let parts = {
                let current = self.publications.get(&source_publication).ok_or(
                    AuthoringError::MissingWindowPublication {
                        publication: source_publication,
                    },
                )?;
                let snapshot = current.capture_placement_authoring_snapshot()?;
                let attempt = app.begin_view_render(&draft, placement)?;
                let patch = crate::authoring::prepare_window_placement_authoring_patch(
                    &mut route,
                    attempt,
                    app,
                    window,
                    current.bounds,
                    &draft,
                    &snapshot,
                )?;
                shell
                    .compose(
                        app,
                        &mut frame_scope,
                        patch,
                        Some(current),
                        self.frame_measurements
                            .as_mut()
                            .filter(|sample| sample.window == window)
                            .map(|sample| &mut sample.costs.construction),
                    )?
                    .into_parts()
            };
            publish_partial_placement_patch_into(
                &mut self.publications,
                &mut self.recovery_reporters,
                &mut self.placement_authoring_routes,
                app,
                services,
                authority,
                window,
                source_publication,
                invalidated_placements,
                draft,
                parts,
                self.frame_measurements
                    .as_mut()
                    .filter(|sample| sample.window == window)
                    .map(|sample| &mut sample.costs),
            )
        }));

        let current_head = app.window_publication_head(window_scope).ok().flatten();
        if current_head == Some(route.anchor_publication()) {
            let replaced = self.placement_authoring_routes.insert(placement, route);
            debug_assert!(
                replaced.is_none(),
                "one committed placement retains exactly one counted authoring route"
            );
        } else {
            drop(route);
        }

        match published {
            Ok(result) => {
                let preserves_committed_restart_outcome = result
                    .as_ref()
                    .err()
                    .is_some_and(AuthoringError::preserves_committed_restart_outcome);
                match frame_scope.finish() {
                    Ok(()) => result.map(Some),
                    Err(_) if preserves_committed_restart_outcome => result.map(Some),
                    Err(error) => Err(WindowPublicationError::Runtime(error).into()),
                }
            }
            Err(panic) => {
                frame_scope.fail_closed();
                resume_unwind(panic)
            }
        }
    }

    /// Publishes an initial homogeneous Window batch through the lifecycle-owned authority.
    #[doc(hidden)]
    pub fn publish_initial_window_batch<V>(
        &mut self,
        authorization: LifecycleInitialWindowBatchPublishAuthorization<'_>,
        members: Vec<InitialWindowUiBatchMember<V>>,
    ) -> LifecycleInitialWindowUiBatchOutcome<V>
    where
        V: View,
    {
        if authorization.len() != members.len()
            || members.iter().enumerate().any(|(index, member)| {
                !authorization.matches_member(index, member.window, member.root.id())
            })
        {
            return LifecycleInitialWindowUiBatchOutcome {
                receipt: Some(authorization.into_receipt()),
                outcome: Some(InitialWindowUiBatchOutcome::Rejected {
                    roots: members.into_iter().map(|member| member.root).collect(),
                    error: WindowPublicationError::FreshWindowPublicationBatchMismatch.into(),
                }),
            };
        }
        // SAFETY: the exact ordered members were validated above, and the raw runtime parts are
        // consumed immediately by this owner-crate publication kernel without escaping.
        let (app, authority, receipt) =
            unsafe { authorization.into_application_authority_and_receipt() };
        LifecycleInitialWindowUiBatchOutcome {
            receipt: Some(receipt),
            outcome: Some(publish_initial_window_batch_into(
                &mut self.publications,
                &mut self.root_authoring_routes,
                &mut self.placement_authoring_routes,
                Some(&mut self.recovery_reporters),
                app,
                authority,
                members,
                |_, _| {},
            )),
        }
    }

    /// Publishes one sealed static heterogeneous initial Window family through one lifecycle
    /// authorization and one atomic fresh-head commit.
    #[doc(hidden)]
    #[allow(private_bounds)]
    pub fn publish_initial_window_static_batch<S>(
        &mut self,
        authorization: LifecycleInitialWindowBatchPublishAuthorization<'_>,
        members: S,
        capture_test_ids: bool,
    ) -> LifecycleInitialWindowUiStaticBatchOutcome<S>
    where
        S: InitialWindowUiStaticBatch<
                Roots = <S as InitialWindowUiStaticBatchImplementation>::Roots,
            > + InitialWindowUiStaticBatchImplementation,
        S::RuntimeBatch:
            LifecycleInitialWindowStaticBatch<Roots = <S as InitialWindowUiStaticBatch>::Roots>,
    {
        if authorization.len() != <S as InitialWindowUiStaticBatchImplementation>::LEN
            || !<S as InitialWindowUiStaticBatchImplementation>::matches(
                &members,
                &authorization,
                0,
            )
        {
            return LifecycleInitialWindowUiStaticBatchOutcome {
                receipt: Some(authorization.into_receipt()),
                outcome: Some(InitialWindowUiStaticBatchOutcome::Rejected {
                    roots: <S as InitialWindowUiStaticBatchImplementation>::into_roots(members),
                    error: WindowPublicationError::FreshWindowPublicationBatchMismatch.into(),
                }),
                published_test_ids: None,
            };
        }
        let mut observed_windows = Vec::new();
        if capture_test_ids {
            if observed_windows
                .try_reserve_exact(<S as InitialWindowUiStaticBatchImplementation>::LEN)
                .is_err()
            {
                return LifecycleInitialWindowUiStaticBatchOutcome {
                    receipt: Some(authorization.into_receipt()),
                    outcome: Some(InitialWindowUiStaticBatchOutcome::Rejected {
                        roots: <S as InitialWindowUiStaticBatchImplementation>::into_roots(members),
                        error: AuthoringError::PublicationCapacity,
                    }),
                    published_test_ids: None,
                };
            }
            <S as InitialWindowUiStaticBatchImplementation>::collect_windows(
                &members,
                &mut observed_windows,
            );
        }
        // SAFETY: the complete ordered static family was authenticated above. The raw runtime
        // parts remain inside this owner-crate call and feed the existing root-neutral kernel.
        let (app, authority, receipt) =
            unsafe { authorization.into_application_authority_and_receipt() };
        let mut outcome = LifecycleInitialWindowUiStaticBatchOutcome {
            receipt: Some(receipt),
            outcome: Some(publish_initial_window_static_batch_into::<S>(
                &mut self.publications,
                &mut self.root_authoring_routes,
                &mut self.placement_authoring_routes,
                Some(&mut self.recovery_reporters),
                app,
                authority,
                members,
            )),
            published_test_ids: None,
        };
        if capture_test_ids
            && matches!(
                outcome.outcome.as_ref(),
                Some(InitialWindowUiStaticBatchOutcome::Accepted(_))
            )
        {
            let mut test_ids = Vec::with_capacity(observed_windows.len());
            for window in observed_windows {
                let product = current_product(&self.publications, app, authority, window)
                    .expect("an accepted initial Window observation retains valid authority")
                    .expect("an accepted initial Window observation retains its current product");
                test_ids.push((window, published_test_ids(product)));
            }
            outcome.published_test_ids = Some(test_ids);
        }
        outcome
    }

    /// Prepare the exact UI-product set before runtime retirement becomes irreversible.
    #[doc(hidden)]
    pub fn prepare_window_retirement(
        &self,
        app: &Application,
        authority: &WindowUiAuthority,
        platform_window: AppWindowId,
        window_scope: fret_runtime::resource::ScopeId,
        expected_head: WindowPublicationId,
    ) -> Result<PreparedLifecycleWindowUiRetirement, AuthoringError> {
        app.validate_lifecycle_window_publication_coordinate(
            authority,
            platform_window,
            window_scope,
            expected_head,
        )?;
        let head = self.publications.get(&expected_head).ok_or(
            AuthoringError::MissingWindowPublication {
                publication: expected_head,
            },
        )?;
        if head.platform_window != platform_window || head.window_scope != window_scope {
            return Err(WindowPublicationError::PlatformWindowBindingMismatch {
                platform_window,
                expected: window_scope,
                actual: head.window_scope,
            }
            .into());
        }

        let count = self
            .publications
            .values()
            .filter(|product| product.window_scope == window_scope)
            .count();
        let mut publications = Vec::new();
        publications
            .try_reserve_exact(count)
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        publications.push(expected_head);
        publications.extend(
            self.publications
                .iter()
                .filter_map(|(publication, product)| {
                    (product.window_scope == window_scope && *publication != expected_head)
                        .then_some(*publication)
                }),
        );
        for publication in &publications {
            if !self
                .recovery_reporters
                .iter()
                .any(|(candidate, _)| candidate == publication)
            {
                return Err(WindowPublicationError::PublicationRetentionFailed {
                    publication: *publication,
                }
                .into());
            }
        }
        let route = self.root_authoring_routes.get(&platform_window).ok_or(
            WindowPublicationError::PublicationRetentionFailed {
                publication: expected_head,
            },
        )?;
        if route.window_scope() != window_scope {
            return Err(WindowPublicationError::PublicationRetentionFailed {
                publication: expected_head,
            }
            .into());
        }
        if app.restart_reason().is_none() {
            validate_complete_placement_authoring_routes(
                &self.placement_authoring_routes,
                expected_head,
                head.window_scope,
                &head.placements,
            )?;
        }
        Ok(PreparedLifecycleWindowUiRetirement {
            platform_window,
            window_scope,
            expected_head,
            publications,
            runtime_started: false,
            root_route_released: false,
            placement_routes_released: false,
            ui_products_released: false,
            resource_cleanup_failed: false,
            recovery_required: false,
            completed: false,
        })
    }

    /// Poll one exact lifecycle Window retirement without losing pending UI-product custody.
    /// `services` is borrowed from the same Window target even after surface release begins.
    #[doc(hidden)]
    pub fn poll_window_retirement(
        &mut self,
        app: &mut Application,
        services: &mut dyn UiServices,
        authority: &WindowUiAuthority,
        prepared: &mut PreparedLifecycleWindowUiRetirement,
    ) -> Result<Option<WindowCloseStatus>, AuthoringError> {
        if prepared.completed || prepared.resource_cleanup_failed {
            return Err(WindowPublicationError::UiWindowRetirementFailed {
                window: prepared.window_scope,
            }
            .into());
        }
        if !prepared.runtime_started {
            app.validate_lifecycle_window_publication_coordinate(
                authority,
                prepared.platform_window,
                prepared.window_scope,
                prepared.expected_head,
            )?;
            for publication in &prepared.publications {
                let product = self.publications.get(publication).ok_or(
                    AuthoringError::MissingWindowPublication {
                        publication: *publication,
                    },
                )?;
                if product.platform_window != prepared.platform_window
                    || product.window_scope != prepared.window_scope
                {
                    return Err(WindowPublicationError::UiWindowRetirementFailed {
                        window: prepared.window_scope,
                    }
                    .into());
                }
                if !self
                    .recovery_reporters
                    .iter()
                    .any(|(candidate, _)| candidate == publication)
                {
                    return Err(WindowPublicationError::PublicationRetentionFailed {
                        publication: *publication,
                    }
                    .into());
                }
            }
        }

        let mut route_release = self.prepare_lifecycle_window_route_release(prepared)?;
        let window = match app
            .close_lifecycle_managed_platform_window(authority, prepared.platform_window)
        {
            Ok(window) => window,
            Err(WindowPublicationError::UiWindowRetirementPending { window })
                if window == prepared.window_scope =>
            {
                prepared.runtime_started = true;
                self.release_lifecycle_window_routes(prepared, route_release.take());
                self.release_lifecycle_window_ui_products(app, services, prepared)?;
                match app
                    .close_lifecycle_managed_platform_window(authority, prepared.platform_window)
                {
                    Ok(window) => window,
                    Err(WindowPublicationError::UiWindowRetirementPending { window })
                        if window == prepared.window_scope =>
                    {
                        return Ok(None);
                    }
                    Err(error @ WindowPublicationError::UiWindowRetirementFailed { window })
                        if window == prepared.window_scope =>
                    {
                        return Err(error.into());
                    }
                    Err(error) => return Err(error.into()),
                }
            }
            Err(error @ WindowPublicationError::UiWindowRetirementFailed { window })
                if window == prepared.window_scope =>
            {
                prepared.runtime_started = true;
                self.release_lifecycle_window_routes(prepared, route_release.take());
                self.release_lifecycle_window_ui_products(app, services, prepared)?;
                return Err(error.into());
            }
            Err(error) => return Err(error.into()),
        };
        if window != prepared.window_scope {
            return Err(WindowPublicationError::PlatformWindowBindingMismatch {
                platform_window: prepared.platform_window,
                expected: prepared.window_scope,
                actual: window,
            }
            .into());
        }
        self.release_lifecycle_window_routes(prepared, route_release.take());
        prepared.runtime_started = true;
        self.release_lifecycle_window_ui_products(app, services, prepared)?;
        prepared.completed = true;
        prepared.recovery_required |= app.restart_reason().is_some();
        Ok(Some(WindowCloseStatus {
            retired_publications: prepared.publications.len(),
            recovery_required: prepared.recovery_required,
        }))
    }

    fn release_lifecycle_window_ui_products(
        &mut self,
        app: &Application,
        services: &mut dyn UiServices,
        prepared: &mut PreparedLifecycleWindowUiRetirement,
    ) -> Result<(), AuthoringError> {
        if prepared.resource_cleanup_failed {
            return Err(WindowPublicationError::UiWindowRetirementFailed {
                window: prepared.window_scope,
            }
            .into());
        }
        if prepared.ui_products_released {
            prepared.recovery_required |= app.restart_reason().is_some();
            return Ok(());
        }

        let mut recovery_required = app.restart_reason().is_some();
        for publication in &prepared.publications {
            let product = self.publications.remove(publication).ok_or(
                AuthoringError::MissingWindowPublication {
                    publication: *publication,
                },
            )?;
            let reporter = self
                .recovery_reporters
                .iter()
                .position(|(candidate, _)| candidate == publication)
                .map(|index| self.recovery_reporters.remove(index).1)
                .expect("a prepared lifecycle UI product retains its recovery reporter");
            let product = match cleanup_ui_publication_resources(product, services) {
                Ok(product) => product,
                Err(()) => {
                    prepared.resource_cleanup_failed = true;
                    reporter.request_sibling_cleanup_restart_no_unwind();
                    prepared.recovery_required = true;
                    return Err(WindowPublicationError::UiWindowRetirementFailed {
                        window: prepared.window_scope,
                    }
                    .into());
                }
            };
            let restart_required = matches!(
                drop_ui_publication_with_reporter(product, &reporter),
                WindowUiRetentionFinish::RestartRequired
            );
            if restart_required {
                reporter.request_sibling_cleanup_restart_no_unwind();
            }
            recovery_required |= restart_required;
        }
        prepared.ui_products_released = true;
        prepared.recovery_required |= recovery_required || app.restart_reason().is_some();
        Ok(())
    }

    fn prepare_lifecycle_window_route_release(
        &self,
        prepared: &PreparedLifecycleWindowUiRetirement,
    ) -> Result<Option<PreparedPlacementAuthoringRouteRelease>, AuthoringError> {
        if !prepared.root_route_released {
            let route = self
                .root_authoring_routes
                .get(&prepared.platform_window)
                .ok_or(WindowPublicationError::PublicationRetentionFailed {
                    publication: prepared.expected_head,
                })?;
            if route.window_scope() != prepared.window_scope {
                return Err(WindowPublicationError::PublicationRetentionFailed {
                    publication: prepared.expected_head,
                }
                .into());
            }
        }
        if prepared.placement_routes_released {
            Ok(None)
        } else {
            PreparedPlacementAuthoringRouteRelease::prepare(
                &self.placement_authoring_routes,
                &self.publications,
                prepared.window_scope,
                &prepared.publications,
            )
            .map(Some)
        }
    }

    fn release_lifecycle_window_routes(
        &mut self,
        prepared: &mut PreparedLifecycleWindowUiRetirement,
        placement_release: Option<PreparedPlacementAuthoringRouteRelease>,
    ) {
        if let Some(placement_release) = placement_release {
            placement_release.release(&mut self.placement_authoring_routes);
            prepared.placement_routes_released = true;
        }
        if !prepared.root_route_released {
            let route = self
                .root_authoring_routes
                .remove(&prepared.platform_window)
                .expect("root route presence was preflighted before release");
            drop(route);
            prepared.root_route_released = true;
        }
    }

    #[doc(hidden)]
    pub fn is_empty(&self) -> bool {
        self.publications.is_empty()
            && self.recovery_reporters.is_empty()
            && self.root_authoring_routes.is_empty()
            && self.placement_authoring_routes.is_empty()
    }
}

fn publish_initial_window_static_batch_into<S>(
    publications: &mut HashMap<WindowPublicationId, WindowUiPublication>,
    installed_routes: &mut HashMap<AppWindowId, CountedWindowRootAuthoringRoute>,
    installed_placement_routes: &mut HashMap<ViewPlacementId, CountedViewPlacementAuthoringRoute>,
    mut installed_reporters: Option<
        &mut Vec<(WindowPublicationId, WindowPublicationSiblingCleanupReporter)>,
    >,
    app: &mut Application,
    authority: &WindowUiAuthority,
    members: S,
) -> InitialWindowUiStaticBatchOutcome<<S as InitialWindowUiStaticBatch>::Roots>
where
    S: InitialWindowUiStaticBatch<Roots = <S as InitialWindowUiStaticBatchImplementation>::Roots>
        + InitialWindowUiStaticBatchImplementation,
    S::RuntimeBatch:
        LifecycleInitialWindowStaticBatch<Roots = <S as InitialWindowUiStaticBatch>::Roots>,
{
    let count = <S as InitialWindowUiStaticBatchImplementation>::LEN;
    let mut products = match InitialWindowUiProductLedger::with_capacity(count) {
        Ok(products) => products,
        Err(error) => {
            return InitialWindowUiStaticBatchOutcome::Rejected {
                roots: <S as InitialWindowUiStaticBatchImplementation>::into_roots(members),
                error,
            };
        }
    };
    if publications.try_reserve(count).is_err()
        || installed_routes.try_reserve(count).is_err()
        || installed_reporters
            .as_deref_mut()
            .is_some_and(|reporters| reporters.try_reserve_exact(count).is_err())
    {
        return InitialWindowUiStaticBatchOutcome::Rejected {
            roots: <S as InitialWindowUiStaticBatchImplementation>::into_roots(members),
            error: AuthoringError::PublicationCapacity,
        };
    }
    let mut runtime_members = Vec::new();
    if runtime_members.try_reserve_exact(count).is_err() {
        return InitialWindowUiStaticBatchOutcome::Rejected {
            roots: <S as InitialWindowUiStaticBatchImplementation>::into_roots(members),
            error: AuthoringError::PublicationCapacity,
        };
    }

    let mut prepared = match <S as InitialWindowUiStaticBatchImplementation>::prepare(
        members,
        app,
        authority,
        &mut products,
        0,
    ) {
        InitialWindowUiStaticPrepareOutcome::Prepared(prepared) => prepared,
        InitialWindowUiStaticPrepareOutcome::Rejected { roots, error } => {
            return InitialWindowUiStaticBatchOutcome::Rejected { roots, error };
        }
        InitialWindowUiStaticPrepareOutcome::RecoveryRequired { member, error } => {
            return InitialWindowUiStaticBatchOutcome::PrecommitRecoveryRequired { member, error };
        }
    };

    let mut first_error = None;
    prepared.finish_frames(&mut first_error);
    if let Some(error) = first_error {
        return match abort_prepared_initial_window_ui_static_batch(prepared, &mut products) {
            Ok(roots) => InitialWindowUiStaticBatchOutcome::Rejected {
                roots,
                error: error.into(),
            },
            Err(cleanup_error) => InitialWindowUiStaticBatchOutcome::PrecommitRecoveryRequired {
                member: None,
                error: cleanup_error.into(),
            },
        };
    }

    let restorer = prepared.into_runtime_parts(&mut runtime_members, &mut products);
    match publish_prepared_initial_window_ui_batch(
        publications,
        installed_routes,
        installed_placement_routes,
        installed_reporters,
        app,
        authority,
        runtime_members,
        restorer,
        products,
        |_, _| {},
    ) {
        PreparedInitialWindowUiBatchOutcome::Rejected { roots, error } => {
            InitialWindowUiStaticBatchOutcome::Rejected { roots, error }
        }
        PreparedInitialWindowUiBatchOutcome::PrecommitRecoveryRequired { member, error } => {
            InitialWindowUiStaticBatchOutcome::PrecommitRecoveryRequired { member, error }
        }
        PreparedInitialWindowUiBatchOutcome::Accepted(batch) => {
            InitialWindowUiStaticBatchOutcome::Accepted(batch)
        }
        PreparedInitialWindowUiBatchOutcome::RecoveryRequired(batch) => {
            InitialWindowUiStaticBatchOutcome::RecoveryRequired(batch)
        }
    }
}

fn publish_initial_window_batch_into<V, F>(
    publications: &mut HashMap<WindowPublicationId, WindowUiPublication>,
    installed_routes: &mut HashMap<AppWindowId, CountedWindowRootAuthoringRoute>,
    installed_placement_routes: &mut HashMap<ViewPlacementId, CountedViewPlacementAuthoringRoute>,
    mut installed_reporters: Option<
        &mut Vec<(WindowPublicationId, WindowPublicationSiblingCleanupReporter)>,
    >,
    app: &mut Application,
    authority: &WindowUiAuthority,
    members: Vec<InitialWindowUiBatchMember<V>>,
    before_head_commit: F,
) -> InitialWindowUiBatchOutcome<V>
where
    V: View,
    F: FnOnce(&mut HashMap<WindowPublicationId, WindowUiPublication>, &Application),
{
    if members.is_empty() {
        return InitialWindowUiBatchOutcome::Rejected {
            roots: Vec::new(),
            error: WindowPublicationError::FreshWindowPublicationBatchMismatch.into(),
        };
    }
    let count = members.len();
    let mut products = match InitialWindowUiProductLedger::with_capacity(count) {
        Ok(products) => products,
        Err(error) => {
            return InitialWindowUiBatchOutcome::Rejected {
                roots: members.into_iter().map(|member| member.root).collect(),
                error,
            };
        }
    };
    if publications.try_reserve(count).is_err() || installed_routes.try_reserve(count).is_err() {
        return InitialWindowUiBatchOutcome::Rejected {
            roots: members.into_iter().map(|member| member.root).collect(),
            error: AuthoringError::PublicationCapacity,
        };
    }
    if installed_reporters
        .as_deref_mut()
        .is_some_and(|reporters| reporters.try_reserve_exact(count).is_err())
    {
        return InitialWindowUiBatchOutcome::Rejected {
            roots: members.into_iter().map(|member| member.root).collect(),
            error: AuthoringError::PublicationCapacity,
        };
    }
    let mut prepared = Vec::new();
    if prepared.try_reserve_exact(count).is_err() {
        return InitialWindowUiBatchOutcome::Rejected {
            roots: members.into_iter().map(|member| member.root).collect(),
            error: AuthoringError::PublicationCapacity,
        };
    }
    let mut input = members.into_iter();
    while let Some(member) = input.next() {
        let InitialWindowUiBatchMember {
            window,
            bounds,
            root_name,
            root,
            _lifecycle: _,
        } = member;
        let mut root = Some(root);
        match prepare_initial_window_ui_member(app, authority, window, bounds, root_name, &mut root)
        {
            Ok(member) => prepared.push(member),
            Err(error) => {
                let mut roots =
                    match abort_prepared_initial_window_ui_members(prepared, &mut products) {
                        Ok(roots) => roots,
                        Err(cleanup_error) => {
                            if let Some(root) = root.take() {
                                std::mem::forget(root);
                            }
                            for member in input {
                                std::mem::forget(member.root);
                            }
                            return InitialWindowUiBatchOutcome::PrecommitRecoveryRequired {
                                member: None,
                                error: cleanup_error.into(),
                            };
                        }
                    };
                roots.push(
                    root.take()
                        .expect("a pre-transfer rejection returns the exact initial Window root"),
                );
                roots.extend(input.map(|member| member.root));
                return InitialWindowUiBatchOutcome::Rejected { roots, error };
            }
        }
    }
    if let Err(error) = finish_initial_window_ui_frames(&mut prepared) {
        let roots = match abort_prepared_initial_window_ui_members(prepared, &mut products) {
            Ok(roots) => roots,
            Err(cleanup_error) => {
                return InitialWindowUiBatchOutcome::PrecommitRecoveryRequired {
                    member: None,
                    error: cleanup_error.into(),
                };
            }
        };
        return InitialWindowUiBatchOutcome::Rejected {
            roots,
            error: error.into(),
        };
    }

    let mut runtime_members = Vec::new();
    if runtime_members.try_reserve_exact(count).is_err() {
        let roots = match abort_prepared_initial_window_ui_members(prepared, &mut products) {
            Ok(roots) => roots,
            Err(cleanup_error) => {
                return InitialWindowUiBatchOutcome::PrecommitRecoveryRequired {
                    member: None,
                    error: cleanup_error.into(),
                };
            }
        };
        return InitialWindowUiBatchOutcome::Rejected {
            roots,
            error: AuthoringError::PublicationCapacity,
        };
    }
    let mut root_reifiers = Vec::new();
    if root_reifiers.try_reserve_exact(count).is_err() {
        let roots = match abort_prepared_initial_window_ui_members(prepared, &mut products) {
            Ok(roots) => roots,
            Err(cleanup_error) => {
                return InitialWindowUiBatchOutcome::PrecommitRecoveryRequired {
                    member: None,
                    error: cleanup_error.into(),
                };
            }
        };
        return InitialWindowUiBatchOutcome::Rejected {
            roots,
            error: AuthoringError::PublicationCapacity,
        };
    }
    split_initial_window_ui_members(
        prepared,
        &mut runtime_members,
        &mut root_reifiers,
        &mut products,
    );
    match publish_prepared_initial_window_ui_batch(
        publications,
        installed_routes,
        installed_placement_routes,
        installed_reporters,
        app,
        authority,
        runtime_members,
        HomogeneousInitialWindowUiRootRestorer {
            reifiers: root_reifiers,
        },
        products,
        before_head_commit,
    ) {
        PreparedInitialWindowUiBatchOutcome::Rejected { roots, error } => {
            InitialWindowUiBatchOutcome::Rejected { roots, error }
        }
        PreparedInitialWindowUiBatchOutcome::PrecommitRecoveryRequired { member, error } => {
            InitialWindowUiBatchOutcome::PrecommitRecoveryRequired { member, error }
        }
        PreparedInitialWindowUiBatchOutcome::Accepted(batch) => {
            InitialWindowUiBatchOutcome::Accepted(batch)
        }
        PreparedInitialWindowUiBatchOutcome::RecoveryRequired(batch) => {
            InitialWindowUiBatchOutcome::RecoveryRequired(batch)
        }
    }
}

impl Default for LifecycleWindowUiStore {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for LifecycleWindowUiStore {
    fn drop(&mut self) {
        for (publication, reporter) in std::mem::take(&mut self.recovery_reporters) {
            reporter.request_sibling_cleanup_restart_no_unwind();
            let Some(product) = self.publications.remove(&publication) else {
                continue;
            };
            // A lifecycle store never owns the authority required to retire runtime heads. Losing
            // the store with live products is therefore an incomplete final-exit transaction, not
            // permission to run code-bearing product destructors out of protocol order.
            std::mem::forget(product);
        }
        debug_assert!(
            self.publications.is_empty(),
            "every lifecycle UI product must retain an exact recovery reporter"
        );
        for (_, product) in self.publications.drain() {
            std::mem::forget(product);
        }
        for (_, route) in self.root_authoring_routes.drain() {
            std::mem::forget(route);
        }
        for (_, route) in self.placement_authoring_routes.drain() {
            std::mem::forget(route);
        }
    }
}

fn current_publication_id(
    app: &Application,
    authority: &WindowUiAuthority,
    window: AppWindowId,
) -> Result<Option<WindowPublicationId>, AuthoringError> {
    authority.validate(app)?;
    let window_scope = app.window_scope_for_platform_window(window)?;
    app.window_publication_head(window_scope)
        .map_err(Into::into)
}

fn current_product<'a>(
    publications: &'a HashMap<WindowPublicationId, WindowUiPublication>,
    app: &Application,
    authority: &WindowUiAuthority,
    window: AppWindowId,
) -> Result<Option<&'a WindowUiPublication>, AuthoringError> {
    let Some(publication) = current_publication_id(app, authority, window)? else {
        return Ok(None);
    };
    let product = publications
        .get(&publication)
        .ok_or(AuthoringError::MissingWindowPublication { publication })?;
    Ok(Some(product))
}

fn current_product_mut<'a>(
    publications: &'a mut HashMap<WindowPublicationId, WindowUiPublication>,
    app: &Application,
    authority: &WindowUiAuthority,
    window: AppWindowId,
) -> Result<Option<&'a mut WindowUiPublication>, AuthoringError> {
    let Some(publication) = current_publication_id(app, authority, window)? else {
        return Ok(None);
    };
    let product = publications
        .get_mut(&publication)
        .ok_or(AuthoringError::MissingWindowPublication { publication })?;
    Ok(Some(product))
}

fn current_snapshot(
    publications: &HashMap<WindowPublicationId, WindowUiPublication>,
    app: &Application,
    authority: &WindowUiAuthority,
    window: AppWindowId,
) -> Result<Option<WindowUiSnapshot>, AuthoringError> {
    let Some(product) = current_product(publications, app, authority, window)? else {
        return Ok(None);
    };
    let children = product.candidate.tree.children(product.root);
    let child_elements = children
        .iter()
        .map(|node| product.candidate.tree.debug_node_element(*node))
        .collect();
    let focused_test_id = product
        .candidate
        .tree
        .focus()
        .and_then(|node| product.candidate.frame.instances.get(node))
        .and_then(crate::declarative::frame::effective_test_id_arc_for_record)
        .cloned();
    let published_test_ids = published_test_ids(product);
    Ok(Some(WindowUiSnapshot {
        publication: product.id,
        root: product.root,
        children,
        child_elements,
        focused_test_id,
        published_test_ids,
    }))
}

fn published_test_ids(product: &WindowUiPublication) -> Vec<Arc<str>> {
    let mut pending = product.candidate.tree.visible_layer_roots_in_paint_order();
    pending.reverse();
    let mut test_ids = Vec::new();
    while let Some(node) = pending.pop() {
        if let Some(test_id) = product
            .candidate
            .frame
            .instances
            .get(node)
            .and_then(crate::declarative::frame::effective_test_id_arc_for_record)
        {
            test_ids.push(Arc::clone(test_id));
        }
        let children = product.candidate.tree.children(node);
        pending.extend(children.into_iter().rev());
    }
    test_ids
}

#[allow(clippy::too_many_arguments)]
fn prepare_controlled_text_layout(
    publications: &mut HashMap<WindowPublicationId, WindowUiPublication>,
    app: &mut Application,
    authority: &WindowUiAuthority,
    window: AppWindowId,
    services: &mut dyn UiServices,
    scale_factor: Option<f32>,
    measurements: Option<&mut WindowUiFrameCosts>,
) -> Result<(), AuthoringError> {
    let scope = app.window_scope_for_platform_window(window)?;
    let Some(head) = app.window_publication_head(scope)? else {
        return Ok(());
    };
    let product = publications
        .get(&head)
        .ok_or(AuthoringError::MissingWindowPublication { publication: head })?;
    let Some(pending_scale) = product.candidate.controlled_text_layout_pending else {
        return Ok(());
    };
    let bounds = product.bounds;
    with_current_product_phase_environment(
        publications,
        app,
        authority,
        window,
        UiWindowExecutionPhase::Layout,
        true,
        measurements,
        |tree, app, phase| {
            let scale = scale_factor.unwrap_or(pending_scale);
            tree.layout_all_in_phase(app, services, phase, bounds, scale);
            tree.prepare_controlled_text_geometry_in_phase(app, services, phase, scale);
        },
    )?;
    Ok(())
}

fn with_current_product_phase<R>(
    publications: &mut HashMap<WindowPublicationId, WindowUiPublication>,
    app: &mut Application,
    authority: &WindowUiAuthority,
    window: AppWindowId,
    execution_phase: UiWindowExecutionPhase,
    measurements: Option<&mut WindowUiFrameCosts>,
    run: impl FnOnce(&mut UiTree, &mut Application, &mut crate::window_phase::WindowUiPhase<'_>) -> R,
) -> Result<Option<R>, AuthoringError> {
    with_current_product_phase_environment(
        publications,
        app,
        authority,
        window,
        execution_phase,
        matches!(execution_phase, UiWindowExecutionPhase::Dispatch),
        measurements,
        run,
    )
}

#[allow(clippy::too_many_arguments)]
fn with_current_product_phase_environment<R>(
    publications: &mut HashMap<WindowPublicationId, WindowUiPublication>,
    app: &mut Application,
    authority: &WindowUiAuthority,
    window: AppWindowId,
    execution_phase: UiWindowExecutionPhase,
    allow_stale_input_snapshot: bool,
    measurements: Option<&mut WindowUiFrameCosts>,
    run: impl FnOnce(&mut UiTree, &mut Application, &mut crate::window_phase::WindowUiPhase<'_>) -> R,
) -> Result<Option<R>, AuthoringError> {
    let Some(costs) = measurements else {
        return run_current_product_phase(
            publications,
            app,
            authority,
            window,
            execution_phase,
            allow_stale_input_snapshot,
            None,
            run,
        );
    };
    let started = fret_core::time::Instant::now();
    let result = catch_unwind(AssertUnwindSafe(|| {
        run_current_product_phase(
            publications,
            app,
            authority,
            window,
            execution_phase,
            allow_stale_input_snapshot,
            Some(&mut *costs),
            run,
        )
    }));
    let elapsed = started.elapsed();
    let failed = !matches!(&result, Ok(Ok(_)));
    match execution_phase {
        UiWindowExecutionPhase::Dispatch | UiWindowExecutionPhase::PlatformTextInput => {
            costs.dispatch.record(elapsed, failed);
        }
        UiWindowExecutionPhase::Layout => costs.layout.record(elapsed, failed),
        UiWindowExecutionPhase::Paint => costs.paint.record(elapsed, failed),
        UiWindowExecutionPhase::Publication
        | UiWindowExecutionPhase::Render
        | UiWindowExecutionPhase::Present => {}
        _ => {}
    }
    match result {
        Ok(result) => result,
        Err(panic) => resume_unwind(panic),
    }
}

#[allow(clippy::too_many_arguments)]
fn run_current_product_phase<R>(
    publications: &mut HashMap<WindowPublicationId, WindowUiPublication>,
    app: &mut Application,
    authority: &WindowUiAuthority,
    window: AppWindowId,
    execution_phase: UiWindowExecutionPhase,
    allow_stale_input_snapshot: bool,
    mut measurements: Option<&mut WindowUiFrameCosts>,
    run: impl FnOnce(&mut UiTree, &mut Application, &mut crate::window_phase::WindowUiPhase<'_>) -> R,
) -> Result<Option<R>, AuthoringError> {
    let window_scope = app.window_scope_for_platform_window(window)?;
    let Some(publication) = app.window_publication_head(window_scope)? else {
        return Ok(None);
    };
    let candidate = &publications
        .get(&publication)
        .ok_or(AuthoringError::MissingWindowPublication { publication })?
        .candidate;
    if candidate.physical_pending
        || (candidate.controlled_text_layout_pending.is_some()
            && execution_phase != UiWindowExecutionPhase::Layout)
        || (candidate.physical_geometry_pending
            && execution_phase != UiWindowExecutionPhase::Layout)
    {
        return Err(AuthoringError::PhysicalWindowLayoutPending { window });
    }
    let environment = publications
        .get(&publication)
        .ok_or(AuthoringError::MissingWindowPublication { publication })?
        .candidate
        .frame
        .environment
        .as_ref()
        .ok_or(AuthoringError::StaleWindowEnvironment { window })?;
    validate_window_environment(
        app,
        window,
        window_scope,
        environment,
        allow_stale_input_snapshot,
    )?;
    let first_fault = authority.begin_current_head_execution_first_fault(
        app,
        window_scope,
        publication,
        execution_phase,
    )?;
    let (result, dispatch_error, first_fault) = {
        let product = publications
            .get_mut(&publication)
            .ok_or(AuthoringError::MissingWindowPublication { publication })?;
        let WindowUiPublication {
            id,
            window_scope: product_window_scope,
            candidate,
            _element_state: elements,
            ..
        } = product;
        let DetachedWindowUiCandidate {
            tree,
            frame,
            virtual_windows,
            view_placement_elements,
            physical_pending: _,
            physical_geometry_pending,
            controlled_text_layout_pending,
        } = candidate;
        debug_assert_eq!(*id, publication);
        debug_assert_eq!(*product_window_scope, window_scope);
        let mut dispatch_error = None;
        let result = {
            let mut phase = crate::window_phase::WindowUiPhase::published_with_virtual_windows(
                window,
                publication,
                frame,
                virtual_windows,
                view_placement_elements,
                elements,
                &mut dispatch_error,
                measurements
                    .as_deref_mut()
                    .map(|costs| &mut costs.node_work),
            );
            catch_unwind(AssertUnwindSafe(|| {
                phase.prepare_for_execution(app.frame_id());
                run(tree, app, &mut phase)
            }))
        };
        if result.is_err() {
            first_fault.commit_captured_primary();
        } else if execution_phase == UiWindowExecutionPhase::Layout && dispatch_error.is_none() {
            *physical_geometry_pending = false;
            *controlled_text_layout_pending = None;
        }
        (result, dispatch_error, first_fault)
    };
    let inventory_result = {
        let product = publications
            .get_mut(&publication)
            .ok_or(AuthoringError::MissingWindowPublication { publication })?;
        let (inventory, elapsed) = fret_perf::measure(measurements.is_some(), || {
            product.retained_field_inventory_for_normal_phase(
                measurements
                    .as_deref_mut()
                    .map(|costs| &mut costs.phase_retained_inventory.visits),
            )
        });
        if let (Some(costs), Some(elapsed)) = (measurements.as_mut(), elapsed) {
            costs.phase_retained_inventory.calls =
                costs.phase_retained_inventory.calls.saturating_add(1);
            costs.phase_retained_inventory.incomplete = costs
                .phase_retained_inventory
                .incomplete
                .saturating_add(u64::from(inventory != WindowUiProductInventory::Complete));
            costs.phase_retained_inventory.elapsed = costs
                .phase_retained_inventory
                .elapsed
                .saturating_add(elapsed);
            costs.mounted_frame_elements =
                u64::try_from(product.candidate.frame.instances.len()).unwrap_or(u64::MAX);
            costs.view_placements = u64::try_from(product.placements.len()).unwrap_or(u64::MAX);
        }
        if inventory == WindowUiProductInventory::Complete {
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

#[allow(clippy::too_many_arguments)]
fn publish_complete_placement_patch_into(
    publications: &mut HashMap<WindowPublicationId, WindowUiPublication>,
    recovery_reporters: &mut Vec<(WindowPublicationId, WindowPublicationSiblingCleanupReporter)>,
    placement_authoring_routes: &mut HashMap<ViewPlacementId, CountedViewPlacementAuthoringRoute>,
    app: &mut Application,
    services: &mut dyn UiServices,
    authority: &WindowUiAuthority,
    window: AppWindowId,
    expected_source_publication: WindowPublicationId,
    invalidated_placements: &[ViewPlacementId],
    draft: WindowPublicationDraft,
    parts: PreparedCompletePlacementWindowUiParts<'_>,
    mut measurements: Option<&mut WindowUiFrameCosts>,
) -> Result<WindowPublicationId, AuthoringError> {
    let PreparedCompletePlacementWindowUiParts {
        source_publication,
        target_publication,
        window_scope,
        root_element,
        root_binding,
        rebuilt,
        new,
        retired,
        root_route,
        mut build,
    } = parts;
    if draft.id() != target_publication
        || expected_source_publication != source_publication
        || app.window_publication_head(window_scope)? != Some(source_publication)
        || root_route.window_scope() != window_scope
        || root_route.anchor_publication() != source_publication
        || root_route.placement_id() != root_binding.placement
        || root_route.entity_id() != root_binding.entity
    {
        return Err(WindowPublicationError::PlacementPlanMismatch {
            publication: target_publication,
        }
        .into());
    }

    let (interaction_snapshot, source_route_ids) = {
        let source = publications.get(&source_publication).ok_or(
            AuthoringError::MissingWindowPublication {
                publication: source_publication,
            },
        )?;
        if source.platform_window != window
            || source.window_scope != window_scope
            || source.placements.get(&root_element) != Some(&root_binding)
            || source.placements.len() != rebuilt.len() + retired.len()
            || build.product_mut().placements.len() != rebuilt.len() + new.len()
        {
            return Err(WindowPublicationError::PlacementPlanMismatch {
                publication: target_publication,
            }
            .into());
        }
        let mut route_ids = Vec::new();
        route_ids
            .try_reserve_exact(source.placements.len())
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        route_ids.extend(source.placements.values().map(|binding| binding.placement));
        (
            source.capture_interaction_snapshot(window, window_scope, source_publication),
            route_ids,
        )
    };

    // Move the source product into one linear custody guard before any remaining candidate work.
    // The old head is still current, so every rejection or panic below must put this exact
    // product back into the publication map.  Only the successful runtime head swap may consume
    // it for retirement.
    let mut source_transfer = SourceWindowUiProductTransfer::take(
        publications,
        source_publication,
        window,
        window_scope,
    )?;

    let placement_plan = app.plan_window_publication_placements(
        authority,
        &draft,
        source_publication,
        invalidated_placements,
        Vec::new(),
        retired,
    )?;
    source_transfer
        .publications_mut()
        .try_reserve(1)
        .map_err(|_| AuthoringError::PublicationCapacity)?;
    recovery_reporters
        .try_reserve_exact(1)
        .map_err(|_| AuthoringError::PublicationCapacity)?;

    let text_authority = PreparedControlledTextContinuation::authenticate(
        app,
        source_transfer.source(),
        build.product_mut(),
    )?;
    let (attempts, pending_handlers, pending_subscriptions, handler_advertisements) =
        build.take_runtime_parts();
    let cleanup_guard = build.take_cleanup_guard();
    let (runtime, build, cleanup_guard) = app
        .prepare_window_publication_with_placement_plan_and_sibling_cleanup(
            authority,
            draft,
            attempts,
            pending_handlers,
            pending_subscriptions,
            placement_plan,
            build,
            cleanup_guard,
        )?;
    let mut prepared = PreparedDetachedWindowUiBuild::from_parts(build, runtime, cleanup_guard);
    prepared.flush_owner_reaping()?;
    if !prepared
        .split_mut()
        .1
        .handler_binding_replacements()
        .is_empty()
    {
        return Err(AuthoringError::HandlerBindingMismatch);
    }
    {
        let (build, runtime) = prepared.split_mut();
        build
            .product_mut()
            .candidate
            .tree
            .seal_handler_bindings(handler_advertisements, runtime.handler_bindings())?;
    }
    if let Some(patch) = PreparedInteractionPatch::prepare(
        &interaction_snapshot,
        source_publication,
        window,
        window_scope,
        target_publication,
        prepared.build_mut().product_mut(),
    ) {
        patch.apply();
    }
    let virtual_row_handoff = PreparedVirtualRowHandoff::prepare(
        source_transfer.source(),
        prepared.build_mut().product_mut(),
    )?;
    let text_continuation = PreparedControlledTextContinuation::prepare(
        text_authority,
        source_transfer.source(),
        prepared.build_mut().product_mut(),
    )?;

    let mut attribution = prepared
        .split_mut()
        .1
        .take_external_ui_product_attribution()?;
    if prepared
        .build_mut()
        .product_mut()
        .retained_field_inventory(None)
        == WindowUiProductInventory::Complete
    {
        // SAFETY: the inventory exhaustively classifies every field in this detached product.
        unsafe { attribution.mark_complete() };
    }
    // SAFETY: the attribution and cleanup guard belong to this exact prepared publication.
    let (build, runtime, cleanup_guard) = prepared.into_parts();
    let (runtime, retention, build, cleanup_guard) = unsafe {
        runtime.register_external_ui_retention_with_sibling_cleanup(
            attribution,
            build,
            cleanup_guard,
        )
    }?;
    let mut prepared = PreparedDetachedWindowUiBuild::from_parts(build, runtime, cleanup_guard);
    prepared.flush_owner_reaping()?;
    prepared
        .build_mut()
        .product_mut()
        .finalize_virtual_list_scroll_receivers()?;
    let cleanup_reporter = prepared.split_mut().1.cleanup_reporter();
    let candidate_routes = prepared.build_mut().take_placement_authoring_routes();
    {
        let product = prepared.build_mut().product_mut();
        if candidate_routes.len() + 1 != product.placements.len()
            || candidate_routes.contains_key(&root_binding.placement)
            || product.placements.iter().any(|(element, binding)| {
                if *element == root_element {
                    *binding != root_binding
                } else {
                    candidate_routes
                        .get(&binding.placement)
                        .is_none_or(|route| {
                            !placement_authoring_route_matches(
                                route,
                                target_publication,
                                window_scope,
                                binding,
                            )
                        })
                }
            })
        {
            return Err(WindowPublicationError::PlacementAuthoringRouteMismatch {
                placement: root_binding.placement,
            }
            .into());
        }
    }
    placement_authoring_routes
        .try_reserve(candidate_routes.len() + 1)
        .map_err(|_| AuthoringError::PublicationCapacity)?;

    let product = prepared
        .build_mut()
        .take_product()
        .with_retention(retention);
    if let Some(costs) = measurements.as_mut() {
        costs.storage.candidate_before_commit = Some(product.storage_measurements());
    }
    let replaced = source_transfer
        .publications_mut()
        .insert(target_publication, product);
    debug_assert!(replaced.is_none());
    recovery_reporters.push((target_publication, cleanup_reporter));
    let runtime = prepared.take_runtime();
    drop(prepared);
    let post_commit = runtime.publish()?;
    if let Some(costs) = measurements.as_mut() {
        costs.storage.record_commit(true);
    }
    // The head swap is the linearization point.  From here on the source is stale and must never
    // be restored into the map, even if route reanchoring or retirement reports recovery.
    let mut source_product = Some(source_transfer.take_after_head_swap());
    if post_commit
        .reanchor_placement_authoring_route(root_route)
        .is_err()
    {
        std::mem::forget(
            source_product
                .take()
                .expect("the committed source product remains in transfer custody"),
        );
        return Err(
            AuthoringError::WindowPlacementAuthoringRouteRestartRequired {
                publication: target_publication,
                placement: root_binding.placement,
            },
        );
    }

    for placement in source_route_ids {
        if placement == root_binding.placement {
            continue;
        }
        if let Some(route) = placement_authoring_routes.remove(&placement) {
            drop(route);
        }
    }
    for (placement, route) in candidate_routes {
        let replaced = placement_authoring_routes.insert(placement, route);
        debug_assert!(replaced.is_none());
    }

    let activation = match post_commit {
        WindowPublicationPostCommit::Ready(_activation) => {
            // A replacement that does not ask for source retirement violates the exact
            // placement plan.  Keep the stale source fail-closed rather than leaving it
            // destructible in the live UI map.
            std::mem::forget(
                source_product
                    .take()
                    .expect("the committed source product remains in transfer custody"),
            );
            return Err(AuthoringError::WindowPublicationRetirementRestartRequired {
                publication: target_publication,
                retired: source_publication,
            });
        }
        WindowPublicationPostCommit::RetirementRequired(mut runtime) => {
            let retired_id = runtime.retired_publication_id();
            debug_assert_eq!(retired_id, source_publication);
            let request = runtime.take_retirement_request();
            if retired_id != source_publication {
                runtime.fail_missing_external_ui_retirement();
                std::mem::forget(
                    source_product
                        .take()
                        .expect("the committed source product remains in transfer custody"),
                );
                return Err(AuthoringError::WindowPublicationRetirementRestartRequired {
                    publication: target_publication,
                    retired: retired_id,
                });
            }
            let mut retired_product = source_product
                .take()
                .expect("the committed source product remains in transfer custody");
            let replacement = publications
                .get_mut(&target_publication)
                .expect("the committed head retains its exact UI sibling product");
            let installed = catch_unwind(AssertUnwindSafe(|| {
                text_continuation.apply(&mut retired_product, replacement)?;
                virtual_row_handoff.apply(&mut retired_product, replacement);
                Ok::<_, ()>(())
            }));
            if !matches!(installed, Ok(Ok(()))) {
                runtime.fail_missing_external_ui_retirement();
                std::mem::forget(retired_product);
                if let Err(payload) = installed {
                    crate::elements::drop_panic_payload_isolated(payload);
                }
                return Err(AuthoringError::WindowPublicationRetirementRestartRequired {
                    publication: target_publication,
                    retired: retired_id,
                });
            }
            let retired_reporter = take_initial_window_ui_reporter(recovery_reporters, retired_id);
            let Some(retired_reporter) = retired_reporter else {
                runtime.fail_missing_external_ui_retirement();
                std::mem::forget(retired_product);
                return Err(AuthoringError::WindowPublicationRetirementRestartRequired {
                    publication: target_publication,
                    retired: retired_id,
                });
            };
            if let Some(costs) = measurements.as_mut() {
                costs.storage.retired_before_destroy = Some(retired_product.storage_measurements());
            }
            let retirement = retire_ui_publication(retired_product, request, services);
            match retirement {
                WindowUiRetirementFinish::Retired(proof) => {
                    if let Some(costs) = measurements.as_mut() {
                        costs.storage.record_retirement_completed();
                    }
                    match runtime.accept_retirement(proof) {
                        Ok(activation) => activation,
                        Err(error) => {
                            return Err(post_commit_retirement_restart_required(
                                target_publication,
                                retired_id,
                                &error,
                            ));
                        }
                    }
                }
                WindowUiRetirementFinish::RestartRequired => {
                    retired_reporter.request_sibling_cleanup_restart_no_unwind();
                    drop(runtime);
                    return Err(AuthoringError::WindowPublicationRetirementRestartRequired {
                        publication: target_publication,
                        retired: retired_id,
                    });
                }
            }
        }
    };
    if matches!(
        activation.complete(),
        WindowSubscriptionActivationOutcome::RestartRequired
    ) {
        return Err(
            AuthoringError::WindowSubscriptionActivationRestartRequired {
                publication: target_publication,
            },
        );
    }
    Ok(target_publication)
}

#[allow(clippy::too_many_arguments)]
fn publish_partial_placement_patch_into(
    publications: &mut HashMap<WindowPublicationId, WindowUiPublication>,
    recovery_reporters: &mut Vec<(WindowPublicationId, WindowPublicationSiblingCleanupReporter)>,
    placement_authoring_routes: &mut HashMap<ViewPlacementId, CountedViewPlacementAuthoringRoute>,
    app: &mut Application,
    services: &mut dyn UiServices,
    authority: &WindowUiAuthority,
    window: AppWindowId,
    expected_source_publication: WindowPublicationId,
    invalidated_placements: &[ViewPlacementId],
    draft: WindowPublicationDraft,
    parts: PreparedPartialPlacementWindowUiParts<'_>,
    mut measurements: Option<&mut WindowUiFrameCosts>,
) -> Result<WindowPublicationId, AuthoringError> {
    let PreparedPartialPlacementWindowUiParts {
        source_publication,
        target_publication,
        window_scope,
        root_element,
        root_binding,
        rebuilt,
        new,
        retired,
        preserved,
        source_route_ids,
        activation_handlers,
        overlay_dismiss_handlers,
        text_edit_handlers,
        root_route,
        kernel_sources,
        mut physical,
        mut build,
    } = parts;
    if draft.id() != target_publication
        || expected_source_publication != source_publication
        || app.window_publication_head(window_scope)? != Some(source_publication)
        || root_route.window_scope() != window_scope
        || root_route.anchor_publication() != source_publication
        || root_route.placement_id() != root_binding.placement
        || root_route.entity_id() != root_binding.entity
    {
        return Err(WindowPublicationError::PlacementPlanMismatch {
            publication: target_publication,
        }
        .into());
    }

    let (interaction_snapshot, preserved_set) = {
        let source = publications.get(&source_publication).ok_or(
            AuthoringError::MissingWindowPublication {
                publication: source_publication,
            },
        )?;
        let mut source_route_set = HashSet::new();
        source_route_set
            .try_reserve(source_route_ids.len())
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        source_route_set.extend(source_route_ids.iter().copied());
        let mut current_placement_set = HashSet::new();
        current_placement_set
            .try_reserve(source.placements.len())
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        current_placement_set.extend(source.placements.values().map(|binding| binding.placement));
        let mut preserved_set = HashSet::new();
        preserved_set
            .try_reserve(preserved.len())
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        preserved_set.extend(preserved.iter().copied());
        if source.platform_window != window
            || source.window_scope != window_scope
            || source.placements.get(&root_element) != Some(&root_binding)
            || source_route_set.len() != source_route_ids.len()
            || source_route_set != current_placement_set
            || preserved_set.len() != preserved.len()
            || source.placements.len() != rebuilt.len() + retired.len() + preserved.len()
            || build.product_mut().placements.len() != rebuilt.len() + new.len() + preserved.len()
        {
            return Err(WindowPublicationError::PlacementPlanMismatch {
                publication: target_publication,
            }
            .into());
        }
        (
            source.capture_interaction_snapshot(window, window_scope, source_publication),
            preserved_set,
        )
    };

    // Keep the current product linearly recoverable until the runtime head swap succeeds.
    let mut source_transfer = SourceWindowUiProductTransfer::take(
        publications,
        source_publication,
        window,
        window_scope,
    )?;
    let placement_plan = app.plan_window_publication_placements(
        authority,
        &draft,
        source_publication,
        invalidated_placements,
        preserved.clone(),
        retired.clone(),
    )?;
    source_transfer
        .publications_mut()
        .try_reserve(1)
        .map_err(|_| AuthoringError::PublicationCapacity)?;
    recovery_reporters
        .try_reserve_exact(1)
        .map_err(|_| AuthoringError::PublicationCapacity)?;

    let text_authority = PreparedControlledTextContinuation::authenticate(
        app,
        source_transfer.source(),
        build.product_mut(),
    )?;
    let (attempts, pending_handlers, pending_subscriptions, handler_advertisements) =
        build.take_runtime_parts();
    let cleanup_guard = build.take_cleanup_guard();
    let (runtime, build, cleanup_guard) = app
        .prepare_window_publication_with_placement_plan_and_sibling_cleanup(
            authority,
            draft,
            attempts,
            pending_handlers,
            pending_subscriptions,
            placement_plan,
            build,
            cleanup_guard,
        )?;
    let mut prepared = PreparedDetachedWindowUiBuild::from_parts(build, runtime, cleanup_guard);
    prepared.flush_owner_reaping()?;
    let (virtual_row_handoff, kernel_handoff) = if let Some(plan) = physical.as_mut() {
        let (build, runtime) = prepared.split_mut();
        plan.prepare_interaction(
            source_transfer.source(),
            build.product_mut(),
            &interaction_snapshot,
            handler_advertisements,
            runtime.handler_bindings(),
            activation_handlers,
            overlay_dismiss_handlers,
            text_edit_handlers,
            runtime.handler_binding_replacements(),
        )?;
        (None, None)
    } else {
        {
            let (build, runtime) = prepared.split_mut();
            build
                .product_mut()
                .candidate
                .tree
                .seal_handler_bindings(handler_advertisements, runtime.handler_bindings())?;
            build
                .product_mut()
                .candidate
                .tree
                .install_rebound_handler_bindings(
                    target_publication,
                    activation_handlers,
                    overlay_dismiss_handlers,
                    text_edit_handlers,
                    runtime.handler_binding_replacements(),
                )?;
        }
        if let Some(patch) = PreparedInteractionPatch::prepare(
            &interaction_snapshot,
            source_publication,
            window,
            window_scope,
            target_publication,
            prepared.build_mut().product_mut(),
        ) {
            patch.apply();
        }
        let virtual_row_handoff = PreparedVirtualRowHandoff::prepare(
            source_transfer.source(),
            prepared.build_mut().product_mut(),
        )?;

        let kernel_handoff = PreparedSharedKernelHandoff::prepare(
            source_transfer.source(),
            prepared.build_mut().product_mut(),
            kernel_sources,
            &preserved_set,
        )?;

        (Some(virtual_row_handoff), Some(kernel_handoff))
    };
    let text_continuation = if physical.is_none() {
        PreparedControlledTextContinuation::prepare(
            text_authority,
            source_transfer.source(),
            prepared.build_mut().product_mut(),
        )?
    } else {
        PreparedControlledTextContinuation::default()
    };
    let mut attribution = prepared
        .split_mut()
        .1
        .take_external_ui_product_attribution()?;
    let inventory = if physical.is_some() {
        prepared
            .build_mut()
            .product_mut()
            .retained_field_inventory_with_physical_source(source_transfer.source())
    } else {
        prepared
            .build_mut()
            .product_mut()
            .retained_field_inventory(None)
    };
    if inventory == WindowUiProductInventory::Complete
        && physical
            .as_ref()
            .is_none_or(PreparedPhysicalPublication::retained_product_is_code_free)
    {
        // SAFETY: the composite census covers the exact source physical owner and all staged
        // fields. No execution can reach the explicitly pending target before installation.
        unsafe { attribution.mark_complete() };
    }
    // SAFETY: the attribution and cleanup guard belong to this exact prepared publication.
    let (build, runtime, cleanup_guard) = prepared.into_parts();
    let (runtime, retention, build, cleanup_guard) = unsafe {
        runtime.register_external_ui_retention_with_sibling_cleanup(
            attribution,
            build,
            cleanup_guard,
        )
    }?;
    let mut prepared = PreparedDetachedWindowUiBuild::from_parts(build, runtime, cleanup_guard);
    prepared.flush_owner_reaping()?;
    prepared
        .build_mut()
        .product_mut()
        .finalize_virtual_list_scroll_receivers()?;
    let cleanup_reporter = prepared.split_mut().1.cleanup_reporter();
    let candidate_routes = prepared.build_mut().take_placement_authoring_routes();
    {
        let product = prepared.build_mut().product_mut();
        let expected_candidate_routes = product
            .placements
            .len()
            .saturating_sub(preserved_set.len())
            .saturating_sub(1);
        if candidate_routes.len() != expected_candidate_routes
            || candidate_routes.contains_key(&root_binding.placement)
            || preserved_set
                .iter()
                .any(|placement| candidate_routes.contains_key(placement))
        {
            return Err(WindowPublicationError::PlacementAuthoringRouteMismatch {
                placement: root_binding.placement,
            }
            .into());
        }
        for binding in product.placements.values() {
            if binding.placement == root_binding.placement {
                if *binding != root_binding {
                    return Err(WindowPublicationError::PlacementAuthoringRouteMismatch {
                        placement: binding.placement,
                    }
                    .into());
                }
                continue;
            }
            if preserved_set.contains(&binding.placement) {
                let Some(route) = placement_authoring_routes.get(&binding.placement) else {
                    return Err(WindowPublicationError::PlacementAuthoringRouteMismatch {
                        placement: binding.placement,
                    }
                    .into());
                };
                if !placement_authoring_route_matches(
                    route,
                    source_publication,
                    window_scope,
                    binding,
                ) {
                    return Err(WindowPublicationError::PlacementAuthoringRouteMismatch {
                        placement: binding.placement,
                    }
                    .into());
                }
                continue;
            }
            let Some(route) = candidate_routes.get(&binding.placement) else {
                return Err(WindowPublicationError::PlacementAuthoringRouteMismatch {
                    placement: binding.placement,
                }
                .into());
            };
            if !placement_authoring_route_matches(route, target_publication, window_scope, binding)
            {
                return Err(WindowPublicationError::PlacementAuthoringRouteMismatch {
                    placement: binding.placement,
                }
                .into());
            }
        }
    }
    placement_authoring_routes
        .try_reserve(candidate_routes.len())
        .map_err(|_| AuthoringError::PublicationCapacity)?;

    let product = prepared
        .build_mut()
        .take_product()
        .with_retention(retention);
    if let Some(costs) = measurements.as_mut() {
        costs.storage.candidate_before_commit = Some(product.storage_measurements());
    }
    let replaced = source_transfer
        .publications_mut()
        .insert(target_publication, product);
    debug_assert!(replaced.is_none());
    recovery_reporters.push((target_publication, cleanup_reporter));
    let runtime = prepared.take_runtime();
    drop(prepared);
    let post_commit = runtime.publish()?;
    if let Some(costs) = measurements.as_mut() {
        costs.storage.record_commit(true);
    }
    let mut source_product = Some(source_transfer.take_after_head_swap());
    if post_commit
        .reanchor_placement_authoring_route(root_route)
        .is_err()
    {
        std::mem::forget(
            source_product
                .take()
                .expect("the committed source product remains in transfer custody"),
        );
        return Err(
            AuthoringError::WindowPlacementAuthoringRouteRestartRequired {
                publication: target_publication,
                placement: root_binding.placement,
            },
        );
    }
    for &placement in &preserved {
        let route = placement_authoring_routes
            .get_mut(&placement)
            .expect("a prevalidated preserved placement retains its counted route");
        if post_commit
            .reanchor_placement_authoring_route(route)
            .is_err()
        {
            std::mem::forget(
                source_product
                    .take()
                    .expect("the committed source product remains in transfer custody"),
            );
            return Err(
                AuthoringError::WindowPlacementAuthoringRouteRestartRequired {
                    publication: target_publication,
                    placement,
                },
            );
        }
    }

    for placement in rebuilt.iter().chain(&retired).copied() {
        if placement == root_binding.placement {
            continue;
        }
        if let Some(route) = placement_authoring_routes.remove(&placement) {
            drop(route);
        }
    }
    for (placement, route) in candidate_routes {
        let replaced = placement_authoring_routes.insert(placement, route);
        debug_assert!(replaced.is_none());
    }

    let activation = match post_commit {
        WindowPublicationPostCommit::Ready(_activation) => {
            std::mem::forget(
                source_product
                    .take()
                    .expect("the committed source product remains in transfer custody"),
            );
            return Err(AuthoringError::WindowPublicationRetirementRestartRequired {
                publication: target_publication,
                retired: source_publication,
            });
        }
        WindowPublicationPostCommit::RetirementRequired(mut runtime) => {
            let retired_id = runtime.retired_publication_id();
            debug_assert_eq!(retired_id, source_publication);
            let request = runtime.take_retirement_request();
            if retired_id != source_publication {
                runtime.fail_missing_external_ui_retirement();
                std::mem::forget(
                    source_product
                        .take()
                        .expect("the committed source product remains in transfer custody"),
                );
                return Err(AuthoringError::WindowPublicationRetirementRestartRequired {
                    publication: target_publication,
                    retired: retired_id,
                });
            }
            let mut retired_product = source_product
                .take()
                .expect("the committed source product remains in transfer custody");
            let replacement = publications
                .get_mut(&target_publication)
                .expect("the committed head retains its exact UI sibling product");
            let installed = if let Some(plan) = physical.as_mut() {
                catch_unwind(AssertUnwindSafe(|| {
                    plan.apply(&mut retired_product, replacement)
                }))
            } else {
                catch_unwind(AssertUnwindSafe(|| {
                    text_continuation.validate(&retired_product, replacement)?;
                    kernel_handoff
                        .expect("the detached branch prepared kernel custody")
                        .apply(&mut retired_product, replacement)?;
                    text_continuation.apply(&mut retired_product, replacement)?;
                    virtual_row_handoff
                        .expect("the detached branch prepared row custody")
                        .apply(&mut retired_product, replacement);
                    Ok(())
                }))
            };
            if !matches!(installed, Ok(Ok(()))) {
                runtime.fail_missing_external_ui_retirement();
                // A fault may occur after dirty Boxes moved. Preserve every remaining owner;
                // never drop an ambiguous fragment or restore a pre-swap physical product.
                std::mem::forget(physical.take());
                std::mem::forget(retired_product);
                if let Err(payload) = installed {
                    crate::elements::drop_panic_payload_isolated(payload);
                }
                return Err(AuthoringError::WindowPublicationRetirementRestartRequired {
                    publication: target_publication,
                    retired: retired_id,
                });
            }
            if let (Some(plan), Some(costs)) = (physical.as_ref(), measurements.as_deref_mut()) {
                plan.record_installed_work(replacement, &mut costs.construction);
            }
            let retired_reporter = take_initial_window_ui_reporter(recovery_reporters, retired_id);
            let Some(retired_reporter) = retired_reporter else {
                runtime.fail_missing_external_ui_retirement();
                std::mem::forget(retired_product);
                return Err(AuthoringError::WindowPublicationRetirementRestartRequired {
                    publication: target_publication,
                    retired: retired_id,
                });
            };
            if let Some(costs) = measurements.as_mut() {
                costs.storage.retired_before_destroy = Some(retired_product.storage_measurements());
            }
            let retirement = retire_ui_publication(retired_product, request, services);
            match retirement {
                WindowUiRetirementFinish::Retired(proof) => {
                    if let Some(costs) = measurements.as_mut() {
                        costs.storage.record_retirement_completed();
                    }
                    match runtime.accept_retirement(proof) {
                        Ok(activation) => activation,
                        Err(error) => {
                            return Err(post_commit_retirement_restart_required(
                                target_publication,
                                retired_id,
                                &error,
                            ));
                        }
                    }
                }
                WindowUiRetirementFinish::RestartRequired => {
                    retired_reporter.request_sibling_cleanup_restart_no_unwind();
                    drop(runtime);
                    return Err(AuthoringError::WindowPublicationRetirementRestartRequired {
                        publication: target_publication,
                        retired: retired_id,
                    });
                }
            }
        }
    };
    if matches!(
        activation.complete(),
        WindowSubscriptionActivationOutcome::RestartRequired
    ) {
        return Err(
            AuthoringError::WindowSubscriptionActivationRestartRequired {
                publication: target_publication,
            },
        );
    }
    Ok(target_publication)
}

#[allow(clippy::too_many_arguments)]
fn publish_window_into<R>(
    publications: &mut HashMap<WindowPublicationId, WindowUiPublication>,
    mut recovery_reporters: Option<
        &mut Vec<(WindowPublicationId, WindowPublicationSiblingCleanupReporter)>,
    >,
    placement_authoring_routes: &mut HashMap<ViewPlacementId, CountedViewPlacementAuthoringRoute>,
    app: &mut Application,
    services: &mut dyn UiServices,
    authority: Option<&WindowUiAuthority>,
    window: AppWindowId,
    bounds: Rect,
    root_name: &str,
    mut measurements: Option<&mut WindowUiFrameCosts>,
    root: R,
) -> Result<WindowPublicationId, AuthoringError>
where
    R: IntoElement,
{
    let mut frame_scope = app.begin_window_publication_frame_scope();
    let result = catch_unwind(AssertUnwindSafe(|| {
        let authority = authority.ok_or(AuthoringError::UiRuntimeShutdown)?;
        authority.validate(app)?;
        let window_scope = app.window_scope_for_platform_window(window)?;
        let empty_placements = HashMap::new();
        let empty_key_identities = HashMap::new();
        let current_publication = app.window_publication_head(window_scope)?;
        if let Some(costs) = measurements.as_mut() {
            costs.storage.current_before = current_publication.and_then(|id| {
                publications
                    .get(&id)
                    .map(WindowUiPublication::storage_measurements)
            });
        }
        let mut current_route_ids = Vec::new();
        if let Some(current) = current_publication {
            let product =
                publications
                    .get(&current)
                    .ok_or(AuthoringError::MissingWindowPublication {
                        publication: current,
                    })?;
            current_route_ids
                .try_reserve(product.placements.len())
                .map_err(|_| AuthoringError::PublicationCapacity)?;
            current_route_ids.extend(product.placements.values().map(|binding| binding.placement));
            validate_complete_placement_authoring_routes(
                placement_authoring_routes,
                current,
                product.window_scope,
                &product.placements,
            )?;
        }
        let (
            current_placements,
            current_key_identities,
            current_virtual_window_seeds,
            interaction_snapshot,
        ) = match current_publication {
            Some(current) => {
                let product =
                    publications
                        .get(&current)
                        .ok_or(AuthoringError::MissingWindowPublication {
                            publication: current,
                        })?;
                (
                    &product.placements,
                    product._element_state.canonical_key_identities(),
                    product.capture_virtual_window_render_seeds()?,
                    Some(product.capture_interaction_snapshot(window, window_scope, current)),
                )
            }
            None => (
                &empty_placements,
                &empty_key_identities,
                HashMap::new(),
                None,
            ),
        };
        let draft = app.begin_window_publication(authority, window_scope)?;
        app.bind_window_publication_frame_scope(authority, &draft, &mut frame_scope)?;
        let cleanup_guard = draft.sibling_cleanup_guard_from_publication_frame(&mut frame_scope)?;
        let publication = draft.id();
        let (lower_mount_costs, construction) = match measurements.as_deref_mut() {
            Some(costs) => (
                Some(&mut costs.full_rebuild_lower_mount),
                Some(&mut costs.construction),
            ),
            None => (None, None),
        };
        let mut build = measurements::measure_result(lower_mount_costs, || {
            build_detached_window_ui(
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
                &current_virtual_window_seeds,
                construction,
            )
        })?;
        if let Some(costs) = measurements.as_mut() {
            costs.full_rebuild_frame_elements = costs.full_rebuild_frame_elements.saturating_add(
                u64::try_from(build.product_mut().candidate.frame.instances.len())
                    .unwrap_or(u64::MAX),
            );
        }
        publications
            .try_reserve(1)
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        if let Some(reporters) = recovery_reporters.as_deref_mut() {
            reporters
                .try_reserve_exact(1)
                .map_err(|_| AuthoringError::PublicationCapacity)?;
        }
        let text_authority = current_publication
            .map(|current| {
                let source =
                    publications
                        .get(&current)
                        .ok_or(AuthoringError::MissingWindowPublication {
                            publication: current,
                        })?;
                PreparedControlledTextContinuation::authenticate(app, source, build.product_mut())
            })
            .transpose()?;
        let (attempts, pending_handlers, pending_subscriptions, handler_advertisements) =
            build.take_runtime_parts();
        let cleanup_guard = build.take_cleanup_guard();
        let (runtime, build, cleanup_guard) = measurements::measure_result(
            measurements
                .as_mut()
                .map(|costs| &mut costs.full_rebuild_runtime_prepare),
            || {
                app.prepare_window_publication_with_sibling_cleanup(
                    authority,
                    draft,
                    attempts,
                    pending_handlers,
                    pending_subscriptions,
                    build,
                    cleanup_guard,
                )
            },
        )?;
        let mut prepared = PreparedDetachedWindowUiBuild::from_parts(build, runtime, cleanup_guard);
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
            if let Some(patch) = PreparedInteractionPatch::prepare(
                snapshot,
                current_publication
                    .expect("an interaction snapshot comes from one current publication"),
                window,
                window_scope,
                publication,
                detached,
            ) {
                patch.apply();
            }
        }
        let virtual_row_handoff = match current_publication {
            Some(current) => PreparedVirtualRowHandoff::prepare(
                publications
                    .get(&current)
                    .ok_or(AuthoringError::MissingWindowPublication {
                        publication: current,
                    })?,
                prepared.build_mut().product_mut(),
            )?,
            None => PreparedVirtualRowHandoff::default(),
        };
        let text_continuation = match current_publication {
            Some(current) => PreparedControlledTextContinuation::prepare(
                text_authority.expect("a current source authenticated the text transaction"),
                publications
                    .get(&current)
                    .ok_or(AuthoringError::MissingWindowPublication {
                        publication: current,
                    })?,
                prepared.build_mut().product_mut(),
            )?,
            None => PreparedControlledTextContinuation::default(),
        };
        let mut attribution = prepared
            .split_mut()
            .1
            .take_external_ui_product_attribution()?;
        if prepared
            .build_mut()
            .product_mut()
            .retained_field_inventory(None)
            == WindowUiProductInventory::Complete
        {
            // SAFETY: the inventory exhaustively classifies every field in this detached product.
            unsafe { attribution.mark_complete() };
        }
        // SAFETY: the attribution and cleanup guard belong to this exact prepared publication.
        let (build, runtime, cleanup_guard) = prepared.into_parts();
        let (runtime, retention, build, cleanup_guard) = unsafe {
            runtime.register_external_ui_retention_with_sibling_cleanup(
                attribution,
                build,
                cleanup_guard,
            )
        }?;
        let mut prepared = PreparedDetachedWindowUiBuild::from_parts(build, runtime, cleanup_guard);
        prepared.flush_owner_reaping()?;
        prepared
            .build_mut()
            .product_mut()
            .finalize_virtual_list_scroll_receivers()?;
        let cleanup_reporter = prepared.split_mut().1.cleanup_reporter();
        let candidate_placement_authoring_routes =
            prepared.build_mut().take_placement_authoring_routes();
        {
            let product = prepared.build_mut().product_mut();
            validate_exclusive_placement_authoring_routes(
                &candidate_placement_authoring_routes,
                publication,
                product.window_scope,
                &product.placements,
            )?;
        }
        placement_authoring_routes
            .try_reserve(candidate_placement_authoring_routes.len())
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        let product = prepared
            .build_mut()
            .take_product()
            .with_retention(retention);
        if let Some(costs) = measurements.as_mut() {
            costs.storage.candidate_before_commit = Some(product.storage_measurements());
        }
        let replaced = publications.insert(publication, product);
        debug_assert!(
            replaced.is_none(),
            "a runtime publication ID must address exactly one UI product"
        );
        if let Some(reporters) = recovery_reporters.as_deref_mut() {
            reporters.push((publication, cleanup_reporter));
        }
        let runtime = prepared.take_runtime();
        drop(prepared);
        let post_commit = runtime.publish()?;
        if let Some(costs) = measurements.as_mut() {
            costs.storage.record_commit(current_publication.is_some());
        }
        for placement in current_route_ids {
            if let Some(route) = placement_authoring_routes.remove(&placement) {
                drop(route);
            }
        }
        for (placement, route) in candidate_placement_authoring_routes {
            let replaced = placement_authoring_routes.insert(placement, route);
            debug_assert!(
                replaced.is_none(),
                "a committed placement must install exactly one authoring route"
            );
        }
        let activation = match post_commit {
            WindowPublicationPostCommit::Ready(activation) => activation,
            WindowPublicationPostCommit::RetirementRequired(mut runtime) => {
                let retired_id = runtime.retired_publication_id();
                let request = runtime.take_retirement_request();
                let Some(mut retired) = publications.remove(&retired_id) else {
                    runtime.fail_missing_external_ui_retirement();
                    return Err(AuthoringError::WindowPublicationRetirementRestartRequired {
                        publication,
                        retired: retired_id,
                    });
                };
                let replacement = publications
                    .get_mut(&publication)
                    .expect("the committed head retains its exact UI sibling product");
                let installed = catch_unwind(AssertUnwindSafe(|| {
                    text_continuation.apply(&mut retired, replacement)?;
                    virtual_row_handoff.apply(&mut retired, replacement);
                    Ok::<_, ()>(())
                }));
                if !matches!(installed, Ok(Ok(()))) {
                    runtime.fail_missing_external_ui_retirement();
                    std::mem::forget(retired);
                    if let Err(payload) = installed {
                        crate::elements::drop_panic_payload_isolated(payload);
                    }
                    return Err(AuthoringError::WindowPublicationRetirementRestartRequired {
                        publication,
                        retired: retired_id,
                    });
                }
                let retired_reporter = recovery_reporters
                    .as_deref_mut()
                    .and_then(|reporters| take_initial_window_ui_reporter(reporters, retired_id));
                if recovery_reporters.is_some() && retired_reporter.is_none() {
                    runtime.fail_missing_external_ui_retirement();
                    std::mem::forget(retired);
                    return Err(AuthoringError::WindowPublicationRetirementRestartRequired {
                        publication,
                        retired: retired_id,
                    });
                }
                if let Some(costs) = measurements.as_mut() {
                    costs.storage.retired_before_destroy = Some(retired.storage_measurements());
                }
                let (retirement, elapsed) = fret_perf::measure(measurements.is_some(), || {
                    retire_ui_publication(retired, request, services)
                });
                if let (Some(costs), Some(elapsed)) = (measurements.as_mut(), elapsed) {
                    costs.full_rebuild_retirement.record(
                        elapsed,
                        matches!(&retirement, WindowUiRetirementFinish::RestartRequired),
                    );
                }
                match retirement {
                    WindowUiRetirementFinish::Retired(proof) => {
                        if let Some(costs) = measurements.as_mut() {
                            costs.storage.record_retirement_completed();
                        }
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
                        if let Some(reporter) = retired_reporter {
                            reporter.request_sibling_cleanup_restart_no_unwind();
                        }
                        drop(runtime);
                        return Err(AuthoringError::WindowPublicationRetirementRestartRequired {
                            publication,
                            retired: retired_id,
                        });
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

impl WindowUiRuntime {
    #[allow(clippy::too_many_arguments)]
    pub fn publish_window<R>(
        &mut self,
        app: &mut Application,
        services: &mut dyn UiServices,
        window: AppWindowId,
        bounds: Rect,
        root_name: &str,
        root: R,
    ) -> Result<WindowPublicationId, AuthoringError>
    where
        R: IntoElement,
    {
        publish_window_into(
            &mut self.publications,
            None,
            &mut self.placement_authoring_routes,
            app,
            services,
            self.authority.as_ref(),
            window,
            bounds,
            root_name,
            None,
            root,
        )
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
        let authority = self
            .authority
            .as_ref()
            .ok_or(AuthoringError::UiRuntimeShutdown)?;
        let laid_out = with_current_product_phase(
            &mut self.publications,
            app,
            authority,
            window,
            UiWindowExecutionPhase::Layout,
            None,
            |tree, app, phase| {
                tree.layout_all_in_phase(app, services, phase, bounds, scale_factor);
                tree.prepare_controlled_text_geometry_in_phase(app, services, phase, scale_factor);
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
        let authority = self
            .authority
            .as_ref()
            .ok_or(AuthoringError::UiRuntimeShutdown)?;
        prepare_controlled_text_layout(
            &mut self.publications,
            app,
            authority,
            window,
            services,
            Some(scale_factor),
            None,
        )?;
        with_current_product_phase(
            &mut self.publications,
            app,
            authority,
            window,
            UiWindowExecutionPhase::Paint,
            None,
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
        let authority = self
            .authority
            .as_ref()
            .ok_or(AuthoringError::UiRuntimeShutdown)?;
        prepare_controlled_text_layout(
            &mut self.publications,
            app,
            authority,
            window,
            services,
            None,
            None,
        )?;
        with_current_product_phase(
            &mut self.publications,
            app,
            authority,
            window,
            UiWindowExecutionPhase::Dispatch,
            None,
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
        let authority = self
            .authority
            .as_ref()
            .ok_or(AuthoringError::UiRuntimeShutdown)?;
        prepare_controlled_text_layout(
            &mut self.publications,
            app,
            authority,
            window,
            services,
            Some(scale_factor),
            None,
        )?;
        with_current_product_phase(
            &mut self.publications,
            app,
            authority,
            window,
            UiWindowExecutionPhase::PlatformTextInput,
            None,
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
        let authority = self
            .authority
            .as_ref()
            .ok_or(AuthoringError::UiRuntimeShutdown)?;
        prepare_controlled_text_layout(
            &mut self.publications,
            app,
            authority,
            window,
            services,
            Some(scale_factor),
            None,
        )?;
        with_current_product_phase(
            &mut self.publications,
            app,
            authority,
            window,
            UiWindowExecutionPhase::PlatformTextInput,
            None,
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
        let authority = self
            .authority
            .as_ref()
            .ok_or(AuthoringError::UiRuntimeShutdown)?;
        prepare_controlled_text_layout(
            &mut self.publications,
            app,
            authority,
            window,
            services,
            Some(scale_factor),
            None,
        )?;
        with_current_product_phase(
            &mut self.publications,
            app,
            authority,
            window,
            UiWindowExecutionPhase::PlatformTextInput,
            None,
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
        let authority = self
            .authority
            .as_ref()
            .ok_or(AuthoringError::UiRuntimeShutdown)?;
        with_current_product_phase(
            &mut self.publications,
            app,
            authority,
            window,
            UiWindowExecutionPhase::Dispatch,
            None,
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
        let authority = self
            .authority
            .as_ref()
            .ok_or(AuthoringError::UiRuntimeShutdown)?;
        current_snapshot(&self.publications, app, authority, window)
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
        publication_element_inspection(product).map(Some)
    }

    fn current_product<'a>(
        &'a self,
        app: &Application,
        window: AppWindowId,
    ) -> Result<Option<&'a WindowUiPublication>, AuthoringError> {
        let authority = self
            .authority
            .as_ref()
            .ok_or(AuthoringError::UiRuntimeShutdown)?;
        current_product(&self.publications, app, authority, window)
    }

    fn current_product_mut<'a>(
        &'a mut self,
        app: &Application,
        window: AppWindowId,
    ) -> Result<Option<&'a mut WindowUiPublication>, AuthoringError> {
        let authority = self
            .authority
            .as_ref()
            .ok_or(AuthoringError::UiRuntimeShutdown)?;
        current_product_mut(&mut self.publications, app, authority, window)
    }

    pub fn close_window(
        &mut self,
        app: &mut Application,
        services: &mut dyn UiServices,
        window: AppWindowId,
    ) -> Result<WindowCloseStatus, AuthoringError> {
        let authority = self
            .authority
            .as_ref()
            .ok_or(AuthoringError::UiRuntimeShutdown)?;
        authority.validate(app)?;
        let expected_scope = app.window_scope_for_platform_window(window)?;
        let publications = self
            .publications
            .iter()
            .filter_map(|(publication, product)| {
                (product.window_scope == expected_scope).then_some(*publication)
            })
            .collect::<Vec<_>>();
        let routes_released = self
            .placement_routes_released_scopes
            .contains(&expected_scope);
        if !routes_released
            && app.restart_reason().is_none()
            && let Some(current) = app.window_publication_head(expected_scope)?
        {
            let product = self.publications.get(&current).ok_or(
                AuthoringError::MissingWindowPublication {
                    publication: current,
                },
            )?;
            validate_complete_placement_authoring_routes(
                &self.placement_authoring_routes,
                current,
                product.window_scope,
                &product.placements,
            )?;
        }
        let mut route_release = if routes_released {
            None
        } else {
            Some(PreparedPlacementAuthoringRouteRelease::prepare(
                &self.placement_authoring_routes,
                &self.publications,
                expected_scope,
                &publications,
            )?)
        };
        let window_scope = match app.close_ui_managed_platform_window(authority, window) {
            Ok(window_scope) => {
                if let Some(route_release) = route_release.take() {
                    route_release.release(&mut self.placement_authoring_routes);
                    self.placement_routes_released_scopes.insert(expected_scope);
                }
                window_scope
            }
            Err(WindowPublicationError::UiWindowRetirementPending { window: pending })
                if pending == expected_scope =>
            {
                if let Some(route_release) = route_release.take() {
                    route_release.release(&mut self.placement_authoring_routes);
                    self.placement_routes_released_scopes.insert(expected_scope);
                }
                app.close_ui_managed_platform_window(authority, window)?
            }
            Err(error @ WindowPublicationError::UiWindowRetirementFailed { window: failed })
                if failed == expected_scope =>
            {
                if let Some(route_release) = route_release.take() {
                    route_release.release(&mut self.placement_authoring_routes);
                    self.placement_routes_released_scopes.insert(expected_scope);
                }
                return Err(error.into());
            }
            Err(error) => return Err(error.into()),
        };
        if window_scope != expected_scope {
            return Err(WindowPublicationError::PlatformWindowBindingMismatch {
                platform_window: window,
                expected: expected_scope,
                actual: window_scope,
            }
            .into());
        }

        let mut recovery_required = app.restart_reason().is_some();
        for publication in &publications {
            let product = self
                .publications
                .remove(publication)
                .expect("a collected Window UI publication must remain installed until close");
            let product = cleanup_ui_publication_resources(product, services).map_err(|()| {
                self.resource_cleanup_failure = Some((expected_scope, *publication));
                WindowPublicationError::UiWindowRetirementFailed {
                    window: expected_scope,
                }
            })?;
            recovery_required |= matches!(
                drop_ui_publication(product),
                WindowUiRetentionFinish::RestartRequired
            );
        }
        recovery_required |= app.restart_reason().is_some();
        self.placement_routes_released_scopes.remove(&window_scope);
        Ok(WindowCloseStatus {
            retired_publications: publications.len(),
            recovery_required,
        })
    }

    pub fn shutdown(
        &mut self,
        app: &mut Application,
        services: &mut dyn UiServices,
    ) -> Result<WindowShutdownStatus, AuthoringError> {
        if let Some((window, _publication)) = self.resource_cleanup_failure {
            return Err(WindowPublicationError::UiWindowRetirementFailed { window }.into());
        }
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
        let mut retirements = targets
            .iter()
            .map(|(_, scope)| {
                let publications = self
                    .publications
                    .iter()
                    .filter_map(|(publication, product)| {
                        (product.window_scope == *scope).then_some(*publication)
                    })
                    .collect::<Vec<_>>();
                let route_release = if self.placement_routes_released_scopes.contains(scope) {
                    Ok(None)
                } else {
                    if app.restart_reason().is_none()
                        && let Some(current) = app.window_publication_head(*scope)?
                    {
                        let product = self.publications.get(&current).ok_or(
                            AuthoringError::MissingWindowPublication {
                                publication: current,
                            },
                        )?;
                        validate_complete_placement_authoring_routes(
                            &self.placement_authoring_routes,
                            current,
                            product.window_scope,
                            &product.placements,
                        )?;
                    }
                    PreparedPlacementAuthoringRouteRelease::prepare(
                        &self.placement_authoring_routes,
                        &self.publications,
                        *scope,
                        &publications,
                    )
                    .map(Some)
                }?;
                Ok((*scope, publications, route_release))
            })
            .collect::<Result<Vec<_>, AuthoringError>>()?;

        let mut release_routes = |retirements: &mut Vec<(
            fret_runtime::resource::ScopeId,
            Vec<WindowPublicationId>,
            Option<PreparedPlacementAuthoringRouteRelease>,
        )>| {
            for (scope, _, route_release) in retirements {
                if let Some(route_release) = route_release.take() {
                    route_release.release(&mut self.placement_authoring_routes);
                    self.placement_routes_released_scopes.insert(*scope);
                }
            }
        };
        match app.shutdown_ui_managed_window_scopes(authority, &scopes) {
            Ok(()) => release_routes(&mut retirements),
            Err(WindowPublicationError::UiWindowRetirementPending { window })
                if scopes.contains(&window) =>
            {
                release_routes(&mut retirements);
                app.shutdown_ui_managed_window_scopes(authority, &scopes)?;
            }
            Err(error @ WindowPublicationError::UiWindowRetirementFailed { window })
                if scopes.contains(&window) =>
            {
                release_routes(&mut retirements);
                return Err(error.into());
            }
            Err(error) => return Err(error.into()),
        }

        let mut retired_publications = 0;
        let mut recovery_required = app.restart_reason().is_some();
        for (scope, publications, route_release) in retirements {
            debug_assert!(route_release.is_none());
            for publication in &publications {
                let product = self
                    .publications
                    .remove(publication)
                    .expect("a planned Window UI publication must remain installed until shutdown");
                let product =
                    cleanup_ui_publication_resources(product, services).map_err(|()| {
                        self.resource_cleanup_failure = Some((scope, *publication));
                        WindowPublicationError::UiWindowRetirementFailed { window: scope }
                    })?;
                recovery_required |= matches!(
                    drop_ui_publication(product),
                    WindowUiRetentionFinish::RestartRequired
                );
            }
            retired_publications += publications.len();
        }
        for scope in &scopes {
            self.placement_routes_released_scopes.remove(scope);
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
        let placement_routes = std::mem::take(&mut self.placement_authoring_routes);
        let had_placement_routes = !placement_routes.is_empty();
        for (_, route) in placement_routes {
            std::mem::forget(route);
        }
        self.placement_routes_released_scopes.clear();
        let publications = std::mem::take(&mut self.publications);
        if publications.is_empty() {
            if had_placement_routes && let Some(authority) = self.authority.as_mut() {
                authority.abandon();
            }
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

#[derive(Debug)]
struct PreparedPlacementAuthoringRouteRelease {
    placements: Vec<ViewPlacementId>,
}

fn placement_authoring_route_matches(
    route: &CountedViewPlacementAuthoringRoute,
    publication: WindowPublicationId,
    window_scope: fret_runtime::resource::ScopeId,
    binding: &ViewPlacementBinding,
) -> bool {
    route.window_scope() == window_scope
        && route.anchor_publication() == publication
        && route.placement_id() == binding.placement
        && route.entity_id() == binding.entity
}

fn validate_complete_placement_authoring_routes(
    routes: &HashMap<ViewPlacementId, CountedViewPlacementAuthoringRoute>,
    publication: WindowPublicationId,
    window_scope: fret_runtime::resource::ScopeId,
    placements: &HashMap<crate::GlobalElementId, ViewPlacementBinding>,
) -> Result<(), WindowPublicationError> {
    for binding in placements.values() {
        let Some(route) = routes.get(&binding.placement) else {
            return Err(WindowPublicationError::PlacementAuthoringRouteMismatch {
                placement: binding.placement,
            });
        };
        if !placement_authoring_route_matches(route, publication, window_scope, binding) {
            return Err(WindowPublicationError::PlacementAuthoringRouteMismatch {
                placement: binding.placement,
            });
        }
    }

    for (&placement, route) in routes
        .iter()
        .filter(|(_, route)| route.anchor_publication() == publication)
    {
        let Some(binding) = placements
            .values()
            .find(|binding| binding.placement == placement)
        else {
            return Err(WindowPublicationError::PlacementAuthoringRouteMismatch { placement });
        };
        if !placement_authoring_route_matches(route, publication, window_scope, binding) {
            return Err(WindowPublicationError::PlacementAuthoringRouteMismatch { placement });
        }
    }
    Ok(())
}

fn validate_exclusive_placement_authoring_routes(
    routes: &HashMap<ViewPlacementId, CountedViewPlacementAuthoringRoute>,
    publication: WindowPublicationId,
    window_scope: fret_runtime::resource::ScopeId,
    placements: &HashMap<crate::GlobalElementId, ViewPlacementBinding>,
) -> Result<(), WindowPublicationError> {
    validate_complete_placement_authoring_routes(routes, publication, window_scope, placements)?;
    if routes.len() == placements.len()
        && routes
            .values()
            .all(|route| route.anchor_publication() == publication)
    {
        return Ok(());
    }

    let placement = routes
        .iter()
        .find_map(|(&placement, route)| {
            (route.anchor_publication() != publication
                || !placements
                    .values()
                    .any(|binding| binding.placement == placement))
            .then_some(placement)
        })
        .or_else(|| placements.values().next().map(|binding| binding.placement))
        .expect("a mismatched non-empty route or placement set names one placement");
    Err(WindowPublicationError::PlacementAuthoringRouteMismatch { placement })
}

impl PreparedPlacementAuthoringRouteRelease {
    fn prepare(
        routes: &HashMap<ViewPlacementId, CountedViewPlacementAuthoringRoute>,
        publications: &HashMap<WindowPublicationId, WindowUiPublication>,
        window_scope: fret_runtime::resource::ScopeId,
        publication_ids: &[WindowPublicationId],
    ) -> Result<Self, AuthoringError> {
        let mut publication_set = HashSet::new();
        publication_set
            .try_reserve(publication_ids.len())
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        for publication in publication_ids {
            let product =
                publications
                    .get(publication)
                    .ok_or(AuthoringError::MissingWindowPublication {
                        publication: *publication,
                    })?;
            if product.window_scope != window_scope || !publication_set.insert(*publication) {
                return Err(WindowPublicationError::UiWindowRetirementFailed {
                    window: window_scope,
                }
                .into());
            }
        }

        let placement_count = routes
            .values()
            .filter(|route| route.window_scope() == window_scope)
            .count();
        let mut placements = Vec::new();
        placements
            .try_reserve_exact(placement_count)
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        for (&placement, route) in routes
            .iter()
            .filter(|(_, route)| route.window_scope() == window_scope)
        {
            let publication = route.anchor_publication();
            if !publication_set.contains(&publication) {
                return Err(
                    WindowPublicationError::PlacementAuthoringRouteMismatch { placement }.into(),
                );
            }
            let product = publications
                .get(&publication)
                .expect("publication presence was preflighted before route collection");
            let Some(binding) = product
                .placements
                .values()
                .find(|binding| binding.placement == placement)
            else {
                return Err(
                    WindowPublicationError::PlacementAuthoringRouteMismatch { placement }.into(),
                );
            };
            if !placement_authoring_route_matches(route, publication, window_scope, binding) {
                return Err(
                    WindowPublicationError::PlacementAuthoringRouteMismatch { placement }.into(),
                );
            }
            placements.push(placement);
        }
        Ok(Self { placements })
    }

    fn release(self, routes: &mut HashMap<ViewPlacementId, CountedViewPlacementAuthoringRoute>) {
        for placement in self.placements {
            let route = routes
                .remove(&placement)
                .expect("placement route presence was preflighted before release");
            drop(route);
        }
    }
}

fn drop_ui_publication(publication: WindowUiPublication) -> WindowUiRetentionFinish {
    let Ok(retention) = destroy_ui_publication(publication) else {
        return WindowUiRetentionFinish::RestartRequired;
    };
    // SAFETY: every code-bearing field in the publication was consumed by `destroy_ui_publication`.
    unsafe { retention.release_after_cleanup() }
}

fn drop_ui_publication_with_reporter(
    publication: WindowUiPublication,
    reporter: &WindowPublicationSiblingCleanupReporter,
) -> WindowUiRetentionFinish {
    let Ok(retention) = destroy_ui_publication_with_reporter(publication, Some(reporter)) else {
        return WindowUiRetentionFinish::RestartRequired;
    };
    // SAFETY: every code-bearing field in the publication was consumed by
    // `destroy_ui_publication_with_reporter`.
    unsafe { retention.release_after_cleanup() }
}

fn retire_ui_publication(
    publication: WindowUiPublication,
    request: WindowPublicationRetirementRequest,
    services: &mut dyn UiServices,
) -> WindowUiRetirementFinish {
    let Ok(publication) = cleanup_ui_publication_resources(publication, services) else {
        return WindowUiRetirementFinish::RestartRequired;
    };
    let Ok(retention) = destroy_ui_publication(publication) else {
        return WindowUiRetirementFinish::RestartRequired;
    };
    // SAFETY: every code-bearing field in the publication was consumed by `destroy_ui_publication`.
    unsafe { retention.release_after_cleanup_for_retirement(request) }
}

/// Releases only resources still owned by this exact product after all custody moves.
fn cleanup_ui_publication_resources(
    mut publication: WindowUiPublication,
    services: &mut dyn UiServices,
) -> Result<WindowUiPublication, ()> {
    match catch_unwind(AssertUnwindSafe(|| {
        publication.candidate.tree.cleanup_all_resources(services);
    })) {
        Ok(()) => Ok(publication),
        Err(payload) => {
            // A release may have completed before panicking. Never retry this product or run
            // its code-bearing Drop glue out of order. Failing the receipt preserves the exact
            // restart fence without claiming resource or code-retention cleanup success.
            let (detached, retention) = publication.into_detached_with_retention();
            std::mem::forget(detached);
            drop(retention);
            crate::elements::drop_panic_payload_isolated(payload);
            Err(())
        }
    }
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
    destroy_ui_publication_with_reporter(publication, None)
}

fn destroy_ui_publication_with_reporter(
    publication: WindowUiPublication,
    reporter: Option<&WindowPublicationSiblingCleanupReporter>,
) -> Result<WindowUiRetention, WindowUiRetentionFinish> {
    let (publication, retention) = publication.into_detached_with_retention();
    if destroy_detached_ui_publication(publication) {
        if let Some(reporter) = reporter {
            reporter.request_sibling_cleanup_restart_no_unwind();
        }
        drop(retention);
        Err(WindowUiRetentionFinish::RestartRequired)
    } else {
        Ok(retention)
    }
}

fn destroy_detached_ui_publication(publication: DetachedWindowUiPublication) -> bool {
    let DetachedWindowUiPublication {
        id: _,
        code_epoch: _,
        platform_window: _,
        window_scope: _,
        bounds: _,
        root_name: _,
        candidate,
        root: _,
        placements,
        placement_authoring_seeds,
        interaction_targets,
        overlay_focus_restores,
        mut element_state,
        scroll_bindings,
    } = publication;
    let DetachedWindowUiCandidate {
        tree,
        frame,
        virtual_windows,
        view_placement_elements,
        physical_pending: _,
        physical_geometry_pending: _,
        controlled_text_layout_pending: _,
    } = candidate;
    let mut panicked = false;
    drop_ui_publication_field(tree, &mut panicked);
    drop_ui_publication_field(placements, &mut panicked);
    drop_ui_publication_field(placement_authoring_seeds, &mut panicked);
    drop_ui_publication_field(interaction_targets, &mut panicked);
    drop_ui_publication_field(overlay_focus_restores, &mut panicked);
    drop_ui_publication_field(virtual_windows, &mut panicked);
    drop_ui_publication_field(view_placement_elements, &mut panicked);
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
    mod lifecycle_resource_close_test;
    #[path = "../publication_elements_tests.rs"]
    mod publication_elements_tests;
    use std::cell::{Cell, RefCell};
    use std::collections::{HashMap, HashSet};
    use std::panic::{AssertUnwindSafe, catch_unwind, panic_any};
    use std::pin::Pin;
    use std::rc::Rc;
    use std::sync::{Arc, Mutex};
    use std::task::{Context, Poll, Waker};

    use fret_core::{
        AppWindowId, Event, MaterialDescriptor, MaterialId, MaterialRegistrationError, MouseButton,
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
    use fret_runtime::lifecycle::{
        ApplicationLifecycle, ApplicationLifecycleBootstrap, ApplicationLifecycleInputPort,
        ApplicationLifecyclePort, LifecycleFinalExitOutcome,
        LifecycleInitialWindowBatchOpenOutcome, LifecycleInitialWindowRequest,
        LifecycleInitialWindowStaticOpenOutcome, LifecyclePortError, LifecycleWindowCloseOutcome,
        LifecycleWindowEventOutcome, LifecycleWindowFrameOutcome, LifecycleWindowId,
        LifecycleWindowOpenError, LifecycleWindowPublication, LifecycleWindowRequest,
        LifecycleWindowRetirement, LifecycleWindowRetirementToken,
    };
    use fret_runtime::owner::{OwnerError, OwnerState};
    use fret_runtime::resource::{Resource, ResourceId, ResourceScopes, ScopeKey};
    use fret_runtime::restart::{RuntimeEntryError, RuntimeRestartReason, UiWindowExecutionPhase};
    use fret_runtime::subscription::SubscriptionUnregisterError;
    use fret_runtime::subscription::source::{SourceActivationReceipt, SourceDecodeError};
    use fret_runtime::window_publication::{
        WindowHandlerKindId, WindowPublicationError, WindowUiAuthority,
    };
    use fret_runtime::{
        Application, CommandDispatchSourceKindV1, CommandId, Effect, Entity, ExtensionId,
        ExtensionManifest, ExtensionRegistrar, ExtensionScopeTarget, ExtensionVersion,
        LocalContributionKey, PlatformTextInputQuery, PlatformTextInputQueryResult, Utf16Range,
    };
    use slotmap::KeyData;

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
        VirtualListMeasureMode, VirtualListOptions, VirtualListProps,
    };
    use crate::element_key::IntoElementKey;
    use crate::elements::{ElementRuntime, WindowElementState};
    use crate::interaction_snapshot::{
        InteractionIdentityLineage, InteractionIdentitySegment, InteractionPlacement,
        InteractionTargetCatalog,
    };
    use crate::managed_surface::ManagedSurfaceHooks;
    use crate::scroll::{ScrollHandle, VirtualListScrollHandle};
    use crate::virtual_list::VirtualWindowSnapshot;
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
        InitialWindowUiBatchMember, InitialWindowUiBatchOutcome, LifecycleWindowUiStore,
        PreparedDetachedWindowUiBuild, PreparedLifecycleWindowUiRetirement,
        SourceWindowUiProductTransfer, WindowUiFrameCosts, WindowUiProductInventory,
        WindowUiProductInventoryGap, WindowUiPublication, WindowUiRetentionFinish, WindowUiRuntime,
        drop_ui_publication, drop_ui_publication_field, publish_initial_window_batch_into,
        publish_window_into, with_current_product_phase,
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
        let authority = crate::publication::acquire_window_ui_authority_for_test(app);
        let draft = app
            .begin_window_publication(&authority, window_scope)
            .unwrap();
        let id = draft.id();
        drop(draft);
        drop(authority);
        DetachedWindowUiPublication {
            id,
            code_epoch: app.code_epoch(),
            platform_window: AppWindowId::default(),
            window_scope,
            bounds: Rect::default(),
            root_name: Arc::from("inventory-root"),
            candidate: DetachedWindowUiCandidate {
                tree: Default::default(),
                frame: Default::default(),
                virtual_windows: Default::default(),
                view_placement_elements: Default::default(),
                physical_pending: false,
                physical_geometry_pending: false,
                controlled_text_layout_pending: None,
            },
            root: NodeId::default(),
            placements: HashMap::new(),
            placement_authoring_seeds: HashMap::new(),
            interaction_targets: InteractionTargetCatalog::default(),
            overlay_focus_restores: Vec::new(),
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

        assert_eq!(
            product.retained_field_inventory(None),
            WindowUiProductInventory::Complete
        );
    }

    #[test]
    fn retained_inventory_visits_follow_short_circuit_record_scans() {
        let mut app = Application::new();
        let window_scope = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_4f04),
                "counted retained inventory",
                None,
            )
            .unwrap();
        let mut product =
            detached_inventory_product(&mut app, window_scope, WindowElementState::default());
        let mut nodes = Vec::new();
        for raw in 1..=3 {
            let element = GlobalElementId(raw);
            let node = product
                .candidate
                .tree
                .create_element_node(ElementRecord::new(element, KernelElementKind::Spacer));
            product.candidate.frame.staging_mut().instances.insert(
                node,
                crate::declarative::frame::FrameElementRecord {
                    element,
                    instance: ElementInstance::Spacer(SpacerProps::default()),
                    inherited_foreground: None,
                    inherited_text_style: None,
                    semantics_decoration: None,
                    key_context: None,
                    layout_direction: Default::default(),
                },
            );
            nodes.push(node);
        }
        let mut visits = super::WindowUiInventoryVisits::default();
        assert_eq!(
            product.retained_field_inventory(Some(&mut visits)),
            WindowUiProductInventory::Complete
        );
        assert_eq!(
            visits,
            super::WindowUiInventoryVisits {
                tree_nodes: 3,
                frame_data_proof_uses: 0,
                frame_data_full_audits: 1,
                frame_legacy_binding_records: 3,
                frame_static_pointer_records: 3,
                frame_code_free_records: 3,
                element_state_normal_calls: 0,
                element_state_full_calls: 1,
                element_state_catalog_entries: 0,
            }
        );
        assert_eq!(
            product.retained_field_inventory(None),
            WindowUiProductInventory::Complete
        );

        *product
            .candidate
            .frame
            .staging_mut()
            .instances
            .instance_mut(nodes[1])
            .unwrap() = ElementInstance::SvgIcon(crate::element::SvgIconProps::new(
            crate::SvgSource::Static(b"<svg/>"),
        ));
        let mut rejected_visits = super::WindowUiInventoryVisits::default();
        let rejected = product.retained_field_inventory(Some(&mut rejected_visits));
        assert_eq!(
            rejected,
            WindowUiProductInventory::Incomplete(WindowUiProductInventoryGap::StaticPointer)
        );
        assert_eq!(product.retained_field_inventory(None), rejected);
        assert_eq!(rejected_visits.tree_nodes, 3);
        assert_eq!(rejected_visits.frame_legacy_binding_records, 3);
        assert_eq!(rejected_visits.frame_static_pointer_records, 2);
        assert_eq!(rejected_visits.frame_code_free_records, 0);

        product.candidate.tree.set_debug_enabled(true);
        product.candidate.tree.set_debug_enabled(false);
        let mut early_visits = super::WindowUiInventoryVisits::default();
        let early = product.retained_field_inventory(Some(&mut early_visits));
        assert_eq!(
            early,
            WindowUiProductInventory::Incomplete(WindowUiProductInventoryGap::TreeField)
        );
        assert_eq!(product.retained_field_inventory(None), early);
        assert_eq!(early_visits, super::WindowUiInventoryVisits::default());
    }

    #[test]
    fn phase_inventory_accumulates_visits_from_the_admitted_product() {
        let (mut app, window, mut windows, bounds) = interaction_publication_setup();
        windows
            .publish_window(
                &mut app,
                &mut LayoutPanicServices,
                window,
                bounds,
                "inventory-phase",
                TextProps::new("safe"),
            )
            .unwrap();
        let product = windows.current_product(&app, window).unwrap().unwrap();
        assert_eq!(
            product.retained_field_inventory(None),
            WindowUiProductInventory::Complete
        );
        let records = product.candidate.frame.instances.len() as u64;
        assert!(records > 0);
        let mut costs = WindowUiFrameCosts::default();
        for expected_calls in 1..=2 {
            with_current_product_phase(
                &mut windows.publications,
                &mut app,
                windows.authority.as_ref().unwrap(),
                window,
                UiWindowExecutionPhase::Dispatch,
                Some(&mut costs),
                |_tree, _app, _phase| (),
            )
            .unwrap();
            let inventory = costs.phase_retained_inventory;
            assert_eq!(inventory.calls, expected_calls);
            assert_eq!(inventory.incomplete, 0);
            assert!(inventory.visits.tree_nodes >= expected_calls);
            assert_eq!(
                inventory.visits.frame_legacy_binding_records,
                records * expected_calls
            );
            assert_eq!(
                inventory.visits.frame_static_pointer_records,
                records * expected_calls
            );
            assert_eq!(
                inventory.visits.frame_code_free_records,
                records * expected_calls
            );
        }
        let status = windows
            .shutdown(&mut app, &mut LayoutPanicServices)
            .unwrap();
        assert_eq!(status.closed_windows(), 1);
        assert_eq!(status.retired_publications(), 1);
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
            product.retained_field_inventory(None),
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
            product.retained_field_inventory(None),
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

    #[derive(Clone, Default)]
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

    impl RetainedDriverSpawner {
        fn poll_drivers(&self) -> Vec<Poll<()>> {
            let mut drivers = self
                .drivers
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let mut outcomes = Vec::with_capacity(drivers.len());
            drivers.retain_mut(|driver| {
                let mut cx = Context::from_waker(Waker::noop());
                let outcome = Pin::new(driver).poll(&mut cx);
                outcomes.push(outcome);
                outcome.is_pending()
            });
            outcomes
        }
    }

    const ACTIVATION_PROBE_SOURCE: SourceKindId = SourceKindId::from_u128(0x3444_5008);
    const INACTIVE_SIBLING_PROBE_SOURCE: SourceKindId = SourceKindId::from_u128(0x3444_501b);
    const FAILING_INITIAL_ACTIVATION_SOURCE: SourceKindId = SourceKindId::from_u128(0x3444_501c);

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

    struct FailingInitialActivationSource;

    impl SourceCodec for FailingInitialActivationSource {
        type Event = u8;
        const KIND: SourceKindId = FAILING_INITIAL_ACTIVATION_SOURCE;
        const SCHEMA: u32 = 1;

        fn decode(payload: Arc<[u8]>) -> Result<Self::Event, SourceDecodeError> {
            payload
                .first()
                .copied()
                .ok_or_else(|| SourceDecodeError::new("expected one failing-source byte"))
        }
    }

    unsafe impl WindowSubscriptionSource for FailingInitialActivationSource {
        fn driver_kind(&self) -> SourceDriverKind {
            SourceDriverKind::Send
        }

        fn canonical_config(&self) -> Arc<[u8]> {
            Arc::from([])
        }

        fn activate(
            self,
            _activation: WindowSubscriptionActivation,
        ) -> Result<SourceActivationReceipt, SourceActivationError> {
            Err(SourceActivationError::new(
                "initial lifecycle source activation failed",
            ))
        }
    }

    struct ConditionalFailingInitialSourceView {
        subscribe: bool,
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
            // SAFETY: this owner-crate test deliberately synthesizes a provider-owned callback
            // panic in order to exercise the later recovery-reporting boundary.
            let _ = unsafe {
                app.update_resource_as_provider_unchecked(
                    app.app_scope(),
                    ACTION_FAILURE_PROBE,
                    |_, _| -> () { panic!("poison stateless action Resource probe") },
                )
            };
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

    impl View for ConditionalFailingInitialSourceView {
        fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            if self.subscribe {
                cx.subscribe(
                    "failing-initial-source",
                    FailingInitialActivationSource,
                    |_view, _event, _cx| {},
                );
            }
            TextProps::new("conditional failing initial source")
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

    #[test]
    fn source_ui_product_transfer_restores_exact_product_before_head_swap() {
        let (mut app, window, mut windows, bounds) = interaction_publication_setup();
        let root = app.new_entity(InitialBatchView("transfer-source")).unwrap();
        let publication = windows
            .publish_window(
                &mut app,
                &mut LayoutPanicServices,
                window,
                bounds,
                "source-product-transfer",
                root.clone(),
            )
            .unwrap();
        let window_scope = app.window_scope_for_platform_window(window).unwrap();

        {
            let transfer = SourceWindowUiProductTransfer::take(
                &mut windows.publications,
                publication,
                window,
                window_scope,
            )
            .unwrap();
            assert_eq!(transfer.source().id, publication);
            assert_eq!(transfer.source().platform_window, window);
            assert_eq!(transfer.source().window_scope, window_scope);
            assert!(!transfer.publications.contains_key(&publication));
        }

        assert_eq!(
            app.window_publication_head(window_scope).unwrap(),
            Some(publication)
        );
        assert_eq!(
            windows
                .publications
                .get(&publication)
                .expect("dropping a precommit transfer restores the exact source product")
                .id,
            publication
        );
        windows
            .shutdown(&mut app, &mut LayoutPanicServices)
            .unwrap();
    }

    struct InitialBatchView(&'static str);

    impl View for InitialBatchView {
        fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            TextProps::new(self.0)
        }
    }

    struct InitialVirtualListView {
        scroll: VirtualListScrollHandle,
    }

    impl View for InitialVirtualListView {
        fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            cx.virtual_list(
                Arc::<[crate::ItemKey]>::from_iter(0..100),
                VirtualListOptions::fixed(Px(20.0), 0),
                &self.scroll,
                |_index, _key| ElementNode::new(ElementKind::Spacer(SpacerProps::default())),
            )
        }
    }

    struct InitialPairFirstView {
        label: &'static str,
        renders: Rc<Cell<usize>>,
    }

    impl View for InitialPairFirstView {
        fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            self.renders.set(self.renders.get().saturating_add(1));
            TextProps::new(self.label)
        }
    }

    struct InitialPairSecondView {
        label: &'static str,
        renders: Rc<Cell<usize>>,
        fail: bool,
    }

    impl View for InitialPairSecondView {
        fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            self.renders.set(self.renders.get().saturating_add(1));
            if self.fail {
                Err(AuthoringError::MissingElementOutput {
                    element: GlobalElementId(0x3444_73f2),
                })
            } else {
                Ok(TextProps::new(self.label))
            }
        }
    }

    struct InitialStaticThirdView {
        label: &'static str,
        renders: Rc<Cell<usize>>,
        fail: bool,
    }

    impl View for InitialStaticThirdView {
        fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            self.renders.set(self.renders.get().saturating_add(1));
            if self.fail {
                Err(AuthoringError::MissingElementOutput {
                    element: GlobalElementId(0x3444_73f4),
                })
            } else {
                Ok(TextProps::new(self.label))
            }
        }
    }

    struct InitialPairFirstDropProbeView {
        drops: Rc<Cell<usize>>,
    }

    impl View for InitialPairFirstDropProbeView {
        fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            TextProps::new("pair mapper panic first")
        }
    }

    impl Drop for InitialPairFirstDropProbeView {
        fn drop(&mut self) {
            self.drops.set(self.drops.get().saturating_add(1));
        }
    }

    struct InitialPairSecondDropProbeView {
        drops: Rc<Cell<usize>>,
    }

    impl View for InitialPairSecondDropProbeView {
        fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            Err::<TextProps, _>(AuthoringError::MissingElementOutput {
                element: GlobalElementId(0x3444_73f3),
            })
        }
    }

    impl Drop for InitialPairSecondDropProbeView {
        fn drop(&mut self) {
            self.drops.set(self.drops.get().saturating_add(1));
        }
    }

    struct InitialBatchRootDropProbe {
        drops: Rc<Cell<usize>>,
    }

    impl Drop for InitialBatchRootDropProbe {
        fn drop(&mut self) {
            self.drops.set(self.drops.get().saturating_add(1));
        }
    }

    impl View for InitialBatchRootDropProbe {
        fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            TextProps::new("initial batch root drop probe")
        }
    }

    struct InitialBatchDependencyView {
        label: &'static str,
        dependency: Rc<RefCell<Option<Entity<u32>>>>,
    }

    impl View for InitialBatchDependencyView {
        fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            let dependency = self.dependency.borrow();
            cx.read_entity(
                dependency
                    .as_ref()
                    .expect("the startup dependency remains live while lowering"),
                |_| (),
            )
            .expect("the startup dependency remains readable while lowering");
            TextProps::new(self.label)
        }
    }

    struct LifecyclePlacementRepublishView {
        renders: Rc<Cell<usize>>,
        activations: Rc<Cell<usize>>,
        revision: usize,
    }

    impl View for LifecyclePlacementRepublishView {
        fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            self.renders.set(self.renders.get().saturating_add(1));
            let mut props = PressableProps {
                layout: LayoutStyle {
                    size: SizeStyle {
                        width: Length::Px(Px(120.0)),
                        height: Length::Px(Px(48.0)),
                        ..Default::default()
                    },
                    ..Default::default()
                },
                ..Default::default()
            };
            props.a11y.test_id = Some(Arc::from(format!("placement-revision-{}", self.revision)));
            pressable(props).on_activate(cx.listener(|view, reason, _cx| {
                assert_eq!(reason, ActivateReason::Pointer);
                view.activations
                    .set(view.activations.get().saturating_add(1));
                view.revision = view.revision.saturating_add(1);
                Ok(ActivateOutcome::none())
            }))
        }
    }

    struct LifecycleNestedPlacementSource {
        renders: Rc<Cell<usize>>,
        fail: Rc<Cell<bool>>,
        revision: usize,
    }

    impl View for LifecycleNestedPlacementSource {
        fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            self.renders.set(self.renders.get().saturating_add(1));
            if self.fail.get() {
                return Err(AuthoringError::InvalidVirtualListSpec {
                    reason: "nested lifecycle placement failure",
                });
            }
            let mut props = PressableProps {
                layout: LayoutStyle {
                    size: SizeStyle {
                        width: Length::Px(Px(120.0)),
                        height: Length::Px(Px(48.0)),
                        ..Default::default()
                    },
                    ..Default::default()
                },
                ..Default::default()
            };
            props.a11y.test_id = Some(Arc::from(format!("nested-source-{}", self.revision)));
            Ok(
                pressable(props).on_activate(cx.listener(|source, _reason, _cx| {
                    source.revision = source.revision.saturating_add(1);
                    Ok(ActivateOutcome::none())
                })),
            )
        }
    }

    struct LifecycleNestedPreservedHandler {
        renders: Rc<Cell<usize>>,
        activations: Rc<Cell<usize>>,
    }

    impl View for LifecycleNestedPreservedHandler {
        fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            self.renders.set(self.renders.get().saturating_add(1));
            let activations = Rc::clone(&self.activations);
            pressable(PressableProps::default()).on_activate(cx.listener(
                move |_handler, _reason, _cx| {
                    activations.set(activations.get().saturating_add(1));
                    Ok(ActivateOutcome::none())
                },
            ))
        }
    }

    struct LifecycleNestedPreservedList {
        renders: Rc<Cell<usize>>,
        scroll: VirtualListScrollHandle,
    }

    impl View for LifecycleNestedPreservedList {
        fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            self.renders.set(self.renders.get().saturating_add(1));
            cx.virtual_list(
                Arc::<[crate::ItemKey]>::from_iter(0..100),
                VirtualListOptions::fixed(Px(20.0), 0),
                &self.scroll,
                |_index, _key| ElementNode::new(ElementKind::Spacer(SpacerProps::default())),
            )
        }
    }

    struct LifecycleNestedPlacementRoot {
        renders: Rc<Cell<usize>>,
        source_renders: Rc<Cell<usize>>,
        handler_renders: Rc<Cell<usize>>,
        handler_activations: Rc<Cell<usize>>,
        list_renders: Rc<Cell<usize>>,
        source_failure: Rc<Cell<bool>>,
        source: Rc<RefCell<Option<Entity<LifecycleNestedPlacementSource>>>>,
        handler: Rc<RefCell<Option<Entity<LifecycleNestedPreservedHandler>>>>,
        list: Rc<RefCell<Option<Entity<LifecycleNestedPreservedList>>>>,
    }

    impl View for LifecycleNestedPlacementRoot {
        fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            self.renders.set(self.renders.get().saturating_add(1));
            LifecycleNestedPlacementRootElement {
                source_renders: Rc::clone(&self.source_renders),
                handler_renders: Rc::clone(&self.handler_renders),
                handler_activations: Rc::clone(&self.handler_activations),
                list_renders: Rc::clone(&self.list_renders),
                source_failure: Rc::clone(&self.source_failure),
                source: Rc::clone(&self.source),
                handler: Rc::clone(&self.handler),
                list: Rc::clone(&self.list),
            }
        }
    }

    struct LifecycleNestedPlacementOverlayRoot {
        renders: Rc<Cell<usize>>,
        source_renders: Rc<Cell<usize>>,
        handler_renders: Rc<Cell<usize>>,
        handler_activations: Rc<Cell<usize>>,
        list_renders: Rc<Cell<usize>>,
        source_failure: Rc<Cell<bool>>,
        source: Rc<RefCell<Option<Entity<LifecycleNestedPlacementSource>>>>,
        handler: Rc<RefCell<Option<Entity<LifecycleNestedPreservedHandler>>>>,
        list: Rc<RefCell<Option<Entity<LifecycleNestedPreservedList>>>>,
    }

    impl View for LifecycleNestedPlacementOverlayRoot {
        fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            self.renders.set(self.renders.get().saturating_add(1));
            crate::authoring::overlay::publication_overlay(
                true,
                LifecycleNestedPlacementRootElement {
                    source_renders: Rc::clone(&self.source_renders),
                    handler_renders: Rc::clone(&self.handler_renders),
                    handler_activations: Rc::clone(&self.handler_activations),
                    list_renders: Rc::clone(&self.list_renders),
                    source_failure: Rc::clone(&self.source_failure),
                    source: Rc::clone(&self.source),
                    handler: Rc::clone(&self.handler),
                    list: Rc::clone(&self.list),
                },
                ElementNode::new(ElementKind::Spacer(SpacerProps::default())),
                ElementNode::new(ElementKind::Spacer(SpacerProps::default())),
            )
        }
    }

    struct LifecycleNestedPlacementRootElement {
        source_renders: Rc<Cell<usize>>,
        handler_renders: Rc<Cell<usize>>,
        handler_activations: Rc<Cell<usize>>,
        list_renders: Rc<Cell<usize>>,
        source_failure: Rc<Cell<bool>>,
        source: Rc<RefCell<Option<Entity<LifecycleNestedPlacementSource>>>>,
        handler: Rc<RefCell<Option<Entity<LifecycleNestedPreservedHandler>>>>,
        list: Rc<RefCell<Option<Entity<LifecycleNestedPreservedList>>>>,
    }

    impl IntoElement for LifecycleNestedPlacementRootElement {
        type Element = Self;

        fn into_element(self) -> Self::Element {
            self
        }
    }

    impl Element for LifecycleNestedPlacementRootElement {
        fn lower(self, cx: &mut ElementLoweringCx<'_, '_, '_>, output: &mut ElementOutput<'_>) {
            let current_source = self.source.borrow().clone();
            let source = current_source.unwrap_or_else(|| {
                let source = cx
                    .application_mut_for_test()
                    .new_entity(LifecycleNestedPlacementSource {
                        renders: Rc::clone(&self.source_renders),
                        fail: Rc::clone(&self.source_failure),
                        revision: 0,
                    })
                    .expect("the startup frame can allocate its nested source Entity");
                self.source.borrow_mut().replace(source.clone());
                source
            });
            let current_handler = self.handler.borrow().clone();
            let handler = current_handler.unwrap_or_else(|| {
                let handler = cx
                    .application_mut_for_test()
                    .new_entity(LifecycleNestedPreservedHandler {
                        renders: Rc::clone(&self.handler_renders),
                        activations: Rc::clone(&self.handler_activations),
                    })
                    .expect("the startup frame can allocate its preserved handler Entity");
                self.handler.borrow_mut().replace(handler.clone());
                handler
            });
            let current_list = self.list.borrow().clone();
            let list = current_list.unwrap_or_else(|| {
                let list = cx
                    .application_mut_for_test()
                    .new_entity(LifecycleNestedPreservedList {
                        renders: Rc::clone(&self.list_renders),
                        scroll: VirtualListScrollHandle::new(),
                    })
                    .expect("the startup frame can allocate its preserved list Entity");
                self.list.borrow_mut().replace(list.clone());
                list
            });
            Element::lower(
                Fragment::new()
                    .keyed_child("source", source)
                    .keyed_child("handler", handler)
                    .keyed_child("list", list),
                cx,
                output,
            );
        }
    }

    struct LifecycleUiTarget {
        platform_window: AppWindowId,
        released: bool,
    }

    struct LifecycleUiRetirement {
        token: u64,
        window: LifecycleWindowId,
        publication: LifecycleWindowPublication,
        prepared: PreparedLifecycleWindowUiRetirement,
    }

    struct LifecycleUiPort {
        ui: LifecycleWindowUiStore,
        retirement: Option<LifecycleUiRetirement>,
        authoring_errors: Vec<AuthoringError>,
        prepared_targets: Rc<Cell<usize>>,
        released_targets: Rc<Cell<usize>>,
        retired_products: Rc<Cell<usize>>,
        suspend_outer_root_route_during_republish: bool,
        suspended_outer_root_routes: Option<Rc<Cell<usize>>>,
        nested_source: Option<Rc<RefCell<Option<Entity<LifecycleNestedPlacementSource>>>>>,
        nested_virtual_observations: Option<Rc<RefCell<Vec<VirtualWindowSnapshot>>>>,
        resource_close_poll_probe: Option<Rc<Cell<bool>>>,
    }

    impl LifecycleUiPort {
        fn new(
            prepared_targets: Rc<Cell<usize>>,
            released_targets: Rc<Cell<usize>>,
            retired_products: Rc<Cell<usize>>,
        ) -> Self {
            Self {
                ui: LifecycleWindowUiStore::new(),
                retirement: None,
                authoring_errors: Vec::new(),
                prepared_targets,
                released_targets,
                retired_products,
                suspend_outer_root_route_during_republish: false,
                suspended_outer_root_routes: None,
                nested_source: None,
                nested_virtual_observations: None,
                resource_close_poll_probe: None,
            }
        }

        fn suspend_outer_root_route_during_republish(
            mut self,
            suspensions: Rc<Cell<usize>>,
        ) -> Self {
            self.suspend_outer_root_route_during_republish = true;
            self.suspended_outer_root_routes = Some(suspensions);
            self
        }

        fn with_nested_source_control(
            mut self,
            source: Rc<RefCell<Option<Entity<LifecycleNestedPlacementSource>>>>,
        ) -> Self {
            self.nested_source = Some(source);
            self
        }

        fn with_nested_virtual_observations(
            mut self,
            observations: Rc<RefCell<Vec<VirtualWindowSnapshot>>>,
        ) -> Self {
            self.nested_virtual_observations = Some(observations);
            self
        }

        fn record_authoring_error(&mut self, error: AuthoringError) -> LifecyclePortError {
            self.authoring_errors.push(error);
            LifecyclePortError::new(self.authoring_errors.len() as u32)
        }
    }

    impl ApplicationLifecycleInputPort for LifecycleUiPort {
        fn republish_window(
            &mut self,
            app: &mut Application,
            authority: &WindowUiAuthority,
            target: &mut Self::WindowTarget,
            window: LifecycleWindowId,
            invalidations: &fret_runtime::lifecycle::LifecycleWindowInvalidationBatch,
        ) -> Result<fret_runtime::window_publication::WindowPublicationId, LifecyclePortError>
        {
            if target.platform_window != window.platform_window() || target.released {
                return Err(LifecyclePortError::new(0x3444_7401));
            }
            let observations = self.nested_virtual_observations.as_ref().map(Rc::clone);
            if let Some(observations) = observations.as_ref()
                && observations.borrow().is_empty()
            {
                let current = match super::current_product(
                    &self.ui.publications,
                    app,
                    authority,
                    window.platform_window(),
                ) {
                    Ok(Some(current)) => current,
                    Ok(None) => return Err(LifecyclePortError::new(0x3444_7417)),
                    Err(error) => return Err(self.record_authoring_error(error)),
                };
                observations.borrow_mut().push(
                    current
                        .candidate
                        .virtual_windows
                        .values()
                        .next()
                        .expect("the nested lifecycle Window retains one preserved virtual Window")
                        .snapshot(),
                );
            }
            let suspended = self.suspend_outer_root_route_during_republish.then(|| {
                let route = self
                    .ui
                    .root_authoring_routes
                    .remove(&window.platform_window())
                    .expect("the lifecycle Window retains one outer typed-root route");
                if let Some(suspensions) = &self.suspended_outer_root_routes {
                    suspensions.set(suspensions.get().saturating_add(1));
                }
                route
            });
            let result = self.ui.republish_window(
                app,
                &mut LayoutPanicServices,
                authority,
                window.platform_window(),
                invalidations,
            );
            if let Some(route) = suspended {
                let replaced = self
                    .ui
                    .root_authoring_routes
                    .insert(window.platform_window(), route);
                assert!(replaced.is_none());
            }
            match result {
                Ok(publication) => {
                    if let Some(observations) = observations {
                        let current = match super::current_product(
                            &self.ui.publications,
                            app,
                            authority,
                            window.platform_window(),
                        ) {
                            Ok(Some(current)) => current,
                            Ok(None) => return Err(LifecyclePortError::new(0x3444_7418)),
                            Err(error) => return Err(self.record_authoring_error(error)),
                        };
                        observations.borrow_mut().push(
                            current
                                .candidate
                                .virtual_windows
                                .values()
                                .next()
                                .expect(
                                    "the nested lifecycle Window retains one preserved virtual Window",
                                )
                                .snapshot(),
                        );
                    }
                    Ok(publication)
                }
                Err(error) => Err(self.record_authoring_error(error)),
            }
        }

        fn dispatch_window_event(
            &mut self,
            app: &mut Application,
            authority: &WindowUiAuthority,
            target: &mut Self::WindowTarget,
            window: LifecycleWindowId,
            publication: LifecycleWindowPublication,
            event: &Event,
        ) -> Result<(), LifecyclePortError> {
            if target.platform_window != window.platform_window() || target.released {
                return Err(LifecyclePortError::new(0x3444_7402));
            }
            if let Some(completed) = self.resource_close_poll_probe.take() {
                assert!(matches!(event, Event::WindowFocusChanged(true)));
                let error = lifecycle_resource_close_test::assert_same_plan_close_poll_failure(
                    self,
                    app,
                    authority,
                    target,
                    window,
                    publication,
                );
                completed.set(true);
                return Err(self.record_authoring_error(error));
            }
            let nested_source = self.nested_source.as_ref().map(Rc::clone);
            if let Some(source) = nested_source {
                match event {
                    Event::WindowFocusChanged(true) => {
                        let source = source
                            .borrow()
                            .as_ref()
                            .cloned()
                            .ok_or_else(|| LifecyclePortError::new(0x3444_7410))?;
                        source
                            .update(app, |source, _cx| {
                                source.revision = source.revision.saturating_add(1);
                            })
                            .map_err(|_| LifecyclePortError::new(0x3444_7411))?;
                        return Ok(());
                    }
                    Event::WindowFocusChanged(false) => {
                        let key = "handler".into_element_key();
                        let (handler_target, binding) = {
                            let current = match super::current_product(
                                &self.ui.publications,
                                app,
                                authority,
                                window.platform_window(),
                            ) {
                                Ok(Some(current)) => current,
                                Ok(None) => return Err(LifecyclePortError::new(0x3444_7412)),
                                Err(error) => return Err(self.record_authoring_error(error)),
                            };
                            current
                                .candidate
                                .frame
                                .instances
                                .iter()
                                .find_map(|(node, record)| {
                                    (matches!(
                                        &record.instance,
                                        crate::declarative::frame::ElementInstance::Pressable(_)
                                    ) && current
                                        .interaction_targets
                                        .target_is_within_canonical_key(record.element, &key))
                                    .then(|| {
                                        (
                                            record.element,
                                            current
                                                .candidate
                                                .tree
                                                .activation_handler_for_node(node)
                                                .expect(
                                                    "the preserved keyed handler remains sealed",
                                                ),
                                        )
                                    })
                                })
                                .ok_or_else(|| LifecyclePortError::new(0x3444_7413))?
                        };
                        let outcome = match binding.invoke_activate(
                            app,
                            window.platform_window(),
                            handler_target,
                            ActivateReason::Pointer,
                        ) {
                            Ok(outcome) => outcome,
                            Err(error) => {
                                return Err(
                                    self.record_authoring_error(AuthoringError::from(error))
                                );
                            }
                        };
                        if outcome.is_err() {
                            return Err(LifecyclePortError::new(0x3444_7414));
                        }
                        return Ok(());
                    }
                    _ => {}
                }
            }
            let LifecycleWindowPublication::Known(expected_publication) = publication else {
                return Err(LifecyclePortError::new(0x3444_7403));
            };
            let current = match self
                .ui
                .current_snapshot(app, authority, window.platform_window())
            {
                Ok(current) => current,
                Err(error) => return Err(self.record_authoring_error(error)),
            };
            if current.as_ref().map(|snapshot| snapshot.publication_id())
                != Some(expected_publication)
            {
                return Err(LifecyclePortError::new(0x3444_7404));
            }
            let mut services = LayoutPanicServices;
            if matches!(event, Event::Pointer(PointerEvent::Down { .. }))
                && let Err(error) = self.ui.layout_window(
                    app,
                    authority,
                    window.platform_window(),
                    &mut services,
                    Rect::new(
                        Point::new(Px(0.0), Px(0.0)),
                        Size::new(Px(320.0), Px(180.0)),
                    ),
                    1.0,
                )
            {
                return Err(self.record_authoring_error(error));
            }
            match self.ui.dispatch_window_event(
                app,
                authority,
                window.platform_window(),
                &mut services,
                event,
            ) {
                Ok(()) => Ok(()),
                Err(error) => Err(self.record_authoring_error(error)),
            }
        }
    }

    impl ApplicationLifecyclePort for LifecycleUiPort {
        type WindowTarget = LifecycleUiTarget;

        fn check_initial_window_target(
            &mut self,
            _target: &mut Self::WindowTarget,
        ) -> Result<(), LifecyclePortError> {
            Ok(())
        }

        fn prepare_window_target(
            &mut self,
            platform_window: AppWindowId,
        ) -> Result<Self::WindowTarget, LifecyclePortError> {
            self.prepared_targets
                .set(self.prepared_targets.get().saturating_add(1));
            Ok(LifecycleUiTarget {
                platform_window,
                released: false,
            })
        }

        fn release_window_target(
            &mut self,
            target: &mut Self::WindowTarget,
        ) -> Result<(), LifecyclePortError> {
            target.released = true;
            self.released_targets
                .set(self.released_targets.get().saturating_add(1));
            Ok(())
        }

        fn begin_window_retirement(
            &mut self,
            app: &mut Application,
            authority: &WindowUiAuthority,
            target: &mut Self::WindowTarget,
            retirement: &LifecycleWindowRetirementToken,
            window: LifecycleWindowId,
            publication: LifecycleWindowPublication,
        ) -> Result<(), LifecyclePortError> {
            assert_eq!(target.platform_window, window.platform_window());
            let LifecycleWindowPublication::Known(publication_id) = publication else {
                return Err(LifecyclePortError::new(0x3444_72ff));
            };
            let prepared = self
                .ui
                .prepare_window_retirement(
                    app,
                    authority,
                    window.platform_window(),
                    window.scope(),
                    publication_id,
                )
                .map_err(|error| self.record_authoring_error(error))?;
            self.retirement = Some(LifecycleUiRetirement {
                token: retirement.raw(),
                window,
                publication,
                prepared,
            });
            Ok(())
        }

        fn poll_window_retirement(
            &mut self,
            app: &mut Application,
            authority: &WindowUiAuthority,
            target: &mut Self::WindowTarget,
            retirement: &LifecycleWindowRetirementToken,
            window: LifecycleWindowId,
            publication: LifecycleWindowPublication,
        ) -> LifecycleWindowRetirement<LifecyclePortError> {
            assert_eq!(target.platform_window, window.platform_window());
            let mut active = self
                .retirement
                .take()
                .expect("the UI lifecycle port retains one exact retirement plan");
            assert_eq!(active.token, retirement.raw());
            assert_eq!(active.window, window);
            assert_eq!(active.publication, publication);
            match self.ui.poll_window_retirement(
                app,
                &mut LayoutPanicServices,
                authority,
                &mut active.prepared,
            ) {
                Ok(None) => {
                    self.retirement = Some(active);
                    LifecycleWindowRetirement::Pending
                }
                Ok(Some(status)) => {
                    self.retired_products.set(
                        self.retired_products
                            .get()
                            .saturating_add(status.retired_publications()),
                    );
                    LifecycleWindowRetirement::Retired {
                        recovery_required: status.recovery_required(),
                    }
                }
                Err(error) => {
                    LifecycleWindowRetirement::RecoveryRequired(self.record_authoring_error(error))
                }
            }
        }
    }

    impl Drop for LifecycleUiPort {
        fn drop(&mut self) {
            assert!(
                self.ui.is_empty(),
                "clean lifecycle port drop requires explicit UI product retirement"
            );
            assert!(self.retirement.is_none());
        }
    }

    fn lifecycle_ui_request(raw: u64) -> LifecycleWindowRequest {
        LifecycleWindowRequest::new(
            AppWindowId::from(KeyData::from_ffi(raw)),
            ScopeKey::from_u128(raw as u128),
            format!("lifecycle-ui-window-{raw}"),
            None,
        )
    }

    fn open_lifecycle_ui_batch(
        lifecycle: &mut ApplicationLifecycle<LifecycleUiPort>,
        bounds: Rect,
    ) -> Vec<LifecycleWindowId> {
        open_lifecycle_ui_batch_with_requests(
            lifecycle,
            bounds,
            vec![
                LifecycleInitialWindowRequest::new(
                    lifecycle_ui_request(0x3444_7201),
                    InitialBatchView("lifecycle-first"),
                ),
                LifecycleInitialWindowRequest::new(
                    lifecycle_ui_request(0x3444_7202),
                    InitialBatchView("lifecycle-second"),
                ),
            ],
        )
    }

    fn open_lifecycle_ui_batch_with_requests<V>(
        lifecycle: &mut ApplicationLifecycle<LifecycleUiPort>,
        bounds: Rect,
        requests: Vec<LifecycleInitialWindowRequest<V>>,
    ) -> Vec<LifecycleWindowId>
    where
        V: View + 'static,
    {
        let outcome = lifecycle.open_initial_window_batch(requests, |cx| {
            let roots = (0..cx.len())
                .map(|index| {
                    let window = cx
                        .window(index)
                        .expect("every initial lifecycle member has a Window identity");
                    let root = cx
                        .take_root(index)
                        .expect("every initial lifecycle member transfers one root");
                    InitialWindowUiBatchMember::new(
                        window.platform_window(),
                        bounds,
                        format!("lifecycle-ui-root-{index}"),
                        root,
                    )
                })
                .collect::<Vec<_>>();
            let (port, authorization) = cx
                .take_port_and_ui_authorization()
                .expect("one lifecycle callback issues one UI authorization");
            let published = port.ui.publish_initial_window_batch(authorization, roots);
            published.into_lifecycle_outcome(|error| port.record_authoring_error(error))
        });
        match outcome {
            LifecycleInitialWindowBatchOpenOutcome::Committed { windows } => windows,
            LifecycleInitialWindowBatchOpenOutcome::Rejected { error, .. } => {
                panic!("lifecycle UI startup rejected: {:?}", error.cause())
            }
            LifecycleInitialWindowBatchOpenOutcome::RecoveryRequired { error, .. } => {
                panic!(
                    "lifecycle UI startup required recovery: {:?}",
                    error.cause()
                )
            }
        }
    }

    fn initial_batch_setup(
        first_raw: u64,
        second_raw: u64,
    ) -> (
        Application,
        WindowUiRuntime,
        [(AppWindowId, fret_runtime::resource::ScopeId); 2],
        Rect,
    ) {
        let mut app = Application::new();
        let first_window = AppWindowId::from(KeyData::from_ffi(first_raw));
        let second_window = AppWindowId::from(KeyData::from_ffi(second_raw));
        let first_scope = app
            .create_window_scope(
                ScopeKey::from_u128(first_raw as u128),
                "initial batch first",
                None,
            )
            .unwrap();
        let second_scope = app
            .create_window_scope(
                ScopeKey::from_u128(second_raw as u128),
                "initial batch second",
                None,
            )
            .unwrap();
        app.bind_platform_window(first_window, first_scope).unwrap();
        app.bind_platform_window(second_window, second_scope)
            .unwrap();
        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(320.0), Px(180.0)),
        );
        let windows = WindowUiRuntime::attach(&mut app).unwrap();
        (
            app,
            windows,
            [(first_window, first_scope), (second_window, second_scope)],
            bounds,
        )
    }

    fn initial_batch_members(
        app: &mut Application,
        windows: [(AppWindowId, fret_runtime::resource::ScopeId); 2],
        bounds: Rect,
    ) -> Vec<InitialWindowUiBatchMember<InitialBatchView>> {
        let first = app.new_entity(InitialBatchView("first")).unwrap();
        let second = app.new_entity(InitialBatchView("second")).unwrap();
        vec![
            InitialWindowUiBatchMember::new(windows[0].0, bounds, "initial-first", first),
            InitialWindowUiBatchMember::new(windows[1].0, bounds, "initial-second", second),
        ]
    }

    #[test]
    fn initial_window_ui_batch_keeps_committed_roots_opaque_without_lifecycle_custody() {
        let (mut app, mut ui, windows, bounds) = initial_batch_setup(0x3444_7101, 0x3444_7102);
        let members = initial_batch_members(&mut app, windows, bounds);
        let outcome = ui.publish_initial_window_batch(&mut app, members);
        let accepted = match outcome {
            InitialWindowUiBatchOutcome::Accepted(accepted) => accepted,
            InitialWindowUiBatchOutcome::Rejected { error, .. } => {
                panic!("two initial Window siblings rejected: {error}")
            }
            InitialWindowUiBatchOutcome::PrecommitRecoveryRequired { error, .. } => {
                panic!("two initial Window siblings required precommit recovery: {error}")
            }
            InitialWindowUiBatchOutcome::RecoveryRequired(_) => {
                panic!("a clean initial Window UI batch unexpectedly required recovery")
            }
        };

        for (_, scope) in windows {
            let publication = app
                .window_publication_head(scope)
                .unwrap()
                .expect("every initial Window head becomes visible together");
            assert!(ui.publications.contains_key(&publication));
        }
        assert_eq!(ui.publications.len(), 2);
        drop(accepted);
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::UiPlacementWorkFailed)
        );
        ui.shutdown(&mut app, &mut LayoutPanicServices).unwrap();
    }

    #[test]
    fn initial_window_ui_batch_registers_virtual_list_receivers_after_build() {
        let (mut app, mut ui, windows, bounds) = initial_batch_setup(0x3444_7103, 0x3444_7104);
        let scroll = VirtualListScrollHandle::new();
        scroll.scroll_to_item(50, crate::scroll::ScrollStrategy::Start);
        let first = app
            .new_entity(InitialVirtualListView {
                scroll: scroll.clone(),
            })
            .unwrap();
        let second = app
            .new_entity(InitialVirtualListView {
                scroll: scroll.clone(),
            })
            .unwrap();
        let members = vec![
            InitialWindowUiBatchMember::new(windows[0].0, bounds, "initial-list-first", first),
            InitialWindowUiBatchMember::new(windows[1].0, bounds, "initial-list-second", second),
        ];
        let accepted = match ui.publish_initial_window_batch(&mut app, members) {
            InitialWindowUiBatchOutcome::Accepted(accepted) => accepted,
            InitialWindowUiBatchOutcome::Rejected { error, .. } => {
                panic!("the initial VirtualList batch rejected: {error}")
            }
            InitialWindowUiBatchOutcome::PrecommitRecoveryRequired { error, .. } => {
                panic!("the initial VirtualList batch required precommit recovery: {error}")
            }
            InitialWindowUiBatchOutcome::RecoveryRequired(_) => {
                panic!("the initial VirtualList batch unexpectedly required recovery")
            }
        };

        let mut services = LayoutPanicServices;
        for (window, _) in windows {
            ui.layout_window(&mut app, window, &mut services, bounds, 1.0)
                .unwrap();
            let product = ui
                .current_product(&app, window)
                .unwrap()
                .expect("every initial Window owns one current UI product");
            let virtual_window = product
                .candidate
                .virtual_windows
                .values()
                .next()
                .expect("every initial root owns one VirtualList placement");
            let state = product
                ._element_state
                .virtual_list_state(virtual_window.binding.element)
                .expect("every initial placement retains exact VirtualList state");
            assert_eq!(state.offset_y, Px(0.0));
            assert_eq!(state.last_scroll_command_id, None);
        }

        scroll.scroll_to_item(40, crate::scroll::ScrollStrategy::Start);
        let command_id = scroll.current_command_id();
        for (window, _) in windows {
            ui.layout_window(&mut app, window, &mut services, bounds, 1.0)
                .unwrap();
            let product = ui
                .current_product(&app, window)
                .unwrap()
                .expect("every initial Window remains current");
            let virtual_window = product
                .candidate
                .virtual_windows
                .values()
                .next()
                .expect("every initial root retains one VirtualList placement");
            let state = product
                ._element_state
                .virtual_list_state(virtual_window.binding.element)
                .expect("every registered receiver retains exact VirtualList state");
            assert_eq!(state.offset_y, Px(800.0));
            assert_eq!(state.last_scroll_command_id, Some(command_id));
        }

        drop(accepted);
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::UiPlacementWorkFailed)
        );
        ui.shutdown(&mut app, &mut LayoutPanicServices).unwrap();
    }

    #[test]
    fn initial_window_ui_batch_precommit_rejection_removes_every_sibling_and_head() {
        let (mut app, mut ui, windows, bounds) = initial_batch_setup(0x3444_7111, 0x3444_7112);
        let members = initial_batch_members(&mut app, windows, bounds);
        let escaped = members[1].root.clone();
        let outcome = ui.publish_initial_window_batch(&mut app, members);
        let roots = match outcome {
            InitialWindowUiBatchOutcome::Rejected { roots, error } => {
                assert!(matches!(
                    error,
                    AuthoringError::WindowPublication(
                        WindowPublicationError::InitialRootLeaseEscaped { .. }
                    )
                ));
                roots
            }
            InitialWindowUiBatchOutcome::Accepted(_) => {
                panic!("an escaped initial root lease must reject before visibility")
            }
            InitialWindowUiBatchOutcome::PrecommitRecoveryRequired { error, .. } => {
                panic!("an escaped initial root lease must reject cleanly: {error}")
            }
            InitialWindowUiBatchOutcome::RecoveryRequired(_) => {
                panic!("an escaped initial root lease is a clean precommit rejection")
            }
        };

        assert_eq!(roots.len(), 2);
        assert!(ui.publications.is_empty());
        for (_, scope) in windows {
            assert_eq!(app.window_publication_head(scope).unwrap(), None);
        }
        drop(escaped);
        drop(roots);
        ui.shutdown(&mut app, &mut LayoutPanicServices).unwrap();
    }

    #[test]
    fn initial_window_ui_batch_reports_precommit_cleanup_failure_without_unwinding() {
        let (mut app, mut ui, windows, bounds) = initial_batch_setup(0x3444_7113, 0x3444_7114);
        let dependency = app.new_entity(71_u32).unwrap();
        let dependency = Rc::new(RefCell::new(Some(dependency)));
        let first = app
            .new_entity(InitialBatchDependencyView {
                label: "cleanup-failure-first",
                dependency: Rc::clone(&dependency),
            })
            .unwrap();
        let second = app
            .new_entity(InitialBatchDependencyView {
                label: "cleanup-failure-second",
                dependency: Rc::clone(&dependency),
            })
            .unwrap();
        let members = vec![
            InitialWindowUiBatchMember::new(windows[0].0, bounds, "cleanup-first", first),
            InitialWindowUiBatchMember::new(windows[1].0, bounds, "cleanup-second", second),
        ];
        let injected = Rc::new(Cell::new(None));
        let injected_from_hook = Rc::clone(&injected);
        let injected_scope = windows[0].1;
        let dependency_from_hook = Rc::clone(&dependency);
        let typed_state = app.legacy_element_state_kind_id::<TypedStateDropProbe>();
        let typed_state_drops = Rc::new(Cell::new(0));
        let typed_state_drops_from_hook = Rc::clone(&typed_state_drops);
        let mut root_authoring_routes = HashMap::new();
        let mut placement_authoring_routes = HashMap::new();
        let outcome = publish_initial_window_batch_into(
            &mut ui.publications,
            &mut root_authoring_routes,
            &mut placement_authoring_routes,
            None,
            &mut app,
            ui.authority
                .as_ref()
                .expect("the test UI runtime retains its authority"),
            members,
            move |publications, _| {
                let (publication, product) = publications
                    .iter_mut()
                    .find(|(_, product)| product.window_scope == injected_scope)
                    .expect("the precommit hook observes the first unpublished UI product");
                injected_from_hook.set(Some((product.window_scope, *publication)));
                product._element_state.with_state_mut(
                    GlobalElementId(0x7113),
                    typed_state,
                    || TypedStateDropProbe {
                        drops: Rc::clone(&typed_state_drops_from_hook),
                    },
                    |_| {},
                );
                drop(dependency_from_hook.borrow_mut().take());
            },
        );
        let (injected_window, injected_publication) = injected
            .get()
            .expect("the precommit hook marks one exact UI product");

        assert!(matches!(
            outcome,
            InitialWindowUiBatchOutcome::PrecommitRecoveryRequired {
                member: None,
                error: AuthoringError::WindowPublication(
                    WindowPublicationError::PublicationRetentionFailed { publication }
                ),
            } if publication == injected_publication
        ));
        for (_, scope) in windows {
            assert_eq!(app.window_publication_head(scope).unwrap(), None);
        }
        let restart_reason = app.restart_reason();
        assert!(
            matches!(
                restart_reason,
                Some(RuntimeRestartReason::UiPublicationRetirementFailed {
                    window,
                    publication,
                }) if window == injected_window && publication == injected_publication
            ),
            "unexpected cleanup recovery reason: {restart_reason:?}; injected window={injected_window:?} publication={injected_publication:?}"
        );
        assert_eq!(typed_state_drops.get(), 1);
        assert!(root_authoring_routes.is_empty());
        assert!(placement_authoring_routes.is_empty());
        let status = ui.shutdown(&mut app, &mut LayoutPanicServices).unwrap();
        assert!(status.recovery_required());
    }

    #[test]
    fn initial_window_ui_batch_postcommit_recovery_keeps_every_sibling_product() {
        let (mut app, mut ui, windows, bounds) = initial_batch_setup(0x3444_7121, 0x3444_7122);
        let drops = Rc::new(Cell::new(0));
        let released = app
            .new_entity(PanickingReleasedEntity(Rc::clone(&drops)))
            .unwrap();
        let released_origin = app.entity_origin(released.id()).unwrap();
        let blocker = app
            .begin_frame(
                released_origin,
                "initial UI batch postcommit reaper blocker",
            )
            .unwrap();
        drop(released);
        let members = initial_batch_members(&mut app, windows, bounds);
        let mut root_authoring_routes = HashMap::new();
        let mut placement_authoring_routes = HashMap::new();
        let outcome = publish_initial_window_batch_into(
            &mut ui.publications,
            &mut root_authoring_routes,
            &mut placement_authoring_routes,
            None,
            &mut app,
            ui.authority
                .as_ref()
                .expect("the test UI runtime retains its authority"),
            members,
            move |_, _| drop(blocker),
        );
        let committed = match outcome {
            InitialWindowUiBatchOutcome::RecoveryRequired(committed) => committed,
            InitialWindowUiBatchOutcome::Rejected { error, .. } => {
                panic!("postcommit recovery crossed no heads: {error}")
            }
            InitialWindowUiBatchOutcome::PrecommitRecoveryRequired { error, .. } => {
                panic!("postcommit recovery was misclassified before commit: {error}")
            }
            InitialWindowUiBatchOutcome::Accepted(_) => {
                panic!("a postcommit restart must return recovery custody")
            }
        };

        for (_, scope) in windows {
            let publication = app
                .window_publication_head(scope)
                .unwrap()
                .expect("postcommit recovery leaves every head visible");
            assert!(ui.publications.contains_key(&publication));
        }
        assert_eq!(ui.publications.len(), 2);
        assert_eq!(root_authoring_routes.len(), 2);
        assert!(!placement_authoring_routes.is_empty());
        assert_eq!(drops.get(), 1);
        drop(committed);
        drop(root_authoring_routes);
        drop(placement_authoring_routes);
        ui.shutdown(&mut app, &mut LayoutPanicServices).unwrap();
    }

    #[test]
    fn lifecycle_ui_batch_uses_one_authority_and_retires_products_before_final_exit() {
        let prepared_targets = Rc::new(Cell::new(0));
        let released_targets = Rc::new(Cell::new(0));
        let retired_products = Rc::new(Cell::new(0));
        let port = LifecycleUiPort::new(
            Rc::clone(&prepared_targets),
            Rc::clone(&released_targets),
            Rc::clone(&retired_products),
        );
        let mut lifecycle = ApplicationLifecycleBootstrap::new(port)
            .attach_ui()
            .unwrap_or_else(|_| panic!("the lifecycle must acquire its sole UI authority"));
        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(320.0), Px(180.0)),
        );

        let windows = open_lifecycle_ui_batch(&mut lifecycle, bounds);
        assert_eq!(windows.len(), 2);
        assert_eq!(prepared_targets.get(), 2);
        assert_eq!(released_targets.get(), 0);
        assert_eq!(retired_products.get(), 0);

        assert!(matches!(
            lifecycle.close_window(windows[0]),
            LifecycleWindowCloseOutcome::Closed { window } if window == windows[0]
        ));
        assert_eq!(released_targets.get(), 1);
        assert_eq!(retired_products.get(), 1);

        let mut exit = lifecycle.begin_final_exit();
        assert!(matches!(exit.poll(), LifecycleFinalExitOutcome::Exited));
        assert_eq!(released_targets.get(), 2);
        assert_eq!(retired_products.get(), 2);
    }

    #[test]
    fn lifecycle_complete_root_placement_republishes_without_outer_root_authoring() {
        let prepared_targets = Rc::new(Cell::new(0));
        let released_targets = Rc::new(Cell::new(0));
        let retired_products = Rc::new(Cell::new(0));
        let suspended_outer_routes = Rc::new(Cell::new(0));
        let renders = Rc::new(Cell::new(0));
        let activations = Rc::new(Cell::new(0));
        let port = LifecycleUiPort::new(
            Rc::clone(&prepared_targets),
            Rc::clone(&released_targets),
            Rc::clone(&retired_products),
        )
        .suspend_outer_root_route_during_republish(Rc::clone(&suspended_outer_routes));
        let mut lifecycle = ApplicationLifecycleBootstrap::new(port)
            .attach_ui()
            .unwrap_or_else(|_| panic!("the lifecycle must acquire its sole UI authority"));
        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(320.0), Px(180.0)),
        );
        let windows = open_lifecycle_ui_batch_with_requests(
            &mut lifecycle,
            bounds,
            vec![LifecycleInitialWindowRequest::new(
                lifecycle_ui_request(0x3444_7405),
                LifecyclePlacementRepublishView {
                    renders: Rc::clone(&renders),
                    activations: Rc::clone(&activations),
                    revision: 0,
                },
            )],
        );
        let window = windows[0];
        assert_eq!(renders.get(), 1);

        for (pointer, expected) in [(PointerId(1), 1), (PointerId(2), 2)] {
            let frame_sequence = expected as u64;
            let (source_publication, source_records) = lifecycle
                .with_window_target(window, |port, _| {
                    let current = port
                        .ui
                        .publications
                        .values()
                        .find(|product| product.platform_window == window.platform_window())
                        .expect("the admitted Window retains its current product");
                    let source = (current.id, current.candidate.frame.instances.len() as u64);
                    port.ui.begin_frame_measurements(
                        window.platform_window(),
                        frame_sequence,
                        true,
                    );
                    source
                })
                .unwrap();
            let position = Point::new(Px(24.0), Px(24.0));
            assert_eq!(
                lifecycle.dispatch_window_event(
                    window,
                    &Event::Pointer(PointerEvent::Down {
                        pointer_id: pointer,
                        position,
                        button: MouseButton::Left,
                        modifiers: Default::default(),
                        click_count: 1,
                        pointer_type: PointerType::Mouse,
                    }),
                ),
                LifecycleWindowEventOutcome::Dispatched
            );
            assert_eq!(
                lifecycle.dispatch_window_event(
                    window,
                    &Event::Pointer(PointerEvent::Up {
                        pointer_id: pointer,
                        position,
                        button: MouseButton::Left,
                        modifiers: Default::default(),
                        is_click: true,
                        click_count: 1,
                        pointer_type: PointerType::Mouse,
                    }),
                ),
                LifecycleWindowEventOutcome::Dispatched
            );
            assert_eq!(activations.get(), expected);
            assert_eq!(
                lifecycle.republish_invalidated_windows(),
                LifecycleWindowFrameOutcome::Published { windows: 1 }
            );
            assert_eq!(renders.get(), expected + 1);
            assert_eq!(suspended_outer_routes.get(), expected);
            let (costs, current_publication) = lifecycle
                .with_window_target(window, |port, _| {
                    let current = port
                        .ui
                        .publications
                        .values()
                        .find(|product| product.platform_window == window.platform_window())
                        .expect("a committed complete placement has one current UI product");
                    (
                        port.ui
                            .frame_measurements(window.platform_window(), frame_sequence)
                            .expect("the exact complete-placement frame retains its sample"),
                        current.id,
                    )
                })
                .unwrap();
            assert!(source_records > 0);
            assert_eq!(costs.construction.frame_record_writes, source_records);
            assert_eq!(costs.construction.frame_record_replacements, 0);
            assert_eq!(costs.construction.preserved_record_clones, 0);
            assert_eq!(costs.construction.shell_probe_kind_clones, 0);
            assert_eq!(costs.construction.shell_lower_kind_clones, 0);
            assert_eq!(costs.full_rebuild_lower_mount.calls, 0);
            assert_eq!(costs.full_rebuild_frame_elements, 0);
            assert_eq!(
                costs.storage.current_before.unwrap().publication,
                source_publication
            );
            assert_eq!(
                costs.storage.retired_before_destroy.unwrap().publication,
                source_publication
            );
            let committed = costs.storage.current_at_commit.unwrap();
            assert_eq!(committed.publication, current_publication);
            assert_ne!(committed.publication, source_publication);
            assert_eq!(costs.storage.candidate_before_commit.unwrap(), committed);
            assert_eq!(committed.frame.records.records, source_records);
            assert_eq!(costs.storage.retirements_completed, 1);
            assert_eq!(costs.storage.pending_or_failed_retirements, 0);
        }
        assert_eq!(
            lifecycle.republish_invalidated_windows(),
            LifecycleWindowFrameOutcome::Idle
        );

        let mut exit = lifecycle.begin_final_exit();
        assert!(matches!(exit.poll(), LifecycleFinalExitOutcome::Exited));
        assert_eq!(prepared_targets.get(), 1);
        assert_eq!(released_targets.get(), 1);
        assert_eq!(retired_products.get(), 1);
    }

    #[test]
    fn lifecycle_nested_placement_republishes_only_the_source_and_preserves_sibling_products() {
        let prepared_targets = Rc::new(Cell::new(0));
        let released_targets = Rc::new(Cell::new(0));
        let retired_products = Rc::new(Cell::new(0));
        let root_renders = Rc::new(Cell::new(0));
        let source_renders = Rc::new(Cell::new(0));
        let handler_renders = Rc::new(Cell::new(0));
        let handler_activations = Rc::new(Cell::new(0));
        let list_renders = Rc::new(Cell::new(0));
        let source_failure = Rc::new(Cell::new(false));
        let source = Rc::new(RefCell::new(None));
        let handler = Rc::new(RefCell::new(None));
        let list = Rc::new(RefCell::new(None));
        let virtual_observations = Rc::new(RefCell::new(Vec::new()));
        let port = LifecycleUiPort::new(
            Rc::clone(&prepared_targets),
            Rc::clone(&released_targets),
            Rc::clone(&retired_products),
        )
        .with_nested_source_control(Rc::clone(&source))
        .with_nested_virtual_observations(Rc::clone(&virtual_observations));
        let mut lifecycle = ApplicationLifecycleBootstrap::new(port)
            .attach_ui()
            .unwrap_or_else(|_| panic!("the lifecycle must acquire its sole UI authority"));
        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(320.0), Px(180.0)),
        );
        let windows = open_lifecycle_ui_batch_with_requests(
            &mut lifecycle,
            bounds,
            vec![LifecycleInitialWindowRequest::new(
                lifecycle_ui_request(0x3444_7406),
                LifecycleNestedPlacementRoot {
                    renders: Rc::clone(&root_renders),
                    source_renders: Rc::clone(&source_renders),
                    handler_renders: Rc::clone(&handler_renders),
                    handler_activations: Rc::clone(&handler_activations),
                    list_renders: Rc::clone(&list_renders),
                    source_failure: Rc::clone(&source_failure),
                    source: Rc::clone(&source),
                    handler,
                    list,
                },
            )],
        );
        let window = windows[0];

        assert!(source.borrow().is_some());
        assert_eq!(root_renders.get(), 1);
        assert_eq!(source_renders.get(), 1);
        assert_eq!(handler_renders.get(), 1);
        assert_eq!(list_renders.get(), 1);

        for expected_source_renders in [2, 3] {
            assert_eq!(
                lifecycle.dispatch_window_event(window, &Event::WindowFocusChanged(true)),
                LifecycleWindowEventOutcome::Dispatched
            );
            assert_eq!(
                lifecycle.republish_invalidated_windows(),
                LifecycleWindowFrameOutcome::Published { windows: 1 }
            );
            assert_eq!(root_renders.get(), 1);
            assert_eq!(source_renders.get(), expected_source_renders);
            assert_eq!(handler_renders.get(), 1);
            assert_eq!(list_renders.get(), 1);
        }
        assert_eq!(
            lifecycle.republish_invalidated_windows(),
            LifecycleWindowFrameOutcome::Idle
        );
        for expected in [1, 2] {
            assert_eq!(
                lifecycle.dispatch_window_event(window, &Event::WindowFocusChanged(false)),
                LifecycleWindowEventOutcome::Dispatched
            );
            assert_eq!(handler_activations.get(), expected);
        }

        let observations = virtual_observations.borrow();
        assert_eq!(observations.len(), 3);
        let expected = &observations[0];
        for observation in observations.iter().skip(1) {
            assert_ne!(
                observation.binding.publication,
                expected.binding.publication
            );
            assert_eq!(observation.binding.element, expected.binding.element);
            assert_eq!(observation.binding.placement, expected.binding.placement);
            assert_eq!(observation.items_revision, expected.items_revision);
            assert_eq!(observation.item_count, expected.item_count);
            assert_eq!(observation.keys, expected.keys);
            assert_eq!(observation.keep_alive_budget, expected.keep_alive_budget);
            assert_eq!(observation.pinned_indices, expected.pinned_indices);
            assert_eq!(observation.geometry, expected.geometry);
            assert_eq!(observation.active, expected.active);
        }
        drop(observations);

        let mut exit = lifecycle.begin_final_exit();
        assert!(matches!(exit.poll(), LifecycleFinalExitOutcome::Exited));
        assert_eq!(prepared_targets.get(), 1);
        assert_eq!(released_targets.get(), 1);
        assert_eq!(retired_products.get(), 1);
    }

    #[test]
    fn lifecycle_nested_placement_rejection_preserves_the_head_and_exact_retry() {
        let prepared_targets = Rc::new(Cell::new(0));
        let released_targets = Rc::new(Cell::new(0));
        let retired_products = Rc::new(Cell::new(0));
        let root_renders = Rc::new(Cell::new(0));
        let source_renders = Rc::new(Cell::new(0));
        let handler_renders = Rc::new(Cell::new(0));
        let handler_activations = Rc::new(Cell::new(0));
        let list_renders = Rc::new(Cell::new(0));
        let source_failure = Rc::new(Cell::new(false));
        let source = Rc::new(RefCell::new(None));
        let port = LifecycleUiPort::new(
            Rc::clone(&prepared_targets),
            Rc::clone(&released_targets),
            Rc::clone(&retired_products),
        )
        .with_nested_source_control(Rc::clone(&source));
        let mut lifecycle = ApplicationLifecycleBootstrap::new(port)
            .attach_ui()
            .unwrap_or_else(|_| panic!("the lifecycle must acquire its sole UI authority"));
        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(320.0), Px(180.0)),
        );
        let windows = open_lifecycle_ui_batch_with_requests(
            &mut lifecycle,
            bounds,
            vec![LifecycleInitialWindowRequest::new(
                lifecycle_ui_request(0x3444_7407),
                LifecycleNestedPlacementRoot {
                    renders: Rc::clone(&root_renders),
                    source_renders: Rc::clone(&source_renders),
                    handler_renders: Rc::clone(&handler_renders),
                    handler_activations: Rc::clone(&handler_activations),
                    list_renders: Rc::clone(&list_renders),
                    source_failure: Rc::clone(&source_failure),
                    source: Rc::clone(&source),
                    handler: Rc::new(RefCell::new(None)),
                    list: Rc::new(RefCell::new(None)),
                },
            )],
        );
        let window = windows[0];

        source_failure.set(true);
        lifecycle
            .with_window_target(window, |port, _| {
                port.ui
                    .begin_frame_measurements(window.platform_window(), 17, true);
            })
            .unwrap();
        assert_eq!(
            lifecycle.dispatch_window_event(window, &Event::WindowFocusChanged(true)),
            LifecycleWindowEventOutcome::Dispatched
        );
        assert_eq!(
            lifecycle.republish_invalidated_windows(),
            LifecycleWindowFrameOutcome::Rejected {
                window,
                published: 0,
            }
        );
        assert_eq!(root_renders.get(), 1);
        assert_eq!(source_renders.get(), 2);
        assert_eq!(handler_renders.get(), 1);
        assert_eq!(list_renders.get(), 1);

        let failed_costs = lifecycle
            .with_window_target(window, |port, _| {
                port.ui.frame_measurements(window.platform_window(), 17)
            })
            .unwrap()
            .unwrap();
        assert_eq!(failed_costs.publication.calls, 1);
        assert_eq!(failed_costs.publication.failures, 1);
        assert!(failed_costs.construction.preserved_record_clones > 0);
        assert_eq!(failed_costs.construction.frame_record_writes, 0);
        let source_publication = failed_costs.storage.current_before.unwrap().publication;
        assert!(failed_costs.storage.candidate_before_commit.is_none());
        assert!(failed_costs.storage.current_at_commit.is_none());
        assert!(failed_costs.storage.retired_before_destroy.is_none());
        assert_eq!(failed_costs.storage.retirements_completed, 0);
        assert_eq!(failed_costs.storage.pending_or_failed_retirements, 0);
        assert_eq!(
            failed_costs.store_after_publication.unwrap().publications,
            1
        );

        source_failure.set(false);
        assert_eq!(
            lifecycle.republish_invalidated_windows(),
            LifecycleWindowFrameOutcome::Published { windows: 1 }
        );
        assert_eq!(root_renders.get(), 1);
        assert_eq!(source_renders.get(), 3);
        assert_eq!(handler_renders.get(), 1);
        assert_eq!(list_renders.get(), 1);
        assert_eq!(
            lifecycle.dispatch_window_event(window, &Event::WindowFocusChanged(false)),
            LifecycleWindowEventOutcome::Dispatched
        );
        assert_eq!(handler_activations.get(), 1);
        let retry_costs = lifecycle
            .with_window_target(window, |port, _| {
                port.ui.frame_measurements(window.platform_window(), 17)
            })
            .unwrap()
            .unwrap();
        assert_eq!(retry_costs.publication.calls, 2);
        assert_eq!(retry_costs.publication.failures, 1);
        assert!(
            retry_costs.construction.preserved_record_clones
                > failed_costs.construction.preserved_record_clones
        );
        assert!(retry_costs.construction.frame_record_writes > 0);
        assert_eq!(
            retry_costs.storage.current_before.unwrap().publication,
            source_publication
        );
        assert_eq!(
            retry_costs
                .storage
                .retired_before_destroy
                .unwrap()
                .publication,
            source_publication
        );
        let committed = retry_costs.storage.current_at_commit.unwrap();
        assert_ne!(committed.publication, source_publication);
        assert_eq!(
            retry_costs.storage.candidate_before_commit.unwrap(),
            committed
        );
        assert_eq!(retry_costs.storage.retirements_completed, 1);
        assert_eq!(retry_costs.storage.pending_or_failed_retirements, 0);
        assert_eq!(retry_costs.store_after_publication.unwrap().publications, 1);
        lifecycle
            .with_window_target(window, |port, _| {
                port.ui
                    .begin_frame_measurements(window.platform_window(), 18, false);
                assert!(
                    port.ui
                        .frame_measurements(window.platform_window(), 17)
                        .is_none()
                );
                assert!(
                    port.ui
                        .frame_measurements(window.platform_window(), 18)
                        .is_none()
                );
            })
            .unwrap();

        let mut exit = lifecycle.begin_final_exit();
        assert!(matches!(exit.poll(), LifecycleFinalExitOutcome::Exited));
        assert_eq!(prepared_targets.get(), 1);
        assert_eq!(released_targets.get(), 1);
        assert_eq!(retired_products.get(), 1);
    }

    #[test]
    fn lifecycle_nested_overlay_falls_back_before_placement_patch_authoring() {
        let prepared_targets = Rc::new(Cell::new(0));
        let released_targets = Rc::new(Cell::new(0));
        let retired_products = Rc::new(Cell::new(0));
        let root_renders = Rc::new(Cell::new(0));
        let source_renders = Rc::new(Cell::new(0));
        let handler_renders = Rc::new(Cell::new(0));
        let handler_activations = Rc::new(Cell::new(0));
        let list_renders = Rc::new(Cell::new(0));
        let source_failure = Rc::new(Cell::new(false));
        let source = Rc::new(RefCell::new(None));
        let port = LifecycleUiPort::new(
            Rc::clone(&prepared_targets),
            Rc::clone(&released_targets),
            Rc::clone(&retired_products),
        )
        .with_nested_source_control(Rc::clone(&source));
        let mut lifecycle = ApplicationLifecycleBootstrap::new(port)
            .attach_ui()
            .unwrap_or_else(|_| panic!("the lifecycle must acquire its sole UI authority"));
        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(320.0), Px(180.0)),
        );
        let windows = open_lifecycle_ui_batch_with_requests(
            &mut lifecycle,
            bounds,
            vec![LifecycleInitialWindowRequest::new(
                lifecycle_ui_request(0x3444_7408),
                LifecycleNestedPlacementOverlayRoot {
                    renders: Rc::clone(&root_renders),
                    source_renders: Rc::clone(&source_renders),
                    handler_renders: Rc::clone(&handler_renders),
                    handler_activations,
                    list_renders: Rc::clone(&list_renders),
                    source_failure,
                    source: Rc::clone(&source),
                    handler: Rc::new(RefCell::new(None)),
                    list: Rc::new(RefCell::new(None)),
                },
            )],
        );
        let window = windows[0];
        assert!(source.borrow().is_some());
        assert_eq!(root_renders.get(), 1);
        assert_eq!(source_renders.get(), 1);
        assert_eq!(handler_renders.get(), 1);
        assert_eq!(list_renders.get(), 1);

        assert_eq!(
            lifecycle.dispatch_window_event(window, &Event::WindowFocusChanged(true)),
            LifecycleWindowEventOutcome::Dispatched
        );
        assert_eq!(
            lifecycle.republish_invalidated_windows(),
            LifecycleWindowFrameOutcome::Published { windows: 1 }
        );
        assert_eq!(root_renders.get(), 2);
        assert_eq!(source_renders.get(), 2);
        assert_eq!(handler_renders.get(), 2);
        assert_eq!(list_renders.get(), 2);

        let mut exit = lifecycle.begin_final_exit();
        assert!(matches!(exit.poll(), LifecycleFinalExitOutcome::Exited));
        assert_eq!(prepared_targets.get(), 1);
        assert_eq!(released_targets.get(), 1);
        assert_eq!(retired_products.get(), 1);
    }

    #[test]
    fn lifecycle_initial_window_ui_static_batch_commits_three_view_types_in_one_batch() {
        let prepared_targets = Rc::new(Cell::new(0));
        let released_targets = Rc::new(Cell::new(0));
        let retired_products = Rc::new(Cell::new(0));
        let first_renders = Rc::new(Cell::new(0));
        let second_renders = Rc::new(Cell::new(0));
        let third_renders = Rc::new(Cell::new(0));
        let port = LifecycleUiPort::new(
            Rc::clone(&prepared_targets),
            Rc::clone(&released_targets),
            Rc::clone(&retired_products),
        );
        let mut lifecycle = ApplicationLifecycleBootstrap::new(port)
            .attach_ui()
            .unwrap_or_else(|_| panic!("the lifecycle must acquire its sole UI authority"));
        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(320.0), Px(180.0)),
        );

        type StaticBatch = (
            LifecycleInitialWindowRequest<InitialPairFirstView>,
            (
                LifecycleInitialWindowRequest<InitialPairSecondView>,
                LifecycleInitialWindowRequest<InitialStaticThirdView>,
            ),
        );
        let outcome = lifecycle.open_initial_window_static_batch(
            (
                LifecycleInitialWindowRequest::new(
                    lifecycle_ui_request(0x3444_7301),
                    InitialPairFirstView {
                        label: "heterogeneous-first",
                        renders: Rc::clone(&first_renders),
                    },
                ),
                (
                    LifecycleInitialWindowRequest::new(
                        lifecycle_ui_request(0x3444_7302),
                        InitialPairSecondView {
                            label: "heterogeneous-second",
                            renders: Rc::clone(&second_renders),
                            fail: false,
                        },
                    ),
                    LifecycleInitialWindowRequest::new(
                        lifecycle_ui_request(0x3444_7303),
                        InitialStaticThirdView {
                            label: "heterogeneous-third",
                            renders: Rc::clone(&third_renders),
                            fail: false,
                        },
                    ),
                ),
            ),
            |cx| {
                let first_window = cx.window(0).expect("the first Window is staged");
                let second_window = cx.window(1).expect("the second Window is staged");
                let third_window = cx.window(2).expect("the third Window is staged");
                let (first_root, (second_root, third_root)) = cx
                    .take_static_roots::<StaticBatch>()
                    .expect("the static family returns every exact typed root once");
                let (port, authorization) = cx
                    .take_port_and_ui_authorization()
                    .expect("one static callback issues one UI authorization");
                let mut published = port.ui.publish_initial_window_static_batch(
                    authorization,
                    (
                        InitialWindowUiBatchMember::new(
                            first_window.platform_window(),
                            bounds,
                            "heterogeneous-first-root",
                            first_root,
                        ),
                        (
                            InitialWindowUiBatchMember::new(
                                second_window.platform_window(),
                                bounds,
                                "heterogeneous-second-root",
                                second_root,
                            ),
                            InitialWindowUiBatchMember::new(
                                third_window.platform_window(),
                                bounds,
                                "heterogeneous-third-root",
                                third_root,
                            ),
                        ),
                    ),
                    true,
                );
                assert_eq!(
                    published.take_published_test_ids(),
                    Some(vec![
                        (first_window.platform_window(), Vec::new()),
                        (second_window.platform_window(), Vec::new()),
                        (third_window.platform_window(), Vec::new()),
                    ])
                );
                published.into_lifecycle_outcome(|error| port.record_authoring_error(error))
            },
        );
        let windows = match outcome {
            LifecycleInitialWindowStaticOpenOutcome::Committed { windows } => windows,
            LifecycleInitialWindowStaticOpenOutcome::Rejected { error, .. } => {
                panic!("the heterogeneous batch was rejected: {:?}", error.cause())
            }
            LifecycleInitialWindowStaticOpenOutcome::RecoveryRequired { error, .. } => {
                panic!(
                    "the heterogeneous batch required recovery: {:?}",
                    error.cause()
                )
            }
        };

        assert_eq!(windows.len(), 3);
        assert_eq!(
            windows[0].platform_window(),
            AppWindowId::from(KeyData::from_ffi(0x3444_7301))
        );
        assert_eq!(
            windows[1].platform_window(),
            AppWindowId::from(KeyData::from_ffi(0x3444_7302))
        );
        assert_eq!(
            windows[2].platform_window(),
            AppWindowId::from(KeyData::from_ffi(0x3444_7303))
        );
        assert_eq!(first_renders.get(), 1);
        assert_eq!(second_renders.get(), 1);
        assert_eq!(third_renders.get(), 1);
        assert_eq!(prepared_targets.get(), 3);
        assert_eq!(released_targets.get(), 0);
        assert_eq!(retired_products.get(), 0);

        let mut exit = lifecycle.begin_final_exit();
        assert!(matches!(exit.poll(), LifecycleFinalExitOutcome::Exited));
        assert_eq!(released_targets.get(), 3);
        assert_eq!(retired_products.get(), 3);
    }

    #[test]
    fn lifecycle_initial_window_ui_static_batch_rejects_foreign_member_coordinates_cleanly() {
        let prepared_targets = Rc::new(Cell::new(0));
        let released_targets = Rc::new(Cell::new(0));
        let retired_products = Rc::new(Cell::new(0));
        let first_renders = Rc::new(Cell::new(0));
        let second_renders = Rc::new(Cell::new(0));
        let port = LifecycleUiPort::new(
            Rc::clone(&prepared_targets),
            Rc::clone(&released_targets),
            Rc::clone(&retired_products),
        );
        let mut lifecycle = ApplicationLifecycleBootstrap::new(port)
            .attach_ui()
            .unwrap_or_else(|_| panic!("the lifecycle must acquire its sole UI authority"));
        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(320.0), Px(180.0)),
        );

        type StaticBatch = (
            LifecycleInitialWindowRequest<InitialPairFirstView>,
            LifecycleInitialWindowRequest<InitialPairSecondView>,
        );
        let outcome = lifecycle.open_initial_window_static_batch(
            (
                LifecycleInitialWindowRequest::new(
                    lifecycle_ui_request(0x3444_7304),
                    InitialPairFirstView {
                        label: "mismatch-first",
                        renders: Rc::clone(&first_renders),
                    },
                ),
                LifecycleInitialWindowRequest::new(
                    lifecycle_ui_request(0x3444_7305),
                    InitialPairSecondView {
                        label: "mismatch-second",
                        renders: Rc::clone(&second_renders),
                        fail: false,
                    },
                ),
            ),
            |cx| {
                let first_window = cx.window(0).expect("the first Window is staged");
                let second_window = cx.window(1).expect("the second Window is staged");
                let (first_root, second_root) = cx
                    .take_static_roots::<StaticBatch>()
                    .expect("the static family returns both exact typed roots once");
                let (port, authorization) = cx
                    .take_port_and_ui_authorization()
                    .expect("one static callback issues one UI authorization");
                let mut published = port.ui.publish_initial_window_static_batch(
                    authorization,
                    (
                        InitialWindowUiBatchMember::new(
                            second_window.platform_window(),
                            bounds,
                            "mismatch-first-root",
                            first_root,
                        ),
                        InitialWindowUiBatchMember::new(
                            first_window.platform_window(),
                            bounds,
                            "mismatch-second-root",
                            second_root,
                        ),
                    ),
                    true,
                );
                assert!(published.take_published_test_ids().is_none());
                published.into_lifecycle_outcome(|error| port.record_authoring_error(error))
            },
        );
        let (first, second, error) = match outcome {
            LifecycleInitialWindowStaticOpenOutcome::Rejected { values, error } => {
                (values.0, values.1, error)
            }
            LifecycleInitialWindowStaticOpenOutcome::Committed { .. } => {
                panic!("foreign static member coordinates must not commit")
            }
            LifecycleInitialWindowStaticOpenOutcome::RecoveryRequired { error, .. } => {
                panic!(
                    "a precommit coordinate mismatch must reject cleanly: {:?}",
                    error.cause()
                )
            }
        };

        assert_eq!(first.label, "mismatch-first");
        assert_eq!(second.label, "mismatch-second");
        assert!(matches!(
            error.cause(),
            LifecycleWindowOpenError::Publication(_)
        ));
        assert_eq!(first_renders.get(), 0);
        assert_eq!(second_renders.get(), 0);
        assert_eq!(prepared_targets.get(), 2);
        assert_eq!(released_targets.get(), 2);
        assert_eq!(retired_products.get(), 0);

        let mut exit = lifecycle.begin_final_exit();
        assert!(matches!(exit.poll(), LifecycleFinalExitOutcome::Exited));
    }

    #[test]
    fn lifecycle_initial_window_ui_static_batch_postcommit_store_loss_retains_all_records() {
        let prepared_targets = Rc::new(Cell::new(0));
        let released_targets = Rc::new(Cell::new(0));
        let retired_products = Rc::new(Cell::new(0));
        let first_renders = Rc::new(Cell::new(0));
        let second_renders = Rc::new(Cell::new(0));
        let port = LifecycleUiPort::new(
            Rc::clone(&prepared_targets),
            Rc::clone(&released_targets),
            Rc::clone(&retired_products),
        );
        let mut lifecycle = ApplicationLifecycleBootstrap::new(port)
            .attach_ui()
            .unwrap_or_else(|_| panic!("the lifecycle must acquire its sole UI authority"));
        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(320.0), Px(180.0)),
        );
        let observation = Rc::new(RefCell::new(None));
        let observed = Rc::clone(&observation);

        type StaticBatch = (
            LifecycleInitialWindowRequest<InitialPairFirstView>,
            LifecycleInitialWindowRequest<InitialPairSecondView>,
        );
        let outcome = lifecycle.open_initial_window_static_batch(
            (
                LifecycleInitialWindowRequest::new(
                    lifecycle_ui_request(0x3444_7306),
                    InitialPairFirstView {
                        label: "recovery-first",
                        renders: Rc::clone(&first_renders),
                    },
                ),
                LifecycleInitialWindowRequest::new(
                    lifecycle_ui_request(0x3444_7307),
                    InitialPairSecondView {
                        label: "recovery-second",
                        renders: Rc::clone(&second_renders),
                        fail: false,
                    },
                ),
            ),
            |cx| {
                let first_window = cx.window(0).expect("the first Window is staged");
                let second_window = cx.window(1).expect("the second Window is staged");
                let (first_root, second_root) = cx
                    .take_static_roots::<StaticBatch>()
                    .expect("the static family returns both exact typed roots once");
                let (port, authorization) = cx
                    .take_port_and_ui_authorization()
                    .expect("one static callback issues one UI authorization");
                let mut published = port.ui.publish_initial_window_static_batch(
                    authorization,
                    (
                        InitialWindowUiBatchMember::new(
                            first_window.platform_window(),
                            bounds,
                            "recovery-first-root",
                            first_root,
                        ),
                        InitialWindowUiBatchMember::new(
                            second_window.platform_window(),
                            bounds,
                            "recovery-second-root",
                            second_root,
                        ),
                    ),
                    true,
                );
                assert_eq!(
                    published.take_published_test_ids(),
                    Some(vec![
                        (first_window.platform_window(), Vec::new()),
                        (second_window.platform_window(), Vec::new()),
                    ])
                );
                observed.borrow_mut().replace(
                    port.ui
                        .recovery_reporters
                        .first()
                        .expect("the first static sibling retains an exact recovery reporter")
                        .0,
                );
                drop(std::mem::take(&mut port.ui));
                published.into_lifecycle_outcome(|error| port.record_authoring_error(error))
            },
        );

        let error = match outcome {
            LifecycleInitialWindowStaticOpenOutcome::RecoveryRequired {
                windows,
                values: (None, None),
                error,
            } if windows.len() == 2 => error,
            _ => panic!("postcommit store loss must retain both lifecycle records"),
        };
        let first_publication = observation
            .borrow_mut()
            .take()
            .expect("the static callback observes exact store-loss recovery");
        assert_eq!(error.member(), Some(0));
        assert!(matches!(
            error.cause(),
            LifecycleWindowOpenError::Window(
                WindowPublicationError::SubscriptionSourceAccounting { publication }
            ) if *publication == first_publication
        ));
        assert_eq!(first_renders.get(), 1);
        assert_eq!(second_renders.get(), 1);
        assert_eq!(prepared_targets.get(), 2);
        assert_eq!(released_targets.get(), 0);
        assert_eq!(retired_products.get(), 0);
        std::mem::forget(lifecycle);
    }

    #[test]
    fn lifecycle_initial_window_ui_static_batch_third_lowering_failure_returns_every_typed_value() {
        let prepared_targets = Rc::new(Cell::new(0));
        let released_targets = Rc::new(Cell::new(0));
        let retired_products = Rc::new(Cell::new(0));
        let first_renders = Rc::new(Cell::new(0));
        let second_renders = Rc::new(Cell::new(0));
        let third_renders = Rc::new(Cell::new(0));
        let port = LifecycleUiPort::new(
            Rc::clone(&prepared_targets),
            Rc::clone(&released_targets),
            Rc::clone(&retired_products),
        );
        let mut lifecycle = ApplicationLifecycleBootstrap::new(port)
            .attach_ui()
            .unwrap_or_else(|_| panic!("the lifecycle must acquire its sole UI authority"));
        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(320.0), Px(180.0)),
        );

        type StaticBatch = (
            LifecycleInitialWindowRequest<InitialPairFirstView>,
            (
                LifecycleInitialWindowRequest<InitialPairSecondView>,
                LifecycleInitialWindowRequest<InitialStaticThirdView>,
            ),
        );
        let outcome = lifecycle.open_initial_window_static_batch(
            (
                LifecycleInitialWindowRequest::new(
                    lifecycle_ui_request(0x3444_7311),
                    InitialPairFirstView {
                        label: "rollback-first",
                        renders: Rc::clone(&first_renders),
                    },
                ),
                (
                    LifecycleInitialWindowRequest::new(
                        lifecycle_ui_request(0x3444_7312),
                        InitialPairSecondView {
                            label: "rollback-second",
                            renders: Rc::clone(&second_renders),
                            fail: false,
                        },
                    ),
                    LifecycleInitialWindowRequest::new(
                        lifecycle_ui_request(0x3444_7313),
                        InitialStaticThirdView {
                            label: "rollback-third",
                            renders: Rc::clone(&third_renders),
                            fail: true,
                        },
                    ),
                ),
            ),
            |cx| {
                let first_window = cx.window(0).expect("the first Window is staged");
                let second_window = cx.window(1).expect("the second Window is staged");
                let third_window = cx.window(2).expect("the third Window is staged");
                let (first_root, (second_root, third_root)) = cx
                    .take_static_roots::<StaticBatch>()
                    .expect("the static family returns every exact typed root once");
                let (port, authorization) = cx
                    .take_port_and_ui_authorization()
                    .expect("one static callback issues one UI authorization");
                let mut published = port.ui.publish_initial_window_static_batch(
                    authorization,
                    (
                        InitialWindowUiBatchMember::new(
                            first_window.platform_window(),
                            bounds,
                            "rollback-first-root",
                            first_root,
                        ),
                        (
                            InitialWindowUiBatchMember::new(
                                second_window.platform_window(),
                                bounds,
                                "rollback-second-root",
                                second_root,
                            ),
                            InitialWindowUiBatchMember::new(
                                third_window.platform_window(),
                                bounds,
                                "rollback-third-root",
                                third_root,
                            ),
                        ),
                    ),
                    true,
                );
                assert!(published.take_published_test_ids().is_none());
                published.into_lifecycle_outcome(|error| {
                    assert!(matches!(
                        &error,
                        AuthoringError::MissingElementOutput { element }
                            if *element == GlobalElementId(0x3444_73f4)
                    ));
                    port.record_authoring_error(error)
                })
            },
        );
        let (first, (second, third)) = match outcome {
            LifecycleInitialWindowStaticOpenOutcome::Rejected { values, .. } => values,
            LifecycleInitialWindowStaticOpenOutcome::Committed { .. } => {
                panic!("the failing third root must reject the whole static batch")
            }
            LifecycleInitialWindowStaticOpenOutcome::RecoveryRequired { error, .. } => {
                panic!(
                    "the clean third-root failure unexpectedly required recovery: {:?}",
                    error.cause()
                )
            }
        };

        assert_eq!(first.label, "rollback-first");
        assert_eq!(second.label, "rollback-second");
        assert!(!second.fail);
        assert_eq!(third.label, "rollback-third");
        assert!(third.fail);
        assert_eq!(first_renders.get(), 1);
        assert_eq!(second_renders.get(), 1);
        assert_eq!(third_renders.get(), 1);
        assert_eq!(prepared_targets.get(), 3);
        assert_eq!(released_targets.get(), 3);
        assert_eq!(retired_products.get(), 0);

        let mut exit = lifecycle.begin_final_exit();
        assert!(matches!(exit.poll(), LifecycleFinalExitOutcome::Exited));
    }

    #[test]
    fn lifecycle_initial_window_ui_static_batch_observation_unwind_retains_committed_custody() {
        for after_lifecycle_conversion in [false, true] {
            let prepared_targets = Rc::new(Cell::new(0));
            let released_targets = Rc::new(Cell::new(0));
            let retired_products = Rc::new(Cell::new(0));
            let drops = Rc::new(Cell::new(0));
            let reached_observation_boundary = Rc::new(Cell::new(false));
            let port = LifecycleUiPort::new(
                Rc::clone(&prepared_targets),
                Rc::clone(&released_targets),
                Rc::clone(&retired_products),
            );
            let mut lifecycle = ApplicationLifecycleBootstrap::new(port)
                .attach_ui()
                .unwrap_or_else(|_| panic!("the lifecycle must acquire its sole UI authority"));
            let bounds = Rect::new(
                Point::new(Px(0.0), Px(0.0)),
                Size::new(Px(320.0), Px(180.0)),
            );

            type StaticBatch = (
                LifecycleInitialWindowRequest<InitialPairFirstDropProbeView>,
                LifecycleInitialWindowRequest<InitialBatchRootDropProbe>,
            );
            let outcome = lifecycle.open_initial_window_static_batch(
                (
                    LifecycleInitialWindowRequest::new(
                        lifecycle_ui_request(0x3444_7331),
                        InitialPairFirstDropProbeView {
                            drops: Rc::clone(&drops),
                        },
                    ),
                    LifecycleInitialWindowRequest::new(
                        lifecycle_ui_request(0x3444_7332),
                        InitialBatchRootDropProbe {
                            drops: Rc::clone(&drops),
                        },
                    ),
                ),
                |cx| {
                    let first_window = cx.window(0).expect("the first Window is staged");
                    let second_window = cx.window(1).expect("the second Window is staged");
                    let (first_root, second_root) = cx
                        .take_static_roots::<StaticBatch>()
                        .expect("the static family returns both exact typed roots once");
                    let (port, authorization) = cx
                        .take_port_and_ui_authorization()
                        .expect("one static callback issues one UI authorization");
                    let mut published = port.ui.publish_initial_window_static_batch(
                        authorization,
                        (
                            InitialWindowUiBatchMember::<InitialPairFirstDropProbeView>::new(
                                first_window.platform_window(),
                                bounds,
                                "observation-unwind-first",
                                first_root,
                            ),
                            InitialWindowUiBatchMember::<InitialBatchRootDropProbe>::new(
                                second_window.platform_window(),
                                bounds,
                                "observation-unwind-second",
                                second_root,
                            ),
                        ),
                        true,
                    );
                    assert_eq!(
                        published.take_published_test_ids(),
                        Some(vec![
                            (first_window.platform_window(), Vec::new()),
                            (second_window.platform_window(), Vec::new()),
                        ])
                    );
                    if after_lifecycle_conversion {
                        let _outcome = published
                            .into_lifecycle_outcome(|error| port.record_authoring_error(error));
                        reached_observation_boundary.set(true);
                        panic!("initial observation panic with lifecycle custody");
                    }
                    reached_observation_boundary.set(true);
                    panic!("initial observation panic with UI custody");
                },
            );

            assert!(reached_observation_boundary.get());
            assert!(matches!(
                outcome,
                LifecycleInitialWindowStaticOpenOutcome::RecoveryRequired {
                    windows,
                    values: (None, None),
                    error,
                } if windows.len() == 2
                    && matches!(
                        error.cause(),
                        LifecycleWindowOpenError::PublicationPanicked { .. }
                    )
            ));
            assert_eq!(drops.get(), 0);
            assert_eq!(prepared_targets.get(), 2);
            assert_eq!(released_targets.get(), 0);
            assert_eq!(retired_products.get(), 0);
            std::mem::forget(lifecycle);
        }
    }

    #[test]
    fn lifecycle_initial_window_ui_static_batch_mapper_panic_retains_all_roots_fail_closed() {
        let prepared_targets = Rc::new(Cell::new(0));
        let released_targets = Rc::new(Cell::new(0));
        let retired_products = Rc::new(Cell::new(0));
        let drops = Rc::new(Cell::new(0));
        let port = LifecycleUiPort::new(
            Rc::clone(&prepared_targets),
            Rc::clone(&released_targets),
            Rc::clone(&retired_products),
        );
        let mut lifecycle = ApplicationLifecycleBootstrap::new(port)
            .attach_ui()
            .unwrap_or_else(|_| panic!("the lifecycle must acquire its sole UI authority"));
        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(320.0), Px(180.0)),
        );

        type StaticBatch = (
            LifecycleInitialWindowRequest<InitialPairFirstDropProbeView>,
            LifecycleInitialWindowRequest<InitialPairSecondDropProbeView>,
        );
        let outcome = lifecycle.open_initial_window_static_batch(
            (
                LifecycleInitialWindowRequest::new(
                    lifecycle_ui_request(0x3444_7321),
                    InitialPairFirstDropProbeView {
                        drops: Rc::clone(&drops),
                    },
                ),
                LifecycleInitialWindowRequest::new(
                    lifecycle_ui_request(0x3444_7322),
                    InitialPairSecondDropProbeView {
                        drops: Rc::clone(&drops),
                    },
                ),
            ),
            |cx| {
                let first_window = cx.window(0).expect("the first Window is staged");
                let second_window = cx.window(1).expect("the second Window is staged");
                let (first_root, second_root) = cx
                    .take_static_roots::<StaticBatch>()
                    .expect("the static family returns both exact typed roots once");
                let (port, authorization) = cx
                    .take_port_and_ui_authorization()
                    .expect("one static callback issues one UI authorization");
                port.ui
                    .publish_initial_window_static_batch(
                        authorization,
                        (
                            InitialWindowUiBatchMember::new(
                                first_window.platform_window(),
                                bounds,
                                "static-mapper-panic-first",
                                first_root,
                            ),
                            InitialWindowUiBatchMember::new(
                                second_window.platform_window(),
                                bounds,
                                "static-mapper-panic-second",
                                second_root,
                            ),
                        ),
                        false,
                    )
                    .into_lifecycle_outcome(|_| {
                        panic!("initial Window static batch error mapper panic")
                    })
            },
        );

        assert!(matches!(
            outcome,
            LifecycleInitialWindowStaticOpenOutcome::RecoveryRequired {
                windows,
                values: (None, None),
                error,
            } if windows.len() == 2
                && matches!(
                    error.cause(),
                    LifecycleWindowOpenError::PublicationPanicked { .. }
                )
        ));
        assert_eq!(drops.get(), 0);
        assert_eq!(prepared_targets.get(), 2);
        assert_eq!(released_targets.get(), 0);
        assert_eq!(retired_products.get(), 0);
        std::mem::forget(lifecycle);
    }

    #[test]
    fn dropping_live_lifecycle_ui_store_retains_exact_committed_member_recovery() {
        let prepared_targets = Rc::new(Cell::new(0));
        let released_targets = Rc::new(Cell::new(0));
        let retired_products = Rc::new(Cell::new(0));
        let port = LifecycleUiPort::new(
            Rc::clone(&prepared_targets),
            Rc::clone(&released_targets),
            Rc::clone(&retired_products),
        );
        let mut lifecycle = ApplicationLifecycleBootstrap::new(port)
            .attach_ui()
            .unwrap_or_else(|_| panic!("the lifecycle must acquire its sole UI authority"));
        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(320.0), Px(180.0)),
        );
        let observation = Rc::new(RefCell::new(None));
        let observed = Rc::clone(&observation);
        let outcome = lifecycle.open_initial_window_batch(
            vec![
                LifecycleInitialWindowRequest::new(
                    lifecycle_ui_request(0x3444_7203),
                    InitialBatchView("lifecycle store drop first"),
                ),
                LifecycleInitialWindowRequest::new(
                    lifecycle_ui_request(0x3444_7204),
                    InitialBatchView("lifecycle store drop second"),
                ),
            ],
            |cx| {
                let roots = (0..cx.len())
                    .map(|index| {
                        let window = cx.window(index).unwrap();
                        let root = cx.take_root(index).unwrap();
                        InitialWindowUiBatchMember::new(
                            window.platform_window(),
                            bounds,
                            format!("lifecycle-store-drop-root-{index}"),
                            root,
                        )
                    })
                    .collect::<Vec<_>>();
                let (published, first_publication) = {
                    let (port, authorization) = cx
                        .take_port_and_ui_authorization()
                        .expect("one lifecycle callback issues one UI authorization");
                    let published = port.ui.publish_initial_window_batch(authorization, roots);
                    let first_publication = port
                        .ui
                        .recovery_reporters
                        .first()
                        .expect("the first committed sibling retains an exact reporter")
                        .0;
                    let live_store = std::mem::take(&mut port.ui);
                    drop(live_store);
                    (published, first_publication)
                };
                observed.borrow_mut().replace(first_publication);
                published.into_lifecycle_outcome(|error| cx.port().record_authoring_error(error))
            },
        );

        let error = match outcome {
            LifecycleInitialWindowBatchOpenOutcome::RecoveryRequired { error, .. } => error,
            _ => panic!("dropping a live lifecycle UI store must require recovery"),
        };
        let first_publication = observation
            .borrow_mut()
            .take()
            .expect("the lifecycle callback observes exact store-drop recovery");
        assert_eq!(error.member(), Some(0));
        assert!(
            matches!(
                error.cause(),
                LifecycleWindowOpenError::Window(
                    WindowPublicationError::SubscriptionSourceAccounting { publication }
                ) if *publication == first_publication
            ),
            "unexpected lifecycle recovery cause: {:?}",
            error.cause()
        );
        std::mem::forget(lifecycle);
    }

    #[test]
    fn lifecycle_ui_batch_precommit_rejection_rolls_back_every_window_and_value() {
        let prepared_targets = Rc::new(Cell::new(0));
        let released_targets = Rc::new(Cell::new(0));
        let retired_products = Rc::new(Cell::new(0));
        let port = LifecycleUiPort::new(
            Rc::clone(&prepared_targets),
            Rc::clone(&released_targets),
            Rc::clone(&retired_products),
        );
        let mut lifecycle = ApplicationLifecycleBootstrap::new(port)
            .attach_ui()
            .unwrap_or_else(|_| panic!("the lifecycle must acquire its sole UI authority"));
        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(320.0), Px(180.0)),
        );
        let outcome = lifecycle.open_initial_window_batch(
            vec![
                LifecycleInitialWindowRequest::new(
                    lifecycle_ui_request(0x3444_7211),
                    InitialBatchView("rollback-first"),
                ),
                LifecycleInitialWindowRequest::new(
                    lifecycle_ui_request(0x3444_7212),
                    InitialBatchView("rollback-second"),
                ),
            ],
            |cx| {
                let roots = (0..cx.len())
                    .map(|index| {
                        let window = cx.window(index).unwrap();
                        let root = cx.take_root(index).unwrap();
                        InitialWindowUiBatchMember::new(
                            window.platform_window(),
                            bounds,
                            format!("rollback-root-{index}"),
                            root,
                        )
                    })
                    .collect::<Vec<_>>();
                let escaped = roots[1].root.clone();
                let (port, authorization) = cx
                    .take_port_and_ui_authorization()
                    .expect("one lifecycle callback issues one UI authorization");
                let outcome = port.ui.publish_initial_window_batch(authorization, roots);
                drop(escaped);
                outcome.into_lifecycle_outcome(|error| port.record_authoring_error(error))
            },
        );
        let values = match outcome {
            LifecycleInitialWindowBatchOpenOutcome::Rejected { values, .. } => values,
            _ => panic!("the rejected UI batch must return every author value"),
        };

        assert_eq!(values[0].0, "rollback-first");
        assert_eq!(values[1].0, "rollback-second");
        assert_eq!(prepared_targets.get(), 2);
        assert_eq!(released_targets.get(), 2);
        assert_eq!(retired_products.get(), 0);

        let mut exit = lifecycle.begin_final_exit();
        assert!(matches!(exit.poll(), LifecycleFinalExitOutcome::Exited));
    }

    #[test]
    fn lifecycle_ui_batch_mapper_panic_retains_rejected_roots_fail_closed() {
        let prepared_targets = Rc::new(Cell::new(0));
        let released_targets = Rc::new(Cell::new(0));
        let retired_products = Rc::new(Cell::new(0));
        let drops = Rc::new(Cell::new(0));
        let port = LifecycleUiPort::new(
            Rc::clone(&prepared_targets),
            Rc::clone(&released_targets),
            Rc::clone(&retired_products),
        );
        let mut lifecycle = ApplicationLifecycleBootstrap::new(port)
            .attach_ui()
            .unwrap_or_else(|_| panic!("the lifecycle must acquire its sole UI authority"));
        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(320.0), Px(180.0)),
        );
        let outcome = lifecycle.open_initial_window_batch(
            vec![LifecycleInitialWindowRequest::new(
                lifecycle_ui_request(0x3444_7213),
                InitialBatchRootDropProbe {
                    drops: Rc::clone(&drops),
                },
            )],
            |cx| {
                let window = cx.window(0).unwrap();
                let root = cx.take_root(0).unwrap();
                let escaped = root.clone();
                let members = vec![InitialWindowUiBatchMember::new(
                    window.platform_window(),
                    bounds,
                    "mapper-panic-root",
                    root,
                )];
                let (port, authorization) = cx
                    .take_port_and_ui_authorization()
                    .expect("one lifecycle callback issues one UI authorization");
                let published = port.ui.publish_initial_window_batch(authorization, members);
                drop(escaped);
                published.into_lifecycle_outcome(|_| panic!("initial batch error mapper panic"))
            },
        );

        assert!(matches!(
            outcome,
            LifecycleInitialWindowBatchOpenOutcome::RecoveryRequired {
                windows,
                values,
                error,
            } if windows.len() == 1
                && values.iter().all(Option::is_none)
                && matches!(
                    error.cause(),
                    LifecycleWindowOpenError::PublicationPanicked { .. }
                )
        ));
        assert_eq!(drops.get(), 0);
        assert_eq!(prepared_targets.get(), 1);
        assert_eq!(released_targets.get(), 0);
        assert_eq!(retired_products.get(), 0);
        std::mem::forget(lifecycle);
    }

    #[test]
    fn dropping_converted_rejected_lifecycle_outcome_retains_roots_fail_closed() {
        let prepared_targets = Rc::new(Cell::new(0));
        let released_targets = Rc::new(Cell::new(0));
        let retired_products = Rc::new(Cell::new(0));
        let drops = Rc::new(Cell::new(0));
        let port = LifecycleUiPort::new(
            Rc::clone(&prepared_targets),
            Rc::clone(&released_targets),
            Rc::clone(&retired_products),
        );
        let mut lifecycle = ApplicationLifecycleBootstrap::new(port)
            .attach_ui()
            .unwrap_or_else(|_| panic!("the lifecycle must acquire its sole UI authority"));
        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(320.0), Px(180.0)),
        );
        let outcome = lifecycle.open_initial_window_batch(
            vec![LifecycleInitialWindowRequest::new(
                lifecycle_ui_request(0x3444_7215),
                InitialBatchRootDropProbe {
                    drops: Rc::clone(&drops),
                },
            )],
            |cx| {
                let window = cx.window(0).unwrap();
                let root = cx.take_root(0).unwrap();
                let escaped = root.clone();
                let members = vec![InitialWindowUiBatchMember::new(
                    window.platform_window(),
                    bounds,
                    "converted-outcome-drop-root",
                    root,
                )];
                let (port, authorization) = cx
                    .take_port_and_ui_authorization()
                    .expect("one lifecycle callback issues one UI authorization");
                let published = port.ui.publish_initial_window_batch(authorization, members);
                drop(escaped);
                let outcome =
                    published.into_lifecycle_outcome(|error| port.record_authoring_error(error));
                drop(outcome);
                panic!("the owner abandoned a converted initial Window publication outcome")
            },
        );

        assert!(matches!(
            outcome,
            LifecycleInitialWindowBatchOpenOutcome::RecoveryRequired {
                windows,
                values,
                error,
            } if windows.len() == 1
                && values.iter().all(Option::is_none)
                && matches!(
                    error.cause(),
                    LifecycleWindowOpenError::PublicationPanicked { .. }
                )
        ));
        assert_eq!(drops.get(), 0);
        assert_eq!(prepared_targets.get(), 1);
        assert_eq!(released_targets.get(), 0);
        assert_eq!(retired_products.get(), 0);
        std::mem::forget(lifecycle);
    }

    #[test]
    fn lifecycle_ui_batch_reversed_members_retain_every_root_fail_closed() {
        let prepared_targets = Rc::new(Cell::new(0));
        let released_targets = Rc::new(Cell::new(0));
        let retired_products = Rc::new(Cell::new(0));
        let drops = Rc::new(Cell::new(0));
        let port = LifecycleUiPort::new(
            Rc::clone(&prepared_targets),
            Rc::clone(&released_targets),
            Rc::clone(&retired_products),
        );
        let mut lifecycle = ApplicationLifecycleBootstrap::new(port)
            .attach_ui()
            .unwrap_or_else(|_| panic!("the lifecycle must acquire its sole UI authority"));
        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(320.0), Px(180.0)),
        );
        let outcome = lifecycle.open_initial_window_batch(
            vec![
                LifecycleInitialWindowRequest::new(
                    lifecycle_ui_request(0x3444_7216),
                    InitialBatchRootDropProbe {
                        drops: Rc::clone(&drops),
                    },
                ),
                LifecycleInitialWindowRequest::new(
                    lifecycle_ui_request(0x3444_7217),
                    InitialBatchRootDropProbe {
                        drops: Rc::clone(&drops),
                    },
                ),
            ],
            |cx| {
                let members = [1, 0]
                    .into_iter()
                    .map(|index| {
                        let window = cx.window(index).unwrap();
                        let root = cx.take_root(index).unwrap();
                        InitialWindowUiBatchMember::new(
                            window.platform_window(),
                            bounds,
                            format!("reversed-root-{index}"),
                            root,
                        )
                    })
                    .collect::<Vec<_>>();
                let (port, authorization) = cx
                    .take_port_and_ui_authorization()
                    .expect("one lifecycle callback issues one UI authorization");
                port.ui
                    .publish_initial_window_batch(authorization, members)
                    .into_lifecycle_outcome(|error| port.record_authoring_error(error))
            },
        );

        assert!(matches!(
            outcome,
            LifecycleInitialWindowBatchOpenOutcome::RecoveryRequired {
                windows,
                values,
                error,
            } if windows.len() == 2
                && values.iter().all(Option::is_none)
                && matches!(
                    error.cause(),
                    LifecycleWindowOpenError::Protocol(
                        fret_runtime::lifecycle::LifecycleProtocolError::InitialWindowBatchMemberMismatch
                    )
                )
        ));
        assert_eq!(drops.get(), 0);
        assert_eq!(prepared_targets.get(), 2);
        assert_eq!(released_targets.get(), 0);
        assert_eq!(retired_products.get(), 0);
        std::mem::forget(lifecycle);
    }

    #[test]
    fn dropping_accepted_lifecycle_ui_batch_wrapper_keeps_committed_custody_fail_closed() {
        let prepared_targets = Rc::new(Cell::new(0));
        let released_targets = Rc::new(Cell::new(0));
        let retired_products = Rc::new(Cell::new(0));
        let drops = Rc::new(Cell::new(0));
        let port = LifecycleUiPort::new(
            Rc::clone(&prepared_targets),
            Rc::clone(&released_targets),
            Rc::clone(&retired_products),
        );
        let mut lifecycle = ApplicationLifecycleBootstrap::new(port)
            .attach_ui()
            .unwrap_or_else(|_| panic!("the lifecycle must acquire its sole UI authority"));
        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(320.0), Px(180.0)),
        );
        let outcome = lifecycle.open_initial_window_batch(
            vec![LifecycleInitialWindowRequest::new(
                lifecycle_ui_request(0x3444_7214),
                InitialBatchRootDropProbe {
                    drops: Rc::clone(&drops),
                },
            )],
            |cx| {
                let window = cx.window(0).unwrap();
                let root = cx.take_root(0).unwrap();
                let members = vec![InitialWindowUiBatchMember::new(
                    window.platform_window(),
                    bounds,
                    "abandoned-accepted-root",
                    root,
                )];
                let (port, authorization) = cx
                    .take_port_and_ui_authorization()
                    .expect("one lifecycle callback issues one UI authorization");
                let published = port.ui.publish_initial_window_batch(authorization, members);
                drop(published);
                panic!("the owner abandoned an accepted initial Window UI wrapper")
            },
        );

        assert!(matches!(
            outcome,
            LifecycleInitialWindowBatchOpenOutcome::RecoveryRequired {
                windows,
                values,
                error,
            } if windows.len() == 1
                && values.iter().all(Option::is_none)
                && matches!(
                    error.cause(),
                    LifecycleWindowOpenError::PublicationPanicked { .. }
                )
        ));
        assert_eq!(drops.get(), 0);
        assert_eq!(prepared_targets.get(), 1);
        assert_eq!(released_targets.get(), 0);
        assert_eq!(retired_products.get(), 0);
        std::mem::forget(lifecycle);
    }

    #[test]
    fn lifecycle_source_batch_keeps_products_and_targets_until_driver_acknowledges_close() {
        let prepared_targets = Rc::new(Cell::new(0));
        let released_targets = Rc::new(Cell::new(0));
        let retired_products = Rc::new(Cell::new(0));
        let spawner = RetainedDriverSpawner::default();
        let port = LifecycleUiPort::new(
            Rc::clone(&prepared_targets),
            Rc::clone(&released_targets),
            Rc::clone(&retired_products),
        );
        let activations = Rc::new(Cell::new(0));
        let mut lifecycle = ApplicationLifecycleBootstrap::new_with_execution_ports(
            port,
            Arc::new(InlineDispatcher),
            Arc::new(spawner.clone()),
        )
        .attach_ui()
        .unwrap_or_else(|_| panic!("the lifecycle must acquire its sole UI authority"));
        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(320.0), Px(180.0)),
        );
        let windows = open_lifecycle_ui_batch_with_requests(
            &mut lifecycle,
            bounds,
            vec![LifecycleInitialWindowRequest::new(
                lifecycle_ui_request(0x3444_7221),
                ActivationProbeView {
                    activations: Rc::clone(&activations),
                    order: None,
                },
            )],
        );

        assert_eq!(activations.get(), 1);
        assert_eq!(spawner.poll_drivers(), [Poll::Pending]);
        assert!(matches!(
            lifecycle.close_window(windows[0]),
            LifecycleWindowCloseOutcome::Pending { window } if window == windows[0]
        ));
        assert_eq!(released_targets.get(), 0);
        assert_eq!(retired_products.get(), 0);

        assert_eq!(spawner.poll_drivers(), [Poll::Ready(())]);
        assert!(matches!(
            lifecycle.poll_window_close(windows[0]),
            LifecycleWindowCloseOutcome::Closed { window } if window == windows[0]
        ));
        assert_eq!(released_targets.get(), 1);
        assert_eq!(retired_products.get(), 1);

        let mut exit = lifecycle.begin_final_exit();
        assert!(matches!(exit.poll(), LifecycleFinalExitOutcome::Exited));
    }

    #[test]
    fn lifecycle_source_activation_failure_names_the_exact_committed_member() {
        let prepared_targets = Rc::new(Cell::new(0));
        let released_targets = Rc::new(Cell::new(0));
        let retired_products = Rc::new(Cell::new(0));
        let port = LifecycleUiPort::new(
            Rc::clone(&prepared_targets),
            Rc::clone(&released_targets),
            Rc::clone(&retired_products),
        );
        let mut lifecycle = ApplicationLifecycleBootstrap::new_with_execution_ports(
            port,
            Arc::new(InlineDispatcher),
            Arc::new(RetainedDriverSpawner::default()),
        )
        .attach_ui()
        .unwrap_or_else(|_| panic!("the lifecycle must acquire its sole UI authority"));
        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(320.0), Px(180.0)),
        );
        let expected_publication = Rc::new(Cell::new(None));
        let captured_publication = Rc::clone(&expected_publication);
        let outcome = lifecycle.open_initial_window_batch(
            vec![
                LifecycleInitialWindowRequest::new(
                    lifecycle_ui_request(0x3444_7222),
                    ConditionalFailingInitialSourceView { subscribe: false },
                ),
                LifecycleInitialWindowRequest::new(
                    lifecycle_ui_request(0x3444_7223),
                    ConditionalFailingInitialSourceView { subscribe: true },
                ),
            ],
            |cx| {
                let roots = (0..cx.len())
                    .map(|index| {
                        let window = cx.window(index).unwrap();
                        let root = cx.take_root(index).unwrap();
                        InitialWindowUiBatchMember::new(
                            window.platform_window(),
                            bounds,
                            format!("failing-source-root-{index}"),
                            root,
                        )
                    })
                    .collect::<Vec<_>>();
                let (port, authorization) = cx
                    .take_port_and_ui_authorization()
                    .expect("one lifecycle callback issues one UI authorization");
                let published = port.ui.publish_initial_window_batch(authorization, roots);
                captured_publication.set(Some(
                    port.ui
                        .recovery_reporters
                        .get(1)
                        .expect("the second committed sibling retains an exact reporter")
                        .0,
                ));
                published.into_lifecycle_outcome(|error| port.record_authoring_error(error))
            },
        );
        let expected_publication = expected_publication
            .get()
            .expect("the UI batch exposes the exact failing publication to its owner");
        let (windows, values, error) = match outcome {
            LifecycleInitialWindowBatchOpenOutcome::RecoveryRequired {
                windows,
                values,
                error,
            } => (windows, values, error),
            _ => panic!("source activation failure must retain committed lifecycle custody"),
        };

        assert_eq!(windows.len(), 2);
        assert!(values.iter().all(Option::is_none));
        assert_eq!(error.member(), Some(1));
        assert!(matches!(
            error.cause(),
            LifecycleWindowOpenError::Window(
                WindowPublicationError::SubscriptionSourceAccounting { publication }
            ) if *publication == expected_publication
        ));
        assert_eq!(prepared_targets.get(), 2);
        assert_eq!(released_targets.get(), 0);
        assert_eq!(retired_products.get(), 0);

        let mut exit = lifecycle.begin_final_exit();
        let terminal = (0..8).find_map(|_| match exit.poll() {
            LifecycleFinalExitOutcome::Pending { .. } => None,
            outcome => Some(outcome),
        });
        assert!(matches!(
            terminal,
            Some(LifecycleFinalExitOutcome::ExitedWithFailure { .. })
        ));
        assert_eq!(released_targets.get(), 2);
        assert_eq!(retired_products.get(), 2);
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
                &mut LayoutPanicServices,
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
                &mut LayoutPanicServices,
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
        windows
            .shutdown(&mut app, &mut LayoutPanicServices)
            .unwrap();
    }

    #[test]
    fn ordinary_republication_restores_publication_owned_scroll_and_clamps_to_new_geometry() {
        let (mut app, window, mut windows, bounds) = interaction_publication_setup();
        windows
            .publish_window(
                &mut app,
                &mut LayoutPanicServices,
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
                &mut LayoutPanicServices,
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
        windows
            .shutdown(&mut app, &mut LayoutPanicServices)
            .unwrap();
    }

    #[test]
    fn incompatible_publication_owned_scroll_keeps_the_candidate_baseline() {
        let (mut app, window, mut windows, bounds) = interaction_publication_setup();
        windows
            .publish_window(
                &mut app,
                &mut LayoutPanicServices,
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
                &mut LayoutPanicServices,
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
                &mut LayoutPanicServices,
                window,
                bounds,
                "interaction-root",
                alternate_structural_internal_scroll_root(ScrollAxis::X),
            )
            .unwrap();
        let (_, unmatched_handle) = current_publication_owned_scroll(&windows, &app, window);
        assert_eq!(unmatched_handle.offset(), Point::default());
        windows
            .shutdown(&mut app, &mut LayoutPanicServices)
            .unwrap();
    }

    #[test]
    fn ordinary_republication_preserves_distinct_external_scroll_handle_baselines() {
        let (mut app, window, mut windows, bounds) = interaction_publication_setup();
        let source_handle = ScrollHandle::default();
        source_handle.set_offset(Point::new(Px(0.0), Px(55.0)));
        windows
            .publish_window(
                &mut app,
                &mut LayoutPanicServices,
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
                &mut LayoutPanicServices,
                window,
                bounds,
                "interaction-root",
                structural_external_scroll_root(candidate_handle.clone()),
            )
            .unwrap();

        assert_eq!(source_handle.offset(), Point::new(Px(0.0), Px(55.0)));
        assert_eq!(candidate_handle.offset(), Point::new(Px(0.0), Px(13.0)));
        windows
            .shutdown(&mut app, &mut LayoutPanicServices)
            .unwrap();
    }

    #[test]
    fn publication_owned_scroll_alias_classification_fails_closed() {
        use crate::declarative::frame::ScrollHandleBindingRole;

        let (mut app, window, mut windows, bounds) = interaction_publication_setup();
        windows
            .publish_window(
                &mut app,
                &mut LayoutPanicServices,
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
        windows
            .shutdown(&mut app, &mut LayoutPanicServices)
            .unwrap();
    }

    #[test]
    fn same_structural_identity_with_a_different_kind_does_not_inherit_focus() {
        let (mut app, window, mut windows, bounds) = interaction_publication_setup();
        windows
            .publish_window(
                &mut app,
                &mut LayoutPanicServices,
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
                &mut LayoutPanicServices,
                window,
                bounds,
                "interaction-root",
                structural_spacer_root(),
            )
            .unwrap();

        assert_eq!(current_focus_record(&windows, &app, window), None);
        windows
            .shutdown(&mut app, &mut LayoutPanicServices)
            .unwrap();
    }

    #[test]
    fn disabled_candidate_target_clears_focus_instead_of_forcing_it() {
        let (mut app, window, mut windows, bounds) = interaction_publication_setup();
        windows
            .publish_window(
                &mut app,
                &mut LayoutPanicServices,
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
                &mut LayoutPanicServices,
                window,
                bounds,
                "interaction-root",
                structural_pressable_root(false, true),
            )
            .unwrap();

        assert_eq!(current_focus_record(&windows, &app, window), None);
        windows
            .shutdown(&mut app, &mut LayoutPanicServices)
            .unwrap();
    }

    #[test]
    fn inert_candidate_ancestor_blocks_focus_restore() {
        let (mut app, window, mut windows, bounds) = interaction_publication_setup();
        windows
            .publish_window(
                &mut app,
                &mut LayoutPanicServices,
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
                &mut LayoutPanicServices,
                window,
                bounds,
                "interaction-root",
                structural_gated_pressable_root(false, true),
            )
            .unwrap();

        assert_eq!(current_focus_record(&windows, &app, window), None);
        windows
            .shutdown(&mut app, &mut LayoutPanicServices)
            .unwrap();
    }

    #[test]
    fn traversal_only_gate_does_not_block_programmatic_focus_restore() {
        let (mut app, window, mut windows, bounds) = interaction_publication_setup();
        windows
            .publish_window(
                &mut app,
                &mut LayoutPanicServices,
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
                &mut LayoutPanicServices,
                window,
                bounds,
                "interaction-root",
                structural_gated_pressable_root(true, false),
            )
            .unwrap();

        let restored = current_focus_record(&windows, &app, window)
            .expect("a traversal-only gate must not block programmatic focus");
        assert_eq!(restored.element(), focused_element);
        windows
            .shutdown(&mut app, &mut LayoutPanicServices)
            .unwrap();
    }

    #[test]
    fn roving_pressable_remains_eligible_for_programmatic_focus_restore() {
        let (mut app, window, mut windows, bounds) = interaction_publication_setup();
        windows
            .publish_window(
                &mut app,
                &mut LayoutPanicServices,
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
                &mut LayoutPanicServices,
                window,
                bounds,
                "interaction-root",
                structural_pressable_root(true, false),
            )
            .unwrap();

        let restored = current_focus_record(&windows, &app, window)
            .expect("focusable=false removes a traversal stop, not programmatic focus");
        assert_eq!(restored.element(), focused_element);
        windows
            .shutdown(&mut app, &mut LayoutPanicServices)
            .unwrap();
    }

    #[test]
    fn focus_patch_does_not_transfer_pointer_capture() {
        let (mut app, window, mut windows, bounds) = interaction_publication_setup();
        windows
            .publish_window(
                &mut app,
                &mut LayoutPanicServices,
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
                &mut LayoutPanicServices,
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
        windows
            .shutdown(&mut app, &mut LayoutPanicServices)
            .unwrap();
    }

    #[test]
    fn fixed_array_children_preserve_positional_focus() {
        let (mut app, window, mut windows, bounds) = interaction_publication_setup();
        windows
            .publish_window(
                &mut app,
                &mut LayoutPanicServices,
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
                &mut LayoutPanicServices,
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
        windows
            .shutdown(&mut app, &mut LayoutPanicServices)
            .unwrap();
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
            .publish_window(
                &mut app,
                &mut LayoutPanicServices,
                window,
                bounds,
                "interaction-root",
                view.clone(),
            )
            .unwrap();
        let focused_element = focus_current_pressable(&mut windows, &app, window);

        view.update(&mut app, |view, _cx| {
            view.labels = ["second", "first"];
        })
        .unwrap();
        windows
            .publish_window(
                &mut app,
                &mut LayoutPanicServices,
                window,
                bounds,
                "interaction-root",
                view.clone(),
            )
            .unwrap();

        assert_eq!(
            current_focus_record(&windows, &app, window)
                .expect("fixed child position should transfer through a stable View placement")
                .element(),
            focused_element
        );
        windows
            .shutdown(&mut app, &mut LayoutPanicServices)
            .unwrap();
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
            .publish_window(
                &mut app,
                &mut LayoutPanicServices,
                window,
                bounds,
                "interaction-root",
                view.clone(),
            )
            .unwrap();
        let focused_element = focus_current_pressable(&mut windows, &app, window);

        windows
            .publish_window(
                &mut app,
                &mut LayoutPanicServices,
                window,
                bounds,
                "interaction-root",
                view.clone(),
            )
            .unwrap();

        assert_eq!(
            current_focus_record(&windows, &app, window)
                .expect("canonical key should transfer eligible focus")
                .element(),
            focused_element
        );
        windows
            .shutdown(&mut app, &mut LayoutPanicServices)
            .unwrap();
    }

    struct PlacementFocusView;

    impl View for PlacementFocusView {
        fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            pressable(PressableProps::default()).child(TextProps::new("placement target"))
        }
    }

    struct ConditionalPlacementAuthoringView {
        fail: bool,
    }

    impl View for ConditionalPlacementAuthoringView {
        fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            if self.fail {
                Err(AuthoringError::MissingElementOutput {
                    element: GlobalElementId(0x3444_5019),
                })
            } else {
                Ok(TextProps::new("counted placement authoring route"))
            }
        }
    }

    #[test]
    fn placement_authoring_routes_swap_only_after_head_commit() {
        let (mut app, window, mut windows, bounds) = interaction_publication_setup();
        let window_scope = app.window_scope_for_platform_window(window).unwrap();
        let view = app
            .new_entity(ConditionalPlacementAuthoringView { fail: false })
            .unwrap();

        let first = windows
            .publish_window(
                &mut app,
                &mut LayoutPanicServices,
                window,
                bounds,
                "route-swap-root",
                view.clone(),
            )
            .unwrap();
        let first_placements = windows
            .current_product(&app, window)
            .unwrap()
            .unwrap()
            .placements
            .values()
            .map(|binding| binding.placement)
            .collect::<HashSet<_>>();
        assert!(!first_placements.is_empty());
        assert_eq!(
            windows
                .placement_authoring_routes
                .keys()
                .copied()
                .collect::<HashSet<_>>(),
            first_placements
        );
        assert!(
            windows
                .placement_authoring_routes
                .values()
                .all(|route| route.anchor_publication() == first)
        );

        view.update(&mut app, |view, _cx| view.fail = true).unwrap();
        let error = windows
            .publish_window(
                &mut app,
                &mut LayoutPanicServices,
                window,
                bounds,
                "route-swap-root",
                view.clone(),
            )
            .unwrap_err();
        assert!(matches!(error, AuthoringError::MissingElementOutput { .. }));
        assert_eq!(
            app.window_publication_head(window_scope).unwrap(),
            Some(first)
        );
        assert_eq!(
            windows
                .placement_authoring_routes
                .keys()
                .copied()
                .collect::<HashSet<_>>(),
            first_placements
        );
        assert!(
            windows
                .placement_authoring_routes
                .values()
                .all(|route| route.anchor_publication() == first)
        );

        view.update(&mut app, |view, _cx| view.fail = false)
            .unwrap();
        let second = windows
            .publish_window(
                &mut app,
                &mut LayoutPanicServices,
                window,
                bounds,
                "route-swap-root",
                view.clone(),
            )
            .unwrap();
        let second_placements = windows
            .current_product(&app, window)
            .unwrap()
            .unwrap()
            .placements
            .values()
            .map(|binding| binding.placement)
            .collect::<HashSet<_>>();
        assert_ne!(second, first);
        assert_eq!(second_placements, first_placements);
        assert_eq!(
            windows
                .placement_authoring_routes
                .keys()
                .copied()
                .collect::<HashSet<_>>(),
            second_placements
        );
        assert!(
            windows
                .placement_authoring_routes
                .values()
                .all(|route| route.anchor_publication() == second)
        );

        let missing_placement = *second_placements
            .iter()
            .next()
            .expect("the published View contributes one placement route");
        let route = windows
            .placement_authoring_routes
            .remove(&missing_placement)
            .expect("the current product retains the exact placement route");
        let error = windows
            .close_window(&mut app, &mut LayoutPanicServices, window)
            .unwrap_err();
        assert!(matches!(
            error,
            AuthoringError::WindowPublication(
                WindowPublicationError::PlacementAuthoringRouteMismatch { placement }
            ) if placement == missing_placement
        ));
        assert_eq!(
            app.window_publication_head(window_scope).unwrap(),
            Some(second)
        );
        windows
            .placement_authoring_routes
            .insert(missing_placement, route);

        windows
            .close_window(&mut app, &mut LayoutPanicServices, window)
            .unwrap();
        assert!(windows.placement_authoring_routes.is_empty());
        assert!(windows.placement_routes_released_scopes.is_empty());
    }

    #[test]
    fn stable_view_placement_restores_focus_without_an_author_key() {
        let (mut app, window, mut windows, bounds) = interaction_publication_setup();
        let view = app.new_entity(PlacementFocusView).unwrap();
        windows
            .publish_window(
                &mut app,
                &mut LayoutPanicServices,
                window,
                bounds,
                "interaction-root",
                view.clone(),
            )
            .unwrap();
        let focused_element = focus_current_pressable(&mut windows, &app, window);

        windows
            .publish_window(
                &mut app,
                &mut LayoutPanicServices,
                window,
                bounds,
                "interaction-root",
                view.clone(),
            )
            .unwrap();

        let restored = current_focus_record(&windows, &app, window)
            .expect("the same View placement should retain focus");
        assert_eq!(restored.element(), focused_element);
        assert_eq!(restored.kind(), KernelElementKind::Pressable);
        windows
            .shutdown(&mut app, &mut LayoutPanicServices)
            .unwrap();
    }

    #[test]
    fn view_placement_preserves_outer_provenance_under_element_id_collision() {
        let (mut app, window, mut windows, bounds) = interaction_publication_setup();
        let view = app.new_entity(PlacementFocusView).unwrap();
        windows
            .publish_window(
                &mut app,
                &mut LayoutPanicServices,
                window,
                bounds,
                "interaction-root",
                view.clone(),
            )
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
        windows
            .shutdown(&mut app, &mut LayoutPanicServices)
            .unwrap();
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
                &mut LayoutPanicServices,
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
        windows
            .shutdown(&mut app, &mut LayoutPanicServices)
            .unwrap();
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
                &mut LayoutPanicServices,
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
        windows
            .shutdown(&mut app, &mut LayoutPanicServices)
            .unwrap();
        app.close_window_scope(window_scope).unwrap();
    }

    #[test]
    fn early_root_drop_panic_keeps_the_outer_frame_scope_counted() {
        let (mut app, window, mut windows, bounds) = interaction_publication_setup();
        let drops = Rc::new(Cell::new(0));
        windows
            .shutdown(&mut app, &mut LayoutPanicServices)
            .unwrap();

        let panic = catch_unwind(AssertUnwindSafe(|| {
            let _ = windows.publish_window(
                &mut app,
                &mut LayoutPanicServices,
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
                &mut LayoutPanicServices,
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
                &mut LayoutPanicServices,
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
            focused_test_id: product
                .candidate
                .tree
                .focus()
                .and_then(|node| product.candidate.frame.instances.get(node))
                .and_then(crate::declarative::frame::effective_test_id_arc_for_record)
                .cloned(),
            published_test_ids: super::published_test_ids(product),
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
                &mut LayoutPanicServices,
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
                    &mut LayoutPanicServices,
                    window,
                    bounds,
                    "rejected-after-layout-panic",
                    TextProps::new("rejected"),
                )
                .unwrap_err()
        ));
        assert!(is_layout_restart_pending(
            windows
                .close_window(&mut app, &mut LayoutPanicServices, window)
                .unwrap_err()
        ));

        let status = windows
            .shutdown(&mut app, &mut LayoutPanicServices)
            .unwrap();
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
            .publish_window(
                &mut app,
                &mut LayoutPanicServices,
                window,
                bounds,
                "paint-replacement-root",
                root(),
            )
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
            .publish_window(
                &mut app,
                &mut LayoutPanicServices,
                window,
                bounds,
                "paint-replacement-root",
                root(),
            )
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

        windows
            .close_window(&mut app, &mut LayoutPanicServices, window)
            .unwrap();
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
                &mut LayoutPanicServices,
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

        windows
            .close_window(&mut app, &mut LayoutPanicServices, window)
            .unwrap();
    }

    #[test]
    fn drain_failure_preserves_command_prefix_and_exact_first_fault() {
        let (mut app, window, mut windows, bounds) = interaction_publication_setup();
        let window_scope = app.window_scope_for_platform_window(window).unwrap();
        let publication = windows
            .publish_window(
                &mut app,
                &mut LayoutPanicServices,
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
        let authority = windows
            .authority
            .as_ref()
            .expect("the active Window UI runtime retains its authority");
        let (error, requested_focus_target) = with_current_product_phase(
            &mut windows.publications,
            &mut app,
            authority,
            window,
            UiWindowExecutionPhase::Dispatch,
            None,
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

        let status = windows
            .shutdown(&mut app, &mut LayoutPanicServices)
            .unwrap();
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
                &mut LayoutPanicServices,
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

        let status = windows
            .shutdown(&mut app, &mut LayoutPanicServices)
            .unwrap();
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
                &mut LayoutPanicServices,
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

        let status = windows
            .shutdown(&mut app, &mut LayoutPanicServices)
            .unwrap();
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
                &mut LayoutPanicServices,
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
                    &mut LayoutPanicServices,
                    window,
                    bounds,
                    "rejected-after-paint-panic",
                    TextProps::new("rejected"),
                )
                .unwrap_err()
        ));
        assert!(is_paint_restart_pending(
            windows
                .close_window(&mut app, &mut LayoutPanicServices, window)
                .unwrap_err()
        ));

        let status = windows
            .shutdown(&mut app, &mut LayoutPanicServices)
            .unwrap();
        assert_eq!(status.closed_windows(), 1);
        assert_eq!(status.retired_publications(), 1);
    }

    #[test]
    fn current_head_primary_panic_wins_over_frame_carrier_cleanup_panic() {
        assert_current_head_primary_panic_wins_over_frame_carrier_cleanup_panic(false);
    }

    #[test]
    fn measured_current_head_primary_panic_wins_over_frame_carrier_cleanup_panic() {
        assert_current_head_primary_panic_wins_over_frame_carrier_cleanup_panic(true);
    }

    fn assert_current_head_primary_panic_wins_over_frame_carrier_cleanup_panic(
        measurements_enabled: bool,
    ) {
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
                &mut LayoutPanicServices,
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

        let mut costs = WindowUiFrameCosts::default();
        let panic = catch_unwind(AssertUnwindSafe(|| {
            let authority = windows
                .authority
                .as_ref()
                .expect("the active Window UI runtime retains its authority");
            let _ = with_current_product_phase(
                &mut windows.publications,
                &mut app,
                authority,
                window,
                UiWindowExecutionPhase::Paint,
                measurements_enabled.then_some(&mut costs),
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
        assert_eq!(costs.paint.calls, u64::from(measurements_enabled));
        assert_eq!(costs.paint.failures, u64::from(measurements_enabled));
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::UiWindowExecutionPanicked {
                window: scope,
                publication,
                phase: UiWindowExecutionPhase::Paint,
            })
        );

        let status = windows
            .shutdown(&mut app, &mut LayoutPanicServices)
            .unwrap();
        assert_eq!(status.closed_windows(), 1);
        assert_eq!(status.retired_publications(), 1);
    }

    #[test]
    fn current_head_handler_primary_commits_before_captured_value_cleanup() {
        assert_current_head_handler_primary_commits_before_captured_value_cleanup(false);
    }

    #[test]
    fn measured_current_head_handler_primary_commits_before_captured_value_cleanup() {
        assert_current_head_handler_primary_commits_before_captured_value_cleanup(true);
    }

    fn assert_current_head_handler_primary_commits_before_captured_value_cleanup(
        measurements_enabled: bool,
    ) {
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
                &mut LayoutPanicServices,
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

        let mut costs = WindowUiFrameCosts::default();
        let panic = catch_unwind(AssertUnwindSafe(|| {
            let authority = windows
                .authority
                .as_ref()
                .expect("the active Window UI runtime retains its authority");
            let _ = with_current_product_phase(
                &mut windows.publications,
                &mut app,
                authority,
                window,
                UiWindowExecutionPhase::Dispatch,
                measurements_enabled.then_some(&mut costs),
                |_tree, app, _phase| {
                    let _ = app.invoke_typed_handler::<(), ()>(handler, route, ());
                },
            );
        }))
        .expect_err("the handler callback panic must escape the current-head boundary");

        assert!(panic.is::<HandlerCallbackPanic>());
        assert_eq!(costs.dispatch.calls, u64::from(measurements_enabled));
        assert_eq!(costs.dispatch.failures, u64::from(measurements_enabled));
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

        let status = windows
            .shutdown(&mut app, &mut LayoutPanicServices)
            .unwrap();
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
                &mut LayoutPanicServices,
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

        windows
            .close_window(&mut app, &mut LayoutPanicServices, window)
            .unwrap();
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
                &mut LayoutPanicServices,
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

        let status = windows
            .shutdown(&mut app, &mut LayoutPanicServices)
            .unwrap();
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
                &mut LayoutPanicServices,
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
                &mut LayoutPanicServices,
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

        windows
            .close_window(&mut app, &mut LayoutPanicServices, window)
            .unwrap();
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
            .publish_window(
                &mut app,
                &mut LayoutPanicServices,
                window,
                bounds,
                "platform-text-input-root",
                root(),
            )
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
            .publish_window(
                &mut app,
                &mut LayoutPanicServices,
                window,
                bounds,
                "platform-text-input-root",
                root(),
            )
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

        windows
            .close_window(&mut app, &mut LayoutPanicServices, window)
            .unwrap();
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
                &mut LayoutPanicServices,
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

        windows
            .close_window(&mut app, &mut LayoutPanicServices, window)
            .unwrap();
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
                &mut LayoutPanicServices,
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

        let status = windows
            .shutdown(&mut app, &mut LayoutPanicServices)
            .unwrap();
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
        let authority = crate::publication::acquire_window_ui_authority_for_test(&mut app);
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
            &HashMap::new(),
            None,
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
        let authority = crate::publication::acquire_window_ui_authority_for_test(&mut app);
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
        let authority = crate::publication::acquire_window_ui_authority_for_test(&mut app);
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
            app.code_epoch(),
            AppWindowId::default(),
            window,
            Rect::default(),
            Arc::from("prepared-sibling-cleanup-root"),
            NodeId::default(),
            HashMap::new(),
            HashMap::new(),
            InteractionTargetCatalog::default(),
            Vec::new(),
            Vec::new(),
            None,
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
        let authority = crate::publication::acquire_window_ui_authority_for_test(&mut app);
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
            &HashMap::new(),
            None,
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
            let other_authority =
                crate::publication::acquire_window_ui_authority_for_test(&mut other_app);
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
        let authority = crate::publication::acquire_window_ui_authority_for_test(&mut app);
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
            &HashMap::new(),
            None,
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
                &mut LayoutPanicServices,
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
        windows
            .shutdown(&mut app, &mut LayoutPanicServices)
            .unwrap();
    }

    #[test]
    fn full_publication_drop_isolates_multiple_panicking_typed_values() {
        let drops = Rc::new(RefCell::new(Vec::new()));
        let mut app = Application::new();
        let authority = crate::publication::acquire_window_ui_authority_for_test(&mut app);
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
            code_epoch: app.code_epoch(),
            platform_window: AppWindowId::default(),
            window_scope,
            bounds: Rect::default(),
            root_name: Arc::from("drop-isolation-root"),
            candidate: Default::default(),
            root: NodeId::default(),
            placements: HashMap::new(),
            placement_authoring_seeds: HashMap::new(),
            interaction_targets: Default::default(),
            overlay_focus_restores: Vec::new(),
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
                &mut LayoutPanicServices,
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

        let close = catch_unwind(AssertUnwindSafe(|| {
            windows.close_window(&mut app, &mut LayoutPanicServices, window)
        }));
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
                &mut LayoutPanicServices,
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
                &mut LayoutPanicServices,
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
                &mut LayoutPanicServices,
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
        assert_retirement_failure_skips_new_source_activation_and_preserves_first_restart_reason(
            false,
        );
    }

    #[test]
    fn measured_retirement_failure_skips_activation_and_preserves_first_restart_reason() {
        assert_retirement_failure_skips_new_source_activation_and_preserves_first_restart_reason(
            true,
        );
    }

    fn assert_retirement_failure_skips_new_source_activation_and_preserves_first_restart_reason(
        measurements_enabled: bool,
    ) {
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
                &mut LayoutPanicServices,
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

        let mut costs = WindowUiFrameCosts::default();
        let error = if measurements_enabled {
            publish_window_into(
                &mut windows.publications,
                None,
                &mut windows.placement_authoring_routes,
                &mut app,
                &mut LayoutPanicServices,
                windows.authority.as_ref(),
                window,
                bounds,
                "replacement-root",
                Some(&mut costs),
                replacement.clone(),
            )
        } else {
            windows.publish_window(
                &mut app,
                &mut LayoutPanicServices,
                window,
                bounds,
                "replacement-root",
                replacement.clone(),
            )
        }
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
            costs.full_rebuild_retirement.calls,
            u64::from(measurements_enabled)
        );
        assert_eq!(
            costs.full_rebuild_retirement.failures,
            u64::from(measurements_enabled)
        );
        if measurements_enabled {
            assert_eq!(costs.storage.current_before.unwrap().publication, retired);
            assert_eq!(
                costs.storage.current_at_commit.unwrap().publication,
                publication
            );
            assert_eq!(
                costs.storage.retired_before_destroy.unwrap().publication,
                retired
            );
            assert_eq!(costs.storage.retirements_completed, 0);
            assert_eq!(costs.storage.pending_or_failed_retirements, 1);
        } else {
            assert_eq!(costs.storage, super::WindowUiStorageObservations::default());
        }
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
        let authority = crate::publication::acquire_window_ui_authority_for_test(&mut app);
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
        let authority = crate::publication::acquire_window_ui_authority_for_test(&mut app);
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
        let authority = crate::publication::acquire_window_ui_authority_for_test(&mut app);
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
