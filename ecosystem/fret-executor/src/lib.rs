//! Ecosystem execution utilities (Inbox + light executor helpers).
//!
//! This crate intentionally lives under `ecosystem/*` so it can evolve without forcing kernel
//! churn in the core framework crates. The stable contract is the runner-provided
//! `fret_runtime::Dispatcher` plus its owner-bound drivers (ADRs 0184 and 0336).

use std::{
    collections::VecDeque,
    future::Future,
    panic::{AssertUnwindSafe, catch_unwind, resume_unwind},
    pin::Pin,
    sync::atomic::{AtomicBool, AtomicU8, Ordering},
    sync::{Arc, Mutex},
    task::{Context, Poll, Waker},
    time::Duration,
};

use fret_core::AppWindowId;
pub use fret_runtime::execution::{
    FutureDrain, FutureDrainClaimed, FutureDriverFailure, FutureSpawnRejectReason,
    FutureSpawnRejected, FutureSpawner, FutureSpawnerHandle, LocalDriver, LocalDriverPermit,
    SendDriver, SendDriverPermit,
};
use fret_runtime::subscription::{SubscriptionTicket, SubscriptionUnregisterError};
use fret_runtime::task::{TaskCancellation, TaskTicket};
use fret_runtime::{DispatchPriority, DispatcherHandle, InboxDrain, InboxDrainHost};

const EXECUTION_QUEUED: u8 = 0;
const EXECUTION_RUNNING: u8 = 1;
const EXECUTION_QUEUED_CANCELLED: u8 = 2;
const EXECUTION_COMPLETED: u8 = 3;
const EXECUTION_CANCELLED: u8 = 4;
const EXECUTION_ABORTED: u8 = 5;
const EXECUTION_PANICKED: u8 = 6;
const EXECUTION_QUARANTINED: u8 = 7;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ExecutionStatus {
    Queued,
    Running,
    CancellationRequested,
    Completed,
    Cancelled,
    Aborted,
    Panicked,
    Quarantined,
}

struct ExecutionControl {
    phase: AtomicU8,
    cancelled: AtomicBool,
    waker: Mutex<Option<Waker>>,
}

impl ExecutionControl {
    fn new() -> Self {
        Self {
            phase: AtomicU8::new(EXECUTION_QUEUED),
            cancelled: AtomicBool::new(false),
            waker: Mutex::new(None),
        }
    }

    fn status(&self) -> ExecutionStatus {
        match self.phase.load(Ordering::Acquire) {
            EXECUTION_QUEUED if self.cancelled.load(Ordering::Acquire) => {
                ExecutionStatus::CancellationRequested
            }
            EXECUTION_QUEUED => ExecutionStatus::Queued,
            EXECUTION_RUNNING if self.cancelled.load(Ordering::Acquire) => {
                ExecutionStatus::CancellationRequested
            }
            EXECUTION_RUNNING => ExecutionStatus::Running,
            EXECUTION_QUEUED_CANCELLED => ExecutionStatus::CancellationRequested,
            EXECUTION_COMPLETED => ExecutionStatus::Completed,
            EXECUTION_CANCELLED => ExecutionStatus::Cancelled,
            EXECUTION_ABORTED => ExecutionStatus::Aborted,
            EXECUTION_PANICKED => ExecutionStatus::Panicked,
            EXECUTION_QUARANTINED => ExecutionStatus::Quarantined,
            _ => ExecutionStatus::Quarantined,
        }
    }

    fn request_cancel(&self) {
        // Cancellation and start race on one phase transition. A queued job that loses this CAS
        // may already start, but it will observe the cooperative flag published below.
        let _ = self.phase.compare_exchange(
            EXECUTION_QUEUED,
            EXECUTION_QUEUED_CANCELLED,
            Ordering::AcqRel,
            Ordering::Acquire,
        );
        self.cancelled.store(true, Ordering::Release);
        let waker = self
            .waker
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take();
        if let Some(waker) = waker
            && let Err(panic) = catch_unwind(AssertUnwindSafe(|| waker.wake()))
        {
            discard_panic_payload(panic);
            self.quarantine();
        }
    }

    fn try_start(&self) -> bool {
        self.phase
            .compare_exchange(
                EXECUTION_QUEUED,
                EXECUTION_RUNNING,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .is_ok()
    }

    fn register_waker(&self, waker: &Waker) -> bool {
        if self.is_cancelled() || self.phase.load(Ordering::Acquire) == EXECUTION_QUARANTINED {
            return false;
        }
        let cloned = match catch_unwind(AssertUnwindSafe(|| waker.clone())) {
            Ok(cloned) => cloned,
            Err(panic) => {
                discard_panic_payload(panic);
                self.quarantine();
                return false;
            }
        };
        let mut cloned = Some(cloned);
        let (accepted, previous) = {
            let mut registered = self
                .waker
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if self.is_cancelled() || self.phase.load(Ordering::Acquire) == EXECUTION_QUARANTINED {
                (false, None)
            } else if registered
                .as_ref()
                .is_some_and(|registered| registered.will_wake(waker))
            {
                (true, None)
            } else {
                (
                    true,
                    registered.replace(
                        cloned
                            .take()
                            .expect("a cloned waker is consumed by at most one registry slot"),
                    ),
                )
            }
        };
        if let Err(panic) = catch_unwind(AssertUnwindSafe(|| drop(cloned.or(previous)))) {
            discard_panic_payload(panic);
            self.quarantine();
            return false;
        }
        accepted
    }

    fn acknowledge(&self, phase: u8) {
        let waker = self
            .waker
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take();
        if let Err(panic) = catch_unwind(AssertUnwindSafe(|| drop(waker))) {
            discard_panic_payload(panic);
            self.quarantine();
            return;
        }
        let mut observed = self.phase.load(Ordering::Acquire);
        loop {
            if observed == EXECUTION_QUARANTINED {
                return;
            }
            match self.phase.compare_exchange_weak(
                observed,
                phase,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => return,
                Err(current) => observed = current,
            }
        }
    }

    fn quarantine(&self) {
        self.phase.store(EXECUTION_QUARANTINED, Ordering::Release);
    }

    fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
            || self.phase.load(Ordering::Acquire) == EXECUTION_QUEUED_CANCELLED
    }

    fn is_finished(&self) -> bool {
        matches!(
            self.phase.load(Ordering::Acquire),
            EXECUTION_COMPLETED | EXECUTION_CANCELLED | EXECUTION_ABORTED | EXECUTION_PANICKED
        )
    }
}

#[derive(Clone)]
pub struct CancellationToken {
    control: Arc<ExecutionControl>,
}

impl CancellationToken {
    pub fn is_cancelled(&self) -> bool {
        self.control.is_cancelled()
    }

    pub fn cancel(&self) {
        self.control.request_cancel();
    }
}

impl std::fmt::Debug for CancellationToken {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("CancellationToken")
            .field("cancelled", &self.is_cancelled())
            .finish()
    }
}

#[must_use = "retain the task until it reaches a terminal status"]
pub struct BackgroundTask {
    token: CancellationToken,
}

impl BackgroundTask {
    pub fn cancel(&self) {
        self.token.cancel();
    }

    pub fn token(&self) -> CancellationToken {
        self.token.clone()
    }

    pub fn status(&self) -> ExecutionStatus {
        self.token.control.status()
    }

    pub fn is_finished(&self) -> bool {
        self.token.control.is_finished()
    }
}

impl std::fmt::Debug for BackgroundTask {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("BackgroundTask")
            .field("status", &self.status())
            .finish()
    }
}

impl Drop for BackgroundTask {
    fn drop(&mut self) {
        self.token.cancel();
    }
}

struct ExecutionTicket {
    control: Arc<ExecutionControl>,
    armed: bool,
}

impl ExecutionTicket {
    fn run<F>(mut self, task: F)
    where
        F: FnOnce(CancellationToken),
    {
        if !self.control.try_start() {
            let dropped = catch_unwind(AssertUnwindSafe(|| drop(task)));
            let phase = if dropped.is_err() {
                EXECUTION_PANICKED
            } else if self.control.is_cancelled() {
                EXECUTION_CANCELLED
            } else {
                EXECUTION_ABORTED
            };
            self.acknowledge(phase);
            if let Err(panic) = dropped {
                resume_unwind(panic);
            }
            return;
        }

        let token = CancellationToken {
            control: self.control.clone(),
        };
        let result = catch_unwind(AssertUnwindSafe(|| task(token)));
        let phase = if result.is_err() {
            EXECUTION_PANICKED
        } else if self.control.is_cancelled() {
            EXECUTION_CANCELLED
        } else {
            EXECUTION_COMPLETED
        };
        self.acknowledge(phase);
        if let Err(panic) = result {
            resume_unwind(panic);
        }
    }

