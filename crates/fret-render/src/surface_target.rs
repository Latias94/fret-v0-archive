//! Backend-neutral surface-target ownership and generational coordinates.
//!
//! The host owns the real window or canvas.  A renderer receives only a move-only lease, and the
//! lease keeps the erased target alive until the host accepts the exact release acknowledgement.
//! If the acknowledgement never arrives, the target is deliberately leaked at the process/page
//! boundary instead of being dropped while a backend may still hold a raw handle.

use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, RawDisplayHandle,
    RawWindowHandle, WindowHandle,
};
use std::cell::Cell;
use std::marker::PhantomData;
use std::mem::ManuallyDrop;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use thiserror::Error;

use crate::RenderTargetColorSpace;

static NEXT_SURFACE_TARGET_ID: AtomicU64 = AtomicU64::new(1);

fn next_non_zero(counter: &AtomicU64) -> u64 {
    loop {
        let value = counter.fetch_add(1, Ordering::Relaxed);
        if value != 0 {
            return value;
        }
    }
}

/// Stable logical identity for one host Window or Canvas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SurfaceTargetId(u64);

impl SurfaceTargetId {
    pub fn allocate() -> Self {
        Self(next_non_zero(&NEXT_SURFACE_TARGET_ID))
    }

    pub const fn get(self) -> u64 {
        self.0
    }
}

/// ABA generation for the concrete host object behind a logical target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SurfaceTargetGeneration(u64);

impl SurfaceTargetGeneration {
    pub const fn first() -> Self {
        Self(1)
    }

    pub const fn next(self) -> Self {
        Self(self.0.saturating_add(1))
    }

    pub const fn get(self) -> u64 {
        self.0
    }
}

/// Generation of one renderer surface/device binding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SurfaceBindingGeneration(u64);

impl SurfaceBindingGeneration {
    pub const fn first() -> Self {
        Self(1)
    }

    pub const fn next(self) -> Self {
        Self(self.0.saturating_add(1))
    }

    pub const fn get(self) -> u64 {
        self.0
    }
}

/// Monotonic revision of target size/scale/color/visibility metrics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SurfaceMetricsRevision(u64);

impl SurfaceMetricsRevision {
    pub const fn first() -> Self {
        Self(1)
    }

    pub const fn new(value: u64) -> Option<Self> {
        if value == 0 { None } else { Some(Self(value)) }
    }

    pub const fn next(self) -> Self {
        Self(self.0.saturating_add(1))
    }

    pub const fn get(self) -> u64 {
        self.0
    }
}

/// All coordinates required to reject stale renderer work.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SurfaceCoordinates {
    target: SurfaceTargetId,
    target_generation: SurfaceTargetGeneration,
    binding_generation: SurfaceBindingGeneration,
}

impl SurfaceCoordinates {
    pub const fn new(
        target: SurfaceTargetId,
        target_generation: SurfaceTargetGeneration,
        binding_generation: SurfaceBindingGeneration,
    ) -> Self {
        Self {
            target,
            target_generation,
            binding_generation,
        }
    }

    pub const fn target(self) -> SurfaceTargetId {
        self.target
    }

    pub const fn target_generation(self) -> SurfaceTargetGeneration {
        self.target_generation
    }

    pub const fn binding_generation(self) -> SurfaceBindingGeneration {
        self.binding_generation
    }
}

/// Backend-neutral target metrics.  A host assigns revisions; renderers never invent them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SurfaceMetrics {
    revision: SurfaceMetricsRevision,
    physical_width: u32,
    physical_height: u32,
    scale_factor: f64,
    color_space: RenderTargetColorSpace,
    visible: bool,
}

impl SurfaceMetrics {
    pub fn new(
        revision: SurfaceMetricsRevision,
        physical_width: u32,
        physical_height: u32,
        scale_factor: f64,
        color_space: RenderTargetColorSpace,
        visible: bool,
    ) -> Result<Self, SurfaceTargetError> {
        if !scale_factor.is_finite() || scale_factor <= 0.0 {
            return Err(SurfaceTargetError::InvalidScaleFactor { scale_factor });
        }
        Ok(Self {
            revision,
            physical_width,
            physical_height,
            scale_factor,
            color_space,
            visible,
        })
    }

    pub const fn initial(width: u32, height: u32) -> Self {
        Self {
            revision: SurfaceMetricsRevision::first(),
            physical_width: width,
            physical_height: height,
            scale_factor: 1.0,
            color_space: RenderTargetColorSpace::Srgb,
            visible: true,
        }
    }

    pub const fn revision(self) -> SurfaceMetricsRevision {
        self.revision
    }

    pub const fn physical_size(self) -> (u32, u32) {
        (self.physical_width, self.physical_height)
    }

    pub const fn scale_factor(self) -> f64 {
        self.scale_factor
    }

    pub const fn color_space(self) -> RenderTargetColorSpace {
        self.color_space
    }

    pub const fn visible(self) -> bool {
        self.visible
    }
}

