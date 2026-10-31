use std::collections::{HashMap, HashSet};
use std::marker::PhantomData;
use std::panic::Location;
use std::sync::Arc;

use fret_core::{AppWindowId, Rect};
use fret_runtime::entity::{Entity, EntityError, EntityId};
use fret_runtime::resource::{ResourceError, ScopeId};
use fret_runtime::subscription::SubscriptionError;
use fret_runtime::task::TaskError;
use fret_runtime::window_publication::{
    InitialWindowRootPlacement, PendingWindowHandler, PendingWindowSubscription,
    SealedViewRenderAttempt, ViewPlacementId, ViewRenderAttempt, WindowPlacementAuthoringRoute,
    WindowPublicationDraft, WindowPublicationError, WindowPublicationId,
};

use crate::element::{
    AnyElement, ElementKind, ImageProps, ManagedSurfaceProps, ScrollContentTransformProps,
    ScrollProps, SelectableTextProps, StyledTextProps, SvgIconProps, SvgImageProps, TextProps,
    ViewportSurfaceProps,
};
use crate::element_key::CanonicalElementKeyIdentity;
use crate::elements::{ElementContext, ElementContextAccess, GlobalElementId, WindowElementState};
use crate::interaction_snapshot::{
    InteractionIdentityLineage, InteractionPlacement, InteractionTargetCatalog,
    ViewPlacementElementIndex,
};
use crate::view::{View, ViewCx, ViewRenderCore};
use crate::virtual_list::VirtualWindowRenderSeed;

mod activation;
mod handler;
#[doc(hidden)]
pub mod overlay;
mod pressable;
mod text_input;

pub use crate::element_key::{ElementKey, IntoElementKey};
pub use activation::{ActionFailure, ActivateOutcome};
pub(crate) use handler::{
    ACTIVATE_HANDLER_KIND, OVERLAY_DISMISS_HANDLER_KIND, StatelessActionInvocation,
    TEXT_EDIT_HANDLER_KIND, UiHandlerAdvertisement, UiHandlerBinding, UiHandlerKind,
};
pub use handler::{Listener, OverlayDismissReason, TextEdit};
pub use pressable::{Pressable, pressable};
pub use text_input::{TextInput, text_input};

/// Failure while building or resolving one detached Window UI publication.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum AuthoringError {
    #[error("ordinary text input {element:?} requires a controlled value source")]
    TextInputRequiresControlledSource { element: GlobalElementId },
    #[error("controlled text custody cannot continue safely in Window {window:?}")]
    ControlledTextContinuationRejected { window: AppWindowId },
    #[error("writable controlled text input {element:?} requires one View edit listener")]
    MissingTextEditHandler { element: GlobalElementId },
    #[error(transparent)]
    WindowPublication(#[from] WindowPublicationError),
    #[error(transparent)]
    Entity(#[from] EntityError),
    #[error("Resource reads from a stateless component require an enclosing View")]
    ComponentOutsideView,
    #[error("element occurrence {element:?} emitted no root; use Fragment for an empty result")]
    MissingElementOutput { element: GlobalElementId },
    #[error("element occurrence {element:?} emitted multiple roots without an explicit Fragment")]
    MultipleElementOutput { element: GlobalElementId },
    #[error("element occurrence {element:?} contains more than one Entity-backed View")]
    DuplicateViewOccurrence { element: GlobalElementId },
    #[doc(hidden)]
    #[error("initial Window root Entity {entity:?} was not lowered at its designated occurrence")]
    InitialWindowRootNotConsumed { entity: EntityId },
    #[doc(hidden)]
    #[error(
        "initial Window root occurrence {element:?} expected Entity {expected:?}, but received Entity {actual:?}"
    )]
    InitialWindowRootEntityMismatch {
        element: GlobalElementId,
        expected: EntityId,
        actual: EntityId,
    },
    #[doc(hidden)]
    #[error(
        "initial Window root Entity {entity:?} was lowered more than once at occurrence {element:?}"
    )]
    InitialWindowRootAlreadyConsumed {
        element: GlobalElementId,
        entity: EntityId,
    },
    #[error("element identity {element:?} occurs more than once in one Window publication")]
    DuplicateElementId { element: GlobalElementId },
    #[error(
        "duplicate dynamic child key at {file}:{line}:{column}: fingerprint {fingerprint:#018x}, first index {first_index}, duplicate index {duplicate_index}"
    )]
    DuplicateElementKey {
        file: Arc<str>,
        line: u32,
        column: u32,
        fingerprint: u64,
        first_index: usize,
        duplicate_index: usize,
    },
    #[error(
        "canonical dynamic child identity collision at {file}:{line}:{column}: requested fingerprint {fingerprint:#018x} conflicts with fingerprint {conflicting_fingerprint:#018x}"
    )]
    ElementKeyCollision {
        file: Arc<str>,
        line: u32,
        column: u32,
        fingerprint: u64,
        conflicting_fingerprint: u64,
    },
    #[error("a virtual list can only be lowered inside an enclosing View placement")]
    VirtualListOutsideView,
    #[error("element occurrence {element:?} binds more than one virtual list product")]
    DuplicateVirtualListBinding { element: GlobalElementId },
    #[error("invalid virtual-list specification: {reason}")]
    InvalidVirtualListSpec { reason: &'static str },
    #[doc(hidden)]
    #[error("virtual-list placement {placement:?} has no exact publication receiver state")]
    VirtualListReceiverStateMismatch { placement: ViewPlacementId },
    #[error("runtime publication {publication:?} has no matching UI product")]
    MissingWindowPublication { publication: WindowPublicationId },
    #[doc(hidden)]
    #[error("the kernel environment for Window {window:?} is stale")]
    StaleWindowEnvironment { window: AppWindowId },
    #[doc(hidden)]
    #[error("the physical publication for Window {window:?} requires current layout")]
    PhysicalWindowLayoutPending { window: AppWindowId },
    #[error("unable to reserve storage for another Window UI publication")]
    PublicationCapacity,
    #[error("this Window UI runtime has already shut down")]
    UiRuntimeShutdown,
    #[error("a View listener can only bind while lowering its enclosing View output")]
    ListenerOutsideView,
    #[error("a View listener was bound outside the render attempt that created it")]
    ListenerAttemptMismatch,
    #[error("element occurrence {element:?} binds the same handler kind more than once")]
    DuplicateHandlerBinding { element: GlobalElementId },
    #[error("unable to address another handler in this Window UI publication")]
    HandlerBindingCapacity,
    #[error("runtime handler bindings do not match the lowered UI advertisements")]
    HandlerBindingMismatch,
    #[error(
        "activation failed in Window {window:?}, publication {publication:?}, target {target:?}: {failure}"
    )]
    ActionFailed {
        window: AppWindowId,
        publication: WindowPublicationId,
        target: GlobalElementId,
        failure: ActionFailure,
    },
    #[error(
        "activation encountered a recovery-grade Entity failure in Window {window:?}, publication {publication:?}, target {target:?}: {error}"
    )]
    ActionEntityRuntimeRestartRequired {
        window: AppWindowId,
        publication: WindowPublicationId,
        target: GlobalElementId,
        error: EntityError,
    },
    #[error(
        "activation encountered a recovery-grade Resource failure in Window {window:?}, publication {publication:?}, target {target:?}: {error}"
    )]
    ActionResourceRuntimeRestartRequired {
        window: AppWindowId,
        publication: WindowPublicationId,
        target: GlobalElementId,
        error: ResourceError,
    },
    #[error(
        "activation encountered a recovery-grade Task failure in Window {window:?}, publication {publication:?}, target {target:?}: {error}"
    )]
    ActionTaskRuntimeRestartRequired {
        window: AppWindowId,
        publication: WindowPublicationId,
        target: GlobalElementId,
        error: TaskError,
    },
    #[error(
        "activation encountered a recovery-grade Subscription failure in Window {window:?}, publication {publication:?}, target {target:?}: {error}"
    )]
    ActionSubscriptionRuntimeRestartRequired {
        window: AppWindowId,
        publication: WindowPublicationId,
        target: GlobalElementId,
        error: SubscriptionError,
    },
    #[error(
        "activation request draining failed in Window {window:?}, publication {publication:?}, target {target:?}; supervised restart is required"
    )]
    ActionRequestDrainRestartRequired {
        window: AppWindowId,
        publication: WindowPublicationId,
        target: GlobalElementId,
    },
    #[error(
        "Window UI publication {publication:?} committed, but Window Subscription activation requires a supervised restart"
    )]
    WindowSubscriptionActivationRestartRequired { publication: WindowPublicationId },
    #[error(
        "Window UI publication {publication:?} committed, but retired publication {retired:?} failed cleanup and requires a supervised restart"
    )]
    WindowPublicationRetirementRestartRequired {
        publication: WindowPublicationId,
        retired: WindowPublicationId,
    },
    #[error(
        "Window UI publication {publication:?} committed, but placement {placement:?} authoring-route transfer requires a supervised restart"
    )]
    WindowPlacementAuthoringRouteRestartRequired {
        publication: WindowPublicationId,
        placement: ViewPlacementId,
    },
}

impl AuthoringError {
    pub(crate) const fn preserves_committed_restart_outcome(&self) -> bool {
        matches!(
            self,
            Self::WindowSubscriptionActivationRestartRequired { .. }
                | Self::WindowPublicationRetirementRestartRequired { .. }
                | Self::WindowPlacementAuthoringRouteRestartRequired { .. }
                | Self::ActionRequestDrainRestartRequired { .. }
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ViewPlacementBinding {
    pub(crate) entity: EntityId,
    pub(crate) placement: ViewPlacementId,
}

impl ViewPlacementBinding {
    pub(crate) const fn retained_product_is_code_free(&self) -> bool {
        let Self {
            entity: _,
            placement: _,
        } = self;
        true
    }
}

/// Code-free authoring context required to re-enter one exact View placement occurrence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ViewPlacementAuthoringSeed {
    pub(crate) publication: WindowPublicationId,
    pub(crate) window_scope: ScopeId,
    pub(crate) element: GlobalElementId,
    pub(crate) binding: ViewPlacementBinding,
    pub(crate) context_placement: InteractionPlacement,
    pub(crate) context_lineage: InteractionIdentityLineage,
}

impl ViewPlacementAuthoringSeed {
    pub(crate) fn retained_product_is_code_free(&self) -> bool {
        let Self {
            publication: _,
            window_scope: _,
            element: _,
            binding,
            context_placement,
            context_lineage,
        } = self;
        binding.retained_product_is_code_free()
            && context_placement.retained_product_is_code_free()
            && context_lineage.retained_product_is_code_free()
    }

    pub(crate) fn matches_current_product(
        &self,
        publication: WindowPublicationId,
        window_scope: ScopeId,
        placements: &HashMap<GlobalElementId, ViewPlacementBinding>,
        interaction_targets: &InteractionTargetCatalog,
    ) -> bool {
        self.publication == publication
            && self.window_scope == window_scope
            && placements.get(&self.element) == Some(&self.binding)
            && interaction_targets.contains_exact_authoring_context(
                self.element,
                self.context_placement,
                &self.context_lineage,
            )
    }
}

pub(crate) fn placement_authoring_catalog_is_exact(
    publication: WindowPublicationId,
    window_scope: ScopeId,
    placements: &HashMap<GlobalElementId, ViewPlacementBinding>,
    seeds: &HashMap<ViewPlacementId, ViewPlacementAuthoringSeed>,
    interaction_targets: &InteractionTargetCatalog,
) -> bool {
    placements.len() == seeds.len()
        && seeds.iter().all(|(placement, seed)| {
            seed.binding.placement == *placement
                && seed.matches_current_product(
                    publication,
                    window_scope,
                    placements,
                    interaction_targets,
                )
        })
        && seeds.iter().all(|(placement, _)| {
            let mut cursor = *placement;
            for _ in 0..=seeds.len() {
                let Some(cursor_seed) = seeds.get(&cursor) else {
                    return false;
                };
                match cursor_seed.context_placement {
                    InteractionPlacement::WindowRoot => return true,
                    InteractionPlacement::View(parent) if parent != cursor => cursor = parent,
                    InteractionPlacement::View(_) => return false,
                }
            }
            false
        })
}

fn placement_authoring_patch_catalog_is_exact(
    publication: WindowPublicationId,
    window_scope: ScopeId,
    root: ViewPlacementId,
    placements: &HashMap<GlobalElementId, ViewPlacementBinding>,
    seeds: &HashMap<ViewPlacementId, ViewPlacementAuthoringSeed>,
    interaction_targets: &InteractionTargetCatalog,
) -> bool {
    placements.len() == seeds.len()
        && seeds.contains_key(&root)
        && seeds.iter().all(|(placement, seed)| {
            seed.binding.placement == *placement
                && seed.matches_current_product(
                    publication,
                    window_scope,
                    placements,
                    interaction_targets,
                )
        })
        && seeds.iter().all(|(placement, _)| {
            let mut cursor = *placement;
            for _ in 0..=seeds.len() {
                if cursor == root {
                    return true;
                }
                let Some(seed) = seeds.get(&cursor) else {
                    return false;
                };
                match seed.context_placement {
                    InteractionPlacement::View(parent) if parent != cursor => cursor = parent,
                    InteractionPlacement::WindowRoot | InteractionPlacement::View(_) => {
                        return false;
                    }
                }
            }
            false
        })
}

/// Borrowed, code-free authority for one exact current UI publication.
///
/// Production code obtains this only from the current `WindowUiPublication`; the patch authoring
/// path never accepts independently supplied seed, placement, lineage, key, or VirtualList maps.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) struct CurrentPlacementAuthoringSnapshot<'current> {
    publication: WindowPublicationId,
    window_scope: ScopeId,
    placements: &'current HashMap<GlobalElementId, ViewPlacementBinding>,
    seeds: &'current HashMap<ViewPlacementId, ViewPlacementAuthoringSeed>,
    key_identities: &'current HashMap<GlobalElementId, CanonicalElementKeyIdentity>,
    virtual_window_seeds: HashMap<GlobalElementId, VirtualWindowRenderSeed>,
}

#[cfg_attr(not(test), allow(dead_code))]
impl<'current> CurrentPlacementAuthoringSnapshot<'current> {
    pub(crate) fn new(
        publication: WindowPublicationId,
        window_scope: ScopeId,
        placements: &'current HashMap<GlobalElementId, ViewPlacementBinding>,
        seeds: &'current HashMap<ViewPlacementId, ViewPlacementAuthoringSeed>,
        interaction_targets: &'current InteractionTargetCatalog,
        key_identities: &'current HashMap<GlobalElementId, CanonicalElementKeyIdentity>,
        virtual_window_seeds: HashMap<GlobalElementId, VirtualWindowRenderSeed>,
        _seal: crate::publication::PlacementAuthoringSnapshotSeal,
    ) -> Result<Self, AuthoringError> {
        Self::new_inner(
            publication,
            window_scope,
            placements,
            seeds,
            interaction_targets,
            key_identities,
            virtual_window_seeds,
        )
    }

