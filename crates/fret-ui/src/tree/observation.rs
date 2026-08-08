use super::view_boundary::{BoundaryId, ViewBoundaryStore};
use super::*;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(super) struct ObservationMask {
    pub(super) paint: bool,
    pub(super) layout: bool,
    pub(super) hit_test: bool,
}

impl ObservationMask {
    pub(super) fn add(&mut self, inv: Invalidation) {
        match inv {
            Invalidation::Paint => self.paint = true,
            Invalidation::Layout => {
                self.layout = true;
                self.paint = true;
            }
            Invalidation::HitTest => {
                self.hit_test = true;
                self.layout = true;
                self.paint = true;
            }
            Invalidation::HitTestOnly => {
                self.hit_test = true;
                self.paint = true;
            }
        }
    }

    pub(super) fn union(self, other: Self) -> Self {
        Self {
            paint: self.paint || other.paint,
            layout: self.layout || other.layout,
            hit_test: self.hit_test || other.hit_test,
        }
    }

    pub(super) fn is_empty(self) -> bool {
        !(self.paint || self.layout || self.hit_test)
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct ObservationMaskCounts {
    paint: u32,
    layout: u32,
    hit_test: u32,
}

impl ObservationMaskCounts {
    fn add_mask(&mut self, mask: ObservationMask) {
        if mask.paint {
            self.paint = self.paint.saturating_add(1);
        }
        if mask.layout {
            self.layout = self.layout.saturating_add(1);
        }
        if mask.hit_test {
            self.hit_test = self.hit_test.saturating_add(1);
        }
    }

    fn remove_mask(&mut self, mask: ObservationMask) {
        if mask.paint {
            self.paint = self.paint.saturating_sub(1);
        }
        if mask.layout {
            self.layout = self.layout.saturating_sub(1);
        }
        if mask.hit_test {
            self.hit_test = self.hit_test.saturating_sub(1);
        }
    }

    fn mask(self) -> ObservationMask {
        ObservationMask {
            paint: self.paint > 0,
            layout: self.layout > 0,
            hit_test: self.hit_test > 0,
        }
    }

    fn is_empty(self) -> bool {
        self.paint == 0 && self.layout == 0 && self.hit_test == 0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum ObservationSubscriber {
    Node(NodeId),
    Boundary(BoundaryId),
}

impl ObservationSubscriber {
    pub(super) fn node(node: NodeId) -> Self {
        Self::Node(node)
    }

    pub(super) fn boundary(boundary: BoundaryId) -> Self {
        Self::Boundary(boundary)
    }

    pub(super) fn live_node(self, boundaries: &ViewBoundaryStore) -> Option<NodeId> {
        match self {
            Self::Node(node) => Some(node),
            Self::Boundary(boundary) => boundaries.live_node_for_boundary(boundary),
        }
    }
}

#[derive(Debug, Clone)]
struct SubscriberObservationRecord<T> {
    subscriber: ObservationSubscriber,
    entries: Vec<(T, ObservationMask)>,
}

pub(super) struct TypedObservationIndex<K> {
    by_node: HashMap<NodeId, SubscriberObservationRecord<K>>,
    by_subscriber_counts: HashMap<ObservationSubscriber, HashMap<K, ObservationMaskCounts>>,
    pub(super) by_subscriber: HashMap<ObservationSubscriber, Vec<(K, ObservationMask)>>,
    pub(super) by_id: HashMap<K, HashMap<ObservationSubscriber, ObservationMask>>,
}

impl<K> Default for TypedObservationIndex<K> {
    fn default() -> Self {
        Self {
            by_node: HashMap::new(),
            by_subscriber_counts: HashMap::new(),
            by_subscriber: HashMap::new(),
            by_id: HashMap::new(),
        }
    }
}

impl<K> TypedObservationIndex<K> {
    pub(super) fn retained_product_is_code_free(&self) -> bool {
        let Self {
            by_node,
            by_subscriber_counts,
            by_subscriber,
            by_id,
        } = self;
        by_node.is_empty()
            && by_subscriber_counts.is_empty()
            && by_subscriber.is_empty()
            && by_id.is_empty()
    }
}

pub(super) type ObservationIndex = TypedObservationIndex<ModelId>;
pub(super) type GlobalObservationIndex = TypedObservationIndex<fret_runtime::LegacyGlobalId>;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(in crate::tree) struct ObservationIndexRecordStats {
    pub(super) edges_added: u32,
    pub(super) edges_removed: u32,
    pub(super) edges_mask_changed: u32,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(in crate::tree) struct ObservationIndexRemoveStats {
    pub(super) removed: bool,
    pub(super) edges: u32,
}

impl<K> TypedObservationIndex<K>
where
    K: Copy + Eq + std::hash::Hash,
{
    #[cfg(test)]
    pub(super) fn record_with_stats(
        &mut self,
        node: NodeId,
        observations: &[(K, Invalidation)],
    ) -> ObservationIndexRecordStats {
        self.record_node_for_subscriber_with_stats(
            node,
            ObservationSubscriber::node(node),
            observations,
        )
    }

    pub(super) fn record_node_for_subscriber(
        &mut self,
        node: NodeId,
        subscriber: ObservationSubscriber,
        observations: &[(K, Invalidation)],
    ) {
        let _ = self.record_node_for_subscriber_inner(node, subscriber, observations, false);
    }

    pub(super) fn record_node_for_subscriber_with_stats(
        &mut self,
        node: NodeId,
        subscriber: ObservationSubscriber,
        observations: &[(K, Invalidation)],
    ) -> ObservationIndexRecordStats {
        self.record_node_for_subscriber_inner(node, subscriber, observations, true)
    }

    fn record_node_for_subscriber_inner(
        &mut self,
        node: NodeId,
        subscriber: ObservationSubscriber,
        observations: &[(K, Invalidation)],
        collect_stats: bool,
    ) -> ObservationIndexRecordStats {
        let next_entries = observation_entries(observations);
        let prev = self.by_node.remove(&node);
        let prev_entries = prev
            .as_ref()
            .map(|record| record.entries.as_slice())
            .unwrap_or(&[]);

        if let Some(prev) = &prev {
            for (id, mask) in prev.entries.iter().copied() {
                self.apply_delta(prev.subscriber, id, mask, false);
            }
        }

        if !next_entries.is_empty() {
            for (id, mask) in next_entries.iter().copied() {
                self.apply_delta(subscriber, id, mask, true);
            }
            self.by_node.insert(
                node,
                SubscriberObservationRecord {
                    subscriber,
                    entries: next_entries.clone(),
                },
            );
        }

        if collect_stats {
            if prev
                .as_ref()
                .is_some_and(|record| record.subscriber != subscriber)
            {
                observation_subscriber_migration_stats(prev_entries, next_entries.as_slice())
            } else {
                observation_record_stats(prev_entries, next_entries.as_slice())
            }
        } else {
            ObservationIndexRecordStats::default()
        }
    }

    pub(super) fn remove_node(&mut self, node: NodeId) -> ObservationIndexRemoveStats {
        let Some(prev) = self.by_node.remove(&node) else {
            return ObservationIndexRemoveStats::default();
        };
        let edges = prev.entries.len().min(u32::MAX as usize) as u32;
        for (id, mask) in prev.entries.iter().copied() {
            self.apply_delta(prev.subscriber, id, mask, false);
        }
        ObservationIndexRemoveStats {
            removed: true,
            edges,
        }
    }

    pub(super) fn remove_boundary(&mut self, boundary: BoundaryId) -> ObservationIndexRemoveStats {
        let subscriber = ObservationSubscriber::boundary(boundary);
        let nodes: Vec<NodeId> = self
            .by_node
            .iter()
            .filter_map(|(&node, record)| (record.subscriber == subscriber).then_some(node))
            .collect();

        let mut stats = ObservationIndexRemoveStats::default();
        for node in nodes {
            let removed = self.remove_node(node);
            stats.removed |= removed.removed;
            stats.edges = stats.edges.saturating_add(removed.edges);
        }

        if !stats.removed
            && let Some(entries) = self.by_subscriber.get(&subscriber).cloned()
        {
            for (id, mask) in entries {
                self.apply_delta(subscriber, id, mask, false);
                stats.edges = stats.edges.saturating_add(1);
            }
            stats.removed = stats.edges > 0;
        }
        stats
    }

    fn apply_delta(
        &mut self,
        subscriber: ObservationSubscriber,
        id: K,
        mask: ObservationMask,
        add: bool,
    ) {
        let counts = self
            .by_subscriber_counts
            .entry(subscriber)
            .or_default()
            .entry(id)
            .or_default();
        if add {
            counts.add_mask(mask);
        } else {
            counts.remove_mask(mask);
        }
        let next = counts.mask();
        let empty = counts.is_empty();

        if empty {
            if let Some(ids) = self.by_subscriber_counts.get_mut(&subscriber) {
                ids.remove(&id);
                if ids.is_empty() {
                    self.by_subscriber_counts.remove(&subscriber);
                }
            }
            remove_id_from_subscriber(&mut self.by_subscriber, subscriber, &id);
            remove_subscriber_from_id(&mut self.by_id, id, subscriber);
        } else {
            upsert_subscriber_id(&mut self.by_subscriber, subscriber, id, next);
            self.by_id.entry(id).or_default().insert(subscriber, next);
        }
    }
}

impl UiTree {
    pub(in crate::tree) fn observation_subscriber_for_node(
        &mut self,
        node: NodeId,
    ) -> ObservationSubscriber {
        if self.view_cache_active()
            && let Some(root) = self.nearest_view_cache_root(node)
            && let Some(boundary) = self.ensure_view_boundary_state(root).map(|state| state.id)
        {
            return ObservationSubscriber::boundary(boundary);
        }
        ObservationSubscriber::node(node)
    }
}

fn observation_entries<K: Copy + PartialEq>(
    observations: &[(K, Invalidation)],
) -> Vec<(K, ObservationMask)> {
    let mut entries: Vec<(K, ObservationMask)> = Vec::with_capacity(observations.len());
    for &(id, inv) in observations {
        if let Some((_, mask)) = entries.iter_mut().find(|(entry, _)| *entry == id) {
            mask.add(inv);
        } else {
            let mut mask = ObservationMask::default();
            mask.add(inv);
            entries.push((id, mask));
        }
    }
    entries
}

fn upsert_subscriber_id<T: Copy + PartialEq>(
    by_subscriber: &mut HashMap<ObservationSubscriber, Vec<(T, ObservationMask)>>,
    subscriber: ObservationSubscriber,
    id: T,
    mask: ObservationMask,
) {
    let entries = by_subscriber.entry(subscriber).or_default();
    if let Some((_, existing)) = entries.iter_mut().find(|(existing, _)| *existing == id) {
        *existing = mask;
    } else {
        entries.push((id, mask));
    }
}

fn remove_id_from_subscriber<T: PartialEq>(
    by_subscriber: &mut HashMap<ObservationSubscriber, Vec<(T, ObservationMask)>>,
    subscriber: ObservationSubscriber,
    id: &T,
) {
    let remove_subscriber = if let Some(entries) = by_subscriber.get_mut(&subscriber) {
        entries.retain(|(entry_id, _)| entry_id != id);
        entries.is_empty()
    } else {
        false
    };
    if remove_subscriber {
        by_subscriber.remove(&subscriber);
    }
}

fn remove_subscriber_from_id<T: Eq + std::hash::Hash>(
    by_id: &mut HashMap<T, HashMap<ObservationSubscriber, ObservationMask>>,
    id: T,
    subscriber: ObservationSubscriber,
) {
    let remove_id = if let Some(subscribers) = by_id.get_mut(&id) {
        subscribers.remove(&subscriber);
        subscribers.is_empty()
    } else {
        false
    };
    if remove_id {
        by_id.remove(&id);
    }
}

fn observation_record_stats<T: PartialEq>(
    prev: &[(T, ObservationMask)],
    next: &[(T, ObservationMask)],
) -> ObservationIndexRecordStats {
    let mut edges_added = 0u32;
    let mut edges_removed = 0u32;
    let mut edges_mask_changed = 0u32;

    for (id, mask) in next {
        match prev.iter().find(|(prev_id, _)| prev_id == id) {
            Some((_, prev_mask)) if prev_mask != mask => {
                edges_mask_changed = edges_mask_changed.saturating_add(1);
            }
            Some(_) => {}
            None => edges_added = edges_added.saturating_add(1),
        }
    }

    for (id, _) in prev {
        if !next.iter().any(|(next_id, _)| next_id == id) {
            edges_removed = edges_removed.saturating_add(1);
        }
    }

    ObservationIndexRecordStats {
        edges_added,
        edges_removed,
        edges_mask_changed,
    }
}

fn observation_subscriber_migration_stats<T>(
    prev: &[(T, ObservationMask)],
    next: &[(T, ObservationMask)],
) -> ObservationIndexRecordStats {
    ObservationIndexRecordStats {
        edges_added: next.len().min(u32::MAX as usize) as u32,
        edges_removed: prev.len().min(u32::MAX as usize) as u32,
        edges_mask_changed: 0,
    }
}
