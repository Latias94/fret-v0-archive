use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::{Rc, Weak};
use std::sync::Arc;

use slotmap::SlotMap;

use crate::application::{
    CarrierDropFaultPolicy, CarrierTeardownOutcome, OwnedOwnerReapDeferralGuard, OwnerReapPolicy,
    RuntimeInner, UnwindFirstFaultReservation,
};
use crate::code_epoch::CodeEpoch;
use crate::owner::{CodeOrigin, OwnerId};
use crate::restart::{RuntimeEntryError, RuntimeRestartReason};
use crate::task::dispose_panic_payload;

slotmap::new_key_type! {
    pub(crate) struct CarrierId;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum CodeCarrierKind {
    ActiveExecution,
    FrameLocal,
    CodeRegistry,
    TypedState,
    AsyncWork,
    ExternalRegistration,
    OriginQueue,
    RuntimePermanentKernel,
}

/// Outcome of destroying one frame-local code carrier.
///
/// Panic outcomes are isolated after the runtime records their poison and restart state. Callers
/// may therefore preserve an earlier user-code panic without risking a double unwind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FrameCarrierFinish {
    Dropped,
    DropPanicked,
    AccountingFault,
}

struct CarrierRecord {
    origin: CodeOrigin,
    kind: CodeCarrierKind,
    label: Cow<'static, str>,
}

#[derive(Default)]
pub(crate) struct CarrierLedger {
    carriers: SlotMap<CarrierId, CarrierRecord>,
    owner_counts: HashMap<OwnerId, usize>,
    poison: Option<CarrierLedgerFault>,
}

impl CarrierLedger {
    pub(crate) fn register(
        &mut self,
        origin: CodeOrigin,
        kind: CodeCarrierKind,
        label: impl Into<Cow<'static, str>>,
    ) -> CarrierId {
        self.insert(CarrierRecord {
            origin,
            kind,
            label: label.into(),
        })
    }

    pub(crate) fn unregister(&mut self, carrier: CarrierId) -> Result<(), CarrierLedgerFault> {
        let Some(record) = self.carriers.remove(carrier) else {
            return Err(self.poison(CarrierLedgerFault::DuplicateUnregister));
        };
        let owner = record.origin.owner();
        let Some(count) = self.owner_counts.get_mut(&owner) else {
            return Err(self.poison(CarrierLedgerFault::OwnerCountMissing { owner }));
        };
        let Some(next) = count.checked_sub(1) else {
            return Err(self.poison(CarrierLedgerFault::OwnerCountUnderflow { owner }));
        };
        *count = next;
        if next == 0 {
            self.owner_counts.remove(&owner);
        }
        Ok(())
    }

    pub(crate) fn require_registered(
        &mut self,
        carrier: CarrierId,
    ) -> Result<(), CarrierLedgerFault> {
        if self.carriers.contains_key(carrier) {
            Ok(())
        } else {
            Err(self.poison(CarrierLedgerFault::MissingExpectedCarrier))
        }
    }

    pub(crate) fn reclassify(
        &mut self,
        carrier: CarrierId,
        origin: CodeOrigin,
        expected: CodeCarrierKind,
        replacement: CodeCarrierKind,
        label: &'static str,
    ) -> Result<(), CarrierLedgerFault> {
        let Some(record) = self.carriers.get(carrier) else {
            return Err(self.poison(CarrierLedgerFault::StaleReclassification));
        };
        if record.origin != origin || record.kind != expected {
            return Err(self.poison(CarrierLedgerFault::InvalidReclassification));
        }
        let record = self
            .carriers
            .get_mut(carrier)
            .expect("a validated carrier must remain live during reclassification");
        record.kind = replacement;
        record.label = Cow::Borrowed(label);
        Ok(())
    }

    pub(crate) fn has_owner(&self, owner: OwnerId) -> bool {
        self.owner_counts.contains_key(&owner)
    }

    fn owner_total(&self, owner: OwnerId) -> usize {
        self.owner_counts.get(&owner).copied().unwrap_or_default()
    }

    pub(crate) fn first_unlisted_owner_carrier(
        &self,
        owners: &[OwnerId],
        removable: &HashSet<CarrierId>,
    ) -> Option<OwnerId> {
        owners.iter().copied().find(|owner| {
            self.carriers.iter().any(|(carrier, record)| {
                record.origin.owner() == *owner && !removable.contains(&carrier)
            })
        })
    }

    pub(crate) fn first_executing_owner(&self, owners: &[OwnerId]) -> Option<OwnerId> {
        owners.iter().copied().find(|owner| {
            self.carriers.values().any(|record| {
                record.origin.owner() == *owner
                    && matches!(
                        record.kind,
                        CodeCarrierKind::ActiveExecution | CodeCarrierKind::FrameLocal
                    )
            })
        })
    }

    pub(crate) fn count(&self, origin: CodeOrigin, kind: CodeCarrierKind) -> usize {
        self.carriers
            .values()
            .filter(|record| record.origin == origin && record.kind == kind)
            .count()
    }

    #[cfg(test)]
    pub(crate) fn count_kind(&self, kind: CodeCarrierKind) -> usize {
        self.carriers
            .values()
            .filter(|record| record.kind == kind)
            .count()
    }

