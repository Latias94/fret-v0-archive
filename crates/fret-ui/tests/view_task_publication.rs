mod support;

use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};

use fret_core::{AppWindowId, Point, Px, Rect, Size};
use fret_runtime::execution::{
    DispatchPriority, FutureDrain, FutureDrainClaimed, FutureSpawnRejectReason,
    FutureSpawnRejected, FutureSpawner, Runnable, SendDriver, SendDriverPermit,
};
use fret_runtime::resource::{ScopeId, ScopeKey};
use fret_runtime::task::{Task, TaskStatus};
use fret_runtime::{Application, Dispatcher, ExecCapabilities};
use fret_ui::element::TextProps;
use fret_ui::publication::WindowUiRuntime;

fn attach_window_ui(
    app: &mut Application,
) -> Result<WindowUiRuntime, fret_ui::authoring::AuthoringError> {
    // SAFETY: this mechanism test owns the complete Application/Window UI lifecycle.
    unsafe { WindowUiRuntime::attach_unchecked(app) }
}
use fret_ui::{IntoElement, View, ViewCx};
use slotmap::KeyData;

struct TestDispatcher;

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
        assert_eq!(window, None, "Entity Tasks use the app-wide wake lane");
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
    fn complete_next(&self) {
        let mut driver = self.drivers.lock().unwrap().remove(0);
        let mut cx = Context::from_waker(Waker::noop());
        assert_eq!(Pin::new(&mut driver).poll(&mut cx), Poll::Ready(()));
    }
}

struct TaskView {
    value: u32,
    task: Option<Task>,
}

impl View for TaskView {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        TextProps::new(self.value.to_string())
    }
}

fn bind_window(app: &mut Application, raw: u64) -> (AppWindowId, ScopeId) {
    let window = AppWindowId::from(KeyData::from_ffi(raw));
    let scope = app
        .create_window_scope(ScopeKey::from_u128(u128::from(raw)), "Task window", None)
        .unwrap();
    app.bind_platform_window(window, scope).unwrap();
    (window, scope)
}

fn bounds() -> Rect {
    Rect::new(
        Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(320.0), Px(180.0)),
    )
}

#[test]
fn entity_task_is_window_independent_and_invalidates_only_current_placements() {
    let spawner = RetainedSpawner::default();
    let mut app = fret_runtime::execution::integration::new_application_with_execution_ports(
        Arc::new(TestDispatcher),
        Arc::new(spawner.clone()),
    );
    let (first_window, first_scope) = bind_window(&mut app, 0x8b01);
    let (second_window, second_scope) = bind_window(&mut app, 0x8b02);
    let view = app
        .new_entity(TaskView {
            value: 0,
            task: None,
        })
        .unwrap();
    let mut windows = attach_window_ui(&mut app).unwrap();
    let first_publication = windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            first_window,
            bounds(),
            "first Task placement",
            view.clone(),
        )
        .unwrap();
    let second_publication = windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            second_window,
            bounds(),
            "second Task placement",
            view.clone(),
        )
        .unwrap();

    view.update(&mut app, |state, cx| {
        state.task = Some(
            cx.task("both placements", async { 1 }, |state, output, _cx| {
                state.value = output;
                state.task.take();
            })
            .unwrap(),
        );
    })
    .unwrap();
    app.take_invalidated_view_placements();
    spawner.complete_next();
    let _ = app.poll_async_work();

    let invalidated = app.take_invalidated_view_placements();
    assert_eq!(invalidated.len(), 2);
    assert!(invalidated.iter().any(|entry| {
        entry.window_scope() == first_scope && entry.publication_id() == first_publication
    }));
    assert!(invalidated.iter().any(|entry| {
        entry.window_scope() == second_scope && entry.publication_id() == second_publication
    }));

    view.update(&mut app, |state, cx| {
        state.task = Some(
            cx.task(
                "survive placement retirement",
                async { 2 },
                |state, output, _cx| {
                    state.value = output;
                    state.task.take();
                },
            )
            .unwrap(),
        );
    })
    .unwrap();
    windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            first_window,
            bounds(),
            "retired Task placement",
            TextProps::new("retired"),
        )
        .unwrap();
    app.take_invalidated_view_placements();
    assert_eq!(
        view.read(&app, |state| state.task.as_ref().unwrap().status())
            .unwrap(),
        TaskStatus::Queued
    );

    spawner.complete_next();
    let _ = app.poll_async_work();

    assert_eq!(view.read(&app, |state| state.value).unwrap(), 2);
    let invalidated = app.take_invalidated_view_placements();
    assert_eq!(invalidated.len(), 1);
    assert_eq!(invalidated[0].window_scope(), second_scope);
    assert_eq!(invalidated[0].publication_id(), second_publication);
    windows
        .shutdown(&mut app, &mut support::FakeUiServices)
        .unwrap();
}
