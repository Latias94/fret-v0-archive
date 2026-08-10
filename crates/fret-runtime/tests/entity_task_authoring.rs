use std::cell::Cell;
use std::cell::RefCell;
use std::panic::{AssertUnwindSafe, catch_unwind, panic_any};
use std::pin::Pin;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};

use fret_core::AppWindowId;
use fret_runtime::census::CodeCarrierKind;
use fret_runtime::execution::integration::new_application_with_execution_ports as application_with_execution_ports;
use fret_runtime::execution::{
    ASYNC_WORK_ITERATION_LIMIT, AsyncWorkState, DispatchPriority, FutureDrain, FutureDrainClaimed,
    FutureSpawnRejectReason, FutureSpawnRejected, FutureSpawner, LocalDriver, LocalDriverPermit,
    Runnable, SendDriver, SendDriverPermit,
};
use fret_runtime::handler::{HandlerCategory, HandlerRoute, HandlerTarget};
use fret_runtime::restart::RuntimeRestartReason;
use fret_runtime::task::{Task, TaskError, TaskStatus};
use fret_runtime::{
    Application, Dispatcher, Entity, ExecCapabilities, ExtensionContributionKind, ExtensionId,
    ExtensionManifest, ExtensionRegistrar, ExtensionVersion, LocalContributionKey,
};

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
        assert_eq!(window, None, "Entity Tasks use the app-wide wake lane");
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

fn poll_driver_once(driver: &mut SendDriver) -> Poll<()> {
    let mut cx = Context::from_waker(Waker::noop());
    Pin::new(driver).poll(&mut cx)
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
            let outcome = poll_driver_once(driver);
            outcomes.push(outcome);
            outcome.is_pending()
        });
        outcomes
    }

    fn complete_next_on_worker(&self) {
        let mut driver = self.drivers.lock().unwrap().remove(0);
        std::thread::spawn(move || {
            assert_eq!(poll_driver_once(&mut driver), Poll::Ready(()));
        })
        .join()
        .unwrap();
    }
}

#[derive(Clone, Default)]
struct ImmediateSpawner {
    submissions: Arc<AtomicUsize>,
}

unsafe impl FutureSpawner for ImmediateSpawner {
    fn spawn_send(&self, mut driver: SendDriver) -> Result<(), FutureSpawnRejected<SendDriver>> {
        self.submissions.fetch_add(1, Ordering::SeqCst);
        assert_eq!(poll_driver_once(&mut driver), Poll::Ready(()));
        Ok(())
    }

    fn reserve_send(&self) -> Result<SendDriverPermit, FutureSpawnRejectReason> {
        let submissions = self.submissions.clone();
        Ok(unsafe {
            SendDriverPermit::new(
                move |mut driver| {
                    submissions.fetch_add(1, Ordering::SeqCst);
                    assert_eq!(poll_driver_once(&mut driver), Poll::Ready(()));
                },
                || {},
            )
        })
    }

    fn begin_close(&self) -> Result<FutureDrain, FutureDrainClaimed> {
        Ok(Box::pin(std::future::ready(Ok(()))))
    }
}

struct RejectingSpawner(FutureSpawnRejectReason);

unsafe impl FutureSpawner for RejectingSpawner {
    fn spawn_send(&self, driver: SendDriver) -> Result<(), FutureSpawnRejected<SendDriver>> {
        Err(FutureSpawnRejected::new(self.0, driver))
    }

    fn reserve_send(&self) -> Result<SendDriverPermit, FutureSpawnRejectReason> {
        Err(self.0)
    }

    fn begin_close(&self) -> Result<FutureDrain, FutureDrainClaimed> {
        Ok(Box::pin(std::future::ready(Ok(()))))
    }
}

struct ImmediateLocalSpawner;

unsafe impl FutureSpawner for ImmediateLocalSpawner {
    fn spawn_send(&self, driver: SendDriver) -> Result<(), FutureSpawnRejected<SendDriver>> {
        Err(FutureSpawnRejected::new(
            FutureSpawnRejectReason::Unsupported,
            driver,
        ))
    }

    fn reserve_local(&self) -> Result<LocalDriverPermit, FutureSpawnRejectReason> {
        Ok(unsafe {
            LocalDriverPermit::new(
                move |mut driver: LocalDriver| {
                    let mut cx = Context::from_waker(Waker::noop());
                    assert_eq!(Pin::new(&mut driver).poll(&mut cx), Poll::Ready(()));
                },
                || {},
            )
        })
    }

