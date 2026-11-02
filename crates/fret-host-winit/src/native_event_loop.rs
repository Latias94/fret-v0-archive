//! Consuming native event-loop entry and revocable notification without application ownership.

use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Wake, Waker};

use winit::error::EventLoopError;
use winit::event_loop::{EventLoop, EventLoopProxy};

use crate::event_loop::{NativeEventLoopApplication, NativeEventLoopOwner};

/// Code-free failure at the native event-loop boundary.
///
/// This value retains no platform error, panic payload, application, or author callback.
/// It does not certify startup handback or lifecycle teardown; composition must inspect its
/// separately retained typed startup slot after execution returns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeEventLoopError {
    /// The native event loop could not be constructed.
    Construction,
    /// Native execution returned an error instead of a successful exit.
    Run,
    /// Construction or execution unwound; the panic payload was deliberately forgotten.
    Panicked,
}

impl fmt::Display for NativeEventLoopError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Construction => "native event-loop construction failed",
            Self::Run => "native event-loop execution failed",
            Self::Panicked => "native event-loop operation panicked",
        })
    }
}

impl std::error::Error for NativeEventLoopError {}

/// The host-owned native loop, constructed before composition transfers its typed startup inputs.
///
/// Native Windows and their state machine remain exclusively in [`NativeEventLoopOwner`].
/// Construction and execution follow the platform's main-thread and single-event-loop rules.
pub struct NativeEventLoop {
    event_loop: EventLoop,
    wake: NativeEventLoopWake,
}

impl NativeEventLoop {
    /// Construct the native loop and its notification target without consuming application state.
    ///
    /// A construction panic becomes [`NativeEventLoopError::Panicked`], allowing the caller to
    /// return its still-owned typed specification. No panic payload is dropped on this boundary.
    pub fn new() -> Result<Self, NativeEventLoopError> {
        contain_native_event_loop(NativeEventLoopError::Construction, || {
            let event_loop = EventLoop::new()?;
            let wake = NativeEventLoopWake::new(event_loop.create_proxy());
            Ok(Self { event_loop, wake })
        })
    }

    /// Obtain a cross-thread Waker that retains only the revocable native notification target.
    pub fn waker(&self) -> Waker {
        self.wake.waker()
    }

    /// Retain notification control outside the consuming runner for execution finalization.
    pub fn wake_handle(&self) -> NativeEventLoopWake {
        self.wake.clone()
    }

    /// Consume the loop using the existing native Window owner as the actual winit handler.
    ///
    /// Keep the application's typed startup slot outside this call. On desktop backends, winit
    /// drops the handler on return or unwinding, allowing its existing handback path to run.
    /// A caught panic alone is not proof of handback or release. Aborting panics and a second
    /// panic during unwinding cannot be contained; platforms that never return keep ownership.
    /// Notification remains enabled until composition drains producers and calls
    /// [`NativeEventLoopWake::disable`].
    pub fn run<A: NativeEventLoopApplication + 'static>(
        self,
        application: A,
    ) -> Result<(), NativeEventLoopError> {
        contain_native_event_loop(NativeEventLoopError::Run, || {
            self.event_loop
                .run_app(NativeEventLoopOwner::new(application))
        })
    }
}

/// Cloneable control over one native notification target, with no dispatcher or application state.
///
/// Every derived Waker shares this target. After notification producers have drained, disable the
/// handle to release the native proxy and make even retained Wakers harmless.
/// [`Default`] creates a permanently disconnected handle for manually polled owners: it sends no
/// native notifications, starts without failure, and cannot be connected later.
#[derive(Clone)]
pub struct NativeEventLoopWake {
    inner: Arc<ProxyWake>,
}

impl Default for NativeEventLoopWake {
    /// Create a permanently disconnected handle for manual polling without native notification.
    ///
    /// This has the same notification state as a disabled handle, with no recorded failure.
    /// There is no reconnection operation. [`NativeEventLoop::new`] always uses a real proxy.
    fn default() -> Self {
        Self {
            inner: Arc::new(ProxyWake {
                proxy: Mutex::new(None),
                failed: AtomicBool::new(false),
            }),
        }
    }
}

impl NativeEventLoopWake {
    fn new(proxy: EventLoopProxy) -> Self {
        Self {
            inner: Arc::new(ProxyWake {
                proxy: Mutex::new(Some(proxy)),
                failed: AtomicBool::new(false),
            }),
        }
    }

