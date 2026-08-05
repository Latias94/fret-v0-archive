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
    AsyncWorkState, DispatchPriority, FutureDrain, FutureDrainClaimed, FutureSpawnRejectReason,
    FutureSpawnRejected, FutureSpawner, LocalDriver, LocalDriverPermit, Runnable, SendDriver,
    SendDriverPermit,
};
use fret_runtime::owner::OwnerState;
use fret_runtime::restart::RuntimeRestartReason;
use fret_runtime::subscription::source::{
    Source, SourceActivation, SourceActivationError, SourceActivationReceipt, SourceCodec,
    SourceDecodeError, SourceDriverKind, SourceFailurePhase, SourceFailureTarget, SourceKindId,
    SourceReceiver, SourceSubmitError, SourceSubmitErrorKind, byte_channel,
};
use fret_runtime::subscription::{Subscription, SubscriptionUnregisterError};
use fret_runtime::task::Task;
use fret_runtime::{
    ContributionId, Dispatcher, ExecCapabilities, ExtensionContributionKind, ExtensionId,
    ExtensionManifest, ExtensionRegistrar, ExtensionVersion,
};

const TEST_SOURCE_KIND: SourceKindId =
    SourceKindId::from_u128(0xa689_95a2_3df1_42ef_b006_e567_1fab_f211);
