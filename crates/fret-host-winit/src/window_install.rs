//! Exact native Window target installation and asynchronous renderer bootstrap custody.
//!
//! Installation proofs are bound to one event-loop-issued identity. A ready backend, an
//! asynchronously bootstrapped backend, and a headless test target all produce the same proof only
//! after the exact target has entered `NativeLifecyclePort`.

use std::fmt::Debug;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::Arc;
use std::task::{Context, Poll};

use fret_render::{RenderBackend, RenderBackendBootstrap, SurfaceMetrics, SurfaceTargetError};
use winit::window::Window;

use crate::lifecycle_port::{NativeLifecyclePort, NativePortRegistrationError};
use crate::render_driver::{
    NativeRenderBootstrapFailure, NativeRenderBootstrapStartFailure, NativeRenderDriver,
    PendingNativeRenderBootstrap, begin_native_render_bootstrap,
    begin_native_render_bootstrap_opaque,
};
use crate::window_registry::NativeWindowBinding;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NativeWindowInstallIdentityState {
    Available,
    Issued,
    Installed,
}

#[derive(Debug)]
pub(crate) struct NativeWindowInstallIdentity {
    binding: NativeWindowBinding,
    state: std::cell::Cell<NativeWindowInstallIdentityState>,
}

impl NativeWindowInstallIdentity {
    pub(crate) fn new(binding: NativeWindowBinding) -> Self {
        Self {
            binding,
            state: std::cell::Cell::new(NativeWindowInstallIdentityState::Available),
        }
    }

    const fn binding(&self) -> NativeWindowBinding {
        self.binding
    }

    pub(crate) fn try_issue(&self) -> bool {
        if self.state.get() != NativeWindowInstallIdentityState::Available {
            return false;
        }
        self.state.set(NativeWindowInstallIdentityState::Issued);
        true
    }

    fn mark_installed(&self) {
        debug_assert_eq!(
            self.state.get(),
            NativeWindowInstallIdentityState::Issued,
            "only one event-loop-issued target lease can install a native target"
        );
        self.state.set(NativeWindowInstallIdentityState::Installed);
    }

    pub(crate) fn target_installed(&self) -> bool {
        self.state.get() == NativeWindowInstallIdentityState::Installed
    }
}

/// Linear proof that one exact native target entered the lifecycle port.
#[doc(hidden)]
#[must_use = "the event-loop owner must authenticate this installed native target"]
pub struct NativeWindowInstalled {
    identity: Rc<NativeWindowInstallIdentity>,
}

impl Debug for NativeWindowInstalled {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("NativeWindowInstalled")
            .field("binding", &self.binding())
            .finish()
    }
}

impl NativeWindowInstalled {
    pub fn binding(&self) -> NativeWindowBinding {
        self.identity.binding()
    }

    pub(crate) fn matches(
        &self,
        expected: &Rc<NativeWindowInstallIdentity>,
        binding: NativeWindowBinding,
    ) -> bool {
        self.binding() == binding && Rc::ptr_eq(&self.identity, expected)
    }
}

/// Lexical native target authority issued by the event-loop owner.
///
/// The lease borrows the owner's retained Window, exposes no raw handle, and is neither `Send` nor
/// `Sync`. Consuming it can either install a ready backend or begin an asynchronous
/// surface-compatible backend bootstrap.
#[doc(hidden)]
#[must_use = "a native target lease must be installed, bootstrapped, or rejected"]
pub struct NativeWindowTargetLease<'a> {
    identity: Rc<NativeWindowInstallIdentity>,
    metrics: SurfaceMetrics,
    window: &'a Arc<dyn Window>,
}

impl Debug for NativeWindowTargetLease<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("NativeWindowTargetLease")
            .field("binding", &self.binding())
            .field("metrics", &self.metrics)
            .finish()
    }
}

impl<'a> NativeWindowTargetLease<'a> {
    pub(crate) fn new(
        identity: Rc<NativeWindowInstallIdentity>,
        window: &'a Arc<dyn Window>,
    ) -> Result<Self, SurfaceTargetError> {
        let size = window.surface_size();
        let metrics = SurfaceMetrics::new(
            fret_render::SurfaceMetricsRevision::first(),
            size.width,
            size.height,
            window.scale_factor(),
            fret_render::RenderTargetColorSpace::Srgb,
            true,
        )?;
        Ok(Self {
            identity,
            metrics,
            window,
        })
    }

    pub fn binding(&self) -> NativeWindowBinding {
        self.identity.binding()
    }

    pub const fn metrics(&self) -> SurfaceMetrics {
        self.metrics
    }

