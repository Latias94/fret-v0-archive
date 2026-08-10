#[path = "lifecycle_test_support.rs"]
mod support;

use std::future::Future;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::task::{Context, Poll, Waker};
use std::thread;
use std::time::Duration;

use crate::census::CodeCarrierKind;
use crate::execution::{DispatchPriority, Dispatcher, Runnable, SendDriver};
use crate::restart::RuntimeRestartReason;
use crate::subscription::source::SourceFailurePhase;
use crate::subscription::{
    SubscriptionError, SubscriptionStatus, SubscriptionTicket, SubscriptionUnregisterError,
};
use crate::{Application, ExecCapabilities};

use support::{PanicWakerConfig, panic_waker};

fn poll_driver(driver: &mut (impl Future<Output = ()> + Unpin)) -> Poll<()> {
    let waker = Waker::noop();
    let mut context = Context::from_waker(waker);
    Pin::new(driver).poll(&mut context)
}

#[allow(
    clippy::forget_non_drop,
    reason = "this contract test deliberately exercises caller-side mem::forget on the opaque no-Drop handle"
)]
fn forget_extension_transaction(transaction: crate::ExtensionTransaction) {
    std::mem::forget(transaction);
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

trait SubscriptionTicketTestExt {
    fn into_test_driver<F, Fut>(self, unregister: F) -> SendDriver
    where
        F: FnOnce() -> Fut + Send + 'static,
        Fut: Future<Output = Result<(), SubscriptionUnregisterError>> + Send + 'static;
}

impl SubscriptionTicketTestExt for SubscriptionTicket {
    fn into_test_driver<F, Fut>(self, unregister: F) -> SendDriver
    where
        F: FnOnce() -> Fut + Send + 'static,
        Fut: Future<Output = Result<(), SubscriptionUnregisterError>> + Send + 'static,
    {
        self.into_send_driver(unregister, Arc::new(NoopDispatcher), None)
    }
}

struct PanicWakeDispatcher;

unsafe impl Dispatcher for PanicWakeDispatcher {
    fn dispatch_on_main_thread(&self, _task: Runnable) {
        panic!("unexpected main-thread dispatch");
    }

    fn dispatch_background(&self, _task: Runnable, _priority: DispatchPriority) {
        panic!("unexpected background dispatch");
    }

    fn dispatch_after(&self, _delay: Duration, _task: Runnable) {
        panic!("unexpected delayed dispatch");
    }

    fn wake(&self, _window: Option<fret_core::AppWindowId>) {
        panic!("subscription notifier wake failed");
    }

    fn exec_capabilities(&self) -> ExecCapabilities {
        ExecCapabilities::default()
    }
}

#[derive(Default)]
struct CountingWakeDispatcher {
    wakes: AtomicUsize,
}

unsafe impl Dispatcher for CountingWakeDispatcher {
    fn dispatch_on_main_thread(&self, _task: Runnable) {}

    fn dispatch_background(&self, _task: Runnable, _priority: DispatchPriority) {}

    fn dispatch_after(&self, _delay: Duration, _task: Runnable) {}

    fn wake(&self, _window: Option<fret_core::AppWindowId>) {
        self.wakes.fetch_add(1, Ordering::SeqCst);
    }

    fn exec_capabilities(&self) -> ExecCapabilities {
        ExecCapabilities::default()
    }
}

struct PanicWakeAndDropDispatcher(Arc<AtomicUsize>);

unsafe impl Dispatcher for PanicWakeAndDropDispatcher {
    fn dispatch_on_main_thread(&self, _task: Runnable) {}

    fn dispatch_background(&self, _task: Runnable, _priority: DispatchPriority) {}

    fn dispatch_after(&self, _delay: Duration, _task: Runnable) {}

    fn wake(&self, _window: Option<fret_core::AppWindowId>) {
        panic!("subscription notifier wake failed");
    }

    fn exec_capabilities(&self) -> ExecCapabilities {
        ExecCapabilities::default()
    }
}

impl Drop for PanicWakeAndDropDispatcher {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
        panic!("subscription dispatcher drop failed");
    }
}