    #[cfg(test)]
    pub(crate) fn new_for_test(
        publication: WindowPublicationId,
        window_scope: ScopeId,
        placements: &'current HashMap<GlobalElementId, ViewPlacementBinding>,
        seeds: &'current HashMap<ViewPlacementId, ViewPlacementAuthoringSeed>,
        interaction_targets: &'current InteractionTargetCatalog,
        key_identities: &'current HashMap<GlobalElementId, CanonicalElementKeyIdentity>,
        virtual_window_seeds: HashMap<GlobalElementId, VirtualWindowRenderSeed>,
    ) -> Result<Self, AuthoringError> {
        Self::new_inner(
            publication,
            window_scope,
            placements,
            seeds,
            interaction_targets,
            key_identities,
            virtual_window_seeds,
        )
    }

    fn new_inner(
        publication: WindowPublicationId,
        window_scope: ScopeId,
        placements: &'current HashMap<GlobalElementId, ViewPlacementBinding>,
        seeds: &'current HashMap<ViewPlacementId, ViewPlacementAuthoringSeed>,
        interaction_targets: &'current InteractionTargetCatalog,
        key_identities: &'current HashMap<GlobalElementId, CanonicalElementKeyIdentity>,
        virtual_window_seeds: HashMap<GlobalElementId, VirtualWindowRenderSeed>,
    ) -> Result<Self, AuthoringError> {
        if !placement_authoring_catalog_is_exact(
            publication,
            window_scope,
            placements,
            seeds,
            interaction_targets,
        ) {
            return Err(WindowPublicationError::PlacementPlanMismatch { publication }.into());
        }
        Ok(Self {
            publication,
            window_scope,
            placements,
            seeds,
            key_identities,
            virtual_window_seeds,
        })
    }

    fn seed(
        &self,
        placement: ViewPlacementId,
    ) -> Result<&ViewPlacementAuthoringSeed, AuthoringError> {
        self.seeds.get(&placement).ok_or_else(|| {
            WindowPublicationError::PlacementPlanMismatch {
                publication: self.publication,
            }
            .into()
        })
    }

    fn placement_descends_from(
        &self,
        mut placement: ViewPlacementId,
        root: ViewPlacementId,
    ) -> bool {
        for _ in 0..=self.seeds.len() {
            if placement == root {
                return true;
            }
            let Some(seed) = self.seeds.get(&placement) else {
                return false;
            };
            match seed.context_placement {
                InteractionPlacement::WindowRoot => return false,
                InteractionPlacement::View(parent) => placement = parent,
            }
        }
        false
    }

    fn source_closure(
        &self,
        root: ViewPlacementId,
    ) -> Result<PlacementAuthoringSourceClosure, AuthoringError> {
        self.seed(root)?;
        let mut placements = HashMap::new();
        placements
            .try_reserve(self.placements.len())
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        let mut ordered_by_element = Vec::new();
        ordered_by_element
            .try_reserve_exact(self.placements.len())
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        for (&element, &binding) in self.placements {
            if self.placement_descends_from(binding.placement, root) {
                placements.insert(element, binding);
                ordered_by_element.push((element.0, binding.placement));
            }
        }
        ordered_by_element.sort_unstable_by_key(|(element, _)| *element);
        let mut ordered = Vec::new();
        ordered
            .try_reserve_exact(ordered_by_element.len())
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        ordered.extend(
            ordered_by_element
                .into_iter()
                .map(|(_, placement)| placement),
        );
        Ok(PlacementAuthoringSourceClosure {
            placements,
            ordered,
        })
    }

    pub(crate) fn covers_complete_window(
        &self,
        root: ViewPlacementId,
    ) -> Result<bool, AuthoringError> {
        Ok(self.source_closure(root)?.ordered.len() == self.placements.len())
    }

    /// Returns the deterministic current placement closure rooted at one exact placement.
    ///
    /// Publication composition uses this before invoking author code so it can prove that the
    /// preserved UI shell contains one exact hole and no source-owned element outside that hole.
    pub(crate) fn source_placement_ids(
        &self,
        root: ViewPlacementId,
    ) -> Result<Vec<ViewPlacementId>, AuthoringError> {
        Ok(self.source_closure(root)?.ordered)
    }

    /// Finds the smallest deterministic current placement closure covering one invalidation batch.
    pub(crate) fn smallest_covering_source_closure(
        &self,
        invalidated: &[ViewPlacementId],
    ) -> Result<Option<(ViewPlacementId, Vec<ViewPlacementId>)>, AuthoringError> {
        if invalidated.is_empty() {
            return Ok(None);
        }
        let mut candidates = Vec::new();
        candidates
            .try_reserve_exact(self.seeds.len())
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        for (&placement, seed) in self.seeds {
            let closure = self.source_closure(placement)?.ordered;
            if invalidated
                .iter()
                .all(|invalidated| closure.contains(invalidated))
            {
                candidates.push((closure.len(), seed.element.0, placement, closure));
            }
        }
        candidates.sort_unstable_by_key(|(count, element, _, _)| (*count, *element));
        Ok(candidates
            .into_iter()
            .next()
            .map(|(_, _, placement, closure)| (placement, closure)))
    }
}

struct PlacementAuthoringSourceClosure {
    placements: HashMap<GlobalElementId, ViewPlacementBinding>,
    ordered: Vec<ViewPlacementId>,
}

pub(crate) struct WindowLoweringProduct {
    pub(crate) elements: Vec<AnyElement>,
    pub(crate) overlays: Vec<WindowOverlayLowering>,
    pub(crate) placements: HashMap<GlobalElementId, ViewPlacementBinding>,
    pub(crate) virtual_windows: HashMap<GlobalElementId, crate::virtual_list::VirtualWindowProduct>,
    pub(crate) view_placement_elements: ViewPlacementElementIndex,
    pub(crate) interaction_targets: InteractionTargetCatalog,
    pub(crate) attempts: Vec<SealedViewRenderAttempt>,
    pub(crate) pending_handlers: Vec<PendingWindowHandler>,
    pub(crate) pending_subscriptions: Vec<PendingWindowSubscription>,
    pub(crate) handler_advertisements: Vec<UiHandlerAdvertisement>,
    pub(crate) placement_authoring_seeds: HashMap<ViewPlacementId, ViewPlacementAuthoringSeed>,
    pub(crate) placement_authoring_routes:
        HashMap<ViewPlacementId, CountedViewPlacementAuthoringRoute>,
}

/// One detached placement-local authoring result that has not entered publication commit.
///
/// This product holds the current route by exclusive borrow and owns only fresh nested routes plus
/// frame-local candidate state, so dropping it cannot replace the current Window head.
#[must_use = "a prepared placement patch must be composed or explicitly discarded"]
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) struct PreparedPlacementAuthoringPatch<'route, 'draft> {
    root_route: &'route mut CountedViewPlacementAuthoringRoute,
    _draft: &'draft WindowPublicationDraft,
    source_publication: WindowPublicationId,
    target_publication: WindowPublicationId,
    window_scope: ScopeId,
    environment: crate::environment::PublishedEnvironment,
    bounds: Rect,
    root_element: GlobalElementId,
    root_binding: ViewPlacementBinding,
    root_context_placement: InteractionPlacement,
    source_placements: Vec<ViewPlacementId>,
    rebuilt: Vec<ViewPlacementId>,
    new: Vec<ViewPlacementId>,
    retired: Vec<ViewPlacementId>,
    element_state: WindowElementState,
    lowering: WindowLoweringProduct,
}

/// One placement patch whose source closure is the complete current Window placement set.
///
/// This is sufficient to mount a complete detached Window product without executing the counted
/// Window-root route. The caller still owns the reused root placement route and must keep it
/// source-anchored until a later runtime head commit authorizes reanchoring.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) struct CompleteWindowPlacementLowering<'route, 'draft> {
    pub(crate) root_route: &'route mut CountedViewPlacementAuthoringRoute,
    pub(crate) draft: &'draft WindowPublicationDraft,
    pub(crate) source_publication: WindowPublicationId,
    pub(crate) target_publication: WindowPublicationId,
    pub(crate) window_scope: ScopeId,
    pub(crate) environment: crate::environment::PublishedEnvironment,
    pub(crate) bounds: Rect,
    pub(crate) root_element: GlobalElementId,
    pub(crate) root_binding: ViewPlacementBinding,
    pub(crate) rebuilt: Vec<ViewPlacementId>,
    pub(crate) new: Vec<ViewPlacementId>,
    pub(crate) retired: Vec<ViewPlacementId>,
    pub(crate) element_state: WindowElementState,
    pub(crate) lowering: WindowLoweringProduct,
}

/// One exact placement-local lowering whose untouched siblings require shell composition.
///
/// The source closure remains explicit so the UI composer can prove that its preserved shell and
/// the route-produced replacement describe the same current product partition.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) struct PartialWindowPlacementLowering<'route, 'draft> {
    pub(crate) root_route: &'route mut CountedViewPlacementAuthoringRoute,
    pub(crate) draft: &'draft WindowPublicationDraft,
    pub(crate) source_publication: WindowPublicationId,
    pub(crate) target_publication: WindowPublicationId,
    pub(crate) window_scope: ScopeId,
    pub(crate) environment: crate::environment::PublishedEnvironment,
    pub(crate) bounds: Rect,
    pub(crate) root_element: GlobalElementId,
    pub(crate) root_binding: ViewPlacementBinding,
    pub(crate) source_placements: Vec<ViewPlacementId>,
    pub(crate) rebuilt: Vec<ViewPlacementId>,
    pub(crate) new: Vec<ViewPlacementId>,
    pub(crate) retired: Vec<ViewPlacementId>,
    pub(crate) element_state: WindowElementState,
    pub(crate) lowering: WindowLoweringProduct,
}

#[cfg_attr(not(test), allow(dead_code))]
impl<'route, 'draft> PreparedPlacementAuthoringPatch<'route, 'draft> {
    pub(crate) const fn source_publication(&self) -> WindowPublicationId {
        self.source_publication
    }

    pub(crate) const fn target_publication(&self) -> WindowPublicationId {
        self.target_publication
    }

    pub(crate) const fn window_scope(&self) -> ScopeId {
        self.window_scope
    }

    pub(crate) const fn root_element(&self) -> GlobalElementId {
        self.root_element
    }

    pub(crate) const fn root_binding(&self) -> ViewPlacementBinding {
        self.root_binding
    }

    pub(crate) fn root_route(&self) -> &CountedViewPlacementAuthoringRoute {
        self.root_route
    }

    pub(crate) fn rebuilt(&self) -> &[ViewPlacementId] {
        &self.rebuilt
    }

    pub(crate) fn new_placements(&self) -> &[ViewPlacementId] {
        &self.new
    }

    pub(crate) fn retired(&self) -> &[ViewPlacementId] {
        &self.retired
    }

    pub(crate) fn lowering(&self) -> &WindowLoweringProduct {
        &self.lowering
    }

    /// Converts this patch only when it replaces the complete current Window placement closure.
    ///
    /// Nested placement patches deliberately reject here. Their preserved sibling UI products
    /// require the later move-only product-transfer composer; treating them as a complete Window
    /// would silently drop otherwise current UI state.
    pub(crate) fn into_complete_window_lowering(
        self,
        current_placement_count: usize,
    ) -> Result<CompleteWindowPlacementLowering<'route, 'draft>, AuthoringError> {
        if self.root_context_placement != InteractionPlacement::WindowRoot
            || self.source_placements.len() != current_placement_count
            || self.rebuilt.len() + self.retired.len() != self.source_placements.len()
            || !self.rebuilt.contains(&self.root_binding.placement)
        {
            return Err(WindowPublicationError::PlacementPlanMismatch {
                publication: self.target_publication,
            }
            .into());
        }
        Ok(CompleteWindowPlacementLowering {
            root_route: self.root_route,
            draft: self._draft,
            source_publication: self.source_publication,
            target_publication: self.target_publication,
            window_scope: self.window_scope,
            environment: self.environment,
            bounds: self.bounds,
            root_element: self.root_element,
            root_binding: self.root_binding,
            rebuilt: self.rebuilt,
            new: self.new,
            retired: self.retired,
            element_state: self.element_state,
            lowering: self.lowering,
        })
    }

    /// Converts a nested patch only when it consumes the shell's exact source closure.
    pub(crate) fn into_partial_window_lowering(
        self,
        expected_source_placements: &[ViewPlacementId],
    ) -> Result<PartialWindowPlacementLowering<'route, 'draft>, AuthoringError> {
        if !matches!(self.root_context_placement, InteractionPlacement::View(_))
            || self.source_placements != expected_source_placements
            || self.rebuilt.len() + self.retired.len() != self.source_placements.len()
            || !self.rebuilt.contains(&self.root_binding.placement)
        {
            return Err(WindowPublicationError::PlacementPlanMismatch {
                publication: self.target_publication,
            }
            .into());
        }
        Ok(PartialWindowPlacementLowering {
            root_route: self.root_route,
            draft: self._draft,
            source_publication: self.source_publication,
            target_publication: self.target_publication,
            window_scope: self.window_scope,
            environment: self.environment,
            bounds: self.bounds,
            root_element: self.root_element,
            root_binding: self.root_binding,
            source_placements: self.source_placements,
            rebuilt: self.rebuilt,
            new: self.new,
            retired: self.retired,
            element_state: self.element_state,
            lowering: self.lowering,
        })
    }

    #[cfg(test)]
    pub(crate) fn element_state_for_test(&self) -> &WindowElementState {
        &self.element_state
    }
}

pub(crate) type CountedViewPlacementAuthoringRoute =
    WindowPlacementAuthoringRoute<Box<dyn ViewPlacementAuthoring>>;

pub(crate) trait ViewPlacementAuthoring {
    fn render(
        &mut self,
        attempt: ViewRenderAttempt,
        elements: &mut dyn ElementContextAccess<'_>,
        build: &mut ViewBuildState<'_>,
        output: &mut ElementOutput<'_>,
    ) -> Result<(), AuthoringError>;
}

struct TypedViewPlacementAuthoring<V: View> {
    _view: PhantomData<fn() -> V>,
}