    fn acknowledge(&mut self, phase: u8) {
        self.armed = false;
        self.control.acknowledge(phase);
    }
}

impl Drop for ExecutionTicket {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        let phase = if std::thread::panicking() {
            EXECUTION_PANICKED
        } else if self.control.is_cancelled() {
            EXECUTION_CANCELLED
        } else {
            EXECUTION_ABORTED
        };
        self.acknowledge(phase);
    }
}

struct ScheduledJob<F> {
    task: Option<F>,
    ticket: Option<ExecutionTicket>,
}

impl<F> ScheduledJob<F>
where
    F: FnOnce(CancellationToken),
{
    fn run(mut self) {
        let task = self.task.take().expect("a scheduled job runs at most once");
        let ticket = self
            .ticket
            .take()
            .expect("a scheduled job retains its terminal ticket");
        ticket.run(task);
    }
}

impl<F> Drop for ScheduledJob<F> {
    fn drop(&mut self) {
        let Some(task) = self.task.take() else {
            return;
        };
        let dropped = catch_unwind(AssertUnwindSafe(|| drop(task)));
        if let Some(mut ticket) = self.ticket.take() {
            let phase = if dropped.is_err() || std::thread::panicking() {
                EXECUTION_PANICKED
            } else if ticket.control.is_cancelled() {
                EXECUTION_CANCELLED
            } else {
                EXECUTION_ABORTED
            };
            ticket.acknowledge(phase);
        }
        if let Err(panic) = dropped {
            if std::thread::panicking() {
                std::mem::forget(panic);
            } else {
                resume_unwind(panic);
            }
        }
    }
}

struct TrackedFuture<Fut> {
    future: Option<Pin<Box<Fut>>>,
    ticket: Option<ExecutionTicket>,
    running: bool,
}

impl<Fut> TrackedFuture<Fut> {
    fn new(future: Fut, ticket: ExecutionTicket) -> Self {
        Self {
            future: Some(Box::pin(future)),
            ticket: Some(ticket),
            running: false,
        }
    }

    fn finish(&mut self, phase: u8) {
        let dropped = catch_unwind(AssertUnwindSafe(|| drop(self.future.take())));
        if let Some(mut ticket) = self.ticket.take() {
            ticket.acknowledge(if dropped.is_err() {
                EXECUTION_PANICKED
            } else {
                phase
            });
        }
        if let Err(panic) = dropped {
            discard_panic_payload(panic);
        }
    }
}

impl<Fut> Future for TrackedFuture<Fut>
where
    Fut: Future<Output = ()>,
{
    type Output = ();

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let this = self.get_mut();
        let Some(ticket) = this.ticket.as_ref() else {
            return Poll::Ready(());
        };
        if !this.running {
            if !ticket.control.try_start() {
                let phase = if ticket.control.is_cancelled() {
                    EXECUTION_CANCELLED
                } else {
                    EXECUTION_ABORTED
                };
                this.finish(phase);
                return Poll::Ready(());
            }
            this.running = true;
        }
        let control = &this
            .ticket
            .as_ref()
            .expect("a running future retains its terminal ticket")
            .control;
        if !control.register_waker(cx.waker()) {
            this.finish(EXECUTION_ABORTED);
            return Poll::Ready(());
        }
        if control.is_cancelled() {
            this.finish(EXECUTION_CANCELLED);
            return Poll::Ready(());
        }
        let polled = catch_unwind(AssertUnwindSafe(|| {
            this.future
                .as_mut()
                .expect("a running job retains its future")
                .as_mut()
                .poll(cx)
        }));
        match polled {
            Ok(Poll::Ready(())) => {
                let phase = if this
                    .ticket
                    .as_ref()
                    .is_some_and(|ticket| ticket.control.is_cancelled())
                {
                    EXECUTION_CANCELLED
                } else {
                    EXECUTION_COMPLETED
                };
                this.finish(phase);
                Poll::Ready(())
            }
            Ok(Poll::Pending) => {
                if this
                    .ticket
                    .as_ref()
                    .is_some_and(|ticket| ticket.control.is_cancelled())
                {
                    this.finish(EXECUTION_CANCELLED);
                    Poll::Ready(())
                } else {
                    Poll::Pending
                }
            }
            Err(panic) => {
                this.finish(EXECUTION_PANICKED);
                discard_panic_payload(panic);
                Poll::Ready(())
            }
        }
    }
}

impl<Fut> Unpin for TrackedFuture<Fut> {}

impl<Fut> Drop for TrackedFuture<Fut> {
    fn drop(&mut self) {
        if self.ticket.is_some() {
            let phase = if std::thread::panicking() {
                EXECUTION_PANICKED
            } else if self
                .ticket
                .as_ref()
                .is_some_and(|ticket| ticket.control.is_cancelled())
            {
                EXECUTION_CANCELLED
            } else {
                EXECUTION_ABORTED
            };
            self.finish(phase);
        }
    }
}

fn execution_pair() -> (BackgroundTask, ExecutionTicket) {
    let control = Arc::new(ExecutionControl::new());
    (
        BackgroundTask {
            token: CancellationToken {
                control: control.clone(),
            },
        },
        ExecutionTicket {
            control,
            armed: true,
        },
    )
}

