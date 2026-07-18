use std::collections::{HashMap, HashSet};

use slotmap::SlotMap;

use fret_core::AppWindowId;

use crate::entity::EntityId;
use crate::owner::{OwnerId, RuntimeId};
use crate::resource::{ResourceDependency, ScopeId};

use super::attempt::SealedViewRenderAttempt;
use super::contract::{ViewPlacementSlot, WindowPublicationSlot};
use super::handler_binding::PublishedWindowHandler;
use super::{
    InvalidatedViewPlacement, RenderAttemptId, ViewPlacementId, WindowHandlerBinding,
    WindowHandlerKindId, WindowPublicationError, WindowPublicationId,
};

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

pub(super) struct PreparedPlacementProduct {
    pub(super) placement: ViewPlacementId,
    pub(super) owner: EntityId,
    pub(super) attempt: RenderAttemptId,
    pub(super) resource_dependencies: Vec<ResourceDependency>,
    pub(super) entity_dependencies: Vec<(EntityId, u64)>,
}

pub(super) struct PublishedPlacementProduct {
    pub(super) placement: ViewPlacementId,
    pub(super) owner: EntityId,
    attempt: RenderAttemptId,
    entity_dependencies: Vec<(EntityId, u64)>,
}

pub(super) struct PublicationRecord {
    window: ScopeId,
    expected_head: Option<WindowPublicationId>,
    state: PublicationState,
    created_placements: Vec<ViewPlacementId>,
    pub(super) placements: HashMap<ViewPlacementId, PublishedPlacementProduct>,
    handlers: Vec<PublishedWindowHandler>,
}

pub(super) struct PreparedPublicationProducts {
    pub(super) resource_dependencies: Vec<(ViewPlacementId, Vec<ResourceDependency>)>,
    pub(super) removed_placement_owners: Vec<OwnerId>,
}

pub(super) struct RemovedPublicationProducts {
    pub(super) window: ScopeId,
    pub(super) handlers: Vec<WindowHandlerBinding>,
    pub(super) placement_owners: Vec<OwnerId>,
}

pub(super) struct RemovedWindowProducts {
    pub(super) publications: Vec<(WindowPublicationId, Vec<WindowHandlerBinding>)>,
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
    pub(super) ui_managed_windows: HashSet<ScopeId>,
    invalidated: Vec<InvalidatedViewPlacement>,
    invalidated_set: HashSet<(ViewPlacementId, WindowPublicationId)>,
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
            ui_managed_windows: HashSet::new(),
            invalidated: Vec::new(),
            invalidated_set: HashSet::new(),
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

