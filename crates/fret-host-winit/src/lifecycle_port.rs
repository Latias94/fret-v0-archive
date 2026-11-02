//! Native lifecycle port backed by host-owned Window targets.
//!
//! `ApplicationLifecycle` owns the logical Window, UI authority, and the target value after
//! preparation. This port owns only the native target mechanics and injected renderer. Runtime UI
//! retirement is requested through the lifecycle's existing safe port method; the target is not
//! dropped until both runtime retirement and renderer release acknowledgement have completed.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::task::Poll;

use fret_core::{AppWindowId, Event, Point, Px, Rect, Size};
use fret_render::{
    BackendFailure, ClearColor, PresentationTicket, RenderBackend, RenderError, RenderFrame,
    RenderFrameId, RenderFrameSource, SurfaceClockTick, SurfaceMetrics, SurfaceReleaseDeadline,
    SurfaceReleaseDisposition,
};
use fret_runtime::Application;
use fret_runtime::lifecycle::{
    ApplicationLifecycleFramePort, ApplicationLifecycleInputPort, ApplicationLifecyclePort,
    LifecyclePortError, LifecycleWindowId, LifecycleWindowInvalidationBatch,
    LifecycleWindowPublication, LifecycleWindowRetirement, LifecycleWindowRetirementToken,
};
use fret_runtime::owner::CodeOrigin;
use fret_runtime::platform_completion::{
    PlatformCompletion, PlatformCompletionDrainReport, PlatformCompletionPayload,
};
use fret_runtime::recovery::RecoveryActivityKind;
use fret_runtime::window_publication::{WindowPublicationId, WindowUiAuthority};
use winit::window::Window;

use crate::completions::NativePlatformCompletionQueue;
use crate::render_driver::{NativeRenderDriver, NativeRenderError};
use crate::window_install::NativeWindowInstallIdentity;
use crate::window_metrics::{NativeInputGeometry, NativeSurfaceMetricState};
use fret_ui::publication::{LifecycleWindowUiStore, PreparedLifecycleWindowUiRetirement};

const PORT_MISSING_TARGET: u32 = 0x13_01;
const PORT_BAD_RETIREMENT: u32 = 0x13_03;
const PORT_RENDER_RELEASE: u32 = 0x13_04;
const PORT_RUNTIME_RETIREMENT: u32 = 0x13_05;
const PORT_TARGET_RELEASE: u32 = 0x13_06;
pub(crate) const PORT_TARGET_RELEASE_PENDING: u32 = 0x13_0e;
const PORT_UI_INPUT: u32 = 0x13_07;
const PORT_UI_PUBLICATION: u32 = 0x13_08;
const PORT_PRESENT_ABANDON: u32 = 0x13_0d;
const PORT_UI_LAYOUT: u32 = 0x13_09;
const PORT_UI_PAINT: u32 = 0x13_0a;
const PORT_RENDER_FRAME: u32 = 0x13_0b;
const PORT_PRESENT_FRAME: u32 = 0x13_0c;
pub(crate) const PORT_BACKEND_HEALTH: u32 = 0x13_0f;

/// Exact native presentation authority retained between the render and present frame phases.
#[doc(hidden)]
#[must_use = "a native Window presentation must be presented or retained for recovery"]
pub struct NativeWindowPresentation {
    window: LifecycleWindowId,
    publication: WindowPublicationId,
    ticket: PresentationTicket,
    text_input: Option<fret_ui::publication::WindowTextInputFeedback>,
}

pub(crate) struct PresentedTextInputFeedback {
    pub(crate) window: LifecycleWindowId,
    pub(crate) coordinates: fret_render::SurfaceCoordinates,
    pub(crate) metrics: SurfaceMetrics,
    pub(crate) input: fret_ui::publication::WindowTextInputFeedback,
}

impl std::fmt::Debug for NativeWindowPresentation {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("NativeWindowPresentation")
            .field("window", &self.window)
            .field("publication", &self.publication)
            .field("frame", &self.ticket.frame_id())
            .finish()
    }
}

/// Registration failure while handing a host Window to the lifecycle port.
#[derive(Debug)]
pub enum NativePortRegistrationError<B: RenderBackend> {
    Duplicate {
        platform_window: AppWindowId,
        target: Box<NativeWindowTarget<B>>,
    },
}

/// Failure while binding a registered target to its injected renderer.
#[derive(Debug)]
pub enum NativePortTargetBindError<B: RenderBackend> {
    Missing {
        platform_window: AppWindowId,
    },
    Rejected {
        platform_window: AppWindowId,
        error: Box<NativeRenderError<B::Error>>,
    },
    RecoveryRequired {
        target: Box<NativeWindowTarget<B>>,
        error: Box<NativeRenderError<B::Error>>,
    },
}