fn discard_panic_payload(panic: Box<dyn std::any::Any + Send + 'static>) {
    if let Err(secondary) = catch_unwind(AssertUnwindSafe(|| drop(panic))) {
        std::mem::forget(secondary);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InboxOverflowStrategy {
    /// Reject new messages once the inbox reaches capacity.
    DropNewest,
    /// Drop the oldest queued message to make room for the new one.
    DropOldest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InboxConfig {
    pub capacity: usize,
    pub overflow: InboxOverflowStrategy,
}

impl Default for InboxConfig {
    fn default() -> Self {
        Self {
            capacity: 1024,
            overflow: InboxOverflowStrategy::DropOldest,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct InboxStats {
    pub dropped_newest: u64,
    pub dropped_oldest: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InboxEntryKind {
    Data,
    Control,
}

#[derive(Debug)]
struct InboxEntry<M> {
    kind: InboxEntryKind,
    message: M,
}

impl<M> InboxEntry<M> {
    fn data(message: M) -> Self {
        Self {
            kind: InboxEntryKind::Data,
            message,
        }
    }

    fn control(message: M) -> Self {
        Self {
            kind: InboxEntryKind::Control,
            message,
        }
    }
}

#[derive(Debug)]
struct InboxInner<M> {
    config: InboxConfig,
    queue: VecDeque<InboxEntry<M>>,
    stats: InboxStats,
}

/// Portable inbox with a bounded public data lane.
///
/// Intended usage:
/// - background producer sends messages into the inbox,
/// - producer calls `dispatcher.wake(...)` (or `dispatch_on_main_thread`) to prompt a driver boundary,
/// - UI/main thread drains at an explicit flush point and applies updates.
///
/// Executor lifecycle adapters also use an internal lossless control lane for terminal outcomes.
/// Those entries may temporarily exceed `capacity`; ordinary data can neither evict nor displace
/// them.
pub struct Inbox<M> {
    inner: Arc<Mutex<InboxInner<M>>>,
}

impl<M> Clone for Inbox<M> {
    fn clone(&self) -> Self {
        Self {
            inner: self.inner.clone(),
        }
    }
}

impl<M> Inbox<M> {
    pub fn new(config: InboxConfig) -> Self {
        Self {
            inner: Arc::new(Mutex::new(InboxInner {
                config,
                queue: VecDeque::new(),
                stats: InboxStats::default(),
            })),
        }
    }

    pub fn sender(&self) -> InboxSender<M> {
        InboxSender {
            inner: self.inner.clone(),
        }
    }

    pub fn drain(&self) -> Vec<M> {
        let mut out = Vec::new();
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        while let Some(entry) = inner.queue.pop_front() {
            out.push(entry.message);
        }
        out
    }

    pub fn stats(&self) -> InboxStats {
        let inner = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        inner.stats
    }
}

#[derive(Clone)]
pub struct InboxSender<M> {
    inner: Arc<Mutex<InboxInner<M>>>,
}

impl<M> InboxSender<M> {
    /// Attempts to enqueue a message according to the configured backpressure strategy.
    ///
    /// Returns `true` if the message was enqueued.
    pub fn send(&self, msg: M) -> bool {
        let mut msg = Some(msg);
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        let (accepted, evicted) = if inner.queue.len() < inner.config.capacity {
            inner.queue.push_back(InboxEntry::data(
                msg.take()
                    .expect("an inbox message is enqueued at most once"),
            ));
            (true, None)
        } else {
            match inner.config.overflow {
                InboxOverflowStrategy::DropNewest => {
                    inner.stats.dropped_newest = inner.stats.dropped_newest.saturating_add(1);
                    (false, None)
                }
                InboxOverflowStrategy::DropOldest => {
                    let data_index = inner
                        .queue
                        .iter()
                        .position(|entry| entry.kind == InboxEntryKind::Data);
                    if let Some(data_index) = data_index {
                        let evicted = inner.queue.remove(data_index);
                        inner.stats.dropped_oldest = inner.stats.dropped_oldest.saturating_add(1);
                        inner.queue.push_back(InboxEntry::data(
                            msg.take()
                                .expect("an inbox message is enqueued at most once"),
                        ));
                        (true, evicted)
                    } else {
                        inner.stats.dropped_newest = inner.stats.dropped_newest.saturating_add(1);
                        (false, None)
                    }
                }
            }
        };
        drop(inner);
        drop(evicted);
        accepted
    }

    fn send_control(&self, message: M) {
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        inner.queue.push_back(InboxEntry::control(message));
    }
}

/// Adapter that turns an [`Inbox`] into a runner-drainable [`InboxDrain`] implementation.
///
/// Register instances in `fret_runtime::InboxDrainRegistry` so runners can drain inboxes at a
/// driver boundary (ADR 0184).
type InboxDrainApply<M> = dyn Fn(&mut dyn InboxDrainHost, Option<AppWindowId>, M) + Send + Sync;

pub struct InboxDrainer<M> {
    inbox: Inbox<M>,
    window_hint: Option<AppWindowId>,
    apply: Arc<InboxDrainApply<M>>,
}

impl<M> InboxDrainer<M> {
    pub fn new(
        inbox: Inbox<M>,
        apply: impl Fn(&mut dyn InboxDrainHost, Option<AppWindowId>, M) + Send + Sync + 'static,
    ) -> Self {
        Self {
            inbox,
            window_hint: None,
            apply: Arc::new(apply),
        }
    }

    pub fn with_window_hint(mut self, window: AppWindowId) -> Self {
        self.window_hint = Some(window);
        self
    }
}

impl<M: Send + 'static> InboxDrain for InboxDrainer<M> {
    fn drain(&self, host: &mut dyn InboxDrainHost, window: Option<AppWindowId>) -> bool {
        let window = self.window_hint.or(window);
        let drained = self.inbox.drain();
        if drained.is_empty() {
            return false;
        }

        for msg in drained {
            (self.apply)(host, window, msg);
        }

        true
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpawnRejected {
    reason: FutureSpawnRejectReason,
}

impl SpawnRejected {
    pub fn reason(self) -> FutureSpawnRejectReason {
        self.reason
    }

    fn from_driver<F>(rejected: FutureSpawnRejected<F>) -> Self {
        let reason = rejected.reason();
        let driver = rejected.into_driver();
        if let Err(panic) = catch_unwind(AssertUnwindSafe(|| drop(driver))) {
            discard_panic_payload(panic);
        }
        Self { reason }
    }
}

impl std::fmt::Display for SpawnRejected {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "future spawner rejected the driver: {}",
            self.reason
        )
    }
}

impl std::error::Error for SpawnRejected {}

struct FutureInboxDelivery<M> {
    inbox: InboxSender<M>,
    dispatcher: DispatcherHandle,
    window: Option<AppWindowId>,
    token: CancellationToken,
    terminal: Option<M>,
}

impl<M> FutureInboxDelivery<M> {
    fn new(
        inbox: InboxSender<M>,
        dispatcher: DispatcherHandle,
        window: Option<AppWindowId>,
        token: CancellationToken,
        terminal: M,
    ) -> Self {
        Self {
            inbox,
            dispatcher,
            window,
            token,
            terminal: Some(terminal),
        }
    }

    fn complete(mut self, message: M) {
        let message = if self.token.is_cancelled() {
            self.terminal
                .take()
                .expect("a future delivery owns one fallback terminal message")
        } else {
            self.terminal = None;
            message
        };
        self.inbox.send_control(message);
        self.dispatcher.wake(self.window);
    }
}

impl<M> Drop for FutureInboxDelivery<M> {
    fn drop(&mut self) {
        let Some(message) = self.terminal.take() else {
            return;
        };
        let delivered = catch_unwind(AssertUnwindSafe(|| {
            self.inbox.send_control(message);
            self.dispatcher.wake(self.window);
        }));
        if let Err(panic) = delivered {
            discard_panic_payload(panic);
        }
    }
}

/// Thin helper over a runner-provided `Dispatcher`.
#[derive(Clone)]
pub struct Executors {
    dispatcher: DispatcherHandle,
}

impl Executors {
    pub fn new(dispatcher: DispatcherHandle) -> Self {
        Self { dispatcher }
    }

    /// Schedule one owner-bound runtime Task on the background executor.
    ///
    /// The runtime-owned ticket acknowledges cancellation, completion, panic, or scheduler drop;
    /// this adapter never owns an [`fret_runtime::Application`] and offers no detach path.
    pub fn spawn_task<T, F>(
        &self,
        window: Option<AppWindowId>,
        priority: DispatchPriority,
        ticket: TaskTicket<T>,
        task: F,
    ) where
        T: Send + 'static,
        F: FnOnce(TaskCancellation) -> T + Send + 'static,
    {
        let runnable = ticket.into_runnable(task, self.dispatcher.clone(), window);
        self.dispatcher.dispatch_background(runnable, priority);
    }

    /// Schedule one owner-bound runtime Task future.
    ///
    /// Rejection drops the returned driver immediately, which acknowledges the runtime Task as
    /// aborted without allowing the spawner to retain it ambiguously.
    pub fn spawn_task_future<T, F, Fut>(
        &self,
        spawner: &dyn FutureSpawner,
        window: Option<AppWindowId>,
        ticket: TaskTicket<T>,
        task: F,
    ) -> Result<(), SpawnRejected>
    where
        T: Send + 'static,
        F: FnOnce(TaskCancellation) -> Fut + Send + 'static,
        Fut: Future<Output = T> + Send + 'static,
    {
        let driver = ticket.into_send_driver(task, self.dispatcher.clone(), window);
        spawner
            .spawn_send(driver)
            .map_err(SpawnRejected::from_driver)
    }

    /// Schedule one owner-bound runtime Task future on a local executor.
    pub fn spawn_local_task_future<T, F, Fut>(
        &self,
        spawner: &dyn FutureSpawner,
        window: Option<AppWindowId>,
        ticket: TaskTicket<T>,
        task: F,
    ) -> Result<(), SpawnRejected>
    where
        T: Send + 'static,
        F: FnOnce(TaskCancellation) -> Fut + 'static,
        Fut: Future<Output = T> + 'static,
    {
        let driver = ticket.into_local_driver(task, self.dispatcher.clone(), window);
        spawner
            .spawn_local(driver)
            .map_err(SpawnRejected::from_driver)
    }

    /// Bind and submit one sendable owner-bound Subscription unregister driver.
    pub fn spawn_subscription<F, Fut>(
        &self,
        spawner: &dyn FutureSpawner,
        window: Option<AppWindowId>,
        ticket: SubscriptionTicket,
        unregister: F,
    ) -> Result<(), SpawnRejected>
    where
        F: FnOnce() -> Fut + Send + 'static,
        Fut: Future<Output = Result<(), SubscriptionUnregisterError>> + Send + 'static,
    {
        let driver = ticket.into_send_driver(unregister, self.dispatcher.clone(), window);
        spawner
            .spawn_send(driver)
            .map_err(SpawnRejected::from_driver)
    }

    /// Bind and submit one thread-local owner-bound Subscription unregister driver.
    pub fn spawn_local_subscription<F, Fut>(
        &self,
        spawner: &dyn FutureSpawner,
        window: Option<AppWindowId>,
        ticket: SubscriptionTicket,
        unregister: F,
    ) -> Result<(), SpawnRejected>
    where
        F: FnOnce() -> Fut + 'static,
        Fut: Future<Output = Result<(), SubscriptionUnregisterError>> + 'static,
    {
        let driver = ticket.into_local_driver(unregister, self.dispatcher.clone(), window);
        spawner
            .spawn_local(driver)
            .map_err(SpawnRejected::from_driver)
    }

    /// Spawn a `Send` future and deliver its output into an inbox, waking the runner on success.
    ///
    /// This is intended for integrating async runtimes (tokio/async-std/etc.) with Fret's
    /// driver-boundary inbox model (ADR 0184), without forcing a specific runtime on the kernel.
    pub fn spawn_future_to_inbox<M, Fut>(
        &self,
        spawner: &dyn LegacyFutureSpawner,
        window: Option<AppWindowId>,
        inbox: InboxSender<M>,
        task: impl FnOnce(CancellationToken) -> Fut + Send + 'static,
        terminal: M,
    ) -> Result<BackgroundTask, SpawnRejected>
    where
        M: Send + 'static,
        Fut: Future<Output = M> + Send + 'static,
    {
        let (handle, ticket) = execution_pair();
        let task_token = handle.token();
        let delivery = FutureInboxDelivery::new(
            inbox,
            self.dispatcher.clone(),
            window,
            task_token.clone(),
            terminal,
        );
        let future = TrackedFuture::new(
            async move {
                let msg = task(task_token.clone()).await;
                if task_token.is_cancelled() {
                    return;
                }
                delivery.complete(msg);
            },
            ticket,
        );

        if let Err(rejected) = spawner.spawn_send(Box::pin(future)) {
            return Err(SpawnRejected::from_driver(rejected));
        }
        Ok(handle)
    }

    /// Spawn a `!Send` future (usually wasm `spawn_local`) and deliver its output into an inbox.
    ///
    /// Returns `None` if the provided spawner does not support local futures.
    pub fn spawn_local_future_to_inbox<M, Fut>(
        &self,
        spawner: &dyn LegacyFutureSpawner,
        window: Option<AppWindowId>,
        inbox: InboxSender<M>,
        task: impl FnOnce(CancellationToken) -> Fut + 'static,
        terminal: M,
    ) -> Result<BackgroundTask, SpawnRejected>
    where
        M: Send + 'static,
        Fut: Future<Output = M> + 'static,
    {
        let (handle, ticket) = execution_pair();
        let task_token = handle.token();
        let delivery = FutureInboxDelivery::new(
            inbox,
            self.dispatcher.clone(),
            window,
            task_token.clone(),
            terminal,
        );
        let future = TrackedFuture::new(
            async move {
                let msg = task(task_token.clone()).await;
                if task_token.is_cancelled() {
                    return;
                }
                delivery.complete(msg);
            },
            ticket,
        );

        if let Err(rejected) = spawner.spawn_local(Box::pin(future)) {
            return Err(SpawnRejected::from_driver(rejected));
        }
        Ok(handle)
    }

    pub fn spawn_background(
        &self,
        priority: DispatchPriority,
        task: impl FnOnce(CancellationToken) + Send + 'static,
    ) -> BackgroundTask {
        let (handle, ticket) = execution_pair();
        let job = ScheduledJob {
            task: Some(task),
            ticket: Some(ticket),
        };
        self.dispatcher
            .dispatch_background(Box::new(move || job.run()), priority);
        handle
    }

    pub fn spawn_after(
        &self,
        delay: Duration,
        task: impl FnOnce(CancellationToken) + Send + 'static,
    ) -> BackgroundTask {
        let (handle, ticket) = execution_pair();
        let job = ScheduledJob {
            task: Some(task),
            ticket: Some(ticket),
        };
        self.dispatcher
            .dispatch_after(delay, Box::new(move || job.run()));
        handle
    }

    pub fn spawn_background_to_inbox<M: Send + 'static>(
        &self,
        window: Option<AppWindowId>,
        inbox: InboxSender<M>,
        task: impl FnOnce(CancellationToken) -> M + Send + 'static,
        terminal: M,
    ) -> BackgroundTask {
        let (handle, ticket) = execution_pair();
        let task_token = handle.token();
        let delivery = FutureInboxDelivery::new(
            inbox,
            self.dispatcher.clone(),
            window,
            task_token.clone(),
            terminal,
        );
        let job = ScheduledJob {
            task: Some(move |_token: CancellationToken| {
                let msg = task(task_token);
                delivery.complete(msg);
            }),
            ticket: Some(ticket),
        };
        self.dispatcher
            .dispatch_background(Box::new(move || job.run()), DispatchPriority::Normal);
        handle
    }
}

/// Temporary raw-future escape hatch for pre-vNext ecosystem adapters.
///
/// U21 removes this handle after Query, Mutation, and Inbox work becomes owner-bound.
pub type LegacyFutureSpawnerHandle = Arc<dyn LegacyFutureSpawner>;

pub type LegacySendFutureDriver = Pin<Box<dyn Future<Output = ()> + Send + 'static>>;
pub type LegacyLocalFutureDriver = Pin<Box<dyn Future<Output = ()> + 'static>>;
/// Quarantined raw-future spawner for legacy ecosystem adapters.
///
/// New runtime work must use [`FutureSpawner`]. This trait exists only to keep the U21 migration
/// surface explicit and mechanically countable; it is not a vNext ownership contract.
pub trait LegacyFutureSpawner: Send + Sync + 'static {
    fn spawn_send(
        &self,
        driver: LegacySendFutureDriver,
    ) -> Result<(), FutureSpawnRejected<LegacySendFutureDriver>>;

    fn spawn_local(
        &self,
        driver: LegacyLocalFutureDriver,
    ) -> Result<(), FutureSpawnRejected<LegacyLocalFutureDriver>> {
        Err(FutureSpawnRejected::new(
            FutureSpawnRejectReason::Unsupported,
            driver,
        ))
    }

    fn begin_close(&self) -> Result<FutureDrain, FutureDrainClaimed>;
}

#[cfg(feature = "tokio")]
#[derive(Clone)]
pub struct TokioSpawner {
    handle: tokio::runtime::Handle,
    drivers: Arc<TokioDrivers>,
}

#[cfg(feature = "tokio")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TokioDriverPhase {
    Open,
    Closing,
    Drained,
}

#[cfg(feature = "tokio")]
struct TokioDriverState {
    phase: TokioDriverPhase,
    drivers: tokio::task::JoinSet<()>,
    reservations: usize,
    reservation_waker: Option<Waker>,
    failure: Option<FutureDriverFailure>,
    next_drain_generation: u64,
    drain_claim: Option<u64>,
}

#[cfg(feature = "tokio")]
impl Default for TokioDriverState {
    fn default() -> Self {
        Self {
            phase: TokioDriverPhase::Open,
            drivers: tokio::task::JoinSet::new(),
            reservations: 0,
            reservation_waker: None,
            failure: None,
            next_drain_generation: 0,
            drain_claim: None,
        }
    }
}

#[cfg(feature = "tokio")]
#[derive(Default)]
struct TokioDrivers {
    state: Mutex<TokioDriverState>,
}

#[cfg(feature = "tokio")]
impl TokioDrivers {
    fn lock(&self) -> std::sync::MutexGuard<'_, TokioDriverState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn record_failure(state: &mut TokioDriverState, failure: FutureDriverFailure) {
        let priority = |failure| match failure {
            FutureDriverFailure::Panicked => 2,
            FutureDriverFailure::UnexpectedCancellationObservedWhileOpen => 1,
            FutureDriverFailure::DrainUnsupported => 0,
        };
        if state
            .failure
            .is_none_or(|current| priority(failure) > priority(current))
        {
            state.failure = Some(failure);
        }
    }

    fn record_join_result(
        state: &mut TokioDriverState,
        result: Result<(), tokio::task::JoinError>,
    ) -> Option<Box<dyn std::any::Any + Send + 'static>> {
        let Err(error) = result else {
            return None;
        };
        if error.is_panic() {
            Self::record_failure(state, FutureDriverFailure::Panicked);
            Some(error.into_panic())
        } else if state.phase == TokioDriverPhase::Open {
            Self::record_failure(
                state,
                FutureDriverFailure::UnexpectedCancellationObservedWhileOpen,
            );
            None
        } else {
            None
        }
    }

    fn reap_ready(state: &mut TokioDriverState) -> Vec<Box<dyn std::any::Any + Send + 'static>> {
        let mut panic_payloads = Vec::new();
        while let Some(result) = state.drivers.try_join_next() {
            panic_payloads.extend(Self::record_join_result(state, result));
        }
        if state.failure.is_some() && state.phase == TokioDriverPhase::Open {
            state.phase = TokioDriverPhase::Closing;
            state.drivers.abort_all();
        }
        panic_payloads
    }

    fn len(&self) -> usize {
        let state = self.lock();
        state.drivers.len().saturating_add(state.reservations)
    }

    fn release_reservation_wake(waker: Option<Waker>) {
        let Some(waker) = waker else {
            return;
        };
        // A panicking task Waker violates the Future progress contract. Isolate it so reservation
        // release still completes; the Future cannot synthesize a replacement scheduler wake.
        if let Err(panic) = catch_unwind(AssertUnwindSafe(|| waker.wake())) {
            discard_panic_payload(panic);
        }
    }

    fn discard_reservation_waker(waker: Option<Waker>) {
        if let Err(panic) = catch_unwind(AssertUnwindSafe(|| drop(waker))) {
            discard_panic_payload(panic);
        }
    }

    fn submit_reserved(&self, driver: SendDriver, handle: &tokio::runtime::Handle) {
        let wake = {
            let mut state = self.lock();
            state.reservations = state
                .reservations
                .checked_sub(1)
                .expect("a reserved Tokio submission retains one reservation");
            state.drivers.spawn_on(driver, handle);
            if state.phase != TokioDriverPhase::Open {
                state.drivers.abort_all();
            }
            (state.reservations == 0)
                .then(|| state.reservation_waker.take())
                .flatten()
        };
        Self::release_reservation_wake(wake);
    }

    fn abandon_reservation(&self) {
        let wake = {
            let mut state = self.lock();
            state.reservations = state
                .reservations
                .checked_sub(1)
                .expect("an abandoned Tokio submission retains one reservation");
            (state.reservations == 0)
                .then(|| state.reservation_waker.take())
                .flatten()
        };
        Self::release_reservation_wake(wake);
    }
}