    /// Transfer one retained Window clone and a ready backend into the lifecycle target registry.
    pub fn install<B: RenderBackend>(
        self,
        port: &mut NativeLifecyclePort<B>,
        backend: B,
    ) -> Result<NativeWindowInstalled, NativePortRegistrationError<B>> {
        port.register_shared_window(
            self.binding().application(),
            Arc::clone(self.window),
            self.metrics,
            backend,
        )?;
        self.identity.mark_installed();
        Ok(NativeWindowInstalled {
            identity: self.identity,
        })
    }

    /// Begin surface-compatible asynchronous renderer bootstrap under the same install identity.
    pub fn begin_bootstrap<S>(
        self,
        bootstrap: &mut S,
    ) -> Result<
        PendingNativeWindowTargetBootstrap<S>,
        Box<NativeWindowTargetBootstrapStartFailure<S::Error>>,
    >
    where
        S: RenderBackendBootstrap,
        S::Future: Future<Output = Result<S::Backend, S::Error>> + 'static,
    {
        let Self {
            identity,
            metrics,
            window,
        } = self;
        let binding = identity.binding();
        match begin_native_render_bootstrap(Arc::clone(window), metrics, bootstrap) {
            Ok(pending) => Ok(PendingNativeWindowTargetBootstrap {
                binding,
                identity: Some(identity),
                pending,
            }),
            Err(failure) => Err(Box::new(NativeWindowTargetBootstrapStartFailure {
                binding,
                failure,
            })),
        }
    }
}

/// Headless target installation authority tied to one exact event-loop install attempt.
///
/// This is the mock-renderer counterpart of [`NativeWindowTargetLease`]. It never carries a winit
/// Window or raw handle and exists so contract tests can authenticate the same install boundary.
#[doc(hidden)]
#[must_use = "a headless target lease must be installed or returned to its owner"]
pub struct NativeOpaqueWindowTargetLease {
    identity: Rc<NativeWindowInstallIdentity>,
}

impl Debug for NativeOpaqueWindowTargetLease {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("NativeOpaqueWindowTargetLease")
            .field("binding", &self.binding())
            .finish()
    }
}

impl NativeOpaqueWindowTargetLease {
    pub(crate) fn new(identity: Rc<NativeWindowInstallIdentity>) -> Self {
        Self { identity }
    }

    pub fn binding(&self) -> NativeWindowBinding {
        self.identity.binding()
    }

    pub fn install<T: 'static, B: RenderBackend>(
        self,
        port: &mut NativeLifecyclePort<B>,
        target: T,
        metrics: SurfaceMetrics,
        backend: B,
    ) -> Result<NativeWindowInstalled, NativePortRegistrationError<B>> {
        port.register_opaque(self.binding().application(), target, metrics, backend)?;
        self.identity.mark_installed();
        Ok(NativeWindowInstalled {
            identity: self.identity,
        })
    }

    /// Begin a headless asynchronous renderer bootstrap under the same install identity.
    pub fn begin_bootstrap<T: 'static, S>(
        self,
        target: T,
        metrics: SurfaceMetrics,
        bootstrap: &mut S,
    ) -> Result<
        PendingNativeWindowTargetBootstrap<S>,
        Box<NativeWindowTargetBootstrapStartFailure<S::Error>>,
    >
    where
        S: RenderBackendBootstrap,
        S::Future: Future<Output = Result<S::Backend, S::Error>> + 'static,
    {
        let Self { identity } = self;
        let binding = identity.binding();
        match begin_native_render_bootstrap_opaque(target, metrics, bootstrap) {
            Ok(pending) => Ok(PendingNativeWindowTargetBootstrap {
                binding,
                identity: Some(identity),
                pending,
            }),
            Err(failure) => Err(Box::new(NativeWindowTargetBootstrapStartFailure {
                binding,
                failure,
            })),
        }
    }
}

/// Asynchronous native target bootstrap retaining the exact event-loop install identity.
#[doc(hidden)]
#[must_use = "pending native target bootstrap must be polled or retained for recovery"]
pub struct PendingNativeWindowTargetBootstrap<S>
where
    S: RenderBackendBootstrap,
    S::Future: Future<Output = Result<S::Backend, S::Error>> + 'static,
{
    binding: NativeWindowBinding,
    identity: Option<Rc<NativeWindowInstallIdentity>>,
    pending: PendingNativeRenderBootstrap<S>,
}

impl<S> Debug for PendingNativeWindowTargetBootstrap<S>
where
    S: RenderBackendBootstrap,
    S::Future: Future<Output = Result<S::Backend, S::Error>> + 'static,
{
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PendingNativeWindowTargetBootstrap")
            .field("binding", &self.binding)
            .field("pending", &self.pending)
            .finish()
    }
}