struct NativeRetirement {
    token: u64,
    window: LifecycleWindowId,
    publication: LifecycleWindowPublication,
    ui: PreparedLifecycleWindowUiRetirement,
    ui_complete: bool,
    ui_recovery_required: bool,
    render_recovery_required: bool,
}

/// One native Window target prepared for the runtime lifecycle.
#[doc(hidden)]
pub struct NativeWindowTarget<B: RenderBackend> {
    platform_window: AppWindowId,
    render: NativeRenderDriver<B>,
    install_identity: Option<Rc<NativeWindowInstallIdentity>>,
    retirement: Option<NativeRetirement>,
    // One deterministic release poll budget per target; sibling work cannot spend these ticks.
    clock: SurfaceClockTick,
    unpublished_release_attempted: bool,
    unpublished_release_failed: bool,
    text_input_feedback: Option<PresentedTextInputFeedback>,
    input_geometry: Option<NativeInputGeometry>,
    layout_geometry: Option<NativeInputGeometry>,
}

impl<B: RenderBackend> std::fmt::Debug for NativeWindowTarget<B> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("NativeWindowTarget")
            .field("platform_window", &self.platform_window)
            .field("release_started", &self.render.release_started())
            .field("release_complete", &self.render.release_complete())
            .finish()
    }
}

impl<B: RenderBackend> NativeWindowTarget<B> {
    fn new(platform_window: AppWindowId, render: NativeRenderDriver<B>) -> Self {
        let input_geometry =
            NativeSurfaceMetricState::from_metrics(render.metrics()).input_geometry();
        Self {
            platform_window,
            render,
            install_identity: None,
            retirement: None,
            clock: SurfaceClockTick::new(0),
            unpublished_release_attempted: false,
            unpublished_release_failed: false,
            text_input_feedback: None,
            input_geometry,
            layout_geometry: None,
        }
    }

    fn for_install(
        identity: Rc<NativeWindowInstallIdentity>,
        render: NativeRenderDriver<B>,
    ) -> Self {
        let mut target = Self::new(identity.binding().application(), render);
        target.install_identity = Some(identity);
        target
    }

    fn mark_installed(&self) {
        if let Some(identity) = &self.install_identity {
            identity.mark_installed(&self.render);
        }
    }

    #[doc(hidden)]
    pub const fn platform_window(&self) -> AppWindowId {
        self.platform_window
    }

    #[doc(hidden)]
    pub fn renderer(&self) -> &NativeRenderDriver<B> {
        &self.render
    }

    #[doc(hidden)]
    pub fn renderer_mut(&mut self) -> &mut NativeRenderDriver<B> {
        &mut self.render
    }

    pub(crate) fn text_input_feedback(&self) -> Option<&PresentedTextInputFeedback> {
        self.text_input_feedback.as_ref().filter(|feedback| {
            self.retirement.is_none()
                && self.render.coordinates().ok() == Some(feedback.coordinates)
                && self.render.metrics() == feedback.metrics
        })
    }

    fn advance_clock(&mut self) {
        self.clock = SurfaceClockTick::new(self.clock.get().saturating_add(1));
    }

    fn release_deadline(&self, grace_ticks: u64) -> SurfaceReleaseDeadline {
        SurfaceReleaseDeadline::at(SurfaceClockTick::new(
            self.clock.get().saturating_add(grace_ticks),
        ))
    }

    fn begin_retirement(
        &mut self,
        retirement: &LifecycleWindowRetirementToken,
        window: LifecycleWindowId,
        publication: LifecycleWindowPublication,
        ui: PreparedLifecycleWindowUiRetirement,
        deadline: SurfaceReleaseDeadline,
    ) -> Result<(), ()> {
        if self.retirement.is_some() {
            return Err(());
        }
        self.text_input_feedback = None;
        let render_recovery_required = match self.render.begin_release(
            SurfaceReleaseDisposition::CloseTarget,
            deadline,
            self.clock,
        ) {
            Ok(())
            | Err(NativeRenderError::ReleaseStartRejected(
                fret_render::SurfaceReleaseStartRejection::PresentationPending,
            )) => false,
            Err(error) => {
                // The coordinator may have crossed an irreversible backend boundary. Keep its
                // target and UI plan under lifecycle custody and do not run backend error Drop
                // glue while recovery is being established.
                std::mem::forget(error);
                true
            }
        };
        self.retirement = Some(NativeRetirement {
            token: retirement.raw(),
            window,
            publication,
            ui,
            ui_complete: false,
            ui_recovery_required: false,
            render_recovery_required,
        });
        Ok(())
    }

