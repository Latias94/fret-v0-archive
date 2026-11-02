use std::future::Future;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::pin::Pin;
use std::task::{Context, Poll};
use std::{sync::Arc, time::Duration};

use fret_core::AppWindowId;

use crate::ExecCapabilities;
use crate::effect::Effect;
#[cfg(feature = "legacy-model")]
use crate::model::ModelStore;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DispatchPriority {
    Low,
    Normal,
    High,
}

/// Maximum number of Entity Task completions and Entity source events processed by one runtime
/// async boundary.
pub const ASYNC_WORK_CALLBACK_BUDGET: usize = 1024;

/// Maximum fixed-point iterations performed by one runtime async boundary.
pub const ASYNC_WORK_ITERATION_LIMIT: usize = 8;

/// Observable outcome of one bounded runtime async boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum AsyncWorkState {
    Idle,
    Progress,
    Yielded,
    RestartRequired,
}

/// Counts of bounded Entity-owned async work processed by one driver boundary.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AsyncWorkCounts {
    task_completions: usize,
    source_events: usize,
    maintenance_passes: usize,
}

impl AsyncWorkCounts {
    pub const fn task_completions(&self) -> usize {
        self.task_completions
    }

    pub const fn source_events(&self) -> usize {
        self.source_events
    }

    pub const fn maintenance_passes(&self) -> usize {
        self.maintenance_passes
    }

    pub const fn callbacks(&self) -> usize {
        self.task_completions + self.source_events
    }

    pub(crate) fn record_task_completions(&mut self, count: usize) {
        self.task_completions = self.task_completions.saturating_add(count);
    }

    pub(crate) fn record_source_events(&mut self, count: usize) {
        self.source_events = self.source_events.saturating_add(count);
    }

    pub(crate) fn record_maintenance_pass(&mut self) {
        self.maintenance_passes = self.maintenance_passes.saturating_add(1);
    }
}

/// Result returned by [`crate::Application::poll_async_work`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[must_use = "a Yielded async boundary requires the host to schedule one coalesced follow-up poll"]
pub struct AsyncWorkPoll {
    state: AsyncWorkState,
    counts: AsyncWorkCounts,
    iterations: usize,
}

impl AsyncWorkPoll {
    pub const fn state(&self) -> AsyncWorkState {
        self.state
    }

    pub const fn counts(&self) -> AsyncWorkCounts {
        self.counts
    }

    pub const fn iterations(&self) -> usize {
        self.iterations
    }

    /// True when the host must schedule one coalesced follow-up boundary to drain bounded work.
    pub const fn needs_repoll(&self) -> bool {
        matches!(self.state, AsyncWorkState::Yielded)
    }

    pub const fn made_progress(&self) -> bool {
        !matches!(self.state, AsyncWorkState::Idle)
    }

    pub(crate) const fn new(
        state: AsyncWorkState,
        counts: AsyncWorkCounts,
        iterations: usize,
    ) -> Self {
        Self {
            state,
            counts,
            iterations,
        }
    }
}

pub type Runnable = Box<dyn FnOnce() + Send + 'static>;

/// Opaque sendable driver signed by an owner-bound runtime lifecycle.
///
/// The constructor is crate-private so arbitrary futures cannot enter the managed executor lane.
#[must_use = "submit the managed driver or drop it to acknowledge owner-bound termination"]
pub struct SendDriver {
    inner: Pin<Box<dyn Future<Output = ()> + Send + 'static>>,
}

impl SendDriver {
    pub(crate) fn new(future: impl Future<Output = ()> + Send + 'static) -> Self {
        Self {
            inner: Box::pin(future),
        }
    }

