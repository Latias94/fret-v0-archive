use super::shared_descriptions::PlacementDescriptions;
use super::{ElementInstance, FrameElementRecord, FrameRecordHandle};
use crate::elements::GlobalElementId;
use crate::publication::WindowUiFrameRecordStorage;
use fret_core::NodeId;
use slotmap::SecondaryMap;
use smallvec::SmallVec;
use std::collections::{HashMap, HashSet, TryReserveError};
use std::sync::Arc;

type ElementCandidates = SmallVec<[NodeId; 1]>;

#[derive(Debug)]
pub(crate) enum DescriptionSealError {
    Capacity,
    Membership,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ElementRecordLookup {
    Missing,
    Unique(NodeId),
    Duplicate,
}

/// The authoritative current-frame mapping between mounted nodes and element identities.
///
/// `by_node` remains the product consumed by frame publication, while `by_element` makes
/// identity resolution bounded by colliding element IDs instead of every frame record. The two
/// indexes must only change through this type so replacing or removing a record cannot leave a
/// stale reverse binding behind.
#[derive(Default)]
pub(crate) struct FrameElementRecordStore {
    by_node: SecondaryMap<NodeId, FrameRecordHandle>,
    by_element: HashMap<GlobalElementId, ElementCandidates>,
}

impl FrameElementRecordStore {
    /// Closed admission for a stable Frame classifier, independent of future sharing support.
    /// Shared tails participate even when no current directory entry addresses them.
    pub(super) fn supports_stable_frame_data(
        &self,
        synthetic_root: NodeId,
        mut record_visits: Option<&mut u64>,
    ) -> bool {
        let mut visited_blocks = HashSet::new();
        let mut owned_roots = 0_usize;
        let eligible = self.by_node.iter().all(|(node, handle)| match handle {
            FrameRecordHandle::Owned(record) => {
                if let Some(visits) = record_visits.as_deref_mut() {
                    *visits = visits.saturating_add(1);
                }
                owned_roots += 1;
                node == synthetic_root
                    && record.supports_stable_frame_data()
                    && super::fixed_topology_projection::is_synthetic_window_root(record)
            }
            FrameRecordHandle::Shared { block, index } => {
                if node == synthetic_root || *index >= block.records.len() {
                    return false;
                }
                if !visited_blocks.insert(Arc::as_ptr(block)) {
                    return true;
                }
                block.records.iter().all(|record| {
                    if let Some(visits) = record_visits.as_deref_mut() {
                        *visits = visits.saturating_add(1);
                    }
                    record.supports_stable_frame_data()
                })
            }
        });
        eligible && owned_roots == 1
    }

    pub(crate) fn try_reserve_like(&mut self, source: &Self) -> Result<(), TryReserveError> {
        self.by_node.try_set_capacity(source.by_node.capacity())?;
        self.by_element.try_reserve(source.by_element.len())
    }

    pub(crate) fn storage_measurements(&self) -> WindowUiFrameRecordStorage {
        let mut blocks = HashSet::new();
        let mut retained_records = 0_u64;
        let mut shared_records = 0_u64;
        for (_, record) in &self.by_node {
            match record {
                FrameRecordHandle::Owned(_) => {
                    retained_records = retained_records.saturating_add(1)
                }
                FrameRecordHandle::Shared { block, .. } => {
                    if blocks.insert(Arc::as_ptr(block)) {
                        let records = u64::try_from(block.records.len()).unwrap_or(u64::MAX);
                        retained_records = retained_records.saturating_add(records);
                        shared_records = shared_records.saturating_add(records);
                    }
                }
            }
        }
        WindowUiFrameRecordStorage {
            retained_records,
            shared_records,
            shared_blocks: u64::try_from(blocks.len()).unwrap_or(u64::MAX),
            records: u64::try_from(self.by_node.len()).unwrap_or(u64::MAX),
            record_slots_capacity: u64::try_from(self.by_node.capacity()).unwrap_or(u64::MAX),
            element_identities: u64::try_from(self.by_element.len()).unwrap_or(u64::MAX),
            element_identity_capacity: u64::try_from(self.by_element.capacity())
                .unwrap_or(u64::MAX),
        }
    }