    fn begin_close(&self) -> Result<FutureDrain, FutureDrainClaimed> {
        Ok(Box::pin(std::future::ready(Ok(()))))
    }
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

fn poll_retained_local_drivers() -> Vec<Poll<()>> {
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

struct NonCloneOutput(String);

struct EntityTaskCallbackPanic;
struct EntityTaskOwnerReapPanic;

struct PanickingEntityTaskOwnerValue(Rc<Cell<u32>>);

impl Drop for PanickingEntityTaskOwnerValue {
    fn drop(&mut self) {
        self.0.set(self.0.get() + 1);
        panic_any(EntityTaskOwnerReapPanic);
    }
}

#[derive(Default)]
struct TaskState {
    value: Option<String>,
    completions: usize,
    task: Option<Task>,
}

#[derive(Default)]
struct LocalTaskState {
    value: Option<Rc<String>>,
    task: Option<Task>,
}

#[test]
fn local_task_keeps_non_send_future_and_output_on_the_main_thread() {
    let dispatcher = TestDispatcher::default();
    let mut app = application_with_execution_ports(
        Arc::new(dispatcher.clone()),
        Arc::new(ImmediateLocalSpawner),
    );
    let entity = app.new_entity(LocalTaskState::default()).unwrap();
    let observed = Rc::new(Cell::new(0));
    let future_observed = observed.clone();

    entity
        .update(&mut app, |state, cx| {
            state.task = Some(
                cx.task_local(
                    "local non-Send output",
                    async move {
                        future_observed.set(1);
                        Rc::new("ready".to_owned())
                    },
                    |state, output, _cx| {
                        state.value = Some(output);
                        state.task.take();
                    },
                )
                .unwrap(),
            );
        })
        .unwrap();

    assert_eq!(observed.get(), 1);
    assert_eq!(dispatcher.wakes.load(Ordering::SeqCst), 1);
    assert!(app.poll_async_work().made_progress());
    assert_eq!(
        entity
            .read(&app, |state| state
                .value
                .as_ref()
                .map(|value| value.as_str().to_owned()))
            .unwrap(),
        Some("ready".to_owned())
    );
}

struct LocalDropProbe(Rc<Cell<bool>>);

impl Drop for LocalDropProbe {
    fn drop(&mut self) {
        self.0.set(true);
    }
}

#[test]
fn cancelled_local_task_drops_its_future_before_runtime_reaps_the_carrier() {
    let mut app = application_with_execution_ports(
        Arc::new(TestDispatcher::default()),
        Arc::new(RetainedLocalSpawner),
    );
    let entity = app.new_entity(LocalTaskState::default()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let dropped = Rc::new(Cell::new(false));
    let future_probe = LocalDropProbe(dropped.clone());

    entity
        .update(&mut app, |state, cx| {
            state.task = Some(
                cx.task_local(
                    "pending local Task",
                    async move {
                        let _probe = future_probe;
                        std::future::pending::<Rc<String>>().await
                    },
                    |state, output, _cx| state.value = Some(output),
                )
                .unwrap(),
            );
        })
        .unwrap();

    assert_eq!(poll_retained_local_drivers(), [Poll::Pending]);
    assert!(!dropped.get());
    assert_eq!(app.census().count(origin, CodeCarrierKind::AsyncWork), 1);

    entity
        .update(&mut app, |state, _cx| {
            state.task.take();
        })
        .unwrap();
    assert_eq!(poll_retained_local_drivers(), [Poll::Ready(())]);
    assert!(dropped.get());
    assert!(
        app.poll_async_work().made_progress(),
        "reaping the acknowledged cancellation must report fixed-point progress"
    );
    assert_eq!(app.census().count(origin, CodeCarrierKind::AsyncWork), 0);
    assert!(!app.poll_async_work().made_progress());
}

#[test]
fn task_result_enters_the_original_entity_once_at_the_runtime_boundary() {
    let dispatcher = TestDispatcher::default();
    let spawner = RetainedSpawner::default();
    let mut app =
        application_with_execution_ports(Arc::new(dispatcher.clone()), Arc::new(spawner.clone()));
    let entity = app.new_entity(TaskState::default()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();

    entity
        .update(&mut app, |state, cx| {
            state.task = Some(
                cx.task(
                    "load non-clone output",
                    async { NonCloneOutput("ready".to_owned()) },
                    |state, output, _cx| {
                        state.value = Some(output.0);
                        state.completions += 1;
                        state.task.take();
                    },
                )
                .unwrap(),
            );
        })
        .unwrap();
    assert_eq!(app.census().count(origin, CodeCarrierKind::AsyncWork), 1);
    assert_eq!(spawner.poll_drivers(), [Poll::Ready(())]);
    assert_eq!(
        entity
            .read(&app, |state| state.task.as_ref().map(Task::status))
            .unwrap(),
        Some(TaskStatus::CompletionPending)
    );
    assert!(
        !entity
            .read(&app, |state| state.task.as_ref().unwrap().is_finished())
            .unwrap()
    );
    assert_eq!(dispatcher.wakes.load(Ordering::SeqCst), 1);
    assert_eq!(entity.read(&app, |state| state.completions).unwrap(), 0);

    assert!(
        app.poll_async_work().made_progress(),
        "the runtime boundary must report a consumed completion"
    );

    assert_eq!(
        entity
            .read(&app, |state| (state.value.clone(), state.completions))
            .unwrap(),
        (Some("ready".to_owned()), 1)
    );
    assert_eq!(app.census().count(origin, CodeCarrierKind::AsyncWork), 0);
    assert!(
        !app.poll_async_work().made_progress(),
        "an idle runtime boundary must not keep the runner fixed point alive"
    );
    assert_eq!(entity.read(&app, |state| state.completions).unwrap(), 1);
}

#[test]
fn extension_handler_entity_task_queued_completion_cannot_cross_uninstall() {
    let spawner = RetainedSpawner::default();
    let mut app = application_with_execution_ports(
        Arc::new(TestDispatcher::default()),
        Arc::new(spawner.clone()),
    );
    let target = app.new_entity(TaskState::default()).unwrap();
    let extension = ExtensionId::from_u128(0x9a4f_22ac_755e_49a5_9a92_97f4_c792_2b80);
    let contribution = LocalContributionKey::from_u128(0x9a4f_22ac_755e_49a5_9a92_97f4_c792_2b81);
    let mut registrar = ExtensionRegistrar::new(ExtensionManifest::new(
        extension,
        "cross-origin-entity-task-extension",
        ExtensionVersion::new(1, 0, 0),
    ))
    .unwrap();
    registrar
        .declare_owned_capability(contribution, ExtensionContributionKind::Handler)
        .unwrap();
    let mut commit = app.install_extension(registrar.finish()).unwrap();
    let activation = commit.take_activation(extension).unwrap();
    let extension_owner = activation.owner();
    let route = HandlerRoute::new(HandlerCategory::Event, HandlerTarget::Application);
    let target_for_handler = target.clone();
    let handler = app
        .activate_extension(activation, |cx| {
            cx.register_handler(contribution, route, move |handler_cx| {
                handler_cx
                    .update(&target_for_handler, |state, update| {
                        state.task = Some(
                            update
                                .task(
                                    "cross-origin Entity Task",
                                    async { 7usize },
                                    |state, value, _update| {
                                        state.completions += value;
                                        state.task.take();
                                    },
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
    assert_eq!(app.census().owner_total(extension_owner), 2);
    assert_eq!(spawner.poll_drivers(), [Poll::Ready(())]);
    assert_eq!(
        target
            .read(&app, |state| {
                (state.completions, state.task.as_ref().map(Task::status))
            })
            .unwrap(),
        (0, Some(TaskStatus::CompletionPending))
    );

    let mut transaction = app.begin_uninstall_extension(extension).unwrap();
    let removed = loop {
        match app.poll_extension_transaction(&mut transaction) {
            Poll::Ready(result) => break result.unwrap(),
            Poll::Pending => {
                let _ = app.poll_async_work();
            }
        }
    };

    assert_eq!(removed.removed(), &[extension]);
    assert_eq!(
        target
            .read(&app, |state| {
                (
                    state.completions,
                    state.task.as_ref().is_some_and(Task::is_cancel_requested),
                )
            })
            .unwrap(),
        (0, true),
        "a queued completion must not execute after its Extension execution owner closes"
    );
    assert_eq!(app.census().owner_total(extension_owner), 0);
    assert!(app.restart_reason().is_none());
}

#[test]
fn extension_handler_entity_local_task_completion_keeps_execution_domain() {
    let mut app = application_with_execution_ports(
        Arc::new(TestDispatcher::default()),
        Arc::new(ImmediateLocalSpawner),
    );
    let target = app.new_entity(LocalTaskState::default()).unwrap();
    let extension = ExtensionId::from_u128(0xdd5f_caba_833f_473d_9467_349d_7175_13d0);
    let contribution = LocalContributionKey::from_u128(0xdd5f_caba_833f_473d_9467_349d_7175_13d1);
    let mut registrar = ExtensionRegistrar::new(ExtensionManifest::new(
        extension,
        "cross-origin-entity-local-task-extension",
        ExtensionVersion::new(1, 0, 0),
    ))
    .unwrap();
    registrar
        .declare_owned_capability(contribution, ExtensionContributionKind::Handler)
        .unwrap();
    let mut commit = app.install_extension(registrar.finish()).unwrap();
    let activation = commit.take_activation(extension).unwrap();
    let extension_owner = activation.owner();
    let route = HandlerRoute::new(HandlerCategory::Event, HandlerTarget::Application);
    let target_for_handler = target.clone();
    let child_slot = Rc::new(RefCell::new(None::<Entity<u32>>));
    let callback_child_slot = Rc::clone(&child_slot);
    let handler = app
        .activate_extension(activation, |cx| {
            cx.register_handler(contribution, route, move |handler_cx| {
                let callback_child_slot = Rc::clone(&callback_child_slot);
                handler_cx
                    .update(&target_for_handler, move |state, update| {
                        state.task = Some(
                            update
                                .task_local(
                                    "cross-origin Entity local Task",
                                    async { Rc::new(11u32) },
                                    move |state, value, update| {
                                        state.value = Some(Rc::new(value.to_string()));
                                        state.task.take();
                                        callback_child_slot
                                            .borrow_mut()
                                            .replace(update.try_new_entity(*value).unwrap());
                                    },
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
    assert_eq!(app.census().owner_total(extension_owner), 2);
    assert!(app.poll_async_work().made_progress());
    let child = child_slot.borrow_mut().take().unwrap();
    assert_eq!(child.read(&app, |value| *value).unwrap(), 11);
    assert_eq!(
        target
            .read(&app, |state| state.value.as_deref().cloned())
            .unwrap(),
        Some("11".to_owned())
    );
    assert_eq!(app.census().owner_total(extension_owner), 1);

    let mut transaction = app.begin_uninstall_extension(extension).unwrap();
    let removed = loop {
        match app.poll_extension_transaction(&mut transaction) {
            Poll::Ready(result) => break result.unwrap(),
            Poll::Pending => {
                let _ = app.poll_async_work();
            }
        }
    };

    assert_eq!(removed.removed(), &[extension]);
    assert!(child.read(&app, |_| ()).is_err());
    assert_eq!(
        target
            .read(&app, |state| state.value.as_deref().cloned())
            .unwrap(),
        Some("11".to_owned()),
        "closing the executable owner must not close the App-owned target"
    );
    assert_eq!(app.census().owner_total(extension_owner), 0);
    assert!(app.restart_reason().is_none());
}

struct DropThreadProbe(Arc<Mutex<Vec<std::thread::ThreadId>>>);

impl Drop for DropThreadProbe {
    fn drop(&mut self) {
        self.0.lock().unwrap().push(std::thread::current().id());
    }
}

#[test]
fn worker_result_is_destroyed_only_at_the_main_thread_completion_boundary() {
    let main_thread = std::thread::current().id();
    let drops = Arc::new(Mutex::new(Vec::new()));
    let spawner = RetainedSpawner::default();
    let mut app = application_with_execution_ports(
        Arc::new(TestDispatcher::default()),
        Arc::new(spawner.clone()),
    );
    let entity = app.new_entity(None::<Task>).unwrap();
    let worker_output_drops = drops.clone();

    entity
        .update(&mut app, |task, cx| {
            *task = Some(
                cx.task(
                    "main-thread output drop",
                    async move { DropThreadProbe(worker_output_drops) },
                    |task, output, _cx| {
                        task.take();
                        drop(output);
                    },
                )
                .unwrap(),
            );
        })
        .unwrap();

    spawner.complete_next_on_worker();
    assert!(drops.lock().unwrap().is_empty());
    let _ = app.poll_async_work();

    assert_eq!(&*drops.lock().unwrap(), &[main_thread]);
}

#[test]
fn application_shutdown_discards_completion_pending_output_on_the_runtime_thread() {
    let main_thread = std::thread::current().id();
    let drops = Arc::new(Mutex::new(Vec::new()));
    let completions = Arc::new(AtomicUsize::new(0));
    let mut app = application_with_execution_ports(
        Arc::new(TestDispatcher::default()),
        Arc::new(ImmediateSpawner::default()),
    );
    let entity = app.new_entity(None::<Task>).unwrap();
    let output_drops = drops.clone();
    let completion_count = completions.clone();

    entity
        .update(&mut app, |task, cx| {
            *task = Some(
                cx.task(
                    "shutdown pending completion",
                    async move { DropThreadProbe(output_drops) },
                    move |_task, output, _cx| {
                        completion_count.fetch_add(1, Ordering::SeqCst);
                        drop(output);
                    },
                )
                .unwrap(),
            );
        })
        .unwrap();
    assert_eq!(
        entity
            .read(&app, |task| task.as_ref().map(Task::status))
            .unwrap(),
        Some(TaskStatus::CompletionPending)
    );

    drop(app);

    assert_eq!(completions.load(Ordering::SeqCst), 0);
    assert_eq!(&*drops.lock().unwrap(), &[main_thread]);
}

#[test]
fn update_panic_after_task_start_cancels_the_driver_and_reaps_the_carrier() {
    let spawner = RetainedSpawner::default();
    let mut app = application_with_execution_ports(
        Arc::new(TestDispatcher::default()),
        Arc::new(spawner.clone()),
    );
    let entity = app.new_entity(()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let ran = Arc::new(AtomicUsize::new(0));
    let completed = Arc::new(AtomicUsize::new(0));

    let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        entity
            .update(&mut app, |_state, cx| {
                let work_ran = ran.clone();
                let completion_ran = completed.clone();
                let _task = cx
                    .task(
                        "cancel during update unwind",
                        async move {
                            work_ran.fetch_add(1, Ordering::SeqCst);
                        },
                        move |_state, (), _cx| {
                            completion_ran.fetch_add(1, Ordering::SeqCst);
                        },
                    )
                    .unwrap();
                panic!("update panic after Task start");
            })
            .unwrap();
    }));
    assert!(panic.is_err());

    assert_eq!(spawner.poll_drivers(), [Poll::Ready(())]);
    let _ = app.poll_async_work();

    assert_eq!(ran.load(Ordering::SeqCst), 0);
    assert_eq!(completed.load(Ordering::SeqCst), 0);
    assert_eq!(app.census().count(origin, CodeCarrierKind::AsyncWork), 0);
    assert_eq!(app.restart_reason(), None);
}

#[test]
fn synchronous_executor_completion_waits_for_the_next_runtime_boundary() {
    let spawner = ImmediateSpawner::default();
    let mut app = application_with_execution_ports(
        Arc::new(TestDispatcher::default()),
        Arc::new(spawner.clone()),
    );
    let entity = app.new_entity(TaskState::default()).unwrap();

    entity
        .update(&mut app, |state, cx| {
            let task = cx
                .task(
                    "immediately ready task",
                    async { NonCloneOutput("ready".to_owned()) },
                    |state, output, _cx| {
                        state.value = Some(output.0);
                        state.completions += 1;
                        state.task.take();
                    },
                )
                .unwrap();
            assert_eq!(state.completions, 0);
            state.task = Some(task);
        })
        .unwrap();

    assert_eq!(spawner.submissions.load(Ordering::SeqCst), 1);
    assert_eq!(entity.read(&app, |state| state.completions).unwrap(), 0);

    let _ = app.poll_async_work();

    assert_eq!(
        entity
            .read(&app, |state| (state.value.clone(), state.completions))
            .unwrap(),
        (Some("ready".to_owned()), 1)
    );
}

#[test]
fn dropping_a_ready_task_handle_suppresses_its_queued_completion() {
    let spawner = RetainedSpawner::default();
    let mut app = application_with_execution_ports(
        Arc::new(TestDispatcher::default()),
        Arc::new(spawner.clone()),
    );
    let completions = Arc::new(AtomicUsize::new(0));
    let entity = app.new_entity(()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let observed = completions.clone();
    let task = entity
        .update(&mut app, |_state, cx| {
            cx.task(
                "abandoned ready task",
                async { 42_u32 },
                move |_state, _output, _cx| {
                    observed.fetch_add(1, Ordering::SeqCst);
                },
            )
        })
        .unwrap()
        .unwrap();

    assert_eq!(spawner.poll_drivers(), [Poll::Ready(())]);
    drop(task);
    let _ = app.poll_async_work();

    assert_eq!(completions.load(Ordering::SeqCst), 0);
    assert_eq!(app.census().count(origin, CodeCarrierKind::AsyncWork), 0);
}

#[test]
fn cancelling_a_pending_completion_stays_unfinished_until_runtime_discard() {
    let spawner = ImmediateSpawner::default();
    let mut app =
        application_with_execution_ports(Arc::new(TestDispatcher::default()), Arc::new(spawner));
    let completions = Arc::new(AtomicUsize::new(0));
    let entity = app.new_entity(()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let observed = completions.clone();
    let task = entity
        .update(&mut app, |_state, cx| {
            cx.task(
                "cancel pending completion",
                async { 42_u32 },
                move |_state, _output, _cx| {
                    observed.fetch_add(1, Ordering::SeqCst);
                },
            )
        })
        .unwrap()
        .unwrap();

    assert_eq!(task.status(), TaskStatus::CompletionPending);
    task.cancel();
    assert_eq!(task.status(), TaskStatus::CompletionPending);
    assert!(!task.is_finished());
    assert!(task.is_cancel_requested());

    let _ = app.poll_async_work();

    assert_eq!(task.status(), TaskStatus::Cancelled);
    assert!(task.is_finished());
    assert_eq!(completions.load(Ordering::SeqCst), 0);
    assert_eq!(app.census().count(origin, CodeCarrierKind::AsyncWork), 0);
}

#[test]
fn owner_close_acknowledges_a_pending_completion_for_an_external_handle() {
    let spawner = ImmediateSpawner::default();
    let mut app =
        application_with_execution_ports(Arc::new(TestDispatcher::default()), Arc::new(spawner));
    let entity = app.new_entity(()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let task = entity
        .update(&mut app, |_state, cx| {
            cx.task(
                "owner close pending completion",
                async { 7_u32 },
                |_state, _output, _cx| {},
            )
        })
        .unwrap()
        .unwrap();

    assert_eq!(task.status(), TaskStatus::CompletionPending);
    drop(entity);
    let _ = app.poll_async_work();

    assert_eq!(task.status(), TaskStatus::Cancelled);
    assert!(task.is_finished());
    assert_eq!(app.census().count(origin, CodeCarrierKind::AsyncWork), 0);
}

#[derive(Default)]
struct BurstTaskState {
    tasks: Vec<Task>,
    completions: usize,
}

#[derive(Default)]
struct CompletionCapacityState {
    tasks: Vec<Task>,
    completions: usize,
}

const ITERATION_LIMIT_CHAIN_LENGTH: usize = ASYNC_WORK_ITERATION_LIMIT + 1;

#[derive(Default)]
struct IterationLimitChainState {
    tasks: Vec<Task>,
    completions: usize,
}

fn start_iteration_limit_chain_task(
    state: &mut IterationLimitChainState,
    cx: &mut fret_runtime::UpdateCx<'_, IterationLimitChainState>,
) {
    let task = cx
        .task("iteration limit completion", async {}, |state, (), cx| {
            state.completions += 1;
            if state.completions < ITERATION_LIMIT_CHAIN_LENGTH {
                start_iteration_limit_chain_task(state, cx);
            }
        })
        .expect("an immediate task can start while the entity is open");
    state.tasks.push(task);
}

#[test]
fn fixed_point_iteration_limit_yields_below_the_callback_budget() {
    let mut app = application_with_execution_ports(
        Arc::new(TestDispatcher::default()),
        Arc::new(ImmediateSpawner::default()),
    );
    let entity = app.new_entity(IterationLimitChainState::default()).unwrap();

    entity
        .update(&mut app, |state, cx| {
            start_iteration_limit_chain_task(state, cx);
        })
        .unwrap();

    let first = app.poll_async_work();
    assert_eq!(first.state(), AsyncWorkState::Yielded);
    assert_eq!(first.iterations(), ASYNC_WORK_ITERATION_LIMIT);
    assert_eq!(
        first.counts().task_completions(),
        ASYNC_WORK_ITERATION_LIMIT,
        "the chain stays below the callback budget while exhausting fixed-point iterations"
    );
    assert!(first.needs_repoll());
    assert_eq!(
        entity.read(&app, |state| state.completions).unwrap(),
        ASYNC_WORK_ITERATION_LIMIT
    );

    let second = app.poll_async_work();
    assert_eq!(second.state(), AsyncWorkState::Progress);
    assert!(!second.needs_repoll());
    assert_eq!(
        entity.read(&app, |state| state.completions).unwrap(),
        ITERATION_LIMIT_CHAIN_LENGTH
    );
}

#[test]
fn completion_burst_over_the_queue_bound_delivers_without_a_false_restart() {
    const TASKS: usize = 1025;

    let dispatcher = TestDispatcher::default();
    let mut app = application_with_execution_ports(
        Arc::new(dispatcher.clone()),
        Arc::new(ImmediateSpawner::default()),
    );
    let entity = app.new_entity(BurstTaskState::default()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();

    entity
        .update(&mut app, |state, cx| {
            for output in 0..TASKS {
                let task = cx
                    .task(
                        "burst completion",
                        async move { output },
                        |state, _output, _cx| state.completions += 1,
                    )
                    .unwrap();
                state.tasks.push(task);
            }
        })
        .unwrap();

    let wakes_before_poll = dispatcher.wakes.load(Ordering::SeqCst);
    let first = app.poll_async_work();
    assert_eq!(first.state(), AsyncWorkState::Yielded);
    assert_eq!(first.iterations(), ASYNC_WORK_ITERATION_LIMIT);
    assert_eq!(first.counts().task_completions(), 1024);
    assert_eq!(first.counts().source_events(), 0);
    assert!(first.needs_repoll());
    assert_eq!(
        dispatcher.wakes.load(Ordering::SeqCst),
        wakes_before_poll,
        "a bounded poll never emits a tail wake"
    );
    assert_eq!(
        entity.read(&app, |state| state.completions).unwrap(),
        TASKS - 1,
        "one fixed point must honor the completion batch limit"
    );
    let second = app.poll_async_work();
    assert_eq!(second.state(), AsyncWorkState::Progress);
    assert_eq!(second.counts().task_completions(), 1);
    assert!(!second.needs_repoll());
    assert_eq!(
        dispatcher.wakes.load(Ordering::SeqCst),
        wakes_before_poll,
        "the follow-up poll likewise leaves wake ownership with the host"
    );

    assert_eq!(entity.read(&app, |state| state.completions).unwrap(), TASKS);
    assert_eq!(app.census().count(origin, CodeCarrierKind::AsyncWork), 0);
    assert_eq!(app.restart_reason(), None);
    assert!(wakes_before_poll >= TASKS);
}

#[test]
fn authoring_completion_capacity_rejects_the_next_task_and_reuses_a_released_slot() {
    const CAPACITY: usize = 4096;

    let spawner = ImmediateSpawner::default();
    let mut app = application_with_execution_ports(
        Arc::new(TestDispatcher::default()),
        Arc::new(spawner.clone()),
    );
    let entity = app.new_entity(CompletionCapacityState::default()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();

    entity
        .update(&mut app, |state, cx| {
            for output in 0..CAPACITY {
                state.tasks.push(
                    cx.task(
                        "completion capacity boundary",
                        async move { output },
                        |state, _output, _cx| state.completions += 1,
                    )
                    .unwrap(),
                );
            }
            let error = cx
                .task(
                    "completion capacity rejection",
                    async { CAPACITY },
                    |_state, _output, _cx| {},
                )
                .unwrap_err();
            assert_eq!(error, TaskError::CompletionCapacity { limit: CAPACITY });
        })
        .unwrap();

    assert_eq!(spawner.submissions.load(Ordering::SeqCst), CAPACITY);
    assert_eq!(
        app.census().count(origin, CodeCarrierKind::AsyncWork),
        CAPACITY
    );

    let _ = app.poll_async_work();

    entity
        .update(&mut app, |state, cx| {
            state.tasks.push(
                cx.task(
                    "reused completion capacity",
                    async { CAPACITY + 1 },
                    |state, _output, _cx| state.completions += 1,
                )
                .unwrap(),
            );
        })
        .unwrap();
    assert_eq!(spawner.submissions.load(Ordering::SeqCst), CAPACITY + 1);
}

#[test]
fn missing_or_rejected_execution_admission_leaves_no_task_carrier() {
    for rejection in [
        None,
        Some(FutureSpawnRejectReason::Closed),
        Some(FutureSpawnRejectReason::Unsupported),
        Some(FutureSpawnRejectReason::Unavailable),
    ] {
        let mut app = match rejection {
            Some(reason) => application_with_execution_ports(
                Arc::new(TestDispatcher::default()),
                Arc::new(RejectingSpawner(reason)),
            ),
            None => Application::new(),
        };
        let entity = app.new_entity(()).unwrap();
        let origin = app.entity_origin(entity.id()).unwrap();
        let ran = Arc::new(AtomicUsize::new(0));
        let observed = ran.clone();

        let error = entity
            .update(&mut app, |_state, cx| {
                cx.task(
                    "rejected task",
                    async move {
                        observed.fetch_add(1, Ordering::SeqCst);
                    },
                    |_state, (), _cx| {},
                )
                .unwrap_err()
            })
            .unwrap();

        match rejection {
            None => assert_eq!(error, TaskError::ExecutionUnavailable),
            Some(reason) => assert_eq!(error, TaskError::ExecutionRejected { reason }),
        }
        assert_eq!(ran.load(Ordering::SeqCst), 0);
        assert_eq!(app.census().count(origin, CodeCarrierKind::AsyncWork), 0);
    }
}

#[test]
fn completed_result_is_fenced_when_the_entity_owner_closes_first() {
    let spawner = RetainedSpawner::default();
    let mut app = application_with_execution_ports(
        Arc::new(TestDispatcher::default()),
        Arc::new(spawner.clone()),
    );
    let completions = Arc::new(AtomicUsize::new(0));
    let entity = app.new_entity(TaskState::default()).unwrap();
    let weak = entity.downgrade();
    let observed = completions.clone();

    entity
        .update(&mut app, |state, cx| {
            state.task = Some(
                cx.task(
                    "stale completion",
                    async { NonCloneOutput("late".to_owned()) },
                    move |_state, _output, _cx| {
                        observed.fetch_add(1, Ordering::SeqCst);
                    },
                )
                .unwrap(),
            );
        })
        .unwrap();
    assert_eq!(spawner.poll_drivers(), [Poll::Ready(())]);
    drop(entity);

    let _ = app.poll_async_work();

    assert_eq!(completions.load(Ordering::SeqCst), 0);
    assert!(weak.upgrade().is_none());
}

#[test]
fn completion_callback_panic_preserves_entity_identity_and_requests_sticky_restart() {
    let spawner = RetainedSpawner::default();
    let mut app = application_with_execution_ports(
        Arc::new(TestDispatcher::default()),
        Arc::new(spawner.clone()),
    );
    let entity = app.new_entity(TaskState::default()).unwrap();
    let weak = entity.downgrade();
    let origin = app.entity_origin(entity.id()).unwrap();

    entity
        .update(&mut app, |state, cx| {
            state.task = Some(
                cx.task(
                    "panicking completion",
                    async { NonCloneOutput("committed before panic".to_owned()) },
                    |state, output, _cx| {
                        state.value = Some(output.0);
                        panic!("completion callback panic");
                    },
                )
                .unwrap(),
            );
        })
        .unwrap();
    assert_eq!(spawner.poll_drivers(), [Poll::Ready(())]);

    let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = app.poll_async_work();
    }));

    assert!(panic.is_err());
    assert!(weak.upgrade().is_some());
    let Some(RuntimeRestartReason::TaskDispatchPanicked { owner, .. }) = app.restart_reason()
    else {
        panic!("completion panic must request the precise restart reason");
    };
    assert_eq!(owner, origin.owner());
    assert_eq!(app.census().count(origin, CodeCarrierKind::AsyncWork), 1);
}

#[test]
fn entity_task_callback_panic_stays_primary_across_nested_entity_cleanup() {
    let spawner = RetainedSpawner::default();
    let mut app = application_with_execution_ports(
        Arc::new(TestDispatcher::default()),
        Arc::new(spawner.clone()),
    );
    let entity = app.new_entity(TaskState::default()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let reaper_drops = Rc::new(Cell::new(0));
    let pending = app
        .new_entity(PanickingEntityTaskOwnerValue(Rc::clone(&reaper_drops)))
        .unwrap();
    let pending_origin = app.entity_origin(pending.id()).unwrap();
    let blocker = app
        .begin_frame(pending_origin, "pending Entity-Task owner blocker")
        .unwrap();
    drop(pending);

    entity
        .update(&mut app, |state, cx| {
            state.task = Some(
                cx.task(
                    "nested panicking completion",
                    async { NonCloneOutput("committed before panic".to_owned()) },
                    move |state, output, _cx| {
                        let _blocker = blocker;
                        state.value = Some(output.0);
                        panic_any(EntityTaskCallbackPanic);
                    },
                )
                .unwrap(),
            );
        })
        .unwrap();
    assert_eq!(spawner.poll_drivers(), [Poll::Ready(())]);
    assert_eq!(reaper_drops.get(), 0);

    let panic = catch_unwind(AssertUnwindSafe(|| {
        let _ = app.poll_async_work();
    }))
    .expect_err("the Entity-Task callback must unwind");

    assert!(panic.is::<EntityTaskCallbackPanic>());
    assert_eq!(reaper_drops.get(), 0);
    assert_eq!(
        app.census().count(origin, CodeCarrierKind::ActiveExecution),
        0
    );
    assert!(matches!(
        app.restart_reason(),
        Some(RuntimeRestartReason::TaskDispatchPanicked { owner, .. }) if owner == origin.owner()
    ));

    let shutdown = catch_unwind(AssertUnwindSafe(|| drop(app)));
    assert!(shutdown.is_err());
    assert_eq!(reaper_drops.get(), 1);
}

#[derive(Default)]
struct ChainedTaskState {
    tasks: Vec<Task>,
    outputs: Vec<u32>,
}

#[test]
fn completion_may_start_the_next_task_without_reentering_the_current_update() {
    let spawner = RetainedSpawner::default();
    let mut app = application_with_execution_ports(
        Arc::new(TestDispatcher::default()),
        Arc::new(spawner.clone()),
    );
    let entity = app.new_entity(ChainedTaskState::default()).unwrap();

    entity
        .update(&mut app, |state, cx| {
            let first = cx
                .task("first task", async { 1 }, |state, output, cx| {
                    state.outputs.push(output);
                    let second = cx
                        .task("second task", async { 2 }, |state, output, _cx| {
                            state.outputs.push(output)
                        })
                        .unwrap();
                    state.tasks.push(second);
                })
                .unwrap();
            state.tasks.push(first);
        })
        .unwrap();

    assert_eq!(spawner.poll_drivers(), [Poll::Ready(())]);
    let _ = app.poll_async_work();
    assert_eq!(
        entity.read(&app, |state| state.outputs.clone()).unwrap(),
        [1]
    );

    assert_eq!(spawner.poll_drivers(), [Poll::Ready(())]);
    let _ = app.poll_async_work();
    assert_eq!(
        entity.read(&app, |state| state.outputs.clone()).unwrap(),
        [1, 2]
    );
}
