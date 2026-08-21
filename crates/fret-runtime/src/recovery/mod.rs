//! Runtime-owned supervised recovery coordination.
//!
//! This module deliberately contains no patch, artifact, or reconstruction authority.  It only
//! records a code-free recovery request, closes ordinary admission at the request boundary, waits
//! for one exact live-code safe point, and carries a bounded checkpoint into the lifecycle's
//! existing final-exit protocol.

use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;

use crate::extension::ExtensionId;
use crate::owner::{OwnerId, RuntimeId};
use crate::resource::{ResourceSnapshot, ResourceSnapshotScope, ScopeId, ScopeKey, ScopeKind};
use crate::restart::RuntimeRestartReason;
use crate::window_publication::WindowPublicationId;
use fret_core::AppWindowId;
use fret_core::time::{Duration, Instant};

const DEFAULT_RECOVERY_SAFE_POINT_TIMEOUT: Duration = Duration::from_secs(1);

/// The host-facing recovery action selected after the runtime has reached a safe point.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecoveryMode {
    /// Ask a native host to restart the supervised runtime process/session.
    NativeRestart,
    /// Ask a web host to perform a full document/runtime reload.
    WebReload,
}

/// Correlates one recovery request across admission, checkpoint, and final-exit polling.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RecoverySessionId {
    runtime: RuntimeId,
    sequence: u64,
}

impl RecoverySessionId {
    const fn new(runtime: RuntimeId, sequence: u64) -> Self {
        Self { runtime, sequence }
    }

    #[doc(hidden)]
    pub const fn sequence(self) -> u64 {
        self.sequence
    }
}

/// The code-free target associated with the first recovery request.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RecoveryTarget {
    Runtime,
    Window {
        scope: ScopeId,
        publication: Option<WindowPublicationId>,
    },
    Extension {
        extension: ExtensionId,
    },
    Owner {
        owner: OwnerId,
    },
}

#[derive(Debug, Clone)]
pub(crate) struct RecoveryRequest {
    pub(crate) session: RecoverySessionId,
    pub(crate) mode: RecoveryMode,
    pub(crate) target: RecoveryTarget,
    pub(crate) reason: RuntimeRestartReason,
    pub(crate) safe_point_deadline: Instant,
}

/// Immutable view of the request retained by the coordinator.
#[doc(hidden)]
#[derive(Debug, Clone)]
pub struct RecoveryRequestSnapshot {
    session: RecoverySessionId,
    mode: RecoveryMode,
    target: RecoveryTarget,
    reason: RuntimeRestartReason,
    safe_point_deadline: Instant,
}

impl RecoveryRequestSnapshot {
    #[doc(hidden)]
    pub const fn session(&self) -> RecoverySessionId {
        self.session
    }

    #[doc(hidden)]
    pub const fn mode(&self) -> RecoveryMode {
        self.mode
    }

    #[doc(hidden)]
    pub const fn target(&self) -> RecoveryTarget {
        self.target
    }

    #[doc(hidden)]
    pub fn reason(&self) -> &RuntimeRestartReason {
        &self.reason
    }

    #[doc(hidden)]
    pub const fn safe_point_deadline(&self) -> Instant {
        self.safe_point_deadline
    }
}

impl From<&RecoveryRequest> for RecoveryRequestSnapshot {
    fn from(request: &RecoveryRequest) -> Self {
        Self {
            session: request.session,
            mode: request.mode,
            target: request.target,
            reason: request.reason.clone(),
            safe_point_deadline: request.safe_point_deadline,
        }
    }
}

/// Runtime work that must be bounded before a live-code safe point can be claimed.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RecoveryActivityKind {
    Dispatch,
    InboxDrain,
    Render,
    Paint,
    Present,
}

impl RecoveryActivityKind {
    const fn index(self) -> usize {
        match self {
            Self::Dispatch => 0,
            Self::InboxDrain => 1,
            Self::Render => 2,
            Self::Paint => 3,
            Self::Present => 4,
        }
    }

    const fn is_admission_activity(self) -> bool {
        !matches!(self, Self::InboxDrain)
    }
}

#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecoveryActivityError {
    AdmissionClosed,
    SafePointClaimed,
}

#[derive(Default)]
struct ActivityState {
    counts: Cell<[usize; 5]>,
}

impl ActivityState {
    fn begin(&self, kind: RecoveryActivityKind) {
        let mut counts = self.counts.get();
        let index = kind.index();
        counts[index] = counts[index]
            .checked_add(1)
            .expect("recovery activity count overflow requires process restart");
        self.counts.set(counts);
    }

    fn end(&self, kind: RecoveryActivityKind) {
        let mut counts = self.counts.get();
        let index = kind.index();
        counts[index] = counts[index]
            .checked_sub(1)
            .expect("recovery activity ended without a matching begin");
        self.counts.set(counts);
    }

