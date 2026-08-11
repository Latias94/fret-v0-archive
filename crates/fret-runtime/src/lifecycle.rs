//! Host-neutral application lifecycle coordination.
//!
//! This module is an owner-crate integration seam. Public Fret application authors must not name
//! these types directly; the final `fret` facade and Test/native/web adapters consume this single
//! state machine instead of recreating scope, Window, publication, or recovery sequencing.

use std::collections::HashMap;
use std::ops::{Deref, DerefMut};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;

use fret_core::AppWindowId;

use crate::application::Application;
use crate::entity::{Entity, EntityError, EntityReclaim, EntityReclaimError};
use crate::owner::{OwnerError, OwnerId};
use crate::resource::{ScopeError, ScopeId, ScopeKey};
use crate::restart::{RuntimeEntryError, RuntimeRestartReason};
use crate::window_publication::{
    InitialWindowPublicationCommitReceipt, WindowPublicationError, WindowPublicationId,
    WindowUiAuthority,
};

/// Code-free identity for one host-owned Window retirement operation.
#[doc(hidden)]
#[derive(Debug, PartialEq, Eq, Hash)]
pub struct LifecycleWindowRetirementToken {
    raw: u64,
}

impl LifecycleWindowRetirementToken {
    const fn new(raw: u64) -> Self {
        Self { raw }
    }

    #[doc(hidden)]
    pub const fn raw(&self) -> u64 {
        self.raw
    }
}

/// Code-free, stable port failure data retained by the lifecycle across recovery polls.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LifecyclePortError {
    code: u32,
}

impl LifecyclePortError {
    /// Creates a stable numeric port error. The port must keep the code meaningful and
    /// code-free; human-readable diagnostics belong in a separate, runtime-owned sidecar.
    #[doc(hidden)]
    pub const fn new(code: u32) -> Self {
        Self { code }
    }

    #[doc(hidden)]
    pub const fn code(self) -> u32 {
        self.code
    }
}

/// Host-specific target ownership used by the runtime-owned lifecycle state machine.
///
/// The lifecycle retains only the kernel-owned `LifecycleWindowRetirementToken` and
/// `LifecyclePortError` DTOs. This trait therefore cannot smuggle callbacks, trait-object vtables,
/// or author Drop glue through an associated pending value. `WindowTarget` remains subject to the
/// explicit release/unknown-outcome protocol.
#[doc(hidden)]
pub trait ApplicationLifecyclePort {
    type WindowTarget;

    fn prepare_window_target(
        &mut self,
        platform_window: AppWindowId,
    ) -> Result<Self::WindowTarget, LifecyclePortError>;

    /// Release a target that never became reachable or that has completed retirement.
    ///
    /// A returned error must leave the target value available for exact retry. A panic has unknown
    /// external disposition and is quarantined without another ordinary release attempt.
    fn release_window_target(
        &mut self,
        target: &mut Self::WindowTarget,
    ) -> Result<(), LifecyclePortError>;

    /// Begin one exact retirement using the token minted and retained by the lifecycle.
    ///
    /// The port must not cross an irreversible retirement boundary before returning `Ok`. An
    /// error or panic therefore means that no resumable operation was installed and the target
    /// remains under the lifecycle's existing recovery authority.
    fn begin_window_retirement(
        &mut self,
        app: &mut Application,
        authority: &WindowUiAuthority,
        target: &mut Self::WindowTarget,
        retirement: &LifecycleWindowRetirementToken,
        window: LifecycleWindowId,
        publication: LifecycleWindowPublication,
    ) -> Result<(), LifecyclePortError>;

    /// Poll the exact token previously admitted by [`Self::begin_window_retirement`].
    fn poll_window_retirement(
        &mut self,
        app: &mut Application,
        authority: &WindowUiAuthority,
        target: &mut Self::WindowTarget,
        retirement: &LifecycleWindowRetirementToken,
        window: LifecycleWindowId,
        publication: LifecycleWindowPublication,
    ) -> LifecycleWindowRetirement<LifecyclePortError>;
}

/// Runtime-private description of one logical Window requested by a host adapter.
#[doc(hidden)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LifecycleWindowRequest {
    platform_window: AppWindowId,
    scope_key: ScopeKey,
    name: String,
    workspace: Option<ScopeId>,
}

impl LifecycleWindowRequest {
    pub fn new(
        platform_window: AppWindowId,
        scope_key: ScopeKey,
        name: impl Into<String>,
        workspace: Option<ScopeId>,
    ) -> Self {
        Self {
            platform_window,
            scope_key,
            name: name.into(),
            workspace,
        }
    }

    pub const fn platform_window(&self) -> AppWindowId {
        self.platform_window
    }

    pub const fn scope_key(&self) -> ScopeKey {
        self.scope_key
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub const fn workspace(&self) -> Option<ScopeId> {
        self.workspace
    }
}

/// Opaque runtime identity for one lifecycle-owned Window.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LifecycleWindowId {
    platform_window: AppWindowId,
    scope: ScopeId,
}

/// Exact publication coordinate carried by a lifecycle Window.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LifecycleWindowPublication {
    Known(WindowPublicationId),
    None,
    Unknown,
}

impl LifecycleWindowId {
    pub const fn platform_window(self) -> AppWindowId {
        self.platform_window
    }

    pub const fn scope(self) -> ScopeId {
        self.scope
    }
}

/// Publication-side disposition returned to the lifecycle after detached preparation.
#[doc(hidden)]
#[must_use = "initial Window publication must be committed, rejected, or handed to recovery"]
pub enum InitialWindowPublication<E> {
    PrecommitRejected(E),
    Committed {
        receipt: InitialWindowPublicationCommitReceipt,
    },
    RecoveryRequired {
        receipt: Option<InitialWindowPublicationCommitReceipt>,
        error: E,
    },
}

/// Publication/renderer-side disposition for one lifecycle-owned Window retirement attempt.
#[doc(hidden)]
#[must_use = "Window retirement must remain pending, finish, or enter recovery"]
pub enum LifecycleWindowRetirement<E> {
    /// Exact retirement remains in progress and must be resumed for the same Window.
    Pending,
    /// UI products and runtime Window state are gone; lifecycle-owned root and target release may
    /// continue.
    Retired { recovery_required: bool },
    /// Retirement crossed an irreversible failure before the port could acknowledge completion.
    RecoveryRequired(E),
}

/// Internal failure category for one initial Window transaction.
#[doc(hidden)]
#[derive(Debug)]
pub enum LifecycleWindowOpenError<E> {
    Runtime(RuntimeEntryError),
    TargetPreparation(E),
    TargetPreparationPanicked {
        platform_window: AppWindowId,
    },
    TargetRelease(E),
    TargetReleasePanicked {
        platform_window: AppWindowId,
    },
    Scope(ScopeError),
    ScopeCreationPanicked {
        platform_window: AppWindowId,
    },
    Window(WindowPublicationError),
    WindowBindingPanicked {
        window: ScopeId,
    },
    RootAllocation(EntityError),
    RootReclaim {
        error: LifecycleRootReclaimError,
        publication: E,
    },
    PublicationPanicked {
        window: ScopeId,
    },
    Publication(E),
    Protocol(LifecycleProtocolError),
    RuntimeRecovery(RuntimeRestartReason),
}

/// Lifecycle-private reason that an initial root could not be returned as an unowned value.
#[doc(hidden)]
#[derive(Debug)]
pub enum LifecycleRootReclaimError {
    Entity(EntityError),
    WindowPlacementLive,
    LeaseNotUnique,
}

impl From<EntityReclaimError> for LifecycleRootReclaimError {
    fn from(error: EntityReclaimError) -> Self {
        match error {
            EntityReclaimError::Entity(error) => Self::Entity(error),
            EntityReclaimError::WindowPlacementLive => Self::WindowPlacementLive,
            EntityReclaimError::LeaseNotUnique => Self::LeaseNotUnique,
        }
    }
}

/// Failure while retrying one quarantined host target.
#[doc(hidden)]
#[derive(Debug)]
pub enum LifecycleTargetReleaseError<E> {
    PreparationPanicked { platform_window: AppWindowId },
    OpeningPanicked { platform_window: AppWindowId },
    Release(E),
    ReleasePanicked { platform_window: AppWindowId },
}

/// Internal failure category for one lifecycle-owned Window close.
#[doc(hidden)]
#[derive(Debug)]
pub enum LifecycleWindowCloseError<E> {
    Window(WindowPublicationError),
    Retirement(E),
    RetirementPanicked { window: ScopeId },
    RootRetirement(OwnerError),
    RootReleasePanicked { window: ScopeId },
    TargetRelease(E),
    TargetReleasePanicked { window: ScopeId },
    Protocol(LifecycleProtocolError),
    RuntimeRecovery(RuntimeRestartReason),
}

/// Runtime-owned protocol invariant violated by a host/UI adapter.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LifecycleProtocolError {
    PlatformWindowAlreadyOpen {
        platform_window: AppWindowId,
    },
    MissingCommittedHead {
        window: ScopeId,
        publication: WindowPublicationId,
    },
    UnexpectedCommittedHead {
        window: ScopeId,
        publication: WindowPublicationId,
    },
    WindowNotOpen {
        platform_window: AppWindowId,
    },
    WindowIdentityMismatch {
        platform_window: AppWindowId,
        expected: ScopeId,
        actual: ScopeId,
    },
    WindowCloseAlreadyStarted {
        window: ScopeId,
    },
    WindowCloseNotStarted {
        window: ScopeId,
    },
    MissingRootOwner {
        window: ScopeId,
    },
    RetirementTokenOverflow,
}

/// Complete author-value disposition for one initial Window request.
#[doc(hidden)]
#[must_use = "an initial Window request retains either its value or lifecycle ownership"]
pub enum LifecycleWindowOpenOutcome<R, E> {
    Rejected {
        value: R,
        error: LifecycleWindowOpenError<E>,
    },
    Committed {
        window: LifecycleWindowId,
    },
    RecoveryRequired {
        window: Option<LifecycleWindowId>,
        value: Option<R>,
        error: LifecycleWindowOpenError<E>,
    },
}

/// Complete lifecycle disposition for one Window close attempt.
#[doc(hidden)]
#[must_use = "a Window close must be resumed while pending and recovery must be handled"]
pub enum LifecycleWindowCloseOutcome<E> {
    Rejected {
        window: LifecycleWindowId,
        error: LifecycleWindowCloseError<E>,
    },
    Pending {
        window: LifecycleWindowId,
    },
    Closed {
        window: LifecycleWindowId,
    },
    RecoveryRequired {
        window: LifecycleWindowId,
        closed: bool,
        error: Rc<LifecycleWindowCloseError<E>>,
    },
}

/// Disposition for an exact quarantined-target release retry.
#[doc(hidden)]
#[must_use = "a quarantined target must remain blocked until release or final exit"]
pub enum LifecycleTargetReleaseOutcome<E> {
    NotQuarantined {
        platform_window: AppWindowId,
    },
    Released {
        platform_window: AppWindowId,
        recovery_required: bool,
    },
    RecoveryRequired {
        platform_window: AppWindowId,
        error: LifecycleTargetReleaseError<E>,
    },
}

enum QuarantinedWindowTarget<T> {
    PreparationOutcomeUnknown,
    OpeningOutcomeUnknown(T),
    Retryable(T),
    ReleaseOutcomeUnknown(T),
}

/// Lexical ownership transfer that leaks an unresolved value if an unexpected unwind escapes.
///
/// Every expected failure path explicitly takes or durably stores the value. The fallback avoids
/// running target, root, or retirement-token Drop glue outside the lifecycle protocol.
struct FailClosedTransfer<T> {
    value: Option<T>,
}

impl<T> FailClosedTransfer<T> {
    fn new(value: T) -> Self {
        Self { value: Some(value) }
    }

    fn take(&mut self) -> T {
        self.value
            .take()
            .expect("a fail-closed transfer can be consumed only once")
    }
}

impl<T> Deref for FailClosedTransfer<T> {
    type Target = T;

    fn deref(&self) -> &Self::Target {
        self.value
            .as_ref()
            .expect("an active fail-closed transfer retains its value")
    }
}

impl<T> DerefMut for FailClosedTransfer<T> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.value
            .as_mut()
            .expect("an active fail-closed transfer retains its value")
    }
}

impl<T> Drop for FailClosedTransfer<T> {
    fn drop(&mut self) {
        if let Some(value) = self.value.take() {
            std::mem::forget(value);
        }
    }
}

struct LifecycleWindow<P: ApplicationLifecyclePort> {
    id: LifecycleWindowId,
    publication: LifecycleWindowPublication,
    target: P::WindowTarget,
    root: Option<Entity<()>>,
    root_owner: Option<OwnerId>,
    runtime_retired: bool,
    retirement: Option<LifecycleWindowRetirementToken>,
    retirement_recovery: bool,
    target_release_unknown: bool,
    first_close_fault: Option<Rc<LifecycleWindowCloseError<LifecyclePortError>>>,
}

/// Sole owner of the hidden Application, Window UI authority, and host targets.
#[doc(hidden)]
pub struct ApplicationLifecycle<P: ApplicationLifecyclePort> {
    windows: HashMap<AppWindowId, LifecycleWindow<P>>,
    quarantined_targets: HashMap<AppWindowId, QuarantinedWindowTarget<P::WindowTarget>>,
    next_retirement_token: u64,
    // Options let Drop leak unresolved roots, targets, and runtime state as one fail-closed unit
    // instead of invoking user or platform destructors outside the release protocol.
    port: Option<P>,
    authority: Option<WindowUiAuthority>,
    app: Option<Application>,
}

impl<P: ApplicationLifecyclePort> ApplicationLifecycle<P> {
    pub fn new(mut app: Application, port: P) -> Result<Self, WindowPublicationError> {
        let authority = app.acquire_window_ui_authority()?;
        Ok(Self {
            windows: HashMap::new(),
            quarantined_targets: HashMap::new(),
            next_retirement_token: 0,
            port: Some(port),
            authority: Some(authority),
            app: Some(app),
        })
    }

