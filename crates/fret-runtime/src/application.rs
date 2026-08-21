use std::any::Any;
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{HashMap, HashSet};
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::rc::{Rc, Weak};
use std::sync::atomic::{AtomicBool, Ordering};

use fret_core::AppWindowId;
use fret_core::time::{Duration, Instant};

use crate::census::{
    CarrierId, CarrierLedger, Census, CodeCarrierKind, CodeLease, EpochCensusError,
    FrameCarrierFinish, FrameCodeCarrier, FrameCodeScope,
};
use crate::code_epoch::{CodeEpoch, CodeEpochError};
use crate::code_registry::{CodeEntry, TakeCodeError};
use crate::commands::OriginatedCommand;
use crate::effect::{Effect, OriginatedEffect};
use crate::entity::{
    Entity, EntityError, EntityId, EntityLease, EntityReclaim, EntityReclaimError, EntityRenderPin,
    EntityStore, EntityUpdateAdmission, EntityWorkTarget, RejectedEntity, RemovedEntity,
};
use crate::execution::{
    ASYNC_WORK_CALLBACK_BUDGET, ASYNC_WORK_ITERATION_LIMIT, ApplicationExecutionPorts,
    AsyncWorkCounts, AsyncWorkPoll, AsyncWorkState, DispatcherHandle, FutureSpawnerHandle,
};
use crate::extension::{
    ExtensionActivationEntry, ExtensionChildSessionCloseClaim, ExtensionLedger,
    ExtensionRestartReason, ExtensionTransactionLedger, LifecycleExtensionShutdownReceipt,
    PendingFutureScopeOpenRecovery, ScopeFactoryEntry, ScopeFactoryRegistry,
};
use crate::handler::{
    HandlerCx, HandlerEntry, HandlerError, HandlerFn, HandlerId, HandlerInvocation,
    HandlerMetadata, HandlerProtocolId, HandlerRegistry, HandlerRoute, HandlerTarget,
    fallible_typed_handler_fn, typed_handler_fn,
};
use crate::origin_queue::{OriginDrain, RejectedOrigin};
use crate::owner::{CodeOrigin, OwnerArena, OwnerError, OwnerId, OwnerKind, OwnerState, RuntimeId};
use crate::platform_completion::{
    PlatformCompletion, PlatformCompletionPayload, RejectedPlatformCompletion,
};
use crate::recovery::{
    RecoveryActivityError, RecoveryActivityGuard, RecoveryActivityKind, RecoveryCheckpoint,
    RecoveryCheckpointFailure, RecoveryCoordinator, RecoveryMode, RecoveryRequestSnapshot,
    RecoverySafePointObservation, RecoverySafePointPoll, RecoverySessionId, RecoveryTarget,
    RecoveryWindowAttachment,
};
use crate::resource::{
    RemovedResource, ResourceDependency, ResourceDependencyConsumer, ResourceDependencyGraph,
    ResourceError, ResourceMigrationCodecEntry, ResourceMigrationCodecRegistry,
    ResourceObservationState, ResourceSnapshot, ResourceStore, ScopeArena, ScopeClosePlan, ScopeId,
};
use crate::restart::{RuntimeEntryError, RuntimeGate, RuntimeRestartReason, UserDispatchError};
use crate::subscription::source::{
    SourceFailureDiagnosticsSnapshot, SourceFailureDiagnosticsStore,
};
use crate::subscription::{
    EntitySourceEventQueue, ManagedSubscriptionCapability, Subscription, SubscriptionError,
    SubscriptionIngress, SubscriptionReachability, SubscriptionRegistry, SubscriptionTicket,
};
use crate::task::{
    Task, TaskCompletionQueue, TaskError, TaskRegistry, TaskStatus, TaskTicket,
    dispose_panic_payload,
};
use crate::task_group::{QuiescencePoll, QuiescenceProof, TaskGroups};
use crate::window_publication::{
    RenderAttemptId, WindowPublicationAdmission, WindowPublicationError, WindowPublicationId,
    WindowPublicationStore, WindowSubscriptionLifecycleState, WindowSubscriptionRegistry,
    WindowUiProductIndex,
};
use crate::{CommandId, CommandRegistry};

#[cfg(test)]
mod entity_allocation_tests;
mod entity_subscription;
pub(crate) use entity_subscription::{
    PreparedExtensionSubscription, PreparedManagedSubscription, RegisteredManagedSubscription,
};
mod entity_task;
pub(crate) use entity_task::{PreparedExtensionTask, PreparedManagedTask};
mod legacy_element_state;
mod legacy_global_id;
mod ui_services;

#[doc(hidden)]
pub use legacy_global_id::LegacyGlobalId;

const DEFAULT_QUIESCENCE_TIMEOUT: Duration = Duration::from_secs(1);

// The frozen launch stack can install process-global callbacks and detached listeners that outlive
// any one `Application`. Once observed, every later runtime in this process must reject old-epoch
// zero until U20 deletes the legacy host generation.
static LEGACY_PROCESS_HOST_CODE_LIVE: AtomicBool = AtomicBool::new(false);

struct FailClosedApplicationTransfer<T> {
    value: Option<T>,
}

impl<T> FailClosedApplicationTransfer<T> {
    fn new(value: T) -> Self {
        Self { value: Some(value) }
    }

    fn get(&self) -> &T {
        self.value
            .as_ref()
            .expect("an active fail-closed transfer retains its value")
    }

    fn take(&mut self) -> T {
        self.value
            .take()
            .expect("a fail-closed transfer can be consumed only once")
    }
}

impl<T> Drop for FailClosedApplicationTransfer<T> {
    fn drop(&mut self) {
        if let Some(value) = self.value.take() {
            std::mem::forget(value);
        }
    }
}

#[derive(Default)]
struct ChangedEntities {
    ordered: Vec<EntityId>,
    present: HashSet<EntityId>,
}

#[derive(Default)]
struct RemovedOwnerEntries {
    handlers: Vec<HandlerEntry>,
    scope_factories: Vec<ScopeFactoryEntry>,
    resources: Vec<RemovedResource>,
    migration_codecs: Vec<ResourceMigrationCodecEntry>,
}

struct PendingOwnerClose {
    owner: OwnerId,
    entities: Vec<RemovedEntity>,
}

struct UnwindFirstFaultReservationEntry {
    token: u64,
    reason: RuntimeRestartReason,
}

#[derive(Clone, Copy)]
struct WindowEnrollmentRecovery {
    window: ScopeId,
    publication: WindowPublicationId,
    reason: WindowEnrollmentRecoveryReason,
}

#[derive(Clone, Copy)]
enum WindowEnrollmentRecoveryReason {
    UiPlacementWorkFailed,
    UiPublicationRetirementFailed,
}

impl WindowEnrollmentRecovery {
    fn runtime_reason(self) -> RuntimeRestartReason {
        match self.reason {
            WindowEnrollmentRecoveryReason::UiPlacementWorkFailed => {
                RuntimeRestartReason::UiPlacementWorkFailed
            }
            WindowEnrollmentRecoveryReason::UiPublicationRetirementFailed => {
                RuntimeRestartReason::UiPublicationRetirementFailed {
                    window: self.window,
                    publication: self.publication,
                }
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum WindowEnrollmentRecoveryState {
    Clear,
    Pending,
    Contended,
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) enum LifecycleFinalExitGateState {
    Ready {
        recovery: Option<RuntimeRestartReason>,
    },
    ExtensionClosing,
    Contended,
}

/// Code-free reservation for the structured reason owned by one active unwind boundary.
///
/// Cleanup that requests restart while the thread is unwinding is attributed to the innermost
/// active reservation. This keeps a secondary destructor or accounting fault from replacing the
/// primary Window/publication phase that initiated the unwind.
#[doc(hidden)]
#[must_use = "an unwind first-fault reservation must cover its complete cleanup boundary"]
pub struct UnwindFirstFaultReservation {
    runtime: Weak<RuntimeInner>,
    token: u64,
    active: bool,
}

impl Drop for UnwindFirstFaultReservation {
    fn drop(&mut self) {
        if !self.active {
            return;
        }
        let Some(runtime) = self.runtime.upgrade() else {
            return;
        };
        runtime.release_unwind_first_fault_reservation(self.token);
        self.active = false;
    }
}

impl UnwindFirstFaultReservation {
    /// Commits the exact reserved reason after an inner boundary has caught its primary panic.
    ///
    /// This operation does not accept caller-provided coordinates. The runtime-issued reservation
    /// remains the sole authority for the Window, publication, and execution phase being fenced.
    #[doc(hidden)]
    pub fn commit_captured_primary(&self) -> bool {
        let Some(runtime) = self.runtime.upgrade() else {
            return false;
        };
        runtime.commit_unwind_first_fault_reservation(self.token)
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub(super) struct AsyncDispatchProgress {
    pub(super) callbacks: usize,
    pub(super) did_work: bool,
}

impl AsyncDispatchProgress {
    pub(super) const fn maintenance() -> Self {
        Self {
            callbacks: 0,
            did_work: true,
        }
    }

    pub(super) const fn callbacks(callbacks: usize) -> Self {
        Self {
            callbacks,
            did_work: callbacks > 0,
        }
    }
}

pub(crate) struct PendingUiWindowShutdownTarget {
    pub(crate) window: ScopeId,
    pub(crate) close: ScopeClosePlan,
    pub(crate) scope_owner: OwnerId,
    pub(crate) teardown_owners: Vec<OwnerId>,
    pub(crate) placement_owners: Vec<OwnerId>,
}

pub(crate) struct PendingUiWindowShutdown {
    pub(crate) windows: Vec<ScopeId>,
    pub(crate) targets: Vec<PendingUiWindowShutdownTarget>,
}

pub(crate) struct PendingExtensionScopeClose {
    pub(crate) scopes: Vec<ScopeId>,
    pub(crate) claims: Vec<ExtensionChildSessionCloseClaim>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum OwnerReapState {
    Idle,
    Reaping,
    RerunRequested,
}

#[derive(Clone, Copy)]
pub(crate) enum OwnerReapPolicy {
    Deferred,
    AfterSuccessfulRelease,
}

#[derive(Clone, Copy)]
pub(crate) enum CarrierDropFaultPolicy {
    RequestRestart,
    DeferToBoundary,
}

#[must_use = "carrier teardown outcomes must be arbitrated or explicitly disposed"]
pub(crate) enum CarrierTeardownOutcome {
    Released,
    ValueDropPanicked(PanicPayload),
    OwnerReapPanicked(PanicPayload),
    AccountingFault,
}

impl CarrierTeardownOutcome {
    pub(crate) fn into_panic(self) -> Option<PanicPayload> {
        match self {
            Self::ValueDropPanicked(panic) | Self::OwnerReapPanicked(panic) => Some(panic),
            Self::Released | Self::AccountingFault => None,
        }
    }

    pub(crate) const fn is_released(&self) -> bool {
        matches!(self, Self::Released)
    }
}

struct OwnerReapGuard<'a> {
    state: &'a Cell<OwnerReapState>,
}

impl Drop for OwnerReapGuard<'_> {
    fn drop(&mut self) {
        self.state.set(OwnerReapState::Idle);
    }
}

pub(crate) struct OwnerReapDeferralGuard<'a> {
    depth: &'a Cell<usize>,
}

impl Drop for OwnerReapDeferralGuard<'_> {
    fn drop(&mut self) {
        let depth = self
            .depth
            .get()
            .checked_sub(1)
            .expect("an owner-reap deferral guard must be balanced");
        self.depth.set(depth);
    }
}

pub(crate) struct OwnedOwnerReapDeferralGuard {
    runtime: Weak<RuntimeInner>,
    depth: Rc<Cell<usize>>,
    allow_extension_closing: bool,
    active: bool,
}

struct OwnedOwnerReapFlushRestore {
    depth: Rc<Cell<usize>>,
}

impl Drop for OwnedOwnerReapFlushRestore {
    fn drop(&mut self) {
        let depth = self
            .depth
            .get()
            .checked_add(1)
            .expect("owner-reap deferral depth overflow while restoring a flush");
        self.depth.set(depth);
    }
}

impl OwnedOwnerReapDeferralGuard {
    pub(crate) const fn allows_extension_closing(&self) -> bool {
        self.allow_extension_closing
    }

    pub(crate) fn flush(&self) -> bool {
        let Some(runtime) = self.runtime.upgrade() else {
            return false;
        };
        if runtime
            .require_owner_reap_checkpoint(self.allow_extension_closing)
            .is_err()
            || runtime.owner_reap_state.get() != OwnerReapState::Idle
        {
            return false;
        }
        let depth = self
            .depth
            .get()
            .checked_sub(1)
            .expect("an owned owner-reap deferral guard must remain active while flushing");
        if depth != 0 {
            return false;
        }
        self.depth.set(depth);
        let restore = OwnedOwnerReapFlushRestore {
            depth: Rc::clone(&self.depth),
        };
        let result = catch_unwind(AssertUnwindSafe(|| runtime.reap_pending_owner_closures()));
        drop(restore);
        match result {
            Ok(_) => runtime
                .require_owner_reap_checkpoint(self.allow_extension_closing)
                .is_ok(),
            Err(panic) => {
                runtime.record_unattributed_owner_reap_fault(runtime.root_owner);
                let _ = dispose_panic_payload(panic);
                false
            }
        }
    }

    /// Runs one owner-reap checkpoint and releases this guard without a second Drop checkpoint.
    ///
    /// A nested deferral retained by user Drop keeps the result fail-closed even when the reaper
    /// itself completed successfully.
    pub(crate) fn flush_once_and_release(mut self) -> bool {
        let succeeded = self.flush();
        let depth = self
            .depth
            .get()
            .checked_sub(1)
            .expect("an owned owner-reap deferral guard must remain active while finishing");
        self.depth.set(depth);
        self.active = false;
        succeeded && depth == 0
    }

    /// Releases this deferral without running an owner-reap checkpoint.
    ///
    /// Fail-closed cleanup uses this after preserving a named carrier or after another exact guard
    /// already completed the only allowed checkpoint.
    pub(crate) fn release_without_flush(mut self) {
        let depth = self
            .depth
            .get()
            .checked_sub(1)
            .expect("an owned owner-reap deferral guard must remain active while releasing");
        self.depth.set(depth);
        self.active = false;
    }
}

impl Drop for OwnedOwnerReapDeferralGuard {
    fn drop(&mut self) {
        if !self.active {
            return;
        }
        let depth = self
            .depth
            .get()
            .checked_sub(1)
            .expect("an owned owner-reap deferral guard must be balanced");
        self.depth.set(depth);
        if depth != 0 {
            return;
        }
        if std::thread::panicking() {
            return;
        }
        let Some(runtime) = self.runtime.upgrade() else {
            return;
        };
        if runtime
            .require_owner_reap_checkpoint(self.allow_extension_closing)
            .is_err()
        {
            return;
        }
        if let Err(panic) = catch_unwind(AssertUnwindSafe(|| runtime.reap_pending_owner_closures()))
        {
            runtime.record_unattributed_owner_reap_fault(runtime.root_owner);
            let _ = dispose_panic_payload(panic);
        }
    }
}

impl ChangedEntities {
    fn mark(&mut self, entity: EntityId) {
        if self.present.insert(entity) {
            self.ordered.push(entity);
        }
    }

    fn take(&mut self, entities: &EntityStore) -> Vec<EntityId> {
        self.present.clear();
        std::mem::take(&mut self.ordered)
            .into_iter()
            .filter(|entity| entities.is_live(*entity))
            .collect()
    }
}

/// Shared strong lifetime for `Application` and its sibling Window UI runtime.
///
/// Long-lived sibling holders must destroy every external code-bearing product before releasing
/// their clone. This keeps census and owner accounting alive through external UI retirement even
/// when the composition root drops `Application` first.
#[derive(Clone)]
pub(crate) struct ApplicationLifetimeAnchor {
    runtime: Rc<RuntimeInner>,
}

impl ApplicationLifetimeAnchor {
    fn new(runtime: Rc<RuntimeInner>) -> Self {
        Self { runtime }
    }

    pub(crate) fn runtime(&self) -> &Rc<RuntimeInner> {
        &self.runtime
    }
}

impl std::ops::Deref for ApplicationLifetimeAnchor {
    type Target = Rc<RuntimeInner>;

    fn deref(&self) -> &Self::Target {
        self.runtime()
    }
}

/// The sole vNext owner for portable application and runtime state.
pub struct Application {
    // Drop unowned typed payloads while the runtime census is still alive.
    legacy_typed_state: ui_services::LegacyTypedState,
    legacy_element_state_types: legacy_element_state::LegacyElementStateTypeRegistry,
    drag_registry: ui_services::DragRegistry,
    commands: CommandRegistry,
    ui_clock: ui_services::UiClock,
    pub(crate) pending_ui_window_shutdown: Option<PendingUiWindowShutdown>,
    pub(crate) pending_future_scope_open: Option<PendingFutureScopeOpenRecovery>,
    pub(crate) pending_extension_scope_close: Option<PendingExtensionScopeClose>,
    inner: ApplicationLifetimeAnchor,
}

/// UI state that cannot safely cross a code epoch.
///
/// Legacy globals/models are migration blockers that U8/U23 remove. U7 conservatively treats any
/// active drag payload as a blocker; U9 replaces that count with owner-attributed carrier
/// registration once the complete handler/view owner is available. This is an internal migration
/// proof surface, not a vNext state API.
#[doc(hidden)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct UiEpochBlockerCensus {
    legacy_global_value_count: usize,
    legacy_model_count: usize,
    active_drag_payload_count: usize,
}

impl UiEpochBlockerCensus {
    pub(crate) const fn new(
        legacy_global_value_count: usize,
        legacy_model_count: usize,
        active_drag_payload_count: usize,
    ) -> Self {
        Self {
            legacy_global_value_count,
            legacy_model_count,
            active_drag_payload_count,
        }
    }

    pub const fn legacy_global_value_count(self) -> usize {
        self.legacy_global_value_count
    }

    pub const fn legacy_model_count(self) -> usize {
        self.legacy_model_count
    }

    pub const fn active_drag_payload_count(self) -> usize {
        self.active_drag_payload_count
    }

    pub const fn total(self) -> usize {
        self.legacy_global_value_count
            .saturating_add(self.legacy_model_count)
            .saturating_add(self.active_drag_payload_count)
    }

    pub const fn is_empty(self) -> bool {
        self.total() == 0
    }
}

pub(crate) struct RuntimeInner {
    self_weak: Weak<RuntimeInner>,
    epoch: Cell<CodeEpoch>,
    root_owner: OwnerId,
    owners: RefCell<OwnerArena>,
    census: Rc<RefCell<CarrierLedger>>,
    pub(crate) resource_scopes: RefCell<ScopeArena>,
    pub(crate) resources: RefCell<ResourceStore>,
    pub(crate) resource_dependencies: RefCell<ResourceDependencyGraph>,
    pub(crate) window_publications: RefCell<WindowPublicationStore>,
    pub(crate) window_subscriptions: RefCell<WindowSubscriptionRegistry>,
    pub(crate) extensions: RefCell<ExtensionLedger>,
    pub(crate) extension_transactions: RefCell<ExtensionTransactionLedger>,
    pub(crate) handlers: RefCell<HandlerRegistry>,
    pub(crate) scope_factories: RefCell<ScopeFactoryRegistry>,
    pub(crate) resource_migration_codecs: RefCell<ResourceMigrationCodecRegistry>,
    tasks: RefCell<TaskRegistry>,
    task_completions: TaskCompletionQueue,
    subscriptions: RefCell<SubscriptionRegistry>,
    entity_source_events: EntitySourceEventQueue,
    pub(crate) source_failure_diagnostics: RefCell<SourceFailureDiagnosticsStore>,
    task_groups: RefCell<TaskGroups>,
    execution_ports: Option<ApplicationExecutionPorts>,
    quiescence_timeout: Cell<Duration>,
    entities: RefCell<EntityStore>,
    changed_entities: RefCell<ChangedEntities>,
    commands: RefCell<Vec<OriginatedCommand>>,
    effects: RefCell<Vec<OriginatedEffect>>,
    pending_owner_reaps: RefCell<Vec<PendingOwnerClose>>,
    owner_reap_state: Cell<OwnerReapState>,
    owner_reap_deferrals: Rc<Cell<usize>>,
    legacy_host_epoch_blocker_registered: Cell<bool>,
    pub(crate) window_ui_products: RefCell<WindowUiProductIndex>,
    pending_window_enrollment_recovery: Cell<Option<WindowEnrollmentRecovery>>,
    first_restart_reason: OnceCell<RuntimeRestartReason>,
    pending_restart_reason: RefCell<Option<RuntimeRestartReason>>,
    recovery: RecoveryCoordinator,
    lifecycle_final_exit_requested: Cell<bool>,
    runtime_gate: RefCell<RuntimeGate>,
    next_unwind_first_fault_token: Cell<u64>,
    innermost_unwind_first_fault_token: Cell<Option<u64>>,
    pending_no_unwind_first_fault_token: Cell<Option<u64>>,
    unwind_first_fault_reservations: RefCell<Vec<UnwindFirstFaultReservationEntry>>,
}

#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LifecycleRuntimeShutdownState {
    pub(crate) window_ui_products: usize,
    pub(crate) window_publications: usize,
    pub(crate) window_placements: usize,
    pub(crate) window_heads: usize,
    pub(crate) window_binding_forward: usize,
    pub(crate) window_binding_reverse: usize,
    pub(crate) window_bindings_bijective: bool,
    pub(crate) managed_windows: usize,
    pub(crate) ui_authority_attached: bool,
    pub(crate) window_subscriptions: WindowSubscriptionLifecycleState,
    pub(crate) pending_ui_window_shutdown: bool,
    pub(crate) pending_future_scope_open: bool,
    pub(crate) pending_extension_scope_close: bool,
    pub(crate) extension_graph_entries: usize,
    pub(crate) extension_topology_entries: usize,
    pub(crate) extension_owner_mappings: usize,
    pub(crate) extension_capability_sets: usize,
    pub(crate) extension_root_sessions: usize,
    pub(crate) extension_child_sessions: usize,
    pub(crate) extension_root_reverse_owner_mappings: usize,
    pub(crate) extension_child_reverse_owner_mappings: usize,
    pub(crate) extension_child_scope_mappings: usize,
    pub(crate) extension_child_extension_mappings: usize,
    pub(crate) extension_scope_factories: usize,
    pub(crate) extension_transactions: usize,
    pub(crate) extension_owners: usize,
    pub(crate) departing_extension_owners: usize,
    pub(crate) extension_owner_carriers: usize,
    pub(crate) tasks: usize,
    pub(crate) subscriptions: usize,
    pub(crate) pending_owner_reaps: usize,
}

impl LifecycleRuntimeShutdownState {
    pub(crate) const fn is_terminal(self) -> bool {
        self.window_ui_products == 0
            && self.window_publications == 0
            && self.window_placements == 0
            && self.window_heads == 0
            && self.window_binding_forward == 0
            && self.window_binding_reverse == 0
            && self.window_bindings_bijective
            && self.managed_windows == 0
            && !self.ui_authority_attached
            && self.window_subscriptions.is_empty()
            && !self.pending_ui_window_shutdown
            && !self.pending_future_scope_open
            && !self.pending_extension_scope_close
            && self.extension_graph_entries == 0
            && self.extension_topology_entries == 0
            && self.extension_owner_mappings == 0
            && self.extension_capability_sets == 0
            && self.extension_root_sessions == 0
            && self.extension_child_sessions == 0
            && self.extension_root_reverse_owner_mappings == 0
            && self.extension_child_reverse_owner_mappings == 0
            && self.extension_child_scope_mappings == 0
            && self.extension_child_extension_mappings == 0
            && self.extension_scope_factories == 0
            && self.extension_transactions == 0
            && self.extension_owners == 0
            && self.departing_extension_owners == 0
            && self.extension_owner_carriers == 0
            && self.tasks == 0
            && self.subscriptions == 0
            && self.pending_owner_reaps == 0
    }
}

#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LifecycleWindowUiShutdownState {
    pub(crate) products: usize,
    pub(crate) publications: usize,
    pub(crate) placements: usize,
    pub(crate) heads: usize,
    pub(crate) binding_forward: usize,
    pub(crate) binding_reverse: usize,
    pub(crate) bindings_bijective: bool,
    pub(crate) managed_windows: usize,
    pub(crate) ui_authority_attached: bool,
    pub(crate) window_subscriptions: WindowSubscriptionLifecycleState,
    pub(crate) pending_ui_window_shutdown: bool,
    pub(crate) pending_extension_scope_close: bool,
}

impl LifecycleWindowUiShutdownState {
    pub(crate) const fn has_empty_ui_state(self) -> bool {
        self.products == 0
            && self.publications == 0
            && self.placements == 0
            && self.heads == 0
            && self.binding_forward == 0
            && self.binding_reverse == 0
            && self.bindings_bijective
            && self.managed_windows == 0
            && self.window_subscriptions.is_empty()
            && !self.pending_ui_window_shutdown
            && !self.pending_extension_scope_close
    }
}

pub(crate) struct ExtensionCloseGuard {
    runtime: Weak<RuntimeInner>,
    opening_owners: Vec<OwnerId>,
    abandonment_reason: ExtensionRestartReason,
    armed: bool,
}

impl ExtensionCloseGuard {
    fn begin(
        runtime: Rc<RuntimeInner>,
        opening_owners: Vec<OwnerId>,
    ) -> Result<Self, RuntimeEntryError> {
        runtime.begin_extension_close()?;
        Ok(Self {
            runtime: Rc::downgrade(&runtime),
            opening_owners,
            abandonment_reason: ExtensionRestartReason::CommitPanic,
            armed: true,
        })
    }

    fn begin_final_exit(
        runtime: Rc<RuntimeInner>,
        opening_owners: Vec<OwnerId>,
    ) -> Result<Self, RuntimeEntryError> {
        runtime.require_lifecycle_final_exit()?;
        Ok(Self {
            runtime: Rc::downgrade(&runtime),
            opening_owners,
            abandonment_reason: ExtensionRestartReason::CommitPanic,
            armed: true,
        })
    }

    pub(crate) fn set_abandonment_reason(&mut self, reason: ExtensionRestartReason) {
        self.abandonment_reason = reason;
    }

    pub(crate) fn runtime_handle(&self) -> Option<Rc<RuntimeInner>> {
        self.runtime.upgrade()
    }

    pub(crate) fn disarm(mut self) {
        self.armed = false;
    }

    pub(crate) fn finish(mut self) {
        if let Some(runtime) = self.runtime.upgrade() {
            runtime.finish_extension_close();
        }
        self.armed = false;
    }
}

impl Drop for ExtensionCloseGuard {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        let Some(runtime) = self.runtime.upgrade() else {
            return;
        };
        if let Err(panic) = catch_unwind(AssertUnwindSafe(|| {
            runtime.request_restart(self.abandonment_reason.clone())
        })) {
            let _ = dispose_panic_payload(panic);
        }
        for owner in &self.opening_owners {
            if let Err(panic) = catch_unwind(AssertUnwindSafe(|| runtime.poison_owner(*owner))) {
                let _ = dispose_panic_payload(panic);
            }
        }
    }
}

impl Default for Application {
    fn default() -> Self {
        Self::new()
    }
}

impl Application {
    pub fn new() -> Self {
        Self::new_inner(None)
    }

    pub(crate) fn new_with_execution_ports(
        dispatcher: DispatcherHandle,
        spawner: FutureSpawnerHandle,
    ) -> Self {
        Self::new_inner(Some(ApplicationExecutionPorts::new(dispatcher, spawner)))
    }

    fn new_inner(execution_ports: Option<ApplicationExecutionPorts>) -> Self {
        let epoch = CodeEpoch::initial();
        let runtime = RuntimeId::allocate();
        let owners = OwnerArena::new(runtime, epoch);
        let root_owner = owners.root();
        Self {
            legacy_typed_state: ui_services::LegacyTypedState::default(),
            legacy_element_state_types:
                legacy_element_state::LegacyElementStateTypeRegistry::default(),
            drag_registry: ui_services::DragRegistry::default(),
            commands: CommandRegistry::default(),
            ui_clock: ui_services::UiClock::default(),
            pending_ui_window_shutdown: None,
            pending_future_scope_open: None,
            pending_extension_scope_close: None,
            inner: ApplicationLifetimeAnchor::new(Rc::new_cyclic(|self_weak| RuntimeInner {
                self_weak: self_weak.clone(),
                epoch: Cell::new(epoch),
                root_owner,
                owners: RefCell::new(owners),
                census: Rc::new(RefCell::new(CarrierLedger::default())),
                resource_scopes: RefCell::new(ScopeArena::new(runtime, root_owner)),
                resources: RefCell::new(ResourceStore::new(runtime, epoch)),
                resource_dependencies: RefCell::new(ResourceDependencyGraph::default()),
                window_publications: RefCell::new(WindowPublicationStore::new(runtime)),
                window_subscriptions: RefCell::new(WindowSubscriptionRegistry::new(runtime)),
                extensions: RefCell::new(ExtensionLedger::default()),
                extension_transactions: RefCell::new(ExtensionTransactionLedger::default()),
                handlers: RefCell::new(HandlerRegistry::default()),
                scope_factories: RefCell::new(ScopeFactoryRegistry::default()),
                resource_migration_codecs: RefCell::new(ResourceMigrationCodecRegistry::default()),
                tasks: RefCell::new(TaskRegistry::new(runtime)),
                task_completions: TaskCompletionQueue::new(),
                subscriptions: RefCell::new(SubscriptionRegistry::new(runtime)),
                entity_source_events: EntitySourceEventQueue::new(),
                source_failure_diagnostics: RefCell::new(SourceFailureDiagnosticsStore::new()),
                task_groups: RefCell::new(TaskGroups::default()),
                execution_ports,
                quiescence_timeout: Cell::new(DEFAULT_QUIESCENCE_TIMEOUT),
                entities: RefCell::new(EntityStore::new(runtime)),
                changed_entities: RefCell::new(ChangedEntities::default()),
                commands: RefCell::new(Vec::new()),
                effects: RefCell::new(Vec::new()),
                pending_owner_reaps: RefCell::new(Vec::new()),
                owner_reap_state: Cell::new(OwnerReapState::Idle),
                owner_reap_deferrals: Rc::new(Cell::new(0)),
                legacy_host_epoch_blocker_registered: Cell::new(false),
                window_ui_products: RefCell::new(WindowUiProductIndex::default()),
                pending_window_enrollment_recovery: Cell::new(None),
                first_restart_reason: OnceCell::new(),
                pending_restart_reason: RefCell::new(None),
                recovery: RecoveryCoordinator::new(runtime),
                lifecycle_final_exit_requested: Cell::new(false),
                runtime_gate: RefCell::new(RuntimeGate::Open),
                next_unwind_first_fault_token: Cell::new(1),
                innermost_unwind_first_fault_token: Cell::new(None),
                pending_no_unwind_first_fault_token: Cell::new(None),
                unwind_first_fault_reservations: RefCell::new(Vec::new()),
            })),
        }
    }

    pub fn owner(&self) -> OwnerId {
        self.inner.root_owner
    }

    /// Returns live and recently retired Subscription source failures without entering user code.
    #[doc(hidden)]
    pub fn source_failure_diagnostics(&self) -> SourceFailureDiagnosticsSnapshot {
        let mut live = self
            .inner
            .subscriptions
            .borrow()
            .source_failure_diagnostics();
        live.extend(
            self.inner
                .window_subscriptions
                .borrow()
                .source_failure_diagnostics(),
        );
        self.inner
            .source_failure_diagnostics
            .borrow()
            .snapshot(live)
    }

    pub fn code_epoch(&self) -> CodeEpoch {
        self.inner.epoch.get()
    }

    pub(crate) fn has_execution_ports(&self) -> bool {
        self.inner.execution_ports.is_some()
    }

    pub(crate) fn execution_ports(&self) -> Option<(DispatcherHandle, FutureSpawnerHandle)> {
        self.inner
            .execution_ports
            .as_ref()
            .map(|ports| (ports.dispatcher(), ports.spawner()))
    }

    pub fn origin(&self) -> CodeOrigin {
        CodeOrigin::new(self.owner(), self.code_epoch())
    }

