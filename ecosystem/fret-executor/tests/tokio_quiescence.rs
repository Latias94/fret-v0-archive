#![cfg(feature = "tokio")]

use std::future::Future;
use std::panic::panic_any;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, mpsc};
use std::task::{Context, Poll};
use std::thread;
use std::time::Duration;

use fret_executor::{
    Executors, FutureDriverFailure, LegacyFutureSpawner, LegacyFutureSpawnerHandle, TokioSpawner,
};
use fret_runtime::census::CodeCarrierKind;
use fret_runtime::task::TaskStatus;
use fret_runtime::{Application, DispatchPriority, Dispatcher, ExecCapabilities, Runnable};

struct PendingDrop(Arc<AtomicUsize>);

impl Future for PendingDrop {
    type Output = ();

    fn poll(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<Self::Output> {
        Poll::Pending
    }
}

impl Drop for PendingDrop {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
}

#[test]
fn close_rejects_new_drivers_and_awaits_every_accepted_drop() {
    let runtime = runtime();
    let spawner = TokioSpawner::new(runtime.handle().clone());
    let accepted_drops = Arc::new(AtomicUsize::new(0));
    let rejected_drops = Arc::new(AtomicUsize::new(0));

    assert!(
        spawner
            .spawn_send(Box::pin(PendingDrop(accepted_drops.clone())))
            .is_ok()
    );
    let drain = spawner.begin_close().unwrap();
    assert!(
        spawner
            .spawn_send(Box::pin(PendingDrop(rejected_drops.clone())))
            .is_err()
    );

    assert_eq!(rejected_drops.load(Ordering::SeqCst), 1);
    runtime.block_on(drain).unwrap();
    assert_eq!(accepted_drops.load(Ordering::SeqCst), 1);
    assert_eq!(spawner.retained_driver_count(), 0);
}

#[test]
fn erased_spawner_handle_retains_close_and_drain_capability() {
    let runtime = runtime();
    let concrete = Arc::new(TokioSpawner::new(runtime.handle().clone()));
    let spawner: LegacyFutureSpawnerHandle = concrete.clone();
    let drops = Arc::new(AtomicUsize::new(0));

    assert!(
        spawner
            .spawn_send(Box::pin(PendingDrop(drops.clone())))
            .is_ok()
    );
    runtime.block_on(spawner.begin_close().unwrap()).unwrap();

    assert_eq!(drops.load(Ordering::SeqCst), 1);
    assert_eq!(concrete.retained_driver_count(), 0);
}

#[test]
fn panicking_driver_is_reported_by_the_drain_receipt() {
    let runtime = runtime();
    let spawner = TokioSpawner::new(runtime.handle().clone());

    assert!(
        spawner
            .spawn_send(Box::pin(async {
                panic!("driver panic");
            }))
            .is_ok()
    );
    runtime.block_on(async { tokio::task::yield_now().await });
    spawner.reap_finished();

    let failure = runtime
        .block_on(spawner.begin_close().unwrap())
        .unwrap_err();
    assert_eq!(failure, FutureDriverFailure::Panicked);
}

#[test]
fn dropped_drain_receipt_can_be_reclaimed_without_reopening_submission() {
    let runtime = runtime();
    let spawner = TokioSpawner::new(runtime.handle().clone());
    let dropped = Arc::new(AtomicUsize::new(0));
    assert!(
        spawner
            .spawn_send(Box::pin(PendingDrop(dropped.clone())))
            .is_ok()
    );

    drop(spawner.begin_close().unwrap());
    let replacement = spawner.begin_close().unwrap();
    assert!(spawner.spawn_send(Box::pin(async {})).is_err());

    runtime.block_on(replacement).unwrap();
    assert_eq!(dropped.load(Ordering::SeqCst), 1);
}

#[test]
fn completed_receipt_cannot_release_a_newer_drain_claim() {
    let runtime = runtime();
    let spawner = TokioSpawner::new(runtime.handle().clone());

    let mut completed = Box::pin(spawner.begin_close().unwrap());
    runtime.block_on(completed.as_mut()).unwrap();

    let replacement = spawner.begin_close().unwrap();
    runtime.block_on(completed.as_mut()).unwrap();
    assert!(spawner.begin_close().is_err());

    runtime.block_on(replacement).unwrap();
}

struct ReentrantPanicPayload {
    spawner: TokioSpawner,
    drops: Arc<AtomicUsize>,
}

impl Drop for ReentrantPanicPayload {
    fn drop(&mut self) {
        self.drops.fetch_add(1, Ordering::SeqCst);
        let _ = self.spawner.retained_driver_count();
        panic!("panic payload drop");
    }
}

#[test]
fn panic_payload_drop_can_reenter_the_spawner_without_deadlock_or_unwind() {
    let runtime = runtime();
    let spawner = TokioSpawner::new(runtime.handle().clone());
    let drops = Arc::new(AtomicUsize::new(0));
    let payload = ReentrantPanicPayload {
        spawner: spawner.clone(),
        drops: drops.clone(),
    };

    assert!(
        spawner
            .spawn_send(Box::pin(async move {
                panic_any(payload);
            }))
            .is_ok()
    );
    runtime.block_on(async { tokio::task::yield_now().await });

    spawner.reap_finished();
    assert_eq!(drops.load(Ordering::SeqCst), 1);
    assert_eq!(
        runtime.block_on(spawner.begin_close().unwrap()),
        Err(FutureDriverFailure::Panicked)
    );
}

#[test]
fn concurrent_submit_and_close_linearize_every_driver_once() {
    const SUBMISSIONS: usize = 32;

    let runtime = runtime();
    let spawner = TokioSpawner::new(runtime.handle().clone());
    let barrier = Arc::new(Barrier::new(SUBMISSIONS + 1));
    let drops = Arc::new(AtomicUsize::new(0));
    let accepted = Arc::new(AtomicUsize::new(0));
    let mut workers = Vec::with_capacity(SUBMISSIONS);

    for _ in 0..SUBMISSIONS {
        let spawner = spawner.clone();
        let barrier = barrier.clone();
        let drops = drops.clone();
        let accepted = accepted.clone();
        workers.push(thread::spawn(move || {
            barrier.wait();
            if spawner.spawn_send(Box::pin(PendingDrop(drops))).is_ok() {
                accepted.fetch_add(1, Ordering::SeqCst);
            }
        }));
    }

    barrier.wait();
    let drain = spawner.begin_close().unwrap();
    for worker in workers {
        worker.join().unwrap();
    }
    runtime.block_on(drain).unwrap();

    assert!(accepted.load(Ordering::SeqCst) <= SUBMISSIONS);
    assert_eq!(drops.load(Ordering::SeqCst), SUBMISSIONS);
    assert_eq!(spawner.retained_driver_count(), 0);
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

struct StartedPendingDrop {
    started: Option<mpsc::Sender<()>>,
    drops: Arc<AtomicUsize>,
}

impl Future for StartedPendingDrop {
    type Output = ();

    fn poll(mut self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<Self::Output> {
        if let Some(started) = self.started.take() {
            started.send(()).unwrap();
        }
        Poll::Pending
    }
}

impl Drop for StartedPendingDrop {
    fn drop(&mut self) {
        self.drops.fetch_add(1, Ordering::SeqCst);
    }
}

#[test]
fn owner_bound_task_reaches_zero_only_after_tokio_driver_exit() {
    let runtime = runtime();
    let spawner = TokioSpawner::new(runtime.handle().clone());
    let executors = Executors::new(Arc::new(NoopDispatcher));
    let mut app = Application::new();
    let entity = app.new_entity(()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let drops = Arc::new(AtomicUsize::new(0));
    let (started_tx, started_rx) = mpsc::channel();
    let (task, ticket) = app.register_task::<()>(origin, "tokio owner task").unwrap();

    assert!(
        executors
            .spawn_task_future(&spawner, None, ticket, {
                let drops = drops.clone();
                move |_| StartedPendingDrop {
                    started: Some(started_tx),
                    drops,
                }
            })
            .is_ok()
    );
    runtime.block_on(async {
        while started_rx.try_recv().is_err() {
            tokio::task::yield_now().await;
        }
    });

    drop(entity);
    assert_eq!(app.census().count(origin, CodeCarrierKind::AsyncWork), 1);

    runtime.block_on(spawner.begin_close().unwrap()).unwrap();
    assert_eq!(drops.load(Ordering::SeqCst), 1);
    let _ = app.poll_async_work();

    assert_eq!(task.status(), TaskStatus::Cancelled);
    assert_eq!(app.census().count(origin, CodeCarrierKind::AsyncWork), 0);
}
