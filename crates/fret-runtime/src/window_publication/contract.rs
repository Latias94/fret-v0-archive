use fret_core::AppWindowId;

use crate::entity::{EntityError, EntityId};
use crate::handler::{HandlerError, HandlerId};
use crate::owner::{OwnerError, RuntimeId};
use crate::resource::{ResourceError, ScopeError, ScopeId};
use crate::stable_id::define_stable_id;
use crate::subscription::SubscriptionError;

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

define_stable_id!(
    /// Stable, code-free identity for one advertised Window handler kind.
    pub struct WindowHandlerKindId,
    "Window handler kind ID"
);

/// Publication-local identity that joins one pending callback to its render-time UI advertisement.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WindowHandlerSiteId(u32);

impl WindowHandlerSiteId {
    pub(super) const fn new(sequence: u32) -> Self {
        Self(sequence)
    }

    pub(super) const fn sequence(self) -> u32 {
        self.0
    }
}

/// Preparation-only association between a render site and its sealed runtime binding.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PreparedWindowHandlerBinding {
    site: WindowHandlerSiteId,
    binding: WindowHandlerBinding,
    invocation: PreparedWindowHandlerInvocation,
}

/// Payload form required to invoke one prepared Window handler.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PreparedWindowHandlerInvocation {
    Entity,
    WindowRoot,
}

impl PreparedWindowHandlerBinding {
    pub(super) const fn new(
        site: WindowHandlerSiteId,
        binding: WindowHandlerBinding,
        invocation: PreparedWindowHandlerInvocation,
    ) -> Self {
        Self {
            site,
            binding,
            invocation,
        }
    }

    pub const fn site_id(self) -> WindowHandlerSiteId {
        self.site
    }

    pub const fn binding(self) -> WindowHandlerBinding {
        self.binding
    }

    pub const fn invocation(self) -> PreparedWindowHandlerInvocation {
        self.invocation
    }
}

/// One sealed handler binding owned by a Window publication.
///
/// The fields stay private so retained UI products may carry the binding without being able to
/// forge another publication, registry slot, or advertised kind.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WindowHandlerBinding {
    pub(super) publication: WindowPublicationId,
    pub(super) handler: HandlerId,
    pub(super) slot: u32,
    pub(super) kind: WindowHandlerKindId,
}

/// One exact current-head handler rebound into a replacement Window publication without rerunning
/// the placement that authored it.
///
/// The old binding remains valid only while its source publication is current. The replacement is
/// installed in the detached candidate and becomes reachable only after the target publication wins
/// the Window head swap.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WindowHandlerBindingReplacement {
    pub(super) previous: WindowHandlerBinding,
    pub(super) replacement: WindowHandlerBinding,
}

impl WindowHandlerBindingReplacement {
    pub const fn previous(self) -> WindowHandlerBinding {
        self.previous
    }

    pub const fn replacement(self) -> WindowHandlerBinding {
        self.replacement
    }
}

/// Exact code-free partition for placements not rebuilt by one ordinary Window publication.
///
/// `preserved` members keep their current runtime product and code bindings. `retired` members are
/// deliberately absent from the replacement. Every other current member must supply a fresh render
/// attempt; preparation rejects a partial or overlapping partition before installing code.
#[doc(hidden)]
#[must_use = "consume the placement plan with its exact Window publication draft"]
pub struct WindowPublicationPlacementPlan {
    pub(super) publication: WindowPublicationId,
    pub(super) source_publication: WindowPublicationId,
    pub(super) invalidated: Vec<ViewPlacementId>,
    pub(super) preserved: Vec<ViewPlacementId>,
    pub(super) retired: Vec<ViewPlacementId>,
}

impl WindowHandlerBinding {
    pub const fn publication_id(self) -> WindowPublicationId {
        self.publication
    }

    #[doc(hidden)]
    pub const fn handler_id(self) -> HandlerId {
        self.handler
    }

