use std::marker::PhantomData;
use std::rc::{Rc, Weak};

use crate::application::{Application, RuntimeInner};
use crate::entity::{EntityError, EntityId};

use super::{Resource, ResourceError, ResourceId, ResourceSlotId, ScopeId};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum ResourceObservationState {
    Missing,
    Resolved { slot: ResourceSlotId, revision: u64 },
}

impl ResourceObservationState {
    pub(crate) const fn resolved(slot: ResourceSlotId, revision: u64) -> Self {
        Self::Resolved { slot, revision }
    }

    pub(crate) const fn slot(self) -> Option<ResourceSlotId> {
        match self {
            Self::Missing => None,
            Self::Resolved { slot, .. } => Some(slot),
        }
    }

    pub(crate) const fn revision(self) -> Option<u64> {
        match self {
            Self::Missing => None,
            Self::Resolved { revision, .. } => Some(revision),
        }
    }
}

/// A code-free Resource resolution recorded by one Entity render transaction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ResourceDependency {
    request_scope: ScopeId,
    resource: ResourceId,
    state: ResourceObservationState,
}

impl ResourceDependency {
    pub(crate) const fn new(
        request_scope: ScopeId,
        resource: ResourceId,
        state: ResourceObservationState,
    ) -> Self {
        Self {
            request_scope,
            resource,
            state,
        }
    }

    pub const fn request_scope(self) -> ScopeId {
        self.request_scope
    }

    pub const fn resource_id(self) -> ResourceId {
        self.resource
    }

    pub const fn resolved_slot(self) -> Option<ResourceSlotId> {
        self.state.slot()
    }

    pub const fn revision(self) -> Option<u64> {
        self.state.revision()
    }

    pub(crate) const fn state(self) -> ResourceObservationState {
        self.state
    }
}

/// A typed, transient handle to one scoped Resource resolution.
pub struct ResourceObservation<T> {
    runtime: Weak<RuntimeInner>,
    dependency: ResourceDependency,
    _type: PhantomData<fn() -> T>,
}

impl<T: 'static> ResourceObservation<T> {
    pub(crate) fn new(
        runtime: Weak<RuntimeInner>,
        request_scope: ScopeId,
        resource: Resource<T>,
        state: ResourceObservationState,
    ) -> Self {
        Self {
            runtime,
            dependency: ResourceDependency::new(request_scope, resource.id(), state),
            _type: PhantomData,
        }
    }

    pub fn request_scope(&self) -> ScopeId {
        self.dependency.request_scope()
    }

    pub fn resource_id(&self) -> ResourceId {
        self.dependency.resource_id()
    }

    pub fn resolved_slot(&self) -> Option<ResourceSlotId> {
        self.dependency.resolved_slot()
    }

    pub fn revision(&self) -> Option<u64> {
        self.dependency.revision()
    }

    pub fn dependency(&self) -> ResourceDependency {
        self.dependency
    }

    pub fn is_stale(&self, app: &Application) -> Result<bool, ResourceError> {
        let runtime = self
            .runtime
            .upgrade()
            .ok_or(ResourceError::WrongApplication)?;
        if !Rc::ptr_eq(&runtime, app.runtime()) {
            return Err(ResourceError::WrongApplication);
        }
        Ok(runtime.resource_dependency_state(self.dependency())? != self.dependency.state())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ResourceDependencyError {
    #[error(transparent)]
    Entity(#[from] EntityError),
    #[error(transparent)]
    Resource(#[from] ResourceError),
    #[error(
        "Resource dependency for entity {entity:?}, Resource {resource:?}, scope {scope:?} became stale before commit"
    )]
    Stale {
        entity: EntityId,
        resource: ResourceId,
        scope: ScopeId,
    },
}

impl<T> std::fmt::Debug for ResourceObservation<T> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ResourceObservation")
            .field("request_scope", &self.dependency.request_scope())
            .field("resource", &self.dependency.resource_id())
            .field("slot", &self.dependency.resolved_slot())
            .field("revision", &self.dependency.revision())
            .finish()
    }
}

/// A weak exact-slot handle. It never extends the Resource value lifetime.
pub struct ResourceSlot<T> {
    runtime: Weak<RuntimeInner>,
    id: ResourceSlotId,
    scope: ScopeId,
    resource: ResourceId,
    _type: PhantomData<fn() -> T>,
}

impl<T> ResourceSlot<T> {
    pub(crate) fn new(
        runtime: Weak<RuntimeInner>,
        id: ResourceSlotId,
        scope: ScopeId,
        resource: Resource<T>,
    ) -> Self {
        Self {
            runtime,
            id,
            scope,
            resource: resource.id(),
            _type: PhantomData,
        }
    }

    pub fn id(&self) -> ResourceSlotId {
        self.id
    }

    pub fn scope(&self) -> ScopeId {
        self.scope
    }

    pub fn resource_id(&self) -> ResourceId {
        self.resource
    }

    pub fn is_live(&self, app: &Application) -> bool {
        self.runtime.upgrade().is_some_and(|runtime| {
            Rc::ptr_eq(&runtime, app.runtime()) && runtime.resources.borrow().is_live(self.id)
        })
    }

    pub fn revision(&self, app: &Application) -> Result<u64, ResourceError> {
        let runtime = self.runtime_for(app)?;
        runtime.resources.borrow().revision(self.id)
    }

    pub(crate) fn runtime_for(&self, app: &Application) -> Result<Rc<RuntimeInner>, ResourceError> {
        let runtime = self
            .runtime
            .upgrade()
            .ok_or(ResourceError::StaleSlot { slot: self.id })?;
        if Rc::ptr_eq(&runtime, app.runtime()) {
            Ok(runtime)
        } else {
            Err(ResourceError::WrongApplication)
        }
    }
}

impl<T> Clone for ResourceSlot<T> {
    fn clone(&self) -> Self {
        Self {
            runtime: self.runtime.clone(),
            id: self.id,
            scope: self.scope,
            resource: self.resource,
            _type: PhantomData,
        }
    }
}

impl<T> std::fmt::Debug for ResourceSlot<T> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ResourceSlot")
            .field("id", &self.id)
            .field("scope", &self.scope)
            .field("resource", &self.resource)
            .finish()
    }
}

/// One coalesced committed Resource-slot revision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResourceChange {
    slot: ResourceSlotId,
    resource: ResourceId,
    scope: ScopeId,
    revision: u64,
}

impl ResourceChange {
    pub(crate) fn new(
        slot: ResourceSlotId,
        resource: ResourceId,
        scope: ScopeId,
        revision: u64,
    ) -> Self {
        Self {
            slot,
            resource,
            scope,
            revision,
        }
    }

    pub fn slot(&self) -> ResourceSlotId {
        self.slot
    }

    pub fn resource_id(&self) -> ResourceId {
        self.resource
    }

    pub fn scope(&self) -> ScopeId {
        self.scope
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }
}
