mod support;

use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Wake, Waker};

use fret_core::{AppWindowId, Point, Px, Rect, Size};
use fret_runtime::execution::{
    DispatchPriority, FutureDrain, FutureDrainClaimed, FutureSpawnRejectReason,
    FutureSpawnRejected, FutureSpawner, Runnable, SendDriver, SendDriverPermit,
};
use fret_runtime::resource::{Resource, ResourceId, ResourceScopes, ScopeKey};
use fret_runtime::restart::RuntimeRestartReason;
use fret_runtime::subscription::SubscriptionUnregisterError;
use fret_runtime::subscription::source::{SourceActivationReceipt, SourceDecodeError};
use fret_runtime::window_publication::WindowPublicationError;
use fret_runtime::{Application, Dispatcher, ExecCapabilities};
use fret_ui::element::TextProps;
use fret_ui::publication::WindowUiRuntime;

fn attach_window_ui(
    app: &mut Application,
) -> Result<WindowUiRuntime, fret_ui::authoring::AuthoringError> {
    // SAFETY: this mechanism test owns the complete Application/Window UI lifecycle.
    unsafe { WindowUiRuntime::attach_unchecked(app) }
}
use fret_ui::window_subscription::{
    SourceActivationError, SourceCodec, SourceDriverKind, SourceKindId, SourceReceiver,
    WindowSubscriptionActivation, WindowSubscriptionSource,
};
use fret_ui::{AuthoringError, IntoElement, View, ViewCx};

const COUNT: Resource<u64> = Resource::transient(
    ResourceId::from_u128(0x8a01),
    "tests.view-subscription-count",
    ResourceScopes::WINDOW,
);
const TEST_SOURCE_KIND: SourceKindId = SourceKindId::from_u128(0x8a02);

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
        struct NoopWake;

        impl Wake for NoopWake {
            fn wake(self: Arc<Self>) {}
        }

        let waker = Waker::from(Arc::new(NoopWake));
        let mut cx = Context::from_waker(&waker);
        let mut drivers = self.drivers.lock().unwrap();
        let mut outcomes = Vec::with_capacity(drivers.len());
        drivers.retain_mut(|driver| {
            let outcome = Pin::new(driver).poll(&mut cx);
            let pending = outcome.is_pending();
            outcomes.push(outcome);
            pending
        });
        outcomes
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

#[derive(Default)]
struct NoopDispatcher;

unsafe impl Dispatcher for NoopDispatcher {
    fn dispatch_on_main_thread(&self, task: Runnable) {
        task();
    }

    fn dispatch_background(&self, task: Runnable, _priority: DispatchPriority) {
        task();
    }

    fn dispatch_after(&self, _delay: std::time::Duration, task: Runnable) {
        task();
    }

    fn wake(&self, _window: Option<AppWindowId>) {}

    fn exec_capabilities(&self) -> ExecCapabilities {
        ExecCapabilities::default()
    }
}

fn application_with_spawner<S>(spawner: Arc<S>) -> Application
where
    S: FutureSpawner,
{
    fret_runtime::execution::integration::new_application_with_execution_ports(
        Arc::new(NoopDispatcher),
        spawner,
    )
}

#[derive(Clone, Default)]
struct SourceProbe {
    receivers: Rc<std::cell::RefCell<Vec<SourceReceiver>>>,
}

#[derive(Clone)]
struct TestSource {
    probe: SourceProbe,
}

// SAFETY: the source submits its unregister driver before retaining the receiver, emits one-byte
// payloads accepted by `decode`, and has no external side effect before driver submission.
impl SourceCodec for TestSource {
    type Event = u8;
    const KIND: SourceKindId = TEST_SOURCE_KIND;
    const SCHEMA: u32 = 1;

    fn decode(payload: Arc<[u8]>) -> Result<Self::Event, SourceDecodeError> {
        payload
            .first()
            .copied()
            .ok_or_else(|| SourceDecodeError::new("expected a one-byte test event"))
    }
}

unsafe impl WindowSubscriptionSource for TestSource {
    fn driver_kind(&self) -> SourceDriverKind {
        SourceDriverKind::Send
    }

    fn canonical_config(&self) -> Arc<[u8]> {
        Arc::from([])
    }

    fn activate(
        self,
        activation: WindowSubscriptionActivation,
    ) -> Result<SourceActivationReceipt, SourceActivationError> {
        let activated = activation
            .into_send()?
            .submit_unregister(|| async { Ok::<_, SubscriptionUnregisterError>(()) })?;
        self.probe.receivers.borrow_mut().push(activated.receiver());
        Ok(activated.finish())
    }
}

struct SubscriptionView {
    probe: SourceProbe,
    total: u64,
    scale: u64,
}