    pub const fn kind(self) -> WindowHandlerKindId {
        self.kind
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
    Owner(#[from] OwnerError),
    #[error(transparent)]
    Resource(#[from] ResourceError),
    #[error(transparent)]
    ExtensionPoint(#[from] crate::extension::ExtensionPointError),
    #[error(transparent)]
    Subscription(#[from] SubscriptionError),
    #[error(transparent)]
    Handler(#[from] HandlerError),
    #[error("cannot create a placement lifetime for entity {entity:?}")]
    PlacementLifetimeUnavailable { entity: EntityId },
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
    #[error("publication {publication:?} was prepared through a different admission path")]
    #[doc(hidden)]
    PublicationAdmissionMismatch { publication: WindowPublicationId },
    #[error("publication {publication:?} retained a value from a different cleanup lifetime")]
    #[doc(hidden)]
    PublicationCleanupBarrierMismatch { publication: WindowPublicationId },
    #[error("publication {publication:?} cannot consume this frame-code cleanup scope")]
    #[doc(hidden)]
    PublicationFrameCodeScopeMismatch { publication: WindowPublicationId },
    #[error("publication {publication:?} no longer accepts frame-local declarations")]
    #[doc(hidden)]
    PublicationDeclarationsClosed { publication: WindowPublicationId },
    #[error("unable to reserve placement cleanup state for publication {publication:?}")]
    PublicationCapacity { publication: WindowPublicationId },
    #[error("publication {publication:?} is no longer prepared")]
    PublicationNotPrepared { publication: WindowPublicationId },
    #[error("fresh Window publication batch members do not form one exact unique set")]
    #[doc(hidden)]
    FreshWindowPublicationBatchMismatch,
    #[error(
        "initial Window publication {publication:?} has source activations without batch admission"
    )]
    #[doc(hidden)]
    InitialWindowPublicationBatchSourcesUnadmitted { publication: WindowPublicationId },
    #[error("Window {window:?} already has an inactive prepared publication")]
    PreparedPublicationExists { window: ScopeId },
    #[error("placement {placement:?} belongs to a different Window")]
    PlacementWindowMismatch { placement: ViewPlacementId },
    #[error("attempt {attempt:?} belongs to a different publication")]
    AttemptPublicationMismatch { attempt: RenderAttemptId },
    #[error("pending handler for attempt {attempt:?} belongs to a different publication")]
    PendingHandlerPublicationMismatch { attempt: RenderAttemptId },
    #[error("pending handler for attempt {attempt:?} does not match its rendered Entity owner")]
    PendingHandlerOwnerMismatch { attempt: RenderAttemptId },
    #[error("pending Window-root handler belongs to a different publication")]
    PendingWindowRootHandlerPublicationMismatch { publication: WindowPublicationId },
    #[error("pending Window-root handler does not belong to its publication Window owner")]
    PendingWindowRootHandlerOwnerMismatch { publication: WindowPublicationId },
    #[error(
        "Extension Window UI reconstruction publication {publication:?} cannot retain a Window-root handler without exact author origin"
    )]
    #[doc(hidden)]
    ExtensionWindowUiReconstructionWindowRootHandlerUnsupported { publication: WindowPublicationId },
    #[error(
        "pending Window Subscription for attempt {attempt:?} belongs to a different publication"
    )]
    PendingSubscriptionPublicationMismatch { attempt: RenderAttemptId },
    #[error(
        "pending Window Subscription for attempt {attempt:?} does not belong to its placement owner"
    )]
    PendingSubscriptionOwnerMismatch { attempt: RenderAttemptId },
    #[error("placement {placement:?} declares Window Subscription key {key:?} more than once")]
    DuplicateWindowSubscriptionKey {
        placement: ViewPlacementId,
        key: super::WindowSubscriptionKey,
    },
    #[error("Window Subscription source accounting failed for publication {publication:?}")]
    SubscriptionSourceAccounting { publication: WindowPublicationId },
    #[error("Window Subscription declarations require installed Application execution ports")]
    SubscriptionExecutionUnavailable,
    #[error("Window Subscription source {source_id:?} is stale or not in the current publication")]
    StaleWindowSubscription {
        source_id: super::WindowSubscriptionSourceId,
    },
    #[error("Window Subscription source {source_id:?} ingress accounting failed")]
    SubscriptionIngressAccounting {
        source_id: super::WindowSubscriptionSourceId,
    },
    #[error("unable to address another handler in publication {publication:?}")]
    HandlerBindingCapacity { publication: WindowPublicationId },
    #[error("pending Window handler site {site:?} appears more than once")]
    DuplicatePendingHandlerSite { site: WindowHandlerSiteId },
    #[error("Window handler sites do not match publication {publication:?}")]
    HandlerSiteAssociation { publication: WindowPublicationId },
    #[error("Window handler binding {binding:?} is stale or not in the current publication")]
    StaleHandlerBinding { binding: WindowHandlerBinding },
    #[error("Window handler kind mismatch: expected {expected}, got {actual}")]
    HandlerKindMismatch {
        expected: WindowHandlerKindId,
        actual: WindowHandlerKindId,
    },
    #[error("placement {placement:?} appears more than once in one publication")]
    DuplicatePlacement { placement: ViewPlacementId },
    #[error("placement {placement:?} cannot mint an authoring route for this render attempt")]
    #[doc(hidden)]
    PlacementAuthoringRouteMismatch { placement: ViewPlacementId },
    #[error("placement carry-forward does not partition current publication {publication:?}")]
    PlacementPlanMismatch { publication: WindowPublicationId },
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
    #[error("an ExtensionPoint dependency changed while placement {placement:?} was rendering")]
    ExtensionPointDependencyChanged { placement: ViewPlacementId },
    #[error(
        "ExtensionPoint {point} payload from provider {provider} contribution {local_key} could not be decoded"
    )]
    ExtensionPointPayloadInvalid {
        point: crate::extension::ExtensionPointId,
        provider: crate::extension::ExtensionId,
        local_key: crate::extension::LocalContributionKey,
    },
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
    #[error(
        "platform Window {platform_window:?} is bound to Window scope {actual:?}, not {expected:?}"
    )]
    PlatformWindowBindingMismatch {
        platform_window: AppWindowId,
        expected: ScopeId,
        actual: ScopeId,
    },
    #[error("this Application already has an attached Window UI authority")]
    UiAuthorityAlreadyAttached,
    #[error("the Window UI authority is stale or belongs to another Application")]
    InvalidUiAuthority,
    #[error("publication {publication:?} lost its external UI retention before commit")]
    #[doc(hidden)]
    PublicationRetentionFailed { publication: WindowPublicationId },
    #[error(
        "Window UI product attribution for Extension {extension} does not match origin {origin:?}"
    )]
    #[doc(hidden)]
    UiProductAttributionMismatch {
        extension: crate::extension::ExtensionId,
        origin: crate::owner::CodeOrigin,
    },
    #[error("Window UI product attribution has no installed Extension for origin {origin:?}")]
    #[doc(hidden)]
    UiProductAttributionOwnerMissing { origin: crate::owner::CodeOrigin },
    #[error("Window UI product attribution does not belong to publication {publication:?}")]
    #[doc(hidden)]
    UiProductAttributionPublicationMismatch { publication: WindowPublicationId },
    #[error("retired publication {publication:?} received a mismatched external retirement proof")]
    #[doc(hidden)]
    PublicationRetirementProofMismatch { publication: WindowPublicationId },
    #[error(
        "Window UI product {publication:?} in scope {window:?} has no available Extension retirement target"
    )]
    #[doc(hidden)]
    ExtensionWindowUiRetirementTargetUnavailable {
        window: ScopeId,
        publication: WindowPublicationId,
    },
    #[error(
        "Window UI product {publication:?} in scope {window:?} returned a mismatched Extension retirement proof"
    )]
    #[doc(hidden)]
    ExtensionWindowUiRetirementProofMismatch {
        window: ScopeId,
        publication: WindowPublicationId,
    },
    #[error("Extension Window UI retirement proof is missing {remaining} product acknowledgements")]
    #[doc(hidden)]
    ExtensionWindowUiRetirementProofIncomplete { remaining: usize },
    #[error("Extension Window UI participant preparation belongs to another retirement batch")]
    #[doc(hidden)]
    ExtensionWindowUiParticipantMismatch,
    #[error(
        "unable to reserve Extension Window UI participant state for {window_count} managed Windows"
    )]
    #[doc(hidden)]
    ExtensionWindowUiParticipantCapacity { window_count: usize },
    #[error(
        "Window UI source {source_publication:?} in scope {window:?} has no available Extension reconstruction target"
    )]
    #[doc(hidden)]
    ExtensionWindowUiReconstructionTargetUnavailable {
        window: ScopeId,
        source_publication: WindowPublicationId,
    },
    #[error(
        "Window UI source {source_publication:?} in scope {window:?} returned mismatched replacement {replacement_publication:?}"
    )]
    #[doc(hidden)]
    ExtensionWindowUiReconstructionProofMismatch {
        window: ScopeId,
        source_publication: WindowPublicationId,
        replacement_publication: WindowPublicationId,
    },
    #[error(
        "Extension Window UI reconstruction proof is missing {remaining} publication acknowledgements"
    )]
    #[doc(hidden)]
    ExtensionWindowUiReconstructionProofIncomplete { remaining: usize },
    #[error("Extension Window UI reconstruction has already failed closed")]
    #[doc(hidden)]
    ExtensionWindowUiReconstructionFailed,
    #[error("unable to reserve Window UI management state for scope {window:?}")]
    UiManagementCapacity { window: ScopeId },
    #[error("Window scope {window:?} is not managed by this Window UI authority")]
    WindowNotUiManaged { window: ScopeId },
    #[error(
        "committed Window publication {publication:?} does not contain initial root placement {placement:?} for Entity {entity:?} in Window scope {window:?}"
    )]
    InitialRootNotPublished {
        window: ScopeId,
        publication: WindowPublicationId,
        entity: EntityId,
        placement: ViewPlacementId,
    },
    #[error("publication {publication:?} already has a designated initial root placement")]
    InitialRootAlreadyDesignated { publication: WindowPublicationId },
    #[error(
        "initial root commit receipt does not match Window scope {window:?}, publication {publication:?}, and Entity {entity:?}"
    )]
    InitialRootCommitReceiptMismatch {
        window: ScopeId,
        publication: WindowPublicationId,
        entity: EntityId,
    },
    #[error("initial root Entity {entity:?} escaped the lifecycle's exclusive lease authority")]
    InitialRootLeaseEscaped { entity: EntityId },
    #[error("uncommitted Window scope {window:?} still has lifecycle or publication ownership")]
    UncommittedWindowEnrollmentBusy { window: ScopeId },
    #[error("Window scope {window:?} is waiting for placement-local asynchronous cleanup")]
    UiWindowRetirementPending { window: ScopeId },
    #[error("Window scope {window:?} could not finish placement-local cleanup")]
    UiWindowRetirementFailed { window: ScopeId },
    #[error("another Window UI shutdown transaction is already in progress")]
    UiShutdownAlreadyPending,
    #[error("platform Window {platform_window:?} is not bound to a Window scope")]
    UnboundPlatformWindow { platform_window: AppWindowId },
    #[error("Window scope {scope:?} is not bound to a platform Window")]
    UnboundWindowScope { scope: ScopeId },
}