#[cfg(feature = "tokio")]
impl Drop for TokioDrivers {
    fn drop(&mut self) {
        let state = match self.state.get_mut() {
            Ok(state) => state,
            Err(poisoned) => poisoned.into_inner(),
        };
        state.phase = TokioDriverPhase::Closing;
        state.drivers.abort_all();
    }
}

#[cfg(feature = "tokio")]
#[must_use = "poll the drain receipt until every accepted Tokio driver has exited"]
pub struct TokioDrain {
    drivers: Arc<TokioDrivers>,
    generation: u64,
    result: Option<Result<(), FutureDriverFailure>>,
}

#[cfg(feature = "tokio")]
impl Future for TokioDrain {
    type Output = Result<(), FutureDriverFailure>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let this = self.get_mut();
        if let Some(result) = this.result {
            return Poll::Ready(result);
        }
        let drivers = this.drivers.clone();
        let (poll, panic_payloads, retired_waker) = {
            let mut state = drivers.lock();
            let mut panic_payloads = Vec::new();
            let mut retired_waker = None;
            let poll = loop {
                match state.phase {
                    TokioDriverPhase::Open => {
                        state.phase = TokioDriverPhase::Closing;
                        state.drivers.abort_all();
                    }
                    TokioDriverPhase::Closing => match state.drivers.poll_join_next(cx) {
                        Poll::Ready(Some(result)) => {
                            panic_payloads
                                .extend(TokioDrivers::record_join_result(&mut state, result));
                        }
                        Poll::Ready(None) => {
                            if state.reservations == 0 {
                                state.phase = TokioDriverPhase::Drained;
                                if state.drain_claim == Some(this.generation) {
                                    state.drain_claim = None;
                                }
                                break Poll::Ready(match state.failure {
                                    Some(failure) => Err(failure),
                                    None => Ok(()),
                                });
                            }
                            if !state
                                .reservation_waker
                                .as_ref()
                                .is_some_and(|registered| registered.will_wake(cx.waker()))
                            {
                                retired_waker = state.reservation_waker.replace(cx.waker().clone());
                            }
                            break Poll::Pending;
                        }
                        Poll::Pending => break Poll::Pending,
                    },
                    TokioDriverPhase::Drained => {
                        if state.drain_claim == Some(this.generation) {
                            state.drain_claim = None;
                        }
                        break Poll::Ready(match state.failure {
                            Some(failure) => Err(failure),
                            None => Ok(()),
                        });
                    }
                }
            };
            (poll, panic_payloads, retired_waker)
        };
        TokioDrivers::discard_reservation_waker(retired_waker);
        for payload in panic_payloads {
            discard_panic_payload(payload);
        }
        if let Poll::Ready(result) = poll {
            this.result = Some(result);
        }
        poll
    }
}

