use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TryRecvError, TrySendError, sync_channel};
use std::sync::{Arc, Mutex, Weak};

use crate::entity::EntityId;
use crate::owner::CodeOrigin;

use super::{
    ENTITY_SOURCE_CAPACITY, ENTITY_SOURCE_EVENT_BATCH_LIMIT, ENTITY_SOURCE_EVENT_BYTE_CAPACITY,
    ENTITY_SOURCE_EVENT_CAPACITY, ENTITY_SOURCE_MAX_PAYLOAD_BYTES,
    ENTITY_SOURCE_PER_SOURCE_CAPACITY, SourceSubmitError, SourceSubmitErrorKind,
};
use crate::subscription::SubscriptionId;

struct SourceRegistrationPool {
    in_use: AtomicUsize,
}

impl SourceRegistrationPool {
    fn reserve(self: &Arc<Self>) -> Option<SourceRegistrationPermit> {
        self.in_use
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |in_use| {
                (in_use < ENTITY_SOURCE_CAPACITY).then_some(in_use + 1)
            })
            .ok()
            .map(|_| SourceRegistrationPermit {
                lease: Arc::new(SourceRegistrationLease { pool: self.clone() }),
            })
    }
}

pub(crate) struct SourceRegistrationPermit {
    lease: Arc<SourceRegistrationLease>,
}

struct SourceRegistrationLease {
    pool: Arc<SourceRegistrationPool>,
}

impl Drop for SourceRegistrationLease {
    fn drop(&mut self) {
        let previous = self.pool.in_use.fetch_sub(1, Ordering::AcqRel);
        debug_assert!(previous > 0, "source registration permit underflow");
    }
}

struct SourceEventBudget {
    state: Mutex<SourceEventBudgetState>,
}

#[derive(Default)]
struct SourceEventBudgetState {
    messages: usize,
    bytes: usize,
}

impl SourceEventBudget {
    fn reserve(self: &Arc<Self>, bytes: usize) -> Result<SourceEventPermit, SourceSubmitErrorKind> {
        if bytes > ENTITY_SOURCE_MAX_PAYLOAD_BYTES {
            return Err(SourceSubmitErrorKind::PayloadTooLarge {
                size: bytes,
                max_size: ENTITY_SOURCE_MAX_PAYLOAD_BYTES,
            });
        }
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if state.messages >= ENTITY_SOURCE_EVENT_CAPACITY {
            return Err(SourceSubmitErrorKind::Full {
                capacity: ENTITY_SOURCE_EVENT_CAPACITY,
            });
        }
        let Some(total_bytes) = state.bytes.checked_add(bytes) else {
            return Err(SourceSubmitErrorKind::ByteCapacityExceeded {
                capacity: ENTITY_SOURCE_EVENT_BYTE_CAPACITY,
            });
        };
        if total_bytes > ENTITY_SOURCE_EVENT_BYTE_CAPACITY {
            return Err(SourceSubmitErrorKind::ByteCapacityExceeded {
                capacity: ENTITY_SOURCE_EVENT_BYTE_CAPACITY,
            });
        }
        state.messages += 1;
        state.bytes = total_bytes;
        Ok(SourceEventPermit {
            budget: self.clone(),
            bytes,
        })
    }
}

struct SourceEventPermit {
    budget: Arc<SourceEventBudget>,
    bytes: usize,
}

impl Drop for SourceEventPermit {
    fn drop(&mut self) {
        let mut state = self
            .budget
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.messages = state
            .messages
            .checked_sub(1)
            .expect("source event message budget underflow");
        state.bytes = state
            .bytes
            .checked_sub(self.bytes)
            .expect("source event byte budget underflow");
    }
}

pub(crate) struct SourceEventPayload {
    payload: Arc<[u8]>,
    _permit: SourceEventPermit,
}

impl SourceEventPayload {
    pub(crate) fn into_payload(self) -> Arc<[u8]> {
        self.payload
    }
}

#[derive(Clone)]
struct SourceReadySender {
    sender: SyncSender<EntitySourceReady>,
    accounting_failed: Arc<Mutex<Option<(SubscriptionId, CodeOrigin)>>>,
}

impl SourceReadySender {
    fn notify(
        &self,
        subscription: SubscriptionId,
        origin: CodeOrigin,
        inbox: &Arc<EntitySourceInbox>,
        registration: Arc<SourceRegistrationLease>,
    ) {
        let ready = EntitySourceReady {
            subscription,
            origin,
            inbox: Arc::downgrade(inbox),
            _registration: registration,
        };
        if let Err(TrySendError::Full(_) | TrySendError::Disconnected(_)) =
            self.sender.try_send(ready)
        {
            self.mark_accounting_failed(subscription, origin);
        }
    }

