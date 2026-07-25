use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::task::{Context, Poll};
use std::thread;
use std::time::Duration;

use fret_executor::{
    Executors, FutureDrain, FutureDrainClaimed, FutureSpawnRejectReason, FutureSpawnRejected,
    FutureSpawner, SendDriver,
};
use fret_runtime::census::CodeCarrierKind;
use fret_runtime::task::TaskStatus;
use fret_runtime::{Application, DispatchPriority, Dispatcher, ExecCapabilities, Runnable};

#[derive(Default)]
struct QueueDispatcher {
    background: Mutex<Vec<Runnable>>,
    wakes: AtomicUsize,
}

impl QueueDispatcher {
    fn drain_background(&self) {
        let jobs = std::mem::take(&mut *self.background.lock().unwrap());
        for job in jobs {
            job();
        }
    }

    fn discard_background(&self) {
        drop(std::mem::take(&mut *self.background.lock().unwrap()));
    }
}

unsafe impl Dispatcher for QueueDispatcher {
    fn dispatch_on_main_thread(&self, task: Runnable) {
        self.background.lock().unwrap().push(task);
    }

    fn dispatch_background(&self, task: Runnable, _priority: DispatchPriority) {
        self.background.lock().unwrap().push(task);
    }

    fn dispatch_after(&self, _delay: Duration, task: Runnable) {
        self.background.lock().unwrap().push(task);
    }

    fn wake(&self, _window: Option<fret_core::AppWindowId>) {
        self.wakes.fetch_add(1, Ordering::SeqCst);
    }

    fn exec_capabilities(&self) -> ExecCapabilities {
        ExecCapabilities::default()
    }
}

struct DropProbe(Arc<AtomicUsize>);

