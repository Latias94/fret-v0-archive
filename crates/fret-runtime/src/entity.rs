use std::any::Any;
use std::future::Future;
use std::marker::PhantomData;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::{Rc, Weak};

use slotmap::SlotMap;

use crate::application::{Application, OwnerReapDeferralGuard, RuntimeInner, remember_first_panic};
use crate::census::{CarrierId, CodeLease};
use crate::owner::{CodeOrigin, OwnerError, OwnerId, RuntimeId};
use crate::resource::{Resource, ResourceError, ResourceMutation, ResourceMutationError, ScopeId};
use crate::restart::RuntimeEntryError;
use crate::restart::RuntimeRestartReason;
use crate::subscription::source::Source;
use crate::subscription::{Subscription, SubscriptionError};
use crate::task::{Task, TaskError};
use crate::window_publication::{
    RenderAttemptId, WindowPublicationAdmission, WindowPublicationError, WindowPublicationId,
};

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

    pub(crate) const fn runtime_id(self) -> RuntimeId {
        self.runtime
    }
}

/// Exact target binding retained by asynchronous work derived from an Entity update.
///
/// The target origin is used only for Entity admission, cancellation, and lifecycle fencing. The
/// executable code origin is carried separately by the Task or Subscription record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct EntityWorkTarget {
    entity: EntityId,
    origin: CodeOrigin,
}

impl EntityWorkTarget {
    pub(crate) const fn new(entity: EntityId, origin: CodeOrigin) -> Self {
        Self { entity, origin }
    }

    pub(crate) const fn entity(self) -> EntityId {
        self.entity
    }

    pub(crate) const fn origin(self) -> CodeOrigin {
        self.origin
    }
}

pub(crate) struct ViewRenderEntityReadAdmission<'a> {
    admission: &'a WindowPublicationAdmission,
    window: ScopeId,
    publication: WindowPublicationId,
    attempt: RenderAttemptId,
}