/// A host-side metrics update tagged with the target/binding coordinates that consume it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SurfaceMetricsUpdate {
    coordinates: SurfaceCoordinates,
    metrics: SurfaceMetrics,
}

impl SurfaceMetricsUpdate {
    pub const fn new(coordinates: SurfaceCoordinates, metrics: SurfaceMetrics) -> Self {
        Self {
            coordinates,
            metrics,
        }
    }

    pub const fn coordinates(self) -> SurfaceCoordinates {
        self.coordinates
    }

    pub const fn metrics(self) -> SurfaceMetrics {
        self.metrics
    }
}

/// A target-thread monotonic clock value used by release deadlines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct SurfaceClockTick(u64);

impl SurfaceClockTick {
    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    pub const fn get(self) -> u64 {
        self.0
    }
}

/// Explicit deadline for renderer release acknowledgement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SurfaceReleaseDeadline(u64);

impl SurfaceReleaseDeadline {
    pub const fn at(tick: SurfaceClockTick) -> Self {
        Self(tick.get())
    }

    pub const fn has_elapsed(self, now: SurfaceClockTick) -> bool {
        now.get() >= self.0
    }
}

/// Outcome selected when a release cannot be acknowledged in time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceRecoveryAction {
    NativeSupervisedRestart,
    WebFullReload,
}

/// Whether the host intends to close or rebind the logical target after release.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceReleaseDisposition {
    CloseTarget,
    Rebind,
}

#[derive(Debug, Error, Clone, Copy, PartialEq)]
pub enum SurfaceTargetError {
    #[error("surface target is already closed")]
    Closed,
    #[error("surface target has an active binding")]
    BindingAlreadyActive,
    #[error("surface target has no active binding")]
    NoActiveBinding,
    #[error("surface target release is already pending")]
    ReleaseAlreadyPending,
    #[error("surface target release is not pending")]
    ReleaseNotPending,
    #[error("surface target has not accepted an exact release acknowledgement")]
    ReleaseNotAcknowledged,
    #[error("surface target coordinates do not match")]
    CoordinatesMismatch,
    #[error("surface target thread token does not match the lease")]
    ThreadTokenMismatch,
    #[error("surface target handle is unavailable")]
    HandleUnavailable,
    #[error("surface target handle is not supported by this target")]
    HandleNotSupported,
    #[error("surface target scale factor must be finite and positive: {scale_factor}")]
    InvalidScaleFactor { scale_factor: f64 },
    #[error("surface metrics revision is stale")]
    StaleMetrics,
    #[error("surface metrics revision skipped a value")]
    MetricsRevisionGap,
}

trait ErasedTarget: 'static {
    fn raw_window_handle(&self) -> Result<RawWindowHandle, SurfaceTargetError>;
    fn raw_display_handle(&self) -> Result<RawDisplayHandle, SurfaceTargetError>;
}

struct PlatformTarget<T>(T);

impl<T> ErasedTarget for PlatformTarget<T>
where
    T: HasWindowHandle + HasDisplayHandle + 'static,
{
    fn raw_window_handle(&self) -> Result<RawWindowHandle, SurfaceTargetError> {
        self.0
            .window_handle()
            .map(|handle| handle.as_raw())
            .map_err(|error| match error {
                HandleError::NotSupported => SurfaceTargetError::HandleNotSupported,
                HandleError::Unavailable => SurfaceTargetError::HandleUnavailable,
                _ => SurfaceTargetError::HandleUnavailable,
            })
    }

    fn raw_display_handle(&self) -> Result<RawDisplayHandle, SurfaceTargetError> {
        self.0
            .display_handle()
            .map(|handle| handle.as_raw())
            .map_err(|error| match error {
                HandleError::NotSupported => SurfaceTargetError::HandleNotSupported,
                HandleError::Unavailable => SurfaceTargetError::HandleUnavailable,
                _ => SurfaceTargetError::HandleUnavailable,
            })
    }
}

struct OpaqueTarget<T>(T);

impl<T: 'static> ErasedTarget for OpaqueTarget<T> {
    fn raw_window_handle(&self) -> Result<RawWindowHandle, SurfaceTargetError> {
        Err(SurfaceTargetError::HandleNotSupported)
    }

    fn raw_display_handle(&self) -> Result<RawDisplayHandle, SurfaceTargetError> {
        Err(SurfaceTargetError::HandleNotSupported)
    }
}

struct SurfaceTargetShared {
    target: ManuallyDrop<Box<dyn ErasedTarget>>,
    active_binding: Cell<Option<SurfaceBindingGeneration>>,
    pending_release: Cell<Option<SurfaceReleaseDisposition>>,
}

impl Drop for SurfaceTargetShared {
    fn drop(&mut self) {
        // An acknowledged release clears active_binding.  Otherwise the target is intentionally
        // leaked because a backend may still hold a raw handle or a concrete surface.
        if self.active_binding.get().is_none() && self.pending_release.get().is_none() {
            unsafe { ManuallyDrop::drop(&mut self.target) };
        }
    }
}

