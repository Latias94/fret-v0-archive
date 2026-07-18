use std::collections::{HashMap, HashSet};

use crate::entity::EntityId;
use crate::window_publication::{ViewPlacementId, WindowPublicationId};

use super::{ResourceDependency, ResourceId, ResourceSlotId, ScopeId};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum ResourceDependencyConsumer {
    Entity(EntityId),
    ViewPlacement {
        publication: WindowPublicationId,
        placement: ViewPlacementId,
    },
}

#[derive(Default)]
pub(crate) struct ResourceDependencyGraph {
    by_consumer: HashMap<ResourceDependencyConsumer, Vec<ResourceDependency>>,
    by_resource: HashMap<ResourceId, HashSet<ResourceDependencyConsumer>>,
    by_slot: HashMap<ResourceSlotId, HashSet<ResourceDependencyConsumer>>,
    by_scope: HashMap<ScopeId, HashSet<ResourceDependencyConsumer>>,
    rank: HashMap<ResourceDependencyConsumer, u64>,
    next_rank: u64,
}

impl ResourceDependencyGraph {
    pub(crate) fn replace(&mut self, entity: EntityId, dependencies: Vec<ResourceDependency>) {
        self.replace_consumer(ResourceDependencyConsumer::Entity(entity), dependencies);
    }

    pub(crate) fn replace_view_placement(
        &mut self,
        publication: WindowPublicationId,
        placement: ViewPlacementId,
        dependencies: Vec<ResourceDependency>,
    ) {
        self.replace_consumer(
            ResourceDependencyConsumer::ViewPlacement {
                publication,
                placement,
            },
            dependencies,
        );
    }

    fn replace_consumer(
        &mut self,
        consumer: ResourceDependencyConsumer,
        dependencies: Vec<ResourceDependency>,
    ) {
        if self.by_consumer.get(&consumer) == Some(&dependencies) {
            return;
        }
        self.remove_indexes(consumer);

        if dependencies.is_empty() {
            self.rank.remove(&consumer);
            return;
        }
        self.rank.entry(consumer).or_insert_with(|| {
            let rank = self.next_rank;
            self.next_rank = self
                .next_rank
                .checked_add(1)
                .expect("Resource dependency rank overflow requires process restart");
            rank
        });
        for dependency in &dependencies {
            self.by_resource
                .entry(dependency.resource_id())
                .or_default()
                .insert(consumer);
            if let Some(slot) = dependency.resolved_slot() {
                self.by_slot.entry(slot).or_default().insert(consumer);
            }
            self.by_scope
                .entry(dependency.request_scope())
                .or_default()
                .insert(consumer);
        }
        self.by_consumer.insert(consumer, dependencies);
    }

    pub(crate) fn remove(&mut self, entity: EntityId) {
        self.remove_consumer(ResourceDependencyConsumer::Entity(entity));
    }

    pub(crate) fn remove_publication(&mut self, publication: WindowPublicationId) {
        let consumers: Vec<_> = self
            .by_consumer
            .keys()
            .copied()
            .filter(|consumer| {
                matches!(
                    consumer,
                    ResourceDependencyConsumer::ViewPlacement {
                        publication: current,
                        ..
                    } if *current == publication
                )
            })
            .collect();
        for consumer in consumers {
            self.remove_consumer(consumer);
        }
    }

    fn remove_consumer(&mut self, consumer: ResourceDependencyConsumer) {
        self.remove_indexes(consumer);
        self.rank.remove(&consumer);
    }

    pub(crate) fn candidates_for_resources(
        &self,
        resources: &HashSet<ResourceId>,
    ) -> Vec<(ResourceDependencyConsumer, Vec<ResourceDependency>)> {
        let consumers = resources
            .iter()
            .filter_map(|resource| self.by_resource.get(resource))
            .flatten()
            .copied()
            .collect();
        self.candidates(consumers, |dependency| {
            resources.contains(&dependency.resource_id())
        })
    }

    pub(crate) fn candidates_for_scopes(
        &self,
        scopes: &HashSet<ScopeId>,
    ) -> Vec<(ResourceDependencyConsumer, Vec<ResourceDependency>)> {
        let consumers = scopes
            .iter()
            .filter_map(|scope| self.by_scope.get(scope))
            .flatten()
            .copied()
            .collect();
        self.candidates(consumers, |dependency| {
            scopes.contains(&dependency.request_scope())
        })
    }

    pub(crate) fn candidates_for_slots(
        &self,
        slots: &HashSet<ResourceSlotId>,
    ) -> Vec<(ResourceDependencyConsumer, Vec<ResourceDependency>)> {
        let consumers = slots
            .iter()
            .filter_map(|slot| self.by_slot.get(slot))
            .flatten()
            .copied()
            .collect();
        self.candidates(consumers, |dependency| {
            dependency
                .resolved_slot()
                .is_some_and(|slot| slots.contains(&slot))
        })
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn is_empty(&self) -> bool {
        self.by_consumer.is_empty()
    }

    fn candidates(
        &self,
        consumers: HashSet<ResourceDependencyConsumer>,
        include: impl Fn(ResourceDependency) -> bool,
    ) -> Vec<(ResourceDependencyConsumer, Vec<ResourceDependency>)> {
        let mut consumers: Vec<_> = consumers.into_iter().collect();
        consumers.sort_by_key(|consumer| self.rank.get(consumer).copied().unwrap_or(u64::MAX));
        consumers
            .into_iter()
            .filter_map(|consumer| {
                let dependencies: Vec<_> = self
                    .by_consumer
                    .get(&consumer)?
                    .iter()
                    .copied()
                    .filter(|dependency| include(*dependency))
                    .collect();
                (!dependencies.is_empty()).then_some((consumer, dependencies))
            })
            .collect()
    }

    fn remove_indexes(&mut self, consumer: ResourceDependencyConsumer) {
        let Some(previous) = self.by_consumer.remove(&consumer) else {
            return;
        };
        for dependency in previous {
            Self::remove_index_consumer(&mut self.by_resource, dependency.resource_id(), consumer);
            if let Some(slot) = dependency.resolved_slot() {
                Self::remove_index_consumer(&mut self.by_slot, slot, consumer);
            }
            Self::remove_index_consumer(&mut self.by_scope, dependency.request_scope(), consumer);
        }
    }

    fn remove_index_consumer<K: Eq + std::hash::Hash + Copy>(
        index: &mut HashMap<K, HashSet<ResourceDependencyConsumer>>,
        key: K,
        consumer: ResourceDependencyConsumer,
    ) {
        let empty = index.get_mut(&key).is_some_and(|consumers| {
            consumers.remove(&consumer);
            consumers.is_empty()
        });
        if empty {
            index.remove(&key);
        }
    }
}