    fn mark_accounting_failed(&self, subscription: SubscriptionId, origin: CodeOrigin) {
        *self
            .accounting_failed
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some((subscription, origin));
    }
}

pub(crate) struct EntitySourceInbox {
    subscription: SubscriptionId,
    origin: CodeOrigin,
    state: Mutex<EntitySourceInboxState>,
    budget: Arc<SourceEventBudget>,
    ready: SourceReadySender,
    registration: Arc<SourceRegistrationLease>,
}

struct EntitySourceInboxState {
    open: bool,
    ready_queued: bool,
    deferred: bool,
    queue: VecDeque<SourceEventPayload>,
}

impl EntitySourceInbox {
    fn new(
        subscription: SubscriptionId,
        origin: CodeOrigin,
        registration: SourceRegistrationPermit,
        budget: Arc<SourceEventBudget>,
        ready: SourceReadySender,
    ) -> Self {
        Self {
            subscription,
            origin,
            state: Mutex::new(EntitySourceInboxState {
                open: true,
                ready_queued: false,
                deferred: false,
                queue: VecDeque::new(),
            }),
            budget,
            ready,
            registration: registration.lease,
        }
    }

    pub(super) fn submit(self: &Arc<Self>, payload: Arc<[u8]>) -> Result<bool, SourceSubmitError> {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if !state.open {
            return Err(SourceSubmitError::new(
                SourceSubmitErrorKind::Closed,
                payload,
            ));
        }
        if state.queue.len() >= ENTITY_SOURCE_PER_SOURCE_CAPACITY {
            return Err(SourceSubmitError::new(
                SourceSubmitErrorKind::Full {
                    capacity: ENTITY_SOURCE_PER_SOURCE_CAPACITY,
                },
                payload,
            ));
        }
        let permit = match self.budget.reserve(payload.len()) {
            Ok(permit) => permit,
            Err(kind) => return Err(SourceSubmitError::new(kind, payload)),
        };
        state.queue.push_back(SourceEventPayload {
            payload,
            _permit: permit,
        });
        let should_wake = !state.ready_queued && !state.deferred;
        if should_wake {
            state.ready_queued = true;
            self.notify_ready();
        }
        Ok(should_wake)
    }

    pub(crate) fn take_one(self: &Arc<Self>) -> Option<SourceEventPayload> {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.ready_queued = false;
        if !state.open || state.deferred {
            return None;
        }
        let payload = state.queue.pop_front();
        if !state.queue.is_empty() {
            state.ready_queued = true;
            self.notify_ready();
        }
        payload
    }

    fn mark_deferred(&self) -> bool {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.ready_queued = false;
        if !state.open || state.queue.is_empty() || state.deferred {
            return false;
        }
        state.deferred = true;
        true
    }

    fn arm_deferred(self: &Arc<Self>) -> bool {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if !state.deferred {
            return false;
        }
        state.deferred = false;
        if !state.open || state.queue.is_empty() || state.ready_queued {
            return false;
        }
        state.ready_queued = true;
        self.notify_ready();
        true
    }

    fn notify_ready(self: &Arc<Self>) {
        self.ready.notify(
            self.subscription,
            self.origin,
            self,
            self.registration.clone(),
        );
    }

    pub(crate) fn close(&self) {
        let queued = {
            let mut state = self
                .state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            state.open = false;
            state.deferred = false;
            std::mem::take(&mut state.queue)
        };
        drop(queued);
    }

    pub(super) fn mark_accounting_failed(&self) {
        self.ready
            .mark_accounting_failed(self.subscription, self.origin);
    }
}

pub(crate) struct EntitySourceReady {
    subscription: SubscriptionId,
    origin: CodeOrigin,
    inbox: Weak<EntitySourceInbox>,
    _registration: Arc<SourceRegistrationLease>,
}

impl EntitySourceReady {
    pub(crate) const fn subscription(&self) -> SubscriptionId {
        self.subscription
    }

    pub(crate) fn matches(&self, origin: CodeOrigin, inbox: &Arc<EntitySourceInbox>) -> bool {
        self.origin == origin
            && self
                .inbox
                .upgrade()
                .is_some_and(|ready_inbox| Arc::ptr_eq(&ready_inbox, inbox))
    }
}

