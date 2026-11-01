//! Probe-owned main/deadline scheduling; managed-spawner and native proxy ownership stay separate.

use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::Waker;
use std::thread::{self, ThreadId};
use std::time::{Duration, Instant};

use fret_core::AppWindowId;
use fret_runtime::{DispatchPriority, Dispatcher, ExecCapabilities, Runnable};

const MAIN_BUDGET: usize = 64;

pub(crate) struct MainDrain {
    pub(crate) remaining: bool,
    pub(crate) next_deadline: Option<Instant>,
}

#[derive(Default)]
struct State {
    closed: bool,
    wake_pending: bool,
    main: VecDeque<Work>,
    delayed: Vec<(Instant, Work)>,
}

struct Work {
    task: Option<Runnable>,
    count: Arc<AtomicUsize>,
    failed: Arc<AtomicBool>,
}

fn contain(failed: &AtomicBool, action: impl FnOnce()) {
    if let Err(payload) = catch_unwind(AssertUnwindSafe(action)) {
        failed.store(true, Ordering::SeqCst);
        // Arbitrary panic-payload destructors cannot unwind through notification or cleanup.
        std::mem::forget(payload);
    }
}

impl Work {
    fn run(mut self) {
        if let Some(task) = self.task.take() {
            contain(&self.failed, task);
        }
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        if let Some(task) = self.task.take() {
            contain(&self.failed, || drop(task));
        }
        self.count.fetch_sub(1, Ordering::SeqCst);
    }
}

pub(crate) struct ProbeDispatcher {
    handle: tokio::runtime::Handle,
    main_thread: ThreadId,
    waker: Waker,
    state: Mutex<State>,
    main_count: Arc<AtomicUsize>,
    background_count: Arc<AtomicUsize>,
    failed: Arc<AtomicBool>,
}

impl ProbeDispatcher {
    pub(crate) fn new(handle: tokio::runtime::Handle, waker: Waker) -> Arc<Self> {
        Arc::new(Self {
            handle,
            main_thread: thread::current().id(),
            waker,
            state: Mutex::new(State::default()),
            main_count: Arc::new(AtomicUsize::new(0)),
            background_count: Arc::new(AtomicUsize::new(0)),
            failed: Arc::new(AtomicBool::new(false)),
        })
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|poisoned| {
            self.failed.store(true, Ordering::SeqCst);
            poisoned.into_inner()
        })
    }

    fn track(&self, task: Runnable, count: &Arc<AtomicUsize>) -> Work {
        count.fetch_add(1, Ordering::SeqCst);
        Work {
            task: Some(task),
            count: count.clone(),
            failed: self.failed.clone(),
        }
    }

    fn enqueue(&self, task: Runnable, deadline: Option<Instant>) {
        let mut rejected = Some(task);
        {
            let mut state = self.lock();
            if !state.closed {
                let work = self.track(rejected.take().unwrap(), &self.main_count);
                if let Some(deadline) = deadline {
                    let index = state.delayed.partition_point(|(at, _)| *at <= deadline);
                    state.delayed.insert(index, (deadline, work));
                } else {
                    state.main.push_back(work);
                }
            }
        }
        if let Some(task) = rejected {
            contain(&self.failed, || drop(task));
        } else {
            self.wake(None);
        }
    }

    pub(crate) fn drain_main(&self) -> MainDrain {
        assert_eq!(thread::current().id(), self.main_thread);
        for _ in 0..MAIN_BUDGET {
            let work = {
                let mut state = self.lock();
                if state.closed || self.failed() {
                    None
                } else if state
                    .delayed
                    .first()
                    .is_some_and(|(at, _)| *at <= Instant::now())
                {
                    Some(state.delayed.remove(0).1)
                } else {
                    state.main.pop_front()
                }
            };
            let Some(work) = work else { break };
            work.run();
        }
        let state = self.lock();
        let next_deadline = state.delayed.first().map(|(at, _)| *at);
        MainDrain {
            remaining: !state.main.is_empty()
                || next_deadline.is_some_and(|at| at <= Instant::now()),
            next_deadline,
        }
    }

    pub(crate) fn take_wake(&self) -> bool {
        std::mem::take(&mut self.lock().wake_pending)
    }

    pub(crate) fn close(&self) {
        let discarded = {
            let mut state = self.lock();
            state.closed = true;
            state.wake_pending = false;
            (
                std::mem::take(&mut state.main),
                std::mem::take(&mut state.delayed),
            )
        };
        drop(discarded);
    }

    pub(crate) fn outstanding_background(&self) -> usize {
        self.background_count.load(Ordering::SeqCst)
    }

    /// A scheduling observation, not a managed-executor drain receipt.
    pub(crate) fn is_idle(&self) -> bool {
        let state = self.lock();
        !state.wake_pending
            && self.main_count.load(Ordering::SeqCst) == 0
            && self.outstanding_background() == 0
    }

    pub(crate) fn failed(&self) -> bool {
        self.failed.load(Ordering::SeqCst)
    }
}

