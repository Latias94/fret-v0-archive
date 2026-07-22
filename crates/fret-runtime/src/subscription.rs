use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::marker::PhantomData;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;
use std::sync::{Arc, Mutex, Weak};
use std::task::Waker;

use fret_core::AppWindowId;
use fret_core::time::Instant;
use slotmap::SlotMap;

use crate::census::CarrierId;
use crate::driver_exit::ExitWakeOnce;
use crate::entity::{EntityError, EntityId};
use crate::execution::{DispatcherHandle, LocalDriver, SendDriver};
use crate::owner::{CodeOrigin, OwnerError, OwnerId, RuntimeId};
use crate::restart::RuntimeEntryError;
use crate::subscription_driver::{LocalSubscriptionDriver, SubscriptionDriver};
use crate::task::dispose_panic_payload;
use crate::task_group::QuiescenceDeadline;

mod entity_event;
pub mod source;

pub(crate) use entity_event::{
    EntitySubscriptionDispatchError, EntitySubscriptionRoute, EntitySubscriptionState,
};
pub(crate) use source::{
    ENTITY_SOURCE_CAPACITY, EntitySourceEventQueue, EntitySourceInbox, SourceDriverPermit,
};

#[cfg(test)]
#[path = "subscription/lifecycle_tests.rs"]
mod lifecycle_tests;