    fn counts(&self) -> [usize; 5] {
        self.counts.get()
    }
}

/// A borrowed activity interval.  Dropping it only decrements a counter; it never reopens
/// ordinary admission after a request or safe-point claim.
#[doc(hidden)]
pub struct RecoveryActivityGuard {
    state: Rc<ActivityState>,
    kind: RecoveryActivityKind,
}

impl Drop for RecoveryActivityGuard {
    fn drop(&mut self) {
        self.state.end(self.kind);
    }
}

/// Runtime observations external to the coordinator itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RecoverySafePointObservation {
    pub(crate) ordinary_admission_closed: bool,
    pub(crate) active_execution: usize,
    pub(crate) frame_local: usize,
    pub(crate) entity_transactions: usize,
    pub(crate) resource_transactions: usize,
    pub(crate) window_publication_candidates: usize,
    pub(crate) owner_reap_deferrals: usize,
    pub(crate) pending_owner_reaps: usize,
    pub(crate) owner_reap_active: bool,
    pub(crate) runtime_state_contended: bool,
}

/// A named blocker retained while the host waits for the exact safe point.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecoverySafePointBlocker {
    OrdinaryAdmissionOpen,
    Activity {
        kind: RecoveryActivityKind,
        count: usize,
    },
    ActiveExecution {
        count: usize,
    },
    FrameLocal {
        count: usize,
    },
    EntityTransaction {
        count: usize,
    },
    ResourceTransaction {
        count: usize,
    },
    WindowPublicationCandidate {
        count: usize,
    },
    OwnerReapDeferral {
        count: usize,
    },
    OwnerReapPending {
        count: usize,
    },
    OwnerReapActive,
    RuntimeStateContended,
}

/// The result of asking the coordinator whether the live-code safe point is claimable.
#[doc(hidden)]
pub enum RecoverySafePointPoll {
    NotRequested,
    Pending {
        session: RecoverySessionId,
        blockers: Vec<RecoverySafePointBlocker>,
    },
    Ready(LiveCodeSafePoint),
    TimedOut {
        session: RecoverySessionId,
        blockers: Vec<RecoverySafePointBlocker>,
    },
    AlreadyClaimed {
        session: RecoverySessionId,
    },
}

impl std::fmt::Debug for RecoverySafePointPoll {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotRequested => formatter.write_str("NotRequested"),
            Self::Pending { session, blockers } => formatter
                .debug_struct("Pending")
                .field("session", session)
                .field("blockers", blockers)
                .finish(),
            Self::Ready(token) => formatter.debug_tuple("Ready").field(token).finish(),
            Self::TimedOut { session, blockers } => formatter
                .debug_struct("TimedOut")
                .field("session", session)
                .field("blockers", blockers)
                .finish(),
            Self::AlreadyClaimed { session } => formatter
                .debug_struct("AlreadyClaimed")
                .field("session", session)
                .finish(),
        }
    }
}

/// Move-only proof that ordinary live-code activity has reached one exact safe point.
#[doc(hidden)]
#[derive(Debug)]
pub struct LiveCodeSafePoint {
    session: RecoverySessionId,
    ordinal: u64,
}

impl LiveCodeSafePoint {
    #[doc(hidden)]
    pub const fn session(&self) -> RecoverySessionId {
        self.session
    }

    #[doc(hidden)]
    pub const fn ordinal(&self) -> u64 {
        self.ordinal
    }
}

/// Runtime-owned recovery coordinator.  It is intentionally small: lifecycle teardown remains
/// the sole owner of Window/UI/Extension retirement.
pub(crate) struct RecoveryCoordinator {
    runtime: RuntimeId,
    next_session: Cell<u64>,
    next_safe_point: Cell<u64>,
    request: OnceCell<RecoveryRequest>,
    claimed_safe_point: Cell<Option<u64>>,
    safe_point_timeout: Cell<Duration>,
    activities: Rc<ActivityState>,
    checkpoint_snapshots: RefCell<Vec<ResourceSnapshot>>,
}

impl RecoveryCoordinator {
    pub(crate) fn new(runtime: RuntimeId) -> Self {
        Self {
            runtime,
            next_session: Cell::new(1),
            next_safe_point: Cell::new(1),
            request: OnceCell::new(),
            claimed_safe_point: Cell::new(None),
            safe_point_timeout: Cell::new(DEFAULT_RECOVERY_SAFE_POINT_TIMEOUT),
            activities: Rc::new(ActivityState::default()),
            checkpoint_snapshots: RefCell::new(Vec::new()),
        }
    }

