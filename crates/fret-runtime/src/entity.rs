use std::any::Any;
use std::marker::PhantomData;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::rc::{Rc, Weak};

use slotmap::SlotMap;

use crate::application::{Application, RuntimeInner};
use crate::census::{CarrierId, CodeLease};
use crate::owner::{CodeOrigin, OwnerError, RuntimeId};
use crate::restart::RuntimeEntryError;

slotmap::new_key_type! {
    struct EntitySlot;
}

/// Generational identity for an independently owned runtime value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct EntityId {
    runtime: RuntimeId,
    slot: EntitySlot,
}

impl EntityId {
    fn new(runtime: RuntimeId, slot: EntitySlot) -> Self {
        Self { runtime, slot }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EntityError {
    #[error(transparent)]
    Runtime(#[from] RuntimeEntryError),
    #[error("entity belongs to another application")]
    WrongApplication,
    #[error("entity {entity:?} is stale")]
    Stale { entity: EntityId },
    #[error("entity {entity:?} is already being read or updated")]
    AlreadyUpdating { entity: EntityId },
    #[error("entity {entity:?} has a different value type")]
    TypeMismatch { entity: EntityId },
    #[error("entity {entity:?} revision overflow requires a supervised restart")]
    RevisionOverflow { entity: EntityId },
    #[error("entity {entity:?} strong-count overflow requires a supervised restart")]
    StrongCountOverflow { entity: EntityId },
    #[error(transparent)]
    Owner(#[from] OwnerError),
}

/// An Entity value rejected before the runtime took ownership of it.
pub struct RejectedEntity<T> {
    reason: EntityError,
    value: T,
}

impl<T> RejectedEntity<T> {
    pub(crate) fn new(reason: EntityError, value: T) -> Self {
        Self { reason, value }
    }

    pub fn reason(&self) -> &EntityError {
        &self.reason
    }

    pub fn value(&self) -> &T {
        &self.value
    }

    pub fn into_value(self) -> T {
        self.value
    }

    pub fn into_parts(self) -> (EntityError, T) {
        (self.reason, self.value)
    }
}

impl<T> std::fmt::Debug for RejectedEntity<T> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RejectedEntity")
            .field("reason", &self.reason)
            .field("value_type", &std::any::type_name::<T>())
            .finish_non_exhaustive()
    }
}

impl<T> std::fmt::Display for RejectedEntity<T> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "Entity value was rejected: {}", self.reason)
    }
}

impl<T> std::error::Error for RejectedEntity<T> {}

pub(crate) struct TakenEntity<T> {
    pub(crate) value: Box<T>,
    pub(crate) origin: CodeOrigin,
}

struct EntityEntry {
    value: Option<Box<dyn Any>>,
    revision: u64,
    strong: u64,
    origin: CodeOrigin,
    carrier: CarrierId,
}

pub(crate) struct RemovedEntity {
    pub(crate) id: EntityId,
    pub(crate) value: Box<dyn Any>,
    pub(crate) origin: CodeOrigin,
    pub(crate) carrier: CarrierId,
}

pub(crate) struct EntityStore {
    runtime: RuntimeId,
    entries: SlotMap<EntitySlot, EntityEntry>,
}

impl EntityStore {
    pub(crate) fn new(runtime: RuntimeId) -> Self {
        Self {
            runtime,
            entries: SlotMap::with_key(),
        }
    }
    pub(crate) fn insert<T: Any>(
        &mut self,
        value: T,
        origin: CodeOrigin,
        carrier: CarrierId,
    ) -> EntityId {
        EntityId::new(
            self.runtime,
            self.entries.insert(EntityEntry {
                value: Some(Box::new(value)),
                revision: 0,
                strong: 1,
                origin,
                carrier,
            }),
        )
    }

    pub(crate) fn is_live(&self, entity: EntityId) -> bool {
        if entity.runtime != self.runtime {
            return false;
        }
        self.entries
            .get(entity.slot)
            .is_some_and(|entry| entry.strong > 0)
    }

    pub(crate) fn revision(
        &self,
        entity: EntityId,
        validate: impl FnOnce(CodeOrigin) -> Result<(), OwnerError>,
    ) -> Result<u64, EntityError> {
        let entry = self.entry(entity)?;
        validate(entry.origin)?;
        Ok(entry.revision)
    }

    pub(crate) fn origin(
        &self,
        entity: EntityId,
        validate: impl FnOnce(CodeOrigin) -> Result<(), OwnerError>,
    ) -> Result<CodeOrigin, EntityError> {
        let entry = self.entry(entity)?;
        validate(entry.origin)?;
        Ok(entry.origin)
    }

    pub(crate) fn retain(
        &mut self,
        entity: EntityId,
        validate: impl FnOnce(CodeOrigin) -> Result<(), OwnerError>,
    ) -> Result<(), EntityError> {
        let entry = self.entry_mut(entity)?;
        validate(entry.origin)?;
        if entry.strong == 0 {
            return Err(EntityError::Stale { entity });
        }
        entry.strong = entry
            .strong
            .checked_add(1)
            .ok_or(EntityError::StrongCountOverflow { entity })?;
        Ok(())
    }

