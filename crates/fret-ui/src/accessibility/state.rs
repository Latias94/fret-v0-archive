use crate::tree::StableNodeHandle;
use fret_core::{
    NodeId, PublishedSemanticsSnapshot, SemanticsAction, SemanticsNode, SemanticsRevision,
    SemanticsTreeId,
};
use fret_runtime::TickId;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

use super::AccessibilityValueKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum AccessibilityActionKind {
    Focus,
    Invoke,
    SetValue,
    Decrement,
    Increment,
    ScrollBy,
    SetTextSelection,
    ReplaceSelectedText,
}

impl AccessibilityActionKind {
    pub(crate) const fn retained_product_is_code_free(self) -> bool {
        match self {
            Self::Focus
            | Self::Invoke
            | Self::SetValue
            | Self::Decrement
            | Self::Increment
            | Self::ScrollBy
            | Self::SetTextSelection
            | Self::ReplaceSelectedText => true,
        }
    }

    pub(crate) fn of(action: &SemanticsAction) -> Option<Self> {
        match action {
            SemanticsAction::Focus => Some(Self::Focus),
            SemanticsAction::Invoke => Some(Self::Invoke),
            SemanticsAction::SetValue(_) => Some(Self::SetValue),
            SemanticsAction::Decrement => Some(Self::Decrement),
            SemanticsAction::Increment => Some(Self::Increment),
            SemanticsAction::ScrollBy(_) => Some(Self::ScrollBy),
            SemanticsAction::SetTextSelection(_) => Some(Self::SetTextSelection),
            SemanticsAction::ReplaceSelectedText(_) => Some(Self::ReplaceSelectedText),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AccessibilityActionOperation {
    Focus,
    TypedActivate(crate::authoring::UiHandlerBinding),
    WidgetInvoke,
    WidgetSetValue(AccessibilityValueKind),
    WidgetDecrement,
    WidgetIncrement,
    WidgetScrollBy,
    WidgetSetTextSelection,
    WidgetReplaceSelectedText,
}

impl AccessibilityActionOperation {
    pub(crate) fn retained_product_is_code_free(&self) -> bool {
        match self {
            Self::Focus
            | Self::WidgetInvoke
            | Self::WidgetDecrement
            | Self::WidgetIncrement
            | Self::WidgetScrollBy
            | Self::WidgetSetTextSelection
            | Self::WidgetReplaceSelectedText => true,
            Self::TypedActivate(binding) => binding.retained_product_is_code_free(),
            Self::WidgetSetValue(kind) => match kind {
                AccessibilityValueKind::Text | AccessibilityValueKind::Numeric => true,
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct AccessibilityBindingKey {
    pub(crate) target: fret_core::NodeId,
    pub(crate) action: AccessibilityActionKind,
}

impl AccessibilityBindingKey {
    pub(crate) const fn retained_product_is_code_free(&self) -> bool {
        let Self { target, action } = self;
        let _: &NodeId = target;
        action.retained_product_is_code_free()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct AccessibilityBinding {
    pub(crate) owner: StableNodeHandle,
    pub(crate) operation: AccessibilityActionOperation,
}

impl AccessibilityBinding {
    pub(crate) fn retained_product_is_code_free(&self) -> bool {
        let Self { owner, operation } = self;
        owner.retained_product_is_code_free() && operation.retained_product_is_code_free()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DirtyActionAdmission {
    tick: TickId,
    tree: SemanticsTreeId,
    revision: SemanticsRevision,
}

impl DirtyActionAdmission {
    const fn retained_product_is_code_free(&self) -> bool {
        let Self {
            tick,
            tree,
            revision,
        } = self;
        let _: &TickId = tick;
        let _: &SemanticsTreeId = tree;
        let _: &SemanticsRevision = revision;
        true
    }
}

#[derive(Debug)]
pub(crate) struct AccessibilityState {
    tree: SemanticsTreeId,
    publication: Option<PublishedSemanticsSnapshot>,
    node_indices: HashMap<NodeId, usize>,
    bindings: HashMap<AccessibilityBindingKey, AccessibilityBinding>,
    dirty_action_admission: Option<DirtyActionAdmission>,
}

impl Default for AccessibilityState {
    fn default() -> Self {
        Self {
            tree: allocate_tree_id(),
            publication: None,
            node_indices: HashMap::new(),
            bindings: HashMap::new(),
            dirty_action_admission: None,
        }
    }
}

impl AccessibilityState {
    pub(crate) fn retained_product_is_code_free(&self) -> bool {
        let Self {
            tree,
            publication,
            node_indices,
            bindings,
            dirty_action_admission,
        } = self;
        let _: &SemanticsTreeId = tree;

        publication.as_ref().is_none_or(|publication| {
            let _: &PublishedSemanticsSnapshot = publication;
            true
        }) && node_indices.iter().all(|(target, index)| {
            let _: &NodeId = target;
            let _: &usize = index;
            true
        }) && bindings.iter().all(|(key, binding)| {
            key.retained_product_is_code_free() && binding.retained_product_is_code_free()
        }) && dirty_action_admission
            .as_ref()
            .is_none_or(DirtyActionAdmission::retained_product_is_code_free)
    }

    pub(crate) fn tree(&self) -> SemanticsTreeId {
        self.tree
    }

    pub(crate) fn publication(&self) -> Option<&PublishedSemanticsSnapshot> {
        self.publication.as_ref()
    }

    pub(crate) fn binding(&self, key: AccessibilityBindingKey) -> Option<AccessibilityBinding> {
        self.bindings.get(&key).copied()
    }

    pub(crate) fn published_node(&self, target: NodeId) -> Option<&SemanticsNode> {
        let index = *self.node_indices.get(&target)?;
        self.publication()?
            .snapshot()
            .nodes
            .get(index)
            .filter(|node| node.id == target)
    }

    pub(crate) fn admits_dirty_action(
        &self,
        tick: TickId,
        tree: SemanticsTreeId,
        revision: SemanticsRevision,
    ) -> bool {
        self.dirty_action_admission
            == Some(DirtyActionAdmission {
                tick,
                tree,
                revision,
            })
    }

    pub(crate) fn admit_dirty_actions(
        &mut self,
        tick: TickId,
        tree: SemanticsTreeId,
        revision: SemanticsRevision,
    ) {
        self.dirty_action_admission = Some(DirtyActionAdmission {
            tick,
            tree,
            revision,
        });
    }

    pub(crate) fn clear_dirty_action_admission(&mut self) {
        self.dirty_action_admission = None;
    }

    pub(crate) fn publish(
        &mut self,
        snapshot: std::sync::Arc<fret_core::SemanticsSnapshot>,
        bindings: HashMap<AccessibilityBindingKey, AccessibilityBinding>,
    ) {
        self.clear_dirty_action_admission();
        let mut node_indices = HashMap::with_capacity(snapshot.nodes.len());
        for (index, node) in snapshot.nodes.iter().enumerate() {
            node_indices.entry(node.id).or_insert(index);
        }
        let revision = match self
            .publication
            .as_ref()
            .map(PublishedSemanticsSnapshot::revision)
        {
            None => SemanticsRevision::initial(),
            Some(current) => match current.checked_next() {
                Ok(next) => next,
                Err(_) => {
                    self.tree = allocate_tree_id();
                    SemanticsRevision::initial()
                }
            },
        };
        self.publication = Some(PublishedSemanticsSnapshot::new(
            self.tree, revision, snapshot,
        ));
        self.node_indices = node_indices;
        self.bindings = bindings;
    }

    pub(crate) fn clear_publication(&mut self) {
        self.clear_dirty_action_admission();
        self.publication = None;
        self.node_indices.clear();
        self.bindings.clear();
    }

    pub(crate) fn reset_tree(&mut self) {
        self.tree = allocate_tree_id();
        self.clear_publication();
    }
}

fn allocate_tree_id() -> SemanticsTreeId {
    static NEXT_TREE_ID: AtomicU64 = AtomicU64::new(1);

    let current = match NEXT_TREE_ID.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |current| {
        current.checked_add(1)
    }) {
        Ok(current) => current,
        Err(_) => panic!("semantics tree identity space exhausted"),
    };
    SemanticsTreeId::from_raw(current).expect("semantics tree allocator never emits zero")
}

#[cfg(test)]
mod tests {
    use super::*;
    use fret_core::{NodeId, SemanticsNode, SemanticsRole, SemanticsSnapshot};
    use slotmap::KeyData;
    use std::sync::Arc;

    fn node(raw: u64) -> NodeId {
        NodeId::from(KeyData::from_ffi(raw))
    }

    fn semantics_node(id: NodeId) -> SemanticsNode {
        SemanticsNode {
            id,
            parent: None,
            role: SemanticsRole::Generic,
            bounds: Default::default(),
            flags: Default::default(),
            test_id: None,
            active_descendant: None,
            pos_in_set: None,
            set_size: None,
            label: None,
            value: None,
            extra: Default::default(),
            text_selection: None,
            text_composition: None,
            actions: Default::default(),
            labelled_by: Vec::new(),
            described_by: Vec::new(),
            controls: Vec::new(),
            inline_spans: Vec::new(),
        }
    }

    #[test]
    fn published_node_index_tracks_publication_replacement_and_clear() {
        let first = node(1);
        let second = node(2);
        let mut state = AccessibilityState::default();

        state.publish(
            Arc::new(SemanticsSnapshot {
                nodes: vec![semantics_node(first), semantics_node(second)],
                ..Default::default()
            }),
            HashMap::new(),
        );
        assert_eq!(
            state.published_node(second).map(|node| node.id),
            Some(second)
        );

        state.publish(
            Arc::new(SemanticsSnapshot {
                nodes: vec![semantics_node(first)],
                ..Default::default()
            }),
            HashMap::new(),
        );
        assert!(state.published_node(second).is_none());

        state.clear_publication();
        assert!(state.published_node(first).is_none());
    }

    #[test]
    fn populated_accessibility_state_retained_inventory_is_code_free() {
        let target = node(3);
        let mut state = AccessibilityState::default();
        let key = AccessibilityBindingKey {
            target,
            action: AccessibilityActionKind::SetValue,
        };
        state.node_indices.insert(target, 0);
        state.bindings.insert(
            key,
            AccessibilityBinding {
                owner: StableNodeHandle::new(target, 7),
                operation: AccessibilityActionOperation::WidgetSetValue(
                    AccessibilityValueKind::Numeric,
                ),
            },
        );
        state.dirty_action_admission = Some(DirtyActionAdmission {
            tick: TickId(1),
            tree: state.tree,
            revision: SemanticsRevision::initial(),
        });

        assert!(state.retained_product_is_code_free());
    }
}
