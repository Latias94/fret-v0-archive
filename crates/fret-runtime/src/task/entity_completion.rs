use std::any::Any;
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TryRecvError, TrySendError, sync_channel};
use std::sync::{Arc, Mutex};

use crate::application::Application;
use crate::entity::{EntityError, EntityId, EntityWorkTarget, UpdateCx};
use crate::owner::CodeOrigin;

use super::{TASK_COMPLETION_BATCH_LIMIT, TASK_COMPLETION_CAPACITY, TaskId};

struct TaskCompletionPermitPool {
    in_use: AtomicUsize,
}

impl TaskCompletionPermitPool {
    fn new() -> Self {
        Self {
            in_use: AtomicUsize::new(0),
        }
    }

    fn reserve(self: &Arc<Self>) -> Option<TaskCompletionPermit> {
        self.in_use
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |in_use| {
                (in_use < TASK_COMPLETION_CAPACITY).then_some(in_use + 1)
            })
            .ok()
            .map(|_| TaskCompletionPermit { pool: self.clone() })
    }
}

/// One admission slot that follows an automatic completion from Task registration through final
/// delivery, deferral, or stale-envelope destruction.
pub(crate) struct TaskCompletionPermit {
    pool: Arc<TaskCompletionPermitPool>,
}

impl Drop for TaskCompletionPermit {
    fn drop(&mut self) {
        let previous = self.pool.in_use.fetch_sub(1, Ordering::AcqRel);
        debug_assert!(previous > 0, "completion permit accounting underflow");
    }
}

/// One code-free notification that a typed result is ready in its Task record.
pub(crate) struct TaskCompletionEnvelope {
    task: TaskId,
    origin: CodeOrigin,
    _permit: TaskCompletionPermit,
}

impl TaskCompletionEnvelope {
    pub(crate) const fn new(
        task: TaskId,
        origin: CodeOrigin,
        permit: TaskCompletionPermit,
    ) -> Self {
        Self {
            task,
            origin,
            _permit: permit,
        }
    }

    pub(crate) const fn task(&self) -> TaskId {
        self.task
    }

    pub(crate) const fn origin(&self) -> CodeOrigin {
        self.origin
    }

    fn into_permit(self) -> TaskCompletionPermit {
        self._permit
    }
}

/// Process-lifetime sender retained by a Task control block.
#[derive(Clone)]
pub(crate) struct TaskCompletionSender {
    sender: SyncSender<TaskCompletionEnvelope>,
    accounting_failed: Arc<AtomicBool>,
}

impl TaskCompletionSender {
    pub(crate) fn notify(
        &self,
        completion: TaskCompletionEnvelope,
    ) -> Result<(), TaskCompletionEnvelope> {
        match self.sender.try_send(completion) {
            Ok(()) => Ok(()),
            Err(TrySendError::Full(completion) | TrySendError::Disconnected(completion)) => {
                // Every automatic Task reserves a permit before registration, so Full or
                // disconnection while the runtime is live is an accounting invariant failure.
                // Retain the permit in the Task signal and let the main thread fail closed.
                self.accounting_failed.store(true, Ordering::Release);
                Err(completion)
            }
        }
    }
}

/// Main-thread completion control queue. Typed outputs remain in their owner-counted Task records.
///
/// Automatic Tasks reserve one mailbox permit before any carrier or driver becomes reachable. The
/// permit follows the notification through the channel, batch, and deferred queue, which makes a
/// successful terminal notification infallible under ordinary pressure and keeps every fixed point
/// strictly proportional to the dispatch batch bound.
pub(crate) struct TaskCompletionQueue {
    channel: RefCell<Option<TaskCompletionChannel>>,
    pending: RefCell<PendingTaskCompletions>,
    permits: Arc<TaskCompletionPermitPool>,
    accounting_failed: Arc<AtomicBool>,
}

struct TaskCompletionChannel {
    sender: TaskCompletionSender,
    receiver: Receiver<TaskCompletionEnvelope>,
}

#[derive(Default)]
struct PendingTaskCompletions {
    unexamined: VecDeque<TaskCompletionEnvelope>,
    deferred: HashMap<EntityId, DeferredTaskCompletions>,
    retry_targets: VecDeque<EntityId>,
}

