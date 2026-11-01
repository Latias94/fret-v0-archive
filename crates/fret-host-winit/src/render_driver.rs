//! Native host adapter for the backend-neutral render coordinator.
//!
//! This module owns the host side of a [`fret_render::SurfaceTargetLease`].  It never names a
//! concrete renderer and it does not release a native target until the coordinator has produced an
//! exact release acknowledgement.

use std::fmt::Debug;
use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll};

use fret_render::{
    BackendFailure, BindError, MetricsUpdateOutcome, PresentationOutcome, PresentationTicket,
    ReadyRenderBootstrap, RenderBackend, RenderBackendBootstrap, RenderBackendBootstrapPending,
    RenderBootstrapError, RenderBootstrapStartError, RenderCoordinator, RenderError, RenderFrame,
    SurfaceClockTick, SurfaceMetrics, SurfaceMetricsUpdate, SurfaceRecoveryAction,
    SurfaceReleaseAck, SurfaceReleaseDeadline, SurfaceReleaseDisposition, SurfaceReleaseFailure,
    SurfaceReleaseStartError, SurfaceTargetError, SurfaceTargetOwner, begin_backend_bootstrap,
};

/// Errors returned by the native render adapter.
#[derive(Debug)]
pub enum NativeRenderError<E: Debug> {
    Target(SurfaceTargetError),
    BindBackend {
        failure: BackendFailure,
        error: E,
    },
    BindFatal {
        coordinates: fret_render::SurfaceCoordinates,
        action: SurfaceRecoveryAction,
        error: E,
    },
    BindPanicked {
        coordinates: fret_render::SurfaceCoordinates,
        action: SurfaceRecoveryAction,
    },
    BindInvariant,
    Metrics {
        update: SurfaceMetricsUpdate,
        error: RenderError<E>,
    },
    Render(RenderError<E>),
    ReleaseStart(SurfaceReleaseStartError<E>),
    ReleaseStartRejected(fret_render::SurfaceReleaseStartRejection),
    Release(SurfaceReleaseFailure<E>),
    ReleaseAcknowledgement(fret_render::ReleaseAckRejected),
    InvalidState(&'static str),
}

type NativeRenderBindFailure<E> = Box<(SurfaceTargetOwner, NativeRenderError<E>)>;

/// Start failure for a native asynchronous renderer bootstrap.
///
/// The target is returned together with the exact render-contract error.  A caller may retain the
/// whole value for recovery; dropping it is fail-closed because the lease contained by the error
/// keeps the target binding retained when the backend crossed an unknown boundary.
#[doc(hidden)]
pub struct NativeRenderBootstrapStartFailure<E: Debug> {
    target: SurfaceTargetOwner,
    error: RenderBootstrapStartError<E>,
}

impl<E: Debug> std::fmt::Debug for NativeRenderBootstrapStartFailure<E> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("NativeRenderBootstrapStartFailure")
            .field("target", &self.target.target())
            .field("target_generation", &self.target.target_generation())
            .field("error", &self.error)
            .finish()
    }
}

impl<E: Debug> NativeRenderBootstrapStartFailure<E> {
    #[doc(hidden)]
    pub fn target(&self) -> &SurfaceTargetOwner {
        &self.target
    }

    #[doc(hidden)]
    pub fn error(&self) -> &RenderBootstrapStartError<E> {
        &self.error
    }

    #[doc(hidden)]
    pub fn into_parts(self) -> (SurfaceTargetOwner, RenderBootstrapStartError<E>) {
        (self.target, self.error)
    }

