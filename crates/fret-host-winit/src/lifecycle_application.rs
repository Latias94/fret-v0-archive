//! Production-shaped native lifecycle composition.
//!
//! The event-loop owner authenticates one native target lease. This module keeps the matching
//! renderer bootstrap alive until it is ready, installs the prepared target through the same
//! runtime lifecycle port, opens the initial typed root, and drives the exact lifecycle frame from
//! `RedrawRequested`. No raw runtime or renderer authority crosses the host trait boundary.

use std::fmt::Debug;
use std::future::Future;
use std::mem;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::pin::Pin;
use std::task::{Context, Poll, Waker};

use fret_core::{AppWindowId, Event, Point, Px, Rect, Size};
use fret_render::{RenderBackend, RenderBackendBootstrap, SurfaceMetrics};
use fret_runtime::lifecycle::{
    ApplicationLifecycle, ApplicationLifecycleBootstrap, LifecycleInitialWindowBatchOpenOutcome,
    LifecyclePortError, LifecycleWindowCloseOutcome, LifecycleWindowId,
    LifecycleWindowTargetAccessError,
};
use fret_ui::View;
use fret_ui::publication::InitialWindowUiBatchMember;
use winit::event::{StartCause, WindowEvent};

use crate::event_loop::{
    NativeEventLoopApplication, NativeEventLoopDirective, NativeWindowCloseOutcome,
    NativeWindowDestroyedDisposition, NativeWindowInstallOutcome, NativeWindowOpenRequest,
};
use crate::frame::NativeFrameTimings;
use crate::lifecycle_frame::{NativeLifecycleFrameDriver, NativeLifecycleFrameFailure};
use crate::lifecycle_initial_window::NativeLifecycleInitialWindow;
use crate::lifecycle_port::NativeLifecyclePort;
use crate::render_driver::NativeRenderError;
use crate::window_install::{
    NativeOpaqueWindowTargetLease, NativeWindowTargetBootstrapFailure,
    NativeWindowTargetBootstrapStartFailure, NativeWindowTargetLease,
    PendingNativeWindowTargetBootstrap, PreparedNativeWindowTarget,
};
use crate::window_metrics::{DeferredNativeMetricsEvent, NativeSurfaceMetricState};
use crate::window_registry::NativeWindowBinding;

/// Failure while creating the hidden lifecycle owner used by the native composition.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeLifecycleApplicationInitError {
    UiAuthorityUnavailable,
}

#[derive(Debug)]
struct PendingNativeRebind {
    binding: NativeWindowBinding,
    window: LifecycleWindowId,
    deferred_metrics: Option<DeferredNativeMetricsEvent>,
}

/// Lifecycle-owned native application composition consumed by [`crate::NativeEventLoopOwner`].
///
/// This first production slice owns one initial Window. The underlying lifecycle and frame driver
/// are intentionally the same objects used by TestApp; later dynamic Window requests can extend
/// this composition without introducing another host state machine.
#[doc(hidden)]
pub struct NativeLifecycleApplication<R, S>
where
    R: View + 'static,
    S: RenderBackendBootstrap,
    S::Future: Future<Output = Result<S::Backend, S::Error>> + 'static,
    S::Error: Debug,
    <S::Backend as RenderBackend>::Error: Debug,
{
    lifecycle: ApplicationLifecycle<NativeLifecyclePort<S::Backend>>,
    backend_bootstrap: S,
    initial_window: Option<NativeLifecycleInitialWindow<R>>,
    initial_request_issued: bool,
    pending_install: Option<Pin<Box<PendingNativeWindowTargetBootstrap<S>>>>,
    pending_binding: Option<NativeWindowBinding>,
    pending_metrics: Option<SurfaceMetrics>,
    lifecycle_window: Option<LifecycleWindowId>,
    frame_driver: NativeLifecycleFrameDriver,
    pending_rebind: Option<PendingNativeRebind>,
    redraw_requests: Vec<AppWindowId>,
}