// SAFETY: Only drain_main executes main work, on the constructor thread. Tokio receives intact
// counted blocking wrappers; their counts cover execution and capture destruction. Queue and wake
// callbacks run outside the mutex. The caller retains the runtime and owns its separate drain.
unsafe impl Dispatcher for ProbeDispatcher {
    fn dispatch_on_main_thread(&self, task: Runnable) {
        self.enqueue(task, None);
    }

    fn dispatch_background(&self, task: Runnable, _priority: DispatchPriority) {
        let mut rejected = Some(task);
        let work = {
            let state = self.lock();
            (!state.closed).then(|| self.track(rejected.take().unwrap(), &self.background_count))
        };
        if let Some(work) = work {
            contain(&self.failed, || {
                drop(self.handle.spawn_blocking(move || work.run()))
            });
        } else {
            contain(&self.failed, || drop(rejected));
        }
    }

    fn dispatch_after(&self, delay: Duration, task: Runnable) {
        let Some(deadline) = Instant::now().checked_add(delay) else {
            self.failed.store(true, Ordering::SeqCst);
            contain(&self.failed, || drop(task));
            return;
        };
        self.enqueue(task, Some(deadline));
    }

    fn wake(&self, _window: Option<AppWindowId>) {
        {
            let mut state = self.lock();
            if state.closed || state.wake_pending {
                return;
            }
            state.wake_pending = true;
        }
        contain(&self.failed, || self.waker.wake_by_ref());
    }