    /// Atomically enroll one host target, logical Window, root Entity, and first publication.
    ///
    /// The publication callback is an owner-crate port, not an author hook. It receives a cloned
    /// root Entity while this lifecycle retains the unique rollback candidate. A reversible
    /// rejection is reported only after the clone is gone, the root value is reclaimed, the
    /// platform binding and scope are removed, and the target acknowledges release.
    pub fn open_initial_window<R, F>(
        &mut self,
        request: LifecycleWindowRequest,
        root: R,
        publish: F,
    ) -> LifecycleWindowOpenOutcome<R, LifecyclePortError>
    where
        R: 'static,
        F: FnOnce(
            &mut P,
            &mut Application,
            &WindowUiAuthority,
            &mut P::WindowTarget,
            LifecycleWindowId,
            Entity<R>,
        ) -> InitialWindowPublication<LifecyclePortError>,
    {
        let mut root = FailClosedTransfer::new(root);
        let platform_window = request.platform_window();
        if let Some(reason) = self
            .app
            .as_ref()
            .expect("an active lifecycle retains its Application")
            .runtime()
            .current_first_restart_reason()
        {
            return LifecycleWindowOpenOutcome::RecoveryRequired {
                window: None,
                value: Some(root.take()),
                error: LifecycleWindowOpenError::RuntimeRecovery(reason),
            };
        }
        if self.windows.contains_key(&platform_window)
            || self.quarantined_targets.contains_key(&platform_window)
        {
            return LifecycleWindowOpenOutcome::Rejected {
                value: root.take(),
                error: LifecycleWindowOpenError::Protocol(
                    LifecycleProtocolError::PlatformWindowAlreadyOpen { platform_window },
                ),
            };
        }
        let admission = catch_unwind(AssertUnwindSafe(|| {
            self.app
                .as_ref()
                .expect("an active lifecycle retains its Application")
                .require_user_dispatch_open()
        }));
        match admission {
            Ok(Ok(())) => {}
            Ok(Err(RuntimeEntryError::RestartPending { reason })) => {
                return LifecycleWindowOpenOutcome::RecoveryRequired {
                    window: None,
                    value: Some(root.take()),
                    error: LifecycleWindowOpenError::RuntimeRecovery(reason),
                };
            }
            Ok(Err(error)) => {
                return LifecycleWindowOpenOutcome::Rejected {
                    value: root.take(),
                    error: LifecycleWindowOpenError::Runtime(error),
                };
            }
            Err(panic) => {
                let reason = self
                    .app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .request_ui_placement_work_restart_no_unwind();
                let _ = crate::task::dispose_panic_payload(panic);
                return LifecycleWindowOpenOutcome::RecoveryRequired {
                    window: None,
                    value: Some(root.take()),
                    error: LifecycleWindowOpenError::RuntimeRecovery(reason),
                };
            }
        }

        let prepared = catch_unwind(AssertUnwindSafe(|| {
            self.port
                .as_mut()
                .expect("an active lifecycle retains its platform port")
                .prepare_window_target(platform_window)
        }));
        let target = match prepared {
            Ok(Ok(target)) => target,
            Ok(Err(error)) => {
                return LifecycleWindowOpenOutcome::Rejected {
                    value: root.take(),
                    error: LifecycleWindowOpenError::TargetPreparation(error),
                };
            }
            Err(panic) => {
                let replaced = self.quarantined_targets.insert(
                    platform_window,
                    QuarantinedWindowTarget::PreparationOutcomeUnknown,
                );
                debug_assert!(replaced.is_none(), "a platform Window identity is unique");
                self.app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .request_ui_placement_work_restart_no_unwind();
                let _ = crate::task::dispose_panic_payload(panic);
                return LifecycleWindowOpenOutcome::RecoveryRequired {
                    window: None,
                    value: Some(root.take()),
                    error: LifecycleWindowOpenError::TargetPreparationPanicked { platform_window },
                };
            }
        };
        let mut target = FailClosedTransfer::new(target);

        let window = catch_unwind(AssertUnwindSafe(|| {
            self.app
                .as_mut()
                .expect("an active lifecycle retains its Application")
                .create_window_scope(request.scope_key(), request.name(), request.workspace())
        }));
        let window = match window {
            Ok(Ok(window)) => window,
            Ok(Err(error)) => {
                return self.reject_after_target(
                    root.take(),
                    target.take(),
                    platform_window,
                    LifecycleWindowOpenError::Scope(error),
                );
            }
            Err(panic) => {
                let replaced = self.quarantined_targets.insert(
                    platform_window,
                    QuarantinedWindowTarget::OpeningOutcomeUnknown(target.take()),
                );
                debug_assert!(replaced.is_none(), "a platform Window identity is unique");
                self.app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .request_ui_placement_work_restart_no_unwind();
                let _ = crate::task::dispose_panic_payload(panic);
                return LifecycleWindowOpenOutcome::RecoveryRequired {
                    window: None,
                    value: Some(root.take()),
                    error: LifecycleWindowOpenError::ScopeCreationPanicked { platform_window },
                };
            }
        };
        let id = LifecycleWindowId {
            platform_window,
            scope: window,
        };
        let binding = catch_unwind(AssertUnwindSafe(|| {
            self.app
                .as_mut()
                .expect("an active lifecycle retains its Application")
                .bind_platform_window(platform_window, window)
        }));
        match binding {
            Ok(Ok(())) => {}
            Ok(Err(error)) => {
                return self.reject_after_scope(
                    id,
                    root.take(),
                    target.take(),
                    LifecycleWindowOpenError::Window(error),
                );
            }
            Err(panic) => {
                self.store_recovery_window(id, None, target.take(), None, None);
                self.app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .request_ui_placement_work_restart_no_unwind();
                let _ = crate::task::dispose_panic_payload(panic);
                return LifecycleWindowOpenOutcome::RecoveryRequired {
                    window: Some(id),
                    value: Some(root.take()),
                    error: LifecycleWindowOpenError::WindowBindingPanicked { window },
                };
            }
        }

        let allocated = catch_unwind(AssertUnwindSafe(|| {
            self.app
                .as_mut()
                .expect("an active lifecycle retains its Application")
                .new_lifecycle_root_entity(root.take())
        }));
        let (candidate, candidate_owner) = match allocated {
            Ok(Ok(candidate)) => candidate,
            Ok(Err(rejected)) => {
                let (error, root) = rejected.into_parts();
                if let EntityError::Runtime(RuntimeEntryError::RestartPending { reason }) = error {
                    self.store_recovery_window(id, None, target.take(), None, None);
                    return LifecycleWindowOpenOutcome::RecoveryRequired {
                        window: Some(id),
                        value: Some(root),
                        error: LifecycleWindowOpenError::RootAllocation(EntityError::Runtime(
                            RuntimeEntryError::RestartPending { reason },
                        )),
                    };
                }
                return self.reject_after_enrollment(
                    id,
                    root,
                    target.take(),
                    LifecycleWindowOpenError::RootAllocation(error),
                );
            }
            Err(panic) => {
                self.store_recovery_window(id, None, target.take(), None, None);
                let reason = self
                    .app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .runtime()
                    .request_restart_no_unwind(RuntimeRestartReason::UiPlacementWorkFailed);
                let _ = crate::task::dispose_panic_payload(panic);
                return LifecycleWindowOpenOutcome::RecoveryRequired {
                    window: Some(id),
                    value: None,
                    error: LifecycleWindowOpenError::RootAllocation(EntityError::Runtime(
                        RuntimeEntryError::RestartPending { reason },
                    )),
                };
            }
        };
        let mut candidate = FailClosedTransfer::new(candidate);
        let publication = catch_unwind(AssertUnwindSafe(|| {
            publish(
                self.port
                    .as_mut()
                    .expect("an active lifecycle retains its platform port"),
                self.app
                    .as_mut()
                    .expect("an active lifecycle retains its Application"),
                self.authority
                    .as_ref()
                    .expect("an active lifecycle retains its UI authority"),
                &mut target,
                id,
                candidate.clone(),
            )
        }));
        let publication = match publication {
            Ok(publication) => publication,
            Err(panic) => {
                self.store_recovery_window_unknown(
                    id,
                    target.take(),
                    Some(candidate.take().erase()),
                    Some(candidate_owner),
                );
                self.app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .request_ui_placement_work_restart_no_unwind();
                let _ = crate::task::dispose_panic_payload(panic);
                return LifecycleWindowOpenOutcome::RecoveryRequired {
                    window: Some(id),
                    value: None,
                    error: LifecycleWindowOpenError::PublicationPanicked { window },
                };
            }
        };

        match publication {
            InitialWindowPublication::Committed { receipt } => {
                let accepted = catch_unwind(AssertUnwindSafe(|| {
                    self.app
                        .as_ref()
                        .expect("an active lifecycle retains its Application")
                        .accept_initial_window_publication_commit(
                            self.authority
                                .as_ref()
                                .expect("an active lifecycle retains its UI authority"),
                            window,
                            &candidate,
                            receipt,
                        )
                }));
                let publication = match accepted {
                    Ok(Ok(publication)) => publication,
                    Ok(Err(error)) => {
                        self.store_recovery_window_unknown(
                            id,
                            target.take(),
                            Some(candidate.take().erase()),
                            Some(candidate_owner),
                        );
                        self.app
                            .as_ref()
                            .expect("an active lifecycle retains its Application")
                            .request_ui_placement_work_restart_no_unwind();
                        return LifecycleWindowOpenOutcome::RecoveryRequired {
                            window: Some(id),
                            value: None,
                            error: LifecycleWindowOpenError::Window(error),
                        };
                    }
                    Err(panic) => {
                        self.store_recovery_window_unknown(
                            id,
                            target.take(),
                            Some(candidate.take().erase()),
                            Some(candidate_owner),
                        );
                        self.app
                            .as_ref()
                            .expect("an active lifecycle retains its Application")
                            .request_ui_placement_work_restart_no_unwind();
                        let _ = crate::task::dispose_panic_payload(panic);
                        return LifecycleWindowOpenOutcome::RecoveryRequired {
                            window: Some(id),
                            value: None,
                            error: LifecycleWindowOpenError::PublicationPanicked { window },
                        };
                    }
                };
                self.store_recovery_window(
                    id,
                    Some(publication),
                    target.take(),
                    Some(candidate.take().erase()),
                    Some(candidate_owner),
                );
                if let Some(reason) = self
                    .app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .runtime()
                    .current_first_restart_reason()
                {
                    LifecycleWindowOpenOutcome::RecoveryRequired {
                        window: Some(id),
                        value: None,
                        error: LifecycleWindowOpenError::RuntimeRecovery(reason),
                    }
                } else {
                    LifecycleWindowOpenOutcome::Committed { window: id }
                }
            }
            InitialWindowPublication::RecoveryRequired { receipt, error } => {
                let publication = match receipt {
                    Some(receipt) => {
                        match catch_unwind(AssertUnwindSafe(|| {
                            self.app
                                .as_ref()
                                .expect("an active lifecycle retains its Application")
                                .accept_initial_window_publication_commit(
                                    self.authority
                                        .as_ref()
                                        .expect("an active lifecycle retains its UI authority"),
                                    window,
                                    &candidate,
                                    receipt,
                                )
                        })) {
                            Ok(Ok(publication)) => LifecycleWindowPublication::Known(publication),
                            Ok(Err(validation_error)) => {
                                self.store_recovery_window_unknown(
                                    id,
                                    target.take(),
                                    Some(candidate.take().erase()),
                                    Some(candidate_owner),
                                );
                                self.app
                                    .as_ref()
                                    .expect("an active lifecycle retains its Application")
                                    .request_ui_placement_work_restart_no_unwind();
                                return LifecycleWindowOpenOutcome::RecoveryRequired {
                                    window: Some(id),
                                    value: None,
                                    error: LifecycleWindowOpenError::Window(validation_error),
                                };
                            }
                            Err(panic) => {
                                self.store_recovery_window_unknown(
                                    id,
                                    target.take(),
                                    Some(candidate.take().erase()),
                                    Some(candidate_owner),
                                );
                                self.app
                                    .as_ref()
                                    .expect("an active lifecycle retains its Application")
                                    .request_ui_placement_work_restart_no_unwind();
                                let _ = crate::task::dispose_panic_payload(panic);
                                return LifecycleWindowOpenOutcome::RecoveryRequired {
                                    window: Some(id),
                                    value: None,
                                    error: LifecycleWindowOpenError::PublicationPanicked { window },
                                };
                            }
                        }
                    }
                    None => LifecycleWindowPublication::Unknown,
                };
                self.store_recovery_window_with_publication(
                    id,
                    publication,
                    target.take(),
                    Some(candidate.take().erase()),
                    Some(candidate_owner),
                );
                self.app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .request_ui_placement_work_restart_no_unwind();
                LifecycleWindowOpenOutcome::RecoveryRequired {
                    window: Some(id),
                    value: None,
                    error: LifecycleWindowOpenError::Publication(error),
                }
            }
            InitialWindowPublication::PrecommitRejected(error) => {
                let head = catch_unwind(AssertUnwindSafe(|| {
                    self.app
                        .as_ref()
                        .expect("an active lifecycle retains its Application")
                        .window_publication_head(window)
                }));
                let head = match head {
                    Ok(head) => head,
                    Err(panic) => {
                        self.store_recovery_window_unknown(
                            id,
                            target.take(),
                            Some(candidate.take().erase()),
                            Some(candidate_owner),
                        );
                        let reason = self
                            .app
                            .as_ref()
                            .expect("an active lifecycle retains its Application")
                            .request_ui_placement_work_restart_no_unwind();
                        let _ = crate::task::dispose_panic_payload(panic);
                        return LifecycleWindowOpenOutcome::RecoveryRequired {
                            window: Some(id),
                            value: None,
                            error: LifecycleWindowOpenError::RuntimeRecovery(reason),
                        };
                    }
                };
                if let Ok(Some(publication)) = head {
                    self.store_recovery_window(
                        id,
                        Some(publication),
                        target.take(),
                        Some(candidate.take().erase()),
                        Some(candidate_owner),
                    );
                    self.app
                        .as_ref()
                        .expect("an active lifecycle retains its Application")
                        .request_ui_placement_work_restart_no_unwind();
                    return LifecycleWindowOpenOutcome::RecoveryRequired {
                        window: Some(id),
                        value: None,
                        error: LifecycleWindowOpenError::Protocol(
                            LifecycleProtocolError::UnexpectedCommittedHead {
                                window,
                                publication,
                            },
                        ),
                    };
                }
                if head.is_err() {
                    self.store_recovery_window_unknown(
                        id,
                        target.take(),
                        Some(candidate.take().erase()),
                        Some(candidate_owner),
                    );
                    let reason = self
                        .app
                        .as_ref()
                        .expect("an active lifecycle retains its Application")
                        .request_ui_placement_work_restart_no_unwind();
                    return LifecycleWindowOpenOutcome::RecoveryRequired {
                        window: Some(id),
                        value: None,
                        error: LifecycleWindowOpenError::RuntimeRecovery(reason),
                    };
                }
                if let Some(reason) = self
                    .app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .runtime()
                    .current_first_restart_reason()
                {
                    self.store_recovery_window(
                        id,
                        None,
                        target.take(),
                        Some(candidate.take().erase()),
                        Some(candidate_owner),
                    );
                    return LifecycleWindowOpenOutcome::RecoveryRequired {
                        window: Some(id),
                        value: None,
                        error: LifecycleWindowOpenError::RuntimeRecovery(reason),
                    };
                }
                match self
                    .app
                    .as_mut()
                    .expect("an active lifecycle retains its Application")
                    .reclaim_initial_entity(candidate.take())
                {
                    EntityReclaim::Returned(root) => self.reject_after_enrollment(
                        id,
                        root,
                        target.take(),
                        LifecycleWindowOpenError::Publication(error),
                    ),
                    EntityReclaim::RecoveryRequired {
                        value,
                        owner,
                        reason,
                    } => {
                        self.store_recovery_window(id, None, target.take(), None, Some(owner));
                        LifecycleWindowOpenOutcome::RecoveryRequired {
                            window: Some(id),
                            value: Some(value),
                            error: LifecycleWindowOpenError::RuntimeRecovery(reason),
                        }
                    }
                    EntityReclaim::StillOwned {
                        entity,
                        error: reclaim_error,
                    } => {
                        self.store_recovery_window(
                            id,
                            None,
                            target.take(),
                            Some(entity.erase()),
                            Some(candidate_owner),
                        );
                        self.app
                            .as_ref()
                            .expect("an active lifecycle retains its Application")
                            .request_ui_placement_work_restart_no_unwind();
                        LifecycleWindowOpenOutcome::RecoveryRequired {
                            window: Some(id),
                            value: None,
                            error: LifecycleWindowOpenError::RootReclaim {
                                error: reclaim_error.into(),
                                publication: error,
                            },
                        }
                    }
                }
            }
        }
    }

