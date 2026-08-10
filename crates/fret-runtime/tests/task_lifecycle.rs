mod support;

use std::cell::Cell;
use std::future::Future;
use std::panic::{AssertUnwindSafe, catch_unwind, panic_any};
use std::pin::Pin;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::task::{Context, Poll, Wake, Waker};
use std::thread;
use std::time::Duration;

use fret_runtime::census::CodeCarrierKind;
use fret_runtime::execution::{DispatchPriority, Dispatcher, Runnable, SendDriver};
use fret_runtime::owner::OwnerState;
use fret_runtime::restart::RuntimeRestartReason;
use fret_runtime::task::{TaskCancellation, TaskError, TaskStatus, TaskTicket};
use fret_runtime::{Application, ExecCapabilities};

use support::{PanicWakerConfig, panic_waker};

struct DropProbe(Arc<AtomicUsize>);

impl Drop for DropProbe {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

struct PanicWhileDropping;

impl Drop for PanicWhileDropping {
    fn drop(&mut self) {
        panic!("panic payload drop failed");
    }
}

struct TaskDispatchCallbackPanic;
struct TaskOwnerReapPanic;

struct PanickingTaskOwnerValue(Rc<Cell<u32>>);

impl Drop for PanickingTaskOwnerValue {
    fn drop(&mut self) {
        self.0.set(self.0.get() + 1);
        panic_any(TaskOwnerReapPanic);
    }
}

struct PanicOnPoll;

impl Future for PanicOnPoll {
    type Output = u32;

    fn poll(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<Self::Output> {
        panic!("task future poll failed");
    }
}

struct PanicOnFutureDrop(Arc<AtomicUsize>);

impl Future for PanicOnFutureDrop {
    type Output = u32;

    fn poll(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<Self::Output> {
        Poll::Pending
    }
}

impl Drop for PanicOnFutureDrop {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
        panic!("task future drop failed");
    }
}

struct NeverReady;

impl Future for NeverReady {
    type Output = u32;

