use std::sync::Arc;

use crate::application::Application;
use crate::entity::{EntityError, EntityId, UpdateCx};

use super::source::{EntitySourceInbox, Source, SourceDecodeError, SourceDescriptor};

type EntityEventDispatch = Box<
    dyn FnMut(&mut Application, EntityId, Arc<[u8]>) -> Result<(), EntitySubscriptionDispatchError>
        + 'static,
>;

pub(crate) enum EntitySubscriptionDispatchError {
    Decode(SourceDecodeError),
    Entity(EntityError),
}

/// Main-thread-only typed route from one code-free source payload into its owning Entity.
pub(crate) struct EntitySubscriptionRoute {
    target: EntityId,
    dispatch: EntityEventDispatch,
}

impl EntitySubscriptionRoute {
    pub(crate) fn new<V, S, C>(target: EntityId, mut callback: C) -> Self
    where
        V: 'static,
        S: Source,
        C: for<'a> FnMut(&mut V, S::Event, &mut UpdateCx<'a, V>) + 'static,
    {
        Self {
            target,
            dispatch: Box::new(move |app, target, payload| {
                let event = S::decode(payload).map_err(EntitySubscriptionDispatchError::Decode)?;
                let scope = app.app_scope();
                let callback = &mut callback;
                app.update_entity_by_id(
                    target,
                    scope,
                    "Entity Subscription event",
                    move |entity, cx| callback(entity, event, cx),
                )
                .map_err(EntitySubscriptionDispatchError::Entity)
            }),
        }
    }

    pub(crate) const fn target(&self) -> EntityId {
        self.target
    }

    pub(crate) fn dispatch(
        &mut self,
        app: &mut Application,
        payload: Arc<[u8]>,
    ) -> Result<(), EntitySubscriptionDispatchError> {
        (self.dispatch)(app, self.target, payload)
    }
}

pub(crate) struct EntitySubscriptionState {
    pub(crate) target: EntityId,
    pub(crate) descriptor: SourceDescriptor,
    pub(crate) inbox: Arc<EntitySourceInbox>,
    pub(crate) route: Option<EntitySubscriptionRoute>,
}

impl EntitySubscriptionState {
    pub(crate) const fn target(&self) -> EntityId {
        self.target
    }
}
