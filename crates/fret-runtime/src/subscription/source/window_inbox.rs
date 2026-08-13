use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex};

use crate::resource::ScopeId;
use crate::window_publication::WindowSubscriptionSourceId;

use super::{SourceSubmitError, SourceSubmitErrorKind};

pub(crate) const WINDOW_SOURCE_INBOX_CAPACITY: usize = 1024;
pub(crate) const WINDOW_SOURCE_INBOX_BYTE_CAPACITY: usize = 8 * 1024 * 1024;
pub(crate) const WINDOW_SOURCE_MAX_PAYLOAD_BYTES: usize = 1024 * 1024;

#[derive(Default)]
pub(crate) struct WindowSourceReadyIndex {
    sources_by_window: Mutex<HashMap<ScopeId, HashSet<WindowSubscriptionSourceId>>>,
}

impl WindowSourceReadyIndex {
    fn mark_ready(&self, window: ScopeId, source: WindowSubscriptionSourceId) {
        self.sources_by_window
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .entry(window)
            .or_default()
            .insert(source);
    }

    pub(crate) fn take_ready(&self, window: ScopeId) -> HashSet<WindowSubscriptionSourceId> {
        self.sources_by_window
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(&window)
            .unwrap_or_default()
    }

    pub(crate) fn restore_ready(
        &self,
        window: ScopeId,
        sources: impl IntoIterator<Item = WindowSubscriptionSourceId>,
    ) {
        let mut sources = sources.into_iter().peekable();
        if sources.peek().is_none() {
            return;
        }
        let mut state = self
            .sources_by_window
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.entry(window).or_default().extend(sources);
    }

    fn remove(&self, window: ScopeId, source: WindowSubscriptionSourceId) {
        let mut state = self
            .sources_by_window
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let remove_window = state.get_mut(&window).is_some_and(|ready| {
            ready.remove(&source);
            ready.is_empty()
        });
        if remove_window {
            state.remove(&window);
        }
    }

    #[cfg(test)]
    pub(crate) fn ready_count(&self, window: ScopeId) -> usize {
        self.sources_by_window
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(&window)
            .map_or(0, HashSet::len)
    }

    #[cfg(test)]
    pub(crate) fn inject_ready_for_test(
        &self,
        window: ScopeId,
        source: WindowSubscriptionSourceId,
    ) {
        self.restore_ready(window, [source]);
    }

    pub(crate) fn entry_count(&self) -> usize {
        self.sources_by_window
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .values()
            .map(HashSet::len)
            .sum()
    }
}

struct WindowSourceReadyTarget {
    window: ScopeId,
    source: WindowSubscriptionSourceId,
    index: Arc<WindowSourceReadyIndex>,
}

enum WindowSourceReadyRegistration {
    Indexed(WindowSourceReadyTarget),
    #[cfg(test)]
    Detached,
}

impl WindowSourceReadyRegistration {
    fn mark_ready(&self) {
        match self {
            Self::Indexed(target) => target.index.mark_ready(target.window, target.source),
            #[cfg(test)]
            Self::Detached => {}
        }
    }

    fn remove(&self) {
        match self {
            Self::Indexed(target) => target.index.remove(target.window, target.source),
            #[cfg(test)]
            Self::Detached => {}
        }
    }
}

pub(crate) struct WindowSourceInbox {
    state: Mutex<WindowSourceInboxState>,
    ready: WindowSourceReadyRegistration,
    message_capacity: usize,
    byte_capacity: usize,
    max_payload_bytes: usize,
}

struct WindowSourceInboxState {
    open: bool,
    queue: VecDeque<Arc<[u8]>>,
    queued_bytes: usize,
    accounting_failed: bool,
}

impl WindowSourceInbox {
    pub(crate) fn with_default_capacity(
        window: ScopeId,
        source: WindowSubscriptionSourceId,
        ready_index: Arc<WindowSourceReadyIndex>,
    ) -> Self {
        Self::with_ready_registration(
            WindowSourceReadyRegistration::Indexed(WindowSourceReadyTarget {
                window,
                source,
                index: ready_index,
            }),
            WINDOW_SOURCE_INBOX_CAPACITY,
            WINDOW_SOURCE_INBOX_BYTE_CAPACITY,
            WINDOW_SOURCE_MAX_PAYLOAD_BYTES,
        )
    }

    #[cfg(test)]
    fn new(message_capacity: usize, byte_capacity: usize, max_payload_bytes: usize) -> Self {
        Self::with_ready_registration(
            WindowSourceReadyRegistration::Detached,
            message_capacity,
            byte_capacity,
            max_payload_bytes,
        )
    }