impl<S> Future for PendingNativeWindowTargetBootstrap<S>
where
    S: RenderBackendBootstrap,
    S::Future: Future<Output = Result<S::Backend, S::Error>> + 'static,
    S::Error: Debug,
    <S::Backend as RenderBackend>::Error: Debug,
{
    type Output = Result<
        PreparedNativeWindowTarget<S::Backend>,
        NativeWindowTargetBootstrapFailure<S::Error, <S::Backend as RenderBackend>::Error>,
    >;

    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        // SAFETY: `pending` remains pinned in place and `identity` is not structurally pinned.
        let this = unsafe { self.get_unchecked_mut() };
        if this.identity.is_none() {
            return Poll::Ready(Err(NativeWindowTargetBootstrapFailure::Invariant {
                binding: this.binding,
            }));
        }
        match unsafe { Pin::new_unchecked(&mut this.pending) }.poll(context) {
            Poll::Pending => Poll::Pending,
            Poll::Ready(Ok(driver)) => {
                let Some(identity) = this.identity.take() else {
                    return Poll::Ready(Err(NativeWindowTargetBootstrapFailure::Invariant {
                        binding: this.binding,
                    }));
                };
                Poll::Ready(Ok(PreparedNativeWindowTarget { identity, driver }))
            }
            Poll::Ready(Err(failure)) => {
                this.identity.take();
                Poll::Ready(Err(NativeWindowTargetBootstrapFailure::Bootstrap {
                    binding: this.binding,
                    failure,
                }))
            }
        }
    }
}

/// Exact target and backend ready to enter `NativeLifecyclePort` after async bootstrap.
#[doc(hidden)]
#[must_use = "a prepared native target must be installed or retained for recovery"]
pub struct PreparedNativeWindowTarget<B: RenderBackend> {
    identity: Rc<NativeWindowInstallIdentity>,
    driver: NativeRenderDriver<B>,
}

impl<B: RenderBackend> Debug for PreparedNativeWindowTarget<B> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PreparedNativeWindowTarget")
            .field("binding", &self.identity.binding())
            .field("driver", &self.driver)
            .finish()
    }
}

impl<B: RenderBackend> PreparedNativeWindowTarget<B> {
    pub fn install(
        self,
        port: &mut NativeLifecyclePort<B>,
    ) -> Result<NativeWindowInstalled, NativePortRegistrationError<B>> {
        let Self { identity, driver } = self;
        port.register_driver(identity.binding().application(), driver)?;
        identity.mark_installed();
        Ok(NativeWindowInstalled { identity })
    }
}

/// Failure before an asynchronous backend future was issued.
#[doc(hidden)]
#[must_use = "bootstrap start failure retains exact target recovery custody"]
pub struct NativeWindowTargetBootstrapStartFailure<E: Debug> {
    binding: NativeWindowBinding,
    failure: Box<NativeRenderBootstrapStartFailure<E>>,
}

impl<E: Debug> Debug for NativeWindowTargetBootstrapStartFailure<E> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("NativeWindowTargetBootstrapStartFailure")
            .field("binding", &self.binding)
            .field("failure", &self.failure)
            .finish()
    }
}

impl<E: Debug> NativeWindowTargetBootstrapStartFailure<E> {
    pub const fn binding(&self) -> NativeWindowBinding {
        self.binding
    }

    pub fn into_failure(self) -> Box<NativeRenderBootstrapStartFailure<E>> {
        self.failure
    }
}

/// Failure after an asynchronous backend future was issued.
#[derive(Debug)]
#[doc(hidden)]
#[must_use = "bootstrap failure retains exact target recovery custody"]
pub enum NativeWindowTargetBootstrapFailure<BE: Debug, RE: Debug> {
    Bootstrap {
        binding: NativeWindowBinding,
        failure: NativeRenderBootstrapFailure<BE, RE>,
    },
    Invariant {
        binding: NativeWindowBinding,
    },
}

impl<BE: Debug, RE: Debug> NativeWindowTargetBootstrapFailure<BE, RE> {
    pub const fn binding(&self) -> NativeWindowBinding {
        match self {
            Self::Bootstrap { binding, .. } | Self::Invariant { binding } => *binding,
        }
    }

    pub fn into_failure(self) -> Option<NativeRenderBootstrapFailure<BE, RE>> {
        match self {
            Self::Bootstrap { failure, .. } => Some(failure),
            Self::Invariant { .. } => None,
        }
    }
}