    fn blockers_for_epoch(&self, epoch: CodeEpoch) -> Vec<CensusBlocker> {
        self.carriers
            .values()
            .filter(|record| record.origin.epoch() == epoch)
            .map(CensusBlocker::from)
            .collect()
    }

    fn insert(&mut self, record: CarrierRecord) -> CarrierId {
        let count = self.owner_counts.entry(record.origin.owner()).or_default();
        *count = count
            .checked_add(1)
            .expect("carrier count overflow requires process restart");
        self.carriers.insert(record)
    }

    fn poison(&mut self, fault: CarrierLedgerFault) -> CarrierLedgerFault {
        self.poison.get_or_insert_with(|| fault.clone());
        fault
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub(crate) enum CarrierLedgerFault {
    #[error("a code carrier was unregistered more than once or after becoming stale")]
    DuplicateUnregister,
    #[error("an expected code carrier was missing or stale")]
    MissingExpectedCarrier,
    #[error("owner {owner:?} has a carrier but no owner-count entry")]
    OwnerCountMissing { owner: OwnerId },
    #[error("owner {owner:?} carrier count underflowed")]
    OwnerCountUnderflow { owner: OwnerId },
    #[error("a stale code carrier was reclassified")]
    StaleReclassification,
    #[error("a code carrier was reclassified from the wrong origin or kind")]
    InvalidReclassification,
}

pub struct Census<'a> {
    ledger: &'a RefCell<CarrierLedger>,
}

impl<'a> Census<'a> {
    pub(crate) fn new(ledger: &'a RefCell<CarrierLedger>) -> Self {
        Self { ledger }
    }

    pub fn count(&self, origin: CodeOrigin, kind: CodeCarrierKind) -> usize {
        self.ledger.borrow().count(origin, kind)
    }

    /// Total live code-bearing carriers attributed to one owner generation.
    pub fn owner_total(&self, owner: OwnerId) -> usize {
        self.ledger.borrow().owner_total(owner)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CensusBlocker {
    owner: OwnerId,
    epoch: CodeEpoch,
    kind: CodeCarrierKind,
    label: Arc<str>,
}

impl CensusBlocker {
    pub fn owner(&self) -> OwnerId {
        self.owner
    }

    pub fn epoch(&self) -> CodeEpoch {
        self.epoch
    }

    pub fn kind(&self) -> CodeCarrierKind {
        self.kind
    }

    pub fn label(&self) -> &str {
        &self.label
    }
}

impl From<&CarrierRecord> for CensusBlocker {
    fn from(record: &CarrierRecord) -> Self {
        Self {
            owner: record.origin.owner(),
            epoch: record.origin.epoch(),
            kind: record.kind,
            label: Arc::from(record.label.as_ref()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum EpochCensusError {
    #[error("code epoch {epoch:?} still has {blocker_count} active carriers")]
    NotEmpty {
        epoch: CodeEpoch,
        blocker_count: usize,
        blockers: Vec<CensusBlocker>,
    },
    #[error(
        "code epoch {epoch:?} cannot be certified empty because the carrier ledger is poisoned: {reason}"
    )]
    LedgerPoisoned { epoch: CodeEpoch, reason: Arc<str> },
    #[error(
        "code epoch {epoch:?} still has UI epoch blockers: {legacy_global_value_count} legacy global values, {legacy_model_count} legacy models, {active_drag_payload_count} active drag payloads"
    )]
    #[doc(hidden)]
    UiEpochBlockersLive {
        epoch: CodeEpoch,
        legacy_global_value_count: usize,
        legacy_model_count: usize,
        active_drag_payload_count: usize,
    },
    #[error(
        "code epoch {epoch:?} cannot be certified empty because process-global legacy host code was registered"
    )]
    #[doc(hidden)]
    LegacyProcessHostCodeLive { epoch: CodeEpoch },
}

impl EpochCensusError {
    pub(crate) fn from_ledger(epoch: CodeEpoch, ledger: &CarrierLedger) -> Option<Self> {
        if let Some(fault) = &ledger.poison {
            return Some(Self::LedgerPoisoned {
                epoch,
                reason: Arc::from(fault.to_string()),
            });
        }
        let blockers = ledger.blockers_for_epoch(epoch);
        (!blockers.is_empty()).then_some(Self::NotEmpty {
            epoch,
            blocker_count: blockers.len(),
            blockers,
        })
    }

    pub(crate) fn ui_epoch_blockers_live(
        epoch: CodeEpoch,
        legacy_global_value_count: usize,
        legacy_model_count: usize,
        active_drag_payload_count: usize,
    ) -> Self {
        Self::UiEpochBlockersLive {
            epoch,
            legacy_global_value_count,
            legacy_model_count,
            active_drag_payload_count,
        }
    }

    pub(crate) const fn legacy_process_host_code_live(epoch: CodeEpoch) -> Self {
        Self::LegacyProcessHostCodeLive { epoch }
    }

    pub fn epoch(&self) -> CodeEpoch {
        match self {
            Self::NotEmpty { epoch, .. }
            | Self::LedgerPoisoned { epoch, .. }
            | Self::UiEpochBlockersLive { epoch, .. }
            | Self::LegacyProcessHostCodeLive { epoch } => *epoch,
        }
    }

