#[cfg(test)]
use std::cell::Cell;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::{Rc, Weak};
use std::sync::Arc;

use slotmap::SlotMap;

use crate::application::{OwnerReapDeferralGuard, RuntimeInner};
use crate::execution::{DispatcherHandle, FutureSpawnRejectReason, FutureSpawner};
use crate::owner::{CodeOrigin, RuntimeId};
use crate::subscription::source::{
    SourceActivationError, SourceActivationReceipt, SourceDescriptor, SourceDriverKind,
    SourceDriverPermit, SourceFailureDiagnostic, SourceFailurePhase, SourceFailureTarget,
    SourceReceiver, WindowSourceInbox, WindowSourceReadyIndex, WindowSubscriptionActivation,
};
use crate::subscription::{
    ManagedSubscriptionCapability, Subscription, SubscriptionError, SubscriptionId,
    SubscriptionIngress, SubscriptionTicket,
};
use crate::task::dispose_panic_payload;

use super::super::transaction::{WindowPublicationAdmission, WindowPublicationSiblingPreCleanup};
use super::super::{
    ExtensionWindowUiReconstructionAdmission, ExtensionWindowUiReconstructionExpectation,
};
use super::super::{
    ViewPlacementId, WindowHandlerBinding, WindowPublicationError, WindowPublicationId,
};
use super::contract::{
    WindowSubscriptionActivationOutcome, WindowSubscriptionKey, WindowSubscriptionSourceId,
    WindowSubscriptionSourceSlot,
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
    retained_reuse_activators: HashMap<WindowPublicationId, Vec<PendingWindowSourceActivator>>,
    ready_sources: Arc<WindowSourceReadyIndex>,
    #[cfg(test)]
    drain_source_visits: Cell<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct WindowSubscriptionLifecycleState {
    pub(crate) sources: usize,
    pub(crate) reverse_subscriptions: usize,
    pub(crate) retained_reuse_activators: usize,
    pub(crate) ready_sources: usize,
}

impl WindowSubscriptionLifecycleState {
    pub(crate) const fn is_empty(self) -> bool {
        self.sources == 0
            && self.reverse_subscriptions == 0
            && self.retained_reuse_activators == 0
            && self.ready_sources == 0
    }
}

impl WindowSubscriptionRegistry {
    pub(crate) fn new(runtime: RuntimeId) -> Self {
        Self {
            runtime,
            sources: SlotMap::with_key(),
            by_subscription: HashMap::new(),
            retained_reuse_activators: HashMap::new(),
            ready_sources: Arc::new(WindowSourceReadyIndex::default()),
            #[cfg(test)]
            drain_source_visits: Cell::new(0),
        }
    }

    #[cfg(test)]
    pub(super) fn note_drain_source_visit(&self) {
        self.drain_source_visits
            .set(self.drain_source_visits.get().saturating_add(1));
    }

    #[cfg(test)]
    pub(in crate::window_publication) fn drain_source_visits(&self) -> usize {
        self.drain_source_visits.get()
    }

    #[cfg(test)]
    pub(in crate::window_publication) fn ready_source_count(
        &self,
        window: crate::resource::ScopeId,
    ) -> usize {
        self.ready_sources.ready_count(window)
    }

    #[cfg(test)]
    pub(crate) fn inject_ready_residue_for_test(&self, window: crate::resource::ScopeId) {
        let slot = self
            .sources
            .keys()
            .next()
            .unwrap_or_else(slotmap::Key::null);
        self.ready_sources
            .inject_ready_for_test(window, WindowSubscriptionSourceId::new(self.runtime, slot));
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

    pub(crate) fn lifecycle_shutdown_state(&self) -> WindowSubscriptionLifecycleState {
        WindowSubscriptionLifecycleState {
            sources: self.sources.len(),
            reverse_subscriptions: self.by_subscription.len(),
            retained_reuse_activators: self.retained_reuse_activators.values().map(Vec::len).sum(),
            ready_sources: self.ready_sources.entry_count(),
        }
    }

    #[cfg(test)]
    pub(in crate::window_publication) fn source_count(&self) -> usize {
        self.sources.len()
    }

    #[cfg(test)]
    pub(in crate::window_publication) fn retained_reuse_activator_count(
        &self,
        publication: WindowPublicationId,
    ) -> usize {
        self.retained_reuse_activators
            .get(&publication)
            .map_or(0, Vec::len)
    }

    fn prepare_reuse_activator_retention(
        &mut self,
        publication: WindowPublicationId,
        count: usize,
    ) -> Result<(), WindowPublicationError> {
        if count == 0 {
            return Ok(());
        }
        if self.retained_reuse_activators.contains_key(&publication) {
            return Err(WindowPublicationError::SubscriptionSourceAccounting { publication });
        }
        self.retained_reuse_activators
            .try_reserve(1)
            .map_err(|_| WindowPublicationError::PublicationCapacity { publication })
    }

    fn commit_reuse_activator_retention(
        &mut self,
        publication: WindowPublicationId,
        activators: &mut Vec<PendingWindowSourceActivator>,
    ) {
        if activators.is_empty() {
            return;
        }
        let std::collections::hash_map::Entry::Vacant(entry) =
            self.retained_reuse_activators.entry(publication)
        else {
            panic!("a prepared publication can retain reused source activators only once");
        };
        entry.insert(std::mem::take(activators));
    }

    fn take_retained_reuse_activators(
        &mut self,
        publication: WindowPublicationId,
    ) -> Vec<PendingWindowSourceActivator> {
        self.retained_reuse_activators
            .remove(&publication)
            .unwrap_or_default()
    }

    fn has_retained_reuse_activators(&self, publication: WindowPublicationId) -> bool {
        self.retained_reuse_activators
            .get(&publication)
            .is_some_and(|activators| !activators.is_empty())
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
        let ready_sources = Arc::clone(&self.ready_sources);
        let slot = self.sources.insert_with_key(|slot| {
            let id = WindowSubscriptionSourceId::new(self.runtime, slot);
            let inbox = Arc::new(WindowSourceInbox::with_default_capacity(
                window,
                id,
                ready_sources,
            ));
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

    fn prepared_activation_metadata(
        &self,
        source: WindowSubscriptionSourceId,
        publication: WindowPublicationId,
    ) -> Option<(CodeOrigin, SourceDriverKind)> {
        self.is_prepared_for(source, publication).then(|| {
            self.get(source)
                .map(|record| (record.origin, record.descriptor.driver_kind()))
        })?
    }

    fn prepared_initial_activation_metadata(
        &self,
        source: WindowSubscriptionSourceId,
        publication: WindowPublicationId,
    ) -> Option<(crate::resource::ScopeId, CodeOrigin, SourceDriverKind)> {
        self.is_prepared_for(source, publication).then(|| {
            self.get(source).map(|record| {
                (
                    record.window,
                    record.origin,
                    record.descriptor.driver_kind(),
                )
            })
        })?
    }

    fn activating_registration_metadata(
        &self,
        source: WindowSubscriptionSourceId,
    ) -> Option<(crate::resource::ScopeId, CodeOrigin, SourceDriverKind)> {
        let record = self.get(source)?;
        matches!(record.state, WindowSubscriptionSourceState::Activating).then_some((
            record.window,
            record.origin,
            record.descriptor.driver_kind(),
        ))
    }

    pub(in crate::window_publication) fn active_registration_metadata(
        &self,
        source: WindowSubscriptionSourceId,
    ) -> Option<(crate::resource::ScopeId, CodeOrigin, SourceDriverKind)> {
        let record = self.get(source)?;
        matches!(record.state, WindowSubscriptionSourceState::Active { .. }).then_some((
            record.window,
            record.origin,
            record.descriptor.driver_kind(),
        ))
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

    pub(super) fn begin_retire(&mut self, source: WindowSubscriptionSourceId) {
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

    pub(super) fn is_active(&self, source: WindowSubscriptionSourceId) -> bool {
        self.get(source).is_some_and(|record| {
            matches!(record.state, WindowSubscriptionSourceState::Active { .. })
        })
    }

    pub(super) fn take_ready_sources(
        &self,
        window: crate::resource::ScopeId,
    ) -> HashSet<WindowSubscriptionSourceId> {
        self.ready_sources.take_ready(window)
    }

    pub(super) fn restore_ready_sources(
        &self,
        window: crate::resource::ScopeId,
        sources: impl IntoIterator<Item = WindowSubscriptionSourceId>,
    ) {
        self.ready_sources.restore_ready(window, sources);
    }

    pub(super) fn record_failure(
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

    pub(super) fn identity(
        &self,
        source: WindowSubscriptionSourceId,
    ) -> Option<WindowSubscriptionIdentity> {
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

struct PreparedWindowSubscriptionActivationAdmission {
    window: crate::resource::ScopeId,
    publication: WindowPublicationId,
    source: WindowSubscriptionSourceId,
    platform_window: fret_core::AppWindowId,
    origin: CodeOrigin,
    driver_kind: SourceDriverKind,
    admission: ExtensionWindowUiReconstructionAdmission,
    permit: Option<SourceDriverPermit>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct InitialWindowSubscriptionPublicationCoordinate {
    window: crate::resource::ScopeId,
    publication: WindowPublicationId,
    platform_window: fret_core::AppWindowId,
}

#[derive(Clone, Copy)]
struct InitialWindowSubscriptionSourceCoordinate {
    window: crate::resource::ScopeId,
    publication: WindowPublicationId,
    source: WindowSubscriptionSourceId,
    platform_window: fret_core::AppWindowId,
}

#[derive(Clone, Copy)]
struct PendingInitialWindowSubscriptionActivationAdmission {
    window: crate::resource::ScopeId,
    publication: WindowPublicationId,
    source: WindowSubscriptionSourceId,
    platform_window: fret_core::AppWindowId,
    origin: CodeOrigin,
    driver_kind: SourceDriverKind,
}

struct PreparedInitialWindowSubscriptionActivationAdmission {
    window: crate::resource::ScopeId,
    publication: WindowPublicationId,
    source: WindowSubscriptionSourceId,
    platform_window: fret_core::AppWindowId,
    origin: CodeOrigin,
    driver_kind: SourceDriverKind,
    permit: Option<SourceDriverPermit>,
}

/// Sealed proof that the lifecycle installed every committed initial Window member.
///
/// Runtime source admission cannot inspect the sibling lifecycle store. Production code therefore
/// asks the lifecycle integration seam for the exact installed coordinates, then mints this proof
/// only when their order and values match the admitted batch and every runtime head is committed.
#[must_use = "consume the lifecycle membership proof during initial source activation"]
#[cfg_attr(not(test), allow(dead_code))]
pub(in crate::window_publication) struct InitialWindowSubscriptionLifecycleMembership {
    runtime: Weak<RuntimeInner>,
    publications: Rc<[InitialWindowSubscriptionPublicationCoordinate]>,
}

/// Whole-batch executor admission held before any initial Window head becomes visible.
///
/// Every source permit is reserved before construction completes. Abandonment removes every
/// still-prepared source under one owner-reap deferral without running an activator.
#[must_use = "commit the initial Window batch and activate it, or abort its prepared sources"]
#[cfg_attr(not(test), allow(dead_code))]
pub(in crate::window_publication) struct PreparedInitialWindowSubscriptionActivationBatch {
    runtime: Rc<RuntimeInner>,
    publications: Rc<[InitialWindowSubscriptionPublicationCoordinate]>,
    dispatcher: Option<DispatcherHandle>,
    activations: Vec<PreparedInitialWindowSubscriptionActivationAdmission>,
    armed: bool,
}

/// Fail-closed witness for the exact source set activated by one initial Window batch.
#[must_use = "retain the active-source witness until lifecycle startup handoff completes"]
#[cfg_attr(not(test), allow(dead_code))]
pub(in crate::window_publication) struct ActivatedInitialWindowSubscriptionSourceBatch {
    runtime: Weak<RuntimeInner>,
    publications: Rc<[InitialWindowSubscriptionPublicationCoordinate]>,
    activations: Vec<PreparedInitialWindowSubscriptionActivationAdmission>,
    armed: bool,
}

struct InitialWindowSubscriptionAdmissionCleanup {
    runtime: Rc<RuntimeInner>,
    sources: Vec<InitialWindowSubscriptionSourceCoordinate>,
    permits: Vec<SourceDriverPermit>,
    armed: bool,
}

struct PreparedInitialWindowSubscriptionRegistration {
    runtime: Rc<RuntimeInner>,
    source: WindowSubscriptionSourceId,
    platform_window: fret_core::AppWindowId,
    activation: Option<PreparedSourceActivation>,
    permit: Option<SourceDriverPermit>,
    subscription: Option<Subscription>,
    ticket: Option<SubscriptionTicket>,
    capability: Option<ManagedSubscriptionCapability>,
}

impl PreparedInitialWindowSubscriptionRegistration {
    fn into_parts(
        mut self,
    ) -> (
        WindowSubscriptionSourceId,
        fret_core::AppWindowId,
        PreparedSourceActivation,
        SourceDriverPermit,
        Subscription,
        SubscriptionTicket,
        ManagedSubscriptionCapability,
    ) {
        (
            self.source,
            self.platform_window,
            self.activation
                .take()
                .expect("an initial registration retains its exact activator"),
            self.permit
                .take()
                .expect("an initial registration retains its exact executor permit"),
            self.subscription
                .take()
                .expect("an initial registration retains its managed Subscription"),
            self.ticket
                .take()
                .expect("an initial registration retains its managed Subscription ticket"),
            self.capability
                .take()
                .expect("an initial registration retains its reverse-index capability"),
        )
    }
}

impl Drop for PreparedInitialWindowSubscriptionRegistration {
    fn drop(&mut self) {
        if self.activation.is_none() {
            return;
        }
        if let Some(subscription) = &self.subscription {
            subscription.cancel();
        }
        self.runtime
            .window_subscriptions
            .borrow_mut()
            .remove_activating(self.source);
    }
}

fn cleanup_initial_window_subscription_sources(
    runtime: &RuntimeInner,
    activations: &mut [PreparedInitialWindowSubscriptionActivationAdmission],
) -> bool {
    if activations.is_empty() {
        return true;
    }
    let reaper = runtime.defer_owner_reaping_owned(false);
    let mut clean = true;
    for activation in activations {
        let pending = runtime
            .window_subscriptions
            .borrow_mut()
            .remove_prepared(activation.source, activation.publication);
        if let Some(pending) = pending {
            clean &= pending.finish_without_reap();
        }
        drop(activation.permit.take());
    }
    if std::thread::panicking() {
        reaper.release_without_flush();
        return false;
    }
    let reaped = reaper.flush_once_and_release();
    clean && reaped
}

fn cleanup_initial_window_subscription_source_coordinates(
    runtime: &RuntimeInner,
    sources: &[InitialWindowSubscriptionSourceCoordinate],
    permits: &mut Vec<SourceDriverPermit>,
) -> bool {
    let reaper = runtime.defer_owner_reaping_owned(false);
    let mut clean = true;
    for source in sources {
        let pending = runtime
            .window_subscriptions
            .borrow_mut()
            .remove_prepared(source.source, source.publication);
        if let Some(pending) = pending {
            clean &= pending.finish_without_reap();
        }
    }
    permits.clear();
    if std::thread::panicking() {
        reaper.release_without_flush();
        return false;
    }
    let reaped = reaper.flush_once_and_release();
    clean && reaped
}

impl InitialWindowSubscriptionAdmissionCleanup {
    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for InitialWindowSubscriptionAdmissionCleanup {
    fn drop(&mut self) {
        if !self.armed || self.sources.is_empty() {
            return;
        }
        if !cleanup_initial_window_subscription_source_coordinates(
            &self.runtime,
            &self.sources,
            &mut self.permits,
        ) {
            self.runtime.request_restart_no_unwind(
                crate::restart::RuntimeRestartReason::UiPlacementWorkFailed,
            );
        }
        self.armed = false;
    }
}

impl PreparedInitialWindowSubscriptionActivationBatch {
    fn issue_lifecycle_membership(&self) -> InitialWindowSubscriptionLifecycleMembership {
        InitialWindowSubscriptionLifecycleMembership {
            runtime: Rc::downgrade(&self.runtime),
            publications: Rc::clone(&self.publications),
        }
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub(in crate::window_publication) fn mint_lifecycle_membership(
        &self,
        app: &crate::application::Application,
        exact: &[(
            WindowPublicationId,
            crate::resource::ScopeId,
            fret_core::AppWindowId,
        )],
    ) -> Result<InitialWindowSubscriptionLifecycleMembership, WindowPublicationError> {
        if !Rc::ptr_eq(&self.runtime, app.runtime()) {
            return Err(WindowPublicationError::ForeignPublication {
                publication: self
                    .publications
                    .first()
                    .map(|member| member.publication)
                    .ok_or(WindowPublicationError::FreshWindowPublicationBatchMismatch)?,
            });
        }
        if exact.len() != self.publications.len()
            || exact.iter().zip(self.publications.iter()).any(
                |((publication, window, platform_window), expected)| {
                    *publication != expected.publication
                        || *window != expected.window
                        || *platform_window != expected.platform_window
                },
            )
        {
            return Err(WindowPublicationError::FreshWindowPublicationBatchMismatch);
        }
        validate_committed_initial_window_subscription_publications(
            &self.runtime,
            &self.publications,
        )
        .map_err(|publication| WindowPublicationError::StalePublication { publication })?;
        Ok(self.issue_lifecycle_membership())
    }

    pub(in crate::window_publication) fn abort(mut self) {
        self.armed = false;
        let clean =
            cleanup_initial_window_subscription_sources(&self.runtime, &mut self.activations);
        drop(self.dispatcher.take());
        if !clean {
            self.runtime.request_restart_no_unwind(
                crate::restart::RuntimeRestartReason::UiPlacementWorkFailed,
            );
        }
    }

    fn validate_committed_sources(
        &self,
        app: &crate::application::Application,
        membership: &InitialWindowSubscriptionLifecycleMembership,
    ) -> Result<(), WindowPublicationId> {
        if !Rc::ptr_eq(&self.runtime, app.runtime())
            || !membership
                .runtime
                .upgrade()
                .is_some_and(|runtime| Rc::ptr_eq(&runtime, &self.runtime))
            || !Rc::ptr_eq(&membership.publications, &self.publications)
        {
            return Err(self
                .publications
                .first()
                .expect("initial source admission requires one publication")
                .publication);
        }
        self.runtime
            .require_user_dispatch_open()
            .map_err(|_| self.publications[0].publication)?;
        validate_committed_initial_window_subscription_publications(
            &self.runtime,
            &self.publications,
        )?;
        if self.activations.is_empty() {
            return Ok(());
        }
        if self.dispatcher.is_none() {
            return Err(self.activations[0].publication);
        }

        let mut activation_index: usize = 0;
        for publication in self.publications.iter() {
            let expected = self
                .runtime
                .window_publications
                .borrow()
                .subscription_sources_to_activate(publication.publication)
                .map_err(|_| publication.publication)?;
            let end = activation_index
                .checked_add(expected.len())
                .ok_or(publication.publication)?;
            let Some(actual) = self.activations.get(activation_index..end) else {
                return Err(publication.publication);
            };
            if expected.iter().zip(actual).any(|(source, activation)| {
                *source != activation.source
                    || activation.window != publication.window
                    || activation.publication != publication.publication
                    || activation.platform_window != publication.platform_window
                    || activation.permit.is_none()
                    || self.runtime.validate_origin(activation.origin).is_err()
                    || self
                        .runtime
                        .window_subscriptions
                        .borrow()
                        .prepared_initial_activation_metadata(
                            activation.source,
                            publication.publication,
                        )
                        != Some((
                            publication.window,
                            activation.origin,
                            activation.driver_kind,
                        ))
            }) {
                return Err(publication.publication);
            }
            activation_index = end;
        }
        if activation_index != self.activations.len() {
            return Err(self.activations[activation_index].publication);
        }
        Ok(())
    }

    fn reserve_activation_fault(&self) {
        self.runtime
            .request_restart_no_unwind(crate::restart::RuntimeRestartReason::UiPlacementWorkFailed);
    }

    fn fail_activation<T>(
        mut self,
        dispatcher: Option<DispatcherHandle>,
        reaper: crate::application::OwnedOwnerReapDeferralGuard,
        failure: WindowSubscriptionActivationFailure,
    ) -> Result<T, WindowPublicationId> {
        self.reserve_activation_fault();
        self.armed = false;
        {
            let mut registry = self.runtime.window_subscriptions.borrow_mut();
            for activation in &self.activations[..failure.started_end] {
                registry.begin_retire(activation.source);
            }
        }
        let mut clean = true;
        for activation in &mut self.activations[failure.unstarted_start..] {
            let pending = self
                .runtime
                .window_subscriptions
                .borrow_mut()
                .remove_prepared(activation.source, activation.publication);
            if let Some(pending) = pending {
                clean &= pending.finish_without_reap();
            }
            drop(activation.permit.take());
        }
        drop(dispatcher);
        drop(self.dispatcher.take());
        let reaped = reaper.flush_once_and_release();
        if !(clean && reaped) {
            self.reserve_activation_fault();
        }
        Err(failure.publication)
    }

    pub(in crate::window_publication) fn activate_after_commit(
        mut self,
        app: &mut crate::application::Application,
        membership: InitialWindowSubscriptionLifecycleMembership,
    ) -> Result<ActivatedInitialWindowSubscriptionSourceBatch, WindowPublicationId> {
        if let Err(publication) = self.validate_committed_sources(app, &membership) {
            self.reserve_activation_fault();
            self.armed = false;
            let clean =
                cleanup_initial_window_subscription_sources(&self.runtime, &mut self.activations);
            drop(self.dispatcher.take());
            if !clean {
                self.reserve_activation_fault();
            }
            return Err(publication);
        }
        let Some(dispatcher) = self.dispatcher.take() else {
            self.armed = false;
            return Ok(ActivatedInitialWindowSubscriptionSourceBatch {
                runtime: Rc::downgrade(&self.runtime),
                publications: Rc::clone(&self.publications),
                activations: std::mem::take(&mut self.activations),
                armed: true,
            });
        };

        let reaper = self.runtime.defer_owner_reaping_owned(false);
        for index in 0..self.activations.len() {
            let (window, publication, source, platform_window, origin, driver_kind, permit) = {
                let activation = &mut self.activations[index];
                (
                    activation.window,
                    activation.publication,
                    activation.source,
                    activation.platform_window,
                    activation.origin,
                    activation.driver_kind,
                    activation
                        .permit
                        .take()
                        .expect("an admitted initial source retains its exact executor permit"),
                )
            };
            let Some(activation) = self
                .runtime
                .window_subscriptions
                .borrow_mut()
                .take_prepared(source, publication)
            else {
                self.reserve_activation_fault();
                drop(permit);
                return self.fail_activation(
                    Some(dispatcher),
                    reaper,
                    WindowSubscriptionActivationFailure {
                        started_end: index,
                        unstarted_start: index,
                        window,
                        publication,
                    },
                );
            };
            let metadata = self
                .runtime
                .window_subscriptions
                .borrow()
                .activating_registration_metadata(source);
            let exact_committed = metadata == Some((window, origin, driver_kind))
                && self
                    .runtime
                    .window_publications
                    .borrow()
                    .subscription_sources_to_activate(publication)
                    .is_ok_and(|sources| sources.contains(&source))
                && validate_committed_initial_window_subscription_publication(
                    &self.runtime,
                    InitialWindowSubscriptionPublicationCoordinate {
                        window,
                        publication,
                        platform_window,
                    },
                )
                .is_ok();
            if !exact_committed {
                self.reserve_activation_fault();
                self.runtime
                    .window_subscriptions
                    .borrow_mut()
                    .remove_activating(source);
                drop(activation);
                drop(permit);
                return self.fail_activation(
                    Some(dispatcher),
                    reaper,
                    WindowSubscriptionActivationFailure {
                        started_end: index,
                        unstarted_start: index + 1,
                        window,
                        publication,
                    },
                );
            }
            let registered = match app.register_window_subscription_from(origin) {
                Ok((subscription, ticket, capability)) => {
                    PreparedInitialWindowSubscriptionRegistration {
                        runtime: Rc::clone(&self.runtime),
                        source,
                        platform_window,
                        activation: Some(activation),
                        permit: Some(permit),
                        subscription: Some(subscription),
                        ticket: Some(ticket),
                        capability: Some(capability),
                    }
                }
                Err(_) => {
                    self.reserve_activation_fault();
                    self.runtime
                        .window_subscriptions
                        .borrow_mut()
                        .remove_activating(source);
                    drop(activation);
                    drop(permit);
                    return self.fail_activation(
                        Some(dispatcher),
                        reaper,
                        WindowSubscriptionActivationFailure {
                            started_end: index,
                            unstarted_start: index + 1,
                            window,
                            publication,
                        },
                    );
                }
            };
            let (source, platform_window, activation, permit, subscription, ticket, capability) =
                registered.into_parts();
            let first_fault = app.begin_unwind_first_fault_reservation(
                crate::restart::RuntimeRestartReason::UiPlacementWorkFailed,
            );
            match activation.run(
                platform_window,
                ticket,
                permit,
                dispatcher.clone(),
                first_fault,
            ) {
                Ok(receipt) if receipt.validates(subscription.id()) => {
                    self.runtime.window_subscriptions.borrow_mut().mark_active(
                        source,
                        subscription,
                        capability,
                    );
                }
                Ok(_) => {
                    subscription.fail_source_for_runtime(
                        SourceFailurePhase::Activation,
                        "the source returned an activation receipt for another Subscription",
                    );
                    self.runtime.poison_owner(origin.owner());
                    self.runtime
                        .window_subscriptions
                        .borrow_mut()
                        .mark_failed(source, subscription);
                    return self.fail_activation(
                        Some(dispatcher),
                        reaper,
                        WindowSubscriptionActivationFailure {
                            started_end: index + 1,
                            unstarted_start: index + 1,
                            window,
                            publication,
                        },
                    );
                }
                Err(error) => {
                    subscription
                        .record_source_failure(SourceFailurePhase::Activation, error.message());
                    self.runtime
                        .window_subscriptions
                        .borrow_mut()
                        .mark_failed(source, subscription);
                    return self.fail_activation(
                        Some(dispatcher),
                        reaper,
                        WindowSubscriptionActivationFailure {
                            started_end: index + 1,
                            unstarted_start: index + 1,
                            window,
                            publication,
                        },
                    );
                }
            }
        }

        drop(dispatcher);
        let reaped = reaper.flush_once_and_release();
        if !reaped {
            let failure =
                self.activations
                    .first()
                    .map(|activation| WindowSubscriptionActivationFailure {
                        started_end: self.activations.len(),
                        unstarted_start: self.activations.len(),
                        window: activation.window,
                        publication: activation.publication,
                    });
            if let Some(failure) = failure {
                let reaper = self.runtime.defer_owner_reaping_owned(false);
                return self.fail_activation(None, reaper, failure);
            }
        }
        self.armed = false;
        Ok(ActivatedInitialWindowSubscriptionSourceBatch {
            runtime: Rc::downgrade(&self.runtime),
            publications: Rc::clone(&self.publications),
            activations: std::mem::take(&mut self.activations),
            armed: true,
        })
    }
}

impl Drop for PreparedInitialWindowSubscriptionActivationBatch {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        self.runtime
            .request_restart_no_unwind(crate::restart::RuntimeRestartReason::UiPlacementWorkFailed);
        let clean =
            cleanup_initial_window_subscription_sources(&self.runtime, &mut self.activations);
        drop(self.dispatcher.take());
        if !clean {
            self.runtime.request_restart_no_unwind(
                crate::restart::RuntimeRestartReason::UiPlacementWorkFailed,
            );
        }
        self.armed = false;
    }
}

impl ActivatedInitialWindowSubscriptionSourceBatch {
    pub(in crate::window_publication) fn validate_exact_active_set(
        &self,
    ) -> Result<(), WindowPublicationId> {
        let Some(runtime) = self.runtime.upgrade() else {
            return self
                .publications
                .first()
                .map_or(Ok(()), |member| Err(member.publication));
        };
        validate_committed_initial_window_subscription_publications(&runtime, &self.publications)?;
        let mut activation_index: usize = 0;
        for publication in self.publications.iter() {
            let expected = runtime
                .window_publications
                .borrow()
                .subscription_sources_to_activate(publication.publication)
                .map_err(|_| publication.publication)?;
            let end = activation_index
                .checked_add(expected.len())
                .ok_or(publication.publication)?;
            let Some(actual) = self.activations.get(activation_index..end) else {
                return Err(publication.publication);
            };
            if expected.iter().zip(actual).any(|(source, activation)| {
                *source != activation.source
                    || runtime
                        .window_subscriptions
                        .borrow()
                        .active_registration_metadata(activation.source)
                        != Some((activation.window, activation.origin, activation.driver_kind))
            }) {
                return Err(publication.publication);
            }
            activation_index = end;
        }
        if activation_index != self.activations.len() {
            return Err(self.activations[activation_index].publication);
        }
        Ok(())
    }

    pub(in crate::window_publication) fn complete_success(&mut self) {
        self.armed = false;
    }

    fn fail_closed(&mut self) {
        let Some(runtime) = self.runtime.upgrade() else {
            self.armed = false;
            return;
        };
        runtime
            .request_restart_no_unwind(crate::restart::RuntimeRestartReason::UiPlacementWorkFailed);
        let reaper = runtime.defer_owner_reaping_owned(false);
        {
            let mut registry = runtime.window_subscriptions.borrow_mut();
            for activation in &self.activations {
                registry.begin_retire(activation.source);
            }
        }
        if std::thread::panicking() {
            reaper.release_without_flush();
        } else if !reaper.flush_once_and_release() {
            runtime.request_restart_no_unwind(
                crate::restart::RuntimeRestartReason::UiPlacementWorkFailed,
            );
        }
        self.armed = false;
    }
}

impl Drop for ActivatedInitialWindowSubscriptionSourceBatch {
    fn drop(&mut self) {
        if self.armed {
            self.fail_closed();
        }
    }
}

fn validate_committed_initial_window_subscription_publications(
    runtime: &RuntimeInner,
    publications: &[InitialWindowSubscriptionPublicationCoordinate],
) -> Result<(), WindowPublicationId> {
    for publication in publications {
        validate_committed_initial_window_subscription_publication(runtime, *publication)?;
    }
    Ok(())
}

fn validate_committed_initial_window_subscription_publication(
    runtime: &RuntimeInner,
    coordinate: InitialWindowSubscriptionPublicationCoordinate,
) -> Result<(), WindowPublicationId> {
    let publications = runtime.window_publications.borrow();
    let exact = publications.head(coordinate.window) == Some(coordinate.publication)
        && publications.publication_window(coordinate.publication) == Ok(coordinate.window)
        && publications.platform_window_for_scope(coordinate.window)
            == Ok(coordinate.platform_window)
        && publications.scope_for_platform_window(coordinate.platform_window)
            == Ok(coordinate.window);
    exact.then_some(()).ok_or(coordinate.publication)
}

/// Single-use proof that one exact committed reconstruction source may create its managed
/// Subscription while ordinary user dispatch remains closed.
///
/// Only this module can construct the proof. It owns the prepared activator and reserved executor
/// permit, so the registration operation cannot be detached from the source that will enter the
/// Window reverse index.
#[must_use = "consume the exact source registration or let it fail closed"]
pub(crate) struct ExactReconstructionWindowSubscriptionRegistration {
    runtime: Rc<RuntimeInner>,
    window: crate::resource::ScopeId,
    publication: WindowPublicationId,
    source: WindowSubscriptionSourceId,
    platform_window: fret_core::AppWindowId,
    origin: CodeOrigin,
    driver_kind: SourceDriverKind,
    admission: ExtensionWindowUiReconstructionAdmission,
    activation: Option<PreparedSourceActivation>,
    permit: Option<SourceDriverPermit>,
}

/// Managed registration still paired with the exact activator and permit that must consume it.
#[must_use = "install the registered source into the Window reverse index"]
pub(crate) struct RegisteredReconstructionWindowSubscriptionSource {
    runtime: Rc<RuntimeInner>,
    source: WindowSubscriptionSourceId,
    platform_window: fret_core::AppWindowId,
    origin: CodeOrigin,
    activation: Option<PreparedSourceActivation>,
    permit: Option<SourceDriverPermit>,
    subscription: Option<Subscription>,
    ticket: Option<SubscriptionTicket>,
    capability: Option<ManagedSubscriptionCapability>,
}

impl ExactReconstructionWindowSubscriptionRegistration {
    fn new(
        runtime: Rc<RuntimeInner>,
        prepared: &PreparedWindowSubscriptionActivationAdmission,
        activation: PreparedSourceActivation,
        permit: SourceDriverPermit,
    ) -> Self {
        Self {
            runtime,
            window: prepared.window,
            publication: prepared.publication,
            source: prepared.source,
            platform_window: prepared.platform_window,
            origin: prepared.origin,
            driver_kind: prepared.driver_kind,
            admission: prepared.admission.clone(),
            activation: Some(activation),
            permit: Some(permit),
        }
    }

    pub(crate) fn validate(
        &self,
        runtime: &Rc<RuntimeInner>,
    ) -> Result<(), WindowPublicationError> {
        if !Rc::ptr_eq(&self.runtime, runtime) {
            self.admission.request_restart();
            return Err(WindowPublicationError::ForeignPublication {
                publication: self.publication,
            });
        }
        runtime.validate_committed_window_publication_reconstruction_source_admission(
            &self.admission,
            self.window,
            self.publication,
            self.platform_window,
        )?;
        let source_is_exact = runtime
            .window_publications
            .borrow()
            .subscription_sources_to_activate(self.publication)
            .is_ok_and(|sources| sources.contains(&self.source))
            && runtime
                .window_subscriptions
                .borrow()
                .activating_registration_metadata(self.source)
                == Some((self.window, self.origin, self.driver_kind));
        if source_is_exact {
            return Ok(());
        }
        self.admission.request_restart();
        Err(WindowPublicationError::SubscriptionSourceAccounting {
            publication: self.publication,
        })
    }

    pub(crate) fn origin(&self) -> CodeOrigin {
        self.origin
    }

    pub(crate) fn complete(
        mut self,
        subscription: Subscription,
        ticket: SubscriptionTicket,
        capability: ManagedSubscriptionCapability,
    ) -> RegisteredReconstructionWindowSubscriptionSource {
        RegisteredReconstructionWindowSubscriptionSource {
            runtime: Rc::clone(&self.runtime),
            source: self.source,
            platform_window: self.platform_window,
            origin: self.origin,
            activation: self.activation.take(),
            permit: self.permit.take(),
            subscription: Some(subscription),
            ticket: Some(ticket),
            capability: Some(capability),
        }
    }
}

impl Drop for ExactReconstructionWindowSubscriptionRegistration {
    fn drop(&mut self) {
        if self.activation.is_some() {
            self.runtime
                .window_subscriptions
                .borrow_mut()
                .remove_activating(self.source);
        }
    }
}

impl RegisteredReconstructionWindowSubscriptionSource {
    fn into_parts(
        mut self,
    ) -> (
        WindowSubscriptionSourceId,
        fret_core::AppWindowId,
        CodeOrigin,
        PreparedSourceActivation,
        SourceDriverPermit,
        Subscription,
        SubscriptionTicket,
        ManagedSubscriptionCapability,
    ) {
        (
            self.source,
            self.platform_window,
            self.origin,
            self.activation
                .take()
                .expect("a registered source retains its exact activator"),
            self.permit
                .take()
                .expect("a registered source retains its exact executor permit"),
            self.subscription
                .take()
                .expect("a registered source retains its managed Subscription"),
            self.ticket
                .take()
                .expect("a registered source retains its managed Subscription ticket"),
            self.capability
                .take()
                .expect("a registered source retains its reverse-index capability"),
        )
    }
}

impl Drop for RegisteredReconstructionWindowSubscriptionSource {
    fn drop(&mut self) {
        if self.activation.is_some() {
            if let Some(subscription) = &self.subscription {
                subscription.cancel();
            }
            self.runtime
                .window_subscriptions
                .borrow_mut()
                .remove_activating(self.source);
        }
    }
}

/// Batch-wide source admission held across reconstruction head publication.
///
/// Every executor permit is reserved before this value is constructed. It deliberately retains
/// no running source and performs no registration; later post-commit activation consumes the
/// exact permits under the same reconstruction admission.
pub(in crate::window_publication) struct PreparedWindowSubscriptionActivationBatch {
    dispatcher: Option<DispatcherHandle>,
    activations: Vec<PreparedWindowSubscriptionActivationAdmission>,
}

/// Fail-closed guard for the exact source batch after every activator and activation reaper.
///
/// The transaction boundary must revalidate every committed Window member and this exact active
/// source set before crossing later reconstruction phases. Abandonment makes every started source
/// cancellation-reachable while preserving the already-committed Window heads.
#[must_use = "retain the exact active-source witness until reconstruction completes or fails closed"]
pub(in crate::window_publication) struct ActivatedWindowSubscriptionSourceBatch {
    runtime: Weak<RuntimeInner>,
    activations: Vec<PreparedWindowSubscriptionActivationAdmission>,
    armed: bool,
}

#[derive(Clone, Copy)]
struct WindowSubscriptionActivationFailure {
    started_end: usize,
    unstarted_start: usize,
    window: crate::resource::ScopeId,
    publication: WindowPublicationId,
}

impl ActivatedWindowSubscriptionSourceBatch {
    pub(in crate::window_publication) fn validate_exact_active_set(
        &self,
    ) -> Result<(), WindowPublicationId> {
        let Some(runtime) = self.runtime.upgrade() else {
            return self
                .activations
                .first()
                .map_or(Ok(()), |activation| Err(activation.publication));
        };
        validate_activated_window_subscription_sources(&runtime, &self.activations, None)
    }

    pub(in crate::window_publication) fn validate_exact_active_set_against_expectation(
        &self,
        expectation: &ExtensionWindowUiReconstructionExpectation,
    ) -> Result<(), WindowPublicationId> {
        let Some(runtime) = self.runtime.upgrade() else {
            return self
                .activations
                .first()
                .map_or(Ok(()), |activation| Err(activation.publication));
        };
        validate_activated_window_subscription_sources(
            &runtime,
            &self.activations,
            Some(expectation),
        )
    }

    fn retire_sources(&self) {
        let Some(runtime) = self.runtime.upgrade() else {
            return;
        };
        self.retire_sources_in(&runtime);
    }

    fn retire_sources_in(&self, runtime: &RuntimeInner) {
        let mut registry = runtime.window_subscriptions.borrow_mut();
        for activation in &self.activations {
            registry.begin_retire(activation.source);
        }
    }

    fn finish_failure_cleanup(&self) {
        let Some(runtime) = self.runtime.upgrade() else {
            return;
        };
        if let Some(activation) = self.activations.first() {
            let _ = runtime.reap_window_subscription_activation_owners(
                activation.window,
                activation.publication,
            );
        }
        runtime.request_restart(crate::restart::RuntimeRestartReason::UiPlacementWorkFailed);
    }

    pub(in crate::window_publication) fn fail_closed(mut self) {
        self.retire_without_reap();
        self.finish_failure_cleanup_now();
    }

    pub(in crate::window_publication) fn retire_without_reap(&mut self) {
        self.retire_sources();
        self.armed = false;
    }

    pub(in crate::window_publication) fn retire_without_reap_in(&mut self, runtime: &RuntimeInner) {
        self.retire_sources_in(runtime);
        self.armed = false;
    }

    pub(in crate::window_publication) fn complete_success(&mut self) {
        self.armed = false;
    }

    pub(in crate::window_publication) fn finish_failure_cleanup_now(&self) {
        self.finish_failure_cleanup();
    }
}

fn validate_activated_window_subscription_sources(
    runtime: &RuntimeInner,
    activations: &[PreparedWindowSubscriptionActivationAdmission],
    expectation: Option<&ExtensionWindowUiReconstructionExpectation>,
) -> Result<(), WindowPublicationId> {
    let mut index = 0;
    while index < activations.len() {
        let first = &activations[index];
        let publication = first.publication;
        let admission_valid = match expectation {
            Some(expectation) => runtime
                .validate_committed_window_publication_reconstruction_source_admission_against_expectation(
                    &first.admission,
                    expectation,
                    first.window,
                    publication,
                    first.platform_window,
                ),
            None => runtime.validate_committed_window_publication_reconstruction_source_admission(
                &first.admission,
                first.window,
                publication,
                first.platform_window,
            ),
        };
        if admission_valid.is_err() {
            return Err(publication);
        }
        let end = activations[index..]
            .iter()
            .position(|activation| activation.publication != publication)
            .map_or(activations.len(), |offset| index + offset);
        let expected = runtime
            .window_publications
            .borrow()
            .subscription_sources_to_activate(publication)
            .map_err(|_| publication)?;
        if expected.len() != end - index
            || expected
                .iter()
                .zip(&activations[index..end])
                .any(|(source, activation)| {
                    *source != activation.source
                        || activation.window != first.window
                        || activation.platform_window != first.platform_window
                        || !activation.admission.matches(&first.admission)
                        || runtime.validate_origin(activation.origin).is_err()
                        || runtime
                            .window_subscriptions
                            .borrow()
                            .active_registration_metadata(activation.source)
                            != Some((activation.window, activation.origin, activation.driver_kind))
                })
        {
            first.admission.request_restart();
            return Err(publication);
        }
        index = end;
    }
    Ok(())
}

impl Drop for ActivatedWindowSubscriptionSourceBatch {
    fn drop(&mut self) {
        if self.armed {
            self.retire_sources();
            self.finish_failure_cleanup();
        }
    }
}

impl PreparedWindowSubscriptionActivationBatch {
    pub(in crate::window_publication) fn abort_prepared_sources(self, runtime: &RuntimeInner) {
        let Self {
            dispatcher,
            activations,
        } = self;
        let coordinate = activations
            .first()
            .map(|activation| (activation.window, activation.publication));
        let reap_deferral = runtime.defer_owner_reaping();
        for activation in &activations {
            runtime.abort_prepared_window_subscription_sources(
                activation.window,
                activation.publication,
                std::slice::from_ref(&activation.source),
            );
        }
        drop(activations);
        drop(dispatcher);
        drop(reap_deferral);
        if let Some((window, publication)) = coordinate {
            let _ = runtime.reap_window_subscription_activation_owners(window, publication);
        }
    }

    fn validate_committed_sources(
        &self,
        app: &crate::application::Application,
    ) -> Result<(), WindowPublicationId> {
        let runtime = app.runtime();
        if self.activations.is_empty() {
            return Ok(());
        }
        if self.dispatcher.is_none() {
            return Err(self.activations[0].publication);
        }

        let mut index = 0;
        while index < self.activations.len() {
            let first = &self.activations[index];
            let publication = first.publication;
            if runtime
                .validate_committed_window_publication_reconstruction_source_admission(
                    &first.admission,
                    first.window,
                    publication,
                    first.platform_window,
                )
                .is_err()
            {
                return Err(publication);
            }
            let end = self.activations[index..]
                .iter()
                .position(|activation| activation.publication != publication)
                .map_or(self.activations.len(), |offset| index + offset);
            let expected = runtime
                .window_publications
                .borrow()
                .subscription_sources_to_activate(publication)
                .map_err(|_| publication)?;
            if expected.len() != end - index
                || expected
                    .iter()
                    .zip(&self.activations[index..end])
                    .any(|(source, activation)| {
                        *source != activation.source
                            || activation.window != first.window
                            || activation.platform_window != first.platform_window
                            || !activation.admission.matches(&first.admission)
                            || activation.permit.is_none()
                    })
            {
                first.admission.request_restart();
                return Err(publication);
            }
            for activation in &self.activations[index..end] {
                let metadata = runtime
                    .window_subscriptions
                    .borrow()
                    .prepared_activation_metadata(activation.source, publication);
                if metadata != Some((activation.origin, activation.driver_kind)) {
                    activation.admission.request_restart();
                    return Err(publication);
                }
            }
            index = end;
        }
        Ok(())
    }

    fn retire_started_sources(&self, runtime: &RuntimeInner, end: usize) {
        let mut registry = runtime.window_subscriptions.borrow_mut();
        for activation in &self.activations[..end] {
            registry.begin_retire(activation.source);
        }
    }

    fn abort_unstarted_sources(&self, runtime: &RuntimeInner, start: usize) {
        for activation in &self.activations[start..] {
            runtime.abort_prepared_window_subscription_sources(
                activation.window,
                activation.publication,
                std::slice::from_ref(&activation.source),
            );
        }
    }

    fn fail_activation<T>(
        self,
        runtime: &RuntimeInner,
        dispatcher: DispatcherHandle,
        reap_deferral: OwnerReapDeferralGuard<'_>,
        failure: WindowSubscriptionActivationFailure,
    ) -> Result<T, WindowPublicationId> {
        self.retire_started_sources(runtime, failure.started_end);
        self.abort_unstarted_sources(runtime, failure.unstarted_start);
        drop(dispatcher);
        drop(self);
        drop(reap_deferral);
        let _ =
            runtime.reap_window_subscription_activation_owners(failure.window, failure.publication);
        runtime.request_restart(crate::restart::RuntimeRestartReason::UiPlacementWorkFailed);
        Err(failure.publication)
    }

    pub(in crate::window_publication) fn activate_after_commit(
        mut self,
        app: &mut crate::application::Application,
    ) -> Result<ActivatedWindowSubscriptionSourceBatch, WindowPublicationId> {
        let runtime = Rc::clone(app.runtime());
        let fallback = self
            .activations
            .first()
            .map(|activation| (activation.window, activation.publication));
        if let Err(publication) = self.validate_committed_sources(app) {
            self.abort_prepared_sources(&runtime);
            runtime.request_restart(crate::restart::RuntimeRestartReason::UiPlacementWorkFailed);
            return Err(publication);
        }
        let Some(dispatcher) = self.dispatcher.take() else {
            return Ok(ActivatedWindowSubscriptionSourceBatch {
                runtime: Rc::downgrade(&runtime),
                activations: self.activations,
                armed: true,
            });
        };
        let reap_deferral = runtime.defer_owner_reaping();

        for index in 0..self.activations.len() {
            let (window, publication, source, permit) = {
                let activation = &mut self.activations[index];
                (
                    activation.window,
                    activation.publication,
                    activation.source,
                    activation
                        .permit
                        .take()
                        .expect("an admitted source retains its exact executor permit"),
                )
            };
            let Some(activation) = runtime
                .window_subscriptions
                .borrow_mut()
                .take_prepared(source, publication)
            else {
                drop(permit);
                return self.fail_activation(
                    &runtime,
                    dispatcher,
                    reap_deferral,
                    WindowSubscriptionActivationFailure {
                        started_end: index,
                        unstarted_start: index,
                        window,
                        publication,
                    },
                );
            };
            let registration = ExactReconstructionWindowSubscriptionRegistration::new(
                Rc::clone(&runtime),
                &self.activations[index],
                activation,
                permit,
            );
            let registered =
                match app.register_exact_reconstruction_window_subscription(registration) {
                    Ok(registered) => registered,
                    Err(_) => {
                        return self.fail_activation(
                            &runtime,
                            dispatcher,
                            reap_deferral,
                            WindowSubscriptionActivationFailure {
                                started_end: index,
                                unstarted_start: index + 1,
                                window,
                                publication,
                            },
                        );
                    }
                };
            let (
                source,
                platform_window,
                origin,
                activation,
                permit,
                subscription,
                ticket,
                capability,
            ) = registered.into_parts();
            let first_fault = app.begin_unwind_first_fault_reservation(
                crate::restart::RuntimeRestartReason::UiPlacementWorkFailed,
            );
            match activation.run(
                platform_window,
                ticket,
                permit,
                dispatcher.clone(),
                first_fault,
            ) {
                Ok(receipt) if receipt.validates(subscription.id()) => {
                    runtime.window_subscriptions.borrow_mut().mark_active(
                        source,
                        subscription,
                        capability,
                    );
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
                    return self.fail_activation(
                        &runtime,
                        dispatcher,
                        reap_deferral,
                        WindowSubscriptionActivationFailure {
                            started_end: index + 1,
                            unstarted_start: index + 1,
                            window,
                            publication,
                        },
                    );
                }
                Err(error) => {
                    subscription
                        .record_source_failure(SourceFailurePhase::Activation, error.message());
                    runtime
                        .window_subscriptions
                        .borrow_mut()
                        .mark_failed(source, subscription);
                    return self.fail_activation(
                        &runtime,
                        dispatcher,
                        reap_deferral,
                        WindowSubscriptionActivationFailure {
                            started_end: index + 1,
                            unstarted_start: index + 1,
                            window,
                            publication,
                        },
                    );
                }
            }
        }

        drop(dispatcher);
        drop(reap_deferral);
        if let Some((window, publication)) = fallback
            && runtime.reap_window_subscription_activation_owners(window, publication)
        {
            self.retire_started_sources(&runtime, self.activations.len());
            drop(self);
            runtime.request_restart(crate::restart::RuntimeRestartReason::UiPlacementWorkFailed);
            return Err(publication);
        }
        Ok(ActivatedWindowSubscriptionSourceBatch {
            runtime: Rc::downgrade(&runtime),
            activations: self.activations,
            armed: true,
        })
    }
}

impl PreparedSourceActivation {
    pub(in crate::window_publication) fn run(
        self,
        window: fret_core::AppWindowId,
        ticket: SubscriptionTicket,
        permit: SourceDriverPermit,
        dispatcher: DispatcherHandle,
        first_fault: crate::application::UnwindFirstFaultReservation,
    ) -> Result<SourceActivationReceipt, SourceActivationError> {
        let receiver = SourceReceiver::window(ticket.ingress(), self.inbox, dispatcher, window);
        self.activation.run(
            WindowSubscriptionActivation::new(receiver, ticket, permit),
            first_fault,
        )
    }
}

pub(in crate::window_publication) struct InstalledWindowSubscriptionBatch {
    runtime: Weak<RuntimeInner>,
    window: crate::resource::ScopeId,
    publication: WindowPublicationId,
    products: Vec<PublishedWindowSubscription>,
    new_sources: Vec<WindowSubscriptionSourceId>,
    reused_activators: Vec<PendingWindowSourceActivator>,
    active: bool,
}

impl InstalledWindowSubscriptionBatch {
    pub(in crate::window_publication) fn products(&self) -> &[PublishedWindowSubscription] {
        &self.products
    }

    pub(in crate::window_publication) fn new_sources(&self) -> &[WindowSubscriptionSourceId] {
        &self.new_sources
    }

    pub(in crate::window_publication) fn prepare_commit(
        &self,
        runtime: &RuntimeInner,
    ) -> Result<(), WindowPublicationError> {
        runtime
            .window_subscriptions
            .borrow_mut()
            .prepare_reuse_activator_retention(self.publication, self.reused_activators.len())
    }

    pub(in crate::window_publication) fn commit(mut self, runtime: &RuntimeInner) {
        runtime
            .window_subscriptions
            .borrow_mut()
            .commit_reuse_activator_retention(self.publication, &mut self.reused_activators);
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
    pub(in crate::window_publication) fn validate_active_window_subscription_sources_for_publication(
        &self,
        window: crate::resource::ScopeId,
        publication: WindowPublicationId,
    ) -> Result<(), WindowPublicationError> {
        let sources = self
            .window_publications
            .borrow()
            .publication_subscription_sources(publication)?;
        let registry = self.window_subscriptions.borrow();
        for source in sources {
            let Some((source_window, origin, _)) = registry.active_registration_metadata(source)
            else {
                return Err(WindowPublicationError::StalePublication { publication });
            };
            if source_window != window || self.validate_origin(origin).is_err() {
                return Err(WindowPublicationError::StalePublication { publication });
            }
        }
        Ok(())
    }

    fn release_retained_window_subscription_activators_inner(
        &self,
        publication: WindowPublicationId,
    ) -> (bool, bool) {
        let activators = self
            .window_subscriptions
            .borrow_mut()
            .take_retained_reuse_activators(publication);
        let had_activators = !activators.is_empty();
        let mut all_released = true;
        for activation in activators {
            all_released &= activation.finish_without_reap();
        }
        (all_released, had_activators)
    }

    pub(in crate::window_publication) fn release_retained_window_subscription_activators(
        &self,
        publication: WindowPublicationId,
    ) -> bool {
        self.release_retained_window_subscription_activators_inner(publication)
            .0
    }

    pub(in crate::window_publication) fn install_window_subscriptions<S>(
        &self,
        window: crate::resource::ScopeId,
        publication: WindowPublicationId,
        bindings: Vec<PendingWindowSubscriptionBinding>,
        sibling: Option<Rc<RefCell<Option<S>>>>,
    ) -> Result<InstalledWindowSubscriptionBatch, WindowPublicationError> {
        let mut initial_cleanup =
            WindowPublicationSiblingPreCleanup::new(sibling.as_ref().map(Rc::clone));
        let mut batch = InstalledWindowSubscriptionBatch {
            runtime: self.weak_self(),
            window,
            publication,
            products: Vec::with_capacity(bindings.len()),
            new_sources: Vec::new(),
            reused_activators: Vec::new(),
            active: true,
        };
        initial_cleanup.disarm();
        for binding in bindings {
            let declaration = binding.declaration;
            let mut cleanup =
                WindowPublicationSiblingPreCleanup::new(sibling.as_ref().map(Rc::clone));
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
                self.require_user_dispatch_open()?;
                batch.reused_activators.push(declaration.activation);
                source
            } else {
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
            cleanup.disarm();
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

    #[cfg(test)]
    pub(crate) fn abort_prepared_window_subscription_source_at_for_test(
        &self,
        window: crate::resource::ScopeId,
        publication: WindowPublicationId,
        index: usize,
    ) -> bool {
        let source = self
            .window_publications
            .borrow()
            .subscription_sources_to_activate(publication)
            .ok()
            .and_then(|sources| sources.get(index).copied());
        let Some(source) = source else {
            return false;
        };
        if !self
            .window_subscriptions
            .borrow()
            .is_prepared_for(source, publication)
        {
            return false;
        }
        self.abort_prepared_window_subscription_sources(
            window,
            publication,
            std::slice::from_ref(&source),
        );
        true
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

    fn finish_retained_window_subscription_activators(
        &self,
        window: crate::resource::ScopeId,
        publication: WindowPublicationId,
    ) -> bool {
        let (all_released, had_activators) =
            self.release_retained_window_subscription_activators_inner(publication);
        if !all_released {
            return false;
        }
        if !had_activators {
            return self.require_user_dispatch_open().is_ok();
        }
        if self.reap_window_subscription_activation_owners(window, publication) {
            return false;
        }
        self.require_user_dispatch_open().is_ok()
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
        self.reap_window_subscription_sources_with_restart_policy(removed, true);
    }

    pub(crate) fn reap_window_subscription_sources_preserving_primary(
        &self,
        removed: impl IntoIterator<Item = SubscriptionId>,
    ) {
        self.reap_window_subscription_sources_with_restart_policy(removed, false);
    }

    fn reap_window_subscription_sources_with_restart_policy(
        &self,
        removed: impl IntoIterator<Item = SubscriptionId>,
        publish_accounting_restart: bool,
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
        if publish_accounting_restart && outcome.accounting_failed {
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
        let _ = self.finish_retained_window_subscription_activators(window, publication);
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

    pub(super) fn active_window_subscription_parts(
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
    pub(in crate::window_publication) fn admit_initial_window_subscriptions(
        &self,
        publications: &[(WindowPublicationId, crate::resource::ScopeId)],
    ) -> Result<PreparedInitialWindowSubscriptionActivationBatch, WindowPublicationError> {
        let runtime = Rc::clone(self.runtime());
        let first_publication = publications
            .first()
            .map(|(publication, _)| *publication)
            .ok_or(WindowPublicationError::FreshWindowPublicationBatchMismatch)?;
        let mut publication_coordinates = Vec::new();
        publication_coordinates
            .try_reserve_exact(publications.len())
            .map_err(|_| WindowPublicationError::PublicationCapacity {
                publication: first_publication,
            })?;
        let mut cleanup = InitialWindowSubscriptionAdmissionCleanup {
            runtime: Rc::clone(&runtime),
            sources: Vec::new(),
            permits: Vec::new(),
            armed: true,
        };

        for (index, (publication, window)) in publications.iter().copied().enumerate() {
            runtime.validate_window_publication_admission(
                &WindowPublicationAdmission::ordinary(),
                window,
            )?;
            if publications[..index]
                .iter()
                .any(|(prior_publication, prior_window)| {
                    *prior_publication == publication || *prior_window == window
                })
            {
                return Err(WindowPublicationError::FreshWindowPublicationBatchMismatch);
            }
            let store = runtime.window_publications.borrow();
            if store.publication_window(publication)? != window || store.head(window).is_some() {
                return Err(WindowPublicationError::StalePublication { publication });
            }
            let platform_window = store.platform_window_for_scope(window)?;
            let bound_scope = store.scope_for_platform_window(platform_window)?;
            if bound_scope != window {
                return Err(WindowPublicationError::PlatformWindowBindingMismatch {
                    platform_window,
                    expected: window,
                    actual: bound_scope,
                });
            }
            let sources = store.subscription_sources_to_activate(publication)?;
            drop(store);
            if runtime
                .window_subscriptions
                .borrow()
                .has_retained_reuse_activators(publication)
            {
                return Err(WindowPublicationError::SubscriptionSourceAccounting { publication });
            }
            publication_coordinates.push(InitialWindowSubscriptionPublicationCoordinate {
                window,
                publication,
                platform_window,
            });
            cleanup
                .sources
                .try_reserve(sources.len())
                .map_err(|_| WindowPublicationError::PublicationCapacity { publication })?;
            for source in sources {
                if cleanup.sources.iter().any(
                    |candidate: &InitialWindowSubscriptionSourceCoordinate| {
                        candidate.source == source
                    },
                ) {
                    return Err(WindowPublicationError::SubscriptionSourceAccounting {
                        publication,
                    });
                }
                cleanup
                    .sources
                    .push(InitialWindowSubscriptionSourceCoordinate {
                        window,
                        publication,
                        source,
                        platform_window,
                    });
            }
        }

        let mut pending = Vec::new();
        pending
            .try_reserve_exact(cleanup.sources.len())
            .map_err(|_| WindowPublicationError::PublicationCapacity {
                publication: first_publication,
            })?;
        for source in &cleanup.sources {
            let (source_window, origin, driver_kind) = runtime
                .window_subscriptions
                .borrow()
                .prepared_initial_activation_metadata(source.source, source.publication)
                .ok_or(WindowPublicationError::SubscriptionSourceAccounting {
                    publication: source.publication,
                })?;
            if source_window != source.window {
                return Err(WindowPublicationError::SubscriptionSourceAccounting {
                    publication: source.publication,
                });
            }
            self.validate_origin(origin)?;
            pending.push(PendingInitialWindowSubscriptionActivationAdmission {
                window: source.window,
                publication: source.publication,
                source: source.source,
                platform_window: source.platform_window,
                origin,
                driver_kind,
            });
        }

        if pending.is_empty() {
            cleanup.disarm();
            return Ok(PreparedInitialWindowSubscriptionActivationBatch {
                runtime,
                publications: Rc::from(publication_coordinates.into_boxed_slice()),
                dispatcher: None,
                activations: Vec::new(),
                armed: true,
            });
        }
        let (dispatcher, spawner) = self
            .execution_ports()
            .ok_or(WindowPublicationError::SubscriptionExecutionUnavailable)?;
        cleanup
            .permits
            .try_reserve_exact(pending.len())
            .map_err(|_| WindowPublicationError::PublicationCapacity {
                publication: first_publication,
            })?;
        for activation in &pending {
            cleanup.permits.push(
                SourceDriverPermit::reserve(activation.driver_kind, spawner.as_ref()).map_err(
                    |reason| {
                        WindowPublicationError::Subscription(SubscriptionError::ExecutionRejected {
                            reason,
                        })
                    },
                )?,
            );
        }
        let mut activations = Vec::new();
        activations.try_reserve_exact(pending.len()).map_err(|_| {
            WindowPublicationError::PublicationCapacity {
                publication: first_publication,
            }
        })?;
        for (activation, permit) in pending.into_iter().zip(cleanup.permits.drain(..)) {
            activations.push(PreparedInitialWindowSubscriptionActivationAdmission {
                window: activation.window,
                publication: activation.publication,
                source: activation.source,
                platform_window: activation.platform_window,
                origin: activation.origin,
                driver_kind: activation.driver_kind,
                permit: Some(permit),
            });
        }
        cleanup.disarm();
        Ok(PreparedInitialWindowSubscriptionActivationBatch {
            runtime,
            publications: Rc::from(publication_coordinates.into_boxed_slice()),
            dispatcher: Some(dispatcher),
            activations,
            armed: true,
        })
    }

    pub(in crate::window_publication) fn admit_extension_reconstruction_window_subscriptions(
        &self,
        publications: &[(
            WindowPublicationId,
            crate::resource::ScopeId,
            ExtensionWindowUiReconstructionAdmission,
        )],
    ) -> Result<PreparedWindowSubscriptionActivationBatch, WindowPublicationError> {
        let runtime = Rc::clone(self.runtime());
        let first_publication = publications
            .first()
            .map(|(publication, _, _)| *publication)
            .ok_or(WindowPublicationError::ExtensionWindowUiParticipantMismatch)?;
        let mut pending: Vec<(
            crate::resource::ScopeId,
            WindowPublicationId,
            WindowSubscriptionSourceId,
            fret_core::AppWindowId,
            CodeOrigin,
            SourceDriverKind,
            ExtensionWindowUiReconstructionAdmission,
        )> = Vec::new();

        for (publication, window, admission) in publications {
            runtime.validate_window_publication_admission(
                &WindowPublicationAdmission::extension_reconstruction(admission.clone()),
                *window,
            )?;
            if runtime
                .window_subscriptions
                .borrow()
                .has_retained_reuse_activators(*publication)
            {
                return Err(WindowPublicationError::SubscriptionSourceAccounting {
                    publication: *publication,
                });
            }
            let platform_window = runtime
                .window_publications
                .borrow()
                .platform_window_for_scope(*window)?;
            let sources = runtime
                .window_publications
                .borrow()
                .subscription_sources_to_activate(*publication)?;
            pending.try_reserve(sources.len()).map_err(|_| {
                WindowPublicationError::PublicationCapacity {
                    publication: *publication,
                }
            })?;
            for source in sources {
                if pending
                    .iter()
                    .any(|(_, _, pending_source, _, _, _, _)| *pending_source == source)
                {
                    return Err(WindowPublicationError::SubscriptionSourceAccounting {
                        publication: *publication,
                    });
                }
                let (origin, driver_kind) = runtime
                    .window_subscriptions
                    .borrow()
                    .prepared_activation_metadata(source, *publication)
                    .ok_or(WindowPublicationError::SubscriptionSourceAccounting {
                        publication: *publication,
                    })?;
                self.validate_origin(origin)?;
                pending.push((
                    *window,
                    *publication,
                    source,
                    platform_window,
                    origin,
                    driver_kind,
                    admission.clone(),
                ));
            }
        }

        if pending.is_empty() {
            return Ok(PreparedWindowSubscriptionActivationBatch {
                dispatcher: None,
                activations: Vec::new(),
            });
        }
        let (dispatcher, spawner) = self
            .execution_ports()
            .ok_or(WindowPublicationError::SubscriptionExecutionUnavailable)?;
        let mut activations = Vec::new();
        activations.try_reserve_exact(pending.len()).map_err(|_| {
            WindowPublicationError::PublicationCapacity {
                publication: first_publication,
            }
        })?;
        for (window, publication, source, platform_window, origin, driver_kind, admission) in
            pending
        {
            let permit =
                SourceDriverPermit::reserve(driver_kind, spawner.as_ref()).map_err(|reason| {
                    WindowPublicationError::Subscription(SubscriptionError::ExecutionRejected {
                        reason,
                    })
                })?;
            activations.push(PreparedWindowSubscriptionActivationAdmission {
                window,
                publication,
                source,
                platform_window,
                origin,
                driver_kind,
                admission,
                permit: Some(permit),
            });
        }
        Ok(PreparedWindowSubscriptionActivationBatch {
            dispatcher: Some(dispatcher),
            activations,
        })
    }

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
        if !runtime.finish_retained_window_subscription_activators(window, publication) {
            return WindowSubscriptionActivationOutcome::RestartRequired;
        }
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
            let first_fault = self.begin_unwind_first_fault_reservation(
                crate::restart::RuntimeRestartReason::UiPlacementWorkFailed,
            );
            match activation.run(
                platform_window,
                ticket,
                permit,
                dispatcher.clone(),
                first_fault,
            ) {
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
}

#[cfg(test)]
mod initial_startup_tests {
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use super::*;
    use crate::application::Application;
    use crate::census::CodeCarrierKind;
    use crate::entity::Entity;
    use crate::execution::{
        DispatchPriority, Dispatcher, FutureDrain, FutureDrainClaimed, FutureSpawnRejectReason,
        FutureSpawnRejected, FutureSpawner, Runnable, SendDriver, SendDriverPermit,
    };
    use crate::resource::{ScopeId, ScopeKey};
    use crate::subscription::source::{SourceActivationError, SourceDescriptor, SourceKindId};
    use crate::window_publication::transaction::{
        InitialWindowPublicationBatchCommitOutcome, InitialWindowSourceActivationHandoff,
        PreparedInitialWindowPublication, PreparedInitialWindowPublicationBatch,
    };
    use crate::window_publication::{
        InitialWindowRootReifier, UnpublishedWindowUiCleanupFinish, WindowPublicationId,
        WindowSubscriptionKey, WindowUiAuthority, WindowUiRetention,
    };

    const INITIAL_SOURCE_KIND: SourceKindId = SourceKindId::from_u128(0x5354_4152_5455_5001);

    #[derive(Default)]
    struct TestDispatcher;

    unsafe impl Dispatcher for TestDispatcher {
        fn dispatch_on_main_thread(&self, _task: Runnable) {}

        fn dispatch_background(&self, _task: Runnable, _priority: DispatchPriority) {}

        fn dispatch_after(&self, _delay: Duration, _task: Runnable) {}

        fn wake(&self, _window: Option<fret_core::AppWindowId>) {}

        fn exec_capabilities(&self) -> crate::ExecCapabilities {
            crate::ExecCapabilities::default()
        }
    }

    #[derive(Default)]
    struct TestSpawnerState {
        drivers: Vec<SendDriver>,
        reservations: usize,
    }

    #[derive(Default)]
    struct TestSpawner {
        state: Arc<Mutex<TestSpawnerState>>,
    }

    unsafe impl FutureSpawner for TestSpawner {
        fn spawn_send(&self, driver: SendDriver) -> Result<(), FutureSpawnRejected<SendDriver>> {
            self.state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .drivers
                .push(driver);
            Ok(())
        }

        fn reserve_send(&self) -> Result<SendDriverPermit, FutureSpawnRejectReason> {
            self.state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .reservations += 1;
            let submitting = self.state.clone();
            let abandoning = self.state.clone();
            // SAFETY: this test executor accounts each reservation exactly once and retains every
            // submitted driver until the test Application is dropped.
            Ok(unsafe {
                SendDriverPermit::new(
                    move |driver| {
                        let mut state = submitting
                            .lock()
                            .unwrap_or_else(|poisoned| poisoned.into_inner());
                        state.reservations -= 1;
                        state.drivers.push(driver);
                    },
                    move || {
                        abandoning
                            .lock()
                            .unwrap_or_else(|poisoned| poisoned.into_inner())
                            .reservations -= 1;
                    },
                )
            })
        }

        fn begin_close(&self) -> Result<FutureDrain, FutureDrainClaimed> {
            Ok(Box::pin(std::future::ready(Ok(()))))
        }
    }

    #[derive(Default)]
    struct RejectSecondReservationSpawner {
        reserve_calls: AtomicUsize,
        abandoned: Arc<AtomicUsize>,
    }

    unsafe impl FutureSpawner for RejectSecondReservationSpawner {
        fn spawn_send(&self, driver: SendDriver) -> Result<(), FutureSpawnRejected<SendDriver>> {
            Err(FutureSpawnRejected::new(
                FutureSpawnRejectReason::Unavailable,
                driver,
            ))
        }

        fn reserve_send(&self) -> Result<SendDriverPermit, FutureSpawnRejectReason> {
            if self.reserve_calls.fetch_add(1, Ordering::SeqCst) != 0 {
                return Err(FutureSpawnRejectReason::Unavailable);
            }
            let abandoned = self.abandoned.clone();
            // SAFETY: complete admission fails before submission; dropping the sole reserved
            // permit records its exact release.
            Ok(unsafe {
                SendDriverPermit::new(
                    |_driver| panic!("a rejected initial batch must not submit a driver"),
                    move || {
                        abandoned.fetch_add(1, Ordering::SeqCst);
                    },
                )
            })
        }

        fn begin_close(&self) -> Result<FutureDrain, FutureDrainClaimed> {
            Ok(Box::pin(std::future::ready(Ok(()))))
        }
    }

    struct PreparedInitialSourceCandidate {
        publication: WindowPublicationId,
        window: ScopeId,
        candidate: PreparedInitialWindowPublication,
        reifier: InitialWindowRootReifier<u64>,
        retention: WindowUiRetention,
    }

    fn restore_candidate_roots(
        roots: Vec<Entity<()>>,
        reifiers: Vec<InitialWindowRootReifier<u64>>,
    ) -> Vec<Entity<u64>> {
        assert_eq!(roots.len(), reifiers.len());
        roots
            .into_iter()
            .zip(reifiers)
            .map(|(root, reifier)| {
                reifier
                    .restore(root)
                    .unwrap_or_else(|_| panic!("the exact initial source root reifier must match"))
            })
            .collect()
    }

    fn window(app: &mut Application, raw: u64) -> ScopeId {
        let scope = app
            .create_window_scope(
                ScopeKey::from_u128(u128::from(raw)),
                format!("initial-source-window-{raw}"),
                None,
            )
            .expect("the test Window scope must be created");
        app.bind_platform_window(
            fret_core::AppWindowId::from(slotmap::KeyData::from_ffi(raw)),
            scope,
        )
        .expect("the test platform Window must bind");
        scope
    }

    fn pending_source(
        attempt: &super::super::super::ViewRenderAttempt,
        key: &'static str,
        descriptor_byte: u8,
        activate: impl FnOnce(
            crate::subscription::source::WindowSubscriptionActivation,
        ) -> Result<
            crate::subscription::source::SourceActivationReceipt,
            SourceActivationError,
        > + 'static,
    ) -> super::super::PendingWindowSubscription {
        attempt.window_subscription(
            WindowSubscriptionKey::new(key),
            SourceDescriptor::new(
                INITIAL_SOURCE_KIND,
                1,
                SourceDriverKind::Send,
                Arc::<[u8]>::from([descriptor_byte]),
            ),
            activate,
            |_value: &mut u64, _payload, _cx| Ok(()),
        )
    }

    fn prepare_candidate<F>(
        app: &mut Application,
        authority: &WindowUiAuthority,
        window: ScopeId,
        value: u64,
        declare: F,
    ) -> PreparedInitialSourceCandidate
    where
        F: FnOnce(
            &super::super::super::ViewRenderAttempt,
        ) -> Vec<super::super::PendingWindowSubscription>,
    {
        let (root, _) = app
            .new_lifecycle_root_entity(value)
            .expect("the initial root must allocate");
        let draft = app
            .begin_window_publication(authority, window)
            .expect("the initial publication draft must begin");
        let publication = draft.id();
        let (root_placement, attempt) = app
            .begin_initial_window_root_render(&draft, &root)
            .expect("the initial root render must begin");
        let sources = declare(&attempt);
        let prepared = app
            .prepare_window_publication_with_subscriptions(
                authority,
                draft,
                vec![attempt.seal()],
                sources,
            )
            .expect("the initial publication with sources must prepare");
        let (prepared, retention) = prepared
            .register_external_ui_retention()
            .expect("the synthetic sibling must register retention");
        // SAFETY: the synthetic sibling consists only of the exact retention receipt returned
        // above, which remains owned by this test candidate until cleanup.
        let (candidate, reifier) = unsafe {
            prepared
                .into_retained_initial_window_batch_candidate(root, root_placement)
                .unwrap_or_else(|rejected| {
                    panic!(
                        "the retained source-bearing initial candidate must enter its batch: {}",
                        rejected.reason()
                    )
                })
        };
        PreparedInitialSourceCandidate {
            publication,
            window,
            candidate,
            reifier,
            retention,
        }
    }

    fn abort_candidates(candidates: Vec<PreparedInitialSourceCandidate>) -> Vec<Entity<u64>> {
        let mut members = Vec::with_capacity(candidates.len());
        let mut reifiers = Vec::with_capacity(candidates.len());
        for mut candidate in candidates {
            let request = candidate
                .candidate
                .take_unpublished_ui_cleanup_request()
                .expect("the unpublished sibling cleanup request must issue");
            let proof = match
                // SAFETY: the synthetic sibling retained no code-bearing field beyond this exact
                // receipt, so consuming it completes all sibling cleanup.
                unsafe {
                    candidate
                        .retention
                        .release_after_unpublished_cleanup(request)
                }
            {
                UnpublishedWindowUiCleanupFinish::Cleaned(proof) => proof,
                UnpublishedWindowUiCleanupFinish::RestartRequired => {
                    panic!("the synthetic unpublished sibling must release cleanly")
                }
            };
            candidate
                .candidate
                .accept_unpublished_ui_cleanup(proof)
                .expect("the exact cleanup proof must match the candidate");
            reifiers.push(candidate.reifier);
            members.push(candidate.candidate);
        }
        let first = members.remove(0);
        let roots = PreparedInitialWindowPublicationBatch::new(first, members)
            .unwrap_or_else(|rejected| {
                panic!("the cleanup batch must validate: {}", rejected.reason())
            })
            .abort()
            .expect("the unpublished runtime candidates must abort cleanly");
        restore_candidate_roots(roots, reifiers)
    }

    fn commit_candidates(
        app: &Application,
        authority: &WindowUiAuthority,
        candidates: Vec<PreparedInitialSourceCandidate>,
    ) -> (
        Vec<Entity<u64>>,
        Vec<WindowUiRetention>,
        InitialWindowSourceActivationHandoff,
    ) {
        let mut members = Vec::with_capacity(candidates.len());
        let mut reifiers = Vec::with_capacity(candidates.len());
        let mut retentions = Vec::with_capacity(candidates.len());
        for candidate in candidates {
            members.push(candidate.candidate);
            reifiers.push(candidate.reifier);
            retentions.push(candidate.retention);
        }
        let first = members.remove(0);
        let batch =
            PreparedInitialWindowPublicationBatch::new(first, members).unwrap_or_else(|rejected| {
                panic!("the commit batch must validate: {}", rejected.reason())
            });
        let accepted = match batch
            .reserve_head_commit(app, authority)
            .unwrap_or_else(|rejected| panic!("the head batch must reserve: {}", rejected.reason()))
            .publish_and_accept()
        {
            InitialWindowPublicationBatchCommitOutcome::Accepted(accepted) => accepted,
            InitialWindowPublicationBatchCommitOutcome::Rejected(rejected) => {
                panic!(
                    "the admitted head batch must not reject: {}",
                    rejected.reason()
                )
            }
            InitialWindowPublicationBatchCommitOutcome::RecoveryRequired(_) => {
                panic!("the admitted head batch must not require recovery")
            }
        };
        let (accepted, source_handoff) = accepted.into_lifecycle_parts();
        let roots = accepted
            .into_iter()
            .map(|member| member.into_parts().2)
            .collect();
        (
            restore_candidate_roots(roots, reifiers),
            retentions,
            source_handoff,
        )
    }

    fn initial_source_activator_accounting(
        app: &Application,
        publication: WindowPublicationId,
    ) -> (crate::census::CarrierId, CodeOrigin) {
        let sources = app
            .runtime()
            .window_publications
            .borrow()
            .subscription_sources_to_activate(publication)
            .expect("the prepared publication retains its source order");
        let source = *sources
            .first()
            .expect("the test publication retains one source");
        let registry = app.runtime().window_subscriptions.borrow();
        let record = registry
            .get(source)
            .expect("the prepared source remains registered");
        let WindowSubscriptionSourceState::Prepared { activation, .. } = &record.state else {
            panic!("the admitted source must remain prepared before activation");
        };
        (activation.carrier_id_for_test(), record.origin)
    }

    #[test]
    fn initial_startup_second_permit_failure_aborts_every_prepared_source() {
        let spawner = Arc::new(RejectSecondReservationSpawner::default());
        let mut app =
            Application::new_with_execution_ports(Arc::new(TestDispatcher), spawner.clone());
        let authority = app
            .acquire_window_ui_authority()
            .expect("the UI authority must be acquired");
        let window = window(&mut app, 0x5354_0101);
        let activations = Rc::new(Cell::new(0));
        let candidate = prepare_candidate(&mut app, &authority, window, 1, |attempt| {
            ["a", "b"]
                .into_iter()
                .enumerate()
                .map(|(index, key)| {
                    let activations = activations.clone();
                    pending_source(attempt, key, index as u8, move |_activation| {
                        activations.set(activations.get() + 1);
                        panic!("a rejected initial source batch must never activate")
                    })
                })
                .collect()
        });
        let publication = candidate.publication;

        assert!(
            app.admit_initial_window_subscriptions(&[(publication, window)])
                .is_err()
        );
        assert_eq!(
            spawner
                .reserve_calls
                .load(std::sync::atomic::Ordering::SeqCst),
            2
        );
        assert_eq!(
            spawner.abandoned.load(std::sync::atomic::Ordering::SeqCst),
            1
        );
        assert_eq!(activations.get(), 0);
        assert_eq!(app.window_publication_head(window).unwrap(), None);
        assert_eq!(
            app.runtime().window_subscriptions.borrow().source_count(),
            0
        );
        drop(abort_candidates(vec![candidate]));
        assert_eq!(app.restart_reason(), None);
    }

    #[test]
    fn initial_startup_activation_follows_batch_then_source_order() {
        let spawner = Arc::new(TestSpawner::default());
        let mut app = Application::new_with_execution_ports(Arc::new(TestDispatcher), spawner);
        let authority = app
            .acquire_window_ui_authority()
            .expect("the UI authority must be acquired");
        let first_window = window(&mut app, 0x5354_0201);
        let second_window = window(&mut app, 0x5354_0202);
        let order = Rc::new(RefCell::new(Vec::new()));
        let first = prepare_candidate(&mut app, &authority, first_window, 1, |attempt| {
            ["b", "a"]
                .into_iter()
                .enumerate()
                .map(|(index, key)| {
                    let order = order.clone();
                    pending_source(attempt, key, index as u8, move |activation| {
                        order.borrow_mut().push(key);
                        Ok(activation
                            .into_send()?
                            .submit_unregister(|| async { Ok(()) })?
                            .finish())
                    })
                })
                .collect()
        });
        let second = prepare_candidate(&mut app, &authority, second_window, 2, |attempt| {
            let order = order.clone();
            vec![pending_source(attempt, "c", 3, move |activation| {
                order.borrow_mut().push("c");
                Ok(activation
                    .into_send()?
                    .submit_unregister(|| async { Ok(()) })?
                    .finish())
            })]
        });
        let coordinates = [
            (first.publication, first.window),
            (second.publication, second.window),
        ];
        assert!(order.borrow().is_empty());
        let (roots, retentions, source_handoff) =
            commit_candidates(&app, &authority, vec![first, second]);
        let exact = coordinates
            .iter()
            .map(|(publication, window)| {
                (
                    *publication,
                    *window,
                    app.runtime()
                        .window_publications
                        .borrow()
                        .platform_window_for_scope(*window)
                        .expect("the committed Window retains its platform binding"),
                )
            })
            .collect::<Vec<_>>();
        source_handoff
            .activate_after_lifecycle_install(&mut app, &exact)
            .expect("the admitted initial sources must activate");

        assert_eq!(order.borrow().as_slice(), ["a", "b", "c"]);
        assert_eq!(
            app.window_publication_head(first_window).unwrap(),
            Some(coordinates[0].0)
        );
        assert_eq!(
            app.window_publication_head(second_window).unwrap(),
            Some(coordinates[1].0)
        );
        for retention in retentions {
            assert_eq!(
                // SAFETY: every synthetic sibling retained only this receipt.
                unsafe { retention.release_after_cleanup() },
                crate::window_publication::WindowUiRetentionFinish::Released
            );
        }
        std::mem::forget(roots);
    }

    #[test]
    fn initial_startup_membership_reuses_precommit_coordinate_storage() {
        let spawner = Arc::new(TestSpawner::default());
        let mut app = Application::new_with_execution_ports(Arc::new(TestDispatcher), spawner);
        let authority = app
            .acquire_window_ui_authority()
            .expect("the UI authority must be acquired");
        let window = window(&mut app, 0x5354_0251);
        let candidate = prepare_candidate(&mut app, &authority, window, 25, |_| Vec::new());
        let publication = candidate.publication;
        let prepared = app
            .admit_initial_window_subscriptions(&[(publication, window)])
            .expect("the complete initial source batch must be admitted");
        let membership = prepared.issue_lifecycle_membership();

        assert!(Rc::ptr_eq(&prepared.publications, &membership.publications));

        drop(membership);
        prepared.abort();
        drop(abort_candidates(vec![candidate]));
    }

    struct PanickingTailCapture(Rc<Cell<usize>>);

    impl Drop for PanickingTailCapture {
        fn drop(&mut self) {
            self.0.set(self.0.get() + 1);
            panic!("unstarted initial source cleanup panicked");
        }
    }

    #[test]
    fn initial_startup_activation_fault_wins_over_tail_cleanup_fault() {
        let spawner = Arc::new(TestSpawner::default());
        let mut app = Application::new_with_execution_ports(Arc::new(TestDispatcher), spawner);
        let authority = app
            .acquire_window_ui_authority()
            .expect("the UI authority must be acquired");
        let window = window(&mut app, 0x5354_0301);
        let order = Rc::new(RefCell::new(Vec::new()));
        let tail_drops = Rc::new(Cell::new(0));
        let candidate = prepare_candidate(&mut app, &authority, window, 3, |attempt| {
            let first_order = order.clone();
            let first = pending_source(attempt, "a", 1, move |activation| {
                first_order.borrow_mut().push("a");
                Ok(activation
                    .into_send()?
                    .submit_unregister(|| async { Ok(()) })?
                    .finish())
            });
            let failing_order = order.clone();
            let failing = pending_source(attempt, "b", 2, move |_activation| {
                failing_order.borrow_mut().push("b");
                panic!("initial source activation panic")
            });
            let tail_order = order.clone();
            let tail_capture = PanickingTailCapture(tail_drops.clone());
            let tail = pending_source(attempt, "c", 3, move |_activation| {
                let _ = &tail_capture;
                tail_order.borrow_mut().push("c");
                Err(SourceActivationError::new("the tail must not run"))
            });
            vec![first, failing, tail]
        });
        let publication = candidate.publication;
        let (roots, retentions, source_handoff) =
            commit_candidates(&app, &authority, vec![candidate]);
        let exact = [(
            publication,
            window,
            app.runtime()
                .window_publications
                .borrow()
                .platform_window_for_scope(window)
                .expect("the committed Window retains its platform binding"),
        )];

        let Err(failure) = source_handoff.activate_after_lifecycle_install(&mut app, &exact) else {
            panic!("the failing initial source must return exact recovery")
        };
        let (_, error) = failure.into_parts();
        assert!(matches!(
            error,
            WindowPublicationError::SubscriptionSourceAccounting { publication: failed }
                if failed == publication
        ));
        assert_eq!(order.borrow().as_slice(), ["a", "b"]);
        assert_eq!(tail_drops.get(), 1);
        assert_eq!(
            app.window_publication_head(window).unwrap(),
            Some(publication)
        );
        assert_eq!(
            app.restart_reason(),
            Some(crate::restart::RuntimeRestartReason::UiPlacementWorkFailed)
        );
        for retention in retentions {
            let _ =
                // SAFETY: every synthetic sibling retained only this receipt.
                unsafe { retention.release_after_cleanup() };
        }
        std::mem::forget(roots);
    }

    #[test]
    fn initial_startup_activator_fault_wins_over_carrier_accounting_fault() {
        let spawner = Arc::new(TestSpawner::default());
        let mut app = Application::new_with_execution_ports(Arc::new(TestDispatcher), spawner);
        let authority = app
            .acquire_window_ui_authority()
            .expect("the UI authority must be acquired");
        let window = window(&mut app, 0x5354_0351);
        let carrier_slot = Rc::new(Cell::new(None));
        let runtime = Rc::downgrade(app.runtime());
        let candidate = prepare_candidate(&mut app, &authority, window, 35, |attempt| {
            let carrier_slot = Rc::clone(&carrier_slot);
            let runtime = Weak::clone(&runtime);
            vec![pending_source(attempt, "a", 1, move |_activation| {
                runtime
                    .upgrade()
                    .expect("the runtime remains live during source activation")
                    .unregister_carrier(
                        carrier_slot
                            .get()
                            .expect("the prepared activator carrier must be captured"),
                    )
                    .expect("the test fault removes the active carrier exactly once");
                panic!("initial source activation panic")
            })]
        });
        let publication = candidate.publication;
        let (carrier, origin) = initial_source_activator_accounting(&app, publication);
        carrier_slot.set(Some(carrier));
        assert_eq!(app.census().count(origin, CodeCarrierKind::CodeRegistry), 1);
        let (roots, retentions, source_handoff) =
            commit_candidates(&app, &authority, vec![candidate]);
        let exact = [(
            publication,
            window,
            app.runtime()
                .window_publications
                .borrow()
                .platform_window_for_scope(window)
                .expect("the committed Window retains its platform binding"),
        )];

        let Err(failure) = source_handoff.activate_after_lifecycle_install(&mut app, &exact) else {
            panic!("the panicking initial source must return exact recovery")
        };
        let (_, error) = failure.into_parts();
        assert!(matches!(
            error,
            WindowPublicationError::SubscriptionSourceAccounting { publication: failed }
                if failed == publication
        ));
        assert_eq!(
            app.restart_reason(),
            Some(crate::restart::RuntimeRestartReason::UiPlacementWorkFailed)
        );
        assert_eq!(
            app.census().count(origin, CodeCarrierKind::ActiveExecution),
            0
        );
        for retention in retentions {
            let _ =
                // SAFETY: every synthetic sibling retained only this receipt.
                unsafe { retention.release_after_cleanup() };
        }
        std::mem::forget(roots);
    }

    #[test]
    fn dropping_precommit_initial_source_batch_aborts_all_sources() {
        let mut app = Application::new_with_execution_ports(
            Arc::new(TestDispatcher),
            Arc::new(TestSpawner::default()),
        );
        let authority = app
            .acquire_window_ui_authority()
            .expect("the UI authority must be acquired");
        let window = window(&mut app, 0x5354_0401);
        let activations = Rc::new(Cell::new(0));
        let candidate = prepare_candidate(&mut app, &authority, window, 4, |attempt| {
            let activations = activations.clone();
            vec![pending_source(attempt, "a", 1, move |_activation| {
                activations.set(activations.get() + 1);
                panic!("a dropped prepared batch must never activate")
            })]
        });
        let publication = candidate.publication;
        let source_batch = app
            .admit_initial_window_subscriptions(&[(publication, window)])
            .expect("the complete initial source batch must be admitted");

        drop(source_batch);

        assert_eq!(activations.get(), 0);
        assert_eq!(app.window_publication_head(window).unwrap(), None);
        assert_eq!(
            app.runtime().window_subscriptions.borrow().source_count(),
            0
        );
        assert_eq!(
            app.restart_reason(),
            Some(crate::restart::RuntimeRestartReason::UiPlacementWorkFailed)
        );
        std::mem::forget(candidate);
    }
}
