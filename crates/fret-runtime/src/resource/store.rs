use std::any::{Any, TypeId};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use slotmap::SlotMap;

use crate::census::CarrierId;
use crate::code_epoch::CodeEpoch;
use crate::owner::{CodeOrigin, OwnerId, RuntimeId};

use super::{
    Resource, ResourceError, ResourceId, ResourceMigrationSourcePlan, ResourceMigrationTarget,
    ResourceProviderAuthority, ResourceRetention, ResourceScopes, ResourceSnapshotScope, ScopeId,
    ScopeKind,
};

slotmap::new_key_type! {
    struct ResourceSlotKey;
}

/// Runtime-scoped generational identity for one exact Resource provider slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ResourceSlotId {
    runtime: RuntimeId,
    slot: ResourceSlotKey,
}

impl ResourceSlotId {
    fn new(runtime: RuntimeId, slot: ResourceSlotKey) -> Self {
        Self { runtime, slot }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OwnedResourceDescriptor {
    pub(crate) id: ResourceId,
    pub(crate) diagnostic_name: Arc<str>,
    pub(crate) schema_name: Arc<str>,
    pub(crate) schema_version: u32,
    pub(crate) scopes: ResourceScopes,
    pub(crate) retention: ResourceRetention,
    pub(crate) provider: ResourceProviderAuthority,
}

impl OwnedResourceDescriptor {
    pub(crate) fn from_resource<T>(resource: Resource<T>) -> Self {
        Self {
            id: resource.id(),
            diagnostic_name: Arc::from(resource.diagnostic_name()),
            schema_name: Arc::from(resource.schema().name()),
            schema_version: resource.schema().version(),
            scopes: resource.scopes(),
            retention: resource.retention(),
            provider: resource.provider_authority(),
        }
    }

    pub(crate) fn validate_provider_authority(
        &self,
        actual: ResourceProviderAuthority,
    ) -> Result<(), ResourceError> {
        if self.provider == actual {
            Ok(())
        } else {
            Err(ResourceError::ProviderAuthorityMismatch {
                resource: self.id,
                expected: self.provider,
                actual,
            })
        }
    }

    fn matches_resource<T>(&self, resource: Resource<T>) -> bool {
        self.id == resource.id()
            && self.diagnostic_name.as_ref() == resource.diagnostic_name()
            && self.schema_name.as_ref() == resource.schema().name()
            && self.schema_version == resource.schema().version()
            && self.scopes == resource.scopes()
            && self.retention == resource.retention()
            && self.provider == resource.provider_authority()
    }
}

pub(crate) struct ErasedResourceInsert<'a> {
    pub(crate) scope: ScopeId,
    pub(crate) kind: ScopeKind,
    pub(crate) descriptor: &'a OwnedResourceDescriptor,
    pub(crate) type_id: TypeId,
    pub(crate) actual_provider: ResourceProviderAuthority,
}

pub(crate) struct ErasedResourceDeclaration<'a> {
    pub(crate) descriptor: &'a OwnedResourceDescriptor,
    pub(crate) type_id: TypeId,
    pub(crate) actual_provider: ResourceProviderAuthority,
}

struct ErasedResourceInsertion {
    descriptor: OwnedResourceDescriptor,
    type_id: TypeId,
    origin: CodeOrigin,
    value: Box<dyn Any>,
    carrier: CarrierId,
    announced: bool,
}

struct DeclarationRecord {
    descriptor: OwnedResourceDescriptor,
    type_id: TypeId,
    providers: usize,
}

struct StoredResource {
    descriptor: OwnedResourceDescriptor,
    type_id: TypeId,
    scope: ScopeId,
    origin: CodeOrigin,
    revision: u64,
    value: Option<Box<dyn Any>>,
    carrier: CarrierId,
    poisoned: bool,
    announced: bool,
}

#[derive(Clone, Copy)]
struct PendingResourceChange {
    resource: ResourceId,
    scope: ScopeId,
    revision: u64,
}

pub(crate) struct TakenResource<T> {
    pub(crate) slot: ResourceSlotId,
    pub(crate) origin: CodeOrigin,
    pub(crate) value: Box<T>,
    pub(crate) carrier: CarrierId,
}

pub(crate) struct RemovedResource {
    pub(crate) slot: ResourceSlotId,
    pub(crate) scope: ScopeId,
    pub(crate) origin: CodeOrigin,
    pub(crate) value: Box<dyn Any>,
    pub(crate) carrier: CarrierId,
    pub(crate) announced: bool,
}

pub(crate) struct RemovedTakenResource {
    pub(crate) slot: ResourceSlotId,
    pub(crate) scope: ScopeId,
    pub(crate) origin: CodeOrigin,
    pub(crate) descriptor: OwnedResourceDescriptor,
    pub(crate) carrier: CarrierId,
}