impl Drop for DropProbe {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

#[test]
fn queued_owner_task_cancels_without_running_and_acknowledges() {
    let dispatcher = Arc::new(QueueDispatcher::default());
    let executors = Executors::new(dispatcher.clone());
    let mut app = Application::new();
    let entity = app.new_entity(()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let ran = Arc::new(AtomicUsize::new(0));
    let (task, ticket) = app
        .register_task::<()>(origin, "queued executor task")
        .unwrap();

    executors.spawn_task(None, DispatchPriority::Normal, ticket, {
        let ran = ran.clone();
        move |_| {
            ran.fetch_add(1, Ordering::SeqCst);
        }
    });

    drop(entity);
    dispatcher.drain_background();
    let _ = app.poll_async_work();

    assert_eq!(ran.load(Ordering::SeqCst), 0);
    assert_eq!(task.status(), TaskStatus::Cancelled);
    assert_eq!(app.census().count(origin, CodeCarrierKind::AsyncWork), 0);
}

#[test]
fn discarded_scheduler_job_acknowledges_aborted() {
    let dispatcher = Arc::new(QueueDispatcher::default());
    let executors = Executors::new(dispatcher.clone());
    let mut app = Application::new();
    let entity = app.new_entity(()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let drops = Arc::new(AtomicUsize::new(0));
    let (task, ticket) = app
        .register_task::<()>(origin, "discarded executor task")
        .unwrap();

    executors.spawn_task(None, DispatchPriority::Normal, ticket, {
        let probe = DropProbe(drops.clone());
        move |_| {
            let _probe = probe;
            panic!("discarded task ran")
        }
    });
    dispatcher.discard_background();
    let _ = app.poll_async_work();
    let _ = app.poll_async_work();

    assert_eq!(task.status(), TaskStatus::Aborted);
    assert_eq!(drops.load(Ordering::SeqCst), 1);
    assert_eq!(dispatcher.wakes.load(Ordering::SeqCst), 1);
    assert_eq!(app.census().count(origin, CodeCarrierKind::AsyncWork), 0);
    drop(entity);
}

#[derive(Default)]
struct ThreadSpawner {
    workers: Mutex<Vec<thread::JoinHandle<()>>>,
}

impl ThreadSpawner {
    fn join(&self) {
        for worker in std::mem::take(&mut *self.workers.lock().unwrap()) {
            worker.join().unwrap();
        }
    }
}

unsafe impl FutureSpawner for ThreadSpawner {
    fn spawn_send(&self, future: SendDriver) -> Result<(), FutureSpawnRejected<SendDriver>> {
        self.workers
            .lock()
            .unwrap()
            .push(thread::spawn(move || pollster::block_on(future)));
        Ok(())
    }

    fn begin_close(&self) -> Result<FutureDrain, FutureDrainClaimed> {
        self.join();
        Ok(Box::pin(std::future::ready(Ok(()))))
    }
}

struct PendingUntilCancelled {
    started: Option<mpsc::Sender<()>>,
    dropped: Arc<AtomicUsize>,
}

impl Future for PendingUntilCancelled {
    type Output = ();

    fn poll(mut self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<Self::Output> {
        if let Some(started) = self.started.take() {
            started.send(()).unwrap();
        }
        Poll::Pending
    }
}

impl Drop for PendingUntilCancelled {
    fn drop(&mut self) {
        self.dropped.fetch_add(1, Ordering::SeqCst);
    }
}

#[test]
fn pending_future_is_woken_and_dropped_before_terminal_acknowledgement() {
    let dispatcher = Arc::new(QueueDispatcher::default());
    let executors = Executors::new(dispatcher);
    let spawner = ThreadSpawner::default();
    let mut app = Application::new();
    let entity = app.new_entity(()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let dropped = Arc::new(AtomicUsize::new(0));
    let (started_tx, started_rx) = mpsc::channel();
    let (task, ticket) = app
        .register_task::<()>(origin, "pending future task")
        .unwrap();

    assert!(
        executors
            .spawn_task_future(&spawner, None, ticket, {
                let dropped = dropped.clone();
                move |_| PendingUntilCancelled {
                    started: Some(started_tx),
                    dropped,
                }
            })
            .is_ok()
    );
    started_rx.recv_timeout(Duration::from_secs(1)).unwrap();

    drop(entity);
    spawner.join();
    assert_eq!(dropped.load(Ordering::SeqCst), 1);
    let _ = app.poll_async_work();

    assert_eq!(task.status(), TaskStatus::Cancelled);
    assert_eq!(app.census().count(origin, CodeCarrierKind::AsyncWork), 0);
}

struct RejectSpawner;

unsafe impl FutureSpawner for RejectSpawner {
    fn spawn_send(&self, future: SendDriver) -> Result<(), FutureSpawnRejected<SendDriver>> {
        Err(FutureSpawnRejected::new(
            FutureSpawnRejectReason::Unavailable,
            future,
        ))
    }

    fn begin_close(&self) -> Result<FutureDrain, FutureDrainClaimed> {
        Ok(Box::pin(std::future::ready(Ok(()))))
    }
}

#[test]
fn rejected_future_spawn_acknowledges_aborted() {
    let dispatcher = Arc::new(QueueDispatcher::default());
    let executors = Executors::new(dispatcher);
    let mut app = Application::new();
    let entity = app.new_entity(()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let (task, ticket) = app
        .register_task::<()>(origin, "rejected future task")
        .unwrap();

    assert!(
        executors
            .spawn_task_future(&RejectSpawner, None, ticket, |_| async {})
            .is_err()
    );
    let _ = app.poll_async_work();

    assert_eq!(task.status(), TaskStatus::Aborted);
    assert_eq!(app.census().count(origin, CodeCarrierKind::AsyncWork), 0);
    drop(entity);
}

#[test]
fn rejected_future_spawn_never_invokes_the_factory() {
    let dispatcher = Arc::new(QueueDispatcher::default());
    let executors = Executors::new(dispatcher.clone());
    let mut app = Application::new();
    let entity = app.new_entity(()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let factories = Arc::new(AtomicUsize::new(0));
    let drops = Arc::new(AtomicUsize::new(0));
    let (task, ticket) = app
        .register_task::<()>(origin, "rejected lazy factory")
        .unwrap();

    assert!(
        executors
            .spawn_task_future(&RejectSpawner, None, ticket, {
                let factories = factories.clone();
                let probe = DropProbe(drops.clone());
                move |_| {
                    factories.fetch_add(1, Ordering::SeqCst);
                    let _probe = probe;
                    async {}
                }
            })
            .is_err()
    );
    assert_eq!(factories.load(Ordering::SeqCst), 0);
    assert_eq!(drops.load(Ordering::SeqCst), 1);
    assert_eq!(dispatcher.wakes.load(Ordering::SeqCst), 1);

    let _ = app.poll_async_work();
    let _ = app.poll_async_work();
    assert_eq!(task.status(), TaskStatus::Aborted);
    assert_eq!(app.census().count(origin, CodeCarrierKind::AsyncWork), 0);
    drop(entity);
}

struct BlockingWakeDispatcher {
    background: Mutex<Vec<Runnable>>,
    entered: Mutex<Option<mpsc::Sender<()>>>,
    release: Mutex<mpsc::Receiver<()>>,
}

impl BlockingWakeDispatcher {
    fn new(entered: mpsc::Sender<()>, release: mpsc::Receiver<()>) -> Self {
        Self {
            background: Mutex::new(Vec::new()),
            entered: Mutex::new(Some(entered)),
            release: Mutex::new(release),
        }
    }

    fn take_background(&self) -> Runnable {
        self.background
            .lock()
            .unwrap()
            .pop()
            .expect("the executor must submit one background driver")
    }
}

unsafe impl Dispatcher for BlockingWakeDispatcher {
    fn dispatch_on_main_thread(&self, task: Runnable) {
        self.background.lock().unwrap().push(task);
    }

    fn dispatch_background(&self, task: Runnable, _priority: DispatchPriority) {
        self.background.lock().unwrap().push(task);
    }

    fn dispatch_after(&self, _delay: Duration, task: Runnable) {
        self.background.lock().unwrap().push(task);
    }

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
fn terminal_acknowledgement_is_published_before_the_wake_notifier_runs() {
    let (entered_tx, entered_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let dispatcher = Arc::new(BlockingWakeDispatcher::new(entered_tx, release_rx));
    let executors = Executors::new(dispatcher.clone());
    let mut app = Application::new();
    let entity = app.new_entity(()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let (task, ticket) = app.register_task::<u32>(origin, "wake barrier").unwrap();

    executors.spawn_task(None, DispatchPriority::Normal, ticket, |_| 7);
    let driver = dispatcher.take_background();
    let worker = thread::spawn(driver);
    entered_rx.recv_timeout(Duration::from_secs(1)).unwrap();

    assert_eq!(task.status(), TaskStatus::Completed);
    drop(entity);
    let _ = app.poll_async_work();
    assert_eq!(app.census().count(origin, CodeCarrierKind::AsyncWork), 0);

    release_tx.send(()).unwrap();
    worker.join().unwrap();
    assert_eq!(task.status(), TaskStatus::Cancelled);
}
