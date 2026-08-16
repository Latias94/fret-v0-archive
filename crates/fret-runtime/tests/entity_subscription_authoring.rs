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
use fret_runtime::handler::{HandlerCategory, HandlerRoute, HandlerTarget};
use fret_runtime::owner::OwnerState;
use fret_runtime::restart::RuntimeRestartReason;
use fret_runtime::subscription::source::{
    Source, SourceActivation, SourceActivationError, SourceActivationReceipt, SourceCodec,
    SourceDecodeError, SourceDriverKind, SourceFailurePhase, SourceFailureTarget, SourceKindId,
    SourceReceiver, SourceSubmitError, SourceSubmitErrorKind, byte_channel,
};
use fret_runtime::subscription::{Subscription, SubscriptionError, SubscriptionUnregisterError};
use fret_runtime::task::Task;
use fret_runtime::{
    Application, Dispatcher, Entity, ExecCapabilities, Extension, ExtensionBuildError,
    ExtensionContributionKind, ExtensionFailure, ExtensionId, ExtensionManifest,
    ExtensionRegistrar, ExtensionVersion, LocalContributionKey, Resource, ResourceId,
    ResourceScopes,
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
fn extension_handler_entity_subscriptions_keep_execution_origin_and_both_close_fences() {
    let spawner = RetainedSpawner::default();
    let mut app = application_with_execution_ports(
        Arc::new(TestDispatcher::default()),
        Arc::new(spawner.clone()),
    );
    let first_hub = TestSourceHub::default();
    let second_hub = TestSourceHub::default();
    let first = app.new_entity(SubscriptionState::default()).unwrap();
    let second = app.new_entity(SubscriptionState::default()).unwrap();
    let first_origin = app.entity_origin(first.id()).unwrap();
    let extension = ExtensionId::from_u128(0x7c10_03b3_2c2e_4ddb_8dc4_15b0_d92e_3580);
    let contribution = LocalContributionKey::from_u128(0x7c10_03b3_2c2e_4ddb_8dc4_15b0_d92e_3581);
    let mut registrar = ExtensionRegistrar::new(ExtensionManifest::new(
        extension,
        "cross-origin-entity-subscription-extension",
        ExtensionVersion::new(1, 0, 0),
    ))
    .unwrap();
    registrar
        .declare_owned_handler(contribution, HandlerCategory::Event)
        .unwrap();
    let mut commit = app.install_extension(registrar.finish()).unwrap();
    let activation = commit.take_activation(extension).unwrap();
    let extension_owner = activation.owner();
    let route = HandlerRoute::new(HandlerCategory::Event, HandlerTarget::Application);
    let mut first_target = Some(first.clone());
    let mut second_target = Some(second.clone());
    let first_source = first_hub.source(None);
    let second_source = second_hub.source(None);
    let child_slot = Rc::new(RefCell::new(None::<Entity<u32>>));
    let callback_child_slot = Rc::clone(&child_slot);
    let mut first_source = Some(first_source);
    let mut second_source = Some(second_source);
    let handler = app
        .activate_extension(activation, |cx| {
            cx.register_handler(contribution, route, move |handler_cx| {
                let first_source = first_source
                    .take()
                    .expect("the first source installs exactly once");
                let second_source = second_source
                    .take()
                    .expect("the second source installs exactly once");
                let first_target = first_target
                    .take()
                    .expect("the first target binds exactly once");
                let second_target = second_target
                    .take()
                    .expect("the second target binds exactly once");
                let first_child_slot = Rc::clone(&callback_child_slot);
                handler_cx
                    .update(&first_target, move |state, update| {
                        state.subscription = Some(
                            update
                                .subscribe(
                                    "first cross-origin Entity source",
                                    first_source,
                                    move |state, value, update| {
                                        state.values.push(value);
                                        first_child_slot
                                            .borrow_mut()
                                            .replace(update.try_new_entity(value).unwrap());
                                    },
                                )
                                .unwrap(),
                        );
                    })
                    .unwrap();
                handler_cx
                    .update(&second_target, move |state, update| {
                        state.subscription = Some(
                            update
                                .subscribe(
                                    "second cross-origin Entity source",
                                    second_source,
                                    |state, value, _update| state.values.push(value),
                                )
                                .unwrap(),
                        );
                    })
                    .unwrap();
            })
        })
        .unwrap();

    assert_eq!(app.census().owner_total(extension_owner), 1);
    app.invoke_handler(handler, route).unwrap();
    assert_eq!(app.census().owner_total(extension_owner), 3);
    assert_eq!(spawner.poll_drivers(), [Poll::Pending, Poll::Pending]);

    first_hub.submit(11).unwrap();
    assert!(app.poll_async_work().made_progress());
    let child = child_slot.borrow_mut().take().unwrap();
    assert_eq!(child.read(&app, |value| *value).unwrap(), 11);
    let child_weak = child.downgrade();

    drop(first);
    assert!(first_hub.submit(12).is_err());
    let outcomes = spawner.poll_drivers();
    assert_eq!(
        outcomes.iter().filter(|outcome| outcome.is_ready()).count(),
        1
    );
    assert_eq!(
        outcomes
            .iter()
            .filter(|outcome| outcome.is_pending())
            .count(),
        1
    );
    assert!(app.poll_async_work().made_progress());
    assert!(app.owner_state(first_origin.owner()).is_err());
    assert_eq!(first_hub.unregisters.load(Ordering::SeqCst), 1);
    assert_eq!(app.census().owner_total(extension_owner), 2);

    second_hub.submit(22).unwrap();
    assert!(app.poll_async_work().made_progress());
    assert_eq!(
        second.read(&app, |state| state.values.clone()).unwrap(),
        [22]
    );

    second_hub.submit(23).unwrap();
    let mut transaction = app.begin_uninstall_extension(extension).unwrap();
    assert!(matches!(
        app.poll_extension_transaction(&mut transaction),
        Poll::Pending
    ));
    assert_eq!(spawner.poll_drivers(), [Poll::Ready(())]);
    assert!(app.poll_async_work().made_progress());
    let removed = match app.poll_extension_transaction(&mut transaction) {
        Poll::Ready(Ok(commit)) => commit,
        other => panic!("cross-origin source exit must allow exact uninstall: {other:?}"),
    };

    assert_eq!(removed.removed(), &[extension]);
    assert!(child_weak.upgrade().is_none());
    assert!(child.read(&app, |_| ()).is_err());
    assert_eq!(second_hub.unregisters.load(Ordering::SeqCst), 1);
    assert!(
        second
            .read(&app, |state| {
                state
                    .subscription
                    .as_ref()
                    .is_some_and(Subscription::is_cancel_requested)
            })
            .unwrap()
    );
    assert_eq!(
        second.read(&app, |state| state.values.clone()).unwrap(),
        [22],
        "queued source ingress cannot cross execution-owner close"
    );
    assert_eq!(app.census().owner_total(extension_owner), 0);
    assert!(app.restart_reason().is_none());
}

#[test]
fn unrelated_extension_domains_reject_entity_subscription_before_source_publication() {
    let spawner = RetainedSpawner::default();
    let mut app = application_with_execution_ports(
        Arc::new(TestDispatcher::default()),
        Arc::new(spawner.clone()),
    );
    let route = HandlerRoute::new(HandlerCategory::Event, HandlerTarget::Application);
    let target_extension = ExtensionId::from_u128(0x7c10_03b3_2c2e_4ddb_8dc4_15b0_d92e_3582);
    let target_local_key =
        LocalContributionKey::from_u128(0x7c10_03b3_2c2e_4ddb_8dc4_15b0_d92e_3583);
    let execution_extension = ExtensionId::from_u128(0x7c10_03b3_2c2e_4ddb_8dc4_15b0_d92e_3584);
    let execution_local_key =
        LocalContributionKey::from_u128(0x7c10_03b3_2c2e_4ddb_8dc4_15b0_d92e_3585);
    let seed = app.new_entity(()).unwrap();
    let target_slot = Rc::new(RefCell::new(None::<Entity<SubscriptionState>>));
    let created_target_slot = Rc::clone(&target_slot);
    let seed_target = seed.clone();
    let mut target_registrar = ExtensionRegistrar::new(ExtensionManifest::new(
        target_extension,
        "target-entity-extension",
        ExtensionVersion::new(1, 0, 0),
    ))
    .unwrap();
    target_registrar
        .declare_owned_handler(target_local_key, HandlerCategory::Event)
        .unwrap();
    let mut target_commit = app.install_extension(target_registrar.finish()).unwrap();
    let target_activation = target_commit.take_activation(target_extension).unwrap();
    let target_handler = app
        .activate_extension(target_activation, |cx| {
            cx.register_handler(target_local_key, route, move |handler_cx| {
                handler_cx
                    .update(&seed_target, |_seed, update| {
                        created_target_slot
                            .borrow_mut()
                            .replace(update.try_new_entity(SubscriptionState::default()).unwrap());
                    })
                    .unwrap();
            })
        })
        .unwrap();
    app.invoke_handler(target_handler, route).unwrap();
    let target = target_slot.borrow_mut().take().unwrap();

    let hub = TestSourceHub::default();
    let mut execution_registrar = ExtensionRegistrar::new(ExtensionManifest::new(
        execution_extension,
        "execution-source-extension",
        ExtensionVersion::new(1, 0, 0),
    ))
    .unwrap();
    execution_registrar
        .declare_owned_handler(execution_local_key, HandlerCategory::Event)
        .unwrap();
    let mut execution_commit = app.install_extension(execution_registrar.finish()).unwrap();
    let execution_activation = execution_commit
        .take_activation(execution_extension)
        .unwrap();
    let execution_owner = execution_activation.owner();
    let rejected_slot = Rc::new(RefCell::new(None::<SubscriptionError>));
    let observed_rejection = Rc::clone(&rejected_slot);
    let target_for_handler = target.clone();
    let mut source = Some(hub.source(None));
    let execution_handler = app
        .activate_extension(execution_activation, |cx| {
            cx.register_handler(execution_local_key, route, move |handler_cx| {
                let source = source
                    .take()
                    .expect("the rejected source is attempted once");
                let result = handler_cx
                    .update(&target_for_handler, |_state, update| {
                        update.subscribe(
                            "unrelated cross-origin Entity source",
                            source,
                            |_state, _value, _update| {},
                        )
                    })
                    .unwrap();
                observed_rejection.borrow_mut().replace(result.unwrap_err());
            })
        })
        .unwrap();

    assert_eq!(app.census().owner_total(execution_owner), 1);
    app.invoke_handler(execution_handler, route).unwrap();

    assert!(matches!(
        rejected_slot.borrow().as_ref(),
        Some(SubscriptionError::Entity(
            fret_runtime::entity::EntityError::IncomparableLifetimeDomains
        ))
    ));
    assert!(hub.receiver.lock().unwrap().is_none());
    assert_eq!(hub.unregisters.load(Ordering::SeqCst), 0);
    assert!(spawner.poll_drivers().is_empty());
    assert_eq!(app.census().owner_total(execution_owner), 1);
    assert!(target.read(&app, |_| ()).is_ok());
    assert!(app.restart_reason().is_none());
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

struct DropPanickingSource {
    drops: Rc<Cell<usize>>,
    message: &'static str,
}

struct DescriptorPanickingSource {
    drops: Rc<Cell<usize>>,
    drop_message: &'static str,
}

struct DropSignal(Rc<Cell<usize>>);

impl Drop for DropSignal {
    fn drop(&mut self) {
        self.0.set(self.0.get() + 1);
    }
}

struct PanicOnDrop(&'static str);

impl Drop for PanicOnDrop {
    fn drop(&mut self) {
        panic!("{}", self.0);
    }
}

struct CountedPanicOnDrop {
    drops: Rc<Cell<usize>>,
    message: &'static str,
}

impl Drop for CountedPanicOnDrop {
    fn drop(&mut self) {
        self.drops.set(self.drops.get() + 1);
        panic!("{}", self.message);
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

impl Drop for DropPanickingSource {
    fn drop(&mut self) {
        self.drops.set(self.drops.get() + 1);
        panic!("{}", self.message);
    }
}

impl SourceCodec for DropPanickingSource {
    type Event = ();
    const KIND: SourceKindId = TEST_SOURCE_KIND;
    const SCHEMA: u32 = 4;

    fn decode(_payload: Arc<[u8]>) -> Result<Self::Event, SourceDecodeError> {
        Ok(())
    }
}

unsafe impl Source for DropPanickingSource {
    fn driver_kind(&self) -> SourceDriverKind {
        SourceDriverKind::Send
    }

    fn canonical_config(&self) -> Arc<[u8]> {
        Arc::from(self.message.as_bytes())
    }

    fn activate(
        self,
        _activation: SourceActivation,
    ) -> Result<SourceActivationReceipt, SourceActivationError> {
        Err(SourceActivationError::new(
            "drop-panicking source should remain unactivated",
        ))
    }
}

impl Drop for DescriptorPanickingSource {
    fn drop(&mut self) {
        self.drops.set(self.drops.get() + 1);
        panic!("{}", self.drop_message);
    }
}

impl SourceCodec for DescriptorPanickingSource {
    type Event = ();
    const KIND: SourceKindId = SourceKindId::from_u128(0x7c10_03b3_2c2e_4ddb_8dc4_15b0_d92e_3595);
    const SCHEMA: u32 = 1;

    fn decode(_payload: Arc<[u8]>) -> Result<Self::Event, SourceDecodeError> {
        Ok(())
    }
}

unsafe impl Source for DescriptorPanickingSource {
    fn driver_kind(&self) -> SourceDriverKind {
        panic!("managed source descriptor panic");
    }

    fn canonical_config(&self) -> Arc<[u8]> {
        Arc::from([])
    }

    fn activate(
        self,
        _activation: SourceActivation,
    ) -> Result<SourceActivationReceipt, SourceActivationError> {
        unreachable!("a descriptor-panicking managed source cannot reach activation")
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
    let contribution = LocalContributionKey::from_u128(0x7c10_03b3_2c2e_4ddb_8dc4_15b0_d92e_3571);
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
fn managed_extension_builder_requires_every_declared_activation_recipe() {
    let extension = ExtensionId::from_u128(0x7c10_03b3_2c2e_4ddb_8dc4_15b0_d92e_3580);
    let contribution = LocalContributionKey::from_u128(0x7c10_03b3_2c2e_4ddb_8dc4_15b0_d92e_3581);
    let mut builder = Extension::builder(
        extension,
        "managed-builder-required-recipe",
        ExtensionVersion::new(1, 0, 0),
    )
    .unwrap();
    let slot = builder.subscription(contribution).unwrap();
    assert!(matches!(
        builder.subscription(contribution),
        Err(ExtensionBuildError::DuplicateLocalContributionKey {
            extension: actual_extension,
            local_key,
        }) if actual_extension == extension && local_key == contribution
    ));

    assert!(matches!(
        builder.finish(),
        Err(ExtensionBuildError::MissingActivationRecipes {
            extension: actual_extension,
            pending,
        }) if actual_extension == extension && pending == vec![contribution]
    ));

    let (_sender, source) = byte_channel();
    slot.bind(fret_runtime::extension::subscription::listen(
        "managed required recipe",
        source,
        |_, _cx| Ok(()),
    ))
    .unwrap();
    assert_eq!(builder.finish().unwrap().id(), extension);
}

#[test]
fn managed_extension_builder_activates_and_retains_root_subscription() {
    let dispatcher = TestDispatcher::default();
    let spawner = RetainedSpawner::default();
    let mut app = application_with_execution_ports(Arc::new(dispatcher), Arc::new(spawner.clone()));
    let extension = ExtensionId::from_u128(0x7c10_03b3_2c2e_4ddb_8dc4_15b0_d92e_3582);
    let contribution = LocalContributionKey::from_u128(0x7c10_03b3_2c2e_4ddb_8dc4_15b0_d92e_3583);
    let resource_key = LocalContributionKey::from_u128(0x7c10_03b3_2c2e_4ddb_8dc4_15b0_d92e_3589);
    const OBSERVED_COUNT: Resource<usize> = Resource::transient(
        ResourceId::from_u128(0x7c10_03b3_2c2e_4ddb_8dc4_15b0_d92e_3590),
        "managed-extension-observed-count",
        ResourceScopes::APP,
    )
    .provided_by_extension(ExtensionId::from_u128(
        0x7c10_03b3_2c2e_4ddb_8dc4_15b0_d92e_3582,
    ));
    let mut builder = Extension::builder(
        extension,
        "managed-builder-subscription",
        ExtensionVersion::new(1, 0, 0),
    )
    .unwrap();
    builder
        .provide_app_resource(resource_key, OBSERVED_COUNT, 0)
        .unwrap();
    let slot = builder.subscription(contribution).unwrap();
    let (sender, source) = byte_channel();
    let values = Rc::new(RefCell::new(Vec::<Arc<[u8]>>::new()));
    let observed = Rc::clone(&values);
    slot.bind(fret_runtime::extension::subscription::listen(
        "managed builder byte channel",
        source,
        move |payload, cx| {
            cx.update_resource(OBSERVED_COUNT, |count| *count += 1)?;
            observed.borrow_mut().push(payload);
            Ok(())
        },
    ))
    .unwrap();

    let mut commit = app.install_extension(builder.finish().unwrap()).unwrap();
    assert!(
        commit.take_activation(extension).is_none(),
        "the builder-owned activation program consumes the raw activation internally"
    );
    assert_eq!(spawner.poll_drivers(), [Poll::Pending]);

    sender.try_send([1_u8, 2, 3]).unwrap();
    assert!(app.poll_async_work().made_progress());
    assert_eq!(values.borrow().as_slice(), [Arc::<[u8]>::from([1, 2, 3])]);
    assert_eq!(
        app.read_resource(app.app_scope(), OBSERVED_COUNT, |count| *count)
            .unwrap(),
        1
    );

    let mut transaction = app.begin_uninstall_extension(extension).unwrap();
    assert!(matches!(
        app.poll_extension_transaction(&mut transaction),
        Poll::Pending
    ));
    assert_eq!(spawner.poll_drivers(), [Poll::Ready(())]);
    assert!(app.poll_async_work().made_progress());
    let commit = match app.poll_extension_transaction(&mut transaction) {
        Poll::Ready(Ok(commit)) => commit,
        other => panic!("managed root session must quiesce before uninstall: {other:?}"),
    };
    assert_eq!(commit.removed(), &[extension]);
    assert_eq!(
        sender.try_send([4_u8]).unwrap_err().kind(),
        SourceSubmitErrorKind::Closed
    );
    assert!(app.restart_reason().is_none());
}

#[test]
fn runtime_shutdown_does_not_run_unacknowledged_managed_callback_drop_glue() {
    let spawner = RetainedSpawner::default();
    let mut app = application_with_execution_ports(
        Arc::new(TestDispatcher::default()),
        Arc::new(spawner.clone()),
    );
    let extension = ExtensionId::from_u128(0x7c10_03b3_2c2e_4ddb_8dc4_15b0_d92e_3593);
    let contribution = LocalContributionKey::from_u128(0x7c10_03b3_2c2e_4ddb_8dc4_15b0_d92e_3594);
    let callback_drops = Rc::new(Cell::new(0));
    let callback_probe = DropSignal(Rc::clone(&callback_drops));
    let (sender, source) = byte_channel();
    let mut builder = Extension::builder(
        extension,
        "managed-builder-shutdown",
        ExtensionVersion::new(1, 0, 0),
    )
    .unwrap();
    builder
        .subscription(contribution)
        .unwrap()
        .bind(fret_runtime::extension::subscription::listen(
            "managed shutdown source",
            source,
            move |_, _cx| {
                let _ = &callback_probe;
                Ok(())
            },
        ))
        .unwrap();

    let mut commit = app.install_extension(builder.finish().unwrap()).unwrap();
    assert!(commit.take_activation(extension).is_none());
    assert_eq!(spawner.poll_drivers(), [Poll::Pending]);
    assert_eq!(callback_drops.get(), 0);

    drop(commit);
    drop(app);

    assert_eq!(
        callback_drops.get(),
        0,
        "shutdown must forget an unacknowledged route rather than execute old code"
    );
    assert_eq!(spawner.poll_drivers(), [Poll::Ready(())]);
    assert_eq!(
        sender.try_send([1_u8]).unwrap_err().kind(),
        SourceSubmitErrorKind::Closed
    );
    assert_eq!(callback_drops.get(), 0);
}

#[test]
fn rejected_managed_extension_preserves_its_unactivated_recipe_for_retry() {
    let spawner = RetainedSpawner::default();
    let mut app = application_with_execution_ports(
        Arc::new(TestDispatcher::default()),
        Arc::new(spawner.clone()),
    );
    let extension = ExtensionId::from_u128(0x7c10_03b3_2c2e_4ddb_8dc4_15b0_d92e_3584);
    let contribution = LocalContributionKey::from_u128(0x7c10_03b3_2c2e_4ddb_8dc4_15b0_d92e_3585);

    let mut base = Extension::builder(
        extension,
        "managed-builder-base",
        ExtensionVersion::new(1, 0, 0),
    )
    .unwrap();
    let _ = app.install_extension(base.finish().unwrap()).unwrap();

    let mut replacement = Extension::builder(
        extension,
        "managed-builder-retry",
        ExtensionVersion::new(2, 0, 0),
    )
    .unwrap();
    let slot = replacement.subscription(contribution).unwrap();
    let (sender, source) = byte_channel();
    let calls = Rc::new(Cell::new(0));
    let observed = Rc::clone(&calls);
    slot.bind(fret_runtime::extension::subscription::listen(
        "managed retry source",
        source,
        move |_, _cx| {
            observed.set(observed.get() + 1);
            Ok(())
        },
    ))
    .unwrap();

    let rejected = app
        .install_extension(replacement.finish().unwrap())
        .unwrap_err();
    assert!(matches!(
        rejected.reason(),
        fret_runtime::ExtensionError::DuplicateExtension {
            extension: actual,
        } if *actual == extension
    ));
    assert_eq!(
        sender.try_send([1_u8]).unwrap_err().kind(),
        SourceSubmitErrorKind::Inactive,
        "pre-commit rejection cannot activate or consume the staged source"
    );
    let mut returned = rejected.into_extensions();
    assert_eq!(returned.len(), 1);

    let mut uninstall = app.begin_uninstall_extension(extension).unwrap();
    assert!(matches!(
        app.poll_extension_transaction(&mut uninstall),
        Poll::Ready(Ok(_))
    ));

    let mut commit = app.install_extension(returned.pop().unwrap()).unwrap();
    assert!(commit.take_activation(extension).is_none());
    assert_eq!(spawner.poll_drivers(), [Poll::Pending]);
    sender.try_send([2_u8]).unwrap();
    assert!(app.poll_async_work().made_progress());
    assert_eq!(calls.get(), 1);
}

#[test]
fn managed_activation_failure_preserves_primary_restart_over_later_recipe_drop_panic() {
    let mut app = application_with_execution_ports(
        Arc::new(TestDispatcher::default()),
        Arc::new(RetainedSpawner::default()),
    );
    let extension = ExtensionId::from_u128(0x7c10_03b3_2c2e_4ddb_8dc4_15b0_d92e_3586);
    let failing_key = LocalContributionKey::from_u128(0x7c10_03b3_2c2e_4ddb_8dc4_15b0_d92e_3587);
    let later_key = LocalContributionKey::from_u128(0x7c10_03b3_2c2e_4ddb_8dc4_15b0_d92e_3588);
    let final_key = LocalContributionKey::from_u128(0x7c10_03b3_2c2e_4ddb_8dc4_15b0_d92e_358a);
    let mut builder = Extension::builder(
        extension,
        "managed-builder-first-fault",
        ExtensionVersion::new(1, 0, 0),
    )
    .unwrap();
    builder
        .subscription(failing_key)
        .unwrap()
        .bind(fret_runtime::extension::subscription::listen(
            "managed failing source",
            FailingSource,
            |_, _cx| Ok(()),
        ))
        .unwrap();
    let first_drops = Rc::new(Cell::new(0));
    let second_drops = Rc::new(Cell::new(0));
    let source_drops = Rc::new(Cell::new(0));
    let panic_on_drop = CountedPanicOnDrop {
        drops: Rc::clone(&first_drops),
        message: "later managed recipe drop panic",
    };
    builder
        .subscription(later_key)
        .unwrap()
        .bind(fret_runtime::extension::subscription::listen(
            "managed later source",
            DropPanickingSource {
                drops: Rc::clone(&source_drops),
                message: "later managed source drop panic",
            },
            move |_, _cx| {
                let _ = &panic_on_drop;
                Ok(())
            },
        ))
        .unwrap();
    let (_sender, source) = byte_channel();
    let panic_on_drop = CountedPanicOnDrop {
        drops: Rc::clone(&second_drops),
        message: "final managed recipe drop panic",
    };
    builder
        .subscription(final_key)
        .unwrap()
        .bind(fret_runtime::extension::subscription::listen(
            "managed final source",
            source,
            move |_, _cx| {
                let _ = &panic_on_drop;
                Ok(())
            },
        ))
        .unwrap();

    let result = catch_unwind(AssertUnwindSafe(|| {
        app.install_extension(builder.finish().unwrap())
    }));

    let rejected = result
        .expect("secondary recipe cleanup panic must not replace activation failure")
        .unwrap_err();
    assert!(matches!(
        rejected.reason(),
        fret_runtime::ExtensionError::RestartRequired {
            reason: fret_runtime::ExtensionRestartReason::ActivationFailed {
                extension: actual_extension,
            },
        } if *actual_extension == extension
    ));
    assert_eq!(
        app.extension_restart_reason(),
        Some(fret_runtime::ExtensionRestartReason::ActivationFailed { extension })
    );
    assert_eq!(source_drops.get(), 1);
    assert_eq!(first_drops.get(), 1);
    assert_eq!(second_drops.get(), 1);
    assert!(!app.user_dispatch_open());
}

#[test]
fn managed_activation_failure_precedes_current_callback_drop_panic() {
    let mut app = application_with_execution_ports(
        Arc::new(TestDispatcher::default()),
        Arc::new(RetainedSpawner::default()),
    );
    let extension = ExtensionId::from_u128(0x7c10_03b3_2c2e_4ddb_8dc4_15b0_d92e_3589);
    let contribution = LocalContributionKey::from_u128(0x7c10_03b3_2c2e_4ddb_8dc4_15b0_d92e_3590);
    let mut builder = Extension::builder(
        extension,
        "managed-builder-current-drop-first-fault",
        ExtensionVersion::new(1, 0, 0),
    )
    .unwrap();
    let panic_on_drop = PanicOnDrop("current managed callback drop panic");
    builder
        .subscription(contribution)
        .unwrap()
        .bind(fret_runtime::extension::subscription::listen(
            "managed current failing source",
            FailingSource,
            move |_, _cx| {
                let _ = &panic_on_drop;
                Ok(())
            },
        ))
        .unwrap();

    let result = catch_unwind(AssertUnwindSafe(|| {
        app.install_extension(builder.finish().unwrap())
    }));

    let rejected = result
        .expect("callback cleanup panic must not replace activation failure")
        .unwrap_err();
    assert!(matches!(
        rejected.reason(),
        fret_runtime::ExtensionError::RestartRequired {
            reason: fret_runtime::ExtensionRestartReason::ActivationFailed {
                extension: actual_extension,
            },
        } if *actual_extension == extension
    ));
    assert_eq!(
        app.extension_restart_reason(),
        Some(fret_runtime::ExtensionRestartReason::ActivationFailed { extension })
    );
}

#[test]
fn managed_preflight_failure_isolates_current_source_and_callback_drop_panics() {
    let mut app = Application::new();
    let extension = ExtensionId::from_u128(0x7c10_03b3_2c2e_4ddb_8dc4_15b0_d92e_3596);
    let contribution = LocalContributionKey::from_u128(0x7c10_03b3_2c2e_4ddb_8dc4_15b0_d92e_3597);
    let source_drops = Rc::new(Cell::new(0));
    let callback_drops = Rc::new(Cell::new(0));
    let callback_probe = CountedPanicOnDrop {
        drops: Rc::clone(&callback_drops),
        message: "managed preflight callback drop panic",
    };
    let mut builder = Extension::builder(
        extension,
        "managed-builder-preflight-drop-isolation",
        ExtensionVersion::new(1, 0, 0),
    )
    .unwrap();
    builder
        .subscription(contribution)
        .unwrap()
        .bind(fret_runtime::extension::subscription::listen(
            "managed preflight drop isolation",
            DropPanickingSource {
                drops: Rc::clone(&source_drops),
                message: "managed preflight source drop panic",
            },
            move |_, _cx| {
                let _ = &callback_probe;
                Ok(())
            },
        ))
        .unwrap();

    let result = catch_unwind(AssertUnwindSafe(|| {
        app.install_extension(builder.finish().unwrap())
    }));

    let rejected = result
        .expect("managed preflight cleanup must isolate every author Drop panic")
        .unwrap_err();
    assert!(matches!(
        rejected.reason(),
        fret_runtime::ExtensionError::RestartRequired {
            reason: fret_runtime::ExtensionRestartReason::ActivationFailed {
                extension: actual_extension,
            },
        } if *actual_extension == extension
    ));
    assert_eq!(source_drops.get(), 1);
    assert_eq!(callback_drops.get(), 1);
    assert_eq!(
        app.extension_restart_reason(),
        Some(fret_runtime::ExtensionRestartReason::ActivationFailed { extension })
    );
    assert!(!app.user_dispatch_open());
}

#[test]
fn managed_descriptor_panic_precedes_source_and_callback_drop_panics() {
    let mut app = application_with_execution_ports(
        Arc::new(TestDispatcher::default()),
        Arc::new(RetainedSpawner::default()),
    );
    let extension = ExtensionId::from_u128(0x7c10_03b3_2c2e_4ddb_8dc4_15b0_d92e_3598);
    let contribution = LocalContributionKey::from_u128(0x7c10_03b3_2c2e_4ddb_8dc4_15b0_d92e_3599);
    let source_drops = Rc::new(Cell::new(0));
    let callback_drops = Rc::new(Cell::new(0));
    let callback_probe = CountedPanicOnDrop {
        drops: Rc::clone(&callback_drops),
        message: "managed descriptor callback drop panic",
    };
    let mut builder = Extension::builder(
        extension,
        "managed-builder-descriptor-panic",
        ExtensionVersion::new(1, 0, 0),
    )
    .unwrap();
    builder
        .subscription(contribution)
        .unwrap()
        .bind(fret_runtime::extension::subscription::listen(
            "managed descriptor panic",
            DescriptorPanickingSource {
                drops: Rc::clone(&source_drops),
                drop_message: "managed descriptor source drop panic",
            },
            move |_, _cx| {
                let _ = &callback_probe;
                Ok(())
            },
        ))
        .unwrap();

    let panic = catch_unwind(AssertUnwindSafe(|| {
        let _ = app.install_extension(builder.finish().unwrap());
    }))
    .expect_err("the exact managed source descriptor panic must remain observable");

    assert_eq!(
        panic.downcast_ref::<&'static str>().copied(),
        Some("managed source descriptor panic")
    );
    assert_eq!(source_drops.get(), 1);
    assert_eq!(callback_drops.get(), 1);
    assert_eq!(
        app.extension_restart_reason(),
        Some(fret_runtime::ExtensionRestartReason::ActivationPanic { extension })
    );
    assert!(!app.user_dispatch_open());
}

#[test]
fn managed_subscription_author_failure_is_observable_without_forging_restart() {
    let spawner = RetainedSpawner::default();
    let mut app = application_with_execution_ports(
        Arc::new(TestDispatcher::default()),
        Arc::new(spawner.clone()),
    );
    let extension = ExtensionId::from_u128(0x7c10_03b3_2c2e_4ddb_8dc4_15b0_d92e_3591);
    let contribution = LocalContributionKey::from_u128(0x7c10_03b3_2c2e_4ddb_8dc4_15b0_d92e_3592);
    let mut builder = Extension::builder(
        extension,
        "managed-builder-author-failure",
        ExtensionVersion::new(1, 0, 0),
    )
    .unwrap();
    let (sender, source) = byte_channel();
    builder
        .subscription(contribution)
        .unwrap()
        .bind(fret_runtime::extension::subscription::listen(
            "managed author failure",
            source,
            move |_, cx| {
                assert_eq!(cx.extension(), extension);
                assert_eq!(cx.local_key(), contribution);
                Err(ExtensionFailure::new(
                    "workspace-load",
                    "the workspace descriptor was rejected",
                ))
            },
        ))
        .unwrap();

    let _commit = app.install_extension(builder.finish().unwrap()).unwrap();
    assert_eq!(spawner.poll_drivers(), [Poll::Pending]);
    sender.try_send([1_u8]).unwrap();

    assert!(app.poll_async_work().made_progress());
    assert_eq!(spawner.poll_drivers(), [Poll::Ready(())]);
    assert!(app.poll_async_work().made_progress());
    assert!(app.restart_reason().is_none());
    assert_eq!(
        sender.try_send([2_u8]).unwrap_err().kind(),
        SourceSubmitErrorKind::Closed
    );
    let diagnostics = app.source_failure_diagnostics();
    assert!(diagnostics.live().is_empty());
    assert_eq!(diagnostics.recent().len(), 1);
    let diagnostic = &diagnostics.recent()[0];
    assert_eq!(diagnostic.failure().phase(), SourceFailurePhase::Callback);
    assert_eq!(
        diagnostic.failure().message(),
        "workspace-load: the workspace descriptor was rejected"
    );
    assert!(matches!(
        diagnostic.target(),
        SourceFailureTarget::Extension {
            extension: actual_extension,
            local_key: actual_local_key,
            scope: None,
            label,
        } if *actual_extension == extension
            && *actual_local_key == contribution
            && label.as_ref() == "managed author failure"
    ));
}

#[test]
fn extension_subscription_decode_failure_is_attributed_and_reaped() {
    let spawner = RetainedSpawner::default();
    let mut app = application_with_execution_ports(
        Arc::new(TestDispatcher::default()),
        Arc::new(spawner.clone()),
    );
    let extension = ExtensionId::from_u128(0x7c10_03b3_2c2e_4ddb_8dc4_15b0_d92e_3572);
    let contribution = LocalContributionKey::from_u128(0x7c10_03b3_2c2e_4ddb_8dc4_15b0_d92e_3573);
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
            local_key: actual_local_key,
            scope: None,
            label,
        } if *actual_extension == extension
            && *actual_local_key == contribution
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
    let contribution = LocalContributionKey::from_u128(0x7c10_03b3_2c2e_4ddb_8dc4_15b0_d92e_3577);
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
            local_key: actual_local_key,
            scope: None,
            label,
        } if *actual_extension == extension
            && *actual_local_key == contribution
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
    let contribution = LocalContributionKey::from_u128(0x7c10_03b3_2c2e_4ddb_8dc4_15b0_d92e_3575);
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
            local_key: actual_local_key,
            scope: None,
            label,
        } if *actual_extension == extension
            && *actual_local_key == contribution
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
