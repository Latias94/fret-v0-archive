use std::collections::{HashMap, HashSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::{Rc, Weak};
use std::sync::Arc;

use slotmap::SlotMap;

use crate::application::RuntimeInner;
use crate::execution::{DispatcherHandle, FutureSpawnRejectReason, FutureSpawner};
use crate::owner::{CodeOrigin, RuntimeId};
use crate::subscription::source::{
    SourceActivationError, SourceActivationReceipt, SourceDecodeError, SourceDescriptor,
    SourceDriverKind, SourceDriverPermit, SourceFailureDiagnostic, SourceFailurePhase,
    SourceFailureTarget, SourceReceiver, WindowSourceInbox, WindowSubscriptionActivation,
};
use crate::subscription::{
    ManagedSubscriptionCapability, Subscription, SubscriptionId, SubscriptionIngress,
    SubscriptionTicket,
};
use crate::task::dispose_panic_payload;

use super::super::{
    ViewPlacementId, WindowHandlerBinding, WindowPublicationError, WindowPublicationId,
};
use super::contract::{
    WINDOW_SUBSCRIPTION_HANDLER_KIND, WindowSubscriptionActivationOutcome, WindowSubscriptionKey,
    WindowSubscriptionSourceId, WindowSubscriptionSourceSlot,
};
use super::declaration::{PendingWindowSourceActivator, PendingWindowSubscriptionBinding};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(in crate::window_publication) struct WindowSubscriptionIdentity {
    pub(in crate::window_publication) placement: ViewPlacementId,
    pub(in crate::window_publication) key: WindowSubscriptionKey,
}

#[derive(Debug, Clone)]
pub(in crate::window_publication) struct PublishedWindowSubscription {
    pub(in crate::window_publication) identity: WindowSubscriptionIdentity,
    pub(in crate::window_publication) descriptor: SourceDescriptor,
    pub(in crate::window_publication) source: WindowSubscriptionSourceId,
    pub(in crate::window_publication) callback: WindowHandlerBinding,
}

enum WindowSubscriptionSourceState {
    Prepared {
        publication: WindowPublicationId,
        activation: PendingWindowSourceActivator,
    },
    Activating,
    Active {
        subscription: Subscription,
        capability: ManagedSubscriptionCapability,
    },
    Cancelling {
        subscription: Subscription,
    },
}

struct WindowSubscriptionSourceRecord {
    id: WindowSubscriptionSourceId,
    window: crate::resource::ScopeId,
    identity: WindowSubscriptionIdentity,
    descriptor: SourceDescriptor,
    origin: CodeOrigin,
    inbox: Arc<WindowSourceInbox>,
    state: WindowSubscriptionSourceState,
}

pub(crate) struct WindowSubscriptionRegistry {
    runtime: RuntimeId,
    sources: SlotMap<WindowSubscriptionSourceSlot, WindowSubscriptionSourceRecord>,
    by_subscription: HashMap<SubscriptionId, WindowSubscriptionSourceId>,
}

impl WindowSubscriptionRegistry {
    pub(crate) fn new(runtime: RuntimeId) -> Self {
        Self {
            runtime,
            sources: SlotMap::with_key(),
            by_subscription: HashMap::new(),
        }
    }

    pub(crate) fn begin_shutdown(&mut self) {
        for record in self.sources.values_mut() {
            record.inbox.close();
            match &record.state {
                WindowSubscriptionSourceState::Active { subscription, .. }
                | WindowSubscriptionSourceState::Cancelling { subscription } => {
                    subscription.cancel();
                }
                WindowSubscriptionSourceState::Prepared { .. }
                | WindowSubscriptionSourceState::Activating => {}
            }
        }
    }

    #[cfg(test)]
    pub(in crate::window_publication) fn source_count(&self) -> usize {
        self.sources.len()
    }

    fn reserve(
        &mut self,
        window: crate::resource::ScopeId,
        identity: WindowSubscriptionIdentity,
        descriptor: SourceDescriptor,
        origin: CodeOrigin,
        publication: WindowPublicationId,
        activation: PendingWindowSourceActivator,
    ) -> WindowSubscriptionSourceId {
        let inbox = Arc::new(WindowSourceInbox::with_default_capacity());
        let slot = self.sources.insert_with_key(|slot| {
            let id = WindowSubscriptionSourceId::new(self.runtime, slot);
            WindowSubscriptionSourceRecord {
                id,
                window,
                identity,
                descriptor,
                origin,
                inbox,
                state: WindowSubscriptionSourceState::Prepared {
                    publication,
                    activation,
                },
            }
        });
        WindowSubscriptionSourceId::new(self.runtime, slot)
    }

    fn is_compatible_active(
        &self,
        source: WindowSubscriptionSourceId,
        identity: &WindowSubscriptionIdentity,
        descriptor: &SourceDescriptor,
    ) -> bool {
        self.get(source).is_some_and(|record| {
            record.identity == *identity
                && record.descriptor == *descriptor
                && matches!(record.state, WindowSubscriptionSourceState::Active { .. })
        })
    }

    fn take_prepared(
        &mut self,
        source: WindowSubscriptionSourceId,
        publication: WindowPublicationId,
    ) -> Option<PreparedSourceActivation> {
        let record = self.get_mut(source)?;
        let state = std::mem::replace(&mut record.state, WindowSubscriptionSourceState::Activating);
        let WindowSubscriptionSourceState::Prepared {
            publication: prepared_for,
            activation,
        } = state
        else {
            record.state = state;
            return None;
        };
        if prepared_for != publication {
            record.state = WindowSubscriptionSourceState::Prepared {
                publication: prepared_for,
                activation,
            };
            return None;
        }
        Some(PreparedSourceActivation {
            origin: record.origin,
            inbox: record.inbox.clone(),
            activation,
        })
    }

    fn is_prepared_for(
        &self,
        source: WindowSubscriptionSourceId,
        publication: WindowPublicationId,
    ) -> bool {
        self.get(source).is_some_and(|record| {
            matches!(
                record.state,
                WindowSubscriptionSourceState::Prepared {
                    publication: prepared_for,
                    ..
                } if prepared_for == publication
            )
        })
    }

    fn prepared_driver_kind(
        &self,
        source: WindowSubscriptionSourceId,
        publication: WindowPublicationId,
    ) -> Option<SourceDriverKind> {
        self.is_prepared_for(source, publication)
            .then(|| {
                self.get(source)
                    .map(|record| record.descriptor.driver_kind())
            })
            .flatten()
    }

    fn remove_activating(&mut self, source: WindowSubscriptionSourceId) {
        let should_remove = self.get(source).is_some_and(|record| {
            matches!(record.state, WindowSubscriptionSourceState::Activating)
        });
        if should_remove && let Some(record) = self.sources.remove(source.slot) {
            record.inbox.close();
        }
    }

    fn mark_active(
        &mut self,
        source: WindowSubscriptionSourceId,
        subscription: Subscription,
        capability: ManagedSubscriptionCapability,
    ) {
        let subscription_id = subscription.id();
        {
            let record = self
                .get_mut(source)
                .expect("an activating source remains reserved until completion");
            debug_assert!(matches!(
                record.state,
                WindowSubscriptionSourceState::Activating
            ));
            record.state = WindowSubscriptionSourceState::Active {
                subscription,
                capability,
            };
        }
        assert!(
            self.by_subscription
                .insert(subscription_id, source)
                .is_none(),
            "one managed Subscription can own only one Window source"
        );
    }

    fn mark_failed(&mut self, source: WindowSubscriptionSourceId, subscription: Subscription) {
        let subscription_id = subscription.id();
        {
            let record = self
                .get_mut(source)
                .expect("a failed source remains reserved until quiescence");
            record.inbox.close();
            subscription.cancel();
            record.state = WindowSubscriptionSourceState::Cancelling { subscription };
        }
        assert!(
            self.by_subscription
                .insert(subscription_id, source)
                .is_none(),
            "one managed Subscription can own only one Window source"
        );
    }

    fn begin_retire(&mut self, source: WindowSubscriptionSourceId) {
        let Some(record) = self.get_mut(source) else {
            return;
        };
        record.inbox.close();
        let state = std::mem::replace(&mut record.state, WindowSubscriptionSourceState::Activating);
        record.state = match state {
            WindowSubscriptionSourceState::Active { subscription, .. } => {
                subscription.cancel();
                WindowSubscriptionSourceState::Cancelling { subscription }
            }
            WindowSubscriptionSourceState::Cancelling { subscription } => {
                WindowSubscriptionSourceState::Cancelling { subscription }
            }
            WindowSubscriptionSourceState::Prepared { .. }
            | WindowSubscriptionSourceState::Activating => state,
        };
    }

    fn remove_prepared(
        &mut self,
        source: WindowSubscriptionSourceId,
        publication: WindowPublicationId,
    ) -> Option<PendingWindowSourceActivator> {
        if !self.is_prepared_for(source, publication) {
            return None;
        }
        let record = self.sources.remove(source.slot)?;
        let WindowSubscriptionSourceState::Prepared { activation, .. } = record.state else {
            unreachable!("a checked prepared source preserves its state until removal");
        };
        record.inbox.close();
        Some(activation)
    }

    fn active_parts(
        &self,
        source: WindowSubscriptionSourceId,
    ) -> Option<(
        SubscriptionIngress,
        Arc<WindowSourceInbox>,
        ManagedSubscriptionCapability,
    )> {
        let record = self.get(source)?;
        let WindowSubscriptionSourceState::Active {
            subscription,
            capability,
            ..
        } = &record.state
        else {
            return None;
        };
        Some((subscription.ingress(), record.inbox.clone(), *capability))
    }

    fn is_active(&self, source: WindowSubscriptionSourceId) -> bool {
        self.get(source).is_some_and(|record| {
            matches!(record.state, WindowSubscriptionSourceState::Active { .. })
        })
    }

    fn record_failure(
        &self,
        source: WindowSubscriptionSourceId,
        phase: SourceFailurePhase,
        message: impl AsRef<str>,
    ) {
        let Some(record) = self.get(source) else {
            return;
        };
        match &record.state {
            WindowSubscriptionSourceState::Active { subscription, .. }
            | WindowSubscriptionSourceState::Cancelling { subscription } => {
                subscription.record_source_failure(phase, message);
            }
            WindowSubscriptionSourceState::Prepared { .. }
            | WindowSubscriptionSourceState::Activating => {}
        }
    }

    pub(crate) fn source_failure_diagnostics(&self) -> Vec<SourceFailureDiagnostic> {
        self.sources
            .values()
            .filter_map(WindowSubscriptionSourceRecord::source_failure_diagnostic)
            .collect()
    }

    fn reap_finished(
        &mut self,
        removed: impl IntoIterator<Item = SubscriptionId>,
    ) -> WindowSubscriptionReapOutcome {
        let mut outcome = WindowSubscriptionReapOutcome::default();
        for subscription in removed {
            let Some(source) = self.by_subscription.remove(&subscription) else {
                continue;
            };
            let owned_by_removed_subscription = self.get(source).is_some_and(|record| {
                matches!(
                    &record.state,
                    WindowSubscriptionSourceState::Active {
                        subscription: current,
                        ..
                    }
                        | WindowSubscriptionSourceState::Cancelling {
                            subscription: current,
                        }
                        if current.id() == subscription
                )
            });
            if owned_by_removed_subscription {
                if let Some(record) = self.sources.remove(source.slot) {
                    if let Some(diagnostic) = record.source_failure_diagnostic() {
                        outcome.diagnostics.push(diagnostic);
                    }
                    record.inbox.close();
                }
            } else {
                let mismatched_live_source = self.get(source).filter(|record| {
                    matches!(
                        record.state,
                        WindowSubscriptionSourceState::Active { .. }
                            | WindowSubscriptionSourceState::Cancelling { .. }
                    )
                });
                if let Some(record) = mismatched_live_source {
                    record.inbox.close();
                    match &record.state {
                        WindowSubscriptionSourceState::Active { subscription, .. }
                        | WindowSubscriptionSourceState::Cancelling { subscription } => {
                            subscription.record_source_failure(
                                SourceFailurePhase::Accounting,
                                "the Window source reverse index named another live Subscription",
                            );
                        }
                        WindowSubscriptionSourceState::Prepared { .. }
                        | WindowSubscriptionSourceState::Activating => {}
                    }
                    outcome.accounting_failed = true;
                }
                debug_assert!(
                    mismatched_live_source.is_none(),
                    "a Window source index must identify its exact managed Subscription",
                );
            }
        }
        outcome
    }

    fn identity(&self, source: WindowSubscriptionSourceId) -> Option<WindowSubscriptionIdentity> {
        self.get(source).map(|record| record.identity.clone())
    }

    fn get(&self, source: WindowSubscriptionSourceId) -> Option<&WindowSubscriptionSourceRecord> {
        (source.runtime == self.runtime)
            .then(|| self.sources.get(source.slot))
            .flatten()
            .filter(|record| record.id == source)
    }

    fn get_mut(
        &mut self,
        source: WindowSubscriptionSourceId,
    ) -> Option<&mut WindowSubscriptionSourceRecord> {
        (source.runtime == self.runtime)
            .then(|| self.sources.get_mut(source.slot))
            .flatten()
            .filter(|record| record.id == source)
    }
}

impl WindowSubscriptionSourceRecord {
    fn source_failure_diagnostic(&self) -> Option<SourceFailureDiagnostic> {
        let subscription = match &self.state {
            WindowSubscriptionSourceState::Active { subscription, .. }
            | WindowSubscriptionSourceState::Cancelling { subscription } => subscription,
            WindowSubscriptionSourceState::Prepared { .. }
            | WindowSubscriptionSourceState::Activating => return None,
        };
        Some(SourceFailureDiagnostic::new(
            subscription.id(),
            self.origin,
            SourceFailureTarget::window(
                self.window,
                self.identity.placement,
                self.identity.key.as_str(),
            ),
            &self.descriptor,
            subscription.source_failure()?,
        ))
    }
}

#[derive(Default)]
struct WindowSubscriptionReapOutcome {
    accounting_failed: bool,
    diagnostics: Vec<SourceFailureDiagnostic>,
}

struct PreparedSourceActivation {
    origin: CodeOrigin,
    inbox: Arc<WindowSourceInbox>,
    activation: PendingWindowSourceActivator,
}

impl PreparedSourceActivation {
    pub(in crate::window_publication) fn run(
        self,
        window: fret_core::AppWindowId,
        ticket: SubscriptionTicket,
        permit: SourceDriverPermit,
        dispatcher: DispatcherHandle,
    ) -> Result<SourceActivationReceipt, SourceActivationError> {
        let receiver = SourceReceiver::window(ticket.ingress(), self.inbox, dispatcher, window);
        self.activation
            .run(WindowSubscriptionActivation::new(receiver, ticket, permit))
    }
}

pub(in crate::window_publication) struct InstalledWindowSubscriptionBatch {
    runtime: Weak<RuntimeInner>,
    window: crate::resource::ScopeId,
    publication: WindowPublicationId,
    products: Vec<PublishedWindowSubscription>,
    new_sources: Vec<WindowSubscriptionSourceId>,
    active: bool,
}

impl InstalledWindowSubscriptionBatch {
    pub(in crate::window_publication) fn products(&self) -> &[PublishedWindowSubscription] {
        &self.products
    }

    pub(in crate::window_publication) fn new_sources(&self) -> &[WindowSubscriptionSourceId] {
        &self.new_sources
    }

    pub(in crate::window_publication) fn disarm(mut self) {
        self.active = false;
    }
}

impl Drop for InstalledWindowSubscriptionBatch {
    fn drop(&mut self) {
        if !self.active {
            return;
        }
        if let Some(runtime) = self.runtime.upgrade() {
            runtime.abort_prepared_window_subscription_sources(
                self.window,
                self.publication,
                &self.new_sources,
            );
        }
    }
}

impl RuntimeInner {
    pub(in crate::window_publication) fn install_window_subscriptions(
        &self,
        window: crate::resource::ScopeId,
        publication: WindowPublicationId,
        bindings: Vec<PendingWindowSubscriptionBinding>,
    ) -> Result<InstalledWindowSubscriptionBatch, WindowPublicationError> {
        let mut batch = InstalledWindowSubscriptionBatch {
            runtime: self.weak_self(),
            window,
            publication,
            products: Vec::with_capacity(bindings.len()),
            new_sources: Vec::new(),
            active: true,
        };
        for binding in bindings {
            let declaration = binding.declaration;
            let identity = WindowSubscriptionIdentity {
                placement: declaration.placement,
                key: declaration.key,
            };
            let reusable = self
                .window_publications
                .borrow()
                .current_subscription(&identity)
                .filter(|current| current.descriptor == declaration.descriptor)
                .map(|current| current.source)
                .filter(|source| {
                    self.window_subscriptions.borrow().is_compatible_active(
                        *source,
                        &identity,
                        &declaration.descriptor,
                    )
                });
            let source = if let Some(source) = reusable {
                drop(declaration.activation);
                self.require_user_dispatch_open()?;
                source
            } else {
                declaration.activation.prepare(self)?;
                let source = self.window_subscriptions.borrow_mut().reserve(
                    window,
                    identity.clone(),
                    declaration.descriptor.clone(),
                    declaration.origin,
                    publication,
                    declaration.activation,
                );
                batch.new_sources.push(source);
                source
            };
            batch.products.push(PublishedWindowSubscription {
                identity,
                descriptor: declaration.descriptor,
                source,
                callback: binding.callback,
            });
        }
        Ok(batch)
    }

    pub(in crate::window_publication) fn abort_prepared_window_subscription_sources(
        &self,
        window: crate::resource::ScopeId,
        publication: WindowPublicationId,
        sources: &[WindowSubscriptionSourceId],
    ) {
        for source in sources {
            let activation = self
                .window_subscriptions
                .borrow_mut()
                .remove_prepared(*source, publication);
            if let Some(activation) = activation {
                let cleanup = catch_unwind(AssertUnwindSafe(|| drop(activation)));
                if let Err(panic) = cleanup {
                    let _ = dispose_panic_payload(panic);
                    self.request_restart(
                        crate::restart::RuntimeRestartReason::UiPublicationSubscriptionCleanupPanicked {
                            window,
                            publication,
                        },
                    );
                }
            }
        }
    }

    fn reap_window_subscription_activation_owners(
        &self,
        window: crate::resource::ScopeId,
        publication: WindowPublicationId,
    ) -> bool {
        let Err(panic) = catch_unwind(AssertUnwindSafe(|| self.reap_pending_owner_closures()))
        else {
            return false;
        };
        let _ = dispose_panic_payload(panic);
        self.request_restart(
            crate::restart::RuntimeRestartReason::UiPublicationSubscriptionCleanupPanicked {
                window,
                publication,
            },
        );
        true
    }

    pub(in crate::window_publication) fn begin_window_subscription_retirement(
        &self,
        retained_publication: Option<WindowPublicationId>,
        sources: impl IntoIterator<Item = WindowSubscriptionSourceId>,
    ) {
        let retained = retained_publication
            .and_then(|publication| {
                self.window_publications
                    .borrow()
                    .publication_subscription_sources(publication)
                    .ok()
            })
            .unwrap_or_default();
        let mut seen = HashSet::new();
        let retiring = sources
            .into_iter()
            .filter(|source| seen.insert(*source) && !retained.contains(source))
            .collect::<Vec<_>>();
        let mut subscriptions = self.window_subscriptions.borrow_mut();
        for source in retiring {
            subscriptions.begin_retire(source);
        }
    }

    pub(crate) fn reap_window_subscription_sources(
        &self,
        removed: impl IntoIterator<Item = SubscriptionId>,
    ) {
        let outcome = self
            .window_subscriptions
            .borrow_mut()
            .reap_finished(removed);
        for diagnostic in outcome.diagnostics {
            self.source_failure_diagnostics
                .borrow_mut()
                .push(diagnostic);
        }
        if outcome.accounting_failed {
            self.request_restart(crate::restart::RuntimeRestartReason::UiPlacementWorkFailed);
        }
    }

    pub(in crate::window_publication) fn abandon_window_subscription_activation(
        &self,
        publication: WindowPublicationId,
    ) {
        let (window, sources) = {
            let publications = self.window_publications.borrow();
            let Ok(window) = publications.publication_window(publication) else {
                return;
            };
            let Ok(sources) = publications.subscription_sources_to_activate(publication) else {
                return;
            };
            (window, sources)
        };
        let prepared = {
            let registry = self.window_subscriptions.borrow();
            sources
                .into_iter()
                .filter(|source| registry.is_prepared_for(*source, publication))
                .collect::<Vec<_>>()
        };
        if prepared.is_empty() {
            return;
        }
        self.abort_prepared_window_subscription_sources(window, publication, &prepared);
        self.request_restart(crate::restart::RuntimeRestartReason::UiPlacementWorkFailed);
    }

    fn active_window_subscription_parts(
        &self,
        source: WindowSubscriptionSourceId,
    ) -> Option<(
        SubscriptionIngress,
        Arc<WindowSourceInbox>,
        ManagedSubscriptionCapability,
    )> {
        self.window_subscriptions.borrow().active_parts(source)
    }
}

impl crate::application::Application {
    pub(in crate::window_publication) fn activate_window_subscription_sources(
        &mut self,
        publication: WindowPublicationId,
        dispatcher: Option<DispatcherHandle>,
        spawner: Option<&dyn FutureSpawner>,
    ) -> WindowSubscriptionActivationOutcome {
        let runtime = Rc::clone(self.runtime());
        let window = match runtime
            .window_publications
            .borrow()
            .publication_window(publication)
        {
            Ok(window) => window,
            Err(_) => {
                runtime
                    .request_restart(crate::restart::RuntimeRestartReason::UiPlacementWorkFailed);
                return WindowSubscriptionActivationOutcome::RestartRequired;
            }
        };
        let sources = match runtime
            .window_publications
            .borrow()
            .subscription_sources_to_activate(publication)
        {
            Ok(sources) => sources,
            Err(_) => {
                runtime
                    .request_restart(crate::restart::RuntimeRestartReason::UiPlacementWorkFailed);
                return WindowSubscriptionActivationOutcome::RestartRequired;
            }
        };
        let prepared_sources = {
            let registry = runtime.window_subscriptions.borrow();
            sources
                .into_iter()
                .filter(|source| registry.is_prepared_for(*source, publication))
                .collect::<Vec<_>>()
        };
        if prepared_sources.is_empty() {
            return WindowSubscriptionActivationOutcome::Activated;
        }
        let (Some(dispatcher), Some(spawner)) = (dispatcher, spawner) else {
            runtime.abort_prepared_window_subscription_sources(
                window,
                publication,
                &prepared_sources,
            );
            runtime.request_restart(crate::restart::RuntimeRestartReason::UiPlacementWorkFailed);
            return WindowSubscriptionActivationOutcome::RestartRequired;
        };

        let platform_window = match runtime
            .window_publications
            .borrow()
            .platform_window_for_scope(window)
        {
            Ok(window) => window,
            Err(_) => {
                runtime.abort_prepared_window_subscription_sources(
                    window,
                    publication,
                    &prepared_sources,
                );
                runtime
                    .request_restart(crate::restart::RuntimeRestartReason::UiPlacementWorkFailed);
                return WindowSubscriptionActivationOutcome::RestartRequired;
            }
        };

        let mut permits = Vec::with_capacity(prepared_sources.len());
        for source in &prepared_sources {
            let reservation = match runtime
                .window_subscriptions
                .borrow()
                .prepared_driver_kind(*source, publication)
            {
                Some(kind) => SourceDriverPermit::reserve(kind, spawner),
                None => Err(FutureSpawnRejectReason::Unavailable),
            };
            match reservation {
                Ok(permit) => permits.push(permit),
                Err(
                    FutureSpawnRejectReason::Closed
                    | FutureSpawnRejectReason::Unsupported
                    | FutureSpawnRejectReason::Unavailable,
                ) => {
                    runtime.abort_prepared_window_subscription_sources(
                        window,
                        publication,
                        &prepared_sources,
                    );
                    runtime.request_restart(
                        crate::restart::RuntimeRestartReason::UiPlacementWorkFailed,
                    );
                    return WindowSubscriptionActivationOutcome::RestartRequired;
                }
            }
        }

        for (index, (source, permit)) in prepared_sources
            .iter()
            .copied()
            .zip(permits.into_iter())
            .enumerate()
        {
            let Some(activation) = runtime
                .window_subscriptions
                .borrow_mut()
                .take_prepared(source, publication)
            else {
                runtime.abort_prepared_window_subscription_sources(
                    window,
                    publication,
                    &prepared_sources[index..],
                );
                runtime
                    .request_restart(crate::restart::RuntimeRestartReason::UiPlacementWorkFailed);
                return WindowSubscriptionActivationOutcome::RestartRequired;
            };
            let (subscription, ticket, capability) =
                match self.register_window_subscription_from(activation.origin) {
                    Ok(registered) => registered,
                    Err(_) => {
                        runtime
                            .window_subscriptions
                            .borrow_mut()
                            .remove_activating(source);
                        drop(activation);
                        runtime.abort_prepared_window_subscription_sources(
                            window,
                            publication,
                            &prepared_sources[index + 1..],
                        );
                        runtime.request_restart(
                            crate::restart::RuntimeRestartReason::UiPlacementWorkFailed,
                        );
                        return WindowSubscriptionActivationOutcome::RestartRequired;
                    }
                };
            let origin = activation.origin;
            match activation.run(platform_window, ticket, permit, dispatcher.clone()) {
                Ok(receipt) if receipt.validates(subscription.id()) => {
                    runtime.window_subscriptions.borrow_mut().mark_active(
                        source,
                        subscription,
                        capability,
                    );
                    if runtime.reap_window_subscription_activation_owners(window, publication) {
                        runtime
                            .window_subscriptions
                            .borrow_mut()
                            .begin_retire(source);
                        runtime.abort_prepared_window_subscription_sources(
                            window,
                            publication,
                            &prepared_sources[index + 1..],
                        );
                        return WindowSubscriptionActivationOutcome::RestartRequired;
                    }
                }
                Ok(_) => {
                    subscription.fail_source_for_runtime(
                        SourceFailurePhase::Activation,
                        "the source returned an activation receipt for another Subscription",
                    );
                    runtime.poison_owner(origin.owner());
                    runtime
                        .window_subscriptions
                        .borrow_mut()
                        .mark_failed(source, subscription);
                    runtime.reap_window_subscription_activation_owners(window, publication);
                    runtime.abort_prepared_window_subscription_sources(
                        window,
                        publication,
                        &prepared_sources[index + 1..],
                    );
                    runtime.request_restart(
                        crate::restart::RuntimeRestartReason::UiPlacementWorkFailed,
                    );
                    return WindowSubscriptionActivationOutcome::RestartRequired;
                }
                Err(error) => {
                    subscription
                        .record_source_failure(SourceFailurePhase::Activation, error.message());
                    runtime
                        .window_subscriptions
                        .borrow_mut()
                        .mark_failed(source, subscription);
                    runtime.reap_window_subscription_activation_owners(window, publication);
                    runtime.abort_prepared_window_subscription_sources(
                        window,
                        publication,
                        &prepared_sources[index + 1..],
                    );
                    runtime.request_restart(
                        crate::restart::RuntimeRestartReason::UiPlacementWorkFailed,
                    );
                    return WindowSubscriptionActivationOutcome::RestartRequired;
                }
            }
        }
        WindowSubscriptionActivationOutcome::Activated
    }

    fn drain_window_subscription_source(
        &mut self,
        source: WindowSubscriptionSourceId,
    ) -> Result<usize, WindowPublicationError> {
        let identity = self
            .runtime()
            .window_subscriptions
            .borrow()
            .identity(source)
            .ok_or(WindowPublicationError::StaleWindowSubscription { source_id: source })?;
        let callback = self
            .runtime()
            .window_publications
            .borrow()
            .resolve_current_subscription(&identity, source)?;
        let (ingress, inbox, capability) = self
            .runtime()
            .active_window_subscription_parts(source)
            .ok_or(WindowPublicationError::StaleWindowSubscription { source_id: source })?;
        if inbox.take_accounting_failure() {
            self.runtime().window_subscriptions.borrow().record_failure(
                source,
                SourceFailurePhase::Accounting,
                "the Window source wake path lost its exact ready notification",
            );
            self.runtime()
                .window_subscriptions
                .borrow_mut()
                .begin_retire(source);
            self.runtime()
                .request_restart(crate::restart::RuntimeRestartReason::UiPlacementWorkFailed);
            return Err(WindowPublicationError::SubscriptionIngressAccounting {
                source_id: source,
            });
        }
        let payloads = inbox.take_all();
        let count = payloads.len();
        for payload in payloads {
            let decoded = self.invoke_managed_subscription_ingress(
                capability,
                &ingress,
                "Window Subscription callback",
                |app| {
                    app.invoke_window_typed_handler::<Arc<[u8]>, Result<(), SourceDecodeError>>(
                        callback,
                        WINDOW_SUBSCRIPTION_HANDLER_KIND,
                        payload,
                    )
                },
            )??;
            if let Err(error) = decoded {
                self.runtime().window_subscriptions.borrow().record_failure(
                    source,
                    SourceFailurePhase::Decode,
                    error.message(),
                );
                self.runtime()
                    .window_subscriptions
                    .borrow_mut()
                    .begin_retire(source);
                break;
            }
        }
        Ok(count)
    }

    /// Drain every active source in stable placement/key order for one current Window head.
    #[doc(hidden)]
    pub fn drain_window_subscriptions(
        &mut self,
        window: crate::resource::ScopeId,
    ) -> Result<usize, WindowPublicationError> {
        self.require_user_dispatch_open()?;
        let sources = self
            .runtime()
            .window_publications
            .borrow()
            .current_subscription_sources(window)?;
        let active_sources = {
            let subscriptions = self.runtime().window_subscriptions.borrow();
            sources
                .into_iter()
                .filter(|source| subscriptions.is_active(*source))
                .collect::<Vec<_>>()
        };
        let mut drained = 0_usize;
        for source in active_sources {
            drained = drained.saturating_add(self.drain_window_subscription_source(source)?);
        }
        Ok(drained)
    }
}
