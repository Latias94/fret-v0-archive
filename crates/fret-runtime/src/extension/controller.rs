use std::fmt;
use std::marker::PhantomData;
use std::rc::Rc;

use super::{Extension, ExtensionId};

/// One author-visible Extension graph operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum OperationKind {
    Install,
    Replace,
    Uninstall,
}

/// One committed, code-free Extension graph change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Change {
    operation: OperationKind,
    extension: ExtensionId,
}

impl Change {
    pub(crate) const fn new(operation: OperationKind, extension: ExtensionId) -> Self {
        Self {
            operation,
            extension,
        }
    }

    pub const fn operation(&self) -> OperationKind {
        self.operation
    }

    pub const fn extension(&self) -> ExtensionId {
        self.extension
    }
}

/// Stable author-facing classification for a reversible Extension rejection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum RejectionKind {
    Busy,
    InvalidDefinition,
    AlreadyInstalled,
    NotInstalled,
    MissingDependency,
    DependencyVersion,
    DependencyCycle,
    ActiveDependents,
    VersionMustAdvance,
    ReplacementDisabled,
    ContributionConflict,
    RuntimeContract,
}

/// A reversible Extension rejection that is safe to fix and retry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rejection {
    kind: RejectionKind,
}

impl Rejection {
    pub(crate) const fn new(kind: RejectionKind) -> Self {
        Self { kind }
    }

    pub const fn kind(&self) -> RejectionKind {
        self.kind
    }
}

/// One running replacement or uninstall operation.
///
/// The handle is move-only and contains no runtime reference, transaction, deadline, callback,
/// or author value. Dropping it never cancels the lifecycle-owned operation.
#[must_use = "a pending Extension operation must be polled or deliberately handed to lifecycle recovery"]
pub struct Operation {
    identity: Rc<()>,
    kind: OperationKind,
    extension: ExtensionId,
}

impl Operation {
    pub(crate) fn new(identity: Rc<()>, kind: OperationKind, extension: ExtensionId) -> Self {
        Self {
            identity,
            kind,
            extension,
        }
    }

    pub const fn kind(&self) -> OperationKind {
        self.kind
    }

    pub const fn extension(&self) -> ExtensionId {
        self.extension
    }

    pub(crate) fn matches(
        &self,
        identity: &Rc<()>,
        kind: OperationKind,
        extension: ExtensionId,
    ) -> bool {
        Rc::ptr_eq(&self.identity, identity) && self.kind == kind && self.extension == extension
    }
}

impl fmt::Debug for Operation {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Operation")
            .field("kind", &self.kind)
            .field("extension", &self.extension)
            .finish_non_exhaustive()
    }
}

/// A replacement or uninstall rejected before its destructive boundary.
#[must_use = "a rejected Extension change may retain the exact incoming Extension"]
#[non_exhaustive]
// This cold-path disposition preserves the exact incoming Extension without another allocation.
#[allow(clippy::large_enum_variant)]
pub enum RejectedChange {
    Replace {
        extension: Extension,
        reason: Rejection,
    },
    Uninstall {
        extension: ExtensionId,
        reason: Rejection,
    },
}

impl RejectedChange {
    pub const fn operation(&self) -> OperationKind {
        match self {
            Self::Replace { .. } => OperationKind::Replace,
            Self::Uninstall { .. } => OperationKind::Uninstall,
        }
    }

    pub fn extension(&self) -> ExtensionId {
        match self {
            Self::Replace { extension, .. } => extension.id(),
            Self::Uninstall { extension, .. } => *extension,
        }
    }

    pub const fn reason(&self) -> &Rejection {
        match self {
            Self::Replace { reason, .. } | Self::Uninstall { reason, .. } => reason,
        }
    }

    pub fn into_preserved_extension(self) -> Option<Extension> {
        match self {
            Self::Replace { extension, .. } => Some(extension),
            Self::Uninstall { .. } => None,
        }
    }
}

