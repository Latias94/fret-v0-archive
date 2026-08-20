mod attempt;
mod authority;
mod contract;
mod handler_binding;
mod integration;
mod store;
mod subscription_binding;
mod transaction;

#[doc(hidden)]
pub use attempt::{
    SealedViewRenderAttempt, ViewExtensionPointObservation, ViewRenderAttempt,
    ViewRenderOwnerReader,
};
#[doc(hidden)]
pub use authority::{
    ExtensionWindowUiParticipantPreparation, ExtensionWindowUiParticipantWindow,
    ExtensionWindowUiReconstructionBatch, ExtensionWindowUiReconstructionCoordinate,
    ExtensionWindowUiReconstructionFinalizationProof,
    ExtensionWindowUiReconstructionFinalizationRequest,
    ExtensionWindowUiReconstructionFinalizationWindow, ExtensionWindowUiReconstructionItemProof,
    ExtensionWindowUiReconstructionProof, ExtensionWindowUiReconstructionRequest,
    ExtensionWindowUiReconstructionTarget, ExtensionWindowUiRetiredProduct,
    ExtensionWindowUiRetirementCoordinate, ExtensionWindowUiRetirementFinish,
    ExtensionWindowUiRetirementItemProof, ExtensionWindowUiRetirementProof,
    ExtensionWindowUiRetirementRequest, ExtensionWindowUiRetirementTarget,
    UnpublishedWindowUiCleanupFinish, UnpublishedWindowUiCleanupProof,
    UnpublishedWindowUiCleanupRequest, WindowUiAuthority, WindowUiExtensionOrigin,
    WindowUiProductAttribution, WindowUiRetention, WindowUiRetentionFinish,
    WindowUiRetirementFinish,
};
pub use contract::{
    InvalidatedViewPlacement, PreparedWindowHandlerBinding, PreparedWindowHandlerInvocation,
    RejectedWindowDeclaration, RenderAttemptId, ViewPlacementId, WindowHandlerBinding,
    WindowHandlerBindingReplacement, WindowHandlerKindId, WindowHandlerSiteId,
    WindowPublicationError, WindowPublicationId, WindowPublicationPlacementPlan,
};
#[doc(hidden)]
pub use handler_binding::{PendingEntityHandler, PendingWindowHandler, PendingWindowRootHandler};
#[doc(hidden)]
pub use integration::WindowPublicationFrameScope;
#[doc(hidden)]
pub use subscription_binding::{
    PendingWindowSubscription, WindowSubscriptionActivationOutcome, WindowSubscriptionKey,
    WindowSubscriptionSourceId,
};
#[doc(hidden)]
pub use transaction::{
    AcceptedInitialWindowPublicationBatch, ActivatedExtensionWindowPublicationBatch,
    CommittedExtensionWindowPublicationBatch, CommittedInitialWindowPublicationBatch,
    ExtensionWindowPublicationHeadBatchCommit, InitialWindowPublicationBatchCommitOutcome,
    InitialWindowPublicationHeadBatchCommit, InitialWindowRootPlacement, InitialWindowRootReifier,
    KernelReadyNoProofExtensionWindowPublicationBatch, PreparedExtensionWindowPublication,
    PreparedExtensionWindowPublicationBatchAdmission,
    PreparedExtensionWindowPublicationWithUiRetention, PreparedInitialWindowPublication,
    PreparedInitialWindowPublicationBatch, PreparedWindowPublication,
    PreparedWindowPublicationWithUiRetention, RejectedInitialWindowPublicationBatch,
    RejectedPreparedInitialWindowPublicationWithUiRetention, WindowPlacementAuthoringRoute,
    WindowPublicationActivation, WindowPublicationDraft, WindowPublicationPostCommit,
    WindowPublicationRetirementProof, WindowPublicationRetirementRequest,
    WindowPublicationSiblingCleanupGuard, WindowPublicationSiblingCleanupReporter,
    WindowPublicationSwap, WindowRootAuthoringRoute,
};

#[cfg(test)]
pub use transaction::InitialWindowPublicationCommitReceipt;

pub(crate) use transaction::AcceptedInitialWindowPublication;

pub(crate) use authority::{
    ExtensionWindowUiReconstructionAdmission, ExtensionWindowUiReconstructionExpectation,
    ExtensionWindowUiReconstructionFinalizationExpectation, ExtensionWindowUiRetirementExpectation,
    PreparedExtensionWindowUiReconstruction, PreparedExtensionWindowUiRetirement,
    WindowUiProductDeparture, WindowUiProductIndex,
};
pub(crate) use store::WindowPublicationStore;
pub(crate) use subscription_binding::{
    ExactReconstructionWindowSubscriptionRegistration,
    RegisteredReconstructionWindowSubscriptionSource, WindowSubscriptionLifecycleState,
    WindowSubscriptionRegistry,
};
pub(crate) use transaction::{
    ExtensionWindowUiReconstructionFinalizationGuard, InitialWindowSourceActivationFailure,
    InitialWindowSourceActivationHandoff, WindowPublicationAdmission,
};

#[cfg(test)]
mod tests;