    /// Returns whether user code and typed-state entry points may still run.
    pub fn user_dispatch_open(&self) -> bool {
        if self.inner.lifecycle_final_exit_requested.get() {
            return false;
        }
        self.inner.flush_pending_restart_reason();
        matches!(*self.inner.runtime_gate.borrow(), RuntimeGate::Open)
    }

    /// Returns the first failure that made supervised restart mandatory.
    pub fn restart_reason(&self) -> Option<RuntimeRestartReason> {
        self.inner.flush_pending_restart_reason();
        match &*self.inner.runtime_gate.borrow() {
            RuntimeGate::RestartPending(reason) => Some(reason.clone()),
            RuntimeGate::FinalExit => self.inner.current_first_restart_reason(),
            RuntimeGate::Open | RuntimeGate::ExtensionClosing => None,
        }
    }

    /// Record the first code-free recovery request and close ordinary admission exactly once.
    pub(crate) fn request_recovery(
        &self,
        mode: RecoveryMode,
        target: RecoveryTarget,
        reason: RuntimeRestartReason,
    ) -> RecoverySessionId {
        let reason = self.inner.current_first_restart_reason().unwrap_or(reason);
        let reason = self.inner.request_restart_no_unwind(reason);
        self.inner.recovery.request(mode, target, reason)
    }

    /// Return the immutable first recovery request, if one has been recorded.
    pub(crate) fn recovery_request(&self) -> Option<RecoveryRequestSnapshot> {
        self.inner.recovery.request_snapshot()
    }

    /// Mark one dispatch/render/presentation interval for exact safe-point accounting.
    #[doc(hidden)]
    pub fn begin_recovery_activity(
        &self,
        kind: RecoveryActivityKind,
    ) -> Result<RecoveryActivityGuard, RecoveryActivityError> {
        self.inner.recovery.begin_activity(kind)
    }

    pub(crate) fn ensure_recovery_request(
        &self,
        mode: RecoveryMode,
        target: RecoveryTarget,
    ) -> Option<RecoveryRequestSnapshot> {
        if let Some(request) = self.recovery_request() {
            return Some(request);
        }
        let reason = self.inner.current_first_restart_reason()?;
        self.request_recovery(mode, target, reason);
        self.recovery_request()
    }

    pub(crate) fn poll_recovery_safe_point(&self) -> RecoverySafePointPoll {
        self.inner.poll_recovery_safe_point()
    }

    pub(crate) fn stage_recovery_resource_snapshot(
        &self,
        snapshot: ResourceSnapshot,
    ) -> Result<(), Box<ResourceSnapshot>> {
        self.inner.recovery.stage_resource_snapshot(snapshot)
    }

    pub(crate) fn capture_recovery_checkpoint(
        &self,
        safe_point: crate::recovery::LiveCodeSafePoint,
    ) -> Result<RecoveryCheckpoint, RecoveryCheckpointFailure> {
        self.inner.recovery.capture_checkpoint(safe_point)
    }

    pub(crate) fn capture_recovery_window_attachments(
        &self,
        windows: &[ScopeId],
    ) -> Result<Vec<RecoveryWindowAttachment>, RecoveryCheckpointFailure> {
        let scopes = self
            .inner
            .resource_scopes
            .try_borrow()
            .map_err(|_| RecoveryCheckpointFailure::WindowAttachmentStateContended)?;
        let mut attachments = Vec::with_capacity(windows.len());
        for window in windows {
            let scope = scopes
                .snapshot_descriptor(*window)
                .map_err(|_| RecoveryCheckpointFailure::WindowAttachmentUnavailable)?;
            let attachment = RecoveryWindowAttachment::from_scope(scope)
                .ok_or(RecoveryCheckpointFailure::WindowAttachmentUnavailable)?;
            attachments.push(attachment);
        }
        attachments.sort_by_key(|attachment| attachment.window_key());
        if attachments
            .windows(2)
            .any(|pair| pair[0].window_key() == pair[1].window_key())
        {
            return Err(RecoveryCheckpointFailure::WindowAttachmentUnavailable);
        }
        Ok(attachments)
    }

    pub(crate) fn request_ui_placement_work_restart(&self) {
        self.inner
            .request_restart(RuntimeRestartReason::UiPlacementWorkFailed);
    }

    pub(crate) fn request_ui_placement_work_restart_no_unwind(&self) -> RuntimeRestartReason {
        self.inner
            .request_restart_no_unwind(RuntimeRestartReason::UiPlacementWorkFailed)
    }

    /// Reserves the structured reason for cleanup that occurs during one caught unwind boundary.
    pub(crate) fn begin_unwind_first_fault_reservation(
        &self,
        reason: RuntimeRestartReason,
    ) -> UnwindFirstFaultReservation {
        self.inner.reserve_unwind_first_fault(reason)
    }

    /// Commits the innermost runtime-issued unwind reservation before captured-panic cleanup.
    ///
    /// Owner crates use this only after a callback has returned a panic payload from
    /// `catch_unwind`. Ordinary callers cannot provide or alter the structured restart reason.
    #[doc(hidden)]
    pub fn commit_innermost_captured_unwind_first_fault(&self) -> bool {
        self.inner.commit_innermost_unwind_first_fault_reservation()
    }

    pub(crate) fn require_user_dispatch_open(&self) -> Result<(), RuntimeEntryError> {
        self.inner.require_user_dispatch_open()
    }

    pub(crate) fn validate_origin(&self, origin: CodeOrigin) -> Result<(), OwnerError> {
        self.validate_origin_for_activation(origin)?;
        let kind = self.owner_kind(origin.owner())?;
        self.inner
            .extensions
            .borrow()
            .validate_session_admission(origin.owner(), kind)
    }

    pub(crate) fn validate_origin_for_activation(
        &self,
        origin: CodeOrigin,
    ) -> Result<(), OwnerError> {
        self.inner
            .owners
            .borrow()
            .validate_user_origin(origin, self.code_epoch())
    }

    pub(crate) fn validate_unbound_opening_extension_origin(
        &self,
        origin: CodeOrigin,
    ) -> Result<(), OwnerError> {
        let owner = origin.owner();
        {
            let owners = self.inner.owners.borrow();
            owners.validate_user_origin(origin, self.code_epoch())?;
            if owners.kind(owner)? != OwnerKind::Extension
                || owners.parent(owner)? != Some(self.owner())
            {
                return Err(OwnerError::Poisoned { owner });
            }
        }
        if self
            .inner
            .extensions
            .borrow()
            .extension_for_owner(owner)
            .is_some()
        {
            return Err(OwnerError::Poisoned { owner });
        }
        Ok(())
    }

    pub(crate) fn begin_extension_close_guard(
        &self,
        opening_owners: Vec<OwnerId>,
    ) -> Result<ExtensionCloseGuard, RuntimeEntryError> {
        ExtensionCloseGuard::begin(Rc::clone(self.inner.runtime()), opening_owners)
    }

    pub(crate) fn begin_final_exit_extension_close_guard(
        &self,
        opening_owners: Vec<OwnerId>,
    ) -> Result<ExtensionCloseGuard, RuntimeEntryError> {
        ExtensionCloseGuard::begin_final_exit(Rc::clone(self.inner.runtime()), opening_owners)
    }

    pub(crate) fn first_executing_owner_outside(
        &self,
        excluded_roots: &[OwnerId],
    ) -> Result<Option<OwnerId>, OwnerError> {
        let owners = self.inner.owners.borrow();
        let all = owners.subtree_postorder(self.owner())?;
        let excluded: HashSet<_> = owners
            .subtrees_postorder(excluded_roots)?
            .into_iter()
            .collect();
        drop(owners);
        let candidates = all
            .into_iter()
            .filter(|owner| !excluded.contains(owner))
            .collect::<Vec<_>>();
        Ok(self
            .inner
            .census
            .borrow()
            .first_executing_owner(&candidates))
    }

    pub(crate) fn create_owner_internal(
        &mut self,
        kind: OwnerKind,
        parent: Option<OwnerId>,
    ) -> Result<OwnerId, OwnerError> {
        self.inner
            .owners
            .borrow_mut()
            .create(kind, parent, self.code_epoch())
    }

    pub(crate) fn owner_origin(&self, owner: OwnerId) -> Result<CodeOrigin, OwnerError> {
        self.inner.owners.borrow().origin(owner)
    }

    pub fn owner_kind(&self, owner: OwnerId) -> Result<OwnerKind, OwnerError> {
        self.inner.owners.borrow().kind(owner)
    }

    pub fn owner_state(&self, owner: OwnerId) -> Result<OwnerState, OwnerError> {
        self.inner.owners.borrow().state(owner)
    }

    #[cfg(test)]
    pub(crate) fn owner_parent_for_test(
        &self,
        owner: OwnerId,
    ) -> Result<Option<OwnerId>, OwnerError> {
        self.inner.owners.borrow().parent(owner)
    }

    pub(crate) fn begin_owner_close_internal(&mut self, owner: OwnerId) -> Result<(), OwnerError> {
        self.inner.begin_owner_close(owner)
    }

    pub(crate) fn begin_owner_recovery_close_internal(
        &mut self,
        owner: OwnerId,
    ) -> Result<(), OwnerError> {
        self.inner.begin_owner_recovery_close(owner)
    }

    pub(crate) fn begin_final_exit_owner_close_internal(
        &mut self,
        owner: OwnerId,
    ) -> Result<(), OwnerError> {
        self.inner
            .require_lifecycle_final_exit()
            .expect("final-exit owner cleanup requires the permanent FinalExit gate");
        let owners = self
            .inner
            .owners
            .borrow_mut()
            .begin_final_exit_close_subtree(owner)?;
        self.inner.entities.borrow_mut().fence_owners(&owners);
        self.inner.begin_async_owner_close(&owners);
        Ok(())
    }

    pub(crate) fn poll_owner_quiescence_internal(
        &mut self,
        owner: OwnerId,
    ) -> Result<QuiescenceProof, OwnerError> {
        self.inner.reap_acknowledged_async_work();
        let owners = self
            .inner
            .owners
            .borrow()
            .closing_subtree_postorder(owner)?;
        let poll = self.inner.task_groups.borrow_mut().poll(
            owner,
            &owners,
            &self.inner.tasks.borrow(),
            &self.inner.subscriptions.borrow(),
        );
        match poll {
            QuiescencePoll::Ready(proof) => Ok(proof),
            QuiescencePoll::Pending => Err(OwnerError::QuiescencePending { owner }),
            QuiescencePoll::TimedOut(reason) => {
                self.inner.request_restart(reason);
                Err(OwnerError::QuiescenceTimedOut { owner })
            }
        }
    }

    pub(crate) fn preflight_owner_close(&self, owner: OwnerId) -> Result<(), OwnerError> {
        let owners = self
            .inner
            .owners
            .borrow()
            .closing_subtree_postorder(owner)?;
        let entity_carriers = self
            .inner
            .entities
            .borrow()
            .carrier_ids_for_owners(&owners)
            .map_err(|owner| OwnerError::BusyCode { owner })?;
        self.inner
            .preflight_owner_teardown(owner, &owners, &entity_carriers)
    }

    pub(crate) fn preflight_immediate_owner_close_internal(
        &self,
        owner: OwnerId,
    ) -> Result<Vec<OwnerId>, OwnerError> {
        if owner == self.owner() {
            return Err(OwnerError::RootOwner);
        }
        let owners = self.inner.owners.borrow().subtree_postorder(owner)?;
        for candidate in &owners {
            match self.owner_state(*candidate)? {
                OwnerState::Open => {}
                OwnerState::Closing => {
                    return Err(OwnerError::Closing { owner: *candidate });
                }
                OwnerState::Poisoned => {
                    return Err(OwnerError::Poisoned { owner: *candidate });
                }
            }
        }
        if !self.inner.tasks.borrow().ids_for_owners(&owners).is_empty()
            || !self
                .inner
                .subscriptions
                .borrow()
                .ids_for_owners(&owners)
                .is_empty()
        {
            return Err(OwnerError::QuiescencePending { owner });
        }
        let entity_carriers = self
            .inner
            .entities
            .borrow()
            .carrier_ids_for_owners(&owners)
            .map_err(|owner| OwnerError::BusyCode { owner })?;
        self.inner
            .preflight_owner_teardown(owner, &owners, &entity_carriers)?;
        Ok(owners)
    }

    pub(crate) fn poll_immediate_owner_quiescence_internal(
        &mut self,
        owner: OwnerId,
    ) -> Result<QuiescenceProof, OwnerError> {
        let owners = self
            .inner
            .owners
            .borrow()
            .closing_subtree_postorder(owner)?;
        match self.inner.task_groups.borrow_mut().poll(
            owner,
            &owners,
            &self.inner.tasks.borrow(),
            &self.inner.subscriptions.borrow(),
        ) {
            QuiescencePoll::Ready(proof) => Ok(proof),
            QuiescencePoll::Pending => Err(OwnerError::QuiescencePending { owner }),
            QuiescencePoll::TimedOut(reason) => {
                self.inner.request_restart(reason);
                Err(OwnerError::QuiescenceTimedOut { owner })
            }
        }
    }

    pub(crate) fn finish_owner_close_internal(
        &mut self,
        owner: OwnerId,
        proof: QuiescenceProof,
    ) -> Result<(), OwnerError> {
        let mut entities = Vec::new();
        self.inner.finish_owner_close(owner, proof, &mut entities)
    }

    #[doc(hidden)]
    pub fn begin_frame(
        &self,
        origin: CodeOrigin,
        label: &'static str,
    ) -> Result<CodeLease, UserDispatchError> {
        self.reject_extension_origin(origin)?;
        self.enter_user_code(origin, CodeCarrierKind::FrameLocal, label)
    }

    /// Binds a frame-local value to the runtime carrier that accounts for its code lifetime.
    #[doc(hidden)]
    pub fn bind_frame_carrier<T>(
        &self,
        origin: CodeOrigin,
        label: &'static str,
        value: T,
    ) -> Result<FrameCodeCarrier<T>, UserDispatchError> {
        self.begin_frame(origin, label)
            .map(|lease| FrameCodeCarrier::new(lease, value))
    }

    /// Registers one process-hosted legacy driver blocker before that driver becomes reachable.
    ///
    /// The frozen runner generation can leak generic driver state, process-global callbacks,
    /// detached listener threads, and browser callbacks beyond the Rust runner object. No runner
    /// destructor can therefore authenticate complete cleanup. This registration deliberately
    /// discards local unregister authority, leaving one named blocker until that runtime is dropped;
    /// a process-wide gate also rejects every later runtime for the rest of the process lifetime.
    /// Target hosts delete this seam together with the old runner stack in U20.
    #[doc(hidden)]
    pub fn register_legacy_host_epoch_blocker(&self, label: &'static str) {
        LEGACY_PROCESS_HOST_CODE_LIVE.store(true, Ordering::Release);
        if self
            .inner
            .legacy_host_epoch_blocker_registered
            .replace(true)
        {
            return;
        }
        let lease = self.inner.register_static_code(
            self.origin(),
            CodeCarrierKind::ExternalRegistration,
            label,
        );
        lease.retain_until_runtime_drop();
    }

    /// Starts one root-owned lexical frame scope before any fallible UI preparation.
    ///
    /// The caller must keep the returned scope outside a `catch_unwind` boundary that consumes all
    /// protected inputs and temporaries. A caught panic must call `FrameCodeScope::fail_closed`
    /// before resuming the original payload.
    #[doc(hidden)]
    pub fn begin_frame_code_scope(
        &self,
        label: &'static str,
        panic_reason: RuntimeRestartReason,
    ) -> FrameCodeScope {
        let lease =
            self.inner
                .register_static_code(self.origin(), CodeCarrierKind::FrameLocal, label);
        let owner_reap_deferral = self.inner.defer_owner_reaping_owned(false);
        let first_fault = self.inner.reserve_unwind_first_fault(panic_reason.clone());
        FrameCodeScope::new(lease, owner_reap_deferral, first_fault, panic_reason)
    }

    pub(crate) fn enter_user_code(
        &self,
        origin: CodeOrigin,
        kind: CodeCarrierKind,
        label: &'static str,
    ) -> Result<CodeLease, UserDispatchError> {
        self.require_user_dispatch_open()?;
        self.inner
            .owners
            .borrow()
            .validate_user_origin(origin, self.code_epoch())?;
        Ok(self.inner.register_static_code(origin, kind, label))
    }

