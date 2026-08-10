use std::sync::Arc;

use crate::application::Application;
use crate::entity::{EntityError, EntityId, EntityWorkTarget, UpdateCx};
use crate::owner::CodeOrigin;

use super::source::{EntitySourceInbox, Source, SourceDecodeError, SourceDescriptor};

type EntityEventDispatch = Box<
    dyn FnMut(
            &mut Application,
            EntityWorkTarget,
            CodeOrigin,
            Arc<[u8]>,
        ) -> Result<(), EntitySubscriptionDispatchError>
        + 'static,
>;

pub(crate) enum EntitySubscriptionDispatchError {
    Decode(SourceDecodeError),
    Entity(EntityError),
}

/// Main-thread-only typed route from one code-free source payload into its owning Entity.
pub(crate) struct EntitySubscriptionRoute {
    target: EntityWorkTarget,
    execution_origin: CodeOrigin,
    dispatch: EntityEventDispatch,
}

impl EntitySubscriptionRoute {
    pub(crate) fn new<V, S, C>(
        target: EntityWorkTarget,
        execution_origin: CodeOrigin,
        mut callback: C,
    ) -> Self
    where
        V: 'static,
        S: Source,
        C: for<'a> FnMut(&mut V, S::Event, &mut UpdateCx<'a, V>) + 'static,
    {
        Self {
            target,
            execution_origin,
            dispatch: Box::new(move |app, target, execution_origin, payload| {
                let event = S::decode(payload).map_err(EntitySubscriptionDispatchError::Decode)?;
                let scope = app.app_scope();
                let callback = &mut callback;
                app.update_entity_by_id_from_origin_with_recovery(
                    target.entity(),
                    execution_origin,
                    scope,
                    None,
                    "Entity Subscription event",
                    move |entity, cx| callback(entity, event, cx),
                )
                .map_err(EntitySubscriptionDispatchError::Entity)
            }),
        }
    }

    pub(crate) const fn target_binding(&self) -> EntityWorkTarget {
        self.target
    }

    pub(crate) const fn execution_origin(&self) -> CodeOrigin {
        self.execution_origin
    }

    pub(crate) fn dispatch(
        &mut self,
        app: &mut Application,
        payload: Arc<[u8]>,
    ) -> Result<(), EntitySubscriptionDispatchError> {
        (self.dispatch)(app, self.target, self.execution_origin, payload)
    }
}

pub(crate) struct EntitySubscriptionState {
    pub(crate) target: EntityWorkTarget,
    pub(crate) descriptor: SourceDescriptor,
    pub(crate) inbox: Arc<EntitySourceInbox>,
    pub(crate) route: Option<EntitySubscriptionRoute>,
}

impl EntitySubscriptionState {
    pub(crate) const fn target(&self) -> EntityId {
        self.target.entity()
    }

    pub(crate) const fn target_binding(&self) -> EntityWorkTarget {
        self.target
    }
}
