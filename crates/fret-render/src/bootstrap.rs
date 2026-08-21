//! Lease-dominated asynchronous backend bootstrap.
//!
//! A host may need to create a backend surface before it can choose a compatible adapter.  This
//! module keeps the target lease alive while that asynchronous decision is pending and never lets
//! a callback-scoped raw handle escape into the future.

use crate::{
    BindError, BorrowedSurfaceTarget, RenderBackend, RenderCoordinator, SurfaceMetrics,
    SurfaceRecoveryAction, SurfaceTargetError, SurfaceTargetLease, SurfaceTargetOwner,
    TargetThreadToken,
};
use std::fmt::Debug;
use std::future::Future;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::pin::Pin;
use std::task::{Context, Poll};

/// A backend-specific asynchronous bootstrap that consumes only a callback-scoped target view.
///
/// Implementations may create an owned surface and capture it in the returned future, but they
/// must not retain `target`, its raw handles, or the target-thread token.  The target lease is held
/// separately by [`PendingRenderBootstrap`] until the future resolves.
pub trait RenderBackendBootstrap {
    type Backend: RenderBackend;
    type Error: Debug;
    type Future: Future<Output = Result<Self::Backend, Self::Error>> + 'static;

    fn begin(
        &mut self,
        target: &BorrowedSurfaceTarget<'_>,
        metrics: SurfaceMetrics,
    ) -> Result<Self::Future, Self::Error>;
}

/// Failure while starting a backend bootstrap.
#[derive(Debug)]
pub enum RenderBootstrapStartError<E: Debug> {
    /// The target owner could not issue a lease.
    Lease(SurfaceTargetError),
    /// The target-thread or raw-handle callback rejected the lease.
    Target {
        error: SurfaceTargetError,
        lease: SurfaceTargetLease,
    },
    /// The backend rejected the bootstrap before returning a future.
    Backend { error: E, lease: SurfaceTargetLease },
    /// The backend or target callback panicked before the future was issued.
    Panicked {
        coordinates: crate::SurfaceCoordinates,
        action: SurfaceRecoveryAction,
        lease: SurfaceTargetLease,
    },
}

/// Failure after an asynchronous bootstrap has been issued.
#[derive(Debug)]
pub enum RenderBootstrapError<E: Debug> {
    /// The backend rejected the bootstrap.
    Backend { error: E, lease: SurfaceTargetLease },
    /// Polling or dropping the backend future panicked.
    Panicked {
        coordinates: crate::SurfaceCoordinates,
        action: SurfaceRecoveryAction,
        lease: SurfaceTargetLease,
    },
    /// The move-only lease was unexpectedly absent from the pending operation.
    Invariant {
        coordinates: crate::SurfaceCoordinates,
        action: SurfaceRecoveryAction,
    },
}

/// A backend and exact lease ready to be bound on the target thread.
#[derive(Debug)]
pub struct ReadyRenderBootstrap<B: RenderBackend> {
    backend: B,
    lease: SurfaceTargetLease,
}

impl<B: RenderBackend> ReadyRenderBootstrap<B> {
    /// Bind the initialized backend and lease into a fresh coordinator.
    pub fn bind(
        self,
        token: &TargetThreadToken<'_>,
    ) -> Result<RenderCoordinator<B>, BindError<B::Error>> {
        let Self { backend, lease } = self;
        let mut coordinator = RenderCoordinator::new(backend);
        coordinator.bind(token, lease)?;
        Ok(coordinator)
    }

    pub fn into_parts(self) -> (B, SurfaceTargetLease) {
        (self.backend, self.lease)
    }
}

/// A pending backend bootstrap that retains the exact target lease across async turns.
pub struct PendingRenderBootstrap<B, F, E>
where
    B: RenderBackend,
    F: Future<Output = Result<B, E>> + 'static,
    E: Debug,
{
    future: Option<Pin<Box<F>>>,
    lease: Option<SurfaceTargetLease>,
    coordinates: crate::SurfaceCoordinates,
    action: SurfaceRecoveryAction,
}

/// Concrete pending-operation type returned by [`begin_backend_bootstrap`].
pub type RenderBackendBootstrapPending<T> = PendingRenderBootstrap<
    <T as RenderBackendBootstrap>::Backend,
    <T as RenderBackendBootstrap>::Future,
    <T as RenderBackendBootstrap>::Error,
>;

impl<B, F, E> std::fmt::Debug for PendingRenderBootstrap<B, F, E>
where
    B: RenderBackend,
    F: Future<Output = Result<B, E>> + 'static,
    E: Debug,
{
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PendingRenderBootstrap")
            .field("coordinates", &self.coordinates)
            .field("action", &self.action)
            .field("future_present", &self.future.is_some())
            .field("lease_present", &self.lease.is_some())
            .finish()
    }
}