pub(crate) struct EntitySourceEventQueue {
    sender: SourceReadySender,
    receiver: Receiver<EntitySourceReady>,
    pending: RefCell<VecDeque<EntitySourceReady>>,
    deferred: RefCell<HashMap<EntityId, Vec<Weak<EntitySourceInbox>>>>,
    registrations: Arc<SourceRegistrationPool>,
    budget: Arc<SourceEventBudget>,
    accounting_failed: Arc<Mutex<Option<(SubscriptionId, CodeOrigin)>>>,
}

impl EntitySourceEventQueue {
    pub(crate) fn new() -> Self {
        let (sender, receiver) = sync_channel(ENTITY_SOURCE_CAPACITY);
        let accounting_failed = Arc::new(Mutex::new(None));
        Self {
            sender: SourceReadySender {
                sender,
                accounting_failed: accounting_failed.clone(),
            },
            receiver,
            pending: RefCell::new(VecDeque::new()),
            deferred: RefCell::new(HashMap::new()),
            registrations: Arc::new(SourceRegistrationPool {
                in_use: AtomicUsize::new(0),
            }),
            budget: Arc::new(SourceEventBudget {
                state: Mutex::new(SourceEventBudgetState::default()),
            }),
            accounting_failed,
        }
    }

    pub(crate) fn reserve_source(&self) -> Option<SourceRegistrationPermit> {
        self.registrations.reserve()
    }

    pub(crate) fn create_inbox(
        &self,
        subscription: SubscriptionId,
        origin: CodeOrigin,
        registration: SourceRegistrationPermit,
    ) -> Arc<EntitySourceInbox> {
        Arc::new(EntitySourceInbox::new(
            subscription,
            origin,
            registration,
            self.budget.clone(),
            self.sender.clone(),
        ))
    }

    pub(crate) fn take_ready(&self, limit: usize) -> Vec<EntitySourceReady> {
        let mut ready = Vec::new();
        let limit = limit.min(ENTITY_SOURCE_EVENT_BATCH_LIMIT);
        {
            let mut pending = self.pending.borrow_mut();
            while ready.len() < limit {
                let Some(envelope) = pending.pop_front() else {
                    break;
                };
                ready.push(envelope);
            }
        }
        while ready.len() < limit {
            match self.receiver.try_recv() {
                Ok(envelope) => ready.push(envelope),
                Err(TryRecvError::Empty | TryRecvError::Disconnected) => break,
            }
        }
        if ready.len() == limit
            && let Ok(envelope) = self.receiver.try_recv()
        {
            self.pending.borrow_mut().push_back(envelope);
        }
        ready
    }

    pub(crate) fn defer(&self, target: EntityId, inbox: &Arc<EntitySourceInbox>) {
        if inbox.mark_deferred() {
            self.deferred
                .borrow_mut()
                .entry(target)
                .or_default()
                .push(Arc::downgrade(inbox));
        }
    }

    pub(crate) fn arm_deferred_retry(&self, target: EntityId) -> bool {
        let deferred = self
            .deferred
            .borrow_mut()
            .remove(&target)
            .unwrap_or_default();
        let mut armed = false;
        for inbox in deferred.into_iter().filter_map(|inbox| inbox.upgrade()) {
            armed |= inbox.arm_deferred();
        }
        armed
    }

    pub(crate) fn take_accounting_failure(&self) -> Option<(SubscriptionId, CodeOrigin)> {
        self.accounting_failed
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take()
    }