#[derive(Debug)]
pub struct LeaseAbortRejected {
    pub error: SurfaceTargetError,
    pub lease: SurfaceTargetLease,
}

/// Rejected acknowledgement together with the exact move-only authority that was not consumed.
#[derive(Debug)]
pub struct ReleaseAckRejected {
    pub error: SurfaceTargetError,
    pub ack: SurfaceReleaseAck,
}

pub struct SurfaceTargetRecreationRejected<T> {
    pub error: SurfaceTargetError,
    pub owner: SurfaceTargetOwner,
    pub target: T,
    pub metrics: SurfaceMetrics,
}

impl<T> std::fmt::Debug for SurfaceTargetRecreationRejected<T> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SurfaceTargetRecreationRejected")
            .field("error", &self.error)
            .field("metrics", &self.metrics)
            .finish_non_exhaustive()
    }
}

/// Host-owned logical target and its current metrics.
pub struct SurfaceTargetOwner {
    shared: Rc<SurfaceTargetShared>,
    target: SurfaceTargetId,
    target_generation: SurfaceTargetGeneration,
    next_binding_generation: SurfaceBindingGeneration,
    metrics: SurfaceMetrics,
    recovery_action: SurfaceRecoveryAction,
    closed: bool,
    replacement_safe: bool,
}

impl SurfaceTargetOwner {
    pub fn new<T>(
        target: T,
        metrics: SurfaceMetrics,
        recovery_action: SurfaceRecoveryAction,
    ) -> Self
    where
        T: HasWindowHandle + HasDisplayHandle + 'static,
    {
        Self::from_erased(Box::new(PlatformTarget(target)), metrics, recovery_action)
    }