    pub(crate) fn request(
        &self,
        mode: RecoveryMode,
        target: RecoveryTarget,
        reason: RuntimeRestartReason,
    ) -> RecoverySessionId {
        if let Some(request) = self.request.get() {
            return request.session;
        }

        let session = RecoverySessionId::new(self.runtime, self.next_session.get());
        self.next_session.set(
            self.next_session
                .get()
                .checked_add(1)
                .expect("recovery session identity overflow requires process restart"),
        );
        let now = Instant::now();
        let safe_point_deadline = now
            .checked_add(self.safe_point_timeout.get())
            .unwrap_or(now);
        let request = RecoveryRequest {
            session,
            mode,
            target,
            reason,
            safe_point_deadline,
        };
        let _ = self.request.set(request);
        self.request
            .get()
            .expect("the first recovery request must be retained")
            .session
    }

    pub(crate) fn request_snapshot(&self) -> Option<RecoveryRequestSnapshot> {
        self.request.get().map(RecoveryRequestSnapshot::from)
    }

    #[cfg(test)]
    pub(crate) fn set_safe_point_timeout_for_test(&self, timeout: Duration) {
        assert!(self.request.get().is_none());
        self.safe_point_timeout.set(timeout);
    }

    pub(crate) fn stage_resource_snapshot(
        &self,
        snapshot: ResourceSnapshot,
    ) -> Result<(), Box<ResourceSnapshot>> {
        if self.request.get().is_some() || self.claimed_safe_point.get().is_some() {
            return Err(Box::new(snapshot));
        }
        let Ok(mut snapshots) = self.checkpoint_snapshots.try_borrow_mut() else {
            return Err(Box::new(snapshot));
        };
        let same_coordinate = |candidate: &ResourceSnapshot| {
            candidate.resource_id() == snapshot.resource_id()
                && candidate.provider_authority() == snapshot.provider_authority()
                && candidate.scope() == snapshot.scope()
        };
        if let Some(index) = snapshots.iter().position(same_coordinate) {
            snapshots[index] = snapshot;
        } else {
            snapshots.push(snapshot);
        }
        Ok(())
    }

    pub(crate) fn capture_checkpoint(
        &self,
        safe_point: LiveCodeSafePoint,
    ) -> Result<RecoveryCheckpoint, RecoveryCheckpointFailure> {
        if self.request.get().map(|request| request.session) != Some(safe_point.session)
            || self.claimed_safe_point.get() != Some(safe_point.ordinal)
        {
            return Err(RecoveryCheckpointFailure::SessionMismatch);
        }
        let snapshots = self
            .checkpoint_snapshots
            .try_borrow()
            .map_err(|_| RecoveryCheckpointFailure::RuntimeStateContended)?
            .clone();
        Ok(RecoveryCheckpoint::with_resource_snapshots(
            safe_point, snapshots,
        ))
    }

    #[cfg(test)]
    pub(crate) fn with_checkpoint_snapshots_borrowed_for_test<R>(
        &self,
        operation: impl FnOnce() -> R,
    ) -> R {
        let _snapshots = self.checkpoint_snapshots.borrow_mut();
        operation()
    }

    pub(crate) fn begin_activity(
        &self,
        kind: RecoveryActivityKind,
    ) -> Result<RecoveryActivityGuard, RecoveryActivityError> {
        if self.claimed_safe_point.get().is_some() {
            return Err(RecoveryActivityError::SafePointClaimed);
        }
        if kind.is_admission_activity() && self.request.get().is_some() {
            return Err(RecoveryActivityError::AdmissionClosed);
        }
        self.activities.begin(kind);
        Ok(RecoveryActivityGuard {
            state: Rc::clone(&self.activities),
            kind,
        })
    }