/// One exact typed Resource value temporarily removed for pre-close migration encoding.
///
/// The slot record and every index stay live while this value is out. Restoring it unchanged is
/// therefore a reversible operation that does not publish a Resource change or advance revision.
#[cfg_attr(
    not(test),
    allow(dead_code, reason = "used by the staged U9a migration transaction")
)]
pub(crate) struct TakenErasedResource {
    pub(crate) slot: ResourceSlotId,
    pub(crate) scope: ScopeId,
    pub(crate) origin: CodeOrigin,
    pub(crate) revision: u64,
    pub(crate) descriptor: OwnedResourceDescriptor,
    pub(crate) type_id: TypeId,
    pub(crate) value: Box<dyn Any>,
    pub(crate) carrier: CarrierId,
}

impl std::fmt::Debug for TakenErasedResource {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("TakenErasedResource")
            .field("slot", &self.slot)
            .field("scope", &self.scope)
            .field("origin", &self.origin)
            .field("revision", &self.revision)
            .field("descriptor", &self.descriptor)
            .field("type_id", &self.type_id)
            .field("carrier", &self.carrier)
            .finish_non_exhaustive()
    }
}

#[cfg_attr(
    not(test),
    allow(dead_code, reason = "used by the staged U9a migration transaction")
)]
pub(crate) struct RestoreErasedResourceError {
    pub(crate) error: ResourceError,
    pub(crate) taken: TakenErasedResource,
}

impl std::fmt::Debug for RestoreErasedResourceError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RestoreErasedResourceError")
            .field("error", &self.error)
            .field("taken", &self.taken)
            .finish()
    }
}

type FinishedResourceSnapshot<T> = (RemovedTakenResource, Box<T>);
type FinishResourceSnapshotError<T> = Box<(ResourceError, TakenResource<T>)>;