    /// Construct a target without platform handles for a mock renderer or headless contract test.
    pub fn new_opaque<T: 'static>(
        target: T,
        metrics: SurfaceMetrics,
        recovery_action: SurfaceRecoveryAction,
    ) -> Self {
        Self::from_erased(Box::new(OpaqueTarget(target)), metrics, recovery_action)
    }

    fn from_erased(
        target: Box<dyn ErasedTarget>,
        metrics: SurfaceMetrics,
        recovery_action: SurfaceRecoveryAction,
    ) -> Self {
        Self {
            shared: Rc::new(SurfaceTargetShared {
                target: ManuallyDrop::new(target),
                active_binding: Cell::new(None),
                pending_release: Cell::new(None),
            }),
            target: SurfaceTargetId::allocate(),
            target_generation: SurfaceTargetGeneration::first(),
            next_binding_generation: SurfaceBindingGeneration::first(),
            metrics,
            recovery_action,
            closed: false,
            replacement_safe: true,
        }
    }

    pub const fn target(&self) -> SurfaceTargetId {
        self.target
    }

    pub const fn target_generation(&self) -> SurfaceTargetGeneration {
        self.target_generation
    }

    pub const fn metrics(&self) -> SurfaceMetrics {
        self.metrics
    }

    pub const fn recovery_action(&self) -> SurfaceRecoveryAction {
        self.recovery_action
    }

    pub fn coordinates(&self) -> Result<SurfaceCoordinates, SurfaceTargetError> {
        let binding = self
            .shared
            .active_binding
            .get()
            .ok_or(SurfaceTargetError::NoActiveBinding)?;
        Ok(SurfaceCoordinates::new(
            self.target,
            self.target_generation,
            binding,
        ))
    }

    pub fn accept_metrics(
        &mut self,
        metrics: SurfaceMetrics,
    ) -> Result<MetricsUpdateOutcome, SurfaceTargetError> {
        if self.closed {
            return Err(SurfaceTargetError::Closed);
        }
        if self.shared.pending_release.get().is_some() {
            return Err(SurfaceTargetError::ReleaseAlreadyPending);
        }
        let current = self.metrics.revision();
        if metrics.revision() <= current {
            return Ok(MetricsUpdateOutcome::Stale);
        }
        if metrics.revision() != current.next() {
            return Err(SurfaceTargetError::MetricsRevisionGap);
        }
        self.metrics = metrics;
        let outcome = self
            .shared
            .active_binding
            .get()
            .map(|binding| {
                MetricsUpdateOutcome::Applied(SurfaceMetricsUpdate::new(
                    SurfaceCoordinates::new(self.target, self.target_generation, binding),
                    metrics,
                ))
            })
            .unwrap_or(MetricsUpdateOutcome::AppliedUnbound);
        Ok(outcome)
    }

    /// Permanently close a target with no active or pending renderer binding.
    /// No acknowledgement is synthesized: there is no backend surface to release.
    pub fn close_unbound(&mut self) -> Result<(), SurfaceTargetError> {
        if self.closed {
            return Err(SurfaceTargetError::Closed);
        }
        if self.shared.pending_release.get().is_some() {
            return Err(SurfaceTargetError::ReleaseAlreadyPending);
        }
        if self.shared.active_binding.get().is_some() {
            return Err(SurfaceTargetError::BindingAlreadyActive);
        }
        self.closed = true;
        Ok(())
    }

    pub fn lease(&mut self) -> Result<SurfaceTargetLease, SurfaceTargetError> {
        if self.closed {
            return Err(SurfaceTargetError::Closed);
        }
        if self.shared.pending_release.get().is_some() {
            return Err(SurfaceTargetError::ReleaseAlreadyPending);
        }
        if self.shared.active_binding.get().is_some() {
            return Err(SurfaceTargetError::BindingAlreadyActive);
        }
        let binding = self.next_binding_generation;
        self.next_binding_generation = binding.next();
        self.shared.active_binding.set(Some(binding));
        self.replacement_safe = false;
        Ok(SurfaceTargetLease {
            shared: Rc::clone(&self.shared),
            coordinates: SurfaceCoordinates::new(self.target, self.target_generation, binding),
            metrics: self.metrics,
            recovery_action: self.recovery_action,
        })
    }

    /// Abort a binding that the backend explicitly rejected before retaining a surface.
    pub fn abort_unaccepted_lease(
        &mut self,
        lease: SurfaceTargetLease,
    ) -> Result<(), LeaseAbortRejected> {
        if self.shared.pending_release.get().is_some() {
            return Err(LeaseAbortRejected {
                error: SurfaceTargetError::ReleaseAlreadyPending,
                lease,
            });
        }
        if !Rc::ptr_eq(&self.shared, &lease.shared)
            || self.shared.active_binding.get() != Some(lease.coordinates.binding_generation())
        {
            return Err(LeaseAbortRejected {
                error: SurfaceTargetError::CoordinatesMismatch,
                lease,
            });
        }
        self.shared.active_binding.set(None);
        self.replacement_safe = true;
        drop(lease);
        Ok(())
    }

    pub fn begin_release(
        &mut self,
        disposition: SurfaceReleaseDisposition,
        deadline: SurfaceReleaseDeadline,
    ) -> Result<SurfaceReleaseTicket, SurfaceTargetError> {
        if self.closed {
            return Err(SurfaceTargetError::Closed);
        }
        let coordinates = self.coordinates()?;
        if self.shared.pending_release.get().is_some() {
            return Err(SurfaceTargetError::ReleaseAlreadyPending);
        }
        self.shared.pending_release.set(Some(disposition));
        Ok(SurfaceReleaseTicket {
            coordinates,
            metrics_revision: self.metrics.revision(),
            disposition,
            deadline,
            recovery_action: self.recovery_action,
        })
    }

    pub fn accept_release_ack(
        &mut self,
        ack: SurfaceReleaseAck,
    ) -> Result<SurfaceReleaseDisposition, ReleaseAckRejected> {
        let Some(expected_disposition) = self.shared.pending_release.get() else {
            return Err(ReleaseAckRejected {
                error: SurfaceTargetError::ReleaseNotPending,
                ack,
            });
        };
        let coordinates = match self.coordinates() {
            Ok(coordinates) => coordinates,
            Err(error) => return Err(ReleaseAckRejected { error, ack }),
        };
        if ack.coordinates != coordinates
            || ack.metrics_revision != self.metrics.revision()
            || ack.disposition != expected_disposition
        {
            return Err(ReleaseAckRejected {
                error: SurfaceTargetError::CoordinatesMismatch,
                ack,
            });
        }
        self.shared.pending_release.set(None);
        self.shared.active_binding.set(None);
        self.replacement_safe = true;
        if ack.disposition == SurfaceReleaseDisposition::CloseTarget {
            self.closed = true;
        }
        Ok(ack.disposition)
    }

    /// Recreate a released target with a fresh target generation.
    pub fn recreate<T>(
        self,
        target: T,
        metrics: SurfaceMetrics,
    ) -> Result<Self, SurfaceTargetRecreationRejected<T>>
    where
        T: HasWindowHandle + HasDisplayHandle + 'static,
    {
        if self.closed
            || self.shared.pending_release.get().is_some()
            || self.shared.active_binding.get().is_some()
            || !self.replacement_safe
        {
            return Err(SurfaceTargetRecreationRejected {
                error: SurfaceTargetError::ReleaseNotAcknowledged,
                owner: self,
                target,
                metrics,
            });
        }
        let next_generation = self.target_generation.next();
        let next_binding = self.next_binding_generation;
        let target_id = self.target;
        let recovery_action = self.recovery_action;
        drop(self);
        let mut owner = Self::new(target, metrics, recovery_action);
        owner.target = target_id;
        owner.target_generation = next_generation;
        owner.next_binding_generation = next_binding;
        Ok(owner)
    }

    /// Recreate a released opaque target for a mock renderer or headless contract test.
    pub fn recreate_opaque<T: 'static>(
        self,
        target: T,
        metrics: SurfaceMetrics,
    ) -> Result<Self, SurfaceTargetRecreationRejected<T>> {
        if self.closed
            || self.shared.pending_release.get().is_some()
            || self.shared.active_binding.get().is_some()
            || !self.replacement_safe
        {
            return Err(SurfaceTargetRecreationRejected {
                error: SurfaceTargetError::ReleaseNotAcknowledged,
                owner: self,
                target,
                metrics,
            });
        }
        let next_generation = self.target_generation.next();
        let next_binding = self.next_binding_generation;
        let target_id = self.target;
        let recovery_action = self.recovery_action;
        drop(self);
        let mut owner = Self::new_opaque(target, metrics, recovery_action);
        owner.target = target_id;
        owner.target_generation = next_generation;
        owner.next_binding_generation = next_binding;
        Ok(owner)
    }

    pub fn with_target_thread<R>(
        &self,
        callback: impl for<'token> FnOnce(TargetThreadToken<'token>) -> R,
    ) -> Result<R, SurfaceTargetError> {
        if self.closed {
            return Err(SurfaceTargetError::Closed);
        }
        if self.shared.pending_release.get().is_some() {
            return Err(SurfaceTargetError::ReleaseAlreadyPending);
        }
        let token = TargetThreadToken {
            shared: Rc::as_ptr(&self.shared),
            target: self.target,
            target_generation: self.target_generation,
            _not_send_sync: PhantomData,
            _lifetime: PhantomData,
        };
        Ok(callback(token))
    }
}

