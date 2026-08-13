mod attempt;
mod authority;
mod contract;
mod handler_binding;
mod integration;
mod store;
mod subscription_binding;
mod transaction;

#[doc(hidden)]
pub use attempt::{SealedViewRenderAttempt, ViewRenderAttempt, ViewRenderOwnerReader};
#[doc(hidden)]
pub use authority::{
    ExtensionWindowUiParticipantPreparation, ExtensionWindowUiParticipantWindow,
    ExtensionWindowUiReconstructionBatch, ExtensionWindowUiReconstructionCandidateCleanupFinish,
    ExtensionWindowUiReconstructionCandidateCleanupProof,
    ExtensionWindowUiReconstructionCandidateCleanupRequest,
    ExtensionWindowUiReconstructionCoordinate, ExtensionWindowUiReconstructionFinalizationProof,
    ExtensionWindowUiReconstructionFinalizationRequest,
    ExtensionWindowUiReconstructionFinalizationWindow, ExtensionWindowUiReconstructionItemProof,
    ExtensionWindowUiReconstructionProof, ExtensionWindowUiReconstructionRequest,
    ExtensionWindowUiReconstructionTarget, ExtensionWindowUiRetiredProduct,
    ExtensionWindowUiRetirementCoordinate, ExtensionWindowUiRetirementFinish,
    ExtensionWindowUiRetirementItemProof, ExtensionWindowUiRetirementProof,
    ExtensionWindowUiRetirementRequest, ExtensionWindowUiRetirementTarget, WindowUiAuthority,
    WindowUiExtensionOrigin, WindowUiProductAttribution, WindowUiRetention,
    WindowUiRetentionFinish, WindowUiRetirementFinish,
};
pub use contract::{
    InvalidatedViewPlacement, PreparedWindowHandlerBinding, PreparedWindowHandlerInvocation,
    RejectedWindowDeclaration, RenderAttemptId, ViewPlacementId, WindowHandlerBinding,
    WindowHandlerKindId, WindowHandlerSiteId, WindowPublicationError, WindowPublicationId,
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
    ActivatedExtensionWindowPublicationBatch, CommittedExtensionWindowPublicationBatch,
    ExtensionWindowPublicationHeadBatchCommit, InitialWindowPublicationCommitReceipt,
    InitialWindowRootPlacement, KernelReadyNoProofExtensionWindowPublicationBatch,
    PreparedExtensionWindowPublication, PreparedExtensionWindowPublicationBatchAdmission,
    PreparedExtensionWindowPublicationWithUiRetention, PreparedWindowPublication,
    PreparedWindowPublicationWithUiRetention, WindowPublicationActivation, WindowPublicationDraft,
    WindowPublicationPostCommit, WindowPublicationRetirementProof,
    WindowPublicationRetirementRequest, WindowPublicationSiblingCleanupGuard,
    WindowPublicationSiblingCleanupReporter, WindowPublicationSwap,
};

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
    ExtensionWindowUiReconstructionFinalizationGuard, WindowPublicationAdmission,
};

#[cfg(test)]
mod tests;
