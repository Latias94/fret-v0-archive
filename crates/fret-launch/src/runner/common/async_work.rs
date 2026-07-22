use fret_runtime::{Application, AsyncWorkPoll};

/// Limits runtime-owned async work to one bounded poll per host event-loop turn.
#[derive(Debug, Default)]
pub(crate) struct AsyncWorkTurn {
    polled: bool,
    repoll_pending: bool,
}

impl AsyncWorkTurn {
    /// Open one host turn for a single bounded runtime poll.
    pub(crate) fn begin(&mut self) {
        self.polled = false;
    }

    /// Whether yielded work still requires a later host turn.
    pub(crate) fn repoll_pending(&self) -> bool {
        self.repoll_pending
    }

    /// Poll once and schedule one host-owned follow-up when the runtime yields.
    pub(crate) fn poll_once(
        &mut self,
        app: &mut Application,
        schedule_repoll: impl FnOnce(),
    ) -> Option<AsyncWorkPoll> {
        if self.polled {
            return None;
        }
        self.polled = true;

        let poll = app.poll_async_work();
        self.repoll_pending = poll.needs_repoll();
        if self.repoll_pending {
            schedule_repoll();
        }
        Some(poll)
    }
}

#[cfg(test)]
mod tests {
    use std::future::Future;
    use std::pin::Pin;
    use std::sync::Arc;
    use std::task::{Context, Poll, Waker};
    use std::time::Duration;

    use fret_runtime::execution::{
        FutureDrain, FutureDrainClaimed, FutureSpawnRejectReason, FutureSpawnRejected,
        FutureSpawner, SendDriver, SendDriverPermit,
    };
    use fret_runtime::{
        ASYNC_WORK_CALLBACK_BUDGET, Application, DispatchPriority, Dispatcher, ExecCapabilities,
        Runnable, Task,
    };

    use super::AsyncWorkTurn;

    #[derive(Default)]
    struct ImmediateDispatcher;

    // SAFETY: the test dispatcher executes every accepted runnable synchronously and retains no
    // process- or patch-domain state.
    unsafe impl Dispatcher for ImmediateDispatcher {
        fn dispatch_on_main_thread(&self, task: Runnable) {
            task();
        }

        fn dispatch_background(&self, task: Runnable, _priority: DispatchPriority) {
            task();
        }

        fn dispatch_after(&self, _delay: Duration, task: Runnable) {
            task();
        }

        fn wake(&self, _window: Option<fret_core::AppWindowId>) {}

        fn exec_capabilities(&self) -> ExecCapabilities {
            ExecCapabilities::default()
        }
    }

    #[derive(Default)]
    struct ImmediateSpawner;

    // SAFETY: every accepted driver is polled synchronously to completion, reservations always
    // accept exactly one submission, and close immediately proves that no driver remains.
    unsafe impl FutureSpawner for ImmediateSpawner {
        fn spawn_send(
            &self,
            mut driver: SendDriver,
        ) -> Result<(), FutureSpawnRejected<SendDriver>> {
            assert_eq!(poll_driver_once(&mut driver), Poll::Ready(()));
            Ok(())
        }

        fn reserve_send(&self) -> Result<SendDriverPermit, FutureSpawnRejectReason> {
            Ok(unsafe {
                SendDriverPermit::new(
                    |mut driver| {
                        assert_eq!(poll_driver_once(&mut driver), Poll::Ready(()));
                    },
                    || {},
                )
            })
        }

        fn begin_close(&self) -> Result<FutureDrain, FutureDrainClaimed> {
            Ok(Box::pin(std::future::ready(Ok(()))))
        }
    }

    fn poll_driver_once(driver: &mut SendDriver) -> Poll<()> {
        let mut context = Context::from_waker(Waker::noop());
        Pin::new(driver).poll(&mut context)
    }

    #[derive(Default)]
    struct BurstState {
        tasks: Vec<Task>,
        completions: usize,
    }

    fn burst_application() -> (Application, fret_runtime::Entity<BurstState>) {
        let mut app = fret_runtime::execution::integration::new_application_with_execution_ports(
            Arc::new(ImmediateDispatcher),
            Arc::new(ImmediateSpawner),
        );
        let entity = app.new_entity(BurstState::default()).unwrap();
        entity
            .update(&mut app, |state, cx| {
                for _ in 0..=ASYNC_WORK_CALLBACK_BUDGET {
                    state.tasks.push(
                        cx.task("host-boundary burst", async {}, |state, (), _cx| {
                            state.completions += 1
                        })
                        .unwrap(),
                    );
                }
            })
            .unwrap();
        (app, entity)
    }

    #[test]
    fn yielded_work_schedules_one_follow_up_and_waits_for_the_next_host_turn() {
        let (mut app, entity) = burst_application();
        let mut turn = AsyncWorkTurn::default();
        let mut scheduled = 0;

        turn.begin();
        let first = turn
            .poll_once(&mut app, || scheduled += 1)
            .expect("the first poll in a host turn must run");
        assert!(first.needs_repoll());
        assert!(turn.repoll_pending());
        assert_eq!(first.counts().callbacks(), ASYNC_WORK_CALLBACK_BUDGET);
        assert_eq!(scheduled, 1);
        assert_eq!(
            entity.read(&app, |state| state.completions).unwrap(),
            ASYNC_WORK_CALLBACK_BUDGET
        );

        assert!(turn.poll_once(&mut app, || scheduled += 1).is_none());
        assert!(turn.repoll_pending());
        assert_eq!(scheduled, 1, "the follow-up wake is coalesced per turn");
        assert_eq!(
            entity.read(&app, |state| state.completions).unwrap(),
            ASYNC_WORK_CALLBACK_BUDGET,
            "the same host turn cannot bypass the runtime callback budget"
        );

        turn.begin();
        let second = turn
            .poll_once(&mut app, || scheduled += 1)
            .expect("the next host turn must consume the scheduled poll");
        assert!(!second.needs_repoll());
        assert!(!turn.repoll_pending());
        assert_eq!(second.counts().callbacks(), 1);
        assert_eq!(scheduled, 1);
        assert_eq!(
            entity.read(&app, |state| state.completions).unwrap(),
            ASYNC_WORK_CALLBACK_BUDGET + 1
        );
    }
}
