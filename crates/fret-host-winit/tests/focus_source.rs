use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Wake, Waker};

use fret_core::{AppWindowId, Point, Px, Rect, Size};
use fret_host_winit::window_sources::{FocusSource, FocusSourceGeneration, FocusSourceHub};
use fret_runtime::execution::{
    DispatchPriority, FutureDrain, FutureDrainClaimed, FutureSpawnRejectReason,
    FutureSpawnRejected, FutureSpawner, Runnable, SendDriver, SendDriverPermit,
};
use fret_runtime::resource::{ScopeId, ScopeKey};
use fret_runtime::{Application, Dispatcher, ExecCapabilities};
use fret_ui::element::TextProps;
use fret_ui::publication::WindowUiRuntime;
use fret_ui::{IntoElement, View, ViewCx};
use winit::event::WindowEvent;

fn attach_window_ui(
    app: &mut Application,
) -> Result<WindowUiRuntime, fret_ui::authoring::AuthoringError> {
    // SAFETY: this host mechanism test owns the complete Application/Window UI lifecycle.
    unsafe { WindowUiRuntime::attach_unchecked(app) }
}

#[derive(Default)]
struct NoopDispatcher {
    wakes: Mutex<Vec<Option<AppWindowId>>>,
}

impl NoopDispatcher {
    fn take_wakes(&self) -> Vec<Option<AppWindowId>> {
        std::mem::take(
            &mut *self
                .wakes
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
        )
    }
}

// SAFETY: this test dispatcher executes or drops every submitted closure synchronously and retains
// no patch-domain code.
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

#[derive(Clone, Default)]
struct RetainedSpawner {
    drivers: Arc<Mutex<Vec<SendDriver>>>,
}

impl RetainedSpawner {
    fn poll_drivers(&self) -> Vec<Poll<()>> {
        struct NoopWake;

        impl Wake for NoopWake {
            fn wake(self: Arc<Self>) {}
        }

        let waker = Waker::from(Arc::new(NoopWake));
        let mut context = Context::from_waker(&waker);
        self.drivers
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .iter_mut()
            .map(|driver| Pin::new(driver).poll(&mut context))
            .collect()
    }
}

// SAFETY: every accepted driver is retained until the test polls or drops it, and reservations
// submit exactly once into the same retained collection.
unsafe impl FutureSpawner for RetainedSpawner {
    fn spawn_send(&self, driver: SendDriver) -> Result<(), FutureSpawnRejected<SendDriver>> {
        self.drivers
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(driver);
        Ok(())
    }

    fn reserve_send(&self) -> Result<SendDriverPermit, FutureSpawnRejectReason> {
        let drivers = self.drivers.clone();
        Ok(unsafe {
            SendDriverPermit::new(
                move |driver| {
                    drivers
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                        .push(driver);
                },
                || {},
            )
        })
    }

    fn begin_close(&self) -> Result<FutureDrain, FutureDrainClaimed> {
        Ok(Box::pin(std::future::ready(Ok(()))))
    }
}

struct DroppingSpawner;

// SAFETY: accepted drivers are dropped exactly once, while reserved submission remains infallible.
// Dropping during submission intentionally exercises the adapter's activation/unregister race.
unsafe impl FutureSpawner for DroppingSpawner {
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

struct FocusView {
    source: FocusSource,
    events: Vec<bool>,
}

impl View for FocusView {
    fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        cx.subscribe("native-focus", self.source.clone(), |view, focused, _cx| {
            view.events.push(focused);
        });
        TextProps::new("focus source")
    }
}

fn setup(
    mut app: Application,
    source: FocusSource,
) -> (
    Application,
    AppWindowId,
    ScopeId,
    fret_runtime::Entity<FocusView>,
) {
    let window = AppWindowId::default();
    let scope = app
        .create_window_scope(
            ScopeKey::from_u128(0xf0c0_0001),
            "focus source window",
            None,
        )
        .unwrap();
    app.bind_platform_window(window, scope).unwrap();
    let view = app
        .new_entity(FocusView {
            source,
            events: Vec::new(),
        })
        .unwrap();
    (app, window, scope, view)
}