    fn with_ready_registration(
        ready: WindowSourceReadyRegistration,
        message_capacity: usize,
        byte_capacity: usize,
        max_payload_bytes: usize,
    ) -> Self {
        Self {
            state: Mutex::new(WindowSourceInboxState {
                open: true,
                queue: VecDeque::new(),
                queued_bytes: 0,
                accounting_failed: false,
            }),
            ready,
            message_capacity,
            byte_capacity,
            max_payload_bytes,
        }
    }

    pub(super) fn submit(&self, payload: Arc<[u8]>) -> Result<bool, SourceSubmitError> {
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
        let payload_bytes = payload.len();
        if payload_bytes > self.max_payload_bytes {
            return Err(SourceSubmitError::new(
                SourceSubmitErrorKind::PayloadTooLarge {
                    size: payload_bytes,
                    max_size: self.max_payload_bytes,
                },
                payload,
            ));
        }
        if state.queue.len() >= self.message_capacity {
            return Err(SourceSubmitError::new(
                SourceSubmitErrorKind::Full {
                    capacity: self.message_capacity,
                },
                payload,
            ));
        }
        let Some(queued_bytes) = state.queued_bytes.checked_add(payload_bytes) else {
            return Err(SourceSubmitError::new(
                SourceSubmitErrorKind::ByteCapacityExceeded {
                    capacity: self.byte_capacity,
                },
                payload,
            ));
        };
        if queued_bytes > self.byte_capacity {
            return Err(SourceSubmitError::new(
                SourceSubmitErrorKind::ByteCapacityExceeded {
                    capacity: self.byte_capacity,
                },
                payload,
            ));
        }
        let should_wake = state.queue.is_empty();
        state.queued_bytes = queued_bytes;
        state.queue.push_back(payload);
        if should_wake {
            self.ready.mark_ready();
        }
        Ok(should_wake)
    }

    pub(crate) fn take_all(&self) -> Vec<Arc<[u8]>> {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.queued_bytes = 0;
        std::mem::take(&mut state.queue).into()
    }

    pub(crate) fn close(&self) {
        let queued = {
            let mut state = self
                .state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            state.open = false;
            state.queued_bytes = 0;
            std::mem::take(&mut state.queue)
        };
        drop(queued);
        self.ready.remove();
    }

    pub(super) fn mark_accounting_failed(&self) {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if !state.open {
            return;
        }
        state.accounting_failed = true;
        // Keep inbox -> ready-index lock order so close either prevents or removes this enrollment.
        self.ready.mark_ready();
    }

    pub(crate) fn take_accounting_failure(&self) -> bool {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        std::mem::take(&mut state.accounting_failed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inbox_enforces_message_payload_and_total_byte_budgets_without_losing_payloads() {
        let inbox = WindowSourceInbox::new(2, 4, 3);

        let oversized = Arc::<[u8]>::from([0; 4]);
        let error = inbox.submit(oversized.clone()).unwrap_err();
        assert_eq!(
            error.kind(),
            SourceSubmitErrorKind::PayloadTooLarge {
                size: 4,
                max_size: 3,
            }
        );
        assert!(Arc::ptr_eq(error.payload(), &oversized));

        assert!(inbox.submit(Arc::<[u8]>::from([1; 3])).unwrap());
        let over_budget = Arc::<[u8]>::from([2; 2]);
        let error = inbox.submit(over_budget.clone()).unwrap_err();
        assert_eq!(
            error.kind(),
            SourceSubmitErrorKind::ByteCapacityExceeded { capacity: 4 }
        );
        assert!(Arc::ptr_eq(error.payload(), &over_budget));

        assert!(!inbox.submit(Arc::<[u8]>::from([3; 1])).unwrap());
        let full = Arc::<[u8]>::from([]);
        let error = inbox.submit(full.clone()).unwrap_err();
        assert_eq!(error.kind(), SourceSubmitErrorKind::Full { capacity: 2 });
        assert!(Arc::ptr_eq(error.payload(), &full));

        assert_eq!(inbox.take_all().len(), 2);
        assert!(inbox.submit(Arc::<[u8]>::from([4; 2])).unwrap());
        inbox.close();
        let closed = Arc::<[u8]>::from([5; 1]);
        let error = inbox.submit(closed.clone()).unwrap_err();
        assert_eq!(error.kind(), SourceSubmitErrorKind::Closed);
        assert!(Arc::ptr_eq(error.payload(), &closed));
    }
}