/// Result of accepting a host metrics revision.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MetricsUpdateOutcome {
    Applied(SurfaceMetricsUpdate),
    AppliedUnbound,
    Stale,
}

/// Move-only renderer lease.  Dropping it without an explicit abort or release acknowledgement is
/// intentionally fail-closed: the shared target remains retained.
pub struct SurfaceTargetLease {
    shared: Rc<SurfaceTargetShared>,
    coordinates: SurfaceCoordinates,
    metrics: SurfaceMetrics,
    recovery_action: SurfaceRecoveryAction,
}

impl std::fmt::Debug for SurfaceTargetLease {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SurfaceTargetLease")
            .field("coordinates", &self.coordinates)
            .field("metrics", &self.metrics)
            .field("recovery_action", &self.recovery_action)
            .finish_non_exhaustive()
    }
}

impl SurfaceTargetLease {
    pub const fn coordinates(&self) -> SurfaceCoordinates {
        self.coordinates
    }

    pub const fn metrics(&self) -> SurfaceMetrics {
        self.metrics
    }

    pub const fn recovery_action(&self) -> SurfaceRecoveryAction {
        self.recovery_action
    }

    /// Borrow the platform handles under exact target-thread authority.
    ///
    /// # Safety
    ///
    /// The callback must not return, retain, publish, or otherwise detach either raw handle from
    /// the backend surface whose lifetime is dominated by this lease.  A backend implementation
    /// must destroy that surface before releasing the lease.
    pub unsafe fn with_raw_target<'token, R>(
        &'token self,
        token: &'token TargetThreadToken<'token>,
        callback: impl FnOnce(BorrowedSurfaceTarget<'token>) -> R,
    ) -> Result<R, SurfaceTargetError> {
        if token.shared != Rc::as_ptr(&self.shared)
            || token.target != self.coordinates.target()
            || token.target_generation != self.coordinates.target_generation()
        {
            return Err(SurfaceTargetError::ThreadTokenMismatch);
        }
        if self.shared.pending_release.get().is_some() {
            return Err(SurfaceTargetError::ReleaseAlreadyPending);
        }
        if self.shared.active_binding.get() != Some(self.coordinates.binding_generation()) {
            return Err(SurfaceTargetError::CoordinatesMismatch);
        }
        let target: &dyn ErasedTarget = &**self.shared.target;
        Ok(callback(BorrowedSurfaceTarget {
            target,
            coordinates: self.coordinates,
            _token: PhantomData,
        }))
    }
}

/// Non-transferable, callback-scoped target-thread authority.
pub struct TargetThreadToken<'a> {
    shared: *const SurfaceTargetShared,
    target: SurfaceTargetId,
    target_generation: SurfaceTargetGeneration,
    _not_send_sync: PhantomData<Rc<()>>,
    _lifetime: PhantomData<&'a ()>,
}

/// Target handle view that can only be borrowed while a target-thread token is alive.
pub struct BorrowedSurfaceTarget<'a> {
    target: &'a dyn ErasedTarget,
    coordinates: SurfaceCoordinates,
    _token: PhantomData<&'a TargetThreadToken<'a>>,
}

impl BorrowedSurfaceTarget<'_> {
    pub const fn coordinates(&self) -> SurfaceCoordinates {
        self.coordinates
    }
}

