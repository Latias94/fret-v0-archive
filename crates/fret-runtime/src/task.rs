use std::any::{Any, TypeId};
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::marker::PhantomData;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::task::Waker;

use fret_core::AppWindowId;
use fret_core::time::Instant;
use slotmap::SlotMap;

use crate::census::CarrierId;
use crate::driver_exit::ExitWakeOnce;
use crate::entity::EntityWorkTarget;
use crate::execution::{DispatcherHandle, LocalDriver, Runnable, SendDriver};
use crate::origin::OriginEnvelope;
use crate::owner::{CodeOrigin, OwnerError, OwnerId, RuntimeId};
use crate::restart::RuntimeEntryError;
use crate::task_future::{LocalTaskFuture, TaskFuture};
use crate::task_group::QuiescenceDeadline;

mod entity_completion;

pub(crate) const TASK_COMPLETION_BATCH_LIMIT: usize = 1024;
pub(crate) const TASK_COMPLETION_CAPACITY: usize = 4096;

pub(crate) use entity_completion::{
    EntityTaskCompletionRoute, TaskCompletionEnvelope, TaskCompletionPermit, TaskCompletionQueue,
    TaskCompletionSender, TaskCompletionSignal,
};

slotmap::new_key_type! {
    struct TaskSlot;
}

const QUEUED: u8 = 0;
const RUNNING: u8 = 1;
const CANCELLATION_REQUESTED: u8 = 2;
const EXITING_COMPLETED: u8 = 3;
const EXITING_CANCELLED: u8 = 4;
const EXITING_PANICKED: u8 = 5;
const EXITING_ABORTED: u8 = 6;
const COMPLETION_PENDING: u8 = 7;
const COMPLETED: u8 = 8;
const CANCELLED: u8 = 9;
const PANICKED: u8 = 10;
const ABORTED: u8 = 11;
const QUARANTINED: u8 = 12;

/// Generational identity for one owner-bound unit of asynchronous work.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TaskId {
    runtime: RuntimeId,
    slot: TaskSlot,
}