#[derive(Default)]
struct DeferredTaskCompletions {
    queue: VecDeque<TaskCompletionEnvelope>,
    retry_armed: bool,
}

impl PendingTaskCompletions {
    fn push_unexamined(&mut self, completion: TaskCompletionEnvelope) {
        self.unexamined.push_back(completion);
    }

    fn defer(&mut self, target: EntityId, completion: TaskCompletionEnvelope) {
        let deferred = self.deferred.entry(target).or_default();
        if deferred.retry_armed {
            deferred.retry_armed = false;
            self.retry_targets
                .retain(|queued_target| *queued_target != target);
        }
        deferred.queue.push_back(completion);
    }

    fn arm_retry(&mut self, target: EntityId) -> bool {
        let Some(deferred) = self.deferred.get_mut(&target) else {
            return false;
        };
        if deferred.retry_armed {
            return false;
        }
        deferred.retry_armed = true;
        self.retry_targets.push_back(target);
        true
    }

    fn pop_ready(&mut self) -> Option<TaskCompletionEnvelope> {
        self.unexamined
            .pop_front()
            .or_else(|| self.pop_retryable_deferred())
    }

    fn pop_retryable_deferred(&mut self) -> Option<TaskCompletionEnvelope> {
        while let Some(target) = self.retry_targets.pop_front() {
            let Some(deferred) = self.deferred.get_mut(&target) else {
                continue;
            };
            if !deferred.retry_armed {
                continue;
            }
            let completion = deferred
                .queue
                .pop_front()
                .expect("a deferred completion target retains a non-empty queue");
            if deferred.queue.is_empty() {
                self.deferred.remove(&target);
            } else {
                self.retry_targets.push_back(target);
            }
            return Some(completion);
        }
        None
    }

    fn has_unexamined(&self) -> bool {
        !self.unexamined.is_empty()
    }

    fn has_retryable_deferred(&self) -> bool {
        !self.retry_targets.is_empty()
    }

    fn has_work(&self) -> bool {
        self.has_unexamined() || self.has_retryable_deferred()
    }
}

pub(crate) struct TaskCompletionBatch {
    pub(crate) ready: Vec<TaskCompletionEnvelope>,
}

impl TaskCompletionQueue {
    pub(crate) fn new() -> Self {
        let permits = Arc::new(TaskCompletionPermitPool::new());
        let accounting_failed = Arc::new(AtomicBool::new(false));
        Self {
            channel: RefCell::new(None),
            pending: RefCell::new(PendingTaskCompletions::default()),
            permits,
            accounting_failed,
        }
    }

    pub(crate) fn reserve(&self) -> Option<TaskCompletionPermit> {
        let permit = self.permits.reserve()?;
        self.ensure_channel();
        Some(permit)
    }

    pub(crate) fn sender(&self) -> TaskCompletionSender {
        self.channel
            .borrow()
            .as_ref()
            .expect("a completion sender is requested only after permit reservation")
            .sender
            .clone()
    }

    pub(crate) fn defer(&self, target: EntityId, completion: TaskCompletionEnvelope) {
        self.pending.borrow_mut().defer(target, completion);
    }

    pub(crate) fn arm_deferred_retry(&self, target: EntityId) -> bool {
        self.pending.borrow_mut().arm_retry(target)
    }

    fn ensure_channel(&self) {
        let mut channel = self.channel.borrow_mut();
        if channel.is_some() {
            return;
        }
        let (sender, receiver) = sync_channel(TASK_COMPLETION_CAPACITY);
        *channel = Some(TaskCompletionChannel {
            sender: TaskCompletionSender {
                sender,
                accounting_failed: self.accounting_failed.clone(),
            },
            receiver,
        });
    }

