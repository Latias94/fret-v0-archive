use std::cell::{Cell, RefCell};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::pin::Pin;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};

use fret_core::AppWindowId;
use fret_runtime::census::CodeCarrierKind;
use fret_runtime::execution::integration::new_application_with_execution_ports as application_with_execution_ports;
use fret_runtime::execution::{
    DispatchPriority, FutureDrain, FutureDrainClaimed, FutureSpawnRejectReason,
    FutureSpawnRejected, FutureSpawner, LocalDriver, LocalDriverPermit, Runnable, SendDriver,
    SendDriverPermit,
};
use fret_runtime::owner::OwnerState;
use fret_runtime::restart::RuntimeRestartReason;
use fret_runtime::subscription::source::{
    Source, SourceActivation, SourceActivationError, SourceActivationReceipt, SourceDecodeError,
    SourceDescriptor, SourceDriverKind, SourceKindId, SourceReceiver, SourceSubmitError,
    SourceSubmitErrorKind,
};
use fret_runtime::subscription::{Subscription, SubscriptionUnregisterError};
use fret_runtime::{Dispatcher, ExecCapabilities};

const TEST_SOURCE_KIND: SourceKindId =
    SourceKindId::from_u128(0xa689_95a2_3df1_42ef_b006_e567_1fab_f211);

#[derive(Clone, Default)]
struct TestDispatcher {
    wakes: Arc<AtomicUsize>,
}

unsafe impl Dispatcher for TestDispatcher {
    fn dispatch_on_main_thread(&self, task: Runnable) {
        task();
    }

    fn dispatch_background(&self, task: Runnable, _priority: DispatchPriority) {
        task();
    }

    fn dispatch_after(&self, _delay: std::time::Duration, task: Runnable) {
        task();
    }

    fn wake(&self, window: Option<AppWindowId>) {
        assert_eq!(window, None);
        self.wakes.fetch_add(1, Ordering::SeqCst);
    }

    fn exec_capabilities(&self) -> ExecCapabilities {
        ExecCapabilities::default()
    }
}

#[derive(Clone, Default)]
struct RetainedSpawner {
    drivers: Arc<Mutex<Vec<SendDriver>>>,
}

unsafe impl FutureSpawner for RetainedSpawner {
    fn spawn_send(&self, driver: SendDriver) -> Result<(), FutureSpawnRejected<SendDriver>> {
        self.drivers.lock().unwrap().push(driver);
        Ok(())
    }

    fn reserve_send(&self) -> Result<SendDriverPermit, FutureSpawnRejectReason> {
        let drivers = self.drivers.clone();
        Ok(unsafe {
            SendDriverPermit::new(move |driver| drivers.lock().unwrap().push(driver), || {})
        })
    }

    fn begin_close(&self) -> Result<FutureDrain, FutureDrainClaimed> {
        Ok(Box::pin(std::future::ready(Ok(()))))
    }
}

impl RetainedSpawner {
    fn poll_drivers(&self) -> Vec<Poll<()>> {
        let mut drivers = self.drivers.lock().unwrap();
        let mut outcomes = Vec::with_capacity(drivers.len());
        drivers.retain_mut(|driver| {
            let mut cx = Context::from_waker(Waker::noop());
            let outcome = Pin::new(driver).poll(&mut cx);
            outcomes.push(outcome);
            outcome.is_pending()
        });
        outcomes
    }
}

#[derive(Clone, Default)]
struct TestSourceHub {
    receiver: Arc<Mutex<Option<SourceReceiver>>>,
    unregisters: Arc<AtomicUsize>,
}

impl TestSourceHub {
    fn source(&self, initial: Option<u32>) -> TestSource {
        TestSource {
            hub: self.clone(),
            initial,
        }
    }

    fn submit(&self, value: u32) -> Result<(), SourceSubmitError> {
        self.submit_payload(Arc::from(value.to_be_bytes()))
    }

    fn submit_payload(&self, payload: Arc<[u8]>) -> Result<(), SourceSubmitError> {
        self.receiver
            .lock()
            .unwrap()
            .as_ref()
            .expect("the source must be activated")
            .submit(payload)
    }
}

struct DroppingReservedDriverSpawner;

unsafe impl FutureSpawner for DroppingReservedDriverSpawner {
    fn spawn_send(&self, driver: SendDriver) -> Result<(), FutureSpawnRejected<SendDriver>> {
        drop(driver);
        Ok(())
    }