    /// Poll one driver after its runtime Task has already requested cancellation.
    ///
    /// Transactional authoring uses this only before executor submission. A conforming
    /// owner-bound Task driver must synchronously destroy its unstarted factory and acknowledge
    /// cancellation at this boundary, so returning `Pending` is an accounting failure rather
    /// than an invitation to retain a local driver outside the executor.
    pub(crate) fn acknowledge_cancelled_before_submission(mut self) -> bool {
        let waker = std::task::Waker::noop();
        let mut cx = Context::from_waker(waker);
        matches!(self.inner.as_mut().poll(&mut cx), Poll::Ready(()))
    }
}

impl Future for SendDriver {
    type Output = ();

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        self.inner.as_mut().poll(cx)
    }
}

/// Opaque thread-local driver signed by an owner-bound runtime lifecycle.
#[must_use = "submit the managed driver or drop it to acknowledge owner-bound termination"]
pub struct LocalDriver {
    inner: Pin<Box<dyn Future<Output = ()> + 'static>>,
}

impl LocalDriver {
    pub(crate) fn new(future: impl Future<Output = ()> + 'static) -> Self {
        Self {
            inner: Box::pin(future),
        }
    }
}

impl Future for LocalDriver {
    type Output = ();

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        self.inner.as_mut().poll(cx)
    }
}

/// Sole quiescence receipt for one managed-executor close generation.
///
/// Like every Rust `Future`, forward progress requires polling with a conforming task `Waker` whose
/// notification path does not panic. Panic isolation can prevent a broken Waker from unwinding
/// through cleanup, but no Future can manufacture a replacement scheduler notification afterward.
pub type FutureDrain =
    Pin<Box<dyn Future<Output = Result<(), FutureDriverFailure>> + Send + 'static>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FutureSpawnRejectReason {
    Closed,
    Unsupported,
    Unavailable,
}

impl std::fmt::Display for FutureSpawnRejectReason {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Closed => formatter.write_str("submission is closed"),
            Self::Unsupported => formatter.write_str("this driver kind is unsupported"),
            Self::Unavailable => formatter.write_str("the executor is unavailable"),
        }
    }
}

#[must_use = "a rejected spawn retains the driver; explicitly drop it or submit it elsewhere"]
pub struct FutureSpawnRejected<F> {
    reason: FutureSpawnRejectReason,
    driver: F,
}

impl<F> FutureSpawnRejected<F> {
    pub fn new(reason: FutureSpawnRejectReason, driver: F) -> Self {
        Self { reason, driver }
    }

    pub fn reason(&self) -> FutureSpawnRejectReason {
        self.reason
    }

    pub fn into_driver(self) -> F {
        self.driver
    }
}

impl<F> std::fmt::Debug for FutureSpawnRejected<F> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("FutureSpawnRejected")
            .field("reason", &self.reason)
            .field("driver", &"<retained>")
            .finish()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FutureDriverFailure {
    Panicked,
    UnexpectedCancellationObservedWhileOpen,
    DrainUnsupported,
}

impl std::fmt::Display for FutureDriverFailure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Panicked => formatter.write_str("an executor driver panicked"),
            Self::UnexpectedCancellationObservedWhileOpen => {
                formatter.write_str("a driver cancellation was observed while submission was open")
            }
            Self::DrainUnsupported => {
                formatter.write_str("this executor cannot prove driver drain")
            }
        }
    }
}

impl std::error::Error for FutureDriverFailure {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FutureDrainClaimed;

impl std::fmt::Display for FutureDrainClaimed {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("the executor drain already has an active receipt")
    }
}

impl std::error::Error for FutureDrainClaimed {}

type SubmitSendDriver = Box<dyn FnOnce(SendDriver) + Send + 'static>;
type AbandonSendReservation = Box<dyn FnOnce() + Send + 'static>;
type SubmitLocalDriver = Box<dyn FnOnce(LocalDriver) + 'static>;
type AbandonLocalReservation = Box<dyn FnOnce() + 'static>;