    /// Take one bounded snapshot so callbacks that start immediately-ready Tasks cannot starve a
    /// runtime fixed point.
    pub(crate) fn take_ready(&self, limit: usize) -> TaskCompletionBatch {
        let mut ready = Vec::new();
        let limit = limit.min(TASK_COMPLETION_BATCH_LIMIT);
        let deferred_quota = limit.div_ceil(2);
        {
            let mut pending = self.pending.borrow_mut();
            while ready.len() < deferred_quota {
                let Some(completion) = pending.pop_ready() else {
                    break;
                };
                ready.push(completion);
            }
        }
        if let Some(channel) = self.channel.borrow().as_ref() {
            while ready.len() < limit {
                match channel.receiver.try_recv() {
                    Ok(completion) => ready.push(completion),
                    Err(TryRecvError::Empty | TryRecvError::Disconnected) => break,
                }
            }
        }
        {
            let mut pending = self.pending.borrow_mut();
            while ready.len() < limit {
                let Some(completion) = pending.pop_ready() else {
                    break;
                };
                ready.push(completion);
            }
        }
        if ready.len() == limit
            && let Some(channel) = self.channel.borrow().as_ref()
            && let Ok(completion) = channel.receiver.try_recv()
        {
            self.pending.borrow_mut().push_unexamined(completion);
        }
        TaskCompletionBatch { ready }
    }

    pub(crate) fn take_accounting_failure(&self) -> bool {
        self.accounting_failed.swap(false, Ordering::AcqRel)
    }

    pub(crate) fn has_incoming_work(&self) -> bool {
        self.accounting_failed.load(Ordering::Acquire) || self.has_incoming()
    }

    pub(crate) fn has_runnable_work(&self) -> bool {
        self.pending.borrow().has_work()
    }

    fn has_incoming(&self) -> bool {
        let channel = self.channel.borrow();
        let Some(channel) = channel.as_ref() else {
            return false;
        };
        match channel.receiver.try_recv() {
            Ok(completion) => {
                self.pending.borrow_mut().push_unexamined(completion);
                true
            }
            Err(TryRecvError::Empty | TryRecvError::Disconnected) => false,
        }
    }
}

type CompletionDispatch = Box<
    dyn FnOnce(
            &mut Application,
            EntityWorkTarget,
            CodeOrigin,
            Box<dyn Any + 'static>,
        ) -> Result<(), EntityError>
        + 'static,
>;

/// Main-thread-only route from one Task result back into its owning Entity.
pub(crate) struct EntityTaskCompletionRoute {
    target: EntityWorkTarget,
    execution_origin: CodeOrigin,
    dispatch: CompletionDispatch,
}

impl EntityTaskCompletionRoute {
    pub(crate) fn new<V, O, C>(
        target: EntityWorkTarget,
        execution_origin: CodeOrigin,
        complete: C,
    ) -> Self
    where
        V: 'static,
        O: 'static,
        C: for<'a> FnOnce(&mut V, O, &mut UpdateCx<'a, V>) + 'static,
    {
        Self {
            target,
            execution_origin,
            dispatch: Box::new(move |app, target, execution_origin, output| {
                let output = match output.downcast::<O>() {
                    Ok(output) => *output,
                    Err(_) => {
                        panic!("an Entity Task completion changed its registered output type")
                    }
                };
                let scope = app.app_scope();
                app.update_entity_by_id_from_origin_with_recovery(
                    target.entity(),
                    execution_origin,
                    scope,
                    None,
                    "Entity Task completion",
                    move |entity, cx| complete(entity, output, cx),
                )
            }),
        }
    }

    pub(crate) const fn target_binding(&self) -> EntityWorkTarget {
        self.target
    }

    pub(crate) const fn execution_origin(&self) -> CodeOrigin {
        self.execution_origin
    }

    pub(crate) fn dispatch(
        self,
        app: &mut Application,
        output: Box<dyn Any + 'static>,
    ) -> Result<(), EntityError> {
        (self.dispatch)(app, self.target, self.execution_origin, output)
    }
}

/// One terminal completion notification installed before a Task driver becomes reachable.
pub(crate) struct TaskCompletionSignal {
    sender: TaskCompletionSender,
    task: TaskId,
    origin: CodeOrigin,
    permit: Mutex<Option<TaskCompletionPermit>>,
}

impl TaskCompletionSignal {
    pub(crate) const fn new(
        sender: TaskCompletionSender,
        task: TaskId,
        origin: CodeOrigin,
        permit: TaskCompletionPermit,
    ) -> Self {
        Self {
            sender,
            task,
            origin,
            permit: Mutex::new(Some(permit)),
        }
    }