impl<V: View> ViewPlacementAuthoring for TypedViewPlacementAuthoring<V> {
    fn render(
        &mut self,
        attempt: ViewRenderAttempt,
        elements: &mut dyn ElementContextAccess<'_>,
        build: &mut ViewBuildState<'_>,
        output: &mut ElementOutput<'_>,
    ) -> Result<(), AuthoringError> {
        let elements = elements.elements();
        let placement = attempt.id().placement_id();
        let mut view_cx = ViewCx::new(attempt)?;
        let owner_reader = view_cx.owner_reader();
        let view_output = owner_reader.read::<V, _>(|view| view.render(&mut view_cx))?;
        build.active_cores.push(view_cx.into_core());
        elements.with_interaction_view_placement(placement, |elements| {
            elements.framework_scope("fret-ui.view-output.v1", |elements| {
                ElementLoweringCx::new(elements, build).lower_forward(view_output, output);
            });
        });
        let core = build
            .active_cores
            .pop()
            .expect("a View output must retain its render core until lowering completes");
        if build.error.is_none() {
            let (attempt, pending_subscriptions) = core.seal();
            build.attempts.push(attempt);
            build.pending_subscriptions.extend(pending_subscriptions);
        }
        Ok(())
    }
}

pub(crate) struct WindowOverlayLowering {
    pub(crate) backdrop_root: GlobalElementId,
    pub(crate) backdrop_elements: Vec<AnyElement>,
    pub(crate) content_root: GlobalElementId,
    pub(crate) content_elements: Vec<AnyElement>,
    pub(crate) restore_focus_scope: GlobalElementId,
    pub(crate) dismiss_on_escape: bool,
    pub(crate) dismiss_on_outside_press: bool,
}

pub(crate) struct ViewBuildState<'draft> {
    draft: &'draft WindowPublicationDraft,
    current_placements: &'draft HashMap<GlobalElementId, ViewPlacementBinding>,
    current_key_identities: &'draft HashMap<GlobalElementId, CanonicalElementKeyIdentity>,
    candidate_placements: HashMap<GlobalElementId, ViewPlacementBinding>,
    virtual_windows: HashMap<GlobalElementId, crate::virtual_list::VirtualWindowProduct>,
    candidate_key_identities: HashMap<GlobalElementId, (CanonicalElementKeyIdentity, usize)>,
    attempts: Vec<SealedViewRenderAttempt>,
    active_cores: Vec<ViewRenderCore>,
    pending_handlers: Vec<PendingWindowHandler>,
    pending_subscriptions: Vec<PendingWindowSubscription>,
    handler_advertisements: Vec<UiHandlerAdvertisement>,
    placement_authoring_seeds: HashMap<ViewPlacementId, ViewPlacementAuthoringSeed>,
    placement_authoring_routes: HashMap<ViewPlacementId, CountedViewPlacementAuthoringRoute>,
    handler_keys: HashSet<(GlobalElementId, UiHandlerKind)>,
    overlays: Vec<WindowOverlayLowering>,
    initial_root: Option<InitialWindowRootLowering>,
    error: Option<AuthoringError>,
}

struct InitialWindowRootLowering {
    entity: EntityId,
    element: Option<GlobalElementId>,
    placement: ViewPlacementId,
    attempt: Option<ViewRenderAttempt>,
}

impl InitialWindowRootLowering {
    fn new(entity: EntityId, attempt: ViewRenderAttempt) -> Self {
        Self {
            entity,
            element: None,
            placement: attempt.id().placement_id(),
            attempt: Some(attempt),
        }
    }

    fn designate(&mut self, element: GlobalElementId) {
        let previous = self.element.replace(element);
        debug_assert!(
            previous.is_none(),
            "an initial Window root lowering has exactly one designated occurrence"
        );
    }

    fn take_attempt(
        &mut self,
        element: GlobalElementId,
        entity: EntityId,
    ) -> Result<Option<(ViewPlacementId, ViewRenderAttempt)>, AuthoringError> {
        if self.element != Some(element) {
            return Ok(None);
        }
        if entity != self.entity {
            return Err(AuthoringError::InitialWindowRootEntityMismatch {
                element,
                expected: self.entity,
                actual: entity,
            });
        }
        self.attempt
            .take()
            .map(|attempt| Some((self.placement, attempt)))
            .ok_or(AuthoringError::InitialWindowRootAlreadyConsumed {
                element,
                entity: self.entity,
            })
    }

    fn finish(&self) -> Result<(), AuthoringError> {
        if self.attempt.is_some() {
            Err(AuthoringError::InitialWindowRootNotConsumed {
                entity: self.entity,
            })
        } else {
            Ok(())
        }
    }
}

impl<'draft> ViewBuildState<'draft> {
    fn new(
        draft: &'draft WindowPublicationDraft,
        current_placements: &'draft HashMap<GlobalElementId, ViewPlacementBinding>,
        current_key_identities: &'draft HashMap<GlobalElementId, CanonicalElementKeyIdentity>,
    ) -> Self {
        Self {
            draft,
            current_placements,
            current_key_identities,
            candidate_placements: HashMap::new(),
            virtual_windows: HashMap::new(),
            candidate_key_identities: HashMap::new(),
            attempts: Vec::new(),
            active_cores: Vec::new(),
            pending_handlers: Vec::new(),
            pending_subscriptions: Vec::new(),
            handler_advertisements: Vec::new(),
            placement_authoring_seeds: HashMap::new(),
            placement_authoring_routes: HashMap::new(),
            handler_keys: HashSet::new(),
            overlays: Vec::new(),
            initial_root: None,
            error: None,
        }
    }

    fn new_with_initial_root(
        draft: &'draft WindowPublicationDraft,
        current_placements: &'draft HashMap<GlobalElementId, ViewPlacementBinding>,
        current_key_identities: &'draft HashMap<GlobalElementId, CanonicalElementKeyIdentity>,
        entity: EntityId,
        attempt: ViewRenderAttempt,
    ) -> Self {
        let mut state = Self::new(draft, current_placements, current_key_identities);
        state.initial_root = Some(InitialWindowRootLowering::new(entity, attempt));
        state
    }

    fn designate_initial_root(&mut self, element: GlobalElementId) {
        self.initial_root
            .as_mut()
            .expect("an initial Window root build retains its lowering admission")
            .designate(element);
    }

    fn finish_initial_root(&mut self) {
        if self.error.is_none()
            && let Some(initial_root) = self.initial_root.as_ref()
            && let Err(error) = initial_root.finish()
        {
            self.fail(error);
        }
    }

    fn fail(&mut self, error: AuthoringError) {
        if self.error.is_none() {
            self.error = Some(error);
        }
    }

    fn admit_key_identity(
        &mut self,
        callsite: &'static Location<'static>,
        element: GlobalElementId,
        identity: CanonicalElementKeyIdentity,
        index: usize,
    ) -> Result<(), AuthoringError> {
        if let Some(current) = self.current_key_identities.get(&element)
            && current != &identity
        {
            return Err(AuthoringError::ElementKeyCollision {
                file: Arc::from(callsite.file()),
                line: callsite.line(),
                column: callsite.column(),
                fingerprint: identity.key().fingerprint(),
                conflicting_fingerprint: current.key().fingerprint(),
            });
        }
        if let Some((existing, first_index)) = self.candidate_key_identities.get(&element) {
            if existing == &identity {
                return Err(AuthoringError::DuplicateElementKey {
                    file: Arc::from(callsite.file()),
                    line: callsite.line(),
                    column: callsite.column(),
                    fingerprint: identity.key().fingerprint(),
                    first_index: *first_index,
                    duplicate_index: index,
                });
            }
            return Err(AuthoringError::ElementKeyCollision {
                file: Arc::from(callsite.file()),
                line: callsite.line(),
                column: callsite.column(),
                fingerprint: identity.key().fingerprint(),
                conflicting_fingerprint: existing.key().fingerprint(),
            });
        }
        self.candidate_key_identities
            .insert(element, (identity, index));
        Ok(())
    }
}

/// Converts an author-owned value into one typed, frame-local element carrier.
pub trait IntoElement: Sized {
    type Element: Element;

    fn into_element(self) -> Self::Element;
}

/// Advanced frame-local lowering contract.
///
/// Ordinary components implement [`crate::RenderOnce`] instead. Implement this trait only for
/// low-level elements that must participate directly in Fret's lowering phase.
pub trait Element: Sized {
    fn lower(self, cx: &mut ElementLoweringCx<'_, '_, '_>, output: &mut ElementOutput<'_>);
}

/// Hidden frame-local carrier for a fallible render output.
#[doc(hidden)]
pub struct FallibleElement<T>(Result<T, AuthoringError>);

impl<T> IntoElement for Result<T, AuthoringError>
where
    T: IntoElement,
{
    type Element = FallibleElement<T>;

    fn into_element(self) -> Self::Element {
        FallibleElement(self)
    }
}

impl<T> Element for FallibleElement<T>
where
    T: IntoElement,
{
    fn lower(self, cx: &mut ElementLoweringCx<'_, '_, '_>, output: &mut ElementOutput<'_>) {
        match self.0 {
            Ok(value) => cx.lower_forward(value, output),
            Err(error) => cx.fail(error),
        }
    }
}

/// A one-element output sink for advanced frame-local [`Element`] implementations.
///
/// Call [`Self::emit`] exactly once. Multi-root output is reserved for [`Fragment`], which keeps
/// accidental sibling roots from entering a publication through a low-level element.
pub struct ElementOutput<'a> {
    elements: &'a mut Vec<AnyElement>,
    start: usize,
    state: ElementOutputState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ElementOutputState {
    Pending,
    One,
    Fragment,
    Invalid,
}

enum ElementOutputFailure {
    Missing,
    Multiple,
}

impl<'a> ElementOutput<'a> {
    fn new(elements: &'a mut Vec<AnyElement>) -> Self {
        Self {
            start: elements.len(),
            elements,
            state: ElementOutputState::Pending,
        }
    }

    /// Emit the single root produced by this element.
    pub fn emit(&mut self, element: AnyElement) {
        if self.state == ElementOutputState::Pending {
            self.elements.push(element);
            self.state = ElementOutputState::One;
        } else {
            self.state = ElementOutputState::Invalid;
        }
    }

    fn begin_fragment(&mut self) -> Option<&mut Vec<AnyElement>> {
        if self.state == ElementOutputState::Pending {
            self.state = ElementOutputState::Fragment;
            Some(self.elements)
        } else {
            self.state = ElementOutputState::Invalid;
            None
        }
    }

    fn finish(self) -> Result<(), ElementOutputFailure> {
        match self.state {
            ElementOutputState::Pending => Err(ElementOutputFailure::Missing),
            ElementOutputState::Invalid => {
                self.elements.truncate(self.start);
                Err(ElementOutputFailure::Multiple)
            }
            ElementOutputState::One | ElementOutputState::Fragment => Ok(()),
        }
    }
}

/// Advanced access to the current lowering scope.
///
/// This type is deliberately not available through [`crate::ComponentCx`].
pub struct ElementLoweringCx<'cx, 'app, 'draft> {
    elements: &'cx mut ElementContext<'app>,
    build: &'cx mut ViewBuildState<'draft>,
}

impl<'cx, 'app, 'draft> ElementLoweringCx<'cx, 'app, 'draft> {
    fn new(
        elements: &'cx mut ElementContext<'app>,
        build: &'cx mut ViewBuildState<'draft>,
    ) -> Self {
        Self { elements, build }
    }

    pub fn current_id(&self) -> GlobalElementId {
        self.elements.root_id()
    }

    #[cfg(test)]
    pub(crate) fn application_mut_for_test(&mut self) -> &mut fret_runtime::Application {
        self.elements.application_mut()
    }

    pub fn element(&mut self, kind: ElementKind, children: Vec<AnyElement>) -> AnyElement {
        let id = self.current_id();
        if let ElementKind::TextInput(props) = &kind
            && props.controlled_value().is_some()
            && !props.read_only
            && !self
                .build
                .handler_keys
                .contains(&(id, UiHandlerKind::TextEdit))
        {
            self.fail(AuthoringError::MissingTextEditHandler { element: id });
        }
        self.elements.new_any_element(id, kind, children)
    }

    fn fail(&mut self, error: AuthoringError) {
        self.build.fail(error);
    }

    fn has_failed(&self) -> bool {
        self.build.error.is_some()
    }

    pub(crate) fn bind_activate_listener(
        &mut self,
        listener: Listener<crate::action::ActivateReason, Result<ActivateOutcome, ActionFailure>>,
    ) -> bool {
        self.bind_listener(listener, UiHandlerKind::Activate, |listener| {
            Ok(listener.bind_activate())
        })
    }

    pub(crate) fn bind_overlay_dismiss_listener(
        &mut self,
        listener: Listener<OverlayDismissReason, Result<ActivateOutcome, ActionFailure>>,
    ) -> bool {
        self.bind_listener(listener, UiHandlerKind::OverlayDismiss, |listener| {
            Ok(listener.bind_overlay_dismiss())
        })
    }

    pub(crate) fn bind_text_edit_listener(
        &mut self,
        listener: Listener<TextEdit, Result<(), ActionFailure>>,
    ) -> bool {
        self.bind_listener(listener, UiHandlerKind::TextEdit, Listener::bind_text_edit)
    }

    pub(crate) fn reserve_overlay(&mut self, overlay: WindowOverlayLowering) -> usize {
        let index = self.build.overlays.len();
        self.build.overlays.push(overlay);
        index
    }

    fn bind_listener<P: 'static, R: 'static>(
        &mut self,
        listener: Listener<P, R>,
        kind: UiHandlerKind,
        bind: impl FnOnce(Listener<P, R>) -> Result<PendingWindowHandler, AuthoringError>,
    ) -> bool {
        if let Some(listener_attempt) = listener.attempt_id() {
            let Some(attempt) = self
                .build
                .active_cores
                .last()
                .map(ViewRenderCore::attempt_id)
            else {
                self.build.fail(AuthoringError::ListenerOutsideView);
                return false;
            };
            if listener_attempt != attempt {
                self.build.fail(AuthoringError::ListenerAttemptMismatch);
                return false;
            }
        }
        let element = self.current_id();
        if !self.build.handler_keys.insert((element, kind)) {
            self.build
                .fail(AuthoringError::DuplicateHandlerBinding { element });
            return false;
        }
        if u32::try_from(self.build.pending_handlers.len()).is_err() {
            self.build.fail(AuthoringError::HandlerBindingCapacity);
            return false;
        }
        let site = listener.site_id();
        let pending = match bind(listener) {
            Ok(pending) => pending,
            Err(error) => {
                self.build.fail(error);
                return false;
            }
        };
        self.build.pending_handlers.push(pending);
        self.build
            .handler_advertisements
            .push(UiHandlerAdvertisement {
                element,
                kind,
                site,
            });
        true
    }