    pub fn census(&self) -> Census<'_> {
        Census::new(&self.inner.census)
    }

    pub fn check_epoch_empty(&self, epoch: CodeEpoch) -> Result<(), EpochCensusError> {
        if let Some(error) = EpochCensusError::from_ledger(epoch, &self.inner.census.borrow()) {
            return Err(error);
        }
        if LEGACY_PROCESS_HOST_CODE_LIVE.load(Ordering::Acquire) {
            return Err(EpochCensusError::legacy_process_host_code_live(epoch));
        }
        let blockers = self.ui_epoch_blocker_census();
        if !blockers.is_empty() {
            return Err(EpochCensusError::ui_epoch_blockers_live(
                epoch,
                blockers.legacy_global_value_count(),
                blockers.legacy_model_count(),
                blockers.active_drag_payload_count(),
            ));
        }
        Ok(())
    }

    // U10 will replace this proof seam with a single-use patch transaction capability.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn advance_code_epoch_after_zero(&mut self) -> Result<CodeEpoch, EpochAdvanceError> {
        let current = self.code_epoch();
        self.check_epoch_empty(current)?;
        if !self.inner.resources.borrow().can_advance_epoch(current) {
            return Err(EpochAdvanceError::TypedResourcesLive { epoch: current });
        }
        if !self.inner.resource_dependencies.borrow().is_empty() {
            return Err(EpochAdvanceError::ResourceDependenciesLive { epoch: current });
        }
        self.inner
            .owners
            .borrow()
            .validate_kernel_epoch_rebase(current)?;
        let next = current.checked_next()?;

        self.inner
            .resources
            .borrow_mut()
            .advance_epoch(current, next);
        self.inner
            .owners
            .borrow_mut()
            .rebase_kernel_epoch(current, next);
        self.legacy_element_state_types.advance_code_epoch();
        self.inner.epoch.set(next);
        Ok(next)
    }

    pub fn new_entity<T: 'static>(
        &mut self,
        value: T,
    ) -> Result<Entity<T>, Box<RejectedEntity<T>>> {
        let lifetime_domain = self.owner();
        self.create_entity_in_lifetime_domain(lifetime_domain, value)
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn new_lifecycle_root_entity<T: 'static>(
        &mut self,
        value: T,
    ) -> Result<(Entity<T>, OwnerId), Box<RejectedEntity<T>>> {
        self.new_lifecycle_root_entity_in_lifetime_domain(self.owner(), value)
    }

    pub(crate) fn new_lifecycle_root_entity_in_lifetime_domain<T: 'static>(
        &mut self,
        lifetime_domain: OwnerId,
        value: T,
    ) -> Result<(Entity<T>, OwnerId), Box<RejectedEntity<T>>> {
        let mut value = FailClosedApplicationTransfer::new(value);
        if let Err(error) = self.require_entity_allocation_admission(lifetime_domain) {
            return Err(Box::new(RejectedEntity::new(error, value.take())));
        }
        self.create_entity_candidate_in_lifetime_domain_after_admission(
            lifetime_domain,
            value.take(),
        )
    }

    /// Return a uniquely owned initial root value after a failed lifecycle intake.
    ///
    /// This is intentionally narrower than ordinary Entity release. It requires the candidate to
    /// be the only strong lease, have no live placement, and have a quiescent owner subtree. A
    /// clean result proves that the typed-state carrier and Entity owner were retired without
    /// dropping the user value. Any cleanup uncertainty returns the value with a recovery
    /// disposition instead of claiming a reversible rejection.
    #[doc(hidden)]
    pub(crate) fn reclaim_initial_entity<T: Any>(&mut self, entity: Entity<T>) -> EntityReclaim<T> {
        let mut entity = FailClosedApplicationTransfer::new(entity);
        let entity_id = entity.get().id();
        let preflight = catch_unwind(AssertUnwindSafe(|| -> Result<_, EntityReclaimError> {
            if !entity.get().lease_authority_is_exclusive() {
                return Err(EntityReclaimError::LeaseNotUnique);
            }
            if self
                .runtime()
                .window_publications
                .borrow()
                .has_placements_for_entity(entity_id)
            {
                return Err(EntityReclaimError::WindowPlacementLive);
            }

            let origin = self
                .runtime()
                .entity_origin(entity_id)
                .map_err(EntityReclaimError::from)?;
            let owner = origin.owner();
            let owners = self
                .preflight_immediate_owner_close_internal(owner)
                .map_err(EntityError::from)
                .map_err(EntityReclaimError::from)?;
            let entity_carriers = self
                .runtime()
                .entities
                .borrow()
                .carrier_ids_for_owners(&owners)
                .map_err(|owner| EntityError::from(OwnerError::BusyCode { owner }))
                .map_err(EntityReclaimError::from)?;
            if entity_carriers.len() != 1 {
                return Err(EntityReclaimError::Entity(
                    OwnerError::ActiveCarriers { owner }.into(),
                ));
            }
            Ok((origin, owner, entity_carriers))
        }));
        let (origin, owner, entity_carriers) = match preflight {
            Ok(Ok(preflight)) => preflight,
            Ok(Err(error)) => {
                return EntityReclaim::StillOwned {
                    entity: entity.take(),
                    error,
                };
            }
            Err(panic) => {
                let _ = dispose_panic_payload(panic);
                let reason = self.runtime().request_restart_no_unwind(
                    RuntimeRestartReason::AsyncWorkAccounting {
                        owner: self.owner(),
                    },
                );
                return EntityReclaim::StillOwned {
                    entity: entity.take(),
                    error: EntityReclaimError::Entity(EntityError::Runtime(
                        RuntimeEntryError::RestartPending { reason },
                    )),
                };
            }
        };

        let lease = match entity.take().try_into_lease() {
            Ok(lease) => lease,
            Err(entity) => {
                return EntityReclaim::StillOwned {
                    entity,
                    error: EntityReclaimError::LeaseNotUnique,
                };
            }
        };
        let mut lease = FailClosedApplicationTransfer::<EntityLease>::new(lease);
        let removed = match catch_unwind(AssertUnwindSafe(|| {
            self.runtime()
                .entities
                .borrow_mut()
                .remove_live_for_reclaim::<T>(entity_id)
        })) {
            Ok(Ok(removed)) => removed,
            Ok(Err(error)) => {
                let entity = Entity::from_lease(lease.take());
                return EntityReclaim::StillOwned {
                    entity,
                    error: error.into(),
                };
            }
            Err(panic) => {
                let _ = dispose_panic_payload(panic);
                let reason = self
                    .runtime()
                    .request_restart_no_unwind(RuntimeRestartReason::AsyncWorkAccounting { owner });
                let entity = Entity::from_lease(lease.take());
                return EntityReclaim::StillOwned {
                    entity,
                    error: EntityReclaimError::Entity(EntityError::Runtime(
                        RuntimeEntryError::RestartPending { reason },
                    )),
                };
            }
        };
        let mut removed = FailClosedApplicationTransfer::new(removed);
        // The store entry is gone before owner fencing starts. From this point onward no failure
        // may reconstruct an ordinary Entity lease; the typed value is the only transferable
        // authority and every uncertain cleanup result is recovery-required.
        let mut recovery_reason = None;
        if let Err(panic) = catch_unwind(AssertUnwindSafe(|| drop(lease.take()))) {
            let _ = dispose_panic_payload(panic);
            recovery_reason = Some(RuntimeRestartReason::AsyncWorkAccounting { owner });
        }

        debug_assert_eq!(removed.get().origin, origin);
        debug_assert_eq!(entity_carriers.as_slice(), [removed.get().carrier]);
        let removed = removed.take();
        let carrier = removed.carrier;
        let value = match removed.value.downcast::<T>() {
            Ok(value) => *value,
            Err(value) => {
                std::mem::forget(value);
                self.runtime()
                    .request_restart_no_unwind(RuntimeRestartReason::AsyncWorkAccounting { owner });
                panic!("EntityStore::remove_for_reclaim returned the wrong root value type");
            }
        };
        let mut value = FailClosedApplicationTransfer::new(value);

        if let Err(panic) = catch_unwind(AssertUnwindSafe(|| {
            self.runtime()
                .resource_dependencies
                .borrow_mut()
                .remove(entity_id);
        })) {
            let _ = dispose_panic_payload(panic);
            recovery_reason = Some(RuntimeRestartReason::AsyncWorkAccounting { owner });
        }

        match catch_unwind(AssertUnwindSafe(|| {
            self.runtime().unregister_carrier(carrier)
        })) {
            Ok(Ok(())) => {}
            Ok(Err(_)) => {
                recovery_reason = Some(RuntimeRestartReason::AsyncWorkAccounting { owner });
            }
            Err(panic) => {
                let _ = dispose_panic_payload(panic);
                recovery_reason = Some(RuntimeRestartReason::AsyncWorkAccounting { owner });
            }
        }

        if recovery_reason.is_none() {
            match catch_unwind(AssertUnwindSafe(|| self.begin_owner_close_internal(owner))) {
                Ok(Ok(())) => {}
                Ok(Err(_)) => {
                    recovery_reason = Some(RuntimeRestartReason::AsyncWorkAccounting { owner });
                }
                Err(panic) => {
                    let _ = dispose_panic_payload(panic);
                    recovery_reason = Some(RuntimeRestartReason::AsyncWorkAccounting { owner });
                }
            }
        }

        if recovery_reason.is_none() {
            match catch_unwind(AssertUnwindSafe(|| {
                self.poll_immediate_owner_quiescence_internal(owner)
            })) {
                Ok(Ok(proof)) => {
                    match catch_unwind(AssertUnwindSafe(|| {
                        self.finish_owner_close_internal(owner, proof)
                    })) {
                        Ok(Ok(())) => {}
                        Ok(Err(_)) => {
                            recovery_reason =
                                Some(RuntimeRestartReason::AsyncWorkAccounting { owner });
                        }
                        Err(panic) => {
                            let _ = dispose_panic_payload(panic);
                            recovery_reason =
                                Some(RuntimeRestartReason::AsyncWorkAccounting { owner });
                        }
                    }
                }
                Ok(Err(_)) => {
                    recovery_reason = Some(RuntimeRestartReason::AsyncWorkAccounting { owner });
                }
                Err(panic) => {
                    let _ = dispose_panic_payload(panic);
                    recovery_reason = Some(RuntimeRestartReason::AsyncWorkAccounting { owner });
                }
            }
        }

        if let Some(reason) = recovery_reason {
            let reason = self.runtime().request_restart_no_unwind(reason);
            EntityReclaim::RecoveryRequired {
                value: value.take(),
                owner,
                reason,
            }
        } else {
            EntityReclaim::Returned(value.take())
        }
    }

    pub(crate) fn poll_lifecycle_entity_owner_retirement(
        &mut self,
        owner: OwnerId,
    ) -> Result<bool, OwnerError> {
        self.inner.reap_pending_owner_closures();
        match self.owner_state(owner) {
            Err(OwnerError::Stale { .. }) => Ok(true),
            Ok(OwnerState::Closing) => Ok(false),
            Ok(OwnerState::Open) => Err(OwnerError::NotClosing { owner }),
            Ok(OwnerState::Poisoned) => Err(OwnerError::Poisoned { owner }),
            Err(error) => Err(error),
        }
    }

    pub(crate) fn begin_lifecycle_final_exit(&self) -> LifecycleFinalExitGateState {
        self.inner.begin_lifecycle_final_exit()
    }

    pub(crate) fn try_lifecycle_runtime_shutdown_state(
        &self,
        receipt: &LifecycleExtensionShutdownReceipt,
    ) -> Option<LifecycleRuntimeShutdownState> {
        let extensions = self.inner.extensions.try_borrow().ok()?;
        let extension_ledger = extensions.lifecycle_shutdown_state();
        let census = self.inner.census.try_borrow().ok()?;
        let owners = self.inner.owners.try_borrow().ok()?;
        let window_ui_products = self.inner.window_ui_products.try_borrow().ok()?;
        let window_publications = self.inner.window_publications.try_borrow().ok()?;
        let window_subscriptions = self.inner.window_subscriptions.try_borrow().ok()?;
        let extension_transactions = self.inner.extension_transactions.try_borrow().ok()?;
        let scope_factories = self.inner.scope_factories.try_borrow().ok()?;
        let tasks = self.inner.tasks.try_borrow().ok()?;
        let subscriptions = self.inner.subscriptions.try_borrow().ok()?;
        let pending_owner_reaps = self.inner.pending_owner_reaps.try_borrow().ok()?;
        let departing_extension_owners = receipt
            .departing_owners()
            .iter()
            .filter(|owner| owners.state(**owner).is_ok())
            .count();
        let extension_owner_carriers = receipt
            .departing_owners()
            .iter()
            .filter(|owner| census.has_owner(**owner))
            .count();
        let (window_binding_forward, window_binding_reverse, window_bindings_bijective) =
            window_publications.binding_state();
        Some(LifecycleRuntimeShutdownState {
            window_ui_products: window_ui_products.len(),
            window_publications: window_publications.publication_count(),
            window_placements: window_publications.placement_count(),
            window_heads: window_publications.head_count(),
            window_binding_forward,
            window_binding_reverse,
            window_bindings_bijective,
            managed_windows: window_publications.managed_window_count(),
            ui_authority_attached: window_publications.ui_authority_attached(),
            window_subscriptions: window_subscriptions.lifecycle_shutdown_state(),
            pending_ui_window_shutdown: self.pending_ui_window_shutdown.is_some(),
            pending_future_scope_open: self.pending_future_scope_open.is_some(),
            pending_extension_scope_close: self.pending_extension_scope_close.is_some(),
            extension_graph_entries: extension_ledger.graph_extensions,
            extension_topology_entries: extension_ledger.topology_entries,
            extension_owner_mappings: extension_ledger.owner_mappings,
            extension_capability_sets: extension_ledger.activated_capability_sets,
            extension_root_sessions: extension_ledger.root_sessions,
            extension_child_sessions: extension_ledger.child_sessions,
            extension_root_reverse_owner_mappings: extension_ledger.root_reverse_owner_mappings,
            extension_child_reverse_owner_mappings: extension_ledger.child_reverse_owner_mappings,
            extension_child_scope_mappings: extension_ledger.child_scope_mappings,
            extension_child_extension_mappings: extension_ledger.child_extension_mappings,
            extension_scope_factories: scope_factories.entry_count(),
            extension_transactions: extension_transactions.len(),
            extension_owners: owners.count_kind(OwnerKind::Extension),
            departing_extension_owners,
            extension_owner_carriers,
            tasks: tasks.len(),
            subscriptions: subscriptions.len(),
            pending_owner_reaps: pending_owner_reaps.len(),
        })
    }

    pub(crate) fn try_lifecycle_window_ui_state(&self) -> Option<LifecycleWindowUiShutdownState> {
        let products = self.inner.window_ui_products.try_borrow().ok()?.len();
        let publications = self.inner.window_publications.try_borrow().ok()?;
        let subscriptions = self.inner.window_subscriptions.try_borrow().ok()?;
        let (binding_forward, binding_reverse, bindings_bijective) = publications.binding_state();
        Some(LifecycleWindowUiShutdownState {
            products,
            publications: publications.publication_count(),
            placements: publications.placement_count(),
            heads: publications.head_count(),
            binding_forward,
            binding_reverse,
            bindings_bijective,
            managed_windows: publications.managed_window_count(),
            ui_authority_attached: publications.ui_authority_attached(),
            window_subscriptions: subscriptions.lifecycle_shutdown_state(),
            pending_ui_window_shutdown: self.pending_ui_window_shutdown.is_some(),
            pending_extension_scope_close: self.pending_extension_scope_close.is_some(),
        })
    }

    pub(crate) fn lifecycle_owner_subtrees_postorder(
        &self,
        roots: &[OwnerId],
    ) -> Result<Vec<OwnerId>, OwnerError> {
        self.inner.owners.borrow().subtrees_postorder(roots)
    }

    pub(crate) fn lifecycle_extension_owner_count(&self) -> usize {
        self.inner.owners.borrow().count_kind(OwnerKind::Extension)
    }

    pub(crate) fn try_new_entity_from_update<T: 'static>(
        &mut self,
        target_origin: CodeOrigin,
        execution_origin: CodeOrigin,
        value: T,
    ) -> Result<Entity<T>, Box<RejectedEntity<T>>> {
        let mut value = FailClosedApplicationTransfer::new(value);
        if let Err(error) = self.require_entity_allocation_admission(self.owner()) {
            return Err(Box::new(RejectedEntity::new(error, value.take())));
        }
        let lifetime_domain = match catch_unwind(AssertUnwindSafe(|| {
            self.resolve_entity_execution_lifetime_domain(target_origin, execution_origin)
        })) {
            Ok(Ok(lifetime_domain)) => lifetime_domain,
            Ok(Err(error)) => return Err(Box::new(RejectedEntity::new(error, value.take()))),
            Err(panic) => {
                let _ = dispose_panic_payload(panic);
                let reason = self.inner.request_restart_no_unwind(
                    RuntimeRestartReason::AsyncWorkAccounting {
                        owner: self.owner(),
                    },
                );
                return Err(Box::new(RejectedEntity::new(
                    EntityError::Runtime(RuntimeEntryError::RestartPending { reason }),
                    value.take(),
                )));
            }
        };
        self.create_entity_in_lifetime_domain_after_admission(lifetime_domain, value.take())
    }

    fn resolve_entity_execution_lifetime_domain(
        &self,
        target_origin: CodeOrigin,
        execution_origin: CodeOrigin,
    ) -> Result<OwnerId, EntityError> {
        let (
            target_domain,
            target_domain_kind,
            execution_domain,
            execution_domain_kind,
            lifetime_domain,
        ) = {
            let owners = self.inner.owners.borrow();
            owners.validate_user_origin(target_origin, self.code_epoch())?;
            owners.validate_user_origin(execution_origin, self.code_epoch())?;
            if owners.kind(target_origin.owner())? != OwnerKind::Entity {
                return Err(EntityError::InvalidAllocationTarget);
            }
            let target_domain = owners.lifetime_domain(target_origin.owner())?;
            let execution_domain = owners.lifetime_domain(execution_origin.owner())?;
            let target_domain_kind = owners.kind(target_domain)?;
            let execution_domain_kind = owners.kind(execution_domain)?;
            let lifetime_domain = owners
                .most_restrictive_comparable_lifetime_domain(
                    target_origin.owner(),
                    execution_origin.owner(),
                )?
                .ok_or(EntityError::IncomparableLifetimeDomains)?;
            (
                target_domain,
                target_domain_kind,
                execution_domain,
                execution_domain_kind,
                lifetime_domain,
            )
        };
        let extensions = self.inner.extensions.borrow();
        extensions.validate_session_admission(target_domain, target_domain_kind)?;
        extensions.validate_session_admission(execution_domain, execution_domain_kind)?;
        Ok(lifetime_domain)
    }

    pub(crate) fn bind_entity_work_target(
        &self,
        entity: EntityId,
        execution_origin: CodeOrigin,
    ) -> Result<EntityWorkTarget, EntityError> {
        let target_origin = self.entity_origin(entity)?;
        self.resolve_entity_execution_lifetime_domain(target_origin, execution_origin)?;
        Ok(EntityWorkTarget::new(entity, target_origin))
    }

    fn create_entity_in_lifetime_domain<T: 'static>(
        &mut self,
        lifetime_domain: OwnerId,
        value: T,
    ) -> Result<Entity<T>, Box<RejectedEntity<T>>> {
        let mut value = FailClosedApplicationTransfer::new(value);
        if let Err(error) = self.require_entity_allocation_admission(lifetime_domain) {
            return Err(Box::new(RejectedEntity::new(error, value.take())));
        }
        self.create_entity_in_lifetime_domain_after_admission(lifetime_domain, value.take())
    }

    fn require_entity_allocation_admission(
        &self,
        lifetime_domain: OwnerId,
    ) -> Result<(), EntityError> {
        match catch_unwind(AssertUnwindSafe(|| self.require_user_dispatch_open())) {
            Ok(Ok(())) => Ok(()),
            Ok(Err(error)) => Err(error.into()),
            Err(panic) => {
                let reason = self.inner.request_restart_no_unwind(
                    RuntimeRestartReason::AsyncWorkAccounting {
                        owner: lifetime_domain,
                    },
                );
                let _ = dispose_panic_payload(panic);
                Err(EntityError::Runtime(RuntimeEntryError::RestartPending {
                    reason,
                }))
            }
        }
    }

    fn create_entity_in_lifetime_domain_after_admission<T: 'static>(
        &mut self,
        lifetime_domain: OwnerId,
        value: T,
    ) -> Result<Entity<T>, Box<RejectedEntity<T>>> {
        self.create_entity_candidate_in_lifetime_domain_after_admission(lifetime_domain, value)
            .map(|(entity, _owner)| entity)
    }

    fn create_entity_candidate_in_lifetime_domain_after_admission<T: 'static>(
        &mut self,
        lifetime_domain: OwnerId,
        value: T,
    ) -> Result<(Entity<T>, OwnerId), Box<RejectedEntity<T>>> {
        let mut value = FailClosedApplicationTransfer::new(value);
        let epoch = self.code_epoch();
        let mut entities = match self.inner.entities.try_borrow_mut() {
            Ok(entities) => entities,
            Err(_) => {
                let reason = self.inner.request_restart_no_unwind(
                    RuntimeRestartReason::AsyncWorkAccounting {
                        owner: lifetime_domain,
                    },
                );
                return Err(Box::new(RejectedEntity::new(
                    EntityError::Runtime(RuntimeEntryError::RestartPending { reason }),
                    value.take(),
                )));
            }
        };
        let mut owners = match self.inner.owners.try_borrow_mut() {
            Ok(owners) => owners,
            Err(_) => {
                drop(entities);
                let reason = self.inner.request_restart_no_unwind(
                    RuntimeRestartReason::AsyncWorkAccounting {
                        owner: lifetime_domain,
                    },
                );
                return Err(Box::new(RejectedEntity::new(
                    EntityError::Runtime(RuntimeEntryError::RestartPending { reason }),
                    value.take(),
                )));
            }
        };
        debug_assert!(matches!(
            owners.kind(lifetime_domain),
            Ok(OwnerKind::Runtime | OwnerKind::Extension)
        ));
        let mut census = match self.inner.census.try_borrow_mut() {
            Ok(census) => census,
            Err(_) => {
                drop(owners);
                drop(entities);
                let reason = self.inner.request_restart_no_unwind(
                    RuntimeRestartReason::AsyncWorkAccounting {
                        owner: lifetime_domain,
                    },
                );
                return Err(Box::new(RejectedEntity::new(
                    EntityError::Runtime(RuntimeEntryError::RestartPending { reason }),
                    value.take(),
                )));
            }
        };
        let owner = match owners.create(OwnerKind::Entity, Some(lifetime_domain), epoch) {
            Ok(owner) => owner,
            Err(error) => {
                return Err(Box::new(RejectedEntity::new(error.into(), value.take())));
            }
        };
        let origin = CodeOrigin::new(owner, epoch);
        let carrier = census.register(
            origin,
            CodeCarrierKind::TypedState,
            std::any::type_name::<T>(),
        );
        let entity = entities.insert(value.take(), origin, carrier);
        Ok((
            Entity::new(Rc::downgrade(self.inner.runtime()), entity),
            owner,
        ))
    }

    pub fn take_changed_entities(&mut self) -> Vec<EntityId> {
        self.inner
            .changed_entities
            .borrow_mut()
            .take(&self.inner.entities.borrow())
    }

    pub fn entity_origin(&self, entity: EntityId) -> Result<CodeOrigin, EntityError> {
        self.inner.entity_origin(entity)
    }

    pub fn register_handler(
        &mut self,
        origin: CodeOrigin,
        route: HandlerRoute,
        mut handler: impl for<'a> FnMut(&mut HandlerCx<'a>) + 'static,
    ) -> Result<HandlerId, HandlerError> {
        Self::require_handler_protocol(route, HandlerProtocolId::UNIT)?;
        self.register_typed_handler::<(), ()>(origin, route, move |cx, ()| handler(cx))
    }

    pub fn register_typed_handler<P: 'static, R: 'static>(
        &mut self,
        origin: CodeOrigin,
        route: HandlerRoute,
        handler: impl for<'a> FnMut(&mut HandlerCx<'a>, P) -> R + 'static,
    ) -> Result<HandlerId, HandlerError> {
        if self.owner_kind(origin.owner())? == OwnerKind::Extension {
            return Err(HandlerError::ExtensionCapabilityRequired);
        }
        self.register_typed_handler_from(origin, route, handler)
    }

    pub fn register_fallible_typed_handler<P: 'static, R: 'static>(
        &mut self,
        origin: CodeOrigin,
        route: HandlerRoute,
        handler: impl for<'a> FnMut(&mut HandlerCx<'a>, P) -> Result<R, HandlerError> + 'static,
    ) -> Result<HandlerId, HandlerError> {
        if self.owner_kind(origin.owner())? == OwnerKind::Extension {
            return Err(HandlerError::ExtensionCapabilityRequired);
        }
        self.register_handler_value::<P, R>(origin, route, fallible_typed_handler_fn(handler))
    }

    pub fn register_entity_typed_handler<V: 'static, P: 'static, R: 'static>(
        &mut self,
        entity: EntityId,
        route: HandlerRoute,
        mut handler: impl for<'a> FnMut(&mut V, P, &mut crate::entity::UpdateCx<'a, V>) -> R + 'static,
    ) -> Result<HandlerId, HandlerError> {
        if route.target() != HandlerTarget::Entity(entity) {
            return Err(HandlerError::TargetMismatch);
        }
        let origin = self.entity_origin(entity)?;
        self.register_fallible_typed_handler(origin, route, move |cx, payload| {
            cx.update_target(|view, update_cx| handler(view, payload, update_cx))
        })
    }

    pub(crate) fn register_typed_handler_from<P: 'static, R: 'static>(
        &mut self,
        origin: CodeOrigin,
        route: HandlerRoute,
        handler: impl for<'a> FnMut(&mut HandlerCx<'a>, P) -> R + 'static,
    ) -> Result<HandlerId, HandlerError> {
        self.register_handler_value::<P, R>(origin, route, typed_handler_fn(handler))
    }

    #[cfg(test)]
    pub(crate) fn register_handler_from(
        &mut self,
        origin: CodeOrigin,
        route: HandlerRoute,
        mut handler: impl for<'a> FnMut(&mut HandlerCx<'a>) + 'static,
    ) -> Result<HandlerId, HandlerError> {
        Self::require_handler_protocol(route, HandlerProtocolId::UNIT)?;
        self.register_typed_handler_from::<(), ()>(origin, route, move |cx, ()| handler(cx))
    }

    pub(crate) fn register_extension_handler_from(
        &mut self,
        origin: CodeOrigin,
        route: HandlerRoute,
        entry: ExtensionActivationEntry,
        mut handler: impl for<'a> FnMut(&mut HandlerCx<'a>) -> Result<(), HandlerError> + 'static,
    ) -> Result<HandlerId, HandlerError> {
        Self::require_handler_protocol(route, HandlerProtocolId::UNIT)?;
        entry.require(self)?;
        self.register_handler_value_after_admission::<(), ()>(
            origin,
            route,
            fallible_typed_handler_fn(move |cx, ()| handler(cx)),
        )
    }

    fn register_handler_value<P: 'static, R: 'static>(
        &mut self,
        origin: CodeOrigin,
        route: HandlerRoute,
        handler: HandlerFn,
    ) -> Result<HandlerId, HandlerError> {
        self.require_user_dispatch_open()?;
        self.register_handler_value_after_admission::<P, R>(origin, route, handler)
    }

    fn register_handler_value_after_admission<P: 'static, R: 'static>(
        &mut self,
        origin: CodeOrigin,
        route: HandlerRoute,
        handler: HandlerFn,
    ) -> Result<HandlerId, HandlerError> {
        self.inner
            .owners
            .borrow()
            .validate_user_origin(origin, self.code_epoch())?;
        self.inner.validate_handler_target(route.target())?;

        let carrier = self
            .inner
            .register_carrier(origin, CodeCarrierKind::CodeRegistry, "handler");
        let slot = self.inner.handlers.borrow_mut().insert(
            handler,
            origin,
            HandlerMetadata::new::<P, R>(route),
            carrier,
        );
        Ok(HandlerId::new(origin, slot))
    }

    pub fn replace_typed_handler<P: 'static, R: 'static>(
        &mut self,
        old_handler: HandlerId,
        origin: CodeOrigin,
        route: HandlerRoute,
        handler: impl for<'a> FnMut(&mut HandlerCx<'a>, P) -> R + 'static,
    ) -> Result<HandlerId, HandlerError> {
        self.require_user_dispatch_open()?;
        self.inner.validate_handler_origin(old_handler)?;
        if self.owner_kind(old_handler.origin().owner())? == OwnerKind::Extension
            || self.owner_kind(origin.owner())? == OwnerKind::Extension
        {
            return Err(HandlerError::ExtensionCapabilityRequired);
        }
        self.inner
            .owners
            .borrow()
            .validate_user_origin(origin, self.code_epoch())?;
        self.inner.validate_handler_target(route.target())?;

        let (old_origin, old_metadata) = self
            .inner
            .handlers
            .borrow()
            .resolve(old_handler.slot)
            .map_err(|error| match error {
                TakeCodeError::Stale => HandlerError::Stale {
                    handler: old_handler,
                },
                TakeCodeError::Busy => HandlerError::Busy,
            })?;
        if old_origin != old_handler.origin() {
            return Err(HandlerError::Stale {
                handler: old_handler,
            });
        }
        old_metadata.require_direct()?;
        Self::validate_handler_route(old_metadata.route(), route)?;
        old_metadata.validate_signature::<P, R>()?;

        let carrier = self
            .inner
            .register_carrier(origin, CodeCarrierKind::CodeRegistry, "handler");
        let replacement = typed_handler_fn(handler);
        let removed = self.inner.handlers.borrow_mut().remove(old_handler.slot);
        let old_entry = match removed {
            Ok(old_entry) => old_entry,
            Err(source_error) => {
                let mut first_panic = None;
                let outcome = self.inner.drop_carrier_value(
                    origin,
                    carrier,
                    replacement,
                    OwnerReapPolicy::AfterSuccessfulRelease,
                );
                self.inner.remember_carrier_teardown(
                    origin,
                    outcome,
                    CarrierDropFaultPolicy::RequestRestart,
                    &mut first_panic,
                );
                resume_first_panic(first_panic);
                return Err(match source_error {
                    TakeCodeError::Stale => HandlerError::Stale {
                        handler: old_handler,
                    },
                    TakeCodeError::Busy => HandlerError::Busy,
                });
            }
        };

        let old_drop = self.inner.drop_carrier_value(
            old_entry.origin,
            old_entry.carrier,
            old_entry.value,
            OwnerReapPolicy::Deferred,
        );
        if !old_drop.is_released() {
            let old_had_panic = matches!(
                old_drop,
                CarrierTeardownOutcome::ValueDropPanicked(_)
                    | CarrierTeardownOutcome::OwnerReapPanicked(_)
            );
            let mut first_panic = None;
            self.inner.remember_carrier_teardown(
                old_entry.origin,
                old_drop,
                CarrierDropFaultPolicy::RequestRestart,
                &mut first_panic,
            );
            let cleanup = self.inner.drop_carrier_value(
                origin,
                carrier,
                replacement,
                OwnerReapPolicy::Deferred,
            );
            self.inner.remember_carrier_teardown(
                origin,
                cleanup,
                CarrierDropFaultPolicy::RequestRestart,
                &mut first_panic,
            );
            if old_had_panic {
                resume_first_panic(first_panic);
                unreachable!("a captured carrier panic must resume unwinding");
            }
            if let Some(cleanup_panic) = first_panic {
                let _ = dispose_panic_payload(cleanup_panic);
            }
            let error = self
                .require_user_dispatch_open()
                .expect_err("a carrier accounting fault must close user dispatch");
            return Err(error.into());
        }

        if let Err(primary_panic) = catch_unwind(AssertUnwindSafe(|| {
            self.inner.reap_pending_owner_closures()
        })) {
            self.inner
                .record_unattributed_owner_reap_fault(old_entry.origin.owner());
            let mut first_panic = Some(primary_panic);
            let cleanup = self.inner.drop_carrier_value(
                origin,
                carrier,
                replacement,
                OwnerReapPolicy::Deferred,
            );
            self.inner.remember_carrier_teardown(
                origin,
                cleanup,
                CarrierDropFaultPolicy::RequestRestart,
                &mut first_panic,
            );
            resume_first_panic(first_panic);
            unreachable!("the owner-reaper panic must remain the replacement primary");
        }

        let commit_validation = (|| -> Result<(), HandlerError> {
            self.require_user_dispatch_open()?;
            if self.owner_kind(origin.owner())? == OwnerKind::Extension {
                return Err(HandlerError::ExtensionCapabilityRequired);
            }
            self.inner
                .owners
                .borrow()
                .validate_user_origin(origin, self.code_epoch())?;
            self.inner.validate_handler_target(route.target())?;
            Ok(())
        })();
        if let Err(error) = commit_validation {
            let mut first_panic = None;
            let outcome = self.inner.drop_carrier_value(
                origin,
                carrier,
                replacement,
                OwnerReapPolicy::AfterSuccessfulRelease,
            );
            self.inner.remember_carrier_teardown(
                origin,
                outcome,
                CarrierDropFaultPolicy::RequestRestart,
                &mut first_panic,
            );
            resume_first_panic(first_panic);
            return Err(error);
        }

        let slot = self.inner.handlers.borrow_mut().insert(
            replacement,
            origin,
            HandlerMetadata::new::<P, R>(route),
            carrier,
        );
        let new_handler = HandlerId::new(origin, slot);
        Ok(new_handler)
    }

    pub fn invoke_handler(
        &mut self,
        handler: HandlerId,
        route: HandlerRoute,
    ) -> Result<(), HandlerError> {
        Self::require_handler_protocol(route, HandlerProtocolId::UNIT)?;
        self.invoke_typed_handler::<(), ()>(handler, route, ())
    }

    pub fn invoke_typed_handler<P: 'static, R: 'static>(
        &mut self,
        handler: HandlerId,
        route: HandlerRoute,
        payload: P,
    ) -> Result<R, HandlerError> {
        let scope = self.app_scope();
        self.invoke_typed_handler_in_scope(handler, route, scope, payload)
    }

    pub fn invoke_typed_handler_in_scope<P: 'static, R: 'static>(
        &mut self,
        handler: HandlerId,
        route: HandlerRoute,
        scope: ScopeId,
        payload: P,
    ) -> Result<R, HandlerError> {
        self.invoke_typed_handler_in_scope_admitted(handler, route, scope, payload)
    }

    pub(crate) fn invoke_typed_handler_in_scope_admitted<P: 'static, R: 'static>(
        &mut self,
        handler: HandlerId,
        route: HandlerRoute,
        scope: ScopeId,
        payload: P,
    ) -> Result<R, HandlerError> {
        self.invoke_typed_handler_in_scope_with_binding(handler, route, scope, None, None, payload)
    }

    pub(crate) fn invoke_window_typed_handler_admitted<P: 'static, R: 'static>(
        &mut self,
        handler: HandlerId,
        route: HandlerRoute,
        scope: ScopeId,
        binding: crate::window_publication::WindowHandlerBinding,
        payload: P,
    ) -> Result<R, HandlerError> {
        self.invoke_typed_handler_in_scope_with_binding(
            handler,
            route,
            scope,
            Some(binding),
            None,
            payload,
        )
    }

    pub(crate) fn invoke_window_typed_handler_admitted_with_recovery<P: 'static, R: 'static>(
        &mut self,
        handler: HandlerId,
        route: HandlerRoute,
        scope: ScopeId,
        binding: crate::window_publication::WindowHandlerBinding,
        recovery: crate::ui_integration::HandlerRuntimeFailureReporter,
        payload: P,
    ) -> Result<R, HandlerError> {
        self.invoke_typed_handler_in_scope_with_binding(
            handler,
            route,
            scope,
            Some(binding),
            Some(recovery),
            payload,
        )
    }

    fn invoke_typed_handler_in_scope_with_binding<P: 'static, R: 'static>(
        &mut self,
        handler: HandlerId,
        route: HandlerRoute,
        scope: ScopeId,
        binding: Option<crate::window_publication::WindowHandlerBinding>,
        recovery: Option<crate::ui_integration::HandlerRuntimeFailureReporter>,
        payload: P,
    ) -> Result<R, HandlerError> {
        self.require_user_dispatch_open()?;
        let origin = handler.origin();
        self.inner.validate_handler_origin(handler)?;

        let mut entry = self
            .inner
            .handlers
            .borrow_mut()
            .take(handler.slot)
            .map_err(|error| match error {
                TakeCodeError::Stale => HandlerError::Stale { handler },
                TakeCodeError::Busy => HandlerError::Busy,
            })?;
        if entry.origin != origin {
            self.inner.restore_handler(handler, entry)?;
            return Err(HandlerError::Stale { handler });
        }
        if let Err(error) = Self::validate_handler_route(entry.metadata.route(), route) {
            self.inner.restore_handler(handler, entry)?;
            return Err(error);
        }
        let reachability = match binding {
            Some(binding) if binding.handler_id() == handler => {
                entry.metadata.require_window_binding(binding)
            }
            Some(_) => Err(HandlerError::WindowPublicationCapabilityRequired),
            None => entry.metadata.require_direct(),
        };
        if let Err(error) = reachability {
            self.inner.restore_handler(handler, entry)?;
            return Err(error);
        }
        if let Err(error) = entry.metadata.validate_signature::<P, R>() {
            self.inner.restore_handler(handler, entry)?;
            return Err(error);
        }
        if let Err(error) = self.inner.validate_handler_target(route.target()) {
            self.inner.restore_handler(handler, entry)?;
            return Err(error);
        }

        let runtime = Rc::clone(self.inner.runtime());
        let reap_deferral = runtime.defer_owner_reaping();
        let mut invocation = HandlerInvocation::new::<P, R>(route.protocol(), payload);
        let active = runtime.register_static_code(
            origin,
            CodeCarrierKind::ActiveExecution,
            "handler invocation",
        );
        let result = catch_unwind(AssertUnwindSafe(|| {
            let _active = active;
            let mut cx = HandlerCx::new(self, origin, route, scope, recovery);
            (entry.value)(&mut cx, &mut invocation)
        }));
        if result.is_err() {
            runtime.commit_innermost_unwind_first_fault_reservation();
        }
        let restored = catch_unwind(AssertUnwindSafe(|| runtime.restore_handler(handler, entry)));
        let (response, primary_panic) = match (result, restored) {
            (Ok(result), Ok(restored)) => (
                Some(
                    restored
                        .and(result)
                        .and_then(|()| invocation.take_response::<R>()),
                ),
                None,
            ),
            (Ok(_), Err(panic)) | (Err(panic), Ok(_)) => (None, Some(panic)),
            (Err(panic), Err(cleanup_panic)) => {
                // Preserve the callback panic as the primary failure. Dropping an arbitrary
                // secondary panic payload could itself panic and abort the process.
                std::mem::forget(cleanup_panic);
                (None, Some(panic))
            }
        };
        drop(reap_deferral);

        if let Some(primary_panic) = primary_panic {
            resume_unwind(primary_panic);
        }
        let reap = if runtime.require_user_dispatch_open().is_ok() {
            catch_unwind(AssertUnwindSafe(|| runtime.reap_pending_owner_closures()))
        } else {
            Ok(false)
        };
        let response = response.expect("a non-panicking handler invocation must return a response");
        match (response, reap) {
            (Ok(response), Ok(_)) => Ok(response),
            (Ok(_), Err(panic)) => {
                runtime.record_unattributed_owner_reap_fault(origin.owner());
                resume_unwind(panic)
            }
            (Err(error), Ok(_)) => Err(error),
            (Err(error), Err(panic)) => {
                runtime.record_unattributed_owner_reap_fault(origin.owner());
                let _ = dispose_panic_payload(panic);
                Err(error)
            }
        }
    }

    fn require_handler_protocol(
        route: HandlerRoute,
        expected: HandlerProtocolId,
    ) -> Result<(), HandlerError> {
        let actual = route.protocol();
        if actual == expected {
            Ok(())
        } else {
            Err(HandlerError::ProtocolMismatch { expected, actual })
        }
    }

    fn validate_handler_route(
        expected: HandlerRoute,
        actual: HandlerRoute,
    ) -> Result<(), HandlerError> {
        if expected.category() != actual.category() {
            return Err(HandlerError::CategoryMismatch);
        }
        if expected.target() != actual.target() {
            return Err(HandlerError::TargetMismatch);
        }
        if expected.protocol() != actual.protocol() {
            return Err(HandlerError::ProtocolMismatch {
                expected: expected.protocol(),
                actual: actual.protocol(),
            });
        }
        Ok(())
    }

    pub fn unregister_handler(&mut self, handler: HandlerId) -> Result<(), HandlerError> {
        self.require_user_dispatch_open()?;
        self.inner.validate_handler_origin(handler)?;
        if self.owner_kind(handler.origin().owner())? == OwnerKind::Extension {
            return Err(HandlerError::ExtensionCapabilityRequired);
        }
        let (origin, metadata) =
            self.inner
                .handlers
                .borrow()
                .resolve(handler.slot)
                .map_err(|error| match error {
                    TakeCodeError::Stale => HandlerError::Stale { handler },
                    TakeCodeError::Busy => HandlerError::Busy,
                })?;
        if origin != handler.origin() {
            return Err(HandlerError::Stale { handler });
        }
        metadata.require_direct()?;
        self.unregister_handler_from(handler)?;
        Ok(())
    }

    pub(crate) fn unregister_handler_from(
        &mut self,
        handler: HandlerId,
    ) -> Result<(), HandlerError> {
        self.inner.validate_handler_origin(handler)?;
        self.remove_handler_entry_for_runtime_cleanup(handler)
    }

    /// Remove one exact Handler entry during runtime-owned activation cleanup.
    ///
    /// A failed Extension session intentionally rejects normal origin admission. Cleanup still
    /// needs a narrow, already-attributed escape hatch so it can consume the exact slot it just
    /// registered without reopening author code or accepting a stale HandlerId.
    pub(crate) fn unregister_handler_for_runtime_cleanup(
        &mut self,
        handler: HandlerId,
    ) -> Result<(), HandlerError> {
        self.remove_handler_entry_for_runtime_cleanup(handler)
    }

    fn remove_handler_entry_for_runtime_cleanup(
        &mut self,
        handler: HandlerId,
    ) -> Result<(), HandlerError> {
        let entry = self
            .inner
            .handlers
            .borrow_mut()
            .remove(handler.slot)
            .map_err(|error| match error {
                TakeCodeError::Stale => HandlerError::Stale { handler },
                TakeCodeError::Busy => HandlerError::Busy,
            })?;
        if entry.origin != handler.origin() {
            self.inner.discard_unrestorable_handler(handler, entry);
            return Err(HandlerError::Stale { handler });
        }
        self.inner.drop_handler_entries(std::iter::once(entry));
        Ok(())
    }

    /// Configure the maximum time for owner quiescence.
    pub fn set_quiescence_timeout(&mut self, timeout: Duration) {
        self.inner.quiescence_timeout.set(timeout);
    }

    #[cfg(test)]
    pub(crate) fn expire_owner_quiescence_now_for_test(&self, owner: OwnerId) {
        self.inner.task_groups.borrow_mut().expire_owner_now(owner);
    }

    /// Return the next finite runtime teardown deadline that a host must schedule.
    pub fn next_quiescence_deadline(&self) -> Option<Instant> {
        let async_deadline = self.inner.task_groups.borrow().next_deadline();
        let extension_deadline = self.inner.extension_transactions.borrow().next_deadline();
        let activation_deadline = self.inner.extensions.borrow().next_activation_deadline();
        match (async_deadline, extension_deadline, activation_deadline) {
            (Some(async_deadline), Some(extension_deadline), Some(activation_deadline)) => Some(
                async_deadline
                    .min(extension_deadline)
                    .min(activation_deadline),
            ),
            (Some(async_deadline), Some(extension_deadline), None) => {
                Some(async_deadline.min(extension_deadline))
            }
            (Some(async_deadline), None, Some(activation_deadline)) => {
                Some(async_deadline.min(activation_deadline))
            }
            (None, Some(extension_deadline), Some(activation_deadline)) => {
                Some(extension_deadline.min(activation_deadline))
            }
            (Some(deadline), None, None)
            | (None, Some(deadline), None)
            | (None, None, Some(deadline)) => Some(deadline),
            (None, None, None) => None,
        }
    }

    /// Validate and dispatch one platform completion without exposing stale payloads.
    pub fn dispatch_platform_completion(
        &mut self,
        completion: PlatformCompletion,
        dispatch: impl FnOnce(&mut Application, CodeOrigin, AppWindowId, PlatformCompletionPayload),
    ) -> Result<(), RejectedPlatformCompletion> {
        let origin = completion.origin();
        if let Err(error) = self.require_user_dispatch_open() {
            return Err(RejectedPlatformCompletion::new(completion, error));
        }
        if let Err(error) = self.validate_origin(origin) {
            return Err(RejectedPlatformCompletion::new(completion, error));
        }

        let active = self.inner.register_static_code(
            origin,
            CodeCarrierKind::ActiveExecution,
            "platform completion dispatch",
        );
        let (origin, window, payload) = completion.into_parts();
        let result = catch_unwind(AssertUnwindSafe(|| dispatch(self, origin, window, payload)));
        match result {
            Ok(()) => {
                drop(active);
                Ok(())
            }
            Err(panic) => {
                self.inner.request_restart(
                    RuntimeRestartReason::PlatformCompletionDispatchPanicked {
                        owner: origin.owner(),
                    },
                );
                std::mem::forget(active);
                resume_unwind(panic)
            }
        }
    }

    #[doc(hidden)]
    pub fn register_task<T: Send + 'static>(
        &mut self,
        origin: CodeOrigin,
        label: &'static str,
    ) -> Result<(Task, TaskTicket<T>), TaskError> {
        if let Err(error) = self.reject_extension_origin(origin) {
            return Err(match error {
                OwnerError::ExtensionCapabilityRequired { .. } => {
                    TaskError::ExtensionCapabilityRequired
                }
                error => error.into(),
            });
        }
        self.register_task_from(origin, label)
    }

    pub(crate) fn register_task_from<T: Send + 'static>(
        &mut self,
        origin: CodeOrigin,
        label: &'static str,
    ) -> Result<(Task, TaskTicket<T>), TaskError> {
        self.require_user_dispatch_open()?;
        self.validate_origin_for_activation(origin)?;
        let carrier = self
            .inner
            .register_carrier(origin, CodeCarrierKind::AsyncWork, label);
        Ok(self
            .inner
            .tasks
            .borrow_mut()
            .register(origin, carrier, label))
    }

    pub(crate) fn cancel_task_from(&self, task: crate::task::TaskId) {
        if let Some(record) = self.inner.tasks.borrow().get(task) {
            record.cancel();
        }
    }

    /// Consume one completed Task result at a validated main-thread dispatch boundary.
    ///
    /// The callback receives `T` by value so non-`Clone` results can move directly into an Entity,
    /// Resource, or another owner-attributed runtime value. Any result retained after the callback
    /// returns must remain covered by such a runtime carrier.
    #[doc(hidden)]
    pub fn dispatch_task<T: Send + 'static>(
        &mut self,
        task: &Task,
        dispatch: impl FnOnce(&mut Application, T),
    ) -> Result<(), TaskError> {
        self.require_user_dispatch_open()?;
        let origin = self.inner.tasks.borrow().validate::<T>(task)?;
        self.validate_origin(origin)?;
        let active = self.inner.register_static_code(
            origin,
            CodeCarrierKind::ActiveExecution,
            "Task completion dispatch",
        );
        let (output, record) = self.inner.tasks.borrow_mut().take_completed(task)?;
        let runtime = Rc::clone(self.inner.runtime());
        let reap_deferral = runtime.defer_owner_reaping();
        let result = catch_unwind(AssertUnwindSafe(|| dispatch(self, output)));
        match result {
            Ok(()) => {
                let outcome = runtime.drop_task_record_deferred(record);
                let cleanup_released = outcome.is_released();
                let panic = outcome.into_panic();
                drop(reap_deferral);
                runtime.finish_compound_execution(active, cleanup_released, panic);
                Ok(())
            }
            Err(panic) => {
                runtime.request_restart(RuntimeRestartReason::TaskDispatchPanicked {
                    owner: origin.owner(),
                    task: task.id(),
                });
                // The callback may have moved the output into runtime-owned state or a panic
                // payload. Keep the original Task carrier fenced until the supervised restart.
                std::mem::forget(record);
                drop(reap_deferral);
                runtime.finish_compound_execution(active, false, Some(panic));
                unreachable!("a captured Task callback panic must resume")
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn register_subscription(
        &mut self,
        origin: CodeOrigin,
        label: &'static str,
    ) -> Result<(Subscription, SubscriptionTicket), SubscriptionError> {
        if let Err(error) = self.reject_extension_origin(origin) {
            return Err(match error {
                OwnerError::ExtensionCapabilityRequired { .. } => {
                    SubscriptionError::ExtensionCapabilityRequired
                }
                error => error.into(),
            });
        }
        self.register_subscription_from(origin, label)
    }

    #[cfg(test)]
    pub(crate) fn register_subscription_from(
        &mut self,
        origin: CodeOrigin,
        label: &'static str,
    ) -> Result<(Subscription, SubscriptionTicket), SubscriptionError> {
        self.require_user_dispatch_open()?;
        self.validate_origin_for_activation(origin)?;
        let carrier =
            self.inner
                .register_carrier(origin, CodeCarrierKind::ExternalRegistration, label);
        Ok(self
            .inner
            .subscriptions
            .borrow_mut()
            .register(origin, carrier, label))
    }

    pub(crate) fn register_window_subscription_from(
        &mut self,
        origin: CodeOrigin,
    ) -> Result<
        (
            Subscription,
            SubscriptionTicket,
            ManagedSubscriptionCapability,
        ),
        SubscriptionError,
    > {
        self.require_user_dispatch_open()?;
        self.validate_origin(origin)?;
        let carrier = self.inner.register_carrier(
            origin,
            CodeCarrierKind::ExternalRegistration,
            "Window publication Subscription source",
        );
        Ok(self.inner.subscriptions.borrow_mut().register_managed(
            origin,
            carrier,
            "Window publication Subscription source",
        ))
    }

    /// Consumes one source-bound registration proof while its exact committed reconstruction head
    /// remains current. This path deliberately admits `ExtensionClosing`; callers cannot supply a
    /// raw origin or detach the managed Subscription from its prepared Window source.
    pub(crate) fn register_exact_reconstruction_window_subscription(
        &mut self,
        registration: crate::window_publication::ExactReconstructionWindowSubscriptionRegistration,
    ) -> Result<
        crate::window_publication::RegisteredReconstructionWindowSubscriptionSource,
        crate::window_publication::WindowPublicationError,
    > {
        registration.validate(self.runtime())?;
        let origin = registration.origin();
        self.validate_origin(origin)?;
        let carrier = self.inner.register_carrier(
            origin,
            CodeCarrierKind::ExternalRegistration,
            "Extension reconstruction Window Subscription source",
        );
        let (subscription, ticket, capability) =
            self.inner.subscriptions.borrow_mut().register_managed(
                origin,
                carrier,
                "Extension reconstruction Window Subscription source",
            );
        Ok(registration.complete(subscription, ticket, capability))
    }

    pub(crate) fn cancel_subscription_from(
        &self,
        subscription: crate::subscription::SubscriptionId,
    ) {
        if let Some(record) = self.inner.subscriptions.borrow().get(subscription) {
            record.cancel();
        }
    }

    #[cfg(test)]
    pub(crate) fn invoke_subscription(
        &mut self,
        ingress: &SubscriptionIngress,
        invoke: impl FnOnce(&mut Application),
    ) -> Result<(), SubscriptionError> {
        self.require_user_dispatch_open()?;
        let validated = self
            .inner
            .subscriptions
            .borrow()
            .validate_ingress(ingress)?;
        if validated.reachability != SubscriptionReachability::Direct {
            return Err(SubscriptionError::ManagedCapabilityRequired);
        }
        self.validate_origin(validated.origin)?;
        self.invoke_validated_subscription(
            validated.origin,
            ingress,
            "Subscription callback",
            invoke,
        )
    }

    pub(crate) fn invoke_managed_subscription_ingress<R>(
        &mut self,
        capability: ManagedSubscriptionCapability,
        ingress: &SubscriptionIngress,
        label: &'static str,
        invoke: impl FnOnce(&mut Application) -> R,
    ) -> Result<R, SubscriptionError> {
        self.require_user_dispatch_open()?;
        let validated = self
            .inner
            .subscriptions
            .borrow()
            .validate_ingress(ingress)?;
        if !matches!(
            validated.reachability,
            SubscriptionReachability::Managed { capability: current } if current == capability
        ) {
            return Err(SubscriptionError::ManagedCapabilityRequired);
        }
        self.validate_origin(validated.origin)?;
        self.invoke_validated_subscription(validated.origin, ingress, label, invoke)
    }

    fn invoke_validated_subscription<R>(
        &mut self,
        origin: CodeOrigin,
        ingress: &SubscriptionIngress,
        label: &'static str,
        invoke: impl FnOnce(&mut Application) -> R,
    ) -> Result<R, SubscriptionError> {
        let callback = ingress.enter().ok_or(SubscriptionError::Stale {
            subscription: ingress.id(),
        })?;
        let active =
            self.inner
                .register_static_code(origin, CodeCarrierKind::ActiveExecution, label);
        let result = catch_unwind(AssertUnwindSafe(|| invoke(self)));
        match result {
            Ok(value) => {
                drop(callback);
                drop(active);
                Ok(value)
            }
            Err(panic) => {
                ingress.fail();
                self.inner
                    .request_restart(RuntimeRestartReason::SubscriptionCallbackPanicked {
                        owner: origin.owner(),
                        subscription: ingress.id(),
                    });
                std::mem::forget(active);
                drop(callback);
                resume_unwind(panic)
            }
        }
    }

    /// Advance bounded Entity-owned async work and teardown to a fixed point.
    ///
    /// A caller that receives [`AsyncWorkPoll::needs_repoll`] must schedule one coalesced follow-up
    /// driver boundary. Producers wake only on empty-to-ready transitions; this method never uses a
    /// tail wake to hide unbounded work from the host.
    pub fn poll_async_work(&mut self) -> AsyncWorkPoll {
        const PER_LANE_ITERATION_QUOTA: usize =
            ASYNC_WORK_CALLBACK_BUDGET / ASYNC_WORK_ITERATION_LIMIT;

        let _recovery_activity =
            match self.begin_recovery_activity(RecoveryActivityKind::InboxDrain) {
                Ok(activity) => Some(activity),
                // Final exit must continue reaping and acknowledging already-fenced work after the
                // checkpoint. User callbacks remain rejected by the permanent recovery/final-exit
                // gate, so this path is cleanup-only and does not reopen safe-point admission.
                Err(RecoveryActivityError::SafePointClaimed) => None,
                Err(RecoveryActivityError::AdmissionClosed) => {
                    unreachable!("the cleanup inbox is not ordinary recovery admission")
                }
            };

        let mut counts = AsyncWorkCounts::default();
        let mut remaining = ASYNC_WORK_CALLBACK_BUDGET;
        let mut iterations = 0;
        let mut did_work = false;

        while iterations < ASYNC_WORK_ITERATION_LIMIT {
            let expired_extension_transactions = self.expire_extension_transaction_deadlines();
            let expired_extension_activations = self.expire_extension_activation_deadlines();
            let task_limit = remaining.min(PER_LANE_ITERATION_QUOTA);
            let tasks = self.dispatch_entity_task_completions(task_limit);
            remaining = remaining.saturating_sub(tasks.callbacks);
            counts.record_task_completions(tasks.callbacks);

            let source_limit = remaining.min(PER_LANE_ITERATION_QUOTA);
            let sources = self.dispatch_entity_subscription_events(source_limit);
            remaining = remaining.saturating_sub(sources.callbacks);
            counts.record_source_events(sources.callbacks);

            let reaped = self.inner.reap_acknowledged_async_work();
            let owners_reaped = self.inner.reap_pending_owner_closures_after_async_reap();
            counts.record_maintenance_pass();
            iterations += 1;

            let iteration_progress = expired_extension_transactions > 0
                || expired_extension_activations > 0
                || tasks.did_work
                || sources.did_work
                || reaped
                || owners_reaped;
            did_work |= iteration_progress;
            if remaining == 0 || !iteration_progress {
                break;
            }
        }

        let runnable = self.user_dispatch_open() && self.inner.has_runnable_async_work();
        let restart_required = self.restart_reason().is_some();
        let yielded = !restart_required
            && runnable
            && (remaining == 0 || iterations == ASYNC_WORK_ITERATION_LIMIT);
        let state = if restart_required {
            AsyncWorkState::RestartRequired
        } else if yielded {
            AsyncWorkState::Yielded
        } else if did_work {
            AsyncWorkState::Progress
        } else {
            AsyncWorkState::Idle
        };
        AsyncWorkPoll::new(state, counts, iterations)
    }

    pub fn enqueue_command(
        &mut self,
        origin: CodeOrigin,
        window: Option<AppWindowId>,
        command: CommandId,
    ) -> Result<(), UserDispatchError> {
        self.require_user_dispatch_open()?;
        self.reject_extension_origin(origin)?;
        self.inner
            .owners
            .borrow()
            .validate_user_origin(origin, self.code_epoch())?;
        let lease = self.inner.register_static_code(
            origin,
            CodeCarrierKind::OriginQueue,
            "command queue entry",
        );
        self.inner
            .commands
            .borrow_mut()
            .push(OriginatedCommand::new(origin, window, command, lease));
        Ok(())
    }

    pub fn take_commands(&mut self) -> OriginDrain<OriginatedCommand> {
        let commands = self.inner.commands.take();
        self.inner
            .drain_originated(commands, |command| command.origin())
    }

    pub fn emit_effect(
        &mut self,
        origin: CodeOrigin,
        effect: Effect,
    ) -> Result<(), UserDispatchError> {
        self.require_user_dispatch_open()?;
        self.reject_extension_origin(origin)?;
        self.inner
            .owners
            .borrow()
            .validate_user_origin(origin, self.code_epoch())?;
        let lease = self.inner.register_static_code(
            origin,
            CodeCarrierKind::OriginQueue,
            "effect queue entry",
        );
        self.inner
            .effects
            .borrow_mut()
            .push(OriginatedEffect::new(origin, effect, lease));
        Ok(())
    }

    pub fn take_effects(&mut self) -> OriginDrain<OriginatedEffect> {
        let effects = self.inner.effects.take();
        self.inner
            .drain_originated(effects, |effect| effect.origin())
    }

    pub(crate) fn runtime(&self) -> &Rc<RuntimeInner> {
        self.inner.runtime()
    }

    pub(crate) fn lifetime_anchor(&self) -> ApplicationLifetimeAnchor {
        self.inner.clone()
    }

    fn reject_extension_origin(&self, origin: CodeOrigin) -> Result<(), OwnerError> {
        if self.owner_kind(origin.owner())? == OwnerKind::Extension {
            Err(OwnerError::ExtensionCapabilityRequired {
                owner: origin.owner(),
            })
        } else {
            Ok(())
        }
    }
}

#[cfg_attr(not(test), allow(dead_code))]
#[derive(Debug, thiserror::Error)]
pub(crate) enum EpochAdvanceError {
    #[error(transparent)]
    Census(#[from] EpochCensusError),
    #[error(transparent)]
    Epoch(#[from] CodeEpochError),
    #[error(transparent)]
    Owner(#[from] OwnerError),
    #[error("code epoch {epoch:?} still has typed Resource slots")]
    TypedResourcesLive { epoch: CodeEpoch },
    #[error("code epoch {epoch:?} still has committed Resource dependencies")]
    ResourceDependenciesLive { epoch: CodeEpoch },
}

impl RuntimeInner {
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn outstanding_window_ui_product_count(&self) -> usize {
        self.window_ui_products.borrow().len()
    }

    #[cfg(test)]
    pub(crate) fn with_runtime_gate_borrowed_for_test<R>(
        &self,
        operation: impl FnOnce() -> R,
    ) -> R {
        let _gate = self.runtime_gate.borrow_mut();
        operation()
    }

    #[cfg(test)]
    pub(crate) fn with_pending_restart_reason_borrowed_for_test<R>(
        &self,
        operation: impl FnOnce() -> R,
    ) -> R {
        let _reason = self.pending_restart_reason.borrow_mut();
        operation()
    }

    #[cfg(test)]
    pub(crate) fn with_unwind_first_fault_reservations_borrowed_for_test<R>(
        &self,
        operation: impl FnOnce() -> R,
    ) -> R {
        let _reservations = self.unwind_first_fault_reservations.borrow_mut();
        operation()
    }

    #[cfg(test)]
    pub(crate) fn with_entities_borrowed_for_test<R>(&self, operation: impl FnOnce() -> R) -> R {
        let _entities = self.entities.borrow_mut();
        operation()
    }

    #[cfg(test)]
    pub(crate) fn with_owners_borrowed_for_test<R>(&self, operation: impl FnOnce() -> R) -> R {
        let _owners = self.owners.borrow_mut();
        operation()
    }

    #[cfg(test)]
    pub(crate) fn with_census_borrowed_for_test<R>(&self, operation: impl FnOnce() -> R) -> R {
        let _census = self.census.borrow_mut();
        operation()
    }

    #[cfg(test)]
    pub(crate) fn with_resource_scopes_borrowed_for_test<R>(
        &self,
        operation: impl FnOnce() -> R,
    ) -> R {
        let _scopes = self.resource_scopes.borrow_mut();
        operation()
    }

    #[cfg(test)]
    pub(crate) fn with_recovery_checkpoint_borrowed_for_test<R>(
        &self,
        operation: impl FnOnce() -> R,
    ) -> R {
        self.recovery
            .with_checkpoint_snapshots_borrowed_for_test(operation)
    }

    #[cfg(test)]
    pub(crate) fn set_recovery_safe_point_timeout_for_test(&self, timeout: Duration) {
        self.recovery.set_safe_point_timeout_for_test(timeout);
    }

    #[cfg(test)]
    pub(crate) fn with_window_publications_borrowed_for_test<R>(
        &self,
        operation: impl FnOnce() -> R,
    ) -> R {
        let _publications = self.window_publications.borrow_mut();
        operation()
    }

    #[cfg(test)]
    pub(crate) fn borrow_extensions_for_test(&self) -> std::cell::RefMut<'_, ExtensionLedger> {
        self.extensions.borrow_mut()
    }

    #[cfg(test)]
    pub(crate) fn release_ui_authority_for_test(&self) {
        self.window_publications.borrow_mut().release_ui_authority();
    }

    #[cfg(test)]
    pub(crate) fn inject_window_subscription_ready_residue_for_test(&self, window: ScopeId) {
        self.window_subscriptions
            .borrow()
            .inject_ready_residue_for_test(window);
    }

    #[cfg(test)]
    pub(crate) fn lifecycle_entity_allocation_counts_for_test(&self) -> (usize, usize, usize) {
        (
            self.owners.borrow().count_kind(OwnerKind::Entity),
            self.census.borrow().count_kind(CodeCarrierKind::TypedState),
            self.entities.borrow().len(),
        )
    }

    pub(crate) fn weak_self(&self) -> Weak<RuntimeInner> {
        self.self_weak.clone()
    }

    pub(crate) fn root_origin(&self) -> CodeOrigin {
        self.owner_origin(self.root_owner)
            .expect("the runtime root owner must remain live")
    }

    pub(crate) fn code_epoch(&self) -> CodeEpoch {
        self.epoch.get()
    }

    pub(crate) fn validate_origin(&self, origin: CodeOrigin) -> Result<(), OwnerError> {
        self.owners
            .borrow()
            .validate_user_origin(origin, self.epoch.get())
    }

    pub(crate) fn owner_origin(&self, owner: OwnerId) -> Result<CodeOrigin, OwnerError> {
        self.owners.borrow().origin(owner)
    }

    pub(crate) fn owner_kind(&self, owner: OwnerId) -> Result<OwnerKind, OwnerError> {
        self.owners.borrow().kind(owner)
    }

    pub(crate) fn nearest_extension_ancestor(
        &self,
        owner: OwnerId,
    ) -> Result<Option<OwnerId>, OwnerError> {
        self.owners.borrow().nearest_extension_ancestor(owner)
    }

    pub(crate) fn lifetime_domain(&self, owner: OwnerId) -> Result<OwnerId, OwnerError> {
        self.owners.borrow().lifetime_domain(owner)
    }

    pub(crate) fn most_restrictive_comparable_lifetime_domain(
        &self,
        first: OwnerId,
        second: OwnerId,
    ) -> Result<Option<OwnerId>, OwnerError> {
        self.owners
            .borrow()
            .most_restrictive_comparable_lifetime_domain(first, second)
    }

    pub(crate) fn require_user_dispatch_open(&self) -> Result<(), RuntimeEntryError> {
        if self.lifecycle_final_exit_requested.get() {
            return Err(RuntimeEntryError::FinalExit);
        }
        self.flush_pending_restart_reason();
        match &*self.runtime_gate.borrow() {
            RuntimeGate::Open => Ok(()),
            RuntimeGate::ExtensionClosing => Err(RuntimeEntryError::ExtensionClosing),
            RuntimeGate::FinalExit => Err(RuntimeEntryError::FinalExit),
            RuntimeGate::RestartPending(reason) => Err(RuntimeEntryError::RestartPending {
                reason: reason.clone(),
            }),
        }
    }

    pub(crate) fn begin_lifecycle_final_exit(&self) -> LifecycleFinalExitGateState {
        // This non-borrowable latch closes new admission even when the gate itself is temporarily
        // borrowed. Once set, final exit is permanent for the lifetime of this runtime.
        self.lifecycle_final_exit_requested.set(true);
        let recovery = self.current_first_restart_reason();
        let Ok(mut gate) = self.runtime_gate.try_borrow_mut() else {
            return LifecycleFinalExitGateState::Contended;
        };
        match &*gate {
            RuntimeGate::ExtensionClosing => LifecycleFinalExitGateState::ExtensionClosing,
            RuntimeGate::Open | RuntimeGate::FinalExit | RuntimeGate::RestartPending(_) => {
                *gate = RuntimeGate::FinalExit;
                LifecycleFinalExitGateState::Ready { recovery }
            }
        }
    }

    pub(crate) fn window_enrollment_recovery_state(&self) -> WindowEnrollmentRecoveryState {
        if self.pending_window_enrollment_recovery.get().is_some() {
            return WindowEnrollmentRecoveryState::Pending;
        }
        let Ok(pending_restart_reason) = self.pending_restart_reason.try_borrow() else {
            return WindowEnrollmentRecoveryState::Contended;
        };
        if pending_restart_reason.is_some() {
            return WindowEnrollmentRecoveryState::Pending;
        }
        drop(pending_restart_reason);

        match self.runtime_gate.try_borrow().as_deref() {
            Ok(RuntimeGate::Open | RuntimeGate::ExtensionClosing) => {
                WindowEnrollmentRecoveryState::Clear
            }
            Ok(RuntimeGate::FinalExit | RuntimeGate::RestartPending(_)) => {
                WindowEnrollmentRecoveryState::Pending
            }
            Err(_) => WindowEnrollmentRecoveryState::Contended,
        }
    }

    pub(crate) fn record_window_enrollment_recovery(
        &self,
        window: ScopeId,
        publication: WindowPublicationId,
    ) {
        self.record_window_enrollment_recovery_with_reason(
            window,
            publication,
            WindowEnrollmentRecoveryReason::UiPublicationRetirementFailed,
        );
    }

    pub(crate) fn record_window_frame_recovery(
        &self,
        window: ScopeId,
        publication: WindowPublicationId,
    ) -> RuntimeRestartReason {
        let fallback = RuntimeRestartReason::UiPlacementWorkFailed;
        if let Some(reason) = self.current_first_restart_reason() {
            return reason;
        }
        self.record_window_enrollment_recovery_with_reason(
            window,
            publication,
            WindowEnrollmentRecoveryReason::UiPlacementWorkFailed,
        );
        self.pending_window_enrollment_recovery
            .get()
            .map(WindowEnrollmentRecovery::runtime_reason)
            .unwrap_or(fallback)
    }

    pub(crate) fn current_first_restart_reason(&self) -> Option<RuntimeRestartReason> {
        if let Some(reason) = self.first_restart_reason.get() {
            return Some(reason.clone());
        }
        if let Ok(pending) = self.pending_restart_reason.try_borrow()
            && let Some(reason) = pending.as_ref()
        {
            return Some(reason.clone());
        }
        if let Ok(gate) = self.runtime_gate.try_borrow()
            && let RuntimeGate::RestartPending(reason) = &*gate
        {
            return Some(reason.clone());
        }
        if let Some(recovery) = self.pending_window_enrollment_recovery.get() {
            return Some(recovery.runtime_reason());
        }
        None
    }

    fn record_window_enrollment_recovery_with_reason(
        &self,
        window: ScopeId,
        publication: WindowPublicationId,
        reason: WindowEnrollmentRecoveryReason,
    ) {
        if self.pending_window_enrollment_recovery.get().is_none() {
            let recovery = WindowEnrollmentRecovery {
                window,
                publication,
                reason,
            };
            // Keep the first-fault snapshot outside the borrowable gate so settlement
            // can return the same reason even while restart state is being unwound.
            let _ = self.first_restart_reason.set(recovery.runtime_reason());
            self.pending_window_enrollment_recovery.set(Some(recovery));
        }
    }

    pub(crate) fn require_extension_commit_activation(&self) -> Result<(), RuntimeEntryError> {
        self.flush_pending_restart_reason();
        match &*self.runtime_gate.borrow() {
            RuntimeGate::ExtensionClosing => Ok(()),
            RuntimeGate::Open | RuntimeGate::FinalExit => {
                panic!("managed Extension commit activation requires the close gate")
            }
            RuntimeGate::RestartPending(reason) => Err(RuntimeEntryError::RestartPending {
                reason: reason.clone(),
            }),
        }
    }

    pub(crate) fn require_owner_reap_checkpoint(
        &self,
        allow_extension_closing: bool,
    ) -> Result<(), RuntimeEntryError> {
        self.flush_pending_restart_reason();
        match &*self.runtime_gate.borrow() {
            RuntimeGate::Open => Ok(()),
            RuntimeGate::ExtensionClosing if allow_extension_closing => Ok(()),
            RuntimeGate::ExtensionClosing => Err(RuntimeEntryError::ExtensionClosing),
            RuntimeGate::FinalExit => Ok(()),
            RuntimeGate::RestartPending(reason) => Err(RuntimeEntryError::RestartPending {
                reason: reason.clone(),
            }),
        }
    }

    pub(crate) fn require_ui_shutdown_cleanup_admission(&self) -> Result<(), RuntimeEntryError> {
        self.flush_pending_restart_reason();
        match &*self.runtime_gate.borrow() {
            RuntimeGate::Open | RuntimeGate::FinalExit | RuntimeGate::RestartPending(_) => Ok(()),
            RuntimeGate::ExtensionClosing => Err(RuntimeEntryError::ExtensionClosing),
        }
    }

    pub(crate) fn begin_extension_close(&self) -> Result<(), RuntimeEntryError> {
        if self.lifecycle_final_exit_requested.get() {
            return Err(RuntimeEntryError::FinalExit);
        }
        self.flush_pending_restart_reason();
        let mut gate = self.runtime_gate.borrow_mut();
        match &*gate {
            RuntimeGate::Open => {
                *gate = RuntimeGate::ExtensionClosing;
                Ok(())
            }
            RuntimeGate::ExtensionClosing => Err(RuntimeEntryError::ExtensionClosing),
            RuntimeGate::FinalExit => Err(RuntimeEntryError::FinalExit),
            RuntimeGate::RestartPending(reason) => Err(RuntimeEntryError::RestartPending {
                reason: reason.clone(),
            }),
        }
    }

    fn require_lifecycle_final_exit(&self) -> Result<(), RuntimeEntryError> {
        if !self.lifecycle_final_exit_requested.get() {
            panic!("lifecycle-owned Extension shutdown requires the permanent final-exit latch");
        }
        match &*self.runtime_gate.borrow() {
            RuntimeGate::FinalExit => Ok(()),
            RuntimeGate::Open | RuntimeGate::ExtensionClosing => {
                panic!("lifecycle-owned Extension shutdown requires the FinalExit gate")
            }
            RuntimeGate::RestartPending(_) => {
                panic!("the permanent final-exit latch must keep the runtime gate in FinalExit")
            }
        }
    }

    pub(crate) fn finish_extension_close(&self) {
        self.flush_pending_restart_reason();
        let mut gate = self.runtime_gate.borrow_mut();
        let reopened = if matches!(*gate, RuntimeGate::ExtensionClosing) {
            if self.lifecycle_final_exit_requested.get() {
                *gate = RuntimeGate::FinalExit;
                false
            } else {
                *gate = RuntimeGate::Open;
                true
            }
        } else {
            false
        };
        drop(gate);
        if reopened
            && (self.task_completions.has_incoming_work()
                || self.task_completions.has_runnable_work()
                || self.entity_source_events.has_runnable_work())
        {
            self.wake_async_work();
        }
    }

    fn wake_async_work(&self) {
        let Some(ports) = self.execution_ports.as_ref() else {
            return;
        };
        let dispatcher = ports.dispatcher();
        if let Err(panic) = catch_unwind(AssertUnwindSafe(|| dispatcher.wake(None))) {
            let _ = dispose_panic_payload(panic);
        }
    }

    fn has_runnable_async_work(&self) -> bool {
        self.task_completions.has_runnable_work()
            || self.task_completions.has_incoming_work()
            || self.entity_source_events.has_runnable_work()
    }

    pub(crate) fn request_restart(&self, reason: impl Into<RuntimeRestartReason>) {
        self.request_restart_if_new(reason);
    }

    /// Preserve a restart disposition without borrowing any runtime cell infallibly.
    ///
    /// This is the final fail-closed fallback for Drop and ownership-transfer boundaries. It may
    /// leave materialization into the ordinary gate pending, but it always retains the canonical
    /// first reason in the non-borrowable snapshot before returning.
    pub(crate) fn request_restart_no_unwind(
        &self,
        reason: RuntimeRestartReason,
    ) -> RuntimeRestartReason {
        let first_reason = self.current_first_restart_reason();
        let mut reason = first_reason.clone().unwrap_or(reason);
        if first_reason.is_none() && std::thread::panicking() {
            match self.unwind_first_fault_reservations.try_borrow() {
                Ok(reservations) => {
                    if let Some(reserved) = reservations.last() {
                        reason = reserved.reason.clone();
                    }
                }
                Err(_) => {
                    if let Some(token) = self.innermost_unwind_first_fault_token.get() {
                        self.pending_no_unwind_first_fault_token.set(Some(token));
                        return reason;
                    }
                }
            }
        }
        self.persist_restart_no_unwind(reason)
    }

    fn persist_restart_no_unwind(&self, reason: RuntimeRestartReason) -> RuntimeRestartReason {
        let _ = self.first_restart_reason.set(reason.clone());
        if let Ok(mut pending) = self.pending_restart_reason.try_borrow_mut()
            && pending.is_none()
        {
            *pending = Some(reason.clone());
        }
        if let Ok(mut gate) = self.runtime_gate.try_borrow_mut()
            && !matches!(
                *gate,
                RuntimeGate::FinalExit | RuntimeGate::RestartPending(_)
            )
        {
            *gate = RuntimeGate::RestartPending(reason.clone());
        }
        reason
    }

    fn reserve_unwind_first_fault(
        self: &Rc<Self>,
        reason: RuntimeRestartReason,
    ) -> UnwindFirstFaultReservation {
        let token = self.next_unwind_first_fault_token.get();
        self.next_unwind_first_fault_token.set(
            token
                .checked_add(1)
                .expect("unwind first-fault reservation token overflow"),
        );
        self.unwind_first_fault_reservations
            .borrow_mut()
            .push(UnwindFirstFaultReservationEntry { token, reason });
        self.innermost_unwind_first_fault_token.set(Some(token));
        UnwindFirstFaultReservation {
            runtime: Rc::downgrade(self),
            token,
            active: true,
        }
    }

    fn release_unwind_first_fault_reservation(&self, token: u64) {
        let mut reservations = self.unwind_first_fault_reservations.borrow_mut();
        let Some(index) = reservations
            .iter()
            .rposition(|reservation| reservation.token == token)
        else {
            return;
        };
        let reservation = reservations.remove(index);
        let next_innermost = reservations.last().map(|reservation| reservation.token);
        drop(reservations);
        self.innermost_unwind_first_fault_token.set(next_innermost);
        if self.pending_no_unwind_first_fault_token.get() == Some(token) {
            self.pending_no_unwind_first_fault_token.set(None);
            let reason = self
                .current_first_restart_reason()
                .unwrap_or(reservation.reason);
            self.persist_restart_no_unwind(reason);
        }
    }

    fn commit_unwind_first_fault_reservation(&self, token: u64) -> bool {
        let reason = {
            let reservations = self.unwind_first_fault_reservations.borrow();
            let Some(reservation) = reservations
                .iter()
                .rfind(|reservation| reservation.token == token)
            else {
                return false;
            };
            reservation.reason.clone()
        };
        self.request_restart_if_new(reason)
    }

    pub(crate) fn commit_innermost_unwind_first_fault_reservation(&self) -> bool {
        let reason = self
            .unwind_first_fault_reservations
            .borrow()
            .last()
            .map(|reservation| reservation.reason.clone());
        reason.is_some_and(|reason| self.request_restart_if_new(reason))
    }

    fn request_restart_if_new(&self, reason: impl Into<RuntimeRestartReason>) -> bool {
        self.materialize_window_enrollment_recovery();
        let mut reason = reason.into();
        if std::thread::panicking()
            && let Some(reserved) = self.unwind_first_fault_reservations.borrow().last()
        {
            reason = reserved.reason.clone();
        }
        if reason
            .owner()
            .is_some_and(|owner| self.owners.borrow().kind(owner) == Ok(OwnerKind::ViewPlacement))
        {
            reason = RuntimeRestartReason::UiPlacementWorkFailed;
        }
        // Keep the first code-free reason outside the gate so Drop-time gate contention cannot
        // erase it before the next admission or diagnostic read.
        {
            let _ = self.first_restart_reason.set(reason.clone());
            let mut pending = self.pending_restart_reason.borrow_mut();
            if pending.is_none() {
                *pending = Some(reason);
            }
        }
        self.flush_pending_restart_reason()
    }

    fn flush_pending_restart_reason(&self) -> bool {
        self.materialize_window_enrollment_recovery();
        let Some(reason) = self
            .pending_restart_reason
            .borrow()
            .clone()
            .or_else(|| self.first_restart_reason.get().cloned())
        else {
            return false;
        };
        let _ = self.first_restart_reason.set(reason.clone());
        let Ok(mut gate) = self.runtime_gate.try_borrow_mut() else {
            return false;
        };
        let transitioned = !matches!(
            *gate,
            RuntimeGate::FinalExit | RuntimeGate::RestartPending(_)
        );
        if transitioned {
            *gate = RuntimeGate::RestartPending(reason);
        }
        drop(gate);
        self.pending_restart_reason.borrow_mut().take();
        transitioned
    }

    fn materialize_window_enrollment_recovery(&self) {
        let Some(recovery) = self.pending_window_enrollment_recovery.get() else {
            return;
        };
        let Ok(mut pending) = self.pending_restart_reason.try_borrow_mut() else {
            return;
        };
        if pending.is_none() {
            *pending = Some(recovery.runtime_reason());
        }
        self.pending_window_enrollment_recovery.set(None);
    }

    pub(crate) fn register_carrier(
        &self,
        origin: CodeOrigin,
        kind: CodeCarrierKind,
        label: impl Into<std::borrow::Cow<'static, str>>,
    ) -> CarrierId {
        self.census.borrow_mut().register(origin, kind, label)
    }

    pub(crate) fn reclassify_static_carrier(
        &self,
        carrier: CarrierId,
        origin: CodeOrigin,
        expected: CodeCarrierKind,
        replacement: CodeCarrierKind,
        label: &'static str,
    ) -> Result<(), crate::census::CarrierLedgerFault> {
        self.census
            .borrow_mut()
            .reclassify(carrier, origin, expected, replacement, label)
    }

    pub(crate) fn unregister_carrier(
        &self,
        carrier: CarrierId,
    ) -> Result<(), crate::census::CarrierLedgerFault> {
        self.census.borrow_mut().unregister(carrier)
    }

    pub(crate) fn require_carrier_registered(
        &self,
        carrier: CarrierId,
    ) -> Result<(), crate::census::CarrierLedgerFault> {
        self.census.borrow_mut().require_registered(carrier)
    }

    pub(crate) fn register_static_code(
        &self,
        origin: CodeOrigin,
        kind: CodeCarrierKind,
        label: &'static str,
    ) -> CodeLease {
        self.register_code_carrier(origin, kind, label)
    }

    pub(crate) fn register_code_carrier(
        &self,
        origin: CodeOrigin,
        kind: CodeCarrierKind,
        label: impl Into<std::borrow::Cow<'static, str>>,
    ) -> CodeLease {
        let carrier = self.register_carrier(origin, kind, label);
        CodeLease::new(&self.census, carrier, origin, self.self_weak.clone())
    }

    pub(crate) fn poison_owner(&self, owner: OwnerId) {
        self.owners.borrow_mut().poison(owner);
    }

    pub(crate) fn first_executing_owner(&self, owners: &[OwnerId]) -> Option<OwnerId> {
        self.census.borrow().first_executing_owner(owners)
    }

    fn poll_recovery_safe_point(&self) -> RecoverySafePointPoll {
        if let Some(reason) = self.first_restart_reason.get().cloned()
            && let Ok(mut gate) = self.runtime_gate.try_borrow_mut()
            && !matches!(
                *gate,
                RuntimeGate::FinalExit | RuntimeGate::RestartPending(_)
            )
        {
            *gate = RuntimeGate::RestartPending(reason);
        }
        let mut runtime_state_contended = false;

        let ordinary_admission_closed = match self.runtime_gate.try_borrow() {
            Ok(gate) => matches!(
                *gate,
                RuntimeGate::FinalExit | RuntimeGate::RestartPending(_)
            ),
            Err(_) => {
                runtime_state_contended = true;
                false
            }
        };
        let (active_execution, frame_local) = match self.census.try_borrow() {
            Ok(census) => (
                census.count_kind(CodeCarrierKind::ActiveExecution),
                census.count_kind(CodeCarrierKind::FrameLocal),
            ),
            Err(_) => {
                runtime_state_contended = true;
                (0, 0)
            }
        };
        let entity_transactions = match self.entities.try_borrow() {
            Ok(entities) => entities.active_transaction_count(),
            Err(_) => {
                runtime_state_contended = true;
                0
            }
        };
        let resource_transactions = match self.resources.try_borrow() {
            Ok(resources) => resources.active_transaction_count(),
            Err(_) => {
                runtime_state_contended = true;
                0
            }
        };
        let window_publication_candidates = match self.window_publications.try_borrow() {
            Ok(publications) => publications.uncommitted_candidate_count(),
            Err(_) => {
                runtime_state_contended = true;
                0
            }
        };
        let pending_owner_reaps = match self.pending_owner_reaps.try_borrow() {
            Ok(pending) => pending.len(),
            Err(_) => {
                runtime_state_contended = true;
                0
            }
        };

        self.recovery.poll_safe_point(RecoverySafePointObservation {
            ordinary_admission_closed,
            active_execution,
            frame_local,
            entity_transactions,
            resource_transactions,
            window_publication_candidates,
            owner_reap_deferrals: self.owner_reap_deferrals.get(),
            pending_owner_reaps,
            owner_reap_active: self.owner_reap_state.get() != OwnerReapState::Idle,
            runtime_state_contended,
        })
    }

    fn begin_owner_close(&self, owner: OwnerId) -> Result<(), OwnerError> {
        let owners = self.owners.borrow_mut().begin_close_subtree(owner)?;
        self.entities.borrow_mut().fence_owners(&owners);
        self.begin_async_owner_close(&owners);
        Ok(())
    }

    fn begin_owner_recovery_close(&self, owner: OwnerId) -> Result<(), OwnerError> {
        let owners = self
            .owners
            .borrow_mut()
            .begin_recovery_close_subtree(owner)?;
        self.entities.borrow_mut().fence_owners(&owners);
        self.begin_async_owner_close(&owners);
        Ok(())
    }

    fn begin_async_owner_close(&self, owners: &[OwnerId]) {
        let tasks = self.tasks.borrow();
        let subscriptions = self.subscriptions.borrow();
        self.task_groups.borrow_mut().begin_close(
            owners,
            self.quiescence_timeout.get(),
            &tasks,
            &subscriptions,
        );
    }

    fn begin_async_owner_subtree_close(&self, owner: OwnerId) -> Result<(), OwnerError> {
        let owners = self.owners.borrow().subtree_postorder(owner)?;
        self.begin_async_owner_close(&owners);
        Ok(())
    }

    fn preflight_owner_teardown(
        &self,
        owner: OwnerId,
        owners: &[OwnerId],
        additional_carriers: &[CarrierId],
    ) -> Result<(), OwnerError> {
        let handler_carriers = self
            .handlers
            .borrow()
            .carrier_ids_for_owners(owners)
            .map_err(|_| OwnerError::BusyCode { owner })?;
        let scope_factory_carriers = self
            .scope_factories
            .borrow()
            .carrier_ids_for_owners(owners)
            .map_err(|_| OwnerError::BusyCode { owner })?;
        let resource_carriers = self
            .resources
            .borrow()
            .carrier_ids_for_owners(owners)
            .map_err(|_| OwnerError::BusyCode { owner })?;
        let migration_codec_carriers = self
            .resource_migration_codecs
            .borrow()
            .carrier_ids_for_owners(owners)
            .map_err(|_| OwnerError::BusyCode { owner })?;
        let removable: HashSet<_> = handler_carriers
            .into_iter()
            .chain(scope_factory_carriers)
            .chain(resource_carriers)
            .chain(migration_codec_carriers)
            .chain(additional_carriers.iter().copied())
            .collect();
        if let Some(owner) = self
            .census
            .borrow()
            .first_unlisted_owner_carrier(owners, &removable)
        {
            return Err(OwnerError::ActiveCarriers { owner });
        }
        Ok(())
    }

    fn teardown_owner_entries(&self, owner: OwnerId, owners: &[OwnerId]) -> Result<(), OwnerError> {
        let handlers = self
            .handlers
            .borrow_mut()
            .remove_owners(owners)
            .map_err(|_| OwnerError::BusyCode { owner })?;
        let scope_factories = self
            .scope_factories
            .borrow_mut()
            .remove_owners(owners)
            .map_err(|_| OwnerError::BusyCode { owner })?;
        let resources = self
            .resources
            .borrow_mut()
            .remove_owners(owners)
            .map_err(|_| OwnerError::BusyCode { owner })?;
        let migration_codecs = self
            .resource_migration_codecs
            .borrow_mut()
            .remove_owners(owners)
            .map_err(|_| OwnerError::BusyCode { owner })?;
        self.invalidate_resource_dependencies_for_slots(
            resources
                .iter()
                .filter(|entry| entry.announced)
                .map(|entry| entry.slot),
        );
        self.drop_owner_entries_in_order(
            owners,
            handlers,
            scope_factories,
            resources,
            migration_codecs,
        );
        Ok(())
    }

    fn finish_owner_close(
        &self,
        owner: OwnerId,
        proof: QuiescenceProof,
        entities: &mut Vec<RemovedEntity>,
    ) -> Result<(), OwnerError> {
        if proof.owner() != owner {
            return Err(OwnerError::QuiescencePending { owner });
        }
        let owners = self.owners.borrow().closing_subtree_postorder(owner)?;
        if !self.tasks.borrow().ids_for_owners(&owners).is_empty()
            || !self
                .subscriptions
                .borrow()
                .ids_for_owners(&owners)
                .is_empty()
        {
            return Err(OwnerError::QuiescencePending { owner });
        }
        let retained_entity_carriers = self
            .entities
            .borrow()
            .carrier_ids_for_owners(&owners)
            .map_err(|owner| OwnerError::BusyCode { owner })?;
        let entity_carriers = entities
            .iter()
            .map(|entity| entity.carrier)
            .chain(retained_entity_carriers)
            .collect::<Vec<_>>();
        self.preflight_owner_teardown(owner, &owners, &entity_carriers)?;
        self.teardown_owner_entries(owner, &owners)?;
        entities.extend(self.entities.borrow_mut().remove_owners(&owners));

        let mut first_panic = None;
        for entity in entities.drain(..) {
            self.resource_dependencies.borrow_mut().remove(entity.id);
            let outcome = self.drop_carrier_value(
                entity.origin,
                entity.carrier,
                entity.value,
                OwnerReapPolicy::Deferred,
            );
            self.remember_carrier_teardown(
                entity.origin,
                outcome,
                CarrierDropFaultPolicy::DeferToBoundary,
                &mut first_panic,
            );
        }
        resume_first_panic(first_panic);

        {
            let census = self.census.borrow();
            for candidate in &owners {
                if census.has_owner(*candidate) {
                    return Err(OwnerError::ActiveCarriers { owner: *candidate });
                }
            }
        }
        self.owners.borrow_mut().finish_close_order(&owners)
    }

    fn reap_acknowledged_async_work(&self) -> bool {
        let mut first_panic = None;
        let mut did_work = false;
        self.tasks.borrow().acknowledge_abandoned_submissions();
        for task in self.tasks.borrow().quarantined_ids() {
            if let Some(record) = self.tasks.borrow().get(task) {
                did_work |= self.request_restart_if_new(RuntimeRestartReason::TaskPanicked {
                    owner: record.origin.owner(),
                    task,
                });
            }
        }
        for subscription in self.subscriptions.borrow().failed_ids() {
            if let Some(record) = self.subscriptions.borrow().get(subscription) {
                did_work |=
                    self.request_restart_if_new(RuntimeRestartReason::SubscriptionDriverFailed {
                        owner: record.origin.owner(),
                        subscription,
                    });
            }
        }
        let closing = self.task_groups.borrow().closing_owners();
        let task_ids = self.tasks.borrow().terminal_reap_candidates(&closing);
        for task in task_ids {
            let late = {
                let tasks = self.tasks.borrow();
                tasks.get(task).is_some_and(|record| {
                    if record.terminal_after_close_deadline() {
                        self.task_groups.borrow_mut().observe_late_task(record);
                        true
                    } else {
                        false
                    }
                })
            };
            if late {
                continue;
            }
            let record = { self.tasks.borrow_mut().remove(task) };
            if let Some(record) = record {
                did_work = true;
                remember_first_panic(&mut first_panic, self.drop_task_record(record));
            }
        }

        let subscription_ids = self.subscriptions.borrow().quiescent_ids();
        let mut removed_subscriptions = Vec::new();
        for subscription in subscription_ids {
            let late = {
                let subscriptions = self.subscriptions.borrow();
                subscriptions.get(subscription).is_some_and(|record| {
                    if record.quiescent_after_close_deadline() {
                        self.task_groups
                            .borrow_mut()
                            .observe_late_subscription(record);
                        true
                    } else {
                        false
                    }
                })
            };
            if late {
                continue;
            }
            let record = { self.subscriptions.borrow_mut().remove(subscription) };
            if let Some(record) = record {
                did_work = true;
                removed_subscriptions.push(record.id);
                remember_first_panic(&mut first_panic, self.drop_subscription_record(record));
            }
        }
        self.reap_window_subscription_sources(removed_subscriptions);
        resume_first_panic(first_panic);
        did_work
    }

    fn drop_task_record_deferred(&self, record: crate::task::TaskRecord) -> CarrierTeardownOutcome {
        if record.status() == TaskStatus::CompletionPending {
            record.mark_completion_delivered();
        }
        self.prepare_task_record_drop(&record);
        let origin = record.origin;
        let carrier = record.carrier;
        let outcome = self.drop_carrier_value(origin, carrier, record, OwnerReapPolicy::Deferred);
        if !outcome.is_released() {
            self.request_restart(RuntimeRestartReason::AsyncWorkAccounting {
                owner: origin.owner(),
            });
        }
        outcome
    }

    fn drop_task_record(&self, record: crate::task::TaskRecord) -> Option<PanicPayload> {
        self.drop_task_record_deferred(record).into_panic()
    }

    fn prepare_task_record_drop(&self, record: &crate::task::TaskRecord) {
        self.extensions
            .borrow_mut()
            .release_task_capability(record.id, record.origin);
        if record.unexpected_extension_session_exit() {
            self.request_restart(RuntimeRestartReason::TaskDriverFailed {
                owner: record.origin.owner(),
                task: record.id,
            });
        } else if record.status() == TaskStatus::Panicked {
            self.request_restart(RuntimeRestartReason::TaskPanicked {
                owner: record.origin.owner(),
                task: record.id,
            });
        }
    }

    fn drop_subscription_record(
        &self,
        record: crate::subscription::SubscriptionRecord,
    ) -> Option<PanicPayload> {
        self.drop_subscription_record_with_restart_policy(record, true)
    }

    fn drop_subscription_record_with_restart_policy(
        &self,
        record: crate::subscription::SubscriptionRecord,
        publish_accounting_restart: bool,
    ) -> Option<PanicPayload> {
        self.extensions
            .borrow_mut()
            .release_subscription_capability(record.id, record.origin);
        if let Some(diagnostic) = record.source_failure_diagnostic() {
            self.source_failure_diagnostics
                .borrow_mut()
                .push(diagnostic);
        }
        let origin = record.origin;
        let carrier = record.carrier;
        let outcome = self.drop_carrier_value(origin, carrier, record, OwnerReapPolicy::Deferred);
        let panic = outcome.into_panic();
        if publish_accounting_restart && panic.is_some() {
            self.request_restart(RuntimeRestartReason::AsyncWorkAccounting {
                owner: origin.owner(),
            });
        }
        panic
    }

    pub(crate) fn reap_acknowledged_subscription(
        &self,
        subscription: crate::subscription::SubscriptionId,
    ) {
        self.reap_acknowledged_subscription_with_restart_policy(subscription, true);
    }

    pub(crate) fn reap_acknowledged_subscription_preserving_activation_failure(
        &self,
        subscription: crate::subscription::SubscriptionId,
    ) {
        self.reap_acknowledged_subscription_with_restart_policy(subscription, false);
    }

    fn reap_acknowledged_subscription_with_restart_policy(
        &self,
        subscription: crate::subscription::SubscriptionId,
        publish_cleanup_restart: bool,
    ) {
        let state = self
            .subscriptions
            .borrow()
            .get(subscription)
            .map(|record| (record.is_failed(), record.is_reapable(), record.origin));
        let Some((failed, reapable, origin)) = state else {
            return;
        };
        if failed {
            if publish_cleanup_restart {
                self.request_restart(RuntimeRestartReason::SubscriptionDriverFailed {
                    owner: origin.owner(),
                    subscription,
                });
            }
            return;
        }
        if !reapable {
            return;
        }
        let record = {
            let mut subscriptions = self.subscriptions.borrow_mut();
            subscriptions.remove(subscription)
        };
        let Some(record) = record else {
            return;
        };
        let removed = record.id;
        let panic =
            self.drop_subscription_record_with_restart_policy(record, publish_cleanup_restart);
        if publish_cleanup_restart {
            self.reap_window_subscription_sources([removed]);
        } else {
            self.reap_window_subscription_sources_preserving_primary([removed]);
        }
        resume_first_panic(panic);
    }

    pub(crate) fn closing_owner_subtrees_postorder(
        &self,
        roots: &[OwnerId],
    ) -> Result<Vec<OwnerId>, OwnerError> {
        self.owners.borrow().closing_subtrees_postorder(roots)
    }

    pub(crate) fn mark_entity_changed(&self, entity: EntityId) {
        self.changed_entities.borrow_mut().mark(entity);
        self.invalidate_view_placements_for_entity(entity);
    }

    pub(crate) fn take_entity<T: 'static>(
        &self,
        entity: EntityId,
        label: &'static str,
    ) -> Result<(Box<T>, CodeOrigin, u64, CodeLease), EntityError> {
        self.require_user_dispatch_open()?;
        self.take_entity_after_runtime_admission(entity, label)
    }

    pub(crate) fn take_entity_for_view_render<T: 'static>(
        &self,
        admission: &WindowPublicationAdmission,
        window: ScopeId,
        publication: WindowPublicationId,
        attempt: RenderAttemptId,
        entity: EntityId,
        label: &'static str,
    ) -> Result<(Box<T>, CodeOrigin, u64, CodeLease), WindowPublicationError> {
        self.validate_view_render_attempt_admission(admission, window, publication, attempt)?;
        self.take_entity_after_runtime_admission(entity, label)
            .map_err(Into::into)
    }

    fn take_entity_after_runtime_admission<T: 'static>(
        &self,
        entity: EntityId,
        label: &'static str,
    ) -> Result<(Box<T>, CodeOrigin, u64, CodeLease), EntityError> {
        let taken = {
            let owners = self.owners.borrow();
            let epoch = self.epoch.get();
            self.entities
                .borrow_mut()
                .take(entity, |origin| owners.validate_user_origin(origin, epoch))?
        };
        let active =
            self.register_static_code(taken.origin, CodeCarrierKind::ActiveExecution, label);
        Ok((taken.value, taken.origin, taken.revision, active))
    }

    pub(crate) fn restore_entity<T: 'static>(
        &self,
        entity: EntityId,
        origin: CodeOrigin,
        value: Box<T>,
        changed: bool,
    ) -> Result<(), EntityError> {
        let removed = match self.entities.borrow_mut().restore(entity, value, changed) {
            Ok(removed) => removed,
            Err(error) => {
                self.owners.borrow_mut().poison(origin.owner());
                return Err(error);
            }
        };
        if changed {
            self.mark_entity_changed(entity);
        }
        if let Some(removed) = removed {
            self.queue_entity_close(removed);
        }
        if (self.task_completions.arm_deferred_retry(entity)
            | self.entity_source_events.arm_deferred_retry(entity))
            && self.require_user_dispatch_open().is_ok()
        {
            self.wake_async_work();
        }
        Ok(())
    }

    pub(crate) fn entity_revision(&self, entity: EntityId) -> Result<u64, EntityError> {
        let owners = self.owners.borrow();
        let epoch = self.epoch.get();
        self.entities
            .borrow()
            .revision(entity, |origin| owners.validate_user_origin(origin, epoch))
    }

    pub(crate) fn entity_origin(&self, entity: EntityId) -> Result<CodeOrigin, EntityError> {
        let owners = self.owners.borrow();
        let epoch = self.epoch.get();
        self.entities
            .borrow()
            .origin(entity, |origin| owners.validate_user_origin(origin, epoch))
    }

    pub(crate) fn pin_entity_for_render(
        &self,
        entity: EntityId,
    ) -> Result<EntityRenderPin, EntityError> {
        self.entities.borrow_mut().pin_render(entity)?;
        Ok(EntityRenderPin::new(self.self_weak.clone(), entity))
    }

    pub(crate) fn entity_is_live(&self, entity: EntityId) -> bool {
        self.entities.borrow().is_live(entity)
    }

    pub(crate) fn entity_update_admission(
        &self,
        entity: EntityId,
        origin: CodeOrigin,
    ) -> EntityUpdateAdmission {
        self.entities.borrow().update_admission(entity, origin)
    }

    pub(crate) fn release_entity_render_pin(&self, entity: EntityId) {
        let removed = match self.entities.borrow_mut().unpin_render(entity) {
            Ok(removed) => removed,
            Err(EntityError::Stale { .. }) => return,
            Err(error) => panic!("Entity render-pin invariant failed: {error}"),
        };
        if let Some(removed) = removed {
            self.queue_entity_close(removed);
        }
    }

    pub(crate) fn release_entity(&self, entity: EntityId) {
        let removed = match self.entities.borrow_mut().release(entity) {
            Ok(removed) => removed,
            Err(EntityError::Stale { .. }) => return,
            Err(error) => panic!("entity lease invariant failed: {error}"),
        };
        if let Some(removed) = removed {
            self.queue_entity_close(removed);
        }
    }

    fn queue_entity_close(&self, removed: RemovedEntity) {
        self.resource_dependencies.borrow_mut().remove(removed.id);
        self.invalidate_view_placements_for_entity(removed.id);
        self.release_view_placements_for_entity(removed.id);
        let owner = removed.origin.owner();
        let state = { self.owners.borrow().state(owner) };
        match state {
            Ok(OwnerState::Open) => {
                if self.begin_owner_close(owner).is_err() {
                    self.owners.borrow_mut().poison(owner);
                    std::mem::forget(removed);
                    return;
                }
            }
            Ok(OwnerState::Closing) => {}
            Ok(OwnerState::Poisoned) | Err(_) => {
                std::mem::forget(removed);
                return;
            }
        }
        let mut pending = self.pending_owner_reaps.borrow_mut();
        if let Some(close) = pending.iter_mut().find(|close| close.owner == owner) {
            close.entities.push(removed);
        } else {
            pending.push(PendingOwnerClose {
                owner,
                entities: vec![removed],
            });
        }
        drop(pending);
        self.reap_pending_owner_closures();
    }

    pub(crate) fn queue_owner_close(&self, owner: OwnerId) {
        self.queue_owner_closes(std::iter::once(owner));
    }

    pub(crate) fn fence_owner_closes(&self, owners: impl IntoIterator<Item = OwnerId>) {
        let mut closable = Vec::new();
        let mut seen = HashSet::new();
        for owner in owners {
            if !seen.insert(owner) {
                continue;
            }
            let state = self.owners.borrow().state(owner);
            match state {
                Ok(OwnerState::Open) => {
                    if self.begin_owner_close(owner).is_err() {
                        let _ = self.begin_async_owner_subtree_close(owner);
                        self.owners.borrow_mut().poison(owner);
                        self.request_restart(RuntimeRestartReason::AsyncWorkAccounting { owner });
                        closable.push(owner);
                        continue;
                    }
                }
                Ok(OwnerState::Closing) => {}
                Ok(OwnerState::Poisoned) => {
                    let _ = self.begin_async_owner_subtree_close(owner);
                    self.request_restart(RuntimeRestartReason::AsyncWorkAccounting { owner });
                }
                Err(OwnerError::Stale { .. }) => continue,
                Err(_) => {
                    self.owners.borrow_mut().poison(owner);
                    self.request_restart(RuntimeRestartReason::AsyncWorkAccounting { owner });
                    continue;
                }
            }
            closable.push(owner);
        }

        let mut pending = self.pending_owner_reaps.borrow_mut();
        for owner in closable {
            if !pending.iter().any(|close| close.owner == owner) {
                pending.push(PendingOwnerClose {
                    owner,
                    entities: Vec::new(),
                });
            }
        }
    }

    pub(crate) fn queue_owner_closes(&self, owners: impl IntoIterator<Item = OwnerId>) {
        self.fence_owner_closes(owners);
        self.reap_pending_owner_closures();
    }

    pub(crate) fn defer_owner_reaping(&self) -> OwnerReapDeferralGuard<'_> {
        let depth = self
            .owner_reap_deferrals
            .get()
            .checked_add(1)
            .expect("owner-reap deferral depth overflow");
        self.owner_reap_deferrals.set(depth);
        OwnerReapDeferralGuard {
            depth: &self.owner_reap_deferrals,
        }
    }

    #[cfg(test)]
    pub(crate) fn owner_reaping_is_deferred_for_test(&self) -> bool {
        self.owner_reap_deferrals.get() != 0
    }

    pub(crate) fn defer_owner_reaping_owned(
        &self,
        allow_extension_closing: bool,
    ) -> OwnedOwnerReapDeferralGuard {
        let depth = self
            .owner_reap_deferrals
            .get()
            .checked_add(1)
            .expect("owner-reap deferral depth overflow");
        self.owner_reap_deferrals.set(depth);
        OwnedOwnerReapDeferralGuard {
            runtime: self.self_weak.clone(),
            depth: Rc::clone(&self.owner_reap_deferrals),
            allow_extension_closing,
            active: true,
        }
    }

    pub(crate) fn reap_pending_owner_closures(&self) -> bool {
        self.reap_pending_owner_closures_inner(false)
    }

    pub(crate) fn owner_async_work_is_empty(&self, owner: OwnerId) -> Result<bool, OwnerError> {
        let owners = self.owners.borrow().subtree_postorder(owner)?;
        Ok(self.tasks.borrow().ids_for_owners(&owners).is_empty()
            && self
                .subscriptions
                .borrow()
                .ids_for_owners(&owners)
                .is_empty())
    }

    fn reap_pending_owner_closures_after_async_reap(&self) -> bool {
        self.reap_pending_owner_closures_inner(true)
    }

    fn reap_pending_owner_closures_inner(&self, mut async_reaped: bool) -> bool {
        if self.owner_reap_deferrals.get() != 0 {
            if matches!(
                self.owner_reap_state.get(),
                OwnerReapState::Reaping | OwnerReapState::RerunRequested
            ) {
                self.owner_reap_state.set(OwnerReapState::RerunRequested);
            }
            return false;
        }
        match self.owner_reap_state.get() {
            OwnerReapState::Idle if self.pending_owner_reaps.borrow().is_empty() => return false,
            OwnerReapState::Idle => self.owner_reap_state.set(OwnerReapState::Reaping),
            OwnerReapState::Reaping | OwnerReapState::RerunRequested => {
                self.owner_reap_state.set(OwnerReapState::RerunRequested);
                return false;
            }
        }
        let _guard = OwnerReapGuard {
            state: &self.owner_reap_state,
        };
        let mut first_panic = None;
        let mut did_work = false;

        loop {
            if async_reaped {
                async_reaped = false;
            } else {
                let async_reap =
                    catch_unwind(AssertUnwindSafe(|| self.reap_acknowledged_async_work()));
                match async_reap {
                    Ok(reaped) => did_work |= reaped,
                    Err(panic) => remember_first_panic(&mut first_panic, Some(panic)),
                }
            }

            let pending = self.pending_owner_reaps.take();
            let mut blocked = Vec::new();
            for mut close in pending {
                let owner = close.owner;
                let order = match self.owners.borrow().closing_subtree_postorder(owner) {
                    Ok(order) => order,
                    Err(OwnerError::Stale { .. }) if close.entities.is_empty() => {
                        did_work = true;
                        continue;
                    }
                    Err(OwnerError::Poisoned { .. }) if close.entities.is_empty() => {
                        match self.owner_async_work_is_empty(owner) {
                            Ok(true) => did_work = true,
                            Ok(false) => blocked.push(close),
                            Err(_) => std::mem::forget(close),
                        }
                        continue;
                    }
                    Err(OwnerError::Stale { .. } | OwnerError::Poisoned { .. }) => {
                        did_work = true;
                        std::mem::forget(close);
                        continue;
                    }
                    Err(_) => {
                        did_work = true;
                        self.owners.borrow_mut().poison(owner);
                        std::mem::forget(close);
                        continue;
                    }
                };
                let poll = self.task_groups.borrow_mut().poll(
                    owner,
                    &order,
                    &self.tasks.borrow(),
                    &self.subscriptions.borrow(),
                );
                let proof = match poll {
                    QuiescencePoll::Ready(proof) => proof,
                    QuiescencePoll::Pending => {
                        blocked.push(close);
                        continue;
                    }
                    QuiescencePoll::TimedOut(reason) => {
                        self.request_restart(reason);
                        blocked.push(close);
                        continue;
                    }
                };
                let finished = catch_unwind(AssertUnwindSafe(|| {
                    self.finish_owner_close(owner, proof, &mut close.entities)
                }));
                match finished {
                    Ok(Ok(())) => did_work = true,
                    Ok(Err(
                        OwnerError::ActiveCarriers { .. }
                        | OwnerError::BusyCode { .. }
                        | OwnerError::QuiescencePending { .. },
                    )) => blocked.push(close),
                    Ok(Err(_)) => {
                        did_work = true;
                        self.owners.borrow_mut().poison(owner);
                        std::mem::forget(close);
                    }
                    Err(panic) => {
                        did_work = true;
                        self.owners.borrow_mut().poison(owner);
                        self.request_restart(RuntimeRestartReason::AsyncWorkAccounting { owner });
                        if !close.entities.is_empty() {
                            std::mem::forget(close);
                        }
                        remember_first_panic(&mut first_panic, Some(panic));
                    }
                }
            }

            let mut pending = self.pending_owner_reaps.borrow_mut();
            for mut close in blocked {
                if let Some(existing) = pending
                    .iter_mut()
                    .find(|existing| existing.owner == close.owner)
                {
                    existing.entities.append(&mut close.entities);
                } else {
                    pending.push(close);
                }
            }
            drop(pending);

            if self.owner_reap_state.replace(OwnerReapState::Reaping)
                != OwnerReapState::RerunRequested
            {
                break;
            }
        }

        resume_first_panic(first_panic);
        did_work
    }

    fn validate_handler_origin(&self, handler: HandlerId) -> Result<(), HandlerError> {
        let kind = {
            let owners = self.owners.borrow();
            owners
                .validate_user_origin(handler.origin(), self.epoch.get())
                .map_err(|error| match error {
                    OwnerError::Stale { .. } | OwnerError::EpochMismatch { .. } => {
                        HandlerError::Stale { handler }
                    }
                    error => HandlerError::Owner(error),
                })?;
            owners
                .kind(handler.origin().owner())
                .map_err(HandlerError::Owner)?
        };
        self.extensions
            .borrow()
            .validate_session_admission(handler.origin().owner(), kind)
            .map_err(HandlerError::Owner)
    }

    fn validate_handler_target(&self, target: HandlerTarget) -> Result<(), HandlerError> {
        match target {
            HandlerTarget::Application => Ok(()),
            HandlerTarget::Entity(entity) if self.entities.borrow().is_live(entity) => Ok(()),
            HandlerTarget::Entity(_) => Err(HandlerError::TargetStale),
        }
    }

    fn restore_handler(&self, handler: HandlerId, entry: HandlerEntry) -> Result<(), HandlerError> {
        let CodeEntry {
            value,
            origin,
            metadata: _,
            carrier,
        } = entry;
        let owner_state = self.owners.borrow().state(origin.owner());
        match owner_state {
            Ok(OwnerState::Open) => {}
            Ok(OwnerState::Closing) => {
                return self.discard_taken_handler(
                    handler,
                    origin,
                    value,
                    carrier,
                    HandlerError::Owner(OwnerError::Closing {
                        owner: origin.owner(),
                    }),
                );
            }
            Ok(OwnerState::Poisoned) => {
                return self.discard_taken_handler(
                    handler,
                    origin,
                    value,
                    carrier,
                    HandlerError::Owner(OwnerError::Poisoned {
                        owner: origin.owner(),
                    }),
                );
            }
            Err(error) => {
                return self.discard_taken_handler(
                    handler,
                    origin,
                    value,
                    carrier,
                    HandlerError::Owner(error),
                );
            }
        }
        self.restore_taken_handler_value(handler, origin, value, carrier)
    }

    fn discard_taken_handler(
        &self,
        handler: HandlerId,
        origin: CodeOrigin,
        value: HandlerFn,
        carrier: crate::census::CarrierId,
        error: HandlerError,
    ) -> Result<(), HandlerError> {
        self.restore_taken_handler_value(handler, origin, value, carrier)?;
        let removed = self
            .handlers
            .borrow_mut()
            .remove(handler.slot)
            .expect("a restored handler must be removable");
        self.drop_handler_entries(std::iter::once(removed));
        Err(error)
    }

    fn restore_taken_handler_value(
        &self,
        handler: HandlerId,
        origin: CodeOrigin,
        value: HandlerFn,
        carrier: crate::census::CarrierId,
    ) -> Result<(), HandlerError> {
        let restored = self.handlers.borrow_mut().restore(handler.slot, value);
        if let Err(error) = restored {
            self.owners.borrow_mut().poison(origin.owner());
            let outcome = self.drop_carrier_value(
                origin,
                carrier,
                error.into_value(),
                OwnerReapPolicy::AfterSuccessfulRelease,
            );
            let mut first_panic = None;
            self.remember_carrier_teardown(
                origin,
                outcome,
                CarrierDropFaultPolicy::RequestRestart,
                &mut first_panic,
            );
            resume_first_panic(first_panic);
            return Err(HandlerError::Stale { handler });
        }
        Ok(())
    }

    fn discard_unrestorable_handler(&self, handler: HandlerId, entry: HandlerEntry) {
        self.owners.borrow_mut().poison(handler.origin().owner());
        self.drop_handler_entries(std::iter::once(entry));
    }

    fn drop_handler_entries(&self, entries: impl IntoIterator<Item = HandlerEntry>) {
        let mut first_panic = None;
        let (all_released, fallback_owner) = self.collect_handler_panics(
            entries,
            CarrierDropFaultPolicy::RequestRestart,
            &mut first_panic,
        );
        self.remember_owner_reap_after_clean_batch(
            all_released,
            fallback_owner,
            CarrierDropFaultPolicy::RequestRestart,
            &mut first_panic,
        );
        resume_first_panic(first_panic);
    }

    pub(crate) fn teardown_resource_scopes(
        &self,
        failure_owner: OwnerId,
        owners: &[OwnerId],
        scopes: &[ScopeId],
    ) -> Result<(), ResourceError> {
        self.teardown_resource_scopes_with_fault_policy(
            failure_owner,
            owners,
            scopes,
            CarrierDropFaultPolicy::RequestRestart,
        )
    }

    pub(crate) fn teardown_resource_scopes_for_ui_shutdown(
        &self,
        failure_owner: OwnerId,
        owners: &[OwnerId],
        scopes: &[ScopeId],
    ) -> Result<(), ResourceError> {
        self.teardown_resource_scopes_with_fault_policy(
            failure_owner,
            owners,
            scopes,
            CarrierDropFaultPolicy::DeferToBoundary,
        )
    }

    fn teardown_resource_scopes_with_fault_policy(
        &self,
        failure_owner: OwnerId,
        owners: &[OwnerId],
        scopes: &[ScopeId],
        fault_policy: CarrierDropFaultPolicy,
    ) -> Result<(), ResourceError> {
        self.resources
            .borrow()
            .validate_remove_scopes_and_owners(scopes, owners)?;
        self.resource_migration_codecs
            .borrow()
            .validate_remove_scopes_and_owners(scopes, owners)
            .map_err(|_| OwnerError::BusyCode {
                owner: failure_owner,
            })?;
        let scope_owners = {
            let arena = self.resource_scopes.borrow();
            scopes
                .iter()
                .map(|scope| arena.owner(*scope).map(|owner| (*scope, owner)))
                .collect::<Result<HashMap<_, _>, _>>()?
        };
        let handlers = self
            .handlers
            .borrow_mut()
            .remove_owners(owners)
            .map_err(|_| OwnerError::BusyCode {
                owner: failure_owner,
            })?;
        let scope_factories = self
            .scope_factories
            .borrow_mut()
            .remove_owners(owners)
            .map_err(|_| OwnerError::BusyCode {
                owner: failure_owner,
            })?;
        let migration_codecs = match self
            .resource_migration_codecs
            .borrow_mut()
            .remove_scopes_and_owners(scopes, owners)
        {
            Ok(codecs) => codecs,
            Err(_) => {
                self.drop_scope_entries_in_order(
                    owners,
                    &scope_owners,
                    RemovedOwnerEntries {
                        handlers,
                        scope_factories,
                        resources: Vec::new(),
                        migration_codecs: Vec::new(),
                    },
                    fault_policy,
                );
                return Err(OwnerError::BusyCode {
                    owner: failure_owner,
                }
                .into());
            }
        };
        let resources = {
            let mut store = self.resources.borrow_mut();
            let mut resources = match store.remove_scopes(scopes) {
                Ok(resources) => resources,
                Err(error) => {
                    drop(store);
                    self.drop_scope_entries_in_order(
                        owners,
                        &scope_owners,
                        RemovedOwnerEntries {
                            handlers,
                            scope_factories,
                            resources: Vec::new(),
                            migration_codecs,
                        },
                        fault_policy,
                    );
                    return Err(error);
                }
            };
            match store.remove_owners(owners) {
                Ok(owned) => resources.extend(owned),
                Err(error) => {
                    drop(store);
                    self.drop_scope_entries_in_order(
                        owners,
                        &scope_owners,
                        RemovedOwnerEntries {
                            handlers,
                            scope_factories,
                            resources,
                            migration_codecs,
                        },
                        fault_policy,
                    );
                    return Err(error);
                }
            }
            resources
        };
        self.invalidate_resource_dependencies_for_slots(
            resources
                .iter()
                .filter(|entry| entry.announced)
                .map(|entry| entry.slot),
        );
        self.drop_scope_entries_in_order(
            owners,
            &scope_owners,
            RemovedOwnerEntries {
                handlers,
                scope_factories,
                resources,
                migration_codecs,
            },
            fault_policy,
        );
        Ok(())
    }

    fn drop_owner_entries_in_order(
        &self,
        owners: &[OwnerId],
        handlers: Vec<HandlerEntry>,
        scope_factories: Vec<ScopeFactoryEntry>,
        resources: Vec<RemovedResource>,
        migration_codecs: Vec<ResourceMigrationCodecEntry>,
    ) {
        let mut first_panic = None;
        let (all_released, fallback_owner) = self.collect_owner_entry_panics(
            owners,
            None,
            RemovedOwnerEntries {
                handlers,
                scope_factories,
                resources,
                migration_codecs,
            },
            CarrierDropFaultPolicy::DeferToBoundary,
            &mut first_panic,
        );
        self.remember_owner_reap_after_clean_batch(
            all_released,
            fallback_owner,
            CarrierDropFaultPolicy::DeferToBoundary,
            &mut first_panic,
        );
        resume_first_panic(first_panic);
    }

    fn drop_scope_entries_in_order(
        &self,
        owners: &[OwnerId],
        scope_owners: &HashMap<ScopeId, OwnerId>,
        removed: RemovedOwnerEntries,
        fault_policy: CarrierDropFaultPolicy,
    ) {
        let mut first_panic = None;
        let (all_released, fallback_owner) = self.collect_owner_entry_panics(
            owners,
            Some(scope_owners),
            removed,
            fault_policy,
            &mut first_panic,
        );
        self.remember_owner_reap_after_clean_batch(
            all_released,
            fallback_owner,
            fault_policy,
            &mut first_panic,
        );
        resume_first_panic(first_panic);
    }

    fn collect_owner_entry_panics(
        &self,
        owners: &[OwnerId],
        scope_owners: Option<&HashMap<ScopeId, OwnerId>>,
        removed: RemovedOwnerEntries,
        fault_policy: CarrierDropFaultPolicy,
        first_panic: &mut Option<PanicPayload>,
    ) -> (bool, Option<OwnerId>) {
        let RemovedOwnerEntries {
            handlers,
            scope_factories,
            resources,
            migration_codecs,
        } = removed;
        let positions: HashMap<_, _> = owners
            .iter()
            .copied()
            .enumerate()
            .map(|(position, owner)| (owner, position))
            .collect();
        let mut entries: Vec<RemovedOwnerEntries> = (0..owners.len())
            .map(|_| RemovedOwnerEntries::default())
            .collect();
        let mut residual_handlers = Vec::new();
        let mut residual_scope_factories = Vec::new();
        let mut residual_resources = Vec::new();
        let mut residual_migration_codecs = Vec::new();

        for handler in handlers {
            if let Some(position) = positions.get(&handler.origin.owner()).copied() {
                entries[position].handlers.push(handler);
            } else {
                residual_handlers.push(handler);
            }
        }
        for factory in scope_factories {
            if let Some(position) = positions.get(&factory.origin.owner()).copied() {
                entries[position].scope_factories.push(factory);
            } else {
                residual_scope_factories.push(factory);
            }
        }
        for resource in resources {
            let origin_position = positions.get(&resource.origin.owner()).copied();
            let scope_position = scope_owners
                .and_then(|scope_owners| scope_owners.get(&resource.scope))
                .and_then(|owner| positions.get(owner))
                .copied();
            let position = match (origin_position, scope_position) {
                (Some(origin), Some(scope)) => Some(origin.min(scope)),
                (origin, scope) => origin.or(scope),
            };
            if let Some(position) = position {
                entries[position].resources.push(resource);
            } else {
                residual_resources.push(resource);
            }
        }
        for codec in migration_codecs {
            if let Some(position) = positions.get(&codec.origin.owner()).copied() {
                entries[position].migration_codecs.push(codec);
            } else {
                residual_migration_codecs.push(codec);
            }
        }

        let mut all_released = true;
        let mut fallback_owner = None;
        for entry in entries {
            let handlers = self.collect_handler_panics(entry.handlers, fault_policy, first_panic);
            all_released &= handlers.0;
            fallback_owner = fallback_owner.or(handlers.1);
            let factories =
                self.collect_scope_factory_panics(entry.scope_factories, fault_policy, first_panic);
            all_released &= factories.0;
            fallback_owner = fallback_owner.or(factories.1);
            let resources =
                self.collect_resource_panics(entry.resources, fault_policy, first_panic);
            all_released &= resources.0;
            fallback_owner = fallback_owner.or(resources.1);
            let codecs = self.collect_migration_codec_panics(
                entry.migration_codecs,
                fault_policy,
                first_panic,
            );
            all_released &= codecs.0;
            fallback_owner = fallback_owner.or(codecs.1);
        }
        let handlers = self.collect_handler_panics(residual_handlers, fault_policy, first_panic);
        all_released &= handlers.0;
        fallback_owner = fallback_owner.or(handlers.1);
        let factories =
            self.collect_scope_factory_panics(residual_scope_factories, fault_policy, first_panic);
        all_released &= factories.0;
        fallback_owner = fallback_owner.or(factories.1);
        let resources = self.collect_resource_panics(residual_resources, fault_policy, first_panic);
        all_released &= resources.0;
        fallback_owner = fallback_owner.or(resources.1);
        let codecs = self.collect_migration_codec_panics(
            residual_migration_codecs,
            fault_policy,
            first_panic,
        );
        all_released &= codecs.0;
        fallback_owner = fallback_owner.or(codecs.1);
        (all_released, fallback_owner)
    }

    fn collect_migration_codec_panics(
        &self,
        codecs: impl IntoIterator<Item = ResourceMigrationCodecEntry>,
        fault_policy: CarrierDropFaultPolicy,
        first_panic: &mut Option<PanicPayload>,
    ) -> (bool, Option<OwnerId>) {
        let mut all_released = true;
        let mut fallback_owner = None;
        for codec in codecs {
            fallback_owner.get_or_insert(codec.origin.owner());
            let outcome = self.drop_carrier_value(
                codec.origin,
                codec.carrier,
                codec.value,
                OwnerReapPolicy::Deferred,
            );
            all_released &=
                self.remember_carrier_teardown(codec.origin, outcome, fault_policy, first_panic);
        }
        (all_released, fallback_owner)
    }

    fn collect_handler_panics(
        &self,
        entries: impl IntoIterator<Item = HandlerEntry>,
        fault_policy: CarrierDropFaultPolicy,
        first_panic: &mut Option<PanicPayload>,
    ) -> (bool, Option<OwnerId>) {
        let mut all_released = true;
        let mut fallback_owner = None;
        for entry in entries {
            fallback_owner.get_or_insert(entry.origin.owner());
            let outcome = self.drop_carrier_value(
                entry.origin,
                entry.carrier,
                entry.value,
                OwnerReapPolicy::Deferred,
            );
            all_released &=
                self.remember_carrier_teardown(entry.origin, outcome, fault_policy, first_panic);
        }
        (all_released, fallback_owner)
    }

    fn collect_scope_factory_panics(
        &self,
        entries: impl IntoIterator<Item = ScopeFactoryEntry>,
        fault_policy: CarrierDropFaultPolicy,
        first_panic: &mut Option<PanicPayload>,
    ) -> (bool, Option<OwnerId>) {
        let mut all_released = true;
        let mut fallback_owner = None;
        for entry in entries {
            fallback_owner.get_or_insert(entry.origin.owner());
            let outcome = self.drop_carrier_value(
                entry.origin,
                entry.carrier,
                entry.value,
                OwnerReapPolicy::Deferred,
            );
            all_released &=
                self.remember_carrier_teardown(entry.origin, outcome, fault_policy, first_panic);
        }
        (all_released, fallback_owner)
    }

    fn collect_resource_panics(
        &self,
        resources: impl IntoIterator<Item = RemovedResource>,
        fault_policy: CarrierDropFaultPolicy,
        first_panic: &mut Option<PanicPayload>,
    ) -> (bool, Option<OwnerId>) {
        let mut all_released = true;
        let mut fallback_owner = None;
        for resource in resources {
            fallback_owner.get_or_insert(resource.origin.owner());
            let outcome = self.drop_carrier_value(
                resource.origin,
                resource.carrier,
                resource.value,
                OwnerReapPolicy::Deferred,
            );
            all_released &=
                self.remember_carrier_teardown(resource.origin, outcome, fault_policy, first_panic);
        }
        (all_released, fallback_owner)
    }

    pub(crate) fn drop_resource_entries(
        &self,
        resources: impl IntoIterator<Item = RemovedResource>,
    ) {
        let mut first_panic = None;
        let (all_released, fallback_owner) = self.collect_resource_panics(
            resources,
            CarrierDropFaultPolicy::RequestRestart,
            &mut first_panic,
        );
        self.remember_owner_reap_after_clean_batch(
            all_released,
            fallback_owner,
            CarrierDropFaultPolicy::RequestRestart,
            &mut first_panic,
        );
        resume_first_panic(first_panic);
    }

    pub(crate) fn drop_resource_value<T>(
        &self,
        origin: CodeOrigin,
        carrier: crate::census::CarrierId,
        value: T,
    ) {
        let outcome = self.drop_carrier_value(
            origin,
            carrier,
            value,
            OwnerReapPolicy::AfterSuccessfulRelease,
        );
        let mut first_panic = None;
        self.remember_carrier_teardown(
            origin,
            outcome,
            CarrierDropFaultPolicy::RequestRestart,
            &mut first_panic,
        );
        resume_first_panic(first_panic);
    }

    pub(crate) fn drop_resource_value_deferred<T>(
        &self,
        origin: CodeOrigin,
        carrier: crate::census::CarrierId,
        value: T,
    ) -> CarrierTeardownOutcome {
        let outcome = self.drop_carrier_value(origin, carrier, value, OwnerReapPolicy::Deferred);
        if matches!(&outcome, CarrierTeardownOutcome::ValueDropPanicked(_)) {
            self.request_restart(RuntimeRestartReason::CarrierValueDropPanicked {
                owner: origin.owner(),
            });
        }
        outcome
    }

    fn remember_carrier_teardown(
        &self,
        origin: CodeOrigin,
        outcome: CarrierTeardownOutcome,
        fault_policy: CarrierDropFaultPolicy,
        first_panic: &mut Option<PanicPayload>,
    ) -> bool {
        match outcome {
            CarrierTeardownOutcome::Released => true,
            CarrierTeardownOutcome::ValueDropPanicked(panic) => {
                if matches!(fault_policy, CarrierDropFaultPolicy::RequestRestart) {
                    self.request_restart(RuntimeRestartReason::CarrierValueDropPanicked {
                        owner: origin.owner(),
                    });
                }
                remember_first_panic(first_panic, Some(panic));
                false
            }
            CarrierTeardownOutcome::OwnerReapPanicked(panic) => {
                remember_first_panic(first_panic, Some(panic));
                false
            }
            CarrierTeardownOutcome::AccountingFault => false,
        }
    }

    fn remember_owner_reap_after_clean_batch(
        &self,
        all_released: bool,
        fallback_owner: Option<OwnerId>,
        fault_policy: CarrierDropFaultPolicy,
        first_panic: &mut Option<PanicPayload>,
    ) {
        let Some(fallback_owner) = fallback_owner.filter(|_| all_released) else {
            return;
        };
        if let Err(panic) = catch_unwind(AssertUnwindSafe(|| self.reap_pending_owner_closures())) {
            if matches!(fault_policy, CarrierDropFaultPolicy::RequestRestart) {
                self.record_unattributed_owner_reap_fault(fallback_owner);
            }
            remember_first_panic(first_panic, Some(panic));
        }
    }

    pub(crate) fn record_carrier_accounting_fault(&self, owner: OwnerId) {
        self.record_carrier_accounting_fault_with_policy(
            owner,
            CarrierDropFaultPolicy::RequestRestart,
        );
    }

    fn record_carrier_accounting_fault_with_policy(
        &self,
        owner: OwnerId,
        fault_policy: CarrierDropFaultPolicy,
    ) {
        self.poison_owner(owner);
        if matches!(fault_policy, CarrierDropFaultPolicy::RequestRestart) {
            self.request_restart(RuntimeRestartReason::AsyncWorkAccounting { owner });
        }
    }

    fn record_unattributed_owner_reap_fault(&self, fallback_owner: OwnerId) {
        self.flush_pending_restart_reason();
        let already_attributed = matches!(
            &*self.runtime_gate.borrow(),
            RuntimeGate::FinalExit | RuntimeGate::RestartPending(_)
        );
        if !already_attributed {
            self.record_carrier_accounting_fault(fallback_owner);
        }
    }

    /// Completes an execution lease after its callback and sibling cleanup have been isolated.
    ///
    /// The outer lease always unregisters without starting the owner reaper. A clean compound
    /// boundary then runs at most one explicit reaper pass, while a callback or cleanup panic stays
    /// primary over any later reaper failure.
    pub(crate) fn finish_compound_execution(
        &self,
        active: CodeLease,
        cleanup_released: bool,
        mut first_panic: Option<PanicPayload>,
    ) {
        let primary_caught = first_panic.is_some();
        if primary_caught {
            self.commit_innermost_unwind_first_fault_reservation();
        }
        debug_assert!(
            active.belongs_to(self),
            "an execution lease must finish through its registering runtime"
        );
        let origin = active.origin();
        let active_unregister = catch_unwind(AssertUnwindSafe(|| active.unregister_without_reap()));
        let active_released = match active_unregister {
            Ok(Ok(())) => true,
            Ok(Err(_)) => {
                self.record_carrier_accounting_fault_isolated(origin.owner());
                false
            }
            Err(panic) => {
                self.record_carrier_accounting_fault_isolated(origin.owner());
                let _ = dispose_panic_payload(panic);
                false
            }
        };

        if !primary_caught
            && cleanup_released
            && active_released
            && self.require_user_dispatch_open().is_ok()
            && let Err(reaper_panic) =
                catch_unwind(AssertUnwindSafe(|| self.reap_pending_owner_closures()))
        {
            remember_first_panic(&mut first_panic, Some(reaper_panic));
            if let Err(attribution_panic) = catch_unwind(AssertUnwindSafe(|| {
                self.record_unattributed_owner_reap_fault(origin.owner())
            })) {
                let _ = dispose_panic_payload(attribution_panic);
            }
        }

        resume_first_panic(first_panic);
    }

    fn record_carrier_accounting_fault_isolated(&self, owner: OwnerId) {
        if let Err(panic) = catch_unwind(AssertUnwindSafe(|| {
            self.record_carrier_accounting_fault(owner)
        })) {
            let _ = dispose_panic_payload(panic);
        }
    }

    /// Destroys one frame-local carrier under the accounting authority that created its lease.
    ///
    /// The lease chooses this runtime before entering this method. Unregistration happens only
    /// after the value is destroyed. A destructor panic leaves a named census blocker, poisons the
    /// owner, and requests supervised restart.
    pub(crate) fn finish_frame_carrier_value<T>(
        &self,
        origin: CodeOrigin,
        carrier: CarrierId,
        value: T,
        reap: OwnerReapPolicy,
        fault_policy: CarrierDropFaultPolicy,
    ) -> FrameCarrierFinish {
        let reap_deferral = self.defer_owner_reaping();
        let active = match catch_unwind(AssertUnwindSafe(|| {
            self.register_static_code(
                origin,
                CodeCarrierKind::ActiveExecution,
                "frame carrier teardown",
            )
        })) {
            Ok(active) => active,
            Err(panic) => {
                self.record_carrier_accounting_fault_with_policy(origin.owner(), fault_policy);
                let _ = dispose_panic_payload(panic);
                if let Err(panic) = catch_unwind(AssertUnwindSafe(|| drop(value))) {
                    let _ = dispose_panic_payload(panic);
                }
                return FrameCarrierFinish::AccountingFault;
            }
        };

        let value_drop = catch_unwind(AssertUnwindSafe(|| drop(value)));
        let active_unregister = catch_unwind(AssertUnwindSafe(|| active.unregister_without_reap()));
        if let Err(panic) = value_drop {
            self.poison_owner(origin.owner());
            if matches!(fault_policy, CarrierDropFaultPolicy::RequestRestart) {
                self.request_restart(RuntimeRestartReason::UiFrameCarrierDropPanicked {
                    owner: origin.owner(),
                });
            }
            match active_unregister {
                Ok(Ok(())) => {}
                Ok(Err(_)) => {
                    self.record_carrier_accounting_fault_with_policy(origin.owner(), fault_policy);
                }
                Err(accounting_panic) => {
                    self.record_carrier_accounting_fault_with_policy(origin.owner(), fault_policy);
                    let _ = dispose_panic_payload(accounting_panic);
                }
            }
            let _ = dispose_panic_payload(panic);
            return FrameCarrierFinish::DropPanicked;
        }

        match active_unregister {
            Ok(Ok(())) => {}
            Ok(Err(_)) => {
                self.record_carrier_accounting_fault_with_policy(origin.owner(), fault_policy);
                return FrameCarrierFinish::AccountingFault;
            }
            Err(panic) => {
                self.record_carrier_accounting_fault_with_policy(origin.owner(), fault_policy);
                let _ = dispose_panic_payload(panic);
                return FrameCarrierFinish::AccountingFault;
            }
        }

        match catch_unwind(AssertUnwindSafe(|| self.unregister_carrier(carrier))) {
            Ok(Ok(())) => {}
            Ok(Err(_)) => {
                self.record_carrier_accounting_fault_with_policy(origin.owner(), fault_policy);
                return FrameCarrierFinish::AccountingFault;
            }
            Err(panic) => {
                self.record_carrier_accounting_fault_with_policy(origin.owner(), fault_policy);
                let _ = dispose_panic_payload(panic);
                return FrameCarrierFinish::AccountingFault;
            }
        }

        drop(reap_deferral);
        match reap {
            OwnerReapPolicy::Deferred => FrameCarrierFinish::Dropped,
            OwnerReapPolicy::AfterSuccessfulRelease => {
                match catch_unwind(AssertUnwindSafe(|| self.reap_pending_owner_closures())) {
                    Ok(_) => FrameCarrierFinish::Dropped,
                    Err(panic) => {
                        if matches!(fault_policy, CarrierDropFaultPolicy::RequestRestart) {
                            self.record_unattributed_owner_reap_fault(origin.owner());
                        }
                        let _ = dispose_panic_payload(panic);
                        FrameCarrierFinish::AccountingFault
                    }
                }
            }
        }
    }

    pub(crate) fn drop_carrier_value<T>(
        &self,
        origin: CodeOrigin,
        carrier: crate::census::CarrierId,
        value: T,
        reap: OwnerReapPolicy,
    ) -> CarrierTeardownOutcome {
        let reap_deferral = self.defer_owner_reaping();
        let active = match catch_unwind(AssertUnwindSafe(|| {
            self.register_static_code(origin, CodeCarrierKind::ActiveExecution, "carrier teardown")
        })) {
            Ok(active) => active,
            Err(accounting_panic) => {
                self.record_carrier_accounting_fault(origin.owner());
                if let Err(value_panic) = catch_unwind(AssertUnwindSafe(|| drop(value))) {
                    self.poison_owner(origin.owner());
                    let _ = dispose_panic_payload(value_panic);
                }
                let _ = dispose_panic_payload(accounting_panic);
                return CarrierTeardownOutcome::AccountingFault;
            }
        };

        let value_panic = catch_unwind(AssertUnwindSafe(|| drop(value))).err();
        let active_unregister = catch_unwind(AssertUnwindSafe(|| active.unregister_without_reap()));

        if let Some(primary_panic) = value_panic {
            self.poison_owner(origin.owner());
            match active_unregister {
                Ok(Ok(())) => {}
                Ok(Err(_)) => self.record_carrier_accounting_fault(origin.owner()),
                Err(accounting_panic) => {
                    self.record_carrier_accounting_fault(origin.owner());
                    let _ = dispose_panic_payload(accounting_panic);
                }
            }
            return CarrierTeardownOutcome::ValueDropPanicked(primary_panic);
        }

        match active_unregister {
            Ok(Ok(())) => {}
            Ok(Err(_)) => {
                self.record_carrier_accounting_fault(origin.owner());
                return CarrierTeardownOutcome::AccountingFault;
            }
            Err(accounting_panic) => {
                self.record_carrier_accounting_fault(origin.owner());
                let _ = dispose_panic_payload(accounting_panic);
                return CarrierTeardownOutcome::AccountingFault;
            }
        }

        match catch_unwind(AssertUnwindSafe(|| {
            self.census.borrow_mut().unregister(carrier)
        })) {
            Ok(Ok(())) => {}
            Ok(Err(_)) => {
                self.record_carrier_accounting_fault(origin.owner());
                return CarrierTeardownOutcome::AccountingFault;
            }
            Err(accounting_panic) => {
                self.record_carrier_accounting_fault(origin.owner());
                let _ = dispose_panic_payload(accounting_panic);
                return CarrierTeardownOutcome::AccountingFault;
            }
        }

        drop(reap_deferral);
        match reap {
            OwnerReapPolicy::Deferred => CarrierTeardownOutcome::Released,
            OwnerReapPolicy::AfterSuccessfulRelease => {
                match catch_unwind(AssertUnwindSafe(|| self.reap_pending_owner_closures())) {
                    Ok(_) => CarrierTeardownOutcome::Released,
                    Err(panic) => {
                        self.record_unattributed_owner_reap_fault(origin.owner());
                        CarrierTeardownOutcome::OwnerReapPanicked(panic)
                    }
                }
            }
        }
    }

    fn drain_originated<T>(
        &self,
        mut items: Vec<T>,
        origin: impl Fn(&T) -> CodeOrigin,
    ) -> OriginDrain<T> {
        let restart = self.require_user_dispatch_open().err();
        let owners = self.owners.borrow();
        let epoch = self.epoch.get();
        let rejected = items
            .extract_if(.., |item| {
                restart.is_some() || owners.validate_user_origin(origin(item), epoch).is_err()
            })
            .map(|item| {
                let item_origin = origin(&item);
                let reason = restart
                    .clone()
                    .map(UserDispatchError::from)
                    .unwrap_or_else(|| {
                        owners
                            .validate_user_origin(item_origin, epoch)
                            .map_err(UserDispatchError::from)
                            .expect_err(
                                "extracted queue entries must remain rejected during one drain",
                            )
                    });
                RejectedOrigin::new(item_origin, reason, item)
            })
            .collect();
        OriginDrain::new(items, rejected)
    }

    pub(crate) fn resource_dependency_state(
        &self,
        dependency: ResourceDependency,
    ) -> Result<ResourceObservationState, ResourceError> {
        let chain = self
            .resource_scopes
            .borrow()
            .resolution_chain(dependency.request_scope())?;
        let resources = self.resources.borrow();
        let Some(slot) = resources.resolve_untyped(chain.as_slice(), dependency.resource_id())
        else {
            return Ok(ResourceObservationState::Missing);
        };
        let origin = resources.origin(slot)?;
        self.owners
            .borrow()
            .validate_user_origin(origin, self.epoch.get())?;
        Ok(ResourceObservationState::resolved(
            slot,
            resources.revision(slot)?,
        ))
    }

    pub(crate) fn invalidate_resource_dependencies_for_resources(
        &self,
        resources: impl IntoIterator<Item = crate::resource::ResourceId>,
    ) {
        let resources: HashSet<_> = resources.into_iter().collect();
        if resources.is_empty() {
            return;
        }
        self.invalidate_unsatisfied_resource_interests_for_resources(&resources);
        let candidates = self
            .resource_dependencies
            .borrow()
            .candidates_for_resources(&resources);
        self.invalidate_resource_dependency_candidates(candidates);
    }

    pub(crate) fn invalidate_resource_dependencies_for_slots(
        &self,
        slots: impl IntoIterator<Item = crate::resource::ResourceSlotId>,
    ) {
        let slots: HashSet<_> = slots.into_iter().collect();
        if slots.is_empty() {
            return;
        }
        let candidates = self
            .resource_dependencies
            .borrow()
            .candidates_for_slots(&slots);
        self.invalidate_resource_dependency_candidates(candidates);
    }

    pub(crate) fn invalidate_resource_dependencies_for_scopes(
        &self,
        scopes: impl IntoIterator<Item = crate::resource::ScopeId>,
    ) {
        let scopes: HashSet<_> = scopes.into_iter().collect();
        if scopes.is_empty() {
            return;
        }
        self.clear_unsatisfied_resource_interests_for_scopes(&scopes);
        let candidates = self
            .resource_dependencies
            .borrow()
            .candidates_for_scopes(&scopes);
        self.invalidate_resource_dependency_candidates(candidates);
    }

    pub(crate) fn invalidate_extension_point_dependencies(&self) {
        let candidates = self
            .window_publications
            .borrow()
            .extension_point_dependency_candidates();
        for (publication, placement, dependencies) in candidates {
            if dependencies
                .iter()
                .all(|dependency| self.extension_point_dependency_is_current(dependency))
            {
                continue;
            }
            self.window_publications
                .borrow_mut()
                .invalidate_view_placement(publication, placement);
        }
    }

    fn invalidate_resource_dependency_candidates(
        &self,
        candidates: Vec<(ResourceDependencyConsumer, Vec<ResourceDependency>)>,
    ) {
        for (consumer, dependencies) in candidates {
            if let ResourceDependencyConsumer::ViewPlacement {
                publication,
                placement,
            } = consumer
                && !self
                    .window_publications
                    .borrow()
                    .is_current(publication, placement)
            {
                continue;
            }
            let stale = dependencies.iter().copied().any(|dependency| {
                self.resource_dependency_state(dependency)
                    .map_or(true, |state| state != dependency.state())
            });
            if !stale {
                continue;
            }
            match consumer {
                ResourceDependencyConsumer::Entity(entity) => {
                    if self.entities.borrow().is_live(entity) {
                        self.changed_entities.borrow_mut().mark(entity);
                    } else {
                        self.resource_dependencies.borrow_mut().remove(entity);
                    }
                }
                ResourceDependencyConsumer::ViewPlacement {
                    publication,
                    placement,
                } => self
                    .window_publications
                    .borrow_mut()
                    .invalidate_view_placement(publication, placement),
            }
        }
    }

    fn shutdown(&mut self) -> Option<PanicPayload> {
        let mut extension_transactions = std::mem::take(self.extension_transactions.get_mut());
        let mut first_panic = extension_transactions.shutdown(self);
        let fallback_owner_order = self.owners.get_mut().begin_shutdown();
        let mut unacknowledged_async_work = false;

        // Destroy runtime-owned Extension root sessions before draining their Task and
        // Subscription records. Session retention must not outlive the runtime ledgers and census
        // authority whose exact-generation close owns cancellation and accounting.
        self.extensions.get_mut().shutdown();

        // External producers must lose reachability before their generic Subscription records are
        // removed, even when runtime Drop cannot wait for driver acknowledgement.
        self.window_subscriptions.get_mut().begin_shutdown();

        let task_records = self.tasks.get_mut().remove_all();
        for record in &task_records {
            record.cancel();
        }
        for record in task_records {
            if record.is_quarantined()
                || !matches!(
                    record.status(),
                    TaskStatus::Completed
                        | TaskStatus::CompletionPending
                        | TaskStatus::Cancelled
                        | TaskStatus::Panicked
                        | TaskStatus::Aborted
                )
            {
                unacknowledged_async_work = true;
                std::mem::forget(record);
            } else {
                remember_first_panic(&mut first_panic, self.drop_task_record(record));
            }
        }

        let subscription_records = self.subscriptions.get_mut().remove_all();
        for record in &subscription_records {
            record.cancel();
        }
        for record in subscription_records {
            if record.is_quiescent() {
                remember_first_panic(&mut first_panic, self.drop_subscription_record(record));
            } else {
                unacknowledged_async_work = true;
                std::mem::forget(record);
            }
        }

        let mut pending_entities = Vec::new();
        for mut close in std::mem::take(self.pending_owner_reaps.get_mut()) {
            if unacknowledged_async_work {
                std::mem::forget(close);
            } else {
                pending_entities.append(&mut close.entities);
            }
        }

        let (scope_order, scope_owner_pairs) = {
            let arena = self.resource_scopes.get_mut();
            let scope_order = arena.shutdown_order();
            let scope_owner_pairs: Vec<(ScopeId, OwnerId)> = scope_order
                .iter()
                .map(|scope| {
                    (
                        *scope,
                        arena
                            .owner(*scope)
                            .expect("shutdown scopes must retain their owners"),
                    )
                })
                .collect();
            (scope_order, scope_owner_pairs)
        };
        // Scope topology is independent of owner sibling insertion order. Visit each scope owner
        // subtree first, then use the runtime root to append every remaining owner exactly once.
        let mut owner_roots: Vec<_> = scope_owner_pairs
            .iter()
            .map(|(_, owner)| *owner)
            .filter(|owner| *owner != self.root_owner)
            .collect();
        owner_roots.push(self.root_owner);
        let owner_order = match self.owners.get_mut().subtrees_postorder(&owner_roots) {
            Ok(order) => order,
            Err(_) => {
                self.owners.get_mut().poison(self.root_owner);
                fallback_owner_order
            }
        };
        let scope_owners: HashMap<_, _> = scope_owner_pairs.into_iter().collect();

        let mut handlers = match self.handlers.get_mut().remove_owners(&owner_order) {
            Ok(entries) => entries,
            Err(_) => {
                self.owners.get_mut().poison(self.root_owner);
                Vec::new()
            }
        };
        if let Ok(mut entries) = self.handlers.get_mut().remove_all() {
            handlers.append(&mut entries);
        }
        let mut scope_factories = match self.scope_factories.get_mut().remove_owners(&owner_order) {
            Ok(entries) => entries,
            Err(_) => {
                self.owners.get_mut().poison(self.root_owner);
                Vec::new()
            }
        };
        match self.scope_factories.get_mut().remove_all() {
            Ok(mut entries) => scope_factories.append(&mut entries),
            Err(_) => self.owners.get_mut().poison(self.root_owner),
        }
        let mut migration_codecs = match self
            .resource_migration_codecs
            .get_mut()
            .remove_owners(&owner_order)
        {
            Ok(entries) => entries,
            Err(_) => {
                self.owners.get_mut().poison(self.root_owner);
                Vec::new()
            }
        };
        match self.resource_migration_codecs.get_mut().remove_all() {
            Ok(mut entries) => migration_codecs.append(&mut entries),
            Err(_) => self.owners.get_mut().poison(self.root_owner),
        }

        self.commands.get_mut().clear();
        self.effects.get_mut().clear();

        let mut resources = match self.resources.get_mut().remove_scopes(&scope_order) {
            Ok(resources) => resources,
            Err(_) => {
                self.owners.get_mut().poison(self.root_owner);
                Vec::new()
            }
        };
        let mut residual_resources = self.resources.get_mut().remove_all();
        if !residual_resources.is_empty() {
            self.owners.get_mut().poison(self.root_owner);
            resources.append(&mut residual_resources);
        }

        self.collect_owner_entry_panics(
            &owner_order,
            Some(&scope_owners),
            RemovedOwnerEntries {
                handlers,
                scope_factories,
                resources,
                migration_codecs,
            },
            CarrierDropFaultPolicy::DeferToBoundary,
            &mut first_panic,
        );

        let mut entities = self.entities.get_mut().remove_all();
        entities.append(&mut pending_entities);
        for entity in entities {
            let outcome = self.drop_carrier_value(
                entity.origin,
                entity.carrier,
                entity.value,
                OwnerReapPolicy::Deferred,
            );
            self.remember_carrier_teardown(
                entity.origin,
                outcome,
                CarrierDropFaultPolicy::DeferToBoundary,
                &mut first_panic,
            );
        }
        first_panic
    }
}