    pub fn blockers(&self) -> &[CensusBlocker] {
        match self {
            Self::NotEmpty { blockers, .. } => blockers,
            Self::LedgerPoisoned { .. }
            | Self::UiEpochBlockersLive { .. }
            | Self::LegacyProcessHostCodeLive { .. } => &[],
        }
    }

    pub fn poison_reason(&self) -> Option<&str> {
        match self {
            Self::NotEmpty { .. }
            | Self::UiEpochBlockersLive { .. }
            | Self::LegacyProcessHostCodeLive { .. } => None,
            Self::LedgerPoisoned { reason, .. } => Some(reason),
        }
    }
}

/// An unwind-safe registration for code that is currently executing.
#[doc(hidden)]
pub struct CodeLease {
    ledger: Rc<RefCell<CarrierLedger>>,
    carrier: Option<CarrierId>,
    origin: CodeOrigin,
    runtime: Weak<RuntimeInner>,
}

impl CodeLease {
    pub(crate) fn new(
        ledger: &Rc<RefCell<CarrierLedger>>,
        carrier: CarrierId,
        origin: CodeOrigin,
        runtime: Weak<RuntimeInner>,
    ) -> Self {
        Self {
            ledger: ledger.clone(),
            carrier: Some(carrier),
            origin,
            runtime,
        }
    }

    pub(crate) fn unregister_without_reap(mut self) -> Result<(), CarrierLedgerFault> {
        let carrier = self
            .carrier
            .take()
            .expect("a live code lease owns one registered carrier");
        self.ledger.borrow_mut().unregister(carrier)
    }

    /// Leaves this carrier registered until the complete runtime ledger is destroyed.
    ///
    /// Frozen process-hosted code can escape the lifetime of the Rust object that installed it.
    /// Discarding unregister authority is therefore the conservative proof: the legacy runtime can
    /// never authenticate old-epoch zero, while dropping the runtime still releases the ledger.
    pub(crate) fn retain_until_runtime_drop(mut self) {
        self.carrier
            .take()
            .expect("a live code lease owns one registered carrier");
    }

    fn retain_for_restart(mut self, reason: RuntimeRestartReason) {
        self.carrier
            .take()
            .expect("a live code lease owns one registered carrier");
        let Some(runtime) = self.runtime.upgrade() else {
            return;
        };
        let owner = self.origin.owner();
        if let Err(panic) = catch_unwind(AssertUnwindSafe(|| runtime.poison_owner(owner))) {
            let _ = dispose_panic_payload(panic);
        }
        if let Err(panic) = catch_unwind(AssertUnwindSafe(|| runtime.request_restart(reason))) {
            let _ = dispose_panic_payload(panic);
        }
    }

    pub(crate) fn origin(&self) -> CodeOrigin {
        self.origin
    }

    fn runtime(&self) -> Option<Rc<RuntimeInner>> {
        self.runtime.upgrade()
    }

    pub(crate) fn belongs_to(&self, runtime: &RuntimeInner) -> bool {
        self.runtime()
            .is_some_and(|owner| std::ptr::eq(Rc::as_ptr(&owner), runtime))
    }

    pub(crate) fn carrier_id(&self) -> CarrierId {
        self.carrier
            .expect("a live code lease owns one registered carrier")
    }

    pub(crate) fn into_registered_carrier(mut self) -> (CodeOrigin, CarrierId) {
        let carrier = self
            .carrier
            .take()
            .expect("a live code lease owns one registered carrier");
        (self.origin, carrier)
    }

    fn finish_frame_value<T>(self, value: T) -> FrameCarrierFinish {
        let (reap, fault_policy) = if std::thread::panicking() {
            (
                OwnerReapPolicy::Deferred,
                CarrierDropFaultPolicy::DeferToBoundary,
            )
        } else {
            (
                OwnerReapPolicy::AfterSuccessfulRelease,
                CarrierDropFaultPolicy::RequestRestart,
            )
        };
        self.finish_frame_value_with_policy(value, reap, fault_policy)
    }

    fn finish_frame_value_without_reap<T>(self, value: T) -> FrameCarrierFinish {
        self.finish_frame_value_with_policy(
            value,
            OwnerReapPolicy::Deferred,
            CarrierDropFaultPolicy::DeferToBoundary,
        )
    }

    fn finish_frame_value_with_policy<T>(
        mut self,
        value: T,
        reap: OwnerReapPolicy,
        fault_policy: CarrierDropFaultPolicy,
    ) -> FrameCarrierFinish {
        let carrier = self
            .carrier
            .take()
            .expect("a live code lease owns one registered carrier");
        // Do not let a public `'static` carrier strongly retain the whole runtime: it could be
        // inserted into that runtime's own retained state and form a shutdown-preventing cycle.
        // Once the runtime is gone, only terminal value destruction and the original standalone
        // ledger remain meaningful; there is no live owner arena or restart gate to update.
        let Some(runtime) = self.runtime.upgrade() else {
            if let Err(panic) = catch_unwind(AssertUnwindSafe(|| drop(value))) {
                let _ = dispose_panic_payload(panic);
                return FrameCarrierFinish::DropPanicked;
            }
            return match catch_unwind(AssertUnwindSafe(|| {
                self.ledger.borrow_mut().unregister(carrier)
            })) {
                Ok(Ok(())) => FrameCarrierFinish::Dropped,
                Ok(Err(_)) => FrameCarrierFinish::AccountingFault,
                Err(panic) => {
                    let _ = dispose_panic_payload(panic);
                    FrameCarrierFinish::AccountingFault
                }
            };
        };
        runtime.finish_frame_carrier_value(self.origin, carrier, value, reap, fault_policy)
    }