    pub(crate) fn lower_current<T>(&mut self, value: T, elements: &mut Vec<AnyElement>)
    where
        T: IntoElement,
    {
        if self.build.error.is_some() {
            return;
        }
        let element = self.current_id();
        let mut output = ElementOutput::new(elements);
        value.into_element().lower(self, &mut output);
        let failure = output.finish().err();
        if self.build.error.is_none() {
            match failure {
                Some(ElementOutputFailure::Missing) => {
                    self.build
                        .fail(AuthoringError::MissingElementOutput { element });
                }
                Some(ElementOutputFailure::Multiple) => {
                    self.build
                        .fail(AuthoringError::MultipleElementOutput { element });
                }
                None => {}
            }
        }
    }

    pub(crate) fn lower_forward<T>(&mut self, value: T, output: &mut ElementOutput<'_>)
    where
        T: IntoElement,
    {
        if self.build.error.is_none() {
            value.into_element().lower(self, output);
        }
    }

    fn lower_at<T>(
        &mut self,
        callsite: &'static Location<'static>,
        value: T,
        output: &mut Vec<AnyElement>,
    ) where
        T: IntoElement,
    {
        let build = &mut *self.build;
        self.elements.scope_at(callsite, |elements| {
            ElementLoweringCx::new(elements, build).lower_current(value, output);
        });
    }

    fn lower_optional_at<T>(
        &mut self,
        callsite: &'static Location<'static>,
        value: Option<T>,
        output: &mut Vec<AnyElement>,
    ) where
        T: IntoElement,
    {
        match value {
            Some(value) => {
                let build = &mut *self.build;
                self.elements.scope_at(callsite, |elements| {
                    ElementLoweringCx::new(elements, build).lower_current(value, output);
                });
            }
            None => self.elements.reserve_structural_callsite_at(callsite),
        }
    }

    fn lower_keyed_at<K, T>(
        &mut self,
        callsite: &'static Location<'static>,
        key: K,
        value: T,
        output: &mut Vec<AnyElement>,
    ) where
        K: IntoElementKey,
        T: IntoElement,
    {
        let key = key.into_element_key();
        let Some(prepared) = self.prepare_keyed_at(callsite, key, 0) else {
            return;
        };
        self.lower_prepared_keyed_at(callsite, prepared, value, output);
    }

    fn lower_keyed_batch_at<I, K, T>(
        &mut self,
        callsite: &'static Location<'static>,
        values: I,
        output: &mut Vec<AnyElement>,
    ) where
        I: IntoIterator<Item = (K, T)>,
        K: IntoElementKey,
        T: IntoElement,
    {
        let mut prepared = Vec::new();
        for (index, (key, value)) in values.into_iter().enumerate() {
            let key = key.into_element_key();
            let Some(key) = self.prepare_keyed_at(callsite, key, index) else {
                return;
            };
            prepared.push((key, value));
        }
        for (key, value) in prepared {
            self.lower_prepared_keyed_at(callsite, key, value, output);
            if self.has_failed() {
                break;
            }
        }
    }

    fn prepare_keyed_at(
        &mut self,
        callsite: &'static Location<'static>,
        key: ElementKey,
        index: usize,
    ) -> Option<PreparedElementKey> {
        let parent = self.elements.root_id();
        let element = self
            .elements
            .canonical_keyed_child_id_at(callsite, key.fingerprint());
        let identity = CanonicalElementKeyIdentity::new(parent, callsite, key.clone());
        if let Err(error) =
            self.build
                .admit_key_identity(callsite, element, identity.clone(), index)
        {
            self.fail(error);
            return None;
        }
        self.elements
            .record_canonical_key_identity(element, identity);
        Some(PreparedElementKey { element, key })
    }

    fn lower_prepared_keyed_at<T>(
        &mut self,
        callsite: &'static Location<'static>,
        prepared: PreparedElementKey,
        value: T,
        output: &mut Vec<AnyElement>,
    ) where
        T: IntoElement,
    {
        let build = &mut *self.build;
        self.elements
            .canonical_keyed_at(callsite, prepared.element, &prepared.key, |elements| {
                ElementLoweringCx::new(elements, build).lower_current(value, output);
            });
    }

    pub(crate) fn lower_render_once<T>(&mut self, component: T, output: &mut ElementOutput<'_>)
    where
        T: crate::RenderOnce,
    {
        if self.build.error.is_some() {
            return;
        }
        let rendered = {
            let draft = self.build.draft;
            let core = self.build.active_cores.last_mut();
            let mut cx = crate::ComponentCx::new(core, draft);
            component.render_once(&mut cx)
        };
        self.lower_forward(rendered, output);
    }

    pub(crate) fn lower_virtual_list<E, F>(
        &mut self,
        callsite: &'static Location<'static>,
        keys: Arc<[crate::ItemKey]>,
        mut options: crate::element::VirtualListOptions,
        scroll_handle: crate::scroll::VirtualListScrollHandle,
        mut row: F,
        output: &mut ElementOutput<'_>,
    ) where
        E: IntoElement,
        F: FnMut(usize, crate::ItemKey) -> E,
    {
        if self.build.error.is_some() {
            return;
        }
        let Some(placement) = self
            .build
            .active_cores
            .last()
            .map(|core| core.attempt_id().placement_id())
        else {
            self.fail(AuthoringError::VirtualListOutsideView);
            return;
        };

        let mut pinned_indices = options.pinned_indices.to_vec();
        pinned_indices.sort_unstable();
        pinned_indices.dedup();
        if pinned_indices
            .last()
            .is_some_and(|index| *index >= keys.len())
        {
            self.fail(AuthoringError::InvalidVirtualListSpec {
                reason: "pinned row indices must be inside the item range",
            });
            return;
        }
        options.pinned_indices = Arc::from(pinned_indices);

        let estimate = options.estimate_row_height.0;
        if !estimate.is_finite() || estimate <= 0.0 {
            self.fail(AuthoringError::InvalidVirtualListSpec {
                reason: "the estimated row extent must be finite and positive",
            });
            return;
        }
        if !options.gap.0.is_finite() || options.gap.0 < 0.0 {
            self.fail(AuthoringError::InvalidVirtualListSpec {
                reason: "the row gap must be finite and non-negative",
            });
            return;
        }
        if !options.scroll_margin.0.is_finite() || options.scroll_margin.0 < 0.0 {
            self.fail(AuthoringError::InvalidVirtualListSpec {
                reason: "the scroll margin must be finite and non-negative",
            });
            return;
        }
        if options.measure_mode == crate::element::VirtualListMeasureMode::Known {
            let Some(height_at) = options.known_row_height_at.as_ref() else {
                self.fail(AuthoringError::InvalidVirtualListSpec {
                    reason: "known extents require one extent per item",
                });
                return;
            };
            let mut known_extents = Vec::with_capacity(keys.len());
            for index in 0..keys.len() {
                let extent = height_at(index);
                if !extent.0.is_finite() || extent.0 < 0.0 {
                    self.fail(AuthoringError::InvalidVirtualListSpec {
                        reason: "known row extents must be finite and non-negative",
                    });
                    return;
                }
                known_extents.push(extent);
            }
            let known_extents: Arc<[fret_core::Px]> = Arc::from(known_extents);
            options.known_row_height_at = Some(Arc::new(move |index| known_extents[index]));
        }

        let mut first_by_key = HashMap::with_capacity(keys.len());
        for (index, key) in keys.iter().copied().enumerate() {
            if let Some(first_index) = first_by_key.insert(key, index) {
                self.fail(AuthoringError::DuplicateElementKey {
                    file: Arc::from(callsite.file()),
                    line: callsite.line(),
                    column: callsite.column(),
                    fingerprint: key.into_element_key().fingerprint(),
                    first_index,
                    duplicate_index: index,
                });
                return;
            }
        }

        let publication = self.build.draft.id();
        let items_revision = options.items_revision;
        let item_count = keys.len();
        let keep_alive_budget = options.keep_alive;
        let pinned_indices = Arc::clone(&options.pinned_indices);
        let initial_window_item_count = options.overscan.saturating_mul(2).saturating_add(1);
        let keys_for_lookup = Arc::clone(&keys);
        let mut active = Vec::new();
        let elements = &mut *self.elements;
        let build = &mut *self.build;
        let rendered = elements.virtual_list_with_layout_and_keys_and_window(
            crate::element::LayoutStyle::default(),
            item_count,
            options,
            &scroll_handle,
            Some(placement),
            Some(initial_window_item_count),
            Some(&keys),
            move |index| keys_for_lookup[index],
            crate::virtual_list::default_range_extractor,
            |elements, items| {
                let mut lowering = ElementLoweringCx::new(elements, build);
                let mut prepared = Vec::with_capacity(items.len());
                for (visible_index, item) in items.iter().copied().enumerate() {
                    let key = item.key.into_element_key();
                    let Some(prepared_key) =
                        lowering.prepare_keyed_at(callsite, key, visible_index)
                    else {
                        return Vec::new();
                    };
                    prepared.push((prepared_key, item));
                }

                let mut rows = Vec::with_capacity(prepared.len());
                active.reserve(prepared.len());
                for (prepared_key, item) in prepared {
                    active.push(crate::virtual_list::VirtualRowMembership {
                        key: item.key,
                        index: item.index,
                        element: prepared_key.element,
                    });
                    let value = row(item.index, item.key);
                    lowering.lower_prepared_keyed_at(callsite, prepared_key, value, &mut rows);
                    if lowering.has_failed() {
                        break;
                    }
                }
                rows
            },
        );
        let (list, rendered_range, extent_revision) = match rendered {
            Ok(rendered) => rendered,
            Err(crate::virtual_list::VirtualWindowSeedError::ItemsRevisionKeyMismatch) => {
                build.fail(AuthoringError::InvalidVirtualListSpec {
                    reason: "items_revision must change when the keyed item sequence changes",
                });
                return;
            }
            Err(crate::virtual_list::VirtualWindowSeedError::ReceiverStateMismatch) => {
                build.fail(AuthoringError::VirtualListReceiverStateMismatch { placement });
                return;
            }
        };
        if build.error.is_some() {
            return;
        }

        let element = list.id;
        let crate::element::ElementKind::VirtualList(props) = &list.kind else {
            unreachable!("virtual-list lowering must return a VirtualList element")
        };
        let product = crate::virtual_list::VirtualWindowProduct {
            binding: crate::virtual_list::VirtualListBinding {
                element,
                placement,
                publication,
            },
            items_revision,
            item_count,
            keys,
            keep_alive_budget,
            pinned_indices,
            geometry: crate::virtual_list::VirtualWindowGeometry {
                axis: props.axis,
                measure_mode: props.measure_mode,
                key_cache: props.key_cache,
                extent_revision,
                requested_overscan: props.overscan,
                rendered_range,
                estimate_row_height: props.estimate_row_height,
                gap: props.gap,
                scroll_margin: props.scroll_margin,
            },
            active: Arc::from(active),
            detached: Default::default(),
        };
        debug_assert!(product.has_exact_rendered_membership());
        if build.virtual_windows.insert(element, product).is_some() {
            build.fail(AuthoringError::DuplicateVirtualListBinding { element });
            return;
        }
        output.emit(list);
    }

    pub(crate) fn lower_view<V>(&mut self, entity: Entity<V>, output: &mut ElementOutput<'_>)
    where
        V: View,
    {
        if self.build.error.is_some() {
            return;
        }
        if let Err(error) = self.try_lower_view(entity, output) {
            self.build.fail(error);
        }
    }

    /// Lowers one already-authenticated lifecycle root by its code-free Entity identity.
    ///
    /// Ordinary authoring must pass an [`Entity<V>`]. The lifecycle root route may use this seam
    /// because its runtime-issued carrier already proves the exact Entity origin and the lifecycle
    /// Window record keeps the erased root lease alive until UI retirement finishes.
    pub(crate) fn lower_lifecycle_root_view<V>(
        &mut self,
        entity: fret_runtime::entity::EntityId,
        output: &mut ElementOutput<'_>,
    ) where
        V: View,
    {
        if self.build.error.is_some() {
            return;
        }
        if let Err(error) = self.try_lower_view_id::<V>(entity, output) {
            self.build.fail(error);
        }
    }

    fn try_lower_view<V>(
        &mut self,
        entity: Entity<V>,
        output: &mut ElementOutput<'_>,
    ) -> Result<(), AuthoringError>
    where
        V: View,
    {
        let entity_id = entity.id();
        self.try_lower_view_id::<V>(entity_id, output)
    }

    fn try_lower_view_id<V>(
        &mut self,
        entity_id: fret_runtime::entity::EntityId,
        output: &mut ElementOutput<'_>,
    ) -> Result<(), AuthoringError>
    where
        V: View,
    {
        let element = self.current_id();
        let (context_placement, context_lineage) = self.elements.placement_authoring_context_seed();
        let initial = match self.build.initial_root.as_mut() {
            Some(initial_root) => initial_root.take_attempt(element, entity_id)?,
            None => None,
        };
        if self.build.candidate_placements.contains_key(&element) {
            return Err(AuthoringError::DuplicateViewOccurrence { element });
        }
        let (placement, attempt) = match initial {
            Some(initial) => initial,
            None => {
                let placement = match self.build.current_placements.get(&element).copied() {
                    Some(binding) if binding.entity == entity_id => binding.placement,
                    _ => self
                        .elements
                        .application_mut()
                        .create_view_placement(self.build.draft, entity_id)?,
                };
                let attempt = self
                    .elements
                    .application_mut()
                    .begin_view_render(self.build.draft, placement)?;
                (placement, attempt)
            }
        };
        self.build.candidate_placements.insert(
            element,
            ViewPlacementBinding {
                entity: entity_id,
                placement,
            },
        );
        if self
            .build
            .placement_authoring_seeds
            .contains_key(&placement)
        {
            return Err(WindowPublicationError::DuplicatePlacement { placement }.into());
        }
        self.build.placement_authoring_seeds.insert(
            placement,
            ViewPlacementAuthoringSeed {
                publication: self.build.draft.id(),
                window_scope: self.build.draft.window_scope(),
                element,
                binding: ViewPlacementBinding {
                    entity: entity_id,
                    placement,
                },
                context_placement,
                context_lineage,
            },
        );
        let mut route: CountedViewPlacementAuthoringRoute = attempt
            .bind_authoring_route(
                Box::new(TypedViewPlacementAuthoring::<V> { _view: PhantomData })
                    as Box<dyn ViewPlacementAuthoring>,
            )
            .map_err(|rejected| {
                let (error, _route) = rejected.into_parts();
                AuthoringError::from(error)
            })?;
        {
            let elements = &mut *self.elements;
            let build = &mut self.build;
            let render_result = route.with_render_attempt(attempt, |authoring, attempt| {
                authoring.render(attempt, elements, build, output)
            })?;
            render_result?;
        }
        if self.build.error.is_none() {
            let replaced = self
                .build
                .placement_authoring_routes
                .insert(placement, route);
            debug_assert!(
                replaced.is_none(),
                "one placement retains exactly one counted authoring route"
            );
        }
        Ok(())
    }
}

struct PreparedElementKey {
    element: GlobalElementId,
    key: ElementKey,
}

/// A layout- and semantics-transparent explicit multi-root element.
///
/// `View::render` and `RenderOnce::render_once` still return one value. A `Fragment` is that one
/// value when the result intentionally contains sibling roots.
pub struct Fragment<C = children::Empty> {
    children: C,
}

impl Fragment {
    pub fn new() -> Self {
        Self {
            children: children::Empty,
        }
    }
}

impl Default for Fragment {
    fn default() -> Self {
        Self::new()
    }
}

/// One statically typed choice between two exclusive element branches.
///
/// The branch carrier is frame-local and preserves the concrete type of both branches. Switching
/// branches changes the authored identity below the surrounding structural coordinate, so the old
/// branch retires before the replacement becomes current.
#[must_use]
pub struct EitherElement<A, B> {
    branch: EitherBranch<A, B>,
}

enum EitherBranch<A, B> {
    Left(A),
    Right(B),
}

impl<A, B> EitherElement<A, B> {
    /// Construct the left branch.
    pub fn left(value: A) -> Self {
        Self {
            branch: EitherBranch::Left(value),
        }
    }

    /// Construct the right branch.
    pub fn right(value: B) -> Self {
        Self {
            branch: EitherBranch::Right(value),
        }
    }
}

/// A typed low-level parent node for component and primitive libraries.
///
/// The node lowers immediately into the existing concrete [`AnyElement`] representation. It does
/// not store component payloads in the retained tree.
pub struct ElementNode<C = children::Empty> {
    kind: ElementKind,
    children: C,
}

impl ElementNode {
    pub fn new(kind: ElementKind) -> Self {
        Self {
            kind,
            children: children::Empty,
        }
    }
}

/// Common child composition contract for typed parent elements.
pub trait ParentElement: IntoElement {
    /// The current frame-local child accumulator.
    type Children: children::Children;

    /// The same concrete parent family with a replacement child accumulator.
    type WithChildren<C>: ParentElement<Children = C>
    where
        C: children::Children;

    /// Replace the child accumulator while preserving every parent-specific field.
    fn map_children<C>(self, map: impl FnOnce(Self::Children) -> C) -> Self::WithChildren<C>
    where
        C: children::Children;

    #[track_caller]
    fn child<T>(
        self,
        child: T,
    ) -> Self::WithChildren<children::Append<Self::Children, children::Single<T>>>
    where
        T: IntoElement,
    {
        let callsite = Location::caller();
        self.map_children(|previous| children::Append {
            previous,
            entry: children::Single {
                callsite,
                value: child,
            },
        })
    }

    #[track_caller]
    /// Append one fixed structural sequence.
    ///
    /// Arrays and heterogeneous tuples are accepted because their arity and order are part of the
    /// parent structure. Runtime-sized or reorderable collections must use
    /// [`Self::keyed_children`] instead.
    fn children<I>(
        self,
        children: I,
    ) -> Self::WithChildren<children::Append<Self::Children, children::Static<I>>>
    where
        I: children::StaticChildren,
    {
        let callsite = Location::caller();
        self.map_children(|previous| children::Append {
            previous,
            entry: children::Static {
                callsite,
                values: children,
            },
        })
    }

    #[track_caller]
    /// Append one explicit zero-or-one structural child.
    ///
    /// `None` reserves the structural coordinate for later siblings without publishing a live
    /// element, placement, handler, observation, or interaction target.
    fn optional_child<T>(
        self,
        child: Option<T>,
    ) -> Self::WithChildren<children::Append<Self::Children, children::Optional<T>>>
    where
        T: IntoElement,
    {
        let callsite = Location::caller();
        self.map_children(|previous| children::Append {
            previous,
            entry: children::Optional {
                callsite,
                value: child,
            },
        })
    }

    #[track_caller]
    /// Append one child under a canonical author-owned identity.
    fn keyed_child<K, T>(
        self,
        key: K,
        child: T,
    ) -> Self::WithChildren<children::Append<Self::Children, children::KeyedSingle<K, T>>>
    where
        K: IntoElementKey,
        T: IntoElement,
    {
        let callsite = Location::caller();
        self.map_children(|previous| children::Append {
            previous,
            entry: children::KeyedSingle {
                callsite,
                key,
                value: child,
            },
        })
    }

    #[track_caller]
    /// Append one runtime-sized collection whose members have canonical stable identities.
    ///
    /// Every key is preflighted before any child is lowered. Duplicate exact keys and distinct keys
    /// with colliding fingerprints reject the detached candidate without replacing the current
    /// Window publication.
    fn keyed_children<I, K, T>(
        self,
        children: I,
    ) -> Self::WithChildren<children::Append<Self::Children, children::KeyedBatch<I>>>
    where
        I: IntoIterator<Item = (K, T)>,
        K: IntoElementKey,
        T: IntoElement,
    {
        let callsite = Location::caller();
        self.map_children(|previous| children::Append {
            previous,
            entry: children::KeyedBatch {
                callsite,
                values: children,
            },
        })
    }
}

macro_rules! impl_parent_element {
    ($parent:ident { $($field:ident),* $(,)? }) => {
        impl<C> ParentElement for $parent<C>
        where
            C: children::Children,
        {
            type Children = C;

            type WithChildren<N>
                = $parent<N>
            where
                N: children::Children;

            fn map_children<N>(
                self,
                map: impl FnOnce(Self::Children) -> N,
            ) -> Self::WithChildren<N>
            where
                N: children::Children,
            {
                $parent {
                    $($field: self.$field,)*
                    children: map(self.children),
                }
            }
        }
    };
}

impl_parent_element!(Fragment {});
impl_parent_element!(ElementNode { kind });

impl<C> IntoElement for Fragment<C>
where
    C: children::Children,
{
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl<C> Element for Fragment<C>
where
    C: children::Children,
{
    fn lower(self, cx: &mut ElementLoweringCx<'_, '_, '_>, output: &mut ElementOutput<'_>) {
        if let Some(elements) = output.begin_fragment() {
            self.children.lower(cx, elements);
        }
    }
}

impl<A, B> IntoElement for EitherElement<A, B>
where
    A: IntoElement,
    B: IntoElement,
{
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl<A, B> Element for EitherElement<A, B>
where
    A: IntoElement,
    B: IntoElement,
{
    fn lower(self, cx: &mut ElementLoweringCx<'_, '_, '_>, output: &mut ElementOutput<'_>) {
        let (namespace, branch): (&'static str, EitherBranch<A, B>) = match self.branch {
            EitherBranch::Left(value) => {
                ("fret-ui.either-element.left.v1", EitherBranch::Left(value))
            }
            EitherBranch::Right(value) => (
                "fret-ui.either-element.right.v1",
                EitherBranch::Right(value),
            ),
        };
        let build = &mut *cx.build;
        cx.elements.framework_scope(namespace, |elements| {
            let mut cx = ElementLoweringCx::new(elements, build);
            match branch {
                EitherBranch::Left(value) => cx.lower_forward(value, output),
                EitherBranch::Right(value) => cx.lower_forward(value, output),
            }
        });
    }
}

impl<C> IntoElement for ElementNode<C>
where
    C: children::Children,
{
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl<C> Element for ElementNode<C>
where
    C: children::Children,
{
    fn lower(self, cx: &mut ElementLoweringCx<'_, '_, '_>, output: &mut ElementOutput<'_>) {
        let mut children = Vec::new();
        self.children.lower(cx, &mut children);
        output.emit(cx.element(self.kind, children));
    }
}

impl IntoElement for AnyElement {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for AnyElement {
    fn lower(self, _cx: &mut ElementLoweringCx<'_, '_, '_>, output: &mut ElementOutput<'_>) {
        output.emit(self);
    }
}

macro_rules! impl_leaf_element {
    ($ty:ty, $variant:ident) => {
        impl IntoElement for $ty {
            type Element = Self;

            fn into_element(self) -> Self::Element {
                self
            }
        }

        impl Element for $ty {
            fn lower(self, cx: &mut ElementLoweringCx<'_, '_, '_>, output: &mut ElementOutput<'_>) {
                output.emit(cx.element(ElementKind::$variant(self), Vec::new()));
            }
        }
    };
}

impl_leaf_element!(TextProps, Text);
impl_leaf_element!(StyledTextProps, StyledText);
impl_leaf_element!(SelectableTextProps, SelectableText);
impl_leaf_element!(ImageProps, Image);
impl_leaf_element!(ManagedSurfaceProps, ManagedSurface);
impl_leaf_element!(ViewportSurfaceProps, ViewportSurface);
impl_leaf_element!(SvgIconProps, SvgIcon);
impl_leaf_element!(SvgImageProps, SvgImage);
impl_leaf_element!(ScrollProps, Scroll);
impl_leaf_element!(ScrollContentTransformProps, ScrollContentTransform);

impl IntoElement for Arc<str> {
    type Element = TextProps;

    fn into_element(self) -> Self::Element {
        TextProps::new(self)
    }
}

impl IntoElement for String {
    type Element = TextProps;

    fn into_element(self) -> Self::Element {
        TextProps::new(self)
    }
}

impl IntoElement for &str {
    type Element = TextProps;

    fn into_element(self) -> Self::Element {
        TextProps::new(self)
    }
}

pub(crate) fn lower_window_root_at<'app, T>(
    value: T,
    elements: &mut impl ElementContextAccess<'app>,
    draft: &WindowPublicationDraft,
    current_placements: &HashMap<GlobalElementId, ViewPlacementBinding>,
    current_key_identities: &HashMap<GlobalElementId, CanonicalElementKeyIdentity>,
) -> Result<WindowLoweringProduct, AuthoringError>
where
    T: IntoElement,
{
    let elements = elements.elements();
    let mut build = ViewBuildState::new(draft, current_placements, current_key_identities);
    let mut lowered = Vec::new();
    elements.framework_scope("fret-ui.window-root-content.v1", |elements| {
        ElementLoweringCx::new(elements, &mut build).lower_current(value, &mut lowered);
    });
    debug_assert!(
        build.active_cores.is_empty(),
        "all View render cores must be consumed before lowering returns"
    );
    if let Some(error) = build.error.take() {
        return Err(error);
    }
    let interaction_targets = elements.take_interaction_target_catalog();
    let view_placement_elements = elements.take_view_placement_element_index();
    Ok(WindowLoweringProduct {
        elements: lowered,
        overlays: build.overlays,
        placements: build.candidate_placements,
        virtual_windows: build.virtual_windows,
        view_placement_elements,
        interaction_targets,
        attempts: build.attempts,
        pending_handlers: build.pending_handlers,
        pending_subscriptions: build.pending_subscriptions,
        handler_advertisements: build.handler_advertisements,
        placement_authoring_seeds: build.placement_authoring_seeds,
        placement_authoring_routes: build.placement_authoring_routes,
    })
}

/// Prepares one exact placement-local authoring patch without replacing a Window head.
///
/// The returned patch holds the current counted route by exclusive borrow and owns only the fresh
/// render attempt, nested placement routes, and frame-local candidate state produced below it.
#[allow(clippy::too_many_arguments)]
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn prepare_window_placement_authoring_patch<'route, 'draft>(
    route: &'route mut CountedViewPlacementAuthoringRoute,
    attempt: ViewRenderAttempt,
    app: &mut fret_runtime::Application,
    platform_window: AppWindowId,
    bounds: Rect,
    draft: &'draft WindowPublicationDraft,
    current: &CurrentPlacementAuthoringSnapshot<'_>,
) -> Result<PreparedPlacementAuthoringPatch<'route, 'draft>, AuthoringError> {
    let source_publication = route.anchor_publication();
    let target_publication = draft.id();
    let window_scope = route.window_scope();
    let placement = route.placement_id();
    let seed = current.seed(placement)?.clone();
    let source_closure = current.source_closure(placement)?;
    let matches_route = route.entity_id() == seed.binding.entity
        && placement == seed.binding.placement
        && current.publication == source_publication
        && current.window_scope == window_scope;
    if !matches_route {
        return Err(WindowPublicationError::PlacementAuthoringRouteMismatch { placement }.into());
    }
    if app.window_scope_for_platform_window(platform_window)? != window_scope {
        return Err(WindowPublicationError::PlacementAuthoringRouteMismatch { placement }.into());
    }
    app.validate_view_placement_authoring_patch(
        draft,
        source_publication,
        &attempt,
        placement,
        seed.binding.entity,
    )?;

    let mut window_state = WindowElementState::default();
    window_state.prepare_detached_for_frame(app.frame_id());
    let environment =
        crate::environment::PublishedEnvironment::capture_for_publication(app, draft)?;
    let mut elements = ElementContext::new_for_window_placement_patch(
        app,
        platform_window,
        bounds,
        seed.element,
        seed.context_placement,
        seed.context_lineage.clone(),
        &mut window_state,
    );
    elements.set_published_environment(environment.clone());
    elements.set_virtual_window_render_seeds(&current.virtual_window_seeds);
    let mut build = ViewBuildState::new(draft, &source_closure.placements, current.key_identities);
    build
        .candidate_placements
        .insert(seed.element, seed.binding);
    let mut target_seed = seed.clone();
    target_seed.publication = target_publication;
    build
        .placement_authoring_seeds
        .insert(placement, target_seed);

    let mut lowered = Vec::new();
    let mut output = ElementOutput::new(&mut lowered);
    let rendered = route.with_render_attempt(attempt, |authoring, attempt| {
        authoring.render(attempt, &mut elements, &mut build, &mut output)
    })?;
    rendered?;
    let failure = output.finish().err();
    if build.error.is_none() {
        match failure {
            Some(ElementOutputFailure::Missing) => {
                build.fail(AuthoringError::MissingElementOutput {
                    element: seed.element,
                });
            }
            Some(ElementOutputFailure::Multiple) => {
                build.fail(AuthoringError::MultipleElementOutput {
                    element: seed.element,
                });
            }
            None => {}
        }
    }
    debug_assert!(
        build.active_cores.is_empty(),
        "all placement patch render cores must be consumed before lowering returns"
    );
    if let Some(error) = build.error.take() {
        return Err(error);
    }
    let interaction_targets = elements.take_interaction_target_catalog();
    let view_placement_elements = elements.take_view_placement_element_index();
    drop(elements);
    if build.candidate_placements.iter().any(|(element, binding)| {
        current.placements.contains_key(element)
            && !source_closure.placements.contains_key(element)
            && current.placements.get(element) != Some(binding)
    }) {
        return Err(WindowPublicationError::PlacementPlanMismatch {
            publication: target_publication,
        }
        .into());
    }
    if !placement_authoring_patch_catalog_is_exact(
        target_publication,
        window_scope,
        placement,
        &build.candidate_placements,
        &build.placement_authoring_seeds,
        &interaction_targets,
    ) {
        return Err(WindowPublicationError::PlacementPlanMismatch {
            publication: target_publication,
        }
        .into());
    }

    let mut candidate_placements = HashSet::new();
    candidate_placements
        .try_reserve(build.candidate_placements.len())
        .map_err(|_| AuthoringError::PublicationCapacity)?;
    candidate_placements.extend(
        build
            .candidate_placements
            .values()
            .map(|binding| binding.placement),
    );
    let mut source_placements = HashSet::new();
    source_placements
        .try_reserve(source_closure.ordered.len())
        .map_err(|_| AuthoringError::PublicationCapacity)?;
    source_placements.extend(source_closure.ordered.iter().copied());
    let mut rebuilt = Vec::new();
    rebuilt
        .try_reserve_exact(source_closure.ordered.len())
        .map_err(|_| AuthoringError::PublicationCapacity)?;
    let mut retired = Vec::new();
    retired
        .try_reserve_exact(source_closure.ordered.len())
        .map_err(|_| AuthoringError::PublicationCapacity)?;
    for placement in source_closure.ordered.iter().copied() {
        if candidate_placements.contains(&placement) {
            rebuilt.push(placement);
        } else {
            retired.push(placement);
        }
    }
    let mut new = Vec::new();
    new.try_reserve_exact(build.candidate_placements.len())
        .map_err(|_| AuthoringError::PublicationCapacity)?;
    new.extend(
        build
            .candidate_placements
            .iter()
            .filter_map(|(element, binding)| {
                (!source_placements.contains(&binding.placement))
                    .then_some((element.0, binding.placement))
            }),
    );
    new.sort_unstable_by_key(|(element, _)| *element);
    let mut new_placements = Vec::new();
    new_placements
        .try_reserve_exact(new.len())
        .map_err(|_| AuthoringError::PublicationCapacity)?;
    new_placements.extend(new.into_iter().map(|(_, placement)| placement));
    Ok(PreparedPlacementAuthoringPatch {
        root_route: route,
        _draft: draft,
        source_publication,
        target_publication,
        window_scope,
        environment,
        bounds,
        root_element: seed.element,
        root_binding: seed.binding,
        root_context_placement: seed.context_placement,
        source_placements: source_closure.ordered,
        rebuilt,
        new: new_placements,
        retired,
        element_state: window_state,
        lowering: WindowLoweringProduct {
            elements: lowered,
            overlays: build.overlays,
            placements: build.candidate_placements,
            virtual_windows: build.virtual_windows,
            view_placement_elements,
            interaction_targets,
            attempts: build.attempts,
            pending_handlers: build.pending_handlers,
            pending_subscriptions: build.pending_subscriptions,
            handler_advertisements: build.handler_advertisements,
            placement_authoring_seeds: build.placement_authoring_seeds,
            placement_authoring_routes: build.placement_authoring_routes,
        },
    })
}

/// Lowers the lifecycle-owned Entity designated as one Window's first root occurrence.
///
/// The preissued runtime attempt is available only at the exact top-level element coordinate.
/// Nested Entity-backed Views, including another occurrence of the same Entity, use ordinary
/// placement admission.
pub(crate) fn lower_initial_window_root_at<'app, V>(
    root: &Entity<V>,
    elements: &mut impl ElementContextAccess<'app>,
    draft: &WindowPublicationDraft,
    current_placements: &HashMap<GlobalElementId, ViewPlacementBinding>,
    current_key_identities: &HashMap<GlobalElementId, CanonicalElementKeyIdentity>,
) -> Result<(WindowLoweringProduct, InitialWindowRootPlacement), AuthoringError>
where
    V: View,
{
    let elements = elements.elements();
    let (root_placement, attempt) = elements
        .application_mut()
        .begin_initial_window_root_render(draft, root)?;
    let lowered = lower_window_root_with_initial_attempt_at(
        root.clone(),
        root.id(),
        attempt,
        elements,
        draft,
        current_placements,
        current_key_identities,
    )?;
    Ok((lowered, root_placement))
}

fn lower_window_root_with_initial_attempt_at<'app, T>(
    value: T,
    root: EntityId,
    attempt: ViewRenderAttempt,
    elements: &mut impl ElementContextAccess<'app>,
    draft: &WindowPublicationDraft,
    current_placements: &HashMap<GlobalElementId, ViewPlacementBinding>,
    current_key_identities: &HashMap<GlobalElementId, CanonicalElementKeyIdentity>,
) -> Result<WindowLoweringProduct, AuthoringError>
where
    T: IntoElement,
{
    let elements = elements.elements();
    let mut build = ViewBuildState::new_with_initial_root(
        draft,
        current_placements,
        current_key_identities,
        root,
        attempt,
    );
    let mut lowered = Vec::new();
    elements.framework_scope("fret-ui.window-root-content.v1", |elements| {
        build.designate_initial_root(elements.root_id());
        ElementLoweringCx::new(elements, &mut build).lower_current(value, &mut lowered);
    });
    debug_assert!(
        build.active_cores.is_empty(),
        "all View render cores must be consumed before lowering returns"
    );
    build.finish_initial_root();
    if let Some(error) = build.error.take() {
        return Err(error);
    }
    let interaction_targets = elements.take_interaction_target_catalog();
    let view_placement_elements = elements.take_view_placement_element_index();
    Ok(WindowLoweringProduct {
        elements: lowered,
        overlays: build.overlays,
        placements: build.candidate_placements,
        virtual_windows: build.virtual_windows,
        view_placement_elements,
        interaction_targets,
        attempts: build.attempts,
        pending_handlers: build.pending_handlers,
        pending_subscriptions: build.pending_subscriptions,
        handler_advertisements: build.handler_advertisements,
        placement_authoring_seeds: build.placement_authoring_seeds,
        placement_authoring_routes: build.placement_authoring_routes,
    })
}

/// Typed child accumulators for advanced [`super::ParentElement`] implementations.
///
/// Component and primitive libraries normally name only [`children::Empty`] and
/// [`children::Children`]; the remaining
/// accumulator types appear as the return types of `ParentElement` composition methods.
pub mod children {
    use super::*;

    pub struct Empty;

    pub struct Append<C, E> {
        pub(super) previous: C,
        pub(super) entry: E,
    }

    pub struct Single<T> {
        pub(super) callsite: &'static Location<'static>,
        pub(super) value: T,
    }

    pub struct Static<S> {
        pub(super) callsite: &'static Location<'static>,
        pub(super) values: S,
    }

    pub struct Optional<T> {
        pub(super) callsite: &'static Location<'static>,
        pub(super) value: Option<T>,
    }

    pub struct KeyedSingle<K, T> {
        pub(super) callsite: &'static Location<'static>,
        pub(super) key: K,
        pub(super) value: T,
    }

    pub struct KeyedBatch<I> {
        pub(super) callsite: &'static Location<'static>,
        pub(super) values: I,
    }

    mod children_sealed {
        pub trait Children {}
        pub trait Entry {}
    }

    /// A frame-local child sequence that can lower into one parent or [`super::Fragment`].
    pub trait Children: children_sealed::Children {
        fn lower(self, cx: &mut ElementLoweringCx<'_, '_, '_>, out: &mut Vec<AnyElement>);
    }

    mod static_sealed {
        pub trait Sealed {}
    }

    /// A sealed fixed-arity child family accepted by [`super::ParentElement::children`].
    ///
    /// Arrays and tuples are supported. Runtime-sized collections and arbitrary iterators must use
    /// [`super::ParentElement::keyed_children`] instead.
    pub trait StaticChildren: static_sealed::Sealed {
        #[doc(hidden)]
        fn lower_static(
            self,
            callsite: &'static Location<'static>,
            cx: &mut ElementLoweringCx<'_, '_, '_>,
            out: &mut Vec<AnyElement>,
        );
    }

    #[doc(hidden)]
    pub trait Entry: children_sealed::Entry {
        fn lower(self, cx: &mut ElementLoweringCx<'_, '_, '_>, out: &mut Vec<AnyElement>);
    }

    impl children_sealed::Children for Empty {}

    impl Children for Empty {
        fn lower(self, _cx: &mut ElementLoweringCx<'_, '_, '_>, _out: &mut Vec<AnyElement>) {}
    }

    impl<C, E> Children for Append<C, E>
    where
        C: Children,
        E: Entry,
    {
        fn lower(self, cx: &mut ElementLoweringCx<'_, '_, '_>, out: &mut Vec<AnyElement>) {
            self.previous.lower(cx, out);
            if !cx.has_failed() {
                self.entry.lower(cx, out);
            }
        }
    }

    impl<C, E> children_sealed::Children for Append<C, E>
    where
        C: Children,
        E: Entry,
    {
    }

    impl<T> children_sealed::Entry for Single<T> where T: IntoElement {}

    impl<T> Entry for Single<T>
    where
        T: IntoElement,
    {
        fn lower(self, cx: &mut ElementLoweringCx<'_, '_, '_>, out: &mut Vec<AnyElement>) {
            cx.lower_at(self.callsite, self.value, out);
        }
    }

    impl<S> children_sealed::Entry for Static<S> where S: StaticChildren {}

    impl<S> Entry for Static<S>
    where
        S: StaticChildren,
    {
        fn lower(self, cx: &mut ElementLoweringCx<'_, '_, '_>, out: &mut Vec<AnyElement>) {
            self.values.lower_static(self.callsite, cx, out);
        }
    }

    impl<T> children_sealed::Entry for Optional<T> where T: IntoElement {}

    impl<T> Entry for Optional<T>
    where
        T: IntoElement,
    {
        fn lower(self, cx: &mut ElementLoweringCx<'_, '_, '_>, out: &mut Vec<AnyElement>) {
            cx.lower_optional_at(self.callsite, self.value, out);
        }
    }

    impl<K, T> children_sealed::Entry for KeyedSingle<K, T>
    where
        K: IntoElementKey,
        T: IntoElement,
    {
    }

    impl<K, T> Entry for KeyedSingle<K, T>
    where
        K: IntoElementKey,
        T: IntoElement,
    {
        fn lower(self, cx: &mut ElementLoweringCx<'_, '_, '_>, out: &mut Vec<AnyElement>) {
            cx.lower_keyed_at(self.callsite, self.key, self.value, out);
        }
    }

    impl<I, K, T> children_sealed::Entry for KeyedBatch<I>
    where
        I: IntoIterator<Item = (K, T)>,
        K: IntoElementKey,
        T: IntoElement,
    {
    }

    impl<I, K, T> Entry for KeyedBatch<I>
    where
        I: IntoIterator<Item = (K, T)>,
        K: IntoElementKey,
        T: IntoElement,
    {
        fn lower(self, cx: &mut ElementLoweringCx<'_, '_, '_>, out: &mut Vec<AnyElement>) {
            cx.lower_keyed_batch_at(self.callsite, self.values, out);
        }
    }

    impl<T, const N: usize> static_sealed::Sealed for [T; N] where T: IntoElement {}

    impl<T, const N: usize> StaticChildren for [T; N]
    where
        T: IntoElement,
    {
        fn lower_static(
            self,
            callsite: &'static Location<'static>,
            cx: &mut ElementLoweringCx<'_, '_, '_>,
            out: &mut Vec<AnyElement>,
        ) {
            for value in self {
                cx.lower_at(callsite, value, out);
                if cx.has_failed() {
                    break;
                }
            }
        }
    }

    macro_rules! impl_static_tuple {
        ($($name:ident),+ $(,)?) => {
            impl<$($name),+> static_sealed::Sealed for ($($name,)+)
            where
                $($name: IntoElement,)+
            {}

            impl<$($name),+> StaticChildren for ($($name,)+)
            where
                $($name: IntoElement,)+
            {
                #[allow(non_snake_case)]
                fn lower_static(
                    self,
                    callsite: &'static Location<'static>,
                    cx: &mut ElementLoweringCx<'_, '_, '_>,
                    out: &mut Vec<AnyElement>,
                ) {
                    let ($($name,)+) = self;
                    $(
                        if !cx.has_failed() {
                            cx.lower_at(callsite, $name, out);
                        }
                    )+
                }
            }
        };
    }

    impl_static_tuple!(A);
    impl_static_tuple!(A, B);
    impl_static_tuple!(A, B, C);
    impl_static_tuple!(A, B, C, D);
    impl_static_tuple!(A, B, C, D, E);
    impl_static_tuple!(A, B, C, D, E, F);
    impl_static_tuple!(A, B, C, D, E, F, G);
    impl_static_tuple!(A, B, C, D, E, F, G, H);
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::rc::Rc;

    use super::*;
    use fret_core::{Point, Px, Rect, Size};
    use fret_runtime::Application;
    use fret_runtime::census::CodeCarrierKind;
    use fret_runtime::resource::ScopeKey;

    use crate::element::TextProps;
    use crate::elements::{WindowElementState, global_root};

    struct LabelView(&'static str);

    impl View for LabelView {
        fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            TextProps::new(self.0)
        }
    }

    struct ParentView {
        child: Entity<LabelView>,
    }

    impl View for ParentView {
        fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            self.child.clone()
        }
    }

    struct CountingLabelView {
        renders: Rc<Cell<usize>>,
        fail: Rc<Cell<bool>>,
    }

    impl View for CountingLabelView {
        fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            self.renders.set(self.renders.get().saturating_add(1));
            if self.fail.get() {
                Err(AuthoringError::InvalidVirtualListSpec {
                    reason: "placement patch test failure",
                })
            } else {
                Ok(TextProps::new("counted"))
            }
        }
    }

    struct CountingParentView {
        renders: Rc<Cell<usize>>,
        child: Entity<CountingLabelView>,
    }

    impl View for CountingParentView {
        fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            self.renders.set(self.renders.get().saturating_add(1));
            self.child.clone()
        }
    }

    struct SwitchingParentView {
        renders: Rc<Cell<usize>>,
        child: Rc<RefCell<Option<Entity<CountingLabelView>>>>,
    }

    impl View for SwitchingParentView {
        fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            self.renders.set(self.renders.get().saturating_add(1));
            Fragment::new().optional_child(self.child.borrow().clone())
        }
    }

    struct PanickingView {
        renders: Rc<Cell<usize>>,
        panic: Rc<Cell<bool>>,
    }

    impl View for PanickingView {
        fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            self.renders.set(self.renders.get().saturating_add(1));
            assert!(!self.panic.get(), "placement patch author panic");
            TextProps::new("panic-probe")
        }
    }

    struct PlainValue;

    impl IntoElement for PlainValue {
        type Element = TextProps;

        fn into_element(self) -> Self::Element {
            TextProps::new("plain")
        }
    }

    struct DuplicateRootOccurrence<V: View> {
        root: Entity<V>,
    }

    impl<V: View> IntoElement for DuplicateRootOccurrence<V> {
        type Element = Self;

        fn into_element(self) -> Self::Element {
            self
        }
    }

    impl<V: View> Element for DuplicateRootOccurrence<V> {
        fn lower(self, cx: &mut ElementLoweringCx<'_, '_, '_>, output: &mut ElementOutput<'_>) {
            cx.lower_view(self.root.clone(), output);
            cx.lower_view(self.root, output);
        }
    }

    fn bounds() -> Rect {
        Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(320.0), Px(180.0)),
        )
    }

