use std::cell::Cell;
use std::collections::HashSet;
use std::num::NonZeroU64;
use std::thread::ThreadId;

use slotmap::SlotMap;

use crate::code_epoch::CodeEpoch;

slotmap::new_key_type! {
    struct OwnerSlot;
}

thread_local! {
    static NEXT_RUNTIME_SERIAL: Cell<u64> = const { Cell::new(1) };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct RuntimeId {
    thread: ThreadId,
    serial: NonZeroU64,
}

impl RuntimeId {
    pub(crate) fn allocate() -> Self {
        let serial = NEXT_RUNTIME_SERIAL.with(|next| {
            let current = next.get();
            let following = current
                .checked_add(1)
                .expect("runtime identity overflow requires process restart");
            next.set(following);
            NonZeroU64::new(current).expect("runtime identity serial starts at one")
        });
        Self {
            thread: std::thread::current().id(),
            serial,
        }
    }
}

/// Generational identity for a runtime-owned lifetime domain.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct OwnerId {
    runtime: RuntimeId,
    slot: OwnerSlot,
}

impl OwnerId {
    fn new(runtime: RuntimeId, slot: OwnerSlot) -> Self {
        Self { runtime, slot }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CodeOrigin {
    owner: OwnerId,
    epoch: CodeEpoch,
}

impl CodeOrigin {
    pub(crate) const fn new(owner: OwnerId, epoch: CodeEpoch) -> Self {
        Self { owner, epoch }
    }

    pub const fn owner(self) -> OwnerId {
        self.owner
    }

    pub const fn epoch(self) -> CodeEpoch {
        self.epoch
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum OwnerKind {
    Runtime,
    Entity,
    ViewPlacement,
    Extension,
    ResourceScope,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum OwnerState {
    Open,
    Closing,
    Poisoned,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum OwnerError {
    #[error("owner {owner:?} is stale")]
    Stale { owner: OwnerId },
    #[error("owner {owner:?} is closing")]
    Closing { owner: OwnerId },
    #[error("owner {owner:?} is poisoned")]
    Poisoned { owner: OwnerId },
    #[error("owner {owner:?} belongs to code epoch {expected:?}, not requested epoch {actual:?}")]
    EpochMismatch {
        owner: OwnerId,
        expected: CodeEpoch,
        actual: CodeEpoch,
    },
    #[error("owner {owner:?} is not closing")]
    NotClosing { owner: OwnerId },
    #[error("owner {owner:?} still has live children")]
    HasChildren { owner: OwnerId },
    #[error("the runtime root owner cannot be removed")]
    RootOwner,
    #[error("owner {owner:?} still has active code carriers")]
    ActiveCarriers { owner: OwnerId },
    #[error("owner {owner:?} has code that is already executing")]
    BusyCode { owner: OwnerId },
    #[error("owner {owner:?} is waiting for asynchronous work to acknowledge quiescence")]
    QuiescencePending { owner: OwnerId },
    #[error("owner {owner:?} exceeded its asynchronous quiescence deadline")]
    QuiescenceTimedOut { owner: OwnerId },
    #[error("Extension owner {owner:?} requires a contribution-scoped activation capability")]
    ExtensionCapabilityRequired { owner: OwnerId },
    #[error("Extension owner {owner:?} is waiting for required activation disposition")]
    ExtensionActivationPending { owner: OwnerId },
    #[error("owner {owner:?} of kind {kind:?} cannot survive a structural code-epoch rebuild")]
    EpochRebaseUnsupported { owner: OwnerId, kind: OwnerKind },
}

struct OwnerRecord {
    kind: OwnerKind,
    state: OwnerState,
    epoch: CodeEpoch,
    parent: Option<OwnerSlot>,
    first_child: Option<OwnerSlot>,
    last_child: Option<OwnerSlot>,
    previous_sibling: Option<OwnerSlot>,
    next_sibling: Option<OwnerSlot>,
}

pub(crate) struct OwnerArena {
    runtime: RuntimeId,
    owners: SlotMap<OwnerSlot, OwnerRecord>,
    root: OwnerId,
}

impl OwnerArena {
    pub(crate) fn new(runtime: RuntimeId, epoch: CodeEpoch) -> Self {
        let mut owners = SlotMap::with_key();
        let root = OwnerId::new(
            runtime,
            owners.insert(OwnerRecord {
                kind: OwnerKind::Runtime,
                state: OwnerState::Open,
                epoch,
                parent: None,
                first_child: None,
                last_child: None,
                previous_sibling: None,
                next_sibling: None,
            }),
        );
        Self {
            runtime,
            owners,
            root,
        }
    }

    pub(crate) fn root(&self) -> OwnerId {
        self.root
    }

    pub(crate) fn count_kind(&self, kind: OwnerKind) -> usize {
        self.owners
            .values()
            .filter(|record| record.kind == kind)
            .count()
    }

    pub(crate) fn create(
        &mut self,
        kind: OwnerKind,
        parent: Option<OwnerId>,
        epoch: CodeEpoch,
    ) -> Result<OwnerId, OwnerError> {
        let parent = parent.unwrap_or(self.root);
        self.validate_user_origin(CodeOrigin::new(parent, epoch), epoch)?;
        let previous_sibling = self
            .owners
            .get(parent.slot)
            .expect("validated parent must remain live")
            .last_child;

        let slot = self.owners.insert(OwnerRecord {
            kind,
            state: OwnerState::Open,
            epoch,
            parent: Some(parent.slot),
            first_child: None,
            last_child: None,
            previous_sibling,
            next_sibling: None,
        });
        if let Some(previous_sibling) = previous_sibling {
            self.owners
                .get_mut(previous_sibling)
                .expect("the previous sibling must remain live")
                .next_sibling = Some(slot);
        }
        let parent_record = self
            .owners
            .get_mut(parent.slot)
            .expect("validated parent must remain live");
        parent_record.first_child.get_or_insert(slot);
        parent_record.last_child = Some(slot);
        let owner = OwnerId::new(self.runtime, slot);
        Ok(owner)
    }

    pub(crate) fn kind(&self, owner: OwnerId) -> Result<OwnerKind, OwnerError> {
        self.record(owner).map(|record| record.kind)
    }

    pub(crate) fn state(&self, owner: OwnerId) -> Result<OwnerState, OwnerError> {
        self.record(owner).map(|record| record.state)
    }

    pub(crate) fn origin(&self, owner: OwnerId) -> Result<CodeOrigin, OwnerError> {
        self.record(owner)
            .map(|record| CodeOrigin::new(owner, record.epoch))
    }

    pub(crate) fn parent(&self, owner: OwnerId) -> Result<Option<OwnerId>, OwnerError> {
        self.record(owner).map(|record| {
            record
                .parent
                .map(|parent| OwnerId::new(self.runtime, parent))
        })
    }

    pub(crate) fn nearest_extension_ancestor(
        &self,
        owner: OwnerId,
    ) -> Result<Option<OwnerId>, OwnerError> {
        let mut candidate = Some(self.record(owner).map(|_| owner.slot)?);
        while let Some(slot) = candidate {
            let record = self
                .owners
                .get(slot)
                .expect("a linked owner ancestor must remain live");
            if record.kind == OwnerKind::Extension {
                return Ok(Some(OwnerId::new(self.runtime, slot)));
            }
            candidate = record.parent;
        }
        Ok(None)
    }

    pub(crate) fn lifetime_domain(&self, owner: OwnerId) -> Result<OwnerId, OwnerError> {
        Ok(self.nearest_extension_ancestor(owner)?.unwrap_or(self.root))
    }

    pub(crate) fn most_restrictive_comparable_lifetime_domain(
        &self,
        first: OwnerId,
        second: OwnerId,
    ) -> Result<Option<OwnerId>, OwnerError> {
        let first = self.lifetime_domain(first)?;
        let second = self.lifetime_domain(second)?;
        if self.is_ancestor_or_self(first, second)? {
            Ok(Some(second))
        } else if self.is_ancestor_or_self(second, first)? {
            Ok(Some(first))
        } else {
            Ok(None)
        }
    }

    pub(crate) fn begin_close_subtree(
        &mut self,
        owner: OwnerId,
    ) -> Result<Vec<OwnerId>, OwnerError> {
        if owner == self.root {
            return Err(OwnerError::RootOwner);
        }
        let origin = self.origin(owner)?;
        self.validate_user_origin(origin, origin.epoch())?;
        let order = self.subtree_postorder(owner)?;
        for candidate in &order {
            match self.record(*candidate)?.state {
                OwnerState::Open | OwnerState::Closing => {}
                OwnerState::Poisoned => return Err(OwnerError::Poisoned { owner: *candidate }),
            }
        }
        for candidate in &order {
            if self.record(*candidate)?.state == OwnerState::Open {
                self.record_mut(*candidate)?.state = OwnerState::Closing;
            }
        }
        Ok(order)
    }

    /// Begins cleanup-only close for a preflighted subtree while an ancestor is poisoned.
    ///
    /// Runtime recovery may still need to retire an independently owned Window subtree after the
    /// root owner has retained a fail-closed blocker. This transition validates every owner inside
    /// the target subtree but deliberately does not re-admit the poisoned ancestor for user work.
    pub(crate) fn begin_recovery_close_subtree(
        &mut self,
        owner: OwnerId,
    ) -> Result<Vec<OwnerId>, OwnerError> {
        if owner == self.root {
            return Err(OwnerError::RootOwner);
        }
        let order = self.subtree_postorder(owner)?;
        for candidate in &order {
            match self.record(*candidate)?.state {
                OwnerState::Open | OwnerState::Closing => {}
                OwnerState::Poisoned => return Err(OwnerError::Poisoned { owner: *candidate }),
            }
        }
        for candidate in &order {
            if self.record(*candidate)?.state == OwnerState::Open {
                self.record_mut(*candidate)?.state = OwnerState::Closing;
            }
        }
        Ok(order)
    }

    /// Converts one fail-closed subtree into cleanup-only `Closing` state during permanent exit.
    ///
    /// This transition never re-admits user code. It exists only after the runtime has installed
    /// its non-relaunching final-exit latch, when retaining a poisoned owner forever would prevent
    /// exact Task, Subscription, Entity, Resource, and carrier teardown.
    pub(crate) fn begin_final_exit_close_subtree(
        &mut self,
        owner: OwnerId,
    ) -> Result<Vec<OwnerId>, OwnerError> {
        if owner == self.root {
            return Err(OwnerError::RootOwner);
        }
        let order = self.subtree_postorder(owner)?;
        for candidate in &order {
            self.record_mut(*candidate)?.state = OwnerState::Closing;
        }
        Ok(order)
    }

    pub(crate) fn finish_close_order(&mut self, order: &[OwnerId]) -> Result<(), OwnerError> {
        for candidate in order {
            self.finish_close_one(*candidate)?;
        }
        Ok(())
    }

    pub(crate) fn closing_subtree_postorder(
        &self,
        owner: OwnerId,
    ) -> Result<Vec<OwnerId>, OwnerError> {
        self.closing_subtrees_postorder(&[owner])
    }

    pub(crate) fn closing_subtrees_postorder(
        &self,
        roots: &[OwnerId],
    ) -> Result<Vec<OwnerId>, OwnerError> {
        let order = self.subtrees_postorder(roots)?;
        for candidate in &order {
            let record = self.record(*candidate)?;
            match record.state {
                OwnerState::Open => return Err(OwnerError::NotClosing { owner: *candidate }),
                OwnerState::Poisoned => return Err(OwnerError::Poisoned { owner: *candidate }),
                OwnerState::Closing => {}
            }
        }
        Ok(order)
    }

    pub(crate) fn subtrees_postorder(&self, roots: &[OwnerId]) -> Result<Vec<OwnerId>, OwnerError> {
        let mut seen = HashSet::new();
        let mut order = Vec::new();
        for root in roots {
            for owner in self.subtree_postorder(*root)? {
                if seen.insert(owner) {
                    order.push(owner);
                }
            }
        }
        Ok(order)
    }

    pub(crate) fn subtree_postorder(&self, owner: OwnerId) -> Result<Vec<OwnerId>, OwnerError> {
        self.record(owner)?;
        let mut order = Vec::new();
        let mut stack = vec![(owner.slot, false)];
        while let Some((slot, expanded)) = stack.pop() {
            if expanded {
                order.push(OwnerId::new(self.runtime, slot));
                continue;
            }
            stack.push((slot, true));
            let mut child = self
                .owners
                .get(slot)
                .expect("a traversed owner must remain live")
                .last_child;
            while let Some(child_slot) = child {
                stack.push((child_slot, false));
                child = self
                    .owners
                    .get(child_slot)
                    .expect("a linked child must remain live")
                    .previous_sibling;
            }
        }
        Ok(order)
    }

    pub(crate) fn begin_shutdown(&mut self) -> Vec<OwnerId> {
        let order = self
            .subtree_postorder(self.root)
            .expect("the runtime root must remain live until shutdown");
        for owner in &order {
            let record = self
                .record_mut(*owner)
                .expect("shutdown owner traversal must remain stable");
            if record.state == OwnerState::Open {
                record.state = OwnerState::Closing;
            }
        }
        order
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn validate_kernel_epoch_rebase(
        &self,
        current: CodeEpoch,
    ) -> Result<(), OwnerError> {
        for (slot, record) in &self.owners {
            let owner = OwnerId::new(self.runtime, slot);
            if record.epoch != current {
                return Err(OwnerError::EpochMismatch {
                    owner,
                    expected: record.epoch,
                    actual: current,
                });
            }
            match record.state {
                OwnerState::Open => {}
                OwnerState::Closing => return Err(OwnerError::Closing { owner }),
                OwnerState::Poisoned => return Err(OwnerError::Poisoned { owner }),
            }
            if !matches!(record.kind, OwnerKind::Runtime | OwnerKind::ResourceScope) {
                return Err(OwnerError::EpochRebaseUnsupported {
                    owner,
                    kind: record.kind,
                });
            }
        }
        Ok(())
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn rebase_kernel_epoch(&mut self, current: CodeEpoch, next: CodeEpoch) {
        self.validate_kernel_epoch_rebase(current)
            .expect("a validated kernel owner graph must remain rebaseable");
        for record in self.owners.values_mut() {
            record.epoch = next;
        }
    }

    pub(crate) fn poison(&mut self, owner: OwnerId) {
        if owner.runtime == self.runtime
            && let Some(record) = self.owners.get_mut(owner.slot)
        {
            record.state = OwnerState::Poisoned;
        }
    }

    pub(crate) fn validate_user_origin(
        &self,
        origin: CodeOrigin,
        current_epoch: CodeEpoch,
    ) -> Result<(), OwnerError> {
        let record = self.record(origin.owner())?;
        self.validate_epoch(origin, record)?;
        if origin.epoch() != current_epoch {
            return Err(OwnerError::EpochMismatch {
                owner: origin.owner(),
                expected: current_epoch,
                actual: origin.epoch(),
            });
        }
        let mut candidate = Some(origin.owner().slot);
        while let Some(slot) = candidate {
            let owner = OwnerId::new(self.runtime, slot);
            let record = self
                .owners
                .get(slot)
                .expect("a linked owner ancestor must remain live");
            match record.state {
                OwnerState::Open => candidate = record.parent,
                OwnerState::Closing => return Err(OwnerError::Closing { owner }),
                OwnerState::Poisoned => return Err(OwnerError::Poisoned { owner }),
            }
        }
        Ok(())
    }

    fn validate_epoch(&self, origin: CodeOrigin, record: &OwnerRecord) -> Result<(), OwnerError> {
        if record.epoch == origin.epoch() {
            Ok(())
        } else {
            Err(OwnerError::EpochMismatch {
                owner: origin.owner(),
                expected: record.epoch,
                actual: origin.epoch(),
            })
        }
    }

    fn finish_close_one(&mut self, owner: OwnerId) -> Result<(), OwnerError> {
        let record = self.record(owner)?;
        match record.state {
            OwnerState::Open => return Err(OwnerError::NotClosing { owner }),
            OwnerState::Poisoned => return Err(OwnerError::Poisoned { owner }),
            OwnerState::Closing => {}
        }
        if record.first_child.is_some() {
            return Err(OwnerError::HasChildren { owner });
        }
        let parent = record.parent;
        let previous_sibling = record.previous_sibling;
        let next_sibling = record.next_sibling;
        self.owners.remove(owner.slot);

        if let Some(previous_sibling) = previous_sibling {
            self.owners
                .get_mut(previous_sibling)
                .expect("a linked previous sibling must remain live")
                .next_sibling = next_sibling;
        }
        if let Some(next_sibling) = next_sibling {
            self.owners
                .get_mut(next_sibling)
                .expect("a linked next sibling must remain live")
                .previous_sibling = previous_sibling;
        }
        if let Some(parent) = parent {
            let parent = self
                .owners
                .get_mut(parent)
                .expect("a child owner cannot outlive its parent");
            if parent.first_child == Some(owner.slot) {
                parent.first_child = next_sibling;
            }
            if parent.last_child == Some(owner.slot) {
                parent.last_child = previous_sibling;
            }
        }
        Ok(())
    }

    fn is_ancestor_or_self(
        &self,
        ancestor: OwnerId,
        descendant: OwnerId,
    ) -> Result<bool, OwnerError> {
        self.record(ancestor)?;
        let mut candidate = Some(self.record(descendant).map(|_| descendant.slot)?);
        while let Some(slot) = candidate {
            if slot == ancestor.slot {
                return Ok(true);
            }
            candidate = self
                .owners
                .get(slot)
                .expect("a linked owner ancestor must remain live")
                .parent;
        }
        Ok(false)
    }

    fn record(&self, owner: OwnerId) -> Result<&OwnerRecord, OwnerError> {
        if owner.runtime != self.runtime {
            return Err(OwnerError::Stale { owner });
        }
        self.owners
            .get(owner.slot)
            .ok_or(OwnerError::Stale { owner })
    }

    fn record_mut(&mut self, owner: OwnerId) -> Result<&mut OwnerRecord, OwnerError> {
        if owner.runtime != self.runtime {
            return Err(OwnerError::Stale { owner });
        }
        self.owners
            .get_mut(owner.slot)
            .ok_or(OwnerError::Stale { owner })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ten_thousand_root_siblings_unlink_without_topology_repair_scans() {
        let epoch = CodeEpoch::initial();
        let mut owners = OwnerArena::new(RuntimeId::allocate(), epoch);
        let children: Vec<_> = (0..10_000)
            .map(|_| owners.create(OwnerKind::Extension, None, epoch).unwrap())
            .collect();

        for child in &children {
            owners.begin_close_subtree(*child).unwrap();
            let order = owners.closing_subtree_postorder(*child).unwrap();
            owners.finish_close_order(&order).unwrap();
        }

        for child in children {
            assert!(matches!(owners.state(child), Err(OwnerError::Stale { .. })));
        }
        let root = owners.record(owners.root()).unwrap();
        assert!(root.first_child.is_none());
        assert!(root.last_child.is_none());
    }

    #[test]
    fn parent_close_merges_an_already_closing_child_subtree() {
        let epoch = CodeEpoch::initial();
        let mut owners = OwnerArena::new(RuntimeId::allocate(), epoch);
        let parent = owners.create(OwnerKind::Entity, None, epoch).unwrap();
        let child = owners
            .create(OwnerKind::ViewPlacement, Some(parent), epoch)
            .unwrap();
        let grandchild = owners
            .create(OwnerKind::Extension, Some(child), epoch)
            .unwrap();

        assert_eq!(
            owners.begin_close_subtree(child).unwrap(),
            vec![grandchild, child]
        );
        assert_eq!(
            owners.begin_close_subtree(parent).unwrap(),
            vec![grandchild, child, parent]
        );
        for owner in [grandchild, child, parent] {
            assert_eq!(owners.state(owner).unwrap(), OwnerState::Closing);
        }
    }

    #[test]
    fn recovery_close_can_retire_a_clean_child_below_a_poisoned_root() {
        let epoch = CodeEpoch::initial();
        let mut owners = OwnerArena::new(RuntimeId::allocate(), epoch);
        let child = owners
            .create(OwnerKind::ResourceScope, None, epoch)
            .unwrap();
        let root = owners.root();
        owners.poison(root);

        assert_eq!(
            owners.begin_close_subtree(child),
            Err(OwnerError::Poisoned { owner: root })
        );
        assert_eq!(owners.begin_recovery_close_subtree(child), Ok(vec![child]));
        assert_eq!(owners.state(root), Ok(OwnerState::Poisoned));
        assert_eq!(owners.state(child), Ok(OwnerState::Closing));
    }

    #[test]
    fn nearest_extension_ancestor_preserves_owner_generation() {
        let epoch = CodeEpoch::initial();
        let mut owners = OwnerArena::new(RuntimeId::allocate(), epoch);
        let extension = owners.create(OwnerKind::Extension, None, epoch).unwrap();
        let entity = owners
            .create(OwnerKind::Entity, Some(extension), epoch)
            .unwrap();
        let placement = owners
            .create(OwnerKind::ViewPlacement, Some(entity), epoch)
            .unwrap();
        let app_entity = owners.create(OwnerKind::Entity, None, epoch).unwrap();

        assert_eq!(
            owners.nearest_extension_ancestor(extension),
            Ok(Some(extension))
        );
        assert_eq!(
            owners.nearest_extension_ancestor(placement),
            Ok(Some(extension))
        );
        assert_eq!(owners.nearest_extension_ancestor(app_entity), Ok(None));

        let close_order = owners.begin_close_subtree(extension).unwrap();
        owners.finish_close_order(&close_order).unwrap();
        assert_eq!(
            owners.nearest_extension_ancestor(extension),
            Err(OwnerError::Stale { owner: extension })
        );
    }

    #[test]
    fn lifetime_domain_resolution_prefers_the_deeper_comparable_extension() {
        let epoch = CodeEpoch::initial();
        let mut owners = OwnerArena::new(RuntimeId::allocate(), epoch);
        let outer = owners.create(OwnerKind::Extension, None, epoch).unwrap();
        let inner = owners
            .create(OwnerKind::Extension, Some(outer), epoch)
            .unwrap();
        let outer_entity = owners
            .create(OwnerKind::Entity, Some(outer), epoch)
            .unwrap();
        let app_entity = owners.create(OwnerKind::Entity, None, epoch).unwrap();

        assert_eq!(owners.lifetime_domain(outer_entity), Ok(outer));
        assert_eq!(owners.lifetime_domain(inner), Ok(inner));
        assert_eq!(
            owners.most_restrictive_comparable_lifetime_domain(app_entity, outer_entity,),
            Ok(Some(outer))
        );
        assert_eq!(
            owners.most_restrictive_comparable_lifetime_domain(outer, inner),
            Ok(Some(inner))
        );
    }

    #[test]
    fn lifetime_domain_resolution_rejects_unrelated_extensions() {
        let epoch = CodeEpoch::initial();
        let mut owners = OwnerArena::new(RuntimeId::allocate(), epoch);
        let first = owners.create(OwnerKind::Extension, None, epoch).unwrap();
        let second = owners.create(OwnerKind::Extension, None, epoch).unwrap();

        assert_eq!(
            owners.most_restrictive_comparable_lifetime_domain(first, second),
            Ok(None)
        );
    }
}
