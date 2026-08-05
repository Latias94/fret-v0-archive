use std::future::Future;
use std::marker::PhantomData;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;
use std::sync::{Arc, Mutex, Weak};
use std::task::Waker;

use crate::driver_exit::ExitWakeOnce;
use crate::entity::EntityError;
use crate::execution::{DispatcherHandle, LocalDriver, SendDriver};
use crate::owner::{CodeOrigin, OwnerError, RuntimeId};
use crate::restart::RuntimeEntryError;
use crate::subscription_driver::{LocalSubscriptionDriver, SubscriptionDriver};
use crate::task::dispose_panic_payload;
use crate::task_group::QuiescenceDeadline;
use fret_core::AppWindowId;
use fret_core::time::Instant;

mod entity_event;
mod extension_event;
pub(crate) mod registry;
pub mod source;

pub(crate) use entity_event::{EntitySubscriptionDispatchError, EntitySubscriptionRoute};
pub(crate) use extension_event::ExtensionSubscriptionRoute;
pub(crate) use registry::{
    ManagedEntitySourceRegistration, ManagedExtensionSourceRegistration,
    ManagedSubscriptionCapability, SubscriptionReachability, SubscriptionRecord,
    SubscriptionRegistry,
};
pub(crate) use source::{
    ENTITY_SOURCE_CAPACITY, EntitySourceEventQueue, EntitySourceInbox, SourceDriverPermit,
    SourceFailure, SourceFailurePhase,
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
    runtime_retentions: usize,
    driver_waker: Option<Waker>,
    close_deadline: Option<QuiescenceDeadline>,
    quiescent_at: Option<Instant>,
    entity_inbox: Option<Weak<EntitySourceInbox>>,
    source_failure: Option<SourceFailure>,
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
                runtime_retentions: 0,
                driver_waker: None,
                close_deadline: None,
                quiescent_at: None,
                entity_inbox: None,
                source_failure: None,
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

    fn retain_for_runtime(&self) {
        let mut state = self.lock_state();
        state.runtime_retentions = state
            .runtime_retentions
            .checked_add(1)
            .expect("Subscription runtime retention overflow requires process restart");
    }

    fn release_runtime_retention(&self) {
        let mut state = self.lock_state();
        state.runtime_retentions = state
            .runtime_retentions
            .checked_sub(1)
            .expect("Subscription runtime retention underflow");
    }

    fn is_runtime_retained(&self) -> bool {
        self.lock_state().runtime_retentions != 0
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
            self.record_source_failure(
                SourceFailurePhase::Driver,
                "the Subscription unregister waker panicked",
            );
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
                self.record_source_failure(
                    SourceFailurePhase::Driver,
                    "the Subscription driver waker could not be cloned",
                );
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
            self.record_source_failure(
                SourceFailurePhase::Driver,
                "a replaced Subscription driver waker panicked while being dropped",
            );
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
                state.source_failure = Some(SourceFailure::new(
                    SourceFailurePhase::Driver,
                    "the Subscription driver acknowledged exit from an invalid state",
                ));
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

    pub(crate) fn fail_with_source(&self, phase: SourceFailurePhase, message: impl AsRef<str>) {
        self.record_source_failure(phase, message);
        self.fail();
    }

    pub(crate) fn record_source_failure(
        &self,
        phase: SourceFailurePhase,
        message: impl AsRef<str>,
    ) {
        self.lock_state().source_failure = Some(SourceFailure::new(phase, message));
    }

    pub(crate) fn record_source_failure_if_absent(
        &self,
        phase: SourceFailurePhase,
        message: impl AsRef<str>,
    ) {
        let mut state = self.lock_state();
        if state.source_failure.is_none() {
            state.source_failure = Some(SourceFailure::new(phase, message));
        }
    }

    fn source_failure(&self) -> Option<SourceFailure> {
        self.lock_state().source_failure.clone()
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
            state.source_failure = Some(SourceFailure::new(
                SourceFailurePhase::Accounting,
                "the Subscription callback lease count overflowed",
            ));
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
                state.source_failure = Some(SourceFailure::new(
                    SourceFailurePhase::Accounting,
                    "the Subscription callback lease count underflowed",
                ));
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

/// Owner-bound lifecycle handle for one external registration.
///
/// Explicit [`Subscription::cancel`] always requests cancellation. Dropping an ordinary handle
/// also requests cancellation; an Extension root session may retain the same registration after
/// its public observation handle is dropped, and exact session teardown then owns cancellation.
/// There is no detach operation.
#[must_use = "retain or explicitly cancel a Subscription; ordinary handle drop requests cancellation"]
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

    pub fn source_failure(&self) -> Option<SourceFailure> {
        self.control.source_failure()
    }

    pub(crate) fn ingress(&self) -> SubscriptionIngress {
        SubscriptionIngress {
            id: self.id,
            origin: self.origin,
            control: self.control.clone(),
        }
    }

    pub(crate) fn retain_for_runtime(&self) -> RuntimeSubscriptionRetention {
        self.control.retain_for_runtime();
        RuntimeSubscriptionRetention {
            id: self.id,
            control: self.control.clone(),
        }
    }

    pub(crate) fn fail_source_for_runtime(
        &self,
        phase: SourceFailurePhase,
        message: impl AsRef<str>,
    ) {
        self.control.fail_with_source(phase, message);
    }

    pub(crate) fn record_source_failure(
        &self,
        phase: SourceFailurePhase,
        message: impl AsRef<str>,
    ) {
        self.control.record_source_failure(phase, message);
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        if !self.control.is_runtime_retained() {
            self.cancel();
        }
    }
}

/// Runtime-owned lifetime retention for an Extension-managed Subscription.
///
/// The exact owner-close path requests cancellation before releasing this retention. Natural
/// unregister completion can therefore release it without changing the terminal outcome.
pub(crate) struct RuntimeSubscriptionRetention {
    id: SubscriptionId,
    control: Arc<SubscriptionControl>,
}

impl RuntimeSubscriptionRetention {
    pub(crate) const fn id(&self) -> SubscriptionId {
        self.id
    }
}

impl Drop for RuntimeSubscriptionRetention {
    fn drop(&mut self) {
        self.control.release_runtime_retention();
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
            self.control.fail_with_source(
                SourceFailurePhase::Activation,
                "the source activation dropped its armed setup ticket",
            );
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