    #[cfg(test)]
    pub(crate) fn into_registered_carrier_for_test(mut self) -> (CodeOrigin, CarrierId) {
        let carrier = self
            .carrier
            .take()
            .expect("a live code lease owns one registered carrier");
        (self.origin, carrier)
    }

    #[cfg(test)]
    pub(crate) fn carrier_for_test(&self) -> CarrierId {
        self.carrier
            .expect("a live code lease owns one registered carrier")
    }
}

/// A code-bearing value paired with the exact runtime registration that accounts for it.
///
/// Pending declarations move this carrier as one unit. They may transfer it into a runtime-owned
/// registry or execution boundary, but cannot leave an independently droppable weak runtime, raw
/// carrier ID, and user value behind.
pub(crate) struct TransferableCodeCarrier<T> {
    lease: Option<CodeLease>,
    value: Option<T>,
}

#[must_use = "carrier release must distinguish clean ownership return from accounting failure"]
pub(crate) enum TransferableCodeCarrierRelease<T> {
    Released(T),
    AccountingFault(T),
}

impl<T> TransferableCodeCarrier<T> {
    pub(crate) fn new(lease: CodeLease, value: T) -> Self {
        Self {
            lease: Some(lease),
            value: Some(value),
        }
    }

    pub(crate) fn origin(&self) -> CodeOrigin {
        self.lease
            .as_ref()
            .expect("a transferable code carrier owns one lease")
            .origin
    }

    pub(crate) fn runtime(&self) -> Option<Rc<RuntimeInner>> {
        self.lease
            .as_ref()
            .expect("a transferable code carrier owns one lease")
            .runtime()
    }

    pub(crate) fn belongs_to(&self, runtime: &RuntimeInner) -> bool {
        self.lease
            .as_ref()
            .expect("a transferable code carrier owns one lease")
            .belongs_to(runtime)
    }

    pub(crate) fn carrier_id(&self) -> CarrierId {
        self.lease
            .as_ref()
            .expect("a transferable code carrier owns one lease")
            .carrier
            .expect("a live code lease owns one registered carrier")
    }

    pub(crate) fn value_ref(&self) -> &T {
        self.value
            .as_ref()
            .expect("a transferable code carrier owns one value")
    }

    pub(crate) fn value_mut(&mut self) -> &mut T {
        self.value
            .as_mut()
            .expect("a transferable code carrier owns one value")
    }

    /// Replace the carried value without changing its owner/epoch registration.
    ///
    /// The caller must keep the returned value inside an active execution boundary until its
    /// destructor has completed. This is used by Resource migration so decoded state enters the
    /// already-counted opening-owner carrier before the staged default value is released.
    pub(crate) fn replace_value(&mut self, replacement: T) -> T {
        std::mem::replace(
            self.value
                .as_mut()
                .expect("a transferable code carrier owns one value"),
            replacement,
        )
    }

    pub(crate) fn into_registered_parts(
        mut self,
        runtime: &RuntimeInner,
    ) -> (CodeOrigin, CarrierId, T) {
        assert!(
            self.belongs_to(runtime),
            "a transferable code carrier can enter only its registering runtime"
        );
        let lease = self
            .lease
            .take()
            .expect("a transferable code carrier owns one lease");
        let value = self
            .value
            .take()
            .expect("a transferable code carrier owns one value");
        let (origin, carrier) = lease.into_registered_carrier();
        (origin, carrier, value)
    }

    /// Return the value to its caller without destroying it or running the owner reaper.
    ///
    /// This is the reversible half of an admitted declaration. A ledger failure still returns the
    /// value, but poisons the exact owner and forces the caller to report a restart-only outcome.
    pub(crate) fn release_value_without_reap(mut self) -> TransferableCodeCarrierRelease<T> {
        let lease = self
            .lease
            .take()
            .expect("a transferable code carrier owns one lease");
        let value = self
            .value
            .take()
            .expect("a transferable code carrier owns one value");
        let origin = lease.origin();
        let runtime = lease.runtime();
        let unregister = catch_unwind(AssertUnwindSafe(|| lease.unregister_without_reap()));
        match unregister {
            Ok(Ok(())) => TransferableCodeCarrierRelease::Released(value),
            Ok(Err(_)) => {
                record_transferable_accounting_fault(runtime.as_ref(), origin.owner());
                TransferableCodeCarrierRelease::AccountingFault(value)
            }
            Err(panic) => {
                record_transferable_accounting_fault(runtime.as_ref(), origin.owner());
                let _ = dispose_panic_payload(panic);
                TransferableCodeCarrierRelease::AccountingFault(value)
            }
        }
    }