    /// Start one exact lifecycle-owned Window retirement operation.
    ///
    /// A `Pending` operation remains stored in the lifecycle. Call [`Self::poll_window_close`] to
    /// resume that same value; another operation cannot replace it.
    pub fn close_window(
        &mut self,
        id: LifecycleWindowId,
    ) -> LifecycleWindowCloseOutcome<LifecyclePortError> {
        let Some(window) = self.windows.remove(&id.platform_window) else {
            return LifecycleWindowCloseOutcome::Rejected {
                window: id,
                error: LifecycleWindowCloseError::Protocol(LifecycleProtocolError::WindowNotOpen {
                    platform_window: id.platform_window,
                }),
            };
        };
        let mut window = FailClosedTransfer::new(window);
        if window.id != id {
            let actual = window.id.scope;
            self.windows
                .insert(window.id.platform_window, window.take());
            return LifecycleWindowCloseOutcome::Rejected {
                window: id,
                error: LifecycleWindowCloseError::Protocol(
                    LifecycleProtocolError::WindowIdentityMismatch {
                        platform_window: id.platform_window,
                        expected: id.scope,
                        actual,
                    },
                ),
            };
        }
        if window.retirement.is_some()
            || window.retirement_recovery
            || window.runtime_retired
            || window.target_release_unknown
        {
            self.windows.insert(id.platform_window, window.take());
            return LifecycleWindowCloseOutcome::Rejected {
                window: id,
                error: LifecycleWindowCloseError::Protocol(
                    LifecycleProtocolError::WindowCloseAlreadyStarted { window: id.scope },
                ),
            };
        }
        let retirement = match self.next_retirement_token() {
            Ok(retirement) => retirement,
            Err(error) => {
                window.retirement_recovery = true;
                let fault = window
                    .first_close_fault
                    .get_or_insert_with(|| Rc::new(LifecycleWindowCloseError::Protocol(error)))
                    .clone();
                self.windows.insert(id.platform_window, window.take());
                self.app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .request_ui_placement_work_restart_no_unwind();
                return LifecycleWindowCloseOutcome::RecoveryRequired {
                    window: id,
                    closed: false,
                    error: fault,
                };
            }
        };
        let publication = window.publication;
        let begun = catch_unwind(AssertUnwindSafe(|| {
            self.port
                .as_mut()
                .expect("an active lifecycle retains its platform port")
                .begin_window_retirement(
                    self.app
                        .as_mut()
                        .expect("an active lifecycle retains its Application"),
                    self.authority
                        .as_ref()
                        .expect("an active lifecycle retains its UI authority"),
                    &mut window.target,
                    &retirement,
                    id,
                    publication,
                )
        }));
        match begun {
            Ok(Ok(())) => {
                window.retirement = Some(retirement);
                self.windows.insert(id.platform_window, window.take());
            }
            Ok(Err(error)) => {
                window.retirement_recovery = true;
                let fault = window
                    .first_close_fault
                    .get_or_insert_with(|| Rc::new(LifecycleWindowCloseError::Retirement(error)))
                    .clone();
                self.windows.insert(id.platform_window, window.take());
                self.app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .request_ui_placement_work_restart_no_unwind();
                return LifecycleWindowCloseOutcome::RecoveryRequired {
                    window: id,
                    closed: false,
                    error: fault,
                };
            }
            Err(panic) => {
                window.retirement_recovery = true;
                let fault = window
                    .first_close_fault
                    .get_or_insert_with(|| {
                        Rc::new(LifecycleWindowCloseError::RetirementPanicked { window: id.scope })
                    })
                    .clone();
                self.windows.insert(id.platform_window, window.take());
                self.app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .runtime()
                    .request_restart_no_unwind(RuntimeRestartReason::UiWindowShutdownPanicked {
                        window: id.scope,
                    });
                let _ = crate::task::dispose_panic_payload(panic);
                return LifecycleWindowCloseOutcome::RecoveryRequired {
                    window: id,
                    closed: false,
                    error: fault,
                };
            }
        }
        self.poll_window_close(id)
    }

    /// Resume the exact retirement operation previously installed by [`Self::close_window`].
    pub fn poll_window_close(
        &mut self,
        id: LifecycleWindowId,
    ) -> LifecycleWindowCloseOutcome<LifecyclePortError> {
        let Some(window) = self.windows.remove(&id.platform_window) else {
            return LifecycleWindowCloseOutcome::Rejected {
                window: id,
                error: LifecycleWindowCloseError::Protocol(LifecycleProtocolError::WindowNotOpen {
                    platform_window: id.platform_window,
                }),
            };
        };
        let mut window = FailClosedTransfer::new(window);
        if window.id != id {
            let actual = window.id.scope;
            self.windows
                .insert(window.id.platform_window, window.take());
            return LifecycleWindowCloseOutcome::Rejected {
                window: id,
                error: LifecycleWindowCloseError::Protocol(
                    LifecycleProtocolError::WindowIdentityMismatch {
                        platform_window: id.platform_window,
                        expected: id.scope,
                        actual,
                    },
                ),
            };
        }

        if window.retirement_recovery {
            let error = window.first_close_fault.clone().unwrap_or_else(|| {
                Rc::new(LifecycleWindowCloseError::RuntimeRecovery(
                    self.app
                        .as_ref()
                        .expect("an active lifecycle retains its Application")
                        .runtime()
                        .current_first_restart_reason()
                        .unwrap_or(RuntimeRestartReason::UiWindowShutdownPanicked {
                            window: id.scope,
                        }),
                ))
            });
            self.windows.insert(id.platform_window, window.take());
            return LifecycleWindowCloseOutcome::RecoveryRequired {
                window: id,
                closed: false,
                error,
            };
        }

        if !window.runtime_retired {
            let Some(retirement_token) = window.retirement.take() else {
                self.windows.insert(id.platform_window, window.take());
                return LifecycleWindowCloseOutcome::Rejected {
                    window: id,
                    error: LifecycleWindowCloseError::Protocol(
                        LifecycleProtocolError::WindowCloseNotStarted { window: id.scope },
                    ),
                };
            };
            let mut retirement_token = FailClosedTransfer::new(retirement_token);
            let publication = window.publication;
            let retirement_result = catch_unwind(AssertUnwindSafe(|| {
                self.port
                    .as_mut()
                    .expect("an active lifecycle retains its platform port")
                    .poll_window_retirement(
                        self.app
                            .as_mut()
                            .expect("an active lifecycle retains its Application"),
                        self.authority
                            .as_ref()
                            .expect("an active lifecycle retains its UI authority"),
                        &mut window.target,
                        &retirement_token,
                        id,
                        publication,
                    )
            }));
            let retirement = match retirement_result {
                Ok(retirement) => retirement,
                Err(panic) => {
                    window.retirement = Some(retirement_token.take());
                    window.retirement_recovery = true;
                    let fault = window
                        .first_close_fault
                        .get_or_insert_with(|| {
                            Rc::new(LifecycleWindowCloseError::RetirementPanicked {
                                window: id.scope,
                            })
                        })
                        .clone();
                    self.windows.insert(id.platform_window, window.take());
                    self.app
                        .as_ref()
                        .expect("an active lifecycle retains its Application")
                        .runtime()
                        .request_restart_no_unwind(
                            RuntimeRestartReason::UiWindowShutdownPanicked { window: id.scope },
                        );
                    let _ = crate::task::dispose_panic_payload(panic);
                    return LifecycleWindowCloseOutcome::RecoveryRequired {
                        window: id,
                        closed: false,
                        error: fault,
                    };
                }
            };

            match retirement {
                LifecycleWindowRetirement::Pending => {
                    window.retirement = Some(retirement_token.take());
                    let recovery = self
                        .app
                        .as_ref()
                        .expect("an active lifecycle retains its Application")
                        .runtime()
                        .current_first_restart_reason()
                        .map(|reason| {
                            window
                                .first_close_fault
                                .get_or_insert_with(|| {
                                    Rc::new(LifecycleWindowCloseError::RuntimeRecovery(reason))
                                })
                                .clone()
                        });
                    self.windows.insert(id.platform_window, window.take());
                    return match recovery {
                        Some(error) => LifecycleWindowCloseOutcome::RecoveryRequired {
                            window: id,
                            closed: false,
                            error,
                        },
                        None => LifecycleWindowCloseOutcome::Pending { window: id },
                    };
                }
                LifecycleWindowRetirement::RecoveryRequired(error) => {
                    window.retirement = Some(retirement_token.take());
                    window.retirement_recovery = true;
                    let fault = window
                        .first_close_fault
                        .get_or_insert_with(|| {
                            Rc::new(LifecycleWindowCloseError::Retirement(error))
                        })
                        .clone();
                    self.windows.insert(id.platform_window, window.take());
                    self.app
                        .as_ref()
                        .expect("an active lifecycle retains its Application")
                        .request_ui_placement_work_restart_no_unwind();
                    return LifecycleWindowCloseOutcome::RecoveryRequired {
                        window: id,
                        closed: false,
                        error: fault,
                    };
                }
                LifecycleWindowRetirement::Retired { recovery_required } => {
                    let _ = retirement_token.take();
                    if recovery_required
                        && self
                            .app
                            .as_ref()
                            .expect("an active lifecycle retains its Application")
                            .runtime()
                            .current_first_restart_reason()
                            .is_none()
                    {
                        let reason = self
                            .app
                            .as_ref()
                            .expect("an active lifecycle retains its Application")
                            .request_ui_placement_work_restart_no_unwind();
                        window.first_close_fault.get_or_insert_with(|| {
                            Rc::new(LifecycleWindowCloseError::RuntimeRecovery(reason))
                        });
                    }
                }
            }

            let validation = catch_unwind(AssertUnwindSafe(|| {
                self.app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .validate_window_lifecycle_retired(
                        self.authority
                            .as_ref()
                            .expect("an active lifecycle retains its UI authority"),
                        id.platform_window,
                        id.scope,
                    )
            }));
            match validation {
                Ok(Ok(())) => {}
                Ok(Err(error)) => {
                    window.retirement_recovery = true;
                    let fault = window
                        .first_close_fault
                        .get_or_insert_with(|| Rc::new(LifecycleWindowCloseError::Window(error)))
                        .clone();
                    self.windows.insert(id.platform_window, window.take());
                    self.app
                        .as_ref()
                        .expect("an active lifecycle retains its Application")
                        .request_ui_placement_work_restart_no_unwind();
                    return LifecycleWindowCloseOutcome::RecoveryRequired {
                        window: id,
                        closed: false,
                        error: fault,
                    };
                }
                Err(panic) => {
                    window.retirement_recovery = true;
                    let fault = window
                        .first_close_fault
                        .get_or_insert_with(|| {
                            Rc::new(LifecycleWindowCloseError::RetirementPanicked {
                                window: id.scope,
                            })
                        })
                        .clone();
                    self.windows.insert(id.platform_window, window.take());
                    self.app
                        .as_ref()
                        .expect("an active lifecycle retains its Application")
                        .runtime()
                        .request_restart_no_unwind(
                            RuntimeRestartReason::UiWindowShutdownPanicked { window: id.scope },
                        );
                    let _ = crate::task::dispose_panic_payload(panic);
                    return LifecycleWindowCloseOutcome::RecoveryRequired {
                        window: id,
                        closed: false,
                        error: fault,
                    };
                }
            }
            window.publication = LifecycleWindowPublication::None;
            window.runtime_retired = true;
        }

        if window.target_release_unknown {
            let error = window.first_close_fault.clone().unwrap_or_else(|| {
                Rc::new(LifecycleWindowCloseError::TargetReleasePanicked { window: id.scope })
            });
            self.windows.insert(id.platform_window, window.take());
            return LifecycleWindowCloseOutcome::RecoveryRequired {
                window: id,
                closed: false,
                error,
            };
        }

        if window.root.is_some() && window.root_owner.is_none() {
            let fault = window
                .first_close_fault
                .get_or_insert_with(|| {
                    Rc::new(LifecycleWindowCloseError::Protocol(
                        LifecycleProtocolError::MissingRootOwner { window: id.scope },
                    ))
                })
                .clone();
            self.windows.insert(id.platform_window, window.take());
            self.app
                .as_ref()
                .expect("an active lifecycle retains its Application")
                .request_ui_placement_work_restart_no_unwind();
            return LifecycleWindowCloseOutcome::RecoveryRequired {
                window: id,
                closed: false,
                error: fault,
            };
        }

        if let Some(root) = window.root.take()
            && let Err(panic) = catch_unwind(AssertUnwindSafe(|| drop(root)))
        {
            self.app
                .as_ref()
                .expect("an active lifecycle retains its Application")
                .runtime()
                .request_restart_no_unwind(RuntimeRestartReason::UiWindowShutdownPanicked {
                    window: id.scope,
                });
            let _ = crate::task::dispose_panic_payload(panic);
            window.first_close_fault.get_or_insert_with(|| {
                Rc::new(LifecycleWindowCloseError::RootReleasePanicked { window: id.scope })
            });
        }

        if let Some(owner) = window.root_owner {
            let retired = catch_unwind(AssertUnwindSafe(|| {
                self.app
                    .as_mut()
                    .expect("an active lifecycle retains its Application")
                    .poll_lifecycle_entity_owner_retirement(owner)
            }));
            match retired {
                Ok(Ok(true)) => window.root_owner = None,
                Ok(Ok(false)) => {
                    let recovery = window.first_close_fault.clone().or_else(|| {
                        self.app
                            .as_ref()
                            .expect("an active lifecycle retains its Application")
                            .runtime()
                            .current_first_restart_reason()
                            .map(|reason| {
                                Rc::new(LifecycleWindowCloseError::RuntimeRecovery(reason))
                            })
                    });
                    if let Some(error) = &recovery {
                        window
                            .first_close_fault
                            .get_or_insert_with(|| Rc::clone(error));
                    }
                    self.windows.insert(id.platform_window, window.take());
                    return match recovery {
                        Some(error) => LifecycleWindowCloseOutcome::RecoveryRequired {
                            window: id,
                            closed: false,
                            error,
                        },
                        None => LifecycleWindowCloseOutcome::Pending { window: id },
                    };
                }
                Ok(Err(error)) => {
                    let fault = window
                        .first_close_fault
                        .get_or_insert_with(|| {
                            Rc::new(LifecycleWindowCloseError::RootRetirement(error))
                        })
                        .clone();
                    self.windows.insert(id.platform_window, window.take());
                    self.app
                        .as_ref()
                        .expect("an active lifecycle retains its Application")
                        .runtime()
                        .request_restart_no_unwind(RuntimeRestartReason::AsyncWorkAccounting {
                            owner,
                        });
                    return LifecycleWindowCloseOutcome::RecoveryRequired {
                        window: id,
                        closed: false,
                        error: fault,
                    };
                }
                Err(panic) => {
                    let fault = window
                        .first_close_fault
                        .get_or_insert_with(|| {
                            Rc::new(LifecycleWindowCloseError::RootReleasePanicked {
                                window: id.scope,
                            })
                        })
                        .clone();
                    self.windows.insert(id.platform_window, window.take());
                    self.app
                        .as_ref()
                        .expect("an active lifecycle retains its Application")
                        .runtime()
                        .request_restart_no_unwind(RuntimeRestartReason::AsyncWorkAccounting {
                            owner,
                        });
                    let _ = crate::task::dispose_panic_payload(panic);
                    return LifecycleWindowCloseOutcome::RecoveryRequired {
                        window: id,
                        closed: false,
                        error: fault,
                    };
                }
            }
        }

        let target_release = catch_unwind(AssertUnwindSafe(|| {
            self.port
                .as_mut()
                .expect("an active lifecycle retains its platform port")
                .release_window_target(&mut window.target)
        }));
        match target_release {
            Ok(Ok(())) => {}
            Ok(Err(error)) => {
                let error = window
                    .first_close_fault
                    .get_or_insert_with(|| Rc::new(LifecycleWindowCloseError::TargetRelease(error)))
                    .clone();
                self.windows.insert(id.platform_window, window.take());
                self.app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .request_ui_placement_work_restart_no_unwind();
                return LifecycleWindowCloseOutcome::RecoveryRequired {
                    window: id,
                    closed: false,
                    error,
                };
            }
            Err(panic) => {
                window.target_release_unknown = true;
                window.first_close_fault.get_or_insert_with(|| {
                    Rc::new(LifecycleWindowCloseError::TargetReleasePanicked { window: id.scope })
                });
                let error = window
                    .first_close_fault
                    .clone()
                    .expect("a target release panic records a close fault");
                self.windows.insert(id.platform_window, window.take());
                self.app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .runtime()
                    .request_restart_no_unwind(RuntimeRestartReason::UiWindowShutdownPanicked {
                        window: id.scope,
                    });
                let _ = crate::task::dispose_panic_payload(panic);
                return LifecycleWindowCloseOutcome::RecoveryRequired {
                    window: id,
                    closed: false,
                    error,
                };
            }
        }

        let first_close_fault = window.first_close_fault.clone();
        if let Err(panic) = catch_unwind(AssertUnwindSafe(|| drop(window.take()))) {
            self.app
                .as_ref()
                .expect("an active lifecycle retains its Application")
                .runtime()
                .request_restart_no_unwind(RuntimeRestartReason::UiWindowShutdownPanicked {
                    window: id.scope,
                });
            let _ = crate::task::dispose_panic_payload(panic);
            return LifecycleWindowCloseOutcome::RecoveryRequired {
                window: id,
                closed: true,
                error: first_close_fault.unwrap_or_else(|| {
                    Rc::new(LifecycleWindowCloseError::TargetReleasePanicked { window: id.scope })
                }),
            };
        }
        if let Some(error) = first_close_fault {
            return LifecycleWindowCloseOutcome::RecoveryRequired {
                window: id,
                closed: true,
                error,
            };
        }
        match self
            .app
            .as_ref()
            .expect("an active lifecycle retains its Application")
            .runtime()
            .current_first_restart_reason()
        {
            Some(reason) => LifecycleWindowCloseOutcome::RecoveryRequired {
                window: id,
                closed: true,
                error: Rc::new(LifecycleWindowCloseError::RuntimeRecovery(reason)),
            },
            None => LifecycleWindowCloseOutcome::Closed { window: id },
        }
    }