fn publish(
    windows: &mut WindowUiRuntime,
    app: &mut Application,
    window: AppWindowId,
    view: fret_runtime::Entity<FocusView>,
) -> Result<(), fret_ui::AuthoringError> {
    windows
        .publish_window(
            app,
            &mut fret_render::NullRenderServices,
            window,
            Rect::new(
                Point::new(Px(0.0), Px(0.0)),
                Size::new(Px(320.0), Px(180.0)),
            ),
            "native-focus-root",
            view,
        )
        .map(|_| ())
}

#[test]
fn real_focus_event_registers_dispatches_unregisters_and_fences_late_ingress() {
    let dispatcher = Arc::new(NoopDispatcher::default());
    let hub = FocusSourceHub::new();
    let generation = FocusSourceGeneration::INITIAL;
    let spawner = RetainedSpawner::default();
    let app = fret_runtime::execution::integration::new_application_with_execution_ports(
        dispatcher.clone(),
        Arc::new(spawner.clone()),
    );
    let (mut app, window, _scope, view) = setup(app, hub.source(generation));
    let mut windows = attach_window_ui(&mut app).unwrap();

    publish(&mut windows, &mut app, window, view.clone()).unwrap();
    assert!(dispatcher.take_wakes().is_empty());

    let dispatched = hub
        .handle_window_event(window, &WindowEvent::Focused(true))
        .expect("Focused must map to the focus source");
    assert_eq!(dispatched.matched(), 1);
    assert_eq!(dispatched.submitted(), 1);
    assert_eq!(dispatched.fenced(), 0);
    assert_eq!(dispatcher.take_wakes(), [Some(window)]);
    assert_eq!(windows.drain_subscriptions(&mut app, window).unwrap(), 1);
    assert_eq!(view.read(&app, |view| view.events.clone()).unwrap(), [true]);
    assert!(!app.poll_async_work().needs_repoll());

    let focus_lost = hub
        .handle_window_event(window, &WindowEvent::Focused(false))
        .expect("Focused must deliver focus loss while the source is active");
    assert_eq!(focus_lost.matched(), 1);
    assert_eq!(focus_lost.submitted(), 1);
    assert_eq!(dispatcher.take_wakes(), [Some(window)]);
    assert_eq!(windows.drain_subscriptions(&mut app, window).unwrap(), 1);
    assert_eq!(
        view.read(&app, |view| view.events.clone()).unwrap(),
        [true, false]
    );

    assert!(
        windows
            .shutdown(&mut app, &mut fret_render::NullRenderServices)
            .is_err()
    );
    let late = hub
        .handle_window_event(window, &WindowEvent::Focused(true))
        .expect("Focused remains mapped while physical unregister is pending");
    assert_eq!(late.matched(), 1);
    assert_eq!(late.submitted(), 0);
    assert_eq!(late.fenced(), 1);
    assert_eq!(
        view.read(&app, |view| view.events.clone()).unwrap(),
        [true, false]
    );

    assert_eq!(spawner.poll_drivers(), [Poll::Ready(())]);
    let _ = app.poll_async_work();
    windows
        .shutdown(&mut app, &mut fret_render::NullRenderServices)
        .unwrap();

    let after_unregister = hub
        .handle_window_event(window, &WindowEvent::Focused(false))
        .expect("Focused remains a recognized winit event");
    assert_eq!(after_unregister.matched(), 0);
}

#[test]
fn driver_drop_during_activation_cannot_publish_or_resurrect_registration() {
    let dispatcher = Arc::new(NoopDispatcher::default());
    let hub = FocusSourceHub::new();
    let generation = FocusSourceGeneration::new(7);
    let app = fret_runtime::execution::integration::new_application_with_execution_ports(
        dispatcher,
        Arc::new(DroppingSpawner),
    );
    let (mut app, window, _scope, view) = setup(app, hub.source(generation));
    let mut windows = attach_window_ui(&mut app).unwrap();

    assert!(publish(&mut windows, &mut app, window, view).is_err());

    let report = hub
        .handle_window_event(window, &WindowEvent::Focused(true))
        .expect("Focused remains a recognized winit event");
    assert_eq!(report.matched(), 0);
}