    fn poll_render_release(&mut self) -> Poll<Result<(), NativeRenderError<B::Error>>> {
        match self.render.poll_release(self.clock) {
            Poll::Pending => Poll::Pending,
            Poll::Ready(Ok(SurfaceReleaseDisposition::CloseTarget)) => {
                if let Some(identity) = &self.install_identity {
                    identity.mark_released(&self.render);
                }
                Poll::Ready(Ok(()))
            }
            Poll::Ready(Ok(SurfaceReleaseDisposition::Rebind)) => {
                Poll::Ready(Err(NativeRenderError::InvalidState(
                    "Window retirement requires a CloseTarget acknowledgement",
                )))
            }
            Poll::Ready(Err(error)) => Poll::Ready(Err(error)),
        }
    }

    fn retirement_matches(
        &self,
        retirement: &LifecycleWindowRetirementToken,
        window: LifecycleWindowId,
        publication: LifecycleWindowPublication,
    ) -> bool {
        self.retirement.as_ref().is_some_and(|active| {
            active.token == retirement.raw()
                && active.window == window
                && active.publication == publication
        })
    }

    fn poll_unpublished_release(
        &mut self,
        grace_ticks: u64,
    ) -> Poll<Result<(), LifecyclePortError>> {
        if self.unpublished_release_failed || self.retirement.is_some() {
            return Poll::Ready(Err(LifecyclePortError::new(PORT_TARGET_RELEASE)));
        }
        // Set the guard before backend work. An escaping panic cannot authorize another try.
        self.unpublished_release_failed = true;
        self.advance_clock();
        let start = if self.render.release_started() || self.unpublished_release_attempted {
            Ok(())
        } else {
            self.unpublished_release_attempted = true;
            self.render.begin_release(
                SurfaceReleaseDisposition::CloseTarget,
                self.release_deadline(grace_ticks),
                self.clock,
            )
        };
        match start {
            Ok(())
            | Err(NativeRenderError::ReleaseStartRejected(
                fret_render::SurfaceReleaseStartRejection::PresentationPending,
            )) => {}
            Err(error) => {
                std::mem::forget(error);
                return Poll::Ready(Err(LifecyclePortError::new(PORT_TARGET_RELEASE)));
            }
        }
        // Even an unbound target goes through begin_release: its driver authenticates that no
        // backend binding exists and prevents a later bind after the identity reports release.
        match self.poll_render_release() {
            Poll::Pending => {
                self.unpublished_release_failed = false;
                Poll::Pending
            }
            Poll::Ready(Ok(())) => {
                self.unpublished_release_failed = false;
                Poll::Ready(Ok(()))
            }
            Poll::Ready(Err(error)) => {
                std::mem::forget(error);
                Poll::Ready(Err(LifecyclePortError::new(PORT_TARGET_RELEASE)))
            }
        }
    }
}

pub(crate) enum NativePendingTargetRelease {
    Missing,
    Pending,
    Released,
    Retained,
}

/// Restricted access to targets not yet consumed by runtime. Sharing this registry preserves
/// custody after runtime recovery fences ordinary target installation; it grants no UI access.
pub(crate) struct NativePendingTargetCleanup<B: RenderBackend> {
    targets: Rc<RefCell<HashMap<AppWindowId, NativeWindowTarget<B>>>>,
    release_grace_ticks: u64,
}

impl<B: RenderBackend> NativePendingTargetCleanup<B> {
    pub(crate) fn is_empty(&self) -> bool {
        self.targets.borrow().is_empty()
    }

    pub(crate) fn poll_installed_release(
        &mut self,
        installed: &crate::window_install::NativeWindowInstalled,
    ) -> NativePendingTargetRelease {
        let binding = installed.binding();
        let matches = self
            .targets
            .borrow()
            .get(&binding.application())
            .map(|target| {
                target
                    .install_identity
                    .as_ref()
                    .is_some_and(|identity| installed.matches(identity, binding))
            });
        match matches {
            Some(true) => self.poll_release(binding.application()),
            Some(false) => NativePendingTargetRelease::Retained,
            None => NativePendingTargetRelease::Missing,
        }
    }

    pub(crate) fn register_driver(
        &mut self,
        identity: Rc<NativeWindowInstallIdentity>,
        driver: NativeRenderDriver<B>,
    ) -> Result<(), NativePortRegistrationError<B>> {
        let platform_window = identity.binding().application();
        let mut targets = self.targets.borrow_mut();
        let target = NativeWindowTarget::for_install(identity, driver);
        if targets.contains_key(&platform_window) {
            return Err(NativePortRegistrationError::Duplicate {
                platform_window,
                target: Box::new(target),
            });
        }
        target.mark_installed();
        targets.insert(platform_window, target);
        Ok(())
    }