    pub(crate) fn finish(mut self, reap: OwnerReapPolicy) -> CarrierTeardownOutcome {
        self.finish_inner(reap)
    }

    fn finish_inner(&mut self, reap: OwnerReapPolicy) -> CarrierTeardownOutcome {
        let mut lease = self
            .lease
            .take()
            .expect("a transferable code carrier owns one lease");
        let value = self
            .value
            .take()
            .expect("a transferable code carrier owns one value");
        let carrier = lease
            .carrier
            .take()
            .expect("a live code lease owns one registered carrier");
        let Some(runtime) = lease.runtime() else {
            if let Err(panic) = catch_unwind(AssertUnwindSafe(|| drop(value))) {
                return CarrierTeardownOutcome::ValueDropPanicked(panic);
            }
            return match catch_unwind(AssertUnwindSafe(|| {
                lease.ledger.borrow_mut().unregister(carrier)
            })) {
                Ok(Ok(())) => CarrierTeardownOutcome::Released,
                Ok(Err(_)) => CarrierTeardownOutcome::AccountingFault,
                Err(panic) => {
                    let _ = dispose_panic_payload(panic);
                    CarrierTeardownOutcome::AccountingFault
                }
            };
        };
        runtime.drop_carrier_value(lease.origin, carrier, value, reap)
    }

    #[cfg(test)]
    pub(crate) fn ledger_for_test(&self) -> Rc<RefCell<CarrierLedger>> {
        Rc::clone(
            &self
                .lease
                .as_ref()
                .expect("a transferable code carrier owns one lease")
                .ledger,
        )
    }
}

fn record_transferable_accounting_fault(runtime: Option<&Rc<RuntimeInner>>, owner: OwnerId) {
    let Some(runtime) = runtime else {
        return;
    };
    if let Err(panic) = catch_unwind(AssertUnwindSafe(|| {
        runtime.record_carrier_accounting_fault(owner)
    })) {
        let _ = dispose_panic_payload(panic);
    }
}

impl<T> Drop for TransferableCodeCarrier<T> {
    fn drop(&mut self) {
        if self.lease.is_none() && self.value.is_none() {
            return;
        }
        let origin = self.origin();
        let runtime = self.runtime();
        let reap = if std::thread::panicking() {
            OwnerReapPolicy::Deferred
        } else {
            OwnerReapPolicy::AfterSuccessfulRelease
        };
        match catch_unwind(AssertUnwindSafe(|| self.finish_inner(reap))) {
            Ok(CarrierTeardownOutcome::Released | CarrierTeardownOutcome::AccountingFault) => {}
            Ok(CarrierTeardownOutcome::ValueDropPanicked(panic)) => {
                if let Some(runtime) = runtime {
                    let restart = catch_unwind(AssertUnwindSafe(|| {
                        runtime.request_restart(
                            crate::restart::RuntimeRestartReason::CarrierValueDropPanicked {
                                owner: origin.owner(),
                            },
                        );
                    }));
                    if let Err(restart_panic) = restart {
                        let _ = dispose_panic_payload(restart_panic);
                    }
                }
                let _ = dispose_panic_payload(panic);
            }
            Ok(CarrierTeardownOutcome::OwnerReapPanicked(panic)) => {
                let _ = dispose_panic_payload(panic);
            }
            Err(panic) => {
                if let Some(runtime) = runtime {
                    let accounting = catch_unwind(AssertUnwindSafe(|| {
                        runtime.record_carrier_accounting_fault(origin.owner());
                    }));
                    if let Err(accounting_panic) = accounting {
                        let _ = dispose_panic_payload(accounting_panic);
                    }
                }
                let _ = dispose_panic_payload(panic);
            }
        }
    }
}

/// A lexical frame-code scope that fails closed when its protected operation unwinds.
///
/// Unlike `FrameCodeCarrier<T>`, this scope does not claim to own a particular value. Its caller
/// must keep it outside one `catch_unwind` boundary that consumes every protected input and destroys
/// every temporary before returning. Normal completion unregisters the carrier; a panic discards
/// unregister authority, poisons the owner, and leaves the named blocker until runtime teardown.
#[doc(hidden)]
#[must_use = "a frame code scope must cover the complete protected execution interval"]
pub struct FrameCodeScope {
    lease: Option<CodeLease>,
    owner_reap_deferral: Option<OwnedOwnerReapDeferralGuard>,
    cleanup_transfer_state: Rc<Cell<FrameCodeScopeCleanupTransferState>>,
    _first_fault: UnwindFirstFaultReservation,
    panic_reason: RuntimeRestartReason,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FrameCodeScopeCleanupTransferState {
    Owned,
    Transferred,
    Released,
    Failed,
}

/// Completion token paired with a transferred frame-scope cleanup deferral.
///
/// The token is intentionally non-cloneable. Forgetting it leaves the shared state in
/// `Transferred`, so the originating frame scope can only fail closed rather than report false
/// epoch zero.
pub(crate) struct FrameCodeScopeCleanupTransfer {
    state: Rc<Cell<FrameCodeScopeCleanupTransferState>>,
}

/// Cloneable fault signal paired with one transferred frame cleanup lifetime.
///
/// The sibling cleanup reporter retains this signal without owning unregister authority. A cleanup
/// failure therefore reaches the originating frame scope even after the transfer token itself has
/// been released, while a clean transfer can still return the frame carrier to zero.
#[derive(Clone)]
pub(crate) struct FrameCodeScopeCleanupFaultReporter {
    state: Rc<Cell<FrameCodeScopeCleanupTransferState>>,
}

impl FrameCodeScopeCleanupTransfer {
    pub(crate) fn fault_reporter(&self) -> FrameCodeScopeCleanupFaultReporter {
        FrameCodeScopeCleanupFaultReporter {
            state: Rc::clone(&self.state),
        }
    }
}

impl FrameCodeScopeCleanupFaultReporter {
    pub(crate) fn mark_failed(&self) {
        self.state.set(FrameCodeScopeCleanupTransferState::Failed);
    }
}

impl Drop for FrameCodeScopeCleanupTransfer {
    fn drop(&mut self) {
        if self.state.get() == FrameCodeScopeCleanupTransferState::Transferred {
            self.state.set(FrameCodeScopeCleanupTransferState::Released);
        }
    }
}

impl FrameCodeScope {
    pub(crate) fn new(
        lease: CodeLease,
        owner_reap_deferral: OwnedOwnerReapDeferralGuard,
        first_fault: UnwindFirstFaultReservation,
        panic_reason: RuntimeRestartReason,
    ) -> Self {
        Self {
            lease: Some(lease),
            owner_reap_deferral: Some(owner_reap_deferral),
            cleanup_transfer_state: Rc::new(Cell::new(FrameCodeScopeCleanupTransferState::Owned)),
            _first_fault: first_fault,
            panic_reason,
        }
    }

