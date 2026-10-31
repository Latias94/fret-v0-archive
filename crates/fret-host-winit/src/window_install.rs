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

use fret_render::{
    RenderBackend, RenderBackendBootstrap, SurfaceMetrics, SurfaceTargetError,
    SurfaceTargetGeneration, SurfaceTargetId,
};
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
    Installed {
        target: SurfaceTargetId,
        generation: SurfaceTargetGeneration,
    },
    Released,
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

    pub(crate) const fn binding(&self) -> NativeWindowBinding {
        self.binding
    }

    pub(crate) fn try_issue(&self) -> bool {
        if self.state.get() != NativeWindowInstallIdentityState::Available {
            return false;
        }
        self.state.set(NativeWindowInstallIdentityState::Issued);
        true
    }

    pub(crate) fn mark_installed<B: RenderBackend>(&self, render: &NativeRenderDriver<B>) {
        debug_assert_eq!(
            self.state.get(),
            NativeWindowInstallIdentityState::Issued,
            "only one event-loop-issued target lease can install a native target"
        );
        self.state.set(NativeWindowInstallIdentityState::Installed {
            target: render.target_id(),
            generation: render.target_generation(),
        });
    }

    /// Called only by the registered target after never-bound release or an exact CloseTarget ack.
    pub(crate) fn mark_released<B: RenderBackend>(&self, render: &NativeRenderDriver<B>) {
        if let NativeWindowInstallIdentityState::Installed { target, generation } = self.state.get()
            && target == render.target_id()
            && generation == render.target_generation()
            && render.release_complete()
            && render.can_drop_target()
        {
            self.state.set(NativeWindowInstallIdentityState::Released);
        }
    }

    pub(crate) fn target_installed(&self) -> bool {
        matches!(
            self.state.get(),
            NativeWindowInstallIdentityState::Installed { .. }
                | NativeWindowInstallIdentityState::Released
        )
    }

    fn target_released(&self) -> bool {
        self.state.get() == NativeWindowInstallIdentityState::Released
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

    /// Observe native target release only; this does not certify UI or application teardown.
    pub(crate) fn target_released(&self) -> bool {
        self.identity.target_released()
    }

    pub(crate) fn matches(
        &self,
        expected: &Rc<NativeWindowInstallIdentity>,
        binding: NativeWindowBinding,
    ) -> bool {
        self.binding() == binding && Rc::ptr_eq(&self.identity, expected)
    }

    pub(crate) fn matches_released(
        &self,
        expected: &Rc<NativeWindowInstallIdentity>,
        binding: NativeWindowBinding,
    ) -> bool {
        self.matches(expected, binding) && self.target_released()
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
        port.register_installed_driver(
            Rc::clone(&self.identity),
            NativeRenderDriver::new(Arc::clone(self.window), self.metrics, backend),
        )?;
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
        port.register_installed_driver(
            Rc::clone(&self.identity),
            NativeRenderDriver::new_opaque(target, metrics, backend),
        )?;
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
    /// A failed sibling closes publication admission, but ready targets still enter the same
    /// native registry for exact release. This capability cannot open a logical Window.
    pub(crate) fn install_for_cleanup(
        self,
        cleanup: &mut crate::lifecycle_port::NativePendingTargetCleanup<B>,
    ) -> Result<NativeWindowInstalled, NativePortRegistrationError<B>> {
        let Self { identity, driver } = self;
        cleanup.register_driver(Rc::clone(&identity), driver)?;
        Ok(NativeWindowInstalled { identity })
    }

    pub fn install(
        self,
        port: &mut NativeLifecyclePort<B>,
    ) -> Result<NativeWindowInstalled, NativePortRegistrationError<B>> {
        let Self { identity, driver } = self;
        port.register_installed_driver(Rc::clone(&identity), driver)?;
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

#[cfg(test)]
#[path = "../tests/support/mod.rs"]
mod test_support;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event_loop::{
        NativeEventLoopCore, NativeEventLoopDirective, NativeEventLoopDisposition,
        NativeWindowInstallOutcome,
    };
    use crate::lifecycle_port::NativePendingTargetRelease;
    use fret_core::AppWindowId;
    use fret_runtime::lifecycle::ApplicationLifecyclePort;
    use slotmap::KeyData;
    use std::cell::Cell;
    use winit::window::WindowId;

    use super::test_support::{DropProbe, MockBackend, ReadyBootstrap, poll_once};

    #[test]
    fn cleanup_install_keeps_the_original_identity_pending_until_exact_close_ack() {
        let drops = Rc::new(Cell::new(0));
        let mut core = NativeEventLoopCore::new(());
        let binding = core
            .begin_window_install(
                WindowId::from_raw(822),
                AppWindowId::from(KeyData::from_ffi(822)),
            )
            .expect("binding");
        // SAFETY: this complete headless composition owns no real winit Window.
        let lease = unsafe { core.opaque_target_lease_unchecked(binding) }.expect("lease");
        let mut bootstrap = ReadyBootstrap::new(1);
        let mut pending = Box::pin(
            lease
                .begin_bootstrap(
                    DropProbe(Rc::clone(&drops)),
                    SurfaceMetrics::initial(320, 200),
                    &mut bootstrap,
                )
                .expect("bootstrap starts"),
        );
        let prepared = match poll_once(pending.as_mut()) {
            Poll::Ready(Ok(prepared)) => prepared,
            other => panic!("expected a prepared bound target, got {other:?}"),
        };
        let port = NativeLifecyclePort::<MockBackend>::new();
        let mut cleanup = port.initial_target_cleanup();
        let installed = prepared
            .install_for_cleanup(&mut cleanup)
            .expect("cleanup registration");
        let expected = Rc::clone(&installed.identity);
        assert!(installed.matches(&expected, binding));
        assert!(!installed.matches_released(&expected, binding));
        assert_eq!(port.pending_target_count(), 1);

        assert!(matches!(
            cleanup.poll_release(binding.application()),
            NativePendingTargetRelease::Pending
        ));
        assert!(!installed.matches_released(&expected, binding));
        assert_eq!(drops.get(), 0);
        assert_eq!(port.pending_target_count(), 1);

        assert!(matches!(
            cleanup.poll_release(binding.application()),
            NativePendingTargetRelease::Released
        ));
        assert!(installed.matches_released(&expected, binding));
        assert_eq!(drops.get(), 1);
        assert_eq!(port.pending_target_count(), 0);
        let transition = core.finish_window_install(
            binding,
            NativeWindowInstallOutcome::released_after_install(
                installed,
                NativeEventLoopDirective::WAIT,
            ),
        );
        assert_eq!(
            transition.disposition(),
            NativeEventLoopDisposition::InstallReleasedAfterInstall
        );
        assert!(transition.releases_window());
        assert!(!transition.requests_redraw());
    }

    #[test]
    fn never_bound_release_seals_the_driver_before_certifying_the_install_identity() {
        let mut core = NativeEventLoopCore::new(());
        let binding = core
            .begin_window_install(
                WindowId::from_raw(826),
                AppWindowId::from(KeyData::from_ffi(826)),
            )
            .expect("binding");
        // SAFETY: this complete headless composition owns no real winit Window.
        let lease = unsafe { core.opaque_target_lease_unchecked(binding) }.expect("lease");
        let backend = MockBackend::new(0);
        let surface_calls = Rc::clone(&backend.create_surface_calls);
        let mut port = NativeLifecyclePort::new();
        let installed = lease
            .install(&mut port, (), SurfaceMetrics::initial(320, 200), backend)
            .expect("installed unbound target");
        let expected = Rc::clone(&installed.identity);
        let mut target = port
            .prepare_window_target(binding.application())
            .expect("target");
        assert!(target.renderer().can_drop_target());
        assert!(!installed.matches_released(&expected, binding));
        port.release_window_target(&mut target)
            .expect("no binding needs acknowledgement");
        assert!(installed.matches_released(&expected, binding));
        assert!(target.renderer().release_complete());
        assert!(target.renderer_mut().bind().is_err());
        assert_eq!(surface_calls.get(), 0);
        let closed_driver = std::mem::replace(
            target.renderer_mut(),
            NativeRenderDriver::new_opaque(
                (),
                SurfaceMetrics::initial(320, 200),
                MockBackend::new(0),
            ),
        );
        let mut original_owner = closed_driver
            .into_target()
            .expect("completed original close");
        assert!(matches!(
            original_owner.lease(),
            Err(fret_render::SurfaceTargetError::Closed)
        ));
        assert_eq!(
            original_owner.with_target_thread(|_| ()),
            Err(fret_render::SurfaceTargetError::Closed)
        );
        assert!(installed.matches_released(&expected, binding));
        drop(original_owner);
        drop(target);

        let transition = core.finish_window_install(
            binding,
            NativeWindowInstallOutcome::released_after_install(
                installed,
                NativeEventLoopDirective::WAIT,
            ),
        );
        assert_eq!(
            transition.disposition(),
            NativeEventLoopDisposition::InstallReleasedAfterInstall
        );
        assert!(transition.releases_window());
        assert!(!transition.requests_redraw());
    }
}
