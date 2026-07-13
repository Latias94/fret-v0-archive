use std::collections::{HashMap, HashSet};

use crate::entity::EntityId;

use super::{ResourceDependency, ResourceId, ResourceSlotId, ScopeId};

#[derive(Default)]
pub(crate) struct ResourceDependencyGraph {
    by_entity: HashMap<EntityId, Vec<ResourceDependency>>,
    by_resource: HashMap<ResourceId, HashSet<EntityId>>,
    by_slot: HashMap<ResourceSlotId, HashSet<EntityId>>,
    by_scope: HashMap<ScopeId, HashSet<EntityId>>,
    rank: HashMap<EntityId, u64>,
    next_rank: u64,
}

impl ResourceDependencyGraph {
    pub(crate) fn replace(&mut self, entity: EntityId, dependencies: Vec<ResourceDependency>) {
        if self.by_entity.get(&entity) == Some(&dependencies) {
            return;
        }
        self.remove_indexes(entity);

        if dependencies.is_empty() {
            self.rank.remove(&entity);
            return;
        }
        self.rank.entry(entity).or_insert_with(|| {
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
                .insert(entity);
            if let Some(slot) = dependency.resolved_slot() {
                self.by_slot.entry(slot).or_default().insert(entity);
            }
            self.by_scope
                .entry(dependency.request_scope())
                .or_default()
                .insert(entity);
        }
        self.by_entity.insert(entity, dependencies);
    }

    pub(crate) fn remove(&mut self, entity: EntityId) {
        self.remove_indexes(entity);
        self.rank.remove(&entity);
    }

    pub(crate) fn candidates_for_resources(
        &self,
        resources: &HashSet<ResourceId>,
    ) -> Vec<(EntityId, Vec<ResourceDependency>)> {
        let entities = resources
            .iter()
            .filter_map(|resource| self.by_resource.get(resource))
            .flatten()
            .copied()
            .collect();
        self.candidates(entities, |dependency| {
            resources.contains(&dependency.resource_id())
        })
    }

    pub(crate) fn candidates_for_scopes(
        &self,
        scopes: &HashSet<ScopeId>,
    ) -> Vec<(EntityId, Vec<ResourceDependency>)> {
        let entities = scopes
            .iter()
            .filter_map(|scope| self.by_scope.get(scope))
            .flatten()
            .copied()
            .collect();
        self.candidates(entities, |dependency| {
            scopes.contains(&dependency.request_scope())
        })
    }

    pub(crate) fn candidates_for_slots(
        &self,
        slots: &HashSet<ResourceSlotId>,
    ) -> Vec<(EntityId, Vec<ResourceDependency>)> {
        let entities = slots
            .iter()
            .filter_map(|slot| self.by_slot.get(slot))
            .flatten()
            .copied()
            .collect();
        self.candidates(entities, |dependency| {
            dependency
                .resolved_slot()
                .is_some_and(|slot| slots.contains(&slot))
        })
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn is_empty(&self) -> bool {
        self.by_entity.is_empty()
    }

    fn candidates(
        &self,
        entities: HashSet<EntityId>,
        include: impl Fn(ResourceDependency) -> bool,
    ) -> Vec<(EntityId, Vec<ResourceDependency>)> {
        let mut entities: Vec<_> = entities.into_iter().collect();
        entities.sort_by_key(|entity| self.rank.get(entity).copied().unwrap_or(u64::MAX));
        entities
            .into_iter()
            .filter_map(|entity| {
                let dependencies: Vec<_> = self
                    .by_entity
                    .get(&entity)?
                    .iter()
                    .copied()
                    .filter(|dependency| include(*dependency))
                    .collect();
                (!dependencies.is_empty()).then_some((entity, dependencies))
            })
            .collect()
    }

    fn remove_indexes(&mut self, entity: EntityId) {
        let Some(previous) = self.by_entity.remove(&entity) else {
            return;
        };
        for dependency in previous {
            Self::remove_index_entity(&mut self.by_resource, dependency.resource_id(), entity);
            if let Some(slot) = dependency.resolved_slot() {
                Self::remove_index_entity(&mut self.by_slot, slot, entity);
            }
            Self::remove_index_entity(&mut self.by_scope, dependency.request_scope(), entity);
        }
    }

    fn remove_index_entity<K: Eq + std::hash::Hash + Copy>(
        index: &mut HashMap<K, HashSet<EntityId>>,
        key: K,
        entity: EntityId,
    ) {
        let empty = index.get_mut(&key).is_some_and(|entities| {
            entities.remove(&entity);
            entities.is_empty()
        });
        if empty {
            index.remove(&key);
        }
    }
}
