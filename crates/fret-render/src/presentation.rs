//! Backend-neutral rendering, presentation, and exact release acknowledgement.

use crate::{
    BorrowedSurfaceTarget, RenderFrame, SurfaceClockTick, SurfaceMetrics, SurfaceMetricsUpdate,
    SurfaceReleaseAck, SurfaceReleaseTicket, SurfaceTargetError, SurfaceTargetLease,
    TargetThreadToken,
};
use std::fmt::Debug;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::task::Poll;

/// Capabilities exposed by a backend without naming its concrete API.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RenderCapabilities {
    pub chunk_manifest: bool,
    pub external_images: bool,
    pub transparent_target: bool,
}

impl Default for RenderCapabilities {
    fn default() -> Self {
        Self {
            chunk_manifest: false,
            external_images: false,
            transparent_target: true,
        }
    }
}

/// Backend failure classification used to decide whether a fresh binding is required.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackendFailure {
    Transient,
    RebindRequired,
    Fatal,
}

/// Render-only classification for failures and explicit drawable occlusion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenderErrorDisposition {
    Failure(BackendFailure),
    /// No frame was prepared; the current binding remains available for retry or exact release.
    Occluded,
}

/// The only backend implementation seam owned by this crate.
///
/// # Safety
///
/// An implementation may inspect callback-scoped raw target handles only while creating its
/// concrete surface.  It must not place raw handles in errors or other values that can outlive the
/// corresponding [`SurfaceTargetLease`].  Returning `Poll::Ready(Ok(()))` from `poll_release`
/// certifies that every backend surface and raw-handle use for that binding has ended.
/// A nonfatal surface-creation error certifies that no surface or raw-target use is retained;
/// fatal creation errors retain their lease in quarantine instead of returning it for abort.
pub unsafe trait RenderBackend {
    type Surface;
    type PreparedFrame;
    type Error: Debug;

    fn capabilities(&self) -> RenderCapabilities;

    /// Admit normal preparation and submission against the backend's reported health.
    ///
    /// A fatal failure quarantines existing binding/prepared custody. Implementations must keep
    /// their resource services available for disposal even after rejecting normal work.
    /// A nonfatal failure must leave any prepared frame safe for `discard`: consuming presentation
    /// discards that exact frame before returning a nonfatal admission error.
    fn check_health(&mut self) -> Result<(), Self::Error>;

    /// Returns this backend's resource services, including while a surface is being released.
    ///
    /// UI owners must be able to release resources acquired from these services until their
    /// products have been disposed. Surface release/rebind does not discard that ownership or
    /// reset the resource namespace; release acknowledgement covers surface/raw-handle use only.
    fn services(&mut self) -> &mut dyn crate::RenderServicePort;

    fn create_surface(
        &mut self,
        target: &BorrowedSurfaceTarget<'_>,
        metrics: SurfaceMetrics,
    ) -> Result<Self::Surface, Self::Error>;

    fn update_metrics(
        &mut self,
        surface: &mut Self::Surface,
        update: SurfaceMetricsUpdate,
    ) -> Result<(), Self::Error>;

    fn render(
        &mut self,
        surface: &mut Self::Surface,
        frame: RenderFrame<'_>,
    ) -> Result<Self::PreparedFrame, Self::Error>;

    fn present(
        &mut self,
        surface: &mut Self::Surface,
        prepared: Self::PreparedFrame,
    ) -> Result<(), Self::Error>;

    fn discard(&mut self, prepared: Self::PreparedFrame);

    fn classify_error(&self, error: &Self::Error) -> BackendFailure;

    /// Classify an error returned by `render`, preserving ordinary failure handling by default.
    ///
    /// `Occluded` certifies that no prepared frame or presentation custody was acquired and the
    /// existing binding remains usable. Reported fatal failures must retain priority.
    fn classify_render_error(&self, error: &Self::Error) -> RenderErrorDisposition {
        RenderErrorDisposition::Failure(self.classify_error(error))
    }