    fn reject_after_enrollment<R>(
        &mut self,
        id: LifecycleWindowId,
        root: R,
        target: P::WindowTarget,
        error: LifecycleWindowOpenError<LifecyclePortError>,
    ) -> LifecycleWindowOpenOutcome<R, LifecyclePortError> {
        let mut root = FailClosedTransfer::new(root);
        let mut target = FailClosedTransfer::new(target);
        let rollback = catch_unwind(AssertUnwindSafe(|| {
            self.app
                .as_mut()
                .expect("an active lifecycle retains its Application")
                .rollback_uncommitted_window_lifecycle_enrollment(
                    self.authority
                        .as_ref()
                        .expect("an active lifecycle retains its UI authority"),
                    id.platform_window,
                    id.scope,
                )
        }));
        match rollback {
            Ok(Ok(())) => {
                self.reject_after_target(root.take(), target.take(), id.platform_window, error)
            }
            Ok(Err(rollback_error)) => {
                self.store_recovery_window(id, None, target.take(), None, None);
                self.app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .request_ui_placement_work_restart_no_unwind();
                LifecycleWindowOpenOutcome::RecoveryRequired {
                    window: Some(id),
                    value: Some(root.take()),
                    error: LifecycleWindowOpenError::Window(rollback_error),
                }
            }
            Err(panic) => {
                self.store_recovery_window(id, None, target.take(), None, None);
                self.app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .runtime()
                    .request_restart_no_unwind(RuntimeRestartReason::UiWindowShutdownPanicked {
                        window: id.scope,
                    });
                let _ = crate::task::dispose_panic_payload(panic);
                LifecycleWindowOpenOutcome::RecoveryRequired {
                    window: Some(id),
                    value: Some(root.take()),
                    error: LifecycleWindowOpenError::Window(
                        WindowPublicationError::UiWindowRetirementFailed { window: id.scope },
                    ),
                }
            }
        }
    }

    fn reject_after_scope<R>(
        &mut self,
        id: LifecycleWindowId,
        root: R,
        target: P::WindowTarget,
        error: LifecycleWindowOpenError<LifecyclePortError>,
    ) -> LifecycleWindowOpenOutcome<R, LifecyclePortError> {
        let mut root = FailClosedTransfer::new(root);
        let mut target = FailClosedTransfer::new(target);
        let rollback = catch_unwind(AssertUnwindSafe(|| {
            self.app
                .as_mut()
                .expect("an active lifecycle retains its Application")
                .close_window_scope(id.scope)
        }));
        match rollback {
            Ok(Ok(())) => {
                self.reject_after_target(root.take(), target.take(), id.platform_window, error)
            }
            Ok(Err(rollback_error)) => {
                self.store_recovery_window(id, None, target.take(), None, None);
                self.app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .request_ui_placement_work_restart_no_unwind();
                LifecycleWindowOpenOutcome::RecoveryRequired {
                    window: Some(id),
                    value: Some(root.take()),
                    error: LifecycleWindowOpenError::Window(WindowPublicationError::Resource(
                        rollback_error,
                    )),
                }
            }
            Err(panic) => {
                self.store_recovery_window(id, None, target.take(), None, None);
                self.app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .runtime()
                    .request_restart_no_unwind(RuntimeRestartReason::UiWindowShutdownPanicked {
                        window: id.scope,
                    });
                let _ = crate::task::dispose_panic_payload(panic);
                LifecycleWindowOpenOutcome::RecoveryRequired {
                    window: Some(id),
                    value: Some(root.take()),
                    error: LifecycleWindowOpenError::Window(
                        WindowPublicationError::UiWindowRetirementFailed { window: id.scope },
                    ),
                }
            }
        }
    }

    fn reject_after_target<R>(
        &mut self,
        root: R,
        target: P::WindowTarget,
        platform_window: AppWindowId,
        error: LifecycleWindowOpenError<LifecyclePortError>,
    ) -> LifecycleWindowOpenOutcome<R, LifecyclePortError> {
        let mut root = FailClosedTransfer::new(root);
        let mut target = FailClosedTransfer::new(target);
        let release = catch_unwind(AssertUnwindSafe(|| {
            self.port
                .as_mut()
                .expect("an active lifecycle retains its platform port")
                .release_window_target(&mut target)
        }));
        match release {
            Ok(Ok(())) => {
                if self.dispose_released_target(
                    target.take(),
                    RuntimeRestartReason::UiPlacementWorkFailed,
                ) {
                    LifecycleWindowOpenOutcome::Rejected {
                        value: root.take(),
                        error,
                    }
                } else {
                    LifecycleWindowOpenOutcome::RecoveryRequired {
                        window: None,
                        value: Some(root.take()),
                        error: LifecycleWindowOpenError::TargetReleasePanicked { platform_window },
                    }
                }
            }
            Ok(Err(release_error)) => {
                let replaced = self.quarantined_targets.insert(
                    platform_window,
                    QuarantinedWindowTarget::Retryable(target.take()),
                );
                debug_assert!(replaced.is_none(), "a platform Window identity is unique");
                self.app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .request_ui_placement_work_restart_no_unwind();
                LifecycleWindowOpenOutcome::RecoveryRequired {
                    window: None,
                    value: Some(root.take()),
                    error: LifecycleWindowOpenError::TargetRelease(release_error),
                }
            }
            Err(panic) => {
                let replaced = self.quarantined_targets.insert(
                    platform_window,
                    QuarantinedWindowTarget::ReleaseOutcomeUnknown(target.take()),
                );
                debug_assert!(replaced.is_none(), "a platform Window identity is unique");
                self.app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .request_ui_placement_work_restart_no_unwind();
                let _ = crate::task::dispose_panic_payload(panic);
                LifecycleWindowOpenOutcome::RecoveryRequired {
                    window: None,
                    value: Some(root.take()),
                    error: LifecycleWindowOpenError::TargetReleasePanicked { platform_window },
                }
            }
        }
    }

    /// Retry release of one exact target quarantined before a logical Window became owned.
    pub fn retry_quarantined_target_release(
        &mut self,
        platform_window: AppWindowId,
    ) -> LifecycleTargetReleaseOutcome<LifecyclePortError> {
        let Some(target) = self.quarantined_targets.remove(&platform_window) else {
            return LifecycleTargetReleaseOutcome::NotQuarantined { platform_window };
        };
        let target = match target {
            QuarantinedWindowTarget::PreparationOutcomeUnknown => {
                self.quarantined_targets.insert(
                    platform_window,
                    QuarantinedWindowTarget::PreparationOutcomeUnknown,
                );
                return LifecycleTargetReleaseOutcome::RecoveryRequired {
                    platform_window,
                    error: LifecycleTargetReleaseError::PreparationPanicked { platform_window },
                };
            }
            QuarantinedWindowTarget::OpeningOutcomeUnknown(target) => {
                self.quarantined_targets.insert(
                    platform_window,
                    QuarantinedWindowTarget::OpeningOutcomeUnknown(target),
                );
                return LifecycleTargetReleaseOutcome::RecoveryRequired {
                    platform_window,
                    error: LifecycleTargetReleaseError::OpeningPanicked { platform_window },
                };
            }
            QuarantinedWindowTarget::ReleaseOutcomeUnknown(target) => {
                self.quarantined_targets.insert(
                    platform_window,
                    QuarantinedWindowTarget::ReleaseOutcomeUnknown(target),
                );
                return LifecycleTargetReleaseOutcome::RecoveryRequired {
                    platform_window,
                    error: LifecycleTargetReleaseError::ReleasePanicked { platform_window },
                };
            }
            QuarantinedWindowTarget::Retryable(target) => target,
        };
        let mut target = FailClosedTransfer::new(target);
        let release = catch_unwind(AssertUnwindSafe(|| {
            self.port
                .as_mut()
                .expect("an active lifecycle retains its platform port")
                .release_window_target(&mut target)
        }));
        match release {
            Ok(Ok(())) => {
                let dropped = self.dispose_released_target(
                    target.take(),
                    RuntimeRestartReason::UiPlacementWorkFailed,
                );
                LifecycleTargetReleaseOutcome::Released {
                    platform_window,
                    recovery_required: !dropped
                        || self
                            .app
                            .as_ref()
                            .expect("an active lifecycle retains its Application")
                            .runtime()
                            .current_first_restart_reason()
                            .is_some(),
                }
            }
            Ok(Err(error)) => {
                self.quarantined_targets.insert(
                    platform_window,
                    QuarantinedWindowTarget::Retryable(target.take()),
                );
                self.app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .request_ui_placement_work_restart_no_unwind();
                LifecycleTargetReleaseOutcome::RecoveryRequired {
                    platform_window,
                    error: LifecycleTargetReleaseError::Release(error),
                }
            }
            Err(panic) => {
                self.quarantined_targets.insert(
                    platform_window,
                    QuarantinedWindowTarget::ReleaseOutcomeUnknown(target.take()),
                );
                self.app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .request_ui_placement_work_restart_no_unwind();
                let _ = crate::task::dispose_panic_payload(panic);
                LifecycleTargetReleaseOutcome::RecoveryRequired {
                    platform_window,
                    error: LifecycleTargetReleaseError::ReleasePanicked { platform_window },
                }
            }
        }
    }