    /// Reclaim a target when the backend rejected before crossing an irreversible boundary.
    ///
    /// A target-thread or backend panic remains recovery-only and is returned unchanged.
    #[doc(hidden)]
    pub fn try_reclaim(self) -> Result<SurfaceTargetOwner, Box<Self>> {
        let Self { mut target, error } = self;
        match error {
            RenderBootstrapStartError::Lease(_) => Ok(target),
            RenderBootstrapStartError::Target { error: _, lease } => {
                match target.abort_unaccepted_lease(lease) {
                    Ok(()) => Ok(target),
                    Err(rejected) => Err(Box::new(Self {
                        target,
                        error: RenderBootstrapStartError::Target {
                            error: rejected.error,
                            lease: rejected.lease,
                        },
                    })),
                }
            }
            RenderBootstrapStartError::Backend { error, lease } => {
                match target.abort_unaccepted_lease(lease) {
                    Ok(()) => Ok(target),
                    Err(rejected) => Err(Box::new(Self {
                        target,
                        error: RenderBootstrapStartError::Backend {
                            error,
                            lease: rejected.lease,
                        },
                    })),
                }
            }
            RenderBootstrapStartError::Panicked { .. } => Err(Box::new(Self { target, error })),
        }
    }
}

/// Failure after a native asynchronous renderer bootstrap has started.
#[derive(Debug)]
#[doc(hidden)]
pub enum NativeRenderBootstrapFailureKind<BE: Debug, RE: Debug> {
    Bootstrap(RenderBootstrapError<BE>),
    Bind(NativeRenderError<RE>),
}

/// Exact target custody accompanying a failed native renderer bootstrap.
#[doc(hidden)]
pub struct NativeRenderBootstrapFailure<BE: Debug, RE: Debug> {
    target: Option<SurfaceTargetOwner>,
    error: NativeRenderBootstrapFailureKind<BE, RE>,
}

impl<BE: Debug, RE: Debug> std::fmt::Debug for NativeRenderBootstrapFailure<BE, RE> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("NativeRenderBootstrapFailure")
            .field(
                "target",
                &self.target.as_ref().map(SurfaceTargetOwner::target),
            )
            .field(
                "target_generation",
                &self
                    .target
                    .as_ref()
                    .map(SurfaceTargetOwner::target_generation),
            )
            .field("error", &self.error)
            .finish()
    }
}

impl<BE: Debug, RE: Debug> NativeRenderBootstrapFailure<BE, RE> {
    #[doc(hidden)]
    pub fn target(&self) -> Option<&SurfaceTargetOwner> {
        self.target.as_ref()
    }

    #[doc(hidden)]
    pub fn error(&self) -> &NativeRenderBootstrapFailureKind<BE, RE> {
        &self.error
    }

    #[doc(hidden)]
    pub fn into_parts(
        self,
    ) -> (
        Option<SurfaceTargetOwner>,
        NativeRenderBootstrapFailureKind<BE, RE>,
    ) {
        (self.target, self.error)
    }

    /// Reclaim a target after a reversible bootstrap rejection.
    #[doc(hidden)]
    pub fn try_reclaim(self) -> Result<SurfaceTargetOwner, Box<Self>> {
        let Self { target, error } = self;
        let Some(mut target) = target else {
            return Err(Box::new(Self {
                target: None,
                error,
            }));
        };

        match error {
            NativeRenderBootstrapFailureKind::Bootstrap(RenderBootstrapError::Backend {
                error,
                lease,
            }) => match target.abort_unaccepted_lease(lease) {
                Ok(()) => Ok(target),
                Err(rejected) => Err(Box::new(Self {
                    target: Some(target),
                    error: NativeRenderBootstrapFailureKind::Bootstrap(
                        RenderBootstrapError::Backend {
                            error,
                            lease: rejected.lease,
                        },
                    ),
                })),
            },
            NativeRenderBootstrapFailureKind::Bootstrap(error) => Err(Box::new(Self {
                target: Some(target),
                error: NativeRenderBootstrapFailureKind::Bootstrap(error),
            })),
            NativeRenderBootstrapFailureKind::Bind(error) => {
                if target.coordinates().is_err() {
                    Ok(target)
                } else {
                    Err(Box::new(Self {
                        target: Some(target),
                        error: NativeRenderBootstrapFailureKind::Bind(error),
                    }))
                }
            }
        }
    }
}