const PANICKING_DECODE_SOURCE_KIND: SourceKindId =
    SourceKindId::from_u128(0x1f44_c59a_72ac_4c5b_9221_1cbc_6970_766d);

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

    fn source_with_unregister_error(&self) -> DecodeThenUnregisterFailureSource {
        DecodeThenUnregisterFailureSource { hub: self.clone() }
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

impl SourceCodec for TestSource {
    type Event = u32;
    const KIND: SourceKindId = TEST_SOURCE_KIND;
    const SCHEMA: u32 = 1;

    fn decode(payload: Arc<[u8]>) -> Result<Self::Event, SourceDecodeError> {
        let bytes: [u8; 4] = payload
            .as_ref()
            .try_into()
            .map_err(|_| SourceDecodeError::new("expected one canonical u32 payload"))?;
        Ok(u32::from_be_bytes(bytes))
    }
}

unsafe impl Source for TestSource {
    fn driver_kind(&self) -> SourceDriverKind {
        SourceDriverKind::Send
    }

    fn canonical_config(&self) -> Arc<[u8]> {
        Arc::from([])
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
}

struct PanickingDecodeSource(TestSource);

impl SourceCodec for PanickingDecodeSource {
    type Event = u32;
    const KIND: SourceKindId = PANICKING_DECODE_SOURCE_KIND;
    const SCHEMA: u32 = 1;

    fn decode(_payload: Arc<[u8]>) -> Result<Self::Event, SourceDecodeError> {
        panic!("Extension source decoder panic")
    }
}

// SAFETY: this test adapter delegates activation and canonical configuration to TestSource; only
// its main-thread decoder behavior differs so panic attribution can be exercised.
unsafe impl Source for PanickingDecodeSource {
    fn driver_kind(&self) -> SourceDriverKind {
        self.0.driver_kind()
    }

    fn canonical_config(&self) -> Arc<[u8]> {
        self.0.canonical_config()
    }

    fn activate(
        self,
        activation: SourceActivation,
    ) -> Result<SourceActivationReceipt, SourceActivationError> {
        self.0.activate(activation)
    }
}

struct DecodeThenUnregisterFailureSource {
    hub: TestSourceHub,
}

impl SourceCodec for DecodeThenUnregisterFailureSource {
    type Event = u32;
    const KIND: SourceKindId = TEST_SOURCE_KIND;
    const SCHEMA: u32 = 1;

    fn decode(payload: Arc<[u8]>) -> Result<Self::Event, SourceDecodeError> {
        TestSource::decode(payload)
    }
}

// SAFETY: this test adapter shares TestSource's canonical decoder and configuration, submits its
// unregister driver before publishing ingress, and removes the exact receiver during unregister.
unsafe impl Source for DecodeThenUnregisterFailureSource {
    fn driver_kind(&self) -> SourceDriverKind {
        SourceDriverKind::Send
    }

    fn canonical_config(&self) -> Arc<[u8]> {
        Arc::from([])
    }

    fn activate(
        self,
        activation: SourceActivation,
    ) -> Result<SourceActivationReceipt, SourceActivationError> {
        let hub = self.hub;
        let unregister_hub = hub.clone();
        let activated = activation
            .into_send()?
            .submit_unregister(move || async move {
                unregister_hub.receiver.lock().unwrap().take();
                unregister_hub.unregisters.fetch_add(1, Ordering::SeqCst);
                Err(SubscriptionUnregisterError::new("watcher refused to stop"))
            })?;
        assert!(
            hub.receiver
                .lock()
                .unwrap()
                .replace(activated.receiver())
                .is_none()
        );
        Ok(activated.finish())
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
    assert!(app.poll_async_work().made_progress());
    assert_eq!(
        entity.read(&app, |state| state.values.clone()).unwrap(),
        [1]
    );

    hub.submit(2).unwrap();
    hub.submit(3).unwrap();
    assert!(app.poll_async_work().made_progress());
    assert_eq!(
        entity.read(&app, |state| state.values.clone()).unwrap(),
        [1, 2, 3]
    );
    assert!(!app.poll_async_work().made_progress());

    entity
        .update(&mut app, |state, _cx| {
            state.subscription.take();
        })
        .unwrap();
    let rejected = hub.submit(4).unwrap_err();
    assert_eq!(rejected.kind(), SourceSubmitErrorKind::Closed);
    assert_eq!(rejected.into_payload().as_ref(), 4_u32.to_be_bytes());
    assert_eq!(spawner.poll_drivers(), [Poll::Ready(())]);
    assert!(app.poll_async_work().made_progress());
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

    assert!(app.poll_async_work().made_progress());
    assert_eq!(
        entity.read(&app, |state| state.values.clone()).unwrap(),
        [10]
    );
    assert_eq!(spawner.poll_drivers(), [Poll::Ready(())]);
    assert!(app.poll_async_work().made_progress());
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

    assert!(app.poll_async_work().made_progress());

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

impl SourceCodec for FailingSource {
    type Event = ();
    const KIND: SourceKindId = TEST_SOURCE_KIND;
    const SCHEMA: u32 = 2;

    fn decode(_payload: Arc<[u8]>) -> Result<Self::Event, SourceDecodeError> {
        Ok(())
    }
}

unsafe impl Source for FailingSource {
    fn driver_kind(&self) -> SourceDriverKind {
        SourceDriverKind::Send
    }

    fn canonical_config(&self) -> Arc<[u8]> {
        Arc::from([])
    }

    fn activate(
        self,
        _activation: SourceActivation,
    ) -> Result<SourceActivationReceipt, SourceActivationError> {
        Err(SourceActivationError::new("not installed"))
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
    let diagnostics = app.source_failure_diagnostics();
    assert!(diagnostics.live().is_empty());
    assert_eq!(diagnostics.recent().len(), 1);
    let diagnostic = &diagnostics.recent()[0];
    assert_eq!(diagnostic.origin(), origin);
    assert_eq!(diagnostic.descriptor().kind(), TEST_SOURCE_KIND);
    assert_eq!(diagnostic.descriptor().schema(), 2);
    assert_eq!(diagnostic.descriptor().canonical_config_len(), 0);
    assert_eq!(diagnostic.failure().phase(), SourceFailurePhase::Activation);
    assert_eq!(diagnostic.failure().message(), "not installed");
    assert!(matches!(
        diagnostic.target(),
        SourceFailureTarget::Entity { entity: target, label }
            if *target == entity.id() && label.as_ref() == "failing source"
    ));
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
    assert!(app.poll_async_work().made_progress());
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

impl SourceCodec for PanickingSource {
    type Event = ();
    const KIND: SourceKindId = TEST_SOURCE_KIND;
    const SCHEMA: u32 = 3;

    fn decode(_payload: Arc<[u8]>) -> Result<Self::Event, SourceDecodeError> {
        Ok(())
    }
}

unsafe impl Source for PanickingSource {
    fn driver_kind(&self) -> SourceDriverKind {
        SourceDriverKind::Send
    }

    fn canonical_config(&self) -> Arc<[u8]> {
        Arc::from([])
    }

    fn activate(
        self,
        _activation: SourceActivation,
    ) -> Result<SourceActivationReceipt, SourceActivationError> {
        panic!("source activation panic")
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

    assert!(app.poll_async_work().made_progress());
    assert_eq!(spawner.poll_drivers(), [Poll::Ready(())]);
    assert!(app.poll_async_work().made_progress());
    assert_eq!(
        app.census()
            .count(origin, CodeCarrierKind::ExternalRegistration),
        0
    );
    assert!(app.restart_reason().is_none());
    let diagnostics = app.source_failure_diagnostics();
    assert!(diagnostics.live().is_empty());
    assert_eq!(diagnostics.recent().len(), 1);
    assert_eq!(
        diagnostics.recent()[0].failure().phase(),
        SourceFailurePhase::Decode
    );
    assert_eq!(
        diagnostics.recent()[0].failure().message(),
        "expected one canonical u32 payload"
    );
}

#[test]
fn unregister_failure_replaces_decode_failure_in_the_live_source_diagnostic() {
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
                    "decode then unregister failure",
                    hub.source_with_unregister_error(),
                    |state, value, _cx| state.values.push(value),
                )
                .unwrap(),
            );
        })
        .unwrap();
    hub.submit_payload(Arc::from([1_u8, 2, 3])).unwrap();

    assert!(app.poll_async_work().made_progress());
    assert_eq!(spawner.poll_drivers(), [Poll::Ready(())]);
    assert!(app.poll_async_work().made_progress());

    let diagnostics = app.source_failure_diagnostics();
    assert_eq!(diagnostics.live().len(), 1);
    assert!(diagnostics.recent().is_empty());
    let failure = diagnostics.live()[0].failure();
    assert_eq!(failure.phase(), SourceFailurePhase::Unregister);
    assert_eq!(failure.message(), "watcher refused to stop");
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

impl SourceCodec for LocalSource {
    type Event = Rc<str>;
    const KIND: SourceKindId = TEST_SOURCE_KIND;
    const SCHEMA: u32 = 4;

    fn decode(payload: Arc<[u8]>) -> Result<Self::Event, SourceDecodeError> {
        String::from_utf8(payload.to_vec())
            .map(Rc::<str>::from)
            .map_err(|_| SourceDecodeError::new("expected UTF-8"))
    }
}

unsafe impl Source for LocalSource {
    fn driver_kind(&self) -> SourceDriverKind {
        SourceDriverKind::Local
    }

    fn canonical_config(&self) -> Arc<[u8]> {
        Arc::from([])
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

    assert!(app.poll_async_work().made_progress());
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
    assert!(app.poll_async_work().made_progress());
    assert_eq!(hub.unregisters.get(), 1);
    assert_eq!(
        app.census()
            .count(origin, CodeCarrierKind::ExternalRegistration),
        0
    );
}

#[derive(Default)]
struct ByteChannelState {
    values: Vec<Arc<[u8]>>,
    subscription: Option<Subscription>,
}

#[test]
fn safe_byte_channel_rejects_unaccounted_and_late_events() {
    fn assert_send_sync<T: Send + Sync>() {}

    let dispatcher = TestDispatcher::default();
    let spawner = RetainedSpawner::default();
    let mut app =
        application_with_execution_ports(Arc::new(dispatcher.clone()), Arc::new(spawner.clone()));
    let (sender, source) = byte_channel();
    assert_send_sync::<fret_runtime::subscription::source::ByteChannelSender>();

    let rejected = sender.try_send([0_u8]).unwrap_err();
    assert_eq!(rejected.kind(), SourceSubmitErrorKind::Inactive);
    assert_eq!(rejected.into_payload().as_ref(), [0]);

    let entity = app.new_entity(ByteChannelState::default()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    entity
        .update(&mut app, |state, cx| {
            state.subscription = Some(
                cx.subscribe("safe byte channel", source, |state, value, _cx| {
                    state.values.push(value)
                })
                .unwrap(),
            );
        })
        .unwrap();
    assert_eq!(spawner.poll_drivers(), [Poll::Pending]);

    let producer = sender.clone();
    std::thread::spawn(move || producer.try_send([1_u8, 2, 3]))
        .join()
        .unwrap()
        .unwrap();
    assert_eq!(dispatcher.wakes.load(Ordering::SeqCst), 1);
    assert!(app.poll_async_work().made_progress());
    assert_eq!(
        entity
            .read(&app, |state| state.values.clone())
            .unwrap()
            .as_slice(),
        [Arc::<[u8]>::from([1_u8, 2, 3])]
    );

    entity
        .update(&mut app, |state, _cx| {
            state.subscription.take();
        })
        .unwrap();
    let rejected = sender.try_send([4_u8]).unwrap_err();
    assert_eq!(rejected.kind(), SourceSubmitErrorKind::Closed);
    assert_eq!(rejected.into_payload().as_ref(), [4]);
    assert_eq!(spawner.poll_drivers(), [Poll::Ready(())]);
    assert!(app.poll_async_work().made_progress());
    assert_eq!(
        app.census()
            .count(origin, CodeCarrierKind::ExternalRegistration),
        0
    );
}

#[test]
fn extension_session_retains_a_dropped_subscription_handle_until_uninstall() {
    let dispatcher = TestDispatcher::default();
    let spawner = RetainedSpawner::default();
    let mut app =
        application_with_execution_ports(Arc::new(dispatcher.clone()), Arc::new(spawner.clone()));
    let extension = ExtensionId::from_u128(0x7c10_03b3_2c2e_4ddb_8dc4_15b0_d92e_3570);
    let contribution = ContributionId::from_u128(0x7c10_03b3_2c2e_4ddb_8dc4_15b0_d92e_3571);
    let mut registrar = ExtensionRegistrar::new(ExtensionManifest::new(
        extension,
        "retained-subscription-extension",
        ExtensionVersion::new(1, 0, 0),
    ))
    .unwrap();
    registrar
        .declare_owned_capability(contribution, ExtensionContributionKind::Subscription)
        .unwrap();
    let mut commit = app.install_extension(registrar.finish()).unwrap();
    let activation = commit.take_activation(extension).unwrap();
    let (sender, source) = byte_channel();
    let values = Rc::new(RefCell::new(Vec::<Arc<[u8]>>::new()));
    let observed = values.clone();
    let subscription = app
        .activate_extension(activation, |cx| {
            cx.register_subscription(
                contribution,
                "retained extension byte channel",
                source,
                move |payload| observed.borrow_mut().push(payload),
            )
        })
        .unwrap();
    assert_eq!(spawner.poll_drivers(), [Poll::Pending]);

    drop(subscription);
    sender.try_send([1_u8, 2, 3]).unwrap();
    assert!(app.poll_async_work().made_progress());
    assert_eq!(values.borrow().as_slice(), [Arc::<[u8]>::from([1, 2, 3])]);

    let mut transaction = app.begin_uninstall_extension(extension).unwrap();
    assert!(matches!(
        app.poll_extension_transaction(&mut transaction),
        Poll::Pending
    ));
    assert_eq!(spawner.poll_drivers(), [Poll::Ready(())]);
    assert!(app.poll_async_work().made_progress());
    let commit = match app.poll_extension_transaction(&mut transaction) {
        Poll::Ready(Ok(commit)) => commit,
        other => panic!("exited Extension source must allow exact uninstall: {other:?}"),
    };
    assert_eq!(commit.removed(), &[extension]);
    let rejected = sender.try_send([4_u8]).unwrap_err();
    assert_eq!(rejected.kind(), SourceSubmitErrorKind::Closed);
    assert_eq!(values.borrow().as_slice(), [Arc::<[u8]>::from([1, 2, 3])]);
    assert!(app.restart_reason().is_none());
}

#[test]
fn extension_subscription_decode_failure_is_attributed_and_reaped() {
    let spawner = RetainedSpawner::default();
    let mut app = application_with_execution_ports(
        Arc::new(TestDispatcher::default()),
        Arc::new(spawner.clone()),
    );
    let extension = ExtensionId::from_u128(0x7c10_03b3_2c2e_4ddb_8dc4_15b0_d92e_3572);
    let contribution = ContributionId::from_u128(0x7c10_03b3_2c2e_4ddb_8dc4_15b0_d92e_3573);
    let mut registrar = ExtensionRegistrar::new(ExtensionManifest::new(
        extension,
        "failing-subscription-extension",
        ExtensionVersion::new(1, 0, 0),
    ))
    .unwrap();
    registrar
        .declare_owned_capability(contribution, ExtensionContributionKind::Subscription)
        .unwrap();
    let mut commit = app.install_extension(registrar.finish()).unwrap();
    let activation = commit.take_activation(extension).unwrap();
    let owner = activation.owner();
    let hub = TestSourceHub::default();
    let subscription = app
        .activate_extension(activation, |cx| {
            cx.register_subscription(
                contribution,
                "failing Extension source",
                hub.source(None),
                |_value| {},
            )
        })
        .unwrap();
    hub.submit_payload(Arc::from([1_u8, 2, 3])).unwrap();

    assert!(app.poll_async_work().made_progress());
    assert_eq!(spawner.poll_drivers(), [Poll::Ready(())]);
    assert!(app.poll_async_work().made_progress());
    assert_eq!(app.census().owner_total(owner), 0);
    assert!(app.restart_reason().is_none());
    let diagnostics = app.source_failure_diagnostics();
    assert!(diagnostics.live().is_empty());
    assert_eq!(diagnostics.recent().len(), 1);
    let diagnostic = &diagnostics.recent()[0];
    assert_eq!(diagnostic.failure().phase(), SourceFailurePhase::Decode);
    assert_eq!(
        diagnostic.failure().message(),
        "expected one canonical u32 payload"
    );
    assert!(matches!(
        diagnostic.target(),
        SourceFailureTarget::Extension {
            extension: actual_extension,
            contribution: actual_contribution,
            label,
        } if *actual_extension == extension
            && *actual_contribution == contribution
            && label.as_ref() == "failing Extension source"
    ));
    drop(subscription);
}

#[test]
fn extension_subscription_decode_panic_preserves_exact_attribution_and_blockers() {
    let mut app = application_with_execution_ports(
        Arc::new(TestDispatcher::default()),
        Arc::new(RetainedSpawner::default()),
    );
    let extension = ExtensionId::from_u128(0x7c10_03b3_2c2e_4ddb_8dc4_15b0_d92e_3576);
    let contribution = ContributionId::from_u128(0x7c10_03b3_2c2e_4ddb_8dc4_15b0_d92e_3577);
    let mut registrar = ExtensionRegistrar::new(ExtensionManifest::new(
        extension,
        "decode-panicking-subscription-extension",
        ExtensionVersion::new(1, 0, 0),
    ))
    .unwrap();
    registrar
        .declare_owned_capability(contribution, ExtensionContributionKind::Subscription)
        .unwrap();
    let mut commit = app.install_extension(registrar.finish()).unwrap();
    let activation = commit.take_activation(extension).unwrap();
    let owner = activation.owner();
    let hub = TestSourceHub::default();
    let subscription = app
        .activate_extension(activation, |cx| {
            cx.register_subscription(
                contribution,
                "decode-panicking Extension source",
                PanickingDecodeSource(hub.source(None)),
                |_value| {},
            )
        })
        .unwrap();
    let subscription_id = subscription.id();
    hub.submit(1).unwrap();

    assert!(catch_unwind(AssertUnwindSafe(|| app.poll_async_work())).is_err());
    assert!(matches!(
        app.restart_reason(),
        Some(RuntimeRestartReason::SubscriptionCallbackPanicked {
            owner: actual_owner,
            subscription: actual_subscription,
        }) if actual_owner == owner && actual_subscription == subscription_id
    ));
    let diagnostics = app.source_failure_diagnostics();
    assert!(diagnostics.recent().is_empty());
    assert_eq!(diagnostics.live().len(), 1);
    let diagnostic = &diagnostics.live()[0];
    assert_eq!(diagnostic.subscription(), subscription_id);
    assert_eq!(diagnostic.failure().phase(), SourceFailurePhase::Decode);
    assert_eq!(
        diagnostic.failure().message(),
        "the Extension source decoder panicked"
    );
    assert!(matches!(
        diagnostic.target(),
        SourceFailureTarget::Extension {
            extension: actual_extension,
            contribution: actual_contribution,
            label,
        } if *actual_extension == extension
            && *actual_contribution == contribution
            && label.as_ref() == "decode-panicking Extension source"
    ));
    assert_eq!(
        app.census().owner_total(owner),
        2,
        "the failed source route and captured decoder execution remain fenced"
    );
}

#[test]
fn extension_subscription_callback_panic_preserves_exact_attribution_and_blockers() {
    let mut app = application_with_execution_ports(
        Arc::new(TestDispatcher::default()),
        Arc::new(RetainedSpawner::default()),
    );
    let extension = ExtensionId::from_u128(0x7c10_03b3_2c2e_4ddb_8dc4_15b0_d92e_3574);
    let contribution = ContributionId::from_u128(0x7c10_03b3_2c2e_4ddb_8dc4_15b0_d92e_3575);
    let mut registrar = ExtensionRegistrar::new(ExtensionManifest::new(
        extension,
        "panicking-subscription-extension",
        ExtensionVersion::new(1, 0, 0),
    ))
    .unwrap();
    registrar
        .declare_owned_capability(contribution, ExtensionContributionKind::Subscription)
        .unwrap();
    let mut commit = app.install_extension(registrar.finish()).unwrap();
    let activation = commit.take_activation(extension).unwrap();
    let owner = activation.owner();
    let hub = TestSourceHub::default();
    let subscription = app
        .activate_extension(activation, |cx| {
            cx.register_subscription(
                contribution,
                "panicking Extension source",
                hub.source(None),
                |_value| panic!("Extension source callback panic"),
            )
        })
        .unwrap();
    let subscription_id = subscription.id();
    hub.submit(1).unwrap();

    assert!(catch_unwind(AssertUnwindSafe(|| app.poll_async_work())).is_err());
    assert!(matches!(
        app.restart_reason(),
        Some(RuntimeRestartReason::SubscriptionCallbackPanicked {
            owner: actual_owner,
            subscription: actual_subscription,
        }) if actual_owner == owner && actual_subscription == subscription_id
    ));
    let diagnostics = app.source_failure_diagnostics();
    assert!(diagnostics.recent().is_empty());
    assert_eq!(diagnostics.live().len(), 1);
    let diagnostic = &diagnostics.live()[0];
    assert_eq!(diagnostic.subscription(), subscription_id);
    assert_eq!(diagnostic.failure().phase(), SourceFailurePhase::Callback);
    assert_eq!(
        diagnostic.failure().message(),
        "the Extension source callback panicked"
    );
    assert!(matches!(
        diagnostic.target(),
        SourceFailureTarget::Extension {
            extension: actual_extension,
            contribution: actual_contribution,
            label,
        } if *actual_extension == extension
            && *actual_contribution == contribution
            && label.as_ref() == "panicking Extension source"
    ));
    assert_eq!(
        app.census().owner_total(owner),
        2,
        "the failed source route and captured callback execution remain fenced"
    );
    let census = app.check_epoch_empty(app.code_epoch()).unwrap_err();
    assert_eq!(
        census
            .blockers()
            .iter()
            .filter(|blocker| {
                blocker.owner() == owner && blocker.kind() == CodeCarrierKind::ExternalRegistration
            })
            .count(),
        1,
    );
    assert_eq!(
        census
            .blockers()
            .iter()
            .filter(|blocker| {
                blocker.owner() == owner && blocker.kind() == CodeCarrierKind::ActiveExecution
            })
            .count(),
        1,
    );
}

#[test]
fn safe_byte_channel_uses_the_runtime_per_source_capacity() {
    let spawner = RetainedSpawner::default();
    let mut app = application_with_execution_ports(
        Arc::new(TestDispatcher::default()),
        Arc::new(spawner.clone()),
    );
    let (sender, source) = byte_channel();
    let entity = app.new_entity(ByteChannelState::default()).unwrap();
    entity
        .update(&mut app, |state, cx| {
            state.subscription = Some(
                cx.subscribe("bounded byte channel", source, |_state, _value, _cx| {})
                    .unwrap(),
            );
        })
        .unwrap();
    assert_eq!(spawner.poll_drivers(), [Poll::Pending]);

    for _ in 0..1024 {
        sender.try_send([]).unwrap();
    }
    let rejected = sender.try_send([9_u8]).unwrap_err();
    assert_eq!(
        rejected.kind(),
        SourceSubmitErrorKind::Full { capacity: 1024 }
    );
    assert_eq!(rejected.into_payload().as_ref(), [9]);

    entity
        .update(&mut app, |state, _cx| {
            state.subscription.take();
        })
        .unwrap();
    assert_eq!(spawner.poll_drivers(), [Poll::Ready(())]);
    assert!(app.poll_async_work().made_progress());
}

#[test]
fn safe_byte_channel_closes_when_the_executor_drops_its_reserved_driver() {
    let mut app = application_with_execution_ports(
        Arc::new(TestDispatcher::default()),
        Arc::new(DroppingReservedDriverSpawner),
    );
    let (sender, source) = byte_channel();
    let entity = app.new_entity(ByteChannelState::default()).unwrap();

    entity
        .update(&mut app, |_state, cx| {
            assert!(matches!(
                cx.subscribe("dropped byte channel", source, |_state, _value, _cx| {}),
                Err(fret_runtime::subscription::SubscriptionError::Activation(_))
            ));
        })
        .unwrap();

    let rejected = sender.try_send([7_u8]).unwrap_err();
    assert_eq!(rejected.kind(), SourceSubmitErrorKind::Closed);
    assert_eq!(rejected.into_payload().as_ref(), [7]);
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

    let poll = app.poll_async_work();
    assert_eq!(poll.state(), AsyncWorkState::Progress);
    assert_eq!(poll.counts().source_events(), 33);
    assert_eq!(poll.counts().task_completions(), 0);
    assert!(!poll.needs_repoll());
    assert_eq!(
        hot.read(&app, |state| state.values.clone()).unwrap(),
        (0..32).collect::<Vec<_>>()
    );
    assert_eq!(
        cold.read(&app, |state| state.values.clone()).unwrap(),
        [999]
    );
}

#[derive(Default)]
struct MixedAsyncBoundaryState {
    tasks: Vec<Task>,
    subscription: Option<Subscription>,
    task_completions: usize,
    source_events: usize,
}

#[test]
fn shared_async_boundary_budget_is_fair_between_tasks_and_sources() {
    const ITEMS_PER_LANE: usize = 600;

    let spawner = RetainedSpawner::default();
    let mut app = application_with_execution_ports(
        Arc::new(TestDispatcher::default()),
        Arc::new(spawner.clone()),
    );
    let (sender, source) = byte_channel();
    let entity = app.new_entity(MixedAsyncBoundaryState::default()).unwrap();

    entity
        .update(&mut app, |state, cx| {
            for _ in 0..ITEMS_PER_LANE {
                state.tasks.push(
                    cx.task("mixed boundary task", async {}, |state, (), _cx| {
                        state.task_completions += 1
                    })
                    .unwrap(),
                );
            }
            state.subscription = Some(
                cx.subscribe("mixed boundary source", source, |state, _payload, _cx| {
                    state.source_events += 1;
                })
                .unwrap(),
            );
        })
        .unwrap();
    let outcomes = spawner.poll_drivers();
    assert_eq!(
        outcomes.iter().filter(|outcome| outcome.is_ready()).count(),
        ITEMS_PER_LANE
    );
    assert_eq!(
        outcomes
            .iter()
            .filter(|outcome| outcome.is_pending())
            .count(),
        1
    );
    for _ in 0..ITEMS_PER_LANE {
        sender.try_send([]).unwrap();
    }

    let first = app.poll_async_work();
    assert_eq!(first.state(), AsyncWorkState::Yielded);
    assert_eq!(first.counts().task_completions(), 512);
    assert_eq!(first.counts().source_events(), 512);
    assert_eq!(first.counts().callbacks(), 1024);
    assert!(first.needs_repoll());
    assert_eq!(
        entity
            .read(&app, |state| (state.task_completions, state.source_events))
            .unwrap(),
        (512, 512)
    );

    let second = app.poll_async_work();
    assert_eq!(second.state(), AsyncWorkState::Progress);
    assert_eq!(second.counts().task_completions(), 88);
    assert_eq!(second.counts().source_events(), 88);
    assert!(!second.needs_repoll());
    assert_eq!(
        entity
            .read(&app, |state| (state.task_completions, state.source_events))
            .unwrap(),
        (ITEMS_PER_LANE, ITEMS_PER_LANE)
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
    assert!(app.poll_async_work().made_progress());

    assert_eq!(hub.unregisters.load(Ordering::SeqCst), 1);
    assert!(app.owner_state(origin.owner()).is_err());
    assert_eq!(
        app.census()
            .count(origin, CodeCarrierKind::ExternalRegistration),
        0
    );
}