impl Drop for RuntimeInner {
    fn drop(&mut self) {
        let first_panic = self.shutdown();
        resume_first_panic(first_panic);
    }
}

pub(crate) type PanicPayload = Box<dyn Any + Send + 'static>;

pub(crate) fn remember_first_panic(
    first: &mut Option<PanicPayload>,
    candidate: Option<PanicPayload>,
) {
    let Some(candidate) = candidate else {
        return;
    };
    if first.is_none() {
        *first = Some(candidate);
    } else {
        // Dropping a user-defined panic payload may itself panic. Its originating carrier remains
        // in the poisoned census, so retaining the payload until restart lets sibling teardown
        // finish without ever authenticating old-epoch zero.
        std::mem::forget(candidate);
    }
}

fn resume_first_panic(panic: Option<PanicPayload>) {
    if let Some(panic) = panic {
        if std::thread::panicking() {
            std::mem::forget(panic);
        } else {
            resume_unwind(panic);
        }
    }
}

#[cfg(test)]
mod panic_tests {
    use std::cell::{Cell, RefCell};
    use std::panic::{AssertUnwindSafe, catch_unwind, panic_any, resume_unwind};
    use std::rc::{Rc, Weak};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::{
        Application, CarrierTeardownOutcome, OwnedOwnerReapDeferralGuard, OwnerReapPolicy,
        RuntimeInner, resume_first_panic,
    };
    use crate::census::{CodeCarrierKind, FrameCarrierFinish};
    use crate::extension::ExtensionRestartReason;
    use crate::owner::{OwnerError, OwnerKind, OwnerState};
    use crate::restart::RuntimeRestartReason;