/// One executor reservation whose eventual driver submission cannot be rejected.
///
/// This capability lets transactional runtime code reserve executor capacity before it installs
/// an external source. Dropping an unused permit releases the reservation.
#[must_use = "submit one managed driver or release the reserved executor slot"]
pub struct SendDriverPermit {
    submit: Option<SubmitSendDriver>,
    abandon: Option<AbandonSendReservation>,
}

impl SendDriverPermit {
    /// Construct a process-lifetime executor reservation.
    ///
    /// # Safety
    ///
    /// `submit` must accept exactly one driver without failure or panic, including after executor
    /// admission closes, and `abandon` must release the same reservation exactly once. Both
    /// closures and everything they retain must stay outside patch domains.
    #[doc(hidden)]
    pub unsafe fn new(
        submit: impl FnOnce(SendDriver) + Send + 'static,
        abandon: impl FnOnce() + Send + 'static,
    ) -> Self {
        Self {
            submit: Some(Box::new(submit)),
            abandon: Some(Box::new(abandon)),
        }
    }

    pub fn submit(mut self, driver: SendDriver) {
        let submit = self
            .submit
            .take()
            .expect("a driver permit can submit exactly one driver");
        self.abandon.take();
        submit(driver);
    }
}

impl std::fmt::Debug for SendDriverPermit {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SendDriverPermit")
            .field("active", &self.submit.is_some())
            .finish()
    }
}

impl Drop for SendDriverPermit {
    fn drop(&mut self) {
        self.submit.take();
        let Some(abandon) = self.abandon.take() else {
            return;
        };
        if let Err(panic) = catch_unwind(AssertUnwindSafe(abandon)) {
            let _ = crate::task::dispose_panic_payload(panic);
        }
    }
}

/// One main-thread executor reservation whose eventual local driver submission cannot be rejected.
///
/// This is the local counterpart to [`SendDriverPermit`]. It is intentionally `!Send`: browser and
/// native event-loop registrations may retain thread-affine target handles in their unregister
/// driver.
#[must_use = "submit one managed local driver or release the reserved executor slot"]
pub struct LocalDriverPermit {
    submit: Option<SubmitLocalDriver>,
    abandon: Option<AbandonLocalReservation>,
    _not_send: std::marker::PhantomData<std::rc::Rc<()>>,
}

impl LocalDriverPermit {
    /// Construct a process-lifetime local executor reservation.
    ///
    /// # Safety
    ///
    /// `submit` must accept exactly one local driver without failure or panic, including after
    /// executor admission closes, and `abandon` must release the same reservation exactly once.
    /// Both closures and everything they retain must stay outside patch domains and on the target
    /// thread selected by the executor implementation.
    #[doc(hidden)]
    pub unsafe fn new(
        submit: impl FnOnce(LocalDriver) + 'static,
        abandon: impl FnOnce() + 'static,
    ) -> Self {
        Self {
            submit: Some(Box::new(submit)),
            abandon: Some(Box::new(abandon)),
            _not_send: std::marker::PhantomData,
        }
    }

    pub fn submit(mut self, driver: LocalDriver) {
        let submit = self
            .submit
            .take()
            .expect("a local driver permit can submit exactly one driver");
        self.abandon.take();
        submit(driver);
    }
}

impl std::fmt::Debug for LocalDriverPermit {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("LocalDriverPermit")
            .field("active", &self.submit.is_some())
            .finish()
    }
}

impl Drop for LocalDriverPermit {
    fn drop(&mut self) {
        self.submit.take();
        let Some(abandon) = self.abandon.take() else {
            return;
        };
        if let Err(panic) = catch_unwind(AssertUnwindSafe(abandon)) {
            let _ = crate::task::dispose_panic_payload(panic);
        }
    }
}

