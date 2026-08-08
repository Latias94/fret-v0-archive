use fret_core::{MouseButton, NodeId, Point, PointerId};
use smallvec::SmallVec;
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PointerGestureOwnerKind {
    PointerRegion,
    Pressable,
    Scroll,
    VirtualList,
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

impl PointerDownSnapshot {
    const fn retained_product_is_code_free(&self) -> bool {
        let Self {
            position: _,
            hit_is_text_input: _,
            hit_is_pressable: _,
            hit_pressable_target: _,
            hit_pressable_target_in_descendant_subtree: _,
        } = self;
        true
    }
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
    const fn retained_product_is_code_free(&self) -> bool {
        let Self {
            pointer_id: _,
            button: _,
        } = self;
        true
    }

    fn new(pointer_id: PointerId, button: MouseButton) -> Self {
        Self { pointer_id, button }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct PointerGestureOwner {
    node: NodeId,
    state: PointerGestureState,
}

impl PointerGestureOwner {
    const fn retained_product_is_code_free(&self) -> bool {
        let Self { node: _, state } = self;
        state.retained_product_is_code_free()
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum PointerGestureState {
    PointerDown(PointerDownSnapshot),
    TouchPan {
        start: Point,
        last: Point,
        panning: bool,
        captured_for_pan: bool,
    },
}

impl PointerGestureState {
    const fn retained_product_is_code_free(&self) -> bool {
        match self {
            Self::PointerDown(snapshot) => snapshot.retained_product_is_code_free(),
            Self::TouchPan {
                start: _,
                last: _,
                panning: _,
                captured_for_pan: _,
            } => true,
        }
    }
}

/// Short-lived pointer transactions owned by the window interaction runtime.
///
/// The ledger exists only while a pointer gesture is active. A key can have several owners because
/// PointerRegion capture and scroll arbitration run along the hit-test chain while Pressable owns
/// its default activation transaction. Terminal dispatch clears every owner even when a hook stops
/// propagation before an inner owner receives the terminal event.
#[derive(Debug, Default)]
pub(crate) struct PointerGestureLedger {
    active: HashMap<PointerGestureKey, SmallVec<[PointerGestureOwner; 2]>>,
}

impl PointerGestureLedger {
    pub(crate) fn retained_product_is_code_free(&self) -> bool {
        let Self { active } = self;
        active.iter().all(|(key, owners)| {
            key.retained_product_is_code_free()
                && owners
                    .iter()
                    .all(PointerGestureOwner::retained_product_is_code_free)
        })
    }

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
            existing.state = PointerGestureState::PointerDown(down);
        } else {
            owners.push(PointerGestureOwner {
                node,
                state: PointerGestureState::PointerDown(down),
            });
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
            let index = owners.iter().position(|owner| {
                owner.node == node && matches!(owner.state, PointerGestureState::PointerDown(_))
            })?;
            let owner = owners.swap_remove(index);
            (owner, owners.is_empty())
        };
        if empty {
            self.active.remove(&key);
        }
        let PointerGestureState::PointerDown(down) = owner.state else {
            unreachable!("pointer-down owner was selected by state kind")
        };
        Some(down)
    }

    pub(crate) fn begin_touch_pan(&mut self, node: NodeId, pointer_id: PointerId, position: Point) {
        let owners = self
            .active
            .entry(PointerGestureKey::new(pointer_id, MouseButton::Left))
            .or_default();
        let state = PointerGestureState::TouchPan {
            start: position,
            last: position,
            panning: false,
            captured_for_pan: false,
        };
        if let Some(existing) = owners.iter_mut().find(|owner| owner.node == node) {
            existing.state = state;
        } else {
            owners.push(PointerGestureOwner { node, state });
        }
    }

    pub(crate) fn update_touch_pan(
        &mut self,
        node: NodeId,
        pointer_id: PointerId,
        position: Point,
        threshold_px: f32,
    ) -> Option<Point> {
        let state = self.owner_state_mut(node, pointer_id, MouseButton::Left)?;
        let PointerGestureState::TouchPan {
            start,
            last,
            panning,
            ..
        } = state
        else {
            return None;
        };

        if !*panning {
            let total_dx = position.x.0 - start.x.0;
            let total_dy = position.y.0 - start.y.0;
            if total_dx * total_dx + total_dy * total_dy > threshold_px * threshold_px {
                *panning = true;
            }
        }

        let previous = *last;
        *last = position;
        (*panning).then_some(Point::new(
            fret_core::Px(position.x.0 - previous.x.0),
            fret_core::Px(position.y.0 - previous.y.0),
        ))
    }

    pub(crate) fn mark_touch_pan_captured(&mut self, node: NodeId, pointer_id: PointerId) {
        let Some(PointerGestureState::TouchPan {
            captured_for_pan, ..
        }) = self.owner_state_mut(node, pointer_id, MouseButton::Left)
        else {
            return;
        };
        *captured_for_pan = true;
    }

    pub(crate) fn finish_touch_pan(&mut self, node: NodeId, pointer_id: PointerId) -> bool {
        let key = PointerGestureKey::new(pointer_id, MouseButton::Left);
        let Some(owners) = self.active.get_mut(&key) else {
            return false;
        };
        let Some(index) = owners.iter().position(|owner| {
            owner.node == node && matches!(owner.state, PointerGestureState::TouchPan { .. })
        }) else {
            return false;
        };
        let owner = owners.swap_remove(index);
        let empty = owners.is_empty();
        if empty {
            self.active.remove(&key);
        }
        let PointerGestureState::TouchPan {
            captured_for_pan, ..
        } = owner.state
        else {
            unreachable!("touch-pan owner was selected by state kind")
        };
        captured_for_pan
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

    fn owner_state_mut(
        &mut self,
        node: NodeId,
        pointer_id: PointerId,
        button: MouseButton,
    ) -> Option<&mut PointerGestureState> {
        self.active
            .get_mut(&PointerGestureKey::new(pointer_id, button))?
            .iter_mut()
            .find(|owner| owner.node == node)
            .map(|owner| &mut owner.state)
    }

    #[cfg(test)]
    pub(crate) fn active_entry_count_for_node(&self, node: NodeId) -> usize {
        self.active
            .values()
            .map(|owners| owners.iter().filter(|owner| owner.node == node).count())
            .sum()
    }
}