    pub(crate) fn notify(&self) {
        let permit = self
            .permit
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take()
            .expect("an automatic Task completion notifies at most once");
        let completion = TaskCompletionEnvelope::new(self.task, self.origin, permit);
        if let Err(completion) = self.sender.notify(completion) {
            *self
                .permit
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(completion.into_permit());
        }
    }

    pub(crate) fn discard(&self) {
        drop(
            self.permit
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .take(),
        );
    }
}

#[cfg(test)]
mod tests {
    use slotmap::SlotMap;

    use crate::code_epoch::CodeEpoch;
    use crate::owner::{OwnerArena, RuntimeId};

    use super::super::{TaskControl, TaskOutcome, TaskSlot, TaskStatus};
    use super::*;

    fn completion_parts() -> (TaskId, CodeOrigin) {
        let runtime = RuntimeId::allocate();
        let epoch = CodeEpoch::initial();
        let owner = OwnerArena::new(runtime, epoch).root();
        let mut slots = SlotMap::<TaskSlot, ()>::with_key();
        let slot = slots.insert(());
        (TaskId::new(runtime, slot), CodeOrigin::new(owner, epoch))
    }

    #[test]
    fn completion_capacity_is_reserved_before_a_task_can_publish() {
        let queue = TaskCompletionQueue::new();
        assert!(queue.channel.borrow().is_none());
        let mut permits = (0..TASK_COMPLETION_CAPACITY)
            .map(|_| queue.reserve().expect("capacity should remain"))
            .collect::<Vec<_>>();

        assert!(queue.channel.borrow().is_some());
        assert!(queue.reserve().is_none());
        permits.pop();
        assert!(queue.reserve().is_some());
    }

    #[test]
    fn non_completed_terminal_tasks_release_capacity_while_the_control_stays_live() {
        for outcome in [
            TaskOutcome::Cancelled,
            TaskOutcome::Panicked,
            TaskOutcome::Aborted,
        ] {
            let queue = TaskCompletionQueue::new();
            let signal_permit = queue.reserve().unwrap();
            let _remaining_permits = (1..TASK_COMPLETION_CAPACITY)
                .map(|_| queue.reserve().expect("remaining capacity should reserve"))
                .collect::<Vec<_>>();
            assert!(queue.reserve().is_none());

            let (task, origin) = completion_parts();
            let control = TaskControl::new();
            assert!(control.bind_completion(TaskCompletionSignal::new(
                queue.sender(),
                task,
                origin,
                signal_permit,
            )));
            assert!(control.try_start());
            let terminal = control.begin_exit(outcome).unwrap();
            control.acknowledge_exit(terminal);

            assert!(
                queue.reserve().is_some(),
                "{outcome:?} must release its unused completion permit"
            );
        }

        let queue = TaskCompletionQueue::new();
        let signal_permit = queue.reserve().unwrap();
        let _remaining_permits = (1..TASK_COMPLETION_CAPACITY)
            .map(|_| queue.reserve().expect("remaining capacity should reserve"))
            .collect::<Vec<_>>();
        let (task, origin) = completion_parts();
        let control = TaskControl::new();
        assert!(control.bind_completion(TaskCompletionSignal::new(
            queue.sender(),
            task,
            origin,
            signal_permit,
        )));

        control.quarantine();

        assert!(
            queue.reserve().is_some(),
            "quarantine must release its unused completion permit"
        );
    }

    #[test]
    fn every_reserved_completion_fits_without_overflow_or_registry_scan() {
        let queue = TaskCompletionQueue::new();
        let permits = (0..TASK_COMPLETION_CAPACITY)
            .map(|_| queue.reserve().expect("each notification reserves first"))
            .collect::<Vec<_>>();
        let sender = queue.sender();
        let (task, origin) = completion_parts();

        for permit in permits {
            let completion = TaskCompletionEnvelope::new(task, origin, permit);
            assert!(
                sender.notify(completion).is_ok(),
                "a reserved notification cannot overflow"
            );
        }
        assert!(queue.reserve().is_none());

        let mut drained = 0;
        loop {
            let batch = queue.take_ready(usize::MAX);
            assert!(batch.ready.len() <= TASK_COMPLETION_BATCH_LIMIT);
            drained += batch.ready.len();
            drop(batch.ready);
            if !queue.has_runnable_work() && !queue.has_incoming_work() {
                break;
            }
        }

        assert_eq!(drained, TASK_COMPLETION_CAPACITY);
        assert!(!queue.has_incoming_work());
        assert!(queue.reserve().is_some());
    }