pub(crate) enum RestoreResourceError<T> {
    Unrestored {
        error: ResourceError,
        taken: Box<TakenResource<T>>,
    },
    RestoredPoisoned {
        error: ResourceError,
        origin: CodeOrigin,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ResourceRestoreDisposition {
    Unchanged,
    Changed,
    Poisoned,
}

pub(crate) struct ResourceStore {
    runtime: RuntimeId,
    #[cfg_attr(not(test), allow(dead_code))]
    epoch: CodeEpoch,
    entries: SlotMap<ResourceSlotKey, StoredResource>,
    by_binding: HashMap<(ScopeId, ResourceId), ResourceSlotKey>,
    by_scope: HashMap<ScopeId, BTreeSet<ResourceSlotKey>>,
    by_owner: HashMap<OwnerId, BTreeSet<ResourceSlotKey>>,
    declarations: HashMap<ResourceId, DeclarationRecord>,
    changed_order: Vec<ResourceSlotId>,
    changed: HashMap<ResourceSlotId, PendingResourceChange>,
}

impl ResourceStore {
    pub(crate) fn new(runtime: RuntimeId, epoch: CodeEpoch) -> Self {
        Self {
            runtime,
            epoch,
            entries: SlotMap::with_key(),
            by_binding: HashMap::new(),
            by_scope: HashMap::new(),
            by_owner: HashMap::new(),
            declarations: HashMap::new(),
            changed_order: Vec::new(),
            changed: HashMap::new(),
        }
    }

    pub(crate) fn active_transaction_count(&self) -> usize {
        self.entries
            .values()
            .filter(|entry| entry.value.is_none())
            .count()
    }

    pub(crate) fn declaration_contract(
        &self,
        resource: ResourceId,
    ) -> Option<(&OwnedResourceDescriptor, TypeId)> {
        self.declarations
            .get(&resource)
            .map(|declaration| (&declaration.descriptor, declaration.type_id))
    }

    pub(crate) fn validate_insert<T: 'static>(
        &self,
        scope: ScopeId,
        kind: ScopeKind,
        resource: Resource<T>,
    ) -> Result<(), ResourceError> {
        resource.validate()?;
        if !resource.scopes().allows(kind) {
            return Err(ResourceError::ScopeNotAllowed {
                resource: resource.id(),
                scope,
                kind,
            });
        }
        if self.by_binding.contains_key(&(scope, resource.id())) {
            return Err(ResourceError::DuplicateProvider {
                resource: resource.id(),
                scope,
            });
        }
        self.validate_declaration(resource)
    }

    pub(crate) fn validate_extension_batch(
        &self,
        departing_owners: &HashSet<OwnerId>,
        inserts: &[ErasedResourceInsert<'_>],
    ) -> Result<(), ResourceError> {
        let mut staged_bindings = HashSet::new();
        let mut staged_declarations: HashMap<ResourceId, (&OwnedResourceDescriptor, TypeId)> =
            HashMap::new();
        for insert in inserts {
            let descriptor = insert.descriptor;
            if descriptor.id.is_nil()
                || descriptor.diagnostic_name.trim().is_empty()
                || descriptor.schema_name.trim().is_empty()
                || descriptor.schema_version == 0
                || descriptor.scopes.is_empty()
                || !descriptor.provider.is_valid()
            {
                return Err(ResourceError::InvalidDeclaration {
                    resource: descriptor.id,
                });
            }
            descriptor.validate_provider_authority(insert.actual_provider)?;
            if !descriptor.scopes.allows(insert.kind) {
                return Err(ResourceError::ScopeNotAllowed {
                    resource: descriptor.id,
                    scope: insert.scope,
                    kind: insert.kind,
                });
            }
            if !staged_bindings.insert((insert.scope, descriptor.id)) {
                return Err(ResourceError::DuplicateProvider {
                    resource: descriptor.id,
                    scope: insert.scope,
                });
            }
            if let Some((existing, existing_type)) =
                staged_declarations.insert(descriptor.id, (descriptor, insert.type_id))
                && (existing != descriptor || existing_type != insert.type_id)
            {
                return Err(ResourceError::DeclarationConflict {
                    resource: descriptor.id,
                });
            }
            if let Some(slot) = self.by_binding.get(&(insert.scope, descriptor.id)) {
                let entry = self
                    .entries
                    .get(*slot)
                    .expect("a Resource binding index must reference a live entry");
                if !departing_owners.contains(&entry.origin.owner()) {
                    return Err(ResourceError::DuplicateProvider {
                        resource: descriptor.id,
                        scope: insert.scope,
                    });
                }
            }
            let live_outside_departing = self.entries.values().any(|entry| {
                entry.descriptor.id == descriptor.id
                    && !departing_owners.contains(&entry.origin.owner())
            });
            if live_outside_departing
                && let Some(existing) = self.declarations.get(&descriptor.id)
                && (existing.descriptor != *descriptor || existing.type_id != insert.type_id)
            {
                return Err(ResourceError::DeclarationConflict {
                    resource: descriptor.id,
                });
            }
        }
        Ok(())
    }

    pub(crate) fn validate_extension_declarations(
        &self,
        departing_owners: &HashSet<OwnerId>,
        declarations: &[ErasedResourceDeclaration<'_>],
    ) -> Result<(), ResourceError> {
        let mut staged: HashMap<ResourceId, (&OwnedResourceDescriptor, TypeId)> = HashMap::new();
        for declaration in declarations {
            let descriptor = declaration.descriptor;
            if descriptor.id.is_nil()
                || descriptor.diagnostic_name.trim().is_empty()
                || descriptor.schema_name.trim().is_empty()
                || descriptor.schema_version == 0
                || descriptor.scopes.is_empty()
                || !descriptor.provider.is_valid()
            {
                return Err(ResourceError::InvalidDeclaration {
                    resource: descriptor.id,
                });
            }
            descriptor.validate_provider_authority(declaration.actual_provider)?;
            if let Some((existing, existing_type)) =
                staged.insert(descriptor.id, (descriptor, declaration.type_id))
                && (existing != descriptor || existing_type != declaration.type_id)
            {
                return Err(ResourceError::DeclarationConflict {
                    resource: descriptor.id,
                });
            }
            let live_outside_departing = self.entries.values().any(|entry| {
                entry.descriptor.id == descriptor.id
                    && !departing_owners.contains(&entry.origin.owner())
            });
            if live_outside_departing
                && let Some(existing) = self.declarations.get(&descriptor.id)
                && (existing.descriptor != *descriptor || existing.type_id != declaration.type_id)
            {
                return Err(ResourceError::DeclarationConflict {
                    resource: descriptor.id,
                });
            }
        }
        Ok(())
    }

    pub(crate) fn insert<T: 'static>(
        &mut self,
        scope: ScopeId,
        resource: Resource<T>,
        origin: CodeOrigin,
        value: T,
        carrier: CarrierId,
    ) -> ResourceSlotId {
        let descriptor = OwnedResourceDescriptor::from_resource(resource);
        self.assert_insert_compatible(scope, &descriptor, TypeId::of::<T>());
        match self.declarations.get_mut(&resource.id()) {
            Some(declaration) if declaration.providers == 0 => {
                declaration.descriptor = descriptor.clone();
                declaration.type_id = TypeId::of::<T>();
                declaration.providers = 1;
            }
            Some(declaration) => declaration.providers += 1,
            None => {
                self.declarations.insert(
                    resource.id(),
                    DeclarationRecord {
                        descriptor: descriptor.clone(),
                        type_id: TypeId::of::<T>(),
                        providers: 1,
                    },
                );
            }
        }
        let slot = self.entries.insert(StoredResource {
            descriptor,
            type_id: TypeId::of::<T>(),
            scope,
            origin,
            revision: 1,
            value: Some(Box::new(value)),
            carrier,
            poisoned: false,
            announced: true,
        });
        self.by_binding.insert((scope, resource.id()), slot);
        self.by_scope.entry(scope).or_default().insert(slot);
        self.by_owner
            .entry(origin.owner())
            .or_default()
            .insert(slot);
        let id = ResourceSlotId::new(self.runtime, slot);
        self.mark_changed(id, resource.id(), scope, 1);
        id
    }

    pub(crate) fn insert_unannounced<T: 'static>(
        &mut self,
        scope: ScopeId,
        resource: Resource<T>,
        origin: CodeOrigin,
        value: T,
        carrier: CarrierId,
    ) -> ResourceSlotId {
        self.insert_erased_unannounced(
            scope,
            OwnedResourceDescriptor::from_resource(resource),
            TypeId::of::<T>(),
            origin,
            Box::new(value),
            carrier,
        )
    }

    pub(crate) fn insert_erased(
        &mut self,
        scope: ScopeId,
        descriptor: OwnedResourceDescriptor,
        type_id: TypeId,
        origin: CodeOrigin,
        value: Box<dyn Any>,
        carrier: CarrierId,
    ) -> ResourceSlotId {
        self.insert_erased_with_announcement(
            scope,
            ErasedResourceInsertion {
                descriptor,
                type_id,
                origin,
                value,
                carrier,
                announced: true,
            },
        )
    }

    pub(crate) fn insert_erased_unannounced(
        &mut self,
        scope: ScopeId,
        descriptor: OwnedResourceDescriptor,
        type_id: TypeId,
        origin: CodeOrigin,
        value: Box<dyn Any>,
        carrier: CarrierId,
    ) -> ResourceSlotId {
        self.insert_erased_with_announcement(
            scope,
            ErasedResourceInsertion {
                descriptor,
                type_id,
                origin,
                value,
                carrier,
                announced: false,
            },
        )
    }

    fn insert_erased_with_announcement(
        &mut self,
        scope: ScopeId,
        insertion: ErasedResourceInsertion,
    ) -> ResourceSlotId {
        let ErasedResourceInsertion {
            descriptor,
            type_id,
            origin,
            value,
            carrier,
            announced,
        } = insertion;
        self.assert_insert_compatible(scope, &descriptor, type_id);
        match self.declarations.get_mut(&descriptor.id) {
            Some(declaration) if declaration.providers == 0 => {
                declaration.descriptor = descriptor.clone();
                declaration.type_id = type_id;
                declaration.providers = 1;
            }
            Some(declaration) => declaration.providers += 1,
            None => {
                self.declarations.insert(
                    descriptor.id,
                    DeclarationRecord {
                        descriptor: descriptor.clone(),
                        type_id,
                        providers: 1,
                    },
                );
            }
        }
        let resource = descriptor.id;
        let slot = self.entries.insert(StoredResource {
            descriptor,
            type_id,
            scope,
            origin,
            revision: 1,
            value: Some(value),
            carrier,
            poisoned: false,
            announced,
        });
        self.by_binding.insert((scope, resource), slot);
        self.by_scope.entry(scope).or_default().insert(slot);
        self.by_owner
            .entry(origin.owner())
            .or_default()
            .insert(slot);
        let id = ResourceSlotId::new(self.runtime, slot);
        if announced {
            self.mark_changed(id, resource, scope, 1);
        }
        id
    }

    pub(crate) fn announce_scope(&mut self, scope: ScopeId) -> Vec<(ResourceSlotId, ResourceId)> {
        let slots = self
            .by_scope
            .get(&scope)
            .into_iter()
            .flatten()
            .copied()
            .collect::<Vec<_>>();
        let mut announced = Vec::new();
        for slot in slots {
            let id = ResourceSlotId::new(self.runtime, slot);
            let Some(entry) = self.entries.get_mut(slot) else {
                continue;
            };
            if entry.announced {
                continue;
            }
            entry.announced = true;
            let resource = entry.descriptor.id;
            let revision = entry.revision;
            self.mark_changed(id, resource, scope, revision);
            announced.push((id, resource));
        }
        announced
    }

    pub(crate) fn commit_unannounced(&mut self, slot: ResourceSlotId) -> Result<(), ResourceError> {
        let (resource, scope, revision) = {
            let entry = self.entry_mut(slot)?;
            if entry.announced {
                return Ok(());
            }
            entry.announced = true;
            (entry.descriptor.id, entry.scope, entry.revision)
        };
        self.mark_changed(slot, resource, scope, revision);
        Ok(())
    }

    pub(crate) fn resolve<T: 'static>(
        &self,
        chain: &[ScopeId],
        resource: Resource<T>,
    ) -> Result<Option<ResourceSlotId>, ResourceError> {
        resource.validate()?;
        self.validate_declaration(resource)?;
        Ok(self.resolve_untyped(chain, resource.id()))
    }

