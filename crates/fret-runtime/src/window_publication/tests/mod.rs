use std::cell::{Cell, RefCell};
use std::future::Future;
use std::pin::Pin;
use std::rc::{Rc, Weak};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};
use std::time::Duration;

use fret_core::AppWindowId;
use slotmap::KeyData;

use crate::ExecCapabilities;
use crate::application::{Application, RuntimeInner};
use crate::census::CodeCarrierKind;
use crate::execution::{
    DispatchPriority, Dispatcher, FutureDrain, FutureDrainClaimed, FutureSpawnRejectReason,
    FutureSpawnRejected, FutureSpawner, LocalDriverPermit, Runnable, SendDriver, SendDriverPermit,
};
use crate::handler::{HandlerCategory, HandlerRoute, HandlerTarget};
use crate::owner::{OwnerError, OwnerKind, OwnerState};
use crate::resource::{
    Resource, ResourceError, ResourceId, ResourceScopes, ScopeError, ScopeId, ScopeKey,
};
use crate::subscription::source::{
    SourceActivationError, SourceDecodeError, SourceDescriptor, SourceDriverKind,
    SourceFailurePhase, SourceFailureTarget, SourceKindId, SourceReceiver, SourceSubmitErrorKind,
};
use crate::subscription::{SubscriptionError, SubscriptionStatus};

use super::{
    PendingWindowSubscription, WindowPublicationError, WindowPublicationId,
    WindowSubscriptionActivationOutcome, WindowSubscriptionKey,
};

const WINDOW_DROP_PROBE: Resource<WindowDropProbe> = Resource::transient(
    ResourceId::from_u128(0x3444_0002),
    "tests.window-publication-drop-probe",
    ResourceScopes::WINDOW,
);

const INITIAL_BATCH_RESOURCE: Resource<u64> = Resource::transient(
    ResourceId::from_u128(0x3444_0006),
    "tests.initial-window-batch-resource",
    ResourceScopes::WINDOW,
);

struct WindowDropProbe {
    observed_unregisters: Rc<Cell<Option<usize>>>,
    unregisters: Arc<AtomicUsize>,
}

struct PanickingHandlerCapture(Rc<Cell<usize>>);

impl Drop for PanickingHandlerCapture {
    fn drop(&mut self) {
        self.0.set(self.0.get() + 1);
        panic!("placement handler capture drop panic");
    }
}

struct HandlerDropCapture(Rc<Cell<usize>>);

impl Drop for HandlerDropCapture {
    fn drop(&mut self) {
        self.0.set(self.0.get() + 1);
    }
}

impl Drop for WindowDropProbe {
    fn drop(&mut self) {
        self.observed_unregisters
            .set(Some(self.unregisters.load(Ordering::SeqCst)));
    }
}

#[derive(Default)]
struct NoopDispatcher;

unsafe impl Dispatcher for NoopDispatcher {
    fn dispatch_on_main_thread(&self, _task: Runnable) {}

    fn dispatch_background(&self, _task: Runnable, _priority: DispatchPriority) {}

    fn dispatch_after(&self, _delay: Duration, _task: Runnable) {}

    fn wake(&self, _window: Option<fret_core::AppWindowId>) {}

    fn exec_capabilities(&self) -> ExecCapabilities {
        ExecCapabilities::default()
    }
}

#[derive(Default)]
struct RecordingDispatcher {
    wakes: Mutex<Vec<Option<AppWindowId>>>,
}

impl RecordingDispatcher {
    fn wakes(&self) -> Vec<Option<AppWindowId>> {
        self.wakes
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }
}

unsafe impl Dispatcher for RecordingDispatcher {
    fn dispatch_on_main_thread(&self, _task: Runnable) {}

    fn dispatch_background(&self, _task: Runnable, _priority: DispatchPriority) {}

    fn dispatch_after(&self, _delay: Duration, _task: Runnable) {}

    fn wake(&self, window: Option<AppWindowId>) {
        self.wakes
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(window);
    }

    fn exec_capabilities(&self) -> ExecCapabilities {
        ExecCapabilities::default()
    }
}