/// A pending native bootstrap retaining the target owner and exact renderer lease together.
#[doc(hidden)]
pub struct PendingNativeRenderBootstrap<T>
where
    T: RenderBackendBootstrap,
    T::Future: Future<Output = Result<T::Backend, T::Error>> + 'static,
{
    target: Option<SurfaceTargetOwner>,
    pending: Option<RenderBackendBootstrapPending<T>>,
    coordinates: fret_render::SurfaceCoordinates,
    action: SurfaceRecoveryAction,
}

impl<T> std::fmt::Debug for PendingNativeRenderBootstrap<T>
where
    T: RenderBackendBootstrap,
    T::Future: Future<Output = Result<T::Backend, T::Error>> + 'static,
{
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PendingNativeRenderBootstrap")
            .field("coordinates", &self.coordinates)
            .field("action", &self.action)
            .field("target_present", &self.target.is_some())
            .field("pending_present", &self.pending.is_some())
            .finish()
    }
}

impl<T> PendingNativeRenderBootstrap<T>
where
    T: RenderBackendBootstrap,
    T::Future: Future<Output = Result<T::Backend, T::Error>> + 'static,
{
    #[doc(hidden)]
    pub const fn coordinates(&self) -> fret_render::SurfaceCoordinates {
        self.coordinates
    }

    #[doc(hidden)]
    pub const fn recovery_action(&self) -> SurfaceRecoveryAction {
        self.action
    }
}

impl<T> Future for PendingNativeRenderBootstrap<T>
where
    T: RenderBackendBootstrap,
    T::Future: Future<Output = Result<T::Backend, T::Error>> + 'static,
    T::Error: Debug,
    <T::Backend as RenderBackend>::Error: Debug,
{
    type Output = Result<
        NativeRenderDriver<T::Backend>,
        NativeRenderBootstrapFailure<T::Error, <T::Backend as RenderBackend>::Error>,
    >;

    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        // SAFETY: the `pending` future is never moved while it is pinned; it is only polled in
        // place and later dropped through its owning `Option`.
        let this = unsafe { self.get_unchecked_mut() };
        let Some(pending) = this.pending.as_mut() else {
            return Poll::Ready(Err(NativeRenderBootstrapFailure {
                target: this.target.take(),
                error: NativeRenderBootstrapFailureKind::Bootstrap(
                    RenderBootstrapError::Invariant {
                        coordinates: this.coordinates,
                        action: this.action,
                    },
                ),
            }));
        };

        // SAFETY: the pending wrapper owns the pinned future and does not move it during this
        // poll.  The wrapper itself is pinned by the caller.
        match unsafe { Pin::new_unchecked(pending) }.poll(context) {
            Poll::Pending => Poll::Pending,
            Poll::Ready(Err(error)) => Poll::Ready(Err(NativeRenderBootstrapFailure {
                target: this.target.take(),
                error: NativeRenderBootstrapFailureKind::Bootstrap(error),
            })),
            Poll::Ready(Ok(ready)) => {
                let Some(target) = this.target.take() else {
                    return Poll::Ready(Err(NativeRenderBootstrapFailure {
                        target: None,
                        error: NativeRenderBootstrapFailureKind::Bootstrap(
                            RenderBootstrapError::Invariant {
                                coordinates: this.coordinates,
                                action: this.action,
                            },
                        ),
                    }));
                };
                match NativeRenderDriver::from_ready_bootstrap(target, ready) {
                    Ok(driver) => Poll::Ready(Ok(driver)),
                    Err(failure) => {
                        let (target, error) = *failure;
                        Poll::Ready(Err(NativeRenderBootstrapFailure {
                            target: Some(target),
                            error: NativeRenderBootstrapFailureKind::Bind(error),
                        }))
                    }
                }
            }
        }
    }
}