    fn dispose_released_target(
        &self,
        target: P::WindowTarget,
        restart_reason: RuntimeRestartReason,
    ) -> bool {
        match catch_unwind(AssertUnwindSafe(|| drop(target))) {
            Ok(()) => true,
            Err(panic) => {
                self.app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .runtime()
                    .request_restart_no_unwind(restart_reason);
                let _ = crate::task::dispose_panic_payload(panic);
                false
            }
        }
    }

    fn next_retirement_token(
        &mut self,
    ) -> Result<LifecycleWindowRetirementToken, LifecycleProtocolError> {
        let raw = self.next_retirement_token;
        self.next_retirement_token = raw
            .checked_add(1)
            .ok_or(LifecycleProtocolError::RetirementTokenOverflow)?;
        Ok(LifecycleWindowRetirementToken::new(raw))
    }

    fn store_recovery_window(
        &mut self,
        id: LifecycleWindowId,
        publication: Option<WindowPublicationId>,
        target: P::WindowTarget,
        root: Option<Entity<()>>,
        root_owner: Option<OwnerId>,
    ) {
        self.store_recovery_window_with_publication(
            id,
            publication.map_or(
                LifecycleWindowPublication::None,
                LifecycleWindowPublication::Known,
            ),
            target,
            root,
            root_owner,
        );
    }

    fn store_recovery_window_unknown(
        &mut self,
        id: LifecycleWindowId,
        target: P::WindowTarget,
        root: Option<Entity<()>>,
        root_owner: Option<OwnerId>,
    ) {
        self.store_recovery_window_with_publication(
            id,
            LifecycleWindowPublication::Unknown,
            target,
            root,
            root_owner,
        );
    }

    fn store_recovery_window_with_publication(
        &mut self,
        id: LifecycleWindowId,
        publication: LifecycleWindowPublication,
        target: P::WindowTarget,
        root: Option<Entity<()>>,
        root_owner: Option<OwnerId>,
    ) {
        let replaced = self.windows.insert(
            id.platform_window,
            LifecycleWindow {
                id,
                publication,
                target,
                root,
                root_owner,
                runtime_retired: false,
                retirement: None,
                retirement_recovery: false,
                target_release_unknown: false,
                first_close_fault: None,
            },
        );
        debug_assert!(replaced.is_none(), "a lifecycle Window identity is unique");
    }

    #[cfg(test)]
    fn app(&self) -> &Application {
        self.app
            .as_ref()
            .expect("an active lifecycle retains its Application")
    }

    #[cfg(test)]
    fn port(&self) -> &P {
        self.port
            .as_ref()
            .expect("an active lifecycle retains its platform port")
    }

    #[cfg(test)]
    fn port_mut(&mut self) -> &mut P {
        self.port
            .as_mut()
            .expect("an active lifecycle retains its platform port")
    }

    #[cfg(test)]
    fn window(&self, platform_window: AppWindowId) -> Option<&LifecycleWindow<P>> {
        self.windows.get(&platform_window)
    }
}

impl<P: ApplicationLifecyclePort> Drop for ApplicationLifecycle<P> {
    fn drop(&mut self) {
        if self.windows.is_empty() && self.quarantined_targets.is_empty() {
            return;
        }
        if let Some(app) = self.app.as_ref() {
            app.request_ui_placement_work_restart_no_unwind();
        }
        // An unresolved target has no authenticated release acknowledgement. Leaking the entire
        // connected state is the fail-closed fallback until the explicit final-exit transaction
        // lands; automatic field Drop could otherwise run platform or user destructors out of
        // protocol order, or double-release a target whose panic outcome is unknown.
        std::mem::forget(std::mem::take(&mut self.windows));
        std::mem::forget(std::mem::take(&mut self.quarantined_targets));
        std::mem::forget(self.port.take());
        std::mem::forget(self.authority.take());
        std::mem::forget(self.app.take());
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;
    use std::sync::{Arc, Mutex};

    use slotmap::KeyData;

    use super::*;
    use crate::ExecCapabilities;
    use crate::execution::{
        DispatchPriority, Dispatcher, FutureDrain, FutureDrainClaimed, FutureSpawnRejectReason,
        FutureSpawnRejected, FutureSpawner, Runnable, SendDriver, SendDriverPermit,
    };
    use crate::task::Task;
    use crate::window_publication::WindowSubscriptionActivationOutcome;

    #[derive(Default)]
    struct LifecycleTestDispatcher;

    unsafe impl Dispatcher for LifecycleTestDispatcher {
        fn dispatch_on_main_thread(&self, task: Runnable) {
            task();
        }

        fn dispatch_background(&self, task: Runnable, _priority: DispatchPriority) {
            task();
        }

        fn dispatch_after(&self, _delay: std::time::Duration, task: Runnable) {
            task();
        }

        fn wake(&self, _window: Option<AppWindowId>) {}

        fn exec_capabilities(&self) -> ExecCapabilities {
            ExecCapabilities::default()
        }
    }

    #[derive(Clone, Default)]
    struct RetainedSpawner {
        drivers: Arc<Mutex<Vec<SendDriver>>>,
    }

    unsafe impl FutureSpawner for RetainedSpawner {
        fn spawn_send(&self, driver: SendDriver) -> Result<(), FutureSpawnRejected<SendDriver>> {
            self.drivers
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push(driver);
            Ok(())
        }

        fn reserve_send(&self) -> Result<SendDriverPermit, FutureSpawnRejectReason> {
            let drivers = Arc::clone(&self.drivers);
            Ok(unsafe {
                SendDriverPermit::new(
                    move |driver| {
                        drivers
                            .lock()
                            .unwrap_or_else(|poisoned| poisoned.into_inner())
                            .push(driver);
                    },
                    || {},
                )
            })
        }

        fn begin_close(&self) -> Result<FutureDrain, FutureDrainClaimed> {
            Ok(Box::pin(std::future::ready(Ok(()))))
        }
    }

    impl RetainedSpawner {
        fn drop_all(&self) {
            self.drivers
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .clear();
        }
    }

    #[derive(Debug)]
    struct FakeTarget {
        platform_window: AppWindowId,
        released: bool,
        drops: Option<Rc<Cell<usize>>>,
        panic_if_dropped_unreleased: bool,
        panic_on_drop: bool,
    }

    impl Drop for FakeTarget {
        fn drop(&mut self) {
            if let Some(drops) = &self.drops {
                drops.set(drops.get() + 1);
            }
            assert!(
                !self.panic_if_dropped_unreleased || self.released,
                "an unacknowledged target was dropped"
            );
            assert!(!self.panic_on_drop, "target wrapper destructor failed");
        }
    }

    #[derive(Default)]
    struct FakePort {
        prepared: usize,
        released: usize,
        release_attempts: usize,
        retirement_begun: usize,
        retirement_polls: usize,
        retirement_pending_polls: usize,
        fail_prepare: bool,
        fail_release: bool,
        panic_prepare: bool,
        panic_release: bool,
        panic_release_after_side_effect: bool,
        target_drops: Option<Rc<Cell<usize>>>,
        panic_if_target_dropped_unreleased: bool,
        panic_on_target_drop: bool,
        skip_runtime_retirement: bool,
        panic_retirement: bool,
        active_retirement: Option<(u64, LifecycleWindowId, LifecycleWindowPublication)>,
    }

    const PREPARE_ERROR: LifecyclePortError = LifecyclePortError::new(1);
    const RELEASE_ERROR: LifecyclePortError = LifecyclePortError::new(2);
    const PUBLISH_ERROR: LifecyclePortError = LifecyclePortError::new(3);

    #[allow(non_upper_case_globals)]
    struct FakeError;

    #[allow(non_upper_case_globals)]
    impl FakeError {
        const Prepare: LifecyclePortError = PREPARE_ERROR;
        const Release: LifecyclePortError = RELEASE_ERROR;
        const Publish: LifecyclePortError = PUBLISH_ERROR;
    }

    struct PanicRoot {
        drops: Rc<Cell<usize>>,
    }

    impl Drop for PanicRoot {
        fn drop(&mut self) {
            self.drops.set(self.drops.get() + 1);
            panic!("root destructor failed");
        }
    }

    struct CountedRoot {
        drops: Rc<Cell<usize>>,
    }

    impl Drop for CountedRoot {
        fn drop(&mut self) {
            self.drops.set(self.drops.get() + 1);
        }
    }

    impl ApplicationLifecyclePort for FakePort {
        type WindowTarget = FakeTarget;

        fn prepare_window_target(
            &mut self,
            platform_window: AppWindowId,
        ) -> Result<Self::WindowTarget, LifecyclePortError> {
            assert!(!self.panic_prepare, "target preparation panicked");
            if self.fail_prepare {
                return Err(PREPARE_ERROR);
            }
            self.prepared += 1;
            Ok(FakeTarget {
                platform_window,
                released: false,
                drops: self.target_drops.clone(),
                panic_if_dropped_unreleased: self.panic_if_target_dropped_unreleased,
                panic_on_drop: self.panic_on_target_drop,
            })
        }

        fn release_window_target(
            &mut self,
            target: &mut Self::WindowTarget,
        ) -> Result<(), LifecyclePortError> {
            self.release_attempts += 1;
            assert!(!self.panic_release, "target release panicked");
            if self.fail_release {
                return Err(RELEASE_ERROR);
            }
            target.released = true;
            assert!(
                !self.panic_release_after_side_effect,
                "target release panicked after its external side effect"
            );
            self.released += 1;
            Ok(())
        }

        fn begin_window_retirement(
            &mut self,
            _app: &mut Application,
            _authority: &WindowUiAuthority,
            target: &mut Self::WindowTarget,
            retirement: &LifecycleWindowRetirementToken,
            window: LifecycleWindowId,
            publication: LifecycleWindowPublication,
        ) -> Result<(), LifecyclePortError> {
            assert_eq!(target.platform_window, window.platform_window());
            self.retirement_begun += 1;
            self.active_retirement = Some((retirement.raw(), window, publication));
            Ok(())
        }

        fn poll_window_retirement(
            &mut self,
            app: &mut Application,
            authority: &WindowUiAuthority,
            target: &mut Self::WindowTarget,
            retirement: &LifecycleWindowRetirementToken,
            window: LifecycleWindowId,
            publication: LifecycleWindowPublication,
        ) -> LifecycleWindowRetirement<LifecyclePortError> {
            assert!(!self.panic_retirement, "Window retirement panicked");
            assert_eq!(target.platform_window, window.platform_window());
            assert_eq!(
                self.active_retirement,
                Some((retirement.raw(), window, publication))
            );
            self.retirement_polls += 1;
            if self.retirement_pending_polls != 0 {
                self.retirement_pending_polls -= 1;
                return LifecycleWindowRetirement::Pending;
            }
            if !self.skip_runtime_retirement {
                assert_eq!(
                    app.close_ui_managed_platform_window(authority, window.platform_window())
                        .unwrap(),
                    window.scope()
                );
            }
            LifecycleWindowRetirement::Retired {
                recovery_required: app.restart_reason().is_some(),
            }
        }
    }

    fn platform_window(raw: u64) -> AppWindowId {
        AppWindowId::from(KeyData::from_ffi(raw))
    }

    fn request(raw: u64) -> LifecycleWindowRequest {
        LifecycleWindowRequest::new(
            platform_window(raw),
            ScopeKey::from_u128(raw as u128),
            format!("window-{raw}"),
            None,
        )
    }

    fn commit_initial_root<T: 'static>(
        app: &mut Application,
        authority: &WindowUiAuthority,
        id: LifecycleWindowId,
        entity: Entity<T>,
    ) -> InitialWindowPublication<LifecyclePortError> {
        let draft = app.begin_window_publication(authority, id.scope()).unwrap();
        let publication = draft.id();
        let (root_placement, attempt) = app
            .begin_initial_window_root_render(&draft, &entity)
            .unwrap();
        let attempt = attempt.seal();
        let activation = unsafe {
            app.prepare_window_publication(authority, draft, vec![attempt])
                .unwrap()
                .publish_code_free_for_test()
        };
        let (receipt, outcome) = activation
            .complete_initial_root(&entity, root_placement)
            .unwrap();
        assert_eq!(outcome, WindowSubscriptionActivationOutcome::Activated);
        debug_assert_eq!(receipt.publication(), publication);
        InitialWindowPublication::Committed { receipt }
    }