    pub(crate) fn poll_release(&mut self, window: AppWindowId) -> NativePendingTargetRelease {
        let mut targets = self.targets.borrow_mut();
        let Some(target) = targets.get_mut(&window) else {
            return NativePendingTargetRelease::Missing;
        };
        match target.poll_unpublished_release(self.release_grace_ticks) {
            Poll::Pending => NativePendingTargetRelease::Pending,
            Poll::Ready(Ok(())) => {
                // The driver certified no binding or consumed its exact CloseTarget ack.
                let target = targets.remove(&window);
                drop(targets);
                match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(target))) {
                    Ok(()) => NativePendingTargetRelease::Released,
                    Err(panic) => {
                        std::mem::forget(panic);
                        NativePendingTargetRelease::Retained
                    }
                }
            }
            Poll::Ready(Err(_)) => NativePendingTargetRelease::Retained,
        }
    }
}

/// Winit/native lifecycle port with deterministic target retention and release ordering.
pub struct NativeLifecyclePort<B: RenderBackend> {
    pending_targets: Rc<RefCell<HashMap<AppWindowId, NativeWindowTarget<B>>>>,
    ui: LifecycleWindowUiStore,
    completions: NativePlatformCompletionQueue,
    release_grace_ticks: u64,
}

impl<B: RenderBackend> Default for NativeLifecyclePort<B> {
    fn default() -> Self {
        Self::new()
    }
}

impl<B: RenderBackend> NativeLifecyclePort<B> {
    pub fn new() -> Self {
        Self {
            pending_targets: Rc::new(RefCell::new(HashMap::new())),
            ui: LifecycleWindowUiStore::new(),
            completions: NativePlatformCompletionQueue::default(),
            release_grace_ticks: 8,
        }
    }

    /// Configure the deterministic per-target release poll budget used by future retirements.
    /// Polling a sibling does not advance this target's clock; these ticks are not wall time.
    pub const fn with_release_grace_ticks(mut self, ticks: u64) -> Self {
        self.release_grace_ticks = ticks;
        self
    }

    /// Register a real winit Window before the lifecycle consumes its target.
    pub fn register_window(
        &mut self,
        platform_window: AppWindowId,
        window: Box<dyn Window>,
        metrics: SurfaceMetrics,
        backend: B,
    ) -> Result<(), NativePortRegistrationError<B>> {
        self.register_target(
            platform_window,
            NativeWindowTarget::new(
                platform_window,
                NativeRenderDriver::new(window, metrics, backend),
            ),
        )
    }

    /// Register the exact event-loop target and retain its install identity with runtime custody.
    /// Real Window drivers keep their strong Window reference until renderer release completes.
    pub(crate) fn register_installed_driver(
        &mut self,
        identity: Rc<NativeWindowInstallIdentity>,
        driver: NativeRenderDriver<B>,
    ) -> Result<(), NativePortRegistrationError<B>> {
        let platform_window = identity.binding().application();
        self.register_target(
            platform_window,
            NativeWindowTarget::for_install(identity, driver),
        )
    }

