use std::collections::{HashMap, HashSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::{Rc, Weak};

use slotmap::SlotMap;

use fret_core::AppWindowId;

use crate::application::{Application, RuntimeInner};
use crate::entity::{Entity, EntityError, EntityId, EntityRenderPin};
use crate::owner::RuntimeId;
use crate::resource::{
    Resource, ResourceDependency, ResourceError, ScopeError, ScopeId, ScopeKind,
};
use crate::task::dispose_panic_payload;

slotmap::new_key_type! {
    struct ViewPlacementSlot;
    struct WindowPublicationSlot;
}

/// Runtime-scoped identity for one occurrence of an Entity-backed View.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ViewPlacementId {
    runtime: RuntimeId,
    slot: ViewPlacementSlot,
}

impl ViewPlacementId {
    const fn new(runtime: RuntimeId, slot: ViewPlacementSlot) -> Self {
        Self { runtime, slot }
    }
}

/// Runtime-scoped identity for one complete candidate Window publication.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WindowPublicationId {
    runtime: RuntimeId,
    slot: WindowPublicationSlot,
}

impl WindowPublicationId {
    const fn new(runtime: RuntimeId, slot: WindowPublicationSlot) -> Self {
        Self { runtime, slot }
    }
}

/// Monotonic render-attempt identity within one placement lifetime.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RenderAttemptId {
    placement: ViewPlacementId,
    sequence: u64,
}

impl RenderAttemptId {
    pub const fn placement_id(self) -> ViewPlacementId {
        self.placement
    }

    pub const fn sequence(self) -> u64 {
        self.sequence
    }
}

/// One current placement invalidated at a specific Window publication.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct InvalidatedViewPlacement {
    window: ScopeId,
    placement: ViewPlacementId,
    publication: WindowPublicationId,
}

impl InvalidatedViewPlacement {
    pub const fn window_scope(self) -> ScopeId {
        self.window
    }

    pub const fn placement_id(self) -> ViewPlacementId {
        self.placement
    }

    pub const fn publication_id(self) -> WindowPublicationId {
        self.publication
    }
}