impl<T> Drop for PendingNativeRenderBootstrap<T>
where
    T: RenderBackendBootstrap,
    T::Future: Future<Output = Result<T::Backend, T::Error>> + 'static,
{
    fn drop(&mut self) {
        let Some(pending) = self.pending.take() else {
            return;
        };
        // The render contract intentionally retains the target if a pending future's destructor
        // panics.  Catching here prevents a host event-loop unwind from dropping the target value
        // as if the bootstrap had completed cleanly.
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(pending)));
    }
}

/// Host-owned render target and injected backend coordinator.
pub struct NativeRenderDriver<B: RenderBackend> {
    target: SurfaceTargetOwner,
    coordinator: RenderCoordinator<B>,
    pending_release_start: Option<fret_render::SurfaceReleaseTicket>,
    release_disposition: Option<SurfaceReleaseDisposition>,
    release_started: bool,
    release_complete: bool,
}

impl<B: RenderBackend> std::fmt::Debug for NativeRenderDriver<B> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("NativeRenderDriver")
            .field("target", &self.target.target())
            .field("target_generation", &self.target.target_generation())
            .field("bound", &self.is_bound())
            .field("release_started", &self.release_started)
            .field("release_complete", &self.release_complete)
            .finish()
    }
}

impl<B: RenderBackend> NativeRenderDriver<B> {
    /// Create a driver around a real winit Window (or another native target implementing raw
    /// window/display handles).
    pub fn new<T>(target: T, metrics: SurfaceMetrics, backend: B) -> Self
    where
        T: raw_window_handle::HasWindowHandle + raw_window_handle::HasDisplayHandle + 'static,
    {
        Self::from_target(
            SurfaceTargetOwner::new(
                target,
                metrics,
                SurfaceRecoveryAction::NativeSupervisedRestart,
            ),
            backend,
        )
    }