impl<R, S> NativeLifecycleApplication<R, S>
where
    R: View + 'static,
    S: RenderBackendBootstrap,
    S::Future: Future<Output = Result<S::Backend, S::Error>> + 'static,
    S::Error: Debug,
    <S::Backend as RenderBackend>::Error: Debug,
{
    /// Create a lifecycle composition with a fresh native port.
    pub fn new(
        initial_window: NativeLifecycleInitialWindow<R>,
        backend_bootstrap: S,
    ) -> Result<Self, NativeLifecycleApplicationInitError> {
        Self::new_with_port(
            initial_window,
            backend_bootstrap,
            NativeLifecyclePort::new(),
        )
    }

    /// Create a lifecycle composition with an explicitly configured native port.
    #[doc(hidden)]
    pub fn new_with_port(
        initial_window: NativeLifecycleInitialWindow<R>,
        backend_bootstrap: S,
        port: NativeLifecyclePort<S::Backend>,
    ) -> Result<Self, NativeLifecycleApplicationInitError> {
        let bootstrap = ApplicationLifecycleBootstrap::new(port);
        let lifecycle = match bootstrap.attach_ui() {
            Ok(lifecycle) => lifecycle,
            Err(failure) => {
                drop(failure);
                return Err(NativeLifecycleApplicationInitError::UiAuthorityUnavailable);
            }
        };
        Ok(Self {
            lifecycle,
            backend_bootstrap,
            initial_window: Some(initial_window),
            initial_request_issued: false,
            pending_install: None,
            pending_binding: None,
            pending_metrics: None,
            lifecycle_window: None,
            frame_driver: NativeLifecycleFrameDriver::default(),
            pending_rebind: None,
            redraw_requests: Vec::new(),
        })
    }

    /// Return the exact lifecycle Window after the initial publication commits.
    pub const fn lifecycle_window(&self) -> Option<LifecycleWindowId> {
        self.lifecycle_window
    }

    /// Enable host frame phase timings. Timing is disabled by default.
    pub fn set_frame_timings_enabled(&mut self, enabled: bool) {
        self.frame_driver.set_frame_timings_enabled(enabled);
    }

    /// Timings of the latest attempted lifecycle frame, without runtime or renderer access.
    ///
    /// Returns `None` before the first timed frame, after a failed frame, or while disabled.
    pub fn last_frame_timings(&self) -> Option<NativeFrameTimings> {
        self.frame_driver.last_frame_timings()
    }

    /// UI-owner costs for the latest successful timed frame, without retained UI access.
    pub fn last_ui_frame_costs(&self) -> Option<fret_ui::publication::WindowUiFrameCosts> {
        self.frame_driver.last_ui_frame_costs()
    }

    /// Queue one already-translated portable event for the next exact frame.
    #[doc(hidden)]
    pub fn enqueue_window_event(&mut self, event: Event) -> bool {
        let Some(window) = self.lifecycle_window else {
            return false;
        };
        self.frame_driver.enqueue_window_event(window, event);
        true
    }

    /// Whether the shared lifecycle has entered sticky recovery.
    #[doc(hidden)]
    pub fn recovery_requested(&self) -> bool {
        self.lifecycle.recovery_requested()
    }

    fn begin_window_rebind(&mut self, binding: NativeWindowBinding) -> NativeEventLoopDirective {
        if let Some(pending) = self.pending_rebind.as_ref() {
            if pending.binding == binding {
                return NativeEventLoopDirective::POLL;
            }
            self.request_recovery();
            return NativeEventLoopDirective::EXIT;
        }
        let Some(window) = self
            .lifecycle_window
            .filter(|window| window.platform_window() == binding.application())
        else {
            self.request_recovery();
            return NativeEventLoopDirective::EXIT;
        };
        let result = self
            .lifecycle
            .with_window_target(window, |port, target| port.begin_window_rebind(target));
        match result {
            Ok(Ok(())) => {
                self.pending_rebind = Some(PendingNativeRebind {
                    binding,
                    window,
                    deferred_metrics: None,
                });
                NativeEventLoopDirective::POLL
            }
            Ok(Err(error)) => {
                std::mem::forget(error);
                self.request_recovery();
                NativeEventLoopDirective::EXIT
            }
            Err(_) => {
                self.request_recovery();
                NativeEventLoopDirective::EXIT
            }
        }
    }

    fn poll_pending_rebind(&mut self) -> NativeEventLoopDirective {
        let Some(pending) = self.pending_rebind.as_ref() else {
            return NativeEventLoopDirective::WAIT;
        };
        let binding = pending.binding;
        let window = pending.window;
        let result = self
            .lifecycle
            .with_window_target(window, |port, target| port.poll_window_rebind(target));
        match result {
            Ok(std::task::Poll::Pending) => NativeEventLoopDirective::POLL,
            Ok(std::task::Poll::Ready(Ok(()))) => {
                let deferred_metrics = std::mem::take(
                    &mut self
                        .pending_rebind
                        .as_mut()
                        .expect("a rebind completion retains its pending transaction")
                        .deferred_metrics,
                );
                let translated = self.lifecycle.with_window_target(
                    window,
                    |_,
                     target|
                     -> Result<
                        Option<Event>,
                        NativeRenderError<<S::Backend as RenderBackend>::Error>,
                    > {
                        deferred_metrics
                            .map(|deferred| deferred.apply(target))
                            .transpose()
                            .map(Option::flatten)
                    },
                );
                match translated {
                    Ok(Ok(event)) => {
                        if let Some(event) = event {
                            self.frame_driver.enqueue_window_event(window, event);
                        }
                        self.pending_rebind = None;
                        self.redraw_requests.push(binding.application());
                        NativeEventLoopDirective::WAIT
                    }
                    Ok(Err(error)) => {
                        std::mem::forget(error);
                        self.request_recovery();
                        NativeEventLoopDirective::EXIT
                    }
                    Err(LifecycleWindowTargetAccessError::RuntimeRecovery(_))
                    | Err(LifecycleWindowTargetAccessError::Protocol(_))
                    | Err(LifecycleWindowTargetAccessError::OperationPanicked) => {
                        self.request_recovery();
                        NativeEventLoopDirective::EXIT
                    }
                }
            }
            Ok(std::task::Poll::Ready(Err(error))) => {
                std::mem::forget(error);
                self.request_recovery();
                NativeEventLoopDirective::EXIT
            }
            Err(LifecycleWindowTargetAccessError::RuntimeRecovery(_))
            | Err(LifecycleWindowTargetAccessError::Protocol(_))
            | Err(LifecycleWindowTargetAccessError::OperationPanicked) => {
                self.request_recovery();
                NativeEventLoopDirective::EXIT
            }
        }
    }

    /// Headless counterpart of the real event-loop install callback used by contract tests.
    ///
    /// It follows the same bootstrap and lifecycle-port path as [`Self::install_window`], but the
    /// opaque target is only available to owner-crate tests.
    #[doc(hidden)]
    pub fn begin_opaque_window_install<T: 'static>(
        &mut self,
        binding: NativeWindowBinding,
        lease: NativeOpaqueWindowTargetLease,
        target: T,
        metrics: SurfaceMetrics,
    ) -> NativeWindowInstallOutcome {
        if !self.can_begin_install(binding) {
            return self.install_recovery();
        }
        let pending = match lease.begin_bootstrap(target, metrics, &mut self.backend_bootstrap) {
            Ok(pending) => pending,
            Err(failure) => return self.finish_bootstrap_start_failure(binding, failure),
        };
        self.retain_pending_install(binding, metrics, pending)
    }

    fn can_begin_install(&self, binding: NativeWindowBinding) -> bool {
        self.initial_window
            .as_ref()
            .is_some_and(|initial| initial.platform_window() == binding.application())
            && self.lifecycle_window.is_none()
            && self.pending_install.is_none()
            && self.pending_binding.is_none()
    }

    fn retain_pending_install(
        &mut self,
        binding: NativeWindowBinding,
        metrics: SurfaceMetrics,
        pending: PendingNativeWindowTargetBootstrap<S>,
    ) -> NativeWindowInstallOutcome {
        self.pending_binding = Some(binding);
        self.pending_metrics = Some(metrics);
        self.pending_install = Some(Box::pin(pending));
        NativeWindowInstallOutcome::pending(NativeEventLoopDirective::POLL)
    }

    fn install_recovery(&mut self) -> NativeWindowInstallOutcome {
        self.request_recovery();
        NativeWindowInstallOutcome::recovery_required(NativeEventLoopDirective::EXIT)
    }

    fn finish_bootstrap_start_failure(
        &mut self,
        binding: NativeWindowBinding,
        failure: Box<NativeWindowTargetBootstrapStartFailure<S::Error>>,
    ) -> NativeWindowInstallOutcome {
        if failure.binding() != binding {
            mem::forget(failure);
            return self.install_recovery();
        }
        match (*failure).into_failure().try_reclaim() {
            Ok(target) => self.finish_reclaimed_target(target),
            Err(failure) => {
                mem::forget(failure);
                self.install_recovery()
            }
        }
    }

    fn finish_bootstrap_failure(
        &mut self,
        binding: NativeWindowBinding,
        failure: NativeWindowTargetBootstrapFailure<S::Error, <S::Backend as RenderBackend>::Error>,
    ) -> NativeWindowInstallOutcome {
        if failure.binding() != binding {
            mem::forget(failure);
            return self.install_recovery();
        }
        let Some(failure) = failure.into_failure() else {
            return self.install_recovery();
        };
        match failure.try_reclaim() {
            Ok(target) => self.finish_reclaimed_target(target),
            Err(failure) => {
                mem::forget(failure);
                self.install_recovery()
            }
        }
    }

    fn finish_reclaimed_target<T>(&mut self, target: T) -> NativeWindowInstallOutcome {
        match catch_unwind(AssertUnwindSafe(|| drop(target))) {
            Ok(()) => {
                let initial_window = self.initial_window.take();
                match catch_unwind(AssertUnwindSafe(|| drop(initial_window))) {
                    Ok(()) => NativeWindowInstallOutcome::rejected(NativeEventLoopDirective::EXIT),
                    Err(panic) => {
                        mem::forget(panic);
                        self.install_recovery()
                    }
                }
            }
            Err(panic) => {
                mem::forget(panic);
                self.install_recovery()
            }
        }
    }

    fn request_recovery(&mut self) {
        if let Some(initial_window) = self.initial_window.take() {
            mem::forget(initial_window);
        }
        let _ = catch_unwind(AssertUnwindSafe(|| {
            self.lifecycle.request_recovery(
                fret_runtime::recovery::RecoveryMode::NativeRestart,
                fret_runtime::recovery::RecoveryTarget::Runtime,
                fret_runtime::RuntimeRestartReason::UiPlacementWorkFailed,
            )
        }));
    }

    fn poll_pending_install(&mut self, binding: NativeWindowBinding) -> NativeWindowInstallOutcome {
        if self.pending_binding != Some(binding) {
            return self.install_recovery();
        }
        let Some(mut pending) = self.pending_install.take() else {
            return self.install_recovery();
        };
        let polled = catch_unwind(AssertUnwindSafe(|| {
            let mut context = Context::from_waker(Waker::noop());
            Pin::as_mut(&mut pending).poll(&mut context)
        }));
        match polled {
            Ok(Poll::Pending) => {
                self.pending_install = Some(pending);
                NativeWindowInstallOutcome::pending(NativeEventLoopDirective::POLL)
            }
            Ok(Poll::Ready(Ok(prepared))) => {
                let metrics = self
                    .pending_metrics
                    .take()
                    .expect("a pending native install retains its metrics");
                self.pending_binding = None;
                self.install_prepared_target(binding, metrics, prepared)
            }
            Ok(Poll::Ready(Err(failure))) => {
                self.pending_metrics = None;
                self.pending_binding = None;
                self.finish_bootstrap_failure(binding, failure)
            }
            Err(panic) => {
                self.pending_metrics = None;
                self.pending_binding = None;
                mem::forget(panic);
                drop(pending);
                self.install_recovery()
            }
        }
    }

    fn install_prepared_target(
        &mut self,
        binding: NativeWindowBinding,
        metrics: SurfaceMetrics,
        prepared: PreparedNativeWindowTarget<S::Backend>,
    ) -> NativeWindowInstallOutcome {
        let installed = self
            .lifecycle
            .with_window_target_install(binding.application(), |port| prepared.install(port));
        let installed = match installed {
            Ok(Ok(installed)) if installed.binding() == binding => installed,
            Ok(Ok(installed)) => {
                drop(installed);
                return self.install_recovery();
            }
            Ok(Err(error)) => {
                mem::forget(error);
                return self.install_recovery();
            }
            Err(_) => return self.install_recovery(),
        };

        match self.open_initial_window(binding.application(), metrics) {
            Ok(()) => {
                NativeWindowInstallOutcome::accepted(installed, NativeEventLoopDirective::WAIT)
            }
            Err(()) => {
                drop(installed);
                self.install_recovery()
            }
        }
    }

    fn open_initial_window(
        &mut self,
        platform_window: AppWindowId,
        metrics: SurfaceMetrics,
    ) -> Result<(), ()> {
        let Some(bounds) = logical_bounds(metrics) else {
            self.request_recovery();
            return Err(());
        };
        let Some(initial) = self.initial_window.take() else {
            return Err(());
        };
        if initial.platform_window() != platform_window {
            self.initial_window = Some(initial);
            return Err(());
        }
        let Some((request, root_name)) = initial.into_lifecycle_request() else {
            return Err(());
        };
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            self.lifecycle
                .open_initial_window_batch(vec![request], move |cx| {
                    let window = cx.window(0).expect("the staged native Window must exist");
                    let root = cx.take_root(0).expect("the staged native root must exist");
                    let members = vec![InitialWindowUiBatchMember::new(
                        window.platform_window(),
                        bounds,
                        root_name,
                        root,
                    )];
                    let (port, authorization) = cx
                        .take_port_and_ui_authorization()
                        .expect("one exact native startup authorization");
                    port.ui_mut()
                        .publish_initial_window_batch(authorization, members)
                        .into_lifecycle_outcome(|_| LifecyclePortError::new(0x13_80))
                })
        }));
        match outcome {
            Ok(LifecycleInitialWindowBatchOpenOutcome::Committed { windows })
                if windows.len() == 1 =>
            {
                self.lifecycle_window = windows.first().copied();
                Ok(())
            }
            Ok(LifecycleInitialWindowBatchOpenOutcome::Rejected { values, .. }) => {
                discard_values(values);
                Err(())
            }
            Ok(LifecycleInitialWindowBatchOpenOutcome::RecoveryRequired { values, .. }) => {
                discard_recovery_values(values);
                Err(())
            }
            Ok(LifecycleInitialWindowBatchOpenOutcome::Committed { windows }) => {
                let _ = windows;
                Err(())
            }
            Err(panic) => {
                mem::forget(panic);
                Err(())
            }
        }
    }

    fn map_close(
        &mut self,
        outcome: LifecycleWindowCloseOutcome<LifecyclePortError>,
    ) -> NativeWindowCloseOutcome {
        match outcome {
            LifecycleWindowCloseOutcome::Pending { .. } => {
                NativeWindowCloseOutcome::pending(NativeEventLoopDirective::POLL)
            }
            LifecycleWindowCloseOutcome::Closed { .. } => {
                self.lifecycle_window = None;
                NativeWindowCloseOutcome::released(NativeEventLoopDirective::WAIT)
            }
            LifecycleWindowCloseOutcome::RecoveryRequired { closed, .. } => {
                if closed {
                    self.lifecycle_window = None;
                }
                NativeWindowCloseOutcome::recovery_required(closed, NativeEventLoopDirective::EXIT)
            }
            LifecycleWindowCloseOutcome::Rejected { .. } => {
                NativeWindowCloseOutcome::recovery_required(false, NativeEventLoopDirective::EXIT)
            }
        }
    }

    fn cancel_pending_install_for_close(&mut self) -> NativeWindowCloseOutcome {
        self.pending_install.take();
        self.pending_binding = None;
        self.pending_metrics = None;
        self.request_recovery();
        NativeWindowCloseOutcome::recovery_required(false, NativeEventLoopDirective::EXIT)
    }
}