    struct PanicPayloadBomb(Arc<AtomicUsize>);

    struct NestedOwnerReapDeferralDrop {
        runtime: Weak<RuntimeInner>,
        retained: Rc<RefCell<Option<OwnedOwnerReapDeferralGuard>>>,
        drops: Rc<Cell<usize>>,
    }

    impl Drop for NestedOwnerReapDeferralDrop {
        fn drop(&mut self) {
            self.drops.set(self.drops.get() + 1);
            let runtime = self
                .runtime
                .upgrade()
                .expect("the outer owner-reap checkpoint retains the runtime");
            self.retained
                .borrow_mut()
                .replace(runtime.defer_owner_reaping_owned(false));
        }
    }

    impl Drop for PanicPayloadBomb {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    struct ResumePanicOnDrop(Arc<AtomicUsize>);

    impl Drop for ResumePanicOnDrop {
        fn drop(&mut self) {
            resume_first_panic(Some(Box::new(PanicPayloadBomb(self.0.clone()))));
        }
    }

    struct RestartOnDrop {
        runtime: Rc<RuntimeInner>,
        reason: RuntimeRestartReason,
    }

    impl Drop for RestartOnDrop {
        fn drop(&mut self) {
            self.runtime.request_restart(self.reason.clone());
        }
    }