    /// Register a headless target for a mock renderer or lifecycle contract test.
    #[doc(hidden)]
    pub fn register_opaque<T: 'static>(
        &mut self,
        platform_window: AppWindowId,
        target: T,
        metrics: SurfaceMetrics,
        backend: B,
    ) -> Result<(), NativePortRegistrationError<B>> {
        self.register_target(
            platform_window,
            NativeWindowTarget::new(
                platform_window,
                NativeRenderDriver::new_opaque(target, metrics, backend),
            ),
        )
    }

    /// Register a driver produced by the asynchronous backend bootstrap path.
    #[doc(hidden)]
    pub fn register_driver(
        &mut self,
        platform_window: AppWindowId,
        driver: NativeRenderDriver<B>,
    ) -> Result<(), NativePortRegistrationError<B>> {
        self.register_target(
            platform_window,
            NativeWindowTarget::new(platform_window, driver),
        )
    }

    fn register_target(
        &mut self,
        platform_window: AppWindowId,
        target: NativeWindowTarget<B>,
    ) -> Result<(), NativePortRegistrationError<B>> {
        let mut targets = self.pending_targets.borrow_mut();
        if targets.contains_key(&platform_window) {
            return Err(NativePortRegistrationError::Duplicate {
                platform_window,
                target: Box::new(target),
            });
        }
        target.mark_installed();
        targets.insert(platform_window, target);
        Ok(())
    }

    pub fn pending_target_count(&self) -> usize {
        self.pending_targets.borrow().len()
    }

    pub(crate) fn initial_target_cleanup(&self) -> NativePendingTargetCleanup<B> {
        NativePendingTargetCleanup {
            targets: Rc::clone(&self.pending_targets),
            release_grace_ticks: self.release_grace_ticks,
        }
    }

    /// Bind one registered target on the native event-loop thread before lifecycle opening. A
    /// failed bind returns the exact target custody instead of dropping it.
    pub fn bind_registered_target(
        &mut self,
        platform_window: AppWindowId,
    ) -> Result<(), NativePortTargetBindError<B>> {
        let mut target = self
            .pending_targets
            .borrow_mut()
            .remove(&platform_window)
            .ok_or(NativePortTargetBindError::Missing { platform_window })?;
        match target.render.bind() {
            Ok(()) => {
                self.pending_targets
                    .borrow_mut()
                    .insert(platform_window, target);
                Ok(())
            }
            Err(error) => {
                if target.render.can_drop_target() {
                    self.pending_targets
                        .borrow_mut()
                        .insert(platform_window, target);
                    Err(NativePortTargetBindError::Rejected {
                        platform_window,
                        error: Box::new(error),
                    })
                } else {
                    Err(NativePortTargetBindError::RecoveryRequired {
                        target: Box::new(target),
                        error: Box::new(error),
                    })
                }
            }
        }
    }

    /// Borrow the sole UI product store while a lifecycle startup/publication callback holds the
    /// matching authorization.
    #[doc(hidden)]
    pub fn ui_mut(&mut self) -> &mut LifecycleWindowUiStore {
        &mut self.ui
    }

    #[doc(hidden)]
    pub fn ui_is_empty(&self) -> bool {
        self.ui.is_empty()
    }

    pub(crate) fn check_backend_health(
        &mut self,
        target: &mut NativeWindowTarget<B>,
    ) -> Result<(), LifecyclePortError> {
        target.render.check_health().map_err(|error| {
            if native_render_error_requires_rebind(&error) {
                LifecyclePortError::rebind_required(PORT_BACKEND_HEALTH)
            } else if matches!(
                error,
                NativeRenderError::Render(RenderError::Backend {
                    failure: BackendFailure::Transient,
                    ..
                })
            ) {
                LifecyclePortError::new(PORT_BACKEND_HEALTH)
            } else {
                LifecyclePortError::fatal(PORT_BACKEND_HEALTH)
            }
        })
    }

    /// Queue one runtime-sealed platform completion for the next native frame turn.
    #[doc(hidden)]
    pub fn enqueue_platform_completion(
        &mut self,
        completion: fret_runtime::platform_completion::PlatformCompletion,
    ) {
        self.completions.enqueue(completion);
    }

    /// Number of platform completions waiting on the native event-loop port.
    #[doc(hidden)]
    pub fn pending_platform_completion_count(&self) -> usize {
        self.completions.pending_len()
    }

    pub(crate) fn begin_window_rebind(
        &mut self,
        target: &mut NativeWindowTarget<B>,
    ) -> Result<(), NativeRenderError<B::Error>> {
        target.render.begin_release(
            SurfaceReleaseDisposition::Rebind,
            target.release_deadline(self.release_grace_ticks),
            target.clock,
        )
    }

    pub(crate) fn poll_window_rebind(
        &mut self,
        target: &mut NativeWindowTarget<B>,
    ) -> Poll<Result<(), NativeRenderError<B::Error>>> {
        target.advance_clock();
        match target.render.poll_release(target.clock) {
            Poll::Pending => Poll::Pending,
            Poll::Ready(Ok(SurfaceReleaseDisposition::Rebind)) => {
                Poll::Ready(target.render.rebind())
            }
            Poll::Ready(Ok(SurfaceReleaseDisposition::CloseTarget)) => {
                Poll::Ready(Err(NativeRenderError::InvalidState(
                    "a rebind transaction received a CloseTarget acknowledgement",
                )))
            }
            Poll::Ready(Err(error)) => Poll::Ready(Err(error)),
        }
    }
}

impl<B: RenderBackend> ApplicationLifecyclePort for NativeLifecyclePort<B> {
    type WindowTarget = NativeWindowTarget<B>;

    fn check_initial_window_target(
        &mut self,
        target: &mut Self::WindowTarget,
    ) -> Result<(), LifecyclePortError> {
        self.check_backend_health(target)
    }

    fn prepare_window_target(
        &mut self,
        platform_window: AppWindowId,
    ) -> Result<Self::WindowTarget, LifecyclePortError> {
        self.pending_targets
            .borrow_mut()
            .remove(&platform_window)
            .ok_or_else(|| LifecyclePortError::new(PORT_MISSING_TARGET))
    }