#[cfg(feature = "tokio")]
impl Drop for TokioDrain {
    fn drop(&mut self) {
        if self.result.is_none() {
            let retired_waker = {
                let mut state = self.drivers.lock();
                if state.drain_claim == Some(self.generation) {
                    state.drain_claim = None;
                    state.reservation_waker.take()
                } else {
                    None
                }
            };
            TokioDrivers::discard_reservation_waker(retired_waker);
        }
    }
}

#[cfg(feature = "tokio")]
impl TokioSpawner {
    pub fn new(handle: tokio::runtime::Handle) -> Self {
        Self {
            handle,
            drivers: Arc::new(TokioDrivers::default()),
        }
    }

    pub fn try_current() -> Result<Self, tokio::runtime::TryCurrentError> {
        Ok(Self::new(tokio::runtime::Handle::try_current()?))
    }

    /// Reap driver handles only after Tokio reports that their futures have terminated.
    pub fn reap_finished(&self) {
        let panic_payloads = TokioDrivers::reap_ready(&mut self.drivers.lock());
        for payload in panic_payloads {
            discard_panic_payload(payload);
        }
    }

    /// Close submission, abort every retained driver, and return the sole active drain receipt.
    pub fn begin_close(&self) -> Result<TokioDrain, FutureDrainClaimed> {
        let (claim, panic_payloads) = {
            let mut state = self.drivers.lock();
            let panic_payloads = TokioDrivers::reap_ready(&mut state);
            if state.phase == TokioDriverPhase::Open {
                state.phase = TokioDriverPhase::Closing;
                state.drivers.abort_all();
            }
            let claim = if state.drain_claim.is_some() {
                Err(FutureDrainClaimed)
            } else {
                state.next_drain_generation = state.next_drain_generation.wrapping_add(1).max(1);
                let generation = state.next_drain_generation;
                state.drain_claim = Some(generation);
                Ok(generation)
            };
            (claim, panic_payloads)
        };
        for payload in panic_payloads {
            discard_panic_payload(payload);
        }
        claim.map(|generation| TokioDrain {
            drivers: self.drivers.clone(),
            generation,
            result: None,
        })
    }

    pub fn retained_driver_count(&self) -> usize {
        self.drivers.len()
    }

    fn spawn_send_driver<D>(&self, driver: D) -> Result<(), FutureSpawnRejected<D>>
    where
        D: Future<Output = ()> + Send + 'static,
    {
        let mut driver = Some(driver);
        let (result, panic_payloads) = {
            let mut state = self.drivers.lock();
            let panic_payloads = TokioDrivers::reap_ready(&mut state);
            let result = if state.phase == TokioDriverPhase::Open {
                state.drivers.spawn_on(
                    driver
                        .take()
                        .expect("a Tokio driver is submitted or rejected exactly once"),
                    &self.handle,
                );
                Ok(())
            } else {
                Err(FutureSpawnRejected::new(
                    FutureSpawnRejectReason::Closed,
                    driver
                        .take()
                        .expect("a Tokio driver is submitted or rejected exactly once"),
                ))
            };
            (result, panic_payloads)
        };
        for payload in panic_payloads {
            discard_panic_payload(payload);
        }
        result
    }