impl View for SubscriptionView {
    fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        let scale = self.scale;
        cx.subscribe(
            "events",
            TestSource {
                probe: self.probe.clone(),
            },
            move |view, event, cx| {
                let increment = u64::from(event) * scale;
                view.total += increment;
                cx.update_resource(COUNT, |count| *count += increment)
                    .unwrap();
            },
        );
        TextProps::new("subscription")
    }
}

#[test]
fn subscription_publication_without_construction_time_execution_ports_fails_before_commit() {
    let mut app = Application::new();
    let window = AppWindowId::default();
    let scope = app
        .create_window_scope(
            ScopeKey::from_u128(0x8a00),
            "missing execution ports window",
            None,
        )
        .unwrap();
    app.bind_platform_window(window, scope).unwrap();
    app.provide_resource(scope, COUNT, 0).unwrap();
    let probe = SourceProbe::default();
    let view = app
        .new_entity(SubscriptionView {
            probe: probe.clone(),
            total: 0,
            scale: 1,
        })
        .unwrap();
    let mut windows = attach_window_ui(&mut app).unwrap();

    let error = windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            Rect::new(
                Point::new(Px(0.0), Px(0.0)),
                Size::new(Px(320.0), Px(180.0)),
            ),
            "missing-execution-ports-root",
            view.clone(),
        )
        .unwrap_err();

    assert!(
        matches!(
            &error,
            AuthoringError::WindowPublication(
                WindowPublicationError::SubscriptionExecutionUnavailable
            )
        ),
        "unexpected publication error: {error:?}"
    );
    assert!(probe.receivers.borrow().is_empty());
    assert_eq!(app.window_publication_head(scope).unwrap(), None);
    assert_eq!(view.read(&app, |view| view.total).unwrap(), 0);
    assert_eq!(app.restart_reason(), None);
}

#[test]
fn view_subscription_activates_only_after_commit_and_drains_through_current_membership() {
    let spawner = RetainedSpawner::default();
    let mut app = application_with_spawner(Arc::new(spawner.clone()));
    let window = AppWindowId::default();
    let scope = app
        .create_window_scope(ScopeKey::from_u128(0x8a03), "subscription window", None)
        .unwrap();
    app.bind_platform_window(window, scope).unwrap();
    app.provide_resource(scope, COUNT, 0).unwrap();
    let probe = SourceProbe::default();
    let view = app
        .new_entity(SubscriptionView {
            probe: probe.clone(),
            total: 0,
            scale: 1,
        })
        .unwrap();
    let mut windows = attach_window_ui(&mut app).unwrap();
    assert!(probe.receivers.borrow().is_empty());

    windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            Rect::new(
                Point::new(Px(0.0), Px(0.0)),
                Size::new(Px(320.0), Px(180.0)),
            ),
            "subscription-root",
            view.clone(),
        )
        .unwrap();

    assert_eq!(probe.receivers.borrow().len(), 1);
    probe.receivers.borrow()[0]
        .submit(Arc::<[u8]>::from([3]))
        .unwrap();
    assert_eq!(windows.drain_subscriptions(&mut app, window).unwrap(), 1);
    assert_eq!(view.read(&app, |view| view.total).unwrap(), 3);
    assert_eq!(app.read_resource(scope, COUNT, |count| *count).unwrap(), 3);

    view.update(&mut app, |view, _| view.scale = 10).unwrap();
    windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            Rect::new(
                Point::new(Px(0.0), Px(0.0)),
                Size::new(Px(320.0), Px(180.0)),
            ),
            "subscription-root",
            view.clone(),
        )
        .unwrap();
    assert_eq!(probe.receivers.borrow().len(), 1);
    probe.receivers.borrow()[0]
        .submit(Arc::<[u8]>::from([2]))
        .unwrap();
    assert_eq!(windows.drain_subscriptions(&mut app, window).unwrap(), 1);
    assert_eq!(view.read(&app, |view| view.total).unwrap(), 23);
    assert_eq!(app.read_resource(scope, COUNT, |count| *count).unwrap(), 23);

    assert!(
        windows
            .shutdown(&mut app, &mut support::FakeUiServices)
            .is_err()
    );
    assert_eq!(spawner.poll_drivers(), vec![Poll::Ready(())]);
    let _ = app.poll_async_work();
    windows
        .shutdown(&mut app, &mut support::FakeUiServices)
        .unwrap();
}