impl<'a> ViewRenderEntityReadAdmission<'a> {
    pub(crate) const fn new(
        admission: &'a WindowPublicationAdmission,
        window: ScopeId,
        publication: WindowPublicationId,
        attempt: RenderAttemptId,
    ) -> Self {
        Self {
            admission,
            window,
            publication,
            attempt,
        }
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
    #[error("entity {entity:?} render-pin count overflow requires a supervised restart")]
    RenderPinOverflow { entity: EntityId },
    #[error("handler invocation scope is stale, closing, or belongs to another application")]
    InvalidInvocationScope,
    #[error("dynamic Entity allocation requires an Entity update target")]
    InvalidAllocationTarget,
    #[error("entity update target and executing code have unrelated lifetime domains")]
    IncomparableLifetimeDomains,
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
    pub(crate) revision: u64,
}

struct EntityEntry {
    value: Option<Box<dyn Any>>,
    value_drop_armed: bool,
    revision: u64,
    lease_alive: bool,
    render_pins: u32,
    origin: CodeOrigin,
    carrier: CarrierId,
}

impl Drop for EntityEntry {
    fn drop(&mut self) {
        if !self.value_drop_armed
            && let Some(value) = self.value.take()
        {
            std::mem::forget(value);
        }
    }
}

pub(crate) struct RemovedEntity {
    pub(crate) id: EntityId,
    pub(crate) value: Box<dyn Any>,
    pub(crate) origin: CodeOrigin,
    pub(crate) carrier: CarrierId,
}

#[derive(Debug)]
pub(crate) enum EntityReclaimError {
    Entity(EntityError),
    WindowPlacementLive,
    LeaseNotUnique,
}

impl From<EntityError> for EntityReclaimError {
    fn from(error: EntityError) -> Self {
        Self::Entity(error)
    }
}

/// Result of returning an initial root value after a failed lifecycle intake.
///
/// A clean return proves that the Entity owner and its carrier were retired. The recovery form
/// keeps the value unowned for the caller but records that runtime cleanup could not authenticate
/// a residue-free return; the caller must therefore surface a recovery handoff.
pub(crate) enum EntityReclaim<T> {
    Returned(T),
    RecoveryRequired {
        value: T,
        owner: OwnerId,
        reason: RuntimeRestartReason,
    },
    StillOwned {
        entity: Entity<T>,
        error: EntityReclaimError,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EntityUpdateAdmission {
    Ready,
    Busy,
    Gone,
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
        let slot = self.entries.insert(EntityEntry {
            value: Some(Box::new(value)),
            value_drop_armed: false,
            revision: 0,
            lease_alive: true,
            render_pins: 0,
            origin,
            carrier,
        });
        self.entries
            .get_mut(slot)
            .expect("a newly inserted Entity entry must remain present")
            .value_drop_armed = true;
        EntityId::new(self.runtime, slot)
    }

    pub(crate) fn is_live(&self, entity: EntityId) -> bool {
        if entity.runtime != self.runtime {
            return false;
        }
        self.entries
            .get(entity.slot)
            .is_some_and(|entry| entry.lease_alive)
    }

    pub(crate) fn active_transaction_count(&self) -> usize {
        self.entries
            .values()
            .filter(|entry| entry.value.is_none())
            .count()
    }

    pub(crate) fn update_admission(
        &self,
        entity: EntityId,
        origin: CodeOrigin,
    ) -> EntityUpdateAdmission {
        let Ok(entry) = self.entry(entity) else {
            return EntityUpdateAdmission::Gone;
        };
        if !entry.lease_alive || entry.origin != origin {
            EntityUpdateAdmission::Gone
        } else if entry.value.is_none() {
            EntityUpdateAdmission::Busy
        } else {
            EntityUpdateAdmission::Ready
        }
    }

    pub(crate) fn revision(
        &self,
        entity: EntityId,
        validate: impl FnOnce(CodeOrigin) -> Result<(), OwnerError>,
    ) -> Result<u64, EntityError> {
        let entry = self.entry(entity)?;
        if !entry.lease_alive {
            return Err(EntityError::Stale { entity });
        }
        validate(entry.origin)?;
        Ok(entry.revision)
    }

    pub(crate) fn origin(
        &self,
        entity: EntityId,
        validate: impl FnOnce(CodeOrigin) -> Result<(), OwnerError>,
    ) -> Result<CodeOrigin, EntityError> {
        let entry = self.entry(entity)?;
        if !entry.lease_alive {
            return Err(EntityError::Stale { entity });
        }
        validate(entry.origin)?;
        Ok(entry.origin)
    }

    pub(crate) fn take<T: Any>(
        &mut self,
        entity: EntityId,
        validate: impl FnOnce(CodeOrigin) -> Result<(), OwnerError>,
    ) -> Result<TakenEntity<T>, EntityError> {
        let entry = self.entry_mut(entity)?;
        if !entry.lease_alive {
            return Err(EntityError::Stale { entity });
        }
        validate(entry.origin)?;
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
            revision: entry.revision,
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
        if !entry.lease_alive && entry.render_pins == 0 {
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
        if !entry.lease_alive {
            return Err(EntityError::Stale { entity });
        }
        entry.lease_alive = false;
        if entry.value.is_none() || entry.render_pins != 0 {
            return Ok(None);
        }
        Ok(self.remove(entity))
    }

    pub(crate) fn fence_owners(&mut self, owners: &[OwnerId]) {
        for entry in self.entries.values_mut() {
            if owners.contains(&entry.origin.owner()) {
                entry.lease_alive = false;
            }
        }
    }

    pub(crate) fn carrier_ids_for_owners(
        &self,
        owners: &[OwnerId],
    ) -> Result<Vec<CarrierId>, OwnerId> {
        let mut carriers = Vec::new();
        for entry in self.entries.values() {
            if !owners.contains(&entry.origin.owner()) {
                continue;
            }
            if entry.value.is_none() || entry.render_pins != 0 {
                return Err(entry.origin.owner());
            }
            carriers.push(entry.carrier);
        }
        Ok(carriers)
    }

    pub(crate) fn remove_owners(&mut self, owners: &[OwnerId]) -> Vec<RemovedEntity> {
        let slots: Vec<_> = self
            .entries
            .iter()
            .filter_map(|(slot, entry)| owners.contains(&entry.origin.owner()).then_some(slot))
            .collect();
        slots
            .into_iter()
            .filter_map(|slot| {
                let entity = EntityId::new(self.runtime, slot);
                let entry = self.entries.get(slot)?;
                debug_assert!(
                    entry.value.is_some(),
                    "retired Entity must contain its value"
                );
                debug_assert_eq!(
                    entry.render_pins, 0,
                    "retired Entity must have no render pins"
                );
                self.remove(entity)
            })
            .collect()
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }

    pub(crate) fn pin_render(&mut self, entity: EntityId) -> Result<(), EntityError> {
        let entry = self.entry_mut(entity)?;
        if !entry.lease_alive {
            return Err(EntityError::Stale { entity });
        }
        entry.render_pins = entry
            .render_pins
            .checked_add(1)
            .ok_or(EntityError::RenderPinOverflow { entity })?;
        Ok(())
    }

    pub(crate) fn unpin_render(
        &mut self,
        entity: EntityId,
    ) -> Result<Option<RemovedEntity>, EntityError> {
        let entry = self.entry_mut(entity)?;
        entry.render_pins = entry
            .render_pins
            .checked_sub(1)
            .expect("an Entity render pin cannot underflow");
        if entry.render_pins == 0 && !entry.lease_alive && entry.value.is_some() {
            Ok(self.remove(entity))
        } else {
            Ok(None)
        }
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

    pub(crate) fn remove_live_for_reclaim<T: Any>(
        &mut self,
        entity: EntityId,
    ) -> Result<RemovedEntity, EntityError> {
        let entry = self.entry(entity)?;
        if !entry.lease_alive {
            return Err(EntityError::Stale { entity });
        }
        if entry.render_pins != 0 {
            return Err(EntityError::AlreadyUpdating { entity });
        }
        if entry.value.is_none() {
            return Err(EntityError::AlreadyUpdating { entity });
        }
        if !entry.value.as_ref().is_some_and(|value| value.is::<T>()) {
            return Err(EntityError::TypeMismatch { entity });
        }
        self.remove(entity).ok_or(EntityError::Stale { entity })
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

pub(crate) struct EntityLease {
    runtime: Weak<RuntimeInner>,
    id: EntityId,
}

pub(crate) struct EntityRenderPin {
    runtime: Weak<RuntimeInner>,
    id: EntityId,
}

impl std::fmt::Debug for EntityRenderPin {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("EntityRenderPin")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

impl EntityRenderPin {
    pub(crate) fn new(runtime: Weak<RuntimeInner>, id: EntityId) -> Self {
        Self { runtime, id }
    }
}

impl Drop for EntityRenderPin {
    fn drop(&mut self) {
        if let Some(runtime) = self.runtime.upgrade() {
            runtime.release_entity_render_pin(self.id);
        }
    }
}

impl Drop for EntityLease {
    fn drop(&mut self) {
        if let Some(runtime) = self.runtime.upgrade() {
            runtime.release_entity(self.id);
        }
    }
}

impl Application {
    pub(crate) fn read_entity_by_id<T: Any, R>(
        &self,
        entity: EntityId,
        label: &'static str,
        read: impl FnOnce(&T) -> R,
    ) -> Result<R, EntityError> {
        self.runtime().read_entity_by_id(entity, label, read)
    }

    pub(crate) fn update_entity_by_id<T: Any, R>(
        &mut self,
        entity: EntityId,
        scope: ScopeId,
        label: &'static str,
        update: impl FnOnce(&mut T, &mut UpdateCx<'_, T>) -> R,
    ) -> Result<R, EntityError> {
        self.update_entity_by_id_with_execution_origin(entity, None, scope, None, label, update)
    }

    #[cfg(test)]
    pub(crate) fn update_entity_by_id_from_origin<T: Any, R>(
        &mut self,
        entity: EntityId,
        execution_origin: CodeOrigin,
        scope: ScopeId,
        label: &'static str,
        update: impl FnOnce(&mut T, &mut UpdateCx<'_, T>) -> R,
    ) -> Result<R, EntityError> {
        self.update_entity_by_id_with_execution_origin(
            entity,
            Some(execution_origin),
            scope,
            None,
            label,
            update,
        )
    }

    pub(crate) fn update_entity_by_id_from_origin_with_recovery<T: Any, R>(
        &mut self,
        entity: EntityId,
        execution_origin: CodeOrigin,
        scope: ScopeId,
        recovery: Option<crate::ui_integration::HandlerRuntimeFailureReporter>,
        label: &'static str,
        update: impl FnOnce(&mut T, &mut UpdateCx<'_, T>) -> R,
    ) -> Result<R, EntityError> {
        self.update_entity_by_id_with_execution_origin(
            entity,
            Some(execution_origin),
            scope,
            recovery,
            label,
            update,
        )
    }

    fn update_entity_by_id_with_execution_origin<T: Any, R>(
        &mut self,
        entity: EntityId,
        execution_origin: Option<CodeOrigin>,
        scope: ScopeId,
        recovery: Option<crate::ui_integration::HandlerRuntimeFailureReporter>,
        label: &'static str,
        update: impl FnOnce(&mut T, &mut UpdateCx<'_, T>) -> R,
    ) -> Result<R, EntityError> {
        if let Some(execution_origin) = execution_origin {
            self.validate_origin(execution_origin)?;
        }
        let runtime = Rc::clone(self.runtime());
        let (mut value, origin, _revision, active) = runtime.take_entity::<T>(entity, label)?;
        let execution_origin = execution_origin.unwrap_or(origin);
        let reap_deferral = runtime.defer_owner_reaping();
        let result = catch_unwind(AssertUnwindSafe(|| {
            let mut cx = UpdateCx {
                app: self,
                entity,
                origin,
                execution_origin,
                scope,
                recovery,
                _type: PhantomData,
            };
            update(&mut value, &mut cx)
        }));
        finish_entity_access(
            &runtime,
            EntityAccess {
                entity,
                origin,
                value,
                active,
                changed: true,
            },
            reap_deferral,
            result,
        )
    }
}

impl RuntimeInner {
    pub(crate) fn read_entity_by_id<T: Any, R>(
        &self,
        entity: EntityId,
        label: &'static str,
        read: impl FnOnce(&T) -> R,
    ) -> Result<R, EntityError> {
        let (value, origin, _revision, active) = self.take_entity::<T>(entity, label)?;
        self.finish_entity_read(entity, origin, value, active, read)
    }

    pub(crate) fn read_entity_for_view_render<T: Any, R>(
        &self,
        admission: ViewRenderEntityReadAdmission<'_>,
        entity: EntityId,
        label: &'static str,
        read: impl FnOnce(&T) -> R,
    ) -> Result<R, WindowPublicationError> {
        let (value, origin, _revision, active) = self.take_entity_for_view_render::<T>(
            admission.admission,
            admission.window,
            admission.publication,
            admission.attempt,
            entity,
            label,
        )?;
        self.finish_entity_read(entity, origin, value, active, read)
            .map_err(Into::into)
    }

    fn finish_entity_read<T: Any, R>(
        &self,
        entity: EntityId,
        origin: CodeOrigin,
        value: Box<T>,
        active: CodeLease,
        read: impl FnOnce(&T) -> R,
    ) -> Result<R, EntityError> {
        let reap_deferral = self.defer_owner_reaping();
        let result = catch_unwind(AssertUnwindSafe(|| read(&value)));
        finish_entity_access(
            self,
            EntityAccess {
                entity,
                origin,
                value,
                active,
                changed: false,
            },
            reap_deferral,
            result,
        )
    }
}

struct EntityAccess<T> {
    entity: EntityId,
    origin: CodeOrigin,
    value: Box<T>,
    active: CodeLease,
    changed: bool,
}

fn finish_entity_access<T: Any, R>(
    runtime: &RuntimeInner,
    access: EntityAccess<T>,
    reap_deferral: OwnerReapDeferralGuard<'_>,
    result: std::thread::Result<R>,
) -> Result<R, EntityError> {
    let EntityAccess {
        entity,
        origin,
        value,
        active,
        changed,
    } = access;
    let (result, mut first_panic) = match result {
        Ok(result) => (Some(result), None),
        Err(panic) => (None, Some(panic)),
    };
    let restored = catch_unwind(AssertUnwindSafe(|| {
        runtime.restore_entity(entity, origin, value, changed)
    }));
    let (restored, cleanup_released) = match restored {
        Ok(restored) => {
            let cleanup_released = restored.is_ok();
            (Some(restored), cleanup_released)
        }
        Err(panic) => {
            remember_first_panic(&mut first_panic, Some(panic));
            (None, false)
        }
    };
    drop(reap_deferral);
    runtime.finish_compound_execution(active, cleanup_released, first_panic);

    restored.expect("a panicking Entity restore must resume before returning")?;
    Ok(result.expect("a panicking Entity callback must resume before returning"))
}

/// Cheap, cloneable strong typed handle to an application-owned value.
pub struct Entity<T> {
    lease: Rc<EntityLease>,
    _type: PhantomData<fn() -> T>,
}

impl<T> Entity<T> {
    pub(crate) fn new(runtime: Weak<RuntimeInner>, id: EntityId) -> Self {
        Self {
            lease: Rc::new(EntityLease { runtime, id }),
            _type: PhantomData,
        }
    }

    pub fn id(&self) -> EntityId {
        self.lease.id
    }

    pub fn downgrade(&self) -> WeakEntity<T> {
        WeakEntity {
            lease: Rc::downgrade(&self.lease),
            id: self.id(),
            _type: PhantomData,
        }
    }

    pub fn read<R>(&self, app: &Application, read: impl FnOnce(&T) -> R) -> Result<R, EntityError>
    where
        T: Any,
    {
        self.runtime_for(app)?;
        app.read_entity_by_id(self.id(), "entity read", read)
    }

    pub fn update<R>(
        &self,
        app: &mut Application,
        update: impl FnOnce(&mut T, &mut UpdateCx<'_, T>) -> R,
    ) -> Result<R, EntityError>
    where
        T: Any,
    {
        self.runtime_for(app)?;
        let scope = app.app_scope();
        app.update_entity_by_id(self.id(), scope, "entity update", update)
    }

    pub fn revision(&self, app: &Application) -> Result<u64, EntityError> {
        self.runtime_for(app)?.entity_revision(self.id())
    }

    pub(crate) fn runtime_for(&self, app: &Application) -> Result<Rc<RuntimeInner>, EntityError> {
        let runtime = self.runtime()?;
        if Rc::ptr_eq(&runtime, app.runtime()) {
            Ok(runtime)
        } else {
            Err(EntityError::WrongApplication)
        }
    }

    pub(crate) fn validate_runtime_affinity(
        &self,
        expected: &Rc<RuntimeInner>,
    ) -> Result<(), EntityError> {
        if Rc::ptr_eq(&self.runtime()?, expected) {
            Ok(())
        } else {
            Err(EntityError::WrongApplication)
        }
    }

    fn runtime(&self) -> Result<Rc<RuntimeInner>, EntityError> {
        self.lease
            .runtime
            .upgrade()
            .ok_or(EntityError::Stale { entity: self.id() })
    }

    pub(crate) fn lease_authority_is_exclusive(&self) -> bool {
        Rc::strong_count(&self.lease) == 1 && Rc::weak_count(&self.lease) == 0
    }

    pub(crate) fn try_into_lease(self) -> Result<EntityLease, Self> {
        match Rc::try_unwrap(self.lease) {
            Ok(lease) => Ok(lease),
            Err(lease) => Err(Self {
                lease,
                _type: PhantomData,
            }),
        }
    }

    pub(crate) fn from_lease(lease: EntityLease) -> Self {
        Self {
            lease: Rc::new(lease),
            _type: PhantomData,
        }
    }

    pub(crate) fn erase(self) -> Entity<()> {
        Entity {
            lease: self.lease,
            _type: PhantomData,
        }
    }
}

impl Entity<()> {
    pub(crate) fn restore_initial_root_type<U>(
        self,
        expected: EntityId,
    ) -> Result<Entity<U>, Self> {
        if self.id() != expected {
            return Err(self);
        }
        Ok(Entity {
            lease: self.lease,
            _type: PhantomData,
        })
    }
}

impl<T> Clone for Entity<T> {
    fn clone(&self) -> Self {
        Self {
            lease: self.lease.clone(),
            _type: PhantomData,
        }
    }
}

impl<T> std::fmt::Debug for Entity<T> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Entity")
            .field("id", &self.id())
            .finish()
    }
}

impl<T> PartialEq for Entity<T> {
    fn eq(&self, other: &Self) -> bool {
        self.id() == other.id()
    }
}

impl<T> Eq for Entity<T> {}

impl<T> std::hash::Hash for Entity<T> {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.id().hash(state);
    }
}

pub struct WeakEntity<T> {
    lease: Weak<EntityLease>,
    id: EntityId,
    _type: PhantomData<fn() -> T>,
}

impl<T> WeakEntity<T> {
    pub fn id(&self) -> EntityId {
        self.id
    }

    pub fn upgrade(&self) -> Option<Entity<T>> {
        let lease = self.lease.upgrade()?;
        let runtime = lease.runtime.upgrade()?;
        runtime.entity_origin(lease.id).ok()?;
        Some(Entity {
            lease,
            _type: PhantomData,
        })
    }
}

impl<T> Clone for WeakEntity<T> {
    fn clone(&self) -> Self {
        Self {
            lease: self.lease.clone(),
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

/// Capabilities available while one Entity is being updated.
pub struct UpdateCx<'a, T> {
    app: &'a mut Application,
    entity: EntityId,
    origin: CodeOrigin,
    execution_origin: CodeOrigin,
    scope: ScopeId,
    recovery: Option<crate::ui_integration::HandlerRuntimeFailureReporter>,
    _type: PhantomData<fn() -> T>,
}

impl<T> UpdateCx<'_, T> {
    fn report_entity_result<R>(&self, result: Result<R, EntityError>) -> Result<R, EntityError> {
        if let (Some(recovery), Err(error)) = (&self.recovery, &result) {
            recovery.report_entity_error(error);
        }
        result
    }

    fn report_resource_result<R>(
        &self,
        result: Result<R, ResourceError>,
    ) -> Result<R, ResourceError> {
        if let (Some(recovery), Err(error)) = (&self.recovery, &result) {
            recovery.report_resource_error(error);
        }
        result
    }

    fn report_resource_mutation_result<R>(
        &self,
        result: Result<R, ResourceMutationError>,
    ) -> Result<R, ResourceMutationError> {
        if let (Some(recovery), Err(ResourceMutationError::Resource(error))) =
            (&self.recovery, &result)
        {
            recovery.report_resource_error(error);
        }
        result
    }

    fn report_task_result<R>(
        &self,
        restart_was_pending: bool,
        result: Result<R, TaskError>,
    ) -> Result<R, TaskError> {
        if let (Some(recovery), Err(error)) = (&self.recovery, &result) {
            let recovery_started = !restart_was_pending && self.app.restart_reason().is_some();
            recovery.report_task_error(error, recovery_started);
        }
        result
    }

    fn report_subscription_result<R>(
        &self,
        restart_was_pending: bool,
        result: Result<R, SubscriptionError>,
    ) -> Result<R, SubscriptionError> {
        if let (Some(recovery), Err(error)) = (&self.recovery, &result) {
            let recovery_started = !restart_was_pending && self.app.restart_reason().is_some();
            recovery.report_subscription_error(error, recovery_started);
        }
        result
    }

    pub fn entity_id(&self) -> EntityId {
        self.entity
    }

    /// Creates an independently owned Entity in the most restrictive active lifetime domain
    /// shared by this update target and the code that entered the update.
    ///
    /// Rejection returns the original value without leaving an Entity slot, owner, or code carrier
    /// behind. The new Entity is a sibling within the resolved Application or Extension-session
    /// domain, so it may outlive this Entity but cannot outlive that domain or code epoch.
    pub fn try_new_entity<U: 'static>(
        &mut self,
        value: U,
    ) -> Result<Entity<U>, Box<RejectedEntity<U>>> {
        let result = self
            .app
            .try_new_entity_from_update(self.origin, self.execution_origin, value);
        if let (Some(recovery), Err(rejected)) = (&self.recovery, &result) {
            recovery.report_entity_error(rejected.reason());
        }
        result
    }

    /// Start one sendable Task bound to this Entity and deliver its result at a main-thread runtime
    /// boundary.
    ///
    /// The future, completion callback, and drop glue remain attributed to the code origin that
    /// entered this update. The target Entity supplies an independent admission and cancellation
    /// binding; closing either axis fences the Task. Dropping the returned handle also requests
    /// cancellation. The completion callback is invoked at most once while both bindings remain
    /// open. Window placement changes do not cancel the Task. Because one Entity may have multiple
    /// placements, the callback resolves Resources from the App scope rather than retaining an
    /// initiating Window.
    pub fn task<O, Fut, C>(
        &mut self,
        label: &'static str,
        future: Fut,
        complete: C,
    ) -> Result<Task, TaskError>
    where
        T: 'static,
        O: Send + 'static,
        Fut: Future<Output = O> + Send + 'static,
        C: for<'cx> FnOnce(&mut T, O, &mut UpdateCx<'cx, T>) + 'static,
    {
        let restart_was_pending = self.app.restart_reason().is_some();
        let result = self.app.start_entity_task::<T, O, Fut, C>(
            self.entity,
            self.execution_origin,
            label,
            future,
            complete,
        );
        self.report_task_result(restart_was_pending, result)
    }

    /// Start one main-thread Task bound to this Entity and deliver its result at a runtime boundary.
    ///
    /// The future, its captures, and its output may be `!Send`. The bound executor must keep the
    /// driver on the application thread. Executable values remain attributed to the code origin
    /// that entered this update, while the Entity supplies a separate admission and cancellation
    /// binding. Closing either axis or dropping the returned handle requests cancellation. Window
    /// placement changes do not cancel the Task. The completion callback resolves Resources from
    /// the App scope rather than retaining an initiating Window.
    pub fn task_local<O, Fut, C>(
        &mut self,
        label: &'static str,
        future: Fut,
        complete: C,
    ) -> Result<Task, TaskError>
    where
        T: 'static,
        O: 'static,
        Fut: Future<Output = O> + 'static,
        C: for<'cx> FnOnce(&mut T, O, &mut UpdateCx<'cx, T>) + 'static,
    {
        let restart_was_pending = self.app.restart_reason().is_some();
        let result = self.app.start_local_entity_task::<T, O, Fut, C>(
            self.entity,
            self.execution_origin,
            label,
            future,
            complete,
        );
        self.report_task_result(restart_was_pending, result)
    }

    /// Start one Entity-bound external source and deliver its typed events at runtime boundaries.
    ///
    /// The source adapter, decoder, callback, and drop glue remain attributed to the code origin
    /// that entered this update. The target Entity supplies a separate admission and cancellation
    /// binding. Closing either axis fences new ingress and begins exact unregister. The returned
    /// handle must be retained by the Entity; dropping it has the same cancellation effect. Moving
    /// the Entity between Windows does not cancel the source. Event callbacks resolve Resources
    /// from the App scope because the Entity has no unique placement.
    pub fn subscribe<S, C>(
        &mut self,
        label: &'static str,
        source: S,
        callback: C,
    ) -> Result<Subscription, SubscriptionError>
    where
        T: 'static,
        S: Source,
        C: for<'cx> FnMut(&mut T, S::Event, &mut UpdateCx<'cx, T>) + 'static,
    {
        let restart_was_pending = self.app.restart_reason().is_some();
        let result = self.app.start_entity_subscription::<T, S, C>(
            self.entity,
            self.execution_origin,
            label,
            source,
            callback,
        );
        self.report_subscription_result(restart_was_pending, result)
    }

    pub fn update<U: Any, R>(
        &mut self,
        entity: &Entity<U>,
        update: impl FnOnce(&mut U, &mut UpdateCx<'_, U>) -> R,
    ) -> Result<R, EntityError> {
        let result = (|| {
            entity.runtime_for(self.app)?;
            self.app.update_entity_by_id_from_origin_with_recovery(
                entity.id(),
                self.execution_origin,
                self.scope,
                self.recovery.clone(),
                "nested entity update",
                update,
            )
        })();
        self.report_entity_result(result)
    }

    pub fn read_resource<U: 'static, R>(
        &self,
        resource: Resource<U>,
        read: impl FnOnce(&U) -> R,
    ) -> Result<R, ResourceError> {
        let result = self.app.read_resource(self.scope, resource, read);
        self.report_resource_result(result)
    }

    pub fn read_optional_resource<U: 'static, R>(
        &self,
        resource: Resource<U>,
        read: impl FnOnce(&U) -> R,
    ) -> Result<Option<R>, ResourceError> {
        let result = self.app.read_optional_resource(self.scope, resource, read);
        self.report_resource_result(result)
    }

    pub fn update_resource<U: 'static, R>(
        &mut self,
        resource: Resource<U>,
        update: impl FnOnce(&mut U) -> R,
    ) -> Result<R, ResourceError> {
        let result = self.app.update_resource_from_origin(
            self.execution_origin,
            self.scope,
            resource,
            |value, _| update(value),
        );
        self.report_resource_result(result)
    }

    /// Invoke one provider-defined operation on the scoped Resource resolved for this update.
    ///
    /// The operation token carries no callback or runtime handle. Fret resolves the current
    /// provider generation and exact child session at the call boundary, executes only provider-
    /// owned code, and commits one Resource revision only when the provider returns a replacement.
    pub fn mutate_resource<U: 'static>(
        &mut self,
        mutation: ResourceMutation<U>,
    ) -> Result<(), ResourceMutationError> {
        let result =
            self.app
                .invoke_scope_resource_mutation(self.execution_origin, self.scope, mutation);
        self.report_resource_mutation_result(result)
    }
}