    pub(crate) fn take<T: Any>(
        &mut self,
        entity: EntityId,
        validate: impl FnOnce(CodeOrigin) -> Result<(), OwnerError>,
    ) -> Result<TakenEntity<T>, EntityError> {
        let entry = self.entry_mut(entity)?;
        validate(entry.origin)?;
        if entry.strong == 0 {
            return Err(EntityError::Stale { entity });
        }
        let value = entry
            .value
            .take()
            .ok_or(EntityError::AlreadyUpdating { entity })?;
        let value = value.downcast().map_err(|value| {
            entry.value = Some(value);
            EntityError::TypeMismatch { entity }
        })?;
        Ok(TakenEntity {
            value,
            origin: entry.origin,
        })
    }

    pub(crate) fn restore<T: Any>(
        &mut self,
        entity: EntityId,
        value: Box<T>,
        changed: bool,
    ) -> Result<Option<RemovedEntity>, EntityError> {
        let entry = self.entry_mut(entity)?;
        debug_assert!(entry.value.is_none(), "entity value must be leased");
        entry.value = Some(value);
        if changed {
            entry.revision = entry
                .revision
                .checked_add(1)
                .ok_or(EntityError::RevisionOverflow { entity })?;
        }
        if entry.strong == 0 {
            Ok(self.remove(entity))
        } else {
            Ok(None)
        }
    }

    pub(crate) fn release(
        &mut self,
        entity: EntityId,
    ) -> Result<Option<RemovedEntity>, EntityError> {
        let entry = self.entry_mut(entity)?;
        entry.strong = entry
            .strong
            .checked_sub(1)
            .ok_or(EntityError::Stale { entity })?;
        if entry.strong != 0 {
            return Ok(None);
        }
        if entry.value.is_none() {
            return Ok(None);
        }
        Ok(self.remove(entity))
    }

    fn remove(&mut self, entity: EntityId) -> Option<RemovedEntity> {
        if entity.runtime != self.runtime {
            return None;
        }
        let mut entry = self.entries.remove(entity.slot)?;
        Some(RemovedEntity {
            id: entity,
            value: entry
                .value
                .take()
                .expect("a removable entity must contain its value"),
            origin: entry.origin,
            carrier: entry.carrier,
        })
    }

    pub(crate) fn remove_all(&mut self) -> Vec<RemovedEntity> {
        self.entries
            .drain()
            .map(|(slot, mut entry)| RemovedEntity {
                id: EntityId::new(self.runtime, slot),
                value: entry
                    .value
                    .take()
                    .expect("a removable entity must contain its value"),
                origin: entry.origin,
                carrier: entry.carrier,
            })
            .collect()
    }

    fn entry(&self, entity: EntityId) -> Result<&EntityEntry, EntityError> {
        if entity.runtime != self.runtime {
            return Err(EntityError::Stale { entity });
        }
        self.entries
            .get(entity.slot)
            .ok_or(EntityError::Stale { entity })
    }

    fn entry_mut(&mut self, entity: EntityId) -> Result<&mut EntityEntry, EntityError> {
        if entity.runtime != self.runtime {
            return Err(EntityError::Stale { entity });
        }
        self.entries
            .get_mut(entity.slot)
            .ok_or(EntityError::Stale { entity })
    }
}

/// Strong typed handle to an application-owned value.
pub struct Entity<T> {
    runtime: Weak<RuntimeInner>,
    id: EntityId,
    _type: PhantomData<fn() -> T>,
}

impl<T> Entity<T> {
    pub(crate) fn new(runtime: Weak<RuntimeInner>, id: EntityId) -> Self {
        Self {
            runtime,
            id,
            _type: PhantomData,
        }
    }

    pub fn id(&self) -> EntityId {
        self.id
    }

    pub fn downgrade(&self) -> WeakEntity<T> {
        WeakEntity {
            runtime: self.runtime.clone(),
            id: self.id,
            _type: PhantomData,
        }
    }

    /// Retain another strong handle only while user dispatch is open.
    pub fn try_clone(&self, app: &Application) -> Result<Self, EntityError> {
        let runtime = self.runtime_for(app)?;
        runtime.retain_entity(self.id)?;
        Ok(Self::new(Rc::downgrade(&runtime), self.id))
    }

    pub fn read<R>(&self, app: &Application, read: impl FnOnce(&T) -> R) -> Result<R, EntityError>
    where
        T: Any,
    {
        let runtime = self.runtime_for(app)?;
        let (value, origin, active) = runtime.take_entity::<T>(self.id, "entity read")?;
        let result = catch_unwind(AssertUnwindSafe(|| read(&value)));
        self.finish_access(&runtime, origin, value, active, false, result)
    }

