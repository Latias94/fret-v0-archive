//! Event-loop-owned ingress for origin-bearing platform completions.
//!
//! The queue is deliberately smaller than a platform service. It only transports sealed
//! [`fret_runtime::platform_completion::PlatformCompletion`] values to the runtime, applies a
//! finite dispatch budget, and returns exact rejected values to the host. It does not retain a
//! callback, raw platform handle, or retry policy across turns.

use std::collections::VecDeque;

use fret_runtime::Application;
use fret_runtime::owner::CodeOrigin;
use fret_runtime::platform_completion::{PlatformCompletion, RejectedPlatformCompletion};

/// A bounded queue owned by the native event-loop thread.
#[derive(Debug, Default)]
pub struct NativePlatformCompletionQueue {
    pending: VecDeque<PlatformCompletion>,
}

impl NativePlatformCompletionQueue {
    /// Enqueue one sealed completion in arrival order.
    pub fn enqueue(&mut self, completion: PlatformCompletion) {
        self.pending.push_back(completion);
    }

    /// Re-enqueue an exact rejection after the host has decided that retry is appropriate.
    ///
    /// The runtime does not classify a rejection as transient for the host. Keeping this choice
    /// outside the queue prevents stale or foreign completions from being retried forever.
    pub fn enqueue_rejected(&mut self, rejected: RejectedPlatformCompletion) {
        self.enqueue(rejected.into_completion());
    }

    /// Number of completions waiting for a host turn.
    pub fn pending_len(&self) -> usize {
        self.pending.len()
    }

    /// Dispatch at most `budget` completions and return exact rejections without dropping them.
    ///
    /// The callback is borrowed only for this call; it is never stored in the queue or runtime.
    /// A rejected completion leaves the queue and is owned by the returned report until the
    /// caller either re-enqueues it or drops it deliberately.
    pub fn drain<F>(
        &mut self,
        application: &mut Application,
        budget: usize,
        mut dispatch: F,
    ) -> NativePlatformCompletionDrainReport
    where
        F: FnMut(
            &mut Application,
            CodeOrigin,
            fret_core::AppWindowId,
            fret_runtime::platform_completion::PlatformCompletionPayload,
        ),
    {
        let mut accepted = 0;
        let mut processed = 0;
        let mut rejected = Vec::new();

        while processed < budget {
            let Some(completion) = self.pending.pop_front() else {
                break;
            };
            processed += 1;
            match application.dispatch_platform_completion(completion, &mut dispatch) {
                Ok(()) => accepted += 1,
                Err(rejection) => rejected.push(rejection),
            }
        }

        NativePlatformCompletionDrainReport {
            accepted,
            rejected,
            remaining: self.pending.len(),
            budget_exhausted: processed == budget && !self.pending.is_empty(),
        }
    }
}

/// Result of one bounded completion drain.
#[must_use = "inspect or explicitly dispose of rejected platform completions"]
#[derive(Debug)]
pub struct NativePlatformCompletionDrainReport {
    accepted: usize,
    rejected: Vec<RejectedPlatformCompletion>,
    remaining: usize,
    budget_exhausted: bool,
}

impl NativePlatformCompletionDrainReport {
    pub const fn accepted(&self) -> usize {
        self.accepted
    }

    pub fn rejected(&self) -> &[RejectedPlatformCompletion] {
        &self.rejected
    }

    pub fn into_rejected(self) -> Vec<RejectedPlatformCompletion> {
        self.rejected
    }

    pub const fn remaining(&self) -> usize {
        self.remaining
    }

    pub const fn budget_exhausted(&self) -> bool {
        self.budget_exhausted
    }

    pub const fn made_progress(&self) -> bool {
        self.accepted != 0 || !self.rejected.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use fret_core::{AppWindowId, TimerToken};
    use fret_runtime::Application;
    use fret_runtime::platform_completion::{PlatformCompletion, PlatformCompletionPayload};

    use super::*;

    fn timer(origin: CodeOrigin, token: u64) -> PlatformCompletion {
        PlatformCompletion::for_window(
            origin,
            AppWindowId::default(),
            PlatformCompletionPayload::Timer {
                token: TimerToken(token),
            },
        )
    }

    #[test]
    fn drain_respects_budget_and_keeps_arrival_order() {
        let mut application = Application::new();
        let seen = Rc::new(Cell::new(0));
        let mut queue = NativePlatformCompletionQueue::default();
        queue.enqueue(timer(application.origin(), 1));
        queue.enqueue(timer(application.origin(), 2));

        let seen_for_dispatch = Rc::clone(&seen);
        let first = queue.drain(&mut application, 1, move |_, _, _, payload| {
            if let PlatformCompletionPayload::Timer { token } = payload {
                assert_eq!(token.0, 1);
                seen_for_dispatch.set(seen_for_dispatch.get() + 1);
            }
        });

        assert_eq!(first.accepted(), 1);
        assert_eq!(first.rejected().len(), 0);
        assert_eq!(first.remaining(), 1);
        assert!(first.budget_exhausted());
        assert_eq!(seen.get(), 1);

        let second = queue.drain(&mut application, 1, |_, _, _, payload| {
            assert!(matches!(
                payload,
                PlatformCompletionPayload::Timer {
                    token: TimerToken(2)
                }
            ));
        });
        assert_eq!(second.accepted(), 1);
        assert_eq!(second.remaining(), 0);
        assert!(!second.budget_exhausted());
    }

    #[test]
    fn foreign_completion_is_returned_sealed_and_can_be_requeued() {
        let mut source = Application::new();
        let mut foreign = Application::new();
        let mut queue = NativePlatformCompletionQueue::default();
        queue.enqueue(timer(source.origin(), 7));

        let mut called = false;
        let rejected = queue
            .drain(&mut foreign, 1, |_, _, _, _| called = true)
            .into_rejected()
            .pop()
            .expect("foreign origin must be rejected");
        assert_eq!(rejected.origin(), source.origin());
        assert!(!called);

        queue.enqueue_rejected(rejected);
        let accepted = queue.drain(&mut source, 1, |_, _, _, payload| {
            assert!(matches!(payload, PlatformCompletionPayload::Timer { .. }));
        });
        assert_eq!(accepted.accepted(), 1);
        assert!(accepted.rejected().is_empty());
    }

    #[test]
    fn zero_budget_does_not_consume_a_completion() {
        let mut application = Application::new();
        let mut queue = NativePlatformCompletionQueue::default();
        queue.enqueue(timer(application.origin(), 9));

        let report = queue.drain(&mut application, 0, |_, _, _, _| unreachable!());
        assert_eq!(report.accepted(), 0);
        assert!(report.rejected().is_empty());
        assert_eq!(report.remaining(), 1);
        assert!(report.budget_exhausted());
        assert_eq!(queue.pending_len(), 1);
    }
}
