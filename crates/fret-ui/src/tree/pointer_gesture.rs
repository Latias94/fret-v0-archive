use fret_core::{MouseButton, NodeId, Point, PointerId};
use smallvec::SmallVec;
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PointerGestureOwnerKind {
    PointerRegion,
    Pressable,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct PointerDownSnapshot {
    /// Pointer position in the owner's untransformed layout space at pointer down.
    pub(crate) position: Point,
    pub(crate) hit_is_text_input: bool,
    pub(crate) hit_is_pressable: bool,
    pub(crate) hit_pressable_target: Option<crate::elements::GlobalElementId>,
    pub(crate) hit_pressable_target_in_descendant_subtree: bool,
}

impl From<crate::action::PointerDownCx> for PointerDownSnapshot {
    fn from(down: crate::action::PointerDownCx) -> Self {
        Self {
            position: down.position,
            hit_is_text_input: down.hit_is_text_input,
            hit_is_pressable: down.hit_is_pressable,
            hit_pressable_target: down.hit_pressable_target,
            hit_pressable_target_in_descendant_subtree: down
                .hit_pressable_target_in_descendant_subtree,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct PointerGestureKey {
    pointer_id: PointerId,
    button: MouseButton,
}

impl PointerGestureKey {
    fn new(pointer_id: PointerId, button: MouseButton) -> Self {
        Self { pointer_id, button }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct PointerGestureOwner {
    node: NodeId,
    down: PointerDownSnapshot,
}

/// Short-lived pointer-down snapshots owned by the window interaction runtime.
///
/// The ledger exists only while a pointer gesture is active. A key can have several owners because
/// PointerRegion capture runs along the hit-test chain and Pressable owns its default activation
/// transaction. Terminal dispatch clears every owner even when a hook stops propagation before an
/// inner owner receives the terminal event.
#[derive(Debug, Default)]
pub(crate) struct PointerGestureLedger {
    active: HashMap<PointerGestureKey, SmallVec<[PointerGestureOwner; 2]>>,
}

impl PointerGestureLedger {
    pub(crate) fn is_empty(&self) -> bool {
        self.active.is_empty()
    }

    pub(crate) fn record(
        &mut self,
        node: NodeId,
        pointer_id: PointerId,
        button: MouseButton,
        down: PointerDownSnapshot,
    ) {
        let owners = self
            .active
            .entry(PointerGestureKey::new(pointer_id, button))
            .or_default();
        if let Some(existing) = owners.iter_mut().find(|owner| owner.node == node) {
            existing.down = down;
        } else {
            owners.push(PointerGestureOwner { node, down });
        }
    }

    pub(crate) fn take(
        &mut self,
        node: NodeId,
        pointer_id: PointerId,
        button: MouseButton,
    ) -> Option<PointerDownSnapshot> {
        let key = PointerGestureKey::new(pointer_id, button);
        let (owner, empty) = {
            let owners = self.active.get_mut(&key)?;
            let index = owners.iter().position(|owner| owner.node == node)?;
            let owner = owners.swap_remove(index);
            (owner, owners.is_empty())
        };
        if empty {
            self.active.remove(&key);
        }
        Some(owner.down)
    }

    pub(crate) fn finish_up(&mut self, pointer_id: PointerId, button: MouseButton) {
        self.active
            .remove(&PointerGestureKey::new(pointer_id, button));
    }

    pub(crate) fn finish_cancel(&mut self, pointer_id: PointerId) {
        self.active.retain(|key, _| key.pointer_id != pointer_id);
    }

    pub(crate) fn clear(&mut self) {
        self.active.clear();
    }

    pub(crate) fn remove_node(&mut self, node: NodeId) {
        self.retain_nodes(|owner| owner != node);
    }

    pub(crate) fn retain_nodes(&mut self, mut retain: impl FnMut(NodeId) -> bool) {
        self.active.retain(|_, owners| {
            owners.retain(|owner| retain(owner.node));
            !owners.is_empty()
        });
    }

    #[cfg(test)]
    pub(crate) fn active_entry_count_for_node(&self, node: NodeId) -> usize {
        self.active
            .values()
            .map(|owners| owners.iter().filter(|owner| owner.node == node).count())
            .sum()
    }
}