impl HasWindowHandle for BorrowedSurfaceTarget<'_> {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let raw = self
            .target
            .raw_window_handle()
            .map_err(|error| match error {
                SurfaceTargetError::HandleNotSupported => HandleError::NotSupported,
                _ => HandleError::Unavailable,
            })?;
        // SAFETY: the returned handle is only usable through this callback-scoped borrowed view;
        // the caller must not retain a raw handle beyond the target-thread callback.
        Ok(unsafe { WindowHandle::borrow_raw(raw) })
    }
}

impl HasDisplayHandle for BorrowedSurfaceTarget<'_> {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        let raw = self
            .target
            .raw_display_handle()
            .map_err(|error| match error {
                SurfaceTargetError::HandleNotSupported => HandleError::NotSupported,
                _ => HandleError::Unavailable,
            })?;
        // SAFETY: see the corresponding window-handle implementation above.
        Ok(unsafe { DisplayHandle::borrow_raw(raw) })
    }
}

/// Exact request issued by the host before renderer teardown.
#[derive(Debug, PartialEq, Eq)]
pub struct SurfaceReleaseTicket {
    pub(crate) coordinates: SurfaceCoordinates,
    pub(crate) metrics_revision: SurfaceMetricsRevision,
    pub(crate) disposition: SurfaceReleaseDisposition,
    pub(crate) deadline: SurfaceReleaseDeadline,
    pub(crate) recovery_action: SurfaceRecoveryAction,
}

impl SurfaceReleaseTicket {
    pub const fn coordinates(&self) -> SurfaceCoordinates {
        self.coordinates
    }

    pub const fn deadline(&self) -> SurfaceReleaseDeadline {
        self.deadline
    }

    pub const fn metrics_revision(&self) -> SurfaceMetricsRevision {
        self.metrics_revision
    }

    pub const fn disposition(&self) -> SurfaceReleaseDisposition {
        self.disposition
    }

    pub const fn recovery_action(&self) -> SurfaceRecoveryAction {
        self.recovery_action
    }
}

/// Exact acknowledgement minted only by the render coordinator after the backend surface is gone.
#[derive(Debug, PartialEq, Eq)]
pub struct SurfaceReleaseAck {
    pub(crate) coordinates: SurfaceCoordinates,
    pub(crate) metrics_revision: SurfaceMetricsRevision,
    pub(crate) disposition: SurfaceReleaseDisposition,
}

impl SurfaceReleaseAck {
    pub(crate) const fn new(
        coordinates: SurfaceCoordinates,
        metrics_revision: SurfaceMetricsRevision,
        disposition: SurfaceReleaseDisposition,
    ) -> Self {
        Self {
            coordinates,
            metrics_revision,
            disposition,
        }
    }

    pub const fn coordinates(&self) -> SurfaceCoordinates {
        self.coordinates
    }

    pub const fn disposition(&self) -> SurfaceReleaseDisposition {
        self.disposition
    }