    pub(crate) fn poll_safe_point(
        &self,
        observation: RecoverySafePointObservation,
    ) -> RecoverySafePointPoll {
        let Some(request) = self.request.get() else {
            return RecoverySafePointPoll::NotRequested;
        };
        if self.claimed_safe_point.get().is_some() {
            return RecoverySafePointPoll::AlreadyClaimed {
                session: request.session,
            };
        }

        let activity_counts = self.activities.counts();
        let mut blockers = Vec::new();
        for (index, count) in activity_counts.into_iter().enumerate() {
            if count != 0 {
                let kind = match index {
                    0 => RecoveryActivityKind::Dispatch,
                    1 => RecoveryActivityKind::InboxDrain,
                    2 => RecoveryActivityKind::Render,
                    3 => RecoveryActivityKind::Paint,
                    4 => RecoveryActivityKind::Present,
                    _ => unreachable!("the recovery activity array has five lanes"),
                };
                blockers.push(RecoverySafePointBlocker::Activity { kind, count });
            }
        }
        if observation.active_execution != 0 {
            blockers.push(RecoverySafePointBlocker::ActiveExecution {
                count: observation.active_execution,
            });
        }
        if observation.frame_local != 0 {
            blockers.push(RecoverySafePointBlocker::FrameLocal {
                count: observation.frame_local,
            });
        }
        if observation.entity_transactions != 0 {
            blockers.push(RecoverySafePointBlocker::EntityTransaction {
                count: observation.entity_transactions,
            });
        }
        if observation.resource_transactions != 0 {
            blockers.push(RecoverySafePointBlocker::ResourceTransaction {
                count: observation.resource_transactions,
            });
        }
        if observation.window_publication_candidates != 0 {
            blockers.push(RecoverySafePointBlocker::WindowPublicationCandidate {
                count: observation.window_publication_candidates,
            });
        }
        if observation.owner_reap_deferrals != 0 {
            blockers.push(RecoverySafePointBlocker::OwnerReapDeferral {
                count: observation.owner_reap_deferrals,
            });
        }
        if observation.pending_owner_reaps != 0 {
            blockers.push(RecoverySafePointBlocker::OwnerReapPending {
                count: observation.pending_owner_reaps,
            });
        }
        if observation.owner_reap_active {
            blockers.push(RecoverySafePointBlocker::OwnerReapActive);
        }
        if observation.runtime_state_contended {
            blockers.push(RecoverySafePointBlocker::RuntimeStateContended);
        }
        if !observation.ordinary_admission_closed {
            blockers.push(RecoverySafePointBlocker::OrdinaryAdmissionOpen);
        }

        if !blockers.is_empty() {
            if Instant::now() >= request.safe_point_deadline {
                return RecoverySafePointPoll::TimedOut {
                    session: request.session,
                    blockers,
                };
            }
            return RecoverySafePointPoll::Pending {
                session: request.session,
                blockers,
            };
        }

        let ordinal = self.next_safe_point.get();
        self.next_safe_point.set(
            self.next_safe_point
                .get()
                .checked_add(1)
                .expect("recovery safe-point identity overflow requires process restart"),
        );
        self.claimed_safe_point.set(Some(ordinal));
        RecoverySafePointPoll::Ready(LiveCodeSafePoint {
            session: request.session,
            ordinal,
        })
    }
}

/// Classes of state that intentionally reset unless the caller supplied an explicit checkpoint.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RecoveryResetClass {
    /// View/component state that was not explicitly promoted into a checkpointed Resource.
    ComponentLocalState,
    /// The focused target and focus-scope fallback chain are rebuilt from the new UI.
    Focus,
    /// Kernel-owned caret and range selection do not cross a process or page boundary.
    KernelTextSelection,
    /// Entity-owned item selection resets with the Entity graph unless modeled as a Resource.
    ControlledItemSelection,
    /// Scroll offsets require an in-process compatible keyed target and therefore reset here.
    Scroll,
    /// Framework semantics focus bookkeeping is rederived from the rebuilt semantics tree.
    ActiveDescendant,
    /// Framework focus proxies are rederived from the rebuilt semantics tree.
    FocusProxy,
    /// Platform screen-reader cursor state is re-announced rather than restored.
    PlatformVirtualCursor,
    /// Selected/checked and related semantics state is derived rather than checkpointed.
    DerivedSemanticsState,
    Hover,
    Press,
    PointerCapture,
    Animation,
    TransientOverlay,
    /// An active composition must be committed or cancelled by the host before restart/reload.
    ImePreedit,
    /// Any Resource omitted from the explicit code-free checkpoint resets.
    UncheckpointedResourceState,
}

/// Stable Window-to-Workspace attachment data used only by supervised restart or full reload.
///
/// Live generational [`ScopeId`] values deliberately do not cross the process boundary. A host
/// reconstructs the declared Window topology from these stable keys before restoring compatible
/// Resource snapshots.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RecoveryWindowAttachment {
    window_key: ScopeKey,
    workspace_key: Option<ScopeKey>,
}

impl RecoveryWindowAttachment {
    pub(crate) fn from_scope(scope: ResourceSnapshotScope) -> Option<Self> {
        (scope.kind() == ScopeKind::Window).then_some(Self {
            window_key: scope.key(),
            workspace_key: scope.attached_workspace(),
        })
    }

    #[doc(hidden)]
    pub const fn window_key(self) -> ScopeKey {
        self.window_key
    }

    #[doc(hidden)]
    pub const fn workspace_key(self) -> Option<ScopeKey> {
        self.workspace_key
    }
}

/// Why no durable Resource snapshot could be certified at the safe-point boundary.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecoveryCheckpointFailure {
    SafePointTimedOut,
    SafePointAlreadyClaimed,
    RuntimeStateContended,
    ResourceTransactionLive,
    WindowAttachmentStateContended,
    WindowAttachmentUnavailable,
    SessionMismatch,
}

/// Whether the runtime certified the checkpoint or deliberately fell back to a visible reset.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecoveryCheckpointStatus {
    Captured,
    Unavailable(RecoveryCheckpointFailure),
}