    fn initial_root_harness(
        key: u128,
    ) -> (
        Application,
        fret_runtime::window_publication::WindowUiAuthority,
        AppWindowId,
        fret_runtime::resource::ScopeId,
    ) {
        let mut app = Application::new();
        let authority = crate::publication::acquire_window_ui_authority_for_test(&mut app);
        let window = app
            .create_window_scope(ScopeKey::from_u128(key), "initial root lowering", None)
            .unwrap();
        let platform = AppWindowId::default();
        app.bind_platform_window(platform, window).unwrap();
        (app, authority, platform, window)
    }

    struct PublishedAuthoringState {
        publication: WindowPublicationId,
        placements: HashMap<GlobalElementId, ViewPlacementBinding>,
        seeds: HashMap<ViewPlacementId, ViewPlacementAuthoringSeed>,
        interaction_targets: InteractionTargetCatalog,
        key_identities: HashMap<GlobalElementId, CanonicalElementKeyIdentity>,
        routes: HashMap<ViewPlacementId, CountedViewPlacementAuthoringRoute>,
    }

    fn publish_authoring_root<V: View>(
        app: &mut Application,
        authority: &fret_runtime::window_publication::WindowUiAuthority,
        platform: AppWindowId,
        window: ScopeId,
        root_name: &str,
        root: Entity<V>,
    ) -> PublishedAuthoringState {
        let draft = app.begin_window_publication(authority, window).unwrap();
        let publication = draft.id();
        let mut state = WindowElementState::default();
        let lowered = {
            let mut elements = ElementContext::new_for_window_publication(
                app,
                platform,
                bounds(),
                global_root(platform, root_name),
                root_name,
                &mut state,
            );
            lower_window_root_at(
                root,
                &mut elements,
                &draft,
                &HashMap::new(),
                &HashMap::new(),
            )
            .unwrap()
        };
        let WindowLoweringProduct {
            attempts,
            placements,
            placement_authoring_seeds: seeds,
            interaction_targets,
            placement_authoring_routes: routes,
            ..
        } = lowered;
        let key_identities = state.canonical_key_identities().clone();
        let prepared = app
            .prepare_window_publication(authority, draft, attempts)
            .unwrap();
        // SAFETY: this focused test retains no code-bearing UI sibling in the runtime product.
        let activation = unsafe { prepared.publish_code_free() };
        assert_eq!(
            activation.complete(),
            fret_runtime::window_publication::WindowSubscriptionActivationOutcome::Activated
        );
        PublishedAuthoringState {
            publication,
            placements,
            seeds,
            interaction_targets,
            key_identities,
            routes,
        }
    }

