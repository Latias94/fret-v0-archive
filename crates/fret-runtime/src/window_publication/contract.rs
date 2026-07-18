use fret_core::AppWindowId;

use crate::entity::{EntityError, EntityId};
use crate::owner::RuntimeId;
use crate::resource::{ResourceError, ScopeError, ScopeId};

slotmap::new_key_type! {
    pub(super) struct ViewPlacementSlot;
    pub(super) struct WindowPublicationSlot;
}

/// Runtime-scoped identity for one occurrence of an Entity-backed View.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ViewPlacementId {
    pub(super) runtime: RuntimeId,
    pub(super) slot: ViewPlacementSlot,
}

impl ViewPlacementId {
    pub(super) const fn new(runtime: RuntimeId, slot: ViewPlacementSlot) -> Self {
        Self { runtime, slot }
    }
}

/// Runtime-scoped identity for one complete candidate Window publication.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WindowPublicationId {
    pub(super) runtime: RuntimeId,
    pub(super) slot: WindowPublicationSlot,
}

impl WindowPublicationId {
    pub(super) const fn new(runtime: RuntimeId, slot: WindowPublicationSlot) -> Self {
        Self { runtime, slot }
    }
}

/// Monotonic render-attempt identity within one placement lifetime.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RenderAttemptId {
    pub(super) placement: ViewPlacementId,
    pub(super) sequence: u64,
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
    pub(super) window: ScopeId,
    pub(super) placement: ViewPlacementId,
    pub(super) publication: WindowPublicationId,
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