    fn begin_release(&mut self, surface: &mut Self::Surface) -> Result<(), Self::Error>;

    fn poll_release(&mut self, surface: &mut Self::Surface) -> Poll<Result<(), Self::Error>>;
}

/// Opaque presentation capability.  It can only be consumed by the coordinator that issued it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PresentationIdentity {
    coordinates: crate::SurfaceCoordinates,
    metrics_revision: crate::SurfaceMetricsRevision,
    frame_id: crate::RenderFrameId,
    sequence: u64,
}

#[derive(Debug, PartialEq, Eq)]
pub struct PresentationTicket {
    identity: PresentationIdentity,
}

impl PresentationTicket {
    pub const fn coordinates(&self) -> crate::SurfaceCoordinates {
        self.identity.coordinates
    }

    pub const fn frame_id(&self) -> crate::RenderFrameId {
        self.identity.frame_id
    }

    pub const fn metrics_revision(&self) -> crate::SurfaceMetricsRevision {
        self.identity.metrics_revision
    }
}

/// Successful presentation outcome.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PresentationOutcome {
    pub frame_id: crate::RenderFrameId,
    pub metrics_revision: crate::SurfaceMetricsRevision,
}

#[derive(Debug)]
pub struct BindingRejected<E: Debug> {
    pub failure: BackendFailure,
    pub error: E,
    pub lease: SurfaceTargetLease,
}

#[derive(Debug)]
pub enum BindError<E: Debug> {
    AlreadyBound(SurfaceTargetLease),
    Target(SurfaceTargetError, SurfaceTargetLease),
    Backend(BindingRejected<E>),
    /// Fatal creation failure retains the lease because the backend may retain surface custody.
    BackendFatal {
        coordinates: crate::SurfaceCoordinates,
        action: crate::SurfaceRecoveryAction,
        error: E,
    },
    BackendPanicked {
        coordinates: crate::SurfaceCoordinates,
        action: crate::SurfaceRecoveryAction,
    },
}

#[derive(Debug)]
pub enum RenderError<E: Debug> {
    NoBinding,
    ReleasePending,
    PresentationPending,
    WrongPresentationTicket,
    StaleCoordinates,
    StaleFrame,
    MetricsMismatch,
    RebindRequired,
    Target(SurfaceTargetError),
    /// The drawable is explicitly occluded; no presentation ticket or prepared frame exists.
    Occluded {
        error: E,
    },
    Backend {
        failure: BackendFailure,
        error: E,
    },
    BackendPanicked {
        coordinates: crate::SurfaceCoordinates,
        action: crate::SurfaceRecoveryAction,
    },
}