    pub(crate) fn retained_product_is_code_free(
        &self,
        mut record_visits: Option<&mut u64>,
    ) -> bool {
        let Self {
            by_node,
            by_element,
        } = self;

        let mut visited_blocks = HashSet::new();
        by_node.iter().all(|(node, handle)| {
            let _ = node;
            match handle {
                FrameRecordHandle::Owned(record) => {
                    if let Some(visits) = record_visits.as_deref_mut() {
                        *visits = visits.saturating_add(1);
                    }
                    record.retained_product_is_code_free()
                }
                FrameRecordHandle::Shared { block, index } => {
                    if *index >= block.records.len() {
                        return false;
                    }
                    if !visited_blocks.insert(Arc::as_ptr(block)) {
                        return true;
                    }
                    let PlacementDescriptions {
                        placement: _,
                        records,
                    } = block.as_ref();
                    records.iter().all(|record| {
                        if let Some(visits) = record_visits.as_deref_mut() {
                            *visits = visits.saturating_add(1);
                        }
                        record.supports_shared_description()
                            && record.retained_product_is_code_free()
                    })
                }
            }
        }) && by_element.iter().all(|(element, candidates)| {
            let _ = element;
            candidates.iter().all(|node| {
                let _ = node;
                true
            })
        })
    }

    pub(crate) fn len(&self) -> usize {
        self.by_node.len()
    }

    pub(crate) fn get(&self, node: NodeId) -> Option<&FrameElementRecord> {
        self.by_node.get(node).map(std::ops::Deref::deref)
    }

    pub(crate) fn is_shared(&self, node: NodeId) -> bool {
        self.by_node
            .get(node)
            .is_some_and(FrameRecordHandle::is_shared)
    }

    pub(crate) fn pin(&self, node: NodeId) -> Option<FrameRecordHandle> {
        self.by_node.get(node).cloned()
    }

    pub(crate) fn shared_description_matches(
        &self,
        node: NodeId,
        other: &Self,
        other_node: NodeId,
        placement: fret_runtime::window_publication::ViewPlacementId,
    ) -> bool {
        match (self.by_node.get(node), other.by_node.get(other_node)) {
            (Some(handle @ FrameRecordHandle::Shared { block, .. }), Some(other)) => {
                block.placement == placement && handle.same_shared_description(other)
            }
            _ => false,
        }
    }