    #[test]
    fn target_prepare_rejection_returns_the_unowned_root_without_runtime_residue() {
        let mut lifecycle = ApplicationLifecycle::new(
            Application::new(),
            FakePort {
                fail_prepare: true,
                ..FakePort::default()
            },
        )
        .unwrap();

        let outcome =
            lifecycle.open_initial_window(request(1), String::from("root"), |_, _, _, _, _, _| {
                panic!("publication must not run after target rejection")
            });

        match outcome {
            LifecycleWindowOpenOutcome::Rejected { value, error } => {
                assert_eq!(value, "root");
                assert!(matches!(
                    error,
                    LifecycleWindowOpenError::TargetPreparation(FakeError::Prepare)
                ));
            }
            _ => panic!("target rejection must return the original root"),
        }
        assert_eq!(lifecycle.port().prepared, 0);
        assert!(lifecycle.windows.is_empty());
        assert!(lifecycle.app().restart_reason().is_none());
    }

    #[test]
    fn target_prepare_panic_returns_the_root_and_blocks_platform_identity() {
        let platform = platform_window(9);
        let mut lifecycle = ApplicationLifecycle::new(
            Application::new(),
            FakePort {
                panic_prepare: true,
                ..FakePort::default()
            },
        )
        .unwrap();

        let outcome =
            lifecycle.open_initial_window(request(9), String::from("root"), |_, _, _, _, _, _| {
                panic!("publication must not run after target preparation panic")
            });
        assert!(matches!(
            outcome,
            LifecycleWindowOpenOutcome::RecoveryRequired {
                window: None,
                value: Some(value),
                error: LifecycleWindowOpenError::TargetPreparationPanicked {
                    platform_window: failed,
                },
            } if value == "root" && failed == platform
        ));
        assert!(lifecycle.quarantined_targets.contains_key(&platform));
        lifecycle.port_mut().panic_prepare = false;

        assert!(matches!(
            lifecycle.open_initial_window(request(9), 29_u32, |_, _, _, _, _, _| {
                panic!("a quarantined platform identity must not prepare again")
            }),
            LifecycleWindowOpenOutcome::RecoveryRequired {
                window: None,
                value: Some(29),
                error: LifecycleWindowOpenError::RuntimeRecovery(
                    RuntimeRestartReason::UiPlacementWorkFailed,
                ),
            }
        ));
        assert!(matches!(
            lifecycle.retry_quarantined_target_release(platform),
            LifecycleTargetReleaseOutcome::RecoveryRequired {
                platform_window: failed,
                error: LifecycleTargetReleaseError::PreparationPanicked {
                    platform_window: nested,
                },
            } if failed == platform && nested == platform
        ));
    }

    #[test]
    fn scope_creation_panic_returns_root_and_quarantines_the_exact_target() {
        let platform = platform_window(24);
        let root_drops = Rc::new(Cell::new(0));
        let target_drops = Rc::new(Cell::new(0));
        let mut lifecycle = ApplicationLifecycle::new(
            Application::new(),
            FakePort {
                target_drops: Some(Rc::clone(&target_drops)),
                panic_if_target_dropped_unreleased: true,
                ..FakePort::default()
            },
        )
        .unwrap();
        let runtime = Rc::clone(lifecycle.app().runtime());

        let outcome = runtime.with_resource_scopes_borrowed_for_test(|| {
            lifecycle.open_initial_window(
                request(24),
                CountedRoot {
                    drops: Rc::clone(&root_drops),
                },
                |_, _, _, _, _, _| panic!("publication must not run after scope panic"),
            )
        });

        let root = match outcome {
            LifecycleWindowOpenOutcome::RecoveryRequired {
                window: None,
                value: Some(root),
                error:
                    LifecycleWindowOpenError::ScopeCreationPanicked {
                        platform_window: failed,
                    },
            } if failed == platform => root,
            _ => panic!("scope creation panic must preserve root and target identity"),
        };
        assert!(matches!(
            lifecycle.quarantined_targets.get(&platform),
            Some(QuarantinedWindowTarget::OpeningOutcomeUnknown(target))
                if target.platform_window == platform && !target.released
        ));
        assert!(matches!(
            lifecycle.retry_quarantined_target_release(platform),
            LifecycleTargetReleaseOutcome::RecoveryRequired {
                platform_window: failed,
                error: LifecycleTargetReleaseError::OpeningPanicked {
                    platform_window: nested,
                },
            } if failed == platform && nested == platform
        ));
        assert_eq!(root_drops.get(), 0);
        assert_eq!(target_drops.get(), 0);
        drop(root);
        assert_eq!(root_drops.get(), 1);
        assert!(catch_unwind(AssertUnwindSafe(|| drop(lifecycle))).is_ok());
        assert_eq!(target_drops.get(), 0);
    }

    #[test]
    fn platform_binding_panic_retains_window_target_and_returns_unowned_root() {
        let platform = platform_window(25);
        let root_drops = Rc::new(Cell::new(0));
        let target_drops = Rc::new(Cell::new(0));
        let mut lifecycle = ApplicationLifecycle::new(
            Application::new(),
            FakePort {
                target_drops: Some(Rc::clone(&target_drops)),
                panic_if_target_dropped_unreleased: true,
                ..FakePort::default()
            },
        )
        .unwrap();
        let runtime = Rc::clone(lifecycle.app().runtime());

        let outcome = runtime.with_window_publications_borrowed_for_test(|| {
            lifecycle.open_initial_window(
                request(25),
                CountedRoot {
                    drops: Rc::clone(&root_drops),
                },
                |_, _, _, _, _, _| panic!("publication must not run after binding panic"),
            )
        });

        let (window, root) = match outcome {
            LifecycleWindowOpenOutcome::RecoveryRequired {
                window: Some(window),
                value: Some(root),
                error: LifecycleWindowOpenError::WindowBindingPanicked { window: failed },
            } if failed == window.scope() && window.platform_window() == platform => (window, root),
            _ => panic!("binding panic must retain the exact Window and return the root"),
        };
        let retained = lifecycle.window(platform).unwrap();
        assert_eq!(retained.id, window);
        assert!(retained.root.is_none());
        assert!(retained.root_owner.is_none());
        assert!(!retained.target.released);
        assert_eq!(root_drops.get(), 0);
        assert_eq!(target_drops.get(), 0);
        drop(root);
        assert_eq!(root_drops.get(), 1);
        assert!(catch_unwind(AssertUnwindSafe(|| drop(lifecycle))).is_ok());
        assert_eq!(target_drops.get(), 0);
    }

    #[test]
    fn root_allocation_contention_returns_the_root_without_owner_or_carrier_residue() {
        let platform = platform_window(23);
        let root_drops = Rc::new(Cell::new(0));
        let target_drops = Rc::new(Cell::new(0));
        let mut lifecycle = ApplicationLifecycle::new(
            Application::new(),
            FakePort {
                target_drops: Some(Rc::clone(&target_drops)),
                panic_if_target_dropped_unreleased: true,
                ..FakePort::default()
            },
        )
        .unwrap();
        let runtime = Rc::clone(lifecycle.app().runtime());
        let allocation_baseline = runtime.lifecycle_entity_allocation_counts_for_test();

        let outcome = runtime.with_entities_borrowed_for_test(|| {
            lifecycle.open_initial_window(
                request(23),
                CountedRoot {
                    drops: Rc::clone(&root_drops),
                },
                |_, _, _, _, _, _| panic!("publication must not run after allocation panic"),
            )
        });

        let root = match outcome {
            LifecycleWindowOpenOutcome::RecoveryRequired {
                window: Some(window),
                value: Some(root),
                error:
                    LifecycleWindowOpenError::RootAllocation(EntityError::Runtime(
                        RuntimeEntryError::RestartPending { .. },
                    )),
            } if window.platform_window() == platform => root,
            _ => panic!("allocation contention must return the unowned root under recovery"),
        };
        let retained = lifecycle.window(platform).unwrap();
        assert!(matches!(
            retained.publication,
            LifecycleWindowPublication::None
        ));
        assert!(retained.root.is_none());
        assert!(retained.root_owner.is_none());
        assert!(!retained.target.released);
        assert_eq!(
            runtime.lifecycle_entity_allocation_counts_for_test(),
            allocation_baseline
        );
        assert_eq!(root_drops.get(), 0);
        assert_eq!(target_drops.get(), 0);
        assert!(lifecycle.app().restart_reason().is_some());
        drop(root);
        assert_eq!(root_drops.get(), 1);
        assert!(catch_unwind(AssertUnwindSafe(|| drop(lifecycle))).is_ok());
        assert_eq!(root_drops.get(), 1);
        assert_eq!(target_drops.get(), 0);
    }

    #[test]
    fn precommit_rejection_returns_root_and_removes_entity_scope_binding_and_target() {
        let platform = platform_window(2);
        let mut lifecycle =
            ApplicationLifecycle::new(Application::new(), FakePort::default()).unwrap();
        let observed = Rc::new(RefCell::new(None));
        let observed_from_publish = Rc::clone(&observed);

        let outcome = lifecycle.open_initial_window(
            request(2),
            String::from("root"),
            move |_, app, _, target, id, entity| {
                assert_eq!(target.platform_window, platform);
                *observed_from_publish.borrow_mut() = Some((
                    id,
                    entity.id(),
                    app.entity_origin(entity.id()).unwrap().owner(),
                ));
                InitialWindowPublication::PrecommitRejected(FakeError::Publish)
            },
        );

        let (window, entity, owner) = observed
            .borrow()
            .expect("publication must observe the candidate");
        match outcome {
            LifecycleWindowOpenOutcome::Rejected { value, error } => {
                assert_eq!(value, "root");
                assert!(matches!(
                    error,
                    LifecycleWindowOpenError::Publication(FakeError::Publish)
                ));
            }
            _ => panic!("clean precommit rejection must return the original root"),
        }
        assert_eq!(lifecycle.port().prepared, 1);
        assert_eq!(lifecycle.port().released, 1);
        assert!(lifecycle.windows.is_empty());
        assert!(matches!(
            lifecycle.app().scope_kind(window.scope()),
            Err(ScopeError::Stale { .. })
        ));
        assert!(matches!(
            lifecycle.app().window_scope_for_platform_window(platform),
            Err(WindowPublicationError::UnboundPlatformWindow { .. })
        ));
        assert!(matches!(
            lifecycle.app().entity_origin(entity),
            Err(EntityError::Stale { .. })
        ));
        assert_eq!(
            lifecycle.app().owner_state(owner),
            Err(crate::owner::OwnerError::Stale { owner })
        );
        assert!(lifecycle.app().restart_reason().is_none());
    }

    #[test]
    fn precommit_target_release_panic_quarantines_an_unknown_outcome_without_retry() {
        let platform = platform_window(10);
        let target_drops = Rc::new(Cell::new(0));
        let mut lifecycle = ApplicationLifecycle::new(
            Application::new(),
            FakePort {
                panic_release_after_side_effect: true,
                target_drops: Some(Rc::clone(&target_drops)),
                panic_if_target_dropped_unreleased: true,
                ..FakePort::default()
            },
        )
        .unwrap();

        let outcome =
            lifecycle.open_initial_window(request(10), String::from("root"), |_, _, _, _, _, _| {
                InitialWindowPublication::PrecommitRejected(FakeError::Publish)
            });
        assert!(matches!(
            outcome,
            LifecycleWindowOpenOutcome::RecoveryRequired {
                window: None,
                value: Some(value),
                error: LifecycleWindowOpenError::TargetReleasePanicked {
                    platform_window: failed,
                },
            } if value == "root" && failed == platform
        ));
        assert!(matches!(
            lifecycle.quarantined_targets.get(&platform),
            Some(QuarantinedWindowTarget::ReleaseOutcomeUnknown(target))
                if target.platform_window == platform && target.released
        ));
        assert!(matches!(
            lifecycle.open_initial_window(request(10), 31_u32, |_, _, _, _, _, _| {
                panic!("a quarantined platform identity must not prepare again")
            }),
            LifecycleWindowOpenOutcome::RecoveryRequired {
                window: None,
                value: Some(31),
                error: LifecycleWindowOpenError::RuntimeRecovery(
                    RuntimeRestartReason::UiPlacementWorkFailed,
                ),
            }
        ));

        lifecycle.port_mut().panic_release_after_side_effect = false;
        assert!(matches!(
            lifecycle.retry_quarantined_target_release(platform),
            LifecycleTargetReleaseOutcome::RecoveryRequired {
                platform_window: failed,
                error: LifecycleTargetReleaseError::ReleasePanicked {
                    platform_window: nested,
                },
            } if failed == platform && nested == platform
        ));
        assert!(lifecycle.quarantined_targets.contains_key(&platform));
        assert_eq!(lifecycle.port().released, 0);
        assert_eq!(lifecycle.port().release_attempts, 1);
        assert!(catch_unwind(AssertUnwindSafe(|| drop(lifecycle))).is_ok());
        assert_eq!(target_drops.get(), 0);
    }

    #[test]
    fn acknowledged_precommit_target_drop_panic_returns_root_with_recovery() {
        let platform = platform_window(16);
        let target_drops = Rc::new(Cell::new(0));
        let mut lifecycle = ApplicationLifecycle::new(
            Application::new(),
            FakePort {
                target_drops: Some(Rc::clone(&target_drops)),
                panic_on_target_drop: true,
                ..FakePort::default()
            },
        )
        .unwrap();

        let outcome =
            lifecycle.open_initial_window(request(16), String::from("root"), |_, _, _, _, _, _| {
                InitialWindowPublication::PrecommitRejected(FakeError::Publish)
            });

        assert!(matches!(
            outcome,
            LifecycleWindowOpenOutcome::RecoveryRequired {
                window: None,
                value: Some(value),
                error: LifecycleWindowOpenError::TargetReleasePanicked {
                    platform_window: failed,
                },
            } if value == "root" && failed == platform
        ));
        assert!(lifecycle.windows.is_empty());
        assert!(lifecycle.quarantined_targets.is_empty());
        assert_eq!(lifecycle.port().release_attempts, 1);
        assert_eq!(lifecycle.port().released, 1);
        assert_eq!(target_drops.get(), 1);
        assert!(lifecycle.app().restart_reason().is_some());
    }

