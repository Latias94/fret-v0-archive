use std::any::Any;
use std::future::Future;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

use fret_core::AppWindowId;

use crate::execution::{DispatcherHandle, LocalDriver, SendDriver};
use crate::subscription::source::SourceFailurePhase;
use crate::subscription::{SubscriptionControl, SubscriptionUnregisterError};
use crate::task::dispose_panic_payload;

type SendUnregisterFuture =
    Pin<Box<dyn Future<Output = Result<(), SubscriptionUnregisterError>> + Send + 'static>>;
type SendUnregisterFactory = Box<dyn FnOnce() -> SendUnregisterFuture + Send + 'static>;
type LocalUnregisterFuture =
    Pin<Box<dyn Future<Output = Result<(), SubscriptionUnregisterError>> + 'static>>;
type LocalUnregisterFactory = Box<dyn FnOnce() -> LocalUnregisterFuture + 'static>;

struct SubscriptionDriverExit {
    control: Arc<SubscriptionControl>,
    armed: bool,
}

impl SubscriptionDriverExit {
    fn new(control: Arc<SubscriptionControl>) -> Self {
        Self {
            control,
            armed: true,
        }
    }

    fn bind_wake(&mut self, dispatcher: DispatcherHandle, window: Option<AppWindowId>) {
        if !self.control.bind_exit_wake(dispatcher, window) {
            self.fail_with(
                SourceFailurePhase::Driver,
                "the Subscription driver exit wake was already bound",
            );
        }
    }

    fn is_cancel_requested(&self) -> bool {
        self.control.is_cancel_requested()
    }

    fn is_failed(&self) -> bool {
        self.control.is_failed()
    }

    fn register_driver_waker(&self, waker: &std::task::Waker) -> bool {
        self.control.register_driver_waker(waker)
    }

    fn begin_unregister(&self) -> bool {
        self.control.begin_unregister()
    }

    fn finish_success(&mut self) {
        if !self.control.begin_driver_exit() {
            self.fail_with(
                SourceFailurePhase::Driver,
                "the Subscription driver could not begin its terminal exit",
            );
            return;
        }
        self.control.acknowledge_driver_exit();
        self.armed = false;
    }

    fn fail(&mut self) {
        self.control.record_source_failure_if_absent(
            SourceFailurePhase::Driver,
            "the Subscription driver exited without acknowledgement",
        );
        self.control.fail();
        self.armed = false;
    }

    fn fail_with(&mut self, phase: SourceFailurePhase, message: impl AsRef<str>) {
        self.control.fail_with_source(phase, message);
        self.armed = false;
    }
}

impl Drop for SubscriptionDriverExit {
    fn drop(&mut self) {
        if self.armed {
            self.fail();
        }
    }
}

fn discard_panic_payload(panic: Box<dyn Any + Send + 'static>) -> bool {
    if std::thread::panicking() {
        std::mem::forget(panic);
        false
    } else {
        dispose_panic_payload(panic)
    }
}

fn discard_panics(panics: impl IntoIterator<Item = Box<dyn Any + Send + 'static>>) {
    for panic in panics {
        let _ = discard_panic_payload(panic);
    }
}