struct ReadyUnregisterWithPanicDrop;

impl Future for ReadyUnregisterWithPanicDrop {
    type Output = Result<(), SubscriptionUnregisterError>;

    fn poll(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<Self::Output> {
        Poll::Ready(Ok(()))
    }
}

impl Drop for ReadyUnregisterWithPanicDrop {
    fn drop(&mut self) {
        panic!("ready unregister future drop failed");
    }
}

struct PendingUnregisterWithPanicDrop;

impl Future for PendingUnregisterWithPanicDrop {
    type Output = Result<(), SubscriptionUnregisterError>;

    fn poll(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<Self::Output> {
        Poll::Pending
    }
}

struct PanicUnregisterOnPoll;

impl Future for PanicUnregisterOnPoll {
    type Output = Result<(), SubscriptionUnregisterError>;

    fn poll(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<Self::Output> {
        panic!("subscription unregister future poll failed");
    }
}

impl Drop for PendingUnregisterWithPanicDrop {
    fn drop(&mut self) {
        panic!("pending unregister future drop failed");
    }
}

#[test]
fn owner_close_waits_for_unregister_exit_and_the_active_callback() {
    let mut app = Application::new();
    let entity = app.new_entity(()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let unregistered = Arc::new(AtomicUsize::new(0));
    let (subscription, ticket) = app.register_subscription(origin, "file watcher").unwrap();
    let ingress = ticket.ingress();
    let mut driver = ticket.into_test_driver({
        let unregistered = unregistered.clone();
        move || async move {
            unregistered.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    });
    assert!(matches!(poll_driver(&mut driver), Poll::Pending));

    app.invoke_subscription(&ingress, |app| {
        drop(entity);
        assert!(subscription.is_cancel_requested());
        assert!(matches!(
            app.invoke_subscription(&ingress, |_app| panic!("closed callback entered")),
            Err(SubscriptionError::Stale { .. } | SubscriptionError::Owner(_))
        ));
        assert!(matches!(poll_driver(&mut driver), Poll::Ready(())));
        assert_eq!(subscription.status(), SubscriptionStatus::DrainingCallbacks);

        let _ = app.poll_async_work();
        assert_eq!(
            app.census()
                .count(origin, CodeCarrierKind::ExternalRegistration),
            1,
            "the active callback still blocks quiescence after unregister exits"
        );
    })
    .unwrap();

    assert_eq!(unregistered.load(Ordering::SeqCst), 1);
    assert_eq!(subscription.status(), SubscriptionStatus::Quiescent);
    let _ = app.poll_async_work();
    assert_eq!(
        app.census()
            .count(origin, CodeCarrierKind::ExternalRegistration),
        0
    );
    assert_eq!(app.census().owner_total(origin.owner()), 0);
}

#[test]
fn callback_exit_reaps_a_quiescent_subscription_without_an_extra_runtime_poll() {
    let mut app = Application::new();
    let entity = app.new_entity(()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let (subscription, ticket) = app
        .register_subscription(origin, "callback reaper ordering")
        .unwrap();
    let ingress = ticket.ingress();
    let mut driver = ticket.into_test_driver(|| async { Ok(()) });

    app.invoke_subscription(&ingress, |app| {
        drop(entity);
        assert!(matches!(poll_driver(&mut driver), Poll::Ready(())));
        assert_eq!(subscription.status(), SubscriptionStatus::DrainingCallbacks);
        assert_eq!(
            app.census()
                .count(origin, CodeCarrierKind::ExternalRegistration),
            1
        );
    })
    .unwrap();

    assert_eq!(subscription.status(), SubscriptionStatus::Quiescent);
    assert_eq!(app.census().owner_total(origin.owner()), 0);
}

struct BlockingWakeDispatcher {
    entered: Mutex<Option<mpsc::Sender<()>>>,
    release: Mutex<mpsc::Receiver<()>>,
}

unsafe impl Dispatcher for BlockingWakeDispatcher {
    fn dispatch_on_main_thread(&self, _task: Runnable) {}

    fn dispatch_background(&self, _task: Runnable, _priority: DispatchPriority) {}

    fn dispatch_after(&self, _delay: Duration, _task: Runnable) {}

    fn wake(&self, _window: Option<fret_core::AppWindowId>) {
        if let Some(entered) = self.entered.lock().unwrap().take() {
            entered.send(()).unwrap();
        }
        self.release.lock().unwrap().recv().unwrap();
    }

    fn exec_capabilities(&self) -> ExecCapabilities {
        ExecCapabilities::default()
    }
}

#[test]
fn unregister_exit_is_published_before_the_wake_notifier_runs() {
    let mut app = Application::new();
    let entity = app.new_entity(()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let (subscription, ticket) = app
        .register_subscription(origin, "unregister wake ordering")
        .unwrap();
    let (entered_tx, entered_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let dispatcher = Arc::new(BlockingWakeDispatcher {
        entered: Mutex::new(Some(entered_tx)),
        release: Mutex::new(release_rx),
    });
    let mut driver = ticket.into_send_driver(|| async { Ok(()) }, dispatcher, None);

    subscription.cancel();
    let worker = thread::spawn(move || {
        let waker = Waker::noop();
        let mut cx = Context::from_waker(waker);
        assert!(matches!(
            Pin::new(&mut driver).poll(&mut cx),
            Poll::Ready(())
        ));
    });
    entered_rx.recv_timeout(Duration::from_secs(1)).unwrap();

    assert_eq!(subscription.status(), SubscriptionStatus::Quiescent);
    let _ = app.poll_async_work();
    assert_eq!(
        app.census()
            .count(origin, CodeCarrierKind::ExternalRegistration),
        0
    );

    release_tx.send(()).unwrap();
    worker.join().unwrap();
    drop(entity);
}

#[test]
fn notifier_panic_cannot_revoke_acknowledged_unregister_exit() {
    let mut app = Application::new();
    let entity = app.new_entity(()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let (subscription, ticket) = app
        .register_subscription(origin, "panicking notifier")
        .unwrap();
    let mut driver =
        ticket.into_send_driver(|| async { Ok(()) }, Arc::new(PanicWakeDispatcher), None);

    subscription.cancel();
    let waker = Waker::noop();
    let mut cx = Context::from_waker(waker);
    assert!(matches!(
        Pin::new(&mut driver).poll(&mut cx),
        Poll::Ready(())
    ));

    assert_eq!(subscription.status(), SubscriptionStatus::Quiescent);
    let _ = app.poll_async_work();
    assert!(app.restart_reason().is_none());
    assert_eq!(
        app.census()
            .count(origin, CodeCarrierKind::ExternalRegistration),
        0,
        "the runtime-permanent wake hint is not part of external unregister quiescence"
    );
    drop(entity);
}

#[test]
fn cancel_waker_panic_fails_the_subscription_without_unwinding() {
    let mut app = Application::new();
    let entity = app.new_entity(()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let (subscription, ticket) = app
        .register_subscription(origin, "cancel waker panic")
        .unwrap();
    let dispatcher = Arc::new(CountingWakeDispatcher::default());
    let mut driver = ticket.into_send_driver(|| async { Ok(()) }, dispatcher.clone(), None);
    let waker = panic_waker(PanicWakerConfig {
        wake_panics: true,
        payload_drop_panics: true,
        ..PanicWakerConfig::default()
    });
    let mut cx = Context::from_waker(&waker);

    assert!(matches!(Pin::new(&mut driver).poll(&mut cx), Poll::Pending));
    subscription.cancel();
    assert_eq!(subscription.status(), SubscriptionStatus::Failed);
    assert_eq!(dispatcher.wakes.load(Ordering::SeqCst), 1);
    drop(driver);
    assert_eq!(dispatcher.wakes.load(Ordering::SeqCst), 1);
    let _ = app.poll_async_work();
    assert!(matches!(
        app.restart_reason(),
        Some(RuntimeRestartReason::SubscriptionDriverFailed {
            subscription: id,
            ..
        }) if id == subscription.id()
    ));
    assert_eq!(
        app.census()
            .count(origin, CodeCarrierKind::ExternalRegistration),
        1
    );
}

#[test]
fn ready_unregister_future_drop_panic_fails_closed() {
    let mut app = Application::new();
    let entity = app.new_entity(()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let (subscription, ticket) = app
        .register_subscription(origin, "ready unregister drop panic")
        .unwrap();
    let mut driver = ticket.into_test_driver(|| ReadyUnregisterWithPanicDrop);

    subscription.cancel();
    assert!(matches!(poll_driver(&mut driver), Poll::Ready(())));
    assert_eq!(subscription.status(), SubscriptionStatus::Failed);
    assert!(
        app.poll_async_work().made_progress(),
        "the first transition to RestartPending is fixed-point progress"
    );
    assert!(matches!(
        app.restart_reason(),
        Some(RuntimeRestartReason::SubscriptionDriverFailed {
            subscription: id,
            ..
        }) if id == subscription.id()
    ));
    assert_eq!(
        app.census()
            .count(origin, CodeCarrierKind::ExternalRegistration),
        1
    );
}

#[test]
fn discarded_pending_unregister_future_drop_panic_fails_closed() {
    let mut app = Application::new();
    let entity = app.new_entity(()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let (subscription, ticket) = app
        .register_subscription(origin, "pending unregister drop panic")
        .unwrap();
    let mut driver = ticket.into_test_driver(|| PendingUnregisterWithPanicDrop);

    assert!(matches!(poll_driver(&mut driver), Poll::Pending));
    subscription.cancel();
    assert!(matches!(poll_driver(&mut driver), Poll::Pending));
    drop(driver);

    assert_eq!(subscription.status(), SubscriptionStatus::Failed);
    let _ = app.poll_async_work();
    assert_eq!(
        app.census()
            .count(origin, CodeCarrierKind::ExternalRegistration),
        1
    );
}

#[test]
fn unregister_future_poll_panic_notifies_the_runtime_and_fails_closed() {
    let mut app = Application::new();
    let entity = app.new_entity(()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let dispatcher = Arc::new(CountingWakeDispatcher::default());
    let (subscription, ticket) = app
        .register_subscription(origin, "panicking unregister poll")
        .unwrap();
    let mut driver = ticket.into_send_driver(|| PanicUnregisterOnPoll, dispatcher.clone(), None);

    subscription.cancel();
    let waker = Waker::noop();
    let mut cx = Context::from_waker(waker);
    assert!(matches!(
        Pin::new(&mut driver).poll(&mut cx),
        Poll::Ready(())
    ));
    assert_eq!(subscription.status(), SubscriptionStatus::Failed);
    assert_eq!(dispatcher.wakes.load(Ordering::SeqCst), 1);

    let _ = app.poll_async_work();
    assert!(matches!(
        app.restart_reason(),
        Some(RuntimeRestartReason::SubscriptionDriverFailed {
            subscription: id,
            ..
        }) if id == subscription.id()
    ));
    assert_eq!(
        app.census()
            .count(origin, CodeCarrierKind::ExternalRegistration),
        1
    );
}

#[test]
fn subscription_notifier_wake_and_drop_panics_are_isolated_after_exit() {
    let mut app = Application::new();
    let entity = app.new_entity(()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let drops = Arc::new(AtomicUsize::new(0));
    let (subscription, ticket) = app
        .register_subscription(origin, "panicking runtime notifier")
        .unwrap();
    let mut driver = ticket.into_send_driver(
        || async { Ok(()) },
        Arc::new(PanicWakeAndDropDispatcher(drops.clone())),
        None,
    );

    subscription.cancel();
    let waker = Waker::noop();
    let mut cx = Context::from_waker(waker);
    assert!(matches!(
        Pin::new(&mut driver).poll(&mut cx),
        Poll::Ready(())
    ));
    assert_eq!(subscription.status(), SubscriptionStatus::Quiescent);
    assert_eq!(drops.load(Ordering::SeqCst), 1);

    let _ = app.poll_async_work();
    drop(driver);
    drop(subscription);
    assert_eq!(drops.load(Ordering::SeqCst), 1);
    assert_eq!(
        app.census()
            .count(origin, CodeCarrierKind::ExternalRegistration),
        0
    );
    drop(entity);
}

#[test]
fn callback_panic_requests_a_sticky_restart_and_cannot_forge_zero() {
    let mut app = Application::new();
    let entity = app.new_entity(()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let (subscription, ticket) = app
        .register_subscription(origin, "panicking callback")
        .unwrap();
    let ingress = ticket.ingress();
    let driver = ticket.into_test_driver(|| async { Ok(()) });

    let callback = catch_unwind(AssertUnwindSafe(|| {
        app.invoke_subscription(&ingress, |_app| panic!("subscription callback failed"))
    }));
    assert!(callback.is_err());
    assert_eq!(subscription.status(), SubscriptionStatus::Failed);
    assert!(matches!(
        app.restart_reason(),
        Some(RuntimeRestartReason::SubscriptionCallbackPanicked {
            subscription: id,
            ..
        }) if id == subscription.id()
    ));

    drop(driver);
    let _ = app.poll_async_work();
    assert_eq!(
        app.census()
            .count(origin, CodeCarrierKind::ExternalRegistration),
        1
    );
    assert_eq!(
        app.census().count(origin, CodeCarrierKind::ActiveExecution),
        1,
        "the panicking callback must poison rather than authenticate quiescence"
    );
}

#[test]
fn unregister_factory_is_lazy_until_cancellation_closes_the_gate() {
    let mut app = Application::new();
    let entity = app.new_entity(()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let factories = Arc::new(AtomicUsize::new(0));
    let (subscription, ticket) = app.register_subscription(origin, "lazy watcher").unwrap();
    let mut driver = ticket.into_test_driver({
        let factories = factories.clone();
        move || {
            factories.fetch_add(1, Ordering::SeqCst);
            async { Ok(()) }
        }
    });

    assert!(matches!(poll_driver(&mut driver), Poll::Pending));
    assert_eq!(factories.load(Ordering::SeqCst), 0);

    subscription.cancel();
    assert!(matches!(poll_driver(&mut driver), Poll::Ready(())));
    assert_eq!(factories.load(Ordering::SeqCst), 1);
    let _ = app.poll_async_work();
    drop(entity);
}

#[test]
fn subscription_callback_runs_only_after_origin_validation() {
    let mut app = Application::new();
    let entity = app.new_entity(0u32).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let (subscription, ticket) = app
        .register_subscription(origin, "validated callback")
        .unwrap();
    let ingress = ticket.ingress();
    let mut driver = ticket.into_test_driver(|| async { Ok(()) });

    app.invoke_subscription(&ingress, |app| {
        entity.update(app, |value, _cx| *value += 1).unwrap();
    })
    .unwrap();
    assert_eq!(entity.read(&app, |value| *value).unwrap(), 1);

    subscription.cancel();
    assert!(matches!(poll_driver(&mut driver), Poll::Ready(())));
    let _ = app.poll_async_work();
    assert!(matches!(
        app.invoke_subscription(&ingress, |_app| panic!("stale callback entered")),
        Err(SubscriptionError::Stale { .. })
    ));
    drop(entity);
}

#[test]
fn extension_subscription_requires_a_declared_single_use_capability() {
    let mut app = Application::new();
    let extension = crate::ExtensionId::from_u128(0xB1);
    let contribution = crate::LocalContributionKey::from_u128(0xB2);
    let mut registrar = crate::ExtensionRegistrar::new(crate::ExtensionManifest::new(
        extension,
        "subscription-extension",
        crate::ExtensionVersion::new(1, 0, 0),
    ))
    .unwrap();
    registrar
        .declare_owned_capability(contribution, crate::ExtensionContributionKind::Subscription)
        .unwrap();
    let mut commit = app.install_extension(registrar.finish()).unwrap();
    let activation = commit.take_activation(extension).unwrap();

    let (subscription, ticket) = app
        .activate_extension(activation, |cx| {
            cx.register_subscription_ticket_for_test(contribution, "extension subscription")
        })
        .unwrap();
    let mut driver = ticket.into_test_driver(|| async { Ok(()) });
    subscription.cancel();
    assert!(matches!(poll_driver(&mut driver), Poll::Ready(())));
    let _ = app.poll_async_work();
}

#[test]
fn dropping_an_armed_ticket_fails_closed_and_preserves_the_blocker() {
    let mut app = Application::new();
    app.set_quiescence_timeout(Duration::ZERO);
    let entity = app.new_entity(()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let (subscription, ticket) = app
        .register_subscription(origin, "abandoned watcher")
        .unwrap();

    drop(ticket);
    assert_eq!(subscription.status(), SubscriptionStatus::Failed);
    assert!(
        app.poll_async_work().made_progress(),
        "the first transition to RestartPending is fixed-point progress"
    );
    drop(entity);
    let _ = app.poll_async_work();

    assert!(matches!(
        app.restart_reason(),
        Some(RuntimeRestartReason::SubscriptionDriverFailed {
            subscription: id,
            ..
        }) if id == subscription.id()
    ));
    assert_eq!(
        app.census()
            .count(origin, CodeCarrierKind::ExternalRegistration),
        1,
        "losing the setup capability cannot forge unregister completion"
    );
}

#[test]
fn unregister_error_fails_closed_instead_of_issuing_quiescence() {
    let mut app = Application::new();
    let entity = app.new_entity(()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let (subscription, ticket) = app
        .register_subscription(origin, "failing watcher")
        .unwrap();
    let mut driver = ticket.into_test_driver(|| async {
        Err(SubscriptionUnregisterError::new("watcher refused to stop"))
    });

    subscription.cancel();
    assert!(matches!(poll_driver(&mut driver), Poll::Ready(())));
    assert_eq!(subscription.status(), SubscriptionStatus::Failed);
    let failure = subscription
        .source_failure()
        .expect("an unregister error remains observable on its handle");
    assert_eq!(failure.phase(), SourceFailurePhase::Unregister);
    assert_eq!(failure.message(), "watcher refused to stop");
    let _ = app.poll_async_work();

    assert!(matches!(
        app.restart_reason(),
        Some(RuntimeRestartReason::SubscriptionDriverFailed {
            subscription: id,
            ..
        }) if id == subscription.id()
    ));
    assert_eq!(
        app.census()
            .count(origin, CodeCarrierKind::ExternalRegistration),
        1
    );
    drop(entity);
}

#[test]
fn unregister_error_replaces_a_prior_decode_failure() {
    let mut app = Application::new();
    let entity = app.new_entity(()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let (subscription, ticket) = app
        .register_subscription(origin, "decode then unregister failure")
        .unwrap();
    let mut driver = ticket.into_test_driver(|| async {
        Err(SubscriptionUnregisterError::new("watcher refused to stop"))
    });

    subscription.record_source_failure(SourceFailurePhase::Decode, "malformed source payload");
    subscription.cancel();
    assert!(matches!(poll_driver(&mut driver), Poll::Ready(())));

    let failure = subscription
        .source_failure()
        .expect("the terminal unregister failure remains observable on the handle");
    assert_eq!(failure.phase(), SourceFailurePhase::Unregister);
    assert_eq!(failure.message(), "watcher refused to stop");
    drop(entity);
}

#[test]
fn unregister_factory_panic_is_caught_at_the_stable_driver_boundary() {
    let mut app = Application::new();
    let entity = app.new_entity(()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let (subscription, ticket) = app
        .register_subscription(origin, "panicking watcher")
        .unwrap();
    let mut driver = ticket
        .into_test_driver(|| -> std::future::Ready<_> { panic!("unregister factory failed") });

    subscription.cancel();
    assert!(matches!(poll_driver(&mut driver), Poll::Ready(())));
    assert_eq!(subscription.status(), SubscriptionStatus::Failed);
    let failure = subscription
        .source_failure()
        .expect("an unregister panic remains observable on its handle");
    assert_eq!(failure.phase(), SourceFailurePhase::Unregister);
    assert_eq!(
        failure.message(),
        "the Subscription unregister factory panicked"
    );
    let _ = app.poll_async_work();
    assert!(matches!(
        app.restart_reason(),
        Some(RuntimeRestartReason::SubscriptionDriverFailed {
            subscription: id,
            ..
        }) if id == subscription.id()
    ));
    drop(entity);
}

#[test]
fn extension_uninstall_timeout_keeps_the_graph_and_requests_restart() {
    let mut app = Application::new();
    app.set_quiescence_timeout(Duration::ZERO);
    app.set_extension_transaction_timeout_for_test(Duration::ZERO);
    let extension = crate::ExtensionId::from_u128(0xC1);
    let contribution = crate::LocalContributionKey::from_u128(0xC2);
    let mut registrar = crate::ExtensionRegistrar::new(crate::ExtensionManifest::new(
        extension,
        "blocking-subscription-extension",
        crate::ExtensionVersion::new(1, 0, 0),
    ))
    .unwrap();
    registrar
        .declare_owned_capability(contribution, crate::ExtensionContributionKind::Subscription)
        .unwrap();
    let mut commit = app.install_extension(registrar.finish()).unwrap();
    let activation = commit.take_activation(extension).unwrap();
    let (subscription, ticket) = app
        .activate_extension(activation, |cx| {
            cx.register_subscription_ticket_for_test(contribution, "blocking extension watcher")
        })
        .unwrap();
    let mut driver = ticket.into_test_driver(std::future::pending);
    assert!(matches!(poll_driver(&mut driver), Poll::Pending));
    let before = app.extension_graph_fingerprint();
    let revision = app.extension_graph_revision();

    let mut transaction = app.begin_uninstall_extension(extension).unwrap();
    let error = match app.poll_extension_transaction(&mut transaction) {
        Poll::Ready(Err(rejected)) => rejected.reason().clone(),
        Poll::Ready(Ok(_)) => panic!("unacknowledged subscription cannot commit"),
        Poll::Pending => panic!("zero timeout must report its restart outcome immediately"),
    };

    assert!(matches!(
        error,
        crate::ExtensionError::RuntimeUnavailable(crate::RuntimeEntryError::RestartPending {
            reason: RuntimeRestartReason::Quiescence(_),
        })
    ));
    assert_eq!(app.extension_graph_fingerprint(), before);
    assert_eq!(app.extension_graph_revision(), revision);
    let Some(RuntimeRestartReason::Quiescence(reason)) = app.restart_reason() else {
        panic!("an unfinished Extension Subscription must require restart");
    };
    assert!(reason.blockers().iter().any(|blocker| {
        blocker.subscription() == Some(subscription.id())
            && blocker.label() == "blocking extension watcher"
    }));
}

#[test]
fn forgotten_extension_uninstall_deadline_preserves_the_subscription_first_fault() {
    let mut app = Application::new();
    app.set_quiescence_timeout(Duration::ZERO);
    app.set_extension_transaction_timeout_for_test(Duration::ZERO);
    let extension = crate::ExtensionId::from_u128(0xC3);
    let contribution = crate::LocalContributionKey::from_u128(0xC4);
    let mut registrar = crate::ExtensionRegistrar::new(crate::ExtensionManifest::new(
        extension,
        "forgotten-blocking-subscription-extension",
        crate::ExtensionVersion::new(1, 0, 0),
    ))
    .unwrap();
    registrar
        .declare_owned_capability(contribution, crate::ExtensionContributionKind::Subscription)
        .unwrap();
    let mut commit = app.install_extension(registrar.finish()).unwrap();
    let activation = commit.take_activation(extension).unwrap();
    let (subscription, ticket) = app
        .activate_extension(activation, |cx| {
            cx.register_subscription_ticket_for_test(
                contribution,
                "forgotten blocking extension watcher",
            )
        })
        .unwrap();
    let mut driver = ticket.into_test_driver(std::future::pending);
    assert!(matches!(poll_driver(&mut driver), Poll::Pending));
    let before = app.extension_graph_fingerprint();
    let revision = app.extension_graph_revision();

    let transaction = app.begin_uninstall_extension(extension).unwrap();
    forget_extension_transaction(transaction);
    let poll = app.poll_async_work();

    assert_eq!(poll.state(), crate::AsyncWorkState::RestartRequired);
    assert_eq!(app.extension_graph_fingerprint(), before);
    assert_eq!(app.extension_graph_revision(), revision);
    let Some(RuntimeRestartReason::Quiescence(reason)) = app.restart_reason() else {
        panic!("the exact Subscription quiescence failure must remain the first fault");
    };
    assert!(reason.blockers().iter().any(|blocker| {
        blocker.subscription() == Some(subscription.id())
            && blocker.label() == "forgotten blocking extension watcher"
    }));
}

#[test]
fn extension_uninstall_waits_across_driver_turns_for_unregister_exit() {
    let mut app = Application::new();
    app.set_quiescence_timeout(Duration::from_secs(1));
    let extension = crate::ExtensionId::from_u128(0xD1);
    let contribution = crate::LocalContributionKey::from_u128(0xD2);
    let mut registrar = crate::ExtensionRegistrar::new(crate::ExtensionManifest::new(
        extension,
        "cooperative-subscription-extension",
        crate::ExtensionVersion::new(1, 0, 0),
    ))
    .unwrap();
    registrar
        .declare_owned_capability(contribution, crate::ExtensionContributionKind::Subscription)
        .unwrap();
    let mut commit = app.install_extension(registrar.finish()).unwrap();
    let activation = commit.take_activation(extension).unwrap();
    let (subscription, ticket) = app
        .activate_extension(activation, |cx| {
            cx.register_subscription_ticket_for_test(contribution, "cooperative extension watcher")
        })
        .unwrap();
    let mut driver = ticket.into_test_driver(|| async { Ok(()) });
    assert!(matches!(poll_driver(&mut driver), Poll::Pending));

    let mut transaction = app.begin_uninstall_extension(extension).unwrap();
    assert!(matches!(
        app.poll_extension_transaction(&mut transaction),
        Poll::Pending
    ));
    assert!(subscription.is_cancel_requested());
    assert!(!app.user_dispatch_open());

    assert!(matches!(poll_driver(&mut driver), Poll::Ready(())));
    let committed = match app.poll_extension_transaction(&mut transaction) {
        Poll::Ready(Ok(commit)) => commit,
        Poll::Ready(Err(rejected)) => panic!("cooperative unregister failed: {rejected:?}"),
        Poll::Pending => panic!("exited unregister driver must finish on the next runtime turn"),
    };

    assert_eq!(committed.removed(), &[extension]);
    assert_eq!(app.extension_graph_revision(), 2);
    assert!(app.user_dispatch_open());
    assert!(app.restart_reason().is_none());
}