/// A code-free checkpoint.  Only explicitly captured Resource snapshots survive a host restart;
/// the reset classes are intentionally visible so a host cannot imply that component-local state
/// was restored.
#[doc(hidden)]
#[derive(Debug, Clone)]
pub struct RecoveryCheckpoint {
    session: RecoverySessionId,
    safe_point_ordinal: Option<u64>,
    resource_snapshots: Vec<ResourceSnapshot>,
    window_attachments: Vec<RecoveryWindowAttachment>,
    reset_classes: Vec<RecoveryResetClass>,
    status: RecoveryCheckpointStatus,
}

impl RecoveryCheckpoint {
    pub(crate) fn reset_only(session: RecoverySessionId) -> Self {
        Self {
            session,
            safe_point_ordinal: None,
            resource_snapshots: Vec::new(),
            window_attachments: Vec::new(),
            reset_classes: vec![
                RecoveryResetClass::ComponentLocalState,
                RecoveryResetClass::Focus,
                RecoveryResetClass::KernelTextSelection,
                RecoveryResetClass::ControlledItemSelection,
                RecoveryResetClass::Scroll,
                RecoveryResetClass::ActiveDescendant,
                RecoveryResetClass::FocusProxy,
                RecoveryResetClass::PlatformVirtualCursor,
                RecoveryResetClass::DerivedSemanticsState,
                RecoveryResetClass::Hover,
                RecoveryResetClass::Press,
                RecoveryResetClass::PointerCapture,
                RecoveryResetClass::Animation,
                RecoveryResetClass::TransientOverlay,
                RecoveryResetClass::ImePreedit,
                RecoveryResetClass::UncheckpointedResourceState,
            ],
            status: RecoveryCheckpointStatus::Captured,
        }
    }

    pub(crate) fn unavailable(
        session: RecoverySessionId,
        failure: RecoveryCheckpointFailure,
    ) -> Self {
        let mut checkpoint = Self::reset_only(session);
        checkpoint.status = RecoveryCheckpointStatus::Unavailable(failure);
        checkpoint
    }

    pub(crate) fn unavailable_at_safe_point(
        session: RecoverySessionId,
        safe_point_ordinal: u64,
        failure: RecoveryCheckpointFailure,
    ) -> Self {
        let mut checkpoint = Self::unavailable(session, failure);
        checkpoint.safe_point_ordinal = Some(safe_point_ordinal);
        checkpoint
    }

    #[doc(hidden)]
    pub const fn session(&self) -> RecoverySessionId {
        self.session
    }

    /// The exact safe point that authorized capture, or `None` when no safe point was proven.
    #[doc(hidden)]
    pub const fn safe_point_ordinal(&self) -> Option<u64> {
        self.safe_point_ordinal
    }

    #[doc(hidden)]
    pub fn resource_snapshots(&self) -> &[ResourceSnapshot] {
        &self.resource_snapshots
    }

    /// Stable Window and optional Workspace keys that the host must explicitly reconstruct.
    #[doc(hidden)]
    pub fn window_attachments(&self) -> &[RecoveryWindowAttachment] {
        &self.window_attachments
    }

    #[doc(hidden)]
    pub fn reset_classes(&self) -> &[RecoveryResetClass] {
        &self.reset_classes
    }

    #[doc(hidden)]
    pub const fn status(&self) -> RecoveryCheckpointStatus {
        self.status
    }

    fn with_resource_snapshots(
        safe_point: LiveCodeSafePoint,
        resource_snapshots: Vec<ResourceSnapshot>,
    ) -> Self {
        let mut checkpoint = Self::reset_only(safe_point.session);
        checkpoint.safe_point_ordinal = Some(safe_point.ordinal);
        checkpoint.resource_snapshots = resource_snapshots;
        checkpoint
    }

    pub(crate) fn set_window_attachments(
        &mut self,
        window_attachments: Vec<RecoveryWindowAttachment>,
    ) -> Result<(), RecoveryCheckpointFailure> {
        let every_window_snapshot_has_attachment = self.resource_snapshots.iter().all(|snapshot| {
            let scope = snapshot.scope();
            scope.kind() != ScopeKind::Window
                || window_attachments.iter().any(|attachment| {
                    attachment.window_key == scope.key()
                        && attachment.workspace_key == scope.attached_workspace()
                })
        });
        if !every_window_snapshot_has_attachment {
            return Err(RecoveryCheckpointFailure::WindowAttachmentUnavailable);
        }
        self.window_attachments = window_attachments;
        Ok(())
    }

    pub(crate) fn mark_unavailable(&mut self, failure: RecoveryCheckpointFailure) {
        self.resource_snapshots.clear();
        self.window_attachments.clear();
        self.status = RecoveryCheckpointStatus::Unavailable(failure);
    }
}

/// Host-neutral summary of how the existing final-exit protocol ended.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecoveryShutdownDisposition {
    Clean,
    CompletedWithFailure,
    RetainedAtProcessBoundary,
}

