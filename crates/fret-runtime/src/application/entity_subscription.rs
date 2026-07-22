use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};

use crate::census::CodeCarrierKind;
use crate::entity::{EntityError, EntityId, EntityUpdateAdmission};
use crate::owner::CodeOrigin;
use crate::restart::RuntimeRestartReason;
use crate::subscription::source::{
    Source, SourceActivation, SourceActivationError, SourceReceiver,
};
use crate::subscription::{
    ENTITY_SOURCE_CAPACITY, EntitySubscriptionDispatchError, EntitySubscriptionRoute,
    SourceDriverPermit, Subscription, SubscriptionError,
};

use super::Application;

enum EntitySubscriptionDispatchOutcome {
    Continue,
    Cancel,
    Fail,
}

impl Application {
    pub(crate) fn start_entity_subscription<V, S, C>(
        &mut self,
        entity: EntityId,
        origin: CodeOrigin,
        label: &'static str,
        source: S,
        callback: C,
    ) -> Result<Subscription, SubscriptionError>
    where
        V: 'static,
        S: Source,
        C: for<'a> FnMut(&mut V, S::Event, &mut crate::entity::UpdateCx<'a, V>) + 'static,
    {
        self.require_user_dispatch_open()?;
        let descriptor = source.descriptor();
        let (dispatcher, spawner) = self
            .execution_ports()
            .ok_or(SubscriptionError::ExecutionUnavailable)?;
        let source_permit = self.inner.entity_source_events.reserve_source().ok_or(
            SubscriptionError::SourceCapacity {
                limit: ENTITY_SOURCE_CAPACITY,
            },
        )?;
        let driver_permit = SourceDriverPermit::reserve(descriptor.driver_kind(), spawner.as_ref())
            .map_err(|reason| SubscriptionError::ExecutionRejected { reason })?;

        // Every process-lifetime admission succeeds before owner/code-bearing state is registered.
        self.require_user_dispatch_open()?;
        self.validate_origin(origin)?;
        if self.entity_origin(entity)? != origin {
            return Err(EntityError::Stale { entity }.into());
        }

        let carrier = self.inner.register_static_carrier(
            origin,
            CodeCarrierKind::ExternalRegistration,
            label,
        );
        let route = EntitySubscriptionRoute::new::<V, S, C>(entity, callback);
        let (subscription, ticket, inbox) = self
            .inner
            .subscriptions
            .borrow_mut()
            .register_managed_entity_source(
                origin,
                carrier,
                label,
                entity,
                |subscription| {
                    self.inner.entity_source_events.create_inbox(
                        subscription,
                        origin,
                        source_permit,
                    )
                },
                route,
            );
        let ingress = ticket.ingress();
        let receiver = SourceReceiver::entity(ingress, inbox, dispatcher.clone());
        let activation = SourceActivation::new(receiver, ticket, driver_permit);
        let activated = catch_unwind(AssertUnwindSafe(|| source.activate(activation)));
        match activated {
            Ok(Ok(receipt)) if receipt.validates(subscription.id()) => Ok(subscription),
            Ok(Ok(_)) => {
                subscription.fail_for_runtime();
                self.inner.poison_owner(origin.owner());
                self.inner
                    .request_restart(RuntimeRestartReason::SubscriptionDriverFailed {
                        owner: origin.owner(),
                        subscription: subscription.id(),
                    });
                Err(SourceActivationError::new(
                    "the source returned an activation receipt for another Subscription",
                )
                .into())
            }
            Ok(Err(error)) => {
                let subscription_id = subscription.id();
                drop(subscription);
                self.inner.reap_acknowledged_subscription(subscription_id);
                Err(error.into())
            }
            Err(panic) => {
                subscription.fail_for_runtime();
                self.inner.poison_owner(origin.owner());
                self.inner
                    .request_restart(RuntimeRestartReason::SubscriptionDriverFailed {
                        owner: origin.owner(),
                        subscription: subscription.id(),
                    });
                resume_unwind(panic)
            }
        }
    }

    pub(super) fn dispatch_entity_subscription_events(&mut self) -> bool {
        if self.require_user_dispatch_open().is_err() {
            return false;
        }
        if self.inner.entity_source_events.take_accounting_failure() {
            self.inner
                .request_restart(RuntimeRestartReason::AsyncWorkAccounting {
                    owner: self.owner(),
                });
            return true;
        }

        let ready = self.inner.entity_source_events.take_ready();
        let did_work = !ready.is_empty();
        for ready in ready {
            let subscription = ready.subscription();
            let Some(head) = self
                .inner
                .subscriptions
                .borrow()
                .entity_event_head(subscription)
            else {
                continue;
            };
            if !ready.matches(head.origin, &head.inbox) {
                continue;
            }
            if self.validate_origin(head.origin).is_err() {
                head.inbox.close();
                if let Some(record) = self.inner.subscriptions.borrow().get(subscription) {
                    record.cancel();
                }
                continue;
            }
            match self.inner.entity_update_admission(head.target, head.origin) {
                EntityUpdateAdmission::Busy => {
                    self.inner
                        .entity_source_events
                        .defer(head.target, &head.inbox);
                    continue;
                }
                EntityUpdateAdmission::Gone => {
                    head.inbox.close();
                    if let Some(record) = self.inner.subscriptions.borrow().get(subscription) {
                        record.cancel();
                    }
                    continue;
                }
                EntityUpdateAdmission::Ready => {}
            }
            let Some(payload) = head.inbox.take_one() else {
                continue;
            };
            let Some(mut taken) = self
                .inner
                .subscriptions
                .borrow_mut()
                .take_entity_route(subscription)
            else {
                self.fail_entity_subscription(
                    subscription,
                    head.origin,
                    RuntimeRestartReason::AsyncWorkAccounting {
                        owner: head.origin.owner(),
                    },
                );
                break;
            };
            let payload = payload.into_payload();
            let dispatched = catch_unwind(AssertUnwindSafe(|| {
                self.invoke_managed_subscription_ingress(
                    taken.capability,
                    &taken.ingress,
                    "Entity Subscription callback",
                    |app| taken.route.dispatch(app, payload),
                )
            }));
            let outcome = match dispatched {
                Ok(Ok(Ok(()))) => EntitySubscriptionDispatchOutcome::Continue,
                Ok(Ok(Err(EntitySubscriptionDispatchError::Decode))) => {
                    EntitySubscriptionDispatchOutcome::Cancel
                }
                Ok(Ok(Err(EntitySubscriptionDispatchError::Entity(
                    EntityError::Stale { .. } | EntityError::Owner(_) | EntityError::Runtime(_),
                ))))
                | Ok(Err(SubscriptionError::Stale { .. })) => {
                    EntitySubscriptionDispatchOutcome::Cancel
                }
                Ok(Ok(Err(EntitySubscriptionDispatchError::Entity(_)))) | Ok(Err(_)) => {
                    EntitySubscriptionDispatchOutcome::Fail
                }
                Err(panic) => {
                    // `invoke_validated_subscription` already fenced the source and retained the
                    // active-execution census blocker. Preserve the route for supervised restart.
                    std::mem::forget(taken.route);
                    resume_unwind(panic)
                }
            };
            if !self.restore_entity_subscription_route(subscription, taken.origin, taken.route) {
                break;
            }
            match outcome {
                EntitySubscriptionDispatchOutcome::Continue => {}
                EntitySubscriptionDispatchOutcome::Cancel => {
                    if let Some(record) = self.inner.subscriptions.borrow().get(subscription) {
                        record.cancel();
                    }
                }
                EntitySubscriptionDispatchOutcome::Fail => {
                    self.fail_entity_subscription(
                        subscription,
                        taken.origin,
                        RuntimeRestartReason::AsyncWorkAccounting {
                            owner: taken.origin.owner(),
                        },
                    );
                    break;
                }
            }
        }
        if self.user_dispatch_open() && self.inner.entity_source_events.has_runnable_work() {
            self.inner.wake_async_work();
        }
        did_work
    }

    fn restore_entity_subscription_route(
        &self,
        subscription: crate::subscription::SubscriptionId,
        origin: CodeOrigin,
        route: EntitySubscriptionRoute,
    ) -> bool {
        let restored = self
            .inner
            .subscriptions
            .borrow_mut()
            .restore_entity_route(subscription, route);
        match restored {
            Ok(()) => true,
            Err(route) => {
                self.fail_entity_subscription(
                    subscription,
                    origin,
                    RuntimeRestartReason::AsyncWorkAccounting {
                        owner: origin.owner(),
                    },
                );
                std::mem::forget(route);
                false
            }
        }
    }

    fn fail_entity_subscription(
        &self,
        subscription: crate::subscription::SubscriptionId,
        origin: CodeOrigin,
        reason: RuntimeRestartReason,
    ) {
        if let Some(record) = self.inner.subscriptions.borrow().get(subscription) {
            record.fail();
        }
        self.inner.poison_owner(origin.owner());
        self.inner.request_restart(reason);
    }
}