    fn exec_capabilities(&self) -> ExecCapabilities {
        ExecCapabilities::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::task::Wake;

    #[derive(Default)]
    struct TestWake {
        calls: AtomicUsize,
        panic: AtomicBool,
    }

    impl Wake for TestWake {
        fn wake(self: Arc<Self>) {
            self.wake_by_ref();
        }
        fn wake_by_ref(self: &Arc<Self>) {
            self.calls.fetch_add(1, Ordering::SeqCst);
            assert!(!self.panic.load(Ordering::SeqCst), "test wake panic");
        }
    }

    fn setup() -> (tokio::runtime::Runtime, Arc<ProbeDispatcher>, Arc<TestWake>) {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .build()
            .unwrap();
        let wake = Arc::new(TestWake::default());
        let dispatcher = ProbeDispatcher::new(runtime.handle().clone(), Waker::from(wake.clone()));
        (runtime, dispatcher, wake)
    }

    #[test]
    fn cross_thread_main_queue_is_fifo_main_only_and_bounded() {
        let (_runtime, dispatcher, _wake) = setup();
        let main = thread::current().id();
        let values = Arc::new(Mutex::new(Vec::new()));
        let sender = dispatcher.clone();
        let recorded = values.clone();
        thread::spawn(move || {
            for n in 0..=MAIN_BUDGET {
                let recorded = recorded.clone();
                sender.dispatch_on_main_thread(Box::new(move || {
                    recorded.lock().unwrap().push((n, thread::current().id()))
                }));
            }
            assert!(catch_unwind(AssertUnwindSafe(|| sender.drain_main())).is_err());
        })
        .join()
        .unwrap();
        assert!(values.lock().unwrap().is_empty());
        assert!(dispatcher.drain_main().remaining);
        assert_eq!(values.lock().unwrap().len(), MAIN_BUDGET);
        assert!(!dispatcher.drain_main().remaining);
        assert_eq!(
            *values.lock().unwrap(),
            (0..=MAIN_BUDGET).map(|n| (n, main)).collect::<Vec<_>>()
        );
        dispatcher.close();
        assert!(dispatcher.is_idle());
    }

    #[test]
    fn delayed_work_waits_for_its_deadline_on_the_main_clock() {
        let (_runtime, dispatcher, _wake) = setup();
        let calls = Arc::new(AtomicUsize::new(0));
        let count = calls.clone();
        dispatcher.dispatch_after(
            Duration::from_secs(3600),
            Box::new(move || {
                count.fetch_add(1, Ordering::SeqCst);
            }),
        );
        let report = dispatcher.drain_main();
        assert!(!report.remaining);
        assert!(report.next_deadline.unwrap() > Instant::now());
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        let count = calls.clone();
        dispatcher.dispatch_after(
            Duration::ZERO,
            Box::new(move || {
                count.fetch_add(1, Ordering::SeqCst);
            }),
        );
        assert!(!dispatcher.drain_main().remaining);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        dispatcher.close();
        assert!(dispatcher.is_idle());
    }

    struct DropProbe(Arc<ProbeDispatcher>, Arc<AtomicUsize>);
    impl Drop for DropProbe {
        fn drop(&mut self) {
            self.0.take_wake();
            self.1.fetch_add(1, Ordering::SeqCst);
        }
    }

    #[test]
    fn close_drops_queued_work_but_waits_for_the_running_background_wrapper() {
        let (runtime, dispatcher, _wake) = setup();
        let drops = Arc::new(AtomicUsize::new(0));
        for delayed in [false, true] {
            let probe = DropProbe(dispatcher.clone(), drops.clone());
            let task: Runnable = Box::new(move || {
                drop(probe);
                panic!("queued work ran");
            });
            if delayed {
                dispatcher.dispatch_after(Duration::from_secs(3600), task);
            } else {
                dispatcher.dispatch_on_main_thread(task);
            }
        }
        let (started_tx, started_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let probe = DropProbe(dispatcher.clone(), drops.clone());
        dispatcher.dispatch_background(
            Box::new(move || {
                let _probe = probe;
                started_tx.send(thread::current().id()).unwrap();
                release_rx.recv_timeout(Duration::from_secs(5)).unwrap();
            }),
            DispatchPriority::Normal,
        );
        assert_ne!(
            started_rx.recv_timeout(Duration::from_secs(5)).unwrap(),
            thread::current().id()
        );
        dispatcher.close();
        assert_eq!(drops.load(Ordering::SeqCst), 2);
        for lane in 0..3 {
            let probe = DropProbe(dispatcher.clone(), drops.clone());
            let task: Runnable = Box::new(move || {
                drop(probe);
                panic!("closed work ran");
            });
            match lane {
                0 => dispatcher.dispatch_on_main_thread(task),
                1 => dispatcher.dispatch_after(Duration::ZERO, task),
                _ => dispatcher.dispatch_background(task, DispatchPriority::Normal),
            }
        }
        assert_eq!(drops.load(Ordering::SeqCst), 5);
        assert_eq!(dispatcher.outstanding_background(), 1);
        assert!(!dispatcher.is_idle());
        release_tx.send(()).unwrap();
        runtime.shutdown_timeout(Duration::from_secs(5));
        assert_eq!(drops.load(Ordering::SeqCst), 6);
        assert_eq!(dispatcher.outstanding_background(), 0);
        assert!(dispatcher.is_idle());
        assert!(!dispatcher.failed());
    }

    #[test]
    fn wake_coalesces_contains_failure_and_ignores_calls_after_close() {
        let (_runtime, dispatcher, wake) = setup();
        dispatcher.wake(None);
        dispatcher.wake(None);
        assert_eq!(wake.calls.load(Ordering::SeqCst), 1);
        assert!(dispatcher.take_wake());
        assert!(!dispatcher.take_wake());
        wake.panic.store(true, Ordering::SeqCst);
        assert!(catch_unwind(AssertUnwindSafe(|| dispatcher.wake(None))).is_ok());
        assert!(dispatcher.failed());
        assert_eq!(wake.calls.load(Ordering::SeqCst), 2);
        dispatcher.close();
        dispatcher.wake(None);
        assert_eq!(wake.calls.load(Ordering::SeqCst), 2);
        assert!(!dispatcher.take_wake());
    }
}