    pub(crate) fn resolve_untyped(
        &self,
        chain: &[ScopeId],
        resource: ResourceId,
    ) -> Option<ResourceSlotId> {
        chain.iter().find_map(|scope| {
            self.by_binding
                .get(&(*scope, resource))
                .copied()
                .map(|slot| ResourceSlotId::new(self.runtime, slot))
        })
    }

    pub(crate) fn exact_slot<T: 'static>(
        &self,
        scope: ScopeId,
        resource: Resource<T>,
    ) -> Result<ResourceSlotId, ResourceError> {
        resource.validate()?;
        self.validate_declaration(resource)?;
        self.by_binding
            .get(&(scope, resource.id()))
            .copied()
            .map(|slot| ResourceSlotId::new(self.runtime, slot))
            .ok_or(ResourceError::NotProvided {
                resource: resource.id(),
                scope,
            })
    }

    pub(crate) fn prepare_migration_source(
        &self,
        scope: ScopeId,
        expected_origin: CodeOrigin,
        expected_descriptor: &OwnedResourceDescriptor,
        source_scope: ResourceSnapshotScope,
    ) -> Result<ResourceMigrationSourcePlan, ResourceError> {
        let resource = expected_descriptor.id;
        let slot = self
            .by_binding
            .get(&(scope, resource))
            .copied()
            .map(|slot| ResourceSlotId::new(self.runtime, slot))
            .ok_or(ResourceError::NotProvided { resource, scope })?;
        let entry = self.entry(slot)?;
        if entry.poisoned {
            return Err(ResourceError::PoisonedSlot { slot });
        }
        if entry.value.is_none() {
            return Err(ResourceError::Busy { slot });
        }
        if entry.scope != scope || entry.origin != expected_origin {
            return Err(ResourceError::StaleSlot { slot });
        }
        if &entry.descriptor != expected_descriptor {
            return Err(ResourceError::DeclarationConflict { resource });
        }
        Ok(ResourceMigrationSourcePlan {
            slot,
            origin: entry.origin,
            revision: entry.revision,
            descriptor: entry.descriptor.clone(),
            type_id: entry.type_id,
            source_scope,
            target: ResourceMigrationTarget::new(scope, resource),
        })
    }

    pub(crate) fn take<T: 'static>(
        &mut self,
        slot: ResourceSlotId,
        resource: Resource<T>,
    ) -> Result<TakenResource<T>, ResourceError> {
        let entry = self.entry_mut(slot)?;
        Self::validate_entry_type(entry, resource)?;
        Self::take_entry(entry, slot, resource.id())
    }

    pub(crate) fn take_slot<T: 'static>(
        &mut self,
        slot: ResourceSlotId,
        resource: ResourceId,
    ) -> Result<TakenResource<T>, ResourceError> {
        let entry = self.entry_mut(slot)?;
        if entry.descriptor.id != resource || entry.type_id != TypeId::of::<T>() {
            return Err(ResourceError::TypeMismatch { resource });
        }
        Self::take_entry(entry, slot, resource)
    }

    #[cfg_attr(
        not(test),
        allow(dead_code, reason = "used by the staged U9a migration transaction")
    )]
    pub(crate) fn take_erased_for_migration(
        &mut self,
        source: &ResourceMigrationSourcePlan,
    ) -> Result<TakenErasedResource, ResourceError> {
        let entry = self.entry_mut(source.slot)?;
        if entry.poisoned {
            return Err(ResourceError::PoisonedSlot { slot: source.slot });
        }
        if entry.scope != source.target.scope
            || entry.descriptor.id != source.target.resource
            || entry.origin != source.origin
            || entry.revision != source.revision
            || entry.type_id != source.type_id
        {
            return Err(ResourceError::StaleSlot { slot: source.slot });
        }
        if entry.descriptor != source.descriptor {
            return Err(ResourceError::DeclarationConflict {
                resource: source.target.resource,
            });
        }
        let value = entry
            .value
            .take()
            .ok_or(ResourceError::Busy { slot: source.slot })?;
        Ok(TakenErasedResource {
            slot: source.slot,
            scope: entry.scope,
            origin: entry.origin,
            revision: entry.revision,
            descriptor: entry.descriptor.clone(),
            type_id: entry.type_id,
            value,
            carrier: entry.carrier,
        })
    }

    fn take_entry<T: 'static>(
        entry: &mut StoredResource,
        slot: ResourceSlotId,
        resource: ResourceId,
    ) -> Result<TakenResource<T>, ResourceError> {
        if entry.poisoned {
            return Err(ResourceError::PoisonedSlot { slot });
        }
        let value = entry.value.take().ok_or(ResourceError::Busy { slot })?;
        let value = match value.downcast::<T>() {
            Ok(value) => value,
            Err(value) => {
                entry.value = Some(value);
                return Err(ResourceError::TypeMismatch { resource });
            }
        };
        Ok(TakenResource {
            slot,
            origin: entry.origin,
            value,
            carrier: entry.carrier,
        })
    }

    pub(crate) fn retention(
        &self,
        slot: ResourceSlotId,
    ) -> Result<ResourceRetention, ResourceError> {
        self.entry(slot).map(|entry| entry.descriptor.retention)
    }

    pub(crate) fn restore<T: 'static>(
        &mut self,
        taken: TakenResource<T>,
        disposition: ResourceRestoreDisposition,
    ) -> Result<u64, RestoreResourceError<T>> {
        let slot = taken.slot;
        let Some(entry) = self.entry_mut_opt(slot) else {
            return Err(RestoreResourceError::Unrestored {
                error: ResourceError::StaleSlot { slot },
                taken: Box::new(taken),
            });
        };
        if entry.value.is_some() {
            return Err(RestoreResourceError::Unrestored {
                error: ResourceError::Busy { slot },
                taken: Box::new(taken),
            });
        }
        if disposition == ResourceRestoreDisposition::Poisoned {
            entry.poisoned = true;
        }
        if disposition == ResourceRestoreDisposition::Changed {
            let Some(revision) = entry.revision.checked_add(1) else {
                entry.poisoned = true;
                entry.value = Some(taken.value);
                return Err(RestoreResourceError::RestoredPoisoned {
                    error: ResourceError::RevisionOverflow { slot },
                    origin: taken.origin,
                });
            };
            entry.revision = revision;
        }
        entry.value = Some(taken.value);
        let revision = entry.revision;
        let resource = entry.descriptor.id;
        let scope = entry.scope;
        if disposition == ResourceRestoreDisposition::Changed {
            self.mark_changed(slot, resource, scope, revision);
        }
        Ok(revision)
    }

    #[cfg_attr(
        not(test),
        allow(dead_code, reason = "used by the staged U9a migration transaction")
    )]
    pub(crate) fn restore_erased_after_migration(
        &mut self,
        taken: TakenErasedResource,
    ) -> Result<(), Box<RestoreErasedResourceError>> {
        let slot = taken.slot;
        let Some(entry) = self.entry_mut_opt(slot) else {
            return Err(Box::new(RestoreErasedResourceError {
                error: ResourceError::StaleSlot { slot },
                taken,
            }));
        };
        if entry.value.is_some() {
            return Err(Box::new(RestoreErasedResourceError {
                error: ResourceError::Busy { slot },
                taken,
            }));
        }
        if entry.poisoned
            || entry.scope != taken.scope
            || entry.origin != taken.origin
            || entry.revision != taken.revision
            || entry.descriptor != taken.descriptor
            || entry.type_id != taken.type_id
            || entry.carrier != taken.carrier
        {
            return Err(Box::new(RestoreErasedResourceError {
                error: ResourceError::StaleSlot { slot },
                taken,
            }));
        }
        entry.value = Some(taken.value);
        Ok(())
    }

    pub(crate) fn finish_snapshot<T: 'static>(
        &mut self,
        taken: TakenResource<T>,
    ) -> Result<FinishedResourceSnapshot<T>, FinishResourceSnapshotError<T>> {
        let slot = taken.slot;
        let Some(entry) = self.entry_opt(slot) else {
            return Err(Box::new((ResourceError::StaleSlot { slot }, taken)));
        };
        if entry.value.is_some() {
            return Err(Box::new((ResourceError::Busy { slot }, taken)));
        }
        let removed = self
            .remove_taken_slot_record(slot)
            .expect("validated taken Resource slot must remain live");
        Ok((
            RemovedTakenResource {
                slot,
                scope: removed.scope,
                origin: removed.origin,
                descriptor: removed.descriptor,
                carrier: removed.carrier,
            },
            taken.value,
        ))
    }

    pub(crate) fn remove_slot<T: 'static>(
        &mut self,
        slot: ResourceSlotId,
        resource: Resource<T>,
    ) -> Result<RemovedResource, ResourceError> {
        let entry = self.entry(slot)?;
        Self::validate_entry_type(entry, resource)?;
        if entry.value.is_none() {
            return Err(ResourceError::Busy { slot });
        }
        self.remove_slot_record(slot)
            .ok_or(ResourceError::StaleSlot { slot })
    }

    pub(crate) fn remove_scopes(
        &mut self,
        scopes: &[ScopeId],
    ) -> Result<Vec<RemovedResource>, ResourceError> {
        let slots =
            self.collect_indexed_slots(scopes.iter().filter_map(|scope| self.by_scope.get(scope)))?;
        Ok(slots
            .into_iter()
            .filter_map(|slot| self.remove_slot_record(slot))
            .collect())
    }

    pub(crate) fn validate_remove_scopes_and_owners(
        &self,
        scopes: &[ScopeId],
        owners: &[OwnerId],
    ) -> Result<(), ResourceError> {
        self.collect_indexed_slots(
            scopes
                .iter()
                .filter_map(|scope| self.by_scope.get(scope))
                .chain(owners.iter().filter_map(|owner| self.by_owner.get(owner))),
        )?;
        Ok(())
    }

    pub(crate) fn provider_owners_for_scopes(
        &self,
        scopes: &[ScopeId],
    ) -> Result<Vec<OwnerId>, ResourceError> {
        let slots =
            self.collect_indexed_slots(scopes.iter().filter_map(|scope| self.by_scope.get(scope)))?;
        let mut seen = HashSet::new();
        let mut owners = Vec::new();
        for slot in slots {
            let owner = self.entry(slot)?.origin.owner();
            if seen.insert(owner) {
                owners.push(owner);
            }
        }
        Ok(owners)
    }

    pub(crate) fn remove_owners(
        &mut self,
        owners: &[OwnerId],
    ) -> Result<Vec<RemovedResource>, ResourceError> {
        let slots =
            self.collect_indexed_slots(owners.iter().filter_map(|owner| self.by_owner.get(owner)))?;
        Ok(slots
            .into_iter()
            .filter_map(|slot| self.remove_slot_record(slot))
            .collect())
    }

    pub(crate) fn carrier_ids_for_owners(
        &self,
        owners: &[OwnerId],
    ) -> Result<Vec<CarrierId>, ResourceError> {
        self.collect_indexed_slots(owners.iter().filter_map(|owner| self.by_owner.get(owner)))?
            .into_iter()
            .map(|slot| self.entry(slot).map(|entry| entry.carrier))
            .collect()
    }

    pub(crate) fn remove_all(&mut self) -> Vec<RemovedResource> {
        let slots: Vec<_> = self.entries.keys().collect();
        slots
            .into_iter()
            .filter_map(|slot| self.remove_slot_record(ResourceSlotId::new(self.runtime, slot)))
            .collect()
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn can_advance_epoch(&self, current: CodeEpoch) -> bool {
        self.epoch == current && self.entries.is_empty()
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn advance_epoch(&mut self, current: CodeEpoch, next: CodeEpoch) {
        assert!(
            self.can_advance_epoch(current),
            "typed Resource slots must be empty before advancing their TypeId index"
        );
        debug_assert!(self.by_binding.is_empty());
        debug_assert!(self.by_scope.is_empty());
        debug_assert!(self.by_owner.is_empty());
        self.declarations.clear();
        self.changed.clear();
        self.changed_order.clear();
        self.epoch = next;
    }

    pub(crate) fn is_live(&self, slot: ResourceSlotId) -> bool {
        self.entry_opt(slot).is_some()
    }

    pub(crate) fn revision(&self, slot: ResourceSlotId) -> Result<u64, ResourceError> {
        let entry = self.entry(slot)?;
        if entry.poisoned {
            return Err(ResourceError::PoisonedSlot { slot });
        }
        Ok(entry.revision)
    }

    pub(crate) fn origin(&self, slot: ResourceSlotId) -> Result<CodeOrigin, ResourceError> {
        self.entry(slot).map(|entry| entry.origin)
    }

    pub(crate) fn scope(&self, slot: ResourceSlotId) -> Result<ScopeId, ResourceError> {
        self.entry(slot).map(|entry| entry.scope)
    }

    pub(crate) fn take_changes(&mut self) -> Vec<(ResourceSlotId, ResourceId, ScopeId, u64)> {
        std::mem::take(&mut self.changed_order)
            .into_iter()
            .filter_map(|slot| {
                self.changed
                    .remove(&slot)
                    .map(|change| (slot, change.resource, change.scope, change.revision))
            })
            .collect()
    }

    fn validate_declaration<T: 'static>(&self, resource: Resource<T>) -> Result<(), ResourceError> {
        let Some(existing) = self.declarations.get(&resource.id()) else {
            return Ok(());
        };
        if existing.type_id != TypeId::of::<T>() {
            return Err(ResourceError::TypeMismatch {
                resource: resource.id(),
            });
        }
        if !existing.descriptor.matches_resource(resource) {
            return Err(ResourceError::DeclarationConflict {
                resource: resource.id(),
            });
        }
        Ok(())
    }

    fn assert_insert_compatible(
        &self,
        scope: ScopeId,
        descriptor: &OwnedResourceDescriptor,
        type_id: TypeId,
    ) {
        assert!(
            !self.by_binding.contains_key(&(scope, descriptor.id)),
            "validated Resource insertion must not replace a live scope binding"
        );
        if let Some(existing) = self.declarations.get(&descriptor.id)
            && existing.providers > 0
        {
            assert_eq!(
                existing.type_id, type_id,
                "validated Resource insertion cannot change type while providers remain"
            );
            assert_eq!(
                existing.descriptor, *descriptor,
                "validated Resource insertion cannot change schema while providers remain"
            );
        }
    }

    fn validate_entry_type<T: 'static>(
        entry: &StoredResource,
        resource: Resource<T>,
    ) -> Result<(), ResourceError> {
        if entry.descriptor.id != resource.id() || entry.type_id != TypeId::of::<T>() {
            return Err(ResourceError::TypeMismatch {
                resource: resource.id(),
            });
        }
        if !entry.descriptor.matches_resource(resource) {
            return Err(ResourceError::DeclarationConflict {
                resource: resource.id(),
            });
        }
        Ok(())
    }

    fn collect_indexed_slots<'a>(
        &self,
        indexes: impl Iterator<Item = &'a BTreeSet<ResourceSlotKey>>,
    ) -> Result<Vec<ResourceSlotId>, ResourceError> {
        let mut seen = BTreeSet::new();
        let mut slots = Vec::new();
        for index in indexes {
            for slot in index {
                if !seen.insert(*slot) {
                    continue;
                }
                let id = ResourceSlotId::new(self.runtime, *slot);
                let entry = self.entry(id)?;
                if entry.value.is_none() {
                    return Err(ResourceError::Busy { slot: id });
                }
                slots.push(id);
            }
        }
        Ok(slots)
    }

    fn remove_slot_record(&mut self, slot: ResourceSlotId) -> Option<RemovedResource> {
        let entry = self.remove_entry_record(slot)?;
        let value = entry
            .value
            .expect("Resource removal must preflight busy slots");
        Some(RemovedResource {
            slot,
            scope: entry.scope,
            origin: entry.origin,
            value,
            carrier: entry.carrier,
            announced: entry.announced,
        })
    }

    fn remove_taken_slot_record(&mut self, slot: ResourceSlotId) -> Option<StoredResource> {
        let entry = self.remove_entry_record(slot)?;
        debug_assert!(
            entry.value.is_none(),
            "snapshot removal requires a taken slot"
        );
        Some(entry)
    }

    fn remove_entry_record(&mut self, slot: ResourceSlotId) -> Option<StoredResource> {
        if slot.runtime != self.runtime {
            return None;
        }
        let entry = self.entries.remove(slot.slot)?;
        if entry.announced {
            self.mark_changed(slot, entry.descriptor.id, entry.scope, entry.revision);
        }
        self.by_binding.remove(&(entry.scope, entry.descriptor.id));
        Self::remove_index_slot(&mut self.by_scope, entry.scope, slot.slot);
        Self::remove_index_slot(&mut self.by_owner, entry.origin.owner(), slot.slot);
        let declaration = self
            .declarations
            .get_mut(&entry.descriptor.id)
            .expect("a live Resource entry must have a declaration record");
        assert!(
            declaration.providers > 0,
            "a live Resource entry must have a positive declaration provider count"
        );
        declaration.providers -= 1;
        if declaration.providers == 0 {
            self.declarations.remove(&entry.descriptor.id);
        }
        Some(entry)
    }

    fn remove_index_slot<K: Eq + std::hash::Hash + Copy>(
        index: &mut HashMap<K, BTreeSet<ResourceSlotKey>>,
        key: K,
        slot: ResourceSlotKey,
    ) {
        let empty = index.get_mut(&key).is_some_and(|slots| {
            slots.remove(&slot);
            slots.is_empty()
        });
        if empty {
            index.remove(&key);
        }
    }

    fn mark_changed(
        &mut self,
        slot: ResourceSlotId,
        resource: ResourceId,
        scope: ScopeId,
        revision: u64,
    ) {
        if !self.changed.contains_key(&slot) {
            self.changed_order.push(slot);
        }
        self.changed.insert(
            slot,
            PendingResourceChange {
                resource,
                scope,
                revision,
            },
        );
    }

    fn entry(&self, slot: ResourceSlotId) -> Result<&StoredResource, ResourceError> {
        self.entry_opt(slot)
            .ok_or(ResourceError::StaleSlot { slot })
    }

    fn entry_mut(&mut self, slot: ResourceSlotId) -> Result<&mut StoredResource, ResourceError> {
        self.entry_mut_opt(slot)
            .ok_or(ResourceError::StaleSlot { slot })
    }

    fn entry_opt(&self, slot: ResourceSlotId) -> Option<&StoredResource> {
        (slot.runtime == self.runtime)
            .then(|| self.entries.get(slot.slot))
            .flatten()
    }

    fn entry_mut_opt(&mut self, slot: ResourceSlotId) -> Option<&mut StoredResource> {
        (slot.runtime == self.runtime)
            .then(|| self.entries.get_mut(slot.slot))
            .flatten()
    }
}