impl<B, F, E> PendingRenderBootstrap<B, F, E>
where
    B: RenderBackend,
    F: Future<Output = Result<B, E>> + 'static,
    E: Debug,
{
    /// Exact target/binding coordinates retained by this pending bootstrap.
    pub const fn coordinates(&self) -> crate::SurfaceCoordinates {
        self.coordinates
    }

    /// Recovery action selected by the host target that issued the retained lease.
    pub const fn recovery_action(&self) -> SurfaceRecoveryAction {
        self.action
    }
}

fn drop_future_isolated<F>(future: Option<Pin<Box<F>>>) -> bool {
    future.is_some_and(|future| catch_unwind(AssertUnwindSafe(|| drop(future))).is_err())
}

impl<B, F, E> Future for PendingRenderBootstrap<B, F, E>
where
    B: RenderBackend,
    F: Future<Output = Result<B, E>> + 'static,
    E: Debug,
{
    type Output = Result<ReadyRenderBootstrap<B>, RenderBootstrapError<E>>;

    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        // SAFETY: the pinned field is never moved out of `self`; it is only polled in place and
        // later dropped through its `Pin<Box<_>>` owner.
        let this = unsafe { self.get_unchecked_mut() };
        let Some(future) = this.future.as_mut() else {
            return Poll::Ready(Err(RenderBootstrapError::Invariant {
                coordinates: this.coordinates,
                action: this.action,
            }));
        };

        let result = catch_unwind(AssertUnwindSafe(|| future.as_mut().poll(context)));
        match result {
            Ok(Poll::Pending) => Poll::Pending,
            Ok(Poll::Ready(Ok(backend))) => {
                let drop_panicked = drop_future_isolated(this.future.take());
                let Some(lease) = this.lease.take() else {
                    return Poll::Ready(Err(RenderBootstrapError::Invariant {
                        coordinates: this.coordinates,
                        action: this.action,
                    }));
                };
                if drop_panicked {
                    return Poll::Ready(Err(RenderBootstrapError::Panicked {
                        coordinates: this.coordinates,
                        action: this.action,
                        lease,
                    }));
                }
                Poll::Ready(Ok(ReadyRenderBootstrap { backend, lease }))
            }
            Ok(Poll::Ready(Err(error))) => {
                let drop_panicked = drop_future_isolated(this.future.take());
                let Some(lease) = this.lease.take() else {
                    return Poll::Ready(Err(RenderBootstrapError::Invariant {
                        coordinates: this.coordinates,
                        action: this.action,
                    }));
                };
                if drop_panicked {
                    return Poll::Ready(Err(RenderBootstrapError::Panicked {
                        coordinates: this.coordinates,
                        action: this.action,
                        lease,
                    }));
                }
                Poll::Ready(Err(RenderBootstrapError::Backend { error, lease }))
            }
            Err(_) => {
                let _ = drop_future_isolated(this.future.take());
                let Some(lease) = this.lease.take() else {
                    return Poll::Ready(Err(RenderBootstrapError::Invariant {
                        coordinates: this.coordinates,
                        action: this.action,
                    }));
                };
                Poll::Ready(Err(RenderBootstrapError::Panicked {
                    coordinates: this.coordinates,
                    action: this.action,
                    lease,
                }))
            }
        }
    }
}

/// Begin a backend bootstrap while retaining the exact target lease.
pub fn begin_backend_bootstrap<T>(
    owner: &mut SurfaceTargetOwner,
    bootstrap: &mut T,
) -> Result<RenderBackendBootstrapPending<T>, RenderBootstrapStartError<T::Error>>
where
    T: RenderBackendBootstrap,
    T::Future: Future<Output = Result<T::Backend, T::Error>> + 'static,
{
    let lease = owner.lease().map_err(RenderBootstrapStartError::Lease)?;
    let coordinates = lease.coordinates();
    let action = lease.recovery_action();
    let metrics = lease.metrics();

    let result = catch_unwind(AssertUnwindSafe(|| {
        owner.with_target_thread(|token| {
            // SAFETY: the bootstrap contract guarantees that only an owned backend surface, never
            // the callback-scoped raw handles, is captured by the returned future.
            unsafe { lease.with_raw_target(&token, |target| bootstrap.begin(&target, metrics)) }
        })
    }));

    match result {
        Ok(Ok(Ok(Ok(future)))) => Ok(PendingRenderBootstrap {
            future: Some(Box::pin(future)),
            lease: Some(lease),
            coordinates,
            action,
        }),
        Ok(Ok(Ok(Err(error)))) => Err(RenderBootstrapStartError::Backend { error, lease }),
        Ok(Ok(Err(error))) | Ok(Err(error)) => {
            Err(RenderBootstrapStartError::Target { error, lease })
        }
        Err(_) => Err(RenderBootstrapStartError::Panicked {
            coordinates,
            action,
            lease,
        }),
    }
}