    fn current_authoring_snapshot<'a>(
        publication: WindowPublicationId,
        window: ScopeId,
        placements: &'a HashMap<GlobalElementId, ViewPlacementBinding>,
        seeds: &'a HashMap<ViewPlacementId, ViewPlacementAuthoringSeed>,
        interaction_targets: &'a InteractionTargetCatalog,
        key_identities: &'a HashMap<GlobalElementId, CanonicalElementKeyIdentity>,
    ) -> CurrentPlacementAuthoringSnapshot<'a> {
        CurrentPlacementAuthoringSnapshot::new_for_test(
            publication,
            window,
            placements,
            seeds,
            interaction_targets,
            key_identities,
            HashMap::new(),
        )
        .unwrap()
    }

    #[test]
    fn initial_window_root_uses_the_exact_preissued_placement() {
        let (mut app, authority, platform, window) = initial_root_harness(0x3444_8001);
        let root = app.new_entity(LabelView("root")).unwrap();
        let draft = app.begin_window_publication(&authority, window).unwrap();
        let publication = draft.id();
        let mut state = WindowElementState::default();
        let mut elements = ElementContext::new_for_window_publication(
            &mut app,
            platform,
            bounds(),
            global_root(platform, "initial-root"),
            "initial-root",
            &mut state,
        );

        let (lowered, proof) = lower_initial_window_root_at(
            &root,
            &mut elements,
            &draft,
            &HashMap::new(),
            &HashMap::new(),
        )
        .unwrap();

        assert_eq!(lowered.attempts.len(), 1);
        assert_eq!(lowered.placements.len(), 1);
        let root_binding = lowered.placements.values().next().unwrap();
        assert_eq!(root_binding.entity, root.id());
        drop(elements);
        assert!(matches!(
            app.begin_initial_window_root_render(&draft, &root),
            Err(WindowPublicationError::InitialRootAlreadyDesignated {
                publication: duplicate,
            }) if duplicate == publication
        ));

        let prepared = app
            .prepare_window_publication(&authority, draft, lowered.attempts)
            .unwrap();
        let activation = unsafe { prepared.publish_code_free() };
        drop(proof);
        let outcome = activation.complete();
        assert_eq!(
            outcome,
            fret_runtime::window_publication::WindowSubscriptionActivationOutcome::Activated
        );
    }

    #[test]
    fn nested_view_uses_an_ordinary_placement_below_the_initial_root() {
        let (mut app, authority, platform, window) = initial_root_harness(0x3444_8002);
        let child = app.new_entity(LabelView("child")).unwrap();
        let root = app
            .new_entity(ParentView {
                child: child.clone(),
            })
            .unwrap();
        let draft = app.begin_window_publication(&authority, window).unwrap();
        let mut state = WindowElementState::default();
        let mut elements = ElementContext::new_for_window_publication(
            &mut app,
            platform,
            bounds(),
            global_root(platform, "nested-initial-root"),
            "nested-initial-root",
            &mut state,
        );

        let (lowered, _proof) = lower_initial_window_root_at(
            &root,
            &mut elements,
            &draft,
            &HashMap::new(),
            &HashMap::new(),
        )
        .unwrap();

        assert_eq!(lowered.attempts.len(), 2);
        let root_placement = lowered
            .placements
            .values()
            .find(|binding| binding.entity == root.id())
            .unwrap()
            .placement;
        let child_placement = lowered
            .placements
            .values()
            .find(|binding| binding.entity == child.id())
            .unwrap()
            .placement;
        assert_ne!(root_placement, child_placement);
    }

    #[test]
    fn initial_root_lowering_rejects_a_mismatched_top_level_entity() {
        let (mut app, authority, platform, window) = initial_root_harness(0x3444_8003);
        let expected = app.new_entity(LabelView("expected")).unwrap();
        let actual = app.new_entity(LabelView("actual")).unwrap();
        let draft = app.begin_window_publication(&authority, window).unwrap();
        let (_proof, attempt) = app
            .begin_initial_window_root_render(&draft, &expected)
            .unwrap();
        let mut state = WindowElementState::default();
        let mut elements = ElementContext::new_for_window_publication(
            &mut app,
            platform,
            bounds(),
            global_root(platform, "mismatched-initial-root"),
            "mismatched-initial-root",
            &mut state,
        );

        let error = match lower_window_root_with_initial_attempt_at(
            actual.clone(),
            expected.id(),
            attempt,
            &mut elements,
            &draft,
            &HashMap::new(),
            &HashMap::new(),
        ) {
            Ok(_) => panic!("a mismatched initial root must be rejected"),
            Err(error) => error,
        };

        assert!(matches!(
            error,
            AuthoringError::InitialWindowRootEntityMismatch {
                expected: expected_id,
                actual: actual_id,
                ..
            } if expected_id == expected.id() && actual_id == actual.id()
        ));
    }

    #[test]
    fn initial_root_lowering_rejects_a_missing_entity_occurrence() {
        let (mut app, authority, platform, window) = initial_root_harness(0x3444_8004);
        let expected = app.new_entity(LabelView("expected")).unwrap();
        let draft = app.begin_window_publication(&authority, window).unwrap();
        let (_proof, attempt) = app
            .begin_initial_window_root_render(&draft, &expected)
            .unwrap();
        let mut state = WindowElementState::default();
        let mut elements = ElementContext::new_for_window_publication(
            &mut app,
            platform,
            bounds(),
            global_root(platform, "missing-initial-root"),
            "missing-initial-root",
            &mut state,
        );

        let error = match lower_window_root_with_initial_attempt_at(
            PlainValue,
            expected.id(),
            attempt,
            &mut elements,
            &draft,
            &HashMap::new(),
            &HashMap::new(),
        ) {
            Ok(_) => panic!("a missing initial root occurrence must be rejected"),
            Err(error) => error,
        };

        assert!(matches!(
            error,
            AuthoringError::InitialWindowRootNotConsumed { entity }
                if entity == expected.id()
        ));
    }

    #[test]
    fn initial_root_lowering_rejects_a_second_consumption_at_the_designated_occurrence() {
        let (mut app, authority, platform, window) = initial_root_harness(0x3444_8005);
        let root = app.new_entity(LabelView("duplicate")).unwrap();
        let draft = app.begin_window_publication(&authority, window).unwrap();
        let (_proof, attempt) = app.begin_initial_window_root_render(&draft, &root).unwrap();
        let mut state = WindowElementState::default();
        let mut elements = ElementContext::new_for_window_publication(
            &mut app,
            platform,
            bounds(),
            global_root(platform, "duplicate-initial-root"),
            "duplicate-initial-root",
            &mut state,
        );

        let error = match lower_window_root_with_initial_attempt_at(
            DuplicateRootOccurrence { root: root.clone() },
            root.id(),
            attempt,
            &mut elements,
            &draft,
            &HashMap::new(),
            &HashMap::new(),
        ) {
            Ok(_) => panic!("an initial root attempt cannot be consumed twice"),
            Err(error) => error,
        };

        assert!(matches!(
            error,
            AuthoringError::InitialWindowRootAlreadyConsumed { entity, .. }
                if entity == root.id()
        ));
    }

    #[test]
    fn ordinary_window_root_lowering_does_not_designate_an_initial_root() {
        let (mut app, authority, platform, window) = initial_root_harness(0x3444_8006);
        let root = app.new_entity(LabelView("ordinary")).unwrap();
        let draft = app.begin_window_publication(&authority, window).unwrap();
        let mut state = WindowElementState::default();
        let mut elements = ElementContext::new_for_window_publication(
            &mut app,
            platform,
            bounds(),
            global_root(platform, "ordinary-root"),
            "ordinary-root",
            &mut state,
        );

        let lowered = lower_window_root_at(
            root.clone(),
            &mut elements,
            &draft,
            &HashMap::new(),
            &HashMap::new(),
        )
        .unwrap();

        assert_eq!(lowered.attempts.len(), 1);
        assert_eq!(lowered.placements.len(), 1);
        drop(elements);
        assert!(app.begin_initial_window_root_render(&draft, &root).is_ok());
    }

    #[test]
    fn placement_patch_renders_only_the_exact_invalidated_view() {
        let (mut app, authority, platform, window) = initial_root_harness(0x3444_8010);
        let parent_renders = Rc::new(Cell::new(0));
        let child_renders = Rc::new(Cell::new(0));
        let child = app
            .new_entity(CountingLabelView {
                renders: Rc::clone(&child_renders),
                fail: Rc::new(Cell::new(false)),
            })
            .unwrap();
        let root = app
            .new_entity(CountingParentView {
                renders: Rc::clone(&parent_renders),
                child: child.clone(),
            })
            .unwrap();
        let mut current = publish_authoring_root(
            &mut app,
            &authority,
            platform,
            window,
            "placement-patch-child",
            root.clone(),
        );
        assert_eq!((parent_renders.get(), child_renders.get()), (1, 1));

        let child_binding = current
            .placements
            .values()
            .find(|binding| binding.entity == child.id())
            .copied()
            .unwrap();
        let source_publication = current.publication;
        let seed = current.seeds.get(&child_binding.placement).unwrap().clone();
        let snapshot = current_authoring_snapshot(
            source_publication,
            window,
            &current.placements,
            &current.seeds,
            &current.interaction_targets,
            &current.key_identities,
        );
        let route = current.routes.get_mut(&child_binding.placement).unwrap();
        let draft = app.begin_window_publication(&authority, window).unwrap();
        let target = draft.id();
        let attempt = app
            .begin_view_render(&draft, child_binding.placement)
            .unwrap();
        let patch = prepare_window_placement_authoring_patch(
            route,
            attempt,
            &mut app,
            platform,
            bounds(),
            &draft,
            &snapshot,
        )
        .unwrap();

        assert_eq!((parent_renders.get(), child_renders.get()), (1, 2));
        assert_eq!(patch.source_publication(), source_publication);
        assert_eq!(patch.target_publication(), target);
        assert_eq!(patch.window_scope(), window);
        assert_eq!(patch.root_element(), seed.element);
        assert_eq!(patch.root_binding(), child_binding);
        assert_eq!(patch.root_route().placement_id(), child_binding.placement);
        assert_eq!(patch.rebuilt(), &[child_binding.placement]);
        assert!(patch.new_placements().is_empty());
        assert!(patch.retired().is_empty());
        assert_eq!(patch.lowering().attempts.len(), 1);
        assert_eq!(patch.lowering().placements.len(), 1);
        assert!(patch.lowering().placement_authoring_routes.is_empty());
        assert_eq!(
            app.window_publication_head(window).unwrap(),
            Some(source_publication)
        );
        drop(patch);

        let attempt = app
            .begin_view_render(&draft, child_binding.placement)
            .unwrap();
        let patch = prepare_window_placement_authoring_patch(
            route,
            attempt,
            &mut app,
            platform,
            bounds(),
            &draft,
            &snapshot,
        )
        .unwrap();
        assert_eq!((parent_renders.get(), child_renders.get()), (1, 3));
        drop(patch);
        drop(draft);
    }

    #[test]
    fn placement_patch_captures_the_nested_view_closure_without_rebinding_its_root() {
        let (mut app, authority, platform, window) = initial_root_harness(0x3444_8011);
        let parent_renders = Rc::new(Cell::new(0));
        let child_renders = Rc::new(Cell::new(0));
        let child = app
            .new_entity(CountingLabelView {
                renders: Rc::clone(&child_renders),
                fail: Rc::new(Cell::new(false)),
            })
            .unwrap();
        let root = app
            .new_entity(CountingParentView {
                renders: Rc::clone(&parent_renders),
                child: child.clone(),
            })
            .unwrap();
        let mut current = publish_authoring_root(
            &mut app,
            &authority,
            platform,
            window,
            "placement-patch-parent",
            root.clone(),
        );
        let root_binding = current
            .placements
            .values()
            .find(|binding| binding.entity == root.id())
            .copied()
            .unwrap();
        let child_binding = current
            .placements
            .values()
            .find(|binding| binding.entity == child.id())
            .copied()
            .unwrap();
        let source_publication = current.publication;
        let snapshot = current_authoring_snapshot(
            source_publication,
            window,
            &current.placements,
            &current.seeds,
            &current.interaction_targets,
            &current.key_identities,
        );
        let route = current.routes.get_mut(&root_binding.placement).unwrap();
        let draft = app.begin_window_publication(&authority, window).unwrap();
        let attempt = app
            .begin_view_render(&draft, root_binding.placement)
            .unwrap();
        let patch = prepare_window_placement_authoring_patch(
            route,
            attempt,
            &mut app,
            platform,
            bounds(),
            &draft,
            &snapshot,
        )
        .unwrap();

        assert_eq!((parent_renders.get(), child_renders.get()), (2, 2));
        assert_eq!(patch.root_route().placement_id(), root_binding.placement);
        assert_eq!(patch.rebuilt().len(), 2);
        assert!(patch.rebuilt().contains(&root_binding.placement));
        assert!(patch.rebuilt().contains(&child_binding.placement));
        assert!(patch.new_placements().is_empty());
        assert!(patch.retired().is_empty());
        assert_eq!(patch.lowering().attempts.len(), 2);
        assert_eq!(patch.lowering().placements.len(), 2);
        assert_eq!(patch.lowering().placement_authoring_seeds.len(), 2);
        assert!(
            !patch
                .lowering()
                .placement_authoring_routes
                .contains_key(&root_binding.placement)
        );
        assert!(
            patch
                .lowering()
                .placement_authoring_routes
                .contains_key(&child_binding.placement)
        );
        let nested_seed = patch
            .lowering()
            .placement_authoring_seeds
            .get(&child_binding.placement)
            .unwrap();
        assert_eq!(
            nested_seed.context_placement,
            InteractionPlacement::View(root_binding.placement)
        );
        assert!(nested_seed.retained_product_is_code_free());
        assert_eq!(
            app.window_publication_head(window).unwrap(),
            Some(source_publication)
        );
        drop(patch);
        drop(draft);
    }

    #[test]
    fn placement_patch_rejects_tampered_seed_before_code_and_preserves_route_after_error() {
        let (mut app, authority, platform, window) = initial_root_harness(0x3444_8012);
        let renders = Rc::new(Cell::new(0));
        let fail = Rc::new(Cell::new(false));
        let root = app
            .new_entity(CountingLabelView {
                renders: Rc::clone(&renders),
                fail: Rc::clone(&fail),
            })
            .unwrap();
        let mut current = publish_authoring_root(
            &mut app,
            &authority,
            platform,
            window,
            "placement-patch-retry",
            root.clone(),
        );
        let binding = current
            .placements
            .values()
            .find(|binding| binding.entity == root.id())
            .copied()
            .unwrap();
        let source_publication = current.publication;
        let mut tampered_seeds = current.seeds.clone();
        tampered_seeds
            .get_mut(&binding.placement)
            .unwrap()
            .context_lineage = InteractionIdentityLineage::Poisoned;
        let error = CurrentPlacementAuthoringSnapshot::new_for_test(
            source_publication,
            window,
            &current.placements,
            &tampered_seeds,
            &current.interaction_targets,
            &current.key_identities,
            HashMap::new(),
        )
        .err()
        .expect("a tampered seed must be rejected");
        assert!(matches!(
            error,
            AuthoringError::WindowPublication(
                WindowPublicationError::PlacementPlanMismatch { publication }
            ) if publication == source_publication
        ));
        assert_eq!(renders.get(), 1);

        let snapshot = current_authoring_snapshot(
            source_publication,
            window,
            &current.placements,
            &current.seeds,
            &current.interaction_targets,
            &current.key_identities,
        );
        let route = current.routes.get_mut(&binding.placement).unwrap();
        let draft = app.begin_window_publication(&authority, window).unwrap();
        fail.set(true);
        let attempt = app.begin_view_render(&draft, binding.placement).unwrap();
        let error = prepare_window_placement_authoring_patch(
            route,
            attempt,
            &mut app,
            platform,
            bounds(),
            &draft,
            &snapshot,
        )
        .err()
        .expect("the authoring error must remain a clean detached rejection");
        assert!(matches!(
            error,
            AuthoringError::InvalidVirtualListSpec {
                reason: "placement patch test failure"
            }
        ));
        assert_eq!(renders.get(), 2);
        assert_eq!(
            app.window_publication_head(window).unwrap(),
            Some(source_publication)
        );

        fail.set(false);
        let attempt = app.begin_view_render(&draft, binding.placement).unwrap();
        let patch = prepare_window_placement_authoring_patch(
            route,
            attempt,
            &mut app,
            platform,
            bounds(),
            &draft,
            &snapshot,
        )
        .unwrap();
        assert_eq!(renders.get(), 3);
        assert_eq!(patch.root_binding(), binding);
        assert_eq!(
            app.window_publication_head(window).unwrap(),
            Some(source_publication)
        );
        drop(patch);
        drop(draft);
    }

    #[test]
    fn placement_patch_rejects_a_stale_target_draft_before_author_code() {
        let (mut app, authority, platform, window) = initial_root_harness(0x3444_8013);
        let renders = Rc::new(Cell::new(0));
        let root = app
            .new_entity(CountingLabelView {
                renders: Rc::clone(&renders),
                fail: Rc::new(Cell::new(false)),
            })
            .unwrap();
        let current = publish_authoring_root(
            &mut app,
            &authority,
            platform,
            window,
            "placement-patch-stale-source",
            root.clone(),
        );
        let binding = current
            .placements
            .values()
            .find(|binding| binding.entity == root.id())
            .copied()
            .unwrap();
        let stale = app.begin_window_publication(&authority, window).unwrap();
        let stale_id = stale.id();

        let fresh = app.begin_window_publication(&authority, window).unwrap();
        let fresh_id = fresh.id();
        let fresh_attempt = app.begin_view_render(&fresh, binding.placement).unwrap();
        let authoring: Box<dyn ViewPlacementAuthoring> =
            Box::new(TypedViewPlacementAuthoring::<CountingLabelView> { _view: PhantomData });
        let mut fresh_route = fresh_attempt.bind_authoring_route(authoring).unwrap();
        let prepared = app
            .prepare_window_publication(&authority, fresh, vec![fresh_attempt.seal()])
            .unwrap();
        // SAFETY: this runtime-only test retains no sibling UI product for the replacement.
        let activation = unsafe { prepared.publish_code_free() };
        assert_eq!(
            activation.complete(),
            fret_runtime::window_publication::WindowSubscriptionActivationOutcome::Activated
        );

        let mut fresh_seeds = current.seeds.clone();
        for seed in fresh_seeds.values_mut() {
            seed.publication = fresh_id;
        }
        let snapshot = current_authoring_snapshot(
            fresh_id,
            window,
            &current.placements,
            &fresh_seeds,
            &current.interaction_targets,
            &current.key_identities,
        );
        let stale_attempt = app.begin_view_render(&stale, binding.placement).unwrap();
        let error = prepare_window_placement_authoring_patch(
            &mut fresh_route,
            stale_attempt,
            &mut app,
            platform,
            bounds(),
            &stale,
            &snapshot,
        )
        .err()
        .expect("a stale target draft must reject before author code");
        assert!(matches!(
            error,
            AuthoringError::WindowPublication(WindowPublicationError::PlacementPlanMismatch {
                publication
            }) if publication == stale_id
        ));
        assert_eq!(renders.get(), 1);
        assert_eq!(app.window_publication_head(window).unwrap(), Some(fresh_id));
        drop(stale);
    }

    #[test]
    fn placement_patch_reports_rebuilt_new_and_retired_source_closure_members() {
        let (mut app, authority, platform, window) = initial_root_harness(0x3444_8014);
        let parent_renders = Rc::new(Cell::new(0));
        let old_child = app
            .new_entity(CountingLabelView {
                renders: Rc::new(Cell::new(0)),
                fail: Rc::new(Cell::new(false)),
            })
            .unwrap();
        let new_child = app
            .new_entity(CountingLabelView {
                renders: Rc::new(Cell::new(0)),
                fail: Rc::new(Cell::new(false)),
            })
            .unwrap();
        let child = Rc::new(RefCell::new(Some(old_child.clone())));
        let root = app
            .new_entity(SwitchingParentView {
                renders: Rc::clone(&parent_renders),
                child: Rc::clone(&child),
            })
            .unwrap();
        let mut current = publish_authoring_root(
            &mut app,
            &authority,
            platform,
            window,
            "placement-patch-closure",
            root.clone(),
        );
        let source_publication = current.publication;
        let root_binding = current
            .placements
            .values()
            .find(|binding| binding.entity == root.id())
            .copied()
            .unwrap();
        let old_binding = current
            .placements
            .values()
            .find(|binding| binding.entity == old_child.id())
            .copied()
            .unwrap();
        let snapshot = current_authoring_snapshot(
            source_publication,
            window,
            &current.placements,
            &current.seeds,
            &current.interaction_targets,
            &current.key_identities,
        );
        let route = current.routes.get_mut(&root_binding.placement).unwrap();
        let draft = app.begin_window_publication(&authority, window).unwrap();

        *child.borrow_mut() = Some(new_child.clone());
        let attempt = app
            .begin_view_render(&draft, root_binding.placement)
            .unwrap();
        let patch = prepare_window_placement_authoring_patch(
            route,
            attempt,
            &mut app,
            platform,
            bounds(),
            &draft,
            &snapshot,
        )
        .unwrap();
        let new_binding = patch
            .lowering()
            .placements
            .values()
            .find(|binding| binding.entity == new_child.id())
            .copied()
            .unwrap();
        assert_eq!(patch.rebuilt(), &[root_binding.placement]);
        assert_eq!(patch.retired(), &[old_binding.placement]);
        assert_eq!(patch.new_placements(), &[new_binding.placement]);
        drop(patch);

        *child.borrow_mut() = None;
        let attempt = app
            .begin_view_render(&draft, root_binding.placement)
            .unwrap();
        let patch = prepare_window_placement_authoring_patch(
            route,
            attempt,
            &mut app,
            platform,
            bounds(),
            &draft,
            &snapshot,
        )
        .unwrap();
        assert_eq!(patch.rebuilt(), &[root_binding.placement]);
        assert_eq!(patch.retired(), &[old_binding.placement]);
        assert!(patch.new_placements().is_empty());
        assert_eq!(parent_renders.get(), 3);
        drop(patch);
        drop(draft);
    }

    #[test]
    fn placement_patch_author_panic_releases_active_execution_and_preserves_route() {
        let (mut app, authority, platform, window) = initial_root_harness(0x3444_8015);
        let renders = Rc::new(Cell::new(0));
        let should_panic = Rc::new(Cell::new(false));
        let root = app
            .new_entity(PanickingView {
                renders: Rc::clone(&renders),
                panic: Rc::clone(&should_panic),
            })
            .unwrap();
        let mut current = publish_authoring_root(
            &mut app,
            &authority,
            platform,
            window,
            "placement-patch-panic",
            root.clone(),
        );
        let source_publication = current.publication;
        let binding = current
            .placements
            .values()
            .find(|binding| binding.entity == root.id())
            .copied()
            .unwrap();
        let snapshot = current_authoring_snapshot(
            source_publication,
            window,
            &current.placements,
            &current.seeds,
            &current.interaction_targets,
            &current.key_identities,
        );
        let route = current.routes.get_mut(&binding.placement).unwrap();
        let origin = app.origin();
        let registry_before = app.census().count(origin, CodeCarrierKind::CodeRegistry);
        let draft = app.begin_window_publication(&authority, window).unwrap();

        should_panic.set(true);
        let attempt = app.begin_view_render(&draft, binding.placement).unwrap();
        let panic = catch_unwind(AssertUnwindSafe(|| {
            let _ = prepare_window_placement_authoring_patch(
                route,
                attempt,
                &mut app,
                platform,
                bounds(),
                &draft,
                &snapshot,
            );
        }));
        assert!(panic.is_err());
        assert_eq!(
            app.census().count(origin, CodeCarrierKind::ActiveExecution),
            0
        );
        assert_eq!(
            app.census().count(origin, CodeCarrierKind::CodeRegistry),
            registry_before
        );
        assert_eq!(
            app.window_publication_head(window).unwrap(),
            Some(source_publication)
        );

        should_panic.set(false);
        let attempt = app.begin_view_render(&draft, binding.placement).unwrap();
        let patch = prepare_window_placement_authoring_patch(
            route,
            attempt,
            &mut app,
            platform,
            bounds(),
            &draft,
            &snapshot,
        )
        .unwrap();
        assert_eq!(renders.get(), 3);
        drop(patch);
        assert_eq!(
            app.census().count(origin, CodeCarrierKind::ActiveExecution),
            0
        );
        drop(draft);
    }
}