    pub(crate) fn has_runnable_work(&self) -> bool {
        if !self.pending.borrow().is_empty() {
            return true;
        }
        match self.receiver.try_recv() {
            Ok(envelope) => {
                self.pending.borrow_mut().push_back(envelope);
                true
            }
            Err(TryRecvError::Empty | TryRecvError::Disconnected) => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use slotmap::SlotMap;

    use crate::code_epoch::CodeEpoch;
    use crate::owner::{OwnerArena, RuntimeId};

    use super::super::super::SubscriptionSlot;
    use super::*;

    struct SourceIdentities {
        runtime: RuntimeId,
        origin: CodeOrigin,
        slots: SlotMap<SubscriptionSlot, ()>,
    }

    impl SourceIdentities {
        fn new() -> Self {
            let runtime = RuntimeId::allocate();
            let epoch = CodeEpoch::initial();
            let owner = OwnerArena::new(runtime, epoch).root();
            Self {
                runtime,
                origin: CodeOrigin::new(owner, epoch),
                slots: SlotMap::with_key(),
            }
        }

        fn next(&mut self) -> SubscriptionId {
            SubscriptionId::new(self.runtime, self.slots.insert(()))
        }
    }

    fn create_inbox(
        queue: &EntitySourceEventQueue,
        identities: &mut SourceIdentities,
    ) -> Arc<EntitySourceInbox> {
        let permit = queue
            .reserve_source()
            .expect("the test source must reserve capacity");
        queue.create_inbox(identities.next(), identities.origin, permit)
    }

    #[test]
    fn stale_ready_envelopes_retain_registration_capacity_without_retaining_inboxes() {
        let queue = EntitySourceEventQueue::new();
        let mut identities = SourceIdentities::new();
        let mut first_inbox = None;

        for _ in 0..ENTITY_SOURCE_CAPACITY {
            let inbox = create_inbox(&queue, &mut identities);
            first_inbox.get_or_insert_with(|| Arc::downgrade(&inbox));
            inbox.submit(Arc::from([1_u8])).unwrap();
            inbox.close();
            drop(inbox);
        }

        assert!(first_inbox.unwrap().upgrade().is_none());
        assert!(queue.reserve_source().is_none());
        assert!(queue.take_accounting_failure().is_none());

        let mut churned = 0;
        while churned < ENTITY_SOURCE_CAPACITY * 2 {
            let stale = queue.take_ready(usize::MAX);
            assert!(!stale.is_empty());
            let released = stale.len();
            drop(stale);

            for _ in 0..released.min(ENTITY_SOURCE_CAPACITY * 2 - churned) {
                let inbox = create_inbox(&queue, &mut identities);
                inbox.submit(Arc::from([1_u8])).unwrap();
                inbox.close();
                drop(inbox);
                churned += 1;
            }
            assert!(queue.take_accounting_failure().is_none());
        }
    }

    #[test]
    fn source_inboxes_enforce_per_source_global_and_payload_byte_limits() {
        let queue = EntitySourceEventQueue::new();
        let mut identities = SourceIdentities::new();
        let inbox = create_inbox(&queue, &mut identities);
        for _ in 0..ENTITY_SOURCE_PER_SOURCE_CAPACITY {
            inbox.submit(Arc::from([1_u8])).unwrap();
        }
        let rejected = inbox.submit(Arc::from([2_u8])).unwrap_err();
        assert_eq!(
            rejected.kind(),
            SourceSubmitErrorKind::Full {
                capacity: ENTITY_SOURCE_PER_SOURCE_CAPACITY,
            }
        );
        inbox.close();

        let oversized = create_inbox(&queue, &mut identities);
        let payload: Arc<[u8]> = vec![0; ENTITY_SOURCE_MAX_PAYLOAD_BYTES + 1].into();
        let rejected = oversized.submit(payload).unwrap_err();
        assert_eq!(
            rejected.kind(),
            SourceSubmitErrorKind::PayloadTooLarge {
                size: ENTITY_SOURCE_MAX_PAYLOAD_BYTES + 1,
                max_size: ENTITY_SOURCE_MAX_PAYLOAD_BYTES,
            }
        );

        let byte_limited = (0..9)
            .map(|_| create_inbox(&queue, &mut identities))
            .collect::<Vec<_>>();
        for inbox in byte_limited.iter().take(8) {
            inbox
                .submit(vec![0; ENTITY_SOURCE_MAX_PAYLOAD_BYTES].into())
                .unwrap();
        }
        let payload: Arc<[u8]> = vec![0; ENTITY_SOURCE_MAX_PAYLOAD_BYTES].into();
        let rejected = byte_limited[8].submit(payload).unwrap_err();
        assert_eq!(
            rejected.kind(),
            SourceSubmitErrorKind::ByteCapacityExceeded {
                capacity: ENTITY_SOURCE_EVENT_BYTE_CAPACITY,
            }
        );

        for inbox in byte_limited {
            inbox.close();
        }

        let globally_limited = (0..5)
            .map(|_| create_inbox(&queue, &mut identities))
            .collect::<Vec<_>>();
        for inbox in globally_limited.iter().take(4) {
            for _ in 0..ENTITY_SOURCE_PER_SOURCE_CAPACITY {
                inbox.submit(Arc::from([1_u8])).unwrap();
            }
        }
        let rejected = globally_limited[4].submit(Arc::from([1_u8])).unwrap_err();
        assert_eq!(
            rejected.kind(),
            SourceSubmitErrorKind::Full {
                capacity: ENTITY_SOURCE_EVENT_CAPACITY,
            }
        );
    }
}
