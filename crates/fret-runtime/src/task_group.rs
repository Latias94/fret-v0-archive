use std::collections::HashMap;
use std::sync::Arc;

use fret_core::time::{Duration, Instant};

use crate::owner::OwnerId;
use crate::subscription::{SubscriptionId, SubscriptionRecord, SubscriptionRegistry};
use crate::task::{TaskId, TaskRecord, TaskRegistry};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum AsyncWorkKind {
    Task,
    Subscription,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BlockedAsyncWork {
    Task(TaskId),
    Subscription(SubscriptionId),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuiescenceBlocker {
    owner: OwnerId,
    work: BlockedAsyncWork,
    label: Arc<str>,
}

impl QuiescenceBlocker {
    pub fn owner(&self) -> OwnerId {
        self.owner
    }

    pub fn kind(&self) -> AsyncWorkKind {
        match self.work {
            BlockedAsyncWork::Task(_) => AsyncWorkKind::Task,
            BlockedAsyncWork::Subscription(_) => AsyncWorkKind::Subscription,
        }
    }

    pub fn task(&self) -> Option<TaskId> {
        match self.work {
            BlockedAsyncWork::Task(task) => Some(task),
            BlockedAsyncWork::Subscription(_) => None,
        }
    }

    pub fn subscription(&self) -> Option<SubscriptionId> {
        match self.work {
            BlockedAsyncWork::Task(_) => None,
            BlockedAsyncWork::Subscription(subscription) => Some(subscription),
        }
    }

    pub fn label(&self) -> &str {
        &self.label
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuiescenceRestartReason {
    owner: OwnerId,
    blockers: Vec<QuiescenceBlocker>,
}

impl QuiescenceRestartReason {
    pub(crate) fn new(owner: OwnerId, blockers: Vec<QuiescenceBlocker>) -> Self {
        Self { owner, blockers }
    }

    pub fn owner(&self) -> OwnerId {
        self.owner
    }

    pub fn blockers(&self) -> &[QuiescenceBlocker] {
        &self.blockers
    }
}

pub(crate) struct QuiescenceProof {
    owner: OwnerId,
}

impl QuiescenceProof {
    pub(crate) fn owner(&self) -> OwnerId {
        self.owner
    }
}

pub(crate) enum QuiescencePoll {
    Ready(QuiescenceProof),
    Pending,
    TimedOut(QuiescenceRestartReason),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct QuiescenceDeadline {
    started_at: Instant,
    timeout: Duration,
}

impl QuiescenceDeadline {
    pub(crate) fn new(timeout: Duration) -> Self {
        Self::starting_at(Instant::now(), timeout)
    }

    pub(crate) const fn starting_at(started_at: Instant, timeout: Duration) -> Self {
        Self {
            started_at,
            timeout,
        }
    }

    pub(crate) fn reached_at(self, observed_at: Instant) -> bool {
        observed_at
            .checked_duration_since(self.started_at)
            .is_some_and(|elapsed| elapsed >= self.timeout)
    }

    pub(crate) fn next_instant(self) -> Option<Instant> {
        self.started_at.checked_add(self.timeout)
    }

    pub(crate) fn earliest(self, other: Self) -> Self {
        match (self.next_instant(), other.next_instant()) {
            (Some(current), Some(candidate)) if candidate < current => other,
            (None, Some(_)) => other,
            _ => self,
        }
    }
}

#[derive(Default)]
pub(crate) struct TaskGroups {
    deadlines: HashMap<OwnerId, QuiescenceDeadline>,
    timed_out: HashMap<OwnerId, Vec<QuiescenceBlocker>>,
}

impl TaskGroups {
    pub(crate) fn closing_owners(&self) -> std::collections::HashSet<OwnerId> {
        self.deadlines.keys().copied().collect()
    }

    pub(crate) fn next_deadline(&self) -> Option<Instant> {
        self.deadlines
            .values()
            .filter_map(|deadline| deadline.next_instant())
            .min()
    }

    #[cfg(test)]
    pub(crate) fn expire_owner_now(&mut self, owner: OwnerId) {
        let deadline = self
            .deadlines
            .get_mut(&owner)
            .expect("a forced quiescence deadline requires one closing owner");
        *deadline = QuiescenceDeadline::starting_at(Instant::now(), Duration::ZERO);
    }

    pub(crate) fn begin_close(
        &mut self,
        owners: &[OwnerId],
        timeout: Duration,
        tasks: &TaskRegistry,
        subscriptions: &SubscriptionRegistry,
    ) {
        let deadline = QuiescenceDeadline::new(timeout);
        for owner in owners {
            self.deadlines.entry(*owner).or_insert(deadline);
        }
        tasks.begin_close_owners(owners, deadline);
        subscriptions.begin_close_owners(owners, deadline);
    }

    pub(crate) fn poll(
        &mut self,
        root: OwnerId,
        owners: &[OwnerId],
        tasks: &TaskRegistry,
        subscriptions: &SubscriptionRegistry,
    ) -> QuiescencePoll {
        if let Some(reason) = self.sticky_timeout(root, owners) {
            return QuiescencePoll::TimedOut(reason);
        }
        let task_ids = tasks.ids_for_owners(owners);
        let subscription_ids = subscriptions.ids_for_owners(owners);
        if task_ids.is_empty() && subscription_ids.is_empty() {
            for owner in owners {
                self.deadlines.remove(owner);
            }
            return QuiescencePoll::Ready(QuiescenceProof { owner: root });
        }

        let now = Instant::now();
        let timed_out = owners.iter().any(|owner| {
            self.deadlines
                .get(owner)
                .is_some_and(|deadline| deadline.reached_at(now))
        });
        if !timed_out {
            return QuiescencePoll::Pending;
        }

        let mut blockers = Vec::new();
        for task in task_ids {
            if let Some(record) = tasks.get(task) {
                blockers.push(task_blocker(record));
            }
        }
        for subscription in subscription_ids {
            if let Some(record) = subscriptions.get(subscription) {
                blockers.push(subscription_blocker(record));
            }
        }
        let reason = QuiescenceRestartReason::new(root, blockers);
        self.remember_timeout(root, reason.blockers());
        QuiescencePoll::TimedOut(reason)
    }

    pub(crate) fn observe_late_task(&mut self, record: &TaskRecord) {
        let blocker = task_blocker(record);
        self.remember_timeout(record.origin.owner(), std::slice::from_ref(&blocker));
    }

    pub(crate) fn observe_late_subscription(&mut self, record: &SubscriptionRecord) {
        let blocker = subscription_blocker(record);
        self.remember_timeout(record.origin.owner(), std::slice::from_ref(&blocker));
    }

    fn remember_timeout(&mut self, root: OwnerId, blockers: &[QuiescenceBlocker]) {
        let mut owners = vec![root];
        for blocker in blockers {
            if !owners.contains(&blocker.owner) {
                owners.push(blocker.owner);
            }
        }
        for owner in owners {
            let remembered = self.timed_out.entry(owner).or_default();
            for blocker in blockers {
                if !remembered.contains(blocker) {
                    remembered.push(blocker.clone());
                }
            }
        }
    }

    fn sticky_timeout(&self, root: OwnerId, owners: &[OwnerId]) -> Option<QuiescenceRestartReason> {
        let mut observed = false;
        let mut blockers = Vec::new();
        for owner in owners {
            let Some(remembered) = self.timed_out.get(owner) else {
                continue;
            };
            observed = true;
            for blocker in remembered {
                if !blockers.contains(blocker) {
                    blockers.push(blocker.clone());
                }
            }
        }
        observed.then(|| QuiescenceRestartReason::new(root, blockers))
    }
}

fn task_blocker(record: &TaskRecord) -> QuiescenceBlocker {
    QuiescenceBlocker {
        owner: record.origin.owner(),
        work: BlockedAsyncWork::Task(record.id),
        label: Arc::from(record.label),
    }
}

fn subscription_blocker(record: &SubscriptionRecord) -> QuiescenceBlocker {
    QuiescenceBlocker {
        owner: record.origin.owner(),
        work: BlockedAsyncWork::Subscription(record.id),
        label: Arc::from(record.label),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use crate::execution::{DispatchPriority, Dispatcher, Runnable};
    use crate::{Application, ExecCapabilities};

    struct TestDispatcher;

    unsafe impl Dispatcher for TestDispatcher {
        fn dispatch_on_main_thread(&self, _task: Runnable) {}

        fn dispatch_background(&self, _task: Runnable, _priority: DispatchPriority) {}

        fn dispatch_after(&self, _delay: Duration, _task: Runnable) {}

        fn wake(&self, _window: Option<fret_core::AppWindowId>) {}

        fn exec_capabilities(&self) -> ExecCapabilities {
            ExecCapabilities::default()
        }
    }

    #[test]
    fn task_acknowledged_after_zero_deadline_cannot_produce_a_later_proof() {
        let mut app = Application::new();
        app.set_quiescence_timeout(Duration::ZERO);
        let entity = app.new_entity(()).unwrap();
        let origin = app.entity_origin(entity.id()).unwrap();
        let (_task, ticket) = app.register_task::<()>(origin, "late task").unwrap();

        app.begin_owner_close_internal(origin.owner()).unwrap();
        ticket.into_runnable(|_| (), Arc::new(TestDispatcher), None)();

        assert!(matches!(
            app.poll_owner_quiescence_internal(origin.owner()),
            Err(crate::owner::OwnerError::QuiescenceTimedOut { .. })
        ));
        assert!(matches!(
            app.poll_owner_quiescence_internal(origin.owner()),
            Err(crate::owner::OwnerError::QuiescenceTimedOut { .. })
        ));
    }

    #[test]
    fn subscription_acknowledged_after_zero_deadline_cannot_produce_a_later_proof() {
        let mut app = Application::new();
        app.set_quiescence_timeout(Duration::ZERO);
        let entity = app.new_entity(()).unwrap();
        let origin = app.entity_origin(entity.id()).unwrap();
        let (_subscription, ticket) = app
            .register_subscription(origin, "late subscription")
            .unwrap();
        let mut driver =
            ticket.into_local_driver(|| async { Ok(()) }, Arc::new(TestDispatcher), None);

        app.begin_owner_close_internal(origin.owner()).unwrap();
        let waker = std::task::Waker::noop();
        let mut context = std::task::Context::from_waker(waker);
        assert!(matches!(
            std::future::Future::poll(std::pin::Pin::new(&mut driver), &mut context),
            std::task::Poll::Ready(())
        ));

        assert!(matches!(
            app.poll_owner_quiescence_internal(origin.owner()),
            Err(crate::owner::OwnerError::QuiescenceTimedOut { .. })
        ));
        assert!(matches!(
            app.poll_owner_quiescence_internal(origin.owner()),
            Err(crate::owner::OwnerError::QuiescenceTimedOut { .. })
        ));
    }
}