slotmap::new_key_type! {
    struct SubscriptionSlot;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SubscriptionId {
    runtime: RuntimeId,
    slot: SubscriptionSlot,
}

impl SubscriptionId {
    fn new(runtime: RuntimeId, slot: SubscriptionSlot) -> Self {
        Self { runtime, slot }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum SubscriptionStatus {
    Open,
    CancellationRequested,
    Unregistering,
    DrainingCallbacks,
    Quiescent,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum UnregisterPhase {
    Armed,
    Waiting,
    Running,
    Exiting,
    Exited,
    Failed,
}

struct SubscriptionState {
    gate_open: bool,
    unregister: UnregisterPhase,
    active_callbacks: usize,
    driver_waker: Option<Waker>,
    close_deadline: Option<QuiescenceDeadline>,
    quiescent_at: Option<Instant>,
    entity_inbox: Option<Weak<EntitySourceInbox>>,
}

pub(crate) struct SubscriptionControl {
    state: Mutex<SubscriptionState>,
    exit_wake: ExitWakeOnce,
}

impl SubscriptionControl {
    fn new() -> Self {
        Self {
            state: Mutex::new(SubscriptionState {
                gate_open: true,
                unregister: UnregisterPhase::Armed,
                active_callbacks: 0,
                driver_waker: None,
                close_deadline: None,
                quiescent_at: None,
                entity_inbox: None,
            }),
            exit_wake: ExitWakeOnce::new(),
        }
    }

    fn lock_state(&self) -> std::sync::MutexGuard<'_, SubscriptionState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn status(&self) -> SubscriptionStatus {
        let state = self.lock_state();
        match state.unregister {
            UnregisterPhase::Failed => SubscriptionStatus::Failed,
            UnregisterPhase::Exited if state.active_callbacks == 0 => SubscriptionStatus::Quiescent,
            UnregisterPhase::Exited => SubscriptionStatus::DrainingCallbacks,
            UnregisterPhase::Running | UnregisterPhase::Exiting => {
                SubscriptionStatus::Unregistering
            }
            UnregisterPhase::Armed | UnregisterPhase::Waiting if !state.gate_open => {
                SubscriptionStatus::CancellationRequested
            }
            UnregisterPhase::Armed | UnregisterPhase::Waiting => SubscriptionStatus::Open,
        }
    }

    pub(crate) fn request_cancel(&self) {
        let (waker, entity_inbox) = {
            let mut state = self.lock_state();
            state.gate_open = false;
            (state.driver_waker.take(), state.entity_inbox.clone())
        };
        if let Some(inbox) = entity_inbox.and_then(|inbox| inbox.upgrade()) {
            inbox.close();
        }
        let Some(waker) = waker else {
            return;
        };
        if let Err(panic) = catch_unwind(AssertUnwindSafe(|| waker.wake())) {
            discard_panic_payload(panic);
            self.fail();
        }
    }

    pub(crate) fn is_cancel_requested(&self) -> bool {
        !self.lock_state().gate_open
    }

    pub(crate) fn is_failed(&self) -> bool {
        self.lock_state().unregister == UnregisterPhase::Failed
    }

    fn bind_entity_inbox(&self, inbox: &Arc<EntitySourceInbox>) -> bool {
        let mut state = self.lock_state();
        if !state.gate_open || state.entity_inbox.is_some() {
            return false;
        }
        state.entity_inbox = Some(Arc::downgrade(inbox));
        true
    }

    fn abort_uninstalled(&self) {
        let (terminal, entity_inbox) = {
            let mut state = self.lock_state();
            let terminal =
                if state.unregister != UnregisterPhase::Armed || state.active_callbacks != 0 {
                    state.gate_open = false;
                    state.unregister = UnregisterPhase::Failed;
                    state.quiescent_at = None;
                    false
                } else {
                    state.gate_open = false;
                    state.unregister = UnregisterPhase::Exited;
                    state.quiescent_at.get_or_insert_with(Instant::now);
                    true
                };
            (terminal, state.entity_inbox.clone())
        };
        if let Some(inbox) = entity_inbox.and_then(|inbox| inbox.upgrade()) {
            inbox.close();
        }
        if terminal {
            self.exit_wake.notify_after_commit();
        }
    }

    pub(crate) fn register_driver_waker(&self, waker: &Waker) -> bool {
        let cloned = match catch_unwind(AssertUnwindSafe(|| waker.clone())) {
            Ok(cloned) => cloned,
            Err(panic) => {
                discard_panic_payload(panic);
                self.fail();
                return false;
            }
        };
        let mut cloned = Some(cloned);
        let (accepted, previous) = {
            let mut state = self.lock_state();
            if !state.gate_open
                || matches!(
                    state.unregister,
                    UnregisterPhase::Running
                        | UnregisterPhase::Exiting
                        | UnregisterPhase::Exited
                        | UnregisterPhase::Failed
                )
            {
                (false, None)
            } else if state
                .driver_waker
                .as_ref()
                .is_some_and(|registered| registered.will_wake(waker))
            {
                state.unregister = UnregisterPhase::Waiting;
                (true, None)
            } else {
                state.unregister = UnregisterPhase::Waiting;
                (
                    true,
                    state.driver_waker.replace(
                        cloned
                            .take()
                            .expect("a cloned waker enters at most one driver slot"),
                    ),
                )
            }
        };
        if let Err(panic) = catch_unwind(AssertUnwindSafe(|| drop(cloned.or(previous)))) {
            discard_panic_payload(panic);
            self.fail();
            return false;
        }
        accepted
    }

    pub(crate) fn begin_unregister(&self) -> bool {
        let mut state = self.lock_state();
        if state.gate_open {
            return false;
        }
        match state.unregister {
            UnregisterPhase::Armed | UnregisterPhase::Waiting => {
                state.unregister = UnregisterPhase::Running;
                true
            }
            UnregisterPhase::Running => true,
            UnregisterPhase::Exiting | UnregisterPhase::Exited | UnregisterPhase::Failed => false,
        }
    }

    pub(crate) fn begin_driver_exit(&self) -> bool {
        let mut state = self.lock_state();
        if state.unregister != UnregisterPhase::Running {
            return false;
        }
        state.unregister = UnregisterPhase::Exiting;
        true
    }

    pub(crate) fn acknowledge_driver_exit(&self) {
        let terminal = {
            let mut state = self.lock_state();
            if state.unregister != UnregisterPhase::Exiting {
                state.unregister = UnregisterPhase::Failed;
                state.gate_open = false;
                state.quiescent_at = None;
                true
            } else {
                state.unregister = UnregisterPhase::Exited;
                if state.active_callbacks == 0 {
                    state.quiescent_at.get_or_insert_with(Instant::now);
                    true
                } else {
                    false
                }
            }
        };
        if terminal {
            self.exit_wake.notify_after_commit();
        }
    }

    pub(crate) fn fail(&self) {
        let (waker, entity_inbox) = {
            let mut state = self.lock_state();
            state.gate_open = false;
            state.unregister = UnregisterPhase::Failed;
            state.quiescent_at = None;
            (state.driver_waker.take(), state.entity_inbox.clone())
        };
        if let Some(inbox) = entity_inbox.and_then(|inbox| inbox.upgrade()) {
            inbox.close();
        }
        if let Err(panic) = catch_unwind(AssertUnwindSafe(|| drop(waker))) {
            discard_panic_payload(panic);
        }
        self.exit_wake.notify_after_commit();
    }

    pub(crate) fn bind_exit_wake(
        &self,
        dispatcher: DispatcherHandle,
        window: Option<AppWindowId>,
    ) -> bool {
        self.exit_wake.bind(dispatcher, window)
    }

    fn enter(self: &Arc<Self>) -> Option<SubscriptionCallbackLease> {
        let mut state = self.lock_state();
        if !state.gate_open || state.unregister == UnregisterPhase::Failed {
            return None;
        }
        let Some(active_callbacks) = state.active_callbacks.checked_add(1) else {
            state.gate_open = false;
            state.unregister = UnregisterPhase::Failed;
            state.quiescent_at = None;
            drop(state);
            self.exit_wake.notify_after_commit();
            return None;
        };
        state.active_callbacks = active_callbacks;
        drop(state);
        Some(SubscriptionCallbackLease {
            control: self.clone(),
        })
    }

    fn leave(&self) {
        let terminal = {
            let mut state = self.lock_state();
            let Some(active_callbacks) = state.active_callbacks.checked_sub(1) else {
                state.gate_open = false;
                state.unregister = UnregisterPhase::Failed;
                state.quiescent_at = None;
                drop(state);
                self.exit_wake.notify_after_commit();
                return;
            };
            state.active_callbacks = active_callbacks;
            if state.unregister == UnregisterPhase::Exited && state.active_callbacks == 0 {
                state.quiescent_at.get_or_insert_with(Instant::now);
                true
            } else {
                false
            }
        };
        if terminal {
            self.exit_wake.notify_after_commit();
        }
    }

    fn is_quiescent(&self) -> bool {
        self.status() == SubscriptionStatus::Quiescent
    }

    fn begin_close(&self, deadline: QuiescenceDeadline) {
        {
            let mut state = self.lock_state();
            state.close_deadline = Some(
                state
                    .close_deadline
                    .map_or(deadline, |current| current.earliest(deadline)),
            );
        }
        self.request_cancel();
    }

    fn quiescent_after_close_deadline(&self) -> bool {
        let state = self.lock_state();
        matches!(
            (state.close_deadline, state.quiescent_at),
            (Some(deadline), Some(quiescent_at)) if deadline.reached_at(quiescent_at)
        )
    }
}

fn discard_panic_payload(panic: Box<dyn std::any::Any + Send + 'static>) {
    if std::thread::panicking() {
        std::mem::forget(panic);
    } else {
        let _ = dispose_panic_payload(panic);
    }
}

#[must_use = "dropping a Subscription requests cancellation; there is no detach operation"]
pub struct Subscription {
    id: SubscriptionId,
    origin: CodeOrigin,
    control: Arc<SubscriptionControl>,
}

impl Subscription {
    pub fn id(&self) -> SubscriptionId {
        self.id
    }

    pub fn origin(&self) -> CodeOrigin {
        self.origin
    }

    pub fn status(&self) -> SubscriptionStatus {
        self.control.status()
    }

    pub fn is_cancel_requested(&self) -> bool {
        self.status() != SubscriptionStatus::Open
    }

    pub fn cancel(&self) {
        self.control.request_cancel();
    }

    pub(crate) fn ingress(&self) -> SubscriptionIngress {
        SubscriptionIngress {
            id: self.id,
            origin: self.origin,
            control: self.control.clone(),
        }
    }

    pub(crate) fn fail_for_runtime(&self) {
        self.control.fail();
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        self.cancel();
    }
}

impl std::fmt::Debug for Subscription {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Subscription")
            .field("id", &self.id)
            .field("status", &self.status())
            .finish_non_exhaustive()
    }
}

/// Stable ingress identity passed to an external source.
///
/// It cannot acquire or release callback leases directly. Production callback execution enters
/// only through a runtime-owned managed ingress, which validates origin and brackets the complete
/// callback.
#[derive(Clone)]
pub(crate) struct SubscriptionIngress {
    id: SubscriptionId,
    origin: CodeOrigin,
    control: Arc<SubscriptionControl>,
}

impl SubscriptionIngress {
    pub(crate) fn id(&self) -> SubscriptionId {
        self.id
    }

    pub(crate) fn is_cancel_requested(&self) -> bool {
        self.control.is_cancel_requested()
    }

    pub(crate) fn request_cancel(&self) {
        self.control.request_cancel();
    }

    pub(crate) fn enter(&self) -> Option<SubscriptionCallbackLease> {
        self.control.enter()
    }

    pub(crate) fn fail(&self) {
        self.control.fail();
    }
}

impl std::fmt::Debug for SubscriptionIngress {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SubscriptionIngress")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

/// Main-thread setup capability for one external registration.
///
/// After installing the external source with [`Self::ingress`], consume this ticket into a stable,
/// type-erased driver. Dropping an armed ticket fails closed because the runtime cannot prove that
/// no external source was installed.
#[must_use = "install the external source and convert this ticket into a Subscription driver"]
pub(crate) struct SubscriptionTicket {
    id: SubscriptionId,
    origin: CodeOrigin,
    control: Arc<SubscriptionControl>,
    armed: bool,
    _not_send: PhantomData<Rc<()>>,
}

impl SubscriptionTicket {
    pub(crate) fn ingress(&self) -> SubscriptionIngress {
        SubscriptionIngress {
            id: self.id,
            origin: self.origin,
            control: self.control.clone(),
        }
    }

    pub(crate) fn abort_uninstalled(mut self) {
        self.armed = false;
        self.control.abort_uninstalled();
    }

    pub(crate) fn into_local_driver<F, Fut>(
        mut self,
        unregister: F,
        dispatcher: DispatcherHandle,
        window: Option<AppWindowId>,
    ) -> LocalDriver
    where
        F: FnOnce() -> Fut + 'static,
        Fut: Future<Output = Result<(), SubscriptionUnregisterError>> + 'static,
    {
        self.armed = false;
        LocalSubscriptionDriver::new(
            self.control.clone(),
            Box::new(move || Box::pin(unregister())),
        )
        .into_runtime_driver(dispatcher, window)
    }

    pub(crate) fn into_send_driver<F, Fut>(
        mut self,
        unregister: F,
        dispatcher: DispatcherHandle,
        window: Option<AppWindowId>,
    ) -> SendDriver
    where
        F: FnOnce() -> Fut + Send + 'static,
        Fut: Future<Output = Result<(), SubscriptionUnregisterError>> + Send + 'static,
    {
        self.armed = false;
        SubscriptionDriver::new(
            self.control.clone(),
            Box::new(move || Box::pin(unregister())),
        )
        .into_runtime_driver(dispatcher, window)
    }
}

impl Drop for SubscriptionTicket {
    fn drop(&mut self) {
        if self.armed {
            self.control.fail();
            self.armed = false;
        }
    }
}

pub(crate) struct SubscriptionCallbackLease {
    control: Arc<SubscriptionControl>,
}

impl Drop for SubscriptionCallbackLease {
    fn drop(&mut self) {
        self.control.leave();
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("external subscription unregister failed: {message}")]
pub struct SubscriptionUnregisterError {
    message: Arc<str>,
}

impl SubscriptionUnregisterError {
    pub fn new(message: impl Into<Arc<str>>) -> Self {
        Self {
            message: message.into(),
        }
    }

    pub fn message(&self) -> &str {
        &self.message
    }
}

pub(crate) struct SubscriptionRecord {
    pub(crate) id: SubscriptionId,
    pub(crate) origin: CodeOrigin,
    pub(crate) carrier: CarrierId,
    pub(crate) label: &'static str,
    pub(crate) reachability: SubscriptionReachability,
    pub(crate) entity: Option<EntitySubscriptionState>,
    control: Arc<SubscriptionControl>,
}

pub(crate) struct EntitySubscriptionEventHead {
    pub(crate) origin: CodeOrigin,
    pub(crate) target: EntityId,
    pub(crate) inbox: Arc<EntitySourceInbox>,
}

pub(crate) struct TakenEntitySubscriptionRoute {
    pub(crate) origin: CodeOrigin,
    pub(crate) ingress: SubscriptionIngress,
    pub(crate) capability: ManagedSubscriptionCapability,
    pub(crate) route: EntitySubscriptionRoute,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SubscriptionReachability {
    #[cfg(test)]
    Direct,
    Managed {
        capability: ManagedSubscriptionCapability,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ManagedSubscriptionCapability {
    subscription: SubscriptionId,
}

pub(crate) struct ValidatedSubscriptionIngress {
    pub(crate) origin: CodeOrigin,
    pub(crate) reachability: SubscriptionReachability,
}

impl SubscriptionRecord {
    pub(crate) fn cancel(&self) {
        self.control.request_cancel();
    }

    pub(crate) fn fail(&self) {
        self.control.fail();
    }

    pub(crate) fn is_quiescent(&self) -> bool {
        self.control.is_quiescent()
    }

    pub(crate) fn is_reapable(&self) -> bool {
        self.is_quiescent()
            && self
                .entity
                .as_ref()
                .is_none_or(|entity| entity.route.is_some())
    }

    pub(crate) fn is_failed(&self) -> bool {
        self.control.is_failed()
    }

    pub(crate) fn quiescent_after_close_deadline(&self) -> bool {
        self.control.quiescent_after_close_deadline()
    }
}

pub(crate) struct SubscriptionRegistry {
    runtime: RuntimeId,
    subscriptions: SlotMap<SubscriptionSlot, SubscriptionRecord>,
    by_owner: HashMap<OwnerId, HashSet<SubscriptionSlot>>,
}

impl SubscriptionRegistry {
    pub(crate) fn new(runtime: RuntimeId) -> Self {
        Self {
            runtime,
            subscriptions: SlotMap::with_key(),
            by_owner: HashMap::new(),
        }
    }

    #[cfg(test)]
    pub(crate) fn register(
        &mut self,
        origin: CodeOrigin,
        carrier: CarrierId,
        label: &'static str,
    ) -> (Subscription, SubscriptionTicket) {
        self.register_with_reachability(origin, carrier, label, |_| {
            SubscriptionReachability::Direct
        })
    }

    pub(crate) fn register_managed(
        &mut self,
        origin: CodeOrigin,
        carrier: CarrierId,
        label: &'static str,
    ) -> (
        Subscription,
        SubscriptionTicket,
        ManagedSubscriptionCapability,
    ) {
        let (subscription, ticket) =
            self.register_with_reachability(origin, carrier, label, |subscription| {
                SubscriptionReachability::Managed {
                    capability: ManagedSubscriptionCapability { subscription },
                }
            });
        let capability = ManagedSubscriptionCapability {
            subscription: subscription.id(),
        };
        (subscription, ticket, capability)
    }

    pub(crate) fn register_managed_entity_source(
        &mut self,
        origin: CodeOrigin,
        carrier: CarrierId,
        label: &'static str,
        target: EntityId,
        create_inbox: impl FnOnce(SubscriptionId) -> Arc<EntitySourceInbox>,
        route: EntitySubscriptionRoute,
    ) -> (Subscription, SubscriptionTicket, Arc<EntitySourceInbox>) {
        debug_assert_eq!(route.target(), target);
        let (subscription, ticket) =
            self.register_with_state(origin, carrier, label, move |subscription| {
                let capability = ManagedSubscriptionCapability { subscription };
                let inbox = create_inbox(subscription);
                (
                    SubscriptionReachability::Managed { capability },
                    Some(EntitySubscriptionState {
                        target,
                        inbox,
                        route: Some(route),
                    }),
                )
            });
        let inbox = self
            .entity_event_head(subscription.id())
            .expect("an Entity source is present in its newly published record")
            .inbox;
        (subscription, ticket, inbox)
    }

    fn register_with_state(
        &mut self,
        origin: CodeOrigin,
        carrier: CarrierId,
        label: &'static str,
        state: impl FnOnce(
            SubscriptionId,
        ) -> (SubscriptionReachability, Option<EntitySubscriptionState>),
    ) -> (Subscription, SubscriptionTicket) {
        let control = Arc::new(SubscriptionControl::new());
        let slot = self.subscriptions.insert_with_key(|slot| {
            let id = SubscriptionId::new(self.runtime, slot);
            let (reachability, entity) = state(id);
            if let Some(entity) = entity.as_ref() {
                assert!(
                    control.bind_entity_inbox(&entity.inbox),
                    "a new Subscription control accepts its Entity inbox exactly once"
                );
            }
            SubscriptionRecord {
                id,
                origin,
                carrier,
                label,
                reachability,
                entity,
                control: control.clone(),
            }
        });
        self.by_owner
            .entry(origin.owner())
            .or_default()
            .insert(slot);
        let id = SubscriptionId::new(self.runtime, slot);
        (
            Subscription {
                id,
                origin,
                control: control.clone(),
            },
            SubscriptionTicket {
                id,
                origin,
                control,
                armed: true,
                _not_send: PhantomData,
            },
        )
    }

    fn register_with_reachability(
        &mut self,
        origin: CodeOrigin,
        carrier: CarrierId,
        label: &'static str,
        reachability: impl FnOnce(SubscriptionId) -> SubscriptionReachability,
    ) -> (Subscription, SubscriptionTicket) {
        self.register_with_state(origin, carrier, label, |subscription| {
            (reachability(subscription), None)
        })
    }

    pub(crate) fn validate_ingress(
        &self,
        ingress: &SubscriptionIngress,
    ) -> Result<ValidatedSubscriptionIngress, SubscriptionError> {
        if ingress.id.runtime != self.runtime {
            return Err(SubscriptionError::WrongApplication);
        }
        let record = self
            .subscriptions
            .get(ingress.id.slot)
            .ok_or(SubscriptionError::Stale {
                subscription: ingress.id,
            })?;
        if record.id != ingress.id || record.origin != ingress.origin {
            return Err(SubscriptionError::Stale {
                subscription: ingress.id,
            });
        }
        Ok(ValidatedSubscriptionIngress {
            origin: record.origin,
            reachability: record.reachability,
        })
    }

    pub(crate) fn entity_event_head(
        &self,
        subscription: SubscriptionId,
    ) -> Option<EntitySubscriptionEventHead> {
        let record = self.get(subscription)?;
        let entity = record.entity.as_ref()?;
        Some(EntitySubscriptionEventHead {
            origin: record.origin,
            target: entity.target(),
            inbox: entity.inbox.clone(),
        })
    }

    pub(crate) fn take_entity_route(
        &mut self,
        subscription: SubscriptionId,
    ) -> Option<TakenEntitySubscriptionRoute> {
        let record = self
            .subscriptions
            .get_mut(subscription.slot)
            .filter(|record| record.id == subscription)?;
        let capability = match record.reachability {
            SubscriptionReachability::Managed { capability } => capability,
            #[cfg(test)]
            SubscriptionReachability::Direct => return None,
        };
        let ingress = SubscriptionIngress {
            id: record.id,
            origin: record.origin,
            control: record.control.clone(),
        };
        let entity = record.entity.as_mut()?;
        Some(TakenEntitySubscriptionRoute {
            origin: record.origin,
            ingress,
            capability,
            route: entity.route.take()?,
        })
    }

    pub(crate) fn restore_entity_route(
        &mut self,
        subscription: SubscriptionId,
        route: EntitySubscriptionRoute,
    ) -> Result<(), EntitySubscriptionRoute> {
        let Some(record) = self
            .subscriptions
            .get_mut(subscription.slot)
            .filter(|record| record.id == subscription)
        else {
            return Err(route);
        };
        let Some(entity) = record.entity.as_mut() else {
            return Err(route);
        };
        if entity.route.is_some() {
            return Err(route);
        }
        entity.route = Some(route);
        Ok(())
    }

    pub(crate) fn begin_close_owners(&self, owners: &[OwnerId], deadline: QuiescenceDeadline) {
        for owner in owners {
            let Some(slots) = self.by_owner.get(owner) else {
                continue;
            };
            for slot in slots {
                if let Some(subscription) = self.subscriptions.get(*slot) {
                    subscription.control.begin_close(deadline);
                }
            }
        }
    }

    pub(crate) fn ids_for_owners(&self, owners: &[OwnerId]) -> Vec<SubscriptionId> {
        owners
            .iter()
            .filter_map(|owner| self.by_owner.get(owner))
            .flat_map(|slots| slots.iter())
            .filter_map(|slot| {
                self.subscriptions
                    .get(*slot)
                    .map(|subscription| subscription.id)
            })
            .collect()
    }

    pub(crate) fn quiescent_ids(&self) -> Vec<SubscriptionId> {
        self.subscriptions
            .values()
            .filter(|subscription| subscription.is_reapable())
            .map(|subscription| subscription.id)
            .collect()
    }

    pub(crate) fn failed_ids(&self) -> Vec<SubscriptionId> {
        self.subscriptions
            .values()
            .filter(|subscription| subscription.is_failed())
            .map(|subscription| subscription.id)
            .collect()
    }

    pub(crate) fn get(&self, id: SubscriptionId) -> Option<&SubscriptionRecord> {
        (id.runtime == self.runtime)
            .then(|| self.subscriptions.get(id.slot))
            .flatten()
            .filter(|record| record.id == id)
    }

    pub(crate) fn remove(&mut self, id: SubscriptionId) -> Option<SubscriptionRecord> {
        if id.runtime != self.runtime {
            return None;
        }
        let record = self.subscriptions.remove(id.slot)?;
        let remove_owner = self
            .by_owner
            .get_mut(&record.origin.owner())
            .is_some_and(|slots| {
                slots.remove(&id.slot);
                slots.is_empty()
            });
        if remove_owner {
            self.by_owner.remove(&record.origin.owner());
        }
        Some(record)
    }

    pub(crate) fn remove_all(&mut self) -> Vec<SubscriptionRecord> {
        self.by_owner.clear();
        self.subscriptions
            .drain()
            .map(|(_, record)| record)
            .collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum SubscriptionError {
    #[error(transparent)]
    Runtime(#[from] RuntimeEntryError),
    #[error(transparent)]
    Owner(#[from] OwnerError),
    #[error(transparent)]
    Entity(#[from] EntityError),
    #[error("the Application has no bound executor for Subscription sources")]
    ExecutionUnavailable,
    #[error("the executor rejected Subscription source admission: {reason}")]
    ExecutionRejected {
        reason: crate::execution::FutureSpawnRejectReason,
    },
    #[error("the Entity Subscription source limit of {limit} was reached")]
    SourceCapacity { limit: usize },
    #[error(transparent)]
    Activation(#[from] source::SourceActivationError),
    #[error("subscription belongs to another application")]
    WrongApplication,
    #[error("subscription {subscription:?} is stale or closed")]
    Stale { subscription: SubscriptionId },
    #[error("Extension-owned subscriptions require a declared activation capability")]
    ExtensionCapabilityRequired,
    #[error("managed subscriptions require their runtime-issued ingress capability")]
    ManagedCapabilityRequired,
}
