use std::any::{Any, TypeId};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::task::Poll;

use fret_core::time::{Duration, Instant};
use slotmap::SlotMap;

mod window_ui_epoch;

use self::window_ui_epoch::ExtensionWindowUiEpochState;

use crate::CommandId;
use crate::application::{
    Application, CarrierTeardownOutcome, ExtensionCloseGuard, OwnerReapPolicy, PanicPayload,
    RuntimeInner, remember_first_panic,
};
use crate::census::{CodeCarrierKind, CodeLease, TransferableCodeCarrier};
use crate::owner::{CodeOrigin, OwnerError, OwnerId, OwnerKind};
use crate::resource::{
    CapturingResourceMigrationBatch, ErasedResourceDeclaration, ErasedResourceInsert,
    ErasedResourceMigrationCodec, OwnedResourceDescriptor, ResourceError,
    ResourceMigrationBatchBinding, ResourceMigrationError, ResourceMigrationSourcePlan,
    ResourceMigrationTarget, ResourceProviderAuthority, ResourceRetention, ResourceSchemaSnapshot,
    ScopeId, SealedResourceMigrationBatch,
};
use crate::restart::{RuntimeEntryError, RuntimeRestartReason};
use crate::task::dispose_panic_payload;
use crate::window_publication::{
    ExtensionWindowUiReconstructionFinalizationExpectation,
    ExtensionWindowUiReconstructionFinalizationGuard,
    ExtensionWindowUiReconstructionFinalizationProof,
    ExtensionWindowUiReconstructionFinalizationRequest, ExtensionWindowUiReconstructionProof,
    ExtensionWindowUiReconstructionRequest, ExtensionWindowUiRetirementProof,
    ExtensionWindowUiRetirementRequest, PreparedExtensionWindowUiRetirement,
    WindowUiProductDeparture,
};

use super::ledger::{
    ExtensionChildSessionCloseAdmission, ExtensionChildSessionCloseClaim, ExtensionRecord,
    ExtensionSnapshot, LiveExtensionState,
};
use super::registrar::{CapabilityContribution, StagedContribution, StagedResource};
use super::{
    Cascade, ContributionMode, Extension, ExtensionCommit, ExtensionConflictIdentity,
    ExtensionContributionIdentity, ExtensionError, ExtensionGraphFingerprint, ExtensionId,
    ExtensionKeymapEntry, ExtensionMenuEntry, ExtensionMigrationFailurePhase, ExtensionPoint,
    ExtensionPointCardinality, ExtensionPointEntry, ExtensionPointError, ExtensionPointId,
    ExtensionReplacementPolicy, ExtensionRestartReason, ManagedActivationProgram,
    RejectedExtensions, ScopeFactorySelector,
};

const DEFAULT_EXTENSION_TRANSACTION_TIMEOUT: Duration = Duration::from_secs(1);

struct PreparedResourceMigrationRoute {
    source: ResourceMigrationSourcePlan,
    target_local_key: super::LocalContributionKey,
    target_type: TypeId,
}

struct PreparedResourceMigration {
    extension: ExtensionId,
    source_owner: OwnerId,
    base_revision: u64,
    routes: Vec<PreparedResourceMigrationRoute>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ReplacementResourceContract {
    descriptor: OwnedResourceDescriptor,
    type_id: TypeId,
    exact_targets: HashSet<super::ExtensionScopeTarget>,
    selectors: HashSet<ScopeFactorySelector>,
}

impl ReplacementResourceContract {
    fn new(descriptor: OwnedResourceDescriptor, type_id: TypeId) -> Self {
        Self {
            descriptor,
            type_id,
            exact_targets: HashSet::new(),
            selectors: HashSet::new(),
        }
    }

    fn validate_declaration(
        &self,
        descriptor: &OwnedResourceDescriptor,
        type_id: TypeId,
    ) -> Result<(), ResourceError> {
        if self.descriptor == *descriptor && self.type_id == type_id {
            Ok(())
        } else {
            Err(ResourceError::DeclarationConflict {
                resource: descriptor.id,
            })
        }
    }
}

fn add_replacement_resource_contract(
    contracts: &mut HashMap<crate::resource::ResourceId, ReplacementResourceContract>,
    descriptor: &OwnedResourceDescriptor,
    type_id: TypeId,
    exact_target: Option<super::ExtensionScopeTarget>,
    selector: Option<ScopeFactorySelector>,
) -> Result<(), ResourceError> {
    let contract = match contracts.entry(descriptor.id) {
        std::collections::hash_map::Entry::Occupied(entry) => {
            entry.get().validate_declaration(descriptor, type_id)?;
            entry.into_mut()
        }
        std::collections::hash_map::Entry::Vacant(entry) => entry.insert(
            ReplacementResourceContract::new(descriptor.clone(), type_id),
        ),
    };
    if let Some(target) = exact_target {
        contract.exact_targets.insert(target);
    }
    if let Some(selector) = selector {
        contract.selectors.insert(selector);
    }
    Ok(())
}

struct SealedResourceMigration {
    extension: ExtensionId,
    binding: ResourceMigrationBatchBinding,
    routes: Vec<PreparedResourceMigrationRoute>,
    batch: SealedResourceMigrationBatch,
}

enum ResourceMigrationCaptureFailure {
    Rejected(ExtensionError),
    Restart(ExtensionRestartReason),
}

struct ResourceMigrationDecodeFailure {
    reason: ExtensionRestartReason,
    error: ExtensionError,
}

impl ResourceMigrationDecodeFailure {
    fn restart(reason: ExtensionRestartReason) -> Box<Self> {
        Box::new(Self {
            error: ExtensionError::RestartRequired {
                reason: reason.clone(),
            },
            reason,
        })
    }

    fn with_error(reason: ExtensionRestartReason, error: ExtensionError) -> Box<Self> {
        Box::new(Self { reason, error })
    }
}

#[derive(Default)]
struct OpeningResourceCarriers {
    values: Vec<TransferableCodeCarrier<Box<dyn Any>>>,
    codecs: Vec<TransferableCodeCarrier<ErasedResourceMigrationCodec>>,
    activation_programs: Vec<TransferableCodeCarrier<ManagedActivationProgram>>,
}

impl OpeningResourceCarriers {
    fn runtime_handle(&self) -> Option<Rc<RuntimeInner>> {
        self.values
            .first()
            .and_then(TransferableCodeCarrier::runtime)
            .or_else(|| {
                self.codecs
                    .first()
                    .and_then(TransferableCodeCarrier::runtime)
            })
            .or_else(|| {
                self.activation_programs
                    .first()
                    .and_then(TransferableCodeCarrier::runtime)
            })
    }
}

#[derive(Clone, Copy)]
enum WindowUiDeparturePolicy {
    RestartBeforeClosing,
    ConditionalReconstruction,
}

#[derive(Clone, Copy)]
enum ExtensionTransactionAdmission {
    Ordinary,
    FinalExit,
}

/// Runtime-bound authority for owner-crate tests of the conditional Window UI substrate.
///
/// Safe application code cannot construct this capability. It exists only so the runtime and UI
/// owner crates can keep the dormant reconstruction state machine under regression coverage while
/// ordinary V1 Extension APIs remain restart-only for retained-UI departures.
#[doc(hidden)]
#[must_use = "conditional reconstruction test authority must be consumed by its issuing runtime"]
pub struct UnsafeWindowUiReconstructionTestAuthority {
    runtime: Weak<RuntimeInner>,
}

impl UnsafeWindowUiReconstructionTestAuthority {
    fn new(runtime: &Rc<RuntimeInner>) -> Self {
        Self {
            runtime: Rc::downgrade(runtime),
        }
    }

    fn matches(&self, runtime: &Rc<RuntimeInner>) -> bool {
        self.runtime
            .upgrade()
            .is_some_and(|issued| Rc::ptr_eq(&issued, runtime))
    }
}

slotmap::new_key_type! {
    struct ExtensionTransactionSlot;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct ExtensionTransactionId {
    runtime_owner: OwnerId,
    slot: ExtensionTransactionSlot,
}

#[derive(Clone, Copy)]
struct ExtensionTransactionDeadline {
    expires_at: Instant,
}

impl ExtensionTransactionDeadline {
    fn new(timeout: Duration) -> Self {
        let started_at = Instant::now();
        let timeout = if timeout == Duration::MAX {
            DEFAULT_EXTENSION_TRANSACTION_TIMEOUT
        } else {
            timeout
        };
        let expires_at = started_at
            .checked_add(timeout)
            .or_else(|| started_at.checked_add(DEFAULT_EXTENSION_TRANSACTION_TIMEOUT))
            .expect("the finite default Extension transaction timeout must fit this clock");
        Self { expires_at }
    }

    fn reached_at(self, observed_at: Instant) -> bool {
        observed_at >= self.expires_at
    }

    const fn instant(self) -> Instant {
        self.expires_at
    }
}

struct StoredExtensionTransaction {
    deadline: Option<ExtensionTransactionDeadline>,
    state: Option<RuntimeExtensionTransaction>,
}

enum ExtensionTransactionTakeError {
    Missing,
    Busy,
}

pub(crate) struct ExtensionTransactionLedger {
    transactions: SlotMap<ExtensionTransactionSlot, StoredExtensionTransaction>,
    timeout: Duration,
}

impl Default for ExtensionTransactionLedger {
    fn default() -> Self {
        Self {
            transactions: SlotMap::with_key(),
            timeout: DEFAULT_EXTENSION_TRANSACTION_TIMEOUT,
        }
    }
}

impl ExtensionTransactionLedger {
    pub(crate) fn matches_window_ui_reconstruction_admission(
        &self,
        admission: &crate::window_publication::ExtensionWindowUiReconstructionAdmission,
    ) -> bool {
        self.transactions.values().any(|stored| {
            stored.state.as_ref().is_some_and(|transaction| {
                transaction
                    .window_ui_epoch
                    .matches_reconstruction_admission(admission)
            })
        })
    }

    fn insert(
        &mut self,
        runtime_owner: OwnerId,
        state: RuntimeExtensionTransaction,
    ) -> ExtensionTransaction {
        let deadline = state
            .prepared
            .as_ref()
            .is_some_and(|prepared| !prepared.departing.is_empty())
            .then(|| ExtensionTransactionDeadline::new(self.timeout));
        let slot = self.transactions.insert(StoredExtensionTransaction {
            deadline,
            state: Some(state),
        });
        ExtensionTransaction {
            id: ExtensionTransactionId {
                runtime_owner,
                slot,
            },
        }
    }

    fn take(
        &mut self,
        id: ExtensionTransactionId,
    ) -> Result<
        (
            Option<ExtensionTransactionDeadline>,
            RuntimeExtensionTransaction,
        ),
        ExtensionTransactionTakeError,
    > {
        let stored = self
            .transactions
            .get_mut(id.slot)
            .ok_or(ExtensionTransactionTakeError::Missing)?;
        let state = stored
            .state
            .take()
            .ok_or(ExtensionTransactionTakeError::Busy)?;
        Ok((stored.deadline, state))
    }

    fn restore(
        &mut self,
        id: ExtensionTransactionId,
        deadline: Option<ExtensionTransactionDeadline>,
        state: RuntimeExtensionTransaction,
    ) {
        let stored = self
            .transactions
            .get_mut(id.slot)
            .expect("a pending Extension transaction retains its ledger slot");
        assert!(
            stored.state.is_none(),
            "a pending Extension transaction cannot be restored twice"
        );
        stored.deadline = deadline;
        stored.state = Some(state);
    }

    fn finish(&mut self, id: ExtensionTransactionId) {
        let removed = self.transactions.remove(id.slot);
        assert!(
            removed.is_some(),
            "a completed Extension transaction retains its ledger slot"
        );
    }

    fn state_mut(
        &mut self,
        id: ExtensionTransactionId,
    ) -> Result<&mut RuntimeExtensionTransaction, ExtensionTransactionTakeError> {
        self.transactions
            .get_mut(id.slot)
            .ok_or(ExtensionTransactionTakeError::Missing)?
            .state
            .as_mut()
            .ok_or(ExtensionTransactionTakeError::Busy)
    }

    pub(crate) fn next_deadline(&self) -> Option<Instant> {
        self.transactions
            .values()
            .filter(|stored| stored.state.is_some())
            .filter_map(|stored| stored.deadline.map(ExtensionTransactionDeadline::instant))
            .min()
    }

    fn take_expired(&mut self, observed_at: Instant) -> Vec<RuntimeExtensionTransaction> {
        let expired = self
            .transactions
            .iter()
            .filter_map(|(slot, stored)| {
                (stored.state.is_some()
                    && stored
                        .deadline
                        .is_some_and(|deadline| deadline.reached_at(observed_at)))
                .then_some(slot)
            })
            .collect::<Vec<_>>();
        expired
            .into_iter()
            .filter_map(|slot| self.transactions.remove(slot)?.state)
            .collect()
    }

    pub(crate) fn shutdown(&mut self, runtime: &RuntimeInner) -> Option<PanicPayload> {
        let transactions = std::mem::take(&mut self.transactions);
        let mut first_panic = None;
        let reap_deferral = runtime.defer_owner_reaping();
        for (_, mut stored) in transactions {
            let Some(mut transaction) = stored.state.take() else {
                continue;
            };
            transaction.window_ui_epoch.shutdown(runtime);
            if let Some(close_guard) = transaction.close_guard.take() {
                close_guard.disarm();
            }
            let carriers = take_extension_transaction_carriers(&mut transaction);
            for carrier in carriers.values {
                remember_shutdown_carrier(runtime, carrier, &mut first_panic);
            }
            for carrier in carriers.codecs {
                remember_shutdown_carrier(runtime, carrier, &mut first_panic);
            }
            for carrier in carriers.activation_programs {
                remember_shutdown_carrier(runtime, carrier, &mut first_panic);
            }
            if !drop_settled_extension_transaction_batch(&mut transaction) {
                runtime.request_restart_no_unwind(ExtensionRestartReason::CommitPanic.into());
            }
        }
        drop(reap_deferral);
        first_panic
    }

    #[cfg(test)]
    fn state(&self, transaction: &ExtensionTransaction) -> Option<&RuntimeExtensionTransaction> {
        self.transactions
            .get(transaction.id.slot)
            .and_then(|stored| stored.state.as_ref())
    }

    pub(crate) fn len(&self) -> usize {
        self.transactions.len()
    }

    #[cfg(test)]
    fn set_timeout(&mut self, timeout: Duration) {
        self.timeout = timeout;
    }

    #[cfg(test)]
    fn expire_now(&mut self, transaction: &ExtensionTransaction) {
        let stored = self
            .transactions
            .get_mut(transaction.id.slot)
            .expect("a forced test deadline requires one live Extension transaction");
        stored.deadline = Some(ExtensionTransactionDeadline {
            expires_at: Instant::now(),
        });
    }
}

fn remember_shutdown_carrier<T>(
    runtime: &RuntimeInner,
    carrier: TransferableCodeCarrier<T>,
    first_panic: &mut Option<PanicPayload>,
) {
    let origin = carrier.origin();
    match carrier.finish(OwnerReapPolicy::Deferred) {
        CarrierTeardownOutcome::Released => {}
        CarrierTeardownOutcome::ValueDropPanicked(panic)
        | CarrierTeardownOutcome::OwnerReapPanicked(panic) => {
            remember_first_panic(first_panic, Some(panic));
        }
        CarrierTeardownOutcome::AccountingFault => {
            if let Err(panic) = catch_unwind(AssertUnwindSafe(|| {
                runtime.record_carrier_accounting_fault(origin.owner())
            })) {
                remember_first_panic(first_panic, Some(panic));
            }
        }
    }
}

struct ExtensionBatchTransfer {
    extensions: Option<Vec<Extension>>,
}

impl Default for ExtensionBatchTransfer {
    fn default() -> Self {
        Self::new(Vec::new())
    }
}

impl ExtensionBatchTransfer {
    fn new(extensions: Vec<Extension>) -> Self {
        Self {
            extensions: Some(extensions),
        }
    }

    fn one(extension: Extension) -> Self {
        Self::new(vec![extension])
    }

    fn into_extensions(mut self) -> Vec<Extension> {
        self.extensions
            .take()
            .expect("an active Extension batch transfer retains its values")
    }

    fn into_extension(mut self) -> Extension {
        let mut extensions = self
            .extensions
            .take()
            .expect("an active Extension batch transfer retains its values");
        if extensions.len() != 1 {
            std::mem::forget(extensions);
            panic!("an exact Extension transfer must contain one value");
        }
        extensions
            .pop()
            .expect("an exact Extension transfer contains one value")
    }

    /// Destroy a batch only after every code-bearing staged slot has left the Extension shells.
    ///
    /// The default `Drop` remains fail-closed because an unexpected unwind cannot prove whether
    /// those values are still counted by the runtime. Known deadline/shutdown teardown first
    /// extracts and settles every carrier, then uses this consuming path for the remaining
    /// code-free manifest and contribution metadata.
    fn drop_settled(self) -> bool {
        let extensions = self.into_extensions();
        if !extensions
            .iter()
            .all(Extension::staged_code_slots_are_empty)
        {
            std::mem::forget(extensions);
            return false;
        }
        drop(extensions);
        true
    }
}

impl std::ops::Deref for ExtensionBatchTransfer {
    type Target = [Extension];

    fn deref(&self) -> &Self::Target {
        self.extensions
            .as_deref()
            .expect("an active Extension batch transfer retains its values")
    }
}

impl std::ops::DerefMut for ExtensionBatchTransfer {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.extensions
            .as_deref_mut()
            .expect("an active Extension batch transfer retains its values")
    }
}

impl Drop for ExtensionBatchTransfer {
    fn drop(&mut self) {
        if let Some(extensions) = self.extensions.take() {
            std::mem::forget(extensions);
        }
    }
}

fn take_opening_resource_carriers(staged: &mut [Extension]) -> OpeningResourceCarriers {
    let mut values = Vec::new();
    let mut codecs = Vec::new();
    let mut activation_programs = Vec::new();
    for extension in staged {
        if let Some(carrier) = extension.take_admitted_managed_activation() {
            activation_programs.push(carrier);
        }
        for contribution in &mut extension.contributions {
            let StagedContribution::Resource(resource) = contribution else {
                continue;
            };
            if let Some(carrier) = resource.take_value_carrier_for_discard() {
                values.push(carrier);
            }
            if let Some(carrier) = resource.take_migration_codec_carrier_for_discard() {
                codecs.push(carrier);
            }
        }
    }
    OpeningResourceCarriers {
        values,
        codecs,
        activation_programs,
    }
}

fn take_extension_transaction_carriers(
    transaction: &mut RuntimeExtensionTransaction,
) -> OpeningResourceCarriers {
    let mut carriers = transaction
        .prepared
        .as_mut()
        .map(|prepared| take_opening_resource_carriers(&mut prepared.staged))
        .unwrap_or_default();
    if let Some(pending) = transaction.pending_commit.as_mut() {
        carriers
            .activation_programs
            .extend(std::mem::take(&mut pending.managed_activations).into_values());
    }
    carriers
}

fn drop_settled_extension_transaction_batch(transaction: &mut RuntimeExtensionTransaction) -> bool {
    let Some(prepared) = transaction.prepared.take() else {
        return true;
    };
    prepared.staged.drop_settled()
}

fn dispose_restart_only_carrier(outcome: CarrierTeardownOutcome) {
    match outcome {
        CarrierTeardownOutcome::Released | CarrierTeardownOutcome::AccountingFault => {}
        CarrierTeardownOutcome::ValueDropPanicked(panic)
        | CarrierTeardownOutcome::OwnerReapPanicked(panic) => {
            let _ = dispose_panic_payload(panic);
        }
    }
}

fn discard_opening_resource_carriers(runtime: &RuntimeInner, carriers: OpeningResourceCarriers) {
    let reap_deferral = runtime.defer_owner_reaping();
    for carrier in carriers.values {
        dispose_restart_only_carrier(carrier.finish(OwnerReapPolicy::Deferred));
    }
    for carrier in carriers.codecs {
        dispose_restart_only_carrier(carrier.finish(OwnerReapPolicy::Deferred));
    }
    for carrier in carriers.activation_programs {
        dispose_restart_only_carrier(carrier.finish(OwnerReapPolicy::Deferred));
    }
    drop(reap_deferral);
}

struct PreparedExtensionTransaction {
    snapshot: Arc<ExtensionSnapshot>,
    owners: BTreeMap<ExtensionId, Option<crate::owner::OwnerId>>,
    staged: ExtensionBatchTransfer,
    departing: Vec<ExtensionId>,
    opening: Vec<ExtensionId>,
    installed: Vec<ExtensionId>,
    replaced: Vec<ExtensionId>,
    removed: Vec<ExtensionId>,
    revision: u64,
    resource_scopes: BTreeMap<ExtensionContributionIdentity, ScopeId>,
    resource_migration: Option<PreparedResourceMigration>,
    window_ui_retirement: Option<PreparedExtensionWindowUiRetirement>,
}

struct PendingExtensionCommit {
    revision: u64,
    installed: Vec<ExtensionId>,
    replaced: Vec<ExtensionId>,
    removed: Vec<ExtensionId>,
    activation_order: Vec<ExtensionId>,
    managed_activations: BTreeMap<ExtensionId, TransferableCodeCarrier<ManagedActivationProgram>>,
}

impl PendingExtensionCommit {
    fn finish(
        self,
        activations: BTreeMap<ExtensionId, super::ExtensionActivation>,
    ) -> ExtensionCommit {
        assert!(
            self.managed_activations.is_empty(),
            "managed activation programs must run before the public commit is produced"
        );
        ExtensionCommit::new(
            self.revision,
            self.installed,
            self.replaced,
            self.removed,
            activations,
        )
    }
}

struct RuntimeExtensionTransaction {
    admission: ExtensionTransactionAdmission,
    prepared: Option<PreparedExtensionTransaction>,
    opening_owners: Vec<(ExtensionId, OwnerId)>,
    opening_origins: BTreeMap<ExtensionId, CodeOrigin>,
    departing_child_sessions: Vec<ExtensionChildSessionCloseClaim>,
    resource_migration: Option<SealedResourceMigration>,
    window_ui_epoch: ExtensionWindowUiEpochState,
    pending_commit: Option<PendingExtensionCommit>,
    close_guard: Option<ExtensionCloseGuard>,
}

/// An opaque handle for observing one runtime-owned Extension transaction.
///
/// Replace and uninstall can wait on owner-bound Tasks or Subscriptions. The runtime ledger owns
/// the pending state and bounded terminal deadline; dropping or forgetting this handle cannot retain
/// the runtime or leave its entry gate closed indefinitely.
#[must_use = "poll the handle to observe the runtime-owned Extension transaction disposition"]
pub struct ExtensionTransaction {
    id: ExtensionTransactionId,
}

/// Exact runtime-owned whole-graph shutdown issued only after the permanent final-exit fence.
pub(crate) struct LifecycleExtensionShutdown {
    transaction: ExtensionTransaction,
    departing_extensions: Vec<ExtensionId>,
    departing_owners: Vec<OwnerId>,
}

/// Code-free proof coordinates retained after the whole live graph commits empty.
#[derive(Debug, Clone)]
pub(crate) struct LifecycleExtensionShutdownReceipt {
    departing_owners: Vec<OwnerId>,
}

impl LifecycleExtensionShutdownReceipt {
    pub(crate) fn empty() -> Self {
        Self {
            departing_owners: Vec::new(),
        }
    }

    pub(crate) fn departing_owners(&self) -> &[OwnerId] {
        &self.departing_owners
    }
}

impl std::fmt::Debug for ExtensionTransaction {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ExtensionTransaction")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

impl Drop for RuntimeExtensionTransaction {
    fn drop(&mut self) {
        let close_guard = self.close_guard.take();
        let carriers = take_extension_transaction_carriers(self);
        let runtime = close_guard
            .as_ref()
            .and_then(ExtensionCloseGuard::runtime_handle)
            .or_else(|| carriers.runtime_handle());
        drop(close_guard);
        if let Some(runtime) = runtime.as_ref() {
            discard_opening_resource_carriers(runtime.as_ref(), carriers);
            if !drop_settled_extension_transaction_batch(self) {
                runtime.request_restart_no_unwind(ExtensionRestartReason::CommitPanic.into());
            }
        } else if carriers.values.is_empty()
            && carriers.codecs.is_empty()
            && carriers.activation_programs.is_empty()
        {
            let _ = drop_settled_extension_transaction_batch(self);
        } else {
            std::mem::forget(carriers);
        }
    }
}

impl Application {
    pub fn install_extension(
        &mut self,
        extension: Extension,
    ) -> Result<ExtensionCommit, Box<RejectedExtensions>> {
        self.install_extensions(vec![extension])
    }

    pub fn install_extensions(
        &mut self,
        extensions: Vec<Extension>,
    ) -> Result<ExtensionCommit, Box<RejectedExtensions>> {
        let extensions = ExtensionBatchTransfer::new(extensions);
        if let Err(reason) = self.require_user_dispatch_open() {
            return Err(Box::new(RejectedExtensions::new(
                ExtensionError::RuntimeUnavailable(reason),
                extensions.into_extensions(),
            )));
        }
        if extensions.is_empty() {
            return Err(Box::new(RejectedExtensions::new(
                ExtensionError::EmptyBatch,
                extensions.into_extensions(),
            )));
        }
        let prepared = match self.prepare_install(extensions) {
            Ok(prepared) => prepared,
            Err((reason, extensions)) => {
                return Err(Box::new(RejectedExtensions::new(reason, extensions)));
            }
        };
        let mut transaction =
            self.begin_extension_transaction(prepared)
                .map_err(|(reason, extensions)| {
                    Box::new(RejectedExtensions::new(reason, extensions))
                })?;
        match self.poll_extension_transaction(&mut transaction) {
            Poll::Ready(result) => result,
            Poll::Pending => unreachable!("installing a new Extension has no departing owner"),
        }
    }

    pub fn begin_replace_extension(
        &mut self,
        extension: Extension,
    ) -> Result<ExtensionTransaction, Box<RejectedExtensions>> {
        let extension = ExtensionBatchTransfer::one(extension);
        let prepared = match self.prepare_replace(extension) {
            Ok(prepared) => prepared,
            Err(rejected) => {
                let (reason, extension) = *rejected;
                return Err(Box::new(RejectedExtensions::new(reason, vec![extension])));
            }
        };
        self.begin_extension_transaction(prepared)
            .map_err(|(reason, extensions)| Box::new(RejectedExtensions::new(reason, extensions)))
    }

    /// Issues a runtime-bound authority for exercising the conditional reconstruction substrate.
    ///
    /// The ordinary V1 API deliberately keeps retained-UI departures on the recovery path. Safe
    /// application code cannot obtain this authority.
    ///
    /// # Safety
    ///
    /// Callers must be owner-crate tests that do not unload or replace machine code, retain the
    /// exact sibling UI/runtime authority through finalization, and consume the returned token with
    /// this same `Application` before any intervening runtime mutation. Enabling this substrate in
    /// application code without the future U10b presentation and epoch proofs can execute code after
    /// its owner generation has closed.
    #[doc(hidden)]
    pub unsafe fn assume_window_ui_reconstruction_test_authority(
        &self,
    ) -> UnsafeWindowUiReconstructionTestAuthority {
        UnsafeWindowUiReconstructionTestAuthority::new(self.runtime())
    }

    /// Test-only seam for exercising the private conditional reconstruction substrate.
    ///
    /// The ordinary V1 API deliberately keeps retained-UI departures on the recovery path. The
    /// runtime-bound authority can be constructed only by an explicit unsafe owner-crate test call.
    #[doc(hidden)]
    pub fn begin_replace_extension_with_window_ui_reconstruction_for_test(
        &mut self,
        authority: UnsafeWindowUiReconstructionTestAuthority,
        extension: Extension,
    ) -> Result<ExtensionTransaction, Box<RejectedExtensions>> {
        assert!(
            authority.matches(self.runtime()),
            "conditional reconstruction test authority belongs to a different or dropped runtime"
        );
        let extension = ExtensionBatchTransfer::one(extension);
        let prepared = match self.prepare_replace_with_window_ui_policy(
            extension,
            WindowUiDeparturePolicy::ConditionalReconstruction,
        ) {
            Ok(prepared) => prepared,
            Err(rejected) => {
                let (reason, extension) = *rejected;
                return Err(Box::new(RejectedExtensions::new(reason, vec![extension])));
            }
        };
        self.begin_extension_transaction(prepared)
            .map_err(|(reason, extensions)| Box::new(RejectedExtensions::new(reason, extensions)))
    }

    pub fn begin_uninstall_extension(
        &mut self,
        extension: ExtensionId,
    ) -> Result<ExtensionTransaction, ExtensionError> {
        let prepared = self.prepare_uninstall(extension, false)?;
        self.begin_extension_transaction(prepared)
            .map_err(|(reason, _)| reason)
    }

    pub fn begin_uninstall_extension_cascade(
        &mut self,
        extension: ExtensionId,
        cascade: Cascade,
    ) -> Result<ExtensionTransaction, ExtensionError> {
        match cascade {
            Cascade::Dependents => {}
        }
        let prepared = self.prepare_uninstall(extension, true)?;
        self.begin_extension_transaction(prepared)
            .map_err(|(reason, _)| reason)
    }

    /// Begin one runtime-owned final-exit transaction that removes the complete live graph.
    ///
    /// The lifecycle starts this after every Window product has retired and the permanent
    /// `FinalExit` admission latch is installed. Existing Extension transaction machinery then
    /// owns cancellation, quiescence, reverse teardown, and session destruction; no public
    /// uninstall handle or author value escapes.
    pub(crate) fn begin_lifecycle_extension_shutdown(
        &mut self,
    ) -> Result<Option<LifecycleExtensionShutdown>, ExtensionError> {
        let (current, current_owners) = {
            let ledger = self.runtime().extensions.borrow();
            ledger.validate_lifecycle_shutdown_graph()?;
            (ledger.live.snapshot.clone(), ledger.live.owners.clone())
        };
        if current.extensions.is_empty() {
            if self.lifecycle_extension_owner_count() != 0 {
                return Err(ExtensionError::LifecycleShutdownInvariant);
            }
            return Ok(None);
        }
        let removed = current.topology.clone();
        let departing_roots = removed
            .iter()
            .copied()
            .map(|extension| {
                current_owners
                    .get(&extension)
                    .copied()
                    .flatten()
                    .map(|owner| (extension, owner))
                    .ok_or(ExtensionError::OwnerMappingMissing { extension })
            })
            .collect::<Result<Vec<_>, _>>()?;
        let departing_owners = self.lifecycle_owner_subtrees_postorder(
            &departing_roots
                .iter()
                .map(|(_, owner)| *owner)
                .collect::<Vec<_>>(),
        )?;
        let prepared = self
            .finish_preparation(
                ExtensionSnapshot::default(),
                ExtensionBatchTransfer::default(),
                removed.clone(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                removed,
                WindowUiDeparturePolicy::RestartBeforeClosing,
            )
            .map_err(|(reason, _)| reason)?;
        let transaction = self
            .begin_extension_transaction_with_admission(
                prepared,
                ExtensionTransactionAdmission::FinalExit,
            )
            .map_err(|(reason, _)| reason)?;
        Ok(Some(LifecycleExtensionShutdown {
            transaction,
            departing_extensions: departing_roots
                .iter()
                .map(|(extension, _)| *extension)
                .collect(),
            departing_owners,
        }))
    }

    /// Advance the lifecycle-owned whole-graph shutdown while the permanent final-exit gate stays
    /// closed. Existing recovery remains the sticky first fault but does not abort teardown.
    pub(crate) fn poll_lifecycle_extension_shutdown(
        &mut self,
        shutdown: &mut LifecycleExtensionShutdown,
    ) -> Poll<Result<LifecycleExtensionShutdownReceipt, Box<RejectedExtensions>>> {
        let polled = self.poll_extension_transaction_with_admission(
            &mut shutdown.transaction,
            ExtensionTransactionAdmission::FinalExit,
        );
        let Poll::Ready(result) = polled else {
            return Poll::Pending;
        };
        let commit = match result {
            Ok(commit) => commit,
            Err(rejected) => return Poll::Ready(Err(rejected)),
        };
        if !commit.installed().is_empty()
            || !commit.replaced().is_empty()
            || commit.removed() != shutdown.departing_extensions
            || commit.pending_activation_count() != 0
        {
            let reason = ExtensionRestartReason::CommitPanic;
            self.runtime().request_restart(reason.clone());
            return Poll::Ready(Err(Box::new(RejectedExtensions::new(
                ExtensionError::RestartRequired { reason },
                Vec::new(),
            ))));
        }
        Poll::Ready(Ok(LifecycleExtensionShutdownReceipt {
            departing_owners: shutdown.departing_owners.clone(),
        }))
    }

    /// Takes the one runtime-issued Window UI retirement request for this transaction.
    #[doc(hidden)]
    pub fn take_extension_window_ui_retirement_request(
        &mut self,
        transaction: &mut ExtensionTransaction,
    ) -> Result<Option<ExtensionWindowUiRetirementRequest>, ExtensionError> {
        assert_eq!(
            transaction.id.runtime_owner,
            self.owner(),
            "an Extension Window UI retirement request belongs to its originating Application"
        );
        let runtime = Rc::clone(self.runtime());
        let mut transactions = runtime.extension_transactions.borrow_mut();
        let state = match transactions.state_mut(transaction.id) {
            Ok(state) => state,
            Err(ExtensionTransactionTakeError::Busy) => {
                panic!("an Extension Window UI retirement request cannot be taken recursively")
            }
            Err(ExtensionTransactionTakeError::Missing) => {
                return Err(ExtensionError::WindowUiRetirementNotPending);
            }
        };
        let (revision, departing) = {
            let prepared = state
                .prepared
                .as_ref()
                .expect("an active Extension transaction retains its preparation");
            (prepared.revision, prepared.departing.clone())
        };
        state
            .window_ui_epoch
            .take_retirement_request(&runtime, revision, departing)
    }

    /// Accepts the sealed all-product proof before any departing Extension owner enters Closing.
    #[doc(hidden)]
    pub fn accept_extension_window_ui_retirement(
        &mut self,
        transaction: &mut ExtensionTransaction,
        proof: ExtensionWindowUiRetirementProof,
    ) -> Result<(), ExtensionError> {
        assert_eq!(
            transaction.id.runtime_owner,
            self.owner(),
            "an Extension Window UI retirement proof belongs to its originating Application"
        );
        let mut transactions = self.runtime().extension_transactions.borrow_mut();
        let state = match transactions.state_mut(transaction.id) {
            Ok(state) => state,
            Err(ExtensionTransactionTakeError::Busy) => {
                panic!("an Extension Window UI retirement proof cannot be accepted recursively")
            }
            Err(ExtensionTransactionTakeError::Missing) => {
                return Err(ExtensionError::WindowUiRetirementNotPending);
            }
        };
        let accepted = state.window_ui_epoch.accept_retirement_proof(proof);
        drop(transactions);
        accepted.map_err(|error| self.current_restart_error(error))
    }

    /// Takes the one runtime-issued Window UI reconstruction request after graph apply.
    #[doc(hidden)]
    pub fn take_extension_window_ui_reconstruction_request(
        &mut self,
        transaction: &mut ExtensionTransaction,
    ) -> Result<Option<ExtensionWindowUiReconstructionRequest>, ExtensionError> {
        assert_eq!(
            transaction.id.runtime_owner,
            self.owner(),
            "an Extension Window UI reconstruction request belongs to its originating Application"
        );
        let mut transactions = self.runtime().extension_transactions.borrow_mut();
        let state = match transactions.state_mut(transaction.id) {
            Ok(state) => state,
            Err(ExtensionTransactionTakeError::Busy) => {
                panic!("an Extension Window UI reconstruction request cannot be taken recursively")
            }
            Err(ExtensionTransactionTakeError::Missing) => {
                return Err(ExtensionError::WindowUiReconstructionNotPending);
            }
        };
        state.window_ui_epoch.take_reconstruction_request()
    }

    pub(crate) fn accept_extension_window_ui_reconstruction_with_finalization(
        &mut self,
        transaction: &mut ExtensionTransaction,
        proof: ExtensionWindowUiReconstructionProof,
        finalization: ExtensionWindowUiReconstructionFinalizationExpectation,
        guard: ExtensionWindowUiReconstructionFinalizationGuard,
    ) -> Result<ExtensionWindowUiReconstructionFinalizationRequest, ExtensionError> {
        assert_eq!(
            transaction.id.runtime_owner,
            self.owner(),
            "an Extension Window UI reconstruction proof belongs to its originating Application"
        );
        let (deadline, mut state) = match self
            .runtime()
            .extension_transactions
            .borrow_mut()
            .take(transaction.id)
        {
            Ok(state) => state,
            Err(ExtensionTransactionTakeError::Busy) => {
                panic!("an Extension Window UI reconstruction proof cannot be accepted recursively")
            }
            Err(ExtensionTransactionTakeError::Missing) => {
                return Err(ExtensionError::WindowUiReconstructionNotPending);
            }
        };
        let accepted =
            state
                .window_ui_epoch
                .accept_reconstruction_proof(proof, finalization, guard);
        if accepted.is_ok()
            && let Some(reason) = state
                .window_ui_epoch
                .post_reconstruction_abandonment_reason()
        {
            state
                .close_guard
                .as_mut()
                .expect("an active Extension transaction retains its close guard")
                .set_abandonment_reason(reason);
        }
        self.runtime()
            .extension_transactions
            .borrow_mut()
            .restore(transaction.id, deadline, state);
        accepted.map_err(|error| self.current_restart_error(error))
    }

    fn accept_extension_window_ui_reconstruction_finalization(
        &mut self,
        transaction: &mut ExtensionTransaction,
        proof: ExtensionWindowUiReconstructionFinalizationProof,
    ) -> Result<(), ExtensionError> {
        assert_eq!(
            transaction.id.runtime_owner,
            self.owner(),
            "an Extension Window UI finalization proof belongs to its originating Application"
        );
        let (deadline, mut state) = match self
            .runtime()
            .extension_transactions
            .borrow_mut()
            .take(transaction.id)
        {
            Ok(state) => state,
            Err(ExtensionTransactionTakeError::Busy) => {
                panic!("an Extension Window UI finalization proof cannot be accepted recursively")
            }
            Err(ExtensionTransactionTakeError::Missing) => {
                return Err(ExtensionError::WindowUiReconstructionNotPending);
            }
        };
        let accepted = state
            .window_ui_epoch
            .accept_finalization_proof(self.runtime(), proof);
        if accepted.is_ok()
            && let Some(reason) = state
                .window_ui_epoch
                .post_reconstruction_abandonment_reason()
        {
            state
                .close_guard
                .as_mut()
                .expect("an active Extension transaction retains its close guard")
                .set_abandonment_reason(reason);
        }
        self.runtime()
            .extension_transactions
            .borrow_mut()
            .restore(transaction.id, deadline, state);
        accepted.map_err(|error| self.current_restart_error(error))
    }

    /// Atomically accepts the all-Window finalization proof and commits its transaction.
    ///
    /// This is the only production completion seam after reconstruction acknowledgement. The
    /// caller must retain its exclusive external UI-store authority for the full call so no UI
    /// mutation can occur between proof validation and graph commit.
    #[doc(hidden)]
    pub fn complete_extension_window_ui_reconstruction(
        &mut self,
        transaction: &mut ExtensionTransaction,
        proof: ExtensionWindowUiReconstructionFinalizationProof,
    ) -> Result<ExtensionCommit, Box<RejectedExtensions>> {
        self.accept_extension_window_ui_reconstruction_finalization(transaction, proof)
            .map_err(|error| Box::new(RejectedExtensions::new(error, Vec::new())))?;
        match self.poll_extension_transaction(transaction) {
            Poll::Ready(result) => result,
            Poll::Pending => {
                self.runtime()
                    .request_restart(ExtensionRestartReason::CommitPanic);
                match self.poll_extension_transaction(transaction) {
                    Poll::Ready(result) => result,
                    Poll::Pending => unreachable!(
                        "an accepted Window UI finalization must commit or fail closed synchronously"
                    ),
                }
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn accept_extension_window_ui_reconstruction_for_test(
        &mut self,
        transaction: &mut ExtensionTransaction,
        proof: ExtensionWindowUiReconstructionProof,
    ) -> Result<(), ExtensionError> {
        assert_eq!(
            transaction.id.runtime_owner,
            self.owner(),
            "an Extension Window UI reconstruction proof belongs to its originating Application"
        );
        let mut transactions = self.runtime().extension_transactions.borrow_mut();
        let state = match transactions.state_mut(transaction.id) {
            Ok(state) => state,
            Err(ExtensionTransactionTakeError::Busy) => {
                panic!("an Extension Window UI reconstruction proof cannot be accepted recursively")
            }
            Err(ExtensionTransactionTakeError::Missing) => {
                return Err(ExtensionError::WindowUiReconstructionNotPending);
            }
        };
        let accepted = state
            .window_ui_epoch
            .accept_reconstruction_proof_for_test(proof);
        if accepted.is_ok()
            && let Some(reason) = state
                .window_ui_epoch
                .post_reconstruction_abandonment_reason()
        {
            state
                .close_guard
                .as_mut()
                .expect("an active Extension transaction retains its close guard")
                .set_abandonment_reason(reason);
        }
        drop(transactions);
        accepted.map_err(|error| self.current_restart_error(error))
    }

    /// Advance a pending replace or uninstall without blocking the UI thread.
    pub fn poll_extension_transaction(
        &mut self,
        transaction: &mut ExtensionTransaction,
    ) -> Poll<Result<ExtensionCommit, Box<RejectedExtensions>>> {
        self.poll_extension_transaction_with_admission(
            transaction,
            ExtensionTransactionAdmission::Ordinary,
        )
    }

    fn poll_extension_transaction_with_admission(
        &mut self,
        transaction: &mut ExtensionTransaction,
        admission: ExtensionTransactionAdmission,
    ) -> Poll<Result<ExtensionCommit, Box<RejectedExtensions>>> {
        assert_eq!(
            transaction.id.runtime_owner,
            self.owner(),
            "an Extension transaction can only be polled by its originating Application"
        );
        let (deadline, mut state) = match self
            .runtime()
            .extension_transactions
            .borrow_mut()
            .take(transaction.id)
        {
            Ok(state) => state,
            Err(ExtensionTransactionTakeError::Busy) => {
                panic!("an Extension transaction cannot be polled recursively")
            }
            Err(ExtensionTransactionTakeError::Missing) => {
                let reason = self.restart_reason().expect(
                    "a completed Extension transaction cannot be polled again without a terminal restart disposition",
                );
                return Poll::Ready(Err(Box::new(RejectedExtensions::new(
                    ExtensionError::RuntimeUnavailable(RuntimeEntryError::RestartPending {
                        reason,
                    }),
                    Vec::new(),
                ))));
            }
        };
        if deadline.is_some_and(|deadline| deadline.reached_at(Instant::now())) {
            let observation = catch_unwind(AssertUnwindSafe(|| {
                self.observe_expired_extension_transaction(&state)
            }));
            if observation.is_err() {
                self.runtime()
                    .request_restart(ExtensionRestartReason::CommitPanic);
            }
            self.runtime()
                .extension_transactions
                .borrow_mut()
                .finish(transaction.id);
            let cleanup = catch_unwind(AssertUnwindSafe(|| drop(state)));
            if let Err(panic) = observation {
                if let Err(cleanup_panic) = cleanup {
                    let _ = dispose_panic_payload(cleanup_panic);
                }
                resume_unwind(panic);
            }
            if let Err(cleanup_panic) = cleanup {
                let _ = dispose_panic_payload(cleanup_panic);
            }
            let reason = self.restart_reason().expect(
                "an expired Extension transaction must publish one terminal restart disposition",
            );
            return Poll::Ready(Err(Box::new(RejectedExtensions::new(
                ExtensionError::RuntimeUnavailable(RuntimeEntryError::RestartPending { reason }),
                Vec::new(),
            ))));
        }
        let polled = catch_unwind(AssertUnwindSafe(|| {
            assert!(
                matches!(state.admission, ExtensionTransactionAdmission::Ordinary)
                    == matches!(admission, ExtensionTransactionAdmission::Ordinary),
                "an Extension transaction must be polled through its issuing admission mode"
            );
            if matches!(state.admission, ExtensionTransactionAdmission::Ordinary)
                && let Some(reason) = self.restart_reason()
            {
                Poll::Ready(Err(self.fail_extension_transaction_for_existing_restart(
                    &mut state, reason,
                )))
            } else {
                self.poll_extension_transaction_inner(&mut state)
            }
        }));
        match polled {
            Ok(Poll::Pending) => {
                self.runtime().extension_transactions.borrow_mut().restore(
                    transaction.id,
                    deadline,
                    state,
                );
                Poll::Pending
            }
            Ok(Poll::Ready(result)) => {
                self.runtime()
                    .extension_transactions
                    .borrow_mut()
                    .finish(transaction.id);
                Poll::Ready(result.map_err(|(reason, extensions)| {
                    Box::new(RejectedExtensions::new(reason, extensions))
                }))
            }
            Err(panic) => {
                if let Err(restart_panic) = catch_unwind(AssertUnwindSafe(|| {
                    self.runtime()
                        .request_restart(ExtensionRestartReason::CommitPanic)
                })) {
                    let _ = dispose_panic_payload(restart_panic);
                }
                for (_, owner) in &state.opening_owners {
                    if let Err(poison_panic) =
                        catch_unwind(AssertUnwindSafe(|| self.runtime().poison_owner(*owner)))
                    {
                        let _ = dispose_panic_payload(poison_panic);
                    }
                }
                let cleanup = catch_unwind(AssertUnwindSafe(|| {
                    let carriers = take_extension_transaction_carriers(&mut state);
                    discard_opening_resource_carriers(self.runtime(), carriers);
                }));
                if let Err(cleanup_panic) = cleanup {
                    let _ = dispose_panic_payload(cleanup_panic);
                }
                if let Some(guard) = state.close_guard.take()
                    && let Err(guard_panic) = catch_unwind(AssertUnwindSafe(|| guard.finish()))
                {
                    let _ = dispose_panic_payload(guard_panic);
                }
                if let Err(remove_panic) = catch_unwind(AssertUnwindSafe(|| {
                    self.runtime()
                        .extension_transactions
                        .borrow_mut()
                        .finish(transaction.id)
                })) {
                    let _ = dispose_panic_payload(remove_panic);
                }
                resume_unwind(panic)
            }
        }
    }

    pub(crate) fn expire_extension_transaction_deadlines(&mut self) -> usize {
        let expired = self
            .runtime()
            .extension_transactions
            .borrow_mut()
            .take_expired(Instant::now());
        let count = expired.len();
        for transaction in expired {
            self.observe_expired_extension_transaction(&transaction);
            drop(transaction);
        }
        count
    }

    pub(crate) fn expire_extension_activation_deadlines(&mut self) -> usize {
        let expired = self
            .runtime()
            .extensions
            .borrow_mut()
            .expire_activation_deadlines(Instant::now());
        let count = expired.len();
        if !expired.is_empty() {
            self.runtime()
                .request_restart(ExtensionRestartReason::ActivationDeadlineExceeded {
                    extensions: expired,
                });
        }
        count
    }

    fn observe_expired_extension_transaction(&mut self, transaction: &RuntimeExtensionTransaction) {
        let departing = transaction
            .prepared
            .as_ref()
            .map(|prepared| prepared.departing.clone())
            .unwrap_or_default();
        if let Some(reason) = transaction
            .window_ui_epoch
            .incomplete_restart_reason(&departing)
        {
            self.runtime().request_restart(reason);
            return;
        }
        for extension in departing {
            let owner = match self.runtime().extensions.borrow().owner(extension) {
                Ok(owner) => owner,
                Err(_) => {
                    self.runtime()
                        .request_restart(ExtensionRestartReason::OwnerMappingMissing { extension });
                    continue;
                }
            };
            match self.poll_owner_quiescence_internal(owner) {
                Ok(_) | Err(OwnerError::QuiescencePending { .. }) => {}
                Err(OwnerError::QuiescenceTimedOut { .. }) => {
                    // The quiescence poll already recorded its exact blocker set as the first fault.
                }
                Err(error) => {
                    self.runtime()
                        .request_restart(ExtensionRestartReason::OwnerTeardown {
                            extension,
                            error,
                        });
                }
            }
        }
    }

    pub fn extension_graph_fingerprint(&self) -> ExtensionGraphFingerprint {
        let ledger = self.runtime().extensions.borrow();
        ExtensionGraphFingerprint::from_snapshot(&ledger.live.snapshot)
    }

    pub fn extension_graph_revision(&self) -> u64 {
        self.runtime().extensions.borrow().revision
    }

    pub fn extension_command(&self, command: &CommandId) -> Option<super::ExtensionCommand> {
        self.runtime()
            .extensions
            .borrow()
            .live
            .snapshot
            .command(command)
    }

    pub fn extension_keymap_entries(&self) -> Vec<ExtensionKeymapEntry> {
        self.runtime()
            .extensions
            .borrow()
            .live
            .snapshot
            .keymap_entries()
    }

    pub fn extension_menu_entries(&self) -> Vec<ExtensionMenuEntry> {
        self.runtime()
            .extensions
            .borrow()
            .live
            .snapshot
            .menu_entries()
    }

    pub fn extension_point_contributions<T>(
        &self,
        scope: ScopeId,
        point: ExtensionPoint<T>,
    ) -> Result<Vec<ExtensionPointEntry<T>>, ExtensionPointError> {
        let scope_kind = self.scope_kind(scope)?;
        let scope_key = self.scope_key(scope)?;
        let epoch = self.code_epoch();
        let ledger = self.runtime().extensions.borrow();
        ledger.live.snapshot.point_entries(
            scope,
            scope_kind,
            scope_key,
            point,
            &ledger.live.owners,
            epoch,
        )
    }

    pub fn extension_restart_reason(&self) -> Option<ExtensionRestartReason> {
        self.restart_reason().and_then(|reason| match reason {
            crate::restart::RuntimeRestartReason::Extension(reason) => Some(reason),
            #[allow(unreachable_patterns)]
            _ => None,
        })
    }

    fn require_extension_activation_resolved(&self) -> Result<(), ExtensionError> {
        let extensions = self
            .runtime()
            .extensions
            .borrow()
            .pending_activation_extensions();
        if extensions.is_empty() {
            Ok(())
        } else {
            Err(ExtensionError::RequiredActivationPending { extensions })
        }
    }

    fn prepare_install(
        &self,
        extensions: ExtensionBatchTransfer,
    ) -> Result<PreparedExtensionTransaction, (ExtensionError, Vec<Extension>)> {
        if let Err(reason) = self.require_user_dispatch_open() {
            return Err((
                ExtensionError::RuntimeUnavailable(reason),
                extensions.into_extensions(),
            ));
        }
        if let Err(reason) = self.require_extension_activation_resolved() {
            return Err((reason, extensions.into_extensions()));
        }
        let mut batch_ids = HashSet::new();
        {
            let ledger = self.runtime().extensions.borrow();
            for extension in extensions.iter() {
                let id = extension.manifest.id();
                if !batch_ids.insert(id) || ledger.live.snapshot.extensions.contains_key(&id) {
                    return Err((
                        ExtensionError::DuplicateExtension { extension: id },
                        extensions.into_extensions(),
                    ));
                }
            }
        }

        let mut snapshot = (*self.runtime().extensions.borrow().live.snapshot).clone();
        let mut installed: Vec<_> = extensions
            .iter()
            .map(|extension| extension.manifest.id())
            .collect();
        installed.sort();
        for extension in extensions.iter() {
            snapshot.extensions.insert(
                extension.manifest.id(),
                ExtensionRecord::from_extension(extension),
            );
        }
        self.finish_preparation(
            snapshot,
            extensions,
            Vec::new(),
            installed.clone(),
            installed,
            Vec::new(),
            Vec::new(),
            WindowUiDeparturePolicy::RestartBeforeClosing,
        )
    }

    fn prepare_replace(
        &self,
        extension: ExtensionBatchTransfer,
    ) -> Result<PreparedExtensionTransaction, Box<(ExtensionError, Extension)>> {
        self.prepare_replace_with_window_ui_policy(
            extension,
            WindowUiDeparturePolicy::RestartBeforeClosing,
        )
    }

    fn prepare_replace_with_window_ui_policy(
        &self,
        extension: ExtensionBatchTransfer,
        window_ui_policy: WindowUiDeparturePolicy,
    ) -> Result<PreparedExtensionTransaction, Box<(ExtensionError, Extension)>> {
        if let Err(reason) = self.require_user_dispatch_open() {
            return Err(Box::new((
                ExtensionError::RuntimeUnavailable(reason),
                extension.into_extension(),
            )));
        }
        if let Err(reason) = self.require_extension_activation_resolved() {
            return Err(Box::new((reason, extension.into_extension())));
        }
        let id = extension[0].manifest.id();
        let (current_version, current_record, current_owner) = {
            let ledger = self.runtime().extensions.borrow();
            let Some(current) = ledger.live.snapshot.extensions.get(&id) else {
                return Err(Box::new((
                    ExtensionError::MissingExtension { extension: id },
                    extension.into_extension(),
                )));
            };
            let Some(owner) = ledger.live.owners.get(&id).copied().flatten() else {
                return Err(Box::new((
                    ExtensionError::OwnerMappingMissing { extension: id },
                    extension.into_extension(),
                )));
            };
            (current.manifest.version(), current.clone(), owner)
        };
        if extension[0].manifest.version() <= current_version {
            return Err(Box::new((
                ExtensionError::ReplacementVersionNotNewer {
                    extension: id,
                    current: current_version,
                },
                extension.into_extension(),
            )));
        }
        let replacement_policy = extension[0].manifest.replacement_policy_value();
        match replacement_policy {
            ExtensionReplacementPolicy::Reject => {
                return Err(Box::new((
                    ExtensionError::ReplacementRejected { extension: id },
                    extension.into_extension(),
                )));
            }
            ExtensionReplacementPolicy::Reset => {}
            ExtensionReplacementPolicy::Migrate => {}
        }
        let incoming_record = ExtensionRecord::from_extension(&extension[0]);
        if let Err(reason) = self.validate_replacement_resource_contracts(
            id,
            current_owner,
            &current_record,
            &extension[0],
            replacement_policy,
        ) {
            return Err(Box::new((reason, extension.into_extension())));
        }
        let mut snapshot = (*self.runtime().extensions.borrow().live.snapshot).clone();
        snapshot.extensions.insert(id, incoming_record);
        let mut prepared = self
            .finish_preparation(
                snapshot,
                extension,
                vec![id],
                vec![id],
                Vec::new(),
                vec![id],
                Vec::new(),
                window_ui_policy,
            )
            .map_err(|(reason, mut extensions)| {
                Box::new((
                    reason,
                    extensions
                        .pop()
                        .expect("replacement preparation retains its staged Extension"),
                ))
            })?;
        if replacement_policy == ExtensionReplacementPolicy::Migrate {
            match self.prepare_resource_migration(id, current_owner, &current_record, &prepared) {
                Ok(migration) => prepared.resource_migration = Some(migration),
                Err(reason) => {
                    let extension = prepared.staged.into_extension();
                    return Err(Box::new((reason, extension)));
                }
            }
        }
        Ok(prepared)
    }

    fn validate_replacement_resource_contracts(
        &self,
        extension: ExtensionId,
        current_owner: OwnerId,
        current: &ExtensionRecord,
        incoming: &Extension,
        policy: ExtensionReplacementPolicy,
    ) -> Result<(), ExtensionError> {
        let mut current_contracts = HashMap::new();
        {
            let resources = self.runtime().resources.borrow();
            for resource in &current.resources {
                let Some((live_descriptor, type_id)) =
                    resources.declaration_contract(resource.descriptor.id)
                else {
                    return Err(ResourceError::DeclarationConflict {
                        resource: resource.descriptor.id,
                    }
                    .into());
                };
                if live_descriptor != &resource.descriptor {
                    return Err(ResourceError::DeclarationConflict {
                        resource: resource.descriptor.id,
                    }
                    .into());
                }
                add_replacement_resource_contract(
                    &mut current_contracts,
                    &resource.descriptor,
                    type_id,
                    Some(resource.target),
                    None,
                )?;
            }
        }

        let current_origin = self.owner_origin(current_owner)?;
        let current_factories = self
            .runtime()
            .extensions
            .borrow()
            .active_scope_factories(extension, current_origin)?;
        for factory in current_factories {
            let Some(descriptor) = factory.descriptor.resource_output() else {
                continue;
            };
            let Some(type_id) = factory.id.output_type() else {
                return Err(ExtensionError::ScopeFactoryDescriptorMismatch {
                    extension,
                    local_key: factory.local_key,
                });
            };
            add_replacement_resource_contract(
                &mut current_contracts,
                descriptor,
                type_id,
                None,
                Some(factory.selector()),
            )?;
        }

        let mut incoming_contracts = HashMap::new();
        for contribution in &incoming.contributions {
            let StagedContribution::Resource(resource) = contribution else {
                continue;
            };
            add_replacement_resource_contract(
                &mut incoming_contracts,
                &resource.descriptor,
                resource.type_id,
                Some(resource.target),
                None,
            )?;
        }
        for preflight in incoming.scope_resource_factory_preflights() {
            let Some(descriptor) = preflight.descriptor.resource_output() else {
                return Err(ExtensionError::ScopeFactoryDescriptorMismatch {
                    extension,
                    local_key: preflight.local_key,
                });
            };
            add_replacement_resource_contract(
                &mut incoming_contracts,
                descriptor,
                preflight.type_id,
                None,
                Some(preflight.descriptor.selector()),
            )?;
        }

        for (resource, current) in current_contracts {
            let Some(incoming) = incoming_contracts.get(&resource) else {
                continue;
            };
            let routes_match = current.exact_targets == incoming.exact_targets
                && current.selectors == incoming.selectors;
            let scoped = !current.selectors.is_empty() || !incoming.selectors.is_empty();
            let declaration_matches =
                current.descriptor == incoming.descriptor && current.type_id == incoming.type_id;
            if !routes_match
                || ((policy != ExtensionReplacementPolicy::Migrate || scoped)
                    && !declaration_matches)
            {
                return Err(ResourceError::DeclarationConflict { resource }.into());
            }
        }
        Ok(())
    }

    fn prepare_uninstall(
        &self,
        extension: ExtensionId,
        cascade: bool,
    ) -> Result<PreparedExtensionTransaction, ExtensionError> {
        if let Err(reason) = self.require_user_dispatch_open() {
            return Err(ExtensionError::RuntimeUnavailable(reason));
        }
        self.require_extension_activation_resolved()?;
        let current = self.runtime().extensions.borrow().live.snapshot.clone();
        if !current.extensions.contains_key(&extension) {
            return Err(ExtensionError::MissingExtension { extension });
        }
        let direct = direct_dependents(&current, extension);
        if !cascade && !direct.is_empty() {
            return Err(ExtensionError::ActiveDependents {
                extension,
                dependents: direct,
            });
        }
        let mut removed = if cascade {
            dependent_closure(&current, extension)
        } else {
            vec![extension]
        };
        removed.sort();
        let removed_set: HashSet<_> = removed.iter().copied().collect();
        let mut snapshot = (*current).clone();
        snapshot
            .extensions
            .retain(|id, _| !removed_set.contains(id));
        self.finish_preparation(
            snapshot,
            ExtensionBatchTransfer::default(),
            removed.clone(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            removed,
            WindowUiDeparturePolicy::RestartBeforeClosing,
        )
        .map_err(|(reason, _)| reason)
    }

    #[allow(clippy::too_many_arguments)]
    fn finish_preparation(
        &self,
        mut snapshot: ExtensionSnapshot,
        staged: ExtensionBatchTransfer,
        departing_ids: Vec<ExtensionId>,
        opening: Vec<ExtensionId>,
        installed: Vec<ExtensionId>,
        replaced: Vec<ExtensionId>,
        removed: Vec<ExtensionId>,
        window_ui_policy: WindowUiDeparturePolicy,
    ) -> Result<PreparedExtensionTransaction, (ExtensionError, Vec<Extension>)> {
        let current_owners = self.runtime().extensions.borrow().live.owners.clone();
        let departing_roots = departing_ids
            .iter()
            .filter_map(|id| current_owners.get(id).copied().flatten())
            .collect::<Vec<_>>();
        let departing_owners = match self.lifecycle_owner_subtrees_postorder(&departing_roots) {
            Ok(owners) => owners.into_iter().collect::<HashSet<_>>(),
            Err(error) => {
                return Err((ExtensionError::Owner(error), staged.into_extensions()));
            }
        };
        let resource_scopes =
            match validate_snapshot(self, &mut snapshot, &staged, &departing_owners) {
                Ok(resource_scopes) => resource_scopes,
                Err(reason) => return Err((reason, staged.into_extensions())),
            };
        // A true pre-close safe point includes departing owners. Active execution or a frame lease
        // must leave before any owner entry gate closes; otherwise the transaction would cross a
        // destructive boundary merely to discover work that cannot be quiesced yet.
        match self.first_executing_owner_outside(&[]) {
            Ok(Some(owner)) => {
                return Err((
                    ExtensionError::SafePointBusy { owner },
                    staged.into_extensions(),
                ));
            }
            Ok(None) => {}
            Err(error) => {
                return Err((ExtensionError::Owner(error), staged.into_extensions()));
            }
        }
        let window_ui_retirement = if departing_ids.is_empty() {
            None
        } else {
            match self
                .runtime()
                .window_ui_products
                .borrow()
                .departure_plan(&departing_owners)
            {
                None => None,
                Some(WindowUiProductDeparture::Exact(plan)) => match window_ui_policy {
                    WindowUiDeparturePolicy::ConditionalReconstruction => Some(plan),
                    WindowUiDeparturePolicy::RestartBeforeClosing => {
                        let mut departing = departing_ids.clone();
                        departing.sort_unstable();
                        departing.dedup();
                        let reason = ExtensionRestartReason::WindowUiReconstructionUnavailable {
                            departing,
                            product_count: plan.product_count(),
                        };
                        self.runtime().request_restart(reason.clone());
                        return Err((
                            ExtensionError::RestartRequired { reason },
                            staged.into_extensions(),
                        ));
                    }
                },
                Some(WindowUiProductDeparture::Incomplete { product_count }) => {
                    let mut departing = departing_ids.clone();
                    departing.sort_unstable();
                    let reason = ExtensionRestartReason::UnattributedWindowUiProducts {
                        departing,
                        product_count,
                    };
                    self.runtime().request_restart(reason.clone());
                    return Err((
                        ExtensionError::RestartRequired { reason },
                        staged.into_extensions(),
                    ));
                }
            }
        };
        let Some(revision) = self.extension_graph_revision().checked_add(1) else {
            let reason = ExtensionRestartReason::GraphRevisionOverflow;
            self.runtime().request_restart(reason.clone());
            return Err((
                ExtensionError::RestartRequired { reason },
                staged.into_extensions(),
            ));
        };
        let mut owners = current_owners;
        for id in &departing_ids {
            owners.remove(id);
        }
        let opening_set: HashSet<_> = opening.iter().copied().collect();
        let opening: Vec<_> = snapshot
            .topology
            .iter()
            .copied()
            .filter(|id| opening_set.contains(id))
            .collect();
        for id in &opening {
            owners.insert(*id, None);
        }
        let departing_set: HashSet<_> = departing_ids.iter().copied().collect();
        let departing = self
            .runtime()
            .extensions
            .borrow()
            .live
            .snapshot
            .topology
            .iter()
            .rev()
            .copied()
            .filter(|id| departing_set.contains(id))
            .collect();
        Ok(PreparedExtensionTransaction {
            snapshot: Arc::new(snapshot),
            owners,
            staged,
            departing,
            opening,
            installed,
            replaced,
            removed,
            revision,
            resource_scopes,
            resource_migration: None,
            window_ui_retirement,
        })
    }

    fn prepare_resource_migration(
        &self,
        extension: ExtensionId,
        source_owner: OwnerId,
        current: &ExtensionRecord,
        prepared: &PreparedExtensionTransaction,
    ) -> Result<PreparedResourceMigration, ExtensionError> {
        let source_origin = self.owner_origin(source_owner)?;
        let incoming = prepared
            .staged
            .iter()
            .find(|candidate| candidate.manifest.id() == extension)
            .expect("a replacement preparation retains its incoming Extension");
        let mut routes = Vec::new();
        for source_record in &current.resources {
            let Some(target) =
                incoming
                    .contributions
                    .iter()
                    .find_map(|contribution| match contribution {
                        StagedContribution::Resource(resource)
                            if resource.target == source_record.target
                                && resource.descriptor.id == source_record.descriptor.id =>
                        {
                            Some(resource)
                        }
                        _ => None,
                    })
            else {
                continue;
            };
            let resource = source_record.descriptor.id;
            let provider = ResourceProviderAuthority::Extension(extension);
            source_record
                .descriptor
                .validate_provider_authority(provider)?;
            target.descriptor.validate_provider_authority(provider)?;
            if source_record.descriptor.retention != ResourceRetention::SnapshotBytes
                || target.descriptor.retention != ResourceRetention::SnapshotBytes
            {
                return Err(ResourceMigrationError::SnapshotNotAllowed { resource }.into());
            }
            let source_descriptor = source_record
                .migration
                .as_ref()
                .ok_or(ResourceMigrationError::CodecMissing { resource })?;
            let target_descriptor = target
                .migration_descriptor()
                .ok_or(ResourceMigrationError::CodecMissing { resource })?;
            if source_descriptor.provider() != provider || target_descriptor.provider() != provider
            {
                return Err(ResourceMigrationError::ProviderAuthorityMismatch {
                    resource,
                    expected: provider,
                    actual: if source_descriptor.provider() != provider {
                        source_descriptor.provider()
                    } else {
                        target_descriptor.provider()
                    },
                }
                .into());
            }
            let scope = prepared
                .resource_scopes
                .get(&ExtensionContributionIdentity::new(
                    extension,
                    target.local_key,
                ))
                .copied()
                .expect("a validated staged Resource has one exact scope");
            if self
                .resolve_extension_scope_target(source_record.target)
                .map_err(ResourceError::from)?
                != scope
            {
                return Err(ResourceError::SnapshotScopeMismatch { scope }.into());
            }
            let source_scope = self
                .runtime()
                .resource_scopes
                .borrow()
                .snapshot_descriptor(scope)
                .map_err(ResourceError::from)?;
            let source = self.runtime().resources.borrow().prepare_migration_source(
                scope,
                source_origin,
                &source_record.descriptor,
                source_scope,
            )?;
            let source_schema = ResourceSchemaSnapshot::new(
                source.descriptor.schema_name.as_ref(),
                source.descriptor.schema_version,
            );
            if !target_descriptor.accepts(&source_schema) {
                return Err(ResourceMigrationError::RouteMissing {
                    resource,
                    source_schema: source_schema.name().to_owned(),
                    source_version: source_schema.version(),
                    target_schema: target_descriptor.target_schema().name().to_owned(),
                    target_version: target_descriptor.target_schema().version(),
                }
                .into());
            }
            let codecs = self.runtime().resource_migration_codecs.borrow();
            codecs.validate_for_invocation(source.target, source_origin, source.type_id)?;
            if codecs.descriptor(source.target) != Some(source_descriptor) {
                return Err(ResourceMigrationError::CodecDescriptorMismatch { resource }.into());
            }
            drop(codecs);
            routes.push(PreparedResourceMigrationRoute {
                source,
                target_local_key: target.local_key,
                target_type: target.type_id,
            });
        }
        routes.sort_by_key(|route| route.target_local_key);
        Ok(PreparedResourceMigration {
            extension,
            source_owner,
            base_revision: self.extension_graph_revision(),
            routes,
        })
    }

    fn capture_resource_migration(
        &mut self,
        prepared: &PreparedExtensionTransaction,
        opening_origins: &BTreeMap<ExtensionId, CodeOrigin>,
        migration: PreparedResourceMigration,
    ) -> Result<SealedResourceMigration, ResourceMigrationCaptureFailure> {
        let opening_origin = opening_origins
            .get(&migration.extension)
            .copied()
            .expect("a prepared migration has one opening Extension origin");
        let source_origin = self
            .owner_origin(migration.source_owner)
            .map_err(|error| ResourceMigrationCaptureFailure::Rejected(error.into()))?;
        let binding = ResourceMigrationBatchBinding {
            provider: ResourceProviderAuthority::Extension(migration.extension),
            source_root: migration.source_owner,
            target_root: opening_origin.owner(),
            epoch: source_origin.epoch(),
            base_revision: migration.base_revision,
            target_revision: prepared.revision,
        };
        let mut batch = CapturingResourceMigrationBatch::new(
            binding,
            migration.routes.iter().map(|route| route.source.target),
        )
        .map_err(|_| {
            ResourceMigrationCaptureFailure::Restart(
                self.resource_migration_restart_reason(
                    migration.extension,
                    migration
                        .routes
                        .first()
                        .map(|route| route.source.target.resource),
                    ExtensionMigrationFailurePhase::BatchInvariant,
                ),
            )
        })?;
        for route in &migration.routes {
            let payload = self.capture_resource_migration_route(migration.extension, route)?;
            batch.record(&route.source, payload).map_err(|_| {
                ResourceMigrationCaptureFailure::Restart(self.resource_migration_restart_reason(
                    migration.extension,
                    Some(route.source.target.resource),
                    ExtensionMigrationFailurePhase::BatchInvariant,
                ))
            })?;
        }
        let batch = batch.seal().map_err(|_| {
            ResourceMigrationCaptureFailure::Restart(
                self.resource_migration_restart_reason(
                    migration.extension,
                    migration
                        .routes
                        .first()
                        .map(|route| route.source.target.resource),
                    ExtensionMigrationFailurePhase::BatchInvariant,
                ),
            )
        })?;
        Ok(SealedResourceMigration {
            extension: migration.extension,
            binding,
            routes: migration.routes,
            batch,
        })
    }

    fn capture_resource_migration_route(
        &mut self,
        extension: ExtensionId,
        route: &PreparedResourceMigrationRoute,
    ) -> Result<Box<[u8]>, ResourceMigrationCaptureFailure> {
        let resource = route.source.target.resource;
        let runtime = self.runtime();
        let accounting_reason = self.resource_migration_restart_reason(
            extension,
            Some(resource),
            ExtensionMigrationFailurePhase::AccountingFault,
        );
        let active = runtime.register_static_code(
            route.source.origin,
            CodeCarrierKind::ActiveExecution,
            "Extension Resource migration encode",
        );
        let reap_deferral = runtime.defer_owner_reaping();
        let taken_resource = match runtime.resources.try_borrow_mut() {
            Ok(mut resources) => resources.take_erased_for_migration(&route.source),
            Err(_) => Err(ResourceError::Busy {
                slot: route.source.slot,
            }),
        };
        let taken_resource = match taken_resource {
            Ok(taken) => taken,
            Err(error) => {
                drop(reap_deferral);
                let execution_released = self.finish_resource_migration_execution(
                    active,
                    true,
                    accounting_reason.clone(),
                    None,
                );
                return if execution_released && self.restart_reason().is_none() {
                    Err(ResourceMigrationCaptureFailure::Rejected(error.into()))
                } else {
                    Err(ResourceMigrationCaptureFailure::Restart(accounting_reason))
                };
            }
        };
        let taken_codec = match runtime.resource_migration_codecs.try_borrow_mut() {
            Ok(mut codecs) => codecs.take_for_invocation(
                route.source.target,
                route.source.origin,
                route.source.type_id,
            ),
            Err(_) => Err(ResourceMigrationError::CodecBusy { resource }),
        };
        let taken_codec = match taken_codec {
            Ok(codec) => codec,
            Err(error) => {
                let restored = match runtime.resources.try_borrow_mut() {
                    Ok(mut resources) => {
                        match resources.restore_erased_after_migration(taken_resource) {
                            Ok(()) => true,
                            Err(failure) => {
                                std::mem::forget(failure);
                                false
                            }
                        }
                    }
                    Err(_) => {
                        std::mem::forget(taken_resource);
                        false
                    }
                };
                if !restored {
                    let reason = self.resource_migration_restart_reason(
                        extension,
                        Some(resource),
                        ExtensionMigrationFailurePhase::SourceRestoreFailed,
                    );
                    runtime.poison_owner(route.source.origin.owner());
                    runtime.request_restart(reason.clone());
                    drop(reap_deferral);
                    self.finish_resource_migration_execution(
                        active,
                        false,
                        accounting_reason,
                        None,
                    );
                    return Err(ResourceMigrationCaptureFailure::Restart(reason));
                }
                drop(reap_deferral);
                let execution_released = self.finish_resource_migration_execution(
                    active,
                    true,
                    accounting_reason.clone(),
                    None,
                );
                return if execution_released && self.restart_reason().is_none() {
                    Err(ResourceMigrationCaptureFailure::Rejected(error.into()))
                } else {
                    Err(ResourceMigrationCaptureFailure::Restart(accounting_reason))
                };
            }
        };
        let encoded = catch_unwind(AssertUnwindSafe(|| {
            taken_codec.value().encode(taken_resource.value.as_ref())
        }));
        if encoded.is_err() {
            runtime.poison_owner(route.source.origin.owner());
            runtime.request_restart(self.resource_migration_restart_reason(
                extension,
                Some(resource),
                ExtensionMigrationFailurePhase::EncodePanicked,
            ));
        }

        let resource_restored = match runtime.resources.try_borrow_mut() {
            Ok(mut resources) => match resources.restore_erased_after_migration(taken_resource) {
                Ok(()) => true,
                Err(failure) => {
                    std::mem::forget(failure);
                    false
                }
            },
            Err(_) => {
                std::mem::forget(taken_resource);
                false
            }
        };
        if !resource_restored {
            runtime.poison_owner(route.source.origin.owner());
            runtime.request_restart(self.resource_migration_restart_reason(
                extension,
                Some(resource),
                ExtensionMigrationFailurePhase::SourceRestoreFailed,
            ));
        }
        let codec_origin = taken_codec.origin();
        let codec_restored = match runtime.resource_migration_codecs.try_borrow_mut() {
            Ok(mut codecs) => match codecs.restore_after_invocation(taken_codec) {
                Ok(()) => true,
                Err(failure) => {
                    std::mem::forget(failure);
                    false
                }
            },
            Err(_) => {
                std::mem::forget(taken_codec);
                false
            }
        };
        if !codec_restored {
            runtime.poison_owner(codec_origin.owner());
            runtime.request_restart(self.resource_migration_restart_reason(
                extension,
                Some(resource),
                ExtensionMigrationFailurePhase::CodecRestoreFailed,
            ));
        }
        let cleanup_released = resource_restored && codec_restored;
        let cleanup_failure_reason = if !resource_restored {
            Some(self.resource_migration_restart_reason(
                extension,
                Some(resource),
                ExtensionMigrationFailurePhase::SourceRestoreFailed,
            ))
        } else if !codec_restored {
            Some(self.resource_migration_restart_reason(
                extension,
                Some(resource),
                ExtensionMigrationFailurePhase::CodecRestoreFailed,
            ))
        } else {
            None
        };
        let accounting_reason = self.resource_migration_restart_reason(
            extension,
            Some(resource),
            ExtensionMigrationFailurePhase::AccountingFault,
        );
        drop(reap_deferral);
        match encoded {
            Ok(Ok(payload)) => {
                let execution_released = self.finish_resource_migration_execution(
                    active,
                    cleanup_released,
                    accounting_reason.clone(),
                    None,
                );
                if let Some(reason) = cleanup_failure_reason {
                    Err(ResourceMigrationCaptureFailure::Restart(reason))
                } else if execution_released && self.restart_reason().is_none() {
                    Ok(payload)
                } else {
                    Err(ResourceMigrationCaptureFailure::Restart(accounting_reason))
                }
            }
            Ok(Err(error)) => {
                let execution_released = self.finish_resource_migration_execution(
                    active,
                    cleanup_released,
                    accounting_reason.clone(),
                    None,
                );
                if let Some(reason) = cleanup_failure_reason {
                    Err(ResourceMigrationCaptureFailure::Restart(reason))
                } else if execution_released && self.restart_reason().is_none() {
                    Err(ResourceMigrationCaptureFailure::Rejected(
                        error.into_migration_error(resource).into(),
                    ))
                } else {
                    Err(ResourceMigrationCaptureFailure::Restart(accounting_reason))
                }
            }
            Err(panic) => {
                self.finish_resource_migration_execution(
                    active,
                    cleanup_released,
                    accounting_reason,
                    Some(panic),
                );
                unreachable!("a captured migration encoder panic must resume")
            }
        }
    }

    fn resource_migration_restart_reason(
        &self,
        extension: ExtensionId,
        resource: Option<crate::resource::ResourceId>,
        phase: ExtensionMigrationFailurePhase,
    ) -> ExtensionRestartReason {
        ExtensionRestartReason::ResourceMigration {
            extension,
            resource,
            phase,
            error: None,
        }
    }

    fn resource_migration_error_restart_reason(
        &self,
        extension: ExtensionId,
        resource: crate::resource::ResourceId,
        phase: ExtensionMigrationFailurePhase,
        error: ResourceMigrationError,
    ) -> ExtensionRestartReason {
        ExtensionRestartReason::ResourceMigration {
            extension,
            resource: Some(resource),
            phase,
            error: Some(Box::new(error)),
        }
    }

    fn current_restart_error(&self, fallback: ExtensionError) -> ExtensionError {
        match self.restart_reason() {
            Some(RuntimeRestartReason::Extension(reason)) => {
                ExtensionError::RestartRequired { reason }
            }
            Some(reason) => {
                ExtensionError::RuntimeUnavailable(RuntimeEntryError::RestartPending { reason })
            }
            None => fallback,
        }
    }

    fn finish_resource_migration_execution(
        &self,
        active: CodeLease,
        cleanup_released: bool,
        accounting_reason: ExtensionRestartReason,
        first_panic: Option<PanicPayload>,
    ) -> bool {
        let origin = active.origin();
        let unregister = catch_unwind(AssertUnwindSafe(|| active.unregister_without_reap()));
        let active_released = match unregister {
            Ok(Ok(())) => true,
            Ok(Err(_)) => {
                self.runtime().request_restart(accounting_reason.clone());
                let accounting = catch_unwind(AssertUnwindSafe(|| {
                    self.runtime()
                        .record_carrier_accounting_fault(origin.owner())
                }));
                if let Err(panic) = accounting {
                    let _ = dispose_panic_payload(panic);
                }
                false
            }
            Err(panic) => {
                self.runtime().request_restart(accounting_reason);
                let _ = dispose_panic_payload(panic);
                let accounting = catch_unwind(AssertUnwindSafe(|| {
                    self.runtime()
                        .record_carrier_accounting_fault(origin.owner())
                }));
                if let Err(panic) = accounting {
                    let _ = dispose_panic_payload(panic);
                }
                false
            }
        };
        if let Some(panic) = first_panic {
            resume_unwind(panic);
        }
        cleanup_released && active_released
    }

    fn begin_departing_extension_owners(
        &mut self,
        departing: &[ExtensionId],
        child_sessions: &mut Vec<ExtensionChildSessionCloseClaim>,
    ) -> Result<(), Box<(ExtensionRestartReason, ExtensionError)>> {
        if child_sessions.is_empty() {
            let claimed = self.claim_extension_child_sessions_for_extensions(
                departing,
                ExtensionChildSessionCloseAdmission::Fresh,
            );
            match claimed {
                Ok(claimed) => *child_sessions = claimed,
                Err(_) => {
                    let reason = ExtensionRestartReason::ChildSessionTeardownIncomplete {
                        extensions: departing.to_vec(),
                    };
                    return Err(Box::new((
                        reason.clone(),
                        ExtensionError::RestartRequired { reason },
                    )));
                }
            }
        }
        for extension in departing.iter().copied() {
            let owner_result = { self.runtime().extensions.borrow().owner(extension) };
            let owner = match owner_result {
                Ok(owner) => owner,
                Err(_) => {
                    let reason = ExtensionRestartReason::OwnerMappingMissing { extension };
                    return Err(Box::new((
                        reason.clone(),
                        ExtensionError::RestartRequired { reason },
                    )));
                }
            };
            if let Err(error) = self.begin_owner_close_internal(owner) {
                let reason = ExtensionRestartReason::OwnerTeardown {
                    extension,
                    error: error.clone(),
                };
                return Err(Box::new((
                    reason.clone(),
                    ExtensionError::RestartRequired { reason },
                )));
            }
        }
        Ok(())
    }

    fn begin_final_exit_departing_extension_owners(
        &mut self,
        departing: &[ExtensionId],
        child_sessions: &mut Vec<ExtensionChildSessionCloseClaim>,
    ) -> Result<(), Box<(ExtensionRestartReason, ExtensionError)>> {
        if child_sessions.is_empty() {
            let claimed = self.claim_extension_child_sessions_for_extensions(
                departing,
                ExtensionChildSessionCloseAdmission::FinalExitRecovery,
            );
            match claimed {
                Ok(claimed) => *child_sessions = claimed,
                Err(_) => {
                    let reason = ExtensionRestartReason::ChildSessionTeardownIncomplete {
                        extensions: departing.to_vec(),
                    };
                    return Err(Box::new((
                        reason.clone(),
                        ExtensionError::RestartRequired { reason },
                    )));
                }
            }
        }
        for extension in departing.iter().copied() {
            let owner_result = { self.runtime().extensions.borrow().owner(extension) };
            let owner = match owner_result {
                Ok(owner) => owner,
                Err(_) => {
                    let reason = ExtensionRestartReason::OwnerMappingMissing { extension };
                    return Err(Box::new((
                        reason.clone(),
                        ExtensionError::RestartRequired { reason },
                    )));
                }
            };
            if let Err(error) = self.begin_final_exit_owner_close_internal(owner) {
                let reason = ExtensionRestartReason::OwnerTeardown {
                    extension,
                    error: error.clone(),
                };
                return Err(Box::new((
                    reason.clone(),
                    ExtensionError::RestartRequired { reason },
                )));
            }
        }
        Ok(())
    }

    fn begin_extension_transaction(
        &mut self,
        prepared: PreparedExtensionTransaction,
    ) -> Result<ExtensionTransaction, (ExtensionError, Vec<Extension>)> {
        self.begin_extension_transaction_with_admission(
            prepared,
            ExtensionTransactionAdmission::Ordinary,
        )
    }

    fn begin_extension_transaction_with_admission(
        &mut self,
        mut prepared: PreparedExtensionTransaction,
        admission: ExtensionTransactionAdmission,
    ) -> Result<ExtensionTransaction, (ExtensionError, Vec<Extension>)> {
        if let Some(owner) = self.pending_extension_scope_close_owner() {
            return Err((
                ExtensionError::SafePointBusy { owner },
                prepared.staged.into_extensions(),
            ));
        }
        // Reserve and validate every incoming owner while the old graph is still fully live. Once
        // destructive close begins, activation contains no fallible owner allocation or lookup.
        let mut opening_owners = Vec::new();
        let mut opening_origins = BTreeMap::new();
        let reserve = catch_unwind(AssertUnwindSafe(|| {
            for extension in prepared.opening.iter().copied() {
                let owner = self
                    .create_owner_internal(OwnerKind::Extension, Some(self.owner()))
                    .map_err(ExtensionError::Owner)?;
                opening_owners.push((extension, owner));
                let origin = self.owner_origin(owner).map_err(ExtensionError::Owner)?;
                self.validate_unbound_opening_extension_origin(origin)
                    .map_err(ExtensionError::Owner)?;
                let Some(owner_slot) = prepared.owners.get_mut(&extension) else {
                    return Err(ExtensionError::Owner(OwnerError::Stale { owner }));
                };
                *owner_slot = Some(owner);
                opening_origins.insert(extension, origin);
            }
            Ok::<(), ExtensionError>(())
        }));
        match reserve {
            Ok(Ok(())) => {}
            Ok(Err(error)) => {
                return Err(self.preclose_extension_failure_with_opening(
                    &opening_owners,
                    error,
                    prepared.staged,
                ));
            }
            Err(panic) => {
                self.runtime()
                    .request_restart(ExtensionRestartReason::CommitPanic);
                let cleanup = catch_unwind(AssertUnwindSafe(|| {
                    self.cleanup_opening_owners(&opening_owners)
                }));
                if let Err(cleanup_panic) = cleanup {
                    std::mem::forget(cleanup_panic);
                }
                resume_unwind(panic);
            }
        }

        for extension in prepared.staged.iter() {
            let id = extension.manifest.id();
            if !opening_origins.contains_key(&id) {
                let error = ExtensionError::Owner(OwnerError::Stale {
                    owner: self.owner(),
                });
                return Err(self.preclose_extension_failure_with_opening(
                    &opening_owners,
                    error,
                    prepared.staged,
                ));
            }
        }
        let resource_admission = catch_unwind(AssertUnwindSafe(|| {
            self.admit_staged_resource_values(&mut prepared, &opening_origins)
        }));
        if let Err(panic) = resource_admission {
            self.runtime()
                .request_restart(ExtensionRestartReason::CommitPanic);
            let cleanup = catch_unwind(AssertUnwindSafe(|| {
                Self::release_staged_resource_admissions(&mut prepared.staged);
                self.cleanup_opening_owners(&opening_owners)
            }));
            if let Err(cleanup_panic) = cleanup {
                std::mem::forget(cleanup_panic);
            }
            resume_unwind(panic);
        }
        let opening_owner_ids = opening_owners.iter().map(|(_, owner)| *owner).collect();
        let close_guard = match admission {
            ExtensionTransactionAdmission::Ordinary => {
                self.begin_extension_close_guard(opening_owner_ids)
            }
            ExtensionTransactionAdmission::FinalExit => {
                self.begin_final_exit_extension_close_guard(opening_owner_ids)
            }
        };
        let mut close_guard = match close_guard {
            Ok(guard) => guard,
            Err(error) => {
                return Err(self.preclose_extension_failure_with_opening(
                    &opening_owners,
                    ExtensionError::RuntimeUnavailable(error),
                    prepared.staged,
                ));
            }
        };

        let resource_migration = if let Some(migration) = prepared.resource_migration.take() {
            let captured = catch_unwind(AssertUnwindSafe(|| {
                self.capture_resource_migration(&prepared, &opening_origins, migration)
            }));
            match captured {
                Ok(Ok(migration)) => Some(migration),
                Ok(Err(ResourceMigrationCaptureFailure::Rejected(error))) => {
                    return Err(self.abort_preclose_extension_transaction(
                        &opening_owners,
                        close_guard,
                        error,
                        prepared.staged,
                    ));
                }
                Ok(Err(ResourceMigrationCaptureFailure::Restart(reason))) => {
                    return Err(self.restart_preclose_extension_transaction(
                        &opening_owners,
                        close_guard,
                        reason.clone(),
                        ExtensionError::RestartRequired { reason },
                        prepared.staged,
                    ));
                }
                Err(panic) => {
                    self.runtime()
                        .request_restart(ExtensionRestartReason::CommitPanic);
                    let cleanup = catch_unwind(AssertUnwindSafe(|| {
                        Self::release_staged_resource_admissions(&mut prepared.staged);
                        self.cleanup_opening_owners(&opening_owners);
                        close_guard.finish();
                    }));
                    if let Err(cleanup_panic) = cleanup {
                        std::mem::forget(cleanup_panic);
                    }
                    resume_unwind(panic);
                }
            }
        } else {
            None
        };
        let mut departing_child_sessions = Vec::new();
        let window_ui_epoch = match prepared.window_ui_retirement.take() {
            Some(plan) => ExtensionWindowUiEpochState::RetirementRequestAvailable(plan),
            None => {
                let departing = match admission {
                    ExtensionTransactionAdmission::Ordinary => self
                        .begin_departing_extension_owners(
                            &prepared.departing,
                            &mut departing_child_sessions,
                        ),
                    ExtensionTransactionAdmission::FinalExit => self
                        .begin_final_exit_departing_extension_owners(
                            &prepared.departing,
                            &mut departing_child_sessions,
                        ),
                };
                if let Err(error) = departing {
                    let (reason, error) = *error;
                    return Err(self.extension_restart_failure_with_opening(
                        &opening_owners,
                        reason,
                        error,
                        prepared.staged,
                    ));
                }
                ExtensionWindowUiEpochState::NotRequired
            }
        };

        let abandonment_reason = match &window_ui_epoch {
            ExtensionWindowUiEpochState::RetirementRequestAvailable(plan) => {
                let mut departing = prepared.departing.clone();
                departing.sort_unstable();
                departing.dedup();
                ExtensionRestartReason::WindowUiRetirementIncomplete {
                    departing,
                    product_count: plan.product_count(),
                }
            }
            _ => resource_migration.as_ref().map_or_else(
                || ExtensionRestartReason::TransactionDeadlineExceeded {
                    departing: prepared.departing.clone(),
                },
                |migration| {
                    self.resource_migration_restart_reason(
                        migration.extension,
                        None,
                        ExtensionMigrationFailurePhase::Abandoned,
                    )
                },
            ),
        };
        close_guard.set_abandonment_reason(abandonment_reason);

        let state = RuntimeExtensionTransaction {
            admission,
            prepared: Some(prepared),
            opening_owners,
            opening_origins,
            departing_child_sessions,
            resource_migration,
            window_ui_epoch,
            pending_commit: None,
            close_guard: Some(close_guard),
        };
        let transaction = self
            .runtime()
            .extension_transactions
            .borrow_mut()
            .insert(self.owner(), state);
        Ok(transaction)
    }

    #[cfg(test)]
    pub(crate) fn set_extension_transaction_timeout_for_test(&mut self, timeout: Duration) {
        self.runtime()
            .extension_transactions
            .borrow_mut()
            .set_timeout(timeout);
    }

    #[cfg(test)]
    pub(crate) fn expire_extension_transaction_now_for_test(
        &mut self,
        transaction: &ExtensionTransaction,
    ) {
        assert_eq!(
            transaction.id.runtime_owner,
            self.owner(),
            "a forced Extension transaction deadline belongs to its originating Application"
        );
        self.runtime()
            .extension_transactions
            .borrow_mut()
            .expire_now(transaction);
    }

    #[cfg(test)]
    pub(crate) fn set_extension_activation_timeout_for_test(&mut self, timeout: Duration) {
        self.runtime()
            .extensions
            .borrow_mut()
            .set_activation_timeout(timeout);
    }

    fn poll_extension_transaction_inner(
        &mut self,
        transaction: &mut RuntimeExtensionTransaction,
    ) -> Poll<Result<ExtensionCommit, (ExtensionError, Vec<Extension>)>> {
        if transaction.pending_commit.is_some() {
            if transaction.window_ui_epoch.waits_for_reconstruction_proof() {
                return Poll::Pending;
            }
            let current = std::mem::replace(
                &mut transaction.window_ui_epoch,
                ExtensionWindowUiEpochState::Complete,
            );
            match current {
                ExtensionWindowUiEpochState::FinalizationAccepted(mut finalization) => {
                    if let Err(reason) = finalization.prepare_commit(self.runtime()) {
                        transaction.window_ui_epoch =
                            ExtensionWindowUiEpochState::FinalizationAccepted(finalization);
                        self.runtime().request_restart(reason);
                        let reason = self.restart_reason().expect(
                            "failed Window UI finalization must publish a terminal restart",
                        );
                        return Poll::Ready(Err(self
                            .fail_extension_transaction_for_existing_restart(
                                transaction,
                                reason,
                            )));
                    }
                    let pending_commit = transaction
                        .pending_commit
                        .take()
                        .expect("a reconstructed Extension transaction retains its pending commit");
                    let activations = {
                        let mut ledger = self.runtime().extensions.borrow_mut();
                        let snapshot = Arc::clone(&ledger.live.snapshot);
                        ledger.begin_opening_sessions(
                            &snapshot,
                            &transaction.opening_origins,
                            pending_commit.revision,
                        )
                    };
                    let commit = self.finish_pending_extension_commit(pending_commit, activations);
                    match commit {
                        Ok(commit) => {
                            finalization.guard.complete_success();
                            transaction
                                .close_guard
                                .take()
                                .expect("an active Extension transaction retains its close guard")
                                .finish();
                            return Poll::Ready(Ok(commit));
                        }
                        Err(error) => {
                            transaction
                                .close_guard
                                .take()
                                .expect("an active Extension transaction retains its close guard")
                                .finish();
                            return Poll::Ready(Err(error));
                        }
                    }
                }
                #[cfg(test)]
                ExtensionWindowUiEpochState::ReconstructionProofAcceptedForTest(_) => {
                    let pending_commit = transaction
                        .pending_commit
                        .take()
                        .expect("a reconstructed Extension transaction retains its pending commit");
                    let activations = {
                        let mut ledger = self.runtime().extensions.borrow_mut();
                        let snapshot = Arc::clone(&ledger.live.snapshot);
                        ledger.begin_opening_sessions(
                            &snapshot,
                            &transaction.opening_origins,
                            pending_commit.revision,
                        )
                    };
                    let commit = self.finish_pending_extension_commit(pending_commit, activations);
                    transaction
                        .close_guard
                        .take()
                        .expect("an active Extension transaction retains its close guard")
                        .finish();
                    return Poll::Ready(commit);
                }
                other => {
                    transaction.window_ui_epoch = other;
                    panic!(
                        "a graph-committed Extension transaction must await or accept reconstruction"
                    );
                }
            }
        }

        let departing = transaction
            .prepared
            .as_ref()
            .expect("an active Extension transaction retains its preparation")
            .departing
            .clone();
        if transaction.window_ui_epoch.waits_for_retirement_proof() {
            return Poll::Pending;
        }
        if matches!(
            transaction.window_ui_epoch,
            ExtensionWindowUiEpochState::RetirementProofAccepted(_)
        ) {
            if let Err(error) = self.begin_departing_extension_owners(
                &departing,
                &mut transaction.departing_child_sessions,
            ) {
                let (reason, error) = *error;
                return Poll::Ready(Err(self.fail_extension_transaction(
                    transaction,
                    reason,
                    error,
                )));
            }
            let current = std::mem::replace(
                &mut transaction.window_ui_epoch,
                ExtensionWindowUiEpochState::Complete,
            );
            let ExtensionWindowUiEpochState::RetirementProofAccepted(expectation) = current else {
                unreachable!("the checked retirement proof state must remain stable")
            };
            transaction.window_ui_epoch = ExtensionWindowUiEpochState::ClosingAfterRetirement(
                expectation.into_reconstruction(),
            );
        }
        let mut departing_quiescence = BTreeMap::new();
        for extension in departing.iter().copied() {
            let owner_result = { self.runtime().extensions.borrow().owner(extension) };
            let owner = match owner_result {
                Ok(owner) => owner,
                Err(_) => {
                    let reason = ExtensionRestartReason::OwnerMappingMissing { extension };
                    return Poll::Ready(Err(self.fail_extension_transaction(
                        transaction,
                        reason.clone(),
                        ExtensionError::RestartRequired { reason },
                    )));
                }
            };
            match self.poll_owner_quiescence_internal(owner) {
                Ok(proof) => {
                    departing_quiescence.insert(extension, proof);
                }
                Err(OwnerError::QuiescencePending { .. }) => return Poll::Pending,
                Err(error) => {
                    let reason = ExtensionRestartReason::OwnerTeardown {
                        extension,
                        error: error.clone(),
                    };
                    return Poll::Ready(Err(self.fail_extension_transaction(
                        transaction,
                        reason.clone(),
                        ExtensionError::RestartRequired { reason },
                    )));
                }
            }
        }

        // Closing entry gates is reversible until teardown begins. Preflight the entire departing
        // set first so a later dependent cannot fail after an earlier owner has already dropped.
        for extension in departing.iter().copied() {
            let owner_result = { self.runtime().extensions.borrow().owner(extension) };
            let owner = match owner_result {
                Ok(owner) => owner,
                Err(_) => {
                    let reason = ExtensionRestartReason::OwnerMappingMissing { extension };
                    return Poll::Ready(Err(self.fail_extension_transaction(
                        transaction,
                        reason.clone(),
                        ExtensionError::RestartRequired { reason },
                    )));
                }
            };
            if let Err(error) = self.preflight_owner_close(owner) {
                let reason = if matches!(error, OwnerError::ActiveCarriers { .. }) {
                    ExtensionRestartReason::ActiveCarrier { extension }
                } else {
                    ExtensionRestartReason::OwnerTeardown {
                        extension,
                        error: error.clone(),
                    }
                };
                return Poll::Ready(Err(self.fail_extension_transaction(
                    transaction,
                    reason.clone(),
                    ExtensionError::RestartRequired { reason },
                )));
            }
        }

        for extension in departing.iter().copied() {
            let owner_result = { self.runtime().extensions.borrow().owner(extension) };
            let owner = match owner_result {
                Ok(owner) => owner,
                Err(_) => {
                    let reason = ExtensionRestartReason::OwnerMappingMissing { extension };
                    return Poll::Ready(Err(self.fail_extension_transaction(
                        transaction,
                        reason.clone(),
                        ExtensionError::RestartRequired { reason },
                    )));
                }
            };
            let proof = departing_quiescence
                .remove(&extension)
                .expect("every departing Extension must have a quiescence proof");
            match catch_unwind(AssertUnwindSafe(|| {
                self.finish_owner_close_internal(owner, proof)
            })) {
                Ok(Ok(())) => {}
                Ok(Err(error)) => {
                    let reason = if matches!(error, OwnerError::ActiveCarriers { .. }) {
                        ExtensionRestartReason::ActiveCarrier { extension }
                    } else {
                        ExtensionRestartReason::OwnerTeardown {
                            extension,
                            error: error.clone(),
                        }
                    };
                    return Poll::Ready(Err(self.fail_extension_transaction(
                        transaction,
                        reason.clone(),
                        ExtensionError::RestartRequired { reason },
                    )));
                }
                Err(panic) => {
                    // The poisoned owner and retained census blocker make restart mandatory. The
                    // panic payload may itself own old drop glue, so do not run its destructor.
                    std::mem::forget(panic);
                    let reason = ExtensionRestartReason::TeardownPanic { extension };
                    return Poll::Ready(Err(self.fail_extension_transaction(
                        transaction,
                        reason.clone(),
                        ExtensionError::RestartRequired { reason },
                    )));
                }
            }
            let mut child_index = 0;
            while child_index < transaction.departing_child_sessions.len() {
                if transaction.departing_child_sessions[child_index].extension() != extension {
                    child_index += 1;
                    continue;
                }
                let claim = transaction.departing_child_sessions.remove(child_index);
                if self.finish_extension_child_session_close(claim).is_err() {
                    let reason = ExtensionRestartReason::ChildSessionTeardownIncomplete {
                        extensions: vec![extension],
                    };
                    return Poll::Ready(Err(self.fail_extension_transaction(
                        transaction,
                        reason.clone(),
                        ExtensionError::RestartRequired { reason },
                    )));
                }
            }
        }

        if !transaction.departing_child_sessions.is_empty() {
            let reason = ExtensionRestartReason::ChildSessionTeardownIncomplete {
                extensions: departing.clone(),
            };
            return Poll::Ready(Err(self.fail_extension_transaction(
                transaction,
                reason.clone(),
                ExtensionError::RestartRequired { reason },
            )));
        }
        let child_index_valid = {
            let prepared = transaction
                .prepared
                .as_ref()
                .expect("an active Extension transaction retains its preparation");
            self.runtime()
                .extensions
                .borrow()
                .child_sessions_match_owner_index(&prepared.owners)
        };
        if !child_index_valid {
            let reason = ExtensionRestartReason::ChildSessionTeardownIncomplete {
                extensions: departing.clone(),
            };
            return Poll::Ready(Err(self.fail_extension_transaction(
                transaction,
                reason.clone(),
                ExtensionError::RestartRequired { reason },
            )));
        }

        if let Some(migration) = transaction.resource_migration.take() {
            let decoded = {
                let prepared = transaction
                    .prepared
                    .as_mut()
                    .expect("an active Extension transaction retains its preparation");
                self.decode_resource_migration(prepared, &transaction.opening_origins, migration)
            };
            if let Err(failure) = decoded {
                let ResourceMigrationDecodeFailure { reason, error } = *failure;
                return Poll::Ready(Err(self.fail_postclose_extension_transaction(
                    transaction,
                    reason,
                    error,
                )));
            }
        }

        let mut prepared = transaction
            .prepared
            .take()
            .expect("an active Extension transaction retains its preparation");
        // Reap may release capabilities belonging to retained Extensions. Capture the surviving
        // bindings only after every quiescence poll and departing teardown has completed.
        let retained_activations = self
            .runtime()
            .extensions
            .borrow()
            .retained_activations(&prepared.owners);
        let changed_resources = prepared
            .staged
            .iter()
            .flat_map(|extension| extension.contributions.iter())
            .filter_map(|contribution| match contribution {
                StagedContribution::Resource(resource) => Some(resource.descriptor.id),
                _ => None,
            })
            .collect::<HashSet<_>>();
        let staged = std::mem::take(&mut prepared.staged).into_extensions();
        let mut managed_activations = BTreeMap::new();
        for mut extension in staged {
            let id = extension.manifest.id();
            let origin = transaction
                .opening_origins
                .get(&id)
                .copied()
                .expect("staged Extension owner mapping was prevalidated before close");
            if let Some(carrier) = extension.take_admitted_managed_activation() {
                debug_assert_eq!(carrier.origin(), origin);
                let replaced = managed_activations.insert(id, carrier);
                debug_assert!(replaced.is_none());
            }
            for contribution in extension.contributions {
                if let StagedContribution::Resource(resource) = contribution {
                    let scope = prepared
                        .resource_scopes
                        .remove(&ExtensionContributionIdentity::new(id, resource.local_key))
                        .expect("validated staged Resources have one materialized scope");
                    self.install_extension_resource(scope, id, origin, resource);
                }
            }
        }
        self.runtime()
            .invalidate_resource_dependencies_for_resources(changed_resources);

        {
            let mut ledger = self.runtime().extensions.borrow_mut();
            ledger.commit_owner_index(&prepared.owners);
            ledger.live = LiveExtensionState {
                snapshot: prepared.snapshot,
                owners: prepared.owners,
                activated_capabilities: retained_activations,
            };
            ledger.revision = prepared.revision;
        }
        self.runtime().invalidate_extension_point_dependencies();
        let pending_commit = PendingExtensionCommit {
            revision: prepared.revision,
            installed: prepared.installed,
            replaced: prepared.replaced,
            removed: prepared.removed,
            activation_order: prepared.opening,
            managed_activations,
        };
        if matches!(
            transaction.window_ui_epoch,
            ExtensionWindowUiEpochState::ClosingAfterRetirement(_)
        ) {
            let current = std::mem::replace(
                &mut transaction.window_ui_epoch,
                ExtensionWindowUiEpochState::Complete,
            );
            let ExtensionWindowUiEpochState::ClosingAfterRetirement(plan) = current else {
                unreachable!("the checked reconstruction plan must remain stable")
            };
            let abandonment_reason = plan.restart_reason();
            transaction.window_ui_epoch =
                ExtensionWindowUiEpochState::ReconstructionRequestAvailable(plan);
            transaction.pending_commit = Some(pending_commit);
            transaction
                .close_guard
                .as_mut()
                .expect("an active Extension transaction retains its close guard")
                .set_abandonment_reason(abandonment_reason);
            return Poll::Pending;
        }
        let activations = {
            let mut ledger = self.runtime().extensions.borrow_mut();
            let snapshot = Arc::clone(&ledger.live.snapshot);
            ledger.begin_opening_sessions(
                &snapshot,
                &transaction.opening_origins,
                pending_commit.revision,
            )
        };
        let commit = self.finish_pending_extension_commit(pending_commit, activations);
        transaction
            .close_guard
            .take()
            .expect("an active Extension transaction retains its close guard")
            .finish();
        Poll::Ready(commit)
    }

    fn finish_pending_extension_commit(
        &mut self,
        pending: PendingExtensionCommit,
        mut activations: BTreeMap<ExtensionId, super::ExtensionActivation>,
    ) -> Result<ExtensionCommit, (ExtensionError, Vec<Extension>)> {
        let mut pending = Some(pending);
        let result = catch_unwind(AssertUnwindSafe(|| {
            let activation_order = std::mem::take(
                &mut pending
                    .as_mut()
                    .expect("a pending Extension commit remains owned by its activation boundary")
                    .activation_order,
            );
            for extension in activation_order {
                let carrier = pending
                    .as_mut()
                    .expect("a pending Extension commit remains owned by its activation boundary")
                    .managed_activations
                    .remove(&extension);
                let Some(carrier) = carrier else {
                    continue;
                };
                let Some(activation) = activations.remove(&extension) else {
                    let replaced = pending
                        .as_mut()
                        .expect(
                            "a pending Extension commit remains owned by its activation boundary",
                        )
                        .managed_activations
                        .insert(extension, carrier);
                    debug_assert!(replaced.is_none());
                    self.runtime()
                        .request_restart(ExtensionRestartReason::CommitPanic);
                    let programs = std::mem::take(
                        &mut pending
                            .as_mut()
                            .expect(
                                "a pending Extension commit remains owned by its activation boundary",
                            )
                            .managed_activations,
                    );
                    self.discard_managed_activation_programs(programs);
                    let error = self.current_restart_error(ExtensionError::RestartRequired {
                        reason: ExtensionRestartReason::CommitPanic,
                    });
                    return Err((error, Vec::new()));
                };
                if let Err(error) = self.run_managed_activation_program(activation, carrier) {
                    let programs = std::mem::take(
                        &mut pending
                            .as_mut()
                            .expect(
                                "a pending Extension commit remains owned by its activation boundary",
                            )
                            .managed_activations,
                    );
                    self.discard_managed_activation_programs(programs);
                    return Err((error, Vec::new()));
                }
            }
            if !pending
                .as_ref()
                .expect("a pending Extension commit remains owned by its activation boundary")
                .managed_activations
                .is_empty()
            {
                self.runtime()
                    .request_restart(ExtensionRestartReason::CommitPanic);
                let programs = std::mem::take(
                    &mut pending
                        .as_mut()
                        .expect(
                            "a pending Extension commit remains owned by its activation boundary",
                        )
                        .managed_activations,
                );
                self.discard_managed_activation_programs(programs);
                let error = self.current_restart_error(ExtensionError::RestartRequired {
                    reason: ExtensionRestartReason::CommitPanic,
                });
                return Err((error, Vec::new()));
            }
            Ok(pending
                .take()
                .expect("a completed managed activation owns its exact pending commit")
                .finish(activations))
        }));
        match result {
            Ok(result) => result,
            Err(panic) => {
                if self.restart_reason().is_none() {
                    self.runtime()
                        .request_restart(ExtensionRestartReason::CommitPanic);
                }
                if let Some(pending) = pending.as_mut() {
                    let programs = std::mem::take(&mut pending.managed_activations);
                    self.discard_managed_activation_programs(programs);
                }
                resume_unwind(panic)
            }
        }
    }

    fn run_managed_activation_program(
        &mut self,
        activation: super::ExtensionActivation,
        carrier: TransferableCodeCarrier<ManagedActivationProgram>,
    ) -> Result<(), ExtensionError> {
        let extension = activation.extension();
        let revision = activation.revision();
        let expected_origin = activation.origin();
        assert_eq!(
            carrier.origin(),
            expected_origin,
            "a managed activation carrier belongs to the exact opening owner generation"
        );
        let (origin, carrier_id, mut program) = carrier.into_registered_parts(self.runtime());
        debug_assert_eq!(origin, expected_origin);
        debug_assert_eq!(program.extension(), extension);

        let result = catch_unwind(AssertUnwindSafe(|| {
            self.activate_extension_during_commit(activation, |cx| {
                program.run(extension, revision, origin, cx)
            })
        }));
        if result.is_err() {
            // A panic before the inner activation boundary is still earlier than every program
            // cleanup fault. Reserve it before destroying any remaining author recipes.
            self.runtime()
                .request_restart(ExtensionRestartReason::ActivationPanic { extension });
        }
        let cleanup = catch_unwind(AssertUnwindSafe(|| {
            self.runtime().drop_carrier_value(
                origin,
                carrier_id,
                program,
                OwnerReapPolicy::Deferred,
            )
        }));

        match result {
            Err(primary) => {
                match cleanup {
                    Ok(CarrierTeardownOutcome::ValueDropPanicked(secondary))
                    | Ok(CarrierTeardownOutcome::OwnerReapPanicked(secondary)) => {
                        let _ = dispose_panic_payload(secondary);
                    }
                    Ok(
                        CarrierTeardownOutcome::Released | CarrierTeardownOutcome::AccountingFault,
                    ) => {}
                    Err(secondary) => {
                        let _ = dispose_panic_payload(secondary);
                    }
                }
                resume_unwind(primary)
            }
            Ok(activation_result) => match activation_result {
                Ok(()) => {
                    match cleanup {
                        Ok(CarrierTeardownOutcome::Released) => {}
                        Ok(CarrierTeardownOutcome::AccountingFault) => {
                            self.runtime()
                                .request_restart(ExtensionRestartReason::CommitPanic);
                        }
                        Ok(CarrierTeardownOutcome::ValueDropPanicked(panic))
                        | Ok(CarrierTeardownOutcome::OwnerReapPanicked(panic))
                        | Err(panic) => {
                            self.runtime().request_restart(
                                ExtensionRestartReason::ActivationPanic { extension },
                            );
                            resume_unwind(panic)
                        }
                    }
                    if self.restart_reason().is_none() {
                        Ok(())
                    } else {
                        Err(self.current_restart_error(ExtensionError::RestartRequired {
                            reason: ExtensionRestartReason::ActivationFailed { extension },
                        }))
                    }
                }
                Err(error) => {
                    let scope_factory_failure = match error {
                        super::ExtensionActivationError::ScopeFactory {
                            local_key,
                            scope,
                            failure,
                        } => Some(ExtensionError::ScopeFactoryActivationFailed {
                            extension,
                            local_key,
                            scope,
                            failure,
                        }),
                        _ => None,
                    };
                    self.runtime()
                        .request_restart(ExtensionRestartReason::ActivationFailed { extension });
                    match cleanup {
                        Ok(CarrierTeardownOutcome::Released) => {}
                        Ok(CarrierTeardownOutcome::AccountingFault) => {
                            self.runtime()
                                .request_restart(ExtensionRestartReason::CommitPanic);
                        }
                        Ok(CarrierTeardownOutcome::ValueDropPanicked(panic))
                        | Ok(CarrierTeardownOutcome::OwnerReapPanicked(panic))
                        | Err(panic) => {
                            self.runtime().request_restart(
                                ExtensionRestartReason::ActivationPanic { extension },
                            );
                            let _ = dispose_panic_payload(panic);
                        }
                    }
                    Err(scope_factory_failure.unwrap_or_else(|| {
                        self.current_restart_error(ExtensionError::RestartRequired {
                            reason: ExtensionRestartReason::ActivationFailed { extension },
                        })
                    }))
                }
            },
        }
    }

    fn discard_managed_activation_programs(
        &self,
        programs: BTreeMap<ExtensionId, TransferableCodeCarrier<ManagedActivationProgram>>,
    ) {
        let reap_deferral = self.runtime().defer_owner_reaping();
        for carrier in programs.into_values() {
            dispose_restart_only_carrier(carrier.finish(OwnerReapPolicy::Deferred));
        }
        drop(reap_deferral);
    }

    fn decode_resource_migration(
        &mut self,
        prepared: &mut PreparedExtensionTransaction,
        opening_origins: &BTreeMap<ExtensionId, CodeOrigin>,
        mut migration: SealedResourceMigration,
    ) -> Result<(), Box<ResourceMigrationDecodeFailure>> {
        let origin = opening_origins
            .get(&migration.extension)
            .copied()
            .expect("a sealed migration has one opening Extension origin");
        for route in &migration.routes {
            let resource_id = route.source.target.resource;
            let input = migration
                .batch
                .consume(migration.binding, route.source.target)
                .map_err(|_| {
                    let reason = self.resource_migration_restart_reason(
                        migration.extension,
                        Some(resource_id),
                        ExtensionMigrationFailurePhase::BatchInvariant,
                    );
                    ResourceMigrationDecodeFailure::restart(reason)
                })?;
            let scope = prepared
                .resource_scopes
                .get(&ExtensionContributionIdentity::new(
                    migration.extension,
                    route.target_local_key,
                ))
                .copied();
            let resource = prepared
                .staged
                .iter_mut()
                .find(|extension| extension.manifest.id() == migration.extension)
                .and_then(|extension| {
                    extension
                        .contributions
                        .iter_mut()
                        .find_map(|contribution| match contribution {
                            StagedContribution::Resource(resource)
                                if resource.local_key == route.target_local_key =>
                            {
                                Some(resource)
                            }
                            _ => None,
                        })
                });
            let Some(resource) = resource else {
                let reason = self.resource_migration_restart_reason(
                    migration.extension,
                    Some(resource_id),
                    ExtensionMigrationFailurePhase::BatchInvariant,
                );
                return Err(ResourceMigrationDecodeFailure::restart(reason));
            };
            if scope != Some(route.source.target.scope)
                || resource.descriptor.id != resource_id
                || resource.type_id != route.target_type
                || resource.descriptor.provider
                    != ResourceProviderAuthority::Extension(migration.extension)
                || input.binding().provider
                    != ResourceProviderAuthority::Extension(migration.extension)
            {
                let reason = self.resource_migration_restart_reason(
                    migration.extension,
                    Some(resource_id),
                    ExtensionMigrationFailurePhase::BatchInvariant,
                );
                return Err(ResourceMigrationDecodeFailure::restart(reason));
            }
            let Some(codec) = resource.admitted_migration_codec(origin) else {
                let reason = self.resource_migration_restart_reason(
                    migration.extension,
                    Some(resource_id),
                    ExtensionMigrationFailurePhase::DecodeFailed,
                );
                return Err(ResourceMigrationDecodeFailure::restart(reason));
            };
            let runtime = self.runtime();
            let active = runtime.register_static_code(
                origin,
                CodeCarrierKind::ActiveExecution,
                "Extension Resource migration decode",
            );
            let accounting_reason = self.resource_migration_restart_reason(
                migration.extension,
                Some(resource_id),
                ExtensionMigrationFailurePhase::AccountingFault,
            );
            let reap_deferral = runtime.defer_owner_reaping();
            let decoded = catch_unwind(AssertUnwindSafe(|| codec.decode(input)));
            match decoded {
                Ok(Ok(decoded)) => {
                    if decoded.as_ref().type_id() != route.target_type {
                        let reason = self.resource_migration_restart_reason(
                            migration.extension,
                            Some(resource_id),
                            ExtensionMigrationFailurePhase::DecodeFailed,
                        );
                        runtime.request_restart(reason.clone());
                        let dropped = catch_unwind(AssertUnwindSafe(|| drop(decoded)));
                        drop(reap_deferral);
                        match dropped {
                            Ok(()) => {
                                self.finish_resource_migration_execution(
                                    active,
                                    true,
                                    accounting_reason,
                                    None,
                                );
                            }
                            Err(panic) => {
                                self.finish_resource_migration_execution(
                                    active,
                                    false,
                                    accounting_reason,
                                    Some(panic),
                                );
                                unreachable!("a decoded Resource drop panic must resume")
                            }
                        }
                        return Err(ResourceMigrationDecodeFailure::restart(reason));
                    }
                    let replaced = catch_unwind(AssertUnwindSafe(|| {
                        resource.replace_admitted_value(origin, decoded)
                    }));
                    let old = match replaced {
                        Ok(old) => old,
                        Err(panic) => {
                            let reason = self.resource_migration_restart_reason(
                                migration.extension,
                                Some(resource_id),
                                ExtensionMigrationFailurePhase::DecodeFailed,
                            );
                            runtime.request_restart(reason);
                            drop(reap_deferral);
                            self.finish_resource_migration_execution(
                                active,
                                false,
                                accounting_reason,
                                Some(panic),
                            );
                            unreachable!("a staged Resource replacement panic must resume")
                        }
                    };
                    let dropped = catch_unwind(AssertUnwindSafe(|| drop(old)));
                    match dropped {
                        Ok(()) => {
                            drop(reap_deferral);
                            let execution_released = self.finish_resource_migration_execution(
                                active,
                                true,
                                accounting_reason.clone(),
                                None,
                            );
                            if !execution_released || self.restart_reason().is_some() {
                                let error =
                                    self.current_restart_error(ExtensionError::RestartRequired {
                                        reason: accounting_reason.clone(),
                                    });
                                return Err(ResourceMigrationDecodeFailure::with_error(
                                    accounting_reason,
                                    error,
                                ));
                            }
                        }
                        Err(panic) => {
                            let reason = self.resource_migration_restart_reason(
                                migration.extension,
                                Some(resource_id),
                                ExtensionMigrationFailurePhase::StagedValueDropPanicked,
                            );
                            runtime.request_restart(reason);
                            drop(reap_deferral);
                            self.finish_resource_migration_execution(
                                active,
                                false,
                                accounting_reason,
                                Some(panic),
                            );
                            unreachable!("a staged Resource value drop panic must resume")
                        }
                    }
                }
                Ok(Err(error)) => {
                    let reason = self.resource_migration_error_restart_reason(
                        migration.extension,
                        resource_id,
                        ExtensionMigrationFailurePhase::DecodeFailed,
                        error.into_migration_error(resource_id),
                    );
                    runtime.request_restart(reason.clone());
                    drop(reap_deferral);
                    self.finish_resource_migration_execution(active, true, accounting_reason, None);
                    let error = self.current_restart_error(ExtensionError::RestartRequired {
                        reason: reason.clone(),
                    });
                    return Err(ResourceMigrationDecodeFailure::with_error(reason, error));
                }
                Err(panic) => {
                    let reason = self.resource_migration_restart_reason(
                        migration.extension,
                        Some(resource_id),
                        ExtensionMigrationFailurePhase::DecodePanicked,
                    );
                    runtime.request_restart(reason);
                    drop(reap_deferral);
                    self.finish_resource_migration_execution(
                        active,
                        false,
                        accounting_reason,
                        Some(panic),
                    );
                    unreachable!("a captured migration decoder panic must resume")
                }
            }
        }
        migration.batch.finish().map_err(|_| {
            let reason = self.resource_migration_restart_reason(
                migration.extension,
                None,
                ExtensionMigrationFailurePhase::BatchInvariant,
            );
            ResourceMigrationDecodeFailure::restart(reason)
        })
    }

    fn fail_postclose_extension_transaction(
        &mut self,
        transaction: &mut RuntimeExtensionTransaction,
        reason: ExtensionRestartReason,
        error: ExtensionError,
    ) -> (ExtensionError, Vec<Extension>) {
        self.runtime().request_restart(reason);
        let error = self.current_restart_error(error);
        let carriers = take_extension_transaction_carriers(transaction);
        let prepared = transaction
            .prepared
            .take()
            .expect("an active Extension transaction retains its preparation");
        drop(prepared.staged.into_extensions());
        discard_opening_resource_carriers(self.runtime(), carriers);
        self.cleanup_opening_owners(&transaction.opening_owners);
        transaction
            .close_guard
            .take()
            .expect("an active Extension transaction retains its close guard")
            .finish();
        (error, Vec::new())
    }

    fn fail_extension_transaction_for_existing_restart(
        &mut self,
        transaction: &mut RuntimeExtensionTransaction,
        reason: RuntimeRestartReason,
    ) -> (ExtensionError, Vec<Extension>) {
        let error =
            ExtensionError::RuntimeUnavailable(RuntimeEntryError::RestartPending { reason });
        let carriers = take_extension_transaction_carriers(transaction);
        if let Some(prepared) = transaction.prepared.take() {
            drop(prepared.staged.into_extensions());
            discard_opening_resource_carriers(self.runtime(), carriers);
            self.cleanup_opening_owners(&transaction.opening_owners);
        } else {
            debug_assert!(
                transaction.pending_commit.is_some(),
                "only a graph-committed reconstruction barrier may lack preparation"
            );
            discard_opening_resource_carriers(self.runtime(), carriers);
        }
        transaction
            .close_guard
            .take()
            .expect("an active Extension transaction retains its close guard")
            .finish();
        (error, Vec::new())
    }

    fn fail_extension_transaction(
        &mut self,
        transaction: &mut RuntimeExtensionTransaction,
        reason: ExtensionRestartReason,
        error: ExtensionError,
    ) -> (ExtensionError, Vec<Extension>) {
        self.runtime().request_restart(reason);
        let error = self.current_restart_error(error);
        let carriers = take_extension_transaction_carriers(transaction);
        let prepared = transaction
            .prepared
            .take()
            .expect("an active Extension transaction retains its preparation");
        drop(prepared.staged.into_extensions());
        discard_opening_resource_carriers(self.runtime(), carriers);
        self.cleanup_opening_owners(&transaction.opening_owners);
        transaction
            .close_guard
            .take()
            .expect("an active Extension transaction retains its close guard")
            .finish();
        (error, Vec::new())
    }

    fn install_extension_resource(
        &mut self,
        scope: ScopeId,
        extension: ExtensionId,
        origin: crate::owner::CodeOrigin,
        mut resource: StagedResource,
    ) {
        assert_eq!(
            resource.descriptor.provider,
            ResourceProviderAuthority::Extension(extension),
            "a validated staged Resource cannot change provider authority before installation"
        );
        let target = ResourceMigrationTarget::new(scope, resource.descriptor.id);
        let type_id = resource.type_id;
        let (carrier, value) = resource.take_registered_value(self.runtime(), origin);
        let migration_codec = resource.take_registered_migration_codec(origin);
        self.runtime().resources.borrow_mut().insert_erased(
            scope,
            resource.descriptor,
            type_id,
            origin,
            value,
            carrier,
        );
        if let Some(codec) = migration_codec {
            self.runtime()
                .resource_migration_codecs
                .borrow_mut()
                .insert(self.runtime(), target, origin, type_id, codec)
                .expect("a validated staged Resource migration codec must install once");
        }
    }

    fn admit_staged_resource_values(
        &mut self,
        prepared: &mut PreparedExtensionTransaction,
        opening_origins: &BTreeMap<ExtensionId, CodeOrigin>,
    ) {
        for extension in prepared.staged.iter_mut() {
            let provider = ResourceProviderAuthority::Extension(extension.manifest.id());
            let origin = opening_origins
                .get(&extension.manifest.id())
                .copied()
                .expect("staged Extension owner mappings are validated before admission");
            for contribution in &mut extension.contributions {
                let StagedContribution::Resource(resource) = contribution else {
                    continue;
                };
                assert_eq!(
                    resource.descriptor.provider, provider,
                    "staged Resource provider authority must be validated before value admission"
                );
                let lease = self.runtime().register_code_carrier(
                    origin,
                    CodeCarrierKind::TypedState,
                    resource.descriptor.diagnostic_name.to_string(),
                );
                let value = resource.take_unadmitted_value();
                resource.admit_value(TransferableCodeCarrier::new(lease, value));
                if let Some(codec) = resource.take_unadmitted_migration_codec() {
                    let lease = self.runtime().register_code_carrier(
                        origin,
                        CodeCarrierKind::CodeRegistry,
                        format!("{} migration codec", resource.descriptor.diagnostic_name),
                    );
                    resource.admit_migration_codec(TransferableCodeCarrier::new(lease, codec));
                }
            }
            if extension.has_unadmitted_managed_activation() {
                let lease = self.runtime().register_code_carrier(
                    origin,
                    CodeCarrierKind::CodeRegistry,
                    format!("{} managed activation", extension.manifest.name()),
                );
                let program = extension
                    .take_unadmitted_managed_activation()
                    .expect("the checked managed activation program remains staged");
                debug_assert_eq!(program.extension(), extension.manifest.id());
                extension.admit_managed_activation(TransferableCodeCarrier::new(lease, program));
            }
        }
    }

    fn release_staged_resource_admissions(staged: &mut [Extension]) -> bool {
        let mut released = true;
        for extension in staged {
            released &= extension.release_managed_activation_admission();
            for contribution in &mut extension.contributions {
                if let StagedContribution::Resource(resource) = contribution {
                    released &= resource.release_value_admission();
                    released &= resource.release_migration_codec_admission();
                }
            }
        }
        released
    }

    fn abort_preclose_extension_transaction(
        &mut self,
        opening: &[(ExtensionId, OwnerId)],
        close_guard: ExtensionCloseGuard,
        error: ExtensionError,
        mut staged: ExtensionBatchTransfer,
    ) -> (ExtensionError, Vec<Extension>) {
        let admissions_released = Self::release_staged_resource_admissions(&mut staged);
        let opening_released = self.cleanup_opening_owners(opening);
        if admissions_released && opening_released {
            close_guard.finish();
            return (error, staged.into_extensions());
        }
        let reason = ExtensionRestartReason::CommitPanic;
        self.runtime().request_restart(reason.clone());
        let error = self.current_restart_error(ExtensionError::RestartRequired { reason });
        close_guard.finish();
        (error, Vec::new())
    }

    fn restart_preclose_extension_transaction(
        &mut self,
        opening: &[(ExtensionId, OwnerId)],
        close_guard: ExtensionCloseGuard,
        reason: ExtensionRestartReason,
        error: ExtensionError,
        mut staged: ExtensionBatchTransfer,
    ) -> (ExtensionError, Vec<Extension>) {
        self.runtime().request_restart(reason);
        let error = self.current_restart_error(error);
        let carriers = take_opening_resource_carriers(&mut staged);
        drop(staged.into_extensions());
        discard_opening_resource_carriers(self.runtime(), carriers);
        self.cleanup_opening_owners(opening);
        close_guard.finish();
        (error, Vec::new())
    }

    fn extension_restart_failure_with_opening(
        &mut self,
        opening: &[(ExtensionId, crate::owner::OwnerId)],
        reason: ExtensionRestartReason,
        error: ExtensionError,
        mut staged: ExtensionBatchTransfer,
    ) -> (ExtensionError, Vec<Extension>) {
        self.runtime().request_restart(reason.clone());
        let error = self.current_restart_error(error);
        let carriers = take_opening_resource_carriers(&mut staged);
        drop(staged.into_extensions());
        discard_opening_resource_carriers(self.runtime(), carriers);
        self.cleanup_opening_owners(opening);
        (error, Vec::new())
    }

    fn preclose_extension_failure_with_opening(
        &mut self,
        opening: &[(ExtensionId, crate::owner::OwnerId)],
        error: ExtensionError,
        mut staged: ExtensionBatchTransfer,
    ) -> (ExtensionError, Vec<Extension>) {
        let admissions_released = Self::release_staged_resource_admissions(&mut staged);
        if admissions_released && self.cleanup_opening_owners(opening) {
            return (error, staged.into_extensions());
        }
        let reason = ExtensionRestartReason::CommitPanic;
        self.runtime().request_restart(reason.clone());
        let error = self.current_restart_error(ExtensionError::RestartRequired { reason });
        (error, Vec::new())
    }

    fn cleanup_opening_owners(&mut self, opening: &[(ExtensionId, crate::owner::OwnerId)]) -> bool {
        let mut clean = true;
        for (_, owner) in opening.iter().rev() {
            match self.owner_state(*owner) {
                Ok(crate::owner::OwnerState::Open) => {
                    if self.begin_owner_close_internal(*owner).is_err() {
                        clean = false;
                        continue;
                    }
                }
                Ok(crate::owner::OwnerState::Closing) => {}
                Ok(crate::owner::OwnerState::Poisoned) | Err(_) => {
                    clean = false;
                    continue;
                }
            }
            match catch_unwind(AssertUnwindSafe(|| {
                let proof = self.poll_owner_quiescence_internal(*owner)?;
                self.finish_owner_close_internal(*owner, proof)
            })) {
                Ok(Ok(())) => {}
                Ok(Err(_)) => clean = false,
                Err(panic) => {
                    std::mem::forget(panic);
                    clean = false;
                }
            }
        }
        clean
    }
}

fn validate_snapshot(
    app: &Application,
    snapshot: &mut ExtensionSnapshot,
    staged: &[Extension],
    departing_owners: &HashSet<crate::owner::OwnerId>,
) -> Result<BTreeMap<ExtensionContributionIdentity, ScopeId>, ExtensionError> {
    for (id, record) in &snapshot.extensions {
        if !record.manifest.supports_current_runtime() {
            return Err(ExtensionError::RuntimeContractMismatch { extension: *id });
        }
    }
    snapshot.topology = dependency_topology(&snapshot.extensions)?;
    validate_local_keys(snapshot)?;
    validate_resource_bindings(snapshot)?;
    validate_scope_resource_mutation_descriptors(snapshot)?;
    validate_extension_points(app, snapshot)?;
    validate_commands(snapshot)?;
    validate_keymaps(snapshot)?;
    validate_menus(snapshot)?;
    validate_staged_resources(app, staged, departing_owners)
}

fn dependency_topology(
    records: &BTreeMap<ExtensionId, ExtensionRecord>,
) -> Result<Vec<ExtensionId>, ExtensionError> {
    let mut indegree: BTreeMap<_, usize> = records.keys().map(|id| (*id, 0)).collect();
    let mut dependents: BTreeMap<ExtensionId, Vec<ExtensionId>> = BTreeMap::new();
    for (id, record) in records {
        for dependency in record.manifest.dependencies() {
            let Some(provider) = records.get(&dependency.extension()) else {
                if dependency.is_optional() {
                    continue;
                }
                return Err(ExtensionError::MissingDependency {
                    extension: *id,
                    dependency: dependency.extension(),
                });
            };
            if !dependency
                .requirement()
                .matches(provider.manifest.version())
            {
                return Err(ExtensionError::DependencyVersionMismatch {
                    extension: *id,
                    dependency: dependency.extension(),
                });
            }
            *indegree
                .get_mut(id)
                .expect("every Extension has an indegree entry") += 1;
            dependents
                .entry(dependency.extension())
                .or_default()
                .push(*id);
        }
    }
    for values in dependents.values_mut() {
        values.sort();
    }
    let mut ready: BTreeSet<_> = indegree
        .iter()
        .filter_map(|(id, count)| (*count == 0).then_some(*id))
        .collect();
    let mut raw = Vec::with_capacity(records.len());
    while let Some(id) = ready.pop_first() {
        raw.push(id);
        for dependent in dependents.get(&id).into_iter().flatten() {
            let count = indegree
                .get_mut(dependent)
                .expect("dependency targets remain in the future graph");
            *count -= 1;
            if *count == 0 {
                ready.insert(*dependent);
            }
        }
    }
    if raw.len() != records.len() {
        let extensions = indegree
            .into_iter()
            .filter_map(|(id, count)| (count != 0).then_some(id))
            .collect();
        return Err(ExtensionError::DependencyCycle { extensions });
    }

    let mut depth = BTreeMap::new();
    for id in raw {
        let record = records
            .get(&id)
            .expect("topology IDs must reference future records");
        let value = record
            .manifest
            .dependencies()
            .iter()
            .filter(|dependency| records.contains_key(&dependency.extension()))
            .filter_map(|dependency| depth.get(&dependency.extension()).copied())
            .max()
            .map_or(0, |parent| parent + 1);
        depth.insert(id, value);
    }
    let mut ordered: Vec<_> = records.keys().copied().collect();
    ordered.sort_by_key(|id| {
        let manifest = &records
            .get(id)
            .expect("sorted Extension IDs remain present")
            .manifest;
        (
            depth.get(id).copied().unwrap_or_default(),
            Reverse(manifest.priority_value()),
            *id,
        )
    });
    Ok(ordered)
}

fn validate_local_keys(snapshot: &ExtensionSnapshot) -> Result<(), ExtensionError> {
    for (extension, record) in &snapshot.extensions {
        let mut seen = HashSet::new();
        for declaration in record.manifest.contributions() {
            let local_key = declaration.local_key();
            if !seen.insert(local_key) {
                return Err(ExtensionError::ContributionIdentityConflict {
                    identity: Box::new(ExtensionConflictIdentity::LocalContribution {
                        extension: *extension,
                        local_key,
                    }),
                });
            }
        }
    }
    Ok(())
}

fn validate_resource_bindings(snapshot: &ExtensionSnapshot) -> Result<(), ExtensionError> {
    let mut bindings = HashMap::new();
    for extension in &snapshot.topology {
        let record = snapshot
            .extensions
            .get(extension)
            .expect("topology entries reference records");
        for resource in &record.resources {
            let key = (resource.target, resource.descriptor.id);
            if let Some(provider) = bindings.insert(key, *extension) {
                return Err(ExtensionError::ExclusiveConflict {
                    identity: Box::new(ExtensionConflictIdentity::Resource {
                        resource: resource.descriptor.id,
                        target: resource.target,
                    }),
                    providers: vec![provider, *extension].into_boxed_slice(),
                });
            }
        }
    }
    Ok(())
}

fn validate_scope_resource_mutation_descriptors(
    snapshot: &ExtensionSnapshot,
) -> Result<(), ExtensionError> {
    for (extension, record) in &snapshot.extensions {
        for capability in &record.capabilities {
            let Some(mutation) = capability.scope_resource_mutation_descriptor() else {
                continue;
            };
            let factory = record
                .capabilities
                .iter()
                .find(|candidate| candidate.local_key() == mutation.factory_local_key())
                .and_then(CapabilityContribution::scope_factory_descriptor);
            if factory != Some(mutation.factory()) || mutation.factory().resource_output().is_none()
            {
                return Err(ExtensionError::ScopeResourceMutationDescriptorMismatch {
                    extension: *extension,
                    local_key: capability.local_key(),
                });
            }
        }
    }
    Ok(())
}

fn validate_commands(snapshot: &ExtensionSnapshot) -> Result<(), ExtensionError> {
    let mut command_ids: Vec<_> = snapshot
        .extensions
        .values()
        .flat_map(|record| record.commands.iter().map(|entry| entry.command.clone()))
        .collect();
    command_ids.sort_by(|left, right| left.as_str().cmp(right.as_str()));
    command_ids.dedup();
    for command in command_ids {
        let mut entries = Vec::new();
        for provider in &snapshot.topology {
            let record = snapshot
                .extensions
                .get(provider)
                .expect("topology entries reference records");
            entries.extend(
                record
                    .commands
                    .iter()
                    .filter(|entry| entry.command == command)
                    .map(|entry| (*provider, entry.mode)),
            );
        }
        validate_unique_provider(
            &ExtensionConflictIdentity::Command(command.clone()),
            &entries,
        )?;
        validate_override_dependencies(
            snapshot,
            &ExtensionConflictIdentity::Command(command.clone()),
            &entries,
        )?;
        validate_exclusive_chain(
            ExtensionConflictIdentity::Command(command),
            entries.as_slice(),
        )?;
    }
    Ok(())
}

fn validate_keymaps(snapshot: &ExtensionSnapshot) -> Result<(), ExtensionError> {
    let mut groups: Vec<(
        crate::keymap::KeymapBindingSignature,
        Vec<(ExtensionId, ContributionMode)>,
    )> = Vec::new();
    for provider in &snapshot.topology {
        let record = snapshot
            .extensions
            .get(provider)
            .expect("topology entries reference records");
        for entry in &record.keymaps {
            let signature = crate::keymap::KeymapBindingSignature {
                platform: entry.binding.platform,
                sequence: entry.binding.sequence.clone(),
                when: entry.binding.when.clone(),
            };
            if let Some((_, entries)) = groups
                .iter_mut()
                .find(|(candidate, _)| candidate == &signature)
            {
                entries.push((*provider, entry.mode));
            } else {
                groups.push((signature, vec![(*provider, entry.mode)]));
            }
        }
    }
    for (signature, entries) in groups {
        let identity = ExtensionConflictIdentity::Keymap(signature);
        validate_contribution_modes(snapshot, &identity, &entries)?;
    }
    Ok(())
}

fn validate_menus(snapshot: &ExtensionSnapshot) -> Result<(), ExtensionError> {
    type MenuGroup = (
        (Arc<str>, Option<crate::menu::MenuRole>),
        Vec<(ExtensionId, ContributionMode)>,
    );
    let mut groups: Vec<MenuGroup> = Vec::new();
    for provider in &snapshot.topology {
        let record = snapshot
            .extensions
            .get(provider)
            .expect("topology entries reference records");
        for entry in &record.menus {
            let identity = (entry.menu.title.clone(), entry.menu.role);
            if let Some((_, entries)) = groups
                .iter_mut()
                .find(|(candidate, _)| candidate == &identity)
            {
                entries.push((*provider, entry.mode));
            } else {
                groups.push((identity, vec![(*provider, entry.mode)]));
            }
        }
    }
    for ((title, role), entries) in groups {
        let identity = ExtensionConflictIdentity::Menu { title, role };
        validate_contribution_modes(snapshot, &identity, &entries)?;
    }
    Ok(())
}

fn validate_contribution_modes(
    snapshot: &ExtensionSnapshot,
    identity: &ExtensionConflictIdentity,
    entries: &[(ExtensionId, ContributionMode)],
) -> Result<(), ExtensionError> {
    if entries
        .iter()
        .any(|(_, mode)| matches!(mode, ContributionMode::Multiple))
    {
        if entries
            .iter()
            .any(|(_, mode)| !matches!(mode, ContributionMode::Multiple))
        {
            return Err(ExtensionError::ExclusiveConflict {
                identity: Box::new(identity.clone()),
                providers: entries
                    .iter()
                    .map(|(provider, _)| *provider)
                    .collect::<Vec<_>>()
                    .into_boxed_slice(),
            });
        }
        return Ok(());
    }
    validate_unique_provider(identity, entries)?;
    validate_override_dependencies(snapshot, identity, entries)?;
    validate_exclusive_chain(identity.clone(), entries)
}

fn validate_extension_points(
    app: &Application,
    snapshot: &ExtensionSnapshot,
) -> Result<(), ExtensionError> {
    let mut declarations = HashMap::new();
    for (extension, record) in &snapshot.extensions {
        for declaration in &record.point_declarations {
            if let Some((provider, _)) = declarations.insert(
                declaration.descriptor.id,
                (*extension, &declaration.descriptor),
            ) {
                return Err(ExtensionError::ExclusiveConflict {
                    identity: Box::new(ExtensionConflictIdentity::ExtensionPoint(
                        declaration.descriptor.id,
                    )),
                    providers: vec![provider, *extension].into_boxed_slice(),
                });
            }
        }
    }

    let mut exclusive: HashMap<
        (ExtensionPointId, super::ExtensionScopeTarget),
        Vec<(ExtensionId, ContributionMode)>,
    > = HashMap::new();
    for extension in &snapshot.topology {
        let record = snapshot
            .extensions
            .get(extension)
            .expect("topology entries reference records");
        for entry in &record.point_entries {
            let Some((owner, declaration)) = declarations.get(&entry.point.id).copied() else {
                return Err(ExtensionPointError::Missing {
                    point: entry.point.id,
                }
                .into());
            };
            if declaration != &entry.point {
                return Err(ExtensionPointError::DeclarationConflict {
                    point: entry.point.id,
                }
                .into());
            }
            if *extension != owner
                && !record
                    .manifest
                    .dependencies()
                    .iter()
                    .any(|dependency| !dependency.is_optional() && dependency.extension() == owner)
            {
                return Err(ExtensionError::PointOwnerDependencyMissing {
                    extension: *extension,
                    point: entry.point.id,
                    owner,
                });
            }
            let scope = app
                .resolve_extension_scope_target(entry.target)
                .map_err(ResourceError::from)?;
            let kind = app.scope_kind(scope).map_err(ResourceError::from)?;
            if !entry.point.allows(kind) {
                return Err(ExtensionPointError::ScopeNotAllowed {
                    point: entry.point.id,
                    scope,
                    kind,
                }
                .into());
            }
            if entry.point.cardinality == ExtensionPointCardinality::Exclusive {
                exclusive
                    .entry((entry.point.id, entry.target))
                    .or_default()
                    .push((*extension, entry.mode));
            }
        }
    }
    let mut exclusive: Vec<_> = exclusive.into_iter().collect();
    exclusive.sort_by_key(|((point, target), _)| (*point, target.kind() as u8, target.key()));
    for ((point, target), entries) in exclusive {
        let identity = ExtensionConflictIdentity::ExtensionPointEntry { point, target };
        validate_unique_provider(&identity, &entries)?;
        validate_override_dependencies(snapshot, &identity, &entries)?;
        validate_exclusive_chain(identity, &entries)?;
    }
    Ok(())
}

fn validate_unique_provider(
    identity: &ExtensionConflictIdentity,
    entries: &[(ExtensionId, ContributionMode)],
) -> Result<(), ExtensionError> {
    let mut providers = HashSet::new();
    for (provider, _) in entries {
        if !providers.insert(*provider) {
            return Err(ExtensionError::ContributionIdentityConflict {
                identity: Box::new(identity.clone()),
            });
        }
    }
    Ok(())
}

fn validate_override_dependencies(
    snapshot: &ExtensionSnapshot,
    identity: &ExtensionConflictIdentity,
    entries: &[(ExtensionId, ContributionMode)],
) -> Result<(), ExtensionError> {
    for (extension, mode) in entries {
        let ContributionMode::Override { provider } = mode else {
            continue;
        };
        let record = snapshot
            .extensions
            .get(extension)
            .expect("contribution providers must remain in the future graph");
        if !record
            .manifest
            .dependencies()
            .iter()
            .any(|dependency| !dependency.is_optional() && dependency.extension() == *provider)
        {
            return Err(ExtensionError::InvalidOverride {
                identity: Box::new(identity.clone()),
                provider: *provider,
            });
        }
    }
    Ok(())
}

fn validate_exclusive_chain(
    identity: ExtensionConflictIdentity,
    entries: &[(ExtensionId, ContributionMode)],
) -> Result<(), ExtensionError> {
    let mut visible = None;
    for (provider, mode) in entries.iter().copied() {
        match (visible, mode) {
            (None, ContributionMode::Exclusive) => visible = Some(provider),
            (Some(current), ContributionMode::Override { provider: expected })
                if current == expected =>
            {
                visible = Some(provider);
            }
            (Some(current), ContributionMode::Exclusive) => {
                return Err(ExtensionError::ExclusiveConflict {
                    identity: Box::new(identity),
                    providers: vec![current, provider].into_boxed_slice(),
                });
            }
            (_, ContributionMode::Override { provider: expected }) => {
                return Err(ExtensionError::InvalidOverride {
                    identity: Box::new(identity),
                    provider: expected,
                });
            }
            (_, ContributionMode::Multiple) => {
                return Err(ExtensionError::ExclusiveConflict {
                    identity: Box::new(identity),
                    providers: entries
                        .iter()
                        .map(|(provider, _)| *provider)
                        .collect::<Vec<_>>()
                        .into_boxed_slice(),
                });
            }
        }
    }
    Ok(())
}

fn validate_staged_resources(
    app: &Application,
    staged: &[Extension],
    departing_owners: &HashSet<crate::owner::OwnerId>,
) -> Result<BTreeMap<ExtensionContributionIdentity, ScopeId>, ExtensionError> {
    let mut inserts = Vec::new();
    let mut declarations = Vec::new();
    let mut scoped_preflights = Vec::new();
    let mut scoped_bindings = HashSet::new();
    let mut scopes = BTreeMap::new();
    for extension in staged {
        for contribution in &extension.contributions {
            let StagedContribution::Resource(resource) = contribution else {
                continue;
            };
            let scope = app
                .resolve_extension_scope_target(resource.target)
                .map_err(ResourceError::from)?;
            let kind = app.scope_kind(scope).map_err(ResourceError::from)?;
            inserts.push(ErasedResourceInsert {
                scope,
                kind,
                descriptor: &resource.descriptor,
                type_id: resource.type_id,
                actual_provider: ResourceProviderAuthority::Extension(extension.manifest.id()),
            });
            declarations.push(ErasedResourceDeclaration {
                descriptor: &resource.descriptor,
                type_id: resource.type_id,
                actual_provider: ResourceProviderAuthority::Extension(extension.manifest.id()),
            });
            scopes.insert(
                ExtensionContributionIdentity::new(extension.manifest.id(), resource.local_key),
                scope,
            );
        }
        for preflight in extension.scope_resource_factory_preflights() {
            let declared =
                extension
                    .contributions
                    .iter()
                    .find_map(|contribution| match contribution {
                        StagedContribution::Capability(capability)
                            if capability.local_key() == preflight.local_key =>
                        {
                            capability.scope_factory_descriptor()
                        }
                        _ => None,
                    });
            if declared != Some(&preflight.descriptor) {
                return Err(ExtensionError::ScopeFactoryDescriptorMismatch {
                    extension: extension.manifest.id(),
                    local_key: preflight.local_key,
                });
            }
            scoped_preflights.push((extension.manifest.id(), preflight));
        }
    }
    let live_factories = {
        let ledger = app.runtime().extensions.borrow();
        let mut factories = ledger.active_scope_factories_for_kind_excluding_owners(
            crate::resource::ScopeKind::Workspace,
            departing_owners,
        )?;
        factories.extend(ledger.active_scope_factories_for_kind_excluding_owners(
            crate::resource::ScopeKind::Window,
            departing_owners,
        )?);
        factories
    };
    for factory in &live_factories {
        let Some(descriptor) = factory.descriptor.resource_output() else {
            continue;
        };
        let Some(type_id) = factory.id.output_type() else {
            return Err(ExtensionError::ScopeFactoryDescriptorMismatch {
                extension: factory.extension,
                local_key: factory.local_key,
            });
        };
        let kind = factory.selector().scope_kind();
        if !scoped_bindings.insert((kind, descriptor.id)) {
            return Err(ExtensionError::ScopeFactoryResourceConflict {
                kind,
                resource: descriptor.id,
            });
        }
        declarations.push(ErasedResourceDeclaration {
            descriptor,
            type_id,
            actual_provider: ResourceProviderAuthority::Extension(factory.extension),
        });
    }
    for (extension, preflight) in &scoped_preflights {
        let Some(descriptor) = preflight.descriptor.resource_output() else {
            return Err(ExtensionError::ScopeFactoryDescriptorMismatch {
                extension: *extension,
                local_key: preflight.local_key,
            });
        };
        if descriptor.retention != ResourceRetention::Transient {
            return Err(ResourceError::SnapshotNotAllowed {
                resource: descriptor.id,
            }
            .into());
        }
        let provider = ResourceProviderAuthority::Extension(*extension);
        let kind = preflight.descriptor.selector().scope_kind();
        if !scoped_bindings.insert((kind, descriptor.id)) {
            return Err(ExtensionError::ScopeFactoryResourceConflict {
                kind,
                resource: descriptor.id,
            });
        }
        declarations.push(ErasedResourceDeclaration {
            descriptor,
            type_id: preflight.type_id,
            actual_provider: provider,
        });
        let current_scopes = app
            .runtime()
            .resource_scopes
            .borrow()
            .open_scopes_of_kind(kind);
        inserts.extend(
            current_scopes
                .into_iter()
                .map(|(_, scope)| ErasedResourceInsert {
                    scope,
                    kind,
                    descriptor,
                    type_id: preflight.type_id,
                    actual_provider: provider,
                }),
        );
    }
    let resources = app.runtime().resources.borrow();
    resources.validate_extension_declarations(departing_owners, &declarations)?;
    resources.validate_extension_batch(departing_owners, &inserts)?;
    Ok(scopes)
}

fn direct_dependents(snapshot: &ExtensionSnapshot, extension: ExtensionId) -> Vec<ExtensionId> {
    snapshot
        .extensions
        .iter()
        .filter_map(|(candidate, record)| {
            record
                .manifest
                .dependencies()
                .iter()
                .any(|dependency| !dependency.is_optional() && dependency.extension() == extension)
                .then_some(*candidate)
        })
        .collect()
}

fn dependent_closure(snapshot: &ExtensionSnapshot, extension: ExtensionId) -> Vec<ExtensionId> {
    let mut pending = vec![extension];
    let mut removed = BTreeSet::new();
    while let Some(current) = pending.pop() {
        if !removed.insert(current) {
            continue;
        }
        pending.extend(direct_dependents(snapshot, current));
    }
    removed.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::pin::Pin;
    use std::rc::{Rc, Weak};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use std::task::{Context, Waker};

    use fret_core::AppWindowId;
    use slotmap::KeyData;

    use super::*;
    use crate::execution::{
        DispatchPriority, Dispatcher, FutureDrain, FutureDrainClaimed, FutureSpawnRejectReason,
        FutureSpawnRejected, FutureSpawner, Runnable, SendDriver, SendDriverPermit,
    };
    use crate::extension::{
        ExtensionContributionKind, ExtensionManifest, ExtensionRegistrar, ExtensionScopeTarget,
        ExtensionVersion, LocalContributionKey,
    };
    use crate::handler::{HandlerCategory, HandlerProtocolId};
    use crate::resource::{
        Resource, ResourceCodecError, ResourceId, ResourceRetention, ResourceSchema,
        ResourceScopes, ScopeKey, TypedResourceMigrationCodec,
    };
    use crate::subscription::source::{
        ByteChannelSource, Source, SourceActivation, SourceActivationError,
        SourceActivationReceipt, SourceCodec, SourceDecodeError, SourceDescriptor,
        SourceDriverKind, SourceKindId, SourceReceiver, SourceSubmitErrorKind, byte_channel,
    };
    use crate::window_publication::{
        ExtensionWindowUiReconstructionBatch, ExtensionWindowUiReconstructionProof,
        ExtensionWindowUiReconstructionRequest, ExtensionWindowUiRetirementFinish,
        ExtensionWindowUiRetirementRequest, WindowPublicationError, WindowPublicationPostCommit,
        WindowSubscriptionActivationOutcome, WindowSubscriptionKey, WindowUiAuthority,
        WindowUiExtensionOrigin, WindowUiProductAttribution, WindowUiRetention,
        WindowUiRetentionFinish,
    };

    const EXTENSION: ExtensionId = ExtensionId::from_u128(0xfeed);
    const RESOURCE: Resource<TestResource> = Resource::new(
        ResourceId::from_u128(0xfee1),
        "transaction-test-resource",
        ResourceSchema::new("transaction-test-resource", 1),
        ResourceScopes::APP,
        ResourceRetention::Transient,
    )
    .provided_by_extension(EXTENSION);
    const MIGRATABLE_RESOURCE: Resource<TestResource> = Resource::snapshot_bytes(
        ResourceId::from_u128(0xfee4),
        "transaction-test-migratable-resource",
        1,
        ResourceScopes::APP,
    )
    .provided_by_extension(EXTENSION);
    const MIGRATABLE_RESOURCE_V2: Resource<TestResource> = Resource::snapshot_bytes(
        ResourceId::from_u128(0xfee4),
        "transaction-test-migratable-resource",
        2,
        ResourceScopes::APP,
    )
    .provided_by_extension(EXTENSION);
    const SECOND_MIGRATABLE_RESOURCE: Resource<TestResource> = Resource::snapshot_bytes(
        ResourceId::from_u128(0xfee5),
        "transaction-test-second-migratable-resource",
        1,
        ResourceScopes::APP,
    )
    .provided_by_extension(EXTENSION);
    const DROP_MIGRATABLE_RESOURCE: Resource<MigrationDropResource> = Resource::snapshot_bytes(
        ResourceId::from_u128(0xfee7),
        "transaction-test-drop-migratable-resource",
        1,
        ResourceScopes::APP,
    )
    .provided_by_extension(EXTENSION);
    const SECOND_DROP_MIGRATABLE_RESOURCE: Resource<MigrationDropResource> =
        Resource::snapshot_bytes(
            ResourceId::from_u128(0xfee8),
            "transaction-test-second-drop-migratable-resource",
            1,
            ResourceScopes::APP,
        )
        .provided_by_extension(EXTENSION);
    const RESTART_DROP_MIGRATABLE_RESOURCE: Resource<MigrationRestartResource> =
        Resource::snapshot_bytes(
            ResourceId::from_u128(0xfeea),
            "transaction-test-restart-drop-migratable-resource",
            1,
            ResourceScopes::APP,
        )
        .provided_by_extension(EXTENSION);

    struct TestResource(u32);

    struct MigrationDropResource {
        value: u32,
        panic_on_drop: bool,
        drops: Rc<Cell<usize>>,
    }

    struct MigrationRestartResource {
        value: u32,
        restart_on_drop: Option<(
            crate::application::ApplicationLifetimeAnchor,
            ExtensionRestartReason,
        )>,
    }

    impl Drop for MigrationDropResource {
        fn drop(&mut self) {
            self.drops.set(self.drops.get() + 1);
            assert!(!self.panic_on_drop, "staged migration default drop panic");
        }
    }

    impl Drop for MigrationRestartResource {
        fn drop(&mut self) {
            if let Some((runtime, reason)) = self.restart_on_drop.take() {
                runtime.request_restart(reason);
            }
        }
    }

    struct DropProbe(Rc<Cell<usize>>);

    impl Drop for DropProbe {
        fn drop(&mut self) {
            self.0.set(self.0.get() + 1);
        }
    }

    struct ManagedProbeSource {
        source: Option<ByteChannelSource>,
        drops: Rc<Cell<usize>>,
    }

    impl Drop for ManagedProbeSource {
        fn drop(&mut self) {
            self.drops.set(self.drops.get() + 1);
        }
    }

    impl SourceCodec for ManagedProbeSource {
        type Event = <ByteChannelSource as SourceCodec>::Event;
        const KIND: SourceKindId = <ByteChannelSource as SourceCodec>::KIND;
        const SCHEMA: u32 = <ByteChannelSource as SourceCodec>::SCHEMA;

        fn decode(payload: Arc<[u8]>) -> Result<Self::Event, SourceDecodeError> {
            <ByteChannelSource as SourceCodec>::decode(payload)
        }
    }

    unsafe impl Source for ManagedProbeSource {
        fn driver_kind(&self) -> SourceDriverKind {
            self.source
                .as_ref()
                .expect("an unconsumed managed probe retains its byte source")
                .driver_kind()
        }

        fn canonical_config(&self) -> Arc<[u8]> {
            self.source
                .as_ref()
                .expect("an unconsumed managed probe retains its byte source")
                .canonical_config()
        }

        fn activate(
            mut self,
            activation: SourceActivation,
        ) -> Result<SourceActivationReceipt, SourceActivationError> {
            self.source
                .take()
                .expect("a managed probe source activates once")
                .activate(activation)
        }
    }

    struct ManagedDeferralProbeSource {
        source: Option<ByteChannelSource>,
        runtime: Weak<RuntimeInner>,
        drops: Rc<Cell<usize>>,
        deferred_drops: Rc<Cell<usize>>,
    }

    impl Drop for ManagedDeferralProbeSource {
        fn drop(&mut self) {
            self.drops.set(self.drops.get() + 1);
            if self
                .runtime
                .upgrade()
                .is_some_and(|runtime| runtime.owner_reaping_is_deferred_for_test())
            {
                self.deferred_drops.set(self.deferred_drops.get() + 1);
            }
        }
    }

    impl SourceCodec for ManagedDeferralProbeSource {
        type Event = <ByteChannelSource as SourceCodec>::Event;
        const KIND: SourceKindId = <ByteChannelSource as SourceCodec>::KIND;
        const SCHEMA: u32 = <ByteChannelSource as SourceCodec>::SCHEMA;

        fn decode(payload: Arc<[u8]>) -> Result<Self::Event, SourceDecodeError> {
            <ByteChannelSource as SourceCodec>::decode(payload)
        }
    }

    unsafe impl Source for ManagedDeferralProbeSource {
        fn driver_kind(&self) -> SourceDriverKind {
            self.source
                .as_ref()
                .expect("an unconsumed managed deferral probe retains its byte source")
                .driver_kind()
        }

        fn canonical_config(&self) -> Arc<[u8]> {
            self.source
                .as_ref()
                .expect("an unconsumed managed deferral probe retains its byte source")
                .canonical_config()
        }

        fn activate(
            mut self,
            activation: SourceActivation,
        ) -> Result<SourceActivationReceipt, SourceActivationError> {
            self.source
                .take()
                .expect("a managed deferral probe source activates once")
                .activate(activation)
        }
    }

    fn managed_probe_extension(
        extension: ExtensionId,
        first_key: u128,
        source_drops: &Rc<Cell<usize>>,
        callback_drops: &Rc<Cell<usize>>,
    ) -> Extension {
        managed_probe_extension_version(
            extension,
            ExtensionVersion::new(1, 0, 0),
            first_key,
            source_drops,
            callback_drops,
        )
    }

    fn managed_probe_extension_version(
        extension: ExtensionId,
        version: ExtensionVersion,
        first_key: u128,
        source_drops: &Rc<Cell<usize>>,
        callback_drops: &Rc<Cell<usize>>,
    ) -> Extension {
        let mut builder = Extension::builder(extension, "managed-shutdown-probe", version).unwrap();
        for offset in 0..2 {
            let local_key = LocalContributionKey::from_u128(first_key + offset);
            let (_sender, source) = byte_channel();
            let callback_probe = DropProbe(Rc::clone(callback_drops));
            builder
                .subscription(local_key)
                .unwrap()
                .bind(crate::extension::subscription::listen(
                    "managed shutdown probe source",
                    ManagedProbeSource {
                        source: Some(source),
                        drops: Rc::clone(source_drops),
                    },
                    move |_, _cx| {
                        let _ = &callback_probe;
                        Ok(())
                    },
                ))
                .unwrap();
        }
        builder.finish().unwrap()
    }

    struct PanickingWindowHandlerCapture(Rc<Cell<usize>>);

    impl Drop for PanickingWindowHandlerCapture {
        fn drop(&mut self) {
            self.0.set(self.0.get() + 1);
            panic!("intentional reconstruction Window handler capture drop panic");
        }
    }

    struct PanickingWindowSubscriptionCapture(Rc<Cell<usize>>);

    impl Drop for PanickingWindowSubscriptionCapture {
        fn drop(&mut self) {
            self.0.set(self.0.get() + 1);
            panic!("intentional reconstruction Window Subscription capture drop panic");
        }
    }

    fn opening_owner(app: &Application, transaction: &ExtensionTransaction) -> OwnerId {
        app.runtime()
            .extension_transactions
            .borrow()
            .state(transaction)
            .expect("test transaction remains pending")
            .opening_owners[0]
            .1
    }

    fn staged_resource_admission(
        app: &Application,
        transaction: &ExtensionTransaction,
    ) -> (bool, bool) {
        let transactions = app.runtime().extension_transactions.borrow();
        let state = transactions
            .state(transaction)
            .expect("test transaction remains pending");
        let resource = state
            .prepared
            .as_ref()
            .expect("test transaction retains its preparation")
            .staged
            .iter()
            .flat_map(|extension| &extension.contributions)
            .find_map(|contribution| match contribution {
                StagedContribution::Resource(resource) => Some(resource),
                _ => None,
            })
            .expect("test transaction retains one staged Resource");
        (
            resource.value_is_admitted(),
            resource.migration_is_admitted(),
        )
    }

    fn has_resource_migration(app: &Application, transaction: &ExtensionTransaction) -> bool {
        app.runtime()
            .extension_transactions
            .borrow()
            .state(transaction)
            .expect("test transaction remains pending")
            .resource_migration
            .is_some()
    }

    fn transaction_count(app: &Application) -> usize {
        app.runtime().extension_transactions.borrow().len()
    }

    fn begin_conditional_replace(
        app: &mut Application,
        extension: Extension,
    ) -> ExtensionTransaction {
        // SAFETY: these owner-crate tests never unload machine code, retain the exact synthetic
        // runtime/UI authority, and consume the token immediately on the issuing Application.
        let authority = unsafe { app.assume_window_ui_reconstruction_test_authority() };
        app.begin_replace_extension_with_window_ui_reconstruction_for_test(authority, extension)
            .unwrap()
    }

    #[allow(
        clippy::forget_non_drop,
        reason = "this contract test deliberately exercises caller-side mem::forget on the opaque no-Drop handle"
    )]
    fn forget_public_transaction(transaction: ExtensionTransaction) {
        std::mem::forget(transaction);
    }

    fn begin_unpolled_reset_transaction(
        app: &mut Application,
    ) -> (ExtensionTransaction, CodeOrigin) {
        let _ = app
            .install_extension(extension_with_migratable_resource(
                0,
                1,
                false,
                migration_codec(Rc::new(Cell::new(0)), Rc::new(Cell::new(0))),
            ))
            .unwrap();
        let transaction = app
            .begin_replace_extension(extension_with_migratable_resource(
                1,
                2,
                false,
                migration_codec(Rc::new(Cell::new(0)), Rc::new(Cell::new(0))),
            ))
            .unwrap();
        let opening_origin = app.owner_origin(opening_owner(app, &transaction)).unwrap();
        (transaction, opening_origin)
    }

    #[test]
    fn public_transaction_handle_is_only_an_opaque_identity() {
        assert_eq!(
            std::mem::size_of::<ExtensionTransaction>(),
            std::mem::size_of::<ExtensionTransactionId>()
        );
        assert!(!std::mem::needs_drop::<ExtensionTransaction>());
    }

    #[test]
    fn pure_data_extension_opens_an_active_session_without_an_activation_ticket() {
        let mut app = Application::new();
        let mut commit = app.install_extension(extension(0)).unwrap();
        let owner = app.runtime().extensions.borrow().owner(EXTENSION).unwrap();

        assert!(commit.take_activation(EXTENSION).is_none());
        assert!(
            app.runtime()
                .extensions
                .borrow()
                .validate_session_admission(owner, OwnerKind::Extension)
                .is_ok()
        );
        assert_eq!(app.next_quiescence_deadline(), None);
    }

    #[test]
    fn uninstall_retires_child_session_owners_and_indexes_before_graph_commit() {
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let root = app.runtime().extensions.borrow().owner(EXTENSION).unwrap();
        let child = app.create_active_extension_child_for_test(root);
        let before = app.runtime().extensions.borrow().lifecycle_shutdown_state();
        assert_eq!(before.child_sessions, 1);
        assert_eq!(before.child_reverse_owner_mappings, 1);
        assert_eq!(before.child_scope_mappings, 1);
        assert_eq!(before.child_extension_mappings, 1);

        let mut transaction = app.begin_uninstall_extension(EXTENSION).unwrap();
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Ok(_))
        ));

        assert!(matches!(
            app.owner_state(child),
            Err(OwnerError::Stale { owner }) if owner == child
        ));
        assert!(matches!(
            app.owner_state(root),
            Err(OwnerError::Stale { owner }) if owner == root
        ));
        let after = app.runtime().extensions.borrow().lifecycle_shutdown_state();
        assert_eq!(after.graph_extensions, 0);
        assert_eq!(after.root_sessions, 0);
        assert_eq!(after.child_sessions, 0);
        assert_eq!(after.root_reverse_owner_mappings, 0);
        assert_eq!(after.child_reverse_owner_mappings, 0);
        assert_eq!(after.child_scope_mappings, 0);
        assert_eq!(after.child_extension_mappings, 0);
    }

    #[test]
    fn forgotten_required_activation_blocks_graph_mutation_and_expires_to_restart() {
        const CAPABILITY: LocalContributionKey = LocalContributionKey::from_u128(0xfeeb);
        const SECOND: ExtensionId = ExtensionId::from_u128(0xfeec);

        let mut app = Application::new();
        app.set_extension_activation_timeout_for_test(Duration::ZERO);
        let mut registrar = ExtensionRegistrar::new(ExtensionManifest::new(
            EXTENSION,
            "pending-activation-extension",
            ExtensionVersion::new(1, 0, 0),
        ))
        .unwrap();
        registrar
            .declare_owned_handler(CAPABILITY, HandlerCategory::Event)
            .unwrap();
        let commit = app.install_extension(registrar.finish()).unwrap();
        drop(commit);

        let rejected = app
            .install_extension(extension_for(
                SECOND,
                "second-extension",
                ExtensionVersion::new(1, 0, 0),
            ))
            .unwrap_err();
        assert_eq!(
            rejected.reason(),
            &ExtensionError::RequiredActivationPending {
                extensions: vec![EXTENSION],
            }
        );
        assert!(app.next_quiescence_deadline().is_some());

        assert_eq!(
            app.poll_async_work().state(),
            crate::AsyncWorkState::RestartRequired
        );
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::ActivationDeadlineExceeded {
                extensions: vec![EXTENSION],
            })
        );
        assert!(!app.user_dispatch_open());
    }

    #[test]
    fn expired_activation_ticket_never_invokes_author_code() {
        const CAPABILITY: LocalContributionKey = LocalContributionKey::from_u128(0xfeed_0001);

        let mut app = Application::new();
        app.set_extension_activation_timeout_for_test(Duration::ZERO);
        let mut registrar = ExtensionRegistrar::new(ExtensionManifest::new(
            EXTENSION,
            "expired-activation-extension",
            ExtensionVersion::new(1, 0, 0),
        ))
        .unwrap();
        registrar
            .declare_owned_handler(CAPABILITY, HandlerCategory::Event)
            .unwrap();
        let mut commit = app.install_extension(registrar.finish()).unwrap();
        let activation = commit.take_activation(EXTENSION).unwrap();
        let invoked = Cell::new(false);

        let error = app
            .activate_extension(activation, |_cx| {
                invoked.set(true);
                Ok(())
            })
            .unwrap_err();

        assert!(!invoked.get());
        assert!(matches!(
            error,
            super::super::ExtensionActivationError::Extension(
                ExtensionError::ActivationDeadlineExceeded {
                    extension: EXTENSION
                }
            )
        ));
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::ActivationDeadlineExceeded {
                extensions: vec![EXTENSION],
            })
        );
    }

    #[test]
    fn activation_completion_cannot_cross_its_deadline() {
        const CAPABILITY: LocalContributionKey = LocalContributionKey::from_u128(0xfeed_0002);

        let mut app = Application::new();
        app.set_extension_activation_timeout_for_test(Duration::from_millis(1));
        let mut registrar = ExtensionRegistrar::new(ExtensionManifest::new(
            EXTENSION,
            "late-activation-extension",
            ExtensionVersion::new(1, 0, 0),
        ))
        .unwrap();
        registrar
            .declare_owned_handler(CAPABILITY, HandlerCategory::Event)
            .unwrap();
        let mut commit = app.install_extension(registrar.finish()).unwrap();
        let activation = commit.take_activation(EXTENSION).unwrap();

        let error = app
            .activate_extension(activation, |_cx| {
                std::thread::sleep(std::time::Duration::from_millis(10));
                Ok(())
            })
            .unwrap_err();

        assert!(matches!(
            error,
            super::super::ExtensionActivationError::Extension(
                ExtensionError::ActivationDeadlineExceeded {
                    extension: EXTENSION
                }
            )
        ));
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::ActivationDeadlineExceeded {
                extensions: vec![EXTENSION],
            })
        );
    }

    #[test]
    fn author_error_cannot_forge_the_runtime_activation_deadline() {
        const CAPABILITY: LocalContributionKey = LocalContributionKey::from_u128(0xfeed_0004);

        let mut app = Application::new();
        let mut registrar = ExtensionRegistrar::new(ExtensionManifest::new(
            EXTENSION,
            "forged-deadline-extension",
            ExtensionVersion::new(1, 0, 0),
        ))
        .unwrap();
        registrar
            .declare_owned_handler(CAPABILITY, HandlerCategory::Event)
            .unwrap();
        let mut commit = app.install_extension(registrar.finish()).unwrap();
        let activation = commit.take_activation(EXTENSION).unwrap();

        let error: super::super::ExtensionActivationError = app
            .activate_extension(activation, |_cx| {
                Err::<(), _>(super::super::ExtensionActivationError::Extension(
                    ExtensionError::ActivationDeadlineExceeded {
                        extension: EXTENSION,
                    },
                ))
            })
            .unwrap_err();

        assert!(matches!(
            error,
            super::super::ExtensionActivationError::Extension(
                ExtensionError::ActivationDeadlineExceeded {
                    extension: EXTENSION
                }
            )
        ));
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::ActivationFailed {
                extension: EXTENSION,
            })
        );
    }

    #[test]
    fn activation_error_crossing_the_deadline_uses_runtime_disposition() {
        const CAPABILITY: LocalContributionKey = LocalContributionKey::from_u128(0xfeed_0005);

        let mut app = Application::new();
        app.set_extension_activation_timeout_for_test(Duration::from_millis(1));
        let mut registrar = ExtensionRegistrar::new(ExtensionManifest::new(
            EXTENSION,
            "late-error-activation-extension",
            ExtensionVersion::new(1, 0, 0),
        ))
        .unwrap();
        registrar
            .declare_owned_handler(CAPABILITY, HandlerCategory::Event)
            .unwrap();
        let mut commit = app.install_extension(registrar.finish()).unwrap();
        let activation = commit.take_activation(EXTENSION).unwrap();

        let error: super::super::ExtensionActivationError = app
            .activate_extension(activation, |_cx| {
                std::thread::sleep(std::time::Duration::from_millis(10));
                Err::<(), _>(super::super::ExtensionActivationError::Extension(
                    ExtensionError::EmptyBatch,
                ))
            })
            .unwrap_err();

        assert!(matches!(
            error,
            super::super::ExtensionActivationError::Extension(ExtensionError::EmptyBatch)
        ));
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::ActivationDeadlineExceeded {
                extensions: vec![EXTENSION],
            })
        );
    }

    #[test]
    fn activation_panic_crossing_the_deadline_uses_runtime_disposition() {
        const CAPABILITY: LocalContributionKey = LocalContributionKey::from_u128(0xfeed_0006);

        let mut app = Application::new();
        app.set_extension_activation_timeout_for_test(Duration::from_millis(1));
        let mut registrar = ExtensionRegistrar::new(ExtensionManifest::new(
            EXTENSION,
            "late-panic-activation-extension",
            ExtensionVersion::new(1, 0, 0),
        ))
        .unwrap();
        registrar
            .declare_owned_handler(CAPABILITY, HandlerCategory::Event)
            .unwrap();
        let mut commit = app.install_extension(registrar.finish()).unwrap();
        let activation = commit.take_activation(EXTENSION).unwrap();

        let panic = catch_unwind(AssertUnwindSafe(|| {
            let _: Result<(), super::super::ExtensionActivationError> =
                app.activate_extension(activation, |_cx| {
                    std::thread::sleep(std::time::Duration::from_millis(10));
                    panic!("late Extension activation panic");
                });
        }));

        assert!(panic.is_err());
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::ActivationDeadlineExceeded {
                extensions: vec![EXTENSION],
            })
        );
    }

    #[test]
    fn runtime_shutdown_destroys_extension_root_session_retention() {
        const CAPABILITY: LocalContributionKey = LocalContributionKey::from_u128(0xfeed_0003);

        let mut app = Application::new();
        let mut registrar = ExtensionRegistrar::new(ExtensionManifest::new(
            EXTENSION,
            "shutdown-session-extension",
            ExtensionVersion::new(1, 0, 0),
        ))
        .unwrap();
        registrar
            .declare_owned_capability(CAPABILITY, ExtensionContributionKind::Task)
            .unwrap();
        let mut commit = app.install_extension(registrar.finish()).unwrap();
        let activation = commit.take_activation(EXTENSION).unwrap();
        let (task, ticket) = app
            .activate_extension(activation, |cx| {
                cx.register_task::<()>(CAPABILITY, "shutdown-retained Extension Task")
            })
            .unwrap();

        assert!(task.is_runtime_retained_for_test());
        drop(app);
        assert!(!task.is_runtime_retained_for_test());
        drop(ticket);
        drop(task);
    }

    #[test]
    fn runtime_shutdown_drops_admitted_prepared_managed_program_steps_individually() {
        let source_drops = Rc::new(Cell::new(0));
        let callback_drops = Rc::new(Cell::new(0));
        let extension = ExtensionId::from_u128(0xfeed_2001);
        let mut app = Application::new();
        let prepared = app
            .prepare_install(ExtensionBatchTransfer::new(vec![managed_probe_extension(
                extension,
                0xfeed_2010,
                &source_drops,
                &callback_drops,
            )]))
            .unwrap();
        let transaction = app.begin_extension_transaction(prepared).unwrap();

        assert!(!app.user_dispatch_open());
        drop(app);
        drop(transaction);

        assert_eq!(source_drops.get(), 2);
        assert_eq!(callback_drops.get(), 2);
    }

    #[test]
    fn transaction_ledger_shutdown_drops_pending_commit_managed_program_steps_individually() {
        let source_drops = Rc::new(Cell::new(0));
        let callback_drops = Rc::new(Cell::new(0));
        let extension = ExtensionId::from_u128(0xfeed_2002);
        let mut app = Application::new();
        let owner = app
            .create_owner_internal(OwnerKind::Extension, Some(app.owner()))
            .unwrap();
        let origin = app.owner_origin(owner).unwrap();
        let mut staged =
            managed_probe_extension(extension, 0xfeed_2020, &source_drops, &callback_drops);
        let program = staged
            .take_unadmitted_managed_activation()
            .expect("the probe Extension retains its managed program");
        let lease = app.runtime().register_code_carrier(
            origin,
            CodeCarrierKind::CodeRegistry,
            "pending managed shutdown probe",
        );
        let carrier = TransferableCodeCarrier::new(lease, program);
        let mut managed_activations = BTreeMap::new();
        managed_activations.insert(extension, carrier);
        let state = RuntimeExtensionTransaction {
            admission: ExtensionTransactionAdmission::Ordinary,
            prepared: None,
            opening_owners: vec![(extension, owner)],
            opening_origins: BTreeMap::from([(extension, origin)]),
            departing_child_sessions: Vec::new(),
            resource_migration: None,
            window_ui_epoch: ExtensionWindowUiEpochState::Complete,
            pending_commit: Some(PendingExtensionCommit {
                revision: 1,
                installed: vec![extension],
                replaced: Vec::new(),
                removed: Vec::new(),
                activation_order: vec![extension],
                managed_activations,
            }),
            close_guard: None,
        };
        let mut ledger = ExtensionTransactionLedger::default();
        let transaction = ledger.insert(app.owner(), state);

        let panic = ledger.shutdown(app.runtime());
        drop(transaction);

        assert!(panic.is_none());
        assert_eq!(source_drops.get(), 2);
        assert_eq!(callback_drops.get(), 2);
        assert_eq!(app.census().count(origin, CodeCarrierKind::CodeRegistry), 0);
    }

    #[test]
    fn runtime_shutdown_drops_settled_staged_extension_shells() {
        let mut app = Application::new();
        let name: Arc<str> = Arc::from("pending-settled-extension-shell");
        let retained_name = Arc::downgrade(&name);
        let prepared = app
            .prepare_install(ExtensionBatchTransfer::one(extension_with_observable_name(
                EXTENSION,
                Arc::clone(&name),
                ExtensionVersion::new(1, 0, 0),
            )))
            .unwrap();
        drop(name);
        let transaction = app.begin_extension_transaction(prepared).unwrap();

        drop(app);
        drop(transaction);

        assert!(
            retained_name.upgrade().is_none(),
            "runtime shutdown must destroy settled manifest/contribution metadata after carrier teardown"
        );
    }

    #[test]
    fn pending_commit_drop_batches_managed_programs_under_one_owner_reap_deferral() {
        let source_drops = Rc::new(Cell::new(0));
        let deferred_source_drops = Rc::new(Cell::new(0));
        let callback_drops = Rc::new(Cell::new(0));
        let extensions = [
            ExtensionId::from_u128(0xfeed_2003),
            ExtensionId::from_u128(0xfeed_2004),
        ];
        let mut app = Application::new();
        let runtime = Rc::downgrade(app.runtime());
        let mut opening_owners = Vec::new();
        let mut opening_origins = BTreeMap::new();
        let mut managed_activations = BTreeMap::new();

        for (offset, extension) in extensions.into_iter().enumerate() {
            let owner = app
                .create_owner_internal(OwnerKind::Extension, Some(app.owner()))
                .unwrap();
            let origin = app.owner_origin(owner).unwrap();
            let mut builder = Extension::builder(
                extension,
                "managed-pending-drop-probe",
                ExtensionVersion::new(1, 0, 0),
            )
            .unwrap();
            let local_key = LocalContributionKey::from_u128(0xfeed_2030 + offset as u128);
            let (_sender, source) = byte_channel();
            let callback_probe = DropProbe(Rc::clone(&callback_drops));
            builder
                .subscription(local_key)
                .unwrap()
                .bind(crate::extension::subscription::listen(
                    "managed pending drop probe source",
                    ManagedDeferralProbeSource {
                        source: Some(source),
                        runtime: runtime.clone(),
                        drops: Rc::clone(&source_drops),
                        deferred_drops: Rc::clone(&deferred_source_drops),
                    },
                    move |_, _cx| {
                        let _ = &callback_probe;
                        Ok(())
                    },
                ))
                .unwrap();
            let mut staged = builder.finish().unwrap();
            let program = staged
                .take_unadmitted_managed_activation()
                .expect("the probe Extension retains its managed program");
            let lease = app.runtime().register_code_carrier(
                origin,
                CodeCarrierKind::CodeRegistry,
                "pending managed drop probe",
            );
            let replaced =
                managed_activations.insert(extension, TransferableCodeCarrier::new(lease, program));
            assert!(replaced.is_none());
            opening_owners.push((extension, owner));
            opening_origins.insert(extension, origin);
        }

        let state = RuntimeExtensionTransaction {
            admission: ExtensionTransactionAdmission::Ordinary,
            prepared: None,
            opening_owners,
            opening_origins: opening_origins.clone(),
            departing_child_sessions: Vec::new(),
            resource_migration: None,
            window_ui_epoch: ExtensionWindowUiEpochState::Complete,
            pending_commit: Some(PendingExtensionCommit {
                revision: 1,
                installed: extensions.to_vec(),
                replaced: Vec::new(),
                removed: Vec::new(),
                activation_order: extensions.to_vec(),
                managed_activations,
            }),
            close_guard: None,
        };

        drop(state);

        assert_eq!(source_drops.get(), 2);
        assert_eq!(deferred_source_drops.get(), 2);
        assert_eq!(callback_drops.get(), 2);
        for origin in opening_origins.into_values() {
            assert_eq!(app.census().count(origin, CodeCarrierKind::CodeRegistry), 0);
        }
    }

    #[test]
    fn managed_carrier_accounting_fault_cannot_replace_transaction_deadline() {
        let source_drops = Rc::new(Cell::new(0));
        let callback_drops = Rc::new(Cell::new(0));
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let mut replacement = managed_probe_extension_version(
            EXTENSION,
            ExtensionVersion::new(1, 1, 0),
            0xfeed_2050,
            &source_drops,
            &callback_drops,
        );
        replacement.manifest = replacement
            .manifest
            .clone()
            .replacement_policy(ExtensionReplacementPolicy::Reset);
        let mut transaction = app.begin_replace_extension(replacement).unwrap();
        let carrier_id = {
            let mut transactions = app.runtime().extension_transactions.borrow_mut();
            let state = transactions
                .state_mut(transaction.id)
                .unwrap_or_else(|_| panic!("the managed replacement remains pending"));
            let staged = state
                .prepared
                .as_mut()
                .expect("the pending replacement retains its preparation")
                .staged
                .iter_mut()
                .find(|extension| extension.id() == EXTENSION)
                .expect("the replacement retains its staged Extension");
            let carrier = staged
                .take_admitted_managed_activation()
                .expect("the managed replacement retains its admitted program");
            let carrier_id = carrier.carrier_id();
            staged.admit_managed_activation(carrier);
            carrier_id
        };
        app.runtime().unregister_carrier(carrier_id).unwrap();
        app.expire_extension_transaction_now_for_test(&transaction);

        let rejected = match app.poll_extension_transaction(&mut transaction) {
            Poll::Ready(Err(rejected)) => rejected,
            other => panic!("expired managed replacement must fail closed: {other:?}"),
        };

        assert!(rejected.extensions().is_empty());
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::TransactionDeadlineExceeded {
                departing: vec![EXTENSION],
            })
        );
        assert_eq!(source_drops.get(), 2);
        assert_eq!(callback_drops.get(), 2);
        assert!(!app.user_dispatch_open());
    }

    #[test]
    fn existing_restart_reaps_opening_owner_after_managed_carrier_cleanup() {
        let source_drops = Rc::new(Cell::new(0));
        let callback_drops = Rc::new(Cell::new(0));
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let mut replacement = managed_probe_extension_version(
            EXTENSION,
            ExtensionVersion::new(1, 1, 0),
            0xfeed_2060,
            &source_drops,
            &callback_drops,
        );
        replacement.manifest = replacement
            .manifest
            .clone()
            .replacement_policy(ExtensionReplacementPolicy::Reset);
        let mut transaction = app.begin_replace_extension(replacement).unwrap();
        let opening_origin = app.owner_origin(opening_owner(&app, &transaction)).unwrap();
        let first_fault = RuntimeRestartReason::UiPlacementWorkFailed;
        app.runtime().request_restart(first_fault.clone());

        let rejected = match app.poll_extension_transaction(&mut transaction) {
            Poll::Ready(Err(rejected)) => rejected,
            other => panic!("restart-pending managed replacement must fail closed: {other:?}"),
        };

        assert_eq!(
            rejected.reason(),
            &ExtensionError::RuntimeUnavailable(RuntimeEntryError::RestartPending {
                reason: first_fault.clone(),
            })
        );
        assert_eq!(app.restart_reason(), Some(first_fault));
        assert_eq!(source_drops.get(), 2);
        assert_eq!(callback_drops.get(), 2);
        assert_eq!(
            app.census()
                .count(opening_origin, CodeCarrierKind::CodeRegistry),
            0
        );
        assert!(matches!(
            app.owner_state(opening_origin.owner()),
            Err(OwnerError::Stale { .. })
        ));
    }

    #[test]
    fn preclose_replacement_rejection_does_not_allocate_a_transaction_slot() {
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let incoming = ExtensionRegistrar::new(ExtensionManifest::new(
            EXTENSION,
            "transaction-test-extension",
            ExtensionVersion::new(1, 1, 0),
        ))
        .unwrap()
        .finish();

        let rejected = app.begin_replace_extension(incoming).unwrap_err();

        assert_eq!(
            rejected.reason(),
            &ExtensionError::ReplacementRejected {
                extension: EXTENSION,
            }
        );
        assert_eq!(transaction_count(&app), 0);
        assert!(app.next_quiescence_deadline().is_none());
        assert!(app.extension_restart_reason().is_none());
    }

    #[test]
    fn pending_transaction_deadline_is_visible_to_the_host_scheduler() {
        let mut app = Application::new();
        app.set_extension_transaction_timeout_for_test(Duration::from_secs(1));
        let (mut transaction, _) = begin_unpolled_reset_transaction(&mut app);

        assert!(app.next_quiescence_deadline().is_some());
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Ok(_))
        ));
        assert!(app.next_quiescence_deadline().is_none());
    }

    #[test]
    fn unrepresentable_extension_timeout_is_normalized_to_a_finite_deadline() {
        let mut app = Application::new();
        app.set_quiescence_timeout(Duration::MAX);
        app.set_extension_transaction_timeout_for_test(Duration::MAX);
        let (transaction, _) = begin_unpolled_reset_transaction(&mut app);

        forget_public_transaction(transaction);

        assert_eq!(transaction_count(&app), 1);
        let deadline = app
            .next_quiescence_deadline()
            .expect("disabling owner quiescence cannot disable the Extension terminal deadline");
        assert!(
            deadline
                <= Instant::now()
                    .checked_add(DEFAULT_EXTENSION_TRANSACTION_TIMEOUT)
                    .expect("the finite default Extension transaction timeout fits the test clock")
        );
        assert!(app.restart_reason().is_none());
    }

    #[derive(Default)]
    struct TestDispatcher;

    unsafe impl Dispatcher for TestDispatcher {
        fn dispatch_on_main_thread(&self, _task: Runnable) {}

        fn dispatch_background(&self, _task: Runnable, _priority: DispatchPriority) {}

        fn dispatch_after(&self, _delay: std::time::Duration, _task: Runnable) {}

        fn wake(&self, _window: Option<fret_core::AppWindowId>) {}

        fn exec_capabilities(&self) -> crate::ExecCapabilities {
            crate::ExecCapabilities::default()
        }
    }

    #[derive(Default)]
    struct RetainingSourceSpawner {
        drivers: Arc<Mutex<Vec<SendDriver>>>,
        reservation_sequence: AtomicUsize,
        second_abandon_events: Option<Arc<Mutex<Vec<&'static str>>>>,
    }

    impl RetainingSourceSpawner {
        fn record_second_abandon(events: Arc<Mutex<Vec<&'static str>>>) -> Self {
            Self {
                drivers: Arc::default(),
                reservation_sequence: AtomicUsize::new(0),
                second_abandon_events: Some(events),
            }
        }

        fn poll_drivers(&self) -> Vec<Poll<()>> {
            let mut drivers = self
                .drivers
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let mut pending = Vec::new();
            let mut polls = Vec::with_capacity(drivers.len());
            let waker = Waker::noop();
            let mut context = Context::from_waker(waker);
            for mut driver in std::mem::take(&mut *drivers) {
                let poll = Pin::new(&mut driver).poll(&mut context);
                if poll.is_pending() {
                    pending.push(driver);
                }
                polls.push(poll);
            }
            *drivers = pending;
            polls
        }
    }

    unsafe impl FutureSpawner for RetainingSourceSpawner {
        fn spawn_send(&self, driver: SendDriver) -> Result<(), FutureSpawnRejected<SendDriver>> {
            self.drivers
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push(driver);
            Ok(())
        }

        fn reserve_send(&self) -> Result<SendDriverPermit, FutureSpawnRejectReason> {
            let reservation = self.reservation_sequence.fetch_add(1, Ordering::SeqCst);
            let drivers = Arc::clone(&self.drivers);
            let abandon_events = self.second_abandon_events.clone();
            // SAFETY: this test executor consumes each reservation exactly once and retains every
            // submitted driver until the test polls or closes it.
            Ok(unsafe {
                SendDriverPermit::new(
                    move |driver| {
                        drivers
                            .lock()
                            .unwrap_or_else(|poisoned| poisoned.into_inner())
                            .push(driver);
                    },
                    move || {
                        if reservation == 1
                            && let Some(events) = abandon_events
                        {
                            events
                                .lock()
                                .unwrap_or_else(|poisoned| poisoned.into_inner())
                                .push("permit");
                        }
                    },
                )
            })
        }

        fn begin_close(&self) -> Result<FutureDrain, FutureDrainClaimed> {
            self.drivers
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .clear();
            Ok(Box::pin(std::future::ready(Ok(()))))
        }
    }

    struct ReapedActivationEntity {
        events: Arc<Mutex<Vec<&'static str>>>,
        restart_on_drop: Option<(
            crate::application::ApplicationLifetimeAnchor,
            RuntimeRestartReason,
        )>,
    }

    impl Drop for ReapedActivationEntity {
        fn drop(&mut self) {
            self.events
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push("reaper");
            if let Some((runtime, reason)) = self.restart_on_drop.take() {
                runtime.request_restart(reason);
            }
        }
    }

    fn extension(version: u16) -> Extension {
        extension_for(
            EXTENSION,
            "transaction-test-extension",
            ExtensionVersion::new(1, version, 0),
        )
    }

    fn extension_for(id: ExtensionId, name: &'static str, version: ExtensionVersion) -> Extension {
        ExtensionRegistrar::new(
            ExtensionManifest::new(id, name, version)
                .replacement_policy(ExtensionReplacementPolicy::Reset),
        )
        .expect("test manifest is valid")
        .finish()
    }

    fn extension_with_observable_name(
        id: ExtensionId,
        name: Arc<str>,
        version: ExtensionVersion,
    ) -> Extension {
        ExtensionRegistrar::new(
            ExtensionManifest::new(id, name, version)
                .replacement_policy(ExtensionReplacementPolicy::Reset),
        )
        .expect("test manifest is valid")
        .finish()
    }

    fn extension_with_resource() -> Extension {
        extension_with_resource_version(0, 1)
    }

    fn extension_with_resource_version(version: u16, value: u32) -> Extension {
        let manifest = ExtensionManifest::new(
            EXTENSION,
            "transaction-test-extension",
            ExtensionVersion::new(1, version, 0),
        );
        let manifest = if version > 0 {
            manifest.replacement_policy(ExtensionReplacementPolicy::Reset)
        } else {
            manifest
        };
        let mut registrar = ExtensionRegistrar::new(manifest).expect("test manifest is valid");
        registrar
            .provide_resource(
                LocalContributionKey::from_u128(0xfee2),
                ExtensionScopeTarget::App,
                RESOURCE,
                TestResource(value),
            )
            .unwrap();
        registrar.finish()
    }

    fn migration_codec(
        encode_calls: Rc<Cell<usize>>,
        decode_calls: Rc<Cell<usize>>,
    ) -> TypedResourceMigrationCodec<TestResource> {
        migration_codec_for(MIGRATABLE_RESOURCE, encode_calls, decode_calls)
    }

    fn migration_codec_for(
        resource: Resource<TestResource>,
        encode_calls: Rc<Cell<usize>>,
        decode_calls: Rc<Cell<usize>>,
    ) -> TypedResourceMigrationCodec<TestResource> {
        TypedResourceMigrationCodec::new(
            [resource.schema()],
            move |value: &TestResource| {
                encode_calls.set(encode_calls.get() + 1);
                Ok(value.0.to_le_bytes().to_vec())
            },
            move |_, payload| {
                decode_calls.set(decode_calls.get() + 1);
                let bytes: [u8; 4] = payload
                    .try_into()
                    .map_err(|_| ResourceCodecError::new("expected four Resource bytes"))?;
                Ok(TestResource(u32::from_le_bytes(bytes)))
            },
        )
    }

    fn extension_with_migratable_resource(
        version: u16,
        value: u32,
        subscription: bool,
        codec: TypedResourceMigrationCodec<TestResource>,
    ) -> Extension {
        extension_with_migratable_resource_policy(
            version,
            value,
            subscription,
            (version > 0).then_some(ExtensionReplacementPolicy::Reset),
            codec,
        )
    }

    fn extension_with_migratable_resource_policy(
        version: u16,
        value: u32,
        subscription: bool,
        policy: Option<ExtensionReplacementPolicy>,
        codec: TypedResourceMigrationCodec<TestResource>,
    ) -> Extension {
        let manifest = ExtensionManifest::new(
            EXTENSION,
            "transaction-test-extension",
            ExtensionVersion::new(1, version, 0),
        );
        let manifest = match policy {
            Some(policy) => manifest.replacement_policy(policy),
            None => manifest,
        };
        let mut registrar = ExtensionRegistrar::new(manifest).expect("test manifest is valid");
        registrar
            .provide_migratable_resource(
                LocalContributionKey::from_u128(0xfee2),
                ExtensionScopeTarget::App,
                MIGRATABLE_RESOURCE,
                TestResource(value),
                codec,
            )
            .unwrap();
        if subscription {
            registrar
                .declare_owned_capability(
                    LocalContributionKey::from_u128(0xfee3),
                    ExtensionContributionKind::Subscription,
                )
                .unwrap();
        }
        registrar.finish()
    }

    fn migrating_extension_with_v2_resource(
        value: u32,
        codec: TypedResourceMigrationCodec<TestResource>,
    ) -> Extension {
        let manifest = ExtensionManifest::new(
            EXTENSION,
            "transaction-test-extension",
            ExtensionVersion::new(1, 1, 0),
        )
        .replacement_policy(ExtensionReplacementPolicy::Migrate);
        let mut registrar = ExtensionRegistrar::new(manifest).expect("test manifest is valid");
        registrar
            .provide_migratable_resource(
                LocalContributionKey::from_u128(0xfee2),
                ExtensionScopeTarget::App,
                MIGRATABLE_RESOURCE_V2,
                TestResource(value),
                codec,
            )
            .unwrap();
        registrar.finish()
    }

    fn migrating_extension_without_codec(value: u32) -> Extension {
        let manifest = ExtensionManifest::new(
            EXTENSION,
            "transaction-test-extension",
            ExtensionVersion::new(1, 1, 0),
        )
        .replacement_policy(ExtensionReplacementPolicy::Migrate);
        let mut registrar = ExtensionRegistrar::new(manifest).expect("test manifest is valid");
        registrar
            .provide_resource(
                LocalContributionKey::from_u128(0xfee2),
                ExtensionScopeTarget::App,
                MIGRATABLE_RESOURCE,
                TestResource(value),
            )
            .unwrap();
        registrar.finish()
    }

    fn retain_external_window_ui_product(
        app: &mut Application,
        key: u128,
    ) -> (WindowUiAuthority, ScopeId, WindowUiRetention) {
        retain_external_window_ui_product_with_attribution(
            app,
            key,
            WindowUiProductAttribution::incomplete(),
        )
    }

    fn retain_external_window_ui_product_with_attribution(
        app: &mut Application,
        key: u128,
        attribution: WindowUiProductAttribution,
    ) -> (WindowUiAuthority, ScopeId, WindowUiRetention) {
        let authority = app.acquire_window_ui_authority().unwrap();
        let (window, retention) =
            retain_external_window_ui_product_under_authority(app, &authority, key, attribution);
        (authority, window, retention)
    }

    fn retain_external_window_ui_product_under_authority(
        app: &mut Application,
        authority: &WindowUiAuthority,
        key: u128,
        attribution: WindowUiProductAttribution,
    ) -> (ScopeId, WindowUiRetention) {
        let before = app.runtime().outstanding_window_ui_product_count();
        let window = app
            .create_window_scope(
                ScopeKey::from_u128(key),
                "Extension UI retention gate",
                None,
            )
            .unwrap();
        let draft = app.begin_window_publication(authority, window).unwrap();
        let prepared = app
            .prepare_window_publication(authority, draft, Vec::new())
            .unwrap();
        // SAFETY: these runtime-only tests retain no sibling product fields; each attribution is
        // built for this exact prepared publication and consumed once.
        let (prepared, retention) =
            unsafe { prepared.register_external_ui_retention_with_attribution(attribution) }
                .unwrap();
        let activation = match prepared.publish().unwrap() {
            WindowPublicationPostCommit::Ready(activation) => activation,
            WindowPublicationPostCommit::RetirementRequired(_) => {
                panic!("the first external Window UI product cannot require retirement")
            }
        };
        assert_eq!(
            activation.complete(),
            WindowSubscriptionActivationOutcome::Activated
        );
        assert_eq!(
            app.runtime().outstanding_window_ui_product_count(),
            before + 1
        );
        (window, retention)
    }

    fn begin_single_window_reconstruction(
        app: &mut Application,
        key: u128,
    ) -> (
        WindowUiAuthority,
        ScopeId,
        crate::entity::Entity<()>,
        ExtensionTransaction,
        ExtensionWindowUiReconstructionBatch,
    ) {
        let entity = app.new_entity(()).unwrap();
        let attribution = complete_extension_attribution(app, [EXTENSION]);
        let (authority, window, retention) =
            retain_external_window_ui_product_with_attribution(app, key, attribution);
        app.bind_platform_window(AppWindowId::from(KeyData::from_ffi(key as u64)), window)
            .unwrap();
        let mut transaction = begin_conditional_replace(app, extension(1));
        let mut retirement = app
            .take_extension_window_ui_retirement_request(&mut transaction)
            .unwrap()
            .expect("the complete product requires exact retirement");
        let participant = authority
            .prepare_extension_window_ui_participant(app, &mut retirement)
            .unwrap();
        retire_external_window_ui_product_for_extension(app, &mut retirement, retention);
        let retirement_proof = retirement.seal().unwrap();
        app.accept_extension_window_ui_retirement(&mut transaction, retirement_proof)
            .unwrap();
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Pending
        ));
        let request = app
            .take_extension_window_ui_reconstruction_request(&mut transaction)
            .unwrap()
            .expect("the retired product requires exact reconstruction");
        let reconstruction = participant.bind_reconstruction(request).unwrap();
        (authority, window, entity, transaction, reconstruction)
    }

    fn complete_extension_attribution(
        app: &Application,
        extensions: impl IntoIterator<Item = ExtensionId>,
    ) -> WindowUiProductAttribution {
        let mut attribution = WindowUiProductAttribution::incomplete();
        for extension in extensions {
            let owner = app.runtime().extensions.borrow().owner(extension).unwrap();
            attribution.record_extension_origin(WindowUiExtensionOrigin::new(
                extension,
                app.owner_origin(owner).unwrap(),
            ));
        }
        // SAFETY: runtime-only tests retain no sibling product fields; the listed origins are the
        // complete synthetic attribution inventory for the receipt.
        unsafe { attribution.mark_complete() };
        attribution
    }

    fn release_external_window_ui_product(
        app: &mut Application,
        authority: WindowUiAuthority,
        window: ScopeId,
        retention: WindowUiRetention,
    ) {
        app.shutdown_ui_managed_window_scopes(&authority, &[window])
            .unwrap();
        assert_eq!(
            // SAFETY: this unit test registered no external UI product fields.
            unsafe { retention.release_after_cleanup() },
            WindowUiRetentionFinish::Released
        );
        assert_eq!(app.runtime().outstanding_window_ui_product_count(), 0);
        drop(authority);
    }

    fn retire_external_window_ui_product_for_extension(
        app: &mut Application,
        request: &mut ExtensionWindowUiRetirementRequest,
        retention: WindowUiRetention,
    ) {
        let publication = retention.publication_for_test();
        let coordinate = request
            .targets()
            .iter()
            .copied()
            .find(|target| target.publication() == publication)
            .expect("the exact retirement request names the retained product");
        let target = request.take_target(coordinate).unwrap();
        let retired = app.retire_extension_window_ui_publication(target).unwrap();
        let proof = match unsafe {
            // SAFETY: these runtime-only tests retain no sibling product fields.
            retention.release_after_cleanup_for_extension_retirement(retired)
        } {
            ExtensionWindowUiRetirementFinish::Retired(proof) => proof,
            ExtensionWindowUiRetirementFinish::RestartRequired => {
                panic!("synthetic exact product retirement must produce one acknowledgement")
            }
        };
        request.accept(proof).unwrap();
    }

    fn take_synthetic_extension_window_ui_reconstruction(
        app: &mut Application,
        transaction: &mut ExtensionTransaction,
        retention: WindowUiRetention,
    ) -> ExtensionWindowUiReconstructionRequest {
        take_synthetic_extension_window_ui_reconstruction_for_products(
            app,
            transaction,
            [retention],
        )
    }

    fn take_synthetic_extension_window_ui_reconstruction_for_products(
        app: &mut Application,
        transaction: &mut ExtensionTransaction,
        retentions: impl IntoIterator<Item = WindowUiRetention>,
    ) -> ExtensionWindowUiReconstructionRequest {
        let mut retirement = app
            .take_extension_window_ui_retirement_request(transaction)
            .unwrap()
            .expect("the complete synthetic product requires exact retirement");
        for retention in retentions {
            retire_external_window_ui_product_for_extension(app, &mut retirement, retention);
        }
        let proof = retirement.seal().unwrap();
        app.accept_extension_window_ui_retirement(transaction, proof)
            .unwrap();
        assert!(matches!(
            app.poll_extension_transaction(transaction),
            Poll::Pending
        ));
        app.take_extension_window_ui_reconstruction_request(transaction)
            .unwrap()
            .expect("graph apply must issue one reconstruction request")
    }

    fn seal_synthetic_extension_window_ui_reconstruction(
        mut request: ExtensionWindowUiReconstructionRequest,
    ) -> ExtensionWindowUiReconstructionProof {
        let targets = request.targets().to_vec();
        for coordinate in targets {
            let target = request.take_target(coordinate).unwrap();
            request.accept(target.acknowledge_for_test()).unwrap();
        }
        request.seal_for_test().unwrap()
    }

    fn seal_bound_extension_window_ui_reconstruction(
        mut reconstruction: ExtensionWindowUiReconstructionBatch,
    ) -> ExtensionWindowUiReconstructionProof {
        let targets = reconstruction.targets().to_vec();
        for coordinate in targets {
            let target = reconstruction.take_target(coordinate).unwrap();
            reconstruction
                .accept(target.acknowledge_for_test())
                .unwrap();
        }
        reconstruction.seal().unwrap()
    }

    #[test]
    fn active_extension_carrier_requires_safe_point_before_replacement() {
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let before = app.extension_graph_fingerprint();
        let owner = app.runtime().extensions.borrow().owner(EXTENSION).unwrap();
        let origin = app.owner_origin(owner).unwrap();
        let active = app
            .enter_user_code(
                origin,
                CodeCarrierKind::FrameLocal,
                "extension transaction test",
            )
            .unwrap();

        let rejected = app.begin_replace_extension(extension(1)).unwrap_err();

        assert!(matches!(
            rejected.reason(),
            ExtensionError::SafePointBusy { .. }
        ));
        assert_eq!(app.extension_graph_fingerprint(), before);
        assert!(app.extension_restart_reason().is_none());
        drop(active);
    }

    #[test]
    fn replacement_with_unattributed_window_ui_products_is_restart_only_before_close() {
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let before = app.extension_graph_fingerprint();
        let revision = app.extension_graph_revision();
        let owner = app.runtime().extensions.borrow().owner(EXTENSION).unwrap();
        let (authority, window, retention) =
            retain_external_window_ui_product(&mut app, 0x3444_7101);
        let reason = ExtensionRestartReason::UnattributedWindowUiProducts {
            departing: vec![EXTENSION],
            product_count: 1,
        };

        let rejected = app.begin_replace_extension(extension(1)).unwrap_err();

        assert_eq!(
            rejected.reason(),
            &ExtensionError::RestartRequired {
                reason: reason.clone(),
            }
        );
        assert_eq!(rejected.into_extensions().len(), 1);
        assert_eq!(app.extension_restart_reason(), Some(reason));
        assert_eq!(app.extension_graph_fingerprint(), before);
        assert_eq!(app.extension_graph_revision(), revision);
        assert_eq!(app.owner_state(owner), Ok(crate::owner::OwnerState::Open));
        release_external_window_ui_product(&mut app, authority, window, retention);
    }

    #[test]
    fn uninstall_with_unattributed_window_ui_products_is_restart_only_before_close() {
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let before = app.extension_graph_fingerprint();
        let revision = app.extension_graph_revision();
        let owner = app.runtime().extensions.borrow().owner(EXTENSION).unwrap();
        let (authority, window, retention) =
            retain_external_window_ui_product(&mut app, 0x3444_7102);
        let reason = ExtensionRestartReason::UnattributedWindowUiProducts {
            departing: vec![EXTENSION],
            product_count: 1,
        };

        let error = app.begin_uninstall_extension(EXTENSION).unwrap_err();

        assert_eq!(
            error,
            ExtensionError::RestartRequired {
                reason: reason.clone(),
            }
        );
        assert_eq!(app.extension_restart_reason(), Some(reason));
        assert_eq!(app.extension_graph_fingerprint(), before);
        assert_eq!(app.extension_graph_revision(), revision);
        assert_eq!(app.owner_state(owner), Ok(crate::owner::OwnerState::Open));
        release_external_window_ui_product(&mut app, authority, window, retention);
    }

    #[test]
    fn replacement_with_exact_retained_window_ui_is_restart_only_before_close() {
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let before = app.extension_graph_fingerprint();
        let revision = app.extension_graph_revision();
        let owner = app.runtime().extensions.borrow().owner(EXTENSION).unwrap();
        let attribution = complete_extension_attribution(&app, [EXTENSION]);
        let (authority, window, retention) =
            retain_external_window_ui_product_with_attribution(&mut app, 0x3444_7105, attribution);
        let reason = ExtensionRestartReason::WindowUiReconstructionUnavailable {
            departing: vec![EXTENSION],
            product_count: 1,
        };

        let rejected = app.begin_replace_extension(extension(1)).unwrap_err();

        assert_eq!(
            rejected.reason(),
            &ExtensionError::RestartRequired {
                reason: reason.clone(),
            }
        );
        assert_eq!(rejected.into_extensions().len(), 1);
        assert_eq!(app.extension_restart_reason(), Some(reason));
        assert_eq!(app.extension_graph_fingerprint(), before);
        assert_eq!(app.extension_graph_revision(), revision);
        assert_eq!(transaction_count(&app), 0);
        assert_eq!(app.owner_state(owner), Ok(crate::owner::OwnerState::Open));
        assert_eq!(app.runtime().outstanding_window_ui_product_count(), 1);
        release_external_window_ui_product(&mut app, authority, window, retention);
    }

    #[test]
    fn uninstall_with_exact_retained_window_ui_is_restart_only_before_close() {
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let before = app.extension_graph_fingerprint();
        let revision = app.extension_graph_revision();
        let owner = app.runtime().extensions.borrow().owner(EXTENSION).unwrap();
        let attribution = complete_extension_attribution(&app, [EXTENSION]);
        let (authority, window, retention) =
            retain_external_window_ui_product_with_attribution(&mut app, 0x3444_7106, attribution);
        let reason = ExtensionRestartReason::WindowUiReconstructionUnavailable {
            departing: vec![EXTENSION],
            product_count: 1,
        };

        let rejected = app.begin_uninstall_extension(EXTENSION).unwrap_err();

        assert_eq!(
            rejected,
            ExtensionError::RestartRequired {
                reason: reason.clone(),
            }
        );
        assert_eq!(app.extension_restart_reason(), Some(reason));
        assert_eq!(app.extension_graph_fingerprint(), before);
        assert_eq!(app.extension_graph_revision(), revision);
        assert_eq!(transaction_count(&app), 0);
        assert_eq!(app.owner_state(owner), Ok(crate::owner::OwnerState::Open));
        assert_eq!(app.runtime().outstanding_window_ui_product_count(), 1);
        release_external_window_ui_product(&mut app, authority, window, retention);
    }

    #[test]
    fn replacement_with_multi_extension_window_ui_is_restart_only_before_close() {
        const OTHER: ExtensionId = ExtensionId::from_u128(0xfef4);

        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let _ = app
            .install_extension(extension_for(
                OTHER,
                "other-multi-attribution-extension",
                ExtensionVersion::new(1, 0, 0),
            ))
            .unwrap();
        let before = app.extension_graph_fingerprint();
        let revision = app.extension_graph_revision();
        let extension_owner = app.runtime().extensions.borrow().owner(EXTENSION).unwrap();
        let other_owner = app.runtime().extensions.borrow().owner(OTHER).unwrap();
        let attribution = complete_extension_attribution(&app, [OTHER, EXTENSION]);
        let (authority, window, retention) =
            retain_external_window_ui_product_with_attribution(&mut app, 0x3444_7140, attribution);
        let head = app.window_publication_head(window).unwrap();
        let reason = ExtensionRestartReason::WindowUiReconstructionUnavailable {
            departing: vec![EXTENSION],
            product_count: 1,
        };

        let rejected = app.begin_replace_extension(extension(1)).unwrap_err();

        assert_eq!(
            rejected.reason(),
            &ExtensionError::RestartRequired {
                reason: reason.clone(),
            }
        );
        assert_eq!(rejected.into_extensions().len(), 1);
        assert_eq!(app.extension_restart_reason(), Some(reason));
        assert_eq!(app.extension_graph_fingerprint(), before);
        assert_eq!(app.extension_graph_revision(), revision);
        assert_eq!(transaction_count(&app), 0);
        assert_eq!(
            app.owner_state(extension_owner),
            Ok(crate::owner::OwnerState::Open)
        );
        assert_eq!(
            app.owner_state(other_owner),
            Ok(crate::owner::OwnerState::Open)
        );
        assert_eq!(app.window_publication_head(window).unwrap(), head);
        assert_eq!(app.runtime().outstanding_window_ui_product_count(), 1);
        release_external_window_ui_product(&mut app, authority, window, retention);
    }

    #[test]
    fn uninstall_with_one_extension_across_two_windows_is_restart_only_before_close() {
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let before = app.extension_graph_fingerprint();
        let revision = app.extension_graph_revision();
        let owner = app.runtime().extensions.borrow().owner(EXTENSION).unwrap();
        let authority = app.acquire_window_ui_authority().unwrap();
        let first_attribution = complete_extension_attribution(&app, [EXTENSION]);
        let (first_window, first_retention) = retain_external_window_ui_product_under_authority(
            &mut app,
            &authority,
            0x3444_7141,
            first_attribution,
        );
        let second_attribution = complete_extension_attribution(&app, [EXTENSION]);
        let (second_window, second_retention) = retain_external_window_ui_product_under_authority(
            &mut app,
            &authority,
            0x3444_7142,
            second_attribution,
        );
        let first_head = app.window_publication_head(first_window).unwrap();
        let second_head = app.window_publication_head(second_window).unwrap();
        let reason = ExtensionRestartReason::WindowUiReconstructionUnavailable {
            departing: vec![EXTENSION],
            product_count: 2,
        };

        let rejected = app.begin_uninstall_extension(EXTENSION).unwrap_err();

        assert_eq!(
            rejected,
            ExtensionError::RestartRequired {
                reason: reason.clone(),
            }
        );
        assert_eq!(app.extension_restart_reason(), Some(reason));
        assert_eq!(app.extension_graph_fingerprint(), before);
        assert_eq!(app.extension_graph_revision(), revision);
        assert_eq!(transaction_count(&app), 0);
        assert_eq!(app.owner_state(owner), Ok(crate::owner::OwnerState::Open));
        assert_eq!(
            app.window_publication_head(first_window).unwrap(),
            first_head
        );
        assert_eq!(
            app.window_publication_head(second_window).unwrap(),
            second_head
        );
        assert_eq!(app.runtime().outstanding_window_ui_product_count(), 2);

        app.shutdown_ui_managed_window_scopes(&authority, &[first_window, second_window])
            .unwrap();
        assert_eq!(
            // SAFETY: this unit test registered no external UI product fields.
            unsafe { first_retention.release_after_cleanup() },
            WindowUiRetentionFinish::Released
        );
        assert_eq!(
            // SAFETY: this unit test registered no external UI product fields.
            unsafe { second_retention.release_after_cleanup() },
            WindowUiRetentionFinish::Released
        );
        assert_eq!(app.runtime().outstanding_window_ui_product_count(), 0);
        drop(authority);
    }

    #[test]
    fn cascade_with_exact_retained_window_ui_is_restart_only_before_close() {
        const DEPENDENT: ExtensionId = ExtensionId::from_u128(0xfef1);

        let mut app = Application::new();
        let dependent = ExtensionRegistrar::new(
            ExtensionManifest::new(
                DEPENDENT,
                "dependent-transaction-test-extension",
                ExtensionVersion::new(1, 0, 0),
            )
            .required_dependency(EXTENSION),
        )
        .unwrap()
        .finish();
        let _ = app
            .install_extensions(vec![extension(0), dependent])
            .unwrap();
        let before = app.extension_graph_fingerprint();
        let revision = app.extension_graph_revision();
        let extension_owner = app.runtime().extensions.borrow().owner(EXTENSION).unwrap();
        let dependent_owner = app.runtime().extensions.borrow().owner(DEPENDENT).unwrap();
        let attribution = complete_extension_attribution(&app, [DEPENDENT]);
        let (authority, window, retention) =
            retain_external_window_ui_product_with_attribution(&mut app, 0x3444_7107, attribution);
        let reason = ExtensionRestartReason::WindowUiReconstructionUnavailable {
            departing: vec![EXTENSION, DEPENDENT],
            product_count: 1,
        };

        let rejected = app
            .begin_uninstall_extension_cascade(EXTENSION, Cascade::Dependents)
            .unwrap_err();

        assert_eq!(
            rejected,
            ExtensionError::RestartRequired {
                reason: reason.clone(),
            }
        );
        assert_eq!(app.extension_restart_reason(), Some(reason));
        assert_eq!(app.extension_graph_fingerprint(), before);
        assert_eq!(app.extension_graph_revision(), revision);
        assert_eq!(transaction_count(&app), 0);
        assert_eq!(
            app.owner_state(extension_owner),
            Ok(crate::owner::OwnerState::Open)
        );
        assert_eq!(
            app.owner_state(dependent_owner),
            Ok(crate::owner::OwnerState::Open)
        );
        assert_eq!(app.runtime().outstanding_window_ui_product_count(), 1);
        release_external_window_ui_product(&mut app, authority, window, retention);
    }

    #[test]
    fn retained_window_ui_does_not_block_fresh_install_or_disjoint_uninstall() {
        const FRESH: ExtensionId = ExtensionId::from_u128(0xfef2);

        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let attribution = complete_extension_attribution(&app, [EXTENSION]);
        let (authority, window, retention) =
            retain_external_window_ui_product_with_attribution(&mut app, 0x3444_7108, attribution);

        let install = app
            .install_extension(extension_for(
                FRESH,
                "fresh-transaction-test-extension",
                ExtensionVersion::new(1, 0, 0),
            ))
            .unwrap();
        assert_eq!(install.installed(), &[FRESH]);

        let mut transaction = app.begin_uninstall_extension(FRESH).unwrap();
        let uninstall = match app.poll_extension_transaction(&mut transaction) {
            Poll::Ready(Ok(commit)) => commit,
            other => panic!("disjoint uninstall must complete in-process: {other:?}"),
        };

        assert_eq!(uninstall.removed(), &[FRESH]);
        assert_eq!(app.extension_restart_reason(), None);
        assert_eq!(app.runtime().outstanding_window_ui_product_count(), 1);
        release_external_window_ui_product(&mut app, authority, window, retention);
    }

    #[test]
    fn disjoint_complete_window_ui_product_does_not_block_replacement() {
        const OTHER: ExtensionId = ExtensionId::from_u128(0xfef0);
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let _ = app
            .install_extension(extension_for(
                OTHER,
                "other-transaction-test-extension",
                ExtensionVersion::new(1, 0, 0),
            ))
            .unwrap();
        let attribution = complete_extension_attribution(&app, [OTHER]);
        let (authority, window, retention) =
            retain_external_window_ui_product_with_attribution(&mut app, 0x3444_7103, attribution);

        let mut transaction = app.begin_replace_extension(extension(1)).unwrap();
        let commit = match app.poll_extension_transaction(&mut transaction) {
            Poll::Ready(Ok(commit)) => commit,
            other => panic!("disjoint complete UI products must not block replacement: {other:?}"),
        };

        assert_eq!(commit.replaced(), &[EXTENSION]);
        assert_eq!(app.extension_restart_reason(), None);
        release_external_window_ui_product(&mut app, authority, window, retention);
    }

    #[test]
    fn incomplete_product_with_known_origin_still_blocks_a_disjoint_departure() {
        const OTHER: ExtensionId = ExtensionId::from_u128(0xfef3);
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let _ = app
            .install_extension(extension_for(
                OTHER,
                "other-incomplete-attribution-extension",
                ExtensionVersion::new(1, 0, 0),
            ))
            .unwrap();
        let extension_owner = app.runtime().extensions.borrow().owner(EXTENSION).unwrap();
        let origin = app.owner_origin(extension_owner).unwrap();
        let mut attribution = WindowUiProductAttribution::incomplete();
        attribution.record_extension_origin(WindowUiExtensionOrigin::new(EXTENSION, origin));
        let (authority, window, retention) =
            retain_external_window_ui_product_with_attribution(&mut app, 0x3444_7108, attribution);
        let before = app.extension_graph_fingerprint();
        let revision = app.extension_graph_revision();
        let departing_owner = app.runtime().extensions.borrow().owner(OTHER).unwrap();
        let reason = ExtensionRestartReason::UnattributedWindowUiProducts {
            departing: vec![OTHER],
            product_count: 1,
        };

        let rejected = app
            .begin_replace_extension(extension_for(
                OTHER,
                "other-incomplete-attribution-extension",
                ExtensionVersion::new(1, 1, 0),
            ))
            .unwrap_err();

        assert_eq!(
            rejected.reason(),
            &ExtensionError::RestartRequired {
                reason: reason.clone(),
            }
        );
        assert_eq!(rejected.into_extensions().len(), 1);
        assert_eq!(app.extension_restart_reason(), Some(reason));
        assert_eq!(app.extension_graph_fingerprint(), before);
        assert_eq!(app.extension_graph_revision(), revision);
        assert_eq!(
            app.owner_state(departing_owner),
            Ok(crate::owner::OwnerState::Open)
        );
        release_external_window_ui_product(&mut app, authority, window, retention);
    }

    #[test]
    fn complete_multi_extension_product_requires_reconstruction_before_admission_reopens() {
        const OTHER: ExtensionId = ExtensionId::from_u128(0xfef1);
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let _ = app
            .install_extension(extension_for(
                OTHER,
                "other-attributed-test-extension",
                ExtensionVersion::new(1, 0, 0),
            ))
            .unwrap();
        let attribution = complete_extension_attribution(&app, [OTHER, EXTENSION, OTHER]);
        let (authority, window, retention) =
            retain_external_window_ui_product_with_attribution(&mut app, 0x3444_7104, attribution);
        let platform_window = AppWindowId::from(KeyData::from_ffi(0x3444_7104));
        app.bind_platform_window(platform_window, window).unwrap();
        let owner = app.runtime().extensions.borrow().owner(EXTENSION).unwrap();
        let mut transaction = begin_conditional_replace(&mut app, extension(1));

        assert_eq!(app.owner_state(owner), Ok(crate::owner::OwnerState::Open));
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Pending
        ));
        let mut request = app
            .take_extension_window_ui_retirement_request(&mut transaction)
            .unwrap()
            .expect("the intersecting complete product requires exact retirement");
        assert_eq!(request.departing_extensions(), &[EXTENSION]);
        assert_eq!(request.retained_extensions(), &[EXTENSION]);
        assert_eq!(request.targets().len(), 1);
        let participant = authority
            .prepare_extension_window_ui_participant(&app, &mut request)
            .unwrap();
        retire_external_window_ui_product_for_extension(&mut app, &mut request, retention);
        let proof = request.seal().unwrap();
        app.accept_extension_window_ui_retirement(&mut transaction, proof)
            .unwrap();
        assert_eq!(
            app.owner_state(owner),
            Ok(crate::owner::OwnerState::Open),
            "proof acceptance must precede owner Closing"
        );
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Pending
        ));
        assert!(
            !app.user_dispatch_open(),
            "retirement alone must not reopen ordinary dispatch"
        );
        assert_eq!(app.window_publication_head(window).unwrap(), None);
        let reconstruction = app
            .take_extension_window_ui_reconstruction_request(&mut transaction)
            .unwrap()
            .expect("graph apply must issue the matching reconstruction request");
        let reconstruction = participant.bind_reconstruction(reconstruction).unwrap();
        let proof = seal_bound_extension_window_ui_reconstruction(reconstruction);
        app.accept_extension_window_ui_reconstruction_for_test(&mut transaction, proof)
            .unwrap();
        assert!(
            !app.user_dispatch_open(),
            "proof acceptance precedes the final transaction poll"
        );
        let commit = match app.poll_extension_transaction(&mut transaction) {
            Poll::Ready(Ok(commit)) => commit,
            other => panic!("sealed reconstruction must unblock replacement: {other:?}"),
        };
        assert_eq!(commit.replaced(), &[EXTENSION]);
        assert_eq!(app.extension_restart_reason(), None);
        assert!(app.user_dispatch_open());
        assert_eq!(app.window_publication_head(window).unwrap(), None);
        assert_eq!(authority.managed_window_scopes(&app).unwrap(), vec![window]);
        assert_eq!(
            app.window_scope_for_platform_window(platform_window)
                .unwrap(),
            window
        );
        assert_eq!(
            app.platform_window_for_scope(window).unwrap(),
            platform_window
        );
        app.shutdown_ui_managed_window_scopes(&authority, &[window])
            .unwrap();
        drop(authority);
    }

    #[test]
    fn one_retirement_request_issues_only_one_window_ui_participant() {
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let attribution = complete_extension_attribution(&app, [EXTENSION]);
        let (authority, window, retention) =
            retain_external_window_ui_product_with_attribution(&mut app, 0x3444_7130, attribution);
        app.bind_platform_window(AppWindowId::from(KeyData::from_ffi(0x3444_7130)), window)
            .unwrap();
        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let mut request = app
            .take_extension_window_ui_retirement_request(&mut transaction)
            .unwrap()
            .expect("the intersecting product requires exact retirement");

        let participant = authority
            .prepare_extension_window_ui_participant(&app, &mut request)
            .unwrap();
        assert_eq!(participant.windows().len(), 1);
        assert!(matches!(
            authority.prepare_extension_window_ui_participant(&app, &mut request),
            Err(WindowPublicationError::ExtensionWindowUiParticipantMismatch)
        ));
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::WindowUiRetirementIncomplete {
                departing: vec![EXTENSION],
                product_count: 1,
            })
        );

        drop(participant);
        drop(request);
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        release_external_window_ui_product(&mut app, authority, window, retention);
    }

    #[test]
    fn exact_reconstruction_candidate_reads_the_post_apply_resource_without_reopening_dispatch() {
        let mut app = Application::new();
        let _ = app
            .install_extension(extension_with_resource_version(0, 1))
            .unwrap();
        let entity = app.new_entity(()).unwrap();
        let dependency = app.new_entity(41_u32).unwrap();
        let attribution = complete_extension_attribution(&app, [EXTENSION]);
        let (authority, window, retention) =
            retain_external_window_ui_product_with_attribution(&mut app, 0x3444_7120, attribution);
        let platform_window = AppWindowId::from(KeyData::from_ffi(0x3444_7120));
        app.bind_platform_window(platform_window, window).unwrap();
        let ordinary_draft = app.begin_window_publication(&authority, window).unwrap();
        let ordinary_placement = app
            .create_view_placement(&ordinary_draft, entity.id())
            .unwrap();
        let mut ordinary_attempt = app
            .begin_view_render(&ordinary_draft, ordinary_placement)
            .unwrap();
        let mut transaction =
            begin_conditional_replace(&mut app, extension_with_resource_version(1, 2));
        let mut request = take_synthetic_extension_window_ui_reconstruction(
            &mut app,
            &mut transaction,
            retention,
        );

        assert!(!app.user_dispatch_open());
        assert!(matches!(
            app.begin_window_publication(&authority, window),
            Err(crate::window_publication::WindowPublicationError::Runtime(
                RuntimeEntryError::ExtensionClosing
            ))
        ));
        assert!(matches!(
            ordinary_attempt.read_resource(RESOURCE, |value| value.0),
            Err(crate::window_publication::WindowPublicationError::Runtime(
                RuntimeEntryError::ExtensionClosing
            ))
        ));
        assert!(matches!(
            ordinary_attempt.read_entity(&dependency, |value| *value),
            Err(crate::window_publication::WindowPublicationError::Runtime(
                RuntimeEntryError::ExtensionClosing
            ))
        ));
        assert!(matches!(
            ordinary_attempt.owner_reader().read::<(), _>(|_| ()),
            Err(crate::window_publication::WindowPublicationError::Runtime(
                RuntimeEntryError::ExtensionClosing
            ))
        ));
        drop(ordinary_attempt);
        drop(ordinary_draft);
        let coordinate = request.targets()[0];
        let target = request.take_target(coordinate).unwrap();
        let draft = app
            .begin_extension_window_ui_reconstruction_publication(&authority, target)
            .unwrap();
        let placement = app.create_view_placement(&draft, entity.id()).unwrap();
        let mut stale_attempt = app.begin_view_render(&draft, placement).unwrap();
        let mut attempt = app.begin_view_render(&draft, placement).unwrap();
        assert_eq!(
            attempt.read_entity(&dependency, |value| *value).unwrap(),
            41
        );
        assert_eq!(attempt.read_resource(RESOURCE, |value| value.0).unwrap(), 2);
        let candidate = app
            .prepare_extension_window_ui_reconstruction_publication(
                &authority,
                draft,
                vec![attempt.seal()],
            )
            .unwrap();
        let candidate_id = candidate.id();

        assert_eq!(candidate.window_scope(), window);
        assert_eq!(app.window_publication_head(window).unwrap(), None);
        assert!(matches!(
            stale_attempt.read_resource(RESOURCE, |value| value.0),
            Err(crate::window_publication::WindowPublicationError::DraftAlreadyConsumed {
                publication
            }) if publication == candidate_id
        ));
        drop(stale_attempt);
        assert!(
            app.runtime()
                .window_publications
                .borrow()
                .contains_publication(candidate_id)
        );
        assert!(!app.user_dispatch_open());

        drop(candidate);
        assert!(
            !app.runtime()
                .window_publications
                .borrow()
                .contains_publication(candidate_id)
        );
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::WindowUiReconstructionIncomplete {
                departing: vec![EXTENSION],
                product_count: 1,
            })
        );
        drop(request);
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        app.shutdown_ui_managed_window_scopes(&authority, &[window])
            .unwrap();
        drop(authority);
        drop(dependency);
        drop(entity);
    }

    #[test]
    fn reconstruction_source_activation_rechecks_the_exact_gate_after_the_final_reaper() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let spawner = Arc::new(RetainingSourceSpawner::default());
        let mut app =
            Application::new_with_execution_ports(Arc::new(TestDispatcher), spawner.clone());
        let _ = app.install_extension(extension(0)).unwrap();
        let entity = app.new_entity(()).unwrap();
        let attribution = complete_extension_attribution(&app, [EXTENSION]);
        let (authority, window, retention) =
            retain_external_window_ui_product_with_attribution(&mut app, 0x3444_7138, attribution);
        let platform_window = AppWindowId::from(KeyData::from_ffi(0x3444_7138));
        app.bind_platform_window(platform_window, window).unwrap();
        let reaped = app
            .new_entity(ReapedActivationEntity {
                events: Arc::clone(&events),
                restart_on_drop: Some((
                    app.lifetime_anchor(),
                    RuntimeRestartReason::UiWindowShutdownPanicked { window },
                )),
            })
            .unwrap();

        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let mut retirement = app
            .take_extension_window_ui_retirement_request(&mut transaction)
            .unwrap()
            .expect("the complete product requires exact retirement");
        let participant = authority
            .prepare_extension_window_ui_participant(&app, &mut retirement)
            .unwrap();
        retire_external_window_ui_product_for_extension(&mut app, &mut retirement, retention);
        let retirement_proof = retirement.seal().unwrap();
        app.accept_extension_window_ui_retirement(&mut transaction, retirement_proof)
            .unwrap();
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Pending
        ));
        let request = app
            .take_extension_window_ui_reconstruction_request(&mut transaction)
            .unwrap()
            .expect("the retired product requires exact reconstruction");
        let mut reconstruction = participant.bind_reconstruction(request).unwrap();
        let target = reconstruction
            .take_target(reconstruction.targets()[0])
            .unwrap();
        let draft = app
            .begin_extension_window_ui_reconstruction_publication(&authority, target)
            .unwrap();
        let publication = draft.id();
        let placement = app.create_view_placement(&draft, entity.id()).unwrap();
        let attempt = app.begin_view_render(&draft, placement).unwrap();
        let receivers = Rc::new(RefCell::new(Vec::<SourceReceiver>::new()));
        let activation_receivers = Rc::clone(&receivers);
        let pending = attempt.window_subscription(
            WindowSubscriptionKey::new("post-reap-gate"),
            SourceDescriptor::new(
                SourceKindId::from_u128(0x3444_7138),
                1,
                SourceDriverKind::Send,
                Arc::<[u8]>::from([]),
            ),
            move |activation| {
                let activated = activation
                    .into_send()?
                    .submit_unregister(|| async { Ok(()) })?;
                activation_receivers.borrow_mut().push(activated.receiver());
                drop(reaped);
                Ok(activated.finish())
            },
            |_value: &mut (), _payload, _cx| Ok(()),
        );
        let mut candidate = app
            .prepare_extension_window_ui_reconstruction_publication_with_handlers_and_subscriptions(
                &authority,
                draft,
                vec![attempt.seal()],
                Vec::new(),
                vec![pending],
            )
            .unwrap();
        let mut candidate_attribution = candidate.take_external_ui_product_attribution().unwrap();
        // SAFETY: this runtime-only test models a sibling product with no code-bearing fields.
        unsafe { candidate_attribution.mark_complete() };
        // SAFETY: the complete attribution belongs to this exact inactive candidate.
        let (candidate, replacement_retention) = unsafe {
            candidate.register_external_ui_retention_with_attribution(candidate_attribution)
        }
        .unwrap();
        let committed = {
            let candidates = [&candidate];
            let admission = app
                .admit_extension_window_ui_reconstruction_publications(&reconstruction, &candidates)
                .unwrap();
            // SAFETY: the exact candidate remains live and unchanged until the immediate publish.
            let commit = unsafe { admission.reserve_head_commit(&app, &candidates) }.unwrap();
            // SAFETY: this runtime-only test models the already-inserted sibling product through
            // its retained receipt, and publishes the exact candidate reserved above.
            unsafe { commit.publish(vec![candidate]) }
        };

        let failed_publication = match committed.activate_sources(&mut app) {
            Ok(_) => panic!("a post-activation gate failure must not produce Activated"),
            Err(publication) => publication,
        };

        assert_eq!(failed_publication, publication);
        assert_eq!(
            app.window_publication_head(window).unwrap(),
            Some(publication)
        );
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::UiWindowShutdownPanicked { window })
        );
        assert_eq!(
            events
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .as_slice(),
            ["reaper"]
        );
        let receiver = receivers.borrow()[0].clone();
        let payload = Arc::<[u8]>::from([1_u8]);
        let error = receiver.submit(payload.clone()).unwrap_err();
        assert_eq!(error.kind(), SourceSubmitErrorKind::Closed);
        assert!(Arc::ptr_eq(&error.into_payload(), &payload));
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        assert_eq!(spawner.poll_drivers(), vec![Poll::Ready(())]);
        drop(reconstruction);
        release_external_window_ui_product(&mut app, authority, window, replacement_retention);
        drop(entity);
    }

    #[test]
    fn missing_later_reconstruction_activation_releases_its_permit_before_final_reaping() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let spawner = Arc::new(RetainingSourceSpawner::record_second_abandon(Arc::clone(
            &events,
        )));
        let mut app =
            Application::new_with_execution_ports(Arc::new(TestDispatcher), spawner.clone());
        let _ = app.install_extension(extension(0)).unwrap();
        let reaped = app
            .new_entity(ReapedActivationEntity {
                events: Arc::clone(&events),
                restart_on_drop: None,
            })
            .unwrap();
        let (authority, window, entity, mut transaction, mut reconstruction) =
            begin_single_window_reconstruction(&mut app, 0x3444_7139);
        let target = reconstruction
            .take_target(reconstruction.targets()[0])
            .unwrap();
        let draft = app
            .begin_extension_window_ui_reconstruction_publication(&authority, target)
            .unwrap();
        let publication = draft.id();
        let placement = app.create_view_placement(&draft, entity.id()).unwrap();
        let attempt = app.begin_view_render(&draft, placement).unwrap();
        let runtime = Rc::downgrade(app.runtime());
        let receivers = Rc::new(RefCell::new(Vec::<SourceReceiver>::new()));
        let activation_receivers = Rc::clone(&receivers);
        let first = attempt.window_subscription(
            WindowSubscriptionKey::new("first-post-reap-source"),
            SourceDescriptor::new(
                SourceKindId::from_u128(0x3444_7139),
                1,
                SourceDriverKind::Send,
                Arc::<[u8]>::from([1_u8]),
            ),
            move |activation| {
                let activated = activation
                    .into_send()?
                    .submit_unregister(|| async { Ok(()) })?;
                activation_receivers.borrow_mut().push(activated.receiver());
                drop(reaped);
                assert!(
                    runtime
                        .upgrade()
                        .expect("the reconstruction runtime remains live")
                        .abort_prepared_window_subscription_source_at_for_test(
                            window,
                            publication,
                            1,
                        )
                );
                Ok(activated.finish())
            },
            |_value: &mut (), _payload, _cx| Ok(()),
        );
        let second = attempt.window_subscription(
            WindowSubscriptionKey::new("second-post-reap-source"),
            SourceDescriptor::new(
                SourceKindId::from_u128(0x3444_7139),
                1,
                SourceDriverKind::Send,
                Arc::<[u8]>::from([2_u8]),
            ),
            |_activation| panic!("the missing second source must not activate"),
            |_value: &mut (), _payload, _cx| Ok(()),
        );
        let mut candidate = app
            .prepare_extension_window_ui_reconstruction_publication_with_handlers_and_subscriptions(
                &authority,
                draft,
                vec![attempt.seal()],
                Vec::new(),
                vec![first, second],
            )
            .unwrap();
        let mut candidate_attribution = candidate.take_external_ui_product_attribution().unwrap();
        // SAFETY: this runtime-only test models a sibling product with no code-bearing fields.
        unsafe { candidate_attribution.mark_complete() };
        // SAFETY: the complete attribution belongs to this exact inactive candidate.
        let (candidate, replacement_retention) = unsafe {
            candidate.register_external_ui_retention_with_attribution(candidate_attribution)
        }
        .unwrap();
        let committed = {
            let candidates = [&candidate];
            let admission = app
                .admit_extension_window_ui_reconstruction_publications(&reconstruction, &candidates)
                .unwrap();
            // SAFETY: the exact candidate remains live and unchanged until the immediate publish.
            let commit = unsafe { admission.reserve_head_commit(&app, &candidates) }.unwrap();
            // SAFETY: the retained receipt models the sibling product already inserted beside the
            // exact candidate reserved above.
            unsafe { commit.publish(vec![candidate]) }
        };

        let failed_publication = match committed.activate_sources(&mut app) {
            Ok(_) => panic!("the missing later source must fail the complete activation batch"),
            Err(publication) => publication,
        };

        assert_eq!(failed_publication, publication);
        assert_eq!(spawner.reservation_sequence.load(Ordering::SeqCst), 2);
        assert_eq!(
            events
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .as_slice(),
            ["permit", "reaper"]
        );
        assert_eq!(
            app.window_publication_head(window).unwrap(),
            Some(publication)
        );
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::UiPlacementWorkFailed)
        );
        let receiver = receivers.borrow()[0].clone();
        let payload = Arc::<[u8]>::from([1_u8]);
        let error = receiver.submit(payload.clone()).unwrap_err();
        assert_eq!(error.kind(), SourceSubmitErrorKind::Closed);
        assert!(Arc::ptr_eq(&error.into_payload(), &payload));
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        assert_eq!(spawner.poll_drivers(), vec![Poll::Ready(())]);
        drop(reconstruction);
        release_external_window_ui_product(&mut app, authority, window, replacement_retention);
        drop(entity);
    }

    #[test]
    fn inactive_reconstruction_ui_retention_releases_before_runtime_candidate_abort() {
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let entity = app.new_entity(()).unwrap();
        let attribution = complete_extension_attribution(&app, [EXTENSION]);
        let (authority, window, retention) =
            retain_external_window_ui_product_with_attribution(&mut app, 0x3444_7133, attribution);
        app.bind_platform_window(AppWindowId::from(KeyData::from_ffi(0x3444_7133)), window)
            .unwrap();
        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let mut reconstruction = take_synthetic_extension_window_ui_reconstruction(
            &mut app,
            &mut transaction,
            retention,
        );
        let extension_origin = app.owner_origin(opening_owner(&app, &transaction)).unwrap();
        let target = reconstruction
            .take_target(reconstruction.targets()[0])
            .unwrap();
        let draft = app
            .begin_extension_window_ui_reconstruction_publication(&authority, target)
            .unwrap();
        let publication = draft.id();
        let placement = app.create_view_placement(&draft, entity.id()).unwrap();
        let attempt = app.begin_view_render(&draft, placement).unwrap();
        let mut candidate = app
            .prepare_extension_window_ui_reconstruction_publication(
                &authority,
                draft,
                vec![attempt.seal()],
            )
            .unwrap();
        let mut candidate_attribution = candidate.take_external_ui_product_attribution().unwrap();
        candidate_attribution
            .record_extension_origin(WindowUiExtensionOrigin::new(EXTENSION, extension_origin));
        let extension_carriers_before = app.census().count(
            extension_origin,
            crate::census::CodeCarrierKind::ExternalRegistration,
        );
        // SAFETY: this runtime-only test models one exhaustively audited Extension-origin sibling
        // field plus the exact receipt returned below.
        unsafe { candidate_attribution.mark_complete() };
        // SAFETY: the attribution belongs to this exact inactive candidate, and the receipt stays
        // linear until the explicit unpublished cleanup request is consumed.
        let (mut candidate, retention) = unsafe {
            candidate.register_external_ui_retention_with_attribution(candidate_attribution)
        }
        .unwrap();

        assert_eq!(app.runtime().outstanding_window_ui_product_count(), 1);
        assert_eq!(retention.extension_carriers_for_test().len(), 1);
        assert_eq!(
            app.census().count(
                extension_origin,
                crate::census::CodeCarrierKind::ExternalRegistration,
            ),
            extension_carriers_before + 1
        );
        assert_eq!(app.window_publication_head(window).unwrap(), None);
        let request = candidate.take_unpublished_ui_cleanup_request().unwrap();
        // SAFETY: this runtime-only test has destroyed its synthetic Extension-origin sibling
        // field; consuming the receipt models completed sibling destruction before runtime abort.
        let proof = match unsafe { retention.release_after_unpublished_cleanup(request) } {
            crate::window_publication::UnpublishedWindowUiCleanupFinish::Cleaned(proof) => proof,
            crate::window_publication::UnpublishedWindowUiCleanupFinish::RestartRequired => {
                panic!("clean inactive UI retention must release")
            }
        };
        assert_eq!(
            app.census().count(
                extension_origin,
                crate::census::CodeCarrierKind::ExternalRegistration,
            ),
            extension_carriers_before
        );
        candidate.abort_after_unpublished_ui_cleanup(proof).unwrap();

        assert_eq!(app.runtime().outstanding_window_ui_product_count(), 0);
        assert_eq!(app.window_publication_head(window).unwrap(), None);
        assert!(
            !app.runtime()
                .window_publications
                .borrow()
                .contains_publication(publication)
        );
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::WindowUiReconstructionIncomplete {
                departing: vec![EXTENSION],
                product_count: 1,
            })
        );
        drop(reconstruction);
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        app.shutdown_ui_managed_window_scopes(&authority, &[window])
            .unwrap();
        drop(authority);
        drop(entity);
    }

    #[test]
    fn inactive_reconstruction_ui_retention_proof_loss_falls_back_to_generic_failure() {
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let entity = app.new_entity(()).unwrap();
        let attribution = complete_extension_attribution(&app, [EXTENSION]);
        let (authority, window, retention) =
            retain_external_window_ui_product_with_attribution(&mut app, 0x3444_7137, attribution);
        app.bind_platform_window(AppWindowId::from(KeyData::from_ffi(0x3444_7137)), window)
            .unwrap();
        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let mut reconstruction = take_synthetic_extension_window_ui_reconstruction(
            &mut app,
            &mut transaction,
            retention,
        );
        let target = reconstruction
            .take_target(reconstruction.targets()[0])
            .unwrap();
        let draft = app
            .begin_extension_window_ui_reconstruction_publication(&authority, target)
            .unwrap();
        let publication = draft.id();
        let placement = app.create_view_placement(&draft, entity.id()).unwrap();
        let attempt = app.begin_view_render(&draft, placement).unwrap();
        let mut candidate = app
            .prepare_extension_window_ui_reconstruction_publication(
                &authority,
                draft,
                vec![attempt.seal()],
            )
            .unwrap();
        let mut candidate_attribution = candidate.take_external_ui_product_attribution().unwrap();
        // SAFETY: this runtime-only test models one exhaustively audited sibling product.
        unsafe { candidate_attribution.mark_complete() };
        // SAFETY: the attribution belongs to this exact inactive candidate.
        let (mut candidate, retention) = unsafe {
            candidate.register_external_ui_retention_with_attribution(candidate_attribution)
        }
        .unwrap();
        let request = candidate.take_unpublished_ui_cleanup_request().unwrap();
        // SAFETY: this synthetic sibling has no remaining code-bearing fields.
        let proof = match unsafe { retention.release_after_unpublished_cleanup(request) } {
            crate::window_publication::UnpublishedWindowUiCleanupFinish::Cleaned(proof) => proof,
            crate::window_publication::UnpublishedWindowUiCleanupFinish::RestartRequired => {
                panic!("clean inactive UI retention must release")
            }
        };

        assert_eq!(app.runtime().outstanding_window_ui_product_count(), 0);
        drop(proof);
        drop(candidate);

        assert_eq!(app.runtime().outstanding_window_ui_product_count(), 0);
        assert!(
            !app.runtime()
                .window_publications
                .borrow()
                .contains_publication(publication)
        );
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::Extension(
                ExtensionRestartReason::WindowUiReconstructionIncomplete {
                    departing: vec![EXTENSION],
                    product_count: 1,
                }
            ))
        );
        drop(reconstruction);
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        app.shutdown_ui_managed_window_scopes(&authority, &[window])
            .unwrap();
        drop(authority);
        drop(entity);
    }

    #[test]
    fn abandoned_inactive_reconstruction_ui_retention_keeps_its_named_blocker() {
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let entity = app.new_entity(()).unwrap();
        let attribution = complete_extension_attribution(&app, [EXTENSION]);
        let (authority, window, retention) =
            retain_external_window_ui_product_with_attribution(&mut app, 0x3444_7134, attribution);
        app.bind_platform_window(AppWindowId::from(KeyData::from_ffi(0x3444_7134)), window)
            .unwrap();
        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let mut reconstruction = take_synthetic_extension_window_ui_reconstruction(
            &mut app,
            &mut transaction,
            retention,
        );
        let target = reconstruction
            .take_target(reconstruction.targets()[0])
            .unwrap();
        let draft = app
            .begin_extension_window_ui_reconstruction_publication(&authority, target)
            .unwrap();
        let publication = draft.id();
        let placement = app.create_view_placement(&draft, entity.id()).unwrap();
        let attempt = app.begin_view_render(&draft, placement).unwrap();
        let mut candidate = app
            .prepare_extension_window_ui_reconstruction_publication(
                &authority,
                draft,
                vec![attempt.seal()],
            )
            .unwrap();
        let mut candidate_attribution = candidate.take_external_ui_product_attribution().unwrap();
        // SAFETY: this runtime-only test models one exhaustively audited sibling product.
        unsafe { candidate_attribution.mark_complete() };
        // SAFETY: the attribution belongs to this exact inactive candidate.
        let (mut candidate, retention) = unsafe {
            candidate.register_external_ui_retention_with_attribution(candidate_attribution)
        }
        .unwrap();
        let request = candidate.take_unpublished_ui_cleanup_request().unwrap();

        let dropped = app.runtime().with_runtime_gate_borrowed_for_test(|| {
            catch_unwind(AssertUnwindSafe(|| {
                drop(candidate);
                drop(request);
                drop(retention);
            }))
        });

        assert!(dropped.is_ok());
        assert_eq!(app.runtime().outstanding_window_ui_product_count(), 1);
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::UiPublicationRetirementFailed {
                window,
                publication,
            })
        );
        drop(reconstruction);
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        drop(app);
        drop(authority);
        drop(entity);
    }

    #[test]
    fn later_unpublished_ui_retention_fault_precedes_deferred_batch_failure() {
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let first_entity = app.new_entity(()).unwrap();
        let second_entity = app.new_entity(()).unwrap();
        let authority = app.acquire_window_ui_authority().unwrap();
        let first_attribution = complete_extension_attribution(&app, [EXTENSION]);
        let (first_window, first_retention) = retain_external_window_ui_product_under_authority(
            &mut app,
            &authority,
            0x3444_7135,
            first_attribution,
        );
        let second_attribution = complete_extension_attribution(&app, [EXTENSION]);
        let (second_window, second_retention) = retain_external_window_ui_product_under_authority(
            &mut app,
            &authority,
            0x3444_7136,
            second_attribution,
        );
        app.bind_platform_window(
            AppWindowId::from(KeyData::from_ffi(0x3444_7135)),
            first_window,
        )
        .unwrap();
        app.bind_platform_window(
            AppWindowId::from(KeyData::from_ffi(0x3444_7136)),
            second_window,
        )
        .unwrap();
        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let mut retirement = app
            .take_extension_window_ui_retirement_request(&mut transaction)
            .unwrap()
            .expect("both complete products require exact retirement");
        let participant = authority
            .prepare_extension_window_ui_participant(&app, &mut retirement)
            .unwrap();
        retire_external_window_ui_product_for_extension(&mut app, &mut retirement, first_retention);
        retire_external_window_ui_product_for_extension(
            &mut app,
            &mut retirement,
            second_retention,
        );
        let retirement_proof = retirement.seal().unwrap();
        app.accept_extension_window_ui_retirement(&mut transaction, retirement_proof)
            .unwrap();
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Pending
        ));
        let request = app
            .take_extension_window_ui_reconstruction_request(&mut transaction)
            .unwrap()
            .expect("both retired products require reconstruction");
        let mut request = participant.bind_reconstruction(request).unwrap();
        let first_coordinate = request
            .targets()
            .iter()
            .copied()
            .find(|coordinate| coordinate.window() == first_window)
            .unwrap();
        let second_coordinate = request
            .targets()
            .iter()
            .copied()
            .find(|coordinate| coordinate.window() == second_window)
            .unwrap();

        let first_target = request.take_target(first_coordinate).unwrap();
        let first_draft = app
            .begin_extension_window_ui_reconstruction_publication(&authority, first_target)
            .unwrap();
        let first_placement = app
            .create_view_placement(&first_draft, first_entity.id())
            .unwrap();
        let first_attempt = app
            .begin_view_render(&first_draft, first_placement)
            .unwrap();
        let mut first_candidate = app
            .prepare_extension_window_ui_reconstruction_publication(
                &authority,
                first_draft,
                vec![first_attempt.seal()],
            )
            .unwrap();
        let mut first_candidate_attribution = first_candidate
            .take_external_ui_product_attribution()
            .unwrap();
        // SAFETY: this runtime-only test models an exhaustively audited sibling product with no
        // retained field beyond its exact receipt.
        unsafe { first_candidate_attribution.mark_complete() };
        // SAFETY: the complete attribution belongs to this exact inactive candidate.
        let (mut first_candidate, first_candidate_retention) = unsafe {
            first_candidate
                .register_external_ui_retention_with_attribution(first_candidate_attribution)
        }
        .unwrap();
        let first_cleanup = first_candidate
            .take_unpublished_ui_cleanup_request()
            .unwrap();

        let second_target = request.take_target(second_coordinate).unwrap();
        let second_draft = app
            .begin_extension_window_ui_reconstruction_publication(&authority, second_target)
            .unwrap();
        let second_publication = second_draft.id();
        let second_placement = app
            .create_view_placement(&second_draft, second_entity.id())
            .unwrap();
        let second_attempt = app
            .begin_view_render(&second_draft, second_placement)
            .unwrap();
        let mut second_candidate = app
            .prepare_extension_window_ui_reconstruction_publication(
                &authority,
                second_draft,
                vec![second_attempt.seal()],
            )
            .unwrap();
        let mut second_candidate_attribution = second_candidate
            .take_external_ui_product_attribution()
            .unwrap();
        // SAFETY: this runtime-only test models an exhaustively audited sibling product with no
        // retained field beyond its exact receipt.
        unsafe { second_candidate_attribution.mark_complete() };
        // SAFETY: the complete attribution belongs to this exact inactive candidate.
        let (mut second_candidate, second_candidate_retention) = unsafe {
            second_candidate
                .register_external_ui_retention_with_attribution(second_candidate_attribution)
        }
        .unwrap();
        let second_cleanup = second_candidate
            .take_unpublished_ui_cleanup_request()
            .unwrap();

        assert_eq!(app.runtime().outstanding_window_ui_product_count(), 2);
        assert_eq!(app.window_publication_head(first_window).unwrap(), None);
        assert_eq!(app.window_publication_head(second_window).unwrap(), None);
        drop(request);
        assert_eq!(app.restart_reason(), None);

        let first_proof = match unsafe {
            first_candidate_retention.release_after_unpublished_cleanup(first_cleanup)
        } {
            crate::window_publication::UnpublishedWindowUiCleanupFinish::Cleaned(proof) => proof,
            crate::window_publication::UnpublishedWindowUiCleanupFinish::RestartRequired => {
                panic!("the first inactive sibling must cleanly abort")
            }
        };
        first_candidate
            .abort_after_unpublished_ui_cleanup(first_proof)
            .unwrap();
        assert_eq!(app.runtime().outstanding_window_ui_product_count(), 1);
        assert_eq!(app.restart_reason(), None);

        drop(second_cleanup);
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::UiPublicationRetirementFailed {
                window: second_window,
                publication: second_publication,
            })
        );
        drop(second_candidate_retention);
        drop(second_candidate);

        assert_eq!(app.runtime().outstanding_window_ui_product_count(), 1);
        assert_eq!(app.window_publication_head(first_window).unwrap(), None);
        assert_eq!(app.window_publication_head(second_window).unwrap(), None);
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::UiPublicationRetirementFailed {
                window: second_window,
                publication: second_publication,
            })
        );
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        drop(app);
        drop(authority);
        drop(first_entity);
        drop(second_entity);
    }

    #[test]
    fn multiple_reconstruction_candidates_can_coexist_without_publishing_any_head() {
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let first_entity = app.new_entity(()).unwrap();
        let second_entity = app.new_entity(()).unwrap();
        let authority = app.acquire_window_ui_authority().unwrap();
        let first_attribution = complete_extension_attribution(&app, [EXTENSION]);
        let (first_window, first_retention) = retain_external_window_ui_product_under_authority(
            &mut app,
            &authority,
            0x3444_7121,
            first_attribution,
        );
        let second_attribution = complete_extension_attribution(&app, [EXTENSION]);
        let (second_window, second_retention) = retain_external_window_ui_product_under_authority(
            &mut app,
            &authority,
            0x3444_7122,
            second_attribution,
        );
        app.bind_platform_window(
            AppWindowId::from(KeyData::from_ffi(0x3444_7121)),
            first_window,
        )
        .unwrap();
        app.bind_platform_window(
            AppWindowId::from(KeyData::from_ffi(0x3444_7122)),
            second_window,
        )
        .unwrap();
        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let mut retirement = app
            .take_extension_window_ui_retirement_request(&mut transaction)
            .unwrap()
            .expect("both complete products require exact retirement");
        let participant = authority
            .prepare_extension_window_ui_participant(&app, &mut retirement)
            .unwrap();
        retire_external_window_ui_product_for_extension(&mut app, &mut retirement, first_retention);
        retire_external_window_ui_product_for_extension(
            &mut app,
            &mut retirement,
            second_retention,
        );
        let retirement_proof = retirement.seal().unwrap();
        app.accept_extension_window_ui_retirement(&mut transaction, retirement_proof)
            .unwrap();
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Pending
        ));
        let request = app
            .take_extension_window_ui_reconstruction_request(&mut transaction)
            .unwrap()
            .expect("both retired products require reconstruction");
        let mut request = participant.bind_reconstruction(request).unwrap();
        let targets = request.targets().to_vec();
        assert_eq!(targets.len(), 2);

        let mut candidates = Vec::new();
        for coordinate in targets {
            let entity = if coordinate.window() == first_window {
                &first_entity
            } else {
                &second_entity
            };
            let target = request.take_target(coordinate).unwrap();
            let draft = app
                .begin_extension_window_ui_reconstruction_publication(&authority, target)
                .unwrap();
            let placement = app.create_view_placement(&draft, entity.id()).unwrap();
            let attempt = app.begin_view_render(&draft, placement).unwrap();
            let candidate = app
                .prepare_extension_window_ui_reconstruction_publication(
                    &authority,
                    draft,
                    vec![attempt.seal()],
                )
                .unwrap();
            assert_eq!(
                app.window_publication_head(coordinate.window()).unwrap(),
                None
            );
            candidates.push(candidate);
        }

        assert_eq!(candidates.len(), 2);
        assert_eq!(app.window_publication_head(first_window).unwrap(), None);
        assert_eq!(app.window_publication_head(second_window).unwrap(), None);
        for candidate in &candidates {
            assert!(
                app.runtime()
                    .window_publications
                    .borrow()
                    .contains_publication(candidate.id())
            );
        }
        let candidate_ids = candidates
            .iter()
            .map(|candidate| candidate.id())
            .collect::<Vec<_>>();
        drop(candidates);
        for candidate in candidate_ids {
            assert!(
                !app.runtime()
                    .window_publications
                    .borrow()
                    .contains_publication(candidate)
            );
        }
        assert_eq!(app.window_publication_head(first_window).unwrap(), None);
        assert_eq!(app.window_publication_head(second_window).unwrap(), None);
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::WindowUiReconstructionIncomplete {
                departing: vec![EXTENSION],
                product_count: 2,
            })
        );
        drop(request);
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        app.shutdown_ui_managed_window_scopes(&authority, &[first_window, second_window])
            .unwrap();
        drop(authority);
        drop(first_entity);
        drop(second_entity);
    }

    #[test]
    fn foreign_application_rejects_the_linear_reconstruction_target_and_fails_its_origin() {
        let mut origin = Application::new();
        let _ = origin.install_extension(extension(0)).unwrap();
        let attribution = complete_extension_attribution(&origin, [EXTENSION]);
        let (origin_authority, origin_window, retention) =
            retain_external_window_ui_product_with_attribution(
                &mut origin,
                0x3444_7123,
                attribution,
            );
        origin
            .bind_platform_window(
                AppWindowId::from(KeyData::from_ffi(0x3444_7123)),
                origin_window,
            )
            .unwrap();
        let mut transaction = begin_conditional_replace(&mut origin, extension(1));
        let mut request = take_synthetic_extension_window_ui_reconstruction(
            &mut origin,
            &mut transaction,
            retention,
        );
        let target = request.take_target(request.targets()[0]).unwrap();

        let mut foreign = Application::new();
        let foreign_authority = foreign.acquire_window_ui_authority().unwrap();
        assert!(
            foreign
                .begin_extension_window_ui_reconstruction_publication(&foreign_authority, target,)
                .is_err()
        );

        assert_eq!(
            origin.extension_restart_reason(),
            Some(ExtensionRestartReason::WindowUiReconstructionIncomplete {
                departing: vec![EXTENSION],
                product_count: 1,
            })
        );
        assert_eq!(foreign.extension_restart_reason(), None);
        assert!(foreign.user_dispatch_open());
        drop(request);
        assert!(matches!(
            origin.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        origin
            .shutdown_ui_managed_window_scopes(&origin_authority, &[origin_window])
            .unwrap();
        drop(origin_authority);
        drop(foreign_authority);
    }

    #[test]
    fn pending_handler_cleanup_fault_precedes_generic_reconstruction_failure() {
        const KIND: crate::window_publication::WindowHandlerKindId =
            crate::window_publication::WindowHandlerKindId::from_u128(0x3444_7124);
        const PROTOCOL: HandlerProtocolId = HandlerProtocolId::from_u128(0x3444_7125);

        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let attribution = complete_extension_attribution(&app, [EXTENSION]);
        let (authority, window, retention) =
            retain_external_window_ui_product_with_attribution(&mut app, 0x3444_7124, attribution);
        app.bind_platform_window(AppWindowId::from(KeyData::from_ffi(0x3444_7124)), window)
            .unwrap();
        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let mut request = take_synthetic_extension_window_ui_reconstruction(
            &mut app,
            &mut transaction,
            retention,
        );
        let target = request.take_target(request.targets()[0]).unwrap();
        let draft = app
            .begin_extension_window_ui_reconstruction_publication(&authority, target)
            .unwrap();
        let publication = draft.id();
        let drops = Rc::new(Cell::new(0));
        let capture = PanickingWindowHandlerCapture(Rc::clone(&drops));
        let pending = draft
            .stateless_handler::<(), ()>(move |_, ()| {
                let _ = &capture;
            })
            .bind(KIND, HandlerCategory::Event, PROTOCOL);

        assert_eq!(
            app.prepare_extension_window_ui_reconstruction_publication_with_handlers_and_subscriptions(
                &authority,
                draft,
                Vec::new(),
                vec![pending],
                Vec::new(),
            )
            .unwrap_err(),
            crate::window_publication::WindowPublicationError::ExtensionWindowUiReconstructionWindowRootHandlerUnsupported {
                publication,
            }
        );
        assert_eq!(drops.get(), 1);
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::UiPublicationHandlerCleanupPanicked {
                window,
                publication,
            })
        );
        drop(request);
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::UiPublicationHandlerCleanupPanicked {
                window,
                publication,
            })
        );
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        drop(app);
        drop(authority);
    }

    #[test]
    fn loose_pending_handler_delays_generic_reconstruction_failure_until_value_cleanup() {
        const KIND: crate::window_publication::WindowHandlerKindId =
            crate::window_publication::WindowHandlerKindId::from_u128(0x3444_7128);
        const PROTOCOL: HandlerProtocolId = HandlerProtocolId::from_u128(0x3444_7129);

        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let attribution = complete_extension_attribution(&app, [EXTENSION]);
        let (authority, window, retention) =
            retain_external_window_ui_product_with_attribution(&mut app, 0x3444_7128, attribution);
        app.bind_platform_window(AppWindowId::from(KeyData::from_ffi(0x3444_7128)), window)
            .unwrap();
        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let mut request = take_synthetic_extension_window_ui_reconstruction(
            &mut app,
            &mut transaction,
            retention,
        );
        let target = request.take_target(request.targets()[0]).unwrap();
        let draft = app
            .begin_extension_window_ui_reconstruction_publication(&authority, target)
            .unwrap();
        let publication = draft.id();
        let drops = Rc::new(Cell::new(0));
        let capture = PanickingWindowHandlerCapture(Rc::clone(&drops));
        let pending = draft
            .stateless_handler::<(), ()>(move |_, ()| {
                let _ = &capture;
            })
            .bind(KIND, HandlerCategory::Event, PROTOCOL);

        drop(draft);
        assert_eq!(app.restart_reason(), None);
        drop(request);
        assert_eq!(app.restart_reason(), None);
        drop(pending);
        assert_eq!(drops.get(), 1);
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::UiPublicationHandlerCleanupPanicked {
                window,
                publication,
            })
        );
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        drop(app);
        drop(authority);
    }

    #[test]
    fn loose_pending_subscription_delays_generic_failure_until_source_cleanup() {
        const SOURCE: SourceKindId = SourceKindId::from_u128(0x3444_712a);

        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let entity = app.new_entity(()).unwrap();
        let attribution = complete_extension_attribution(&app, [EXTENSION]);
        let (authority, window, retention) =
            retain_external_window_ui_product_with_attribution(&mut app, 0x3444_712a, attribution);
        app.bind_platform_window(AppWindowId::from(KeyData::from_ffi(0x3444_712a)), window)
            .unwrap();
        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let mut request = take_synthetic_extension_window_ui_reconstruction(
            &mut app,
            &mut transaction,
            retention,
        );
        let target = request.take_target(request.targets()[0]).unwrap();
        let draft = app
            .begin_extension_window_ui_reconstruction_publication(&authority, target)
            .unwrap();
        let publication = draft.id();
        let placement = app.create_view_placement(&draft, entity.id()).unwrap();
        let attempt = app.begin_view_render(&draft, placement).unwrap();
        let drops = Rc::new(Cell::new(0));
        let capture = PanickingWindowSubscriptionCapture(Rc::clone(&drops));
        let pending = attempt.window_subscription::<()>(
            WindowSubscriptionKey::new("loose-reconstruction-source"),
            SourceDescriptor::new(SOURCE, 1, SourceDriverKind::Send, Arc::<[u8]>::from([0_u8])),
            move |_activation| {
                let _ = &capture;
                unreachable!("a loose reconstruction source is never activated")
            },
            |_, _, _| Ok(()),
        );

        drop(attempt);
        drop(draft);
        assert_eq!(app.restart_reason(), None);
        drop(request);
        assert_eq!(app.restart_reason(), None);
        drop(pending);
        assert_eq!(drops.get(), 1);
        assert_eq!(
            app.restart_reason(),
            Some(
                RuntimeRestartReason::UiPublicationSubscriptionCleanupPanicked {
                    window,
                    publication,
                }
            )
        );
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        app.shutdown_ui_managed_window_scopes(&authority, &[window])
            .unwrap();
        drop(authority);
        drop(entity);
    }

    #[test]
    fn closed_reconstruction_attempt_rejects_new_code_bearing_declarations() {
        const SOURCE: SourceKindId = SourceKindId::from_u128(0x3444_712b);

        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let entity = app.new_entity(()).unwrap();
        let origin = app.entity_origin(entity.id()).unwrap();
        let attribution = complete_extension_attribution(&app, [EXTENSION]);
        let (authority, window, retention) =
            retain_external_window_ui_product_with_attribution(&mut app, 0x3444_712b, attribution);
        app.bind_platform_window(AppWindowId::from(KeyData::from_ffi(0x3444_712b)), window)
            .unwrap();
        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let mut request = take_synthetic_extension_window_ui_reconstruction(
            &mut app,
            &mut transaction,
            retention,
        );
        let target = request.take_target(request.targets()[0]).unwrap();
        let draft = app
            .begin_extension_window_ui_reconstruction_publication(&authority, target)
            .unwrap();
        let publication = draft.id();
        let placement = app.create_view_placement(&draft, entity.id()).unwrap();
        let attempt = app.begin_view_render(&draft, placement).unwrap();
        let frame_carriers_before = app
            .census()
            .count(origin, crate::census::CodeCarrierKind::FrameLocal);

        drop(draft);
        drop(request);
        assert_eq!(app.restart_reason(), None);

        let listener_drops = Rc::new(Cell::new(0));
        let listener_capture = PanickingWindowHandlerCapture(Rc::clone(&listener_drops));
        let listener_rejection = match attempt.try_listener::<(), (), (), _>(move |_, (), _| {
            let _ = &listener_capture;
        }) {
            Ok(_) => panic!("a closed reconstruction attempt must reject a new listener"),
            Err(rejected) => rejected,
        };
        assert_eq!(
            listener_rejection.reason(),
            &crate::window_publication::WindowPublicationError::PublicationDeclarationsClosed {
                publication,
            }
        );
        assert_eq!(listener_drops.get(), 0);
        let (_, listener) = listener_rejection.into_parts();
        assert!(catch_unwind(AssertUnwindSafe(|| drop(listener))).is_err());
        assert_eq!(listener_drops.get(), 1);
        assert_eq!(app.restart_reason(), None);

        let source_drops = Rc::new(Cell::new(0));
        let source_capture = PanickingWindowSubscriptionCapture(Rc::clone(&source_drops));
        let callback_drops = Rc::new(Cell::new(0));
        let callback_capture = PanickingWindowHandlerCapture(Rc::clone(&callback_drops));
        let source_rejection = match attempt.try_window_subscription::<(), _, _>(
            WindowSubscriptionKey::new("closed-reconstruction-source"),
            SourceDescriptor::new(SOURCE, 1, SourceDriverKind::Send, Arc::<[u8]>::from([0_u8])),
            move |_activation| {
                let _ = &source_capture;
                unreachable!("a closed reconstruction source is never activated")
            },
            move |_, _, _| {
                let _ = &callback_capture;
                Ok(())
            },
        ) {
            Ok(_) => panic!("a closed reconstruction attempt must reject a new Subscription"),
            Err(rejected) => rejected,
        };
        assert_eq!(
            source_rejection.reason(),
            &crate::window_publication::WindowPublicationError::PublicationDeclarationsClosed {
                publication,
            }
        );
        assert_eq!(source_drops.get(), 0);
        assert_eq!(callback_drops.get(), 0);
        let (_, (key, descriptor, activate, callback)) = source_rejection.into_parts();
        drop(key);
        drop(descriptor);
        assert!(catch_unwind(AssertUnwindSafe(|| drop(callback))).is_err());
        assert!(catch_unwind(AssertUnwindSafe(|| drop(activate))).is_err());
        assert_eq!(source_drops.get(), 1);
        assert_eq!(callback_drops.get(), 1);
        assert_eq!(
            app.census()
                .count(origin, crate::census::CodeCarrierKind::FrameLocal),
            frame_carriers_before
        );
        assert_eq!(app.restart_reason(), None);

        drop(attempt);
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::WindowUiReconstructionIncomplete {
                departing: vec![EXTENSION],
                product_count: 1,
            })
        );
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        app.shutdown_ui_managed_window_scopes(&authority, &[window])
            .unwrap();
        drop(authority);
        drop(entity);
    }

    #[test]
    fn clean_pending_handler_releases_deferred_generic_reconstruction_failure() {
        const KIND: crate::window_publication::WindowHandlerKindId =
            crate::window_publication::WindowHandlerKindId::from_u128(0x3444_712c);
        const PROTOCOL: HandlerProtocolId = HandlerProtocolId::from_u128(0x3444_712d);

        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let attribution = complete_extension_attribution(&app, [EXTENSION]);
        let (authority, window, retention) =
            retain_external_window_ui_product_with_attribution(&mut app, 0x3444_712c, attribution);
        app.bind_platform_window(AppWindowId::from(KeyData::from_ffi(0x3444_712c)), window)
            .unwrap();
        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let mut request = take_synthetic_extension_window_ui_reconstruction(
            &mut app,
            &mut transaction,
            retention,
        );
        let target = request.take_target(request.targets()[0]).unwrap();
        let draft = app
            .begin_extension_window_ui_reconstruction_publication(&authority, target)
            .unwrap();
        let drops = Rc::new(Cell::new(0));
        let capture = DropProbe(Rc::clone(&drops));
        let pending = draft
            .stateless_handler::<(), ()>(move |_, ()| {
                let _ = &capture;
            })
            .bind(KIND, HandlerCategory::Event, PROTOCOL);

        drop(draft);
        drop(request);
        assert_eq!(app.restart_reason(), None);
        drop(pending);
        assert_eq!(drops.get(), 1);
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::WindowUiReconstructionIncomplete {
                departing: vec![EXTENSION],
                product_count: 1,
            })
        );
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        app.shutdown_ui_managed_window_scopes(&authority, &[window])
            .unwrap();
        drop(authority);
    }

    #[test]
    fn later_candidate_cleanup_fault_precedes_batch_generic_failure() {
        const KIND: crate::window_publication::WindowHandlerKindId =
            crate::window_publication::WindowHandlerKindId::from_u128(0x3444_712e);
        const PROTOCOL: HandlerProtocolId = HandlerProtocolId::from_u128(0x3444_712f);

        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let first_entity = app.new_entity(()).unwrap();
        let second_entity = app.new_entity(()).unwrap();
        let authority = app.acquire_window_ui_authority().unwrap();
        let first_attribution = complete_extension_attribution(&app, [EXTENSION]);
        let (first_window, first_retention) = retain_external_window_ui_product_under_authority(
            &mut app,
            &authority,
            0x3444_712e,
            first_attribution,
        );
        let second_attribution = complete_extension_attribution(&app, [EXTENSION]);
        let (second_window, second_retention) = retain_external_window_ui_product_under_authority(
            &mut app,
            &authority,
            0x3444_712f,
            second_attribution,
        );
        app.bind_platform_window(
            AppWindowId::from(KeyData::from_ffi(0x3444_712e)),
            first_window,
        )
        .unwrap();
        app.bind_platform_window(
            AppWindowId::from(KeyData::from_ffi(0x3444_712f)),
            second_window,
        )
        .unwrap();
        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let mut retirement = app
            .take_extension_window_ui_retirement_request(&mut transaction)
            .unwrap()
            .expect("both complete products require exact retirement");
        let participant = authority
            .prepare_extension_window_ui_participant(&app, &mut retirement)
            .unwrap();
        retire_external_window_ui_product_for_extension(&mut app, &mut retirement, first_retention);
        retire_external_window_ui_product_for_extension(
            &mut app,
            &mut retirement,
            second_retention,
        );
        let retirement_proof = retirement.seal().unwrap();
        app.accept_extension_window_ui_retirement(&mut transaction, retirement_proof)
            .unwrap();
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Pending
        ));
        let request = app
            .take_extension_window_ui_reconstruction_request(&mut transaction)
            .unwrap()
            .expect("both retired products require reconstruction");
        let mut request = participant.bind_reconstruction(request).unwrap();
        let first_coordinate = request
            .targets()
            .iter()
            .copied()
            .find(|coordinate| coordinate.window() == first_window)
            .unwrap();
        let second_coordinate = request
            .targets()
            .iter()
            .copied()
            .find(|coordinate| coordinate.window() == second_window)
            .unwrap();

        let first_target = request.take_target(first_coordinate).unwrap();
        let first_draft = app
            .begin_extension_window_ui_reconstruction_publication(&authority, first_target)
            .unwrap();
        let first_placement = app
            .create_view_placement(&first_draft, first_entity.id())
            .unwrap();
        let first_attempt = app
            .begin_view_render(&first_draft, first_placement)
            .unwrap();
        let first_candidate = app
            .prepare_extension_window_ui_reconstruction_publication(
                &authority,
                first_draft,
                vec![first_attempt.seal()],
            )
            .unwrap();

        let second_target = request.take_target(second_coordinate).unwrap();
        let second_draft = app
            .begin_extension_window_ui_reconstruction_publication(&authority, second_target)
            .unwrap();
        let second_publication = second_draft.id();
        let second_placement = app
            .create_view_placement(&second_draft, second_entity.id())
            .unwrap();
        let second_attempt = app
            .begin_view_render(&second_draft, second_placement)
            .unwrap();
        let drops = Rc::new(Cell::new(0));
        let capture = PanickingWindowHandlerCapture(Rc::clone(&drops));
        let second_pending = second_attempt
            .listener::<(), (), ()>(move |_, (), _| {
                let _ = &capture;
            })
            .bind(KIND, HandlerCategory::Event, PROTOCOL);
        let second_candidate = app
            .prepare_extension_window_ui_reconstruction_publication_with_handlers_and_subscriptions(
                &authority,
                second_draft,
                vec![second_attempt.seal()],
                vec![second_pending],
                Vec::new(),
            )
            .unwrap();

        drop(request);
        assert_eq!(app.restart_reason(), None);
        drop(first_candidate);
        assert_eq!(app.restart_reason(), None);
        drop(second_candidate);
        assert_eq!(drops.get(), 1);
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::UiPublicationHandlerCleanupPanicked {
                window: second_window,
                publication: second_publication,
            })
        );
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        drop(app);
        drop(authority);
        drop(first_entity);
        drop(second_entity);
    }

    #[test]
    fn prepared_handler_cleanup_fault_precedes_generic_reconstruction_failure() {
        const KIND: crate::window_publication::WindowHandlerKindId =
            crate::window_publication::WindowHandlerKindId::from_u128(0x3444_7126);
        const PROTOCOL: HandlerProtocolId = HandlerProtocolId::from_u128(0x3444_7127);

        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let entity = app.new_entity(()).unwrap();
        let attribution = complete_extension_attribution(&app, [EXTENSION]);
        let (authority, window, retention) =
            retain_external_window_ui_product_with_attribution(&mut app, 0x3444_7126, attribution);
        app.bind_platform_window(AppWindowId::from(KeyData::from_ffi(0x3444_7126)), window)
            .unwrap();
        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let mut request = take_synthetic_extension_window_ui_reconstruction(
            &mut app,
            &mut transaction,
            retention,
        );
        let target = request.take_target(request.targets()[0]).unwrap();
        let draft = app
            .begin_extension_window_ui_reconstruction_publication(&authority, target)
            .unwrap();
        let publication = draft.id();
        let placement = app.create_view_placement(&draft, entity.id()).unwrap();
        let attempt = app.begin_view_render(&draft, placement).unwrap();
        let drops = Rc::new(Cell::new(0));
        let capture = PanickingWindowHandlerCapture(Rc::clone(&drops));
        let pending = attempt
            .listener::<(), (), ()>(move |_, (), _| {
                let _ = &capture;
            })
            .bind(KIND, HandlerCategory::Event, PROTOCOL);
        let candidate = app
            .prepare_extension_window_ui_reconstruction_publication_with_handlers_and_subscriptions(
                &authority,
                draft,
                vec![attempt.seal()],
                vec![pending],
                Vec::new(),
            )
            .unwrap();

        drop(candidate);
        assert_eq!(drops.get(), 1);
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::UiPublicationHandlerCleanupPanicked {
                window,
                publication,
            })
        );
        drop(request);
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::UiPublicationHandlerCleanupPanicked {
                window,
                publication,
            })
        );
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        drop(app);
        drop(authority);
        drop(entity);
    }

    #[test]
    fn opening_activation_deadline_starts_only_after_reconstruction_proof() {
        const CAPABILITY: LocalContributionKey = LocalContributionKey::from_u128(0x3444_711d);

        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        app.set_extension_activation_timeout_for_test(Duration::ZERO);
        let attribution = complete_extension_attribution(&app, [EXTENSION]);
        let (authority, window, retention) =
            retain_external_window_ui_product_with_attribution(&mut app, 0x3444_711d, attribution);
        let mut registrar = ExtensionRegistrar::new(
            ExtensionManifest::new(
                EXTENSION,
                "reconstruction-activation-extension",
                ExtensionVersion::new(1, 1, 0),
            )
            .replacement_policy(ExtensionReplacementPolicy::Reset),
        )
        .unwrap();
        registrar
            .declare_owned_handler(CAPABILITY, HandlerCategory::Event)
            .unwrap();
        let mut transaction = begin_conditional_replace(&mut app, registrar.finish());
        let request = take_synthetic_extension_window_ui_reconstruction(
            &mut app,
            &mut transaction,
            retention,
        );

        assert_eq!(
            app.expire_extension_activation_deadlines(),
            0,
            "graph apply must not start opening activation deadlines before UI reconstruction"
        );
        assert_eq!(app.extension_restart_reason(), None);
        let proof = seal_synthetic_extension_window_ui_reconstruction(request);
        app.accept_extension_window_ui_reconstruction_for_test(&mut transaction, proof)
            .unwrap();
        let mut commit = match app.poll_extension_transaction(&mut transaction) {
            Poll::Ready(Ok(commit)) => commit,
            other => panic!("reconstruction proof must release the activation ticket: {other:?}"),
        };
        assert!(commit.take_activation(EXTENSION).is_some());
        app.shutdown_ui_managed_window_scopes(&authority, &[window])
            .unwrap();
        drop(authority);
    }

    #[test]
    fn missing_exact_window_ui_retirement_proof_never_closes_the_departing_owner() {
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        app.set_extension_transaction_timeout_for_test(Duration::ZERO);
        let before = app.extension_graph_fingerprint();
        let owner = app.runtime().extensions.borrow().owner(EXTENSION).unwrap();
        let attribution = complete_extension_attribution(&app, [EXTENSION]);
        let (authority, window, retention) =
            retain_external_window_ui_product_with_attribution(&mut app, 0x3444_7111, attribution);
        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let request = app
            .take_extension_window_ui_retirement_request(&mut transaction)
            .unwrap()
            .expect("the exact product requires a retirement request");
        assert_eq!(request.targets().len(), 1);
        drop(request);

        assert_eq!(app.expire_extension_transaction_deadlines(), 1);
        let reason = ExtensionRestartReason::WindowUiRetirementIncomplete {
            departing: vec![EXTENSION],
            product_count: 1,
        };
        assert_eq!(app.extension_restart_reason(), Some(reason));
        assert_eq!(app.owner_state(owner), Ok(crate::owner::OwnerState::Open));
        assert_eq!(app.extension_graph_fingerprint(), before);
        assert_eq!(app.runtime().outstanding_window_ui_product_count(), 1);
        release_external_window_ui_product(&mut app, authority, window, retention);
    }

    #[test]
    fn mismatched_extension_attribution_is_rejected_before_registration() {
        const OTHER: ExtensionId = ExtensionId::from_u128(0xfef2);
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let _ = app
            .install_extension(extension_for(
                OTHER,
                "other-mismatched-attribution-extension",
                ExtensionVersion::new(1, 0, 0),
            ))
            .unwrap();
        let extension_owner = app.runtime().extensions.borrow().owner(EXTENSION).unwrap();
        let origin = app.owner_origin(extension_owner).unwrap();
        let mut attribution = WindowUiProductAttribution::incomplete();
        attribution.record_extension_origin(WindowUiExtensionOrigin::new(OTHER, origin));
        let authority = app.acquire_window_ui_authority().unwrap();
        let window = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_7107),
                "Mismatched Window UI attribution",
                None,
            )
            .unwrap();
        let draft = app.begin_window_publication(&authority, window).unwrap();
        let prepared = app
            .prepare_window_publication(&authority, draft, Vec::new())
            .unwrap();

        // SAFETY: this synthetic attribution is consumed by this exact runtime-only product and is
        // expected to fail validation before registration.
        let error = match unsafe {
            prepared.register_external_ui_retention_with_attribution(attribution)
        } {
            Ok(_) => panic!("a mismatched Extension attribution must not register"),
            Err(error) => error,
        };

        assert_eq!(
            error,
            crate::window_publication::WindowPublicationError::UiProductAttributionMismatch {
                extension: OTHER,
                origin,
            }
        );
        assert_eq!(app.runtime().outstanding_window_ui_product_count(), 0);
        app.close_window_scope(window).unwrap();
        drop(authority);
    }

    #[test]
    fn one_extension_across_two_windows_requires_one_sealed_exact_batch() {
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let owner = app.runtime().extensions.borrow().owner(EXTENSION).unwrap();
        let authority = app.acquire_window_ui_authority().unwrap();
        let first_attribution = complete_extension_attribution(&app, [EXTENSION]);
        let (first_window, first_retention) = retain_external_window_ui_product_under_authority(
            &mut app,
            &authority,
            0x3444_7105,
            first_attribution,
        );
        let second_attribution = complete_extension_attribution(&app, [EXTENSION]);
        let (second_window, second_retention) = retain_external_window_ui_product_under_authority(
            &mut app,
            &authority,
            0x3444_7106,
            second_attribution,
        );
        let mut transaction = begin_conditional_replace(&mut app, extension(1));

        assert_eq!(app.owner_state(owner), Ok(crate::owner::OwnerState::Open));
        let mut request = app
            .take_extension_window_ui_retirement_request(&mut transaction)
            .unwrap()
            .expect("both intersecting products require one exact batch");
        assert_eq!(request.targets().len(), 2);
        retire_external_window_ui_product_for_extension(&mut app, &mut request, first_retention);
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Pending
        ));
        assert_eq!(app.owner_state(owner), Ok(crate::owner::OwnerState::Open));
        retire_external_window_ui_product_for_extension(&mut app, &mut request, second_retention);
        let proof = request.seal().unwrap();
        app.accept_extension_window_ui_retirement(&mut transaction, proof)
            .unwrap();
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Pending
        ));
        assert!(!app.user_dispatch_open());
        let mut reconstruction = app
            .take_extension_window_ui_reconstruction_request(&mut transaction)
            .unwrap()
            .expect("both retired Windows require reconstruction");
        assert_eq!(reconstruction.targets().len(), 2);
        let targets = reconstruction.targets().to_vec();
        for coordinate in targets {
            let target = reconstruction.take_target(coordinate).unwrap();
            reconstruction
                .accept(target.acknowledge_for_test())
                .unwrap();
        }
        let proof = reconstruction.seal_for_test().unwrap();
        app.accept_extension_window_ui_reconstruction_for_test(&mut transaction, proof)
            .unwrap();
        let commit = match app.poll_extension_transaction(&mut transaction) {
            Poll::Ready(Ok(commit)) => commit,
            other => panic!("the complete two-Window reconstruction must commit: {other:?}"),
        };

        assert_eq!(commit.replaced(), &[EXTENSION]);
        assert_eq!(app.extension_restart_reason(), None);
        assert!(app.user_dispatch_open());
        assert_eq!(app.window_publication_head(first_window).unwrap(), None);
        assert_eq!(app.window_publication_head(second_window).unwrap(), None);
        let managed = authority.managed_window_scopes(&app).unwrap();
        assert_eq!(managed.len(), 2);
        assert!(managed.contains(&first_window));
        assert!(managed.contains(&second_window));
        assert_eq!(app.runtime().outstanding_window_ui_product_count(), 0);
        app.shutdown_ui_managed_window_scopes(&authority, &[first_window, second_window])
            .unwrap();
        drop(authority);
    }

    #[test]
    fn duplicate_reconstruction_publication_fails_closed() {
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let authority = app.acquire_window_ui_authority().unwrap();
        let first_attribution = complete_extension_attribution(&app, [EXTENSION]);
        let (first_window, first_retention) = retain_external_window_ui_product_under_authority(
            &mut app,
            &authority,
            0x3444_711f,
            first_attribution,
        );
        let second_attribution = complete_extension_attribution(&app, [EXTENSION]);
        let (second_window, second_retention) = retain_external_window_ui_product_under_authority(
            &mut app,
            &authority,
            0x3444_7120,
            second_attribution,
        );
        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let mut retirement = app
            .take_extension_window_ui_retirement_request(&mut transaction)
            .unwrap()
            .expect("both products require exact retirement");
        retire_external_window_ui_product_for_extension(&mut app, &mut retirement, first_retention);
        retire_external_window_ui_product_for_extension(
            &mut app,
            &mut retirement,
            second_retention,
        );
        let proof = retirement.seal().unwrap();
        app.accept_extension_window_ui_retirement(&mut transaction, proof)
            .unwrap();
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Pending
        ));
        let mut reconstruction = app
            .take_extension_window_ui_reconstruction_request(&mut transaction)
            .unwrap()
            .expect("both retired products require reconstruction");
        let targets = reconstruction.targets().to_vec();
        let first = reconstruction.take_target(targets[0]).unwrap();
        let second = reconstruction.take_target(targets[1]).unwrap();
        let duplicate_publication = first.coordinate().source_publication();
        reconstruction
            .accept(first.acknowledge_replacement_for_test(duplicate_publication))
            .unwrap();

        assert!(matches!(
            reconstruction.accept(
                second.acknowledge_replacement_for_test(duplicate_publication)
            ),
            Err(crate::window_publication::WindowPublicationError::ExtensionWindowUiReconstructionProofMismatch { .. })
        ));
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::WindowUiReconstructionIncomplete {
                departing: vec![EXTENSION],
                product_count: 2,
            })
        );
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        app.shutdown_ui_managed_window_scopes(&authority, &[first_window, second_window])
            .unwrap();
        drop(authority);
    }

    #[test]
    fn dropped_reconstruction_request_fails_closed_without_reopening_dispatch() {
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let attribution = complete_extension_attribution(&app, [EXTENSION]);
        let (authority, window, retention) =
            retain_external_window_ui_product_with_attribution(&mut app, 0x3444_7118, attribution);
        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let request = take_synthetic_extension_window_ui_reconstruction(
            &mut app,
            &mut transaction,
            retention,
        );

        assert!(!app.user_dispatch_open());
        drop(request);

        let reason = ExtensionRestartReason::WindowUiReconstructionIncomplete {
            departing: vec![EXTENSION],
            product_count: 1,
        };
        assert_eq!(app.extension_restart_reason(), Some(reason.clone()));
        let runtime_reason = RuntimeRestartReason::Extension(reason);
        let rejected = match app.poll_extension_transaction(&mut transaction) {
            Poll::Ready(Err(rejected)) => rejected,
            other => panic!("dropped reconstruction must terminate with restart: {other:?}"),
        };
        assert_eq!(
            rejected.reason(),
            &ExtensionError::RuntimeUnavailable(RuntimeEntryError::RestartPending {
                reason: runtime_reason,
            })
        );
        assert!(!app.user_dispatch_open());
        app.shutdown_ui_managed_window_scopes(&authority, &[window])
            .unwrap();
        drop(authority);
    }

    #[test]
    fn dropped_reconstruction_proof_fails_closed_without_reopening_dispatch() {
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let attribution = complete_extension_attribution(&app, [EXTENSION]);
        let (authority, window, retention) =
            retain_external_window_ui_product_with_attribution(&mut app, 0x3444_7139, attribution);
        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let request = take_synthetic_extension_window_ui_reconstruction(
            &mut app,
            &mut transaction,
            retention,
        );
        let proof = seal_synthetic_extension_window_ui_reconstruction(request);

        assert!(!app.user_dispatch_open());
        assert_eq!(app.extension_restart_reason(), None);
        drop(proof);

        let reason = ExtensionRestartReason::WindowUiReconstructionIncomplete {
            departing: vec![EXTENSION],
            product_count: 1,
        };
        assert_eq!(app.extension_restart_reason(), Some(reason.clone()));
        let rejected = match app.poll_extension_transaction(&mut transaction) {
            Poll::Ready(Err(rejected)) => rejected,
            other => panic!("dropped reconstruction proof must terminate with restart: {other:?}"),
        };
        assert_eq!(
            rejected.reason(),
            &ExtensionError::RuntimeUnavailable(RuntimeEntryError::RestartPending {
                reason: RuntimeRestartReason::Extension(reason),
            })
        );
        assert!(!app.user_dispatch_open());
        app.shutdown_ui_managed_window_scopes(&authority, &[window])
            .unwrap();
        drop(authority);
    }

    #[test]
    fn raw_reconstruction_target_drop_isolates_restart_bookkeeping_panic() {
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let attribution = complete_extension_attribution(&app, [EXTENSION]);
        let (authority, window, retention) =
            retain_external_window_ui_product_with_attribution(&mut app, 0x3444_7130, attribution);
        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let mut request = take_synthetic_extension_window_ui_reconstruction(
            &mut app,
            &mut transaction,
            retention,
        );
        let target = request.take_target(request.targets()[0]).unwrap();

        let dropped = app.runtime().with_runtime_gate_borrowed_for_test(|| {
            catch_unwind(AssertUnwindSafe(|| drop(target)))
        });

        assert!(dropped.is_ok());
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::WindowUiReconstructionIncomplete {
                departing: vec![EXTENSION],
                product_count: 1,
            })
        );
        drop(request);
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        app.shutdown_ui_managed_window_scopes(&authority, &[window])
            .unwrap();
        drop(authority);
    }

    #[test]
    fn failed_reconstruction_batch_cannot_accept_or_seal_a_success_proof() {
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let attribution = complete_extension_attribution(&app, [EXTENSION]);
        let (authority, window, retention) =
            retain_external_window_ui_product_with_attribution(&mut app, 0x3444_7131, attribution);
        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let mut request = take_synthetic_extension_window_ui_reconstruction(
            &mut app,
            &mut transaction,
            retention,
        );
        let target = request.take_target(request.targets()[0]).unwrap();

        target.admission().request_restart();
        assert_eq!(app.restart_reason(), None);
        let item = target.acknowledge_for_test();
        assert_eq!(
            request.accept(item),
            Err(
                crate::window_publication::WindowPublicationError::ExtensionWindowUiReconstructionFailed
            )
        );
        assert!(matches!(
            request.seal_for_test(),
            Err(
                crate::window_publication::WindowPublicationError::ExtensionWindowUiReconstructionFailed
            )
        ));
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::WindowUiReconstructionIncomplete {
                departing: vec![EXTENSION],
                product_count: 1,
            })
        );
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        app.shutdown_ui_managed_window_scopes(&authority, &[window])
            .unwrap();
        drop(authority);
    }

    #[test]
    #[allow(
        clippy::forget_non_drop,
        reason = "the contract deliberately forgets both move-only observer handles so the runtime deadline must own termination"
    )]
    fn forgotten_reconstruction_request_reaches_runtime_owned_deadline() {
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let attribution = complete_extension_attribution(&app, [EXTENSION]);
        let (authority, window, retention) =
            retain_external_window_ui_product_with_attribution(&mut app, 0x3444_7119, attribution);
        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let request = take_synthetic_extension_window_ui_reconstruction(
            &mut app,
            &mut transaction,
            retention,
        );
        app.expire_extension_transaction_now_for_test(&transaction);

        std::mem::forget(request);
        std::mem::forget(transaction);

        assert_eq!(app.expire_extension_transaction_deadlines(), 1);
        assert_eq!(transaction_count(&app), 0);
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::WindowUiReconstructionIncomplete {
                departing: vec![EXTENSION],
                product_count: 1,
            })
        );
        assert!(!app.user_dispatch_open());
        app.shutdown_ui_managed_window_scopes(&authority, &[window])
            .unwrap();
        drop(authority);
    }

    #[test]
    #[allow(
        clippy::forget_non_drop,
        reason = "the contract deliberately forgets the checked-out target and observer handles so the runtime deadline must own termination"
    )]
    fn forgotten_checked_out_target_reaches_runtime_owned_deadline() {
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let attribution = complete_extension_attribution(&app, [EXTENSION]);
        let (authority, window, retention) =
            retain_external_window_ui_product_with_attribution(&mut app, 0x3444_7132, attribution);
        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let mut request = take_synthetic_extension_window_ui_reconstruction(
            &mut app,
            &mut transaction,
            retention,
        );
        let target = request.take_target(request.targets()[0]).unwrap();
        app.expire_extension_transaction_now_for_test(&transaction);

        std::mem::forget(target);
        std::mem::forget(request);
        std::mem::forget(transaction);

        assert_eq!(app.expire_extension_transaction_deadlines(), 1);
        assert_eq!(transaction_count(&app), 0);
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::WindowUiReconstructionIncomplete {
                departing: vec![EXTENSION],
                product_count: 1,
            })
        );
        assert!(!app.user_dispatch_open());
        app.shutdown_ui_managed_window_scopes(&authority, &[window])
            .unwrap();
        drop(authority);
    }

    #[test]
    fn accepted_reconstruction_proof_still_obeys_the_transaction_deadline() {
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let attribution = complete_extension_attribution(&app, [EXTENSION]);
        let (authority, window, retention) =
            retain_external_window_ui_product_with_attribution(&mut app, 0x3444_711e, attribution);
        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let request = take_synthetic_extension_window_ui_reconstruction(
            &mut app,
            &mut transaction,
            retention,
        );
        let proof = seal_synthetic_extension_window_ui_reconstruction(request);
        app.accept_extension_window_ui_reconstruction_for_test(&mut transaction, proof)
            .unwrap();
        app.expire_extension_transaction_now_for_test(&transaction);

        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::TransactionDeadlineExceeded {
                departing: vec![EXTENSION],
            })
        );
        assert!(!app.user_dispatch_open());
        app.shutdown_ui_managed_window_scopes(&authority, &[window])
            .unwrap();
        drop(authority);
    }

    #[test]
    fn foreign_reconstruction_proof_cannot_replace_the_first_fault() {
        let mut first = Application::new();
        let _ = first.install_extension(extension(0)).unwrap();
        let first_attribution = complete_extension_attribution(&first, [EXTENSION]);
        let (first_authority, first_window, first_retention) =
            retain_external_window_ui_product_with_attribution(
                &mut first,
                0x3444_711a,
                first_attribution,
            );
        let mut first_transaction = begin_conditional_replace(&mut first, extension(1));
        let first_request = take_synthetic_extension_window_ui_reconstruction(
            &mut first,
            &mut first_transaction,
            first_retention,
        );

        let mut second = Application::new();
        let _ = second.install_extension(extension(0)).unwrap();
        let second_attribution = complete_extension_attribution(&second, [EXTENSION]);
        let (second_authority, second_window, second_retention) =
            retain_external_window_ui_product_with_attribution(
                &mut second,
                0x3444_711b,
                second_attribution,
            );
        let mut second_transaction = begin_conditional_replace(&mut second, extension(1));
        let second_request = take_synthetic_extension_window_ui_reconstruction(
            &mut second,
            &mut second_transaction,
            second_retention,
        );
        let foreign_proof = seal_synthetic_extension_window_ui_reconstruction(second_request);

        first
            .runtime()
            .request_restart(ExtensionRestartReason::CommitPanic);
        assert_eq!(
            first.accept_extension_window_ui_reconstruction_for_test(
                &mut first_transaction,
                foreign_proof,
            ),
            Err(ExtensionError::RestartRequired {
                reason: ExtensionRestartReason::CommitPanic,
            })
        );
        assert_eq!(
            first.extension_restart_reason(),
            Some(ExtensionRestartReason::CommitPanic)
        );
        drop(first_request);
        assert_eq!(
            first.extension_restart_reason(),
            Some(ExtensionRestartReason::CommitPanic)
        );
        assert!(matches!(
            first.poll_extension_transaction(&mut first_transaction),
            Poll::Ready(Err(_))
        ));

        second.expire_extension_transaction_now_for_test(&second_transaction);
        assert_eq!(second.expire_extension_transaction_deadlines(), 1);
        first
            .shutdown_ui_managed_window_scopes(&first_authority, &[first_window])
            .unwrap();
        second
            .shutdown_ui_managed_window_scopes(&second_authority, &[second_window])
            .unwrap();
        drop(first_authority);
        drop(second_authority);
    }

    #[test]
    fn runtime_shutdown_releases_a_pending_reconstruction_transaction() {
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let attribution = complete_extension_attribution(&app, [EXTENSION]);
        let (authority, _window, retention) =
            retain_external_window_ui_product_with_attribution(&mut app, 0x3444_711c, attribution);
        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let request = take_synthetic_extension_window_ui_reconstruction(
            &mut app,
            &mut transaction,
            retention,
        );
        let runtime = Rc::downgrade(app.runtime());

        drop(app);
        assert!(
            runtime.upgrade().is_some(),
            "the Window UI lifetime anchor keeps shutdown authority alive"
        );
        drop(authority);
        assert!(
            runtime.upgrade().is_none(),
            "neither the transaction handle nor reconstruction request may retain the runtime"
        );
        drop(request);
        drop(transaction);
    }

    #[test]
    fn partial_exact_window_ui_retirement_batch_fails_closed_before_owner_close() {
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let before = app.extension_graph_fingerprint();
        let owner = app.runtime().extensions.borrow().owner(EXTENSION).unwrap();
        let authority = app.acquire_window_ui_authority().unwrap();
        let first_attribution = complete_extension_attribution(&app, [EXTENSION]);
        let (first_window, first_retention) = retain_external_window_ui_product_under_authority(
            &mut app,
            &authority,
            0x3444_7112,
            first_attribution,
        );
        let second_attribution = complete_extension_attribution(&app, [EXTENSION]);
        let (second_window, second_retention) = retain_external_window_ui_product_under_authority(
            &mut app,
            &authority,
            0x3444_7113,
            second_attribution,
        );
        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let mut request = app
            .take_extension_window_ui_retirement_request(&mut transaction)
            .unwrap()
            .expect("both products require one exact retirement batch");

        retire_external_window_ui_product_for_extension(&mut app, &mut request, first_retention);
        assert_eq!(
            request.seal().unwrap_err(),
            crate::window_publication::WindowPublicationError::ExtensionWindowUiRetirementProofIncomplete {
                remaining: 1,
            }
        );

        let reason = ExtensionRestartReason::WindowUiRetirementIncomplete {
            departing: vec![EXTENSION],
            product_count: 2,
        };
        assert_eq!(app.extension_restart_reason(), Some(reason));
        assert_eq!(app.owner_state(owner), Ok(crate::owner::OwnerState::Open));
        assert_eq!(app.extension_graph_fingerprint(), before);
        assert_eq!(app.window_publication_head(first_window).unwrap(), None);
        assert!(
            app.window_publication_head(second_window)
                .unwrap()
                .is_some()
        );
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        assert_eq!(app.owner_state(owner), Ok(crate::owner::OwnerState::Open));

        app.shutdown_ui_managed_window_scopes(&authority, &[first_window, second_window])
            .unwrap();
        assert_eq!(
            // SAFETY: this runtime-only test registered no external UI product fields.
            unsafe { second_retention.release_after_cleanup() },
            WindowUiRetentionFinish::Released
        );
        drop(authority);
    }

    #[test]
    fn duplicate_exact_window_ui_retirement_target_fails_closed_before_owner_close() {
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let before = app.extension_graph_fingerprint();
        let owner = app.runtime().extensions.borrow().owner(EXTENSION).unwrap();
        let attribution = complete_extension_attribution(&app, [EXTENSION]);
        let (authority, window, retention) =
            retain_external_window_ui_product_with_attribution(&mut app, 0x3444_7114, attribution);
        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let mut request = app
            .take_extension_window_ui_retirement_request(&mut transaction)
            .unwrap()
            .expect("the complete product requires exact retirement");
        let coordinate = request.targets()[0];
        let target = request.take_target(coordinate).unwrap();

        assert_eq!(
            request.take_target(coordinate).unwrap_err(),
            crate::window_publication::WindowPublicationError::ExtensionWindowUiRetirementTargetUnavailable {
                window,
                publication: coordinate.publication(),
            }
        );

        let retired = app.retire_extension_window_ui_publication(target).unwrap();
        let item = match unsafe {
            // SAFETY: this runtime-only test registered no external UI product fields.
            retention.release_after_cleanup_for_extension_retirement(retired)
        } {
            ExtensionWindowUiRetirementFinish::Retired(item) => item,
            ExtensionWindowUiRetirementFinish::RestartRequired => {
                panic!("the original exact target must still retire successfully")
            }
        };
        request.accept(item).unwrap();
        let proof = request.seal().unwrap();
        app.accept_extension_window_ui_retirement(&mut transaction, proof)
            .unwrap();

        let reason = ExtensionRestartReason::WindowUiRetirementIncomplete {
            departing: vec![EXTENSION],
            product_count: 1,
        };
        assert_eq!(app.extension_restart_reason(), Some(reason));
        assert_eq!(app.owner_state(owner), Ok(crate::owner::OwnerState::Open));
        assert_eq!(app.extension_graph_fingerprint(), before);
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        assert_eq!(app.owner_state(owner), Ok(crate::owner::OwnerState::Open));
        app.shutdown_ui_managed_window_scopes(&authority, &[window])
            .unwrap();
        drop(authority);
    }

    #[test]
    fn foreign_exact_window_ui_retirement_proof_fails_closed_before_owner_close() {
        let mut first = Application::new();
        let _ = first.install_extension(extension(0)).unwrap();
        let first_before = first.extension_graph_fingerprint();
        let first_owner = first
            .runtime()
            .extensions
            .borrow()
            .owner(EXTENSION)
            .unwrap();
        let first_attribution = complete_extension_attribution(&first, [EXTENSION]);
        let (first_authority, first_window, first_retention) =
            retain_external_window_ui_product_with_attribution(
                &mut first,
                0x3444_7115,
                first_attribution,
            );
        let mut first_transaction = begin_conditional_replace(&mut first, extension(1));
        let mut first_request = first
            .take_extension_window_ui_retirement_request(&mut first_transaction)
            .unwrap()
            .expect("the first runtime requires exact retirement");

        let mut second = Application::new();
        let _ = second.install_extension(extension(0)).unwrap();
        second.set_extension_transaction_timeout_for_test(Duration::ZERO);
        let second_attribution = complete_extension_attribution(&second, [EXTENSION]);
        let (second_authority, second_window, second_retention) =
            retain_external_window_ui_product_with_attribution(
                &mut second,
                0x3444_7116,
                second_attribution,
            );
        let mut second_transaction = begin_conditional_replace(&mut second, extension(1));
        let mut second_request = second
            .take_extension_window_ui_retirement_request(&mut second_transaction)
            .unwrap()
            .expect("the second runtime requires exact retirement");
        retire_external_window_ui_product_for_extension(
            &mut second,
            &mut second_request,
            second_retention,
        );
        let foreign_proof = second_request.seal().unwrap();

        let reason = ExtensionRestartReason::WindowUiRetirementIncomplete {
            departing: vec![EXTENSION],
            product_count: 1,
        };
        assert_eq!(
            first.accept_extension_window_ui_retirement(&mut first_transaction, foreign_proof,),
            Err(ExtensionError::RestartRequired {
                reason: reason.clone(),
            })
        );
        assert_eq!(first.extension_restart_reason(), Some(reason));
        assert_eq!(
            first.owner_state(first_owner),
            Ok(crate::owner::OwnerState::Open)
        );
        assert_eq!(first.extension_graph_fingerprint(), first_before);

        retire_external_window_ui_product_for_extension(
            &mut first,
            &mut first_request,
            first_retention,
        );
        let first_proof = first_request.seal().unwrap();
        first
            .accept_extension_window_ui_retirement(&mut first_transaction, first_proof)
            .unwrap();
        assert!(matches!(
            first.poll_extension_transaction(&mut first_transaction),
            Poll::Ready(Err(_))
        ));
        assert_eq!(
            first.owner_state(first_owner),
            Ok(crate::owner::OwnerState::Open)
        );
        first
            .shutdown_ui_managed_window_scopes(&first_authority, &[first_window])
            .unwrap();
        drop(first_authority);

        assert_eq!(second.expire_extension_transaction_deadlines(), 1);
        second
            .shutdown_ui_managed_window_scopes(&second_authority, &[second_window])
            .unwrap();
        drop(second_authority);
    }

    #[test]
    fn extension_window_ui_cleanup_failure_cannot_forge_proof_or_replace_first_fault() {
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let before = app.extension_graph_fingerprint();
        let owner = app.runtime().extensions.borrow().owner(EXTENSION).unwrap();
        let attribution = complete_extension_attribution(&app, [EXTENSION]);
        let (authority, window, retention) =
            retain_external_window_ui_product_with_attribution(&mut app, 0x3444_7117, attribution);
        let publication = retention.publication_for_test();
        let missing_carrier = retention.extension_carriers_for_test()[0].1;
        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let mut request = app
            .take_extension_window_ui_retirement_request(&mut transaction)
            .unwrap()
            .expect("the complete product requires exact retirement");
        let target = request.take_target(request.targets()[0]).unwrap();
        let retired = app.retire_extension_window_ui_publication(target).unwrap();
        app.runtime().unregister_carrier(missing_carrier).unwrap();

        assert!(matches!(
            // SAFETY: this runtime-only test registered no external UI product fields; the missing
            // carrier deliberately forces the accounting boundary down its fail-closed path.
            unsafe { retention.release_after_cleanup_for_extension_retirement(retired) },
            ExtensionWindowUiRetirementFinish::RestartRequired
        ));
        assert_eq!(
            request.seal().unwrap_err(),
            crate::window_publication::WindowPublicationError::ExtensionWindowUiRetirementProofIncomplete {
                remaining: 1,
            }
        );
        assert_eq!(
            app.restart_reason(),
            Some(
                crate::restart::RuntimeRestartReason::UiPublicationRetirementFailed {
                    window,
                    publication,
                }
            )
        );
        assert_eq!(
            app.owner_state(owner),
            Ok(crate::owner::OwnerState::Poisoned)
        );
        assert_eq!(app.extension_graph_fingerprint(), before);
        assert_eq!(app.runtime().outstanding_window_ui_product_count(), 1);
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        assert_eq!(
            app.restart_reason(),
            Some(
                crate::restart::RuntimeRestartReason::UiPublicationRetirementFailed {
                    window,
                    publication,
                }
            )
        );
        // The Window scope owner is intentionally poisoned by the accounting fault; normal
        // shutdown requires an Open owner and must not be used as a recovery path here.
        drop(authority);
    }

    #[test]
    fn partial_extension_carrier_release_keeps_the_product_index_and_poisons_every_origin() {
        const OTHER: ExtensionId = ExtensionId::from_u128(0xfef4);
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let _ = app
            .install_extension(extension_for(
                OTHER,
                "other-partial-release-extension",
                ExtensionVersion::new(1, 0, 0),
            ))
            .unwrap();
        let owner = app.runtime().extensions.borrow().owner(EXTENSION).unwrap();
        let other_owner = app.runtime().extensions.borrow().owner(OTHER).unwrap();
        let attribution = complete_extension_attribution(&app, [EXTENSION, OTHER]);
        let (authority, window, retention) =
            retain_external_window_ui_product_with_attribution(&mut app, 0x3444_7109, attribution);
        let publication = retention.publication_for_test();
        let epoch = app.code_epoch();
        let extension_carriers = retention.extension_carriers_for_test();
        assert_eq!(extension_carriers.len(), 2);
        let missing_carrier = extension_carriers[1].1;
        app.shutdown_ui_managed_window_scopes(&authority, &[window])
            .unwrap();
        app.runtime().unregister_carrier(missing_carrier).unwrap();

        assert_eq!(
            // SAFETY: this runtime-only product retains no sibling fields.
            unsafe { retention.release_after_cleanup() },
            WindowUiRetentionFinish::RestartRequired
        );

        assert_eq!(app.runtime().outstanding_window_ui_product_count(), 1);
        assert!(matches!(
            app.check_epoch_empty(epoch),
            Err(crate::census::EpochCensusError::LedgerPoisoned { .. })
        ));
        assert_eq!(
            app.owner_state(owner),
            Ok(crate::owner::OwnerState::Poisoned)
        );
        assert_eq!(
            app.owner_state(other_owner),
            Ok(crate::owner::OwnerState::Poisoned)
        );
        assert_eq!(
            app.restart_reason(),
            Some(
                crate::restart::RuntimeRestartReason::UiPublicationRetirementFailed {
                    window,
                    publication,
                }
            )
        );
        drop(authority);
    }

    #[test]
    fn product_index_release_panic_is_caught_and_fails_closed_after_carrier_cleanup() {
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let owner = app.runtime().extensions.borrow().owner(EXTENSION).unwrap();
        let attribution = complete_extension_attribution(&app, [EXTENSION]);
        let (authority, window, retention) =
            retain_external_window_ui_product_with_attribution(&mut app, 0x3444_7110, attribution);
        let publication = retention.publication_for_test();
        let epoch = app.code_epoch();
        app.shutdown_ui_managed_window_scopes(&authority, &[window])
            .unwrap();
        let products = &app.runtime().window_ui_products;
        let held_index_borrow = products.borrow();

        assert_eq!(
            // SAFETY: this runtime-only product retains no sibling fields.
            unsafe { retention.release_after_cleanup() },
            WindowUiRetentionFinish::RestartRequired
        );

        drop(held_index_borrow);
        assert_eq!(app.runtime().outstanding_window_ui_product_count(), 1);
        assert!(matches!(
            app.check_epoch_empty(epoch),
            Err(crate::census::EpochCensusError::LedgerPoisoned { .. })
        ));
        assert_eq!(
            app.owner_state(owner),
            Ok(crate::owner::OwnerState::Poisoned)
        );
        assert_eq!(
            app.restart_reason(),
            Some(
                crate::restart::RuntimeRestartReason::UiPublicationRetirementFailed {
                    window,
                    publication,
                }
            )
        );
        drop(authority);
    }

    #[test]
    fn destructive_commit_panic_is_caught_by_the_runtime_gate_guard() {
        let mut app = Application::new();
        let mut prepared = app
            .prepare_install(ExtensionBatchTransfer::one(extension_with_resource()))
            .unwrap();
        prepared.resource_scopes.clear();

        let mut transaction = app.begin_extension_transaction(prepared).unwrap();
        let panic = catch_unwind(AssertUnwindSafe(|| {
            let _ = app.poll_extension_transaction(&mut transaction);
        }));

        assert!(panic.is_err());
        assert!(!app.user_dispatch_open());
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::CommitPanic)
        );
        assert_eq!(app.extension_graph_revision(), 0);
    }

    #[test]
    fn reset_staged_resource_and_codec_stay_counted_across_pending_and_commit() {
        let mut app = Application::new();
        let encode_calls = Rc::new(Cell::new(0));
        let decode_calls = Rc::new(Cell::new(0));
        let mut commit = app
            .install_extension(extension_with_migratable_resource(
                0,
                1,
                true,
                migration_codec(Rc::clone(&encode_calls), Rc::clone(&decode_calls)),
            ))
            .unwrap();
        let old_owner = app.runtime().extensions.borrow().owner(EXTENSION).unwrap();
        let old_origin = app.owner_origin(old_owner).unwrap();
        let activation = commit.take_activation(EXTENSION).unwrap();
        let (_subscription, ticket) = app
            .activate_extension(activation, |cx| {
                cx.register_subscription_ticket_for_test(
                    LocalContributionKey::from_u128(0xfee3),
                    "pending replacement subscription",
                )
            })
            .unwrap();
        let mut driver =
            ticket.into_local_driver(|| async { Ok(()) }, Arc::new(TestDispatcher), None);

        let mut transaction = app
            .begin_replace_extension(extension_with_migratable_resource(
                1,
                2,
                false,
                migration_codec(Rc::clone(&encode_calls), Rc::clone(&decode_calls)),
            ))
            .unwrap();
        let opening_owner = opening_owner(&app, &transaction);
        let opening_origin = app.owner_origin(opening_owner).unwrap();
        let (value_admitted, migration_admitted) = staged_resource_admission(&app, &transaction);

        assert!(value_admitted);
        assert!(migration_admitted);
        assert_eq!(
            app.census()
                .count(opening_origin, CodeCarrierKind::TypedState),
            1
        );
        assert_eq!(
            app.census()
                .count(opening_origin, CodeCarrierKind::CodeRegistry),
            1
        );

        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Pending
        ));
        assert_eq!(
            app.census()
                .count(opening_origin, CodeCarrierKind::TypedState),
            1,
            "the staged value must remain counted across driver turns"
        );
        assert_eq!(
            app.census()
                .count(opening_origin, CodeCarrierKind::CodeRegistry),
            1,
            "the staged codec must remain counted across driver turns"
        );

        let waker = std::task::Waker::noop();
        let mut context = std::task::Context::from_waker(waker);
        assert!(matches!(
            std::future::Future::poll(std::pin::Pin::new(&mut driver), &mut context),
            Poll::Ready(())
        ));
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Ok(_))
        ));
        assert_eq!(
            app.read_resource(app.app_scope(), MIGRATABLE_RESOURCE, |value| value.0)
                .unwrap(),
            2
        );
        assert_eq!(
            app.census()
                .count(opening_origin, CodeCarrierKind::TypedState),
            1,
            "commit transfers the same registration into ResourceStore"
        );
        assert_eq!(
            app.census()
                .count(opening_origin, CodeCarrierKind::CodeRegistry),
            1,
            "commit transfers the same registration into the codec registry"
        );
        assert_eq!(
            app.census().count(old_origin, CodeCarrierKind::TypedState),
            0
        );
        assert_eq!(
            app.census()
                .count(old_origin, CodeCarrierKind::CodeRegistry),
            0
        );
        let target = ResourceMigrationTarget::new(app.app_scope(), MIGRATABLE_RESOURCE.id());
        let codecs = app.runtime().resource_migration_codecs.borrow();
        assert_eq!(codecs.registration_origin(target), Some(opening_origin));
        assert_eq!(
            codecs.registration_type(target),
            Some(std::any::TypeId::of::<TestResource>())
        );
        assert_eq!(
            codecs.descriptor(target).unwrap().target_schema().version(),
            1
        );
        assert_eq!(encode_calls.get(), 0, "Reset must not invoke an encoder");
        assert_eq!(decode_calls.get(), 0, "Reset must not invoke a decoder");
    }

    #[test]
    fn migrate_captures_before_pending_and_decodes_after_old_owner_zero() {
        let mut app = Application::new();
        let old_encode_calls = Rc::new(Cell::new(0));
        let old_decode_calls = Rc::new(Cell::new(0));
        let new_encode_calls = Rc::new(Cell::new(0));
        let new_decode_calls = Rc::new(Cell::new(0));
        let mut commit = app
            .install_extension(extension_with_migratable_resource(
                0,
                41,
                true,
                migration_codec(Rc::clone(&old_encode_calls), Rc::clone(&old_decode_calls)),
            ))
            .unwrap();
        let old_owner = app.runtime().extensions.borrow().owner(EXTENSION).unwrap();
        let old_origin = app.owner_origin(old_owner).unwrap();
        let activation = commit.take_activation(EXTENSION).unwrap();
        let (_subscription, ticket) = app
            .activate_extension(activation, |cx| {
                cx.register_subscription_ticket_for_test(
                    LocalContributionKey::from_u128(0xfee3),
                    "pending migration subscription",
                )
            })
            .unwrap();
        let mut driver =
            ticket.into_local_driver(|| async { Ok(()) }, Arc::new(TestDispatcher), None);

        let mut transaction = app
            .begin_replace_extension(extension_with_migratable_resource_policy(
                1,
                99,
                false,
                Some(ExtensionReplacementPolicy::Migrate),
                migration_codec(Rc::clone(&new_encode_calls), Rc::clone(&new_decode_calls)),
            ))
            .unwrap();
        let opening_owner = opening_owner(&app, &transaction);
        let opening_origin = app.owner_origin(opening_owner).unwrap();

        assert_eq!(old_encode_calls.get(), 1);
        assert_eq!(old_decode_calls.get(), 0);
        assert_eq!(new_encode_calls.get(), 0);
        assert_eq!(new_decode_calls.get(), 0);
        assert!(has_resource_migration(&app, &transaction));
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Pending
        ));
        assert_eq!(new_decode_calls.get(), 0);
        assert_eq!(
            app.census().count(old_origin, CodeCarrierKind::TypedState),
            1,
            "the restored old value remains counted while quiescence is pending"
        );
        assert_eq!(
            app.census()
                .count(old_origin, CodeCarrierKind::CodeRegistry),
            1,
            "the restored old encoder remains counted while quiescence is pending"
        );

        let waker = std::task::Waker::noop();
        let mut context = std::task::Context::from_waker(waker);
        assert!(matches!(
            std::future::Future::poll(std::pin::Pin::new(&mut driver), &mut context),
            Poll::Ready(())
        ));
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Ok(_))
        ));

        assert_eq!(
            app.read_resource(app.app_scope(), MIGRATABLE_RESOURCE, |value| value.0)
                .unwrap(),
            41,
            "Migrate must publish decoded old state instead of the staged Reset default"
        );
        assert_eq!(old_encode_calls.get(), 1);
        assert_eq!(old_decode_calls.get(), 0);
        assert_eq!(new_encode_calls.get(), 0);
        assert_eq!(new_decode_calls.get(), 1);
        assert_eq!(
            app.census().count(old_origin, CodeCarrierKind::TypedState),
            0
        );
        assert_eq!(
            app.census()
                .count(old_origin, CodeCarrierKind::CodeRegistry),
            0
        );
        assert_eq!(
            app.census()
                .count(opening_origin, CodeCarrierKind::TypedState),
            1
        );
        assert_eq!(
            app.census()
                .count(opening_origin, CodeCarrierKind::CodeRegistry),
            1
        );
    }

    #[test]
    fn migrate_consumes_an_explicit_schema_route_instead_of_the_staged_default() {
        let mut app = Application::new();
        let _ = app
            .install_extension(extension_with_migratable_resource(
                0,
                7,
                false,
                migration_codec(Rc::new(Cell::new(0)), Rc::new(Cell::new(0))),
            ))
            .unwrap();
        let decode_calls = Rc::new(Cell::new(0));
        let decode_calls_for_codec = Rc::clone(&decode_calls);
        let v2_codec = TypedResourceMigrationCodec::new(
            [MIGRATABLE_RESOURCE.schema()],
            |_value: &TestResource| Ok(Vec::new()),
            move |source, payload| {
                decode_calls_for_codec.set(decode_calls_for_codec.get() + 1);
                assert_eq!(source.version(), 1);
                let bytes: [u8; 4] = payload
                    .try_into()
                    .map_err(|_| ResourceCodecError::new("expected four Resource bytes"))?;
                Ok(TestResource(u32::from_le_bytes(bytes) + 100))
            },
        );

        let mut transaction = app
            .begin_replace_extension(migrating_extension_with_v2_resource(999, v2_codec))
            .unwrap();
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Ok(_))
        ));

        assert_eq!(decode_calls.get(), 1);
        assert_eq!(
            app.read_resource(app.app_scope(), MIGRATABLE_RESOURCE_V2, |value| value.0)
                .unwrap(),
            107
        );
    }

    #[test]
    fn migrate_missing_decoder_is_a_clean_preclose_rejection() {
        let mut app = Application::new();
        let _ = app
            .install_extension(extension_with_migratable_resource(
                0,
                13,
                false,
                migration_codec(Rc::new(Cell::new(0)), Rc::new(Cell::new(0))),
            ))
            .unwrap();
        let old_owner = app.runtime().extensions.borrow().owner(EXTENSION).unwrap();
        let before = app.extension_graph_fingerprint();
        let revision = app.extension_graph_revision();

        let rejected = app
            .begin_replace_extension(migrating_extension_without_codec(99))
            .unwrap_err();

        assert_eq!(
            rejected.reason(),
            &ExtensionError::Migration(Box::new(ResourceMigrationError::CodecMissing {
                resource: MIGRATABLE_RESOURCE.id(),
            }))
        );
        assert_eq!(app.extension_graph_fingerprint(), before);
        assert_eq!(app.extension_graph_revision(), revision);
        assert_eq!(
            app.owner_state(old_owner),
            Ok(crate::owner::OwnerState::Open)
        );
        assert_eq!(
            app.read_resource(app.app_scope(), MIGRATABLE_RESOURCE, |value| value.0)
                .unwrap(),
            13
        );
        assert!(app.restart_reason().is_none());
    }

    #[test]
    fn migrate_missing_schema_route_is_a_clean_preclose_rejection() {
        let mut app = Application::new();
        let _ = app
            .install_extension(extension_with_migratable_resource(
                0,
                19,
                false,
                migration_codec(Rc::new(Cell::new(0)), Rc::new(Cell::new(0))),
            ))
            .unwrap();
        let old_owner = app.runtime().extensions.borrow().owner(EXTENSION).unwrap();
        let v2_codec = TypedResourceMigrationCodec::new(
            [ResourceSchema::new("unrelated-resource-schema", 1)],
            |_value: &TestResource| Ok(Vec::new()),
            |_, _| Ok(TestResource(0)),
        );

        let rejected = app
            .begin_replace_extension(migrating_extension_with_v2_resource(99, v2_codec))
            .unwrap_err();

        assert!(matches!(
            rejected.reason(),
            ExtensionError::Migration(error)
                if matches!(
                    error.as_ref(),
                    ResourceMigrationError::RouteMissing {
                        resource,
                        source_version: 1,
                        target_version: 2,
                        ..
                    } if *resource == MIGRATABLE_RESOURCE.id()
                )
        ));
        assert_eq!(
            app.owner_state(old_owner),
            Ok(crate::owner::OwnerState::Open)
        );
        assert_eq!(
            app.read_resource(app.app_scope(), MIGRATABLE_RESOURCE, |value| value.0)
                .unwrap(),
            19
        );
        assert!(app.restart_reason().is_none());
    }

    #[test]
    fn abandoning_a_sealed_migration_discards_opening_carriers_without_reaping_old_owner() {
        let mut app = Application::new();
        app.set_extension_transaction_timeout_for_test(Duration::ZERO);
        let mut old_registrar = ExtensionRegistrar::new(ExtensionManifest::new(
            EXTENSION,
            "transaction-test-extension",
            ExtensionVersion::new(1, 0, 0),
        ))
        .unwrap();
        old_registrar
            .provide_migratable_resource(
                LocalContributionKey::from_u128(0xfee2),
                ExtensionScopeTarget::App,
                MIGRATABLE_RESOURCE,
                TestResource(29),
                migration_codec(Rc::new(Cell::new(0)), Rc::new(Cell::new(0))),
            )
            .unwrap();
        old_registrar
            .provide_migratable_resource(
                LocalContributionKey::from_u128(0xfee6),
                ExtensionScopeTarget::App,
                SECOND_MIGRATABLE_RESOURCE,
                TestResource(31),
                migration_codec_for(
                    SECOND_MIGRATABLE_RESOURCE,
                    Rc::new(Cell::new(0)),
                    Rc::new(Cell::new(0)),
                ),
            )
            .unwrap();
        let _ = app.install_extension(old_registrar.finish()).unwrap();
        let old_owner = app.runtime().extensions.borrow().owner(EXTENSION).unwrap();
        let old_origin = app.owner_origin(old_owner).unwrap();

        let mut new_registrar = ExtensionRegistrar::new(
            ExtensionManifest::new(
                EXTENSION,
                "transaction-test-extension",
                ExtensionVersion::new(1, 1, 0),
            )
            .replacement_policy(ExtensionReplacementPolicy::Migrate),
        )
        .unwrap();
        new_registrar
            .provide_migratable_resource(
                LocalContributionKey::from_u128(0xfee2),
                ExtensionScopeTarget::App,
                MIGRATABLE_RESOURCE,
                TestResource(99),
                migration_codec(Rc::new(Cell::new(0)), Rc::new(Cell::new(0))),
            )
            .unwrap();
        new_registrar
            .provide_migratable_resource(
                LocalContributionKey::from_u128(0xfee6),
                ExtensionScopeTarget::App,
                SECOND_MIGRATABLE_RESOURCE,
                TestResource(101),
                migration_codec_for(
                    SECOND_MIGRATABLE_RESOURCE,
                    Rc::new(Cell::new(0)),
                    Rc::new(Cell::new(0)),
                ),
            )
            .unwrap();
        let transaction = app.begin_replace_extension(new_registrar.finish()).unwrap();
        let opening_origin = app.owner_origin(opening_owner(&app, &transaction)).unwrap();
        assert_eq!(
            app.census()
                .count(opening_origin, CodeCarrierKind::TypedState),
            2
        );
        assert_eq!(
            app.census()
                .count(opening_origin, CodeCarrierKind::CodeRegistry),
            2
        );
        drop(transaction);
        assert!(
            app.restart_reason().is_none(),
            "public handle Drop leaves terminal authority in the runtime ledger"
        );

        let poll = app.poll_async_work();
        assert_eq!(poll.state(), crate::AsyncWorkState::RestartRequired);

        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::ResourceMigration {
                extension: EXTENSION,
                resource: None,
                phase: ExtensionMigrationFailurePhase::Abandoned,
                error: None,
            })
        );
        assert_eq!(
            app.census()
                .count(opening_origin, CodeCarrierKind::TypedState),
            0,
            "abandonment must release every opening Resource as one deferred batch"
        );
        assert_eq!(
            app.census()
                .count(opening_origin, CodeCarrierKind::CodeRegistry),
            0,
            "abandonment must release every opening codec as one deferred batch"
        );
        assert_eq!(
            app.census().count(old_origin, CodeCarrierKind::TypedState),
            2,
            "restart-only abandonment must not reap the departing owner"
        );
        assert_eq!(
            app.census()
                .count(old_origin, CodeCarrierKind::CodeRegistry),
            2,
            "restart-only abandonment must retain departing codecs for process teardown"
        );
        assert_eq!(
            app.owner_state(old_owner),
            Ok(crate::owner::OwnerState::Closing)
        );
        assert!(!app.user_dispatch_open());
    }

    #[test]
    fn forgotten_reset_handle_reaches_bounded_runtime_owned_abandonment() {
        let mut app = Application::new();
        app.set_extension_transaction_timeout_for_test(Duration::ZERO);
        let (transaction, opening_origin) = begin_unpolled_reset_transaction(&mut app);
        let fingerprint = app.extension_graph_fingerprint();
        let revision = app.extension_graph_revision();

        assert_eq!(transaction_count(&app), 1);
        assert_eq!(
            app.census()
                .count(opening_origin, CodeCarrierKind::TypedState),
            1
        );
        assert_eq!(
            app.census()
                .count(opening_origin, CodeCarrierKind::CodeRegistry),
            1
        );
        forget_public_transaction(transaction);
        assert!(app.restart_reason().is_none());
        assert_eq!(transaction_count(&app), 1);

        let poll = app.poll_async_work();

        assert_eq!(poll.state(), crate::AsyncWorkState::RestartRequired);
        assert_eq!(transaction_count(&app), 0);
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::TransactionDeadlineExceeded {
                departing: vec![EXTENSION],
            })
        );
        assert_eq!(app.extension_graph_fingerprint(), fingerprint);
        assert_eq!(app.extension_graph_revision(), revision);
        assert_eq!(
            app.census()
                .count(opening_origin, CodeCarrierKind::TypedState),
            0
        );
        assert_eq!(
            app.census()
                .count(opening_origin, CodeCarrierKind::CodeRegistry),
            0
        );
    }

    #[test]
    fn never_polled_handle_observes_the_runtime_owned_deadline_disposition() {
        let mut app = Application::new();
        app.set_extension_transaction_timeout_for_test(Duration::ZERO);
        let (mut transaction, _opening_origin) = begin_unpolled_reset_transaction(&mut app);

        assert_eq!(
            app.poll_async_work().state(),
            crate::AsyncWorkState::RestartRequired
        );
        let rejected = match app.poll_extension_transaction(&mut transaction) {
            Poll::Ready(Err(rejected)) => rejected,
            other => panic!("expired transaction must report its terminal disposition: {other:?}"),
        };

        assert!(rejected.extensions().is_empty());
        assert_eq!(
            rejected.reason(),
            &ExtensionError::RuntimeUnavailable(RuntimeEntryError::RestartPending {
                reason: RuntimeRestartReason::Extension(
                    ExtensionRestartReason::TransactionDeadlineExceeded {
                        departing: vec![EXTENSION],
                    },
                ),
            })
        );
    }

    #[test]
    fn explicit_poll_cannot_commit_after_the_runtime_owned_deadline() {
        let mut app = Application::new();
        app.set_extension_transaction_timeout_for_test(Duration::ZERO);
        let (mut transaction, opening_origin) = begin_unpolled_reset_transaction(&mut app);
        let fingerprint = app.extension_graph_fingerprint();

        let rejected = match app.poll_extension_transaction(&mut transaction) {
            Poll::Ready(Err(rejected)) => rejected,
            other => panic!("expired transaction must not publish on a late poll: {other:?}"),
        };

        assert!(rejected.extensions().is_empty());
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::TransactionDeadlineExceeded {
                departing: vec![EXTENSION],
            })
        );
        assert_eq!(app.extension_graph_fingerprint(), fingerprint);
        assert_eq!(transaction_count(&app), 0);
        assert_eq!(
            app.census()
                .count(opening_origin, CodeCarrierKind::TypedState),
            0
        );
        assert_eq!(
            app.census()
                .count(opening_origin, CodeCarrierKind::CodeRegistry),
            0
        );
    }

    #[test]
    fn late_poll_teardown_panic_removes_transaction_slot() {
        struct PanicTaskOutput;

        impl Drop for PanicTaskOutput {
            fn drop(&mut self) {
                panic!("late-poll Task output drop panic");
            }
        }

        const TASK: LocalContributionKey = LocalContributionKey::from_u128(0xfee9);

        let mut app = Application::new();
        let mut registrar = ExtensionRegistrar::new(ExtensionManifest::new(
            EXTENSION,
            "transaction-test-extension",
            ExtensionVersion::new(1, 0, 0),
        ))
        .unwrap();
        registrar
            .declare_owned_capability(TASK, ExtensionContributionKind::Task)
            .unwrap();
        let mut commit = app.install_extension(registrar.finish()).unwrap();
        let activation = commit.take_activation(EXTENSION).unwrap();
        let (task, ticket) = app
            .activate_extension(activation, |cx| {
                cx.register_task::<PanicTaskOutput>(TASK, "late-poll teardown panic")
            })
            .unwrap();
        let owner = task.origin().owner();
        ticket.into_runnable(|_| PanicTaskOutput, Arc::new(TestDispatcher), None)();

        app.set_extension_transaction_timeout_for_test(Duration::ZERO);
        let mut transaction = app.begin_uninstall_extension(EXTENSION).unwrap();
        let panic = catch_unwind(AssertUnwindSafe(|| {
            let _ = app.poll_extension_transaction(&mut transaction);
        }));

        assert!(panic.is_err());
        assert_eq!(transaction_count(&app), 0);
        let first_fault = RuntimeRestartReason::AsyncWorkAccounting { owner };
        assert_eq!(app.restart_reason(), Some(first_fault.clone()));

        let rejected = match app.poll_extension_transaction(&mut transaction) {
            Poll::Ready(Err(rejected)) => rejected,
            other => panic!("terminal late-poll handle must not retain a Busy slot: {other:?}"),
        };
        assert_eq!(
            rejected.reason(),
            &ExtensionError::RuntimeUnavailable(RuntimeEntryError::RestartPending {
                reason: first_fault,
            })
        );
    }

    #[test]
    fn existing_restart_prevents_a_pending_transaction_from_publishing() {
        let mut app = Application::new();
        let (mut transaction, opening_origin) = begin_unpolled_reset_transaction(&mut app);
        let fingerprint = app.extension_graph_fingerprint();
        let revision = app.extension_graph_revision();
        let first_fault = RuntimeRestartReason::UiPlacementWorkFailed;
        app.runtime().request_restart(first_fault.clone());

        let rejected = match app.poll_extension_transaction(&mut transaction) {
            Poll::Ready(Err(rejected)) => rejected,
            other => panic!("restart-pending transaction must fail without publication: {other:?}"),
        };

        assert!(rejected.extensions().is_empty());
        assert_eq!(
            rejected.reason(),
            &ExtensionError::RuntimeUnavailable(RuntimeEntryError::RestartPending {
                reason: first_fault.clone(),
            })
        );
        assert_eq!(app.restart_reason(), Some(first_fault));
        assert_eq!(app.extension_graph_fingerprint(), fingerprint);
        assert_eq!(app.extension_graph_revision(), revision);
        assert_eq!(transaction_count(&app), 0);
        assert_eq!(
            app.census()
                .count(opening_origin, CodeCarrierKind::TypedState),
            0
        );
        assert_eq!(
            app.census()
                .count(opening_origin, CodeCarrierKind::CodeRegistry),
            0
        );
    }

    #[test]
    fn forgotten_handle_does_not_retain_runtime_or_opening_codec() {
        let codec_drops = Rc::new(Cell::new(0));
        {
            let mut app = Application::new();
            let _ = app
                .install_extension(extension_with_migratable_resource(
                    0,
                    1,
                    false,
                    migration_codec(Rc::new(Cell::new(0)), Rc::new(Cell::new(0))),
                ))
                .unwrap();
            let probe = DropProbe(Rc::clone(&codec_drops));
            let codec = TypedResourceMigrationCodec::new(
                [MIGRATABLE_RESOURCE.schema()],
                move |value: &TestResource| {
                    let _retain_probe = &probe;
                    Ok(value.0.to_le_bytes().to_vec())
                },
                |_, payload| {
                    let bytes: [u8; 4] = payload
                        .try_into()
                        .map_err(|_| ResourceCodecError::new("expected four Resource bytes"))?;
                    Ok(TestResource(u32::from_le_bytes(bytes)))
                },
            );
            let transaction = app
                .begin_replace_extension(extension_with_migratable_resource(1, 2, false, codec))
                .unwrap();

            forget_public_transaction(transaction);
            assert_eq!(transaction_count(&app), 1);
        }

        assert_eq!(
            codec_drops.get(),
            1,
            "runtime shutdown must drain the ledger-owned opening codec exactly once"
        );
    }

    #[test]
    fn migrate_encode_error_restores_old_generation_and_returns_incoming_extension() {
        let mut app = Application::new();
        let encode_calls = Rc::new(Cell::new(0));
        let encode_calls_for_codec = Rc::clone(&encode_calls);
        let old_codec = TypedResourceMigrationCodec::new(
            [MIGRATABLE_RESOURCE.schema()],
            move |_value: &TestResource| {
                encode_calls_for_codec.set(encode_calls_for_codec.get() + 1);
                Err(ResourceCodecError::new("encode rejected"))
            },
            |_, _| Ok(TestResource(0)),
        );
        let _ = app
            .install_extension(extension_with_migratable_resource(0, 17, false, old_codec))
            .unwrap();
        let old_owner = app.runtime().extensions.borrow().owner(EXTENSION).unwrap();
        let old_origin = app.owner_origin(old_owner).unwrap();
        let before = app.extension_graph_fingerprint();
        let revision = app.extension_graph_revision();

        let rejected = app
            .begin_replace_extension(extension_with_migratable_resource_policy(
                1,
                99,
                false,
                Some(ExtensionReplacementPolicy::Migrate),
                migration_codec(Rc::new(Cell::new(0)), Rc::new(Cell::new(0))),
            ))
            .unwrap_err();

        assert!(matches!(
            rejected.reason(),
            ExtensionError::Migration(error)
                if matches!(
                    error.as_ref(),
                    ResourceMigrationError::Codec { error, .. }
                        if error == &ResourceCodecError::new("encode rejected")
                )
        ));
        assert_eq!(rejected.into_extensions().len(), 1);
        assert_eq!(encode_calls.get(), 1);
        assert_eq!(app.extension_graph_fingerprint(), before);
        assert_eq!(app.extension_graph_revision(), revision);
        assert_eq!(
            app.owner_state(old_owner),
            Ok(crate::owner::OwnerState::Open)
        );
        assert_eq!(
            app.read_resource(app.app_scope(), MIGRATABLE_RESOURCE, |value| value.0)
                .unwrap(),
            17
        );
        assert_eq!(
            app.census().count(old_origin, CodeCarrierKind::TypedState),
            1
        );
        assert_eq!(
            app.census()
                .count(old_origin, CodeCarrierKind::CodeRegistry),
            1
        );
        assert!(app.user_dispatch_open());
        assert!(app.restart_reason().is_none());
    }

    #[test]
    fn migrate_encoder_restart_discards_opening_generation_and_preserves_first_fault() {
        let mut app = Application::new();
        let runtime = app.lifetime_anchor();
        let old_codec = TypedResourceMigrationCodec::new(
            [MIGRATABLE_RESOURCE.schema()],
            move |value: &TestResource| {
                runtime.request_restart(ExtensionRestartReason::CommitPanic);
                Ok(value.0.to_le_bytes().to_vec())
            },
            |_, _| Ok(TestResource(0)),
        );
        let _ = app
            .install_extension(extension_with_migratable_resource(0, 17, false, old_codec))
            .unwrap();
        let old_owner = app.runtime().extensions.borrow().owner(EXTENSION).unwrap();
        let old_origin = app.owner_origin(old_owner).unwrap();
        let before = app.extension_graph_fingerprint();
        let revision = app.extension_graph_revision();

        let rejected = app
            .begin_replace_extension(extension_with_migratable_resource_policy(
                1,
                99,
                false,
                Some(ExtensionReplacementPolicy::Migrate),
                migration_codec(Rc::new(Cell::new(0)), Rc::new(Cell::new(0))),
            ))
            .unwrap_err();

        assert_eq!(
            rejected.reason(),
            &ExtensionError::RestartRequired {
                reason: ExtensionRestartReason::CommitPanic,
            }
        );
        assert!(
            rejected.into_extensions().is_empty(),
            "a restart-only capture outcome must destroy admitted opening values in the runtime"
        );
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::CommitPanic)
        );
        assert_eq!(app.extension_graph_fingerprint(), before);
        assert_eq!(app.extension_graph_revision(), revision);
        assert_eq!(
            app.owner_state(old_owner),
            Ok(crate::owner::OwnerState::Open)
        );
        assert_eq!(
            app.census().count(old_origin, CodeCarrierKind::TypedState),
            1
        );
        assert_eq!(
            app.census()
                .count(old_origin, CodeCarrierKind::CodeRegistry),
            1
        );
        assert!(!app.user_dispatch_open());
    }

    #[test]
    fn migrate_second_encode_error_restores_every_source_and_discards_partial_tokens() {
        let mut app = Application::new();
        let first_encode_calls = Rc::new(Cell::new(0));
        let second_encode_calls = Rc::new(Cell::new(0));
        let second_encode_calls_for_codec = Rc::clone(&second_encode_calls);
        let second_codec = TypedResourceMigrationCodec::new(
            [SECOND_MIGRATABLE_RESOURCE.schema()],
            move |_value: &TestResource| {
                second_encode_calls_for_codec.set(second_encode_calls_for_codec.get() + 1);
                Err(ResourceCodecError::new("second encode rejected"))
            },
            |_, _| Ok(TestResource(0)),
        );
        let mut old_registrar = ExtensionRegistrar::new(ExtensionManifest::new(
            EXTENSION,
            "transaction-test-extension",
            ExtensionVersion::new(1, 0, 0),
        ))
        .unwrap();
        old_registrar
            .provide_migratable_resource(
                LocalContributionKey::from_u128(0xfee2),
                ExtensionScopeTarget::App,
                MIGRATABLE_RESOURCE,
                TestResource(3),
                migration_codec(Rc::clone(&first_encode_calls), Rc::new(Cell::new(0))),
            )
            .unwrap();
        old_registrar
            .provide_migratable_resource(
                LocalContributionKey::from_u128(0xfee6),
                ExtensionScopeTarget::App,
                SECOND_MIGRATABLE_RESOURCE,
                TestResource(5),
                second_codec,
            )
            .unwrap();
        let _ = app.install_extension(old_registrar.finish()).unwrap();
        let old_owner = app.runtime().extensions.borrow().owner(EXTENSION).unwrap();
        let old_origin = app.owner_origin(old_owner).unwrap();
        let before = app.extension_graph_fingerprint();
        let revision = app.extension_graph_revision();

        let mut new_registrar = ExtensionRegistrar::new(
            ExtensionManifest::new(
                EXTENSION,
                "transaction-test-extension",
                ExtensionVersion::new(1, 1, 0),
            )
            .replacement_policy(ExtensionReplacementPolicy::Migrate),
        )
        .unwrap();
        new_registrar
            .provide_migratable_resource(
                LocalContributionKey::from_u128(0xfee2),
                ExtensionScopeTarget::App,
                MIGRATABLE_RESOURCE,
                TestResource(30),
                migration_codec(Rc::new(Cell::new(0)), Rc::new(Cell::new(0))),
            )
            .unwrap();
        new_registrar
            .provide_migratable_resource(
                LocalContributionKey::from_u128(0xfee6),
                ExtensionScopeTarget::App,
                SECOND_MIGRATABLE_RESOURCE,
                TestResource(50),
                migration_codec_for(
                    SECOND_MIGRATABLE_RESOURCE,
                    Rc::new(Cell::new(0)),
                    Rc::new(Cell::new(0)),
                ),
            )
            .unwrap();

        let rejected = app
            .begin_replace_extension(new_registrar.finish())
            .unwrap_err();

        assert!(matches!(
            rejected.reason(),
            ExtensionError::Migration(error)
                if matches!(
                    error.as_ref(),
                    ResourceMigrationError::Codec { resource, error }
                        if *resource == SECOND_MIGRATABLE_RESOURCE.id()
                            && error == &ResourceCodecError::new("second encode rejected")
                )
        ));
        assert_eq!(first_encode_calls.get(), 1);
        assert_eq!(second_encode_calls.get(), 1);
        assert_eq!(app.extension_graph_fingerprint(), before);
        assert_eq!(app.extension_graph_revision(), revision);
        assert_eq!(
            app.owner_state(old_owner),
            Ok(crate::owner::OwnerState::Open)
        );
        assert_eq!(
            app.read_resource(app.app_scope(), MIGRATABLE_RESOURCE, |value| value.0)
                .unwrap(),
            3
        );
        assert_eq!(
            app.read_resource(app.app_scope(), SECOND_MIGRATABLE_RESOURCE, |value| value.0,)
                .unwrap(),
            5
        );
        assert_eq!(
            app.census().count(old_origin, CodeCarrierKind::TypedState),
            2
        );
        assert_eq!(
            app.census()
                .count(old_origin, CodeCarrierKind::CodeRegistry),
            2
        );
        assert!(app.restart_reason().is_none());
    }

    #[test]
    fn migrate_decode_error_after_close_requires_restart_without_publishing_default() {
        let mut app = Application::new();
        let old_encode_calls = Rc::new(Cell::new(0));
        let _ = app
            .install_extension(extension_with_migratable_resource(
                0,
                23,
                false,
                migration_codec(Rc::clone(&old_encode_calls), Rc::new(Cell::new(0))),
            ))
            .unwrap();
        let old_owner = app.runtime().extensions.borrow().owner(EXTENSION).unwrap();
        let old_origin = app.owner_origin(old_owner).unwrap();
        let revision = app.extension_graph_revision();
        let decode_calls = Rc::new(Cell::new(0));
        let decode_calls_for_codec = Rc::clone(&decode_calls);
        let new_codec = TypedResourceMigrationCodec::new(
            [MIGRATABLE_RESOURCE.schema()],
            |_value: &TestResource| Ok(Vec::new()),
            move |_, _| {
                decode_calls_for_codec.set(decode_calls_for_codec.get() + 1);
                Err(ResourceCodecError::new("decode rejected"))
            },
        );
        let mut transaction = app
            .begin_replace_extension(extension_with_migratable_resource_policy(
                1,
                99,
                false,
                Some(ExtensionReplacementPolicy::Migrate),
                new_codec,
            ))
            .unwrap();

        let rejected = match app.poll_extension_transaction(&mut transaction) {
            Poll::Ready(Err(rejected)) => rejected,
            _ => panic!("migration decode failure must terminate the transaction"),
        };
        let reason = ExtensionRestartReason::ResourceMigration {
            extension: EXTENSION,
            resource: Some(MIGRATABLE_RESOURCE.id()),
            phase: ExtensionMigrationFailurePhase::DecodeFailed,
            error: Some(Box::new(ResourceMigrationError::Codec {
                resource: MIGRATABLE_RESOURCE.id(),
                error: ResourceCodecError::new("decode rejected"),
            })),
        };
        assert_eq!(
            rejected.reason(),
            &ExtensionError::RestartRequired {
                reason: reason.clone(),
            }
        );
        assert!(
            rejected.into_extensions().is_empty(),
            "post-close migration failure must not return runtime-owned opening values"
        );
        assert_eq!(app.extension_restart_reason(), Some(reason));
        assert_eq!(app.extension_graph_revision(), revision);
        assert_eq!(old_encode_calls.get(), 1);
        assert_eq!(decode_calls.get(), 1);
        assert_eq!(
            app.census().count(old_origin, CodeCarrierKind::TypedState),
            0,
            "decode starts only after old typed state is destroyed"
        );
        assert_eq!(
            app.census()
                .count(old_origin, CodeCarrierKind::CodeRegistry),
            0,
            "decode starts only after the old encoder is destroyed"
        );
        assert!(!app.user_dispatch_open());
    }

    #[test]
    fn migrate_success_returns_the_sticky_restart_reason_from_default_drop() {
        let mut app = Application::new();
        let old_codec = TypedResourceMigrationCodec::new(
            [RESTART_DROP_MIGRATABLE_RESOURCE.schema()],
            |value: &MigrationRestartResource| Ok(value.value.to_le_bytes().to_vec()),
            |_, _| unreachable!("the departing codec must not decode"),
        );
        let mut old_registrar = ExtensionRegistrar::new(ExtensionManifest::new(
            EXTENSION,
            "transaction-test-extension",
            ExtensionVersion::new(1, 0, 0),
        ))
        .unwrap();
        old_registrar
            .provide_migratable_resource(
                LocalContributionKey::from_u128(0xfeeb),
                ExtensionScopeTarget::App,
                RESTART_DROP_MIGRATABLE_RESOURCE,
                MigrationRestartResource {
                    value: 53,
                    restart_on_drop: None,
                },
                old_codec,
            )
            .unwrap();
        let _ = app.install_extension(old_registrar.finish()).unwrap();

        let new_codec = TypedResourceMigrationCodec::new(
            [RESTART_DROP_MIGRATABLE_RESOURCE.schema()],
            |value: &MigrationRestartResource| Ok(value.value.to_le_bytes().to_vec()),
            |_, payload| {
                let bytes: [u8; 4] = payload
                    .try_into()
                    .map_err(|_| ResourceCodecError::new("expected four Resource bytes"))?;
                Ok(MigrationRestartResource {
                    value: u32::from_le_bytes(bytes),
                    restart_on_drop: None,
                })
            },
        );
        let mut new_registrar = ExtensionRegistrar::new(
            ExtensionManifest::new(
                EXTENSION,
                "transaction-test-extension",
                ExtensionVersion::new(1, 1, 0),
            )
            .replacement_policy(ExtensionReplacementPolicy::Migrate),
        )
        .unwrap();
        new_registrar
            .provide_migratable_resource(
                LocalContributionKey::from_u128(0xfeeb),
                ExtensionScopeTarget::App,
                RESTART_DROP_MIGRATABLE_RESOURCE,
                MigrationRestartResource {
                    value: 59,
                    restart_on_drop: Some((
                        app.lifetime_anchor(),
                        ExtensionRestartReason::CommitPanic,
                    )),
                },
                new_codec,
            )
            .unwrap();
        let mut transaction = app.begin_replace_extension(new_registrar.finish()).unwrap();
        let opening_origin = app.owner_origin(opening_owner(&app, &transaction)).unwrap();

        let rejected = match app.poll_extension_transaction(&mut transaction) {
            Poll::Ready(Err(rejected)) => rejected,
            _ => panic!("the staged default restart must terminate the transaction"),
        };

        assert_eq!(
            rejected.reason(),
            &ExtensionError::RestartRequired {
                reason: ExtensionRestartReason::CommitPanic,
            },
            "the returned error must match the sticky first restart reason"
        );
        assert!(rejected.into_extensions().is_empty());
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::CommitPanic)
        );
        assert_eq!(
            app.census()
                .count(opening_origin, CodeCarrierKind::TypedState),
            0
        );
        assert_eq!(
            app.census()
                .count(opening_origin, CodeCarrierKind::CodeRegistry),
            0
        );
    }

    #[test]
    fn migrate_second_decode_error_destroys_every_opening_resource_in_runtime() {
        let mut app = Application::new();
        let old_first_drops = Rc::new(Cell::new(0));
        let old_second_drops = Rc::new(Cell::new(0));
        let old_first_codec = TypedResourceMigrationCodec::new(
            [DROP_MIGRATABLE_RESOURCE.schema()],
            |value: &MigrationDropResource| Ok(value.value.to_le_bytes().to_vec()),
            |_, _| unreachable!("the departing codec must not decode"),
        );
        let old_second_codec = TypedResourceMigrationCodec::new(
            [SECOND_DROP_MIGRATABLE_RESOURCE.schema()],
            |value: &MigrationDropResource| Ok(value.value.to_le_bytes().to_vec()),
            |_, _| unreachable!("the departing codec must not decode"),
        );
        let mut old_registrar = ExtensionRegistrar::new(ExtensionManifest::new(
            EXTENSION,
            "transaction-test-extension",
            ExtensionVersion::new(1, 0, 0),
        ))
        .unwrap();
        old_registrar
            .provide_migratable_resource(
                LocalContributionKey::from_u128(0xfee2),
                ExtensionScopeTarget::App,
                DROP_MIGRATABLE_RESOURCE,
                MigrationDropResource {
                    value: 43,
                    panic_on_drop: false,
                    drops: Rc::clone(&old_first_drops),
                },
                old_first_codec,
            )
            .unwrap();
        old_registrar
            .provide_migratable_resource(
                LocalContributionKey::from_u128(0xfee9),
                ExtensionScopeTarget::App,
                SECOND_DROP_MIGRATABLE_RESOURCE,
                MigrationDropResource {
                    value: 47,
                    panic_on_drop: false,
                    drops: Rc::clone(&old_second_drops),
                },
                old_second_codec,
            )
            .unwrap();
        let _ = app.install_extension(old_registrar.finish()).unwrap();

        let staged_first_drops = Rc::new(Cell::new(0));
        let staged_second_drops = Rc::new(Cell::new(0));
        let decoded_first_drops = Rc::new(Cell::new(0));
        let decoded_first_drops_for_codec = Rc::clone(&decoded_first_drops);
        let first_decode_calls = Rc::new(Cell::new(0));
        let first_decode_calls_for_codec = Rc::clone(&first_decode_calls);
        let second_decode_calls = Rc::new(Cell::new(0));
        let second_decode_calls_for_codec = Rc::clone(&second_decode_calls);
        let new_first_codec = TypedResourceMigrationCodec::new(
            [DROP_MIGRATABLE_RESOURCE.schema()],
            |value: &MigrationDropResource| Ok(value.value.to_le_bytes().to_vec()),
            move |_, payload| {
                first_decode_calls_for_codec.set(first_decode_calls_for_codec.get() + 1);
                let bytes: [u8; 4] = payload
                    .try_into()
                    .map_err(|_| ResourceCodecError::new("expected four Resource bytes"))?;
                Ok(MigrationDropResource {
                    value: u32::from_le_bytes(bytes),
                    panic_on_drop: false,
                    drops: Rc::clone(&decoded_first_drops_for_codec),
                })
            },
        );
        let new_second_codec = TypedResourceMigrationCodec::new(
            [SECOND_DROP_MIGRATABLE_RESOURCE.schema()],
            |value: &MigrationDropResource| Ok(value.value.to_le_bytes().to_vec()),
            move |_, _| {
                second_decode_calls_for_codec.set(second_decode_calls_for_codec.get() + 1);
                Err(ResourceCodecError::new("second decode rejected"))
            },
        );
        let mut new_registrar = ExtensionRegistrar::new(
            ExtensionManifest::new(
                EXTENSION,
                "transaction-test-extension",
                ExtensionVersion::new(1, 1, 0),
            )
            .replacement_policy(ExtensionReplacementPolicy::Migrate),
        )
        .unwrap();
        new_registrar
            .provide_migratable_resource(
                LocalContributionKey::from_u128(0xfee2),
                ExtensionScopeTarget::App,
                DROP_MIGRATABLE_RESOURCE,
                MigrationDropResource {
                    value: 101,
                    panic_on_drop: false,
                    drops: Rc::clone(&staged_first_drops),
                },
                new_first_codec,
            )
            .unwrap();
        new_registrar
            .provide_migratable_resource(
                LocalContributionKey::from_u128(0xfee9),
                ExtensionScopeTarget::App,
                SECOND_DROP_MIGRATABLE_RESOURCE,
                MigrationDropResource {
                    value: 103,
                    panic_on_drop: false,
                    drops: Rc::clone(&staged_second_drops),
                },
                new_second_codec,
            )
            .unwrap();

        let mut transaction = app.begin_replace_extension(new_registrar.finish()).unwrap();
        let opening_origin = app.owner_origin(opening_owner(&app, &transaction)).unwrap();
        let rejected = match app.poll_extension_transaction(&mut transaction) {
            Poll::Ready(Err(rejected)) => rejected,
            _ => panic!("the second migration decoder must terminate the transaction"),
        };
        let reason = ExtensionRestartReason::ResourceMigration {
            extension: EXTENSION,
            resource: Some(SECOND_DROP_MIGRATABLE_RESOURCE.id()),
            phase: ExtensionMigrationFailurePhase::DecodeFailed,
            error: Some(Box::new(ResourceMigrationError::Codec {
                resource: SECOND_DROP_MIGRATABLE_RESOURCE.id(),
                error: ResourceCodecError::new("second decode rejected"),
            })),
        };

        assert_eq!(
            rejected.reason(),
            &ExtensionError::RestartRequired {
                reason: reason.clone(),
            }
        );
        assert!(
            rejected.into_extensions().is_empty(),
            "a partially decoded opening generation must remain runtime-owned"
        );
        assert_eq!(app.extension_restart_reason(), Some(reason));
        assert_eq!(first_decode_calls.get(), 1);
        assert_eq!(second_decode_calls.get(), 1);
        assert_eq!(old_first_drops.get(), 1);
        assert_eq!(old_second_drops.get(), 1);
        assert_eq!(staged_first_drops.get(), 1);
        assert_eq!(staged_second_drops.get(), 1);
        assert_eq!(decoded_first_drops.get(), 1);
        assert_eq!(
            app.census()
                .count(opening_origin, CodeCarrierKind::TypedState),
            0,
            "post-close failure must destroy every opening Resource carrier"
        );
        assert_eq!(
            app.census()
                .count(opening_origin, CodeCarrierKind::CodeRegistry),
            0,
            "post-close failure must destroy every opening migration codec"
        );
        assert!(!app.user_dispatch_open());
    }

    #[test]
    fn migrate_staged_default_drop_panic_discards_decoded_carrier_and_preserves_primary() {
        let mut app = Application::new();
        let old_drops = Rc::new(Cell::new(0));
        let old_decode_drops = Rc::new(Cell::new(0));
        let old_decode_drops_for_codec = Rc::clone(&old_decode_drops);
        let old_codec = TypedResourceMigrationCodec::new(
            [DROP_MIGRATABLE_RESOURCE.schema()],
            |value: &MigrationDropResource| Ok(value.value.to_le_bytes().to_vec()),
            move |_, payload| {
                let bytes: [u8; 4] = payload
                    .try_into()
                    .map_err(|_| ResourceCodecError::new("expected four Resource bytes"))?;
                Ok(MigrationDropResource {
                    value: u32::from_le_bytes(bytes),
                    panic_on_drop: false,
                    drops: Rc::clone(&old_decode_drops_for_codec),
                })
            },
        );
        let mut old_registrar = ExtensionRegistrar::new(ExtensionManifest::new(
            EXTENSION,
            "transaction-test-extension",
            ExtensionVersion::new(1, 0, 0),
        ))
        .unwrap();
        old_registrar
            .provide_migratable_resource(
                LocalContributionKey::from_u128(0xfee2),
                ExtensionScopeTarget::App,
                DROP_MIGRATABLE_RESOURCE,
                MigrationDropResource {
                    value: 37,
                    panic_on_drop: false,
                    drops: Rc::clone(&old_drops),
                },
                old_codec,
            )
            .unwrap();
        let _ = app.install_extension(old_registrar.finish()).unwrap();
        let old_owner = app.runtime().extensions.borrow().owner(EXTENSION).unwrap();
        let old_origin = app.owner_origin(old_owner).unwrap();

        let staged_drops = Rc::new(Cell::new(0));
        let decoded_drops = Rc::new(Cell::new(0));
        let decoded_drops_for_codec = Rc::clone(&decoded_drops);
        let new_codec = TypedResourceMigrationCodec::new(
            [DROP_MIGRATABLE_RESOURCE.schema()],
            |value: &MigrationDropResource| Ok(value.value.to_le_bytes().to_vec()),
            move |_, payload| {
                let bytes: [u8; 4] = payload
                    .try_into()
                    .map_err(|_| ResourceCodecError::new("expected four Resource bytes"))?;
                Ok(MigrationDropResource {
                    value: u32::from_le_bytes(bytes),
                    panic_on_drop: false,
                    drops: Rc::clone(&decoded_drops_for_codec),
                })
            },
        );
        let mut new_registrar = ExtensionRegistrar::new(
            ExtensionManifest::new(
                EXTENSION,
                "transaction-test-extension",
                ExtensionVersion::new(1, 1, 0),
            )
            .replacement_policy(ExtensionReplacementPolicy::Migrate),
        )
        .unwrap();
        new_registrar
            .provide_migratable_resource(
                LocalContributionKey::from_u128(0xfee2),
                ExtensionScopeTarget::App,
                DROP_MIGRATABLE_RESOURCE,
                MigrationDropResource {
                    value: 99,
                    panic_on_drop: true,
                    drops: Rc::clone(&staged_drops),
                },
                new_codec,
            )
            .unwrap();
        let mut transaction = app.begin_replace_extension(new_registrar.finish()).unwrap();
        let opening_origin = app.owner_origin(opening_owner(&app, &transaction)).unwrap();

        let panic = catch_unwind(AssertUnwindSafe(|| {
            let _ = app.poll_extension_transaction(&mut transaction);
        }));

        assert!(panic.is_err());
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::ResourceMigration {
                extension: EXTENSION,
                resource: Some(DROP_MIGRATABLE_RESOURCE.id()),
                phase: ExtensionMigrationFailurePhase::StagedValueDropPanicked,
                error: None,
            })
        );
        assert_eq!(old_drops.get(), 1);
        assert_eq!(staged_drops.get(), 1);
        assert_eq!(decoded_drops.get(), 1);
        assert_eq!(
            app.census().count(old_origin, CodeCarrierKind::TypedState),
            0
        );
        assert_eq!(
            app.census()
                .count(opening_origin, CodeCarrierKind::TypedState),
            0,
            "the panic boundary must discard the decoded opening carrier without reaping"
        );
        assert_eq!(
            app.census()
                .count(opening_origin, CodeCarrierKind::CodeRegistry),
            0,
            "the panic boundary must discard the opening codec in the same deferred batch"
        );
        assert!(!app.user_dispatch_open());
    }

    #[test]
    fn migrate_encoder_panic_restores_sources_and_keeps_precise_first_fault() {
        let mut app = Application::new();
        let old_codec = TypedResourceMigrationCodec::new(
            [MIGRATABLE_RESOURCE.schema()],
            |_value: &TestResource| -> Result<Vec<u8>, ResourceCodecError> {
                panic!("migration encoder panic")
            },
            |_, _| Ok(TestResource(0)),
        );
        let _ = app
            .install_extension(extension_with_migratable_resource(0, 31, false, old_codec))
            .unwrap();
        let old_owner = app.runtime().extensions.borrow().owner(EXTENSION).unwrap();
        let old_origin = app.owner_origin(old_owner).unwrap();

        let panic = catch_unwind(AssertUnwindSafe(|| {
            let _ = app.begin_replace_extension(extension_with_migratable_resource_policy(
                1,
                99,
                false,
                Some(ExtensionReplacementPolicy::Migrate),
                migration_codec(Rc::new(Cell::new(0)), Rc::new(Cell::new(0))),
            ));
        }));

        assert!(panic.is_err());
        let reason = ExtensionRestartReason::ResourceMigration {
            extension: EXTENSION,
            resource: Some(MIGRATABLE_RESOURCE.id()),
            phase: ExtensionMigrationFailurePhase::EncodePanicked,
            error: None,
        };
        assert_eq!(app.extension_restart_reason(), Some(reason));
        assert_eq!(
            app.census().count(old_origin, CodeCarrierKind::TypedState),
            1,
            "the old value must be restored before the encoder panic resumes"
        );
        assert_eq!(
            app.census()
                .count(old_origin, CodeCarrierKind::CodeRegistry),
            1,
            "the old encoder must be restored before its panic resumes"
        );
        assert_eq!(
            app.owner_state(old_owner),
            Ok(crate::owner::OwnerState::Poisoned)
        );
        assert!(!app.user_dispatch_open());
    }

    #[test]
    fn preclose_guard_rejection_returns_unadmitted_resource_and_codec_without_census_residue() {
        let mut app = Application::new();
        let _ = app
            .install_extension(extension_with_migratable_resource(
                0,
                1,
                false,
                migration_codec(Rc::new(Cell::new(0)), Rc::new(Cell::new(0))),
            ))
            .unwrap();
        let old_owner = app.runtime().extensions.borrow().owner(EXTENSION).unwrap();
        let old_origin = app.owner_origin(old_owner).unwrap();
        let prepared = app
            .prepare_replace(ExtensionBatchTransfer::one(
                extension_with_migratable_resource(
                    1,
                    2,
                    false,
                    migration_codec(Rc::new(Cell::new(0)), Rc::new(Cell::new(0))),
                ),
            ))
            .unwrap();
        let guard = app.begin_extension_close_guard(Vec::new()).unwrap();

        let (error, mut staged) = app.begin_extension_transaction(prepared).unwrap_err();

        assert!(matches!(error, ExtensionError::RuntimeUnavailable(_)));
        assert!(app.restart_reason().is_none());
        assert_eq!(
            app.owner_state(old_owner),
            Ok(crate::owner::OwnerState::Open)
        );
        assert_eq!(
            app.census().count(old_origin, CodeCarrierKind::TypedState),
            1,
            "the failed opening owner must leave only the installed Resource carrier"
        );
        assert_eq!(
            app.census()
                .count(old_origin, CodeCarrierKind::CodeRegistry),
            1,
            "the failed opening owner must leave only the installed codec carrier"
        );
        let staged_resource = staged[0]
            .contributions
            .iter()
            .find_map(|contribution| match contribution {
                StagedContribution::Resource(resource) => Some(resource),
                _ => None,
            })
            .unwrap();
        assert!(!staged_resource.value_is_admitted());
        assert!(!staged_resource.migration_is_admitted());

        guard.finish();
        let mut transaction = app.begin_replace_extension(staged.pop().unwrap()).unwrap();
        let opening_origin = app.owner_origin(opening_owner(&app, &transaction)).unwrap();
        assert_eq!(
            app.census()
                .count(opening_origin, CodeCarrierKind::CodeRegistry),
            1,
            "retry must admit the returned codec exactly once"
        );
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Ok(_))
        ));
        assert_eq!(
            app.read_resource(app.app_scope(), MIGRATABLE_RESOURCE, |value| value.0)
                .unwrap(),
            2
        );
    }

    #[test]
    fn preclose_guard_rejection_returns_unadmitted_managed_recipe_for_exact_retry() {
        let spawner = Arc::new(RetainingSourceSpawner::default());
        let mut app =
            Application::new_with_execution_ports(Arc::new(TestDispatcher), spawner.clone());
        let extension = ExtensionId::from_u128(0xfeed_1001);
        let local_key = LocalContributionKey::from_u128(0xfeed_1002);
        let source_drops = Rc::new(Cell::new(0));
        let callback_drops = Rc::new(Cell::new(0));
        let (sender, source) = byte_channel();
        let mut builder = Extension::builder(
            extension,
            "managed-preclose-retry",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        let callback_probe = DropProbe(Rc::clone(&callback_drops));
        builder
            .subscription(local_key)
            .unwrap()
            .bind(crate::extension::subscription::listen(
                "managed preclose retry source",
                ManagedProbeSource {
                    source: Some(source),
                    drops: Rc::clone(&source_drops),
                },
                move |_, _cx| {
                    let _ = &callback_probe;
                    Ok(())
                },
            ))
            .unwrap();
        let prepared = app
            .prepare_install(ExtensionBatchTransfer::one(builder.finish().unwrap()))
            .unwrap();
        let guard = app.begin_extension_close_guard(Vec::new()).unwrap();

        let (error, mut staged) = app.begin_extension_transaction(prepared).unwrap_err();

        assert!(matches!(error, ExtensionError::RuntimeUnavailable(_)));
        assert!(staged[0].has_unadmitted_managed_activation());
        assert_eq!(source_drops.get(), 0);
        assert_eq!(callback_drops.get(), 0);
        assert_eq!(
            sender.try_send([1_u8]).unwrap_err().kind(),
            SourceSubmitErrorKind::Inactive
        );
        assert!(app.restart_reason().is_none());

        guard.finish();
        let mut commit = app.install_extension(staged.pop().unwrap()).unwrap();
        assert!(commit.take_activation(extension).is_none());
        assert_eq!(source_drops.get(), 1);
        assert_eq!(callback_drops.get(), 0);
        assert_eq!(spawner.poll_drivers(), [Poll::Pending]);
        sender.try_send([2_u8]).unwrap();
        assert!(app.poll_async_work().made_progress());

        let mut uninstall = app.begin_uninstall_extension(extension).unwrap();
        assert!(matches!(
            app.poll_extension_transaction(&mut uninstall),
            Poll::Pending
        ));
        assert_eq!(spawner.poll_drivers(), [Poll::Ready(())]);
        assert!(app.poll_async_work().made_progress());
        assert!(matches!(
            app.poll_extension_transaction(&mut uninstall),
            Poll::Ready(Ok(_))
        ));
        assert_eq!(source_drops.get(), 1);
        assert_eq!(callback_drops.get(), 1);
        assert_eq!(
            sender.try_send([3_u8]).unwrap_err().kind(),
            SourceSubmitErrorKind::Closed
        );
    }

    #[test]
    fn preclose_carrier_accounting_fault_does_not_return_or_drop_the_extension() {
        let source_drops = Rc::new(Cell::new(0));
        let callback_drops = Rc::new(Cell::new(0));
        let extension = ExtensionId::from_u128(0xfeed_1003);
        let mut app = Application::new();
        let mut prepared = app
            .prepare_install(ExtensionBatchTransfer::one(managed_probe_extension(
                extension,
                0xfeed_1010,
                &source_drops,
                &callback_drops,
            )))
            .unwrap();
        let guard = app.begin_extension_close_guard(Vec::new()).unwrap();
        let opening = app
            .create_owner_internal(OwnerKind::Extension, Some(app.owner()))
            .unwrap();
        let origin = app.owner_origin(opening).unwrap();
        let program = prepared.staged[0]
            .take_unadmitted_managed_activation()
            .expect("the prepared managed Extension has one unadmitted program");
        let lease = app.runtime().register_code_carrier(
            origin,
            CodeCarrierKind::CodeRegistry,
            "preclose accounting fault probe",
        );
        let carrier = TransferableCodeCarrier::new(lease, program);
        let carrier_id = carrier.carrier_id();
        prepared.staged[0].admit_managed_activation(carrier);
        app.runtime().unregister_carrier(carrier_id).unwrap();

        let (error, staged) = app.abort_preclose_extension_transaction(
            &[(extension, opening)],
            guard,
            ExtensionError::SafePointBusy { owner: opening },
            prepared.staged,
        );

        assert!(staged.is_empty());
        assert!(matches!(
            error,
            ExtensionError::RuntimeUnavailable(RuntimeEntryError::RestartPending {
                reason: RuntimeRestartReason::AsyncWorkAccounting { .. },
            })
        ));
        assert_eq!(source_drops.get(), 0);
        assert_eq!(callback_drops.get(), 0);
        assert!(!app.user_dispatch_open());
    }

    #[test]
    fn preclose_opening_owner_cleanup_fault_does_not_return_or_drop_the_extension() {
        let source_drops = Rc::new(Cell::new(0));
        let callback_drops = Rc::new(Cell::new(0));
        let mut app = Application::new();
        let prepared = app
            .prepare_install(ExtensionBatchTransfer::one(managed_probe_extension(
                EXTENSION,
                0xfeed_1020,
                &source_drops,
                &callback_drops,
            )))
            .unwrap();
        let guard = app.begin_extension_close_guard(Vec::new()).unwrap();
        let opening = app
            .create_owner_internal(OwnerKind::Extension, Some(app.owner()))
            .unwrap();
        app.runtime().poison_owner(opening);

        let (error, staged) = app.abort_preclose_extension_transaction(
            &[(EXTENSION, opening)],
            guard,
            ExtensionError::SafePointBusy { owner: opening },
            prepared.staged,
        );

        assert!(staged.is_empty());
        assert!(matches!(
            error,
            ExtensionError::RestartRequired {
                reason: ExtensionRestartReason::CommitPanic,
            }
        ));
        assert_eq!(source_drops.get(), 0);
        assert_eq!(callback_drops.get(), 0);
        assert_eq!(
            app.owner_state(opening),
            Ok(crate::owner::OwnerState::Poisoned)
        );
        assert!(!app.user_dispatch_open());
    }

    #[test]
    fn uninstall_drops_the_registered_migration_codec_exactly_once() {
        let drops = Rc::new(Cell::new(0));
        let probe = DropProbe(Rc::clone(&drops));
        let codec = TypedResourceMigrationCodec::new(
            [MIGRATABLE_RESOURCE.schema()],
            move |value: &TestResource| {
                let _retain_probe = &probe;
                Ok(value.0.to_le_bytes().to_vec())
            },
            |_, payload| {
                let bytes: [u8; 4] = payload
                    .try_into()
                    .map_err(|_| ResourceCodecError::new("expected four Resource bytes"))?;
                Ok(TestResource(u32::from_le_bytes(bytes)))
            },
        );
        let mut app = Application::new();
        let _ = app
            .install_extension(extension_with_migratable_resource(0, 1, false, codec))
            .unwrap();
        assert_eq!(drops.get(), 0);

        let mut transaction = app.begin_uninstall_extension(EXTENSION).unwrap();
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Ok(_))
        ));

        assert_eq!(drops.get(), 1);
    }

    #[test]
    fn runtime_shutdown_drops_the_registered_migration_codec_exactly_once() {
        let drops = Rc::new(Cell::new(0));
        {
            let probe = DropProbe(Rc::clone(&drops));
            let codec = TypedResourceMigrationCodec::new(
                [MIGRATABLE_RESOURCE.schema()],
                move |value: &TestResource| {
                    let _retain_probe = &probe;
                    Ok(value.0.to_le_bytes().to_vec())
                },
                |_, payload| {
                    let bytes: [u8; 4] = payload
                        .try_into()
                        .map_err(|_| ResourceCodecError::new("expected four Resource bytes"))?;
                    Ok(TestResource(u32::from_le_bytes(bytes)))
                },
            );
            let mut app = Application::new();
            let _ = app
                .install_extension(extension_with_migratable_resource(0, 1, false, codec))
                .unwrap();
            assert_eq!(drops.get(), 0);
        }

        assert_eq!(drops.get(), 1);
    }

    #[test]
    fn graph_revision_overflow_is_sticky_restart_instead_of_a_retryable_error() {
        let mut app = Application::new();
        app.runtime().extensions.borrow_mut().revision = u64::MAX;

        let rejected = app.install_extension(extension(0)).unwrap_err();

        assert!(matches!(
            rejected.reason(),
            ExtensionError::RestartRequired {
                reason: ExtensionRestartReason::GraphRevisionOverflow
            }
        ));
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::GraphRevisionOverflow)
        );
        assert!(!app.user_dispatch_open());
        assert_eq!(app.extension_graph_revision(), u64::MAX);
    }

    #[test]
    fn transaction_reap_does_not_resurrect_a_retained_capability_binding() {
        let mut app = Application::new();
        let retained = ExtensionId::from_u128(0x00fe_ed10);
        let departing = ExtensionId::from_u128(0x00fe_ed20);
        let local_key = LocalContributionKey::from_u128(0x00fe_ed11);
        let mut retained_registrar = ExtensionRegistrar::new(ExtensionManifest::new(
            retained,
            "retained-capability-extension",
            ExtensionVersion::new(1, 0, 0),
        ))
        .unwrap();
        retained_registrar
            .declare_owned_capability(local_key, ExtensionContributionKind::Subscription)
            .unwrap();
        let departing_extension = ExtensionRegistrar::new(ExtensionManifest::new(
            departing,
            "departing-extension",
            ExtensionVersion::new(1, 0, 0),
        ))
        .unwrap()
        .finish();
        let mut commit = app
            .install_extensions(vec![retained_registrar.finish(), departing_extension])
            .unwrap();
        let activation = commit.take_activation(retained).unwrap();
        let (subscription, ticket) = app
            .activate_extension(activation, |cx| {
                cx.register_subscription_ticket_for_test(
                    local_key,
                    "retained completed subscription",
                )
            })
            .unwrap();
        let mut driver =
            ticket.into_local_driver(|| async { Ok(()) }, Arc::new(TestDispatcher), None);
        subscription.cancel();
        let waker = std::task::Waker::noop();
        let mut context = std::task::Context::from_waker(waker);
        assert!(matches!(
            std::future::Future::poll(std::pin::Pin::new(&mut driver), &mut context),
            Poll::Ready(())
        ));
        assert!(
            app.runtime()
                .extensions
                .borrow()
                .live
                .activated_capabilities
                .contains_key(&retained)
        );

        let mut transaction = app.begin_uninstall_extension(departing).unwrap();
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Ok(_))
        ));

        assert!(
            !app.runtime()
                .extensions
                .borrow()
                .live
                .activated_capabilities
                .contains_key(&retained),
            "the graph swap must not restore a capability removed by quiescence reap"
        );
    }
}