impl TaskId {
    fn new(runtime: RuntimeId, slot: TaskSlot) -> Self {
        Self { runtime, slot }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum TaskStatus {
    Queued,
    Running,
    CancellationRequested,
    DriverExitPending,
    /// The driver exited successfully and its result awaits the owning Entity's runtime boundary.
    /// Cancellation or owner close does not make this terminal until that boundary discards it.
    CompletionPending,
    Completed,
    Cancelled,
    Panicked,
    Aborted,
    Quarantined,
}

pub(crate) struct TaskControl {
    phase: AtomicU8,
    abandoned: AtomicBool,
    submission_abandoned: AtomicBool,
    runtime_retentions: AtomicUsize,
    waker: Mutex<Option<Waker>>,
    timing: Mutex<TaskTiming>,
    exit_wake: ExitWakeOnce,
    completion: OnceLock<Box<TaskCompletionSignal>>,
}

#[derive(Default)]
struct TaskTiming {
    close_deadline: Option<QuiescenceDeadline>,
    terminal_at: Option<Instant>,
}

impl TaskControl {
    fn new() -> Self {
        Self {
            phase: AtomicU8::new(QUEUED),
            abandoned: AtomicBool::new(false),
            submission_abandoned: AtomicBool::new(false),
            runtime_retentions: AtomicUsize::new(0),
            waker: Mutex::new(None),
            timing: Mutex::new(TaskTiming::default()),
            exit_wake: ExitWakeOnce::new(),
            completion: OnceLock::new(),
        }
    }

    fn status(&self) -> TaskStatus {
        match self.phase.load(Ordering::Acquire) {
            QUEUED => TaskStatus::Queued,
            RUNNING => TaskStatus::Running,
            CANCELLATION_REQUESTED => TaskStatus::CancellationRequested,
            EXITING_COMPLETED | EXITING_CANCELLED | EXITING_PANICKED | EXITING_ABORTED => {
                TaskStatus::DriverExitPending
            }
            COMPLETION_PENDING => TaskStatus::CompletionPending,
            COMPLETED if self.abandoned.load(Ordering::Acquire) => TaskStatus::Cancelled,
            COMPLETED => TaskStatus::Completed,
            CANCELLED => TaskStatus::Cancelled,
            PANICKED => TaskStatus::Panicked,
            ABORTED => TaskStatus::Aborted,
            QUARANTINED => TaskStatus::Quarantined,
            _ => TaskStatus::Panicked,
        }
    }

    fn request_cancel(&self) {
        let mut observed = self.phase.load(Ordering::Acquire);
        loop {
            match observed {
                QUEUED | RUNNING => match self.phase.compare_exchange_weak(
                    observed,
                    CANCELLATION_REQUESTED,
                    Ordering::AcqRel,
                    Ordering::Acquire,
                ) {
                    Ok(_) => break,
                    Err(current) => observed = current,
                },
                CANCELLATION_REQUESTED => return,
                EXITING_COMPLETED | EXITING_CANCELLED | EXITING_PANICKED | EXITING_ABORTED
                | COMPLETION_PENDING | COMPLETED | CANCELLED | PANICKED | ABORTED | QUARANTINED => {
                    return;
                }
                _ => {
                    self.quarantine();
                    return;
                }
            }
        }
        self.wake_after_cancel_request();
    }

    fn wake_after_cancel_request(&self) {
        let waker = self
            .waker
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take();
        if let Some(waker) = waker
            && let Err(panic) = catch_unwind(AssertUnwindSafe(|| waker.wake()))
        {
            let _ = dispose_panic_payload(panic);
            self.quarantine();
        }
    }

    fn record_close_deadline(&self, deadline: QuiescenceDeadline) {
        let mut timing = self
            .timing
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        timing.close_deadline = Some(
            timing
                .close_deadline
                .map_or(deadline, |current| current.earliest(deadline)),
        );
    }

    fn begin_extension_session_close(&self, deadline: QuiescenceDeadline) {
        let mut observed = self.phase.load(Ordering::Acquire);
        loop {
            match observed {
                QUEUED | RUNNING => match self.phase.compare_exchange_weak(
                    observed,
                    CANCELLATION_REQUESTED,
                    Ordering::AcqRel,
                    Ordering::Acquire,
                ) {
                    Ok(_) => {
                        self.abandoned.store(true, Ordering::Release);
                        self.record_close_deadline(deadline);
                        self.wake_after_cancel_request();
                        return;
                    }
                    Err(current) => observed = current,
                },
                CANCELLATION_REQUESTED | EXITING_CANCELLED | CANCELLED => {
                    self.abandoned.store(true, Ordering::Release);
                    self.record_close_deadline(deadline);
                    return;
                }
                EXITING_COMPLETED => {
                    // Natural completion already won the terminal-state race, so session close
                    // must not rewrite the outcome as cancellation. The driver still owes an
                    // exact acknowledgement before the close deadline, though.
                    self.record_close_deadline(deadline);
                    return;
                }
                COMPLETION_PENDING | COMPLETED => return,
                EXITING_PANICKED | EXITING_ABORTED => {
                    self.record_close_deadline(deadline);
                    return;
                }
                PANICKED | ABORTED | QUARANTINED => return,
                _ => {
                    self.quarantine();
                    return;
                }
            }
        }
    }

    fn try_start(&self) -> bool {
        self.phase
            .compare_exchange(QUEUED, RUNNING, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }

    fn is_cancel_requested(&self) -> bool {
        matches!(
            self.phase.load(Ordering::Acquire),
            CANCELLATION_REQUESTED | EXITING_CANCELLED | CANCELLED
        )
    }

    fn abandon(&self) {
        self.abandoned.store(true, Ordering::Release);
        self.request_cancel();
    }

    fn retain_for_runtime(&self) {
        self.runtime_retentions
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |current| {
                current.checked_add(1)
            })
            .expect("Task runtime retention overflow requires process restart");
    }

    fn release_runtime_retention(&self) {
        let previous = self.runtime_retentions.fetch_sub(1, Ordering::AcqRel);
        assert!(previous > 0, "Task runtime retention underflow");
    }

    fn is_runtime_retained(&self) -> bool {
        self.runtime_retentions.load(Ordering::Acquire) != 0
    }

    fn is_abandoned(&self) -> bool {
        self.abandoned.load(Ordering::Acquire)
    }

    fn abandon_submission(&self) {
        self.submission_abandoned.store(true, Ordering::Release);
        let outcome = if self.is_cancel_requested() {
            TaskOutcome::Cancelled
        } else {
            TaskOutcome::Aborted
        };
        if self.begin_exit(outcome).is_none() && !self.is_quarantined() {
            self.quarantine();
        }
    }

    fn acknowledge_abandoned_submission(&self) {
        if !self.submission_abandoned.load(Ordering::Acquire) {
            return;
        }
        let outcome = match self.phase.load(Ordering::Acquire) {
            EXITING_CANCELLED => TaskOutcome::Cancelled,
            EXITING_ABORTED => TaskOutcome::Aborted,
            CANCELLED | ABORTED | QUARANTINED => return,
            _ => {
                self.quarantine();
                return;
            }
        };
        self.acknowledge_exit(outcome);
    }

    fn register_waker(&self, waker: &Waker) -> bool {
        if self.is_cancel_requested() || self.is_quarantined() {
            return false;
        }

        let cloned = match catch_unwind(AssertUnwindSafe(|| waker.clone())) {
            Ok(cloned) => cloned,
            Err(panic) => {
                let _ = dispose_panic_payload(panic);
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
            if self.is_cancel_requested() || self.is_quarantined() {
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
        let discarded = cloned.or(previous);
        if let Err(panic) = catch_unwind(AssertUnwindSafe(|| drop(discarded))) {
            let _ = dispose_panic_payload(panic);
            self.quarantine();
            return false;
        }
        accepted
    }

    fn begin_exit(&self, requested: TaskOutcome) -> Option<TaskOutcome> {
        let mut observed = self.phase.load(Ordering::Acquire);
        loop {
            if observed == QUARANTINED {
                return None;
            }
            let outcome = match (observed, requested) {
                (CANCELLATION_REQUESTED, TaskOutcome::Panicked) => TaskOutcome::Panicked,
                (CANCELLATION_REQUESTED, _) => TaskOutcome::Cancelled,
                (QUEUED | RUNNING, outcome) => outcome,
                (
                    EXITING_COMPLETED | EXITING_CANCELLED | EXITING_PANICKED | EXITING_ABORTED
                    | COMPLETION_PENDING | COMPLETED | CANCELLED | PANICKED | ABORTED,
                    _,
                ) => return None,
                _ => {
                    self.quarantine();
                    return None;
                }
            };
            match self.phase.compare_exchange_weak(
                observed,
                outcome.exiting_phase(),
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => return Some(outcome),
                Err(current) => observed = current,
            }
        }
    }

    fn acknowledge_exit(&self, outcome: TaskOutcome) {
        let waker = self
            .waker
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take();
        if let Err(panic) = catch_unwind(AssertUnwindSafe(|| drop(waker))) {
            let _ = dispose_panic_payload(panic);
            self.quarantine();
            return;
        }
        let terminal_at = Instant::now();
        self.timing
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .terminal_at
            .get_or_insert(terminal_at);
        let completion = self.completion.get();
        let terminal_phase = if outcome == TaskOutcome::Completed && completion.is_some() {
            COMPLETION_PENDING
        } else {
            outcome.terminal_phase()
        };
        if self
            .phase
            .compare_exchange(
                outcome.exiting_phase(),
                terminal_phase,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .is_ok()
        {
            if let Some(completion) = completion {
                if outcome == TaskOutcome::Completed {
                    completion.notify();
                } else {
                    completion.discard();
                }
            }
            self.exit_wake.notify_after_commit();
        } else if self.phase.load(Ordering::Acquire) != QUARANTINED {
            self.quarantine();
        }
    }

    fn quarantine(&self) {
        self.phase.store(QUARANTINED, Ordering::Release);
        if let Some(completion) = self.completion.get() {
            completion.discard();
        }
        self.exit_wake.notify_after_commit();
    }

    fn bind_exit_wake(&self, dispatcher: DispatcherHandle, window: Option<AppWindowId>) -> bool {
        self.exit_wake.bind(dispatcher, window)
    }

    fn bind_completion(&self, completion: TaskCompletionSignal) -> bool {
        self.completion.set(Box::new(completion)).is_ok()
    }

    fn is_acknowledged(&self) -> bool {
        matches!(
            self.phase.load(Ordering::Acquire),
            COMPLETION_PENDING | COMPLETED | CANCELLED | PANICKED | ABORTED
        )
    }

    fn is_finished(&self) -> bool {
        matches!(
            self.status(),
            TaskStatus::Completed
                | TaskStatus::Cancelled
                | TaskStatus::Panicked
                | TaskStatus::Aborted
                | TaskStatus::Quarantined
        )
    }

    fn mark_completion_delivered(&self) {
        if self
            .phase
            .compare_exchange(
                COMPLETION_PENDING,
                COMPLETED,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .is_err()
            && self.phase.load(Ordering::Acquire) != QUARANTINED
        {
            self.quarantine();
        }
    }

    fn is_quarantined(&self) -> bool {
        self.phase.load(Ordering::Acquire) == QUARANTINED
    }

    fn begin_close(&self, deadline: QuiescenceDeadline) {
        self.record_close_deadline(deadline);
        self.abandon();
    }

    fn terminal_after_close_deadline(&self) -> bool {
        let timing = self
            .timing
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        matches!(
            (timing.close_deadline, timing.terminal_at),
            (Some(deadline), Some(terminal_at)) if deadline.reached_at(terminal_at)
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TaskOutcome {
    Completed,
    Cancelled,
    Panicked,
    Aborted,
}

impl TaskOutcome {
    const fn exiting_phase(self) -> u8 {
        match self {
            Self::Completed => EXITING_COMPLETED,
            Self::Cancelled => EXITING_CANCELLED,
            Self::Panicked => EXITING_PANICKED,
            Self::Aborted => EXITING_ABORTED,
        }
    }

    const fn terminal_phase(self) -> u8 {
        match self {
            Self::Completed => COMPLETED,
            Self::Cancelled => CANCELLED,
            Self::Panicked => PANICKED,
            Self::Aborted => ABORTED,
        }
    }
}

/// Cooperative cancellation view passed to owner-bound task code.
#[derive(Clone)]
pub struct TaskCancellation {
    control: Arc<TaskControl>,
}

impl TaskCancellation {
    pub fn is_cancelled(&self) -> bool {
        self.control.is_cancel_requested()
    }
}

impl std::fmt::Debug for TaskCancellation {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("TaskCancellation")
            .field("cancelled", &self.is_cancelled())
            .finish()
    }
}

/// Owner-bound lifecycle handle for one asynchronous operation.
///
/// Explicit [`Task::cancel`] always requests cancellation. Dropping an ordinary handle also
/// requests cancellation; an Extension root session may retain the same operation after its
/// public observation handle is dropped, and exact session teardown then owns cancellation.
/// There is deliberately no detach operation.
#[must_use = "retain or explicitly cancel a Task; ordinary handle drop requests cancellation"]
pub struct Task {
    id: TaskId,
    origin: CodeOrigin,
    control: Arc<TaskControl>,
}

impl Task {
    pub fn id(&self) -> TaskId {
        self.id
    }

    pub fn origin(&self) -> CodeOrigin {
        self.origin
    }

    pub fn status(&self) -> TaskStatus {
        self.control.status()
    }

    pub fn is_finished(&self) -> bool {
        self.control.is_finished()
    }

    pub fn is_cancel_requested(&self) -> bool {
        self.control.is_cancel_requested() || self.control.is_abandoned()
    }

    /// Request cancellation and abandon any result that has not entered its completion callback.
    ///
    /// A Task already in [`TaskStatus::CompletionPending`] remains unfinished until the runtime
    /// acknowledges and discards its retained output at an application boundary.
    pub fn cancel(&self) {
        self.control.abandon();
    }

    pub(crate) fn retain_for_runtime(&self) -> RuntimeTaskRetention {
        self.control.retain_for_runtime();
        RuntimeTaskRetention {
            id: self.id,
            control: self.control.clone(),
        }
    }

    #[cfg(test)]
    pub(crate) fn is_runtime_retained_for_test(&self) -> bool {
        self.control.is_runtime_retained()
    }
}

impl Drop for Task {
    fn drop(&mut self) {
        if !self.control.is_runtime_retained() {
            self.cancel();
        }
    }
}

/// Runtime-owned lifetime retention for an Extension-managed Task.
///
/// Cancellation remains an explicit owner-close operation. Releasing this retention after natural
/// completion must not rewrite the observable Task outcome as cancellation.
pub(crate) struct RuntimeTaskRetention {
    id: TaskId,
    control: Arc<TaskControl>,
}

impl RuntimeTaskRetention {
    pub(crate) const fn id(&self) -> TaskId {
        self.id
    }
}

impl Drop for RuntimeTaskRetention {
    fn drop(&mut self) {
        self.control.release_runtime_retention();
    }
}

impl std::fmt::Debug for Task {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Task")
            .field("id", &self.id)
            .field("status", &self.status())
            .finish_non_exhaustive()
    }
}

struct TaskPayload<T> {
    output: Mutex<Option<OriginEnvelope<T>>>,
}

impl<T> TaskPayload<T> {
    fn new() -> Self {
        Self {
            output: Mutex::new(None),
        }
    }

    fn store(&self, output: OriginEnvelope<T>) {
        *self
            .output
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(output);
    }

    fn take(&self) -> Option<OriginEnvelope<T>> {
        self.output
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take()
    }
}

trait ErasedTaskPayload: Any {
    fn as_any(&self) -> &dyn Any;
    fn take_boxed(&self) -> Option<(CodeOrigin, Box<dyn Any + 'static>)>;
}

impl<T: 'static> ErasedTaskPayload for TaskPayload<T> {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn take_boxed(&self) -> Option<(CodeOrigin, Box<dyn Any + 'static>)> {
        let output = self.take()?;
        let origin = output.origin();
        Some((origin, Box::new(output.into_payload())))
    }
}

#[doc(hidden)]
pub struct TaskTicket<T> {
    id: TaskId,
    origin: CodeOrigin,
    control: Arc<TaskControl>,
    payload: Option<Arc<TaskPayload<T>>>,
    _not_send: PhantomData<Rc<()>>,
}

impl<T> TaskTicket<T> {
    pub fn id(&self) -> TaskId {
        self.id
    }

    pub fn origin(&self) -> CodeOrigin {
        self.origin
    }

    pub fn into_runnable<F>(
        mut self,
        task: F,
        dispatcher: DispatcherHandle,
        window: Option<AppWindowId>,
    ) -> Runnable
    where
        T: Send + 'static,
        F: FnOnce(TaskCancellation) -> T + Send + 'static,
    {
        let origin = self.origin;
        let control = self.control.clone();
        let payload = self.take_payload();
        let work = Box::new(move |cancellation| {
            payload.store(OriginEnvelope::new(origin, task(cancellation)));
        });
        TaskRunnable::new(control, work).into_dispatcher_runnable(dispatcher, window)
    }

    pub fn into_local_driver<F, Fut>(
        mut self,
        task: F,
        dispatcher: DispatcherHandle,
        window: Option<AppWindowId>,
    ) -> LocalDriver
    where
        T: 'static,
        F: FnOnce(TaskCancellation) -> Fut + 'static,
        Fut: Future<Output = T> + 'static,
    {
        let origin = self.origin;
        let control = self.control.clone();
        let payload = self.take_payload();
        LocalTaskFuture::new(
            control,
            Box::new(move |cancellation| {
                let future = task(cancellation);
                Box::pin(async move {
                    payload.store(OriginEnvelope::new(origin, future.await));
                })
            }),
        )
        .into_runtime_driver(dispatcher, window)
    }

    pub fn into_send_driver<F, Fut>(
        mut self,
        task: F,
        dispatcher: DispatcherHandle,
        window: Option<AppWindowId>,
    ) -> SendDriver
    where
        T: Send + 'static,
        F: FnOnce(TaskCancellation) -> Fut + Send + 'static,
        Fut: Future<Output = T> + Send + 'static,
    {
        let origin = self.origin;
        let control = self.control.clone();
        let payload = self.take_payload();
        TaskFuture::new(
            control,
            Box::new(move |cancellation| {
                let future = task(cancellation);
                Box::pin(async move {
                    payload.store(OriginEnvelope::new(origin, future.await));
                })
            }),
        )
        .into_runtime_driver(dispatcher, window)
    }

    fn take_payload(&mut self) -> Arc<TaskPayload<T>> {
        self.payload
            .take()
            .expect("an armed TaskTicket retains its worker payload")
    }
}

impl<T> Drop for TaskTicket<T> {
    fn drop(&mut self) {
        let Some(payload) = self.payload.take() else {
            return;
        };
        let dropped = catch_unwind(AssertUnwindSafe(|| drop(payload)));
        if let Err(panic) = dropped {
            if std::thread::panicking() {
                std::mem::forget(panic);
            } else {
                let _ = dispose_panic_payload(panic);
            }
            self.control.quarantine();
            return;
        }
        self.control.abandon_submission();
    }
}

type ErasedTaskWork = Box<dyn FnOnce(TaskCancellation) + Send + 'static>;

/// Type-erased synchronous Task driver.
///
/// The driver publishes terminal acknowledgement after erased user work is destroyed and before
/// it invokes the process-lifetime runtime wake hint.
#[must_use = "submit the driver to a Dispatcher or run/drop it to acknowledge termination"]
pub(crate) struct TaskRunnable {
    work: Option<ErasedTaskWork>,
    exit: TaskDriverExit,
}

impl TaskRunnable {
    fn new(control: Arc<TaskControl>, work: ErasedTaskWork) -> Self {
        Self {
            work: Some(work),
            exit: TaskDriverExit::new(control),
        }
    }

    fn into_dispatcher_runnable(
        mut self,
        dispatcher: DispatcherHandle,
        window: Option<AppWindowId>,
    ) -> Runnable {
        self.exit.bind_wake(dispatcher, window);
        Box::new(move || self.run())
    }

    pub(crate) fn run(mut self) {
        let work = self.work.take().expect("a TaskRunnable runs at most once");
        if !self.exit.try_start() {
            self.finish_after_drop(work, TaskOutcome::Aborted);
            return;
        }
        let cancellation = self.exit.cancellation();
        match catch_unwind(AssertUnwindSafe(|| work(cancellation))) {
            Ok(()) => self.exit.finish(TaskOutcome::Completed),
            Err(panic) => {
                if dispose_panic_payload(panic) {
                    self.exit.finish(TaskOutcome::Panicked);
                } else {
                    self.exit.quarantine();
                }
            }
        }
    }

    fn finish_after_drop(&mut self, work: ErasedTaskWork, outcome: TaskOutcome) {
        let dropped = catch_unwind(AssertUnwindSafe(|| drop(work)));
        if std::thread::panicking() {
            if let Err(panic) = dropped {
                std::mem::forget(panic);
            }
            self.exit.quarantine();
        } else if let Err(panic) = dropped {
            if dispose_panic_payload(panic) {
                self.exit.finish(TaskOutcome::Panicked);
            } else {
                self.exit.quarantine();
            }
        } else {
            self.exit.finish(outcome);
        }
    }
}

impl Drop for TaskRunnable {
    fn drop(&mut self) {
        let Some(work) = self.work.take() else {
            return;
        };
        self.finish_after_drop(work, TaskOutcome::Aborted);
    }
}

pub(crate) struct TaskDriverExit {
    control: Arc<TaskControl>,
    armed: bool,
}

impl TaskDriverExit {
    pub(crate) fn new(control: Arc<TaskControl>) -> Self {
        Self {
            control,
            armed: true,
        }
    }

    pub(crate) fn bind_wake(&mut self, dispatcher: DispatcherHandle, window: Option<AppWindowId>) {
        if !self.control.bind_exit_wake(dispatcher, window) {
            self.control.quarantine();
        }
    }

    pub(crate) fn try_start(&self) -> bool {
        self.control.try_start()
    }

    pub(crate) fn cancellation(&self) -> TaskCancellation {
        TaskCancellation {
            control: self.control.clone(),
        }
    }

    pub(crate) fn register_waker(&self, waker: &Waker) -> bool {
        self.control.register_waker(waker)
    }

    pub(crate) fn is_cancel_requested(&self) -> bool {
        self.control.is_cancel_requested()
    }

    pub(crate) fn finish(&mut self, requested: TaskOutcome) {
        let Some(outcome) = self.control.begin_exit(requested) else {
            if !self.control.is_quarantined() {
                self.control.quarantine();
            }
            self.armed = false;
            return;
        };
        self.control.acknowledge_exit(outcome);
        self.armed = false;
    }

    pub(crate) fn quarantine(&mut self) {
        self.control.quarantine();
        self.armed = false;
    }
}

impl Drop for TaskDriverExit {
    fn drop(&mut self) {
        if self.armed {
            self.quarantine();
        }
    }
}

pub(crate) struct TaskRecord {
    pub(crate) id: TaskId,
    /// Origin of the executable future, callback, and drop glue.
    pub(crate) origin: CodeOrigin,
    /// Optional Entity binding used for target admission and cancellation.
    pub(crate) target: Option<EntityWorkTarget>,
    pub(crate) carrier: CarrierId,
    pub(crate) label: &'static str,
    type_id: TypeId,
    control: Arc<TaskControl>,
    payload: Arc<dyn ErasedTaskPayload>,
    completion: Option<EntityTaskCompletionRoute>,
    extension_session_managed: bool,
}

impl TaskRecord {
    pub(crate) fn status(&self) -> TaskStatus {
        self.control.status()
    }

    pub(crate) fn cancel(&self) {
        self.control.abandon();
    }

    pub(crate) fn is_quarantined(&self) -> bool {
        self.control.is_quarantined()
    }

    pub(crate) fn terminal_after_close_deadline(&self) -> bool {
        self.control.terminal_after_close_deadline()
    }

    pub(crate) fn unexpected_extension_session_exit(&self) -> bool {
        self.extension_session_managed
            && match self.status() {
                TaskStatus::Aborted => true,
                TaskStatus::Cancelled => !self.control.is_abandoned(),
                _ => false,
            }
    }

    pub(crate) fn mark_completion_delivered(&self) {
        self.control.mark_completion_delivered();
    }
}

pub(crate) fn dispose_panic_payload(panic: Box<dyn Any + Send + 'static>) -> bool {
    match catch_unwind(AssertUnwindSafe(|| drop(panic))) {
        Ok(()) => true,
        Err(secondary) => {
            std::mem::forget(secondary);
            false
        }
    }
}

pub(crate) struct TaskRegistry {
    runtime: RuntimeId,
    tasks: SlotMap<TaskSlot, TaskRecord>,
    by_execution_owner: HashMap<OwnerId, HashSet<TaskSlot>>,
    by_target_owner: HashMap<OwnerId, HashSet<TaskSlot>>,
}

enum TaskCompletionRegistration {
    Manual,
    ExtensionSession,
    Entity {
        target: EntityWorkTarget,
        route: EntityTaskCompletionRoute,
        sender: TaskCompletionSender,
        permit: TaskCompletionPermit,
    },
}

/// Atomic registration bundle for one Entity-bound Task.
pub(crate) struct EntityTaskRegistration {
    pub(crate) carrier: CarrierId,
    pub(crate) label: &'static str,
    pub(crate) completion: EntityTaskCompletionRoute,
    pub(crate) completion_sender: TaskCompletionSender,
    pub(crate) completion_permit: TaskCompletionPermit,
}

impl TaskRegistry {
    pub(crate) fn new(runtime: RuntimeId) -> Self {
        Self {
            runtime,
            tasks: SlotMap::with_key(),
            by_execution_owner: HashMap::new(),
            by_target_owner: HashMap::new(),
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.tasks.len()
    }

    pub(crate) fn register<T: Send + 'static>(
        &mut self,
        origin: CodeOrigin,
        carrier: CarrierId,
        label: &'static str,
    ) -> (Task, TaskTicket<T>) {
        self.register_inner(origin, carrier, label, TaskCompletionRegistration::Manual)
    }

    pub(crate) fn register_extension_session<T: Send + 'static>(
        &mut self,
        origin: CodeOrigin,
        carrier: CarrierId,
        label: &'static str,
    ) -> (Task, TaskTicket<T>) {
        self.register_inner(
            origin,
            carrier,
            label,
            TaskCompletionRegistration::ExtensionSession,
        )
    }

    pub(crate) fn register_entity<T: 'static>(
        &mut self,
        registration: EntityTaskRegistration,
    ) -> (Task, TaskTicket<T>) {
        let EntityTaskRegistration {
            carrier,
            label,
            completion,
            completion_sender,
            completion_permit,
        } = registration;
        let origin = completion.execution_origin();
        let target = completion.target_binding();
        self.register_inner(
            origin,
            carrier,
            label,
            TaskCompletionRegistration::Entity {
                target,
                route: completion,
                sender: completion_sender,
                permit: completion_permit,
            },
        )
    }

    fn register_inner<T: 'static>(
        &mut self,
        origin: CodeOrigin,
        carrier: CarrierId,
        label: &'static str,
        completion: TaskCompletionRegistration,
    ) -> (Task, TaskTicket<T>) {
        let (completion, completion_signal, extension_session_managed) = match completion {
            TaskCompletionRegistration::Manual => (None, None, false),
            TaskCompletionRegistration::ExtensionSession => (None, None, true),
            TaskCompletionRegistration::Entity {
                target,
                route,
                sender,
                permit,
            } => (Some((target, route)), Some((sender, permit)), false),
        };
        let (completion, target) = match completion {
            Some((target, route)) => (Some(route), Some(target)),
            None => (None, None),
        };
        let control = Arc::new(TaskControl::new());
        let payload = Arc::new(TaskPayload::new());
        let erased_payload: Arc<dyn ErasedTaskPayload> = payload.clone();
        let slot = self.tasks.insert_with_key(|slot| TaskRecord {
            id: TaskId::new(self.runtime, slot),
            origin,
            target,
            carrier,
            label,
            type_id: TypeId::of::<T>(),
            control: control.clone(),
            payload: erased_payload,
            completion,
            extension_session_managed,
        });
        self.by_execution_owner
            .entry(origin.owner())
            .or_default()
            .insert(slot);
        if let Some(target) = target {
            self.by_target_owner
                .entry(target.origin().owner())
                .or_default()
                .insert(slot);
        }
        let id = TaskId::new(self.runtime, slot);
        if let Some((sender, permit)) = completion_signal {
            let installed =
                control.bind_completion(TaskCompletionSignal::new(sender, id, origin, permit));
            debug_assert!(installed, "a Task completion signal installs exactly once");
        }
        (
            Task {
                id,
                origin,
                control: control.clone(),
            },
            TaskTicket {
                id,
                origin,
                control,
                payload: Some(payload),
                _not_send: PhantomData,
            },
        )
    }

    pub(crate) fn validate<T: 'static>(&self, task: &Task) -> Result<CodeOrigin, TaskError> {
        if task.id.runtime != self.runtime {
            return Err(TaskError::WrongApplication);
        }
        let record = self
            .tasks
            .get(task.id.slot)
            .ok_or(TaskError::Stale { task: task.id })?;
        if record.id != task.id || record.origin != task.origin {
            return Err(TaskError::Stale { task: task.id });
        }
        if record.type_id != TypeId::of::<T>() {
            return Err(TaskError::TypeMismatch { task: task.id });
        }
        Ok(record.origin)
    }

    pub(crate) fn take_completed<T: Send + 'static>(
        &mut self,
        task: &Task,
    ) -> Result<(T, TaskRecord), TaskError> {
        self.validate::<T>(task)?;
        let record = self
            .tasks
            .get(task.id.slot)
            .expect("a validated Task record must remain live");
        if record.completion.is_some() {
            return Err(TaskError::ManagedCompletion { task: task.id });
        }
        if record.extension_session_managed {
            return Err(TaskError::ManagedCompletion { task: task.id });
        }
        if record.control.is_abandoned() {
            return Err(TaskError::Cancelled { task: task.id });
        }
        match record.status() {
            TaskStatus::Completed => {}
            TaskStatus::Cancelled | TaskStatus::Aborted => {
                return Err(TaskError::Cancelled { task: task.id });
            }
            TaskStatus::Panicked | TaskStatus::Quarantined => {
                return Err(TaskError::Panicked { task: task.id });
            }
            _ => return Err(TaskError::NotReady { task: task.id }),
        }
        let payload = record
            .payload
            .as_any()
            .downcast_ref::<TaskPayload<T>>()
            .ok_or(TaskError::TypeMismatch { task: task.id })?;
        let output = payload
            .take()
            .ok_or(TaskError::MissingOutput { task: task.id })?;
        if output.origin() != record.origin {
            return Err(TaskError::Stale { task: task.id });
        }
        let record = self
            .remove(task.id)
            .ok_or(TaskError::Stale { task: task.id })?;
        Ok((output.into_payload(), record))
    }

    pub(crate) fn take_entity_completion(
        &mut self,
        completion: TaskCompletionEnvelope,
    ) -> Result<
        (
            Box<dyn Any + 'static>,
            EntityTaskCompletionRoute,
            TaskRecord,
        ),
        TaskError,
    > {
        let task = completion.task();
        let record = self.validated_entity_completion_record(&completion)?;
        let (origin, output) = record
            .payload
            .take_boxed()
            .ok_or(TaskError::MissingOutput { task })?;
        if origin != record.origin {
            record.control.quarantine();
            return Err(TaskError::Stale { task });
        }
        let mut record = self.remove(task).ok_or(TaskError::Stale { task })?;
        let route = record
            .completion
            .take()
            .expect("a managed Entity Task retains one completion route");
        Ok((output, route, record))
    }

    pub(crate) fn inspect_entity_completion(
        &self,
        completion: &TaskCompletionEnvelope,
    ) -> Result<EntityWorkTarget, TaskError> {
        Ok(self
            .validated_entity_completion_record(completion)?
            .completion
            .as_ref()
            .expect("a validated Entity completion retains one route")
            .target_binding())
    }

    fn validated_entity_completion_record(
        &self,
        completion: &TaskCompletionEnvelope,
    ) -> Result<&TaskRecord, TaskError> {
        let task = completion.task();
        if task.runtime != self.runtime {
            return Err(TaskError::WrongApplication);
        }
        let record = self.get(task).ok_or(TaskError::Stale { task })?;
        if record.origin != completion.origin() {
            return Err(TaskError::Stale { task });
        }
        if record.completion.is_none() {
            return Err(TaskError::UnmanagedCompletion { task });
        }
        if record.control.is_abandoned() {
            return Err(TaskError::Cancelled { task });
        }
        match record.status() {
            TaskStatus::CompletionPending => Ok(record),
            TaskStatus::Cancelled | TaskStatus::Aborted => Err(TaskError::Cancelled { task }),
            TaskStatus::Panicked | TaskStatus::Quarantined => Err(TaskError::Panicked { task }),
            _ => Err(TaskError::NotReady { task }),
        }
    }

    pub(crate) fn discard_entity_completion(
        &mut self,
        completion: &TaskCompletionEnvelope,
    ) -> Result<TaskRecord, TaskError> {
        self.validated_entity_completion_record(completion)?;
        let task = completion.task();
        let record = self.remove(task).ok_or(TaskError::Stale { task })?;
        Ok(record)
    }

    pub(crate) fn begin_close_owners(&self, owners: &[OwnerId], deadline: QuiescenceDeadline) {
        for slot in self.slots_for_owners(owners) {
            if let Some(task) = self.tasks.get(slot) {
                if task.extension_session_managed {
                    task.control.begin_extension_session_close(deadline);
                } else {
                    task.control.begin_close(deadline);
                }
            }
        }
    }

    pub(crate) fn ids_for_owners(&self, owners: &[OwnerId]) -> Vec<TaskId> {
        self.slots_for_owners(owners)
            .into_iter()
            .filter_map(|slot| self.tasks.get(slot).map(|task| task.id))
            .collect()
    }

    pub(crate) fn terminal_reap_candidates(&self, closing: &HashSet<OwnerId>) -> Vec<TaskId> {
        self.tasks
            .values()
            .filter(|record| {
                record.control.is_acknowledged()
                    && ((record.extension_session_managed
                        && record.status() == TaskStatus::Completed)
                        || closing.contains(&record.origin.owner())
                        || record
                            .target
                            .is_some_and(|target| closing.contains(&target.origin().owner()))
                        || record.control.is_abandoned()
                        || !matches!(
                            record.status(),
                            TaskStatus::Completed | TaskStatus::CompletionPending
                        ))
            })
            .map(|record| record.id)
            .collect()
    }

    pub(crate) fn acknowledge_abandoned_submissions(&self) {
        for record in self.tasks.values() {
            record.control.acknowledge_abandoned_submission();
        }
    }

    pub(crate) fn quarantined_ids(&self) -> Vec<TaskId> {
        self.tasks
            .values()
            .filter(|record| record.is_quarantined())
            .map(|record| record.id)
            .collect()
    }

    pub(crate) fn get(&self, id: TaskId) -> Option<&TaskRecord> {
        (id.runtime == self.runtime)
            .then(|| self.tasks.get(id.slot))
            .flatten()
            .filter(|record| record.id == id)
    }

    pub(crate) fn remove(&mut self, id: TaskId) -> Option<TaskRecord> {
        if id.runtime != self.runtime {
            return None;
        }
        let record = self.tasks.remove(id.slot)?;
        let remove_execution_owner = self
            .by_execution_owner
            .get_mut(&record.origin.owner())
            .is_some_and(|slots| {
                slots.remove(&id.slot);
                slots.is_empty()
            });
        if remove_execution_owner {
            self.by_execution_owner.remove(&record.origin.owner());
        }
        if let Some(target) = record.target {
            let remove_target_owner = self
                .by_target_owner
                .get_mut(&target.origin().owner())
                .is_some_and(|slots| {
                    slots.remove(&id.slot);
                    slots.is_empty()
                });
            if remove_target_owner {
                self.by_target_owner.remove(&target.origin().owner());
            }
        }
        Some(record)
    }

    pub(crate) fn take_staged_extension_session_task(
        &mut self,
        id: TaskId,
        origin: CodeOrigin,
    ) -> Result<TaskRecord, TaskError> {
        let record = self.get(id).ok_or(TaskError::Stale { task: id })?;
        if record.origin != origin || !record.extension_session_managed {
            return Err(TaskError::Stale { task: id });
        }
        if !record.control.is_acknowledged() {
            return Err(TaskError::NotReady { task: id });
        }
        if !matches!(
            record.status(),
            TaskStatus::Cancelled | TaskStatus::Panicked | TaskStatus::Aborted
        ) {
            return Err(TaskError::NotReady { task: id });
        }
        self.remove(id).ok_or(TaskError::Stale { task: id })
    }

    pub(crate) fn remove_all(&mut self) -> Vec<TaskRecord> {
        self.by_execution_owner.clear();
        self.by_target_owner.clear();
        self.tasks.drain().map(|(_, record)| record).collect()
    }

    fn slots_for_owners(&self, owners: &[OwnerId]) -> HashSet<TaskSlot> {
        let mut slots = HashSet::new();
        for owner in owners {
            if let Some(owned) = self.by_execution_owner.get(owner) {
                slots.extend(owned.iter().copied());
            }
            if let Some(targeted) = self.by_target_owner.get(owner) {
                slots.extend(targeted.iter().copied());
            }
        }
        slots
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum TaskError {
    #[error(transparent)]
    Runtime(#[from] RuntimeEntryError),
    #[error(transparent)]
    Entity(#[from] crate::entity::EntityError),
    #[error(transparent)]
    Owner(#[from] OwnerError),
    #[error("task belongs to another application")]
    WrongApplication,
    #[error("task {task:?} is stale")]
    Stale { task: TaskId },
    #[error("task {task:?} has a different output type")]
    TypeMismatch { task: TaskId },
    #[error("task {task:?} has not acknowledged completion")]
    NotReady { task: TaskId },
    #[error("task {task:?} was cancelled")]
    Cancelled { task: TaskId },
    #[error("task {task:?} panicked and requires restart")]
    Panicked { task: TaskId },
    #[error("managed task driver {task:?} exited without runtime cancellation")]
    DriverFailed { task: TaskId },
    #[error("task {task:?} acknowledged completion without an output")]
    MissingOutput { task: TaskId },
    #[error("task {task:?} is owned by an automatic Entity completion route")]
    ManagedCompletion { task: TaskId },
    #[error("task completion {task:?} has no automatic Entity route")]
    UnmanagedCompletion { task: TaskId },
    #[error("owner-bound Task authoring requires installed Application execution ports")]
    ExecutionUnavailable,
    #[error("automatic Task completion capacity {limit} is exhausted")]
    CompletionCapacity { limit: usize },
    #[error("the managed executor rejected Task admission: {reason}")]
    ExecutionRejected {
        reason: crate::execution::FutureSpawnRejectReason,
    },
    #[error("Extension-owned tasks require a declared activation capability")]
    ExtensionCapabilityRequired,
}

#[cfg(test)]
mod tests {
    use fret_core::time::{Duration, Instant};

    use super::{TaskControl, TaskOutcome, TaskStatus};
    use crate::task_group::QuiescenceDeadline;

    #[test]
    fn terminal_acknowledgement_at_the_close_deadline_is_late() {
        let control = TaskControl::new();
        let deadline = Instant::now();
        control.begin_close(QuiescenceDeadline::starting_at(deadline, Duration::ZERO));
        control
            .timing
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .terminal_at = Some(deadline);

        assert!(control.terminal_after_close_deadline());
    }

    #[test]
    fn extension_session_close_preserves_a_completion_that_already_won_exit() {
        let control = TaskControl::new();
        assert!(control.try_start());
        assert_eq!(
            control.begin_exit(TaskOutcome::Completed),
            Some(TaskOutcome::Completed)
        );

        control.begin_extension_session_close(QuiescenceDeadline::starting_at(
            Instant::now(),
            Duration::from_secs(1),
        ));
        control.acknowledge_exit(TaskOutcome::Completed);

        assert_eq!(control.status(), TaskStatus::Completed);
        assert!(!control.is_abandoned());
        assert!(!control.is_cancel_requested());
    }

    #[test]
    fn extension_session_close_rejects_a_late_completion_acknowledgement() {
        let control = TaskControl::new();
        assert!(control.try_start());
        assert_eq!(
            control.begin_exit(TaskOutcome::Completed),
            Some(TaskOutcome::Completed)
        );

        control.begin_extension_session_close(QuiescenceDeadline::starting_at(
            Instant::now(),
            Duration::ZERO,
        ));
        control.acknowledge_exit(TaskOutcome::Completed);

        assert_eq!(control.status(), TaskStatus::Completed);
        assert!(!control.is_abandoned());
        assert!(!control.is_cancel_requested());
        assert!(control.terminal_after_close_deadline());
    }
}