    pub(crate) fn transfer_owner_reap_deferral_to(
        &mut self,
        runtime: &RuntimeInner,
    ) -> Option<(OwnedOwnerReapDeferralGuard, FrameCodeScopeCleanupTransfer)> {
        if self.cleanup_transfer_state.get() != FrameCodeScopeCleanupTransferState::Owned
            || self.owner_reap_deferral.is_none()
            || !self
                .lease
                .as_ref()
                .is_some_and(|lease| lease.belongs_to(runtime))
        {
            return None;
        }

        self.cleanup_transfer_state
            .set(FrameCodeScopeCleanupTransferState::Transferred);
        let deferral = self
            .owner_reap_deferral
            .take()
            .expect("a validated frame code scope owns one owner-reap deferral");
        let transfer = FrameCodeScopeCleanupTransfer {
            state: Rc::clone(&self.cleanup_transfer_state),
        };
        Some((deferral, transfer))
    }

    /// Releases the scope after every protected value and temporary has been destroyed.
    #[doc(hidden)]
    pub fn finish(mut self) -> Result<(), RuntimeEntryError> {
        self.finish_inner()
    }

    fn finish_inner(&mut self) -> Result<(), RuntimeEntryError> {
        let runtime = self
            .lease
            .as_ref()
            .expect("a live frame code scope owns one lease")
            .runtime();
        if matches!(
            self.cleanup_transfer_state.get(),
            FrameCodeScopeCleanupTransferState::Transferred
                | FrameCodeScopeCleanupTransferState::Failed
        ) {
            let lease = self
                .lease
                .take()
                .expect("a live frame code scope owns one lease");
            lease.retain_for_restart(self.panic_reason.clone());
            return Err(runtime
                .as_ref()
                .and_then(|runtime| runtime.require_user_dispatch_open().err())
                .unwrap_or_else(|| RuntimeEntryError::RestartPending {
                    reason: self.panic_reason.clone(),
                }));
        }
        if let Some(runtime) = runtime.as_ref()
            && let Err(error) = runtime.require_user_dispatch_open()
        {
            let lease = self
                .lease
                .take()
                .expect("a live frame code scope owns one lease");
            let outcome = lease.finish_frame_value_without_reap(());
            if let Some(deferral) = self.owner_reap_deferral.take() {
                deferral.release_without_flush();
            }
            return match outcome {
                FrameCarrierFinish::Dropped => Ok(()),
                FrameCarrierFinish::DropPanicked | FrameCarrierFinish::AccountingFault => {
                    Err(error)
                }
            };
        }
        if let Some(deferral) = self.owner_reap_deferral.as_ref()
            && !deferral.flush()
        {
            let lease = self
                .lease
                .take()
                .expect("a live frame code scope owns one lease");
            lease.retain_for_restart(self.panic_reason.clone());
            self.owner_reap_deferral
                .take()
                .expect("a live frame code scope retains its owner-reap deferral")
                .release_without_flush();
            let error = runtime
                .as_ref()
                .and_then(|runtime| runtime.require_user_dispatch_open().err())
                .unwrap_or_else(|| RuntimeEntryError::RestartPending {
                    reason: self.panic_reason.clone(),
                });
            return Err(error);
        }
        let lease = self
            .lease
            .take()
            .expect("a live frame code scope owns one lease");
        let outcome = lease.finish_frame_value(());
        if let Some(deferral) = self.owner_reap_deferral.take() {
            deferral.release_without_flush();
        }
        match outcome {
            FrameCarrierFinish::Dropped => Ok(()),
            FrameCarrierFinish::DropPanicked | FrameCarrierFinish::AccountingFault => {
                if let Some(runtime) = runtime {
                    runtime.require_user_dispatch_open()?;
                    runtime.request_restart(self.panic_reason.clone());
                    return match runtime.require_user_dispatch_open() {
                        Err(error) => Err(error),
                        Ok(()) => Err(RuntimeEntryError::RestartPending {
                            reason: self.panic_reason.clone(),
                        }),
                    };
                }
                Err(RuntimeEntryError::RestartPending {
                    reason: RuntimeRestartReason::UiRuntimeAbandoned,
                })
            }
        }
    }