/// A checked placement, attempt, or publication transition failure.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum WindowPublicationError {
    #[error(transparent)]
    Runtime(#[from] crate::restart::RuntimeEntryError),
    #[error(transparent)]
    Scope(#[from] ScopeError),
    #[error(transparent)]
    Entity(#[from] EntityError),
    #[error(transparent)]
    Resource(#[from] ResourceError),
    #[error("placement {placement:?} belongs to another application")]
    ForeignPlacement { placement: ViewPlacementId },
    #[error("placement {placement:?} is stale")]
    StalePlacement { placement: ViewPlacementId },
    #[error("placement {placement:?} is not available to publication {publication:?}")]
    PlacementPublicationMismatch {
        placement: ViewPlacementId,
        publication: WindowPublicationId,
    },
    #[error("view-placement rank overflow")]
    PlacementRankOverflow,
    #[error("publication {publication:?} belongs to another application")]
    ForeignPublication { publication: WindowPublicationId },
    #[error("publication {publication:?} is stale")]
    StalePublication { publication: WindowPublicationId },
    #[error("publication {publication:?} is no longer a detached draft")]
    DraftAlreadyConsumed { publication: WindowPublicationId },
    #[error("unable to reserve placement cleanup state for publication {publication:?}")]
    PublicationCapacity { publication: WindowPublicationId },
    #[error("publication {publication:?} is no longer prepared")]
    PublicationNotPrepared { publication: WindowPublicationId },
    #[error("Window {window:?} already has an inactive prepared publication")]
    PreparedPublicationExists { window: ScopeId },
    #[error("placement {placement:?} belongs to a different Window")]
    PlacementWindowMismatch { placement: ViewPlacementId },
    #[error("attempt {attempt:?} belongs to a different publication")]
    AttemptPublicationMismatch { attempt: RenderAttemptId },
    #[error("placement {placement:?} appears more than once in one publication")]
    DuplicatePlacement { placement: ViewPlacementId },
    #[error("attempt {attempt:?} was superseded by a newer attempt")]
    SupersededAttempt { attempt: RenderAttemptId },
    #[error("Entity {entity:?} changed while placement {placement:?} was rendering")]
    EntityRevisionChanged {
        entity: EntityId,
        placement: ViewPlacementId,
    },
    #[error("Window scope resolution changed while placement {placement:?} was rendering")]
    ScopeResolutionChanged { placement: ViewPlacementId },
    #[error("a Resource dependency changed while placement {placement:?} was rendering")]
    ResourceDependencyChanged { placement: ViewPlacementId },
    #[error("render-attempt sequence overflow for placement {placement:?}")]
    AttemptSequenceOverflow { placement: ViewPlacementId },
    #[error("placement {placement:?} cannot observe its owner Entity as a source dependency")]
    SelfDependency { placement: ViewPlacementId },
    #[error("platform Window {platform_window:?} is already bound to Window scope {scope:?}")]
    PlatformWindowAlreadyBound {
        platform_window: AppWindowId,
        scope: ScopeId,
    },
    #[error("Window scope {scope:?} is already bound to platform Window {platform_window:?}")]
    WindowScopeAlreadyBound {
        scope: ScopeId,
        platform_window: AppWindowId,
    },
    #[error("this Application already has an attached Window UI authority")]
    UiAuthorityAlreadyAttached,
    #[error("the Window UI authority is stale or belongs to another Application")]
    InvalidUiAuthority,
    #[error("unable to reserve Window UI management state for scope {window:?}")]
    UiManagementCapacity { window: ScopeId },
    #[error("Window scope {window:?} is not managed by this Window UI authority")]
    WindowNotUiManaged { window: ScopeId },
    #[error("platform Window {platform_window:?} is not bound to a Window scope")]
    UnboundPlatformWindow { platform_window: AppWindowId },
    #[error("Window scope {scope:?} is not bound to a platform Window")]
    UnboundWindowScope { scope: ScopeId },
}

/// Exclusive integration capability for one Application's Window UI publication owner.
#[doc(hidden)]
pub struct WindowUiAuthority {
    lease: Option<WindowUiAuthorityLease>,
}

struct WindowUiAuthorityLease {
    runtime: Weak<RuntimeInner>,
    active: bool,
}

impl WindowUiAuthority {
    pub fn validate(&self, app: &Application) -> Result<(), WindowPublicationError> {
        let lease = self
            .lease
            .as_ref()
            .filter(|lease| lease.active)
            .ok_or(WindowPublicationError::InvalidUiAuthority)?;
        let runtime = lease
            .runtime
            .upgrade()
            .ok_or(WindowPublicationError::InvalidUiAuthority)?;
        if !Rc::ptr_eq(&runtime, app.runtime())
            || !runtime.window_publications.borrow().ui_authority_attached()
        {
            return Err(WindowPublicationError::InvalidUiAuthority);
        }
        Ok(())
    }

    pub fn manage_window(
        &self,
        app: &mut Application,
        window: ScopeId,
    ) -> Result<(), WindowPublicationError> {
        self.validate(app)?;
        if app.scope_kind(window)? != ScopeKind::Window {
            return Err(ScopeError::KindMismatch {
                scope: window,
                expected: ScopeKind::Window,
                actual: app.scope_kind(window)?,
            }
            .into());
        }
        app.runtime()
            .window_publications
            .borrow_mut()
            .manage_window(window)
    }

    pub fn managed_window_scopes(
        &self,
        app: &Application,
    ) -> Result<Vec<ScopeId>, WindowPublicationError> {
        self.validate(app)?;
        Ok(app
            .runtime()
            .window_publications
            .borrow()
            .managed_window_scopes())
    }

    pub fn request_retirement_restart(
        &self,
        app: &Application,
        window: ScopeId,
        publication: WindowPublicationId,
    ) -> Result<(), WindowPublicationError> {
        self.validate(app)?;
        app.runtime().request_restart(
            crate::restart::RuntimeRestartReason::UiPublicationRetirementPanicked {
                window,
                publication,
            },
        );
        Ok(())
    }

    pub fn abandon(&mut self) {
        if let Some(mut lease) = self.lease.take()
            && std::mem::replace(&mut lease.active, false)
            && let Some(runtime) = lease.runtime.upgrade()
        {
            runtime.abandon_window_ui_authority();
        }
    }
}

impl std::fmt::Debug for WindowUiAuthority {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("WindowUiAuthority")
            .field(
                "active",
                &self.lease.as_ref().is_some_and(|lease| lease.active),
            )
            .finish_non_exhaustive()
    }
}

impl Drop for WindowUiAuthorityLease {
    fn drop(&mut self) {
        if std::mem::replace(&mut self.active, false)
            && let Some(runtime) = self.runtime.upgrade()
        {
            runtime.release_or_abandon_window_ui_authority();
        }
    }
}

/// A detached Window candidate. Dropping it aborts the candidate.
pub struct WindowPublicationDraft {
    runtime: Weak<RuntimeInner>,
    id: WindowPublicationId,
    window: ScopeId,
    active: bool,
}

impl WindowPublicationDraft {
    pub const fn id(&self) -> WindowPublicationId {
        self.id
    }

    fn disarm(&mut self) {
        self.active = false;
    }
}

impl std::fmt::Debug for WindowPublicationDraft {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("WindowPublicationDraft")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

impl Drop for WindowPublicationDraft {
    fn drop(&mut self) {
        if self.active
            && let Some(runtime) = self.runtime.upgrade()
        {
            runtime.abort_window_publication(self.id);
        }
    }
}

/// One in-progress placement render. Observations remain private until sealing.
pub struct ViewRenderAttempt {
    runtime: Weak<RuntimeInner>,
    publication: WindowPublicationId,
    window: ScopeId,
    id: RenderAttemptId,
    owner: EntityId,
    owner_revision: u64,
    scope_stamp: u64,
    resource_dependencies: Vec<ResourceDependency>,
    entity_dependencies: Vec<(EntityId, u64)>,
    pins: RenderPinBatch,
}

impl ViewRenderAttempt {
    pub const fn id(&self) -> RenderAttemptId {
        self.id
    }

    pub fn read_resource<T: 'static, R>(
        &mut self,
        resource: Resource<T>,
        read: impl FnOnce(&T) -> R,
    ) -> Result<R, WindowPublicationError> {
        let runtime = self.runtime()?;
        let (dependency, value) = runtime.read_resource_for_view(self.window, resource, read)?;
        self.track_resource_dependency(dependency);
        Ok(value)
    }

    pub fn read_optional_resource<T: 'static, R>(
        &mut self,
        resource: Resource<T>,
        read: impl FnOnce(&T) -> R,
    ) -> Result<Option<R>, WindowPublicationError> {
        let runtime = self.runtime()?;
        let (dependency, value) =
            runtime.read_optional_resource_for_view(self.window, resource, read)?;
        self.track_resource_dependency(dependency);
        Ok(value)
    }

    pub fn read_entity<T: 'static, R>(
        &mut self,
        entity: &Entity<T>,
        read: impl FnOnce(&T) -> R,
    ) -> Result<R, WindowPublicationError> {
        let runtime = self.runtime()?;
        entity.validate_runtime_affinity(&runtime)?;
        if entity.id() == self.owner {
            return Err(WindowPublicationError::SelfDependency {
                placement: self.id.placement,
            });
        }
        let revision = runtime.entity_revision(entity.id())?;
        let existing = self
            .entity_dependencies
            .iter()
            .position(|(current, _)| *current == entity.id());
        if existing.is_none() {
            self.entity_dependencies.reserve(1);
            self.pins.reserve_source();
            let pin = runtime.pin_entity_for_render(entity.id())?;
            self.pins.push_source(pin);
        }
        let result = runtime.read_entity_by_id(entity.id(), "View render Entity read", read)?;
        if let Some(index) = existing {
            self.entity_dependencies[index].1 = revision;
        } else {
            self.entity_dependencies.push((entity.id(), revision));
        }
        Ok(result)
    }

    pub fn seal(self) -> SealedViewRenderAttempt {
        SealedViewRenderAttempt {
            publication: self.publication,
            window: self.window,
            id: self.id,
            owner: self.owner,
            owner_revision: self.owner_revision,
            scope_stamp: self.scope_stamp,
            resource_dependencies: self.resource_dependencies,
            entity_dependencies: self.entity_dependencies,
            pins: self.pins,
        }
    }

    fn runtime(&self) -> Result<Rc<RuntimeInner>, WindowPublicationError> {
        self.runtime
            .upgrade()
            .ok_or(WindowPublicationError::StalePublication {
                publication: self.publication,
            })
    }

    fn track_resource_dependency(&mut self, dependency: ResourceDependency) {
        self.resource_dependencies.retain(|current| {
            current.request_scope() != dependency.request_scope()
                || current.resource_id() != dependency.resource_id()
        });
        self.resource_dependencies.push(dependency);
    }
}

