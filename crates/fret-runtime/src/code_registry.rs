use std::collections::{BTreeSet, HashMap};

use slotmap::SlotMap;

use crate::census::CarrierId;
use crate::owner::{CodeOrigin, OwnerId};

slotmap::new_key_type! {
    pub(crate) struct CodeSlotId;
}

pub(crate) struct CodeEntry<T, M> {
    pub(crate) value: T,
    pub(crate) origin: CodeOrigin,
    pub(crate) metadata: M,
    pub(crate) carrier: CarrierId,
}

struct StoredCodeEntry<T, M> {
    value: Option<T>,
    origin: CodeOrigin,
    metadata: M,
    carrier: CarrierId,
}

#[derive(Debug)]
pub(crate) enum TakeCodeError {
    Stale,
    Busy,
}

#[derive(Debug)]
pub(crate) enum RestoreCodeError<T> {
    Stale(T),
    Busy(T),
}

impl<T> RestoreCodeError<T> {
    pub(crate) fn into_value(self) -> T {
        match self {
            Self::Stale(value) | Self::Busy(value) => value,
        }
    }
}

pub(crate) struct CodeRegistry<T, M> {
    entries: SlotMap<CodeSlotId, StoredCodeEntry<T, M>>,
    owner_slots: HashMap<OwnerId, BTreeSet<CodeSlotId>>,
}

impl<T, M> Default for CodeRegistry<T, M> {
    fn default() -> Self {
        Self {
            entries: SlotMap::with_key(),
            owner_slots: HashMap::new(),
        }
    }
}

impl<T, M> CodeRegistry<T, M>
where
    M: Copy,
{
    pub(crate) fn entry_count(&self) -> usize {
        self.entries.len()
    }

    #[cfg(test)]
    pub(crate) fn entry_count_for_test(&self) -> usize {
        self.entry_count()
    }

    pub(crate) fn insert(
        &mut self,
        value: T,
        origin: CodeOrigin,
        metadata: M,
        carrier: CarrierId,
    ) -> CodeSlotId {
        let slot = self.entries.insert(StoredCodeEntry {
            value: Some(value),
            origin,
            metadata,
            carrier,
        });
        self.owner_slots
            .entry(origin.owner())
            .or_default()
            .insert(slot);
        slot
    }

    pub(crate) fn take(&mut self, slot: CodeSlotId) -> Result<CodeEntry<T, M>, TakeCodeError> {
        let entry = self.entries.get_mut(slot).ok_or(TakeCodeError::Stale)?;
        let value = entry.value.take().ok_or(TakeCodeError::Busy)?;
        Ok(CodeEntry {
            value,
            origin: entry.origin,
            metadata: entry.metadata,
            carrier: entry.carrier,
        })
    }

    pub(crate) fn resolve(&self, slot: CodeSlotId) -> Result<(CodeOrigin, M), TakeCodeError> {
        let entry = self.entries.get(slot).ok_or(TakeCodeError::Stale)?;
        if entry.value.is_none() {
            return Err(TakeCodeError::Busy);
        }
        Ok((entry.origin, entry.metadata))
    }

    pub(crate) fn restore(
        &mut self,
        slot: CodeSlotId,
        value: T,
    ) -> Result<(), RestoreCodeError<T>> {
        let Some(entry) = self.entries.get_mut(slot) else {
            return Err(RestoreCodeError::Stale(value));
        };
        if entry.value.is_some() {
            return Err(RestoreCodeError::Busy(value));
        }
        entry.value = Some(value);
        Ok(())
    }

    pub(crate) fn remove(&mut self, slot: CodeSlotId) -> Result<CodeEntry<T, M>, TakeCodeError> {
        let entry = self.take(slot)?;
        let removed = self.entries.remove(slot);
        debug_assert!(removed.is_some(), "taken code entry must remain registered");
        self.remove_owner_slot(entry.origin.owner(), slot);
        Ok(entry)
    }

    pub(crate) fn remove_owners(
        &mut self,
        owners: &[OwnerId],
    ) -> Result<Vec<CodeEntry<T, M>>, TakeCodeError> {
        let total = self.can_remove_owners(owners)?;
        let mut removed = Vec::with_capacity(total);
        for owner in owners {
            let slots = self.owner_slots.remove(owner).unwrap_or_default();
            for slot in slots {
                let entry = self.entries.remove(slot).ok_or(TakeCodeError::Stale)?;
                removed.push(CodeEntry {
                    value: entry.value.ok_or(TakeCodeError::Busy)?,
                    origin: entry.origin,
                    metadata: entry.metadata,
                    carrier: entry.carrier,
                });
            }
        }
        Ok(removed)
    }

    pub(crate) fn can_remove_owners(&self, owners: &[OwnerId]) -> Result<usize, TakeCodeError> {
        let mut total = 0;
        for owner in owners {
            let Some(slots) = self.owner_slots.get(owner) else {
                continue;
            };
            total += slots.len();
            for slot in slots {
                let entry = self.entries.get(*slot).ok_or(TakeCodeError::Stale)?;
                if entry.value.is_none() {
                    return Err(TakeCodeError::Busy);
                }
            }
        }
        Ok(total)
    }

    pub(crate) fn carrier_ids_for_owners(
        &self,
        owners: &[OwnerId],
    ) -> Result<Vec<CarrierId>, TakeCodeError> {
        let mut carriers = Vec::new();
        for owner in owners {
            let Some(slots) = self.owner_slots.get(owner) else {
                continue;
            };
            for slot in slots {
                let entry = self.entries.get(*slot).ok_or(TakeCodeError::Stale)?;
                if entry.value.is_none() {
                    return Err(TakeCodeError::Busy);
                }
                carriers.push(entry.carrier);
            }
        }
        Ok(carriers)
    }

    pub(crate) fn remove_all(&mut self) -> Result<Vec<CodeEntry<T, M>>, TakeCodeError> {
        let owners: Vec<_> = self.owner_slots.keys().copied().collect();
        self.remove_owners(&owners)
    }

    fn remove_owner_slot(&mut self, owner: OwnerId, slot: CodeSlotId) {
        let remove_owner = if let Some(slots) = self.owner_slots.get_mut(&owner) {
            slots.remove(&slot);
            slots.is_empty()
        } else {
            false
        };
        if remove_owner {
            self.owner_slots.remove(&owner);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::census::{CarrierLedger, CodeCarrierKind};
    use crate::code_epoch::CodeEpoch;
    use crate::owner::{OwnerArena, RuntimeId};

    #[test]
    fn removing_busy_code_preserves_the_slot_for_restore() {
        let epoch = CodeEpoch::initial();
        let owners = OwnerArena::new(RuntimeId::allocate(), epoch);
        let origin = owners.origin(owners.root()).unwrap();
        let mut ledger = CarrierLedger::default();
        let carrier = ledger.register(origin, CodeCarrierKind::CodeRegistry, "test registry");
        let mut registry = CodeRegistry::default();
        let slot = registry.insert(1_u32, origin, (), carrier);

        let entry = registry.take(slot).unwrap();
        assert!(matches!(registry.remove(slot), Err(TakeCodeError::Busy)));
        registry.restore(slot, entry.value).unwrap();
        assert_eq!(registry.remove(slot).unwrap().value, 1);
    }
}