/// Runtime-facing executor port for owner-bound drivers.
///
/// # Safety
///
/// Implementations are process-lifetime infrastructure. Accepted drivers must be polled or
/// dropped exactly once, and reservations must linearize with close. A successful drain receipt
/// must not resolve until every accepted driver and outstanding reservation has exited. An error
/// receipt is fail-closed: it provides no quiescence proof and the caller must restart or fully
/// reload instead of replacing code in process. Drain progress has the ordinary Rust Future
/// precondition that its task Waker's notification path does not panic.
pub unsafe trait FutureSpawner: Send + Sync + 'static {
    fn spawn_send(&self, driver: SendDriver) -> Result<(), FutureSpawnRejected<SendDriver>>;

    fn spawn_local(&self, driver: LocalDriver) -> Result<(), FutureSpawnRejected<LocalDriver>> {
        Err(FutureSpawnRejected::new(
            FutureSpawnRejectReason::Unsupported,
            driver,
        ))
    }

    /// Reserve infallible admission before installing an external side effect.
    fn reserve_send(&self) -> Result<SendDriverPermit, FutureSpawnRejectReason> {
        Err(FutureSpawnRejectReason::Unsupported)
    }

    /// Reserve infallible main-thread admission before installing a thread-affine external source.
    fn reserve_local(&self) -> Result<LocalDriverPermit, FutureSpawnRejectReason> {
        Err(FutureSpawnRejectReason::Unsupported)
    }

    /// Close admission and return the sole receipt for this drain generation.
    ///
    /// Only `Ok(())` from the receipt proves that every accepted driver and reservation exited.
    fn begin_close(&self) -> Result<FutureDrain, FutureDrainClaimed>;
}

pub type FutureSpawnerHandle = Arc<dyn FutureSpawner>;

/// Composition-root adapters for process-lifetime runtime infrastructure.
///
/// Ordinary application and component code receive an already-constructed Application and cannot
/// install, replace, or retrieve these capabilities.
#[doc(hidden)]
pub mod integration {
    use super::{DispatcherHandle, FutureSpawnerHandle};
    use crate::Application;

    /// Construct an Application with its sole dispatcher and managed executor already bound.
    ///
    /// Both ports and every scheduler wrapper they retain must remain outside patch domains. The
    /// constructor is intentionally namespaced away from ordinary authoring APIs; there is no
    /// corresponding late-install or getter capability.
    #[doc(hidden)]
    pub fn new_application_with_execution_ports(
        dispatcher: DispatcherHandle,
        spawner: FutureSpawnerHandle,
    ) -> Application {
        Application::new_with_execution_ports(dispatcher, spawner)
    }
}

/// Process-lifetime execution capabilities shared by every owner in one Application.
pub(crate) struct ApplicationExecutionPorts {
    dispatcher: DispatcherHandle,
    spawner: FutureSpawnerHandle,
}

impl ApplicationExecutionPorts {
    pub(crate) fn new(dispatcher: DispatcherHandle, spawner: FutureSpawnerHandle) -> Self {
        Self {
            dispatcher,
            spawner,
        }
    }

    pub(crate) fn dispatcher(&self) -> DispatcherHandle {
        self.dispatcher.clone()
    }

    pub(crate) fn spawner(&self) -> FutureSpawnerHandle {
        self.spawner.clone()
    }
}