fn test_application() -> Application {
    Application::new_with_execution_ports(
        Arc::new(NoopDispatcher),
        Arc::new(RetainedDriverSpawner::default()),
    )
}

fn poll_driver(driver: &mut SendDriver) -> Poll<()> {
    let waker = Waker::noop();
    let mut context = Context::from_waker(waker);
    Pin::new(driver).poll(&mut context)
}

#[derive(Default)]
struct RetainedDriverState {
    drivers: Vec<SendDriver>,
    reservations: usize,
    closed: bool,
    drain_claimed: bool,
    drain_waker: Option<Waker>,
}

#[derive(Default)]
struct RetainedDriverSpawner {
    state: Arc<Mutex<RetainedDriverState>>,
}

impl RetainedDriverSpawner {
    fn poll_drivers(&self) -> Vec<Poll<()>> {
        let (polls, wake) = {
            let mut state = self
                .state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let mut pending = Vec::new();
            let mut polls = Vec::with_capacity(state.drivers.len());
            for mut driver in std::mem::take(&mut state.drivers) {
                let poll = poll_driver(&mut driver);
                if poll.is_pending() {
                    pending.push(driver);
                }
                polls.push(poll);
            }
            state.drivers = pending;
            let wake = (state.closed && state.reservations == 0 && state.drivers.is_empty())
                .then(|| state.drain_waker.take())
                .flatten();
            (polls, wake)
        };
        if let Some(waker) = wake {
            waker.wake();
        }
        polls
    }
}

struct RetainedDriverDrain {
    state: Arc<Mutex<RetainedDriverState>>,
    resolved: bool,
}

impl Future for RetainedDriverDrain {
    type Output = Result<(), crate::execution::FutureDriverFailure>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        if self.resolved {
            return Poll::Ready(Ok(()));
        }
        let ready = {
            let mut state = self
                .state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if state.reservations == 0 && state.drivers.is_empty() {
                state.drain_claimed = false;
                true
            } else {
                state.drain_waker = Some(cx.waker().clone());
                false
            }
        };
        if ready {
            self.resolved = true;
            Poll::Ready(Ok(()))
        } else {
            Poll::Pending
        }
    }
}

impl Drop for RetainedDriverDrain {
    fn drop(&mut self) {
        if !self.resolved {
            self.state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .drain_claimed = false;
        }
    }
}

unsafe impl FutureSpawner for RetainedDriverSpawner {
    fn spawn_send(&self, driver: SendDriver) -> Result<(), FutureSpawnRejected<SendDriver>> {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if state.closed {
            return Err(FutureSpawnRejected::new(
                FutureSpawnRejectReason::Closed,
                driver,
            ));
        }
        state.drivers.push(driver);
        Ok(())
    }

    fn reserve_send(&self) -> Result<SendDriverPermit, FutureSpawnRejectReason> {
        {
            let mut state = self
                .state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if state.closed {
                return Err(FutureSpawnRejectReason::Closed);
            }
            state.reservations = state
                .reservations
                .checked_add(1)
                .ok_or(FutureSpawnRejectReason::Unavailable)?;
        }
        let submitting_state = self.state.clone();
        let abandoning_state = self.state.clone();
        // SAFETY: reservation and close share one lock. Submit consumes one reservation and
        // retains the exact driver; abandon consumes one reservation and wakes a waiting drain.
        Ok(unsafe {
            SendDriverPermit::new(
                move |driver| {
                    let mut state = submitting_state
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    state.reservations -= 1;
                    state.drivers.push(driver);
                },
                move || {
                    let wake = {
                        let mut state = abandoning_state
                            .lock()
                            .unwrap_or_else(|poisoned| poisoned.into_inner());
                        state.reservations -= 1;
                        (state.closed && state.reservations == 0 && state.drivers.is_empty())
                            .then(|| state.drain_waker.take())
                            .flatten()
                    };
                    if let Some(waker) = wake {
                        waker.wake();
                    }
                },
            )
        })
    }