    struct NoUnwindRestartOnDrop {
        runtime: Rc<RuntimeInner>,
        reason: RuntimeRestartReason,
    }

    impl Drop for NoUnwindRestartOnDrop {
        fn drop(&mut self) {
            self.runtime.request_restart_no_unwind(self.reason.clone());
        }
    }

    struct CountDrop<'a> {
        drops: Rc<Cell<usize>>,
        census: crate::census::Census<'a>,
        origin: crate::owner::CodeOrigin,
    }

    impl Drop for CountDrop<'_> {
        fn drop(&mut self) {
            assert_eq!(
                self.census.count(self.origin, CodeCarrierKind::FrameLocal),
                1
            );
            self.drops.set(self.drops.get() + 1);
        }
    }

    struct CountOnlyDrop(Rc<Cell<usize>>);

    #[test]
    fn extension_close_guard_drop_persists_restart_across_internal_borrows() {
        let mut app = Application::new();
        let owner = app
            .create_owner_internal(OwnerKind::Extension, Some(app.owner()))
            .unwrap();
        let guard = app.begin_extension_close_guard(vec![owner]).unwrap();
        let runtime = Rc::clone(app.runtime());
        let gate_borrow = runtime.runtime_gate.borrow();
        let owners_borrow = runtime.owners.borrow();

        let dropped = catch_unwind(AssertUnwindSafe(|| drop(guard)));

        assert!(dropped.is_ok());
        drop(owners_borrow);
        drop(gate_borrow);
        assert_eq!(app.owner_state(owner), Ok(OwnerState::Open));
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::Extension(
                ExtensionRestartReason::CommitPanic
            ))
        );
    }

    #[test]
    fn no_unwind_restart_persists_reason_across_gate_and_pending_borrows() {
        let app = Application::new();
        let runtime = Rc::clone(app.runtime());

        runtime.with_runtime_gate_borrowed_for_test(|| {
            runtime.with_pending_restart_reason_borrowed_for_test(|| {
                assert_eq!(
                    runtime.request_restart_no_unwind(RuntimeRestartReason::UiPlacementWorkFailed,),
                    RuntimeRestartReason::UiPlacementWorkFailed
                );
            });
        });

        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::UiPlacementWorkFailed)
        );
    }

    impl Drop for CountOnlyDrop {
        fn drop(&mut self) {
            self.0.set(self.0.get() + 1);
        }
    }

    struct PanicOnDrop(Rc<Cell<usize>>);

    impl Drop for PanicOnDrop {
        fn drop(&mut self) {
            self.0.set(self.0.get() + 1);
            panic!("intentional frame carrier drop panic");
        }
    }

    struct PrimaryCarrierDropPanic;
    struct PrimaryLeaseUnwindPanic;
    struct PendingOwnerReaperPanic;

    struct DropEntityThenPanic<T: 'static> {
        entity: Option<crate::entity::Entity<T>>,
    }

    impl<T: 'static> Drop for DropEntityThenPanic<T> {
        fn drop(&mut self) {
            drop(self.entity.take());
            panic_any(PrimaryCarrierDropPanic);
        }
    }

    struct PanicPayloadOnDrop<P: Send + 'static> {
        drops: Rc<Cell<usize>>,
        payload: Option<P>,
    }

    impl<P: Send + 'static> Drop for PanicPayloadOnDrop<P> {
        fn drop(&mut self) {
            self.drops.set(self.drops.get() + 1);
            panic_any(
                self.payload
                    .take()
                    .expect("a panicking drop probe owns one payload"),
            );
        }
    }

    fn prepare_pending_owner<T: 'static>(
        app: &mut Application,
        value: T,
    ) -> crate::owner::CodeOrigin {
        let entity = app.new_entity(value).unwrap();
        let origin = app.entity_origin(entity.id()).unwrap();
        let blocker = app
            .begin_frame(origin, "pending owner reaper blocker")
            .unwrap();

        drop(entity);
        let (_, blocker_carrier) = blocker.into_registered_carrier_for_test();
        app.inner.unregister_carrier(blocker_carrier).unwrap();
        assert_eq!(app.owner_state(origin.owner()), Ok(OwnerState::Closing));
        origin
    }

    fn prepare_pending_panicking_owner(
        app: &mut Application,
        drops: Rc<Cell<usize>>,
    ) -> crate::owner::CodeOrigin {
        prepare_pending_owner(
            app,
            PanicPayloadOnDrop {
                drops,
                payload: Some(PendingOwnerReaperPanic),
            },
        )
    }

    #[test]
    fn successful_general_carrier_drop_reaps_its_owner_after_main_unregister() {
        let mut app = Application::new();
        let drops = Rc::new(Cell::new(0));
        let entity = app.new_entity(CountOnlyDrop(Rc::clone(&drops))).unwrap();
        let origin = app.entity_origin(entity.id()).unwrap();
        let carrier = app.inner.register_carrier(
            origin,
            CodeCarrierKind::TypedState,
            "final general carrier blocker",
        );

        drop(entity);
        assert_eq!(app.owner_state(origin.owner()), Ok(OwnerState::Closing));

        let outcome = app.inner.drop_carrier_value(
            origin,
            carrier,
            (),
            OwnerReapPolicy::AfterSuccessfulRelease,
        );
        assert!(matches!(outcome, CarrierTeardownOutcome::Released));

        assert_eq!(drops.get(), 1);
        assert_eq!(
            app.owner_state(origin.owner()),
            Err(OwnerError::Stale {
                owner: origin.owner(),
            })
        );
        assert_eq!(app.restart_reason(), None);
    }

    #[test]
    fn deferred_general_carrier_release_waits_for_the_explicit_reap_boundary() {
        let mut app = Application::new();
        let pending_drops = Rc::new(Cell::new(0));
        let pending_origin =
            prepare_pending_owner(&mut app, CountOnlyDrop(Rc::clone(&pending_drops)));
        let origin = app.origin();
        let carrier = app.inner.register_carrier(
            origin,
            CodeCarrierKind::TypedState,
            "deferred general carrier",
        );

        let outcome = app
            .inner
            .drop_carrier_value(origin, carrier, (), OwnerReapPolicy::Deferred);

        assert!(matches!(outcome, CarrierTeardownOutcome::Released));
        assert_eq!(pending_drops.get(), 0);
        assert_eq!(
            app.owner_state(pending_origin.owner()),
            Ok(OwnerState::Closing)
        );

        assert!(app.inner.reap_pending_owner_closures());
        assert_eq!(pending_drops.get(), 1);
        assert_eq!(
            app.owner_state(pending_origin.owner()),
            Err(OwnerError::Stale {
                owner: pending_origin.owner(),
            })
        );
    }

    #[test]
    fn owner_reap_flush_preserves_a_nested_guard_created_by_user_drop() {
        let mut app = Application::new();
        let retained = Rc::new(RefCell::new(None));
        let drops = Rc::new(Cell::new(0));
        let entity = app
            .new_entity(NestedOwnerReapDeferralDrop {
                runtime: Rc::downgrade(app.runtime()),
                retained: Rc::clone(&retained),
                drops: Rc::clone(&drops),
            })
            .unwrap();
        let origin = app.entity_origin(entity.id()).unwrap();
        let outer = app.runtime().defer_owner_reaping_owned(false);

        drop(entity);
        assert_eq!(app.runtime().owner_reap_deferrals.get(), 1);
        assert!(outer.flush());
        assert_eq!(drops.get(), 1);
        assert_eq!(app.runtime().owner_reap_deferrals.get(), 2);

        drop(outer);
        assert_eq!(app.runtime().owner_reap_deferrals.get(), 1);
        drop(retained.borrow_mut().take());
        assert_eq!(app.runtime().owner_reap_deferrals.get(), 0);
        assert!(matches!(
            app.owner_state(origin.owner()),
            Err(OwnerError::Stale { owner }) if owner == origin.owner()
        ));
        assert_eq!(app.restart_reason(), None);
    }

    #[test]
    fn consuming_owner_reap_flush_releases_its_depth_after_one_checkpoint() {
        let mut app = Application::new();
        let drops = Rc::new(Cell::new(0));
        let origin = prepare_pending_owner(&mut app, CountOnlyDrop(Rc::clone(&drops)));
        let guard = app.runtime().defer_owner_reaping_owned(false);

        assert_eq!(app.runtime().owner_reap_deferrals.get(), 1);
        assert!(guard.flush_once_and_release());
        assert_eq!(app.runtime().owner_reap_deferrals.get(), 0);
        assert_eq!(drops.get(), 1);
        assert!(!app.inner.reap_pending_owner_closures());
        assert!(matches!(
            app.owner_state(origin.owner()),
            Err(OwnerError::Stale { owner }) if owner == origin.owner()
        ));
        assert_eq!(app.restart_reason(), None);
    }

    #[test]
    fn consuming_owner_reap_flush_rejects_a_nested_guard_created_by_user_drop() {
        let mut app = Application::new();
        let retained = Rc::new(RefCell::new(None));
        let drops = Rc::new(Cell::new(0));
        let entity = app
            .new_entity(NestedOwnerReapDeferralDrop {
                runtime: Rc::downgrade(app.runtime()),
                retained: Rc::clone(&retained),
                drops: Rc::clone(&drops),
            })
            .unwrap();
        let origin = app.entity_origin(entity.id()).unwrap();
        let guard = app.runtime().defer_owner_reaping_owned(false);

        drop(entity);
        assert!(!guard.flush_once_and_release());
        assert_eq!(drops.get(), 1);
        assert_eq!(app.runtime().owner_reap_deferrals.get(), 1);

        drop(retained.borrow_mut().take());
        assert_eq!(app.runtime().owner_reap_deferrals.get(), 0);
        assert!(matches!(
            app.owner_state(origin.owner()),
            Err(OwnerError::Stale { owner }) if owner == origin.owner()
        ));
        assert_eq!(app.restart_reason(), None);
    }

    #[test]
    fn owned_owner_reap_deferral_unwind_balances_without_running_user_drop() {
        let mut app = Application::new();
        let drops = Rc::new(Cell::new(0));
        let origin = prepare_pending_owner(&mut app, CountOnlyDrop(Rc::clone(&drops)));
        let guard = app.runtime().defer_owner_reaping_owned(false);

        let panic = catch_unwind(AssertUnwindSafe(|| {
            let _guard = guard;
            panic_any(PrimaryLeaseUnwindPanic);
        }))
        .expect_err("the primary unwind marker must remain observable");

        assert!(panic.is::<PrimaryLeaseUnwindPanic>());
        assert_eq!(app.runtime().owner_reap_deferrals.get(), 0);
        assert_eq!(drops.get(), 0);
        assert_eq!(app.owner_state(origin.owner()), Ok(OwnerState::Closing));

        assert!(app.inner.reap_pending_owner_closures());
        assert_eq!(drops.get(), 1);
        assert!(matches!(
            app.owner_state(origin.owner()),
            Err(OwnerError::Stale { owner }) if owner == origin.owner()
        ));
    }

    #[test]
    fn frame_carrier_unwind_unregisters_without_running_pending_owner_reaper() {
        let mut app = Application::new();
        let drops = Rc::new(Cell::new(0));
        let origin = prepare_pending_owner(&mut app, CountOnlyDrop(Rc::clone(&drops)));
        let frame = app
            .bind_frame_carrier(app.origin(), "frame carrier during primary unwind", ())
            .unwrap();

        let panic = catch_unwind(AssertUnwindSafe(|| {
            let _frame = frame;
            panic_any(PrimaryLeaseUnwindPanic);
        }))
        .expect_err("the primary unwind marker must remain observable");

        assert!(panic.is::<PrimaryLeaseUnwindPanic>());
        assert_eq!(drops.get(), 0);
        assert_eq!(
            app.census()
                .count(app.origin(), CodeCarrierKind::FrameLocal),
            0
        );
        assert_eq!(app.owner_state(origin.owner()), Ok(OwnerState::Closing));

        assert!(app.inner.reap_pending_owner_closures());
        assert_eq!(drops.get(), 1);
    }

    #[test]
    fn caught_frame_scope_panic_preserves_blocker_without_reaping_pending_owner() {
        let mut app = Application::new();
        let drops = Rc::new(Cell::new(0));
        let origin = prepare_pending_owner(&mut app, CountOnlyDrop(Rc::clone(&drops)));
        let frame_scope = app.begin_frame_code_scope(
            "caught frame scope panic",
            RuntimeRestartReason::UiPlacementWorkFailed,
        );
        let panic = catch_unwind(AssertUnwindSafe(|| panic_any(PrimaryLeaseUnwindPanic)))
            .expect_err("the primary panic must be captured before scope cleanup");

        frame_scope.fail_closed();

        assert!(panic.is::<PrimaryLeaseUnwindPanic>());
        assert_eq!(drops.get(), 0);
        assert_eq!(app.runtime().owner_reap_deferrals.get(), 0);
        assert_eq!(
            app.census()
                .count(app.origin(), CodeCarrierKind::FrameLocal),
            1
        );
        assert_eq!(app.owner_state(origin.owner()), Ok(OwnerState::Closing));
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::UiPlacementWorkFailed)
        );

        drop(app);
        assert_eq!(drops.get(), 1);
    }

    #[test]
    fn general_value_drop_defers_entity_triggered_reaping_until_primary_is_captured() {
        let mut app = Application::new();
        let pending_drops = Rc::new(Cell::new(0));
        let pending_entity = app
            .new_entity(PanicPayloadOnDrop {
                drops: Rc::clone(&pending_drops),
                payload: Some(PendingOwnerReaperPanic),
            })
            .unwrap();
        let pending_origin = app.entity_origin(pending_entity.id()).unwrap();
        let origin = app.origin();
        let carrier = app.inner.register_carrier(
            origin,
            CodeCarrierKind::TypedState,
            "entity-releasing general carrier",
        );

        let outcome = app.inner.drop_carrier_value(
            origin,
            carrier,
            DropEntityThenPanic {
                entity: Some(pending_entity),
            },
            OwnerReapPolicy::AfterSuccessfulRelease,
        );

        let CarrierTeardownOutcome::ValueDropPanicked(panic) = outcome else {
            panic!("the outer value panic must remain the teardown primary")
        };
        assert!(panic.is::<PrimaryCarrierDropPanic>());
        assert_eq!(pending_drops.get(), 0);
        assert_eq!(
            app.owner_state(pending_origin.owner()),
            Ok(OwnerState::Closing)
        );
        assert_eq!(
            app.census().count(origin, CodeCarrierKind::TypedState),
            1,
            "the failed outer value must keep its own carrier registered",
        );

        let shutdown = catch_unwind(AssertUnwindSafe(|| drop(app)));
        assert!(shutdown.is_err());
        assert_eq!(pending_drops.get(), 1);
        drop(panic);
    }

    #[test]
    fn general_carrier_value_panic_preserves_primary_and_defers_pending_owner_reaper() {
        let mut app = Application::new();
        let reaper_drops = Rc::new(Cell::new(0));
        let pending_origin = prepare_pending_panicking_owner(&mut app, Rc::clone(&reaper_drops));
        let origin = app.origin();
        let carrier = app.inner.register_carrier(
            origin,
            CodeCarrierKind::TypedState,
            "panicking general carrier",
        );
        let value_drops = Rc::new(Cell::new(0));

        let result = catch_unwind(AssertUnwindSafe(|| {
            app.inner.drop_carrier_value(
                origin,
                carrier,
                PanicPayloadOnDrop {
                    drops: Rc::clone(&value_drops),
                    payload: Some(PrimaryCarrierDropPanic),
                },
                OwnerReapPolicy::AfterSuccessfulRelease,
            )
        }));

        let CarrierTeardownOutcome::ValueDropPanicked(panic) =
            result.expect("general carrier teardown must isolate its captured primary panic")
        else {
            panic!("the carrier value must report its destruction panic")
        };
        assert!(panic.is::<PrimaryCarrierDropPanic>());
        assert_eq!(value_drops.get(), 1);
        assert_eq!(reaper_drops.get(), 0);
        assert_eq!(
            app.census().count(origin, CodeCarrierKind::TypedState),
            1,
            "a failed value destruction must keep its main carrier blocking epoch zero",
        );
        assert_eq!(
            app.owner_state(pending_origin.owner()),
            Ok(OwnerState::Closing)
        );

        let shutdown = catch_unwind(AssertUnwindSafe(|| drop(app)));
        assert!(shutdown.is_err());
        assert_eq!(reaper_drops.get(), 1);
    }

    #[test]
    fn general_carrier_accounting_fault_skips_pending_reaper_and_requests_restart() {
        let mut app = Application::new();
        let reaper_drops = Rc::new(Cell::new(0));
        let pending_origin = prepare_pending_panicking_owner(&mut app, Rc::clone(&reaper_drops));
        let origin = app.origin();
        let carrier = app.inner.register_carrier(
            origin,
            CodeCarrierKind::TypedState,
            "stale general carrier accounting",
        );
        app.inner.unregister_carrier(carrier).unwrap();
        let value_drops = Rc::new(Cell::new(0));

        let result = catch_unwind(AssertUnwindSafe(|| {
            app.inner.drop_carrier_value(
                origin,
                carrier,
                CountOnlyDrop(Rc::clone(&value_drops)),
                OwnerReapPolicy::AfterSuccessfulRelease,
            )
        }));

        assert!(matches!(
            result.expect("an accounting fault must be isolated from the caller"),
            CarrierTeardownOutcome::AccountingFault,
        ));
        assert_eq!(value_drops.get(), 1);
        assert_eq!(reaper_drops.get(), 0);
        assert_eq!(
            app.owner_state(pending_origin.owner()),
            Ok(OwnerState::Closing)
        );
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::AsyncWorkAccounting {
                owner: origin.owner(),
            })
        );
        assert!(app.check_epoch_empty(origin.epoch()).is_err());

        let shutdown = catch_unwind(AssertUnwindSafe(|| drop(app)));
        assert!(shutdown.is_err());
        assert_eq!(reaper_drops.get(), 1);
    }

    #[test]
    fn general_carrier_reaper_panic_is_distinct_from_clean_value_release() {
        let mut app = Application::new();
        let reaper_drops = Rc::new(Cell::new(0));
        let pending_origin = prepare_pending_panicking_owner(&mut app, Rc::clone(&reaper_drops));
        let origin = app.origin();
        let carrier = app.inner.register_carrier(
            origin,
            CodeCarrierKind::TypedState,
            "general carrier before panicking reaper",
        );

        let outcome = app.inner.drop_carrier_value(
            origin,
            carrier,
            (),
            OwnerReapPolicy::AfterSuccessfulRelease,
        );
        let CarrierTeardownOutcome::OwnerReapPanicked(panic) = outcome else {
            panic!("a clean carrier release must report the following owner-reaper panic")
        };

        assert!(panic.is::<PendingOwnerReaperPanic>());
        assert_eq!(reaper_drops.get(), 1);
        assert_eq!(
            app.census().count(origin, CodeCarrierKind::TypedState),
            0,
            "the triggering carrier must release before the owner reaper runs",
        );
        assert_eq!(
            app.census()
                .count(pending_origin, CodeCarrierKind::TypedState),
            1,
            "the reaper's failed value carrier must remain as an epoch-zero blocker",
        );
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::AsyncWorkAccounting {
                owner: pending_origin.owner(),
            })
        );
        assert_eq!(app.owner_state(origin.owner()), Ok(OwnerState::Open));
        drop(panic);
    }

    #[test]
    fn code_lease_drop_during_unwind_does_not_run_pending_owner_reaper() {
        let mut app = Application::new();
        let pending_drops = Rc::new(Cell::new(0));
        let pending_origin =
            prepare_pending_owner(&mut app, CountOnlyDrop(Rc::clone(&pending_drops)));
        let active = app
            .begin_frame(app.origin(), "active lease dropped during unwind")
            .unwrap();

        let result = catch_unwind(AssertUnwindSafe(|| {
            let _active = active;
            panic_any(PrimaryLeaseUnwindPanic);
        }));

        let panic = result.expect_err("the primary unwind probe must panic");
        assert!(panic.is::<PrimaryLeaseUnwindPanic>());
        assert_eq!(
            app.census()
                .count(app.origin(), CodeCarrierKind::FrameLocal),
            0,
            "the active lease must still unregister during unwind",
        );
        assert_eq!(pending_drops.get(), 0);
        assert_eq!(
            app.owner_state(pending_origin.owner()),
            Ok(OwnerState::Closing)
        );

        assert!(app.inner.reap_pending_owner_closures());
        assert_eq!(pending_drops.get(), 1);
        assert_eq!(
            app.owner_state(pending_origin.owner()),
            Err(OwnerError::Stale {
                owner: pending_origin.owner(),
            })
        );
    }

    #[test]
    fn unwind_first_fault_reservation_wins_over_cleanup_restart() {
        struct PrimaryUnwind;

        let app = Application::new();
        let _reservation =
            app.begin_unwind_first_fault_reservation(RuntimeRestartReason::UiPlacementWorkFailed);
        let cleanup = RestartOnDrop {
            runtime: Rc::clone(app.inner.runtime()),
            reason: RuntimeRestartReason::UiRuntimeAbandoned,
        };

        let panic = catch_unwind(AssertUnwindSafe(|| {
            let _cleanup = cleanup;
            panic_any(PrimaryUnwind);
        }))
        .expect_err("the primary unwind marker must escape");

        assert!(panic.is::<PrimaryUnwind>());
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::UiPlacementWorkFailed)
        );
    }

    #[test]
    fn unwind_first_fault_reservation_wins_over_no_unwind_cleanup_during_reservation_contention() {
        struct PrimaryUnwind;

        let app = Application::new();
        let reservation =
            app.begin_unwind_first_fault_reservation(RuntimeRestartReason::UiPlacementWorkFailed);
        let cleanup = NoUnwindRestartOnDrop {
            runtime: Rc::clone(app.inner.runtime()),
            reason: RuntimeRestartReason::UiRuntimeAbandoned,
        };

        let panic = catch_unwind(AssertUnwindSafe(|| {
            app.inner
                .with_unwind_first_fault_reservations_borrowed_for_test(|| {
                    let _cleanup = cleanup;
                    panic_any(PrimaryUnwind);
                });
        }))
        .expect_err("the primary unwind marker must escape");

        assert!(panic.is::<PrimaryUnwind>());
        assert_eq!(app.restart_reason(), None);
        drop(reservation);
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::UiPlacementWorkFailed)
        );
    }

    #[test]
    fn captured_unwind_first_fault_commits_before_non_unwinding_cleanup() {
        let app = Application::new();
        let reservation =
            app.begin_unwind_first_fault_reservation(RuntimeRestartReason::UiPlacementWorkFailed);
        let primary = catch_unwind(AssertUnwindSafe(|| panic_any(PrimaryLeaseUnwindPanic)))
            .expect_err("the primary marker must be captured");

        assert!(reservation.commit_captured_primary());
        app.inner
            .request_restart(RuntimeRestartReason::UiRuntimeAbandoned);

        assert!(primary.is::<PrimaryLeaseUnwindPanic>());
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::UiPlacementWorkFailed)
        );
    }

    #[test]
    fn innermost_unwind_first_fault_reservation_owns_nested_cleanup() {
        struct NestedPrimaryUnwind;

        let mut app = Application::new();
        let _outer =
            app.begin_unwind_first_fault_reservation(RuntimeRestartReason::UiPlacementWorkFailed);
        let authority = app.acquire_window_ui_authority().unwrap();
        let window = app
            .create_window_scope(
                crate::resource::ScopeKey::from_u128(0x3444_7020),
                "nested first-fault reservation",
                None,
            )
            .unwrap();
        let draft = app.begin_window_publication(&authority, window).unwrap();
        let expected = RuntimeRestartReason::UiWindowExecutionPanicked {
            window,
            publication: draft.id(),
            phase: crate::restart::UiWindowExecutionPhase::Paint,
        };
        let _inner = app.begin_unwind_first_fault_reservation(expected.clone());
        let cleanup = RestartOnDrop {
            runtime: Rc::clone(app.inner.runtime()),
            reason: RuntimeRestartReason::UiRuntimeAbandoned,
        };

        let panic = catch_unwind(AssertUnwindSafe(|| {
            let _cleanup = cleanup;
            panic_any(NestedPrimaryUnwind);
        }))
        .expect_err("the nested primary unwind marker must escape");

        assert!(panic.is::<NestedPrimaryUnwind>());
        assert_eq!(app.restart_reason(), Some(expected));
        drop(draft);
    }

    #[test]
    fn compound_execution_accounting_fault_preserves_primary_and_skips_reaper() {
        let mut app = Application::new();
        let pending_drops = Rc::new(Cell::new(0));
        let pending_origin =
            prepare_pending_owner(&mut app, CountOnlyDrop(Rc::clone(&pending_drops)));
        let origin = app.origin();
        let active = app
            .begin_frame(origin, "compound execution with stale accounting")
            .unwrap();
        app.inner
            .unregister_carrier(active.carrier_for_test())
            .unwrap();

        let result = catch_unwind(AssertUnwindSafe(|| {
            app.inner.finish_compound_execution(
                active,
                true,
                Some(Box::new(PrimaryLeaseUnwindPanic)),
            );
        }));

        let panic = result.expect_err("the captured callback panic must resume");
        assert!(panic.is::<PrimaryLeaseUnwindPanic>());
        assert_eq!(pending_drops.get(), 0);
        assert_eq!(
            app.owner_state(pending_origin.owner()),
            Ok(OwnerState::Closing)
        );
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::AsyncWorkAccounting {
                owner: origin.owner(),
            })
        );

        drop(app);
        assert_eq!(pending_drops.get(), 1);
    }

    #[test]
    fn code_lease_unregister_fault_during_unwind_preserves_primary_and_requests_restart() {
        let app = Application::new();
        let origin = app.origin();
        let active = app
            .begin_frame(origin, "stale active lease dropped during unwind")
            .unwrap();
        app.inner
            .unregister_carrier(active.carrier_for_test())
            .unwrap();

        let result = catch_unwind(AssertUnwindSafe(|| {
            let _active = active;
            panic_any(PrimaryLeaseUnwindPanic);
        }));

        let panic = result.expect_err("the primary unwind probe must panic");
        assert!(panic.is::<PrimaryLeaseUnwindPanic>());
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::AsyncWorkAccounting {
                owner: origin.owner(),
            })
        );
        assert!(app.check_epoch_empty(origin.epoch()).is_err());
    }

    #[test]
    fn frame_carrier_finish_uses_its_registered_runtime_and_drops_before_unregister() {
        let app = Application::new();
        let origin = app.origin();
        let other_app = Application::new();
        let other_origin = other_app.origin();
        let drops = Rc::new(Cell::new(0));
        let other_carrier = other_app
            .bind_frame_carrier(other_origin, "other runtime frame carrier", ())
            .unwrap();
        let carrier = app
            .bind_frame_carrier(
                origin,
                "frame carrier test",
                CountDrop {
                    drops: Rc::clone(&drops),
                    census: app.census(),
                    origin,
                },
            )
            .unwrap();

        let outcome = carrier.finish();

        assert_eq!(outcome, FrameCarrierFinish::Dropped);
        assert_eq!(drops.get(), 1);
        assert_eq!(app.census().count(origin, CodeCarrierKind::FrameLocal), 0);
        assert_eq!(
            other_app
                .census()
                .count(other_origin, CodeCarrierKind::FrameLocal),
            1
        );
        assert_eq!(
            other_app
                .check_epoch_empty(other_origin.epoch())
                .unwrap_err()
                .blockers()[0]
                .label(),
            "other runtime frame carrier"
        );
        assert_eq!(app.restart_reason(), None);
        assert_eq!(other_app.restart_reason(), None);

        assert_eq!(other_carrier.finish(), FrameCarrierFinish::Dropped);
        assert!(other_app.check_epoch_empty(other_origin.epoch()).is_ok());
    }

    #[test]
    fn finishing_the_last_frame_carrier_reaps_a_pending_entity_owner() {
        let mut app = Application::new();
        let entity = app.new_entity(()).unwrap();
        let entity_id = entity.id();
        let origin = app.entity_origin(entity_id).unwrap();
        let carrier = app
            .bind_frame_carrier(origin, "closing Entity frame carrier", ())
            .unwrap();

        drop(entity);
        assert!(app.entity_origin(entity_id).is_err());
        assert_eq!(app.owner_state(origin.owner()), Ok(OwnerState::Closing));

        let outcome = carrier.finish();

        assert_eq!(outcome, FrameCarrierFinish::Dropped);
        assert_eq!(
            app.owner_state(origin.owner()),
            Err(OwnerError::Stale {
                owner: origin.owner(),
            })
        );
        assert_eq!(app.census().owner_total(origin.owner()), 0);
    }

    #[test]
    fn frame_carrier_drop_panic_is_isolated_and_blocks_false_zero() {
        let app = Application::new();
        let origin = app.origin();
        let drops = Rc::new(Cell::new(0));
        let carrier = app
            .bind_frame_carrier(
                origin,
                "panicking frame carrier",
                PanicOnDrop(Rc::clone(&drops)),
            )
            .unwrap();

        let result = catch_unwind(AssertUnwindSafe(|| carrier.finish()));

        assert_eq!(result.unwrap(), FrameCarrierFinish::DropPanicked);
        assert_eq!(drops.get(), 1);
        assert_eq!(app.census().count(origin, CodeCarrierKind::FrameLocal), 1);
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::UiFrameCarrierDropPanicked {
                owner: origin.owner(),
            })
        );
        let error = app.check_epoch_empty(origin.epoch()).unwrap_err();
        assert_eq!(error.blockers().len(), 1);
        assert_eq!(error.blockers()[0].label(), "panicking frame carrier");
    }

    #[test]
    fn dropping_a_frame_carrier_isolates_value_panic_and_preserves_its_blocker() {
        let app = Application::new();
        let origin = app.origin();
        let drops = Rc::new(Cell::new(0));
        let carrier = app
            .bind_frame_carrier(
                origin,
                "implicitly dropped frame carrier",
                PanicOnDrop(Rc::clone(&drops)),
            )
            .unwrap();

        let result = catch_unwind(AssertUnwindSafe(|| drop(carrier)));

        assert!(result.is_ok());
        assert_eq!(drops.get(), 1);
        assert_eq!(app.census().count(origin, CodeCarrierKind::FrameLocal), 1);
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::UiFrameCarrierDropPanicked {
                owner: origin.owner(),
            })
        );
        let error = app.check_epoch_empty(origin.epoch()).unwrap_err();
        assert_eq!(
            error.blockers()[0].label(),
            "implicitly dropped frame carrier"
        );
    }

    #[test]
    fn frame_carrier_finish_isolates_a_pending_owner_reaper_panic() {
        let mut app = Application::new();
        let drops = Rc::new(Cell::new(0));
        let entity_origin = prepare_pending_owner(&mut app, PanicOnDrop(Rc::clone(&drops)));
        let frame = app
            .bind_frame_carrier(app.origin(), "frame carrier triggering owner reap", ())
            .unwrap();

        let result = catch_unwind(AssertUnwindSafe(|| frame.finish()));

        assert_eq!(result.unwrap(), FrameCarrierFinish::AccountingFault);
        assert_eq!(drops.get(), 1);
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::AsyncWorkAccounting {
                owner: entity_origin.owner(),
            })
        );
        assert_eq!(
            app.census()
                .count(entity_origin, CodeCarrierKind::TypedState),
            1
        );
        assert_eq!(
            app.census()
                .count(app.origin(), CodeCarrierKind::FrameLocal),
            0
        );
        assert_eq!(app.owner_state(app.origin().owner()), Ok(OwnerState::Open));
    }

    #[test]
    fn frame_carrier_reaper_fault_preserves_an_already_caught_callback_panic() {
        struct CallbackPanic;

        let mut app = Application::new();
        prepare_pending_owner(&mut app, PanicOnDrop(Rc::new(Cell::new(0))));
        let frame = app
            .bind_frame_carrier(app.origin(), "frame carrier after callback panic", ())
            .unwrap();
        let callback = catch_unwind(AssertUnwindSafe(|| panic_any(CallbackPanic)));

        assert_eq!(frame.finish(), FrameCarrierFinish::AccountingFault);
        let resumed = catch_unwind(AssertUnwindSafe(|| {
            resume_unwind(callback.expect_err("the callback must panic"));
        }));

        assert!(
            resumed
                .expect_err("the callback panic must remain observable")
                .is::<CallbackPanic>()
        );
    }

    #[test]
    fn frame_value_panic_does_not_run_a_pending_owner_reaper() {
        let mut app = Application::new();
        let reaper_drops = Rc::new(Cell::new(0));
        prepare_pending_owner(&mut app, PanicOnDrop(Rc::clone(&reaper_drops)));
        let value_drops = Rc::new(Cell::new(0));
        let frame = app
            .bind_frame_carrier(
                app.origin(),
                "panicking frame value before pending reaper",
                PanicOnDrop(Rc::clone(&value_drops)),
            )
            .unwrap();

        assert_eq!(frame.finish(), FrameCarrierFinish::DropPanicked);
        assert_eq!(value_drops.get(), 1);
        assert_eq!(reaper_drops.get(), 0);
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::UiFrameCarrierDropPanicked {
                owner: app.origin().owner(),
            })
        );

        let shutdown = catch_unwind(AssertUnwindSafe(|| drop(app)));
        assert!(shutdown.is_err());
        assert_eq!(reaper_drops.get(), 1);
    }

    #[test]
    fn frame_carrier_unregister_fault_requests_restart_and_never_reports_dropped() {
        let app = Application::new();
        let origin = app.origin();
        let frame = app
            .bind_frame_carrier(origin, "duplicate unregister frame carrier", ())
            .unwrap();
        let carrier = frame.carrier_for_test();
        assert!(app.inner.census.borrow_mut().unregister(carrier).is_ok());

        assert_eq!(frame.finish(), FrameCarrierFinish::AccountingFault);
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::AsyncWorkAccounting {
                owner: origin.owner(),
            })
        );
        assert!(app.check_epoch_empty(origin.epoch()).is_err());
    }

    #[test]
    fn frame_carrier_finish_after_runtime_drop_isolatedly_destroys_its_value() {
        let drops = Rc::new(Cell::new(0));
        let (carrier, runtime) = {
            let app = Application::new();
            let runtime = Rc::downgrade(&app.inner);
            let carrier = app
                .bind_frame_carrier(
                    app.origin(),
                    "application-dropped frame carrier",
                    CountOnlyDrop(Rc::clone(&drops)),
                )
                .unwrap();
            (carrier, runtime)
        };

        assert!(runtime.upgrade().is_none());
        assert_eq!(carrier.finish(), FrameCarrierFinish::Dropped);
        assert_eq!(drops.get(), 1);
        assert!(runtime.upgrade().is_none());
    }

    #[test]
    fn frame_carrier_drop_panic_after_runtime_drop_is_isolated() {
        let drops = Rc::new(Cell::new(0));
        let (carrier, runtime) = {
            let app = Application::new();
            let runtime = Rc::downgrade(&app.inner);
            let carrier = app
                .bind_frame_carrier(
                    app.origin(),
                    "application-dropped panicking frame carrier",
                    PanicOnDrop(Rc::clone(&drops)),
                )
                .unwrap();
            (carrier, runtime)
        };

        assert!(runtime.upgrade().is_none());
        let result = catch_unwind(AssertUnwindSafe(|| carrier.finish()));

        assert_eq!(result.unwrap(), FrameCarrierFinish::DropPanicked);
        assert_eq!(drops.get(), 1);
        assert!(runtime.upgrade().is_none());
    }

    #[test]
    fn secondary_panic_payload_is_forgotten_during_unwinding() {
        let payload_drops = Arc::new(AtomicUsize::new(0));

        let primary = catch_unwind(AssertUnwindSafe({
            let payload_drops = payload_drops.clone();
            move || {
                let _guard = ResumePanicOnDrop(payload_drops);
                panic_any("primary panic");
            }
        }));

        assert!(primary.is_err());
        assert_eq!(payload_drops.load(Ordering::SeqCst), 0);
    }
}

