#[cfg(test)]
use std::cell::Cell;
use std::collections::{HashMap, HashSet};

use slotmap::SlotMap;

use fret_core::AppWindowId;

use crate::entity::EntityId;
use crate::extension::ExtensionPointDependency;
use crate::owner::{OwnerId, RuntimeId};
use crate::resource::{ResourceDependency, ResourceId, ScopeId};

use super::attempt::SealedViewRenderAttempt;
use super::contract::{ViewPlacementSlot, WindowPublicationSlot};
use super::handler_binding::{PublishedWindowHandler, WindowHandlerMembership};
use super::subscription_binding::{
    PublishedWindowSubscription, WindowSubscriptionIdentity, WindowSubscriptionSourceId,
};
use super::{
    InvalidatedViewPlacement, RenderAttemptId, ViewPlacementId, WindowHandlerBinding,
    WindowHandlerKindId, WindowPublicationError, WindowPublicationId,
};

mod retirement;
mod subscription_index;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PublicationState {
    Draft,
    Prepared,
}

struct PlacementRecord {
    entity: EntityId,
    lifetime_owner: OwnerId,
    window: ScopeId,
    created_in: WindowPublicationId,
    rank: u64,
    next_attempt_sequence: u64,
    detached: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct UnsatisfiedResourceInterest {
    attempt: RenderAttemptId,
    request_scope: ScopeId,
    resolution_stamp: u64,
    scheduled_for: Option<WindowPublicationId>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct UnsatisfiedResourceInterestCandidate {
    pub(super) attempt: RenderAttemptId,
    pub(super) request_scope: ScopeId,
    pub(super) resource: ResourceId,
    pub(super) resolution_stamp: u64,
}

pub(super) struct PreparedPlacementProduct {
    pub(super) placement: ViewPlacementId,
    pub(super) owner: EntityId,
    pub(super) owner_revision: u64,
    pub(super) attempt: RenderAttemptId,
    pub(super) scope_stamp: u64,
    pub(super) resource_dependencies: Vec<ResourceDependency>,
    pub(super) extension_point_dependencies: Vec<ExtensionPointDependency>,
    pub(super) entity_dependencies: Vec<(EntityId, u64)>,
}

pub(super) struct PublishedPlacementProduct {
    pub(super) placement: ViewPlacementId,
    pub(super) owner: EntityId,
    owner_revision: u64,
    attempt: RenderAttemptId,
    scope_stamp: u64,
    resource_dependencies: Vec<ResourceDependency>,
    extension_point_dependencies: Vec<ExtensionPointDependency>,
    entity_dependencies: Vec<(EntityId, u64)>,
}

pub(super) struct PreparedPlacementFreshness {
    pub(super) placement: ViewPlacementId,
    pub(super) owner: EntityId,
    pub(super) owner_revision: u64,
    pub(super) lifetime_owner: OwnerId,
    pub(super) scope_stamp: u64,
    pub(super) resource_dependencies: Vec<ResourceDependency>,
    pub(super) extension_point_dependencies: Vec<ExtensionPointDependency>,
    pub(super) entity_dependencies: Vec<(EntityId, u64)>,
}

pub(super) struct ReconstructionPlacementEntityDependencies {
    pub(super) owner: EntityId,
    pub(super) owner_revision: u64,
    pub(super) entity_dependencies: Vec<(EntityId, u64)>,
}

pub(super) struct PublicationRecord {
    window: ScopeId,
    expected_head: Option<WindowPublicationId>,
    state: PublicationState,
    initial_root_placement: Option<ViewPlacementId>,
    created_placements: Vec<ViewPlacementId>,
    pub(super) placements: HashMap<ViewPlacementId, PublishedPlacementProduct>,
    handlers: Vec<PublishedWindowHandler>,
    subscriptions: HashMap<WindowSubscriptionIdentity, PublishedWindowSubscription>,
    subscription_source_ranks: HashMap<WindowSubscriptionSourceId, usize>,
    subscription_activation_sources: Vec<WindowSubscriptionSourceId>,
    required_resource_retry_migrations: Vec<(ViewPlacementId, ResourceId)>,
}

struct WindowManagementRecord {
    first_publication_committed: bool,
    initial_publication_attempts: HashMap<WindowPublicationId, usize>,
}

pub(super) struct PreparedPublicationProducts {
    pub(super) resource_dependencies: Vec<(ViewPlacementId, Vec<ResourceDependency>)>,
    pub(super) removed_placement_owners: Vec<OwnerId>,
}

pub(super) struct PlacementCarryForwardSnapshot {
    pub(super) source_publication: WindowPublicationId,
    pub(super) products: Vec<PreparedPlacementProduct>,
    pub(super) handlers: Vec<PublishedWindowHandler>,
    pub(super) subscriptions: Vec<PublishedWindowSubscription>,
}

pub(super) struct ReservedFreshHeadBatch {
    members: Vec<ReservedFreshHeadBatchMember>,
}

struct ReservedFreshHeadBatchMember {
    publication: WindowPublicationId,
    window: ScopeId,
}

pub(super) struct RemovedPublicationProducts {
    pub(super) window: ScopeId,
    pub(super) handlers: Vec<WindowHandlerBinding>,
    pub(super) subscription_sources: Vec<WindowSubscriptionSourceId>,
    pub(super) placement_owners: Vec<OwnerId>,
}

pub(super) struct RemovedWindowProducts {
    pub(super) publications: Vec<(
        WindowPublicationId,
        Vec<WindowHandlerBinding>,
        Vec<WindowSubscriptionSourceId>,
    )>,
    pub(super) placement_owners: Vec<OwnerId>,
}

pub(crate) struct WindowPublicationStore {
    runtime: RuntimeId,
    next_placement_rank: u64,
    placements: SlotMap<ViewPlacementSlot, PlacementRecord>,
    placements_by_entity: HashMap<EntityId, HashSet<ViewPlacementId>>,
    publications: SlotMap<WindowPublicationSlot, PublicationRecord>,
    heads: HashMap<ScopeId, Option<WindowPublicationId>>,
    scope_by_platform_window: HashMap<AppWindowId, ScopeId>,
    platform_window_by_scope: HashMap<ScopeId, AppWindowId>,
    ui_authority_attached: bool,
    ui_managed_windows: HashMap<ScopeId, WindowManagementRecord>,
    unsatisfied_resource_interests:
        HashMap<(ViewPlacementId, ResourceId), UnsatisfiedResourceInterest>,
    invalidated: Vec<InvalidatedViewPlacement>,
    invalidated_set: HashSet<(ViewPlacementId, WindowPublicationId)>,
    #[cfg(test)]
    panic_next_head_query: Cell<bool>,
    #[cfg(test)]
    fail_next_subscription_index_prepare: Cell<bool>,
}

impl WindowPublicationStore {
    pub(crate) fn new(runtime: RuntimeId) -> Self {
        Self {
            runtime,
            next_placement_rank: 0,
            placements: SlotMap::with_key(),
            placements_by_entity: HashMap::new(),
            publications: SlotMap::with_key(),
            heads: HashMap::new(),
            scope_by_platform_window: HashMap::new(),
            platform_window_by_scope: HashMap::new(),
            ui_authority_attached: false,
            ui_managed_windows: HashMap::new(),
            unsatisfied_resource_interests: HashMap::new(),
            invalidated: Vec::new(),
            invalidated_set: HashSet::new(),
            #[cfg(test)]
            panic_next_head_query: Cell::new(false),
            #[cfg(test)]
            fail_next_subscription_index_prepare: Cell::new(false),
        }
    }

    pub(super) fn create_placement(
        &mut self,
        publication: WindowPublicationId,
        entity: EntityId,
        lifetime_owner: OwnerId,
    ) -> Result<ViewPlacementId, WindowPublicationError> {
        let window = {
            let publication_record = self.publication_mut(publication)?;
            if publication_record.state != PublicationState::Draft {
                return Err(WindowPublicationError::DraftAlreadyConsumed { publication });
            }
            publication_record
                .created_placements
                .try_reserve(1)
                .map_err(|_| WindowPublicationError::PublicationCapacity { publication })?;
            publication_record.window
        };
        let rank = self.next_placement_rank;
        self.next_placement_rank = rank
            .checked_add(1)
            .ok_or(WindowPublicationError::PlacementRankOverflow)?;
        let slot = self.placements.insert(PlacementRecord {
            entity,
            lifetime_owner,
            window,
            created_in: publication,
            rank,
            next_attempt_sequence: 0,
            detached: false,
        });
        let placement = ViewPlacementId::new(self.runtime, slot);
        self.publication_mut(publication)?
            .created_placements
            .push(placement);
        self.placements_by_entity
            .entry(entity)
            .or_default()
            .insert(placement);
        Ok(placement)
    }

    fn remove_placement_record(&mut self, placement: ViewPlacementId) -> Option<OwnerId> {
        let record = self.placements.remove(placement.slot)?;
        self.clear_unsatisfied_resource_interests_for_placement(placement);
        let remove_entity_index = self
            .placements_by_entity
            .get_mut(&record.entity)
            .is_some_and(|placements| {
                placements.remove(&placement);
                placements.is_empty()
            });
        if remove_entity_index {
            self.placements_by_entity.remove(&record.entity);
        }
        Some(record.lifetime_owner)
    }

    pub(super) fn placement_owner(
        &self,
        placement: ViewPlacementId,
    ) -> Result<OwnerId, WindowPublicationError> {
        Ok(self.placement(placement)?.lifetime_owner)
    }

    pub(super) fn placement_entity(
        &self,
        placement: ViewPlacementId,
    ) -> Result<EntityId, WindowPublicationError> {
        Ok(self.placement(placement)?.entity)
    }

    fn detach_placement(
        &mut self,
        placement: ViewPlacementId,
    ) -> Result<(), WindowPublicationError> {
        let (entity, window, detached) = {
            let record = self.placement(placement)?;
            (record.entity, record.window, record.detached)
        };
        if detached {
            return Ok(());
        }

        if let Some(publication) = self.head(window)
            && self.is_current(publication, placement)
        {
            self.queue_invalidation(placement, publication);
        }
        self.placement_mut(placement)?.detached = true;
        self.clear_unsatisfied_resource_interests_for_placement(placement);
        let remove_entity_index =
            self.placements_by_entity
                .get_mut(&entity)
                .is_some_and(|placements| {
                    placements.remove(&placement);
                    placements.is_empty()
                });
        if remove_entity_index {
            self.placements_by_entity.remove(&entity);
        }
        debug_assert!(
            !self
                .placements_by_entity
                .get(&entity)
                .is_some_and(|placements| placements.contains(&placement))
        );
        Ok(())
    }

    pub(super) fn detach_entity(&mut self, entity: EntityId) {
        let placements: Vec<_> = self
            .placements_by_entity
            .get(&entity)
            .into_iter()
            .flatten()
            .copied()
            .collect();
        for placement in placements {
            let detached = self.detach_placement(placement);
            debug_assert!(
                detached.is_ok(),
                "an indexed placement must remain live until Entity detach"
            );
        }
    }

    pub(super) fn begin_publication(&mut self, window: ScopeId) -> WindowPublicationId {
        let expected_head = *self.heads.entry(window).or_insert(None);
        let slot = self.publications.insert(PublicationRecord {
            window,
            expected_head,
            state: PublicationState::Draft,
            initial_root_placement: None,
            created_placements: Vec::new(),
            placements: HashMap::new(),
            handlers: Vec::new(),
            subscriptions: HashMap::new(),
            subscription_source_ranks: HashMap::new(),
            subscription_activation_sources: Vec::new(),
            required_resource_retry_migrations: Vec::new(),
        });
        WindowPublicationId::new(self.runtime, slot)
    }

    pub(super) fn acquire_ui_authority(&mut self) -> Result<(), WindowPublicationError> {
        if self.ui_authority_attached {
            return Err(WindowPublicationError::UiAuthorityAlreadyAttached);
        }
        self.ui_authority_attached = true;
        Ok(())
    }

    pub(crate) const fn ui_authority_attached(&self) -> bool {
        self.ui_authority_attached
    }

    pub(crate) fn managed_window_count(&self) -> usize {
        self.ui_managed_windows.len()
    }

    pub(crate) fn publication_count(&self) -> usize {
        self.publications.len()
    }

    pub(crate) fn uncommitted_candidate_count(&self) -> usize {
        self.publications
            .iter()
            .filter(|(slot, publication)| {
                self.head(publication.window) != Some(WindowPublicationId::new(self.runtime, *slot))
            })
            .count()
    }

    pub(crate) fn placement_count(&self) -> usize {
        self.placements.len()
    }

    pub(crate) fn head_count(&self) -> usize {
        self.heads.len()
    }

    pub(crate) fn binding_state(&self) -> (usize, usize, bool) {
        let forward = self.scope_by_platform_window.len();
        let reverse = self.platform_window_by_scope.len();
        let bijective = forward == reverse
            && self
                .scope_by_platform_window
                .iter()
                .all(|(platform_window, scope)| {
                    self.platform_window_by_scope.get(scope) == Some(platform_window)
                })
            && self
                .platform_window_by_scope
                .iter()
                .all(|(scope, platform_window)| {
                    self.scope_by_platform_window.get(platform_window) == Some(scope)
                });
        (forward, reverse, bijective)
    }

    pub(crate) fn release_ui_authority(&mut self) {
        self.ui_authority_attached = false;
    }

    pub(super) fn manage_window(&mut self, window: ScopeId) -> Result<(), WindowPublicationError> {
        if self.ui_managed_windows.contains_key(&window) {
            return Ok(());
        }
        self.ui_managed_windows
            .try_reserve(1)
            .map_err(|_| WindowPublicationError::UiManagementCapacity { window })?;
        self.ui_managed_windows.insert(
            window,
            WindowManagementRecord {
                first_publication_committed: false,
                initial_publication_attempts: HashMap::new(),
            },
        );
        Ok(())
    }

    pub(super) fn retain_initial_publication_attempt(
        &mut self,
        window: ScopeId,
        publication: WindowPublicationId,
    ) -> Result<(), WindowPublicationError> {
        self.validate_initial_publication_attempt(window, publication)?;
        let management = self
            .ui_managed_windows
            .get_mut(&window)
            .ok_or(WindowPublicationError::StalePublication { publication })?;
        if !management
            .initial_publication_attempts
            .contains_key(&publication)
        {
            management
                .initial_publication_attempts
                .try_reserve(1)
                .map_err(|_| WindowPublicationError::UiManagementCapacity { window })?;
        }
        let count = management
            .initial_publication_attempts
            .entry(publication)
            .or_insert(0);
        *count = count
            .checked_add(1)
            .ok_or(WindowPublicationError::UiManagementCapacity { window })?;
        Ok(())
    }

    pub(super) fn validate_initial_publication_attempt(
        &self,
        window: ScopeId,
        publication: WindowPublicationId,
    ) -> Result<(), WindowPublicationError> {
        let publication_record = self.publication(publication)?;
        if publication_record.window != window {
            return Err(WindowPublicationError::StalePublication { publication });
        }
        if publication_record.state != PublicationState::Draft {
            return Err(WindowPublicationError::DraftAlreadyConsumed { publication });
        }
        Ok(())
    }

    pub(super) fn release_initial_publication_attempt(
        &mut self,
        window: ScopeId,
        publication: WindowPublicationId,
    ) {
        let Some(management) = self.ui_managed_windows.get_mut(&window) else {
            return;
        };
        let Some(count) = management
            .initial_publication_attempts
            .get_mut(&publication)
        else {
            return;
        };
        *count = count.saturating_sub(1);
        if *count == 0 {
            management.initial_publication_attempts.remove(&publication);
        }
    }

    /// Releases an enrollment only when the Window never committed a first publication and no
    /// other candidate can still establish it.
    pub(super) fn release_uncommitted_window_if_empty(&mut self, window: ScopeId) {
        if !self.uncommitted_window_is_empty(window) {
            return;
        }
        self.ui_managed_windows.remove(&window);
    }

    pub(super) fn uncommitted_window_is_empty(&self, window: ScopeId) -> bool {
        self.ui_managed_windows
            .get(&window)
            .is_some_and(|management| !management.first_publication_committed)
            && self.head(window).is_none()
            && self
                .ui_managed_windows
                .get(&window)
                .is_none_or(|management| management.initial_publication_attempts.is_empty())
            && !self
                .publications
                .iter()
                .any(|(_, record)| record.window == window)
    }

    pub(crate) fn is_ui_managed(&self, window: ScopeId) -> bool {
        self.ui_managed_windows.contains_key(&window)
    }

    pub(crate) fn has_placements_for_entity(&self, entity: EntityId) -> bool {
        self.placements_by_entity
            .get(&entity)
            .is_some_and(|placements| !placements.is_empty())
    }

    pub(crate) fn validate_initial_root_publication(
        &self,
        window: ScopeId,
        publication: WindowPublicationId,
        entity: EntityId,
        placement: ViewPlacementId,
    ) -> Result<(), WindowPublicationError> {
        let record = self.publication(publication)?;
        let management = self.ui_managed_windows.get(&window);
        if publication.runtime != self.runtime
            || placement.runtime != self.runtime
            || entity.runtime_id() != self.runtime
            || record.state != PublicationState::Prepared
            || record.expected_head.is_some()
            || record.window != window
            || record.initial_root_placement != Some(placement)
            || self.head(window) != Some(publication)
            || !management.is_some_and(|record| record.first_publication_committed)
        {
            return Err(WindowPublicationError::StalePublication { publication });
        }
        let product = record.placements.get(&placement);
        let placement_record = self.placement(placement).ok();
        if !product.is_some_and(|product| {
            product.placement == placement
                && product.owner == entity
                && product.attempt.placement == placement
        }) || !placement_record.is_some_and(|record| {
            record.entity == entity
                && record.window == window
                && record.created_in == publication
                && !record.detached
        }) {
            return Err(WindowPublicationError::InitialRootNotPublished {
                window,
                publication,
                entity,
                placement,
            });
        }
        Ok(())
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) fn validate_prepared_initial_root_publication(
        &self,
        window: ScopeId,
        publication: WindowPublicationId,
        entity: EntityId,
        placement: ViewPlacementId,
    ) -> Result<(), WindowPublicationError> {
        self.validate_prepared_initial_root_publication_inner(
            window,
            publication,
            entity,
            placement,
            true,
        )
    }

    pub(super) fn validate_prepared_retained_initial_root_publication(
        &self,
        window: ScopeId,
        publication: WindowPublicationId,
        entity: EntityId,
        placement: ViewPlacementId,
    ) -> Result<(), WindowPublicationError> {
        self.validate_prepared_initial_root_publication_inner(
            window,
            publication,
            entity,
            placement,
            false,
        )
    }

    fn validate_prepared_initial_root_publication_inner(
        &self,
        window: ScopeId,
        publication: WindowPublicationId,
        entity: EntityId,
        placement: ViewPlacementId,
        require_source_free: bool,
    ) -> Result<(), WindowPublicationError> {
        let record = self.publication(publication)?;
        let management = self.ui_managed_windows.get(&window);
        if publication.runtime != self.runtime
            || placement.runtime != self.runtime
            || entity.runtime_id() != self.runtime
            || record.state != PublicationState::Prepared
            || record.expected_head.is_some()
            || record.window != window
            || record.initial_root_placement != Some(placement)
            || self.heads.get(&window).copied().flatten().is_some()
            || management.is_none_or(|record| record.first_publication_committed)
        {
            return Err(WindowPublicationError::StalePublication { publication });
        }
        let product = record.placements.get(&placement);
        let placement_record = self.placement(placement).ok();
        if !product.is_some_and(|product| {
            product.placement == placement
                && product.owner == entity
                && product.attempt.placement == placement
        }) || !placement_record.is_some_and(|record| {
            record.entity == entity
                && record.window == window
                && record.created_in == publication
                && !record.detached
        }) {
            return Err(WindowPublicationError::InitialRootNotPublished {
                window,
                publication,
                entity,
                placement,
            });
        }
        if require_source_free && !record.subscription_activation_sources.is_empty() {
            return Err(
                WindowPublicationError::InitialWindowPublicationBatchSourcesUnadmitted {
                    publication,
                },
            );
        }
        Ok(())
    }

    pub(super) fn prepared_initial_publication_freshness(
        &self,
        window: ScopeId,
        publication: WindowPublicationId,
        entity: EntityId,
        placement: ViewPlacementId,
    ) -> Result<Vec<PreparedPlacementFreshness>, WindowPublicationError> {
        self.validate_prepared_initial_root_publication(window, publication, entity, placement)?;
        self.prepared_initial_publication_freshness_inner(window, publication)
    }

    pub(super) fn prepared_retained_initial_publication_freshness(
        &self,
        window: ScopeId,
        publication: WindowPublicationId,
        entity: EntityId,
        placement: ViewPlacementId,
    ) -> Result<Vec<PreparedPlacementFreshness>, WindowPublicationError> {
        self.validate_prepared_retained_initial_root_publication(
            window,
            publication,
            entity,
            placement,
        )?;
        self.prepared_initial_publication_freshness_inner(window, publication)
    }

    fn prepared_initial_publication_freshness_inner(
        &self,
        window: ScopeId,
        publication: WindowPublicationId,
    ) -> Result<Vec<PreparedPlacementFreshness>, WindowPublicationError> {
        let record = self.publication(publication)?;
        let mut products = Vec::new();
        products
            .try_reserve_exact(record.placements.len())
            .map_err(|_| WindowPublicationError::PublicationCapacity { publication })?;
        for product in record.placements.values() {
            let placement = self.placement(product.placement)?;
            if placement.detached
                || placement.entity != product.owner
                || placement.window != window
                || placement.created_in != publication
                || product.attempt.placement != product.placement
            {
                return Err(WindowPublicationError::StalePlacement {
                    placement: product.placement,
                });
            }
            let rank = placement.rank;
            products.push((
                rank,
                PreparedPlacementFreshness {
                    placement: product.placement,
                    owner: product.owner,
                    owner_revision: product.owner_revision,
                    lifetime_owner: placement.lifetime_owner,
                    scope_stamp: product.scope_stamp,
                    resource_dependencies: product.resource_dependencies.clone(),
                    extension_point_dependencies: product.extension_point_dependencies.clone(),
                    entity_dependencies: product.entity_dependencies.clone(),
                },
            ));
        }
        products.sort_unstable_by_key(|(rank, _)| *rank);
        Ok(products.into_iter().map(|(_, product)| product).collect())
    }

    pub(super) fn create_initial_root_placement(
        &mut self,
        publication: WindowPublicationId,
        entity: EntityId,
        lifetime_owner: OwnerId,
    ) -> Result<ViewPlacementId, WindowPublicationError> {
        let record = self.publication(publication)?;
        let management = self.ui_managed_windows.get(&record.window);
        if record.state != PublicationState::Draft
            || record.expected_head.is_some()
            || self.head(record.window).is_some()
            || management.is_none_or(|management| management.first_publication_committed)
        {
            return Err(WindowPublicationError::StalePublication { publication });
        }
        if record.initial_root_placement.is_some() {
            return Err(WindowPublicationError::InitialRootAlreadyDesignated { publication });
        }
        let placement = self.create_placement(publication, entity, lifetime_owner)?;
        self.publication_mut(publication)?.initial_root_placement = Some(placement);
        Ok(placement)
    }

    pub(super) fn managed_window_scopes(&self) -> Vec<ScopeId> {
        self.ui_managed_windows.keys().copied().collect()
    }

    pub(super) fn has_managed_windows(&self) -> bool {
        !self.ui_managed_windows.is_empty()
    }

    pub(super) fn fail_close_ui_managed_heads(&mut self) {
        for window in self.ui_managed_windows.keys() {
            if let Some(head) = self.heads.get_mut(window) {
                *head = None;
            }
        }
    }

    pub(super) fn bind_platform_window(
        &mut self,
        platform_window: AppWindowId,
        scope: ScopeId,
    ) -> Result<(), WindowPublicationError> {
        if let Some(bound_scope) = self.scope_by_platform_window.get(&platform_window).copied() {
            if bound_scope == scope {
                return Ok(());
            }
            return Err(WindowPublicationError::PlatformWindowAlreadyBound {
                platform_window,
                scope: bound_scope,
            });
        }
        if let Some(bound_window) = self.platform_window_by_scope.get(&scope).copied() {
            return Err(WindowPublicationError::WindowScopeAlreadyBound {
                scope,
                platform_window: bound_window,
            });
        }
        self.scope_by_platform_window.insert(platform_window, scope);
        self.platform_window_by_scope.insert(scope, platform_window);
        Ok(())
    }

    pub(super) fn unbind_platform_window(
        &mut self,
        platform_window: AppWindowId,
        scope: ScopeId,
    ) -> Result<(), WindowPublicationError> {
        let actual = self
            .scope_by_platform_window
            .get(&platform_window)
            .copied()
            .ok_or(WindowPublicationError::UnboundPlatformWindow { platform_window })?;
        if actual != scope {
            return Err(WindowPublicationError::PlatformWindowBindingMismatch {
                platform_window,
                expected: scope,
                actual,
            });
        }
        let reverse = self.platform_window_by_scope.get(&scope).copied();
        if reverse != Some(platform_window) {
            return Err(WindowPublicationError::UnboundWindowScope { scope });
        }
        self.scope_by_platform_window.remove(&platform_window);
        self.platform_window_by_scope.remove(&scope);
        Ok(())
    }

    pub(super) fn scope_for_platform_window(
        &self,
        platform_window: AppWindowId,
    ) -> Result<ScopeId, WindowPublicationError> {
        self.scope_by_platform_window
            .get(&platform_window)
            .copied()
            .ok_or(WindowPublicationError::UnboundPlatformWindow { platform_window })
    }

    pub(super) fn platform_window_for_scope(
        &self,
        scope: ScopeId,
    ) -> Result<AppWindowId, WindowPublicationError> {
        self.platform_window_by_scope
            .get(&scope)
            .copied()
            .ok_or(WindowPublicationError::UnboundWindowScope { scope })
    }

    pub(super) fn begin_attempt(
        &mut self,
        publication: WindowPublicationId,
        placement: ViewPlacementId,
    ) -> Result<(RenderAttemptId, EntityId, ScopeId), WindowPublicationError> {
        let publication_record = self.publication(publication)?;
        if publication_record.state != PublicationState::Draft {
            return Err(WindowPublicationError::DraftAlreadyConsumed { publication });
        }
        let window = publication_record.window;
        let placement_record = self.placement(placement)?;
        if placement_record.detached {
            return Err(WindowPublicationError::StalePlacement { placement });
        }
        if placement_record.window != window {
            return Err(WindowPublicationError::PlacementWindowMismatch { placement });
        }
        let belongs_to_current_head = self
            .head(window)
            .and_then(|head| self.publication(head).ok())
            .is_some_and(|head| head.placements.contains_key(&placement));
        if placement_record.created_in != publication && !belongs_to_current_head {
            return Err(WindowPublicationError::PlacementPublicationMismatch {
                placement,
                publication,
            });
        }
        let placement_record = self.placement_mut(placement)?;
        let sequence = placement_record.next_attempt_sequence;
        placement_record.next_attempt_sequence = sequence
            .checked_add(1)
            .ok_or(WindowPublicationError::AttemptSequenceOverflow { placement })?;
        Ok((
            RenderAttemptId {
                placement,
                sequence,
            },
            placement_record.entity,
            window,
        ))
    }

    pub(super) fn validate_attempt(
        &self,
        publication: WindowPublicationId,
        attempt: &SealedViewRenderAttempt,
    ) -> Result<(), WindowPublicationError> {
        let publication_record = self.publication(publication)?;
        if publication_record.state != PublicationState::Draft {
            return Err(WindowPublicationError::DraftAlreadyConsumed { publication });
        }
        if attempt.publication != publication {
            return Err(WindowPublicationError::AttemptPublicationMismatch {
                attempt: attempt.id,
            });
        }
        let placement = self.placement(attempt.id.placement)?;
        if placement.detached {
            return Err(WindowPublicationError::StalePlacement {
                placement: attempt.id.placement,
            });
        }
        if placement.window != publication_record.window
            || attempt.window != publication_record.window
        {
            return Err(WindowPublicationError::PlacementWindowMismatch {
                placement: attempt.id.placement,
            });
        }
        if placement.entity != attempt.owner {
            return Err(WindowPublicationError::StalePlacement {
                placement: attempt.id.placement,
            });
        }
        let published_sequence = self
            .head(publication_record.window)
            .and_then(|current| self.publication(current).ok())
            .and_then(|current| current.placements.get(&attempt.id.placement))
            .map(|product| product.attempt.sequence);
        if published_sequence.is_some_and(|sequence| attempt.id.sequence <= sequence) {
            return Err(WindowPublicationError::SupersededAttempt {
                attempt: attempt.id,
            });
        }
        Ok(())
    }

    pub(crate) fn validate_open_attempt(
        &self,
        publication: WindowPublicationId,
        window: ScopeId,
        attempt: RenderAttemptId,
    ) -> Result<(), WindowPublicationError> {
        let publication_record = self.publication(publication)?;
        if publication_record.state != PublicationState::Draft {
            return Err(WindowPublicationError::DraftAlreadyConsumed { publication });
        }
        if publication_record.window != window {
            return Err(WindowPublicationError::PlacementWindowMismatch {
                placement: attempt.placement,
            });
        }
        let placement = self.placement(attempt.placement)?;
        if placement.detached {
            return Err(WindowPublicationError::StalePlacement {
                placement: attempt.placement,
            });
        }
        if placement.window != window || attempt.sequence >= placement.next_attempt_sequence {
            return Err(WindowPublicationError::PlacementPublicationMismatch {
                placement: attempt.placement,
                publication,
            });
        }
        let belongs_to_current_head = self
            .head(window)
            .and_then(|head| self.publication(head).ok())
            .is_some_and(|head| head.placements.contains_key(&attempt.placement));
        if placement.created_in != publication && !belongs_to_current_head {
            return Err(WindowPublicationError::PlacementPublicationMismatch {
                placement: attempt.placement,
                publication,
            });
        }
        Ok(())
    }

    pub(super) fn validate_placement_authoring_patch(
        &self,
        publication: WindowPublicationId,
        source_publication: WindowPublicationId,
        window: ScopeId,
        attempt: RenderAttemptId,
        entity: EntityId,
    ) -> Result<(), WindowPublicationError> {
        let target = self.publication(publication)?;
        let source = self.publication(source_publication)?;
        let source_product = source.placements.get(&attempt.placement);
        let placement = self.placement(attempt.placement)?;
        let another_prepared_candidate = self.publications.iter().any(|(slot, candidate)| {
            let candidate_id = WindowPublicationId::new(self.runtime, slot);
            candidate_id != publication
                && candidate.window == window
                && candidate.state == PublicationState::Prepared
                && candidate.expected_head == Some(source_publication)
        });
        if target.state != PublicationState::Draft
            || target.window != window
            || target.expected_head != Some(source_publication)
            || source.state != PublicationState::Prepared
            || source.window != window
            || self.head(window) != Some(source_publication)
            || another_prepared_candidate
            || !source_product.is_some_and(|product| {
                product.owner == entity
                    && product.placement == attempt.placement
                    && product.attempt.placement == attempt.placement
                    && attempt.sequence > product.attempt.sequence
            })
            || placement.detached
            || placement.window != window
            || placement.entity != entity
        {
            return Err(WindowPublicationError::PlacementPlanMismatch { publication });
        }
        self.validate_open_attempt(publication, window, attempt)
    }

    pub(super) fn mark_prepared(
        &mut self,
        publication: WindowPublicationId,
        products: Vec<PreparedPlacementProduct>,
        handlers: Vec<PublishedWindowHandler>,
        subscriptions: Vec<PublishedWindowSubscription>,
        new_subscription_sources: &[WindowSubscriptionSourceId],
    ) -> Result<PreparedPublicationProducts, WindowPublicationError> {
        let (window, expected_head, state, created_placements) = {
            let record = self.publication(publication)?;
            (
                record.window,
                record.expected_head,
                record.state,
                record.created_placements.clone(),
            )
        };
        if state != PublicationState::Draft {
            return Err(WindowPublicationError::DraftAlreadyConsumed { publication });
        }
        let current_head = self.head(window);
        if current_head != expected_head {
            return Err(WindowPublicationError::StalePublication { publication });
        }
        if self.publications.iter().any(|(slot, candidate)| {
            let candidate_id = WindowPublicationId::new(self.runtime, slot);
            candidate_id != publication
                && candidate.window == window
                && candidate.state == PublicationState::Prepared
                && candidate.expected_head == current_head
        }) {
            return Err(WindowPublicationError::PreparedPublicationExists { window });
        }
        let mut required_resource_retry_migrations = Vec::new();
        required_resource_retry_migrations
            .try_reserve(self.unsatisfied_resource_interests.len())
            .map_err(|_| WindowPublicationError::PublicationCapacity { publication })?;
        for ((placement, resource), interest) in &self.unsatisfied_resource_interests {
            if interest.scheduled_for.is_some()
                && products.iter().any(|product| {
                    product.placement == *placement
                        && interest.attempt.sequence > product.attempt.sequence
                })
            {
                required_resource_retry_migrations.push((*placement, *resource));
            }
        }
        self.invalidated
            .try_reserve(required_resource_retry_migrations.len())
            .map_err(|_| WindowPublicationError::PublicationCapacity { publication })?;
        self.invalidated_set
            .try_reserve(required_resource_retry_migrations.len())
            .map_err(|_| WindowPublicationError::PublicationCapacity { publication })?;
        let mut retained = HashSet::new();
        retained
            .try_reserve(products.len())
            .map_err(|_| WindowPublicationError::PublicationCapacity { publication })?;
        for product in &products {
            if !retained.insert(product.placement) {
                return Err(WindowPublicationError::DuplicatePlacement {
                    placement: product.placement,
                });
            }
        }
        let mut omitted_candidates = Vec::new();
        omitted_candidates
            .try_reserve(created_placements.len())
            .map_err(|_| WindowPublicationError::PublicationCapacity { publication })?;
        for placement in created_placements {
            if retained.contains(&placement) {
                continue;
            }
            let record = self.placement(placement)?;
            if record.created_in != publication {
                return Err(WindowPublicationError::PlacementPublicationMismatch {
                    placement,
                    publication,
                });
            }
            omitted_candidates.push(placement);
        }
        let mut placement_ranks = HashMap::new();
        placement_ranks
            .try_reserve(products.len())
            .map_err(|_| WindowPublicationError::PublicationCapacity { publication })?;
        for product in &products {
            placement_ranks.insert(product.placement, self.placement(product.placement)?.rank);
        }
        #[cfg(test)]
        if self.fail_next_subscription_index_prepare.replace(false) {
            return Err(WindowPublicationError::SubscriptionSourceAccounting { publication });
        }
        let subscription_index = subscription_index::prepare(
            publication,
            &placement_ranks,
            subscriptions,
            new_subscription_sources,
        )?;
        let mut resource_dependencies = Vec::new();
        resource_dependencies
            .try_reserve(products.len())
            .map_err(|_| WindowPublicationError::PublicationCapacity { publication })?;
        let mut published_placements = HashMap::new();
        published_placements
            .try_reserve(products.len())
            .map_err(|_| WindowPublicationError::PublicationCapacity { publication })?;
        for product in products {
            let mut graph_dependencies = Vec::new();
            graph_dependencies
                .try_reserve(product.resource_dependencies.len())
                .map_err(|_| WindowPublicationError::PublicationCapacity { publication })?;
            graph_dependencies.extend_from_slice(&product.resource_dependencies);
            resource_dependencies.push((product.placement, graph_dependencies));
            let previous = published_placements.insert(
                product.placement,
                PublishedPlacementProduct {
                    placement: product.placement,
                    owner: product.owner,
                    owner_revision: product.owner_revision,
                    attempt: product.attempt,
                    scope_stamp: product.scope_stamp,
                    resource_dependencies: product.resource_dependencies,
                    extension_point_dependencies: product.extension_point_dependencies,
                    entity_dependencies: product.entity_dependencies,
                },
            );
            debug_assert!(previous.is_none());
        }
        for handler in &handlers {
            if let WindowHandlerMembership::Placement(placement) = handler.membership
                && !published_placements.contains_key(&placement)
            {
                return Err(WindowPublicationError::StalePlacement { placement });
            }
        }
        for subscription in subscription_index.products.values() {
            if !published_placements.contains_key(&subscription.identity.placement) {
                return Err(WindowPublicationError::StalePlacement {
                    placement: subscription.identity.placement,
                });
            }
        }
        let mut removed_placement_owners = Vec::new();
        removed_placement_owners
            .try_reserve(omitted_candidates.len())
            .map_err(|_| WindowPublicationError::PublicationCapacity { publication })?;

        // Every fallible validation and allocation completes above. From this point onward the
        // detached candidate is committed to the prepared state without an error return path.
        for placement in omitted_candidates {
            removed_placement_owners.push(
                self.remove_placement_record(placement)
                    .expect("a prevalidated omitted placement must remain live until commit"),
            );
        }
        let record = self
            .publications
            .get_mut(publication.slot)
            .expect("a prevalidated publication must remain live until prepare commit");
        record.placements = published_placements;
        record.handlers = handlers;
        record.subscriptions = subscription_index.products;
        record.subscription_source_ranks = subscription_index.source_ranks;
        record.subscription_activation_sources = subscription_index.activation_sources;
        record.required_resource_retry_migrations = required_resource_retry_migrations;
        record.state = PublicationState::Prepared;
        Ok(PreparedPublicationProducts {
            resource_dependencies,
            removed_placement_owners,
        })
    }

    pub(super) fn prepare_placement_carry_forward(
        &self,
        publication: WindowPublicationId,
        source_publication: WindowPublicationId,
        invalidated: &[ViewPlacementId],
        preserved: &[ViewPlacementId],
        retired: &[ViewPlacementId],
        rebuilt: &HashSet<ViewPlacementId>,
    ) -> Result<PlacementCarryForwardSnapshot, WindowPublicationError> {
        let target = self.publication(publication)?;
        let source = self.publication(source_publication)?;
        if target.state != PublicationState::Draft
            || target.expected_head != Some(source_publication)
            || target.window != source.window
            || self.head(target.window) != Some(source_publication)
        {
            return Err(WindowPublicationError::PlacementPlanMismatch { publication });
        }

        let mut preserved_set = HashSet::new();
        preserved_set
            .try_reserve(preserved.len())
            .map_err(|_| WindowPublicationError::PublicationCapacity { publication })?;
        for placement in preserved {
            if !preserved_set.insert(*placement) {
                return Err(WindowPublicationError::DuplicatePlacement {
                    placement: *placement,
                });
            }
        }
        let mut retired_set = HashSet::new();
        retired_set
            .try_reserve(retired.len())
            .map_err(|_| WindowPublicationError::PublicationCapacity { publication })?;
        for placement in retired {
            if preserved_set.contains(placement) || !retired_set.insert(*placement) {
                return Err(WindowPublicationError::DuplicatePlacement {
                    placement: *placement,
                });
            }
        }

        let mut invalidated_set = HashSet::new();
        invalidated_set
            .try_reserve(invalidated.len())
            .map_err(|_| WindowPublicationError::PublicationCapacity { publication })?;
        for placement in invalidated {
            if !invalidated_set.insert(*placement) {
                return Err(WindowPublicationError::DuplicatePlacement {
                    placement: *placement,
                });
            }
        }

        for placement in preserved_set
            .iter()
            .chain(retired_set.iter())
            .chain(invalidated_set.iter())
        {
            if !source.placements.contains_key(placement) {
                return Err(WindowPublicationError::StalePlacement {
                    placement: *placement,
                });
            }
        }
        if preserved_set
            .iter()
            .any(|placement| rebuilt.contains(placement))
            || retired_set
                .iter()
                .any(|placement| rebuilt.contains(placement))
            || invalidated_set
                .iter()
                .any(|placement| preserved_set.contains(placement))
            || invalidated_set
                .iter()
                .any(|placement| !rebuilt.contains(placement) && !retired_set.contains(placement))
        {
            return Err(WindowPublicationError::PlacementPlanMismatch { publication });
        }
        if source.placements.keys().any(|placement| {
            !preserved_set.contains(placement)
                && !retired_set.contains(placement)
                && !rebuilt.contains(placement)
        }) {
            return Err(WindowPublicationError::PlacementPlanMismatch { publication });
        }

        let mut products = Vec::new();
        products
            .try_reserve_exact(preserved_set.len())
            .map_err(|_| WindowPublicationError::PublicationCapacity { publication })?;
        for placement in &preserved_set {
            let source_product =
                source
                    .placements
                    .get(placement)
                    .ok_or(WindowPublicationError::StalePlacement {
                        placement: *placement,
                    })?;
            let placement_record = self.placement(*placement)?;
            if placement_record.detached
                || placement_record.window != source.window
                || placement_record.entity != source_product.owner
                || source_product.attempt.placement != *placement
            {
                return Err(WindowPublicationError::StalePlacement {
                    placement: *placement,
                });
            }
            products.push((
                placement_record.rank,
                PreparedPlacementProduct {
                    placement: *placement,
                    owner: source_product.owner,
                    owner_revision: source_product.owner_revision,
                    attempt: source_product.attempt,
                    scope_stamp: source_product.scope_stamp,
                    resource_dependencies: source_product.resource_dependencies.clone(),
                    extension_point_dependencies: source_product
                        .extension_point_dependencies
                        .clone(),
                    entity_dependencies: source_product.entity_dependencies.clone(),
                },
            ));
        }
        products.sort_unstable_by_key(|(rank, _)| *rank);
        let products = products
            .into_iter()
            .map(|(_, product)| product)
            .collect::<Vec<_>>();

        let mut handlers = Vec::new();
        handlers
            .try_reserve_exact(source.handlers.len())
            .map_err(|_| WindowPublicationError::PublicationCapacity { publication })?;
        for handler in &source.handlers {
            let preserve = match handler.membership.authored_by() {
                None => true,
                Some(placement) => {
                    if !source.placements.contains_key(&placement) {
                        return Err(WindowPublicationError::StaleHandlerBinding {
                            binding: handler.binding,
                        });
                    }
                    preserved_set.contains(&placement)
                }
            };
            if preserve {
                handlers.push(*handler);
            }
        }
        let mut preserved_bindings = HashSet::new();
        preserved_bindings
            .try_reserve(handlers.len())
            .map_err(|_| WindowPublicationError::PublicationCapacity { publication })?;
        preserved_bindings.extend(handlers.iter().map(|handler| handler.binding));
        let mut ranked_subscriptions = Vec::new();
        ranked_subscriptions
            .try_reserve_exact(source.subscriptions.len())
            .map_err(|_| WindowPublicationError::PublicationCapacity { publication })?;
        for subscription in source.subscriptions.values() {
            if !preserved_set.contains(&subscription.identity.placement) {
                continue;
            }
            if !preserved_bindings.contains(&subscription.callback) {
                return Err(WindowPublicationError::StaleHandlerBinding {
                    binding: subscription.callback,
                });
            }
            let rank = self.placement(subscription.identity.placement)?.rank;
            ranked_subscriptions.push((rank, subscription.clone()));
        }
        ranked_subscriptions.sort_unstable_by(|(left_rank, left), (right_rank, right)| {
            left_rank
                .cmp(right_rank)
                .then_with(|| left.identity.key.cmp(&right.identity.key))
        });
        let subscriptions = ranked_subscriptions
            .into_iter()
            .map(|(_, subscription)| subscription)
            .collect();

        Ok(PlacementCarryForwardSnapshot {
            source_publication,
            products,
            handlers,
            subscriptions,
        })
    }

    pub(super) fn publish_head(
        &mut self,
        publication: WindowPublicationId,
    ) -> Option<WindowPublicationId> {
        let (window, expected_head, required_resource_retry_migrations) = {
            let record = self
                .publications
                .get_mut(publication.slot)
                .expect("a prepared publication must remain live until publish");
            assert_eq!(record.state, PublicationState::Prepared);
            (
                record.window,
                record.expected_head,
                std::mem::take(&mut record.required_resource_retry_migrations),
            )
        };
        let current = self.head(window);
        assert_eq!(
            current, expected_head,
            "a prepared publication head cannot change before its infallible swap"
        );
        let retired = self
            .heads
            .get_mut(&window)
            .expect("prepare must reserve the Window head before publish")
            .replace(publication);
        self.ui_managed_windows
            .get_mut(&window)
            .expect("a published Window must retain its UI management record")
            .first_publication_committed = true;
        {
            let record = self
                .publications
                .get(publication.slot)
                .expect("the published head must retain its prepared products");
            self.unsatisfied_resource_interests
                .retain(|(placement, _), interest| {
                    record
                        .placements
                        .get(placement)
                        .is_none_or(|product| interest.attempt.sequence > product.attempt.sequence)
                });
        }
        for (placement, resource) in required_resource_retry_migrations {
            let migrate = self
                .unsatisfied_resource_interests
                .get_mut(&(placement, resource))
                .is_some_and(|interest| {
                    if interest.scheduled_for.is_some() {
                        interest.scheduled_for = Some(publication);
                        true
                    } else {
                        false
                    }
                });
            if migrate {
                self.queue_invalidation(placement, publication);
            }
        }
        retired
    }

    /// Reserves every allocation needed by one fresh-head batch before any head changes.
    ///
    /// The returned value precomputes the exact publication-to-Window mapping used by the final
    /// commit. Holding the store's exclusive borrow across reservation and publication makes the
    /// swap a single non-reentrant visibility boundary.
    pub(super) fn reserve_fresh_head_batch(
        &mut self,
        publications: &[WindowPublicationId],
    ) -> Result<ReservedFreshHeadBatch, WindowPublicationError> {
        if publications.is_empty() {
            return Err(WindowPublicationError::FreshWindowPublicationBatchMismatch);
        }

        let mut members = Vec::new();
        members.try_reserve_exact(publications.len()).map_err(|_| {
            WindowPublicationError::PublicationCapacity {
                publication: publications[0],
            }
        })?;
        let mut migration_count = 0usize;
        for (index, publication) in publications.iter().copied().enumerate() {
            let record = self.publication(publication)?;
            let current_head = self
                .heads
                .get(&record.window)
                .copied()
                .ok_or(WindowPublicationError::StalePublication { publication })?;
            if record.state != PublicationState::Prepared {
                return Err(WindowPublicationError::PublicationNotPrepared { publication });
            }
            if !self.ui_managed_windows.contains_key(&record.window) {
                return Err(WindowPublicationError::StalePublication { publication });
            }
            if record.expected_head.is_some() || current_head.is_some() {
                return Err(WindowPublicationError::StalePublication { publication });
            }
            if current_head != record.expected_head {
                return Err(WindowPublicationError::StalePublication { publication });
            }
            if publications[..index].iter().any(|prior| {
                *prior == publication
                    || self
                        .publication(*prior)
                        .is_ok_and(|prior_record| prior_record.window == record.window)
            }) {
                return Err(WindowPublicationError::FreshWindowPublicationBatchMismatch);
            }
            migration_count = migration_count
                .checked_add(record.required_resource_retry_migrations.len())
                .ok_or(WindowPublicationError::PublicationCapacity { publication })?;
            members.push(ReservedFreshHeadBatchMember {
                publication,
                window: record.window,
            });
        }

        self.invalidated.try_reserve(migration_count).map_err(|_| {
            WindowPublicationError::PublicationCapacity {
                publication: publications[0],
            }
        })?;
        self.invalidated_set
            .try_reserve(migration_count)
            .map_err(|_| WindowPublicationError::PublicationCapacity {
                publication: publications[0],
            })?;
        Ok(ReservedFreshHeadBatch { members })
    }

    /// Publishes a previously reserved fresh head batch.
    ///
    /// This method performs no fallible queries, allocations, or callbacks. Every member was
    /// validated and every migration queue allocation was reserved before the caller acquired the
    /// commit capability.
    pub(super) fn publish_fresh_head_batch(&mut self, reservation: ReservedFreshHeadBatch) {
        for member in reservation.members {
            self.publish_reserved_fresh_head(member);
        }
    }

    fn publish_reserved_fresh_head(&mut self, member: ReservedFreshHeadBatchMember) {
        let publication = member.publication;
        let window = member.window;
        let required_resource_retry_migrations = {
            let record = self
                .publications
                .get_mut(publication.slot)
                .expect("a reserved fresh publication must remain live until commit");
            assert_eq!(record.state, PublicationState::Prepared);
            assert_eq!(record.window, window);
            assert_eq!(record.expected_head, None);
            std::mem::take(&mut record.required_resource_retry_migrations)
        };
        let head = self
            .heads
            .get_mut(&window)
            .expect("fresh batch reservation must retain a Window head slot");
        assert_eq!(*head, None);
        *head = Some(publication);
        self.ui_managed_windows
            .get_mut(&window)
            .expect("a published Window must retain its UI management record")
            .first_publication_committed = true;
        {
            let record = self
                .publications
                .get(publication.slot)
                .expect("the published head must retain its prepared products");
            self.unsatisfied_resource_interests
                .retain(|(placement, _), interest| {
                    record
                        .placements
                        .get(placement)
                        .is_none_or(|product| interest.attempt.sequence > product.attempt.sequence)
                });
        }
        for (placement, resource) in required_resource_retry_migrations {
            let migrate = self
                .unsatisfied_resource_interests
                .get_mut(&(placement, resource))
                .is_some_and(|interest| {
                    if interest.scheduled_for.is_some() {
                        interest.scheduled_for = Some(publication);
                        true
                    } else {
                        false
                    }
                });
            if migrate {
                self.queue_invalidation(placement, publication);
            }
        }
    }

    pub(super) fn head(&self, window: ScopeId) -> Option<WindowPublicationId> {
        #[cfg(test)]
        assert!(
            !self.panic_next_head_query.replace(false),
            "injected Window publication head query panic"
        );
        self.heads.get(&window).copied().flatten()
    }

    #[cfg(test)]
    pub(super) fn panic_next_head_query_for_test(&self) {
        self.panic_next_head_query.set(true);
    }

    #[cfg(test)]
    pub(super) fn fail_next_subscription_index_prepare_for_test(&self) {
        self.fail_next_subscription_index_prepare.set(true);
    }

    #[cfg(test)]
    pub(super) fn publication_placement_attempt_for_test(
        &self,
        publication: WindowPublicationId,
        placement: ViewPlacementId,
    ) -> Result<RenderAttemptId, WindowPublicationError> {
        self.publication(publication)?
            .placements
            .get(&placement)
            .map(|product| product.attempt)
            .ok_or(WindowPublicationError::StalePlacement { placement })
    }

    pub(super) fn publication_window(
        &self,
        publication: WindowPublicationId,
    ) -> Result<ScopeId, WindowPublicationError> {
        Ok(self.publication(publication)?.window)
    }

    pub(crate) fn contains_publication(&self, publication: WindowPublicationId) -> bool {
        self.publication(publication).is_ok()
    }

    pub(super) fn resolve_current_handler(
        &self,
        binding: WindowHandlerBinding,
        expected_kind: WindowHandlerKindId,
    ) -> Result<(crate::handler::HandlerId, ScopeId), WindowPublicationError> {
        let record = self.publication(binding.publication)?;
        if self.head(record.window) != Some(binding.publication) {
            return Err(WindowPublicationError::StaleHandlerBinding { binding });
        }
        let Some(product) = record.handlers.get(binding.slot as usize) else {
            return Err(WindowPublicationError::StaleHandlerBinding { binding });
        };
        let current_member = match product.membership {
            WindowHandlerMembership::WindowRoot { authored_by } => {
                authored_by.is_none_or(|placement| record.placements.contains_key(&placement))
            }
            WindowHandlerMembership::Placement(placement) => {
                record.placements.contains_key(&placement)
            }
        };
        if product.binding != binding || !current_member {
            return Err(WindowPublicationError::StaleHandlerBinding { binding });
        }
        if binding.kind != expected_kind {
            return Err(WindowPublicationError::HandlerKindMismatch {
                expected: expected_kind,
                actual: binding.kind,
            });
        }
        Ok((binding.handler, record.window))
    }

    pub(crate) fn is_current(
        &self,
        publication: WindowPublicationId,
        placement: ViewPlacementId,
    ) -> bool {
        self.is_current_publication_member(publication, placement)
            && self
                .placement(placement)
                .is_ok_and(|record| !record.detached)
    }

    pub(super) fn validate_current_placement_authoring_route(
        &self,
        window: ScopeId,
        publication: WindowPublicationId,
        placement: ViewPlacementId,
        entity: EntityId,
    ) -> Result<(), WindowPublicationError> {
        let record = self.publication(publication)?;
        let product = record
            .placements
            .get(&placement)
            .ok_or(WindowPublicationError::StalePlacement { placement })?;
        let placement_record = self.placement(placement)?;
        if record.state != PublicationState::Prepared
            || record.window != window
            || self.head(window) != Some(publication)
            || product.placement != placement
            || product.owner != entity
            || product.attempt.placement != placement
            || placement_record.detached
            || placement_record.window != window
            || placement_record.entity != entity
        {
            return Err(WindowPublicationError::PlacementAuthoringRouteMismatch { placement });
        }
        Ok(())
    }

    pub(super) fn reconstruction_members_are_live_at_checkpoint(
        &self,
        publication: WindowPublicationId,
        window: ScopeId,
        mut entity_is_live_at_revision: impl FnMut(EntityId, u64) -> bool,
        mut placement_owner_is_live: impl FnMut(OwnerId) -> bool,
    ) -> bool {
        let Ok(record) = self.publication(publication) else {
            return false;
        };
        if record.state != PublicationState::Prepared
            || record.window != window
            || self.head(window) != Some(publication)
        {
            return false;
        }

        record.placements.iter().all(|(placement_id, product)| {
            *placement_id == product.placement
                && product.attempt.placement == product.placement
                && self.placement(product.placement).is_ok_and(|placement| {
                    !placement.detached
                        && placement.entity == product.owner
                        && placement.window == window
                        && placement.created_in == publication
                        && placement_owner_is_live(placement.lifetime_owner)
                })
                && entity_is_live_at_revision(product.owner, product.owner_revision)
                && product
                    .entity_dependencies
                    .iter()
                    .all(|(entity, revision)| entity_is_live_at_revision(*entity, *revision))
        })
    }

    pub(super) fn reconstruction_entity_dependencies_at_checkpoint(
        &self,
        publication: WindowPublicationId,
        window: ScopeId,
    ) -> Option<Vec<ReconstructionPlacementEntityDependencies>> {
        let record = self.publication(publication).ok()?;
        if record.state != PublicationState::Prepared
            || record.window != window
            || self.head(window) != Some(publication)
        {
            return None;
        }

        let mut placements = record
            .placements
            .values()
            .map(|product| {
                self.placement(product.placement)
                    .map(|placement| (placement.rank, product))
                    .ok()
            })
            .collect::<Option<Vec<_>>>()?;
        placements.sort_unstable_by_key(|(rank, _)| *rank);
        Some(
            placements
                .into_iter()
                .map(|(_, product)| ReconstructionPlacementEntityDependencies {
                    owner: product.owner,
                    owner_revision: product.owner_revision,
                    entity_dependencies: product.entity_dependencies.clone(),
                })
                .collect(),
        )
    }

    fn is_current_publication_member(
        &self,
        publication: WindowPublicationId,
        placement: ViewPlacementId,
    ) -> bool {
        self.publication(publication).is_ok_and(|record| {
            self.head(record.window) == Some(publication)
                && record.placements.contains_key(&placement)
        })
    }

    pub(crate) fn extension_point_dependency_candidates(
        &self,
    ) -> Vec<(
        WindowPublicationId,
        ViewPlacementId,
        Vec<ExtensionPointDependency>,
    )> {
        let mut candidates = Vec::new();
        for publication in self.heads.values().copied().flatten() {
            let Ok(record) = self.publication(publication) else {
                continue;
            };
            for product in record.placements.values() {
                if product.extension_point_dependencies.is_empty() {
                    continue;
                }
                let Ok(placement) = self.placement(product.placement) else {
                    continue;
                };
                candidates.push((
                    placement.rank,
                    publication,
                    product.placement,
                    product.extension_point_dependencies.clone(),
                ));
            }
        }
        candidates.sort_unstable_by_key(|(rank, _, _, _)| *rank);
        candidates
            .into_iter()
            .map(|(_, publication, placement, dependencies)| (publication, placement, dependencies))
            .collect()
    }

    pub(super) fn invalidate_entity(&mut self, entity: EntityId) {
        let heads: Vec<_> = self.heads.values().copied().flatten().collect();
        for publication in heads {
            let placements: Vec<_> = self
                .publication(publication)
                .into_iter()
                .flat_map(|record| record.placements.values())
                .filter(|product| {
                    product.owner == entity
                        || product
                            .entity_dependencies
                            .iter()
                            .any(|(source, _)| *source == entity)
                })
                .map(|product| product.placement)
                .collect();
            for placement in placements {
                self.queue_invalidation(placement, publication);
            }
        }
    }

    pub(crate) fn invalidate_view_placement(
        &mut self,
        publication: WindowPublicationId,
        placement: ViewPlacementId,
    ) {
        if self.is_current(publication, placement) {
            self.queue_invalidation(placement, publication);
        }
    }

    pub(super) fn record_unsatisfied_resource_interest(
        &mut self,
        publication: WindowPublicationId,
        attempt: RenderAttemptId,
        request_scope: ScopeId,
        resource: ResourceId,
        resolution_stamp: u64,
    ) {
        if !self.attempt_can_mutate_unsatisfied_resource_interest(publication, attempt) {
            return;
        }
        let Ok(placement) = self.placement(attempt.placement) else {
            return;
        };
        if placement.window != request_scope {
            return;
        }

        let key = (attempt.placement, resource);
        if self
            .unsatisfied_resource_interests
            .get(&key)
            .is_some_and(|current| current.attempt.sequence >= attempt.sequence)
        {
            return;
        }
        self.unsatisfied_resource_interests.insert(
            key,
            UnsatisfiedResourceInterest {
                attempt,
                request_scope,
                resolution_stamp,
                scheduled_for: None,
            },
        );
    }

    pub(super) fn clear_unsatisfied_resource_interest(
        &mut self,
        publication: WindowPublicationId,
        attempt: RenderAttemptId,
        resource: ResourceId,
    ) {
        if !self.attempt_can_mutate_unsatisfied_resource_interest(publication, attempt) {
            return;
        }
        let key = (attempt.placement, resource);
        if self
            .unsatisfied_resource_interests
            .get(&key)
            .is_some_and(|current| current.attempt.sequence <= attempt.sequence)
        {
            self.unsatisfied_resource_interests.remove(&key);
        }
    }

    pub(super) fn clear_unsatisfied_resource_interests_for_scopes(
        &mut self,
        scopes: &HashSet<ScopeId>,
    ) {
        self.unsatisfied_resource_interests
            .retain(|_, interest| !scopes.contains(&interest.request_scope));
    }

    pub(super) fn unsatisfied_resource_interest_candidates(
        &self,
        resources: &HashSet<ResourceId>,
    ) -> Vec<UnsatisfiedResourceInterestCandidate> {
        let mut candidates = self
            .unsatisfied_resource_interests
            .iter()
            .filter_map(|((placement, resource), interest)| {
                (resources.contains(resource) && interest.scheduled_for.is_none()).then_some((
                    self.placements
                        .get(placement.slot)
                        .map_or(u64::MAX, |record| record.rank),
                    UnsatisfiedResourceInterestCandidate {
                        attempt: interest.attempt,
                        request_scope: interest.request_scope,
                        resource: *resource,
                        resolution_stamp: interest.resolution_stamp,
                    },
                ))
            })
            .collect::<Vec<_>>();
        candidates.sort_by_key(|(rank, _)| *rank);
        candidates
            .into_iter()
            .map(|(_, candidate)| candidate)
            .collect()
    }

    pub(super) fn schedule_unsatisfied_resource_interests(
        &mut self,
        candidates: &[UnsatisfiedResourceInterestCandidate],
    ) {
        for candidate in candidates {
            let key = (candidate.attempt.placement, candidate.resource);
            let exact_unscheduled =
                self.unsatisfied_resource_interests
                    .get(&key)
                    .is_some_and(|interest| {
                        interest.attempt == candidate.attempt
                            && interest.request_scope == candidate.request_scope
                            && interest.resolution_stamp == candidate.resolution_stamp
                            && interest.scheduled_for.is_none()
                    });
            if !exact_unscheduled {
                continue;
            }
            let Some(publication) = self.head(candidate.request_scope) else {
                self.unsatisfied_resource_interests.remove(&key);
                continue;
            };
            if !self.is_current(publication, candidate.attempt.placement) {
                self.unsatisfied_resource_interests.remove(&key);
                continue;
            }

            self.queue_invalidation(candidate.attempt.placement, publication);
            if let Some(interest) = self.unsatisfied_resource_interests.get_mut(&key)
                && interest.attempt == candidate.attempt
            {
                interest.scheduled_for = Some(publication);
            }
        }
    }

    pub(super) fn take_invalidated(&mut self) -> Vec<InvalidatedViewPlacement> {
        let mut invalidated = std::mem::take(&mut self.invalidated);
        invalidated
            .retain(|entry| self.is_current_publication_member(entry.publication, entry.placement));
        self.invalidated_set.clear();
        invalidated
    }

    pub(super) fn try_take_invalidated_for_window(
        &mut self,
        window: ScopeId,
    ) -> Result<Vec<InvalidatedViewPlacement>, std::collections::TryReserveError> {
        let pending_len = self.invalidated.len();
        let mut selected = Vec::new();
        selected.try_reserve(pending_len)?;
        self.invalidated_set
            .try_reserve(pending_len.saturating_sub(self.invalidated_set.len()))?;

        // All fallible allocation completes above. Retain unrelated live invalidations in their
        // original order while moving only this exact Window's current entries into the caller's
        // frame-local batch.
        let mut retained = std::mem::take(&mut self.invalidated);
        retained.retain(|entry| {
            if !self.is_current_publication_member(entry.publication, entry.placement) {
                return false;
            }
            if entry.window == window {
                selected.push(*entry);
                false
            } else {
                true
            }
        });

        self.invalidated_set.clear();
        for entry in &retained {
            let inserted = self
                .invalidated_set
                .insert((entry.placement, entry.publication));
            debug_assert!(inserted, "the invalidation queue must remain deduplicated");
        }
        self.invalidated = retained;
        Ok(selected)
    }

    pub(super) fn restore_invalidated(
        &mut self,
        invalidated: impl IntoIterator<Item = InvalidatedViewPlacement>,
    ) {
        for entry in invalidated {
            if self.is_current_publication_member(entry.publication, entry.placement) {
                self.queue_invalidation(entry.placement, entry.publication);
            }
        }
    }

    fn queue_invalidation(&mut self, placement: ViewPlacementId, publication: WindowPublicationId) {
        let Ok(window) = self.publication(publication).map(|record| record.window) else {
            return;
        };
        if self.invalidated_set.insert((placement, publication)) {
            self.invalidated.push(InvalidatedViewPlacement {
                window,
                placement,
                publication,
            });
        }
    }

    fn clear_unsatisfied_resource_interests_for_placement(&mut self, placement: ViewPlacementId) {
        self.unsatisfied_resource_interests
            .retain(|(current, _), _| *current != placement);
    }

    fn attempt_can_mutate_unsatisfied_resource_interest(
        &self,
        publication: WindowPublicationId,
        attempt: RenderAttemptId,
    ) -> bool {
        let Ok(candidate) = self.publication(publication) else {
            return false;
        };
        if candidate.state != PublicationState::Draft
            || self.head(candidate.window) != candidate.expected_head
        {
            return false;
        }
        let Some(current) = self.head(candidate.window) else {
            return false;
        };
        if !self.is_current(current, attempt.placement) {
            return false;
        }
        self.publication(current)
            .ok()
            .and_then(|record| record.placements.get(&attempt.placement))
            .is_some_and(|product| attempt.sequence > product.attempt.sequence)
    }

    fn remove_invalidations_for_publication(&mut self, publication: WindowPublicationId) {
        self.invalidated
            .retain(|entry| entry.publication != publication);
        self.invalidated_set
            .retain(|(_, current)| *current != publication);
    }

    pub(super) fn placement_rank(
        &self,
        placement: ViewPlacementId,
    ) -> Result<u64, WindowPublicationError> {
        let record = self.placement(placement)?;
        if record.detached {
            return Err(WindowPublicationError::StalePlacement { placement });
        }
        Ok(record.rank)
    }

    fn placement(
        &self,
        placement: ViewPlacementId,
    ) -> Result<&PlacementRecord, WindowPublicationError> {
        if placement.runtime != self.runtime {
            return Err(WindowPublicationError::ForeignPlacement { placement });
        }
        self.placements
            .get(placement.slot)
            .ok_or(WindowPublicationError::StalePlacement { placement })
    }

    fn placement_mut(
        &mut self,
        placement: ViewPlacementId,
    ) -> Result<&mut PlacementRecord, WindowPublicationError> {
        if placement.runtime != self.runtime {
            return Err(WindowPublicationError::ForeignPlacement { placement });
        }
        self.placements
            .get_mut(placement.slot)
            .ok_or(WindowPublicationError::StalePlacement { placement })
    }

    pub(super) fn publication(
        &self,
        publication: WindowPublicationId,
    ) -> Result<&PublicationRecord, WindowPublicationError> {
        if publication.runtime != self.runtime {
            return Err(WindowPublicationError::ForeignPublication { publication });
        }
        self.publications
            .get(publication.slot)
            .ok_or(WindowPublicationError::StalePublication { publication })
    }

    fn publication_mut(
        &mut self,
        publication: WindowPublicationId,
    ) -> Result<&mut PublicationRecord, WindowPublicationError> {
        if publication.runtime != self.runtime {
            return Err(WindowPublicationError::ForeignPublication { publication });
        }
        self.publications
            .get_mut(publication.slot)
            .ok_or(WindowPublicationError::StalePublication { publication })
    }
}