    /// Create a Waker that invokes only the concrete native proxy.
    pub fn waker(&self) -> Waker {
        Waker::from(Arc::clone(&self.inner))
    }

    /// Revoke notification for every clone and Waker after producers have drained.
    ///
    /// Removal linearizes with notification under the same mutex: when this returns, no native
    /// notification is in flight through this handle. An already queued OS event may still run.
    /// Proxy destruction runs after unlocking. A panic is contained and recorded by [`Self::failed`].
    pub fn disable(&self) {
        let result = catch_unwind(AssertUnwindSafe(|| {
            let retired = self
                .inner
                .proxy
                .lock()
                .unwrap_or_else(|error| {
                    self.inner.failed.store(true, Ordering::SeqCst);
                    error.into_inner()
                })
                .take();
            drop(retired);
        }));
        if let Err(payload) = result {
            self.inner.failed.store(true, Ordering::SeqCst);
            std::mem::forget(payload);
        }
    }

    /// Report whether notification, proxy destruction, or mutex recovery ever observed a failure.
    ///
    /// Failure is sticky. A closed native loop may silently ignore notification; that platform
    /// behavior does not set this flag or certify that execution succeeded.
    pub fn failed(&self) -> bool {
        self.inner.failed.load(Ordering::SeqCst)
    }
}

struct ProxyWake {
    proxy: Mutex<Option<EventLoopProxy>>,
    failed: AtomicBool,
}

impl Wake for ProxyWake {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        let result = catch_unwind(AssertUnwindSafe(|| {
            // Only the concrete native notification runs under this guard, no Runnable or Waker.
            // disable() linearizes with it; an already queued OS notification is still harmless.
            let proxy = self.proxy.lock().unwrap_or_else(|error| {
                self.failed.store(true, Ordering::SeqCst);
                error.into_inner()
            });
            if let Some(proxy) = proxy.as_ref() {
                proxy.wake_up();
            }
        }));
        if let Err(payload) = result {
            self.failed.store(true, Ordering::SeqCst);
            std::mem::forget(payload);
        }
    }
}

