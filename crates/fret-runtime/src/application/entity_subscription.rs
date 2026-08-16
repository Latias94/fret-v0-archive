use std::marker::PhantomData;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};

use crate::census::CodeCarrierKind;
use crate::entity::{EntityError, EntityId, EntityUpdateAdmission};
use crate::execution::DispatcherHandle;
use crate::extension::{
    ExtensionFailure, ExtensionSessionBinding, ExtensionSessionCx, ManagedSubscriptionRecipe,
};
use crate::owner::CodeOrigin;
use crate::restart::RuntimeRestartReason;
use crate::subscription::source::{
    Source, SourceActivation, SourceActivationError, SourceDescriptor, SourceFailurePhase,
    SourceReceiver, SourceRegistrationPermit, descriptor_for,
};
use crate::subscription::{
    ENTITY_SOURCE_CAPACITY, EntitySubscriptionDispatchError, EntitySubscriptionRoute,
    ExtensionSubscriptionRoute, ManagedEntitySourceRegistration,
    ManagedExtensionSourceRegistration, SourceDriverPermit, Subscription, SubscriptionError,
};
use crate::task::dispose_panic_payload;

use super::{Application, AsyncDispatchProgress};

enum EntitySubscriptionDispatchOutcome {
    Continue,
    Cancel,
    Fail,
}

pub(crate) struct PreparedExtensionSubscription<S> {
    binding: ExtensionSessionBinding,
    prepared: PreparedManagedSubscription<S>,
}

pub(crate) struct PreparedManagedSubscription<S> {
    origin: CodeOrigin,
    label: &'static str,
    descriptor: SourceDescriptor,
    dispatcher: DispatcherHandle,
    source_permit: SourceRegistrationPermit,
    driver_permit: SourceDriverPermit,
    _source: PhantomData<fn(S) -> S>,
}

pub(crate) struct RegisteredManagedSubscription {
    subscription: Subscription,
    activation: SourceActivation,
}

impl RegisteredManagedSubscription {
    pub(crate) fn subscription(&self) -> &Subscription {
        &self.subscription
    }

    fn into_parts(self) -> (Subscription, SourceActivation) {
        (self.subscription, self.activation)
    }
}

impl<S> PreparedExtensionSubscription<S> {
    pub(crate) const fn local_key(&self) -> crate::extension::LocalContributionKey {
        self.binding.local_key
    }
}

impl Application {
    pub(crate) fn prepare_extension_subscription<S>(
        &mut self,
        binding: ExtensionSessionBinding,
        label: &'static str,
        source: &S,
    ) -> Result<PreparedExtensionSubscription<S>, SubscriptionError>
    where
        S: Source,
    {
        binding.entry.require(self)?;
        let prepared =
            self.prepare_managed_subscription_from_origin(binding.origin, label, source)?;

        binding.entry.require(self)?;
        self.validate_origin_for_activation(binding.origin)?;
        Ok(PreparedExtensionSubscription { binding, prepared })
    }

    pub(crate) fn prepare_managed_subscription_from_origin<S>(
        &mut self,
        origin: CodeOrigin,
        label: &'static str,
        source: &S,
    ) -> Result<PreparedManagedSubscription<S>, SubscriptionError>
    where
        S: Source,
    {
        let descriptor = descriptor_for(source);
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

        self.validate_origin_for_activation(origin)?;
        Ok(PreparedManagedSubscription {
            origin,
            label,
            descriptor,
            dispatcher,
            source_permit,
            driver_permit,
            _source: PhantomData,
        })
    }

