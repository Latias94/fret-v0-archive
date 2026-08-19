mod activation;
mod authoring;
mod controller;
mod id;
mod ledger;
mod manifest;
mod point;
mod registrar;
mod scope;
mod scope_factory;
mod transaction;

pub use activation::{ExtensionActivation, ExtensionActivationCx, ExtensionActivationError};
pub(crate) use activation::{ExtensionActivationEntry, ExtensionSessionBinding};
pub(crate) use authoring::{
    ActivationSlot, ManagedActivationProgram, ManagedHandlerRecipe, ManagedSubscriptionRecipe,
    ManagedTaskRecipe, ScopeFactorySlot, StagedManagedActivationProgram,
};
pub use authoring::{
    DeclaredSlot, ExtensionBuildError, ExtensionBuilder, ExtensionBuilderReplacementPolicy,
    ExtensionFailure, ExtensionSessionCx, HandlerSlot, RejectedActivation,
    RejectedExtensionMigratableResource, RejectedExtensionResource, ScopeResourceMutationSlot,
    ScopeResourceSlot, ScopeSubscriptionSlot, ScopeTaskSlot, SubscriptionSlot, TaskSlot, handler,
    scoped_resource, scoped_subscription, scoped_task, subscription, task,
};
pub(crate) use controller::ControllerBackend;
pub use controller::{
    Change, Controller, InstallOutcome, InvalidOperation, InvalidOperationReason, Operation,
    OperationKind, PollOutcome, RecoveryRequired, RejectedChange, Rejection, RejectionKind,
    ReplaceOutcome, UninstallOutcome,
};
pub(crate) use id::ExtensionContributionIdentity;
pub use id::{ExtensionId, ExtensionPointId, LocalContributionKey};
pub(crate) use ledger::{
    ActiveScopeResourceMutationQuery, ExtensionChildSessionCloseClaim, ExtensionChildSessionError,
    ExtensionLedger,
};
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
    drop_extension_point_value_and_lease,
};
pub use registrar::{
    Extension, ExtensionRegistrar, ExtensionStageError, ExtensionStartupWindowOwner,
    RejectedResourceContribution,
};
pub use scope::ExtensionScopeTarget;
pub(crate) use scope_factory::{
    ActiveScopeFactory, ManagedScopeFactory, ManagedScopeResourceMutation,
    PendingFutureScopeOpenRecovery, ScopeFactoryCx, ScopeFactoryDescriptor, ScopeFactoryEntry,
    ScopeFactoryId, ScopeFactoryInvocationError, ScopeFactoryMetadata, ScopeFactoryRegistry,
    ScopeFactorySelector, ScopeResourceMutationDescriptor,
};
pub use transaction::ExtensionTransaction;
#[doc(hidden)]
pub use transaction::UnsafeWindowUiReconstructionTestAuthority;
pub(crate) use transaction::{
    ExtensionTransactionLedger, LifecycleExtensionShutdown, LifecycleExtensionShutdownReceipt,
};