impl<R, S> NativeEventLoopApplication for NativeLifecycleApplication<R, S>
where
    R: View + 'static,
    S: RenderBackendBootstrap,
    S::Future: Future<Output = Result<S::Backend, S::Error>> + 'static,
    S::Error: Debug,
    <S::Backend as RenderBackend>::Error: Debug,
{
    fn take_window_open_requests(&mut self) -> Vec<NativeWindowOpenRequest> {
        if self.initial_request_issued {
            return Vec::new();
        }
        let request = self
            .initial_window
            .as_mut()
            .and_then(NativeLifecycleInitialWindow::take_open_request);
        let Some(request) = request else {
            self.request_recovery();
            return Vec::new();
        };
        self.initial_request_issued = true;
        vec![request]
    }

    fn take_window_redraw_requests(&mut self) -> Vec<AppWindowId> {
        std::mem::take(&mut self.redraw_requests)
    }

    fn install_window(
        &mut self,
        binding: NativeWindowBinding,
        target: NativeWindowTargetLease<'_>,
    ) -> NativeWindowInstallOutcome {
        if !self.can_begin_install(binding) {
            return self.install_recovery();
        }
        let metrics = target.metrics();
        let pending = match target.begin_bootstrap(&mut self.backend_bootstrap) {
            Ok(pending) => pending,
            Err(failure) => return self.finish_bootstrap_start_failure(binding, failure),
        };
        self.retain_pending_install(binding, metrics, pending)
    }

    fn poll_window_install(&mut self, binding: NativeWindowBinding) -> NativeWindowInstallOutcome {
        self.poll_pending_install(binding)
    }

    fn dispatch_window_event(
        &mut self,
        binding: NativeWindowBinding,
        event: &WindowEvent,
    ) -> NativeEventLoopDirective {
        let pending_rebind = self
            .pending_rebind
            .as_ref()
            .filter(|pending| pending.binding == binding)
            .map(|pending| {
                (
                    pending.window,
                    pending
                        .deferred_metrics
                        .map(DeferredNativeMetricsEvent::metrics),
                )
            });
        if let Some((window, queued_basis)) = pending_rebind {
            let basis = match queued_basis {
                Some(basis) => basis,
                None => match self.lifecycle.with_window_target(window, |_, target| {
                    NativeSurfaceMetricState::from_metrics(target.renderer().metrics())
                }) {
                    Ok(basis) => basis,
                    Err(_) => {
                        self.request_recovery();
                        return NativeEventLoopDirective::EXIT;
                    }
                },
            };
            if let Some(deferred) = DeferredNativeMetricsEvent::from_window_event(basis, event) {
                self.pending_rebind
                    .as_mut()
                    .expect("a deferred metrics event retains its rebind transaction")
                    .deferred_metrics
                    .replace(deferred);
            }
            return NativeEventLoopDirective::POLL;
        }

        let Some(window) = self
            .lifecycle_window
            .filter(|window| window.platform_window() == binding.application())
        else {
            return NativeEventLoopDirective::EXIT;
        };

        let translated = self.lifecycle.with_window_target(window, |_, target| {
            crate::window_metrics::translate_event(target, event)
        });
        match translated {
            Ok(Ok(Some(event))) => {
                self.frame_driver.enqueue_window_event(window, event);
                NativeEventLoopDirective::WAIT
            }
            Ok(Ok(None)) => NativeEventLoopDirective::WAIT,
            Ok(Err(_)) | Err(_) => {
                self.request_recovery();
                NativeEventLoopDirective::EXIT
            }
        }
    }

    fn drive_window_frame(&mut self, binding: NativeWindowBinding) -> NativeEventLoopDirective {
        let Some(window) = self.lifecycle_window else {
            return NativeEventLoopDirective::EXIT;
        };
        if window.platform_window() != binding.application() {
            return NativeEventLoopDirective::EXIT;
        }
        if self
            .pending_rebind
            .as_ref()
            .is_some_and(|pending| pending.binding == binding)
        {
            return NativeEventLoopDirective::POLL;
        }
        match self.frame_driver.drive_window(&mut self.lifecycle, window) {
            Ok(outcome) => {
                if outcome.needs_poll() || outcome.needs_redraw() {
                    NativeEventLoopDirective::POLL
                } else {
                    NativeEventLoopDirective::WAIT
                }
            }
            Err(error) if *error.source() == NativeLifecycleFrameFailure::RebindRequired => {
                self.begin_window_rebind(binding)
            }
            Err(_) => NativeEventLoopDirective::EXIT,
        }
    }

    fn begin_window_close(&mut self, binding: NativeWindowBinding) -> NativeWindowCloseOutcome {
        if self
            .pending_rebind
            .as_ref()
            .is_some_and(|pending| pending.binding == binding)
        {
            self.request_recovery();
            return NativeWindowCloseOutcome::recovery_required(
                false,
                NativeEventLoopDirective::EXIT,
            );
        }
        if self.pending_binding == Some(binding) {
            return self.cancel_pending_install_for_close();
        }
        let Some(window) = self.lifecycle_window else {
            return NativeWindowCloseOutcome::recovery_required(
                false,
                NativeEventLoopDirective::EXIT,
            );
        };
        if window.platform_window() != binding.application() {
            return NativeWindowCloseOutcome::recovery_required(
                false,
                NativeEventLoopDirective::EXIT,
            );
        }
        let outcome = self.lifecycle.close_window(window);
        self.map_close(outcome)
    }

    fn poll_window_close(&mut self, binding: NativeWindowBinding) -> NativeWindowCloseOutcome {
        if self.pending_binding == Some(binding) {
            return self.cancel_pending_install_for_close();
        }
        let Some(window) = self.lifecycle_window else {
            return NativeWindowCloseOutcome::recovery_required(
                false,
                NativeEventLoopDirective::EXIT,
            );
        };
        if window.platform_window() != binding.application() {
            return NativeWindowCloseOutcome::recovery_required(
                false,
                NativeEventLoopDirective::EXIT,
            );
        }
        let outcome = self.lifecycle.poll_window_close(window);
        self.map_close(outcome)
    }

    fn window_destroyed(
        &mut self,
        binding: NativeWindowBinding,
        disposition: NativeWindowDestroyedDisposition,
    ) -> NativeEventLoopDirective {
        if disposition == NativeWindowDestroyedDisposition::AfterRelease
            && self
                .lifecycle_window
                .is_some_and(|window| window.platform_window() == binding.application())
        {
            self.lifecycle_window = None;
            NativeEventLoopDirective::WAIT
        } else if disposition == NativeWindowDestroyedDisposition::BeforeRelease {
            self.request_recovery();
            NativeEventLoopDirective::EXIT
        } else {
            NativeEventLoopDirective::WAIT
        }
    }

    fn window_request_rejected(
        &mut self,
        _rejected: Box<crate::event_loop::NativeWindowOpenRejected>,
    ) -> NativeEventLoopDirective {
        NativeEventLoopDirective::EXIT
    }

    fn window_creation_failed(
        &mut self,
        _application: AppWindowId,
        _error: &winit::error::RequestError,
    ) -> NativeEventLoopDirective {
        self.request_recovery();
        NativeEventLoopDirective::EXIT
    }

    fn window_registration_failed(
        &mut self,
        _application: AppWindowId,
        _native: winit::window::WindowId,
        _error: crate::event_loop::NativeWindowRegistrationError,
    ) -> NativeEventLoopDirective {
        self.request_recovery();
        NativeEventLoopDirective::EXIT
    }

    fn poll_host(&mut self) -> NativeEventLoopDirective {
        if self.recovery_requested() {
            return NativeEventLoopDirective::EXIT;
        }
        let rebind_directive = self.poll_pending_rebind();
        if rebind_directive.exits() || self.pending_rebind.is_some() {
            return rebind_directive;
        }
        if self.lifecycle.poll_async_work().needs_repoll() {
            rebind_directive.merge(NativeEventLoopDirective::POLL)
        } else {
            rebind_directive
        }
    }

    fn new_events(&mut self, _cause: StartCause) -> NativeEventLoopDirective {
        NativeEventLoopDirective::WAIT
    }

    fn resumed(&mut self) -> NativeEventLoopDirective {
        NativeEventLoopDirective::WAIT
    }

    fn surfaces_available(&mut self) -> NativeEventLoopDirective {
        NativeEventLoopDirective::WAIT
    }

    fn surfaces_destroyed(&mut self) -> NativeEventLoopDirective {
        if self.lifecycle_window.is_some() {
            self.request_recovery();
            NativeEventLoopDirective::EXIT
        } else {
            NativeEventLoopDirective::WAIT
        }
    }
}

fn logical_bounds(metrics: SurfaceMetrics) -> Option<Rect> {
    let (width, height) = metrics.physical_size();
    let scale = metrics.scale_factor();
    let logical_width = f64::from(width) / scale;
    let logical_height = f64::from(height) / scale;
    if scale > f64::from(f32::MAX)
        || !logical_width.is_finite()
        || !logical_height.is_finite()
        || logical_width > f64::from(f32::MAX)
        || logical_height > f64::from(f32::MAX)
    {
        return None;
    }
    Some(Rect::new(
        Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(logical_width as f32), Px(logical_height as f32)),
    ))
}

fn discard_values<T>(values: Vec<T>) {
    if let Err(panic) = catch_unwind(AssertUnwindSafe(|| drop(values))) {
        mem::forget(panic);
    }
}

fn discard_recovery_values<T>(values: Vec<Option<T>>) {
    if let Err(panic) = catch_unwind(AssertUnwindSafe(|| drop(values))) {
        mem::forget(panic);
    }
}