/// Lifecycle-owned Extension operation that first failed while final exit continued cleanup.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecoveryExtensionOperationKind {
    Install,
    Replace,
    Uninstall,
}

/// Window-local phase that first failed while final exit retained or destroyed the Window.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecoveryWindowTeardownPhase {
    Publication,
    Retirement,
    RootRetirement,
    RootRelease,
    TargetRelease,
    Protocol,
    RuntimeRecovery,
}

/// Quarantined-target phase that first failed while final exit continued bounded cleanup.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecoveryTargetTeardownPhase {
    Preparation,
    Opening,
    Release,
    ReleasedValueDrop,
}

/// First code-free final-exit failure observed after the original recovery request.
///
/// This never replaces [`RecoveryOutcome`]'s sticky `first_failure`. It only lets a supervisor name
/// the first secondary teardown failure while the lifecycle continues using its exact cleanup
/// authority.
#[doc(hidden)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecoveryTeardownFailure {
    RuntimeRecovery {
        reason: RuntimeRestartReason,
    },
    RuntimeGatePanicked,
    RuntimeDrivePanicked,
    FutureScopeOpenRecovery {
        scope: ScopeId,
    },
    ExtensionScopeCloseRecovery {
        scope: ScopeId,
    },
    ExtensionShutdown,
    ExtensionShutdownPanicked,
    ExtensionShutdownInvariant,
    ExtensionOperation {
        kind: RecoveryExtensionOperationKind,
        extension: ExtensionId,
    },
    WindowUiShutdownInvariant,
    WindowDrivePanicked {
        scope: ScopeId,
    },
    Window {
        scope: ScopeId,
        phase: RecoveryWindowTeardownPhase,
    },
    QuarantinedTarget {
        platform_window: AppWindowId,
        phase: RecoveryTargetTeardownPhase,
    },
    PortDropPanicked,
    AuthorityDropPanicked,
    ApplicationDropPanicked,
    Protocol,
}

/// Named runtime-side blocker retained when final exit cannot certify complete teardown.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecoveryRuntimeBlocker {
    SafePointUnavailable { failure: RecoveryCheckpointFailure },
    WindowUiProductsLive,
    AuthorityDropPanicked,
    FutureScopeOpenRecovery { scope: ScopeId },
    ExtensionScopeCloseRecovery { scope: ScopeId },
    ExtensionShutdown,
    ExtensionShutdownPanicked,
    ExtensionShutdownInvariant,
}

/// Bounded, code-free shutdown evidence carried to a native supervisor or browser adapter.
#[doc(hidden)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoveryShutdownReport {
    disposition: RecoveryShutdownDisposition,
    blocked_windows: usize,
    blocked_window_scopes: Vec<ScopeId>,
    leaked_unknown_targets: usize,
    runtime_blocker: Option<RecoveryRuntimeBlocker>,
    safe_point_blockers: Vec<RecoverySafePointBlocker>,
    first_teardown_failure: Option<RecoveryTeardownFailure>,
}

impl RecoveryShutdownReport {
    pub(crate) const fn new(
        disposition: RecoveryShutdownDisposition,
        blocked_windows: usize,
        leaked_unknown_targets: usize,
        runtime_blocker: Option<RecoveryRuntimeBlocker>,
    ) -> Self {
        Self {
            disposition,
            blocked_windows,
            blocked_window_scopes: Vec::new(),
            leaked_unknown_targets,
            runtime_blocker,
            safe_point_blockers: Vec::new(),
            first_teardown_failure: None,
        }
    }

    pub(crate) fn retained_before_safe_point(
        failure: RecoveryCheckpointFailure,
        safe_point_blockers: Vec<RecoverySafePointBlocker>,
    ) -> Self {
        Self {
            disposition: RecoveryShutdownDisposition::RetainedAtProcessBoundary,
            blocked_windows: 0,
            blocked_window_scopes: Vec::new(),
            leaked_unknown_targets: 0,
            runtime_blocker: Some(RecoveryRuntimeBlocker::SafePointUnavailable { failure }),
            safe_point_blockers,
            first_teardown_failure: None,
        }
    }

    pub(crate) fn with_blocked_window_scopes(
        mut self,
        blocked_window_scopes: Vec<ScopeId>,
    ) -> Self {
        self.blocked_windows = blocked_window_scopes.len();
        self.blocked_window_scopes = blocked_window_scopes;
        self
    }

    pub(crate) fn with_first_teardown_failure(
        mut self,
        failure: Option<RecoveryTeardownFailure>,
    ) -> Self {
        self.first_teardown_failure = failure;
        self
    }

    #[doc(hidden)]
    pub const fn disposition(&self) -> RecoveryShutdownDisposition {
        self.disposition
    }

    #[doc(hidden)]
    pub const fn blocked_windows(&self) -> usize {
        self.blocked_windows
    }

