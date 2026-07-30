use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::{Rc, Weak};
use std::sync::Arc;

use slotmap::SlotMap;

use crate::application::RuntimeInner;
use crate::code_epoch::CodeEpoch;
use crate::owner::{CodeOrigin, OwnerId};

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

struct CarrierRecord {
    origin: CodeOrigin,
    kind: CodeCarrierKind,
    label: &'static str,
}

#[derive(Default)]
pub(crate) struct CarrierLedger {
    carriers: SlotMap<CarrierId, CarrierRecord>,
    owner_counts: HashMap<OwnerId, usize>,
    poison: Option<CarrierLedgerFault>,
}

impl CarrierLedger {
    pub(crate) fn register_static(
        &mut self,
        origin: CodeOrigin,
        kind: CodeCarrierKind,
        label: &'static str,
    ) -> CarrierId {
        self.insert(CarrierRecord {
            origin,
            kind,
            label,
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
        record.label = label;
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

    fn count(&self, origin: CodeOrigin, kind: CodeCarrierKind) -> usize {
        self.carriers
            .values()
            .filter(|record| record.origin == origin && record.kind == kind)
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
            label: Arc::from(record.label),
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

    pub fn epoch(&self) -> CodeEpoch {
        match self {
            Self::NotEmpty { epoch, .. }
            | Self::LedgerPoisoned { epoch, .. }
            | Self::UiEpochBlockersLive { epoch, .. } => *epoch,
        }
    }

    pub fn blockers(&self) -> &[CensusBlocker] {
        match self {
            Self::NotEmpty { blockers, .. } => blockers,
            Self::LedgerPoisoned { .. } | Self::UiEpochBlockersLive { .. } => &[],
        }
    }

    pub fn poison_reason(&self) -> Option<&str> {
        match self {
            Self::NotEmpty { .. } | Self::UiEpochBlockersLive { .. } => None,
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

    pub(crate) fn into_registered_carrier(mut self) -> (CodeOrigin, CarrierId) {
        let carrier = self
            .carrier
            .take()
            .expect("a live code lease owns one registered carrier");
        (self.origin, carrier)
    }
}

impl Drop for CodeLease {
    fn drop(&mut self) {
        let Some(carrier) = self.carrier.take() else {
            return;
        };
        let unregistered = self.ledger.borrow_mut().unregister(carrier).is_ok();
        if unregistered && let Some(runtime) = self.runtime.upgrade() {
            runtime.reap_pending_owner_closures();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::owner::{OwnerArena, RuntimeId};

    #[test]
    fn unregister_is_checked_and_never_underflows() {
        let epoch = CodeEpoch::initial();
        let owners = OwnerArena::new(RuntimeId::allocate(), epoch);
        let origin = owners.origin(owners.root()).unwrap();
        let mut ledger = CarrierLedger::default();
        let carrier = ledger.register_static(origin, CodeCarrierKind::FrameLocal, "test");

        assert!(ledger.unregister(carrier).is_ok());
        assert!(ledger.unregister(carrier).is_err());
        assert_eq!(ledger.count(origin, CodeCarrierKind::FrameLocal), 0);
        let error = EpochCensusError::from_ledger(epoch, &ledger).unwrap();
        assert!(error.blockers().is_empty());
        assert!(error.poison_reason().is_some());
    }
}