    fn release_window_target(
        &mut self,
        target: &mut Self::WindowTarget,
    ) -> Result<(), LifecyclePortError> {
        match target.poll_unpublished_release(self.release_grace_ticks) {
            Poll::Ready(result) => result,
            // The runtime's existing rollback protocol quarantines retryable targets.
            Poll::Pending => Err(LifecyclePortError::new(PORT_TARGET_RELEASE_PENDING)),
        }
    }

    fn begin_window_retirement(
        &mut self,
        app: &mut Application,
        authority: &WindowUiAuthority,
        target: &mut Self::WindowTarget,
        retirement: &LifecycleWindowRetirementToken,
        window: LifecycleWindowId,
        publication: LifecycleWindowPublication,
    ) -> Result<(), LifecyclePortError> {
        if target.platform_window != window.platform_window() {
            return Err(LifecyclePortError::new(PORT_BAD_RETIREMENT));
        }
        let LifecycleWindowPublication::Known(publication_id) = publication else {
            return Err(LifecyclePortError::new(PORT_BAD_RETIREMENT));
        };
        let ui = self
            .ui
            .prepare_window_retirement(
                app,
                authority,
                window.platform_window(),
                window.scope(),
                publication_id,
            )
            .map_err(|_| LifecyclePortError::new(PORT_RUNTIME_RETIREMENT))?;
        target
            .begin_retirement(
                retirement,
                window,
                publication,
                ui,
                target.release_deadline(self.release_grace_ticks),
            )
            .map_err(|()| LifecyclePortError::new(PORT_BAD_RETIREMENT))
    }

    fn poll_window_retirement(
        &mut self,
        app: &mut Application,
        authority: &WindowUiAuthority,
        target: &mut Self::WindowTarget,
        retirement: &LifecycleWindowRetirementToken,
        window: LifecycleWindowId,
        publication: LifecycleWindowPublication,
    ) -> LifecycleWindowRetirement<LifecyclePortError> {
        if target.platform_window != window.platform_window()
            || !target.retirement_matches(retirement, window, publication)
        {
            return LifecycleWindowRetirement::RecoveryRequired(LifecyclePortError::new(
                PORT_BAD_RETIREMENT,
            ));
        }

        target.advance_clock();
        let Some(mut active) = target.retirement.take() else {
            return LifecycleWindowRetirement::RecoveryRequired(LifecyclePortError::new(
                PORT_BAD_RETIREMENT,
            ));
        };

        if !active.ui_complete {
            match self.ui.poll_window_retirement(
                app,
                target.render.services().ui(),
                authority,
                &mut active.ui,
            ) {
                Ok(Some(status)) => {
                    active.ui_complete = true;
                    active.ui_recovery_required |= status.recovery_required();
                }
                Ok(None) => {}
                Err(error) => {
                    std::mem::forget(error);
                    target.retirement = Some(active);
                    return LifecycleWindowRetirement::RecoveryRequired(LifecyclePortError::new(
                        PORT_RUNTIME_RETIREMENT,
                    ));
                }
            }
        }

        if !active.render_recovery_required {
            match target.poll_render_release() {
                Poll::Pending => {}
                Poll::Ready(Ok(())) => {}
                Poll::Ready(Err(error)) => {
                    std::mem::forget(error);
                    active.render_recovery_required = true;
                }
            }
        }

        if active.render_recovery_required {
            target.retirement = Some(active);
            return LifecycleWindowRetirement::RecoveryRequired(LifecyclePortError::new(
                PORT_RENDER_RELEASE,
            ));
        }
        if !active.ui_complete || !target.render.release_complete() {
            target.retirement = Some(active);
            return LifecycleWindowRetirement::Pending;
        }

        LifecycleWindowRetirement::Retired {
            recovery_required: active.ui_recovery_required || app.restart_reason().is_some(),
        }
    }
}

impl<B: RenderBackend> ApplicationLifecycleInputPort for NativeLifecyclePort<B> {
    fn enqueue_platform_completion(
        &mut self,
        completion: PlatformCompletion,
    ) -> Result<(), PlatformCompletion> {
        self.completions.enqueue(completion);
        Ok(())
    }

    fn drain_platform_completions<F>(
        &mut self,
        app: &mut Application,
        budget: usize,
        dispatch: F,
    ) -> PlatformCompletionDrainReport
    where
        F: FnMut(&mut Application, CodeOrigin, AppWindowId, PlatformCompletionPayload),
    {
        self.completions.drain(app, budget, dispatch)
    }