    #[test]
    fn publication_panic_enters_structured_recovery_without_losing_root_or_target() {
        let platform = platform_window(11);
        let mut lifecycle =
            ApplicationLifecycle::new(Application::new(), FakePort::default()).unwrap();

        let outcome =
            lifecycle.open_initial_window(request(11), String::from("root"), |_, _, _, _, _, _| {
                panic!("initial publication failed")
            });

        let window = match outcome {
            LifecycleWindowOpenOutcome::RecoveryRequired {
                window: Some(window),
                value: None,
                error: LifecycleWindowOpenError::PublicationPanicked { window: failed },
            } if failed == window.scope() => window,
            _ => panic!("a publication panic must enter structured lifecycle recovery"),
        };
        let retained = lifecycle
            .window(platform)
            .expect("the failed Window must remain owned for recovery");
        assert_eq!(retained.id, window);
        assert!(matches!(
            retained.publication,
            LifecycleWindowPublication::Unknown
        ));
        assert!(retained.root.is_some());
        assert!(!retained.target.released);
        assert_eq!(lifecycle.port().prepared, 1);
        assert_eq!(lifecycle.port().released, 0);
        assert_eq!(
            lifecycle.app().restart_reason(),
            Some(RuntimeRestartReason::UiPlacementWorkFailed)
        );
    }

    #[test]
    fn precommit_head_query_panic_keeps_root_target_and_unknown_publication_for_recovery() {
        let platform = platform_window(26);
        let mut lifecycle =
            ApplicationLifecycle::new(Application::new(), FakePort::default()).unwrap();

        let outcome = lifecycle.open_initial_window(request(26), 61_u32, |_, app, _, _, _, _| {
            app.panic_next_window_publication_head_query_for_test();
            InitialWindowPublication::PrecommitRejected(FakeError::Publish)
        });

        let window = match outcome {
            LifecycleWindowOpenOutcome::RecoveryRequired {
                window: Some(window),
                value: None,
                error: LifecycleWindowOpenError::RuntimeRecovery(_),
            } if window.platform_window() == platform => window,
            _ => panic!("head query panic must enter exact Window recovery"),
        };
        let retained = lifecycle.window(platform).unwrap();
        assert_eq!(retained.id, window);
        assert!(matches!(
            retained.publication,
            LifecycleWindowPublication::Unknown
        ));
        assert!(retained.root.is_some());
        assert!(retained.root_owner.is_some());
        assert!(!retained.target.released);
        assert!(lifecycle.app().restart_reason().is_some());
    }

    #[test]
    fn escaped_root_entity_turns_precommit_rejection_into_recovery() {
        let platform = platform_window(3);
        let retained = Rc::new(RefCell::new(None));
        let retained_from_publish = Rc::clone(&retained);
        let mut lifecycle =
            ApplicationLifecycle::new(Application::new(), FakePort::default()).unwrap();

        let outcome =
            lifecycle.open_initial_window(request(3), 7_u32, move |_, _, _, _, _, entity| {
                *retained_from_publish.borrow_mut() = Some(entity);
                InitialWindowPublication::PrecommitRejected(FakeError::Publish)
            });

        assert!(matches!(
            outcome,
            LifecycleWindowOpenOutcome::RecoveryRequired {
                window: Some(_),
                value: None,
                error: LifecycleWindowOpenError::RootReclaim {
                    error: LifecycleRootReclaimError::LeaseNotUnique,
                    publication: FakeError::Publish,
                },
            }
        ));
        assert!(lifecycle.window(platform).is_some());
        assert!(matches!(
            lifecycle.window(platform).unwrap().publication,
            LifecycleWindowPublication::None
        ));
        assert!(lifecycle.app().restart_reason().is_some());
        drop(retained.borrow_mut().take());
    }

    #[test]
    fn escaped_weak_root_entity_turns_precommit_rejection_into_recovery() {
        let platform = platform_window(31);
        let retained = Rc::new(RefCell::new(None));
        let retained_from_publish = Rc::clone(&retained);
        let mut lifecycle =
            ApplicationLifecycle::new(Application::new(), FakePort::default()).unwrap();

        let outcome =
            lifecycle.open_initial_window(request(31), 11_u32, move |_, _, _, _, _, entity| {
                *retained_from_publish.borrow_mut() = Some(entity.downgrade());
                InitialWindowPublication::PrecommitRejected(FakeError::Publish)
            });

        assert!(matches!(
            outcome,
            LifecycleWindowOpenOutcome::RecoveryRequired {
                window: Some(window),
                value: None,
                error: LifecycleWindowOpenError::RootReclaim {
                    error: LifecycleRootReclaimError::LeaseNotUnique,
                    publication: FakeError::Publish,
                },
            } if window.platform_window() == platform
        ));
        assert!(lifecycle.window(platform).is_some());
        assert!(
            retained
                .borrow()
                .as_ref()
                .is_some_and(|weak| weak.upgrade().is_some())
        );
        drop(retained.borrow_mut().take());
    }

    #[test]
    fn committed_first_publication_keeps_target_scope_and_root_under_one_lifecycle() {
        let platform = platform_window(4);
        let mut lifecycle =
            ApplicationLifecycle::new(Application::new(), FakePort::default()).unwrap();

        let outcome =
            lifecycle.open_initial_window(request(4), 9_u32, |_, app, authority, _, id, entity| {
                commit_initial_root(app, authority, id, entity)
            });

        let window = match outcome {
            LifecycleWindowOpenOutcome::Committed { window } => window,
            _ => panic!("a committed head must enter lifecycle ownership"),
        };
        let record = lifecycle.window(platform).unwrap();
        assert_eq!(record.id, window);
        assert_eq!(record.target.platform_window, platform);
        assert!(!record.target.released);
        assert!(matches!(
            record.publication,
            LifecycleWindowPublication::Known(_)
        ));
        assert!(record.root.is_some());
        assert_eq!(
            lifecycle
                .app()
                .window_publication_head(window.scope())
                .unwrap(),
            match record.publication {
                LifecycleWindowPublication::Known(publication) => Some(publication),
                LifecycleWindowPublication::None | LifecycleWindowPublication::Unknown => None,
            }
        );
        assert_eq!(lifecycle.port().released, 0);
        assert!(lifecycle.app().restart_reason().is_none());
    }

    #[test]
    fn initial_root_proof_is_unique_when_the_same_entity_has_another_placement() {
        let platform = platform_window(27);
        let mut lifecycle =
            ApplicationLifecycle::new(Application::new(), FakePort::default()).unwrap();

        let outcome = lifecycle.open_initial_window(
            request(27),
            67_u32,
            |_, app, authority, _, id, entity| {
                let draft = app.begin_window_publication(authority, id.scope()).unwrap();
                let publication = draft.id();
                let (root_proof, root_attempt) = app
                    .begin_initial_window_root_render(&draft, &entity)
                    .unwrap();
                let root_placement = root_proof.placement_id();
                assert!(matches!(
                    app.begin_initial_window_root_render(&draft, &entity),
                    Err(WindowPublicationError::InitialRootAlreadyDesignated {
                        publication: duplicate,
                    }) if duplicate == publication
                ));
                let nested_placement = app.create_view_placement(&draft, entity.id()).unwrap();
                let nested_attempt = app
                    .begin_view_render(&draft, nested_placement)
                    .unwrap()
                    .seal();
                let activation = unsafe {
                    app.prepare_window_publication(
                        authority,
                        draft,
                        vec![root_attempt.seal(), nested_attempt],
                    )
                    .unwrap()
                    .publish_code_free_for_test()
                };
                let (receipt, activation) = activation
                    .complete_initial_root(&entity, root_proof)
                    .unwrap();
                assert_eq!(receipt.root_placement(), root_placement);
                assert_ne!(receipt.root_placement(), nested_placement);
                assert_eq!(activation, WindowSubscriptionActivationOutcome::Activated);
                InitialWindowPublication::Committed { receipt }
            },
        );

        assert!(matches!(
            outcome,
            LifecycleWindowOpenOutcome::Committed { window }
                if window.platform_window() == platform
        ));
        assert!(lifecycle.app().restart_reason().is_none());
    }

    #[test]
    fn initial_root_receipt_is_rejected_after_the_callback_replaces_its_head() {
        let platform = platform_window(12);
        let mut lifecycle =
            ApplicationLifecycle::new(Application::new(), FakePort::default()).unwrap();

        let outcome = lifecycle.open_initial_window(
            request(12),
            37_u32,
            |_, app, authority, _, id, entity| {
                let first = app.begin_window_publication(authority, id.scope()).unwrap();
                let (root_placement, attempt) = app
                    .begin_initial_window_root_render(&first, &entity)
                    .unwrap();
                let placement = root_placement.placement_id();
                let attempt = attempt.seal();
                let activation = unsafe {
                    app.prepare_window_publication(authority, first, vec![attempt])
                        .unwrap()
                        .publish_code_free_for_test()
                };
                let (receipt, outcome) = activation
                    .complete_initial_root(&entity, root_placement)
                    .unwrap();
                assert_eq!(outcome, WindowSubscriptionActivationOutcome::Activated);

                let replacement = app.begin_window_publication(authority, id.scope()).unwrap();
                let replacement_attempt = app
                    .begin_view_render(&replacement, placement)
                    .unwrap()
                    .seal();
                let replacement_activation = unsafe {
                    app.prepare_window_publication(
                        authority,
                        replacement,
                        vec![replacement_attempt],
                    )
                    .unwrap()
                    .publish_code_free_for_test()
                };
                assert_eq!(
                    replacement_activation.complete(),
                    WindowSubscriptionActivationOutcome::Activated
                );
                InitialWindowPublication::Committed { receipt }
            },
        );

        match outcome {
            LifecycleWindowOpenOutcome::RecoveryRequired {
                window: Some(window),
                value: None,
                error:
                    LifecycleWindowOpenError::Window(WindowPublicationError::StalePublication {
                        ..
                    }),
            } => assert_eq!(window.platform_window(), platform),
            _ => panic!("a stale initial-root receipt must not authenticate a replacement head"),
        }
        assert!(lifecycle.window(platform).is_some());
        assert!(matches!(
            lifecycle.window(platform).unwrap().publication,
            LifecycleWindowPublication::Unknown
        ));
        assert!(lifecycle.app().restart_reason().is_some());
    }

    #[test]
    fn initial_root_receipt_rejects_a_sibling_entity_placement() {
        let platform = platform_window(17);
        let mut lifecycle =
            ApplicationLifecycle::new(Application::new(), FakePort::default()).unwrap();

        let outcome =
            lifecycle.open_initial_window(request(17), 47_u32, |_, app, authority, _, id, root| {
                let sibling = app.new_entity(53_u32).unwrap();
                let draft = app.begin_window_publication(authority, id.scope()).unwrap();
                let (sibling_root_placement, attempt) = app
                    .begin_initial_window_root_render(&draft, &sibling)
                    .unwrap();
                let attempt = attempt.seal();
                let activation = unsafe {
                    app.prepare_window_publication(authority, draft, vec![attempt])
                        .unwrap()
                        .publish_code_free_for_test()
                };
                match activation.complete_initial_root(&root, sibling_root_placement) {
                    Err(WindowPublicationError::InitialRootCommitReceiptMismatch {
                        window,
                        entity,
                        ..
                    }) => {
                        assert_eq!(window, id.scope());
                        assert_eq!(entity, root.id());
                    }
                    _ => panic!("a sibling placement must not authenticate the initial root"),
                }
                InitialWindowPublication::RecoveryRequired {
                    receipt: None,
                    error: FakeError::Publish,
                }
            });

        assert!(matches!(
            outcome,
            LifecycleWindowOpenOutcome::RecoveryRequired {
                window: Some(window),
                value: None,
                error: LifecycleWindowOpenError::Publication(FakeError::Publish),
            } if window.platform_window() == platform
        ));
        assert!(lifecycle.window(platform).is_some());
        assert!(matches!(
            lifecycle.window(platform).unwrap().publication,
            LifecycleWindowPublication::Unknown
        ));
        assert!(lifecycle.app().restart_reason().is_some());
    }

    #[test]
    fn dropping_an_unaccepted_initial_root_receipt_fails_closed_during_gate_contention() {
        let platform = platform_window(18);
        let mut lifecycle =
            ApplicationLifecycle::new(Application::new(), FakePort::default()).unwrap();

        let outcome = lifecycle.open_initial_window(
            request(18),
            59_u32,
            |_, app, authority, _, id, entity| {
                let InitialWindowPublication::Committed { receipt } =
                    commit_initial_root(app, authority, id, entity)
                else {
                    unreachable!("the helper always commits an initial root")
                };
                assert!(app.restart_reason().is_none());
                let runtime = Rc::clone(app.runtime());
                runtime.with_runtime_gate_borrowed_for_test(|| drop(receipt));
                assert_eq!(
                    app.restart_reason(),
                    Some(RuntimeRestartReason::UiPlacementWorkFailed)
                );
                InitialWindowPublication::RecoveryRequired {
                    receipt: None,
                    error: FakeError::Publish,
                }
            },
        );

        assert!(matches!(
            outcome,
            LifecycleWindowOpenOutcome::RecoveryRequired {
                window: Some(window),
                value: None,
                error: LifecycleWindowOpenError::Publication(FakeError::Publish),
            } if window.platform_window() == platform
        ));
        assert!(lifecycle.window(platform).is_some());
        assert!(matches!(
            lifecycle.window(platform).unwrap().publication,
            LifecycleWindowPublication::Unknown
        ));
    }

    #[test]
    fn committed_root_strong_or_weak_lease_escape_enters_recovery() {
        let strong_platform = platform_window(13);
        let strong = Rc::new(RefCell::new(None));
        let strong_from_publish = Rc::clone(&strong);
        let mut strong_lifecycle =
            ApplicationLifecycle::new(Application::new(), FakePort::default()).unwrap();
        let strong_outcome = strong_lifecycle.open_initial_window(
            request(13),
            41_u32,
            move |_, app, authority, _, id, entity| {
                *strong_from_publish.borrow_mut() = Some(entity.clone());
                commit_initial_root(app, authority, id, entity)
            },
        );
        assert!(matches!(
            strong_outcome,
            LifecycleWindowOpenOutcome::RecoveryRequired {
                window: Some(_),
                value: None,
                error: LifecycleWindowOpenError::Window(
                    WindowPublicationError::InitialRootLeaseEscaped { .. },
                ),
            }
        ));
        assert!(strong_lifecycle.window(strong_platform).is_some());
        drop(strong.borrow_mut().take());

        let weak_platform = platform_window(14);
        let weak = Rc::new(RefCell::new(None));
        let weak_from_publish = Rc::clone(&weak);
        let mut weak_lifecycle =
            ApplicationLifecycle::new(Application::new(), FakePort::default()).unwrap();
        let weak_outcome = weak_lifecycle.open_initial_window(
            request(14),
            43_u32,
            move |_, app, authority, _, id, entity| {
                *weak_from_publish.borrow_mut() = Some(entity.downgrade());
                commit_initial_root(app, authority, id, entity)
            },
        );
        assert!(matches!(
            weak_outcome,
            LifecycleWindowOpenOutcome::RecoveryRequired {
                window: Some(_),
                value: None,
                error: LifecycleWindowOpenError::Window(
                    WindowPublicationError::InitialRootLeaseEscaped { .. },
                ),
            }
        ));
        assert!(weak_lifecycle.window(weak_platform).is_some());
        assert!(
            weak.borrow()
                .as_ref()
                .and_then(crate::entity::WeakEntity::upgrade)
                .is_some()
        );
        drop(weak.borrow_mut().take());
    }