impl fmt::Debug for RejectedChange {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RejectedChange")
            .field("operation", &self.operation())
            .field("extension", &self.extension())
            .field("reason", self.reason())
            .finish_non_exhaustive()
    }
}

/// Sticky handoff indicating that ordinary execution cannot continue safely.
///
/// This value is a notification, not restart or reload authority. The supervisor-owned recovery
/// reason and policy remain inside the lifecycle.
#[must_use = "RecoveryRequired must be handed to the application supervisor"]
pub struct RecoveryRequired {
    operation: OperationKind,
    extension: ExtensionId,
    preserved_extension: Option<Extension>,
}

impl RecoveryRequired {
    pub(crate) const fn new(
        operation: OperationKind,
        extension: ExtensionId,
        preserved_extension: Option<Extension>,
    ) -> Self {
        Self {
            operation,
            extension,
            preserved_extension,
        }
    }

    pub const fn operation(&self) -> OperationKind {
        self.operation
    }

    pub const fn extension(&self) -> ExtensionId {
        self.extension
    }

    /// Takes an incoming Extension only when the lifecycle authenticated exact cleanup.
    ///
    /// A returned value does not make the current Application retryable; the remaining recovery
    /// notification must still be handed to the application supervisor.
    pub fn take_preserved_extension(&mut self) -> Option<Extension> {
        self.preserved_extension.take()
    }
}

impl fmt::Debug for RecoveryRequired {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RecoveryRequired")
            .field("operation", &self.operation)
            .field("extension", &self.extension)
            .field("preserved_extension", &self.preserved_extension.is_some())
            .finish_non_exhaustive()
    }
}

/// Result of a fresh Extension install through the unified application lifecycle.
#[must_use = "an Extension install retains either the original Extension or lifecycle ownership"]
#[non_exhaustive]
pub enum InstallOutcome {
    Rejected {
        extension: Extension,
        reason: Rejection,
    },
    Installed(Change),
    RecoveryRequired(RecoveryRequired),
}

impl fmt::Debug for InstallOutcome {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Rejected { extension, reason } => formatter
                .debug_struct("Rejected")
                .field("extension", &extension.id())
                .field("reason", reason)
                .finish(),
            Self::Installed(change) => formatter.debug_tuple("Installed").field(change).finish(),
            Self::RecoveryRequired(recovery) => formatter
                .debug_tuple("RecoveryRequired")
                .field(recovery)
                .finish(),
        }
    }
}

/// Why a move-only operation handle could not observe a lifecycle operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum InvalidOperationReason {
    StaleOrForeign,
}

/// A move-only operation returned after an identity mismatch.
#[must_use = "the operation handle remains available for its issuing lifecycle"]
pub struct InvalidOperation {
    operation: Operation,
    reason: InvalidOperationReason,
}

impl InvalidOperation {
    pub(crate) const fn new(operation: Operation, reason: InvalidOperationReason) -> Self {
        Self { operation, reason }
    }

    pub const fn reason(&self) -> InvalidOperationReason {
        self.reason
    }

    pub const fn operation(&self) -> &Operation {
        &self.operation
    }

    pub fn into_operation(self) -> Operation {
        self.operation
    }
}

impl fmt::Debug for InvalidOperation {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("InvalidOperation")
            .field("operation", &self.operation)
            .field("reason", &self.reason)
            .finish()
    }
}

/// Result of beginning one Extension replacement.
#[must_use = "an Extension replacement must be completed, polled, or handed to recovery"]
#[non_exhaustive]
pub enum ReplaceOutcome {
    Rejected {
        extension: Extension,
        reason: Rejection,
    },
    Pending(Operation),
    Committed(Change),
    RecoveryRequired(RecoveryRequired),
}