    fn reserve_send_driver(&self) -> Result<SendDriverPermit, FutureSpawnRejectReason> {
        let (result, panic_payloads) = {
            let mut state = self.drivers.lock();
            let panic_payloads = TokioDrivers::reap_ready(&mut state);
            let result = if state.phase == TokioDriverPhase::Open {
                match state.reservations.checked_add(1) {
                    Some(reservations) => {
                        state.reservations = reservations;
                        Ok(())
                    }
                    None => Err(FutureSpawnRejectReason::Unavailable),
                }
            } else {
                Err(FutureSpawnRejectReason::Closed)
            };
            (result, panic_payloads)
        };
        for payload in panic_payloads {
            discard_panic_payload(payload);
        }
        result?;
        let submitting_drivers = self.drivers.clone();
        let abandoning_drivers = self.drivers.clone();
        let handle = self.handle.clone();
        // SAFETY: the reservation is counted under the same lock as close. A reserved submit is
        // accepted even after close and is then immediately aborted into the tracked JoinSet.
        Ok(unsafe {
            SendDriverPermit::new(
                move |driver| submitting_drivers.submit_reserved(driver, &handle),
                move || abandoning_drivers.abandon_reservation(),
            )
        })
    }
}

#[cfg(feature = "tokio")]
// SAFETY: Tokio receives the opaque driver directly, retains every JoinSet entry, closes admission
// under the same lock, and resolves TokioDrain only after every accepted entry has joined.
unsafe impl FutureSpawner for TokioSpawner {
    fn spawn_send(&self, driver: SendDriver) -> Result<(), FutureSpawnRejected<SendDriver>> {
        self.spawn_send_driver(driver)
    }

    fn reserve_send(&self) -> Result<SendDriverPermit, FutureSpawnRejectReason> {
        self.reserve_send_driver()
    }

    fn begin_close(&self) -> Result<FutureDrain, FutureDrainClaimed> {
        TokioSpawner::begin_close(self).map(|drain| Box::pin(drain) as FutureDrain)
    }
}

#[cfg(feature = "tokio")]
impl LegacyFutureSpawner for TokioSpawner {
    fn spawn_send(
        &self,
        driver: LegacySendFutureDriver,
    ) -> Result<(), FutureSpawnRejected<LegacySendFutureDriver>> {
        self.spawn_send_driver(driver)
    }

    fn begin_close(&self) -> Result<FutureDrain, FutureDrainClaimed> {
        TokioSpawner::begin_close(self).map(|drain| Box::pin(drain) as FutureDrain)
    }
}

#[cfg(all(feature = "wasm", any(target_arch = "wasm32", test)))]
#[derive(Debug, Default)]
struct WasmDriverState {
    closed: bool,
    drain_claimed: bool,
    reservations: usize,
}

#[cfg(all(feature = "wasm", any(target_arch = "wasm32", test)))]
#[derive(Debug, Default)]
struct WasmDrivers {
    state: Mutex<WasmDriverState>,
}

#[cfg(all(feature = "wasm", any(target_arch = "wasm32", test)))]
impl WasmDrivers {
    fn submit<D>(&self, driver: D, spawn: impl FnOnce(D)) -> Result<(), FutureSpawnRejected<D>> {
        let state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if state.closed {
            return Err(FutureSpawnRejected::new(
                FutureSpawnRejectReason::Closed,
                driver,
            ));
        }
        spawn(driver);
        drop(state);
        Ok(())
    }

    fn begin_close(self: &Arc<Self>) -> Result<WasmDrain, FutureDrainClaimed> {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.closed = true;
        if state.drain_claimed {
            return Err(FutureDrainClaimed);
        }
        state.drain_claimed = true;
        Ok(WasmDrain {
            drivers: self.clone(),
            resolved: false,
        })
    }

    fn reserve(&self) -> Result<(), FutureSpawnRejectReason> {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if state.closed {
            return Err(FutureSpawnRejectReason::Closed);
        }
        state.reservations = state
            .reservations
            .checked_add(1)
            .ok_or(FutureSpawnRejectReason::Unavailable)?;
        Ok(())
    }

    fn submit_reserved<D>(&self, driver: D, spawn: impl FnOnce(D)) {
        {
            let mut state = self
                .state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            state.reservations = state
                .reservations
                .checked_sub(1)
                .expect("a reserved wasm submission retains one reservation");
        }
        spawn(driver);
    }

    fn abandon_reservation(&self) {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.reservations = state
            .reservations
            .checked_sub(1)
            .expect("an abandoned wasm submission retains one reservation");
    }

    fn release_drain_claim(&self) {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .drain_claimed = false;
    }
}

#[cfg(all(feature = "wasm", any(target_arch = "wasm32", test)))]
struct WasmDrain {
    drivers: Arc<WasmDrivers>,
    resolved: bool,
}

#[cfg(all(feature = "wasm", any(target_arch = "wasm32", test)))]
impl Future for WasmDrain {
    type Output = Result<(), FutureDriverFailure>;

    fn poll(mut self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<Self::Output> {
        if !self.resolved {
            self.drivers.release_drain_claim();
            self.resolved = true;
        }
        Poll::Ready(Err(FutureDriverFailure::DrainUnsupported))
    }
}

#[cfg(all(feature = "wasm", any(target_arch = "wasm32", test)))]
impl Drop for WasmDrain {
    fn drop(&mut self) {
        if !self.resolved {
            self.drivers.release_drain_claim();
        }
    }
}

#[cfg(all(feature = "wasm", target_arch = "wasm32"))]
#[derive(Debug, Clone, Default)]
pub struct WasmSpawner {
    drivers: Arc<WasmDrivers>,
}

#[cfg(all(feature = "wasm", target_arch = "wasm32"))]
impl WasmSpawner {
    pub fn new() -> Self {
        Self::default()
    }
}

#[cfg(all(feature = "wasm", target_arch = "wasm32"))]
// SAFETY: wasm submissions linearize with close under WasmDrivers, spawn_local owns the opaque
// driver directly, and the unsupported drain result forces restart/full reload rather than claiming
// quiescence. No patch-domain wrapper is added around the driver.
unsafe impl FutureSpawner for WasmSpawner {
    fn spawn_send(&self, driver: SendDriver) -> Result<(), FutureSpawnRejected<SendDriver>> {
        self.drivers
            .submit(driver, wasm_bindgen_futures::spawn_local)
    }

    fn spawn_local(&self, driver: LocalDriver) -> Result<(), FutureSpawnRejected<LocalDriver>> {
        self.drivers
            .submit(driver, wasm_bindgen_futures::spawn_local)
    }

    fn reserve_send(&self) -> Result<SendDriverPermit, FutureSpawnRejectReason> {
        self.drivers.reserve()?;
        let submitting_drivers = self.drivers.clone();
        let abandoning_drivers = self.drivers.clone();
        // SAFETY: reservation and close linearize under WasmDrivers. A pre-close reservation is
        // submitted exactly once even if close happened in between; unsupported drain remains a
        // restart/full-reload result rather than a false quiescence claim.
        Ok(unsafe {
            SendDriverPermit::new(
                move |driver| {
                    submitting_drivers.submit_reserved(driver, wasm_bindgen_futures::spawn_local);
                },
                move || abandoning_drivers.abandon_reservation(),
            )
        })
    }

    fn reserve_local(&self) -> Result<LocalDriverPermit, FutureSpawnRejectReason> {
        self.drivers.reserve()?;
        let submitting_drivers = self.drivers.clone();
        let abandoning_drivers = self.drivers.clone();
        // SAFETY: reservation and close linearize under WasmDrivers. The permit remains on the
        // browser main thread, and a pre-close reservation is submitted exactly once even if close
        // happens between reservation and submission.
        Ok(unsafe {
            LocalDriverPermit::new(
                move |driver| {
                    submitting_drivers.submit_reserved(driver, wasm_bindgen_futures::spawn_local);
                },
                move || abandoning_drivers.abandon_reservation(),
            )
        })
    }

    fn begin_close(&self) -> Result<FutureDrain, FutureDrainClaimed> {
        self.drivers
            .begin_close()
            .map(|drain| Box::pin(drain) as FutureDrain)
    }
}

#[cfg(all(feature = "wasm", target_arch = "wasm32"))]
impl LegacyFutureSpawner for WasmSpawner {
    fn spawn_send(
        &self,
        driver: LegacySendFutureDriver,
    ) -> Result<(), FutureSpawnRejected<LegacySendFutureDriver>> {
        self.drivers
            .submit(driver, wasm_bindgen_futures::spawn_local)
    }