    /// Construct a headless target for a mock renderer or host contract test.
    #[doc(hidden)]
    pub fn new_opaque<T: 'static>(target: T, metrics: SurfaceMetrics, backend: B) -> Self {
        Self::from_target(
            SurfaceTargetOwner::new_opaque(
                target,
                metrics,
                SurfaceRecoveryAction::NativeSupervisedRestart,
            ),
            backend,
        )
    }

    /// Start an asynchronous backend bootstrap while retaining the native target owner.
    ///
    /// The returned future owns the target and the render-contract lease together.  It can be
    /// polled by the native event loop and later yields a [`NativeRenderDriver`] bound to the same
    /// target coordinates; no second target owner is created at completion.
    #[doc(hidden)]
    fn from_target(target: SurfaceTargetOwner, backend: B) -> Self {
        Self {
            target,
            coordinator: RenderCoordinator::new(backend),
            pending_release_start: None,
            release_disposition: None,
            release_started: false,
            release_complete: false,
        }
    }

    fn from_ready_bootstrap(
        mut target: SurfaceTargetOwner,
        ready: ReadyRenderBootstrap<B>,
    ) -> Result<Self, NativeRenderBindFailure<B::Error>> {
        let result = target.with_target_thread(|token| ready.bind(&token));
        match result {
            Ok(Ok(coordinator)) => Ok(Self {
                target,
                coordinator,
                pending_release_start: None,
                release_disposition: None,
                release_started: false,
                release_complete: false,
            }),
            Ok(Err(BindError::AlreadyBound(lease))) => {
                let error = match abort_bind_lease::<B::Error>(&mut target, lease) {
                    Ok(()) => NativeRenderError::BindInvariant,
                    Err(error) => error,
                };
                Err(Box::new((target, error)))
            }
            Ok(Err(BindError::Target(error, lease))) => {
                let result = abort_bind_lease::<B::Error>(&mut target, lease);
                Err(Box::new((
                    target,
                    match result {
                        Ok(()) => NativeRenderError::Target(error),
                        Err(_) => NativeRenderError::BindInvariant,
                    },
                )))
            }
            Ok(Err(BindError::Backend(rejected))) => {
                let fret_render::BindingRejected {
                    failure,
                    error,
                    lease,
                } = rejected;
                let result = abort_bind_lease::<B::Error>(&mut target, lease);
                Err(Box::new((
                    target,
                    match result {
                        Ok(()) => NativeRenderError::BindBackend { failure, error },
                        Err(_) => {
                            std::mem::forget(error);
                            NativeRenderError::BindInvariant
                        }
                    },
                )))
            }
            Ok(Err(BindError::BackendFatal {
                coordinates,
                action,
                error,
            })) => Err(Box::new((
                target,
                NativeRenderError::BindFatal {
                    coordinates,
                    action,
                    error,
                },
            ))),
            Ok(Err(BindError::BackendPanicked {
                coordinates,
                action,
            })) => Err(Box::new((
                target,
                NativeRenderError::BindPanicked {
                    coordinates,
                    action,
                },
            ))),
            Err(error) => Err(Box::new((target, NativeRenderError::Target(error)))),
        }
    }

    pub const fn target_id(&self) -> fret_render::SurfaceTargetId {
        self.target.target()
    }

    pub const fn target_generation(&self) -> fret_render::SurfaceTargetGeneration {
        self.target.target_generation()
    }

    pub const fn metrics(&self) -> SurfaceMetrics {
        self.target.metrics()
    }

    pub fn coordinates(&self) -> Result<fret_render::SurfaceCoordinates, SurfaceTargetError> {
        self.target.coordinates()
    }

    pub fn is_bound(&self) -> bool {
        self.coordinator.coordinates().is_some()
    }

    pub const fn release_complete(&self) -> bool {
        self.release_complete
    }

    pub const fn release_started(&self) -> bool {
        self.release_started
    }

    pub fn can_drop_target(&self) -> bool {
        self.target.coordinates().is_err()
    }

    /// Bind the injected backend on the host/event-loop thread.
    pub fn bind(&mut self) -> Result<(), NativeRenderError<B::Error>> {
        if self.release_started || self.release_complete || self.pending_release_start.is_some() {
            return Err(NativeRenderError::InvalidState(
                "cannot bind a target after release begins",
            ));
        }
        let lease = self.target.lease().map_err(NativeRenderError::Target)?;
        self.bind_lease(lease)
    }

    /// Rebind the same logical target after an acknowledged [`SurfaceReleaseDisposition::Rebind`].
    ///
    /// The release acknowledgement is the capability boundary: before it arrives the old binding
    /// may still be using the target, so a new lease cannot be issued.  A failed rebind leaves the
    /// acknowledged release state intact and can be retried when the backend rejection is
    /// reversible.  Panics and invariant failures never reset the state or report a false bind.
    pub fn rebind(&mut self) -> Result<(), NativeRenderError<B::Error>> {
        if !self.release_complete
            || self.release_disposition != Some(SurfaceReleaseDisposition::Rebind)
        {
            return Err(NativeRenderError::InvalidState(
                "rebind requires an acknowledged Rebind release",
            ));
        }
        let lease = self.target.lease().map_err(NativeRenderError::Target)?;
        let result = self.bind_lease(lease);
        if result.is_ok() {
            self.release_disposition = None;
            self.release_started = false;
            self.release_complete = false;
        }
        result
    }

    fn bind_lease(
        &mut self,
        lease: fret_render::SurfaceTargetLease,
    ) -> Result<(), NativeRenderError<B::Error>> {
        let result = self
            .target
            .with_target_thread(|token| self.coordinator.bind(&token, lease));
        match result {
            Ok(Ok(())) => Ok(()),
            Ok(Err(BindError::AlreadyBound(lease))) => {
                self.abort_rejected_bind_lease(lease)?;
                Err(NativeRenderError::BindInvariant)
            }
            Ok(Err(BindError::Target(error, lease))) => {
                self.abort_rejected_bind_lease(lease)?;
                Err(NativeRenderError::Target(error))
            }
            Ok(Err(BindError::Backend(rejected))) => {
                let fret_render::BindingRejected {
                    failure,
                    error,
                    lease,
                } = rejected;
                if let Err(abort) = self.target.abort_unaccepted_lease(lease) {
                    std::mem::forget(error);
                    std::mem::forget(abort);
                    return Err(NativeRenderError::BindInvariant);
                }
                Err(NativeRenderError::BindBackend { failure, error })
            }
            Ok(Err(BindError::BackendFatal {
                coordinates,
                action,
                error,
            })) => Err(NativeRenderError::BindFatal {
                coordinates,
                action,
                error,
            }),
            Ok(Err(BindError::BackendPanicked {
                coordinates,
                action,
            })) => Err(NativeRenderError::BindPanicked {
                coordinates,
                action,
            }),
            Err(error) => Err(NativeRenderError::Target(error)),
        }
    }

    fn abort_rejected_bind_lease(
        &mut self,
        lease: fret_render::SurfaceTargetLease,
    ) -> Result<(), NativeRenderError<B::Error>> {
        abort_bind_lease(&mut self.target, lease)
    }

    /// Apply one host-assigned metrics revision to the bound backend.
    pub fn update_metrics(
        &mut self,
        metrics: SurfaceMetrics,
    ) -> Result<MetricsUpdateOutcome, NativeRenderError<B::Error>> {
        if self.release_started || self.release_complete || self.pending_release_start.is_some() {
            return Err(NativeRenderError::InvalidState(
                "cannot update metrics after release begins",
            ));
        }
        let accepted = self
            .target
            .accept_metrics(metrics)
            .map_err(NativeRenderError::Target)?;
        let MetricsUpdateOutcome::Applied(update) = accepted else {
            return Ok(accepted);
        };
        let result = self
            .target
            .with_target_thread(|token| self.coordinator.update_metrics(&token, update));
        match result {
            Ok(Ok(())) => Ok(MetricsUpdateOutcome::Applied(update)),
            Ok(Err(error)) => Err(NativeRenderError::Metrics { update, error }),
            Err(error) => Err(NativeRenderError::Target(error)),
        }
    }

    /// Admit normal work before borrowing UI services or moving presentation custody.
    pub fn check_health(&mut self) -> Result<(), NativeRenderError<B::Error>> {
        if self.release_started || self.release_complete || self.pending_release_start.is_some() {
            return Err(NativeRenderError::InvalidState(
                "normal work is closed after release begins",
            ));
        }
        self.coordinator
            .check_health()
            .map_err(NativeRenderError::Render)
    }

    /// Render one frame and return the exact move-only presentation ticket.
    pub fn render(
        &mut self,
        frame: RenderFrame<'_>,
    ) -> Result<PresentationTicket, NativeRenderError<B::Error>> {
        if self.release_started || self.release_complete || self.pending_release_start.is_some() {
            return Err(NativeRenderError::InvalidState(
                "cannot render after release begins",
            ));
        }
        self.coordinator
            .render(frame)
            .map_err(NativeRenderError::Render)
    }

    /// Present one exact ticket previously returned by [`Self::render`].
    pub fn present(
        &mut self,
        ticket: PresentationTicket,
    ) -> Result<PresentationOutcome, NativeRenderError<B::Error>> {
        if self.release_started || self.release_complete {
            return Err(NativeRenderError::InvalidState(
                "cannot present after release begins",
            ));
        }
        self.coordinator
            .present(ticket)
            .map_err(NativeRenderError::Render)
    }

    /// Quarantine one exact pending presentation without running backend discard or Drop glue.
    pub fn quarantine_pending_presentation(
        &mut self,
        ticket: &PresentationTicket,
    ) -> Result<(), NativeRenderError<B::Error>> {
        self.coordinator
            .quarantine_pending_presentation(ticket)
            .map_err(NativeRenderError::Render)
    }

    /// Render and present one frame in one host turn.
    pub fn render_present(
        &mut self,
        frame: RenderFrame<'_>,
    ) -> Result<PresentationOutcome, NativeRenderError<B::Error>> {
        let ticket = self.render(frame)?;
        self.present(ticket)
    }

    /// Start an exact renderer release.  If the target is unbound, release is complete without
    /// manufacturing a fake acknowledgement; there is no backend surface to retain.
    pub fn begin_release(
        &mut self,
        disposition: SurfaceReleaseDisposition,
        deadline: SurfaceReleaseDeadline,
        now: SurfaceClockTick,
    ) -> Result<(), NativeRenderError<B::Error>> {
        if self.release_complete {
            return Err(NativeRenderError::InvalidState(
                "target release has already completed",
            ));
        }
        if self.release_started || self.pending_release_start.is_some() {
            return Err(NativeRenderError::InvalidState(
                "target release has already started",
            ));
        }
        if !self.is_bound() {
            if !self.can_drop_target() {
                return Err(NativeRenderError::InvalidState(
                    "an unavailable binding cannot be released without backend acknowledgement",
                ));
            }
            if disposition == SurfaceReleaseDisposition::CloseTarget {
                self.target
                    .close_unbound()
                    .map_err(NativeRenderError::Target)?;
            }
            self.release_started = true;
            self.release_complete = true;
            self.release_disposition = Some(disposition);
            return Ok(());
        }
        let ticket = self
            .target
            .begin_release(disposition, deadline)
            .map_err(NativeRenderError::Target)?;
        self.start_release_ticket(ticket, now)
    }

    fn start_release_ticket(
        &mut self,
        ticket: fret_render::SurfaceReleaseTicket,
        now: SurfaceClockTick,
    ) -> Result<(), NativeRenderError<B::Error>> {
        let disposition = ticket.disposition();
        match self.coordinator.begin_release(ticket, now) {
            Ok(()) => {
                self.release_started = true;
                self.release_disposition = Some(disposition);
                Ok(())
            }
            Err(SurfaceReleaseStartError::Rejected(rejected)) => {
                let reason = rejected.reason;
                self.pending_release_start = Some(rejected.ticket);
                Err(NativeRenderError::ReleaseStartRejected(reason))
            }
            Err(error) => {
                self.release_started = true;
                Err(NativeRenderError::ReleaseStart(error))
            }
        }
    }

    /// Retry the original start ticket, poll release, and accept only the exact acknowledgement.
    pub fn poll_release(
        &mut self,
        now: SurfaceClockTick,
    ) -> Poll<Result<SurfaceReleaseDisposition, NativeRenderError<B::Error>>> {
        if self.release_complete {
            return Poll::Ready(Ok(self
                .release_disposition
                .unwrap_or(SurfaceReleaseDisposition::CloseTarget)));
        }
        if !self.is_bound() && !self.can_drop_target() {
            return Poll::Ready(Err(NativeRenderError::InvalidState(
                "a quarantined binding cannot produce a release acknowledgement",
            )));
        }
        if let Some(ticket) = self.pending_release_start.take() {
            match self.start_release_ticket(ticket, now) {
                Ok(()) => {}
                Err(NativeRenderError::ReleaseStartRejected(
                    fret_render::SurfaceReleaseStartRejection::PresentationPending,
                )) => return Poll::Pending,
                Err(error) => return Poll::Ready(Err(error)),
            }
        }
        if !self.release_started {
            return Poll::Pending;
        }
        match self.coordinator.poll_release(now) {
            Poll::Pending => Poll::Pending,
            Poll::Ready(Ok(ack)) => match self.target.accept_release_ack(ack) {
                Ok(disposition) => {
                    self.release_complete = true;
                    Poll::Ready(Ok(disposition))
                }
                Err(error) => Poll::Ready(Err(NativeRenderError::ReleaseAcknowledgement(error))),
            },
            Poll::Ready(Err(error)) => Poll::Ready(Err(NativeRenderError::Release(error))),
        }
    }

    /// Expose backend service ports without exposing a concrete backend type.
    pub fn services(&mut self) -> &mut dyn fret_render::RenderServicePort {
        self.coordinator.services()
    }

    /// Return the target only after an exact renderer acknowledgement was accepted.
    pub fn into_target(self) -> Result<SurfaceTargetOwner, Box<Self>> {
        if self.release_complete {
            Ok(self.target)
        } else {
            Err(Box::new(self))
        }
    }
}