impl fmt::Debug for ReplaceOutcome {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Rejected { extension, reason } => formatter
                .debug_struct("Rejected")
                .field("extension", &extension.id())
                .field("reason", reason)
                .finish(),
            Self::Pending(operation) => formatter.debug_tuple("Pending").field(operation).finish(),
            Self::Committed(change) => formatter.debug_tuple("Committed").field(change).finish(),
            Self::RecoveryRequired(recovery) => formatter
                .debug_tuple("RecoveryRequired")
                .field(recovery)
                .finish(),
        }
    }
}

/// Result of beginning one Extension uninstall.
#[must_use = "an Extension uninstall must be completed, polled, or handed to recovery"]
#[non_exhaustive]
// The shared recovery handoff is structurally large even though uninstall sanitizes its optional
// author value to `None`; keeping the cold-path handoff inline avoids a boxed special case.
#[allow(clippy::large_enum_variant)]
pub enum UninstallOutcome {
    Rejected {
        extension: ExtensionId,
        reason: Rejection,
    },
    Pending(Operation),
    Committed(Change),
    RecoveryRequired(RecoveryRequired),
}

impl fmt::Debug for UninstallOutcome {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Rejected { extension, reason } => formatter
                .debug_struct("Rejected")
                .field("extension", extension)
                .field("reason", reason)
                .finish(),
            Self::Pending(operation) => formatter.debug_tuple("Pending").field(operation).finish(),
            Self::Committed(change) => formatter.debug_tuple("Committed").field(change).finish(),
            Self::RecoveryRequired(recovery) => formatter
                .debug_tuple("RecoveryRequired")
                .field(recovery)
                .finish(),
        }
    }
}

/// Result of observing one exact lifecycle-owned replacement or uninstall.
#[must_use = "a pending Extension operation must be observed or handed to recovery"]
#[non_exhaustive]
pub enum PollOutcome {
    Rejected(RejectedChange),
    Pending(Operation),
    Committed(Change),
    RecoveryRequired(RecoveryRequired),
    InvalidOperation(InvalidOperation),
}

impl fmt::Debug for PollOutcome {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Rejected(rejected) => formatter.debug_tuple("Rejected").field(rejected).finish(),
            Self::Pending(operation) => formatter.debug_tuple("Pending").field(operation).finish(),
            Self::Committed(change) => formatter.debug_tuple("Committed").field(change).finish(),
            Self::RecoveryRequired(recovery) => formatter
                .debug_tuple("RecoveryRequired")
                .field(recovery)
                .finish(),
            Self::InvalidOperation(invalid) => formatter
                .debug_tuple("InvalidOperation")
                .field(invalid)
                .finish(),
        }
    }
}

pub(crate) trait ControllerBackend {
    fn install(&mut self, extension: Extension) -> InstallOutcome;
    fn replace(&mut self, extension: Extension) -> ReplaceOutcome;
    fn uninstall(&mut self, extension: ExtensionId) -> UninstallOutcome;
    fn poll(&mut self, operation: Operation) -> PollOutcome;
}

/// Focused capability for changing the Extension graph owned by one application lifecycle.
///
/// A Controller is borrowed from the owner integration context. It has no public constructor and
/// cannot outlive, clone, or replace the underlying application lifecycle.
pub struct Controller<'a> {
    backend: &'a mut dyn ControllerBackend,
    _not_send_or_sync: PhantomData<Rc<()>>,
}

impl<'a> Controller<'a> {
    pub(crate) fn new(backend: &'a mut dyn ControllerBackend) -> Self {
        Self {
            backend,
            _not_send_or_sync: PhantomData,
        }
    }

    pub fn install(&mut self, extension: Extension) -> InstallOutcome {
        self.backend.install(extension)
    }

    pub fn replace(&mut self, extension: Extension) -> ReplaceOutcome {
        self.backend.replace(extension)
    }

    pub fn uninstall(&mut self, extension: ExtensionId) -> UninstallOutcome {
        self.backend.uninstall(extension)
    }

    pub fn poll(&mut self, operation: Operation) -> PollOutcome {
        self.backend.poll(operation)
    }
}

impl fmt::Debug for Controller<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("Controller").finish_non_exhaustive()
    }
}
