mod activation;
mod authoring;
mod controller;
mod id;
mod ledger;
mod manifest;
mod point;
mod registrar;
mod scope;
mod transaction;

pub use activation::{ExtensionActivation, ExtensionActivationCx, ExtensionActivationError};
pub(crate) use activation::{ExtensionActivationEntry, ExtensionSessionBinding};
pub(crate) use authoring::{
    ActivationSlot, ManagedActivationProgram, ManagedHandlerRecipe, ManagedSubscriptionRecipe,
    ManagedTaskRecipe, StagedManagedActivationProgram,
};
pub use authoring::{
    DeclaredSlot, ExtensionBuildError, ExtensionBuilder, ExtensionBuilderReplacementPolicy,
    ExtensionFailure, ExtensionSessionCx, HandlerSlot, RejectedActivation,
    RejectedExtensionResource, SubscriptionSlot, TaskSlot, handler, subscription, task,
};
pub(crate) use controller::ControllerBackend;
pub use controller::{
    Change, Controller, InstallOutcome, InvalidOperation, InvalidOperationReason, Operation,
    OperationKind, PollOutcome, RecoveryRequired, RejectedChange, Rejection, RejectionKind,
    ReplaceOutcome, UninstallOutcome,
};
pub(crate) use id::ExtensionContributionIdentity;
pub use id::{ExtensionId, ExtensionPointId, LocalContributionKey};
pub(crate) use ledger::ExtensionLedger;
pub use ledger::{
    Cascade, ExtensionCommand, ExtensionCommit, ExtensionConflictIdentity, ExtensionError,
    ExtensionGraphFingerprint, ExtensionKeymapEntry, ExtensionMenuEntry,
    ExtensionMigrationFailurePhase, ExtensionRestartReason, RejectedExtensions,
};
pub use manifest::{
    EXTENSION_RUNTIME_CONTRACT_VERSION, ExtensionContributionDeclaration,
    ExtensionContributionKind, ExtensionDependency, ExtensionManifest, ExtensionManifestError,
    ExtensionReplacementPolicy, ExtensionVersion, ExtensionVersionReq,
};
pub use point::{
    ContributionMode, DecodedExtensionPoint, ExtensionPoint, ExtensionPointCardinality,
    ExtensionPointDecodeError, ExtensionPointEntry, ExtensionPointError, ExtensionPointOrdering,
};
pub(crate) use point::{
    ExtensionPointDependency, ExtensionPointDescriptor, ExtensionPointViewDecodeError,
};
pub use registrar::{
    Extension, ExtensionRegistrar, ExtensionStageError, RejectedResourceContribution,
};
pub use scope::ExtensionScopeTarget;
pub use transaction::ExtensionTransaction;
#[doc(hidden)]
pub use transaction::UnsafeWindowUiReconstructionTestAuthority;
pub(crate) use transaction::{
    ExtensionTransactionLedger, LifecycleExtensionShutdown, LifecycleExtensionShutdownReceipt,
};