#[cfg(test)]
mod entity_task_completion_tests {
    use std::cell::{Cell, RefCell};
    use std::future::Future;
    use std::pin::Pin;
    use std::rc::Rc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use std::task::{Context, Poll, Waker};

    use fret_core::AppWindowId;

    use super::Application;
    use crate::ExecCapabilities;
    use crate::census::CodeCarrierKind;
    use crate::entity::Entity;
    use crate::entity::EntityError;
    use crate::execution::{
        AsyncWorkState, DispatchPriority, Dispatcher, FutureDrain, FutureDrainClaimed,
        FutureSpawnRejectReason, FutureSpawnRejected, FutureSpawner, LocalDriver,
        LocalDriverPermit, Runnable, SendDriver, SendDriverPermit,
    };
    use crate::owner::OwnerId;
    use crate::task::{TASK_COMPLETION_BATCH_LIMIT, Task, TaskError, TaskStatus};

    #[derive(Default)]
    struct TestDispatcher {
        wakes: Arc<AtomicUsize>,
    }

    unsafe impl Dispatcher for TestDispatcher {
        fn dispatch_on_main_thread(&self, task: Runnable) {
            task();
        }

        fn dispatch_background(&self, task: Runnable, _priority: DispatchPriority) {
            task();
        }

        fn dispatch_after(&self, _delay: std::time::Duration, task: Runnable) {
            task();
        }