impl std::fmt::Debug for ViewRenderAttempt {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ViewRenderAttempt")
            .field("publication", &self.publication)
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

/// A code-free observation product ready for publication validation.
#[derive(Debug)]
pub struct SealedViewRenderAttempt {
    publication: WindowPublicationId,
    window: ScopeId,
    id: RenderAttemptId,
    owner: EntityId,
    owner_revision: u64,
    scope_stamp: u64,
    resource_dependencies: Vec<ResourceDependency>,
    entity_dependencies: Vec<(EntityId, u64)>,
    pins: RenderPinBatch,
}

struct RenderPinBatch {
    runtime: Weak<RuntimeInner>,
    window: ScopeId,
    publication: WindowPublicationId,
    owner: Option<EntityRenderPin>,
    sources: Vec<EntityRenderPin>,
}

impl RenderPinBatch {
    fn new(
        runtime: Weak<RuntimeInner>,
        window: ScopeId,
        publication: WindowPublicationId,
        owner: EntityRenderPin,
    ) -> Self {
        Self {
            runtime,
            window,
            publication,
            owner: Some(owner),
            sources: Vec::new(),
        }
    }

    fn reserve_source(&mut self) {
        self.sources.reserve(1);
    }

    fn push_source(&mut self, source: EntityRenderPin) {
        self.sources.push(source);
    }
}

impl std::fmt::Debug for RenderPinBatch {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RenderPinBatch")
            .field("window", &self.window)
            .field("publication", &self.publication)
            .field("source_count", &self.sources.len())
            .finish_non_exhaustive()
    }
}

impl Drop for RenderPinBatch {
    fn drop(&mut self) {
        let mut panicked = false;
        while let Some(source) = self.sources.pop() {
            panicked |= release_render_pin(source);
        }
        if let Some(owner) = self.owner.take() {
            panicked |= release_render_pin(owner);
        }
        if panicked && let Some(runtime) = self.runtime.upgrade() {
            runtime.request_restart(
                crate::restart::RuntimeRestartReason::UiPublicationPinReleasePanicked {
                    window: self.window,
                    publication: self.publication,
                },
            );
        }
    }
}

type PreparedAttemptPins = Vec<RenderPinBatch>;

struct PreparedPinBatch {
    _pins: PreparedAttemptPins,
}

impl PreparedPinBatch {
    fn new(pins: PreparedAttemptPins) -> Self {
        Self { _pins: pins }
    }
}