    #[cfg(feature = "diagnostics")]
    pub(crate) fn contains_key(&self, node: NodeId) -> bool {
        self.by_node.contains_key(node)
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = (NodeId, &FrameElementRecord)> {
        self.by_node.iter().map(|(node, record)| (node, &**record))
    }

    pub(crate) fn insert(
        &mut self,
        node: NodeId,
        record: impl Into<FrameRecordHandle>,
    ) -> Option<FrameRecordHandle> {
        let record = record.into();
        let element = record.element;
        let replaced = self.by_node.insert(node, record);

        match replaced.as_ref() {
            Some(previous) if previous.element == element => {}
            Some(previous) => {
                self.remove_reverse_binding(previous.element, node);
                self.by_element.entry(element).or_default().push(node);
            }
            None => self.by_element.entry(element).or_default().push(node),
        }

        replaced
    }

    pub(crate) fn remove(&mut self, node: NodeId) -> Option<FrameRecordHandle> {
        let removed = self.by_node.remove(node)?;
        self.remove_reverse_binding(removed.element, node);
        Some(removed)
    }

    pub(crate) fn instance_mut(&mut self, node: NodeId) -> Option<&mut ElementInstance> {
        self.by_node
            .get_mut(node)
            .map(FrameRecordHandle::owned_instance_mut)
    }

    /// Seal only fresh data. Existing clean blocks remain byte-for-byte and allocation identical.
    pub(crate) fn seal_placement_descriptions(
        &mut self,
        membership: &crate::interaction_snapshot::ViewPlacementElementIndex,
        admitted: &HashSet<NodeId>,
    ) -> Result<(), DescriptionSealError> {
        let mut groups = HashMap::<_, Vec<NodeId>>::new();
        groups
            .try_reserve(self.by_node.len())
            .map_err(|_| DescriptionSealError::Capacity)?;
        for (node, record) in &self.by_node {
            if let FrameRecordHandle::Shared { block, .. } = record {
                if !admitted.contains(&node)
                    || membership.placement_for_element(record.element) != Some(block.placement)
                {
                    return Err(DescriptionSealError::Membership);
                }
                continue;
            }
            if !admitted.contains(&node) || !record.supports_shared_description() {
                continue;
            }
            let Some(placement) = membership.placement_for_element(record.element) else {
                continue;
            };
            let nodes = groups.entry(placement).or_default();
            nodes
                .try_reserve(1)
                .map_err(|_| DescriptionSealError::Capacity)?;
            nodes.push(node);
        }
        for (placement, nodes) in groups {
            let mut records = Vec::new();
            records
                .try_reserve_exact(nodes.len())
                .map_err(|_| DescriptionSealError::Capacity)?;
            for &node in &nodes {
                let record = self
                    .by_node
                    .remove(node)
                    .expect("a grouped fresh record exists");
                records.push(record.into_owned());
            }
            let block = Arc::new(PlacementDescriptions { placement, records });
            for (index, node) in nodes.into_iter().enumerate() {
                self.by_node.insert(
                    node,
                    FrameRecordHandle::Shared {
                        block: Arc::clone(&block),
                        index,
                    },
                );
            }
        }
        Ok(())
    }

    pub(crate) fn node_for_element(&self, element: GlobalElementId) -> Option<NodeId> {
        match self.lookup_element(element) {
            ElementRecordLookup::Unique(node) => Some(node),
            ElementRecordLookup::Missing | ElementRecordLookup::Duplicate => None,
        }
    }

    fn lookup_element(&self, element: GlobalElementId) -> ElementRecordLookup {
        let Some(candidates) = self.by_element.get(&element) else {
            return ElementRecordLookup::Missing;
        };

        match candidates.as_slice() {
            [node]
                if self
                    .by_node
                    .get(*node)
                    .is_some_and(|record| record.element == element) =>
            {
                ElementRecordLookup::Unique(*node)
            }
            [] | [_] => ElementRecordLookup::Missing,
            _ => ElementRecordLookup::Duplicate,
        }
    }

    #[cfg(test)]
    fn lookup_element_with_candidate_count(
        &self,
        element: GlobalElementId,
    ) -> (ElementRecordLookup, usize) {
        let candidate_count = self.by_element.get(&element).map_or(0, SmallVec::len);
        (self.lookup_element(element), candidate_count)
    }

    fn remove_reverse_binding(&mut self, element: GlobalElementId, node: NodeId) {
        let Some(candidates) = self.by_element.get_mut(&element) else {
            return;
        };
        candidates.retain(|candidate| *candidate != node);
        if candidates.is_empty() {
            self.by_element.remove(&element);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::element::SpacerProps;
    use slotmap::SlotMap;

    fn test_element_record(element: GlobalElementId) -> FrameElementRecord {
        FrameElementRecord {
            element,
            instance: ElementInstance::Spacer(SpacerProps::default()),
            inherited_foreground: None,
            inherited_text_style: None,
            semantics_decoration: None,
            key_context: None,
            layout_direction: fret_core::LayoutDirection::default(),
        }
    }

    #[test]
    fn storage_measurements_track_rebinding_and_retained_empty_capacity() {
        let mut nodes: SlotMap<NodeId, ()> = SlotMap::with_key();
        for _ in 0..32 {
            nodes.insert(());
        }
        let first = nodes.insert(());
        let second = nodes.insert(());
        let shared_element = GlobalElementId(41);
        let rebound_element = GlobalElementId(42);
        let mut records = FrameElementRecordStore::default();

        records.insert(first, test_element_record(shared_element));
        records.insert(second, test_element_record(shared_element));

        let shared = records.storage_measurements();
        assert_eq!(shared.records, 2);
        assert_eq!(shared.element_identities, 1);
        assert_eq!(
            shared.record_slots_capacity,
            u64::try_from(records.by_node.capacity()).expect("test slot capacity fits in u64")
        );
        assert!(shared.record_slots_capacity >= 34);
        assert_eq!(
            shared.element_identity_capacity,
            u64::try_from(records.by_element.capacity()).expect("test hash capacity fits in u64")
        );

        let replaced = records
            .insert(first, test_element_record(rebound_element))
            .expect("rebinding replaces the first record");
        assert_eq!(replaced.element, shared_element);
        assert_eq!(records.node_for_element(shared_element), Some(second));
        assert_eq!(records.node_for_element(rebound_element), Some(first));

        let rebound = records.storage_measurements();
        assert_eq!(rebound.records, 2);
        assert_eq!(rebound.element_identities, 2);
        let retained_slot_capacity = records.by_node.capacity();
        let retained_hash_capacity = records.by_element.capacity();

        let removed = records
            .remove(second)
            .expect("the shared identity record can be removed");
        assert_eq!(removed.element, shared_element);
        let remaining = records.storage_measurements();
        assert_eq!(remaining.records, 1);
        assert_eq!(remaining.element_identities, 1);

        let removed = records
            .remove(first)
            .expect("the rebound identity record can be removed");
        assert_eq!(removed.element, rebound_element);
        assert!(records.by_node.is_empty());
        assert!(records.by_element.is_empty());

        let empty = records.storage_measurements();
        assert_eq!(empty.records, 0);
        assert_eq!(empty.element_identities, 0);
        assert!(empty.record_slots_capacity > 0);
        assert!(empty.element_identity_capacity > 0);
        assert_eq!(
            empty.record_slots_capacity,
            u64::try_from(retained_slot_capacity).expect("test slot capacity fits in u64")
        );
        assert_eq!(
            empty.element_identity_capacity,
            u64::try_from(retained_hash_capacity).expect("test hash capacity fits in u64")
        );
    }

    #[test]
    fn resolves_one_candidate_in_ten_thousand_records() {
        let mut nodes: SlotMap<NodeId, ()> = SlotMap::with_key();
        let mut records = FrameElementRecordStore::default();
        let mut target = None;

        for raw in 0..10_000_u64 {
            let node = nodes.insert(());
            let element = GlobalElementId(raw + 1);
            records.insert(node, test_element_record(element));
            target = Some((element, node));
        }

        let (element, node) = target.expect("ten thousand records include a final target");
        let (lookup, visited_candidates) = records.lookup_element_with_candidate_count(element);

        assert_eq!(lookup, ElementRecordLookup::Unique(node));
        assert_eq!(records.node_for_element(element), Some(node));
        assert_eq!(
            visited_candidates, 1,
            "element lookup must visit only its reverse-index candidates"
        );
    }

    #[test]
    fn replacing_the_same_identity_keeps_one_reverse_binding() {
        let mut nodes: SlotMap<NodeId, ()> = SlotMap::with_key();
        let node = nodes.insert(());
        let mut records = FrameElementRecordStore::default();
        let element = GlobalElementId(10);

        records.insert(node, test_element_record(element));
        let replaced = records
            .insert(node, test_element_record(element))
            .expect("the existing node record is replaced");

        assert_eq!(replaced.element, element);
        assert_eq!(
            records.lookup_element_with_candidate_count(element),
            (ElementRecordLookup::Unique(node), 1)
        );
    }

    #[test]
    fn rebinding_a_node_removes_the_old_element_binding() {
        let mut nodes: SlotMap<NodeId, ()> = SlotMap::with_key();
        let node = nodes.insert(());
        let mut records = FrameElementRecordStore::default();
        let old_element = GlobalElementId(11);
        let new_element = GlobalElementId(12);

        records.insert(node, test_element_record(old_element));
        let replaced = records
            .insert(node, test_element_record(new_element))
            .expect("the existing node record is replaced");

        assert_eq!(replaced.element, old_element);
        assert_eq!(
            records.lookup_element_with_candidate_count(old_element),
            (ElementRecordLookup::Missing, 0)
        );
        assert_eq!(
            records.lookup_element_with_candidate_count(new_element),
            (ElementRecordLookup::Unique(node), 1)
        );
    }

    #[test]
    fn removal_clears_the_reverse_binding() {
        let mut nodes: SlotMap<NodeId, ()> = SlotMap::with_key();
        let node = nodes.insert(());
        let mut records = FrameElementRecordStore::default();
        let element = GlobalElementId(21);
        records.insert(node, test_element_record(element));

        let removed = records
            .remove(node)
            .expect("the inserted record can be removed");

        assert_eq!(removed.element, element);
        assert_eq!(
            records.lookup_element_with_candidate_count(element),
            (ElementRecordLookup::Missing, 0)
        );
    }

    #[test]
    fn duplicate_element_bindings_fail_closed() {
        let mut nodes: SlotMap<NodeId, ()> = SlotMap::with_key();
        let first = nodes.insert(());
        let second = nodes.insert(());
        let mut records = FrameElementRecordStore::default();
        let element = GlobalElementId(31);

        records.insert(first, test_element_record(element));
        records.insert(second, test_element_record(element));

        assert_eq!(
            records.lookup_element_with_candidate_count(element),
            (ElementRecordLookup::Duplicate, 2),
            "duplicate frame identities must fail closed instead of selecting an arbitrary node"
        );
        assert_eq!(records.node_for_element(element), None);
    }
}