    fn reserve_send(&self) -> Result<SendDriverPermit, FutureSpawnRejectReason> {
        Ok(unsafe { SendDriverPermit::new(drop, || {}) })
    }

    fn begin_close(&self) -> Result<FutureDrain, FutureDrainClaimed> {
        Ok(Box::pin(std::future::ready(Ok(()))))
    }
}

struct TestSource {
    hub: TestSourceHub,
    initial: Option<u32>,
}

unsafe impl Source for TestSource {
    type Event = u32;

    fn descriptor(&self) -> SourceDescriptor {
        SourceDescriptor::new(TEST_SOURCE_KIND, 1, SourceDriverKind::Send, Arc::from([]))
    }

    fn activate(
        self,
        activation: SourceActivation,
    ) -> Result<SourceActivationReceipt, SourceActivationError> {
        let hub = self.hub.clone();
        let unregister_hub = hub.clone();
        let activated = activation
            .into_send()?
            .submit_unregister(move || async move {
                unregister_hub.receiver.lock().unwrap().take();
                unregister_hub.unregisters.fetch_add(1, Ordering::SeqCst);
                Ok::<_, SubscriptionUnregisterError>(())
            })?;
        let receiver = activated.receiver();
        let initial_receiver = receiver.clone();
        assert!(hub.receiver.lock().unwrap().replace(receiver).is_none());
        if let Some(initial) = self.initial {
            initial_receiver
                .submit(Arc::from(initial.to_be_bytes()))
                .map_err(|error| SourceActivationError::new(error.to_string()))?;
        }
        Ok(activated.finish())
    }

    fn decode(payload: Arc<[u8]>) -> Result<Self::Event, SourceDecodeError> {
        let bytes: [u8; 4] = payload
            .as_ref()
            .try_into()
            .map_err(|_| SourceDecodeError::new("expected one canonical u32 payload"))?;
        Ok(u32::from_be_bytes(bytes))
    }
}

#[derive(Default)]
struct SubscriptionState {
    values: Vec<u32>,
    subscription: Option<Subscription>,
}