    /// Exact lifecycle Window scopes retained at the process boundary, in frozen shutdown order.
    #[doc(hidden)]
    pub fn blocked_window_scopes(&self) -> &[ScopeId] {
        &self.blocked_window_scopes
    }

    #[doc(hidden)]
    pub const fn leaked_unknown_targets(&self) -> usize {
        self.leaked_unknown_targets
    }

    #[doc(hidden)]
    pub const fn runtime_blocker(&self) -> Option<RecoveryRuntimeBlocker> {
        self.runtime_blocker
    }

    #[doc(hidden)]
    pub const fn runtime_blocked(&self) -> bool {
        self.runtime_blocker.is_some()
    }

    /// Exact live-code lanes or runtime observations that prevented a safe-point proof.
    #[doc(hidden)]
    pub fn safe_point_blockers(&self) -> &[RecoverySafePointBlocker] {
        &self.safe_point_blockers
    }

    /// First secondary failure observed while final exit continued bounded cleanup.
    #[doc(hidden)]
    pub fn first_teardown_failure(&self) -> Option<&RecoveryTeardownFailure> {
        self.first_teardown_failure.as_ref()
    }
}

/// Typed handoff to a native supervised restart or a web full reload.
#[doc(hidden)]
#[derive(Debug, Clone)]
pub enum RecoveryOutcome {
    SupervisedRestart {
        session: RecoverySessionId,
        target: RecoveryTarget,
        checkpoint: RecoveryCheckpoint,
        shutdown: RecoveryShutdownReport,
        first_failure: RuntimeRestartReason,
    },
    FullReload {
        session: RecoverySessionId,
        target: RecoveryTarget,
        checkpoint: RecoveryCheckpoint,
        shutdown: RecoveryShutdownReport,
        first_failure: RuntimeRestartReason,
    },
    RetainedAtProcessBoundary {
        session: RecoverySessionId,
        mode: RecoveryMode,
        target: RecoveryTarget,
        checkpoint: RecoveryCheckpoint,
        shutdown: RecoveryShutdownReport,
        first_failure: RuntimeRestartReason,
    },
}

/// Current forward-only recovery phase.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecoveryPhase {
    SafePoint,
    Checkpoint,
    FinalExit,
}

/// Poll result for one lifecycle-owned recovery coordinator.
#[doc(hidden)]
#[derive(Debug, Clone)]
pub enum RecoveryPoll {
    Pending {
        session: RecoverySessionId,
        phase: RecoveryPhase,
        blockers: Vec<RecoverySafePointBlocker>,
        shutdown_window: Option<ScopeId>,
        next_deadline: Option<Instant>,
        needs_repoll: bool,
    },
    Outcome(Box<RecoveryOutcome>),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::execution::AsyncWorkState;

    fn coordinator() -> RecoveryCoordinator {
        RecoveryCoordinator::new(RuntimeId::allocate())
    }

    fn clear_observation() -> RecoverySafePointObservation {
        RecoverySafePointObservation {
            ordinary_admission_closed: true,
            active_execution: 0,
            frame_local: 0,
            entity_transactions: 0,
            resource_transactions: 0,
            window_publication_candidates: 0,
            owner_reap_deferrals: 0,
            pending_owner_reaps: 0,
            owner_reap_active: false,
            runtime_state_contended: false,
        }
    }

    fn reason() -> RuntimeRestartReason {
        RuntimeRestartReason::UiPlacementWorkFailed
    }

    #[test]
    fn reset_only_checkpoint_names_the_complete_restart_reload_matrix() {
        let checkpoint =
            RecoveryCheckpoint::reset_only(RecoverySessionId::new(RuntimeId::allocate(), 7));
        assert_eq!(
            checkpoint.reset_classes(),
            &[
                RecoveryResetClass::ComponentLocalState,
                RecoveryResetClass::Focus,
                RecoveryResetClass::KernelTextSelection,
                RecoveryResetClass::ControlledItemSelection,
                RecoveryResetClass::Scroll,
                RecoveryResetClass::ActiveDescendant,
                RecoveryResetClass::FocusProxy,
                RecoveryResetClass::PlatformVirtualCursor,
                RecoveryResetClass::DerivedSemanticsState,
                RecoveryResetClass::Hover,
                RecoveryResetClass::Press,
                RecoveryResetClass::PointerCapture,
                RecoveryResetClass::Animation,
                RecoveryResetClass::TransientOverlay,
                RecoveryResetClass::ImePreedit,
                RecoveryResetClass::UncheckpointedResourceState,
            ]
        );
    }

