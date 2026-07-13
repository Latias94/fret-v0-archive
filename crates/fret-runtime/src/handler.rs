use crate::application::Application;
use crate::census::Census;
use crate::code_registry::{CodeRegistry, CodeSlotId};
use crate::entity::{Entity, EntityError, EntityId, UpdateCx};
use crate::owner::{CodeOrigin, OwnerError};
use crate::restart::RuntimeEntryError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum HandlerCategory {
    Event,
    Action,
    Command,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum HandlerTarget {
    Application,
    Entity(EntityId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct HandlerRoute {
    category: HandlerCategory,
    target: HandlerTarget,
}

impl HandlerRoute {
    pub const fn new(category: HandlerCategory, target: HandlerTarget) -> Self {
        Self { category, target }
    }

    pub const fn category(self) -> HandlerCategory {
        self.category
    }

    pub const fn target(self) -> HandlerTarget {
        self.target
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct HandlerId {
    pub(crate) origin: CodeOrigin,
    pub(crate) slot: CodeSlotId,
}

impl HandlerId {
    pub(crate) fn new(origin: CodeOrigin, slot: CodeSlotId) -> Self {
        Self { origin, slot }
    }

    pub(crate) fn origin(self) -> CodeOrigin {
        self.origin
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum HandlerError {
    #[error(transparent)]
    Runtime(#[from] RuntimeEntryError),
    #[error("handler {handler:?} is stale")]
    Stale { handler: HandlerId },
    #[error("handler is already executing")]
    Busy,
    #[error("handler category does not match the dispatch route")]
    CategoryMismatch,
    #[error("handler target does not match the dispatch route")]
    TargetMismatch,
    #[error("handler target is stale")]
    TargetStale,
    #[error("Extension-owned handlers are controlled by their Extension activation capability")]
    ExtensionCapabilityRequired,
    #[error(transparent)]
    Owner(#[from] OwnerError),
}

pub struct HandlerCx<'a> {
    pub(crate) app: &'a mut Application,
}

impl<'a> HandlerCx<'a> {
    pub(crate) fn new(app: &'a mut Application) -> Self {
        Self { app }
    }

    pub fn census(&self) -> Census<'_> {
        self.app.census()
    }

    pub fn update<T: 'static, R>(
        &mut self,
        entity: &Entity<T>,
        update: impl FnOnce(&mut T, &mut UpdateCx<'_, T>) -> R,
    ) -> Result<R, EntityError> {
        entity.update(self.app, update)
    }

    pub fn invoke_handler(
        &mut self,
        handler: HandlerId,
        route: HandlerRoute,
    ) -> Result<(), HandlerError> {
        self.app.invoke_handler(handler, route)
    }
}

pub(crate) type HandlerFn = Box<dyn for<'a> FnMut(&mut HandlerCx<'a>)>;
pub(crate) type HandlerRegistry = CodeRegistry<HandlerFn, HandlerRoute>;