#[test]
fn source_activation_is_fenced_and_events_enter_the_entity_at_bounded_boundaries() {
    let dispatcher = TestDispatcher::default();
    let spawner = RetainedSpawner::default();
    let mut app =
        application_with_execution_ports(Arc::new(dispatcher.clone()), Arc::new(spawner.clone()));
    let hub = TestSourceHub::default();
    let entity = app.new_entity(SubscriptionState::default()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();

    entity
        .update(&mut app, |state, cx| {
            state.subscription = Some(
                cx.subscribe(
                    "bounded push source",
                    hub.source(Some(1)),
                    |state, value, _cx| state.values.push(value),
                )
                .unwrap(),
            );
            assert!(
                state.values.is_empty(),
                "activation must not re-enter the Entity"
            );
        })
        .unwrap();

    assert_eq!(
        app.census()
            .count(origin, CodeCarrierKind::ExternalRegistration),
        1
    );
    assert_eq!(spawner.poll_drivers(), [Poll::Pending]);
    assert!(app.poll_async_work());
    assert_eq!(
        entity.read(&app, |state| state.values.clone()).unwrap(),
        [1]
    );

    hub.submit(2).unwrap();
    hub.submit(3).unwrap();
    assert!(app.poll_async_work());
    assert_eq!(
        entity.read(&app, |state| state.values.clone()).unwrap(),
        [1, 2]
    );
    assert!(app.poll_async_work());
    assert_eq!(
        entity.read(&app, |state| state.values.clone()).unwrap(),
        [1, 2, 3]
    );
    assert!(!app.poll_async_work());

    entity
        .update(&mut app, |state, _cx| {
            state.subscription.take();
        })
        .unwrap();
    let rejected = hub.submit(4).unwrap_err();
    assert_eq!(rejected.kind(), SourceSubmitErrorKind::Closed);
    assert_eq!(rejected.into_payload().as_ref(), 4_u32.to_be_bytes());
    assert_eq!(spawner.poll_drivers(), [Poll::Ready(())]);
    assert!(app.poll_async_work());
    assert_eq!(hub.unregisters.load(Ordering::SeqCst), 1);
    assert_eq!(
        app.census()
            .count(origin, CodeCarrierKind::ExternalRegistration),
        0
    );
}

#[test]
fn cancelling_from_the_callback_discards_already_queued_events_without_reentry() {
    let spawner = RetainedSpawner::default();
    let mut app = application_with_execution_ports(
        Arc::new(TestDispatcher::default()),
        Arc::new(spawner.clone()),
    );
    let hub = TestSourceHub::default();
    let entity = app.new_entity(SubscriptionState::default()).unwrap();

    entity
        .update(&mut app, |state, cx| {
            state.subscription = Some(
                cx.subscribe(
                    "self-cancelling source",
                    hub.source(None),
                    |state, value, _cx| {
                        state.values.push(value);
                        state.subscription.take();
                    },
                )
                .unwrap(),
            );
        })
        .unwrap();
    hub.submit(10).unwrap();
    hub.submit(11).unwrap();

    assert!(app.poll_async_work());
    assert_eq!(
        entity.read(&app, |state| state.values.clone()).unwrap(),
        [10]
    );
    assert_eq!(spawner.poll_drivers(), [Poll::Ready(())]);
    assert!(app.poll_async_work());
    assert_eq!(
        entity.read(&app, |state| state.values.clone()).unwrap(),
        [10]
    );
}

#[test]
fn route_checkout_blocks_reaping_when_the_callback_releases_its_final_entity() {
    let spawner = RetainedSpawner::default();
    let mut app = application_with_execution_ports(
        Arc::new(TestDispatcher::default()),
        Arc::new(spawner.clone()),
    );
    let hub = TestSourceHub::default();
    let entity = app.new_entity(SubscriptionState::default()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let final_handle = Rc::new(RefCell::new(None));

    entity
        .update(&mut app, |state, cx| {
            let final_handle = final_handle.clone();
            let spawner = spawner.clone();
            state.subscription = Some(
                cx.subscribe(
                    "self-releasing source",
                    hub.source(None),
                    move |state, value, _cx| {
                        state.values.push(value);
                        state.subscription.take();
                        assert_eq!(spawner.poll_drivers(), [Poll::Ready(())]);
                        assert!(final_handle.borrow_mut().take().is_some());
                    },
                )
                .unwrap(),
            );
        })
        .unwrap();
    assert!(final_handle.borrow_mut().replace(entity.clone()).is_none());
    drop(entity);
    hub.submit(42).unwrap();

    assert!(app.poll_async_work());

    assert_eq!(hub.unregisters.load(Ordering::SeqCst), 1);
    assert!(app.owner_state(origin.owner()).is_err());
    assert_eq!(
        app.census()
            .count(origin, CodeCarrierKind::ExternalRegistration),
        0
    );
    assert!(app.restart_reason().is_none());
}

struct FailingSource;

struct DropSignal(Rc<Cell<usize>>);

impl Drop for DropSignal {
    fn drop(&mut self) {
        self.0.set(self.0.get() + 1);
    }
}

unsafe impl Source for FailingSource {
    type Event = ();

    fn descriptor(&self) -> SourceDescriptor {
        SourceDescriptor::new(TEST_SOURCE_KIND, 2, SourceDriverKind::Send, Arc::from([]))
    }

    fn activate(
        self,
        _activation: SourceActivation,
    ) -> Result<SourceActivationReceipt, SourceActivationError> {
        Err(SourceActivationError::new("not installed"))
    }

    fn decode(_payload: Arc<[u8]>) -> Result<Self::Event, SourceDecodeError> {
        Ok(())
    }
}

#[test]
fn clean_pre_install_failure_publishes_no_handle_or_carrier() {
    let mut app = application_with_execution_ports(
        Arc::new(TestDispatcher::default()),
        Arc::new(RetainedSpawner::default()),
    );
    let entity = app.new_entity(SubscriptionState::default()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();

    entity
        .update(&mut app, |_state, cx| {
            assert!(matches!(
                cx.subscribe("failing source", FailingSource, |_state, (), _cx| {}),
                Err(fret_runtime::subscription::SubscriptionError::Activation(_))
            ));
        })
        .unwrap();

    assert_eq!(
        app.census()
            .count(origin, CodeCarrierKind::ExternalRegistration),
        0
    );
    assert!(app.restart_reason().is_none());
}

#[test]
fn clean_pre_install_failure_does_not_reap_an_unrelated_quiescent_subscription() {
    let spawner = RetainedSpawner::default();
    let mut app = application_with_execution_ports(
        Arc::new(TestDispatcher::default()),
        Arc::new(spawner.clone()),
    );
    let hub = TestSourceHub::default();
    let dropped = Rc::new(Cell::new(0));
    let entity = app.new_entity(SubscriptionState::default()).unwrap();

    entity
        .update(&mut app, |state, cx| {
            let drop_signal = DropSignal(dropped.clone());
            state.subscription = Some(
                cx.subscribe(
                    "unrelated source",
                    hub.source(None),
                    move |_state, _value, _cx| {
                        let _keep_capture_alive = &drop_signal;
                    },
                )
                .unwrap(),
            );
        })
        .unwrap();
    entity
        .update(&mut app, |state, _cx| {
            state.subscription.take();
        })
        .unwrap();
    assert_eq!(spawner.poll_drivers(), [Poll::Ready(())]);

    entity
        .update(&mut app, |_state, cx| {
            assert!(matches!(
                cx.subscribe("failing source", FailingSource, |_state, (), _cx| {}),
                Err(fret_runtime::subscription::SubscriptionError::Activation(_))
            ));
        })
        .unwrap();

    assert_eq!(dropped.get(), 0);
    assert!(app.poll_async_work());
    assert_eq!(dropped.get(), 1);
}

#[test]
fn synchronously_dropped_unregister_driver_rejects_activation_and_retains_a_restart_blocker() {
    let mut app = application_with_execution_ports(
        Arc::new(TestDispatcher::default()),
        Arc::new(DroppingReservedDriverSpawner),
    );
    let hub = TestSourceHub::default();
    let entity = app.new_entity(SubscriptionState::default()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();

    entity
        .update(&mut app, |_state, cx| {
            assert!(matches!(
                cx.subscribe(
                    "synchronously dropped driver",
                    hub.source(None),
                    |_state, _value, _cx| {},
                ),
                Err(fret_runtime::subscription::SubscriptionError::Activation(_))
            ));
        })
        .unwrap();

    assert!(matches!(
        app.restart_reason(),
        Some(RuntimeRestartReason::SubscriptionDriverFailed { owner, .. })
            if owner == origin.owner()
    ));
    assert_eq!(
        app.census()
            .count(origin, CodeCarrierKind::ExternalRegistration),
        1
    );
}

struct PanickingSource;

unsafe impl Source for PanickingSource {
    type Event = ();

    fn descriptor(&self) -> SourceDescriptor {
        SourceDescriptor::new(TEST_SOURCE_KIND, 3, SourceDriverKind::Send, Arc::from([]))
    }

    fn activate(
        self,
        _activation: SourceActivation,
    ) -> Result<SourceActivationReceipt, SourceActivationError> {
        panic!("source activation panic")
    }

    fn decode(_payload: Arc<[u8]>) -> Result<Self::Event, SourceDecodeError> {
        Ok(())
    }
}

#[test]
fn activation_panic_poisoning_cannot_reap_the_external_registration_blocker() {
    let mut app = application_with_execution_ports(
        Arc::new(TestDispatcher::default()),
        Arc::new(RetainedSpawner::default()),
    );
    let entity = app.new_entity(SubscriptionState::default()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();

    let panic = catch_unwind(AssertUnwindSafe(|| {
        entity
            .update(&mut app, |_state, cx| {
                let _ = cx.subscribe(
                    "panicking activation",
                    PanickingSource,
                    |_state, (), _cx| {},
                );
            })
            .unwrap();
    }));

    assert!(panic.is_err());
    assert_eq!(
        app.owner_state(origin.owner()).unwrap(),
        OwnerState::Poisoned
    );
    assert!(matches!(
        app.restart_reason(),
        Some(RuntimeRestartReason::SubscriptionDriverFailed { owner, .. })
            if owner == origin.owner()
    ));
    assert_eq!(
        app.census()
            .count(origin, CodeCarrierKind::ExternalRegistration),
        1
    );
}

#[test]
fn decode_failure_closes_only_its_source_and_reaps_after_unregister_ack() {
    let spawner = RetainedSpawner::default();
    let mut app = application_with_execution_ports(
        Arc::new(TestDispatcher::default()),
        Arc::new(spawner.clone()),
    );
    let hub = TestSourceHub::default();
    let entity = app.new_entity(SubscriptionState::default()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();

    entity
        .update(&mut app, |state, cx| {
            state.subscription = Some(
                cx.subscribe("decode failure", hub.source(None), |state, value, _cx| {
                    state.values.push(value)
                })
                .unwrap(),
            );
        })
        .unwrap();
    hub.submit_payload(Arc::from([1_u8, 2, 3])).unwrap();

    assert!(app.poll_async_work());
    assert_eq!(spawner.poll_drivers(), [Poll::Ready(())]);
    assert!(app.poll_async_work());
    assert_eq!(
        app.census()
            .count(origin, CodeCarrierKind::ExternalRegistration),
        0
    );
    assert!(app.restart_reason().is_none());
}

#[test]
fn callback_panic_retains_accounting_and_the_first_restart_reason() {
    let mut app = application_with_execution_ports(
        Arc::new(TestDispatcher::default()),
        Arc::new(RetainedSpawner::default()),
    );
    let hub = TestSourceHub::default();
    let entity = app.new_entity(SubscriptionState::default()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();

    entity
        .update(&mut app, |state, cx| {
            state.subscription = Some(
                cx.subscribe(
                    "panicking callback",
                    hub.source(None),
                    |_state, _value, _cx| panic!("source callback panic"),
                )
                .unwrap(),
            );
        })
        .unwrap();
    let subscription = entity
        .read(&app, |state| state.subscription.as_ref().unwrap().id())
        .unwrap();
    hub.submit(1).unwrap();

    assert!(catch_unwind(AssertUnwindSafe(|| app.poll_async_work())).is_err());
    assert!(matches!(
        app.restart_reason(),
        Some(RuntimeRestartReason::SubscriptionCallbackPanicked {
            subscription: failed,
            ..
        }) if failed == subscription
    ));
    assert_eq!(
        app.census()
            .count(origin, CodeCarrierKind::ExternalRegistration),
        1
    );
}

thread_local! {
    static RETAINED_LOCAL_DRIVERS: RefCell<Vec<LocalDriver>> = const { RefCell::new(Vec::new()) };
}

struct RetainedLocalSpawner;

unsafe impl FutureSpawner for RetainedLocalSpawner {
    fn spawn_send(&self, driver: SendDriver) -> Result<(), FutureSpawnRejected<SendDriver>> {
        Err(FutureSpawnRejected::new(
            FutureSpawnRejectReason::Unsupported,
            driver,
        ))
    }

    fn reserve_local(&self) -> Result<LocalDriverPermit, FutureSpawnRejectReason> {
        Ok(unsafe {
            LocalDriverPermit::new(
                |driver| RETAINED_LOCAL_DRIVERS.with(|drivers| drivers.borrow_mut().push(driver)),
                || {},
            )
        })
    }

    fn begin_close(&self) -> Result<FutureDrain, FutureDrainClaimed> {
        Ok(Box::pin(std::future::ready(Ok(()))))
    }
}

fn poll_local_drivers() -> Vec<Poll<()>> {
    RETAINED_LOCAL_DRIVERS.with(|drivers| {
        let mut drivers = drivers.borrow_mut();
        let mut outcomes = Vec::with_capacity(drivers.len());
        drivers.retain_mut(|driver| {
            let mut cx = Context::from_waker(Waker::noop());
            let outcome = Pin::new(driver).poll(&mut cx);
            outcomes.push(outcome);
            outcome.is_pending()
        });
        outcomes
    })
}

#[derive(Clone, Default)]
struct LocalSourceHub {
    receiver: Rc<RefCell<Option<SourceReceiver>>>,
    unregisters: Rc<Cell<usize>>,
}

impl LocalSourceHub {
    fn submit(&self, value: &str) {
        self.receiver
            .borrow()
            .as_ref()
            .expect("the local source must be active")
            .submit(Arc::from(value.as_bytes()))
            .unwrap();
    }
}

struct LocalSource(LocalSourceHub);

unsafe impl Source for LocalSource {
    type Event = Rc<str>;

    fn descriptor(&self) -> SourceDescriptor {
        SourceDescriptor::new(TEST_SOURCE_KIND, 4, SourceDriverKind::Local, Arc::from([]))
    }

    fn activate(
        self,
        activation: SourceActivation,
    ) -> Result<SourceActivationReceipt, SourceActivationError> {
        let unregister_hub = self.0.clone();
        let activated = activation
            .into_local()?
            .submit_unregister(move || async move {
                unregister_hub.receiver.borrow_mut().take();
                unregister_hub
                    .unregisters
                    .set(unregister_hub.unregisters.get() + 1);
                Ok::<_, SubscriptionUnregisterError>(())
            })?;
        assert!(
            self.0
                .receiver
                .borrow_mut()
                .replace(activated.receiver())
                .is_none()
        );
        Ok(activated.finish())
    }

    fn decode(payload: Arc<[u8]>) -> Result<Self::Event, SourceDecodeError> {
        String::from_utf8(payload.to_vec())
            .map(Rc::<str>::from)
            .map_err(|_| SourceDecodeError::new("expected UTF-8"))
    }
}

#[derive(Default)]
struct LocalSubscriptionState {
    values: Vec<Rc<str>>,
    subscription: Option<Subscription>,
}

#[test]
fn local_source_and_non_send_event_remain_on_the_application_thread() {
    let mut app = application_with_execution_ports(
        Arc::new(TestDispatcher::default()),
        Arc::new(RetainedLocalSpawner),
    );
    let hub = LocalSourceHub::default();
    let entity = app.new_entity(LocalSubscriptionState::default()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let application_thread = std::thread::current().id();

    entity
        .update(&mut app, |state, cx| {
            state.subscription = Some(
                cx.subscribe(
                    "local source",
                    LocalSource(hub.clone()),
                    move |state, value, _cx| {
                        assert_eq!(std::thread::current().id(), application_thread);
                        state.values.push(value);
                    },
                )
                .unwrap(),
            );
        })
        .unwrap();
    assert_eq!(poll_local_drivers(), [Poll::Pending]);
    hub.submit("local event");

    assert!(app.poll_async_work());
    assert_eq!(
        entity
            .read(&app, |state| state.values[0].to_string())
            .unwrap(),
        "local event"
    );

    entity
        .update(&mut app, |state, _cx| {
            state.subscription.take();
        })
        .unwrap();
    assert_eq!(poll_local_drivers(), [Poll::Ready(())]);
    assert!(app.poll_async_work());
    assert_eq!(hub.unregisters.get(), 1);
    assert_eq!(
        app.census()
            .count(origin, CodeCarrierKind::ExternalRegistration),
        0
    );
}

#[test]
fn a_hot_source_cannot_starve_a_cold_source_within_one_fixed_point() {
    let spawner = RetainedSpawner::default();
    let mut app =
        application_with_execution_ports(Arc::new(TestDispatcher::default()), Arc::new(spawner));
    let hot_hub = TestSourceHub::default();
    let cold_hub = TestSourceHub::default();
    let hot = app.new_entity(SubscriptionState::default()).unwrap();
    let cold = app.new_entity(SubscriptionState::default()).unwrap();

    hot.update(&mut app, |state, cx| {
        state.subscription = Some(
            cx.subscribe("hot source", hot_hub.source(None), |state, value, _cx| {
                state.values.push(value)
            })
            .unwrap(),
        );
    })
    .unwrap();
    cold.update(&mut app, |state, cx| {
        state.subscription = Some(
            cx.subscribe("cold source", cold_hub.source(None), |state, value, _cx| {
                state.values.push(value)
            })
            .unwrap(),
        );
    })
    .unwrap();

    for value in 0..32 {
        hot_hub.submit(value).unwrap();
    }
    cold_hub.submit(999).unwrap();

    assert!(app.poll_async_work());
    assert_eq!(hot.read(&app, |state| state.values.clone()).unwrap(), [0]);
    assert_eq!(
        cold.read(&app, |state| state.values.clone()).unwrap(),
        [999]
    );
}

#[test]
fn final_entity_release_waits_for_source_unregister_ack_before_owner_reap() {
    let spawner = RetainedSpawner::default();
    let mut app = application_with_execution_ports(
        Arc::new(TestDispatcher::default()),
        Arc::new(spawner.clone()),
    );
    let hub = TestSourceHub::default();
    let entity = app.new_entity(SubscriptionState::default()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();

    entity
        .update(&mut app, |state, cx| {
            state.subscription = Some(
                cx.subscribe(
                    "owner-bound source",
                    hub.source(None),
                    |state, value, _cx| state.values.push(value),
                )
                .unwrap(),
            );
        })
        .unwrap();
    assert_eq!(spawner.poll_drivers(), [Poll::Pending]);

    drop(entity);
    assert!(hub.submit(1).is_err());
    assert_eq!(
        app.owner_state(origin.owner()).unwrap(),
        OwnerState::Closing
    );
    assert_eq!(spawner.poll_drivers(), [Poll::Ready(())]);
    assert!(app.poll_async_work());

    assert_eq!(hub.unregisters.load(Ordering::SeqCst), 1);
    assert!(app.owner_state(origin.owner()).is_err());
    assert_eq!(
        app.census()
            .count(origin, CodeCarrierKind::ExternalRegistration),
        0
    );
}