    fn begin_close(&self) -> Result<FutureDrain, FutureDrainClaimed> {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.closed = true;
        if state.drain_claimed {
            return Err(FutureDrainClaimed);
        }
        state.drain_claimed = true;
        drop(state);
        Ok(Box::pin(RetainedDriverDrain {
            state: self.state.clone(),
            resolved: false,
        }))
    }
}

struct RejectingReservationSpawner;

unsafe impl FutureSpawner for RejectingReservationSpawner {
    fn spawn_send(&self, driver: SendDriver) -> Result<(), FutureSpawnRejected<SendDriver>> {
        Err(FutureSpawnRejected::new(
            FutureSpawnRejectReason::Unavailable,
            driver,
        ))
    }

    fn reserve_send(&self) -> Result<SendDriverPermit, FutureSpawnRejectReason> {
        Err(FutureSpawnRejectReason::Unavailable)
    }

    fn begin_close(&self) -> Result<FutureDrain, FutureDrainClaimed> {
        Ok(Box::pin(std::future::ready(Ok(()))))
    }
}

struct DroppingReservationSpawner;

unsafe impl FutureSpawner for DroppingReservationSpawner {
    fn spawn_send(&self, driver: SendDriver) -> Result<(), FutureSpawnRejected<SendDriver>> {
        drop(driver);
        Ok(())
    }

    fn reserve_send(&self) -> Result<SendDriverPermit, FutureSpawnRejectReason> {
        // SAFETY: this adversarial executor consumes the reservation exactly once and
        // synchronously drops the submitted driver to exercise activation fail-closed behavior.
        Ok(unsafe { SendDriverPermit::new(drop, || {}) })
    }

    fn begin_close(&self) -> Result<FutureDrain, FutureDrainClaimed> {
        Ok(Box::pin(std::future::ready(Ok(()))))
    }
}

#[derive(Default)]
struct PartiallyRejectingReservationSpawner {
    reserve_calls: AtomicUsize,
    abandoned: Arc<AtomicUsize>,
}

#[derive(Default)]
struct SendThenRejectLocalReservationSpawner {
    send_reserve_calls: AtomicUsize,
    local_reserve_calls: AtomicUsize,
    abandoned_send: Arc<AtomicUsize>,
}

unsafe impl FutureSpawner for SendThenRejectLocalReservationSpawner {
    fn spawn_send(&self, driver: SendDriver) -> Result<(), FutureSpawnRejected<SendDriver>> {
        Err(FutureSpawnRejected::new(
            FutureSpawnRejectReason::Unavailable,
            driver,
        ))
    }

    fn reserve_send(&self) -> Result<SendDriverPermit, FutureSpawnRejectReason> {
        self.send_reserve_calls.fetch_add(1, Ordering::SeqCst);
        let abandoned_send = self.abandoned_send.clone();
        // SAFETY: the mixed reservation batch is rejected before activation. Dropping this permit
        // records exactly one release of the reserved send slot.
        Ok(unsafe {
            SendDriverPermit::new(
                |_driver| panic!("a rejected mixed reservation batch must not submit a driver"),
                move || {
                    abandoned_send.fetch_add(1, Ordering::SeqCst);
                },
            )
        })
    }

    fn reserve_local(&self) -> Result<LocalDriverPermit, FutureSpawnRejectReason> {
        self.local_reserve_calls.fetch_add(1, Ordering::SeqCst);
        Err(FutureSpawnRejectReason::Unavailable)
    }

    fn begin_close(&self) -> Result<FutureDrain, FutureDrainClaimed> {
        Ok(Box::pin(std::future::ready(Ok(()))))
    }
}

