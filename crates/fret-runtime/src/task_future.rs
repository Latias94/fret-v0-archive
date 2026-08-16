use std::any::Any;
use std::future::Future;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

use fret_core::AppWindowId;

use crate::execution::{DispatcherHandle, LocalDriver, SendDriver};
use crate::task::{
    TaskCancellation, TaskControl, TaskDriverExit, TaskOutcome, dispose_panic_payload,
};

type SendTaskInner = Pin<Box<dyn Future<Output = ()> + Send + 'static>>;
type SendTaskFactory = Box<dyn FnOnce(TaskCancellation) -> SendTaskInner + Send + 'static>;
type LocalTaskInner = Pin<Box<dyn Future<Output = ()> + 'static>>;
type LocalTaskFactory = Box<dyn FnOnce(TaskCancellation) -> LocalTaskInner + 'static>;

fn finish_after_carrier_drops(
    exit: &mut TaskDriverExit,
    requested: TaskOutcome,
    panics: impl IntoIterator<Item = Box<dyn Any + Send + 'static>>,
) {
    let panics = panics.into_iter().collect::<Vec<_>>();
    if std::thread::panicking() {
        for panic in panics {
            std::mem::forget(panic);
        }
        exit.quarantine();
        return;
    }

    if panics.is_empty() {
        exit.finish(requested);
        return;
    }

    let mut disposed = true;
    for panic in panics {
        disposed &= dispose_panic_payload(panic);
    }
    if disposed {
        exit.finish(TaskOutcome::Panicked);
    } else {
        exit.quarantine();
    }
}

macro_rules! define_task_future {
    ($name:ident, $factory:ty, $inner:ty, $driver:ty, $wrap:path) => {
        /// Type-erased executor-facing driver for one owner-bound Task.
        ///
        /// The factory is lazy: it is not invoked until the first poll wins the start/cancel race.
        /// Terminal acknowledgement is published after the erased factory/future is destroyed
        /// and before the process-lifetime runtime wake hint runs.
        #[must_use = "submit the Task driver to an executor or drop it to acknowledge termination"]
        pub(crate) struct $name {
            factory: Option<$factory>,
            future: Option<$inner>,
            exit: TaskDriverExit,
            started: bool,
        }

        impl $name {
            pub(crate) fn new(control: Arc<TaskControl>, factory: $factory) -> Self {
                Self {
                    factory: Some(factory),
                    future: None,
                    exit: TaskDriverExit::new(control),
                    started: false,
                }
            }

            pub(crate) fn into_runtime_driver(
                mut self,
                dispatcher: DispatcherHandle,
                window: Option<AppWindowId>,
            ) -> $driver {
                self.exit.bind_wake(dispatcher, window);
                $wrap(self)
            }

            fn drop_carriers(&mut self, requested: TaskOutcome) {
                let factory = self.factory.take();
                let future = self.future.take();
                let factory_drop = catch_unwind(AssertUnwindSafe(|| drop(factory)));
                let future_drop = catch_unwind(AssertUnwindSafe(|| drop(future)));
                finish_after_carrier_drops(
                    &mut self.exit,
                    requested,
                    factory_drop.err().into_iter().chain(future_drop.err()),
                );
            }

            fn finish_panicked(&mut self, panic: Box<dyn Any + Send + 'static>) {
                let factory = self.factory.take();
                let future = self.future.take();
                let factory_drop = catch_unwind(AssertUnwindSafe(|| drop(factory)));
                let future_drop = catch_unwind(AssertUnwindSafe(|| drop(future)));
                finish_after_carrier_drops(
                    &mut self.exit,
                    TaskOutcome::Panicked,
                    std::iter::once(panic)
                        .chain(factory_drop.err())
                        .chain(future_drop.err()),
                );
            }

            fn initialize(&mut self) -> bool {
                if self.started {
                    return true;
                }
                if !self.exit.try_start() {
                    let outcome = if self.exit.is_cancel_requested() {
                        TaskOutcome::Cancelled
                    } else {
                        TaskOutcome::Aborted
                    };
                    self.drop_carriers(outcome);
                    return false;
                }
                self.started = true;
                let factory = self
                    .factory
                    .take()
                    .expect("an unstarted Task driver retains its factory");
                let cancellation = self.exit.cancellation();
                match catch_unwind(AssertUnwindSafe(|| factory(cancellation))) {
                    Ok(future) => {
                        self.future = Some(future);
                        true
                    }
                    Err(panic) => {
                        self.finish_panicked(panic);
                        false
                    }
                }
            }
        }

        impl Future for $name {
            type Output = ();

            fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
                let this = self.get_mut();
                if !this.initialize() {
                    return Poll::Ready(());
                }
                if !this.exit.register_waker(cx.waker()) {
                    this.drop_carriers(TaskOutcome::Aborted);
                    return Poll::Ready(());
                }
                if this.exit.is_cancel_requested() {
                    this.drop_carriers(TaskOutcome::Cancelled);
                    return Poll::Ready(());
                }

                let polled = catch_unwind(AssertUnwindSafe(|| {
                    this.future
                        .as_mut()
                        .expect("a started Task driver retains its future")
                        .as_mut()
                        .poll(cx)
                }));
                match polled {
                    Ok(Poll::Ready(())) => {
                        this.drop_carriers(TaskOutcome::Completed);
                        Poll::Ready(())
                    }
                    Ok(Poll::Pending) => {
                        if this.exit.is_cancel_requested() {
                            this.drop_carriers(TaskOutcome::Cancelled);
                            Poll::Ready(())
                        } else {
                            Poll::Pending
                        }
                    }
                    Err(panic) => {
                        this.finish_panicked(panic);
                        Poll::Ready(())
                    }
                }
            }
        }

        impl Unpin for $name {}

        impl Drop for $name {
            fn drop(&mut self) {
                if self.factory.is_some() || self.future.is_some() {
                    self.drop_carriers(TaskOutcome::Aborted);
                }
            }
        }
    };
}

define_task_future!(
    TaskFuture,
    SendTaskFactory,
    SendTaskInner,
    SendDriver,
    SendDriver::new
);
define_task_future!(
    LocalTaskFuture,
    LocalTaskFactory,
    LocalTaskInner,
    LocalDriver,
    LocalDriver::new
);