    pub(crate) fn start_prepared_extension_subscription<S, C>(
        &mut self,
        prepared: PreparedExtensionSubscription<S>,
        recipe: ManagedSubscriptionRecipe<S, C>,
    ) -> Result<Subscription, SubscriptionError>
    where
        S: Source,
        C: FnMut(S::Event, &mut ExtensionSessionCx<'_>) -> Result<(), ExtensionFailure> + 'static,
    {
        let PreparedExtensionSubscription { binding, prepared } = prepared;
        let (source, callback) = recipe.into_parts();
        let registered = self.register_prepared_managed_subscription(
            prepared,
            binding.extension,
            binding.local_key,
            None,
            callback,
        );
        self.activate_registered_managed_subscription(registered, source)
    }

    pub(crate) fn register_prepared_managed_subscription<S, C>(
        &mut self,
        prepared: PreparedManagedSubscription<S>,
        extension: crate::extension::ExtensionId,
        local_key: crate::extension::LocalContributionKey,
        scope: Option<crate::resource::ScopeId>,
        callback: C,
    ) -> RegisteredManagedSubscription
    where
        S: Source,
        C: FnMut(S::Event, &mut ExtensionSessionCx<'_>) -> Result<(), ExtensionFailure> + 'static,
    {
        let PreparedManagedSubscription {
            origin,
            label,
            descriptor,
            dispatcher,
            source_permit,
            driver_permit,
            _source: _,
        } = prepared;
        let route = ExtensionSubscriptionRoute::new::<S, C>(callback);
        let carrier =
            self.inner
                .register_carrier(origin, CodeCarrierKind::ExternalRegistration, label);
        let (subscription, ticket, inbox) = self
            .inner
            .subscriptions
            .borrow_mut()
            .register_managed_extension_source(
                ManagedExtensionSourceRegistration {
                    origin,
                    carrier,
                    label,
                    extension,
                    local_key,
                    scope,
                    descriptor,
                    route,
                },
                |subscription| {
                    self.inner.entity_source_events.create_inbox(
                        subscription,
                        origin,
                        source_permit,
                    )
                },
            );
        let ingress = ticket.ingress();
        let receiver = SourceReceiver::application(ingress, inbox, dispatcher.clone());
        let activation = SourceActivation::new(receiver, ticket, driver_permit);
        RegisteredManagedSubscription {
            subscription,
            activation,
        }
    }

    pub(crate) fn activate_registered_managed_subscription<S>(
        &mut self,
        registered: RegisteredManagedSubscription,
        source: S,
    ) -> Result<Subscription, SubscriptionError>
    where
        S: Source,
    {
        let (subscription, activation) = registered.into_parts();
        let origin = subscription.origin();
        let activated = catch_unwind(AssertUnwindSafe(|| source.activate(activation)));
        match activated {
            Ok(Ok(receipt)) if receipt.validates(subscription.id()) => Ok(subscription),
            Ok(Ok(_)) => {
                subscription.fail_source_for_runtime(
                    SourceFailurePhase::Activation,
                    "the source returned an activation receipt for another Subscription",
                );
                subscription.cancel();
                self.inner.poison_owner(origin.owner());
                // The enclosing Extension activation owns the terminal disposition and its
                // runtime-clock deadline arbitration. Do not publish a driver-level restart here.
                Err(SourceActivationError::new(
                    "the source returned an activation receipt for another Subscription",
                )
                .into())
            }
            Ok(Err(error)) => {
                let subscription_id = subscription.id();
                subscription.record_source_failure(SourceFailurePhase::Activation, error.message());
                subscription.cancel();
                if let Err(panic) = catch_unwind(AssertUnwindSafe(|| {
                    drop(subscription);
                    self.inner
                        .reap_acknowledged_subscription_preserving_activation_failure(
                            subscription_id,
                        );
                })) {
                    let _ = dispose_panic_payload(panic);
                }
                Err(error.into())
            }
            Err(panic) => {
                let subscription_id = subscription.id();
                subscription.record_source_failure(
                    SourceFailurePhase::Activation,
                    "the source activator panicked",
                );
                subscription.cancel();
                self.inner.poison_owner(origin.owner());
                if let Err(cleanup_panic) = catch_unwind(AssertUnwindSafe(|| {
                    drop(subscription);
                    self.inner
                        .reap_acknowledged_subscription_preserving_activation_failure(
                            subscription_id,
                        );
                })) {
                    let _ = dispose_panic_payload(cleanup_panic);
                }
                // The enclosing Extension activation records either ActivationPanic or the
                // runtime-owned deadline before this panic reaches transaction cleanup.
                resume_unwind(panic)
            }
        }
    }

    pub(crate) fn abort_registered_managed_subscription_before_activation(
        &mut self,
        registered: RegisteredManagedSubscription,
    ) -> Result<(), SubscriptionError> {
        let (subscription, activation) = registered.into_parts();
        let subscription_id = subscription.id();
        let origin = subscription.origin();
        drop(activation);
        drop(subscription);
        self.reap_staged_managed_subscription(subscription_id, origin)
    }

    fn reap_staged_managed_subscription(
        &mut self,
        subscription: crate::subscription::SubscriptionId,
        origin: CodeOrigin,
    ) -> Result<(), SubscriptionError> {
        let record = {
            let subscriptions = self.inner.subscriptions.borrow();
            let record = subscriptions
                .get(subscription)
                .ok_or(SubscriptionError::Stale { subscription })?;
            if record.origin != origin || !record.is_reapable() || record.is_failed() {
                return Err(SubscriptionError::Stale { subscription });
            }
            drop(subscriptions);
            self.inner
                .subscriptions
                .borrow_mut()
                .remove(subscription)
                .ok_or(SubscriptionError::Stale { subscription })?
        };
        let outcome = self
            .inner
            .drop_subscription_record_with_restart_policy(record, false);
        if let Some(panic) = outcome {
            let _ = dispose_panic_payload(panic);
            return Err(SubscriptionError::Activation(SourceActivationError::new(
                "the staged Subscription callback could not be released",
            )));
        }
        self.inner
            .reap_window_subscription_sources_preserving_primary([subscription]);
        Ok(())
    }

    pub(crate) fn start_entity_subscription<V, S, C>(
        &mut self,
        entity: EntityId,
        execution_origin: CodeOrigin,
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
        let descriptor = descriptor_for(&source);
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
        let target = self.bind_entity_work_target(entity, execution_origin)?;

        let carrier = self.inner.register_carrier(
            execution_origin,
            CodeCarrierKind::ExternalRegistration,
            label,
        );
        let route = EntitySubscriptionRoute::new::<V, S, C>(target, execution_origin, callback);
        let (subscription, ticket, inbox) = self
            .inner
            .subscriptions
            .borrow_mut()
            .register_managed_entity_source(
                ManagedEntitySourceRegistration {
                    carrier,
                    label,
                    descriptor,
                    route,
                },
                |subscription| {
                    self.inner.entity_source_events.create_inbox(
                        subscription,
                        execution_origin,
                        source_permit,
                    )
                },
            );
        let ingress = ticket.ingress();
        let receiver = SourceReceiver::entity(ingress, inbox, dispatcher.clone());
        let activation = SourceActivation::new(receiver, ticket, driver_permit);
        let activated = catch_unwind(AssertUnwindSafe(|| source.activate(activation)));
        match activated {
            Ok(Ok(receipt)) if receipt.validates(subscription.id()) => Ok(subscription),
            Ok(Ok(_)) => {
                subscription.fail_source_for_runtime(
                    SourceFailurePhase::Activation,
                    "the source returned an activation receipt for another Subscription",
                );
                self.inner.poison_owner(execution_origin.owner());
                self.inner
                    .request_restart(RuntimeRestartReason::SubscriptionDriverFailed {
                        owner: execution_origin.owner(),
                        subscription: subscription.id(),
                    });
                Err(SourceActivationError::new(
                    "the source returned an activation receipt for another Subscription",
                )
                .into())
            }
            Ok(Err(error)) => {
                let subscription_id = subscription.id();
                subscription.record_source_failure(SourceFailurePhase::Activation, error.message());
                drop(subscription);
                self.inner.reap_acknowledged_subscription(subscription_id);
                Err(error.into())
            }
            Err(panic) => {
                subscription.fail_source_for_runtime(
                    SourceFailurePhase::Activation,
                    "the source activator panicked",
                );
                self.inner.poison_owner(execution_origin.owner());
                self.inner
                    .request_restart(RuntimeRestartReason::SubscriptionDriverFailed {
                        owner: execution_origin.owner(),
                        subscription: subscription.id(),
                    });
                resume_unwind(panic)
            }
        }
    }

    pub(super) fn dispatch_entity_subscription_events(
        &mut self,
        limit: usize,
    ) -> AsyncDispatchProgress {
        if self.require_user_dispatch_open().is_err() {
            return AsyncDispatchProgress::default();
        }
        if let Some((subscription, origin)) =
            self.inner.entity_source_events.take_accounting_failure()
        {
            self.record_entity_source_failure(
                subscription,
                SourceFailurePhase::Accounting,
                "the Entity source ready queue lost an exact wake envelope",
            );
            self.fail_entity_subscription(
                subscription,
                origin,
                RuntimeRestartReason::AsyncWorkAccounting {
                    owner: origin.owner(),
                },
            );
            return AsyncDispatchProgress::maintenance();
        }

        let mut callbacks = 0;
        while callbacks < limit {
            let ready = self
                .inner
                .entity_source_events
                .take_ready(limit - callbacks);
            if ready.is_empty() {
                break;
            }
            callbacks = callbacks.saturating_add(ready.len());
            for ready in ready {
                let subscription = ready.subscription();
                let entity_head = self
                    .inner
                    .subscriptions
                    .borrow()
                    .entity_event_head(subscription);
                let Some(head) = entity_head else {
                    let extension_head = self
                        .inner
                        .subscriptions
                        .borrow()
                        .extension_event_head(subscription);
                    if let Some(head) = extension_head
                        && ready.matches(head.origin, &head.inbox)
                    {
                        self.dispatch_extension_subscription_event(
                            subscription,
                            head.origin,
                            head.extension,
                            head.local_key,
                            head.scope,
                            &head.inbox,
                        );
                    }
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
                match self
                    .inner
                    .entity_update_admission(head.target.entity(), head.target.origin())
                {
                    EntityUpdateAdmission::Busy => {
                        self.inner
                            .entity_source_events
                            .defer(head.target.entity(), &head.inbox);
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
                    self.record_entity_source_failure(
                        subscription,
                        SourceFailurePhase::Accounting,
                        "the Entity source route was missing while its inbox was ready",
                    );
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
                    Ok(Ok(Err(EntitySubscriptionDispatchError::Decode(error)))) => {
                        self.record_entity_source_failure(
                            subscription,
                            SourceFailurePhase::Decode,
                            error.message(),
                        );
                        EntitySubscriptionDispatchOutcome::Cancel
                    }
                    Ok(Ok(Err(EntitySubscriptionDispatchError::Entity(
                        EntityError::Stale { .. } | EntityError::Owner(_) | EntityError::Runtime(_),
                    ))))
                    | Ok(Err(SubscriptionError::Stale { .. })) => {
                        EntitySubscriptionDispatchOutcome::Cancel
                    }
                    Ok(Ok(Err(EntitySubscriptionDispatchError::Entity(_)))) | Ok(Err(_)) => {
                        self.record_entity_source_failure(
                            subscription,
                            SourceFailurePhase::Accounting,
                            "the Entity source callback could not enter its exact runtime route",
                        );
                        EntitySubscriptionDispatchOutcome::Fail
                    }
                    Err(panic) => {
                        // `invoke_validated_subscription` already fenced the source and retained the
                        // active-execution census blocker. Preserve the route for supervised restart.
                        std::mem::forget(taken.route);
                        resume_unwind(panic)
                    }
                };
                if !self.restore_entity_subscription_route(subscription, taken.origin, taken.route)
                {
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
            if !self.user_dispatch_open() {
                break;
            }
        }
        AsyncDispatchProgress::callbacks(callbacks)
    }

    fn dispatch_extension_subscription_event(
        &mut self,
        subscription: crate::subscription::SubscriptionId,
        origin: CodeOrigin,
        extension: crate::extension::ExtensionId,
        local_key: crate::extension::LocalContributionKey,
        scope: Option<crate::resource::ScopeId>,
        inbox: &std::sync::Arc<crate::subscription::EntitySourceInbox>,
    ) {
        if self.validate_origin(origin).is_err() {
            inbox.close();
            if let Some(record) = self.inner.subscriptions.borrow().get(subscription) {
                record.cancel();
            }
            return;
        }
        if let Some(scope) = scope
            && self
                .inner
                .extensions
                .borrow()
                .validate_active_child_subscription(
                    extension,
                    local_key,
                    scope,
                    subscription,
                    origin,
                )
                .is_err()
        {
            inbox.close();
            if let Some(record) = self.inner.subscriptions.borrow().get(subscription) {
                record.cancel();
            }
            return;
        }
        let Some(payload) = inbox.take_one() else {
            return;
        };
        let Some(mut taken) = self
            .inner
            .subscriptions
            .borrow_mut()
            .take_extension_route(subscription)
        else {
            self.record_entity_source_failure(
                subscription,
                SourceFailurePhase::Accounting,
                "the Extension source route was missing while its inbox was ready",
            );
            self.fail_entity_subscription(
                subscription,
                origin,
                RuntimeRestartReason::AsyncWorkAccounting {
                    owner: origin.owner(),
                },
            );
            return;
        };
        if taken.origin != origin
            || taken.extension != extension
            || taken.local_key != local_key
            || taken.scope != scope
        {
            self.record_entity_source_failure(
                subscription,
                SourceFailurePhase::Accounting,
                "the Extension source route changed identity while its inbox was ready",
            );
            self.fail_entity_subscription(
                subscription,
                origin,
                RuntimeRestartReason::AsyncWorkAccounting {
                    owner: origin.owner(),
                },
            );
            std::mem::forget(taken.route);
            return;
        }
        let payload = payload.into_payload();
        let route_origin = taken.origin;
        let dispatched = catch_unwind(AssertUnwindSafe(|| {
            self.invoke_managed_subscription_ingress(
                taken.capability,
                &taken.ingress,
                "Extension Subscription callback",
                |app| {
                    taken
                        .route
                        .dispatch(app, extension, local_key, route_origin, payload)
                },
            )
        }));
        let outcome = match dispatched {
            Ok(Ok(Ok(()))) => EntitySubscriptionDispatchOutcome::Continue,
            Ok(Ok(Err(error))) => {
                self.record_entity_source_failure(subscription, error.phase(), error.message());
                EntitySubscriptionDispatchOutcome::Cancel
            }
            Ok(Err(SubscriptionError::Stale { .. })) => EntitySubscriptionDispatchOutcome::Cancel,
            Ok(Err(_)) => {
                self.record_entity_source_failure(
                    subscription,
                    SourceFailurePhase::Accounting,
                    "the Extension source callback could not enter its exact runtime route",
                );
                EntitySubscriptionDispatchOutcome::Fail
            }
            Err(panic) => {
                if let Some((phase, message)) = taken.route.panic_failure()
                    && let Err(attribution_panic) = catch_unwind(AssertUnwindSafe(|| {
                        self.record_entity_source_failure(subscription, phase, message);
                    }))
                {
                    self.inner
                        .record_carrier_accounting_fault_isolated(origin.owner());
                    let _ = dispose_panic_payload(attribution_panic);
                }
                std::mem::forget(taken.route);
                resume_unwind(panic)
            }
        };
        if !self.restore_extension_subscription_route(subscription, taken.origin, taken.route) {
            return;
        }
        match outcome {
            EntitySubscriptionDispatchOutcome::Continue => {}
            EntitySubscriptionDispatchOutcome::Cancel => {
                if let Some(record) = self.inner.subscriptions.borrow().get(subscription) {
                    record.cancel();
                }
            }
            EntitySubscriptionDispatchOutcome::Fail => self.fail_entity_subscription(
                subscription,
                origin,
                RuntimeRestartReason::AsyncWorkAccounting {
                    owner: origin.owner(),
                },
            ),
        }
    }

    fn restore_extension_subscription_route(
        &self,
        subscription: crate::subscription::SubscriptionId,
        origin: CodeOrigin,
        route: ExtensionSubscriptionRoute,
    ) -> bool {
        let restored = self
            .inner
            .subscriptions
            .borrow_mut()
            .restore_extension_route(subscription, route);
        match restored {
            Ok(()) => true,
            Err(route) => {
                self.record_entity_source_failure(
                    subscription,
                    SourceFailurePhase::Accounting,
                    "the Extension source route could not be restored after callback dispatch",
                );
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
                self.record_entity_source_failure(
                    subscription,
                    SourceFailurePhase::Accounting,
                    "the Entity source route could not be restored after callback dispatch",
                );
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

    fn record_entity_source_failure(
        &self,
        subscription: crate::subscription::SubscriptionId,
        phase: SourceFailurePhase,
        message: impl AsRef<str>,
    ) {
        if let Some(record) = self.inner.subscriptions.borrow().get(subscription) {
            record.record_source_failure(phase, message);
        }
    }
}