fn abort_bind_lease<E: Debug>(
    target: &mut SurfaceTargetOwner,
    lease: fret_render::SurfaceTargetLease,
) -> Result<(), NativeRenderError<E>> {
    match target.abort_unaccepted_lease(lease) {
        Ok(()) => Ok(()),
        Err(rejected) => {
            std::mem::forget(rejected);
            Err(NativeRenderError::BindInvariant)
        }
    }
}

/// Begin a native bootstrap around a real target.
#[doc(hidden)]
pub fn begin_native_render_bootstrap<T, S>(
    target: T,
    metrics: SurfaceMetrics,
    bootstrap: &mut S,
) -> Result<PendingNativeRenderBootstrap<S>, Box<NativeRenderBootstrapStartFailure<S::Error>>>
where
    T: raw_window_handle::HasWindowHandle + raw_window_handle::HasDisplayHandle + 'static,
    S: RenderBackendBootstrap,
    S::Future: Future<Output = Result<S::Backend, S::Error>> + 'static,
{
    begin_native_render_bootstrap_with_owner(
        SurfaceTargetOwner::new(
            target,
            metrics,
            SurfaceRecoveryAction::NativeSupervisedRestart,
        ),
        bootstrap,
    )
}

/// Begin a native bootstrap around a headless/mock target.
#[doc(hidden)]
pub fn begin_native_render_bootstrap_opaque<T, S>(
    target: T,
    metrics: SurfaceMetrics,
    bootstrap: &mut S,
) -> Result<PendingNativeRenderBootstrap<S>, Box<NativeRenderBootstrapStartFailure<S::Error>>>
where
    T: 'static,
    S: RenderBackendBootstrap,
    S::Future: Future<Output = Result<S::Backend, S::Error>> + 'static,
{
    begin_native_render_bootstrap_with_owner(
        SurfaceTargetOwner::new_opaque(
            target,
            metrics,
            SurfaceRecoveryAction::NativeSupervisedRestart,
        ),
        bootstrap,
    )
}

fn begin_native_render_bootstrap_with_owner<S>(
    mut target: SurfaceTargetOwner,
    bootstrap: &mut S,
) -> Result<PendingNativeRenderBootstrap<S>, Box<NativeRenderBootstrapStartFailure<S::Error>>>
where
    S: RenderBackendBootstrap,
    S::Future: Future<Output = Result<S::Backend, S::Error>> + 'static,
{
    match begin_backend_bootstrap(&mut target, bootstrap) {
        Ok(pending) => {
            let coordinates = pending.coordinates();
            let action = pending.recovery_action();
            Ok(PendingNativeRenderBootstrap {
                target: Some(target),
                pending: Some(pending),
                coordinates,
                action,
            })
        }
        Err(error) => Err(Box::new(NativeRenderBootstrapStartFailure {
            target,
            error,
        })),
    }
}

#[allow(dead_code)]
fn _assert_ack_is_code_free(ack: &SurfaceReleaseAck) {
    let _ = ack.coordinates();
}