    #[cfg(test)]
    pub(super) fn placement_owner(
        &self,
        placement: ViewPlacementId,
    ) -> Result<OwnerId, WindowPublicationError> {
        Ok(self.placement(placement)?.lifetime_owner)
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
            created_placements: Vec::new(),
            placements: HashMap::new(),
            handlers: Vec::new(),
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

    pub(super) const fn ui_authority_attached(&self) -> bool {
        self.ui_authority_attached
    }

    pub(super) fn release_ui_authority(&mut self) {
        self.ui_authority_attached = false;
    }

    pub(super) fn manage_window(&mut self, window: ScopeId) -> Result<(), WindowPublicationError> {
        if self.ui_managed_windows.contains(&window) {
            return Ok(());
        }
        self.ui_managed_windows
            .try_reserve(1)
            .map_err(|_| WindowPublicationError::UiManagementCapacity { window })?;
        self.ui_managed_windows.insert(window);
        Ok(())
    }

    pub(crate) fn is_ui_managed(&self, window: ScopeId) -> bool {
        self.ui_managed_windows.contains(&window)
    }

    pub(super) fn managed_window_scopes(&self) -> Vec<ScopeId> {
        self.ui_managed_windows.iter().copied().collect()
    }

    pub(super) fn fail_close_ui_managed_heads(&mut self) {
        for window in &self.ui_managed_windows {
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

    pub(super) fn mark_prepared(
        &mut self,
        publication: WindowPublicationId,
        products: Vec<PreparedPlacementProduct>,
        handlers: Vec<PublishedWindowHandler>,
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
        if self.head(window) != expected_head {
            return Err(WindowPublicationError::StalePublication { publication });
        }
        if self.publications.iter().any(|(slot, candidate)| {
            let candidate_id = WindowPublicationId::new(self.runtime, slot);
            candidate_id != publication
                && candidate.window == window
                && candidate.state == PublicationState::Prepared
                && candidate.expected_head == self.head(window)
        }) {
            return Err(WindowPublicationError::PreparedPublicationExists { window });
        }
        let retained: HashSet<_> = products.iter().map(|product| product.placement).collect();
        let omitted_candidates: Vec<_> = created_placements
            .into_iter()
            .filter(|placement| !retained.contains(placement))
            .collect();
        let removed_placement_owners = omitted_candidates
            .into_iter()
            .filter_map(|placement| self.remove_placement_record(placement))
            .collect();
        let mut resource_dependencies = Vec::with_capacity(products.len());
        let record = self.publication_mut(publication)?;
        record.placements = products
            .into_iter()
            .map(|product| {
                resource_dependencies.push((product.placement, product.resource_dependencies));
                (
                    product.placement,
                    PublishedPlacementProduct {
                        placement: product.placement,
                        owner: product.owner,
                        attempt: product.attempt,
                        entity_dependencies: product.entity_dependencies,
                    },
                )
            })
            .collect();
        debug_assert!(
            handlers
                .iter()
                .all(|handler| record.placements.contains_key(&handler.placement))
        );
        record.handlers = handlers;
        record.state = PublicationState::Prepared;
        Ok(PreparedPublicationProducts {
            resource_dependencies,
            removed_placement_owners,
        })
    }

    pub(super) fn publish_head(
        &mut self,
        publication: WindowPublicationId,
    ) -> Option<WindowPublicationId> {
        let (window, expected_head) = {
            let record = self
                .publication(publication)
                .expect("a prepared publication must remain live until publish");
            assert_eq!(record.state, PublicationState::Prepared);
            (record.window, record.expected_head)
        };
        let current = self.head(window);
        assert_eq!(
            current, expected_head,
            "a prepared publication head cannot change before its infallible swap"
        );
        self.heads
            .get_mut(&window)
            .expect("prepare must reserve the Window head before publish")
            .replace(publication)
    }

    pub(super) fn abort(
        &mut self,
        publication: WindowPublicationId,
    ) -> Option<RemovedPublicationProducts> {
        if publication.runtime != self.runtime {
            return None;
        }
        let record = self.publications.get(publication.slot)?;
        if self.head(record.window) == Some(publication) {
            return None;
        }
        let record = self
            .publications
            .remove(publication.slot)
            .expect("a checked publication must remain live until abort");
        let placement_owners = record
            .created_placements
            .iter()
            .filter_map(|placement| self.remove_placement_record(*placement))
            .collect();
        Some(RemovedPublicationProducts {
            window: record.window,
            handlers: record
                .handlers
                .into_iter()
                .map(|handler| handler.binding)
                .collect(),
            placement_owners,
        })
    }

    pub(super) fn remove_retired(
        &mut self,
        publication: WindowPublicationId,
    ) -> Option<RemovedPublicationProducts> {
        if publication.runtime != self.runtime {
            return None;
        }
        let retired = self.publications.get(publication.slot)?;
        if self.head(retired.window) == Some(publication) {
            return None;
        }
        let retired = self
            .publications
            .remove(publication.slot)
            .expect("a checked retired publication must remain live until removal");
        let mut placement_owners = Vec::new();
        for placement in retired.placements.into_keys() {
            let remains_current = self
                .head(retired.window)
                .and_then(|head| self.publication(head).ok())
                .is_some_and(|current| current.placements.contains_key(&placement));
            if !remains_current {
                placement_owners.extend(self.remove_placement_record(placement));
            }
        }
        self.remove_invalidations_for_publication(publication);
        Some(RemovedPublicationProducts {
            window: retired.window,
            handlers: retired
                .handlers
                .into_iter()
                .map(|handler| handler.binding)
                .collect(),
            placement_owners,
        })
    }

    pub(super) fn head(&self, window: ScopeId) -> Option<WindowPublicationId> {
        self.heads.get(&window).copied().flatten()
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
        if product.binding != binding || !record.placements.contains_key(&product.placement) {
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

    pub(crate) fn invalidate_resource_consumer(
        &mut self,
        publication: WindowPublicationId,
        placement: ViewPlacementId,
    ) {
        if self.is_current(publication, placement) {
            self.queue_invalidation(placement, publication);
        }
    }

    pub(super) fn begin_window_retirement(&mut self, window: ScopeId) -> RemovedWindowProducts {
        let publications: Vec<_> = self
            .publications
            .iter()
            .filter_map(|(slot, record)| {
                (record.window == window).then_some(WindowPublicationId::new(self.runtime, slot))
            })
            .collect();
        let placements: Vec<_> = self
            .placements
            .iter()
            .filter_map(|(slot, record)| {
                (record.window == window).then_some(ViewPlacementId::new(self.runtime, slot))
            })
            .collect();
        let placement_owners = placements
            .into_iter()
            .filter_map(|placement| self.remove_placement_record(placement))
            .collect();
        let mut removed = Vec::with_capacity(publications.len());
        for publication in &publications {
            let handlers = self
                .publications
                .remove(publication.slot)
                .into_iter()
                .flat_map(|record| record.handlers)
                .map(|handler| handler.binding)
                .collect();
            removed.push((*publication, handlers));
            self.remove_invalidations_for_publication(*publication);
        }
        self.heads.remove(&window);
        RemovedWindowProducts {
            publications: removed,
            placement_owners,
        }
    }

    pub(super) fn finish_window_retirement(&mut self, window: ScopeId) {
        self.ui_managed_windows.remove(&window);
        if let Some(platform_window) = self.platform_window_by_scope.remove(&window) {
            self.scope_by_platform_window.remove(&platform_window);
        }
    }

    pub(super) fn take_invalidated(&mut self) -> Vec<InvalidatedViewPlacement> {
        let mut invalidated = std::mem::take(&mut self.invalidated);
        invalidated
            .retain(|entry| self.is_current_publication_member(entry.publication, entry.placement));
        self.invalidated_set.clear();
        invalidated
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