fn release_render_pin(pin: EntityRenderPin) -> bool {
    match catch_unwind(AssertUnwindSafe(|| drop(pin))) {
        Ok(()) => false,
        Err(panic) => {
            let _ = dispose_panic_payload(panic);
            true
        }
    }
}

struct WindowPublicationPreparation {
    draft: Option<WindowPublicationDraft>,
    attempts: Option<Vec<SealedViewRenderAttempt>>,
    pins: Option<PreparedPinBatch>,
}

impl WindowPublicationPreparation {
    fn new(draft: WindowPublicationDraft, attempts: Vec<SealedViewRenderAttempt>) -> Self {
        Self {
            draft: Some(draft),
            attempts: Some(attempts),
            pins: None,
        }
    }

    fn id(&self) -> WindowPublicationId {
        self.draft
            .as_ref()
            .expect("an active preparation must retain its draft")
            .id
    }

    fn runtime(&self) -> Result<Rc<RuntimeInner>, WindowPublicationError> {
        self.draft
            .as_ref()
            .expect("an active preparation must retain its draft")
            .runtime
            .upgrade()
            .ok_or(WindowPublicationError::StalePublication {
                publication: self.id(),
            })
    }

    fn attempts(&self) -> &[SealedViewRenderAttempt] {
        self.attempts
            .as_deref()
            .expect("an active preparation must retain its sealed attempts")
    }

    fn build_products(&mut self) -> Vec<PreparedPlacementProduct> {
        let attempt_count = self
            .attempts
            .as_ref()
            .expect("an active preparation must retain its sealed attempts")
            .len();
        let mut products = Vec::with_capacity(attempt_count);
        let mut pins = Vec::with_capacity(attempt_count);
        let attempts = self
            .attempts
            .take()
            .expect("sealed attempts can be converted only once");
        for attempt in attempts {
            products.push(PreparedPlacementProduct {
                placement: attempt.id.placement,
                owner: attempt.owner,
                attempt: attempt.id,
                resource_dependencies: attempt.resource_dependencies,
                entity_dependencies: attempt.entity_dependencies,
            });
            pins.push(attempt.pins);
        }
        self.pins = Some(PreparedPinBatch::new(pins));
        products
    }

    fn finish(mut self) -> PreparedPinBatch {
        let mut draft = self
            .draft
            .take()
            .expect("a successful preparation must retain its draft");
        draft.disarm();
        drop(draft);
        self.pins
            .take()
            .expect("a successful preparation must retain its render pins")
    }
}

impl Drop for WindowPublicationPreparation {
    fn drop(&mut self) {
        let Some(mut draft) = self.draft.take() else {
            return;
        };
        let runtime = draft.runtime.clone();
        let window = draft.window;
        let publication = draft.id;
        if draft.active
            && let Some(runtime) = draft.runtime.upgrade()
        {
            runtime.abort_window_publication(draft.id);
        }
        draft.disarm();
        drop(draft);

        if let Some(mut attempts) = self.attempts.take() {
            let mut panicked = false;
            while let Some(attempt) = attempts.pop() {
                let SealedViewRenderAttempt { pins, .. } = attempt;
                let cleanup = catch_unwind(AssertUnwindSafe(|| drop(pins)));
                if let Err(panic) = cleanup {
                    let _ = dispose_panic_payload(panic);
                    panicked = true;
                }
            }
            if panicked && let Some(runtime) = runtime.upgrade() {
                runtime.request_restart(
                    crate::restart::RuntimeRestartReason::UiPublicationPinReleasePanicked {
                        window,
                        publication,
                    },
                );
            }
        }
        drop(self.pins.take());
    }
}

/// A fully validated inactive publication. Dropping it aborts the candidate.
///
/// The exclusive `Application` borrow is the commit capability. While this guard exists, safe
/// code cannot mutate Entity or Resource state, rebind scopes, close the Window, or prepare a
/// competing head through the same application.
pub struct PreparedWindowPublication<'app, 'authority> {
    app: &'app mut Application,
    _authority: &'authority WindowUiAuthority,
    id: WindowPublicationId,
    attempt_pins: Option<PreparedPinBatch>,
    active: bool,
}

impl PreparedWindowPublication<'_, '_> {
    pub const fn id(&self) -> WindowPublicationId {
        self.id
    }

    /// Performs the sole visibility operation: one infallible current-head swap.
    pub fn publish(mut self) -> WindowPublicationSwap {
        let runtime = Rc::clone(self.app.runtime());
        let retired = runtime.publish_window_publication(self.id);
        self.active = false;
        let attempt_pins = self
            .attempt_pins
            .take()
            .expect("a prepared publication must own its render pins until publish");
        WindowPublicationSwap {
            runtime: Rc::downgrade(&runtime),
            publication: self.id,
            retired,
            attempt_pins: Some(attempt_pins),
            active: true,
        }
    }
}

impl std::fmt::Debug for PreparedWindowPublication<'_, '_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PreparedWindowPublication")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

impl Drop for PreparedWindowPublication<'_, '_> {
    fn drop(&mut self) {
        if self.active {
            self.app.runtime().abort_window_publication(self.id);
            self.active = false;
        }
        drop(self.attempt_pins.take());
    }
}