    pub const fn metrics_revision(&self) -> SurfaceMetricsRevision {
        self.metrics_revision
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::rc::Rc;

    #[test]
    fn closing_unbound_target_is_terminal_without_an_acknowledgement() {
        let metrics = SurfaceMetrics::initial(10, 10);
        let mut owner = SurfaceTargetOwner::new_opaque(
            (),
            metrics,
            SurfaceRecoveryAction::NativeSupervisedRestart,
        );
        let target = owner.target();
        let generation = owner.target_generation();
        owner.close_unbound().expect("no renderer owns a binding");
        assert_eq!(owner.target(), target);
        assert_eq!(owner.target_generation(), generation);
        assert!(matches!(owner.lease(), Err(SurfaceTargetError::Closed)));
        assert_eq!(
            owner.with_target_thread(|_| ()),
            Err(SurfaceTargetError::Closed)
        );
        let rejected = owner
            .recreate_opaque((), metrics)
            .err()
            .expect("terminal close cannot recreate the original target");
        assert_eq!(rejected.error, SurfaceTargetError::ReleaseNotAcknowledged);
    }

    #[test]
    fn closing_unbound_target_cannot_bypass_an_active_or_pending_binding() {
        let mut owner = SurfaceTargetOwner::new_opaque(
            (),
            SurfaceMetrics::initial(10, 10),
            SurfaceRecoveryAction::NativeSupervisedRestart,
        );
        let lease = owner.lease().expect("real active lease");
        assert_eq!(
            owner.close_unbound(),
            Err(SurfaceTargetError::BindingAlreadyActive)
        );
        let _ticket = owner
            .begin_release(
                SurfaceReleaseDisposition::CloseTarget,
                SurfaceReleaseDeadline::at(SurfaceClockTick::new(10)),
            )
            .expect("exact pending release");
        assert_eq!(
            owner.close_unbound(),
            Err(SurfaceTargetError::ReleaseAlreadyPending)
        );
        drop(lease);
    }

    #[test]
    fn metrics_revisions_apply_in_order_and_reject_gaps() {
        let metrics = SurfaceMetrics::initial(10, 10);
        let mut owner = SurfaceTargetOwner::new_opaque(
            (),
            metrics,
            SurfaceRecoveryAction::NativeSupervisedRestart,
        );
        let revision = SurfaceMetricsRevision::new(3).expect("non-zero revision");
        let skipped =
            SurfaceMetrics::new(revision, 20, 20, 1.0, RenderTargetColorSpace::Srgb, true)
                .expect("valid metrics");
        assert_eq!(
            owner.accept_metrics(skipped),
            Err(SurfaceTargetError::MetricsRevisionGap)
        );

        let next = SurfaceMetrics::new(
            SurfaceMetricsRevision::first().next(),
            20,
            20,
            1.0,
            RenderTargetColorSpace::Srgb,
            true,
        )
        .expect("valid metrics");
        assert!(matches!(
            owner.accept_metrics(next),
            Ok(MetricsUpdateOutcome::AppliedUnbound)
        ));
    }

    #[test]
    fn dropping_an_unacknowledged_target_leaks_the_target() {
        struct DropProbe(Rc<Cell<u32>>);
        impl Drop for DropProbe {
            fn drop(&mut self) {
                self.0.set(self.0.get() + 1);
            }
        }

        let drops = Rc::new(Cell::new(0));
        let owner = SurfaceTargetOwner::new_opaque(
            DropProbe(Rc::clone(&drops)),
            SurfaceMetrics::initial(10, 10),
            SurfaceRecoveryAction::WebFullReload,
        );
        let mut owner = owner;
        let _lease = owner.lease().expect("lease");
        drop(owner);
        assert_eq!(drops.get(), 0);
    }

    #[test]
    fn exact_release_ack_allows_target_drop() {
        struct DropProbe(Rc<Cell<u32>>);
        impl Drop for DropProbe {
            fn drop(&mut self) {
                self.0.set(self.0.get() + 1);
            }
        }

        let drops = Rc::new(Cell::new(0));
        let mut owner = SurfaceTargetOwner::new_opaque(
            DropProbe(Rc::clone(&drops)),
            SurfaceMetrics::initial(10, 10),
            SurfaceRecoveryAction::NativeSupervisedRestart,
        );
        let lease = owner.lease().expect("lease");
        let coordinates = lease.coordinates();
        let ticket = owner
            .begin_release(
                SurfaceReleaseDisposition::CloseTarget,
                SurfaceReleaseDeadline::at(SurfaceClockTick::new(10)),
            )
            .expect("ticket");
        drop(lease);
        let ack =
            SurfaceReleaseAck::new(coordinates, ticket.metrics_revision(), ticket.disposition());
        owner.accept_release_ack(ack).expect("ack");
        drop(owner);
        assert_eq!(drops.get(), 1);
    }

    #[test]
    fn release_ack_must_match_the_requested_disposition() {
        let mut owner = SurfaceTargetOwner::new_opaque(
            (),
            SurfaceMetrics::initial(10, 10),
            SurfaceRecoveryAction::NativeSupervisedRestart,
        );
        let lease = owner.lease().expect("lease");
        let coordinates = lease.coordinates();
        owner
            .begin_release(
                SurfaceReleaseDisposition::Rebind,
                SurfaceReleaseDeadline::at(SurfaceClockTick::new(10)),
            )
            .expect("ticket");
        drop(lease);

        let metrics_revision = owner.metrics().revision();
        let wrong = SurfaceReleaseAck::new(
            coordinates,
            metrics_revision,
            SurfaceReleaseDisposition::CloseTarget,
        );
        let rejected = owner
            .accept_release_ack(wrong)
            .expect_err("wrong disposition must be rejected");
        assert_eq!(rejected.error, SurfaceTargetError::CoordinatesMismatch);
        let wrong_metrics = SurfaceReleaseAck::new(
            coordinates,
            metrics_revision.next(),
            SurfaceReleaseDisposition::Rebind,
        );
        let rejected = owner
            .accept_release_ack(wrong_metrics)
            .expect_err("wrong metrics must be rejected");
        assert_eq!(rejected.error, SurfaceTargetError::CoordinatesMismatch);
        let exact = SurfaceReleaseAck::new(
            coordinates,
            metrics_revision,
            SurfaceReleaseDisposition::Rebind,
        );
        assert_eq!(
            owner.accept_release_ack(exact).expect("exact ack"),
            SurfaceReleaseDisposition::Rebind
        );
    }

    #[test]
    fn foreign_owner_rejection_returns_the_exact_release_ack() {
        let mut owner = SurfaceTargetOwner::new_opaque(
            (),
            SurfaceMetrics::initial(10, 10),
            SurfaceRecoveryAction::NativeSupervisedRestart,
        );
        let mut foreign = SurfaceTargetOwner::new_opaque(
            (),
            SurfaceMetrics::initial(10, 10),
            SurfaceRecoveryAction::NativeSupervisedRestart,
        );
        let lease = owner.lease().expect("lease");
        let coordinates = lease.coordinates();
        let ticket = owner
            .begin_release(
                SurfaceReleaseDisposition::Rebind,
                SurfaceReleaseDeadline::at(SurfaceClockTick::new(10)),
            )
            .expect("ticket");
        drop(lease);
        let ack =
            SurfaceReleaseAck::new(coordinates, ticket.metrics_revision(), ticket.disposition());

        let rejected = foreign
            .accept_release_ack(ack)
            .expect_err("foreign owner must reject the acknowledgement");
        assert_eq!(rejected.error, SurfaceTargetError::ReleaseNotPending);
        assert_eq!(
            owner
                .accept_release_ack(rejected.ack)
                .expect("origin owner accepts the returned acknowledgement"),
            SurfaceReleaseDisposition::Rebind
        );
    }

    #[test]
    fn duplicate_release_request_does_not_replace_the_first_disposition() {
        let mut owner = SurfaceTargetOwner::new_opaque(
            (),
            SurfaceMetrics::initial(10, 10),
            SurfaceRecoveryAction::NativeSupervisedRestart,
        );
        let lease = owner.lease().expect("lease");
        let coordinates = lease.coordinates();
        owner
            .begin_release(
                SurfaceReleaseDisposition::CloseTarget,
                SurfaceReleaseDeadline::at(SurfaceClockTick::new(10)),
            )
            .expect("first release");
        assert_eq!(
            owner.begin_release(
                SurfaceReleaseDisposition::Rebind,
                SurfaceReleaseDeadline::at(SurfaceClockTick::new(20)),
            ),
            Err(SurfaceTargetError::ReleaseAlreadyPending)
        );
        drop(lease);
        let metrics_revision = owner.metrics().revision();
        assert_eq!(
            owner
                .accept_release_ack(SurfaceReleaseAck::new(
                    coordinates,
                    metrics_revision,
                    SurfaceReleaseDisposition::CloseTarget,
                ))
                .expect("exact ack"),
            SurfaceReleaseDisposition::CloseTarget
        );
    }

    #[test]
    fn foreign_lease_abort_returns_the_move_only_lease() {
        let mut first = SurfaceTargetOwner::new_opaque(
            (),
            SurfaceMetrics::initial(10, 10),
            SurfaceRecoveryAction::NativeSupervisedRestart,
        );
        let mut foreign = SurfaceTargetOwner::new_opaque(
            (),
            SurfaceMetrics::initial(10, 10),
            SurfaceRecoveryAction::NativeSupervisedRestart,
        );
        let lease = first.lease().expect("lease");
        let rejected = foreign
            .abort_unaccepted_lease(lease)
            .expect_err("foreign owner must reject");
        assert_eq!(rejected.error, SurfaceTargetError::CoordinatesMismatch);
        first
            .abort_unaccepted_lease(rejected.lease)
            .expect("origin owner accepts returned lease");
    }

    #[test]
    fn acknowledged_recreation_advances_only_the_target_generation() {
        let mut owner = SurfaceTargetOwner::new_opaque(
            (),
            SurfaceMetrics::initial(10, 10),
            SurfaceRecoveryAction::WebFullReload,
        );
        let target = owner.target();
        let lease = owner.lease().expect("lease");
        let first = lease.coordinates();
        owner
            .begin_release(
                SurfaceReleaseDisposition::Rebind,
                SurfaceReleaseDeadline::at(SurfaceClockTick::new(10)),
            )
            .expect("ticket");
        drop(lease);
        let metrics_revision = owner.metrics().revision();
        owner
            .accept_release_ack(SurfaceReleaseAck::new(
                first,
                metrics_revision,
                SurfaceReleaseDisposition::Rebind,
            ))
            .expect("ack");

        let mut owner = owner
            .recreate_opaque((), SurfaceMetrics::initial(20, 20))
            .expect("recreate");
        let lease = owner.lease().expect("new lease");
        let recreated = lease.coordinates();
        assert_eq!(recreated.target(), target);
        assert_eq!(
            recreated.target_generation(),
            first.target_generation().next()
        );
        assert_eq!(
            recreated.binding_generation(),
            first.binding_generation().next()
        );
        owner.abort_unaccepted_lease(lease).expect("abort lease");
    }

    #[test]
    fn premature_recreation_returns_both_target_authorities() {
        let mut owner = SurfaceTargetOwner::new_opaque(
            (),
            SurfaceMetrics::initial(10, 10),
            SurfaceRecoveryAction::NativeSupervisedRestart,
        );
        let lease = owner.lease().expect("lease");
        let rejected = match owner.recreate_opaque(42_u32, SurfaceMetrics::initial(20, 20)) {
            Ok(_) => panic!("release acknowledgement is required"),
            Err(rejected) => rejected,
        };
        assert_eq!(rejected.error, SurfaceTargetError::ReleaseNotAcknowledged);
        assert_eq!(rejected.target, 42);
        let mut owner = rejected.owner;
        owner
            .abort_unaccepted_lease(lease)
            .expect("original owner remains usable");
    }
}