    fn republish_window(
        &mut self,
        app: &mut Application,
        authority: &WindowUiAuthority,
        target: &mut Self::WindowTarget,
        window: LifecycleWindowId,
        invalidations: &LifecycleWindowInvalidationBatch,
    ) -> Result<WindowPublicationId, LifecyclePortError> {
        if target.platform_window != window.platform_window() || target.retirement.is_some() {
            return Err(LifecyclePortError::new(PORT_BAD_RETIREMENT));
        }
        self.check_backend_health(target)?;
        self.ui
            .republish_window(
                app,
                target.render.services().ui(),
                authority,
                window.platform_window(),
                invalidations,
            )
            .map_err(|_| LifecyclePortError::new(PORT_UI_PUBLICATION))
    }

    fn dispatch_window_event(
        &mut self,
        app: &mut Application,
        authority: &WindowUiAuthority,
        target: &mut Self::WindowTarget,
        window: LifecycleWindowId,
        _publication: LifecycleWindowPublication,
        event: &Event,
    ) -> Result<(), LifecyclePortError> {
        if target.platform_window != window.platform_window() || target.retirement.is_some() {
            return Err(LifecyclePortError::new(PORT_BAD_RETIREMENT));
        }
        self.check_backend_health(target)?;
        let input_geometry = target
            .input_geometry
            .ok_or_else(|| LifecyclePortError::new(PORT_UI_INPUT))?
            .with_event(event)
            .map_err(|_| LifecyclePortError::new(PORT_UI_INPUT))?;
        target.input_geometry = Some(input_geometry);
        target.text_input_feedback = None;
        fret_runtime::apply_window_metrics_event(app, window.platform_window(), event);
        if matches!(event, Event::Pointer(_) | Event::PointerCancel(_))
            && target.layout_geometry != Some(input_geometry)
        {
            self.ui
                .layout_window_for_input(
                    app,
                    authority,
                    window.platform_window(),
                    target.render.services().ui(),
                    input_geometry.bounds,
                    input_geometry.scale_factor,
                )
                .map_err(|_| LifecyclePortError::new(PORT_UI_LAYOUT))?;
            target.layout_geometry = Some(input_geometry);
        }
        self.check_backend_health(target)?;
        self.ui
            .dispatch_window_event(
                app,
                authority,
                window.platform_window(),
                target.render.services().ui(),
                event,
            )
            .map_err(|_| LifecyclePortError::new(PORT_UI_INPUT))
    }
}

impl<B: RenderBackend> ApplicationLifecycleFramePort for NativeLifecyclePort<B> {
    type WindowPresentation = NativeWindowPresentation;