    /// Preserves the carrier after a caught panic and records the configured recovery reason.
    #[doc(hidden)]
    pub fn fail_closed(mut self) {
        self.fail_closed_inner();
    }

    fn fail_closed_inner(&mut self) {
        let lease = self
            .lease
            .take()
            .expect("a live frame code scope owns one lease");
        lease.retain_for_restart(self.panic_reason.clone());
        if let Some(deferral) = self.owner_reap_deferral.take() {
            deferral.release_without_flush();
        }
    }
}

impl Drop for FrameCodeScope {
    fn drop(&mut self) {
        if self.lease.is_none() {
            return;
        }
        if std::thread::panicking() {
            self.fail_closed_inner();
        } else {
            let _ = self.finish_inner();
        }
    }
}

/// A frame-local value paired atomically with the runtime carrier that accounts for it.
///
/// The carrier deliberately keeps only the lease's weak runtime identity. Strongly retaining the
/// complete runtime would let a `'static` carrier stored in that runtime form a reference cycle
/// and move full runtime shutdown into an arbitrary carrier drop.
#[doc(hidden)]
#[must_use = "dropping a frame code carrier destroys its value under runtime accounting"]
pub struct FrameCodeCarrier<T> {
    lease: Option<CodeLease>,
    value: Option<T>,
}

impl<T> FrameCodeCarrier<T> {
    pub(crate) fn new(lease: CodeLease, value: T) -> Self {
        Self {
            lease: Some(lease),
            value: Some(value),
        }
    }

    /// Borrows the value while its frame carrier remains registered.
    #[doc(hidden)]
    pub fn value(&self) -> &T {
        self.value
            .as_ref()
            .expect("a live frame code carrier owns one value")
    }

    /// Destroys the value through the runtime that registered its carrier.
    ///
    /// The value and completion authority cannot be separated, so sibling UI code cannot finish a
    /// carrier with an unrelated payload or unregister it through another runtime.
    pub(crate) fn finish(mut self) -> FrameCarrierFinish {
        self.finish_inner()
    }

    pub(crate) fn finish_without_reap(mut self) -> FrameCarrierFinish {
        let lease = self
            .lease
            .take()
            .expect("a live frame code carrier owns one lease");
        let value = self
            .value
            .take()
            .expect("a live frame code carrier owns one value");
        lease.finish_frame_value_without_reap(value)
    }

    fn finish_inner(&mut self) -> FrameCarrierFinish {
        let lease = self
            .lease
            .take()
            .expect("a live frame code carrier owns one lease");
        let value = self
            .value
            .take()
            .expect("a live frame code carrier owns one value");
        lease.finish_frame_value(value)
    }