/// A Window declaration value rejected before the runtime took ownership of it.
///
/// Validation failures return the original value so the caller, rather than an uncounted runtime
/// path, chooses where and how its destructor runs.
#[doc(hidden)]
#[must_use = "a rejected Window declaration retains its original value"]
pub struct RejectedWindowDeclaration<T> {
    reason: WindowPublicationError,
    value: T,
}

impl<T> RejectedWindowDeclaration<T> {
    pub(crate) fn new(reason: WindowPublicationError, value: T) -> Self {
        Self { reason, value }
    }

    pub fn reason(&self) -> &WindowPublicationError {
        &self.reason
    }

    pub fn value(&self) -> &T {
        &self.value
    }

    pub fn into_value(self) -> T {
        self.value
    }

    pub fn into_parts(self) -> (WindowPublicationError, T) {
        (self.reason, self.value)
    }
}

impl<T> std::fmt::Debug for RejectedWindowDeclaration<T> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RejectedWindowDeclaration")
            .field("reason", &self.reason)
            .field("value_type", &std::any::type_name::<T>())
            .finish_non_exhaustive()
    }
}

impl<T> std::fmt::Display for RejectedWindowDeclaration<T> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "Window declaration was rejected: {}",
            self.reason
        )
    }
}

impl<T> std::error::Error for RejectedWindowDeclaration<T> {}