#[derive(Debug)]
pub enum SurfaceReleaseFailure<E: Debug> {
    NoPendingRelease,
    TimedOut {
        coordinates: crate::SurfaceCoordinates,
        action: crate::SurfaceRecoveryAction,
    },
    Backend {
        coordinates: crate::SurfaceCoordinates,
        failure: BackendFailure,
        action: crate::SurfaceRecoveryAction,
        error: E,
    },
    BackendPanicked {
        coordinates: crate::SurfaceCoordinates,
        action: crate::SurfaceRecoveryAction,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceReleaseStartRejection {
    NoBinding,
    PresentationPending,
    ReleasePending,
    StaleCoordinates,
    StaleMetrics,
}

#[derive(Debug)]
pub struct SurfaceReleaseStartRejected {
    pub reason: SurfaceReleaseStartRejection,
    pub ticket: SurfaceReleaseTicket,
}

#[derive(Debug)]
pub enum SurfaceReleaseStartError<E: Debug> {
    Rejected(SurfaceReleaseStartRejected),
    TimedOut {
        coordinates: crate::SurfaceCoordinates,
        action: crate::SurfaceRecoveryAction,
    },
    Backend {
        coordinates: crate::SurfaceCoordinates,
        failure: BackendFailure,
        action: crate::SurfaceRecoveryAction,
        error: E,
    },
    BackendPanicked {
        coordinates: crate::SurfaceCoordinates,
        action: crate::SurfaceRecoveryAction,
    },
}

struct Binding<B: RenderBackend> {
    coordinates: crate::SurfaceCoordinates,
    metrics: SurfaceMetrics,
    surface: B::Surface,
    lease: SurfaceTargetLease,
    last_frame_id: Option<crate::RenderFrameId>,
    unavailable: bool,
}

struct PendingPresentation<B: RenderBackend> {
    identity: PresentationIdentity,
    prepared: B::PreparedFrame,
}

struct PendingRelease {
    ticket: SurfaceReleaseTicket,
}

#[allow(dead_code)]
struct Quarantined<B: RenderBackend> {
    surface: Option<B::Surface>,
    lease: Option<SurfaceTargetLease>,
    prepared: Option<B::PreparedFrame>,
}

/// Coordinates one logical target with one backend binding.
pub struct RenderCoordinator<B: RenderBackend> {
    backend: B,
    binding: Option<Binding<B>>,
    pending_presentation: Option<PendingPresentation<B>>,
    pending_release: Option<PendingRelease>,
    quarantined_count: usize,
    next_presentation_sequence: u64,
}

impl<B: RenderBackend> RenderCoordinator<B> {
    pub fn new(backend: B) -> Self {
        Self {
            backend,
            binding: None,
            pending_presentation: None,
            pending_release: None,
            quarantined_count: 0,
            next_presentation_sequence: 1,
        }
    }

    pub fn capabilities(&self) -> RenderCapabilities {
        self.backend.capabilities()
    }

    pub fn services(&mut self) -> &mut dyn crate::RenderServicePort {
        self.backend.services()
    }

    /// Check normal-work admission while retaining all binding and pending-frame custody.
    pub fn check_health(&mut self) -> Result<(), RenderError<B::Error>> {
        if self.binding.is_none() {
            return Err(RenderError::NoBinding);
        }
        match catch_unwind(AssertUnwindSafe(|| self.backend.check_health())) {
            Ok(Ok(())) => Ok(()),
            Ok(Err(error)) => Err(self.backend_error(error)),
            Err(_) => Err(self.backend_panicked()),
        }
    }

    pub fn coordinates(&self) -> Option<crate::SurfaceCoordinates> {
        self.binding.as_ref().map(|binding| binding.coordinates)
    }

    pub fn quarantined_count(&self) -> usize {
        self.quarantined_count
    }

    pub fn bind(
        &mut self,
        token: &TargetThreadToken<'_>,
        lease: SurfaceTargetLease,
    ) -> Result<(), BindError<B::Error>> {
        if self.binding.is_some() || self.pending_release.is_some() {
            return Err(BindError::AlreadyBound(lease));
        }
        let coordinates = lease.coordinates();
        let metrics = lease.metrics();
        let action = lease.recovery_action();
        let result = catch_unwind(AssertUnwindSafe(|| {
            // SAFETY: `RenderBackend` is an unsafe contract.  Its implementation promises that
            // callback-scoped handles remain dominated by the returned surface and this lease.
            unsafe {
                lease.with_raw_target(token, |target| {
                    self.backend.create_surface(&target, metrics)
                })
            }
        }));
        match result {
            Ok(Ok(Ok(surface))) => {
                self.binding = Some(Binding {
                    coordinates,
                    metrics,
                    surface,
                    lease,
                    last_frame_id: None,
                    unavailable: false,
                });
                Ok(())
            }
            Ok(Ok(Err(error))) => {
                match catch_unwind(AssertUnwindSafe(|| self.backend.classify_error(&error))) {
                    Ok(BackendFailure::Fatal) => {
                        self.quarantine(Quarantined {
                            surface: None,
                            lease: Some(lease),
                            prepared: None,
                        });
                        Err(BindError::BackendFatal {
                            coordinates,
                            action,
                            error,
                        })
                    }
                    Ok(failure) => Err(BindError::Backend(BindingRejected {
                        failure,
                        error,
                        lease,
                    })),
                    Err(_) => {
                        self.quarantine(Quarantined {
                            surface: None,
                            lease: Some(lease),
                            prepared: None,
                        });
                        Err(BindError::BackendPanicked {
                            coordinates,
                            action,
                        })
                    }
                }
            }
            Ok(Err(error)) => Err(BindError::Target(error, lease)),
            Err(_) => {
                self.quarantine(Quarantined {
                    surface: None,
                    lease: Some(lease),
                    prepared: None,
                });
                Err(BindError::BackendPanicked {
                    coordinates,
                    action,
                })
            }
        }
    }

    pub fn update_metrics(
        &mut self,
        token: &TargetThreadToken<'_>,
        update: SurfaceMetricsUpdate,
    ) -> Result<(), RenderError<B::Error>> {
        let binding = self.binding.as_ref().ok_or(RenderError::NoBinding)?;
        if self.pending_release.is_some() {
            return Err(RenderError::ReleasePending);
        }
        if binding.coordinates != update.coordinates() || binding.unavailable {
            return Err(RenderError::StaleCoordinates);
        }
        self.check_health()?;
        let binding = self.binding.as_mut().ok_or(RenderError::NoBinding)?;
        let result = catch_unwind(AssertUnwindSafe(|| {
            // SAFETY: the unsafe backend contract keeps any target-handle use dominated by the
            // existing surface and its lease; this callback only applies exact metrics.
            unsafe {
                binding.lease.with_raw_target(token, |_| {
                    self.backend.update_metrics(&mut binding.surface, update)
                })
            }
        }));
        match result {
            Ok(Ok(Ok(()))) => {
                binding.metrics = update.metrics();
                Ok(())
            }
            Ok(Ok(Err(error))) => Err(self.backend_error(error)),
            Ok(Err(error)) => Err(RenderError::Target(error)),
            Err(_) => Err(self.backend_panicked()),
        }
    }

    pub fn render(
        &mut self,
        frame: RenderFrame<'_>,
    ) -> Result<PresentationTicket, RenderError<B::Error>> {
        let binding = self.binding.as_ref().ok_or(RenderError::NoBinding)?;
        if self.pending_release.is_some() {
            return Err(RenderError::ReleasePending);
        }
        if self.pending_presentation.is_some() {
            return Err(RenderError::PresentationPending);
        }
        if binding.coordinates != frame.coordinates() {
            return Err(RenderError::StaleCoordinates);
        }
        if binding.metrics != frame.metrics() {
            return Err(RenderError::MetricsMismatch);
        }
        if binding
            .last_frame_id
            .is_some_and(|last_frame_id| frame.frame_id() <= last_frame_id)
        {
            return Err(RenderError::StaleFrame);
        }
        if binding.unavailable {
            return Err(RenderError::RebindRequired);
        }
        self.check_health()?;
        let binding = self.binding.as_mut().ok_or(RenderError::NoBinding)?;
        let result = catch_unwind(AssertUnwindSafe(|| {
            self.backend.render(&mut binding.surface, frame)
        }));
        match result {
            Ok(Ok(prepared)) => {
                binding.last_frame_id = Some(frame.frame_id());
                let sequence = self.next_presentation_sequence;
                self.next_presentation_sequence =
                    self.next_presentation_sequence.saturating_add(1).max(1);
                let identity = PresentationIdentity {
                    coordinates: binding.coordinates,
                    metrics_revision: frame.metrics_revision(),
                    frame_id: frame.frame_id(),
                    sequence,
                };
                self.pending_presentation = Some(PendingPresentation { identity, prepared });
                Ok(PresentationTicket { identity })
            }
            Ok(Err(error)) => Err(self.backend_render_error(error)),
            Err(_) => Err(self.backend_panicked()),
        }
    }

    /// Consume the exact ticket, presenting its frame or disposing nonfatal rejected work.
    /// Fatal health failures retain pending custody; nonfatal failures discard it so a later
    /// frame or exact release/rebind can proceed without an inaccessible pending ticket.
    pub fn present(
        &mut self,
        ticket: PresentationTicket,
    ) -> Result<PresentationOutcome, RenderError<B::Error>> {
        let pending = self
            .pending_presentation
            .as_ref()
            .ok_or(RenderError::WrongPresentationTicket)?;
        if pending.identity != ticket.identity {
            return Err(RenderError::WrongPresentationTicket);
        }
        if let Err(error) = self.check_health() {
            if matches!(
                &error,
                RenderError::Backend {
                    failure: BackendFailure::Transient | BackendFailure::RebindRequired,
                    ..
                }
            ) {
                // This consuming call cannot return its ticket. A nonfatal health rejection
                // authorizes normal discard, leaving retry or exact release/rebind available.
                self.discard_presentation(ticket)?;
            }
            return Err(error);
        }
        let pending = self
            .pending_presentation
            .take()
            .expect("pending presentation checked above");
        let binding = self.binding.as_mut().ok_or(RenderError::NoBinding)?;
        let result = catch_unwind(AssertUnwindSafe(|| {
            self.backend.present(&mut binding.surface, pending.prepared)
        }));
        match result {
            Ok(Ok(())) => Ok(PresentationOutcome {
                frame_id: ticket.identity.frame_id,
                metrics_revision: ticket.identity.metrics_revision,
            }),
            Ok(Err(error)) => Err(self.backend_error(error)),
            Err(_) => Err(self.backend_panicked()),
        }
    }

    pub fn discard_presentation(
        &mut self,
        ticket: PresentationTicket,
    ) -> Result<(), RenderError<B::Error>> {
        let pending = self
            .pending_presentation
            .as_ref()
            .ok_or(RenderError::WrongPresentationTicket)?;
        if pending.identity != ticket.identity {
            return Err(RenderError::WrongPresentationTicket);
        }
        let pending = self
            .pending_presentation
            .take()
            .expect("pending presentation checked above");
        let result = catch_unwind(AssertUnwindSafe(|| self.backend.discard(pending.prepared)));
        if result.is_err() {
            return Err(self.backend_panicked());
        }
        Ok(())
    }

    /// Quarantine one exact backend-prepared frame without invoking backend discard or Drop glue.
    ///
    /// This is the recovery-only counterpart to [`Self::discard_presentation`]. The caller retains
    /// the ticket value until this method returns, so a rejected or panicking outer lifecycle can
    /// still preserve the exact presentation authority. Success permanently detaches the current
    /// binding and retains its surface, lease, and prepared frame until process/page teardown.
    pub fn quarantine_pending_presentation(
        &mut self,
        ticket: &PresentationTicket,
    ) -> Result<(), RenderError<B::Error>> {
        let pending = self
            .pending_presentation
            .as_ref()
            .ok_or(RenderError::WrongPresentationTicket)?;
        if pending.identity != ticket.identity {
            return Err(RenderError::WrongPresentationTicket);
        }
        self.quarantine_current();
        Ok(())
    }

    /// Authenticate and start release within the ticket's original clock budget.
    /// Expiration quarantines the exact binding, including any prepared presentation.
    pub fn begin_release(
        &mut self,
        ticket: SurfaceReleaseTicket,
        now: SurfaceClockTick,
    ) -> Result<(), SurfaceReleaseStartError<B::Error>> {
        let Some(binding) = self.binding.as_ref() else {
            return Err(SurfaceReleaseStartError::Rejected(
                SurfaceReleaseStartRejected {
                    reason: SurfaceReleaseStartRejection::NoBinding,
                    ticket,
                },
            ));
        };
        if binding.coordinates != ticket.coordinates() {
            return Err(SurfaceReleaseStartError::Rejected(
                SurfaceReleaseStartRejected {
                    reason: SurfaceReleaseStartRejection::StaleCoordinates,
                    ticket,
                },
            ));
        }
        if binding.metrics.revision() != ticket.metrics_revision() {
            return Err(SurfaceReleaseStartError::Rejected(
                SurfaceReleaseStartRejected {
                    reason: SurfaceReleaseStartRejection::StaleMetrics,
                    ticket,
                },
            ));
        }
        if ticket.deadline().has_elapsed(now) {
            let coordinates = ticket.coordinates();
            let action = ticket.recovery_action();
            self.pending_release = None;
            self.quarantine_current();
            return Err(SurfaceReleaseStartError::TimedOut {
                coordinates,
                action,
            });
        }
        if self.pending_presentation.is_some() {
            return Err(SurfaceReleaseStartError::Rejected(
                SurfaceReleaseStartRejected {
                    reason: SurfaceReleaseStartRejection::PresentationPending,
                    ticket,
                },
            ));
        }
        if self.pending_release.is_some() {
            return Err(SurfaceReleaseStartError::Rejected(
                SurfaceReleaseStartRejected {
                    reason: SurfaceReleaseStartRejection::ReleasePending,
                    ticket,
                },
            ));
        }
        let coordinates = ticket.coordinates();
        let action = ticket.recovery_action();
        let result = {
            let binding = self
                .binding
                .as_mut()
                .expect("binding preflighted immediately above");
            catch_unwind(AssertUnwindSafe(|| {
                self.backend.begin_release(&mut binding.surface)
            }))
        };
        match result {
            Ok(Ok(())) => {
                self.pending_release = Some(PendingRelease { ticket });
                Ok(())
            }
            Ok(Err(error)) => {
                let failure =
                    match catch_unwind(AssertUnwindSafe(|| self.backend.classify_error(&error))) {
                        Ok(failure) => failure,
                        Err(_) => {
                            self.quarantine_current();
                            return Err(SurfaceReleaseStartError::BackendPanicked {
                                coordinates,
                                action,
                            });
                        }
                    };
                self.quarantine_current();
                Err(SurfaceReleaseStartError::Backend {
                    coordinates,
                    failure,
                    action,
                    error,
                })
            }
            Err(_) => {
                self.quarantine_current();
                Err(SurfaceReleaseStartError::BackendPanicked {
                    coordinates,
                    action,
                })
            }
        }
    }

    pub fn poll_release(
        &mut self,
        now: SurfaceClockTick,
    ) -> Poll<Result<SurfaceReleaseAck, SurfaceReleaseFailure<B::Error>>> {
        let Some(pending) = self.pending_release.as_ref() else {
            return Poll::Ready(Err(SurfaceReleaseFailure::NoPendingRelease));
        };
        if pending.ticket.deadline().has_elapsed(now) {
            let ticket = self
                .pending_release
                .take()
                .expect("pending release checked above");
            self.quarantine_current();
            return Poll::Ready(Err(SurfaceReleaseFailure::TimedOut {
                coordinates: ticket.ticket.coordinates(),
                action: ticket.ticket.recovery_action(),
            }));
        }
        let coordinates = pending.ticket.coordinates();
        let action = pending.ticket.recovery_action();
        let result = {
            let binding = self
                .binding
                .as_mut()
                .expect("release cannot exist without a binding");
            catch_unwind(AssertUnwindSafe(|| {
                self.backend.poll_release(&mut binding.surface)
            }))
        };
        match result {
            Ok(Poll::Pending) => Poll::Pending,
            Ok(Poll::Ready(Ok(()))) => {
                let ticket = self
                    .pending_release
                    .take()
                    .expect("pending release checked above");
                let binding = self
                    .binding
                    .take()
                    .expect("release cannot exist without a binding");
                let Binding { surface, lease, .. } = binding;
                if catch_unwind(AssertUnwindSafe(|| drop(surface))).is_err() {
                    self.quarantine(Quarantined {
                        surface: None,
                        lease: Some(lease),
                        prepared: None,
                    });
                    return Poll::Ready(Err(SurfaceReleaseFailure::BackendPanicked {
                        coordinates,
                        action,
                    }));
                }
                drop(lease);
                Poll::Ready(Ok(SurfaceReleaseAck::new(
                    ticket.ticket.coordinates(),
                    ticket.ticket.metrics_revision(),
                    ticket.ticket.disposition(),
                )))
            }
            Ok(Poll::Ready(Err(error))) => {
                self.pending_release
                    .take()
                    .expect("pending release checked above");
                let failure =
                    match catch_unwind(AssertUnwindSafe(|| self.backend.classify_error(&error))) {
                        Ok(failure) => failure,
                        Err(_) => {
                            self.quarantine_current();
                            return Poll::Ready(Err(SurfaceReleaseFailure::BackendPanicked {
                                coordinates,
                                action,
                            }));
                        }
                    };
                self.quarantine_current();
                Poll::Ready(Err(SurfaceReleaseFailure::Backend {
                    coordinates,
                    failure,
                    action,
                    error,
                }))
            }
            Err(_) => {
                let ticket = self
                    .pending_release
                    .take()
                    .expect("pending release checked above");
                self.quarantine_current();
                Poll::Ready(Err(SurfaceReleaseFailure::BackendPanicked {
                    coordinates,
                    action: ticket.ticket.recovery_action(),
                }))
            }
        }
    }

    fn backend_error(&mut self, error: B::Error) -> RenderError<B::Error> {
        let failure = match catch_unwind(AssertUnwindSafe(|| self.backend.classify_error(&error))) {
            Ok(failure) => failure,
            Err(_) => return self.backend_panicked(),
        };
        self.backend_failure(failure, error)
    }

    fn backend_render_error(&mut self, error: B::Error) -> RenderError<B::Error> {
        match catch_unwind(AssertUnwindSafe(|| {
            self.backend.classify_render_error(&error)
        })) {
            Ok(RenderErrorDisposition::Failure(failure)) => self.backend_failure(failure, error),
            Ok(RenderErrorDisposition::Occluded) => RenderError::Occluded { error },
            Err(_) => self.backend_panicked(),
        }
    }

    fn backend_failure(
        &mut self,
        failure: BackendFailure,
        error: B::Error,
    ) -> RenderError<B::Error> {
        match failure {
            BackendFailure::RebindRequired => {
                if let Some(binding) = self.binding.as_mut() {
                    binding.unavailable = true;
                }
            }
            BackendFailure::Fatal => self.quarantine_current(),
            BackendFailure::Transient => {}
        }
        RenderError::Backend { failure, error }
    }

    fn backend_panicked(&mut self) -> RenderError<B::Error> {
        let Some(binding) = self.binding.as_ref() else {
            return RenderError::NoBinding;
        };
        let coordinates = binding.coordinates;
        let action = binding.lease.recovery_action();
        self.quarantine_current();
        RenderError::BackendPanicked {
            coordinates,
            action,
        }
    }

    fn quarantine_current(&mut self) {
        let prepared = self
            .pending_presentation
            .take()
            .map(|pending| pending.prepared);
        let binding = self.binding.take();
        if let Some(binding) = binding {
            self.quarantine(Quarantined {
                surface: Some(binding.surface),
                lease: Some(binding.lease),
                prepared,
            });
        } else if prepared.is_some() {
            // There is no safe way to drop an opaque prepared backend frame after a panic.
            self.quarantine(Quarantined {
                surface: None,
                lease: None,
                prepared,
            });
        }
    }

    fn quarantine(&mut self, value: Quarantined<B>) {
        self.quarantined_count = self.quarantined_count.saturating_add(1);
        let _ = Box::leak(Box::new(value));
    }
}

impl<B: RenderBackend> Drop for RenderCoordinator<B> {
    fn drop(&mut self) {
        // Normal bindings may be dropped here, but their leases intentionally retain the host
        // target because no exact release acknowledgement was accepted. Quarantined records are
        // leaked at their fault boundary and remain retained until process/page teardown.
    }
}