        fn wake(&self, _window: Option<AppWindowId>) {
            self.wakes.fetch_add(1, Ordering::SeqCst);
        }

        fn exec_capabilities(&self) -> ExecCapabilities {
            ExecCapabilities::default()
        }
    }

    struct ImmediateSpawner;

    fn complete_driver(mut driver: SendDriver) {
        let waker = Waker::noop();
        let mut context = Context::from_waker(waker);
        assert_eq!(Pin::new(&mut driver).poll(&mut context), Poll::Ready(()));
    }

    fn complete_local_driver(mut driver: LocalDriver) {
        let waker = Waker::noop();
        let mut context = Context::from_waker(waker);
        assert_eq!(Pin::new(&mut driver).poll(&mut context), Poll::Ready(()));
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
            let drivers = self.drivers.clone();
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
        fn complete_next(&self) {
            let mut driver = self
                .drivers
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .remove(0);
            let waker = Waker::noop();
            let mut context = Context::from_waker(waker);
            assert_eq!(Pin::new(&mut driver).poll(&mut context), Poll::Ready(()));
        }
    }

    unsafe impl FutureSpawner for ImmediateSpawner {
        fn spawn_send(&self, driver: SendDriver) -> Result<(), FutureSpawnRejected<SendDriver>> {
            complete_driver(driver);
            Ok(())
        }

        fn reserve_send(&self) -> Result<SendDriverPermit, FutureSpawnRejectReason> {
            Ok(unsafe { SendDriverPermit::new(complete_driver, || {}) })
        }

        fn reserve_local(&self) -> Result<LocalDriverPermit, FutureSpawnRejectReason> {
            Ok(unsafe { LocalDriverPermit::new(complete_local_driver, || {}) })
        }

        fn begin_close(&self) -> Result<FutureDrain, FutureDrainClaimed> {
            Ok(Box::pin(std::future::ready(Ok(()))))
        }
    }

    #[derive(Default)]
    struct BusyCompletionState {
        task: Option<Task>,
        completions: usize,
    }

    #[derive(Default)]
    struct BusyBatchCompletionState {
        tasks: Vec<Task>,
        completions: usize,
    }

    struct CrossOriginTaskState {
        task: Option<Task>,
        child: Rc<RefCell<Option<Entity<u32>>>>,
    }

    fn create_extension_domain(app: &mut Application, parent: OwnerId) -> OwnerId {
        assert_eq!(parent, app.owner());
        app.create_active_extension_root_for_test()
    }

    #[test]
    fn entity_task_completion_keeps_the_executable_origin_when_target_is_app_owned() {
        let mut app = Application::new_with_execution_ports(
            Arc::new(TestDispatcher::default()),
            Arc::new(ImmediateSpawner),
        );
        let target = app
            .new_entity(CrossOriginTaskState {
                task: None,
                child: Rc::new(RefCell::new(None)),
            })
            .unwrap();
        let target_id = target.id();
        let root = app.owner();
        let extension = create_extension_domain(&mut app, root);
        let execution_origin = app.owner_origin(extension).unwrap();
        let child_slot = target.read(&app, |state| Rc::clone(&state.child)).unwrap();
        let callback_child_slot = Rc::clone(&child_slot);

        app.update_entity_by_id_from_origin::<CrossOriginTaskState, _>(
            target_id,
            execution_origin,
            app.app_scope(),
            "cross-origin Entity Task registration",
            |state, cx| {
                state.task = Some(
                    cx.task(
                        "cross-origin Entity Task",
                        async { 7_u32 },
                        move |state, output, cx| {
                            assert_eq!(output, 7);
                            let child = cx.try_new_entity(7_u32).unwrap();
                            callback_child_slot.borrow_mut().replace(child);
                            state.task.take();
                        },
                    )
                    .unwrap(),
                );
            },
        )
        .unwrap();

        assert_eq!(
            app.census()
                .count(execution_origin, CodeCarrierKind::AsyncWork),
            1
        );
        let _ = app.poll_async_work();

        let child = child_slot.borrow_mut().take().unwrap();
        let child_origin = app.entity_origin(child.id()).unwrap();
        assert_eq!(
            app.inner
                .owners
                .borrow()
                .lifetime_domain(child_origin.owner())
                .unwrap(),
            extension
        );
        assert_eq!(
            app.census()
                .count(execution_origin, CodeCarrierKind::AsyncWork),
            0
        );
        assert!(target.read(&app, |state| state.task.is_none()).unwrap());
    }

    #[test]
    fn entity_local_task_completion_keeps_the_executable_origin_when_target_is_app_owned() {
        let mut app = Application::new_with_execution_ports(
            Arc::new(TestDispatcher::default()),
            Arc::new(ImmediateSpawner),
        );
        let target = app
            .new_entity(CrossOriginTaskState {
                task: None,
                child: Rc::new(RefCell::new(None)),
            })
            .unwrap();
        let root = app.owner();
        let extension = create_extension_domain(&mut app, root);
        let execution_origin = app.owner_origin(extension).unwrap();
        let child_slot = target.read(&app, |state| Rc::clone(&state.child)).unwrap();
        let callback_child_slot = Rc::clone(&child_slot);
        let non_send_output = Rc::new(11_u32);

        app.update_entity_by_id_from_origin::<CrossOriginTaskState, _>(
            target.id(),
            execution_origin,
            app.app_scope(),
            "cross-origin local Entity Task registration",
            |state, cx| {
                state.task = Some(
                    cx.task_local(
                        "cross-origin local Entity Task",
                        async move { non_send_output },
                        move |state, output, cx| {
                            let child = cx.try_new_entity(*output).unwrap();
                            callback_child_slot.borrow_mut().replace(child);
                            state.task.take();
                        },
                    )
                    .unwrap(),
                );
            },
        )
        .unwrap();

        let _ = app.poll_async_work();

        let child = child_slot.borrow_mut().take().unwrap();
        let child_origin = app.entity_origin(child.id()).unwrap();
        assert_eq!(
            app.inner
                .owners
                .borrow()
                .lifetime_domain(child_origin.owner())
                .unwrap(),
            extension
        );
        assert_eq!(child.read(&app, |value| *value).unwrap(), 11);
        assert!(target.read(&app, |state| state.task.is_none()).unwrap());
    }

    #[test]
    fn closing_the_target_entity_cancels_cross_origin_task_work() {
        let spawner = Arc::new(RetainedSpawner::default());
        let mut app = Application::new_with_execution_ports(
            Arc::new(TestDispatcher::default()),
            spawner.clone(),
        );
        let target = app.new_entity(()).unwrap();
        let root = app.owner();
        let extension = create_extension_domain(&mut app, root);
        let execution_origin = app.owner_origin(extension).unwrap();
        let task_slot = Rc::new(RefCell::new(None));
        let registered_task = Rc::clone(&task_slot);

        app.update_entity_by_id_from_origin::<(), _>(
            target.id(),
            execution_origin,
            app.app_scope(),
            "cross-origin target-close Task registration",
            move |_state, cx| {
                registered_task.borrow_mut().replace(
                    cx.task(
                        "cross-origin target-close Task",
                        std::future::pending::<()>(),
                        |_state, (), _cx| {},
                    )
                    .unwrap(),
                );
            },
        )
        .unwrap();

        assert_eq!(
            app.census()
                .count(execution_origin, CodeCarrierKind::AsyncWork),
            1
        );
        drop(target);
        assert!(
            task_slot.borrow().as_ref().unwrap().is_cancel_requested(),
            "closing the exact target Entity must cancel cross-origin work"
        );

        spawner.complete_next();
        let _ = app.poll_async_work();

        assert_eq!(
            app.census()
                .count(execution_origin, CodeCarrierKind::AsyncWork),
            0
        );
        assert!(app.restart_reason().is_none());
    }

    #[test]
    fn closing_the_execution_owner_cancels_cross_origin_task_work_but_keeps_target_live() {
        let spawner = Arc::new(RetainedSpawner::default());
        let mut app = Application::new_with_execution_ports(
            Arc::new(TestDispatcher::default()),
            spawner.clone(),
        );
        let target = app.new_entity(7_u32).unwrap();
        let root = app.owner();
        let extension = create_extension_domain(&mut app, root);
        let execution_origin = app.owner_origin(extension).unwrap();
        let task_slot = Rc::new(RefCell::new(None));
        let registered_task = Rc::clone(&task_slot);

        app.update_entity_by_id_from_origin::<u32, _>(
            target.id(),
            execution_origin,
            app.app_scope(),
            "cross-origin execution-close Task registration",
            move |_state, cx| {
                registered_task.borrow_mut().replace(
                    cx.task(
                        "cross-origin execution-close Task",
                        std::future::pending::<()>(),
                        |_state, (), _cx| {},
                    )
                    .unwrap(),
                );
            },
        )
        .unwrap();

        app.begin_owner_close_internal(extension).unwrap();
        assert!(
            task_slot.borrow().as_ref().unwrap().is_cancel_requested(),
            "closing the executable owner must cancel its target-bound work"
        );

        spawner.complete_next();
        let _ = app.poll_async_work();
        app.preflight_owner_close(extension).unwrap();
        let proof = app.poll_owner_quiescence_internal(extension).unwrap();
        app.finish_owner_close_internal(extension, proof).unwrap();

        assert_eq!(target.read(&app, |value| *value).unwrap(), 7);
        assert_eq!(
            app.census()
                .count(execution_origin, CodeCarrierKind::AsyncWork),
            0
        );
        assert!(app.restart_reason().is_none());
    }

    #[test]
    fn unrelated_execution_and_target_domains_reject_entity_task_without_residue() {
        let mut app = Application::new_with_execution_ports(
            Arc::new(TestDispatcher::default()),
            Arc::new(ImmediateSpawner),
        );
        let root = app.owner();
        let target_extension = create_extension_domain(&mut app, root);
        let execution_extension = create_extension_domain(&mut app, root);
        let target = app
            .create_entity_in_lifetime_domain(target_extension, ())
            .unwrap();
        let target_origin = app.entity_origin(target.id()).unwrap();
        let execution_origin = app.owner_origin(execution_extension).unwrap();

        let rejected = app
            .update_entity_by_id_from_origin::<(), _>(
                target.id(),
                execution_origin,
                app.app_scope(),
                "unrelated cross-origin Entity Task registration",
                |_state, cx| {
                    cx.task(
                        "rejected unrelated Entity Task",
                        async {},
                        |_state, (), _cx| {},
                    )
                },
            )
            .unwrap()
            .unwrap_err();

        assert!(matches!(
            rejected,
            TaskError::Entity(EntityError::IncomparableLifetimeDomains)
        ));
        assert_eq!(
            app.census()
                .count(execution_origin, CodeCarrierKind::AsyncWork),
            0
        );
        assert_eq!(
            app.census()
                .count(target_origin, CodeCarrierKind::AsyncWork),
            0
        );
        assert!(
            app.inner
                .tasks
                .borrow()
                .ids_for_owners(&[execution_extension, target_origin.owner()])
                .is_empty()
        );
        assert!(app.restart_reason().is_none());
    }

    #[test]
    fn queued_entity_task_completion_cannot_cross_execution_owner_close() {
        let mut app = Application::new_with_execution_ports(
            Arc::new(TestDispatcher::default()),
            Arc::new(ImmediateSpawner),
        );
        let target = app.new_entity(7_u32).unwrap();
        let root = app.owner();
        let extension = create_extension_domain(&mut app, root);
        let execution_origin = app.owner_origin(extension).unwrap();
        let callback_count = Rc::new(Cell::new(0));
        let observed_callbacks = Rc::clone(&callback_count);
        let task_slot = Rc::new(RefCell::new(None));
        let registered_task = Rc::clone(&task_slot);

        app.update_entity_by_id_from_origin::<u32, _>(
            target.id(),
            execution_origin,
            app.app_scope(),
            "queued cross-origin Entity Task registration",
            move |_state, cx| {
                registered_task.borrow_mut().replace(
                    cx.task(
                        "queued cross-origin Entity Task",
                        async {},
                        move |_state, (), _cx| {
                            observed_callbacks.set(observed_callbacks.get() + 1);
                        },
                    )
                    .unwrap(),
                );
            },
        )
        .unwrap();
        assert_eq!(
            task_slot.borrow().as_ref().map(Task::status),
            Some(TaskStatus::CompletionPending)
        );

        app.begin_owner_close_internal(extension).unwrap();
        let _ = app.poll_async_work();

        assert_eq!(callback_count.get(), 0);
        app.preflight_owner_close(extension).unwrap();
        let proof = app.poll_owner_quiescence_internal(extension).unwrap();
        app.finish_owner_close_internal(extension, proof).unwrap();
        assert_eq!(target.read(&app, |value| *value).unwrap(), 7);
        assert_eq!(
            app.census()
                .count(execution_origin, CodeCarrierKind::AsyncWork),
            0
        );
        assert!(app.restart_reason().is_none());
    }

    #[test]
    fn busy_entity_defers_completion_without_consuming_output_or_carrier() {
        let dispatcher = Arc::new(TestDispatcher::default());
        let mut app =
            Application::new_with_execution_ports(dispatcher.clone(), Arc::new(ImmediateSpawner));
        let entity = app.new_entity(BusyCompletionState::default()).unwrap();
        let unrelated = app.new_entity(()).unwrap();
        let origin = app.entity_origin(entity.id()).unwrap();
        entity
            .update(&mut app, |state, cx| {
                state.task = Some(
                    cx.task(
                        "busy Entity completion",
                        async { 7_u32 },
                        |state, output, _cx| {
                            assert_eq!(output, 7);
                            state.completions += 1;
                            state.task.take();
                        },
                    )
                    .unwrap(),
                );
            })
            .unwrap();

        let runtime = std::rc::Rc::clone(app.runtime());
        let (value, taken_origin, _revision, active) = runtime
            .take_entity::<BusyCompletionState>(entity.id(), "busy completion test lease")
            .unwrap();

        let _ = app.poll_async_work();

        assert_eq!(value.completions, 0);
        assert_eq!(
            value.task.as_ref().map(Task::status),
            Some(TaskStatus::CompletionPending)
        );
        assert_eq!(app.census().count(origin, CodeCarrierKind::AsyncWork), 1);
        assert_eq!(app.restart_reason(), None);
        assert_eq!(dispatcher.wakes.load(Ordering::SeqCst), 1);

        unrelated.update(&mut app, |_state, _cx| {}).unwrap();
        assert_eq!(
            dispatcher.wakes.load(Ordering::SeqCst),
            1,
            "restoring an unrelated Entity must not retry a Busy completion"
        );

        runtime
            .restore_entity(entity.id(), taken_origin, value, false)
            .unwrap();
        assert_eq!(dispatcher.wakes.load(Ordering::SeqCst), 2);
        drop(active);
        let _ = app.poll_async_work();

        assert_eq!(entity.read(&app, |state| state.completions).unwrap(), 1);
        assert_eq!(app.census().count(origin, CodeCarrierKind::AsyncWork), 0);
        assert_eq!(app.restart_reason(), None);
    }

    #[test]
    fn busy_entity_does_not_block_other_completion_callbacks_in_the_same_batch() {
        let mut app = Application::new_with_execution_ports(
            Arc::new(TestDispatcher::default()),
            Arc::new(ImmediateSpawner),
        );
        let busy = app.new_entity(BusyCompletionState::default()).unwrap();
        let ready = app.new_entity(BusyCompletionState::default()).unwrap();

        for (entity, output) in [(&busy, 1_u32), (&ready, 2_u32)] {
            entity
                .update(&mut app, |state, cx| {
                    state.task = Some(
                        cx.task(
                            "independent Entity completion",
                            async move { output },
                            move |state, completed, _cx| {
                                assert_eq!(completed, output);
                                state.completions += 1;
                                state.task.take();
                            },
                        )
                        .unwrap(),
                    );
                })
                .unwrap();
        }

        let runtime = std::rc::Rc::clone(app.runtime());
        let (busy_value, busy_origin, _revision, active) = runtime
            .take_entity::<BusyCompletionState>(busy.id(), "busy batch completion test lease")
            .unwrap();

        let _ = app.poll_async_work();

        assert_eq!(busy_value.completions, 0);
        assert_eq!(
            busy_value.task.as_ref().map(Task::status),
            Some(TaskStatus::CompletionPending)
        );
        assert_eq!(ready.read(&app, |state| state.completions).unwrap(), 1);
        assert!(ready.read(&app, |state| state.task.is_none()).unwrap());
        assert_eq!(app.restart_reason(), None);

        runtime
            .restore_entity(busy.id(), busy_origin, busy_value, false)
            .unwrap();
        drop(active);
        let _ = app.poll_async_work();

        assert_eq!(busy.read(&app, |state| state.completions).unwrap(), 1);
        assert_eq!(app.restart_reason(), None);
    }

    #[test]
    fn new_completion_after_a_full_busy_batch_requests_another_boundary() {
        let dispatcher = Arc::new(TestDispatcher::default());
        let mut app =
            Application::new_with_execution_ports(dispatcher.clone(), Arc::new(ImmediateSpawner));
        let busy = app.new_entity(BusyBatchCompletionState::default()).unwrap();
        let ready = app.new_entity(BusyCompletionState::default()).unwrap();

        busy.update(&mut app, |state, cx| {
            for output in 0..TASK_COMPLETION_BATCH_LIMIT {
                state.tasks.push(
                    cx.task(
                        "full Busy Entity completion batch",
                        async move { output as u32 },
                        |state, _output, _cx| state.completions += 1,
                    )
                    .unwrap(),
                );
            }
        })
        .unwrap();
        ready
            .update(&mut app, |state, cx| {
                state.task = Some(
                    cx.task(
                        "completion after full Busy batch",
                        async { 7_u32 },
                        |state, output, _cx| {
                            assert_eq!(output, 7);
                            state.completions += 1;
                            state.task.take();
                        },
                    )
                    .unwrap(),
                );
            })
            .unwrap();

        let runtime = std::rc::Rc::clone(app.runtime());
        let (busy_value, busy_origin, _revision, active) = runtime
            .take_entity::<BusyBatchCompletionState>(busy.id(), "full Busy completion batch lease")
            .unwrap();
        let wakes_before_poll = dispatcher.wakes.load(Ordering::SeqCst);

        let first_poll = app.poll_async_work();
        let completions_after_first = ready.read(&app, |state| state.completions).unwrap();
        let wakes_after_first = dispatcher.wakes.load(Ordering::SeqCst);
        let second_poll = app.poll_async_work();
        let completions_after_second = ready.read(&app, |state| state.completions).unwrap();
        runtime
            .restore_entity(busy.id(), busy_origin, busy_value, false)
            .unwrap();
        drop(active);

        assert_eq!(first_poll.state(), AsyncWorkState::Yielded);
        assert!(
            first_poll.needs_repoll(),
            "the unexamined incoming completion must request another runtime boundary"
        );
        assert_eq!(completions_after_first, 0);
        assert_eq!(
            wakes_after_first, wakes_before_poll,
            "the bounded runtime poll must not hide yielded work behind a tail wake"
        );
        assert_eq!(second_poll.state(), AsyncWorkState::Progress);
        assert!(!second_poll.needs_repoll());
        assert_eq!(completions_after_second, 1);
        assert_eq!(app.restart_reason(), None);
    }

    #[test]
    fn extension_close_reopens_and_wakes_a_completion_that_arrived_during_the_gate() {
        let dispatcher = Arc::new(TestDispatcher::default());
        let spawner = Arc::new(RetainedSpawner::default());
        let mut app = Application::new_with_execution_ports(dispatcher.clone(), spawner.clone());
        let entity = app.new_entity(BusyCompletionState::default()).unwrap();
        let completions = Arc::new(AtomicUsize::new(0));
        let observed = completions.clone();

        entity
            .update(&mut app, |state, cx| {
                state.task = Some(
                    cx.task(
                        "completion during extension close",
                        async { 7_u32 },
                        move |state, output, _cx| {
                            assert_eq!(output, 7);
                            state.completions += 1;
                            observed.fetch_add(1, Ordering::SeqCst);
                            state.task.take();
                        },
                    )
                    .unwrap(),
                );
            })
            .unwrap();
        let close = app.begin_extension_close_guard(Vec::new()).unwrap();
        spawner.complete_next();
        let _ = app.poll_async_work();
        assert_eq!(completions.load(Ordering::SeqCst), 0);

        let wakes_before_reopen = dispatcher.wakes.load(Ordering::SeqCst);
        close.finish();
        assert!(dispatcher.wakes.load(Ordering::SeqCst) > wakes_before_reopen);
        let _ = app.poll_async_work();

        assert_eq!(entity.read(&app, |state| state.completions).unwrap(), 1);
        assert_eq!(app.restart_reason(), None);
    }
}