    #[cfg(test)]
    pub(crate) fn carrier_for_test(&self) -> CarrierId {
        self.lease
            .as_ref()
            .expect("a live frame code carrier owns one lease")
            .carrier
            .expect("a live code lease owns one registered carrier")
    }
}

impl<T> Drop for FrameCodeCarrier<T> {
    fn drop(&mut self) {
        if self.lease.is_some() || self.value.is_some() {
            let _ = self.finish_inner();
        }
    }
}

impl Drop for CodeLease {
    fn drop(&mut self) {
        let Some(carrier) = self.carrier.take() else {
            return;
        };
        let was_panicking = std::thread::panicking();
        let unregister = catch_unwind(AssertUnwindSafe(|| {
            self.ledger.borrow_mut().unregister(carrier)
        }));
        match unregister {
            Ok(Ok(())) => {
                if !was_panicking && let Some(runtime) = self.runtime.upgrade() {
                    runtime.reap_pending_owner_closures();
                }
            }
            Ok(Err(_)) => {
                if let Some(runtime) = self.runtime.upgrade()
                    && let Err(panic) = catch_unwind(AssertUnwindSafe(|| {
                        runtime.record_carrier_accounting_fault(self.origin.owner())
                    }))
                {
                    let _ = dispose_panic_payload(panic);
                }
            }
            Err(panic) => {
                if let Some(runtime) = self.runtime.upgrade()
                    && let Err(accounting_panic) = catch_unwind(AssertUnwindSafe(|| {
                        runtime.record_carrier_accounting_fault(self.origin.owner())
                    }))
                {
                    let _ = dispose_panic_payload(accounting_panic);
                }
                let _ = dispose_panic_payload(panic);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::Application;
    use crate::owner::{OwnerArena, RuntimeId};
    use std::cell::Cell;

    struct DropProbe(Rc<Cell<usize>>);

    impl Drop for DropProbe {
        fn drop(&mut self) {
            self.0.set(self.0.get() + 1);
        }
    }

    struct PanickingDropProbe(Rc<Cell<usize>>);

    impl Drop for PanickingDropProbe {
        fn drop(&mut self) {
            self.0.set(self.0.get() + 1);
            panic!("intentional transferable carrier value drop panic");
        }
    }

    #[test]
    fn unregister_is_checked_and_never_underflows() {
        let epoch = CodeEpoch::initial();
        let owners = OwnerArena::new(RuntimeId::allocate(), epoch);
        let origin = owners.origin(owners.root()).unwrap();
        let mut ledger = CarrierLedger::default();
        let carrier = ledger.register(origin, CodeCarrierKind::FrameLocal, "test");

        assert!(ledger.unregister(carrier).is_ok());
        assert!(ledger.unregister(carrier).is_err());
        assert_eq!(ledger.count(origin, CodeCarrierKind::FrameLocal), 0);
        let error = EpochCensusError::from_ledger(epoch, &ledger).unwrap();
        assert!(error.blockers().is_empty());
        assert!(error.poison_reason().is_some());
    }

    #[test]
    fn transferable_carrier_uses_its_original_ledger_after_runtime_shutdown() {
        let drops = Rc::new(Cell::new(0));
        let (carrier, ledger, origin) = {
            let app = Application::new();
            let origin = app.origin();
            let carrier = TransferableCodeCarrier::new(
                app.runtime().register_static_code(
                    origin,
                    CodeCarrierKind::FrameLocal,
                    "terminal transferable carrier",
                ),
                DropProbe(Rc::clone(&drops)),
            );
            let ledger = carrier.ledger_for_test();
            (carrier, ledger, origin)
        };

        assert!(carrier.runtime().is_none());
        assert_eq!(
            ledger.borrow().count(origin, CodeCarrierKind::FrameLocal),
            1
        );
        drop(carrier);

        assert_eq!(drops.get(), 1);
        assert_eq!(
            ledger.borrow().count(origin, CodeCarrierKind::FrameLocal),
            0
        );
    }

    #[test]
    fn transferable_carrier_keeps_terminal_blocker_when_value_drop_panics() {
        let drops = Rc::new(Cell::new(0));
        let (carrier, ledger, origin) = {
            let app = Application::new();
            let origin = app.origin();
            let carrier = TransferableCodeCarrier::new(
                app.runtime().register_static_code(
                    origin,
                    CodeCarrierKind::FrameLocal,
                    "terminal panicking transferable carrier",
                ),
                PanickingDropProbe(Rc::clone(&drops)),
            );
            let ledger = carrier.ledger_for_test();
            (carrier, ledger, origin)
        };

        let cleanup = catch_unwind(AssertUnwindSafe(|| drop(carrier)));

        assert!(cleanup.is_ok());
        assert_eq!(drops.get(), 1);
        assert_eq!(
            ledger.borrow().count(origin, CodeCarrierKind::FrameLocal),
            1,
            "a failed terminal destructor must not authenticate carrier release"
        );
    }

    #[test]
    fn transferable_carrier_can_return_value_without_drop_or_owner_reap() {
        let drops = Rc::new(Cell::new(0));
        let app = Application::new();
        let origin = app.origin();
        let carrier = TransferableCodeCarrier::new(
            app.runtime().register_static_code(
                origin,
                CodeCarrierKind::TypedState,
                "reversible transferable carrier",
            ),
            DropProbe(Rc::clone(&drops)),
        );
        let ledger = carrier.ledger_for_test();

        let value = match carrier.release_value_without_reap() {
            TransferableCodeCarrierRelease::Released(value) => value,
            TransferableCodeCarrierRelease::AccountingFault(_) => {
                panic!("a live carrier must release cleanly")
            }
        };

        assert_eq!(drops.get(), 0);
        assert_eq!(
            ledger.borrow().count(origin, CodeCarrierKind::TypedState),
            0
        );
        drop(value);
        assert_eq!(drops.get(), 1);
    }

    #[test]
    fn transferable_value_return_preserves_value_when_accounting_is_stale() {
        let drops = Rc::new(Cell::new(0));
        let app = Application::new();
        let origin = app.origin();
        let carrier = TransferableCodeCarrier::new(
            app.runtime().register_static_code(
                origin,
                CodeCarrierKind::TypedState,
                "stale reversible transferable carrier",
            ),
            DropProbe(Rc::clone(&drops)),
        );
        app.runtime()
            .unregister_carrier(carrier.carrier_id())
            .unwrap();

        let value = match carrier.release_value_without_reap() {
            TransferableCodeCarrierRelease::Released(_) => {
                panic!("a stale carrier cannot authenticate clean release")
            }
            TransferableCodeCarrierRelease::AccountingFault(value) => value,
        };

        assert_eq!(drops.get(), 0);
        assert_eq!(
            app.restart_reason(),
            Some(crate::restart::RuntimeRestartReason::AsyncWorkAccounting {
                owner: origin.owner(),
            })
        );
        drop(value);
        assert_eq!(drops.get(), 1);
    }
}