    fn spawn_local(
        &self,
        driver: LegacyLocalFutureDriver,
    ) -> Result<(), FutureSpawnRejected<LegacyLocalFutureDriver>> {
        self.drivers
            .submit(driver, wasm_bindgen_futures::spawn_local)
    }

    fn begin_close(&self) -> Result<FutureDrain, FutureDrainClaimed> {
        self.drivers
            .begin_close()
            .map(|drain| Box::pin(drain) as FutureDrain)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::pin::Pin;
    use std::sync::atomic::{AtomicUsize, Ordering as AtomicOrdering};

    use fret_runtime::{Dispatcher, ExecCapabilities, Runnable};
    use pollster::block_on;

    #[derive(Default)]
    struct TestDispatcher {
        main: Mutex<Vec<Runnable>>,
        background: Mutex<Vec<Runnable>>,
        after: Mutex<Vec<(Duration, Runnable)>>,
        wakes: AtomicUsize,
    }

    impl TestDispatcher {
        fn drain_background(&self) {
            let tasks = {
                let Ok(mut guard) = self.background.lock() else {
                    return;
                };
                std::mem::take(&mut *guard)
            };
            for task in tasks {
                task();
            }
        }

        fn drain_after(&self) {
            let tasks = {
                let Ok(mut guard) = self.after.lock() else {
                    return;
                };
                std::mem::take(&mut *guard)
            };
            for (_delay, task) in tasks {
                task();
            }
        }
    }

    // SAFETY: The test scheduler owns only stable test queues and invokes each Runnable directly.
    unsafe impl Dispatcher for TestDispatcher {
        fn dispatch_on_main_thread(&self, task: Runnable) {
            let Ok(mut guard) = self.main.lock() else {
                return;
            };
            guard.push(task);
        }

        fn dispatch_background(&self, task: Runnable, _priority: DispatchPriority) {
            let Ok(mut guard) = self.background.lock() else {
                return;
            };
            guard.push(task);
        }

        fn dispatch_after(&self, delay: Duration, task: Runnable) {
            let Ok(mut guard) = self.after.lock() else {
                return;
            };
            guard.push((delay, task));
        }

        fn wake(&self, _window: Option<AppWindowId>) {
            self.wakes.fetch_add(1, AtomicOrdering::Relaxed);
        }

        fn exec_capabilities(&self) -> ExecCapabilities {
            ExecCapabilities::default()
        }
    }

    #[cfg(feature = "wasm")]
    #[test]
    fn wasm_admission_honors_pre_close_reservations_and_exposes_one_drain_claim() {
        let drivers = Arc::new(WasmDrivers::default());
        assert!(drivers.submit(1, drop).is_ok());
        assert_eq!(drivers.reserve(), Ok(()));
        assert_eq!(drivers.reserve(), Ok(()));

        let drain = drivers.begin_close().unwrap();
        assert!(drivers.begin_close().is_err());
        assert_eq!(drivers.reserve(), Err(FutureSpawnRejectReason::Closed));
        let rejected = drivers.submit(2, drop).unwrap_err();
        assert_eq!(rejected.reason(), FutureSpawnRejectReason::Closed);
        assert_eq!(rejected.into_driver(), 2);

        let mut submitted = None;
        drivers.submit_reserved(3, |driver| submitted = Some(driver));
        assert_eq!(submitted, Some(3));
        drivers.abandon_reservation();

        drop(drain);
        assert!(drivers.begin_close().is_ok());
    }

    #[test]
    fn inbox_drop_newest_rejects_when_full() {
        let inbox = Inbox::new(InboxConfig {
            capacity: 2,
            overflow: InboxOverflowStrategy::DropNewest,
        });
        let sender = inbox.sender();

        assert!(sender.send(1));
        assert!(sender.send(2));
        assert!(!sender.send(3));

        assert_eq!(inbox.drain(), vec![1, 2]);
        assert_eq!(
            inbox.stats(),
            InboxStats {
                dropped_newest: 1,
                dropped_oldest: 0
            }
        );
    }

    #[test]
    fn inbox_drop_oldest_eviction_keeps_latest() {
        let inbox = Inbox::new(InboxConfig {
            capacity: 2,
            overflow: InboxOverflowStrategy::DropOldest,
        });
        let sender = inbox.sender();

        assert!(sender.send(1));
        assert!(sender.send(2));
        assert!(sender.send(3));

        assert_eq!(inbox.drain(), vec![2, 3]);
        assert_eq!(
            inbox.stats(),
            InboxStats {
                dropped_newest: 0,
                dropped_oldest: 1
            }
        );
    }

    #[test]
    fn terminal_delivery_cannot_be_evicted_by_data_overflow() {
        let dispatcher = Arc::new(TestDispatcher::default());
        let inbox = Inbox::new(InboxConfig {
            capacity: 1,
            overflow: InboxOverflowStrategy::DropOldest,
        });
        let sender = inbox.sender();
        let (task, ticket) = execution_pair();
        let delivery = FutureInboxDelivery::new(sender.clone(), dispatcher, None, task.token(), 99);

        delivery.complete(1);
        assert!(!sender.send(2));

        assert_eq!(inbox.drain(), vec![1]);
        assert_eq!(
            inbox.stats(),
            InboxStats {
                dropped_newest: 1,
                dropped_oldest: 0,
            }
        );
        drop(ticket);
    }

    #[test]
    fn data_overflow_skips_terminal_control_entries() {
        let inbox = Inbox::new(InboxConfig {
            capacity: 2,
            overflow: InboxOverflowStrategy::DropOldest,
        });
        let sender = inbox.sender();

        assert!(sender.send(1));
        sender.send_control(2);
        assert!(sender.send(3));

        assert_eq!(inbox.drain(), vec![2, 3]);
        assert_eq!(
            inbox.stats(),
            InboxStats {
                dropped_newest: 0,
                dropped_oldest: 1,
            }
        );
    }

    #[test]
    fn terminal_control_bypasses_drop_newest_capacity() {
        let inbox = Inbox::new(InboxConfig {
            capacity: 1,
            overflow: InboxOverflowStrategy::DropNewest,
        });
        let sender = inbox.sender();

        assert!(sender.send(1));
        sender.send_control(2);

        assert_eq!(inbox.drain(), vec![1, 2]);
        assert_eq!(inbox.stats(), InboxStats::default());
    }

    #[test]
    fn poisoned_inbox_lock_does_not_discard_terminal_control() {
        let inbox = Inbox::new(InboxConfig::default());
        let sender = inbox.sender();
        let poisoned = catch_unwind(AssertUnwindSafe(|| {
            let _guard = inbox.inner.lock().unwrap();
            panic!("poison inbox lock");
        }));
        assert!(poisoned.is_err());

        sender.send_control(7);

        assert_eq!(inbox.drain(), vec![7]);
        assert_eq!(inbox.stats(), InboxStats::default());
    }

    #[test]
    fn dropped_background_task_delivers_terminal_message() {
        let dispatcher = Arc::new(TestDispatcher::default());
        let ex = Executors::new(dispatcher.clone());

        let inbox = Inbox::new(InboxConfig {
            capacity: 4,
            overflow: InboxOverflowStrategy::DropOldest,
        });
        let sender = inbox.sender();

        let ran = Arc::new(AtomicUsize::new(0));
        {
            let ran = ran.clone();
            let task = ex.spawn_background_to_inbox(
                None,
                sender,
                move |_| {
                    ran.fetch_add(1, AtomicOrdering::Relaxed);
                    123
                },
                999,
            );
            drop(task);
        }

        dispatcher.drain_background();

        assert_eq!(ran.load(AtomicOrdering::Relaxed), 0);
        assert_eq!(inbox.drain(), vec![999]);
        assert_eq!(dispatcher.wakes.load(AtomicOrdering::Relaxed), 1);
    }

    #[test]
    fn retained_background_task_runs_and_acknowledges_completion() {
        let dispatcher = Arc::new(TestDispatcher::default());
        let ex = Executors::new(dispatcher.clone());

        let inbox = Inbox::new(InboxConfig {
            capacity: 4,
            overflow: InboxOverflowStrategy::DropOldest,
        });
        let sender = inbox.sender();

        let ran = Arc::new(AtomicUsize::new(0));
        let task = {
            let ran = ran.clone();
            ex.spawn_background_to_inbox(
                None,
                sender,
                move |_| {
                    ran.fetch_add(1, AtomicOrdering::Relaxed);
                    456
                },
                999,
            )
        };

        dispatcher.drain_background();

        assert_eq!(ran.load(AtomicOrdering::Relaxed), 1);
        assert_eq!(inbox.drain(), vec![456]);
        assert_eq!(dispatcher.wakes.load(AtomicOrdering::Relaxed), 1);
        assert_eq!(task.status(), ExecutionStatus::Completed);
    }

    #[test]
    fn cancelled_after_task_suppresses_callback() {
        let dispatcher = Arc::new(TestDispatcher::default());
        let ex = Executors::new(dispatcher.clone());

        let ran = Arc::new(AtomicUsize::new(0));
        let task = {
            let ran = ran.clone();
            ex.spawn_after(Duration::from_secs(1), move |_| {
                ran.fetch_add(1, AtomicOrdering::Relaxed);
            })
        };

        task.cancel();
        dispatcher.drain_after();

        assert_eq!(ran.load(AtomicOrdering::Relaxed), 0);
        assert_eq!(task.status(), ExecutionStatus::Cancelled);
    }

    #[derive(Default)]
    struct TestSpawner {
        send: Mutex<Vec<Pin<Box<dyn Future<Output = ()> + Send + 'static>>>>,
    }

    impl TestSpawner {
        fn drain_send(&self) -> Vec<Pin<Box<dyn Future<Output = ()> + Send + 'static>>> {
            let mut guard = self.send.lock().unwrap();
            std::mem::take(&mut *guard)
        }
    }