    #[test]
    fn pending_close_retains_the_exact_window_until_runtime_retirement_and_target_release() {
        let platform = platform_window(5);
        let mut lifecycle =
            ApplicationLifecycle::new(Application::new(), FakePort::default()).unwrap();
        let opened = lifecycle.open_initial_window(
            request(5),
            11_u32,
            |_, app, authority, _, id, entity| commit_initial_root(app, authority, id, entity),
        );
        let window = match opened {
            LifecycleWindowOpenOutcome::Committed { window } => window,
            _ => panic!("the fake Window must commit before close"),
        };
        let root = lifecycle
            .window(platform)
            .and_then(|record| record.root.as_ref())
            .map(Entity::id)
            .unwrap();
        let publication = lifecycle.window(platform).unwrap().publication;

        lifecycle.port_mut().retirement_pending_polls = 1;
        assert!(matches!(
            lifecycle.close_window(window),
            LifecycleWindowCloseOutcome::Pending { window: pending } if pending == window
        ));
        let retained = lifecycle.window(platform).unwrap();
        assert_eq!(retained.id, window);
        assert_eq!(retained.publication, publication);
        assert!(retained.root.is_some());
        assert!(!retained.target.released);
        assert_eq!(lifecycle.port().released, 0);
        assert_eq!(lifecycle.port().retirement_begun, 1);
        assert_eq!(lifecycle.port().retirement_polls, 1);

        assert!(matches!(
            lifecycle.close_window(window),
            LifecycleWindowCloseOutcome::Rejected {
                window: rejected,
                error: LifecycleWindowCloseError::Protocol(
                    LifecycleProtocolError::WindowCloseAlreadyStarted { window: scope },
                ),
            } if rejected == window && scope == window.scope()
        ));
        assert_eq!(lifecycle.port().retirement_begun, 1);
        assert_eq!(lifecycle.port().retirement_polls, 1);

        assert!(matches!(
            lifecycle.poll_window_close(window),
            LifecycleWindowCloseOutcome::Closed { window: closed } if closed == window
        ));
        assert_eq!(lifecycle.port().retirement_begun, 1);
        assert_eq!(lifecycle.port().retirement_polls, 2);
        assert!(lifecycle.window(platform).is_none());
        assert_eq!(lifecycle.port().released, 1);
        assert!(matches!(
            lifecycle.app().scope_kind(window.scope()),
            Err(ScopeError::Stale { .. })
        ));
        assert!(matches!(
            lifecycle.app().entity_origin(root),
            Err(EntityError::Stale { .. })
        ));
        assert!(matches!(
            lifecycle.app().window_scope_for_platform_window(platform),
            Err(WindowPublicationError::UnboundPlatformWindow { .. })
        ));
        assert!(lifecycle.app().restart_reason().is_none());
    }

    #[test]
    fn close_waits_for_root_async_owner_quiescence_before_releasing_target() {
        struct RootWithTask {
            task: Option<Task>,
        }

        let platform = platform_window(32);
        let spawner = RetainedSpawner::default();
        let app = Application::new_with_execution_ports(
            Arc::new(LifecycleTestDispatcher),
            Arc::new(spawner.clone()),
        );
        let mut lifecycle = ApplicationLifecycle::new(app, FakePort::default()).unwrap();
        let opened = lifecycle.open_initial_window(
            request(32),
            RootWithTask { task: None },
            |_, app, authority, _, id, entity| {
                entity
                    .update(app, |state, cx| {
                        state.task = Some(
                            cx.task(
                                "lifecycle root pending task",
                                std::future::pending::<()>(),
                                |state, (), _| state.task = None,
                            )
                            .unwrap(),
                        );
                    })
                    .unwrap();
                commit_initial_root(app, authority, id, entity)
            },
        );
        let window = match opened {
            LifecycleWindowOpenOutcome::Committed { window } => window,
            _ => panic!("the pending-task Window must commit before close"),
        };

        assert!(matches!(
            lifecycle.close_window(window),
            LifecycleWindowCloseOutcome::Pending { window: pending } if pending == window
        ));
        let retained = lifecycle.window(platform).unwrap();
        assert!(retained.runtime_retired);
        assert!(retained.root.is_none());
        assert!(retained.root_owner.is_some());
        assert_eq!(lifecycle.port().release_attempts, 0);

        spawner.drop_all();
        assert!(matches!(
            lifecycle.poll_window_close(window),
            LifecycleWindowCloseOutcome::Closed { window: closed } if closed == window
        ));
        assert!(lifecycle.window(platform).is_none());
        assert_eq!(lifecycle.port().release_attempts, 1);
        assert_eq!(lifecycle.port().released, 1);
    }

    #[test]
    fn false_retirement_acknowledgement_keeps_root_and_target_for_recovery() {
        let platform = platform_window(6);
        let mut lifecycle =
            ApplicationLifecycle::new(Application::new(), FakePort::default()).unwrap();
        let opened = lifecycle.open_initial_window(
            request(6),
            13_u32,
            |_, app, authority, _, id, entity| commit_initial_root(app, authority, id, entity),
        );
        let window = match opened {
            LifecycleWindowOpenOutcome::Committed { window } => window,
            _ => panic!("the fake Window must commit before close"),
        };
        let root = lifecycle
            .window(platform)
            .and_then(|record| record.root.as_ref())
            .map(Entity::id)
            .unwrap();

        lifecycle.port_mut().skip_runtime_retirement = true;
        match lifecycle.close_window(window) {
            LifecycleWindowCloseOutcome::RecoveryRequired {
                window: failed,
                closed: false,
                error,
            } => {
                assert_eq!(failed, window);
                assert!(matches!(
                    error.as_ref(),
                    LifecycleWindowCloseError::Window(
                        WindowPublicationError::UiWindowRetirementFailed { window: failed_scope }
                    ) if *failed_scope == window.scope()
                ));
            }
            _ => panic!("a false retirement acknowledgement must enter recovery"),
        }
        let retained = lifecycle.window(platform).unwrap();
        assert!(retained.root.is_some());
        assert!(!retained.target.released);
        assert!(lifecycle.app().entity_origin(root).is_ok());
        assert_eq!(lifecycle.port().released, 0);
        assert!(lifecycle.app().restart_reason().is_some());
    }

    #[test]
    fn target_release_failure_retains_only_the_retired_target_for_exact_retry() {
        let platform = platform_window(7);
        let mut lifecycle =
            ApplicationLifecycle::new(Application::new(), FakePort::default()).unwrap();
        let opened = lifecycle.open_initial_window(
            request(7),
            17_u32,
            |_, app, authority, _, id, entity| commit_initial_root(app, authority, id, entity),
        );
        let window = match opened {
            LifecycleWindowOpenOutcome::Committed { window } => window,
            _ => panic!("the fake Window must commit before close"),
        };
        lifecycle.port_mut().fail_release = true;

        match lifecycle.close_window(window) {
            LifecycleWindowCloseOutcome::RecoveryRequired {
                window: failed,
                closed: false,
                error,
            } => {
                assert_eq!(failed, window);
                assert!(matches!(
                    error.as_ref(),
                    LifecycleWindowCloseError::TargetRelease(FakeError::Release)
                ));
            }
            _ => panic!("target release failure must retain the exact retired target"),
        }
        let retained = lifecycle.window(platform).unwrap();
        assert!(retained.runtime_retired);
        assert!(matches!(
            retained.publication,
            LifecycleWindowPublication::None
        ));
        assert!(retained.root.is_none());
        assert!(!retained.target.released);

        lifecycle.port_mut().fail_release = false;
        match lifecycle.poll_window_close(window) {
            LifecycleWindowCloseOutcome::RecoveryRequired {
                window: closed,
                closed: true,
                error,
            } => {
                assert_eq!(closed, window);
                assert!(matches!(
                    error.as_ref(),
                    LifecycleWindowCloseError::TargetRelease(FakeError::Release)
                ));
            }
            _ => panic!("a successful retry must preserve the first target release fault"),
        }
        assert!(lifecycle.window(platform).is_none());
        assert_eq!(lifecycle.port().released, 1);
    }

    #[test]
    fn root_destructor_panic_retains_target_until_owner_recovery_is_resolved() {
        let platform = platform_window(8);
        let drops = Rc::new(Cell::new(0));
        let mut lifecycle =
            ApplicationLifecycle::new(Application::new(), FakePort::default()).unwrap();
        let opened = lifecycle.open_initial_window(
            request(8),
            PanicRoot {
                drops: Rc::clone(&drops),
            },
            |_, app, authority, _, id, entity| commit_initial_root(app, authority, id, entity),
        );
        let window = match opened {
            LifecycleWindowOpenOutcome::Committed { window } => window,
            _ => panic!("the fake Window must commit before close"),
        };

        match lifecycle.close_window(window) {
            LifecycleWindowCloseOutcome::RecoveryRequired {
                window: closed,
                closed: false,
                error,
            } => {
                assert_eq!(closed, window);
                assert!(matches!(
                    error.as_ref(),
                    LifecycleWindowCloseError::RootReleasePanicked { window: scope }
                        if *scope == window.scope()
                ));
            }
            _ => panic!("root destructor panic must retain lifecycle ownership for recovery"),
        }
        assert_eq!(drops.get(), 1);
        assert!(lifecycle.window(platform).is_some());
        assert_eq!(lifecycle.port().released, 0);
        assert!(lifecycle.app().restart_reason().is_some());
    }

    #[test]
    fn root_destructor_panic_remains_the_first_fault_across_target_release_retry() {
        let platform = platform_window(15);
        let drops = Rc::new(Cell::new(0));
        let mut lifecycle = ApplicationLifecycle::new(
            Application::new(),
            FakePort {
                fail_release: true,
                ..FakePort::default()
            },
        )
        .unwrap();
        let opened = lifecycle.open_initial_window(
            request(15),
            PanicRoot {
                drops: Rc::clone(&drops),
            },
            |_, app, authority, _, id, entity| commit_initial_root(app, authority, id, entity),
        );
        let window = match opened {
            LifecycleWindowOpenOutcome::Committed { window } => window,
            _ => panic!("the fake Window must commit before close"),
        };

        match lifecycle.close_window(window) {
            LifecycleWindowCloseOutcome::RecoveryRequired {
                window: failed,
                closed: false,
                error,
            } => {
                assert_eq!(failed, window);
                assert!(matches!(
                    error.as_ref(),
                    LifecycleWindowCloseError::RootReleasePanicked { window: scope }
                        if *scope == window.scope()
                ));
            }
            _ => panic!("root panic must win over the first target release error"),
        }
        assert_eq!(drops.get(), 1);
        assert_eq!(lifecycle.port().release_attempts, 0);

        lifecycle.port_mut().fail_release = false;
        match lifecycle.poll_window_close(window) {
            LifecycleWindowCloseOutcome::RecoveryRequired {
                window: closed,
                closed: false,
                error,
            } => {
                assert_eq!(closed, window);
                assert!(matches!(
                    error.as_ref(),
                    LifecycleWindowCloseError::RootReleasePanicked { window: scope }
                        if *scope == window.scope()
                ));
            }
            _ => panic!("owner recovery must preserve the root destructor first fault"),
        }
        assert_eq!(lifecycle.port().release_attempts, 0);
        assert_eq!(lifecycle.port().released, 0);
        assert!(lifecycle.window(platform).is_some());
    }

    #[test]
    fn committed_target_release_panic_is_never_retried_or_dropped() {
        let platform = platform_window(19);
        let target_drops = Rc::new(Cell::new(0));
        let mut lifecycle = ApplicationLifecycle::new(
            Application::new(),
            FakePort {
                panic_release_after_side_effect: true,
                target_drops: Some(Rc::clone(&target_drops)),
                panic_if_target_dropped_unreleased: true,
                ..FakePort::default()
            },
        )
        .unwrap();
        let opened = lifecycle.open_initial_window(
            request(19),
            61_u32,
            |_, app, authority, _, id, entity| commit_initial_root(app, authority, id, entity),
        );
        let window = match opened {
            LifecycleWindowOpenOutcome::Committed { window } => window,
            _ => panic!("the fake Window must commit before close"),
        };

        match lifecycle.close_window(window) {
            LifecycleWindowCloseOutcome::RecoveryRequired {
                window: failed,
                closed: false,
                error,
            } => {
                assert_eq!(failed, window);
                assert!(matches!(
                    error.as_ref(),
                    LifecycleWindowCloseError::TargetReleasePanicked { window: scope }
                        if *scope == window.scope()
                ));
            }
            _ => panic!("an unknown target release outcome must remain under recovery authority"),
        }
        let retained = lifecycle.window(platform).unwrap();
        assert!(retained.runtime_retired);
        assert!(retained.root.is_none());
        assert!(retained.target.released);
        assert!(retained.target_release_unknown);
        assert_eq!(lifecycle.port().release_attempts, 1);

        assert!(matches!(
            lifecycle.poll_window_close(window),
            LifecycleWindowCloseOutcome::RecoveryRequired {
                window: failed,
                closed: false,
                ..
            } if failed == window
        ));
        assert_eq!(lifecycle.port().release_attempts, 1);
        assert!(catch_unwind(AssertUnwindSafe(|| drop(lifecycle))).is_ok());
        assert_eq!(target_drops.get(), 0);
    }
}