fn contain_native_event_loop<T>(
    failure: NativeEventLoopError,
    operation: impl FnOnce() -> Result<T, EventLoopError>,
) -> Result<T, NativeEventLoopError> {
    match catch_unwind(AssertUnwindSafe(|| operation().map_err(|_| failure))) {
        Ok(result) => result,
        Err(payload) => {
            std::mem::forget(payload);
            Err(NativeEventLoopError::Panicked)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;
    use std::sync::atomic::AtomicUsize;

    use fret_core::AppWindowId;
    use fret_runtime::lifecycle::ApplicationLifecycleBootstrap;
    use slotmap::KeyData;
    use winit::event_loop::EventLoopProxyProvider;

    use super::*;
    use crate::event_loop::{NativeEventLoopDirective, WindowAttributes};
    use crate::test_support::ReadyBootstrap;
    use crate::{
        NativeInitialWindowCleanup, NativeInitialWindowPublication,
        NativeInitialWindowStartupOutcome, NativeLifecycleApplication,
        NativeLifecycleInitialWindow, NativeLifecyclePort,
    };

    static_assertions::assert_impl_all!(NativeEventLoopWake: Clone, Default, Send, Sync);
    static_assertions::assert_not_impl_any!(NativeEventLoop: Clone, Send, Sync);

    #[derive(Debug, Default)]
    struct Notifications(AtomicUsize);

    impl EventLoopProxyProvider for Notifications {
        fn wake_up(&self) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    #[derive(Debug)]
    struct PanicPayload(Arc<AtomicUsize>);

    impl Drop for PanicPayload {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    #[derive(Debug)]
    struct PanickingNotifications {
        calls: AtomicUsize,
        payload_drops: Arc<AtomicUsize>,
    }

    impl EventLoopProxyProvider for PanickingNotifications {
        fn wake_up(&self) {
            self.calls.fetch_add(1, Ordering::SeqCst);
            std::panic::panic_any(PanicPayload(Arc::clone(&self.payload_drops)));
        }
    }

    #[test]
    fn default_wake_stays_disconnected_without_failure_across_clones_and_threads() {
        let wake = NativeEventLoopWake::default();
        let clone = wake.clone();
        let waker = clone.waker();
        std::thread::spawn(move || {
            waker.wake_by_ref();
            waker.wake();
        })
        .join()
        .expect("a disconnected Waker is harmless off-thread");
        clone.disable();
        wake.disable();
        assert!(wake.inner.proxy.lock().unwrap().is_none());
        assert!(!wake.failed());
        assert!(!clone.failed());
    }

    #[test]
    fn disabling_releases_the_proxy_and_revokes_all_clones_and_late_wakers() {
        let target = Arc::new(Notifications::default());
        let weak = Arc::downgrade(&target);
        let wake = NativeEventLoopWake::new(EventLoopProxy::new(target.clone()));
        let clone = wake.clone();
        let waker = wake.waker();
        let off_thread = waker.clone();
        std::thread::spawn(move || off_thread.wake())
            .join()
            .expect("native notification target is thread-safe");
        assert_eq!(target.0.load(Ordering::SeqCst), 1);

        clone.disable();
        wake.disable();
        waker.wake_by_ref();
        clone.waker().wake();
        assert_eq!(target.0.load(Ordering::SeqCst), 1);
        drop(target);
        assert!(weak.upgrade().is_none());
        assert!(!wake.failed());
        assert!(!clone.failed());
    }

    #[test]
    fn disabling_waits_for_an_in_flight_notification_before_returning() {
        use std::sync::mpsc;
        use std::time::Duration;

        #[derive(Debug)]
        struct HeldNotification {
            entered: mpsc::SyncSender<()>,
            release: Mutex<mpsc::Receiver<()>>,
        }

        impl EventLoopProxyProvider for HeldNotification {
            fn wake_up(&self) {
                self.entered.send(()).unwrap();
                self.release.lock().unwrap().recv().unwrap();
            }
        }

        let (entered_sender, entered) = mpsc::sync_channel(1);
        let (release_sender, release) = mpsc::channel();
        let wake = NativeEventLoopWake::new(EventLoopProxy::new(Arc::new(HeldNotification {
            entered: entered_sender,
            release: Mutex::new(release),
        })));
        let waker = wake.waker();
        let notifier = std::thread::spawn(move || waker.wake());
        entered
            .recv_timeout(Duration::from_secs(5))
            .expect("notification entered its native target");

        let (disabled_sender, disabled) = mpsc::channel();
        let (started_sender, started) = mpsc::sync_channel(0);
        let clone = wake.clone();
        let revoker = std::thread::spawn(move || {
            started_sender.send(()).unwrap();
            clone.disable();
            disabled_sender.send(()).unwrap();
        });
        started
            .recv_timeout(Duration::from_secs(5))
            .expect("revoker reached disable");
        let waited = matches!(
            disabled.recv_timeout(Duration::from_millis(20)),
            Err(mpsc::RecvTimeoutError::Timeout)
        );
        release_sender.send(()).unwrap();
        notifier.join().expect("in-flight notification completed");
        revoker
            .join()
            .expect("disable completed after notification");
        assert!(waited, "disable must wait for the held native notification");
        assert!(wake.inner.proxy.lock().unwrap().is_none());
        assert!(!wake.failed());
    }

    #[test]
    fn notification_panics_are_contained_and_payloads_survive_poisoned_mutex_recovery() {
        let payload_drops = Arc::new(AtomicUsize::new(0));
        let target = Arc::new(PanickingNotifications {
            calls: AtomicUsize::new(0),
            payload_drops: Arc::clone(&payload_drops),
        });
        let wake = NativeEventLoopWake::new(EventLoopProxy::new(target.clone()));
        wake.waker().wake_by_ref();
        assert!(wake.failed());
        wake.waker().wake();
        assert_eq!(target.calls.load(Ordering::SeqCst), 2);
        wake.disable();
        wake.waker().wake_by_ref();
        assert_eq!(target.calls.load(Ordering::SeqCst), 2);
        assert_eq!(payload_drops.load(Ordering::SeqCst), 0);
        assert!(wake.failed());
    }

    #[test]
    fn disabling_contains_proxy_destruction_panics_without_dropping_the_payload() {
        #[derive(Debug)]
        struct PanickingDrop(Arc<AtomicUsize>);

        impl EventLoopProxyProvider for PanickingDrop {
            fn wake_up(&self) {}
        }

        impl Drop for PanickingDrop {
            fn drop(&mut self) {
                std::panic::panic_any(PanicPayload(Arc::clone(&self.0)));
            }
        }

        let payload_drops = Arc::new(AtomicUsize::new(0));
        let wake = NativeEventLoopWake::new(EventLoopProxy::new(Arc::new(PanickingDrop(
            Arc::clone(&payload_drops),
        ))));
        wake.disable();
        wake.waker().wake();
        wake.disable();
        assert!(wake.failed());
        assert_eq!(payload_drops.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn native_errors_remain_distinct_from_success_and_have_no_error_source() {
        use std::error::Error as _;

        assert_eq!(
            contain_native_event_loop::<()>(NativeEventLoopError::Construction, || {
                Err(EventLoopError::RecreationAttempt)
            }),
            Err(NativeEventLoopError::Construction)
        );
        assert_eq!(
            contain_native_event_loop::<()>(NativeEventLoopError::Run, || {
                Err(EventLoopError::ExitFailure(1))
            }),
            Err(NativeEventLoopError::Run)
        );
        assert_eq!(
            contain_native_event_loop(NativeEventLoopError::Run, || Ok(7)),
            Ok(7)
        );
        for error in [
            NativeEventLoopError::Construction,
            NativeEventLoopError::Run,
            NativeEventLoopError::Panicked,
        ] {
            assert!(error.source().is_none());
        }
    }

    #[test]
    fn construction_panic_does_not_consume_outside_typed_custody_or_drop_its_payload() {
        let specification = String::from("original typed specification");
        let original = specification.as_ptr();
        let payload_drops = Arc::new(AtomicUsize::new(0));
        let result = contain_native_event_loop::<()>(NativeEventLoopError::Construction, || {
            std::panic::panic_any(PanicPayload(Arc::clone(&payload_drops)));
        });
        assert_eq!(result, Err(NativeEventLoopError::Panicked));
        assert_eq!(specification.as_ptr(), original);
        assert_eq!(payload_drops.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn runner_unwinding_drops_the_existing_owner_into_its_external_startup_slot() {
        let lifecycle = ApplicationLifecycleBootstrap::new(NativeLifecyclePort::new())
            .attach_ui()
            .unwrap_or_else(|_| panic!("one UI authority"));
        let continued = Rc::new(Cell::new(false));
        let observed = Rc::clone(&continued);
        let windows = String::from("original concrete initial family");
        let original = windows.as_ptr();
        let (application, startup) = NativeLifecycleApplication::new(
            lifecycle,
            vec![NativeLifecycleInitialWindow::new(
                AppWindowId::from(KeyData::from_ffi(0x15_b0)),
                WindowAttributes::default(),
            )],
            ReadyBootstrap::new(0),
            move |_, _| {
                observed.set(true);
                NativeInitialWindowPublication {
                    disposition: crate::NativeInitialWindowPublicationDisposition::Rejected,
                    value: windows,
                }
            },
        )
        .unwrap_or_else(|_| panic!("prepared native owner"));

        let result = contain_native_event_loop::<()>(NativeEventLoopError::Run, move || {
            let _handler = NativeEventLoopOwner::new(application);
            panic!("simulate native runner unwinding before any OS Window")
        });
        assert_eq!(result, Err(NativeEventLoopError::Panicked));
        assert!(!continued.get());
        let continuation = match startup.take() {
            Some(NativeInitialWindowStartupOutcome::Uncalled {
                cleanup: NativeInitialWindowCleanup::Released,
                continuation,
                ..
            }) => continuation,
            _ => panic!("the original uncalled continuation must return"),
        };
        let owner = startup.take_owner().expect("original lifecycle handback");
        let mut lifecycle = owner
            .into_lifecycle()
            .unwrap_or_else(|_| panic!("unstarted native targets hold no release obligation"));
        let returned = continuation(&mut lifecycle, &[]).value;
        assert_eq!(returned.as_ptr(), original);
        assert!(continued.get());
    }

    #[test]
    fn deadline_directives_keep_the_earliest_wait_and_respect_poll_and_exit() {
        use std::time::{Duration, Instant};

        let earlier = Instant::now();
        let later = earlier + Duration::from_secs(1);
        let deadline = NativeEventLoopDirective::wait_until(earlier);
        assert!(!deadline.exits());
        assert_eq!(NativeEventLoopDirective::WAIT.merge(deadline), deadline);
        assert_eq!(
            NativeEventLoopDirective::wait_until(later).merge(deadline),
            deadline
        );
        assert_eq!(deadline.merge(NativeEventLoopDirective::WAIT), deadline);
        assert_eq!(
            deadline.merge(NativeEventLoopDirective::POLL),
            NativeEventLoopDirective::POLL
        );
        assert_eq!(
            deadline.merge(NativeEventLoopDirective::EXIT),
            NativeEventLoopDirective::EXIT
        );
    }
}