    pub fn update<R>(
        &self,
        app: &mut Application,
        update: impl FnOnce(&mut T, &mut UpdateCx<'_, T>) -> R,
    ) -> Result<R, EntityError>
    where
        T: Any,
    {
        let runtime = self.runtime_for(app)?;
        let (mut value, origin, active) = runtime.take_entity::<T>(self.id, "entity update")?;
        let result = catch_unwind(AssertUnwindSafe(|| {
            let mut cx = UpdateCx {
                app,
                entity: self.id,
                _type: PhantomData,
            };
            update(&mut value, &mut cx)
        }));
        self.finish_access(&runtime, origin, value, active, true, result)
    }

    fn finish_access<R>(
        &self,
        runtime: &RuntimeInner,
        origin: CodeOrigin,
        value: Box<T>,
        active: CodeLease,
        changed: bool,
        result: std::thread::Result<R>,
    ) -> Result<R, EntityError>
    where
        T: Any,
    {
        let restored = runtime.restore_entity(self.id, origin, value, changed);
        drop(active);
        match result {
            Ok(result) => {
                restored?;
                Ok(result)
            }
            Err(panic) => resume_unwind(panic),
        }
    }

    pub fn revision(&self, app: &Application) -> Result<u64, EntityError> {
        self.runtime_for(app)?.entity_revision(self.id)
    }

    pub fn observe(&self, app: &Application) -> Result<EntityObservation<T>, EntityError> {
        let runtime = self.runtime_for(app)?;
        let revision = runtime.entity_revision(self.id)?;
        Ok(EntityObservation {
            runtime: Rc::downgrade(&runtime),
            id: self.id,
            revision,
            _type: PhantomData,
        })
    }

    fn runtime_for(&self, app: &Application) -> Result<Rc<RuntimeInner>, EntityError> {
        let runtime = self
            .runtime
            .upgrade()
            .ok_or(EntityError::Stale { entity: self.id })?;
        if Rc::ptr_eq(&runtime, app.runtime()) {
            Ok(runtime)
        } else {
            Err(EntityError::WrongApplication)
        }
    }
}

impl<T> Drop for Entity<T> {
    fn drop(&mut self) {
        if let Some(runtime) = self.runtime.upgrade() {
            runtime.release_entity(self.id);
        }
    }
}

impl<T> std::fmt::Debug for Entity<T> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Entity")
            .field("id", &self.id)
            .finish()
    }
}

impl<T> PartialEq for Entity<T> {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl<T> Eq for Entity<T> {}

impl<T> std::hash::Hash for Entity<T> {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.id.hash(state);
    }
}

pub struct WeakEntity<T> {
    runtime: Weak<RuntimeInner>,
    id: EntityId,
    _type: PhantomData<fn() -> T>,
}

impl<T> WeakEntity<T> {
    pub fn id(&self) -> EntityId {
        self.id
    }

    pub fn upgrade(&self, app: &Application) -> Result<Option<Entity<T>>, EntityError> {
        let Some(runtime) = self.runtime.upgrade() else {
            return Ok(None);
        };
        if !Rc::ptr_eq(&runtime, app.runtime()) {
            return Err(EntityError::WrongApplication);
        }
        match runtime.retain_entity(self.id) {
            Ok(()) => Ok(Some(Entity::new(Rc::downgrade(&runtime), self.id))),
            Err(EntityError::Stale { .. }) => Ok(None),
            Err(error) => Err(error),
        }
    }
}

impl<T> Clone for WeakEntity<T> {
    fn clone(&self) -> Self {
        Self {
            runtime: self.runtime.clone(),
            id: self.id,
            _type: PhantomData,
        }
    }
}

impl<T> std::fmt::Debug for WeakEntity<T> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("WeakEntity")
            .field("id", &self.id)
            .finish()
    }
}

pub struct EntityObservation<T> {
    runtime: Weak<RuntimeInner>,
    id: EntityId,
    revision: u64,
    _type: PhantomData<fn() -> T>,
}

impl<T> EntityObservation<T> {
    pub fn is_stale(&self, app: &Application) -> Result<bool, EntityError> {
        let runtime = self
            .runtime
            .upgrade()
            .ok_or(EntityError::Stale { entity: self.id })?;
        if !Rc::ptr_eq(&runtime, app.runtime()) {
            return Err(EntityError::WrongApplication);
        }
        Ok(runtime.entity_revision(self.id)? != self.revision)
    }
}

/// Capabilities available while one Entity is being updated.
pub struct UpdateCx<'a, T> {
    app: &'a mut Application,
    entity: EntityId,
    _type: PhantomData<fn() -> T>,
}

impl<T> UpdateCx<'_, T> {
    pub fn entity_id(&self) -> EntityId {
        self.entity
    }

    pub fn update<U: Any, R>(
        &mut self,
        entity: &Entity<U>,
        update: impl FnOnce(&mut U, &mut UpdateCx<'_, U>) -> R,
    ) -> Result<R, EntityError> {
        entity.update(self.app, update)
    }
}