/// Result of an already-completed Window head swap.
pub struct WindowPublicationSwap {
    runtime: Weak<RuntimeInner>,
    publication: WindowPublicationId,
    retired: Option<WindowPublicationId>,
    attempt_pins: Option<PreparedPinBatch>,
    active: bool,
}

impl std::fmt::Debug for WindowPublicationSwap {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("WindowPublicationSwap")
            .field("publication", &self.publication)
            .field("retired", &self.retired)
            .finish_non_exhaustive()
    }
}

impl Drop for WindowPublicationSwap {
    fn drop(&mut self) {
        if self.active {
            if let Some(runtime) = self.runtime.upgrade() {
                runtime.finish_window_publication_swap(self.publication, self.retired);
            }
            self.active = false;
        }
        drop(self.attempt_pins.take());
    }
}

impl WindowPublicationSwap {
    pub const fn publication_id(&self) -> WindowPublicationId {
        self.publication
    }

    pub const fn retired_publication_id(&self) -> Option<WindowPublicationId> {
        self.retired
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PublicationState {
    Draft,
    Prepared,
}

struct PlacementRecord {
    entity: EntityId,
    window: ScopeId,
    created_in: WindowPublicationId,
    rank: u64,
    next_attempt_sequence: u64,
    detached: bool,
}

struct PreparedPlacementProduct {
    pub(crate) placement: ViewPlacementId,
    pub(crate) owner: EntityId,
    attempt: RenderAttemptId,
    pub(crate) resource_dependencies: Vec<ResourceDependency>,
    entity_dependencies: Vec<(EntityId, u64)>,
}

pub(crate) struct PublishedPlacementProduct {
    pub(crate) placement: ViewPlacementId,
    pub(crate) owner: EntityId,
    attempt: RenderAttemptId,
    entity_dependencies: Vec<(EntityId, u64)>,
}

struct PublicationRecord {
    window: ScopeId,
    expected_head: Option<WindowPublicationId>,
    state: PublicationState,
    created_placements: Vec<ViewPlacementId>,
    placements: HashMap<ViewPlacementId, PublishedPlacementProduct>,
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
    ui_managed_windows: HashSet<ScopeId>,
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

    fn create_placement(
        &mut self,
        publication: WindowPublicationId,
        entity: EntityId,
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

    fn remove_placement_record(&mut self, placement: ViewPlacementId) -> bool {
        let Some(record) = self.placements.remove(placement.slot) else {
            return false;
        };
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
        true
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

    fn detach_entity(&mut self, entity: EntityId) {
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

    fn begin_publication(&mut self, window: ScopeId) -> WindowPublicationId {
        let expected_head = *self.heads.entry(window).or_insert(None);
        let slot = self.publications.insert(PublicationRecord {
            window,
            expected_head,
            state: PublicationState::Draft,
            created_placements: Vec::new(),
            placements: HashMap::new(),
        });
        WindowPublicationId::new(self.runtime, slot)
    }

    fn acquire_ui_authority(&mut self) -> Result<(), WindowPublicationError> {
        if self.ui_authority_attached {
            return Err(WindowPublicationError::UiAuthorityAlreadyAttached);
        }
        self.ui_authority_attached = true;
        Ok(())
    }

    const fn ui_authority_attached(&self) -> bool {
        self.ui_authority_attached
    }

    fn release_ui_authority(&mut self) {
        self.ui_authority_attached = false;
    }

    fn manage_window(&mut self, window: ScopeId) -> Result<(), WindowPublicationError> {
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

    fn managed_window_scopes(&self) -> Vec<ScopeId> {
        self.ui_managed_windows.iter().copied().collect()
    }

    fn fail_close_ui_managed_heads(&mut self) {
        for window in &self.ui_managed_windows {
            if let Some(head) = self.heads.get_mut(window) {
                *head = None;
            }
        }
    }

    fn bind_platform_window(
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

    fn scope_for_platform_window(
        &self,
        platform_window: AppWindowId,
    ) -> Result<ScopeId, WindowPublicationError> {
        self.scope_by_platform_window
            .get(&platform_window)
            .copied()
            .ok_or(WindowPublicationError::UnboundPlatformWindow { platform_window })
    }

    fn platform_window_for_scope(
        &self,
        scope: ScopeId,
    ) -> Result<AppWindowId, WindowPublicationError> {
        self.platform_window_by_scope
            .get(&scope)
            .copied()
            .ok_or(WindowPublicationError::UnboundWindowScope { scope })
    }

    fn begin_attempt(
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

    fn validate_attempt(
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

    fn mark_prepared(
        &mut self,
        publication: WindowPublicationId,
        products: Vec<PreparedPlacementProduct>,
    ) -> Result<Vec<(ViewPlacementId, Vec<ResourceDependency>)>, WindowPublicationError> {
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
        for placement in omitted_candidates {
            self.remove_placement_record(placement);
        }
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
        record.state = PublicationState::Prepared;
        Ok(resource_dependencies)
    }

    fn publish_head(&mut self, publication: WindowPublicationId) -> Option<WindowPublicationId> {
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

    fn abort(&mut self, publication: WindowPublicationId) -> Option<PublicationRecord> {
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
        for placement in &record.created_placements {
            self.remove_placement_record(*placement);
        }
        Some(record)
    }

    fn remove_retired(&mut self, publication: WindowPublicationId) {
        if publication.runtime != self.runtime {
            return;
        }
        let Some(retired) = self.publications.get(publication.slot) else {
            return;
        };
        if self.head(retired.window) == Some(publication) {
            return;
        }
        let retired = self
            .publications
            .remove(publication.slot)
            .expect("a checked retired publication must remain live until removal");
        for placement in retired.placements.into_keys() {
            let remains_current = self
                .head(retired.window)
                .and_then(|head| self.publication(head).ok())
                .is_some_and(|current| current.placements.contains_key(&placement));
            if !remains_current {
                self.remove_placement_record(placement);
            }
        }
        self.remove_invalidations_for_publication(publication);
    }

    fn head(&self, window: ScopeId) -> Option<WindowPublicationId> {
        self.heads.get(&window).copied().flatten()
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

    pub(crate) fn invalidate_entity(&mut self, entity: EntityId) {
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

    fn remove_window(&mut self, window: ScopeId) -> Vec<WindowPublicationId> {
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
        for placement in placements {
            self.remove_placement_record(placement);
        }
        for publication in &publications {
            self.publications.remove(publication.slot);
            self.remove_invalidations_for_publication(*publication);
        }
        self.heads.remove(&window);
        self.ui_managed_windows.remove(&window);
        if let Some(platform_window) = self.platform_window_by_scope.remove(&window) {
            self.scope_by_platform_window.remove(&platform_window);
        }
        publications
    }

    fn take_invalidated(&mut self) -> Vec<InvalidatedViewPlacement> {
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

    fn placement_rank(&self, placement: ViewPlacementId) -> Result<u64, WindowPublicationError> {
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

    fn publication(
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

impl Application {
    #[doc(hidden)]
    pub fn acquire_window_ui_authority(
        &mut self,
    ) -> Result<WindowUiAuthority, WindowPublicationError> {
        self.require_user_dispatch_open()?;
        self.runtime()
            .window_publications
            .borrow_mut()
            .acquire_ui_authority()?;
        Ok(WindowUiAuthority {
            lease: Some(WindowUiAuthorityLease {
                runtime: Rc::downgrade(self.runtime()),
                active: true,
            }),
        })
    }

    #[doc(hidden)]
    pub fn bind_platform_window(
        &mut self,
        platform_window: AppWindowId,
        scope: ScopeId,
    ) -> Result<(), WindowPublicationError> {
        self.require_user_dispatch_open()?;
        if self.scope_kind(scope)? != ScopeKind::Window {
            return Err(ScopeError::KindMismatch {
                scope,
                expected: ScopeKind::Window,
                actual: self.scope_kind(scope)?,
            }
            .into());
        }
        self.runtime()
            .window_publications
            .borrow_mut()
            .bind_platform_window(platform_window, scope)
    }

    #[doc(hidden)]
    pub fn window_scope_for_platform_window(
        &self,
        platform_window: AppWindowId,
    ) -> Result<ScopeId, WindowPublicationError> {
        self.require_user_dispatch_open()?;
        self.runtime()
            .window_publications
            .borrow()
            .scope_for_platform_window(platform_window)
    }

    #[doc(hidden)]
    pub fn platform_window_for_scope(
        &self,
        scope: ScopeId,
    ) -> Result<AppWindowId, WindowPublicationError> {
        self.require_user_dispatch_open()?;
        if self.scope_kind(scope)? != ScopeKind::Window {
            return Err(ScopeError::KindMismatch {
                scope,
                expected: ScopeKind::Window,
                actual: self.scope_kind(scope)?,
            }
            .into());
        }
        self.runtime()
            .window_publications
            .borrow()
            .platform_window_for_scope(scope)
    }

    #[doc(hidden)]
    pub fn create_view_placement(
        &mut self,
        draft: &WindowPublicationDraft,
        entity: EntityId,
    ) -> Result<ViewPlacementId, WindowPublicationError> {
        self.require_user_dispatch_open()?;
        let runtime = draft
            .runtime
            .upgrade()
            .ok_or(WindowPublicationError::StalePublication {
                publication: draft.id,
            })?;
        if !Rc::ptr_eq(&runtime, self.runtime()) {
            return Err(WindowPublicationError::ForeignPublication {
                publication: draft.id,
            });
        }
        self.runtime().entity_revision(entity)?;
        self.runtime()
            .window_publications
            .borrow_mut()
            .create_placement(draft.id, entity)
    }

    #[doc(hidden)]
    pub fn view_placement_rank(
        &self,
        placement: ViewPlacementId,
    ) -> Result<u64, WindowPublicationError> {
        self.require_user_dispatch_open()?;
        self.runtime()
            .window_publications
            .borrow()
            .placement_rank(placement)
    }

    #[doc(hidden)]
    pub fn begin_window_publication(
        &mut self,
        window: ScopeId,
    ) -> Result<WindowPublicationDraft, WindowPublicationError> {
        self.require_user_dispatch_open()?;
        if self.scope_kind(window)? != ScopeKind::Window {
            return Err(ScopeError::KindMismatch {
                scope: window,
                expected: ScopeKind::Window,
                actual: self.scope_kind(window)?,
            }
            .into());
        }
        let id = self
            .runtime()
            .window_publications
            .borrow_mut()
            .begin_publication(window);
        Ok(WindowPublicationDraft {
            runtime: Rc::downgrade(self.runtime()),
            id,
            window,
            active: true,
        })
    }

    #[doc(hidden)]
    pub fn begin_view_render(
        &mut self,
        draft: &WindowPublicationDraft,
        placement: ViewPlacementId,
    ) -> Result<ViewRenderAttempt, WindowPublicationError> {
        self.require_user_dispatch_open()?;
        let runtime = draft
            .runtime
            .upgrade()
            .ok_or(WindowPublicationError::StalePublication {
                publication: draft.id,
            })?;
        if !Rc::ptr_eq(&runtime, self.runtime()) {
            return Err(WindowPublicationError::ForeignPublication {
                publication: draft.id,
            });
        }
        let (id, owner, window) = self
            .runtime()
            .window_publications
            .borrow_mut()
            .begin_attempt(draft.id, placement)?;
        let owner_revision = self.runtime().entity_revision(owner)?;
        let scope_stamp = self.runtime().window_scope_resolution_stamp(window)?;
        let runtime = Rc::downgrade(self.runtime());
        let owner_pin = self.runtime().pin_entity_for_render(owner)?;
        let pins = RenderPinBatch::new(runtime.clone(), window, draft.id, owner_pin);
        Ok(ViewRenderAttempt {
            runtime,
            publication: draft.id,
            window,
            id,
            owner,
            owner_revision,
            scope_stamp,
            resource_dependencies: Vec::new(),
            entity_dependencies: Vec::new(),
            pins,
        })
    }

    #[doc(hidden)]
    pub fn prepare_window_publication<'app, 'authority>(
        &'app mut self,
        authority: &'authority WindowUiAuthority,
        draft: WindowPublicationDraft,
        attempts: Vec<SealedViewRenderAttempt>,
    ) -> Result<PreparedWindowPublication<'app, 'authority>, WindowPublicationError> {
        let mut preparation = WindowPublicationPreparation::new(draft, attempts);
        self.require_user_dispatch_open()?;
        authority.validate(self)?;
        let runtime = preparation.runtime()?;
        if !Rc::ptr_eq(&runtime, self.runtime()) {
            return Err(WindowPublicationError::ForeignPublication {
                publication: preparation.id(),
            });
        }

        let mut seen = HashSet::with_capacity(preparation.attempts().len());
        for attempt in preparation.attempts() {
            self.runtime()
                .window_publications
                .borrow()
                .validate_attempt(preparation.id(), attempt)?;
            if !seen.insert(attempt.id.placement) {
                return Err(WindowPublicationError::DuplicatePlacement {
                    placement: attempt.id.placement,
                });
            }
            if self.runtime().entity_revision(attempt.owner)? != attempt.owner_revision {
                return Err(WindowPublicationError::EntityRevisionChanged {
                    entity: attempt.owner,
                    placement: attempt.id.placement,
                });
            }
            if !self.runtime().entity_is_live(attempt.owner) {
                return Err(WindowPublicationError::StalePlacement {
                    placement: attempt.id.placement,
                });
            }
            for (entity, revision) in &attempt.entity_dependencies {
                if !self.runtime().entity_is_live(*entity)
                    || self.runtime().entity_revision(*entity)? != *revision
                {
                    return Err(WindowPublicationError::EntityRevisionChanged {
                        entity: *entity,
                        placement: attempt.id.placement,
                    });
                }
            }
            if self
                .runtime()
                .window_scope_resolution_stamp(attempt.window)?
                != attempt.scope_stamp
            {
                return Err(WindowPublicationError::ScopeResolutionChanged {
                    placement: attempt.id.placement,
                });
            }
            if attempt
                .resource_dependencies
                .iter()
                .copied()
                .any(|dependency| {
                    self.runtime()
                        .resource_dependency_state(dependency)
                        .map_or(true, |state| state != dependency.state())
                })
            {
                return Err(WindowPublicationError::ResourceDependencyChanged {
                    placement: attempt.id.placement,
                });
            }
        }

        let products = preparation.build_products();
        let resource_dependencies = self
            .runtime()
            .window_publications
            .borrow_mut()
            .mark_prepared(preparation.id(), products)?;
        {
            let mut graph = self.runtime().resource_dependencies.borrow_mut();
            for (placement, dependencies) in resource_dependencies {
                graph.replace_view_placement(preparation.id(), placement, dependencies);
            }
        }
        let id = preparation.id();
        let attempt_pins = preparation.finish();
        Ok(PreparedWindowPublication {
            app: self,
            _authority: authority,
            id,
            attempt_pins: Some(attempt_pins),
            active: true,
        })
    }

    #[doc(hidden)]
    pub fn window_publication_head(
        &self,
        window: ScopeId,
    ) -> Result<Option<WindowPublicationId>, WindowPublicationError> {
        if self.scope_kind(window)? != ScopeKind::Window {
            return Err(ScopeError::KindMismatch {
                scope: window,
                expected: ScopeKind::Window,
                actual: self.scope_kind(window)?,
            }
            .into());
        }
        Ok(self.runtime().window_publications.borrow().head(window))
    }

    #[doc(hidden)]
    pub fn take_invalidated_view_placements(&mut self) -> Vec<InvalidatedViewPlacement> {
        self.runtime()
            .window_publications
            .borrow_mut()
            .take_invalidated()
    }
}

impl RuntimeInner {
    fn release_or_abandon_window_ui_authority(&self) {
        let abandoned = {
            let mut publications = self.window_publications.borrow_mut();
            let abandoned = !publications.ui_managed_windows.is_empty();
            if abandoned {
                publications.fail_close_ui_managed_heads();
            }
            publications.release_ui_authority();
            abandoned
        };
        if abandoned {
            self.request_restart(crate::restart::RuntimeRestartReason::UiRuntimeAbandoned);
        }
    }

    fn abandon_window_ui_authority(&self) {
        {
            let mut publications = self.window_publications.borrow_mut();
            publications.fail_close_ui_managed_heads();
            publications.release_ui_authority();
        }
        self.request_restart(crate::restart::RuntimeRestartReason::UiRuntimeAbandoned);
    }

    pub(crate) fn abort_window_publication(&self, publication: WindowPublicationId) {
        let aborted = self.window_publications.borrow_mut().abort(publication);
        if aborted.is_some() {
            self.resource_dependencies
                .borrow_mut()
                .remove_publication(publication);
        }
    }

    fn publish_window_publication(
        &self,
        publication: WindowPublicationId,
    ) -> Option<WindowPublicationId> {
        self.window_publications
            .borrow_mut()
            .publish_head(publication)
    }

    fn finish_window_publication_swap(
        &self,
        _publication: WindowPublicationId,
        retired: Option<WindowPublicationId>,
    ) {
        if let Some(retired) = retired {
            self.resource_dependencies
                .borrow_mut()
                .remove_publication(retired);
            self.window_publications
                .borrow_mut()
                .remove_retired(retired);
        }
    }

    pub(crate) fn invalidate_view_placements_for_entity(&self, entity: EntityId) {
        self.window_publications
            .borrow_mut()
            .invalidate_entity(entity);
    }

    pub(crate) fn release_view_placements_for_entity(&self, entity: EntityId) {
        self.window_publications.borrow_mut().detach_entity(entity);
    }

    pub(crate) fn close_window_publication_state(&self, window: ScopeId) {
        let publications = self.window_publications.borrow_mut().remove_window(window);
        let mut dependencies = self.resource_dependencies.borrow_mut();
        for publication in publications {
            dependencies.remove_publication(publication);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::{Rc, Weak};

    use crate::application::{Application, RuntimeInner};
    use crate::resource::{ScopeId, ScopeKey};

    use super::WindowPublicationId;

    struct CandidatePresenceProbe {
        runtime: Weak<RuntimeInner>,
        publication: WindowPublicationId,
        present_during_drop: Rc<Cell<Option<bool>>>,
    }

    impl Drop for CandidatePresenceProbe {
        fn drop(&mut self) {
            let present = self.runtime.upgrade().is_some_and(|runtime| {
                runtime
                    .window_publications
                    .borrow()
                    .publication(self.publication)
                    .is_ok()
            });
            self.present_during_drop.set(Some(present));
        }
    }

    fn window(app: &mut Application) -> ScopeId {
        app.create_window_scope(ScopeKey::from_u128(0x3444_0001), "window", None)
            .unwrap()
    }

    #[test]
    fn prepare_failure_aborts_the_candidate_before_releasing_render_pins() {
        let mut app = Application::new();
        let authority = app.acquire_window_ui_authority().unwrap();
        let window = window(&mut app);
        let draft = app.begin_window_publication(window).unwrap();
        let publication = draft.id();
        let present_during_drop = Rc::new(Cell::new(None));
        let entity = app
            .new_entity(CandidatePresenceProbe {
                runtime: Rc::downgrade(app.runtime()),
                publication,
                present_during_drop: present_during_drop.clone(),
            })
            .unwrap();
        let placement = app.create_view_placement(&draft, entity.id()).unwrap();
        let attempt = app.begin_view_render(&draft, placement).unwrap().seal();
        drop(entity);

        assert!(
            app.prepare_window_publication(&authority, draft, vec![attempt])
                .is_err()
        );

        assert_eq!(present_during_drop.get(), Some(false));
        assert_eq!(app.window_publication_head(window).unwrap(), None);
    }

    #[test]
    fn last_strong_release_does_not_mutate_the_current_publication_record() {
        let mut app = Application::new();
        let authority = app.acquire_window_ui_authority().unwrap();
        let window = window(&mut app);
        let entity = app.new_entity(0_u64).unwrap();
        let draft = app.begin_window_publication(window).unwrap();
        let publication = draft.id();
        let placement = app.create_view_placement(&draft, entity.id()).unwrap();
        let attempt = app.begin_view_render(&draft, placement).unwrap();
        let prepared = app
            .prepare_window_publication(&authority, draft, vec![attempt.seal()])
            .unwrap();
        drop(prepared.publish());

        drop(entity);

        let publications = app.runtime().window_publications.borrow();
        let current = publications
            .publication(publication)
            .expect("the current publication must remain live");
        assert!(
            current.placements.contains_key(&placement),
            "last-strong release must affect future publications without rewriting the current head"
        );
    }
}