macro_rules! define_subscription_driver {
    ($name:ident, $factory:ty, $future:ty, $driver:ty, $wrap:path) => {
        /// Type-erased executor-facing driver for one external Subscription registration.
        ///
        /// The unregister factory remains lazy until cancellation closes the callback gate. The
        /// driver publishes `Exited` only after the erased future and stored waker are gone, then
        /// invokes the process-lifetime runtime wake hint.
        #[must_use = "submit the Subscription driver to an executor and retain its join handle"]
        pub(crate) struct $name {
            factory: Option<$factory>,
            future: Option<$future>,
            exit: SubscriptionDriverExit,
            started: bool,
        }

        impl $name {
            pub(crate) fn new(control: Arc<SubscriptionControl>, factory: $factory) -> Self {
                Self {
                    factory: Some(factory),
                    future: None,
                    exit: SubscriptionDriverExit::new(control),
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

            fn drop_carriers_successfully(&mut self) {
                let factory = self.factory.take();
                let future = self.future.take();
                let factory_drop = catch_unwind(AssertUnwindSafe(|| drop(factory)));
                let future_drop = catch_unwind(AssertUnwindSafe(|| drop(future)));
                let factory_panic = factory_drop.err();
                let future_panic = future_drop.err();
                if factory_panic.is_none() && future_panic.is_none() {
                    self.exit.finish_success();
                } else {
                    discard_panics(factory_panic.into_iter().chain(future_panic));
                    self.exit.fail_with(
                        SourceFailurePhase::Unregister,
                        "the Subscription unregister state panicked while being released",
                    );
                }
            }

            fn drop_carriers_failed(
                &mut self,
                phase: SourceFailurePhase,
                message: impl AsRef<str>,
                panic: Option<Box<dyn Any + Send + 'static>>,
            ) {
                let factory = self.factory.take();
                let future = self.future.take();
                let factory_drop = catch_unwind(AssertUnwindSafe(|| drop(factory)));
                let future_drop = catch_unwind(AssertUnwindSafe(|| drop(future)));
                discard_panics(
                    panic
                        .into_iter()
                        .chain(factory_drop.err())
                        .chain(future_drop.err()),
                );
                self.exit.fail_with(phase, message);
            }

            fn initialize(&mut self) -> bool {
                if self.started {
                    return true;
                }
                if !self.exit.begin_unregister() {
                    self.drop_carriers_failed(
                        SourceFailurePhase::Driver,
                        "the Subscription driver could not enter unregister",
                        None,
                    );
                    return false;
                }
                self.started = true;
                let factory = self
                    .factory
                    .take()
                    .expect("an unstarted Subscription driver retains its factory");
                match catch_unwind(AssertUnwindSafe(factory)) {
                    Ok(future) => {
                        self.future = Some(future);
                        true
                    }
                    Err(panic) => {
                        self.drop_carriers_failed(
                            SourceFailurePhase::Unregister,
                            "the Subscription unregister factory panicked",
                            Some(panic),
                        );
                        false
                    }
                }
            }
        }

        impl Future for $name {
            type Output = ();

            fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
                let this = self.get_mut();
                if this.exit.is_failed() {
                    this.drop_carriers_failed(
                        SourceFailurePhase::Driver,
                        "the Subscription control failed before unregister",
                        None,
                    );
                    return Poll::Ready(());
                }
                if !this.exit.is_cancel_requested() {
                    if !this.exit.register_driver_waker(cx.waker()) && this.exit.is_failed() {
                        this.drop_carriers_failed(
                            SourceFailurePhase::Driver,
                            "the Subscription driver could not retain its wake path",
                            None,
                        );
                        return Poll::Ready(());
                    }
                    if !this.exit.is_cancel_requested() {
                        return Poll::Pending;
                    }
                }
                if !this.initialize() {
                    return Poll::Ready(());
                }

                let polled = catch_unwind(AssertUnwindSafe(|| {
                    this.future
                        .as_mut()
                        .expect("a running Subscription driver retains its unregister future")
                        .as_mut()
                        .poll(cx)
                }));
                match polled {
                    Ok(Poll::Ready(Ok(()))) => {
                        this.drop_carriers_successfully();
                        Poll::Ready(())
                    }
                    Ok(Poll::Ready(Err(error))) => {
                        let message = error.message().to_owned();
                        let error_drop = catch_unwind(AssertUnwindSafe(|| drop(error))).err();
                        this.drop_carriers_failed(
                            SourceFailurePhase::Unregister,
                            message,
                            error_drop,
                        );
                        Poll::Ready(())
                    }
                    Ok(Poll::Pending) if this.exit.is_failed() => {
                        this.drop_carriers_failed(
                            SourceFailurePhase::Driver,
                            "the Subscription control failed while unregister was pending",
                            None,
                        );
                        Poll::Ready(())
                    }
                    Ok(Poll::Pending) => Poll::Pending,
                    Err(panic) => {
                        this.drop_carriers_failed(
                            SourceFailurePhase::Unregister,
                            "the Subscription unregister future panicked",
                            Some(panic),
                        );
                        Poll::Ready(())
                    }
                }
            }
        }

        impl Unpin for $name {}

        impl Drop for $name {
            fn drop(&mut self) {
                if self.factory.is_some() || self.future.is_some() {
                    self.drop_carriers_failed(
                        SourceFailurePhase::Driver,
                        "the Subscription driver was dropped before terminal acknowledgement",
                        None,
                    );
                }
            }
        }
    };
}

define_subscription_driver!(
    SubscriptionDriver,
    SendUnregisterFactory,
    SendUnregisterFuture,
    SendDriver,
    SendDriver::new
);
define_subscription_driver!(
    LocalSubscriptionDriver,
    LocalUnregisterFactory,
    LocalUnregisterFuture,
    LocalDriver,
    LocalDriver::new
);