unsafe impl FutureSpawner for PartiallyRejectingReservationSpawner {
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
        // SAFETY: this test permit is never submitted because the complete reservation batch is
        // rejected. Dropping it records exactly one abandonment.
        Ok(unsafe {
            SendDriverPermit::new(
                |_driver| panic!("a partial reservation batch must not activate a source"),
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

const TEST_SUBSCRIPTION_SOURCE: SourceKindId = SourceKindId::from_u128(0x3444_1001);

struct TestSubscriptionProbe {
    activations: Rc<Cell<usize>>,
    activation_order: Rc<RefCell<Vec<&'static str>>>,
    callback_order: Rc<RefCell<Vec<&'static str>>>,
    receivers: Rc<RefCell<Vec<SourceReceiver>>>,
    unregisters: Arc<AtomicUsize>,
}

impl TestSubscriptionProbe {
    fn new() -> Self {
        Self {
            activations: Rc::new(Cell::new(0)),
            activation_order: Rc::new(RefCell::new(Vec::new())),
            callback_order: Rc::new(RefCell::new(Vec::new())),
            receivers: Rc::new(RefCell::new(Vec::new())),
            unregisters: Arc::new(AtomicUsize::new(0)),
        }
    }

    fn receiver(&self, index: usize) -> SourceReceiver {
        self.receivers.borrow()[index].clone()
    }
}

fn test_window_subscription(
    attempt: &super::ViewRenderAttempt,
    key: &'static str,
    descriptor_byte: u8,
    callback_scale: u64,
    probe: &TestSubscriptionProbe,
) -> PendingWindowSubscription {
    test_window_subscription_with_schema(attempt, key, 1, descriptor_byte, callback_scale, probe)
}

fn test_window_subscription_with_schema(
    attempt: &super::ViewRenderAttempt,
    key: &'static str,
    schema: u32,
    descriptor_byte: u8,
    callback_scale: u64,
    probe: &TestSubscriptionProbe,
) -> PendingWindowSubscription {
    let activations = probe.activations.clone();
    let activation_order = probe.activation_order.clone();
    let callback_order = probe.callback_order.clone();
    let receivers = probe.receivers.clone();
    let unregisters = probe.unregisters.clone();
    let descriptor = SourceDescriptor::new(
        TEST_SUBSCRIPTION_SOURCE,
        schema,
        SourceDriverKind::Send,
        Arc::<[u8]>::from([descriptor_byte]),
    );
    attempt.window_subscription(
        WindowSubscriptionKey::new(key),
        descriptor,
        move |activation| {
            let activated = activation.into_send()?.submit_unregister(move || {
                let unregisters = unregisters.clone();
                async move {
                    unregisters.fetch_add(1, Ordering::SeqCst);
                    Ok(())
                }
            })?;
            receivers.borrow_mut().push(activated.receiver());
            activation_order.borrow_mut().push(key);
            activations.set(activations.get() + 1);
            Ok(activated.finish())
        },
        move |value: &mut u64, payload, _cx| {
            callback_order.borrow_mut().push(key);
            *value += u64::from(payload[0]) * callback_scale;
            Ok(())
        },
    )
}

struct CandidatePresenceProbe {
    runtime: Weak<RuntimeInner>,
    publication: WindowPublicationId,
    present_during_drop: Rc<Cell<Option<bool>>>,
}

impl Drop for CandidatePresenceProbe {
    fn drop(&mut self) {
        let present = self.runtime.upgrade().is_some_and(|runtime| {
            runtime
                .window_publications
                .borrow()
                .publication(self.publication)
                .is_ok()
        });
        self.present_during_drop.set(Some(present));
    }
}

fn test_platform_window() -> AppWindowId {
    AppWindowId::from(KeyData::from_ffi(0x3444_0003))
}

fn window(app: &mut Application) -> ScopeId {
    let scope = app
        .create_window_scope(ScopeKey::from_u128(0x3444_0001), "window", None)
        .unwrap();
    app.bind_platform_window(test_platform_window(), scope)
        .unwrap();
    scope
}

fn window_with_raw(app: &mut Application, raw: u64) -> ScopeId {
    let scope = app
        .create_window_scope(
            ScopeKey::from_u128(u128::from(raw)),
            format!("window-{raw}"),
            None,
        )
        .unwrap();
    app.bind_platform_window(AppWindowId::from(KeyData::from_ffi(raw)), scope)
        .unwrap();
    scope
}

fn unbound_window(app: &mut Application) -> ScopeId {
    app.create_window_scope(ScopeKey::from_u128(0x3444_0010), "unbound window", None)
        .unwrap()
}

mod kernel_resources;
mod lifecycle;
mod subscriptions;