/// Portable execution surface provided by the runner.
///
/// This is a semantic contract (ADRs 0184 and 0336). Implementations live in platform runners and
/// must:
///
/// - Preserve the main-thread mutation invariant (UI/runtime state is main-thread only).
/// - Keep the servicing thread/queue mapping stable for the lifetime of the process.
/// - Remain outside every patch domain; the implementation and its drop glue are process-lifetime
///   runtime code.
/// - Provide a `wake()` hint that advances the runner to the next driver boundary.
///
/// # Safety
///
/// An implementation is part of the process-lifetime runtime trust boundary. Its methods, queued
/// wrappers, wake targets, captured values, and drop glue must remain valid while patch-domain code
/// can be replaced. Once an owner-bound [`Runnable`] returns or is dropped, the implementation must
/// not execute or retain patch-domain code outside another registered runtime carrier. `wake` may
/// signal or reenter stable runner code, but it must not invoke patch-domain callbacks after the
/// runtime has published terminal acknowledgement. Any close or drain receipt built above this
/// trait must cover all implementation-owned wrappers and scheduler state that can still execute or
/// drop such code.
pub unsafe trait Dispatcher: Send + Sync + 'static {
    /// Schedule work to run on the UI/main thread.
    fn dispatch_on_main_thread(&self, task: Runnable);

    /// Schedule work to run off the UI thread where available.
    ///
    /// On constrained platforms (e.g. wasm without threads) this may be implemented as
    /// best-effort cooperative execution, but must still preserve the main-thread mutation
    /// invariant.
    fn dispatch_background(&self, task: Runnable, priority: DispatchPriority);

    /// Schedule delayed work.
    ///
    /// Implementations must share the same timer substrate/time base as effect timers to avoid
    /// split-brain scheduling (ADR 0184 / ADR 0034).
    fn dispatch_after(&self, delay: Duration, task: Runnable);

    /// Request that the runner reaches the next driver boundary promptly.
    ///
    /// Runners should coalesce repeated calls and may use `window` as a hint for multi-window
    /// implementations. Owner-bound drivers publish their terminal state before calling this
    /// method, so a synchronous or reentrant wake cannot consume the only notification too early.
    /// This method must not unwind. If a platform can no longer schedule a boundary, its
    /// process-lifetime host must publish the target's fatal/reload signal independently before it
    /// returns; a runtime catch boundary is only containment, never a delivery guarantee.
    fn wake(&self, window: Option<AppWindowId>);

    /// Execution capabilities exposed by this dispatcher implementation.
    fn exec_capabilities(&self) -> ExecCapabilities;
}

pub type DispatcherHandle = Arc<dyn Dispatcher>;

pub trait InboxDrainHost {
    fn request_redraw(&mut self, window: AppWindowId);
    fn push_effect(&mut self, effect: Effect);
    #[cfg(feature = "legacy-model")]
    fn models_mut(&mut self) -> &mut ModelStore;
}

pub trait InboxDrain: Send + Sync + 'static {
    fn drain(&self, host: &mut dyn InboxDrainHost, window: Option<AppWindowId>) -> bool;
}

#[derive(Default)]
pub struct InboxDrainRegistry {
    drainers: Vec<Arc<dyn InboxDrain>>,
}

impl InboxDrainRegistry {
    pub fn register(&mut self, drainer: Arc<dyn InboxDrain>) {
        self.drainers.push(drainer);
    }

    pub fn drain_all(&self, host: &mut dyn InboxDrainHost, window: Option<AppWindowId>) -> bool {
        let mut did_work = false;
        for drainer in &self.drainers {
            did_work |= drainer.drain(host, window);
        }
        did_work
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct TestHost {
        #[cfg(feature = "legacy-model")]
        models: ModelStore,
        redraws: Vec<AppWindowId>,
        effects: Vec<Effect>,
    }

    impl InboxDrainHost for TestHost {
        fn request_redraw(&mut self, window: AppWindowId) {
            self.redraws.push(window);
        }

        fn push_effect(&mut self, effect: Effect) {
            self.effects.push(effect);
        }

        #[cfg(feature = "legacy-model")]
        fn models_mut(&mut self) -> &mut ModelStore {
            &mut self.models
        }
    }

    #[test]
    fn inbox_drain_registry_invokes_drainers_and_reports_progress() {
        struct Drainer;
        impl InboxDrain for Drainer {
            fn drain(&self, _host: &mut dyn InboxDrainHost, _window: Option<AppWindowId>) -> bool {
                true
            }
        }

        let mut host = TestHost::default();
        let mut reg = InboxDrainRegistry::default();
        reg.register(Arc::new(Drainer));

        assert!(reg.drain_all(&mut host, None));
    }
}