#[test]
fn cross_window_tear_out_retires_only_the_source_subscription_binding() {
    let spawner = RetainedSpawner::default();
    let mut app = application_with_spawner(Arc::new(spawner.clone()));
    let source_window = AppWindowId::default();
    let target_window = AppWindowId::from(slotmap::KeyData::from_ffi(2));
    let source_scope = app
        .create_window_scope(ScopeKey::from_u128(0x8a05), "source window", None)
        .unwrap();
    let target_scope = app
        .create_window_scope(ScopeKey::from_u128(0x8a06), "target window", None)
        .unwrap();
    app.bind_platform_window(source_window, source_scope)
        .unwrap();
    app.bind_platform_window(target_window, target_scope)
        .unwrap();
    app.provide_resource(source_scope, COUNT, 10).unwrap();
    app.provide_resource(target_scope, COUNT, 20).unwrap();
    let probe = SourceProbe::default();
    let view = app
        .new_entity(SubscriptionView {
            probe: probe.clone(),
            total: 0,
            scale: 1,
        })
        .unwrap();
    let weak = view.downgrade();
    let mut windows = attach_window_ui(&mut app).unwrap();
    let bounds = Rect::new(
        Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(320.0), Px(180.0)),
    );

    windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            source_window,
            bounds,
            "source-root",
            view.clone(),
        )
        .unwrap();
    windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            target_window,
            bounds,
            "target-root",
            view.clone(),
        )
        .unwrap();
    assert_eq!(probe.receivers.borrow().len(), 2);

    let receivers = probe.receivers.borrow();
    receivers[0].submit(Arc::<[u8]>::from([1])).unwrap();
    receivers[1].submit(Arc::<[u8]>::from([2])).unwrap();
    drop(receivers);
    assert_eq!(
        windows
            .drain_subscriptions(&mut app, source_window)
            .unwrap(),
        1
    );
    assert_eq!(
        windows
            .drain_subscriptions(&mut app, target_window)
            .unwrap(),
        1
    );
    assert_eq!(view.read(&app, |view| view.total).unwrap(), 3);
    assert_eq!(
        app.read_resource(source_scope, COUNT, |count| *count)
            .unwrap(),
        11
    );
    assert_eq!(
        app.read_resource(target_scope, COUNT, |count| *count)
            .unwrap(),
        22
    );

    windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            source_window,
            bounds,
            "source-root",
            TextProps::new("moved"),
        )
        .unwrap();
    assert!(
        probe.receivers.borrow()[0]
            .submit(Arc::<[u8]>::from([9]))
            .is_err()
    );
    probe.receivers.borrow()[1]
        .submit(Arc::<[u8]>::from([3]))
        .unwrap();
    assert_eq!(
        windows
            .drain_subscriptions(&mut app, source_window)
            .unwrap(),
        0
    );
    assert_eq!(
        windows
            .drain_subscriptions(&mut app, target_window)
            .unwrap(),
        1
    );
    assert_eq!(view.read(&app, |view| view.total).unwrap(), 6);
    assert_eq!(
        app.read_resource(target_scope, COUNT, |count| *count)
            .unwrap(),
        25
    );
    assert_eq!(spawner.poll_drivers(), vec![Poll::Ready(()), Poll::Pending]);
    let _ = app.poll_async_work();

    assert!(
        windows
            .shutdown(&mut app, &mut support::FakeUiServices)
            .is_err()
    );
    assert_eq!(spawner.poll_drivers(), vec![Poll::Ready(())]);
    let _ = app.poll_async_work();
    windows
        .shutdown(&mut app, &mut support::FakeUiServices)
        .unwrap();
    drop(view);
    assert!(weak.upgrade().is_none());
}

#[test]
fn post_commit_activation_failure_returns_the_committed_publication_id() {
    let mut app = application_with_spawner(Arc::new(RejectingReservationSpawner));
    let window = AppWindowId::default();
    let scope = app
        .create_window_scope(
            ScopeKey::from_u128(0x8a04),
            "failing subscription window",
            None,
        )
        .unwrap();
    app.bind_platform_window(window, scope).unwrap();
    app.provide_resource(scope, COUNT, 0).unwrap();
    let probe = SourceProbe::default();
    let view = app
        .new_entity(SubscriptionView {
            probe: probe.clone(),
            total: 0,
            scale: 1,
        })
        .unwrap();
    let mut windows = attach_window_ui(&mut app).unwrap();

    let error = windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            Rect::new(
                Point::new(Px(0.0), Px(0.0)),
                Size::new(Px(320.0), Px(180.0)),
            ),
            "subscription-root",
            view.clone(),
        )
        .unwrap_err();
    let AuthoringError::WindowSubscriptionActivationRestartRequired { publication } = error else {
        panic!("post-commit activation failure returned the wrong error: {error:?}");
    };

    assert_eq!(
        app.window_publication_head(scope).unwrap(),
        Some(publication)
    );
    assert!(probe.receivers.borrow().is_empty());
    assert_eq!(
        app.restart_reason(),
        Some(RuntimeRestartReason::UiPlacementWorkFailed)
    );
    windows
        .shutdown(&mut app, &mut support::FakeUiServices)
        .unwrap();
}