    #[test]
    fn repeated_requests_coalesce_and_preserve_the_first_reason() {
        let coordinator = coordinator();
        let first = coordinator.request(
            RecoveryMode::NativeRestart,
            RecoveryTarget::Runtime,
            reason(),
        );
        let second = coordinator.request(
            RecoveryMode::WebReload,
            RecoveryTarget::Runtime,
            RuntimeRestartReason::UiRuntimeAbandoned,
        );
        assert_eq!(first, second);
        let snapshot = coordinator.request_snapshot().expect("request is retained");
        assert_eq!(snapshot.mode(), RecoveryMode::NativeRestart);
        assert_eq!(snapshot.reason(), &reason());
    }

    #[test]
    fn session_and_safe_point_proofs_are_runtime_bound() {
        let first = coordinator();
        let second = coordinator();
        let first_session = first.request(
            RecoveryMode::NativeRestart,
            RecoveryTarget::Runtime,
            reason(),
        );
        let second_session = second.request(
            RecoveryMode::NativeRestart,
            RecoveryTarget::Runtime,
            reason(),
        );
        assert_ne!(first_session, second_session);

        let first_safe_point = match first.poll_safe_point(clear_observation()) {
            RecoverySafePointPoll::Ready(safe_point) => safe_point,
            _ => panic!("a clear runtime must issue its exact safe-point proof"),
        };
        assert!(matches!(
            second.capture_checkpoint(first_safe_point),
            Err(RecoveryCheckpointFailure::SessionMismatch)
        ));
    }

    #[test]
    fn safe_point_waits_for_each_activity_and_runtime_blocker() {
        let coordinator = coordinator();
        let activities = [
            RecoveryActivityKind::Dispatch,
            RecoveryActivityKind::InboxDrain,
            RecoveryActivityKind::Render,
            RecoveryActivityKind::Paint,
            RecoveryActivityKind::Present,
        ]
        .map(|kind| {
            coordinator
                .begin_activity(kind)
                .expect("activity opens before a request")
        });
        let session =
            coordinator.request(RecoveryMode::WebReload, RecoveryTarget::Runtime, reason());
        let pending = coordinator.poll_safe_point(RecoverySafePointObservation {
            ordinary_admission_closed: true,
            active_execution: 0,
            frame_local: 0,
            entity_transactions: 0,
            resource_transactions: 0,
            window_publication_candidates: 0,
            owner_reap_deferrals: 0,
            pending_owner_reaps: 0,
            owner_reap_active: false,
            runtime_state_contended: false,
        });
        match pending {
            RecoverySafePointPoll::Pending {
                session: actual,
                blockers,
            } => {
                assert_eq!(actual, session);
                assert_eq!(
                    blockers
                        .iter()
                        .filter(|blocker| matches!(
                            blocker,
                            RecoverySafePointBlocker::Activity { count: 1, .. }
                        ))
                        .count(),
                    5
                );
            }
            _ => panic!("every active lane must block the safe point"),
        }
        drop(activities);
        let paint = match coordinator.begin_activity(RecoveryActivityKind::Paint) {
            Ok(_) => panic!("ordinary admission closes after a request"),
            Err(error) => error,
        };
        assert_eq!(paint, RecoveryActivityError::AdmissionClosed);

        let pending = coordinator.poll_safe_point(RecoverySafePointObservation {
            ordinary_admission_closed: true,
            active_execution: 1,
            frame_local: 0,
            entity_transactions: 0,
            resource_transactions: 0,
            window_publication_candidates: 0,
            owner_reap_deferrals: 0,
            pending_owner_reaps: 0,
            owner_reap_active: false,
            runtime_state_contended: false,
        });
        assert!(
            matches!(pending, RecoverySafePointPoll::Pending { session: id, .. } if id == session)
        );

        let ready = coordinator.poll_safe_point(RecoverySafePointObservation {
            ordinary_admission_closed: true,
            active_execution: 0,
            frame_local: 0,
            entity_transactions: 0,
            resource_transactions: 0,
            window_publication_candidates: 0,
            owner_reap_deferrals: 0,
            pending_owner_reaps: 0,
            owner_reap_active: false,
            runtime_state_contended: false,
        });
        assert!(matches!(ready, RecoverySafePointPoll::Ready(_)));
        assert!(matches!(
            coordinator.begin_activity(RecoveryActivityKind::Dispatch),
            Err(RecoveryActivityError::SafePointClaimed)
        ));
    }

    #[test]
    fn async_work_after_the_safe_point_is_cleanup_only() {
        let mut app = crate::Application::new();
        let session = app.request_recovery(
            RecoveryMode::NativeRestart,
            RecoveryTarget::Runtime,
            reason(),
        );
        assert!(matches!(
            app.poll_recovery_safe_point(),
            RecoverySafePointPoll::Ready(safe_point) if safe_point.session() == session
        ));

        let poll = app.poll_async_work();
        assert_eq!(poll.state(), AsyncWorkState::RestartRequired);
        assert_eq!(poll.counts().callbacks(), 0);
        assert_eq!(poll.counts().maintenance_passes(), 1);
    }
}
