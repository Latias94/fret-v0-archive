mod activation;
mod id;
mod ledger;
mod manifest;
mod point;
mod registrar;
mod scope;
mod transaction;

pub use activation::{ExtensionActivation, ExtensionActivationCx, ExtensionActivationError};
pub use id::{ContributionId, ExtensionId, ExtensionPointId};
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
pub(crate) use point::ExtensionPointDescriptor;
pub use point::{
    ContributionMode, DecodedExtensionPoint, ExtensionPoint, ExtensionPointCardinality,
    ExtensionPointDecodeError, ExtensionPointEntry, ExtensionPointError, ExtensionPointOrdering,
};
pub use registrar::{
    Extension, ExtensionRegistrar, ExtensionStageError, RejectedResourceContribution,
};
pub use scope::ExtensionScopeTarget;
pub use transaction::ExtensionTransaction;
pub(crate) use transaction::ExtensionTransactionLedger;
#[doc(hidden)]
pub use transaction::UnsafeWindowUiReconstructionTestAuthority;