    fn poll(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<Self::Output> {
        Poll::Pending
    }
}

struct PanicWake;

impl Wake for PanicWake {
    fn wake(self: Arc<Self>) {
        panic!("task wake failed");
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

trait TaskTicketTestExt<T> {
    fn into_test_runnable<F>(self, task: F) -> Runnable
    where
        T: Send + 'static,
        F: FnOnce(TaskCancellation) -> T + Send + 'static;

    fn into_test_send_driver<F, Fut>(self, task: F) -> SendDriver
    where
        T: Send + 'static,
        F: FnOnce(TaskCancellation) -> Fut + Send + 'static,
        Fut: Future<Output = T> + Send + 'static;
}

impl<T> TaskTicketTestExt<T> for TaskTicket<T> {
    fn into_test_runnable<F>(self, task: F) -> Runnable
    where
        T: Send + 'static,
        F: FnOnce(TaskCancellation) -> T + Send + 'static,
    {
        self.into_runnable(task, Arc::new(NoopDispatcher), None)
    }

    fn into_test_send_driver<F, Fut>(self, task: F) -> SendDriver
    where
        T: Send + 'static,
        F: FnOnce(TaskCancellation) -> Fut + Send + 'static,
        Fut: Future<Output = T> + Send + 'static,
    {
        self.into_send_driver(task, Arc::new(NoopDispatcher), None)
    }
}

trait RunnableTestExt {
    fn run(self);
}

impl RunnableTestExt for Runnable {
    fn run(self) {
        self();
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
        panic!("task dispatcher wake failed");
    }

    fn exec_capabilities(&self) -> ExecCapabilities {
        ExecCapabilities::default()
    }
}

impl Drop for PanicWakeAndDropDispatcher {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
        panic!("task dispatcher drop failed");
    }
}

struct ThreadDropProbe(mpsc::Sender<thread::ThreadId>);

impl Drop for ThreadDropProbe {
    fn drop(&mut self) {
        let _ = self.0.send(thread::current().id());
    }
}

struct PanicOutput;

impl Drop for PanicOutput {
    fn drop(&mut self) {
        panic!("task output drop failed");
    }
}

#[test]
fn queued_task_is_cancelled_without_invoking_user_code_and_acknowledges() {
    let mut app = Application::new();
    let entity = app.new_entity(()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let ran = Arc::new(AtomicUsize::new(0));
    let (task, ticket) = app.register_task::<()>(origin, "queued task").unwrap();
    let runnable = ticket.into_test_runnable({
        let ran = ran.clone();
        move |_| {
            ran.fetch_add(1, Ordering::SeqCst);
        }
    });

    assert_eq!(app.census().count(origin, CodeCarrierKind::AsyncWork), 1);
    drop(entity);
    assert!(task.is_cancel_requested());

    runnable.run();
    let _ = app.poll_async_work();

    assert_eq!(ran.load(Ordering::SeqCst), 0);
    assert_eq!(task.status(), TaskStatus::Cancelled);
    assert_eq!(app.census().count(origin, CodeCarrierKind::AsyncWork), 0);
    assert_eq!(app.census().owner_total(origin.owner()), 0);
}

#[test]
fn running_cooperative_task_drops_old_values_before_owner_close_finishes() {
    let mut app = Application::new();
    let entity = app.new_entity(()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let dropped = Arc::new(AtomicUsize::new(0));
    let (started_tx, started_rx) = mpsc::channel();
    let (task, ticket) = app.register_task::<()>(origin, "cooperative task").unwrap();
    let runnable = ticket.into_test_runnable({
        let dropped = dropped.clone();
        move |cancel| {
            let _probe = DropProbe(dropped);
            started_tx.send(()).unwrap();
            while !cancel.is_cancelled() {
                thread::yield_now();
            }
        }
    });
    let worker = thread::spawn(move || runnable.run());
    started_rx.recv_timeout(Duration::from_secs(1)).unwrap();

    drop(entity);
    assert!(task.is_cancel_requested());
    worker.join().unwrap();
    assert_eq!(dropped.load(Ordering::SeqCst), 1);

    let _ = app.poll_async_work();

    assert_eq!(task.status(), TaskStatus::Cancelled);
    assert_eq!(app.census().owner_total(origin.owner()), 0);
    assert!(app.restart_reason().is_none());
}

#[test]
fn entity_value_is_retained_until_running_task_acknowledges() {
    let mut app = Application::new();
    let dropped = Arc::new(AtomicUsize::new(0));
    let entity = app.new_entity(DropProbe(dropped.clone())).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let (started_tx, started_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let (_task, ticket) = app.register_task::<()>(origin, "entity blocker").unwrap();
    let runnable = ticket.into_test_runnable(move |_| {
        started_tx.send(()).unwrap();
        release_rx.recv().unwrap();
    });
    let worker = thread::spawn(move || runnable.run());
    started_rx.recv_timeout(Duration::from_secs(1)).unwrap();

    drop(entity);
    let _ = app.poll_async_work();
    assert_eq!(dropped.load(Ordering::SeqCst), 0);

    release_tx.send(()).unwrap();
    worker.join().unwrap();
    let _ = app.poll_async_work();
    assert_eq!(dropped.load(Ordering::SeqCst), 1);
    assert_eq!(app.census().owner_total(origin.owner()), 0);
}

#[test]
fn completed_output_is_dispatched_under_runtime_control() {
    let mut app = Application::new();
    let entity = app.new_entity(()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let (task, ticket) = app.register_task::<u32>(origin, "completed task").unwrap();

    ticket.into_test_runnable(|_| 41).run();
    assert_eq!(task.status(), TaskStatus::Completed);
    assert_eq!(app.census().count(origin, CodeCarrierKind::AsyncWork), 1);

    let mut applied = None;
    app.dispatch_task::<u32>(&task, |app, output| {
        assert_eq!(
            app.census().count(origin, CodeCarrierKind::AsyncWork),
            1,
            "the Task carrier remains live while typed output is interpreted"
        );
        applied = Some(output + 1);
    })
    .unwrap();

    assert_eq!(applied, Some(42));
    assert_eq!(app.census().count(origin, CodeCarrierKind::AsyncWork), 0);
    drop(entity);
}

#[test]
fn completed_non_clone_output_moves_into_application_state() {
    struct NonCloneOutput(String);

    let mut app = Application::new();
    let entity = app.new_entity(()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let (task, ticket) = app
        .register_task::<NonCloneOutput>(origin, "owned task output")
        .unwrap();
    ticket
        .into_test_runnable(|_| NonCloneOutput("moved".to_owned()))
        .run();

    let mut output = None;
    app.dispatch_task::<NonCloneOutput>(&task, |_app, value| output = Some(value.0))
        .unwrap();

    assert_eq!(output.as_deref(), Some("moved"));
    assert_eq!(app.census().count(origin, CodeCarrierKind::AsyncWork), 0);
}

#[test]
fn task_callback_panic_unregisters_outer_lease_without_reaping_incomplete_cleanup() {
    let mut app = Application::new();
    let entity = app.new_entity(()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let (task, ticket) = app
        .register_task::<u32>(origin, "panicking dispatch")
        .unwrap();
    ticket.into_test_runnable(|_| 7).run();

    let reaper_drops = Rc::new(Cell::new(0));
    let pending = app
        .new_entity(PanickingTaskOwnerValue(Rc::clone(&reaper_drops)))
        .unwrap();
    let pending_origin = app.entity_origin(pending.id()).unwrap();
    let blocker = app
        .begin_frame(pending_origin, "pending Task owner blocker")
        .unwrap();
    drop(pending);
    assert_eq!(reaper_drops.get(), 0);

    let panic = catch_unwind(AssertUnwindSafe(|| {
        let _ = app.dispatch_task::<u32>(&task, move |_, _| -> () {
            let _blocker = blocker;
            panic_any(TaskDispatchCallbackPanic);
        });
    }))
    .expect_err("the Task callback must unwind");

    assert!(panic.is::<TaskDispatchCallbackPanic>());
    assert_eq!(reaper_drops.get(), 0);
    assert_eq!(
        app.census().count(origin, CodeCarrierKind::ActiveExecution),
        0
    );
    assert!(matches!(
        app.restart_reason(),
        Some(RuntimeRestartReason::TaskDispatchPanicked { task: id, .. }) if id == task.id()
    ));

    let shutdown = catch_unwind(AssertUnwindSafe(|| drop(app)));
    assert!(shutdown.is_err());
    assert_eq!(reaper_drops.get(), 1);
}

#[test]
fn completion_first_then_cancel_reports_and_reaps_abandonment_consistently() {
    let mut app = Application::new();
    let entity = app.new_entity(()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let output_drops = Arc::new(AtomicUsize::new(0));
    let (task, ticket) = app
        .register_task::<DropProbe>(origin, "completion-first abandonment")
        .unwrap();

    ticket
        .into_test_runnable({
            let output_drops = output_drops.clone();
            move |_| DropProbe(output_drops)
        })
        .run();
    assert_eq!(task.status(), TaskStatus::Completed);
    assert!(!task.is_cancel_requested());

    task.cancel();

    assert_eq!(task.status(), TaskStatus::Cancelled);
    assert!(task.is_cancel_requested());
    let _ = app.poll_async_work();
    assert_eq!(output_drops.load(Ordering::SeqCst), 1);
    assert_eq!(app.census().count(origin, CodeCarrierKind::AsyncWork), 0);
    drop(entity);
}

#[test]
fn non_cooperative_task_times_out_without_waiting_or_forging_quiescence() {
    let mut app = Application::new();
    app.set_quiescence_timeout(Duration::ZERO);
    let entity = app.new_entity(()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let (started_tx, started_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let (task, ticket) = app.register_task::<()>(origin, "blocked worker").unwrap();
    let runnable = ticket.into_test_runnable(move |_| {
        started_tx.send(()).unwrap();
        release_rx.recv().unwrap();
    });
    let worker = thread::spawn(move || runnable.run());
    started_rx.recv_timeout(Duration::from_secs(1)).unwrap();

    drop(entity);
    let _ = app.poll_async_work();

    let Some(RuntimeRestartReason::Quiescence(reason)) = app.restart_reason() else {
        panic!("a non-cooperative task must require restart");
    };
    assert_eq!(reason.owner(), origin.owner());
    assert!(
        reason
            .blockers()
            .iter()
            .any(|blocker| blocker.task() == Some(task.id()) && blocker.label() == "blocked worker")
    );
    assert_eq!(
        app.census().count(origin, CodeCarrierKind::AsyncWork),
        1,
        "timeout must not forge zero"
    );

    release_tx.send(()).unwrap();
    worker.join().unwrap();
    let _ = app.poll_async_work();
    assert!(app.restart_reason().is_some(), "restart is sticky");
    assert_eq!(
        app.owner_state(origin.owner()).unwrap(),
        OwnerState::Closing,
        "a timeout is terminal and must never be converted into a later proof"
    );
    assert_ne!(
        app.census().owner_total(origin.owner()),
        0,
        "the timed-out owner remains fenced until supervised restart"
    );
}

#[test]
fn duration_max_disables_the_quiescence_deadline() {
    let mut app = Application::new();
    app.set_quiescence_timeout(Duration::MAX);
    let entity = app.new_entity(()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let (_task, ticket) = app
        .register_task::<()>(origin, "unbounded quiescence task")
        .unwrap();
    let runnable = ticket.into_test_runnable(|_| ());

    drop(entity);
    let _ = app.poll_async_work();

    assert!(app.restart_reason().is_none());
    assert_eq!(app.next_quiescence_deadline(), None);
    assert_eq!(
        app.owner_state(origin.owner()).unwrap(),
        OwnerState::Closing
    );

    drop(runnable);
    let _ = app.poll_async_work();
    assert_eq!(app.census().owner_total(origin.owner()), 0);
}

#[test]
fn terminal_ack_before_deadline_remains_valid_when_reaped_after_deadline() {
    let mut app = Application::new();
    app.set_quiescence_timeout(Duration::from_millis(100));
    let entity = app.new_entity(()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let (task, ticket) = app
        .register_task::<()>(origin, "early terminal acknowledgement")
        .unwrap();
    let runnable = ticket.into_test_runnable(|_| ());

    drop(entity);
    runnable.run();
    assert_eq!(task.status(), TaskStatus::Cancelled);
    thread::sleep(Duration::from_millis(150));
    let _ = app.poll_async_work();

    assert!(app.restart_reason().is_none());
    assert_eq!(app.census().owner_total(origin.owner()), 0);
}

#[test]
fn finite_quiescence_deadline_is_visible_to_the_host_scheduler() {
    let mut app = Application::new();
    app.set_quiescence_timeout(Duration::from_secs(1));
    let entity = app.new_entity(()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let (_task, ticket) = app
        .register_task::<()>(origin, "scheduled quiescence deadline")
        .unwrap();
    let runnable = ticket.into_test_runnable(|_| ());

    drop(entity);

    assert!(app.next_quiescence_deadline().is_some());
    drop(runnable);
    let _ = app.poll_async_work();
    assert_eq!(app.next_quiescence_deadline(), None);
}

#[test]
fn task_from_an_extension_requires_an_activation_capability() {
    let mut app = Application::new();
    let extension = fret_runtime::ExtensionId::from_u128(0xA1);
    let contribution = fret_runtime::LocalContributionKey::from_u128(0xA2);
    let mut registrar =
        fret_runtime::ExtensionRegistrar::new(fret_runtime::ExtensionManifest::new(
            extension,
            "task-extension",
            fret_runtime::ExtensionVersion::new(1, 0, 0),
        ))
        .unwrap();
    registrar
        .declare_owned_capability(contribution, fret_runtime::ExtensionContributionKind::Task)
        .unwrap();
    let mut commit = app.install_extension(registrar.finish()).unwrap();
    let activation = commit.take_activation(extension).unwrap();

    let (task, ticket) = app
        .activate_extension(activation, |cx| {
            cx.register_task::<u32>(contribution, "extension task")
        })
        .unwrap();
    ticket.into_test_runnable(|_| 7).run();
    let mut output = None;
    app.dispatch_task::<u32>(&task, |_app, value| output = Some(value))
        .unwrap();
    assert_eq!(output, Some(7));
    assert_eq!(task.status(), TaskStatus::Completed);
    assert!(!task.is_cancel_requested());
}

#[test]
fn extension_session_retains_a_dropped_task_handle_until_uninstall() {
    let mut app = Application::new();
    let extension = fret_runtime::ExtensionId::from_u128(0xA3);
    let contribution = fret_runtime::LocalContributionKey::from_u128(0xA4);
    let mut registrar =
        fret_runtime::ExtensionRegistrar::new(fret_runtime::ExtensionManifest::new(
            extension,
            "retained-task-extension",
            fret_runtime::ExtensionVersion::new(1, 0, 0),
        ))
        .unwrap();
    registrar
        .declare_owned_capability(contribution, fret_runtime::ExtensionContributionKind::Task)
        .unwrap();
    let mut commit = app.install_extension(registrar.finish()).unwrap();
    let activation = commit.take_activation(extension).unwrap();
    let (task, ticket) = app
        .activate_extension(activation, |cx| {
            cx.register_task::<()>(contribution, "retained extension task")
        })
        .unwrap();
    let cancellation = Arc::new(Mutex::new(None));
    let observed_cancellation = cancellation.clone();
    let mut driver = ticket.into_test_send_driver(move |token| {
        *observed_cancellation.lock().unwrap() = Some(token);
        std::future::pending::<()>()
    });
    let mut cx = Context::from_waker(Waker::noop());
    assert!(matches!(Pin::new(&mut driver).poll(&mut cx), Poll::Pending));

    drop(task);
    assert!(
        !cancellation
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .is_cancelled(),
        "dropping the observation handle must not cancel session-owned work"
    );

    let mut transaction = app.begin_uninstall_extension(extension).unwrap();
    assert!(
        cancellation
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .is_cancelled(),
        "closing the exact Extension generation must cancel its retained Task"
    );
    assert!(matches!(
        app.poll_extension_transaction(&mut transaction),
        Poll::Pending
    ));
    assert!(matches!(
        Pin::new(&mut driver).poll(&mut cx),
        Poll::Ready(())
    ));
    let _ = app.poll_async_work();
    assert!(matches!(
        app.poll_extension_transaction(&mut transaction),
        Poll::Ready(Ok(_))
    ));
    assert!(app.restart_reason().is_none());
}

#[test]
fn dispatching_a_cancelled_task_reports_a_typed_error() {
    let mut app = Application::new();
    let entity = app.new_entity(()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let (task, ticket) = app.register_task::<u32>(origin, "cancelled task").unwrap();
    task.cancel();
    ticket.into_test_runnable(|_| 7).run();
    let _ = app.poll_async_work();

    assert!(matches!(
        app.dispatch_task::<u32>(&task, |_app, output| {
            let _ = output;
        }),
        Err(TaskError::Stale { .. } | TaskError::Cancelled { .. })
    ));
}

#[test]
fn panic_payload_drop_failure_quarantines_the_task_carrier() {
    let mut app = Application::new();
    let entity = app.new_entity(()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let (task, ticket) = app.register_task::<u32>(origin, "panicking task").unwrap();

    ticket
        .into_test_runnable(|_| -> u32 { panic_any(PanicWhileDropping) })
        .run();
    let _ = app.poll_async_work();

    assert_eq!(task.status(), TaskStatus::Quarantined);
    assert!(matches!(
        app.restart_reason(),
        Some(RuntimeRestartReason::TaskPanicked { task: id, .. }) if id == task.id()
    ));
    assert_eq!(
        app.census().count(origin, CodeCarrierKind::AsyncWork),
        1,
        "a quarantined panic payload must prevent false zero"
    );
}

#[test]
fn task_future_poll_panic_acknowledges_before_runtime_reap() {
    let mut app = Application::new();
    let entity = app.new_entity(()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let (task, ticket) = app.register_task::<u32>(origin, "poll panic").unwrap();
    let mut future = ticket.into_test_send_driver(|_| PanicOnPoll);
    let waker = Waker::noop();
    let mut cx = Context::from_waker(waker);

    assert!(matches!(
        Pin::new(&mut future).poll(&mut cx),
        Poll::Ready(())
    ));
    assert_eq!(task.status(), TaskStatus::Panicked);
    assert_eq!(app.census().count(origin, CodeCarrierKind::AsyncWork), 1);

    let _ = app.poll_async_work();

    assert!(matches!(
        app.restart_reason(),
        Some(RuntimeRestartReason::TaskPanicked { task: id, .. }) if id == task.id()
    ));
    assert_eq!(app.census().count(origin, CodeCarrierKind::AsyncWork), 0);
    drop(entity);
}

#[test]
fn task_future_drop_panic_is_acknowledged_only_after_destructor_runs() {
    let mut app = Application::new();
    let entity = app.new_entity(()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let dropped = Arc::new(AtomicUsize::new(0));
    let (task, ticket) = app
        .register_task::<u32>(origin, "future drop panic")
        .unwrap();
    let mut future = ticket.into_test_send_driver({
        let dropped = dropped.clone();
        move |_| PanicOnFutureDrop(dropped)
    });
    let waker = Waker::noop();
    let mut cx = Context::from_waker(waker);

    assert!(matches!(Pin::new(&mut future).poll(&mut cx), Poll::Pending));
    task.cancel();
    assert!(matches!(
        Pin::new(&mut future).poll(&mut cx),
        Poll::Ready(())
    ));
    assert_eq!(dropped.load(Ordering::SeqCst), 1);
    assert_eq!(task.status(), TaskStatus::Panicked);

    let _ = app.poll_async_work();

    assert!(matches!(
        app.restart_reason(),
        Some(RuntimeRestartReason::TaskPanicked { task: id, .. }) if id == task.id()
    ));
    assert_eq!(app.census().count(origin, CodeCarrierKind::AsyncWork), 0);
    drop(entity);
}

#[test]
fn quarantine_from_a_panicking_waker_is_sticky_through_future_drop() {
    let mut app = Application::new();
    let entity = app.new_entity(()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let (task, ticket) = app.register_task::<u32>(origin, "panic wake").unwrap();
    let dispatcher = Arc::new(CountingWakeDispatcher::default());
    let mut future = ticket.into_send_driver(|_| NeverReady, dispatcher.clone(), None);
    let waker = Waker::from(Arc::new(PanicWake));
    let mut cx = Context::from_waker(&waker);

    assert!(matches!(Pin::new(&mut future).poll(&mut cx), Poll::Pending));
    task.cancel();
    assert_eq!(task.status(), TaskStatus::Quarantined);
    assert_eq!(dispatcher.wakes.load(Ordering::SeqCst), 1);

    drop(future);

    assert_eq!(task.status(), TaskStatus::Quarantined);
    assert_eq!(dispatcher.wakes.load(Ordering::SeqCst), 1);
    let _ = app.poll_async_work();
    assert!(matches!(
        app.restart_reason(),
        Some(RuntimeRestartReason::TaskPanicked { task: id, .. }) if id == task.id()
    ));
    assert_eq!(app.census().count(origin, CodeCarrierKind::AsyncWork), 1);
}

#[test]
fn task_waker_clone_and_payload_drop_panics_quarantine_without_unwinding() {
    let mut app = Application::new();
    let entity = app.new_entity(()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let (task, ticket) = app.register_task::<u32>(origin, "clone panic").unwrap();
    let dispatcher = Arc::new(CountingWakeDispatcher::default());
    let mut driver = ticket.into_send_driver(|_| NeverReady, dispatcher.clone(), None);
    let waker = panic_waker(PanicWakerConfig {
        clone_panics: true,
        payload_drop_panics: true,
        ..PanicWakerConfig::default()
    });
    let mut cx = Context::from_waker(&waker);

    assert!(matches!(
        Pin::new(&mut driver).poll(&mut cx),
        Poll::Ready(())
    ));
    assert_eq!(task.status(), TaskStatus::Quarantined);
    assert_eq!(dispatcher.wakes.load(Ordering::SeqCst), 1);
    let _ = app.poll_async_work();
    assert!(matches!(
        app.restart_reason(),
        Some(RuntimeRestartReason::TaskPanicked { task: id, .. }) if id == task.id()
    ));
    assert_eq!(app.census().count(origin, CodeCarrierKind::AsyncWork), 1);
}

#[test]
fn task_candidate_waker_drop_panic_quarantines_without_false_zero() {
    let mut app = Application::new();
    let entity = app.new_entity(()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let (task, ticket) = app
        .register_task::<u32>(origin, "candidate waker drop panic")
        .unwrap();
    let dispatcher = Arc::new(CountingWakeDispatcher::default());
    let mut driver = ticket.into_send_driver(|_| NeverReady, dispatcher.clone(), None);
    let waker = panic_waker(PanicWakerConfig {
        drop_panics: 1,
        ..PanicWakerConfig::default()
    });
    let mut cx = Context::from_waker(&waker);

    assert!(matches!(Pin::new(&mut driver).poll(&mut cx), Poll::Pending));
    assert!(matches!(
        Pin::new(&mut driver).poll(&mut cx),
        Poll::Ready(())
    ));
    assert_eq!(task.status(), TaskStatus::Quarantined);
    assert_eq!(dispatcher.wakes.load(Ordering::SeqCst), 1);
    let _ = app.poll_async_work();
    assert_eq!(app.census().count(origin, CodeCarrierKind::AsyncWork), 1);
}

#[test]
fn task_previous_waker_drop_panic_quarantines_without_false_zero() {
    let mut app = Application::new();
    let entity = app.new_entity(()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let (task, ticket) = app
        .register_task::<u32>(origin, "previous waker drop panic")
        .unwrap();
    let dispatcher = Arc::new(CountingWakeDispatcher::default());
    let mut driver = ticket.into_send_driver(|_| NeverReady, dispatcher.clone(), None);
    let first = panic_waker(PanicWakerConfig {
        drop_panics: 1,
        ..PanicWakerConfig::default()
    });
    let mut first_cx = Context::from_waker(&first);

    assert!(matches!(
        Pin::new(&mut driver).poll(&mut first_cx),
        Poll::Pending
    ));
    let mut replacement_cx = Context::from_waker(Waker::noop());
    assert!(matches!(
        Pin::new(&mut driver).poll(&mut replacement_cx),
        Poll::Ready(())
    ));
    assert_eq!(task.status(), TaskStatus::Quarantined);
    assert_eq!(dispatcher.wakes.load(Ordering::SeqCst), 1);
    let _ = app.poll_async_work();
    assert_eq!(app.census().count(origin, CodeCarrierKind::AsyncWork), 1);
}

#[test]
fn terminal_stored_waker_drop_panic_prevents_task_acknowledgement() {
    let mut app = Application::new();
    let entity = app.new_entity(()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let (task, ticket) = app
        .register_task::<u32>(origin, "terminal waker drop panic")
        .unwrap();
    let dispatcher = Arc::new(CountingWakeDispatcher::default());
    let mut driver = ticket.into_send_driver(|_| std::future::ready(7), dispatcher.clone(), None);
    let waker = panic_waker(PanicWakerConfig {
        drop_panics: 1,
        ..PanicWakerConfig::default()
    });
    let mut cx = Context::from_waker(&waker);

    assert!(matches!(
        Pin::new(&mut driver).poll(&mut cx),
        Poll::Ready(())
    ));
    assert_eq!(task.status(), TaskStatus::Quarantined);
    assert_eq!(dispatcher.wakes.load(Ordering::SeqCst), 1);
    let _ = app.poll_async_work();
    assert_eq!(app.census().count(origin, CodeCarrierKind::AsyncWork), 1);
}

#[test]
fn task_notifier_wake_and_drop_panics_are_isolated_after_terminal_publication() {
    let mut app = Application::new();
    let entity = app.new_entity(()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let drops = Arc::new(AtomicUsize::new(0));
    let (task, ticket) = app
        .register_task::<u32>(origin, "panicking runtime notifier")
        .unwrap();
    let runnable = ticket.into_runnable(
        |_| 7,
        Arc::new(PanicWakeAndDropDispatcher(drops.clone())),
        None,
    );

    assert!(catch_unwind(AssertUnwindSafe(runnable)).is_ok());
    assert_eq!(drops.load(Ordering::SeqCst), 1);
    assert_eq!(task.status(), TaskStatus::Completed);
    app.dispatch_task::<u32>(&task, |_app, output| assert_eq!(output, 7))
        .unwrap();
    assert_eq!(app.census().count(origin, CodeCarrierKind::AsyncWork), 0);
    drop(entity);
}

#[test]
fn completed_typed_output_is_destroyed_by_the_runtime_thread() {
    let mut app = Application::new();
    let entity = app.new_entity(()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let runtime_thread = thread::current().id();
    let (dropped_tx, dropped_rx) = mpsc::channel();
    let (task, ticket) = app
        .register_task::<ThreadDropProbe>(origin, "typed output drop thread")
        .unwrap();

    let mut future = ticket.into_test_send_driver(|_| async move { ThreadDropProbe(dropped_tx) });
    let worker = thread::spawn(move || {
        let waker = Waker::noop();
        let mut cx = Context::from_waker(waker);
        assert!(matches!(
            Pin::new(&mut future).poll(&mut cx),
            Poll::Ready(())
        ));
    });
    worker.join().unwrap();

    assert_eq!(task.status(), TaskStatus::Completed);
    assert!(matches!(
        dropped_rx.try_recv(),
        Err(mpsc::TryRecvError::Empty)
    ));

    task.cancel();
    let _ = app.poll_async_work();

    assert_eq!(
        dropped_rx.recv_timeout(Duration::from_secs(1)).unwrap(),
        runtime_thread
    );
    assert_eq!(app.census().count(origin, CodeCarrierKind::AsyncWork), 0);
    drop(entity);
}

#[test]
fn typed_output_drop_panic_poisoning_prevents_false_zero() {
    let mut app = Application::new();
    let entity = app.new_entity(()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let (task, ticket) = app
        .register_task::<PanicOutput>(origin, "typed output drop panic")
        .unwrap();
    ticket.into_test_runnable(|_| PanicOutput).run();
    task.cancel();

    let dropped = catch_unwind(AssertUnwindSafe(|| app.poll_async_work()));

    assert!(dropped.is_err());
    assert!(matches!(
        app.restart_reason(),
        Some(RuntimeRestartReason::AsyncWorkAccounting { owner }) if owner == origin.owner()
    ));
    assert_eq!(
        app.census().count(origin, CodeCarrierKind::AsyncWork),
        1,
        "a panicking output destructor must retain the poisoned carrier"
    );
}

#[test]
fn output_drop_panic_does_not_skip_sibling_task_cleanup() {
    let mut app = Application::new();
    let entity = app.new_entity(()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let sibling_dropped = Arc::new(AtomicUsize::new(0));
    let (panicking_task, panicking_ticket) = app
        .register_task::<PanicOutput>(origin, "panicking output")
        .unwrap();
    let (sibling_task, sibling_ticket) = app
        .register_task::<DropProbe>(origin, "sibling output")
        .unwrap();
    panicking_ticket.into_test_runnable(|_| PanicOutput).run();
    sibling_ticket
        .into_test_runnable({
            let sibling_dropped = sibling_dropped.clone();
            move |_| DropProbe(sibling_dropped)
        })
        .run();
    panicking_task.cancel();
    sibling_task.cancel();

    let reaped = catch_unwind(AssertUnwindSafe(|| app.poll_async_work()));

    assert!(reaped.is_err());
    assert_eq!(sibling_dropped.load(Ordering::SeqCst), 1);
    assert_eq!(
        app.census().count(origin, CodeCarrierKind::AsyncWork),
        1,
        "only the carrier whose destructor panicked remains registered"
    );
    std::mem::forget(app);
    drop(entity);
}

#[test]
fn shutdown_output_drop_panic_does_not_skip_sibling_cleanup() {
    let sibling_output_dropped = Arc::new(AtomicUsize::new(0));
    let entity_value_dropped = Arc::new(AtomicUsize::new(0));
    let app = {
        let mut app = Application::new();
        let entity = app
            .new_entity(DropProbe(entity_value_dropped.clone()))
            .unwrap();
        let origin = app.entity_origin(entity.id()).unwrap();
        let (_panicking_task, panicking_ticket) = app
            .register_task::<PanicOutput>(origin, "shutdown panicking output")
            .unwrap();
        let (_sibling_task, sibling_ticket) = app
            .register_task::<DropProbe>(origin, "shutdown sibling output")
            .unwrap();
        panicking_ticket.into_test_runnable(|_| PanicOutput).run();
        sibling_ticket
            .into_test_runnable({
                let sibling_output_dropped = sibling_output_dropped.clone();
                move |_| DropProbe(sibling_output_dropped)
            })
            .run();
        std::mem::forget(entity);
        app
    };

    let shutdown = catch_unwind(AssertUnwindSafe(|| drop(app)));

    assert!(shutdown.is_err());
    assert_eq!(sibling_output_dropped.load(Ordering::SeqCst), 1);
    assert_eq!(entity_value_dropped.load(Ordering::SeqCst), 1);
}