    #[test]
    fn final_probe_distinguishes_new_arrival_from_deferred_only_work() {
        let queue = TaskCompletionQueue::new();
        let permits = (0..=TASK_COMPLETION_BATCH_LIMIT)
            .map(|_| queue.reserve().expect("each notification reserves first"))
            .collect::<Vec<_>>();
        let sender = queue.sender();
        let (task, origin) = completion_parts();

        for permit in permits {
            sender
                .notify(TaskCompletionEnvelope::new(task, origin, permit))
                .unwrap_or_else(|_| panic!("a reserved completion must fit"));
        }

        let batch = queue.take_ready(usize::MAX);

        assert_eq!(batch.ready.len(), TASK_COMPLETION_BATCH_LIMIT);
        assert!(queue.has_runnable_work());
    }

    #[test]
    fn a_full_deferred_batch_cannot_starve_a_new_completion() {
        let queue = TaskCompletionQueue::new();
        let (deferred_task, deferred_origin) = completion_parts();
        let (incoming_task, incoming_origin) = completion_parts();
        let mut app = Application::new();
        let deferred_target = app.new_entity(()).unwrap().id();

        for _ in 0..TASK_COMPLETION_BATCH_LIMIT {
            queue.defer(
                deferred_target,
                TaskCompletionEnvelope::new(
                    deferred_task,
                    deferred_origin,
                    queue.reserve().expect("deferred completion reserves first"),
                ),
            );
        }
        assert!(queue.arm_deferred_retry(deferred_target));
        assert!(!queue.arm_deferred_retry(deferred_target));
        let sender = queue.sender();
        sender
            .notify(TaskCompletionEnvelope::new(
                incoming_task,
                incoming_origin,
                queue.reserve().expect("incoming completion reserves first"),
            ))
            .unwrap_or_else(|_| panic!("a reserved completion must fit"));

        let batch = queue.take_ready(usize::MAX);

        assert_eq!(batch.ready.len(), TASK_COMPLETION_BATCH_LIMIT);
        assert!(
            batch
                .ready
                .iter()
                .any(|completion| completion.task() == incoming_task)
        );
        assert!(queue.has_runnable_work());
        assert!(!queue.has_incoming_work());
    }

    #[test]
    fn deferred_retry_is_armed_only_by_its_target_entity() {
        let queue = TaskCompletionQueue::new();
        let mut app = Application::new();
        let target = app.new_entity(()).unwrap().id();
        let unrelated = app.new_entity(()).unwrap().id();
        let (task, origin) = completion_parts();
        queue.defer(
            target,
            TaskCompletionEnvelope::new(
                task,
                origin,
                queue.reserve().expect("deferred completion reserves first"),
            ),
        );

        assert!(!queue.arm_deferred_retry(unrelated));
        assert!(queue.arm_deferred_retry(target));
        assert!(!queue.arm_deferred_retry(target));
        assert_eq!(queue.take_ready(usize::MAX).ready.len(), 1);
        assert!(!queue.has_runnable_work());
    }

    #[test]
    fn completed_task_stays_pending_after_the_runtime_receiver_disconnects() {
        let queue = TaskCompletionQueue::new();
        let permit = queue.reserve().unwrap();
        let sender = queue.sender();
        let (task, origin) = completion_parts();
        drop(queue);

        let control = TaskControl::new();
        assert!(control.bind_completion(TaskCompletionSignal::new(sender, task, origin, permit,)));
        assert!(control.try_start());
        let outcome = control.begin_exit(TaskOutcome::Completed).unwrap();
        control.acknowledge_exit(outcome);

        assert_eq!(control.status(), TaskStatus::CompletionPending);
        assert!(!control.is_finished());
    }
}