    impl LegacyFutureSpawner for TestSpawner {
        fn spawn_send(
            &self,
            driver: LegacySendFutureDriver,
        ) -> Result<(), FutureSpawnRejected<LegacySendFutureDriver>> {
            self.send.lock().unwrap().push(driver);
            Ok(())
        }

        fn begin_close(&self) -> Result<FutureDrain, FutureDrainClaimed> {
            drop(self.drain_send());
            Ok(Box::pin(std::future::ready(Ok(()))))
        }
    }

    #[test]
    fn dropped_future_task_delivers_terminal_message() {
        let dispatcher = Arc::new(TestDispatcher::default());
        let ex = Executors::new(dispatcher.clone());
        let spawner = TestSpawner::default();

        let inbox = Inbox::new(InboxConfig {
            capacity: 4,
            overflow: InboxOverflowStrategy::DropOldest,
        });
        let sender = inbox.sender();

        let ran = Arc::new(AtomicUsize::new(0));
        {
            let ran = ran.clone();
            let task = ex
                .spawn_future_to_inbox(
                    &spawner,
                    None,
                    sender,
                    move |_| async move {
                        ran.fetch_add(1, AtomicOrdering::Relaxed);
                        123
                    },
                    999,
                )
                .unwrap();
            drop(task);
        }

        for task in spawner.drain_send() {
            block_on(task);
        }

        assert_eq!(ran.load(AtomicOrdering::Relaxed), 0);
        assert_eq!(inbox.drain(), vec![999]);
        assert_eq!(dispatcher.wakes.load(AtomicOrdering::Relaxed), 1);
    }

    #[test]
    fn retained_future_task_runs_and_acknowledges_completion() {
        let dispatcher = Arc::new(TestDispatcher::default());
        let ex = Executors::new(dispatcher.clone());
        let spawner = TestSpawner::default();

        let inbox = Inbox::new(InboxConfig {
            capacity: 4,
            overflow: InboxOverflowStrategy::DropOldest,
        });
        let sender = inbox.sender();

        let ran = Arc::new(AtomicUsize::new(0));
        let task = {
            let ran = ran.clone();
            ex.spawn_future_to_inbox(
                &spawner,
                None,
                sender,
                move |_| async move {
                    ran.fetch_add(1, AtomicOrdering::Relaxed);
                    456
                },
                999,
            )
            .unwrap()
        };

        for task in spawner.drain_send() {
            block_on(task);
        }

        assert_eq!(ran.load(AtomicOrdering::Relaxed), 1);
        assert_eq!(inbox.drain(), vec![456]);
        assert_eq!(dispatcher.wakes.load(AtomicOrdering::Relaxed), 1);
        assert_eq!(task.status(), ExecutionStatus::Completed);
    }

    #[cfg(feature = "tokio")]
    #[test]
    fn tokio_driver_reservation_survives_close_and_keeps_drain_pending() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let spawner = TokioSpawner::new(runtime.handle().clone());
        let permit = spawner.reserve_send().unwrap();
        assert_eq!(spawner.retained_driver_count(), 1);

        let mut app = fret_runtime::Application::new();
        let entity = app.new_entity(()).unwrap();
        let origin = app.entity_origin(entity.id()).unwrap();
        let (task, ticket) = app.register_task::<()>(origin, "reserved driver").unwrap();
        let dispatcher = Arc::new(TestDispatcher::default());
        let driver = ticket.into_send_driver(|_| async {}, dispatcher, None);
        let mut drain = Box::pin(spawner.begin_close().unwrap());
        let waker = Waker::noop();
        let mut cx = Context::from_waker(waker);

        assert!(matches!(drain.as_mut().poll(&mut cx), Poll::Pending));
        permit.submit(driver);
        assert!(runtime.block_on(drain).is_ok());
        app.poll_async_work();
        assert_eq!(task.status(), fret_runtime::task::TaskStatus::Aborted);
        assert_eq!(spawner.retained_driver_count(), 0);
        drop(entity);
    }

    #[cfg(feature = "tokio")]
    #[test]
    fn tokio_abandoned_driver_reservation_unblocks_drain() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let spawner = TokioSpawner::new(runtime.handle().clone());
        let permit = spawner.reserve_send().unwrap();
        let mut drain = Box::pin(spawner.begin_close().unwrap());
        let waker = Waker::noop();
        let mut cx = Context::from_waker(waker);

        assert!(matches!(drain.as_mut().poll(&mut cx), Poll::Pending));
        drop(permit);

        assert!(runtime.block_on(drain).is_ok());
        assert_eq!(spawner.retained_driver_count(), 0);
    }

    #[cfg(feature = "tokio")]
    #[test]
    fn tokio_driver_failure_is_reaped_before_reservation_admission() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let spawner = TokioSpawner::new(runtime.handle().clone());
        {
            let mut state = spawner.drivers.lock();
            state
                .drivers
                .spawn_on(async { panic!("managed driver panic") }, runtime.handle());
        }
        runtime.block_on(async { tokio::task::yield_now().await });

        assert_eq!(
            spawner.reserve_send().unwrap_err(),
            FutureSpawnRejectReason::Closed
        );
        let state = spawner.drivers.lock();
        assert_eq!(state.phase, TokioDriverPhase::Closing);
        assert_eq!(state.failure, Some(FutureDriverFailure::Panicked));
        assert_eq!(state.reservations, 0);
    }

    #[cfg(feature = "tokio")]
    #[test]
    fn tokio_panic_failure_outranks_an_earlier_unexpected_cancellation() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let drivers = TokioDrivers::default();
        let abort = {
            let mut state = drivers.lock();
            state
                .drivers
                .spawn_on(std::future::pending::<()>(), runtime.handle())
        };
        abort.abort();
        runtime.block_on(async { tokio::task::yield_now().await });

        let cancellation_payloads = {
            let mut state = drivers.lock();
            let payloads = TokioDrivers::reap_ready(&mut state);
            assert_eq!(
                state.failure,
                Some(FutureDriverFailure::UnexpectedCancellationObservedWhileOpen)
            );
            payloads
        };
        assert!(cancellation_payloads.is_empty());

        {
            let mut state = drivers.lock();
            state.drivers.spawn_on(
                async {
                    panic!("later driver panic");
                },
                runtime.handle(),
            );
        }
        runtime.block_on(async { tokio::task::yield_now().await });
        let panic_payloads = {
            let mut state = drivers.lock();
            let payloads = TokioDrivers::reap_ready(&mut state);
            assert_eq!(state.failure, Some(FutureDriverFailure::Panicked));
            payloads
        };
        for payload in panic_payloads {
            discard_panic_payload(payload);
        }
    }
}