    fn render_window_frame(
        &mut self,
        app: &mut Application,
        authority: &WindowUiAuthority,
        target: &mut Self::WindowTarget,
        window: LifecycleWindowId,
        publication: LifecycleWindowPublication,
        frame_sequence: u64,
    ) -> Result<Self::WindowPresentation, LifecyclePortError> {
        if target.platform_window != window.platform_window() || target.retirement.is_some() {
            return Err(LifecyclePortError::new(PORT_BAD_RETIREMENT));
        }
        target.text_input_feedback = None;
        let LifecycleWindowPublication::Known(publication) = publication else {
            return Err(LifecyclePortError::new(PORT_UI_PUBLICATION));
        };
        if app.window_publication_head(window.scope()) != Ok(Some(publication)) {
            return Err(LifecyclePortError::new(PORT_UI_PUBLICATION));
        }
        self.check_backend_health(target)?;
        let frame_id = RenderFrameId::new(frame_sequence)
            .ok_or_else(|| LifecyclePortError::new(PORT_RENDER_FRAME))?;
        let metrics = target.render.metrics();
        let (physical_width, physical_height) = metrics.physical_size();
        let logical_width = f64::from(physical_width) / metrics.scale_factor();
        let logical_height = f64::from(physical_height) / metrics.scale_factor();
        if metrics.scale_factor() > f64::from(f32::MAX)
            || !logical_width.is_finite()
            || !logical_height.is_finite()
            || logical_width > f64::from(f32::MAX)
            || logical_height > f64::from(f32::MAX)
        {
            return Err(LifecyclePortError::new(PORT_UI_LAYOUT));
        }
        let scale_factor = metrics.scale_factor() as f32;
        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(logical_width as f32), Px(logical_height as f32)),
        );

        self.ui
            .layout_window(
                app,
                authority,
                window.platform_window(),
                target.render.services().ui(),
                bounds,
                scale_factor,
            )
            .map_err(|_| LifecyclePortError::new(PORT_UI_LAYOUT))?;
        target.layout_geometry = Some(NativeInputGeometry {
            bounds,
            scale_factor,
        });
        if app.window_publication_head(window.scope()) != Ok(Some(publication)) {
            return Err(LifecyclePortError::new(PORT_UI_PUBLICATION));
        }
        self.check_backend_health(target)?;

        let _paint_activity = app
            .begin_recovery_activity(RecoveryActivityKind::Paint)
            .map_err(|_| LifecyclePortError::new(PORT_UI_PAINT))?;
        let painted = self
            .ui
            .paint_window(
                app,
                authority,
                window.platform_window(),
                target.render.services().ui(),
                bounds,
                scale_factor,
            )
            .map_err(|_| LifecyclePortError::new(PORT_UI_PAINT))?;
        let (manifest, text_input) = painted.into_parts();
        if app.window_publication_head(window.scope()) != Ok(Some(publication)) {
            return Err(LifecyclePortError::new(PORT_UI_PUBLICATION));
        }

        let coordinates = target
            .render
            .coordinates()
            .map_err(|_| LifecyclePortError::new(PORT_RENDER_FRAME))?;
        let frame = RenderFrame::new(
            coordinates,
            frame_id,
            RenderFrameSource::ChunkManifest {
                manifest: &manifest,
                debug_scene: None,
            },
            ClearColor::default(),
            metrics,
        );
        let ticket = match target.render.render(frame) {
            Ok(ticket) => ticket,
            Err(error) => {
                if matches!(
                    error,
                    NativeRenderError::Render(RenderError::Occluded { .. })
                ) {
                    std::mem::forget(error);
                    return Err(LifecyclePortError::render_occluded(PORT_RENDER_FRAME));
                }
                if native_render_error_requires_rebind(&error) {
                    std::mem::forget(error);
                    return Err(LifecyclePortError::rebind_required(PORT_RENDER_FRAME));
                }
                std::mem::forget(error);
                return Err(LifecyclePortError::new(PORT_RENDER_FRAME));
            }
        };
        Ok(NativeWindowPresentation {
            window,
            publication,
            ticket,
            text_input,
        })
    }

    fn present_window_frame(
        &mut self,
        app: &mut Application,
        _authority: &WindowUiAuthority,
        target: &mut Self::WindowTarget,
        window: LifecycleWindowId,
        publication: LifecycleWindowPublication,
        presentation: &mut Option<Self::WindowPresentation>,
    ) -> Result<(), LifecyclePortError> {
        let LifecycleWindowPublication::Known(publication) = publication else {
            return Err(LifecyclePortError::new(PORT_UI_PUBLICATION));
        };
        let validated_presentation = presentation
            .as_ref()
            .ok_or_else(|| LifecyclePortError::new(PORT_PRESENT_FRAME))?;
        if target.platform_window != window.platform_window()
            || target.retirement.is_some()
            || validated_presentation.window != window
            || validated_presentation.publication != publication
            || app.window_publication_head(window.scope()) != Ok(Some(publication))
        {
            return Err(LifecyclePortError::new(PORT_BAD_RETIREMENT));
        }
        let presentation = presentation
            .take()
            .expect("the validated native presentation remains available");
        if let Err(error) = target.render.present(presentation.ticket) {
            std::mem::forget(error);
            return Err(LifecyclePortError::new(PORT_PRESENT_FRAME));
        }
        target.text_input_feedback =
            presentation
                .text_input
                .map(|input| PresentedTextInputFeedback {
                    window,
                    coordinates: target
                        .render
                        .coordinates()
                        .expect("a presented native target is bound"),
                    metrics: target.render.metrics(),
                    input,
                });
        Ok(())
    }

    fn abandon_window_frame(
        &mut self,
        target: &mut Self::WindowTarget,
        window: LifecycleWindowId,
        publication: LifecycleWindowPublication,
        presentation: &Self::WindowPresentation,
    ) -> Result<(), LifecyclePortError> {
        let LifecycleWindowPublication::Known(publication) = publication else {
            return Err(LifecyclePortError::new(PORT_PRESENT_ABANDON));
        };
        if target.platform_window != window.platform_window()
            || presentation.window != window
            || presentation.publication != publication
        {
            return Err(LifecyclePortError::new(PORT_PRESENT_ABANDON));
        }
        if let Err(error) = target
            .render
            .quarantine_pending_presentation(&presentation.ticket)
        {
            std::mem::forget(error);
            return Err(LifecyclePortError::new(PORT_PRESENT_ABANDON));
        }
        Ok(())
    }
}

fn native_render_error_requires_rebind<E: std::fmt::Debug>(error: &NativeRenderError<E>) -> bool {
    matches!(
        error,
        NativeRenderError::Render(RenderError::RebindRequired)
            | NativeRenderError::Render(RenderError::Backend {
                failure: BackendFailure::RebindRequired,
                ..
            })
    )
}
