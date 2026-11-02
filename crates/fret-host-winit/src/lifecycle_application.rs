//! Native target ownership around one prepared lifecycle and one typed initial publication.
//!
//! Composition owns concrete roots and startup policy. The host retains exact per-target
//! bootstrap/install/release custody and never interprets an application specification.

use std::fmt::Debug;
use std::future::Future;
use std::mem;
use std::ops::{Deref, DerefMut};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::pin::Pin;
use std::task::{Context, Poll, Waker};

use fret_core::{AppWindowId, Event, Point, Px, Rect, Size};
use fret_render::{RenderBackend, RenderBackendBootstrap, SurfaceMetrics};
use fret_runtime::lifecycle::{
    ApplicationLifecycle, LifecycleTargetReleaseError, LifecycleTargetReleaseOutcome,
    LifecycleWindowCloseOutcome, LifecycleWindowId,
};
use winit::event::{StartCause, WindowEvent};

use crate::event_loop::{
    NativeEventLoopApplication, NativeEventLoopDirective, NativeWindowCloseOutcome,
    NativeWindowDestroyedDisposition, NativeWindowInstallOutcome, NativeWindowOpenRequest,
};
use crate::frame::NativeFrameTimings;
use crate::lifecycle_frame::{NativeLifecycleFrameDriver, NativeLifecycleFrameFailure};
use crate::lifecycle_initial_window::{
    NativeInitialWindowCleanup, NativeInitialWindowFailure, NativeInitialWindowPublication,
    NativeInitialWindowPublicationDisposition, NativeInitialWindowStartup,
    NativeInitialWindowTarget, NativeLifecycleInitialWindow,
};
use crate::lifecycle_port::{
    NativeLifecyclePort, NativePendingTargetCleanup, NativePendingTargetRelease,
    NativePortRegistrationError, PORT_TARGET_RELEASE_PENDING,
};
use crate::native_ime::{NativeImeState, NativeImeTarget};
use crate::native_pointer_input::NativePointerInputState;
use crate::native_text_input::NativeTextInputState;
use crate::render_driver::{NativeRenderBootstrapFailure, NativeRenderBootstrapStartFailure};
use crate::window_install::{
    NativeOpaqueWindowTargetLease, NativeWindowInstalled, NativeWindowTargetBootstrapFailure,
    NativeWindowTargetBootstrapStartFailure, NativeWindowTargetLease,
    PendingNativeWindowTargetBootstrap, PreparedNativeWindowTarget,
};
use crate::window_metrics::{DeferredNativeMetricsEvent, NativeSurfaceMetricState};
use crate::window_registry::NativeWindowBinding;

#[cfg(test)]
#[path = "lifecycle_application/pointer_tests.rs"]
mod pointer_tests;

/// Constructor rejection returns every input, including the sole prepared lifecycle.
#[doc(hidden)]
#[must_use = "constructor rejection retains prepared startup custody"]
pub struct NativeLifecycleApplicationInitRejected<S: RenderBackendBootstrap, F> {
    pub reason: NativeInitialWindowFailure,
    pub lifecycle: ApplicationLifecycle<NativeLifecyclePort<S::Backend>>,
    pub initial_windows: Vec<NativeLifecycleInitialWindow>,
    pub backend_bootstrap: S,
    pub continuation: F,
}

/// Exact uncertain backend custody; these values are never used as rollback by dropping them.
#[doc(hidden)]
pub enum NativeLifecycleTargetFailure<S: RenderBackendBootstrap> {
    Start(Box<NativeRenderBootstrapStartFailure<S::Error>>),
    Bootstrap(Box<NativeRenderBootstrapFailure<S::Error, <S::Backend as RenderBackend>::Error>>),
    Registration(NativePortRegistrationError<S::Backend>),
}

struct PendingNativeRebind {
    deferred_metrics: Option<DeferredNativeMetricsEvent>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MemberCleanup {
    Unstarted,
    Active,
    Released,
    Retained,
}

struct NativeInitialMember<S>
where
    S: RenderBackendBootstrap,
    S::Future: Future<Output = Result<S::Backend, S::Error>> + 'static,
{
    initial: NativeLifecycleInitialWindow,
    binding: Option<NativeWindowBinding>,
    metrics: Option<SurfaceMetrics>,
    pending: Option<Pin<Box<PendingNativeWindowTargetBootstrap<S>>>>,
    installed: Option<NativeWindowInstalled>,
    window: Option<LifecycleWindowId>,
    accepted: bool,
    text_input: NativeTextInputState,
    pointer_input: NativePointerInputState,
    ime: NativeImeState<fret_ui::publication::WindowTextInputFocus>,
    rebind: Option<PendingNativeRebind>,
    close_requested: bool,
    close_started: bool,
    cleanup: MemberCleanup,
    failure: Option<NativeLifecycleTargetFailure<S>>,
}

impl<S: RenderBackendBootstrap> NativeInitialMember<S> {
    fn new(initial: NativeLifecycleInitialWindow) -> Self {
        Self {
            initial,
            binding: None,
            metrics: None,
            pending: None,
            installed: None,
            window: None,
            accepted: false,
            text_input: NativeTextInputState::default(),
            pointer_input: NativePointerInputState::default(),
            ime: NativeImeState::default(),
            rebind: None,
            close_requested: false,
            close_started: false,
            cleanup: MemberCleanup::Unstarted,
            failure: None,
        }
    }
}

impl<S: RenderBackendBootstrap> Drop for NativeInitialMember<S> {
    fn drop(&mut self) {
        // This is only the abandoned-owner fallback. Handler Drop first transfers these exact
        // values with the lifecycle into the externally retained terminal slot.
        if let Some(pending) = self.pending.take() {
            mem::forget(pending);
        }
        if let Some(failure) = self.failure.take() {
            mem::forget(failure);
        }
    }
}

/// Transferable custody of the same prepared lifecycle and every native member.
/// This owner contains no startup-slot reference, so terminal handback cannot create an Rc cycle.
#[doc(hidden)]
#[must_use = "terminal native custody must be returned to composition"]
pub struct NativeLifecycleApplicationOwner<S: RenderBackendBootstrap> {
    lifecycle: ApplicationLifecycle<NativeLifecyclePort<S::Backend>>,
    backend_bootstrap: S,
    members: Vec<NativeInitialMember<S>>,
    initial_member_count: usize,
    pending_targets: NativePendingTargetCleanup<S::Backend>,
    requests_issued: bool,
    committed: bool,
    stopping: bool,
    frame_driver: NativeLifecycleFrameDriver,
    redraw_requests: Vec<AppWindowId>,
}

impl<S: RenderBackendBootstrap> NativeLifecycleApplicationOwner<S> {
    pub fn lifecycle(&self) -> &ApplicationLifecycle<NativeLifecyclePort<S::Backend>> {
        &self.lifecycle
    }

    pub fn target_failure(
        &self,
        binding: NativeWindowBinding,
    ) -> Option<&NativeLifecycleTargetFailure<S>> {
        self.members
            .iter()
            .find(|member| member.binding == Some(binding))?
            .failure
            .as_ref()
    }

    pub fn take_target_failure(
        &mut self,
        binding: NativeWindowBinding,
    ) -> Option<NativeLifecycleTargetFailure<S>> {
        self.members
            .iter_mut()
            .find(|member| member.binding == Some(binding))?
            .failure
            .take()
    }

    pub fn take_pending_bootstrap(
        &mut self,
        binding: NativeWindowBinding,
    ) -> Option<Pin<Box<PendingNativeWindowTargetBootstrap<S>>>> {
        self.members
            .iter_mut()
            .find(|member| member.binding == Some(binding))?
            .pending
            .take()
    }

    /// Release one original target still held by the native registry, including after recovery
    /// fences runtime installation. This never operates on a runtime-owned Window or quarantine.
    pub fn poll_unpublished_target_release(
        &mut self,
        binding: NativeWindowBinding,
    ) -> Poll<Result<(), NativeInitialWindowFailure>> {
        let Some(member) = self.members.iter_mut().find(|member| {
            member.binding == Some(binding)
                && member.pending.is_none()
                && member.failure.is_none()
                && member.installed.is_some()
        }) else {
            return Poll::Ready(Err(NativeInitialWindowFailure::TargetRelease));
        };
        let release = catch_unwind(AssertUnwindSafe(|| {
            self.pending_targets
                .poll_installed_release(member.installed.as_ref().expect("installed member"))
        }));
        match release {
            Ok(NativePendingTargetRelease::Pending) => Poll::Pending,
            Ok(NativePendingTargetRelease::Released) | Ok(NativePendingTargetRelease::Missing)
                if member
                    .installed
                    .as_ref()
                    .is_some_and(NativeWindowInstalled::target_released) =>
            {
                member.cleanup = MemberCleanup::Released;
                Poll::Ready(Ok(()))
            }
            Err(panic) => {
                mem::forget(panic);
                member.cleanup = MemberCleanup::Retained;
                Poll::Ready(Err(NativeInitialWindowFailure::TargetRelease))
            }
            _ => {
                member.cleanup = MemberCleanup::Retained;
                Poll::Ready(Err(NativeInitialWindowFailure::TargetRelease))
            }
        }
    }

    /// Runtime-owned Windows and quarantines stay in this exact lifecycle for consuming teardown.
    /// Native registry targets must first be released, and pending futures/errors taken by
    /// composition. Refusal returns this owner with its original cleanup capability intact.
    pub fn into_lifecycle(
        self,
    ) -> Result<ApplicationLifecycle<NativeLifecyclePort<S::Backend>>, Box<Self>> {
        if !self.pending_targets.is_empty()
            || self.members.iter().any(|member| {
                member.pending.is_some()
                    || member.failure.is_some()
                    || (member.cleanup == MemberCleanup::Released
                        && member
                            .installed
                            .as_ref()
                            .is_some_and(|installed| !installed.target_released()))
            })
        {
            return Err(Box::new(self));
        }
        Ok(self.lifecycle)
    }
}

/// Framework-owned native composition. `F` captures the complete concrete initial root family.
/// Keep the startup slot outside a consuming runner to recover the same owner on handler Drop.
#[doc(hidden)]
pub struct NativeLifecycleApplication<S, F, T>
where
    S: RenderBackendBootstrap,
    F: FnOnce(
        &mut ApplicationLifecycle<NativeLifecyclePort<S::Backend>>,
        &[NativeInitialWindowTarget],
    ) -> NativeInitialWindowPublication<T>,
{
    owner: Option<NativeLifecycleApplicationOwner<S>>,
    startup: NativeInitialWindowStartup<S, F, T>,
}

/// Concrete startup custody returned by the framework-owned native constructor.
#[doc(hidden)]
pub type NativeLifecycleApplicationStartResult<S, F, T> = Result<
    (
        NativeLifecycleApplication<S, F, T>,
        NativeInitialWindowStartup<S, F, T>,
    ),
    Box<NativeLifecycleApplicationInitRejected<S, F>>,
>;

impl<S, F, T> Deref for NativeLifecycleApplication<S, F, T>
where
    S: RenderBackendBootstrap,
    F: FnOnce(
        &mut ApplicationLifecycle<NativeLifecyclePort<S::Backend>>,
        &[NativeInitialWindowTarget],
    ) -> NativeInitialWindowPublication<T>,
{
    type Target = NativeLifecycleApplicationOwner<S>;

    fn deref(&self) -> &Self::Target {
        self.owner.as_ref().expect("live native owner")
    }
}

impl<S, F, T> DerefMut for NativeLifecycleApplication<S, F, T>
where
    S: RenderBackendBootstrap,
    F: FnOnce(
        &mut ApplicationLifecycle<NativeLifecyclePort<S::Backend>>,
        &[NativeInitialWindowTarget],
    ) -> NativeInitialWindowPublication<T>,
{
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.owner.as_mut().expect("live native owner")
    }
}

impl<S, F, T> Drop for NativeLifecycleApplication<S, F, T>
where
    S: RenderBackendBootstrap,
    F: FnOnce(
        &mut ApplicationLifecycle<NativeLifecyclePort<S::Backend>>,
        &[NativeInitialWindowTarget],
    ) -> NativeInitialWindowPublication<T>,
{
    fn drop(&mut self) {
        if self.owner.is_none() {
            return;
        }
        self.event_loop_exited();
        let owner = self.owner.take().expect("one terminal owner transfer");
        // Moving the owner does not invoke lifecycle, backend, root, F, or T destructors.
        // Any abandoned slot retains this custody in its own fail-closed Drop path.
        let previous = self.startup.state.borrow_mut().owner.replace(owner);
        if let Some(previous) = previous {
            mem::forget(previous);
        }
    }
}

impl<S, F, T> NativeLifecycleApplication<S, F, T>
where
    S: RenderBackendBootstrap,
    S::Future: Future<Output = Result<S::Backend, S::Error>> + 'static,
    S::Error: Debug,
    <S::Backend as RenderBackend>::Error: Debug,
    F: FnOnce(
        &mut ApplicationLifecycle<NativeLifecyclePort<S::Backend>>,
        &[NativeInitialWindowTarget],
    ) -> NativeInitialWindowPublication<T>,
{
    pub fn new(
        mut lifecycle: ApplicationLifecycle<NativeLifecyclePort<S::Backend>>,
        initial_windows: Vec<NativeLifecycleInitialWindow>,
        backend_bootstrap: S,
        continuation: F,
    ) -> NativeLifecycleApplicationStartResult<S, F, T> {
        let valid = (1..=8).contains(&initial_windows.len())
            && initial_windows.iter().enumerate().all(|(index, member)| {
                initial_windows[..index]
                    .iter()
                    .all(|other| other.platform_window() != member.platform_window())
            });
        if !valid {
            return Err(Box::new(NativeLifecycleApplicationInitRejected {
                reason: NativeInitialWindowFailure::InvalidFamily,
                lifecycle,
                initial_windows,
                backend_bootstrap,
                continuation,
            }));
        }
        let pending_targets = match lifecycle
            .with_window_target_install(initial_windows[0].platform_window(), |port| {
                port.initial_target_cleanup()
            }) {
            Ok(custody) => custody,
            Err(_) => {
                return Err(Box::new(NativeLifecycleApplicationInitRejected {
                    reason: NativeInitialWindowFailure::LifecycleUnavailable,
                    lifecycle,
                    initial_windows,
                    backend_bootstrap,
                    continuation,
                }));
            }
        };
        let startup = NativeInitialWindowStartup::new(continuation);
        let initial_member_count = initial_windows.len();
        let owner = NativeLifecycleApplicationOwner {
            lifecycle,
            backend_bootstrap,
            members: initial_windows
                .into_iter()
                .map(NativeInitialMember::new)
                .collect(),
            initial_member_count,
            pending_targets,
            requests_issued: false,
            committed: false,
            stopping: false,
            frame_driver: NativeLifecycleFrameDriver::default(),
            redraw_requests: Vec::new(),
        };
        let application = Self {
            owner: Some(owner),
            startup: startup.clone(),
        };
        Ok((application, startup))
    }

    pub fn lifecycle_window(&self, platform_window: AppWindowId) -> Option<LifecycleWindowId> {
        self.members
            .iter()
            .find(|member| member.initial.platform_window() == platform_window)
            .and_then(|member| member.window)
    }

    /// Queue a new native target after the complete initial family has committed.
    /// The same owner bootstraps and installs it; concrete roots stay with composition.
    #[doc(hidden)]
    pub fn queue_window_open(
        &mut self,
        initial: NativeLifecycleInitialWindow,
    ) -> Result<(), Box<(NativeInitialWindowFailure, NativeLifecycleInitialWindow)>> {
        if !self.committed || self.stopping || self.recovery_requested() {
            return Err(Box::new((
                NativeInitialWindowFailure::LifecycleUnavailable,
                initial,
            )));
        }
        if self.members.len() >= 8
            || self
                .members
                .iter()
                .any(|member| member.initial.platform_window() == initial.platform_window())
        {
            return Err(Box::new((
                NativeInitialWindowFailure::InvalidFamily,
                initial,
            )));
        }
        if self
            .lifecycle
            .with_window_target_install(initial.platform_window(), |_| ())
            .is_err()
        {
            return Err(Box::new((
                NativeInitialWindowFailure::LifecycleUnavailable,
                initial,
            )));
        }
        self.members.push(NativeInitialMember::new(initial));
        Ok(())
    }

    /// Publish one exact newly installed target using a lexical concrete-root continuation.
    /// Pending bootstrap leaves the continuation untouched. Its complete typed result returns
    /// to composition, while native acceptance still requires the original installed receipt.
    #[doc(hidden)]
    pub fn publish_queued_window<U, G>(
        &mut self,
        binding: NativeWindowBinding,
        continuation: &mut Option<G>,
    ) -> Result<Option<NativeInitialWindowPublication<U>>, NativeInitialWindowFailure>
    where
        G: FnOnce(
            &mut ApplicationLifecycle<NativeLifecyclePort<S::Backend>>,
            &NativeInitialWindowTarget,
        ) -> NativeInitialWindowPublication<U>,
    {
        if !self.committed || self.stopping || self.recovery_requested() {
            return Err(NativeInitialWindowFailure::LifecycleUnavailable);
        }
        let index = self
            .member_index(binding)
            .ok_or(NativeInitialWindowFailure::TargetInstall)?;
        let member = &self.members[index];
        if index < self.initial_member_count
            || member.accepted
            || member.window.is_some()
            || member.close_requested
            || member.failure.is_some()
            || member.cleanup != MemberCleanup::Active
        {
            return Err(NativeInitialWindowFailure::PublicationProtocol);
        }
        if member.installed.is_none() {
            return Ok(None);
        }
        if member
            .installed
            .as_ref()
            .is_none_or(|installed| installed.binding() != binding)
        {
            self.fail(NativeInitialWindowFailure::TargetInstall, true);
            return Err(NativeInitialWindowFailure::TargetInstall);
        }
        let metrics = member
            .metrics
            .ok_or(NativeInitialWindowFailure::InvalidMetrics)?;
        let target = NativeInitialWindowTarget {
            binding,
            metrics,
            bounds: logical_bounds(metrics).ok_or(NativeInitialWindowFailure::InvalidMetrics)?,
        };
        let publish = continuation
            .take()
            .ok_or(NativeInitialWindowFailure::PublicationProtocol)?;
        let publication = catch_unwind(AssertUnwindSafe(|| publish(&mut self.lifecycle, &target)));
        let publication = match publication {
            Ok(publication) => publication,
            Err(panic) => {
                mem::forget(panic);
                self.reconcile_member(index);
                self.retain_publication_targets();
                self.fail(NativeInitialWindowFailure::PublicationPanicked, true);
                return Err(NativeInitialWindowFailure::PublicationPanicked);
            }
        };
        let absent = self.reconcile_member(index);
        match &publication.disposition {
            NativeInitialWindowPublicationDisposition::Committed { windows }
                if windows.len() == 1
                    && self.members[index].window == Some(windows[0])
                    && windows[0].platform_window() == binding.application() => {}
            NativeInitialWindowPublicationDisposition::Rejected if absent => {
                self.fail(NativeInitialWindowFailure::PublicationProtocol, false);
            }
            _ => {
                self.retain_publication_targets();
                self.fail(NativeInitialWindowFailure::PublicationProtocol, true);
            }
        }
        Ok(Some(publication))
    }

    #[doc(hidden)]
    pub fn pending_window_input_count(&self, binding: NativeWindowBinding) -> Option<usize> {
        let index = self.member_index(binding)?;
        self.members[index]
            .window
            .map(|window| self.frame_driver.pending_input_count(window))
    }

    /// Observe only the exact accepted live binding and its current publication. The returned
    /// code-free values confer no execution authority; full inspection is explicitly expensive.
    #[doc(hidden)]
    pub fn window_publication_elements(
        &mut self,
        binding: NativeWindowBinding,
        full_inspection: bool,
    ) -> Result<Option<fret_ui::publication::WindowUiPublicationElements>, fret_ui::AuthoringError>
    {
        let Some(index) = self.member_index(binding) else {
            return Ok(None);
        };
        let member = &self.members[index];
        if self.stopping || self.recovery_requested() || !member.accepted || member.close_requested
        {
            return Ok(None);
        }
        let Some(window) = member.window else {
            return Ok(None);
        };
        let Some(publication) = self.lifecycle.current_window_publication(window) else {
            return Ok(None);
        };
        let result = self.lifecycle.with_window_target(window, |port, _| {
            port.ui_mut()
                .publication_elements(publication, full_inspection)
        });
        let Ok(elements) = result else {
            return Ok(None);
        };
        let elements = elements?;
        if elements.platform_window() != binding.application()
            || elements.window_scope() != window.scope()
            || self.lifecycle.current_window_publication(window) != Some(publication)
        {
            return Ok(None);
        }
        Ok(Some(elements))
    }

    pub fn startup_custody(&self) -> NativeInitialWindowStartup<S, F, T> {
        self.startup.clone()
    }

    /// Mark return from a borrowed/headless event-loop driver. A consuming runner instead drops
    /// this handler, transferring the same owner. This reports native custody only, not final exit.
    pub fn event_loop_exited(&mut self) {
        if self.stopping {
            self.settle_failed_startup();
        } else {
            let released = self.members.iter().all(|member| {
                matches!(
                    member.cleanup,
                    MemberCleanup::Released | MemberCleanup::Unstarted
                )
            });
            let mut state = self.startup.state.borrow_mut();
            state.cleanup = if released {
                NativeInitialWindowCleanup::Released
            } else {
                NativeInitialWindowCleanup::RetainedForRecovery
            };
            state.settled = true;
        }
        let mut state = self.startup.state.borrow_mut();
        state.loop_exited = true;
        if !state.settled {
            state.cleanup = NativeInitialWindowCleanup::RetainedForRecovery;
            state.settled = true;
        }
        if !state.invoked {
            state
                .failure
                .get_or_insert(NativeInitialWindowFailure::HostWindowRequest);
        }
    }

    /// Return the same lifecycle for the existing consuming recovery/final-exit protocols only
    /// after all native targets are released and composition has taken its typed startup result.
    pub fn into_lifecycle(
        mut self,
    ) -> Result<ApplicationLifecycle<NativeLifecyclePort<S::Backend>>, Box<Self>> {
        let startup_taken = {
            let state = self.startup.state.borrow();
            state.continuation.is_none() && state.value.is_none() && !state.panicked
        };
        if !startup_taken
            || !self.pending_targets.is_empty()
            || self.members.iter().any(|member| {
                member.pending.is_some()
                    || member.failure.is_some()
                    || member
                        .installed
                        .as_ref()
                        .is_some_and(|installed| !installed.target_released())
                    || member.window.is_some()
                    || !matches!(
                        member.cleanup,
                        MemberCleanup::Unstarted | MemberCleanup::Released
                    )
            })
        {
            return Err(Box::new(self));
        }
        Ok(self.owner.take().expect("live native owner").lifecycle)
    }

    pub fn target_failure(
        &self,
        binding: NativeWindowBinding,
    ) -> Option<&NativeLifecycleTargetFailure<S>> {
        self.member_index(binding)
            .and_then(|index| self.members[index].failure.as_ref())
    }

    pub fn take_target_failure(
        &mut self,
        binding: NativeWindowBinding,
    ) -> Option<NativeLifecycleTargetFailure<S>> {
        let index = self.member_index(binding)?;
        self.members[index].failure.take()
    }

    pub fn set_frame_timings_enabled(&mut self, enabled: bool) {
        self.frame_driver.set_frame_timings_enabled(enabled);
    }

    pub fn last_frame_timings(&self) -> Option<NativeFrameTimings> {
        self.frame_driver.last_frame_timings()
    }

    pub fn last_ui_frame_costs(&self) -> Option<fret_ui::publication::WindowUiFrameCosts> {
        self.frame_driver.last_ui_frame_costs()
    }

    /// Queue input only for the exact current accepted native generation.
    pub fn enqueue_window_event(&mut self, binding: NativeWindowBinding, event: Event) -> bool {
        let Some(index) = self.member_index(binding) else {
            return false;
        };
        let member = &self.members[index];
        let Some(window) = member
            .window
            .filter(|_| member.accepted && !member.close_requested)
        else {
            return false;
        };
        if self.stopping || self.recovery_requested() {
            return false;
        }
        self.frame_driver.enqueue_window_event(window, event);
        true
    }

    pub fn recovery_requested(&self) -> bool {
        self.lifecycle.recovery_requested()
    }

    /// Observe the latest actual native IME request failure without granting Window authority.
    #[doc(hidden)]
    pub fn last_ime_request_error(
        &self,
        binding: NativeWindowBinding,
    ) -> Option<winit::window::ImeRequestError> {
        self.members
            .get(self.member_index(binding)?)?
            .ime
            .last_request_error()
    }

    fn member_index(&self, binding: NativeWindowBinding) -> Option<usize> {
        self.members
            .iter()
            .position(|member| member.binding == Some(binding))
    }

    fn begin_member(&mut self, binding: NativeWindowBinding) -> Option<usize> {
        if !self.stopping && self.recovery_requested() {
            return None;
        }
        if self.stopping && !self.requests_issued {
            return None;
        }
        let index = self.members.iter().position(|member| {
            member.initial.platform_window() == binding.application()
                && member.binding.is_none()
                && member.cleanup == MemberCleanup::Unstarted
        })?;
        self.members[index].binding = Some(binding);
        self.members[index].cleanup = MemberCleanup::Active;
        Some(index)
    }

    fn request_recovery(&mut self) {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            self.lifecycle.request_recovery(
                fret_runtime::recovery::RecoveryMode::NativeRestart,
                fret_runtime::recovery::RecoveryTarget::Runtime,
                fret_runtime::RuntimeRestartReason::UiPlacementWorkFailed,
            )
        }));
    }

    fn fail(&mut self, failure: NativeInitialWindowFailure, operational: bool) {
        self.stopping = true;
        {
            let mut state = self.startup.state.borrow_mut();
            state.failure.get_or_insert(failure);
            state.settled = false;
            state.cleanup = NativeInitialWindowCleanup::Pending;
        }
        if operational {
            self.request_recovery();
        }
    }

    fn invalid_install(&mut self) -> NativeWindowInstallOutcome {
        // A stale callback does not replace any member's binding, receipt, or first failure.
        self.fail(NativeInitialWindowFailure::TargetInstall, true);
        NativeWindowInstallOutcome::recovery_required(NativeEventLoopDirective::EXIT)
    }

    /// Mock-target counterpart of the real native installation callback.
    pub fn begin_opaque_window_install<U: 'static>(
        &mut self,
        binding: NativeWindowBinding,
        lease: NativeOpaqueWindowTargetLease,
        target: U,
        metrics: SurfaceMetrics,
    ) -> NativeWindowInstallOutcome {
        if lease.binding() != binding {
            return self.invalid_install();
        }
        let Some(index) = self.begin_member(binding) else {
            return self.invalid_install();
        };
        if self.stopping {
            drop(lease);
            return self.finish_cancelled_target(index, target);
        }
        let pending = match lease.begin_bootstrap(target, metrics, &mut self.backend_bootstrap) {
            Ok(pending) => pending,
            Err(failure) => return self.finish_start_failure(index, *failure),
        };
        self.members[index].metrics = Some(metrics);
        self.members[index].pending = Some(Box::pin(pending));
        NativeWindowInstallOutcome::pending(NativeEventLoopDirective::POLL)
    }

    fn finish_start_failure(
        &mut self,
        index: usize,
        failure: NativeWindowTargetBootstrapStartFailure<S::Error>,
    ) -> NativeWindowInstallOutcome {
        match failure.into_failure().try_reclaim() {
            Ok(target) => self.finish_reclaimed_target(index, target),
            Err(failure) => {
                self.members[index].failure = Some(NativeLifecycleTargetFailure::Start(failure));
                self.members[index].cleanup = MemberCleanup::Retained;
                self.fail(NativeInitialWindowFailure::TargetBootstrap, true);
                self.failed_install_outcome(index)
            }
        }
    }

    fn finish_bootstrap_failure(
        &mut self,
        index: usize,
        failure: NativeWindowTargetBootstrapFailure<S::Error, <S::Backend as RenderBackend>::Error>,
    ) -> NativeWindowInstallOutcome {
        let Some(failure) = failure.into_failure() else {
            self.members[index].cleanup = MemberCleanup::Retained;
            self.fail(NativeInitialWindowFailure::TargetBootstrap, true);
            return self.failed_install_outcome(index);
        };
        match failure.try_reclaim() {
            Ok(target) => self.finish_reclaimed_target(index, target),
            Err(failure) => {
                self.members[index].failure =
                    Some(NativeLifecycleTargetFailure::Bootstrap(failure));
                self.members[index].cleanup = MemberCleanup::Retained;
                self.fail(NativeInitialWindowFailure::TargetBootstrap, true);
                self.failed_install_outcome(index)
            }
        }
    }

    fn finish_reclaimed_target<U>(
        &mut self,
        index: usize,
        target: U,
    ) -> NativeWindowInstallOutcome {
        match catch_unwind(AssertUnwindSafe(|| drop(target))) {
            Ok(()) => {
                self.members[index].cleanup = MemberCleanup::Released;
                self.fail(NativeInitialWindowFailure::TargetBootstrap, false);
            }
            Err(panic) => {
                mem::forget(panic);
                self.members[index].cleanup = MemberCleanup::Retained;
                self.fail(NativeInitialWindowFailure::TargetBootstrap, true);
            }
        }
        self.failed_install_outcome(index)
    }

    fn finish_cancelled_target<U>(
        &mut self,
        index: usize,
        target: U,
    ) -> NativeWindowInstallOutcome {
        // This exact queued member never entered bootstrap or installed a renderer. Its binding
        // remains recorded so later close/destroy callbacks still resolve the same generation.
        match catch_unwind(AssertUnwindSafe(|| drop(target))) {
            Ok(()) => self.members[index].cleanup = MemberCleanup::Released,
            Err(panic) => {
                mem::forget(panic);
                self.members[index].cleanup = MemberCleanup::Retained;
                self.fail(NativeInitialWindowFailure::TargetRelease, true);
            }
        }
        self.failed_install_outcome(index)
    }

    fn poll_pending_install(&mut self, index: usize) -> NativeWindowInstallOutcome {
        let Some(mut pending) = self.members[index].pending.take() else {
            return self.invalid_install();
        };
        let polled = catch_unwind(AssertUnwindSafe(|| {
            let mut context = Context::from_waker(Waker::noop());
            pending.as_mut().poll(&mut context)
        }));
        match polled {
            Ok(Poll::Pending) => {
                self.members[index].pending = Some(pending);
                NativeWindowInstallOutcome::pending(NativeEventLoopDirective::POLL)
            }
            Ok(Poll::Ready(Ok(prepared))) => self.install_prepared_target(index, prepared),
            Ok(Poll::Ready(Err(failure))) => self.finish_bootstrap_failure(index, failure),
            Err(panic) => {
                mem::forget(panic);
                // Unknown future custody is retained, never retried or destroyed as rollback.
                self.members[index].pending = Some(pending);
                self.members[index].cleanup = MemberCleanup::Retained;
                self.fail(NativeInitialWindowFailure::TargetBootstrap, true);
                self.failed_install_outcome(index)
            }
        }
    }

    fn install_prepared_target(
        &mut self,
        index: usize,
        prepared: PreparedNativeWindowTarget<S::Backend>,
    ) -> NativeWindowInstallOutcome {
        let binding = self.members[index]
            .binding
            .expect("bootstrap retains its binding");
        let mut prepared = Some(prepared);
        let installed = self
            .lifecycle
            .with_window_target_install(binding.application(), |port| {
                prepared
                    .take()
                    .expect("one prepared target transfer")
                    .install(port)
            });
        match installed {
            Ok(Ok(installed)) if installed.binding() == binding => {
                self.members[index].installed = Some(installed);
            }
            Ok(Ok(installed)) => {
                self.members[index].installed = Some(installed);
                self.members[index].cleanup = MemberCleanup::Retained;
                self.fail(NativeInitialWindowFailure::TargetInstall, true);
                return self.failed_install_outcome(index);
            }
            Ok(Err(error)) => {
                self.members[index].failure =
                    Some(NativeLifecycleTargetFailure::Registration(error));
                self.members[index].cleanup = MemberCleanup::Retained;
                self.fail(NativeInitialWindowFailure::TargetInstall, true);
                return self.failed_install_outcome(index);
            }
            Err(_) => {
                if let Some(prepared) = prepared.take() {
                    match prepared.install_for_cleanup(&mut self.pending_targets) {
                        Ok(installed) => self.members[index].installed = Some(installed),
                        Err(error) => {
                            self.members[index].failure =
                                Some(NativeLifecycleTargetFailure::Registration(error));
                            self.members[index].cleanup = MemberCleanup::Retained;
                        }
                    }
                } else {
                    self.members[index].cleanup = MemberCleanup::Retained;
                }
                self.fail(NativeInitialWindowFailure::TargetInstall, true);
                return self.failed_install_outcome(index);
            }
        }
        self.publish_when_ready();
        // Even the member completing the barrier polls its own receipt on a subsequent turn.
        NativeWindowInstallOutcome::pending(NativeEventLoopDirective::POLL)
    }

    fn publish_when_ready(&mut self) {
        if self.stopping || self.committed || self.members.iter().any(|m| m.installed.is_none()) {
            return;
        }
        let mut targets = Vec::with_capacity(self.members.len());
        for member in &self.members {
            let metrics = member
                .metrics
                .expect("an installed target retains its metrics");
            let Some(bounds) = logical_bounds(metrics) else {
                self.fail(NativeInitialWindowFailure::InvalidMetrics, true);
                return;
            };
            targets.push(NativeInitialWindowTarget {
                binding: member
                    .binding
                    .expect("an installed target retains its binding"),
                metrics,
                bounds,
            });
        }
        let continuation = {
            let mut state = self.startup.state.borrow_mut();
            state.invoked = true;
            state.continuation.take().expect("one initial continuation")
        };
        let published = catch_unwind(AssertUnwindSafe(|| {
            continuation(&mut self.lifecycle, &targets)
        }));
        let publication = match published {
            Ok(publication) => publication,
            Err(panic) => {
                mem::forget(panic);
                self.startup.state.borrow_mut().panicked = true;
                self.reconcile_publication();
                self.retain_publication_targets();
                self.fail(NativeInitialWindowFailure::PublicationPanicked, true);
                return;
            }
        };
        let previous = self
            .startup
            .state
            .borrow_mut()
            .value
            .replace(publication.value);
        if let Some(previous) = previous {
            mem::forget(previous);
            self.reconcile_publication();
            self.retain_publication_targets();
            self.fail(NativeInitialWindowFailure::PublicationProtocol, true);
            return;
        }
        let absent = self.reconcile_publication();
        match publication.disposition {
            NativeInitialWindowPublicationDisposition::Committed { windows } => {
                let valid = windows.len() == self.members.len()
                    && windows.iter().zip(&self.members).all(|(window, member)| {
                        window.platform_window() == member.initial.platform_window()
                            && member.window == Some(*window)
                    });
                if !valid {
                    self.retain_publication_targets();
                    self.fail(NativeInitialWindowFailure::PublicationProtocol, true);
                    return;
                }
                self.committed = true;
                let mut state = self.startup.state.borrow_mut();
                state.cleanup = NativeInitialWindowCleanup::Live;
                state.settled = true;
            }
            NativeInitialWindowPublicationDisposition::Rejected => {
                if !absent {
                    self.retain_publication_targets();
                }
                self.fail(NativeInitialWindowFailure::PublicationProtocol, !absent);
            }
            NativeInitialWindowPublicationDisposition::RecoveryRequired { .. } => {
                // Reported IDs are advisory. Recovery-fenced queries cannot authenticate their
                // identity or prove absence; the same lifecycle retains the actual Windows.
                self.retain_publication_targets();
                self.fail(NativeInitialWindowFailure::PublicationProtocol, true);
            }
        }
    }

    fn reconcile_publication(&mut self) -> bool {
        let mut absent = true;
        for index in 0..self.members.len() {
            absent &= self.reconcile_member(index);
        }
        absent
    }

    fn reconcile_member(&mut self, index: usize) -> bool {
        let platform = self.members[index].initial.platform_window();
        let window = self.lifecycle.window_for_platform(platform);
        self.members[index].window = window;
        // Recovery-fenced absence cannot authenticate a target as released.
        window.is_none()
            && self
                .lifecycle
                .with_window_target_install(platform, |_| ())
                .is_ok()
    }

    fn retain_publication_targets(&mut self) {
        for member in &mut self.members {
            member.cleanup = MemberCleanup::Retained;
        }
    }

    fn poll_failed_member(&mut self, index: usize) {
        if self.members[index].cleanup != MemberCleanup::Active {
            return;
        }
        if self.members[index].pending.is_some() {
            // Continue bootstrap under its own existing custody, even after a sibling failed.
            // A ready driver cannot enter a recovery-fenced lifecycle; retain it in the pending
            // registry through the restricted native cleanup capability instead.
            let mut pending = self.members[index]
                .pending
                .take()
                .expect("pending bootstrap");
            let polled = catch_unwind(AssertUnwindSafe(|| {
                pending
                    .as_mut()
                    .poll(&mut Context::from_waker(Waker::noop()))
            }));
            match polled {
                Ok(Poll::Pending) => {
                    self.members[index].pending = Some(pending);
                    return;
                }
                Ok(Poll::Ready(Ok(prepared))) => {
                    match prepared.install_for_cleanup(&mut self.pending_targets) {
                        Ok(installed) => self.members[index].installed = Some(installed),
                        Err(error) => {
                            self.members[index].failure =
                                Some(NativeLifecycleTargetFailure::Registration(error));
                            self.members[index].cleanup = MemberCleanup::Retained;
                            self.request_recovery();
                            return;
                        }
                    }
                }
                Ok(Poll::Ready(Err(failure))) => {
                    let _ = self.finish_bootstrap_failure(index, failure);
                    return;
                }
                Err(panic) => {
                    mem::forget(panic);
                    self.members[index].pending = Some(pending);
                    self.members[index].cleanup = MemberCleanup::Retained;
                    self.request_recovery();
                    return;
                }
            }
        }
        if let Some(window) = self.members[index].window {
            let outcome = if self.members[index].close_started {
                self.lifecycle.poll_window_close(window)
            } else {
                self.members[index].close_started = true;
                self.lifecycle.close_window(window)
            };
            match outcome {
                LifecycleWindowCloseOutcome::Pending { .. } => {}
                LifecycleWindowCloseOutcome::Closed { .. }
                | LifecycleWindowCloseOutcome::RecoveryRequired { closed: true, .. } => {
                    self.members[index].window = None;
                    self.members[index].cleanup = MemberCleanup::Released;
                }
                _ => {
                    self.members[index].cleanup = MemberCleanup::Retained;
                    self.request_recovery();
                }
            }
            return;
        }
        let platform = self.members[index].initial.platform_window();
        let release = catch_unwind(AssertUnwindSafe(|| {
            self.pending_targets.poll_release(platform)
        }));
        match release {
            Ok(NativePendingTargetRelease::Pending) => {}
            Ok(NativePendingTargetRelease::Released) => {
                self.members[index].cleanup = MemberCleanup::Released
            }
            Ok(NativePendingTargetRelease::Missing) => {
                match self.lifecycle.retry_quarantined_target_release(platform) {
                    LifecycleTargetReleaseOutcome::NotQuarantined { .. }
                        if self.members[index]
                            .installed
                            .as_ref()
                            .is_some_and(NativeWindowInstalled::target_released) =>
                    {
                        // Runtime may already have released a rejected batch synchronously. Only
                        // this exact target's authenticated CloseTarget fact certifies that case.
                        self.members[index].cleanup = MemberCleanup::Released;
                    }
                    LifecycleTargetReleaseOutcome::Released { .. } => {
                        self.members[index].cleanup = MemberCleanup::Released;
                    }
                    LifecycleTargetReleaseOutcome::RecoveryRequired {
                        error: LifecycleTargetReleaseError::Release(error),
                        ..
                    } if error.code() == PORT_TARGET_RELEASE_PENDING => {}
                    LifecycleTargetReleaseOutcome::NotQuarantined { .. }
                    | LifecycleTargetReleaseOutcome::RecoveryRequired { .. } => {
                        // Runtime retains retryable or uncertain target custody. Final exit owns
                        // any further retry; no host-side drop can certify successful release.
                        self.members[index].cleanup = MemberCleanup::Retained;
                        self.request_recovery();
                    }
                }
            }
            Ok(NativePendingTargetRelease::Retained) => {
                self.members[index].cleanup = MemberCleanup::Retained;
                self.request_recovery();
            }
            Err(panic) => {
                mem::forget(panic);
                self.members[index].cleanup = MemberCleanup::Retained;
                self.request_recovery();
            }
        }
    }

    fn settle_failed_startup(&mut self) -> NativeEventLoopDirective {
        let pending = self.members.iter().any(|member| {
            member.cleanup == MemberCleanup::Active
                || (member.cleanup == MemberCleanup::Released && member.installed.is_some())
        });
        let retained = self
            .members
            .iter()
            .any(|member| member.cleanup == MemberCleanup::Retained);
        let mut state = self.startup.state.borrow_mut();
        state.settled = !pending;
        state.cleanup = if pending {
            NativeInitialWindowCleanup::Pending
        } else if retained {
            NativeInitialWindowCleanup::RetainedForRecovery
        } else {
            NativeInitialWindowCleanup::Released
        };
        if pending {
            NativeEventLoopDirective::POLL
        } else {
            NativeEventLoopDirective::EXIT
        }
    }

    fn failed_install_outcome(&mut self, index: usize) -> NativeWindowInstallOutcome {
        self.poll_failed_member(index);
        if self.members[index].cleanup == MemberCleanup::Released
            && self.members[index]
                .installed
                .as_ref()
                .is_some_and(|installed| !installed.target_released())
        {
            self.members[index].cleanup = MemberCleanup::Retained;
            self.fail(NativeInitialWindowFailure::TargetRelease, true);
        }
        let cleanup = self.members[index].cleanup;
        let installed = if cleanup == MemberCleanup::Released {
            self.members[index].installed.take()
        } else {
            None
        };
        let directive = self.settle_failed_startup();
        match cleanup {
            MemberCleanup::Active => {
                NativeWindowInstallOutcome::pending(NativeEventLoopDirective::POLL)
            }
            MemberCleanup::Released => {
                if let Some(installed) = installed {
                    NativeWindowInstallOutcome::released_after_install(installed, directive)
                } else {
                    NativeWindowInstallOutcome::rejected(directive)
                }
            }
            MemberCleanup::Retained | MemberCleanup::Unstarted => {
                NativeWindowInstallOutcome::recovery_required(directive)
            }
        }
    }

    fn begin_window_rebind(&mut self, index: usize) -> NativeEventLoopDirective {
        if self.members[index].rebind.is_some() {
            return NativeEventLoopDirective::POLL;
        }
        let window = self.members[index]
            .window
            .expect("frame retains its exact Window");
        match self
            .lifecycle
            .with_window_target(window, |port, target| port.begin_window_rebind(target))
        {
            Ok(Ok(())) => {
                self.members[index].rebind = Some(PendingNativeRebind {
                    deferred_metrics: None,
                });
                NativeEventLoopDirective::POLL
            }
            Ok(Err(error)) => {
                mem::forget(error);
                self.request_recovery();
                NativeEventLoopDirective::EXIT
            }
            Err(_) => {
                self.request_recovery();
                NativeEventLoopDirective::EXIT
            }
        }
    }

    fn poll_pending_rebind(&mut self, index: usize) -> NativeEventLoopDirective {
        let Some(window) = self.members[index]
            .window
            .filter(|_| self.members[index].rebind.is_some())
        else {
            return NativeEventLoopDirective::WAIT;
        };
        match self
            .lifecycle
            .with_window_target(window, |port, target| port.poll_window_rebind(target))
        {
            Ok(Poll::Pending) => NativeEventLoopDirective::POLL,
            Ok(Poll::Ready(Ok(()))) => {
                let deferred = self.members[index]
                    .rebind
                    .as_mut()
                    .and_then(|pending| pending.deferred_metrics.take());
                let translated = self.lifecycle.with_window_target(window, |_, target| {
                    deferred
                        .map(|event| event.apply(target))
                        .transpose()
                        .map(Option::flatten)
                });
                match translated {
                    Ok(Ok(_event)) => {
                        self.members[index].rebind = None;
                        self.frame_driver.reset_window_drawable(window);
                        if !self.members[index].close_requested {
                            // Portable metrics already precede later input in arrival order.
                            self.redraw_requests.push(window.platform_window());
                        }
                        NativeEventLoopDirective::WAIT
                    }
                    Ok(Err(error)) => {
                        mem::forget(error);
                        self.request_recovery();
                        NativeEventLoopDirective::EXIT
                    }
                    Err(_) => {
                        self.request_recovery();
                        NativeEventLoopDirective::EXIT
                    }
                }
            }
            Ok(Poll::Ready(Err(error))) => {
                mem::forget(error);
                self.request_recovery();
                NativeEventLoopDirective::EXIT
            }
            Err(_) => {
                self.request_recovery();
                NativeEventLoopDirective::EXIT
            }
        }
    }

    fn close_member(
        &mut self,
        binding: NativeWindowBinding,
        poll: bool,
    ) -> NativeWindowCloseOutcome {
        let Some(index) = self.member_index(binding) else {
            return NativeWindowCloseOutcome::recovery_required(
                false,
                NativeEventLoopDirective::EXIT,
            );
        };
        if !self.committed || self.stopping || !self.members[index].accepted {
            self.fail(
                NativeInitialWindowFailure::WindowClosedBeforePublication,
                false,
            );
            self.poll_failed_member(index);
            if self.members[index].cleanup == MemberCleanup::Released {
                // The event loop already entered Closing and no longer expects install proof.
                self.members[index].installed.take();
            }
            let directive = self.settle_failed_startup();
            return match self.members[index].cleanup {
                MemberCleanup::Released => NativeWindowCloseOutcome::released(directive),
                MemberCleanup::Active => NativeWindowCloseOutcome::pending(directive),
                _ => NativeWindowCloseOutcome::recovery_required(false, directive),
            };
        }
        self.members[index].close_requested = true;
        if let Some(window) = self.members[index].window {
            // Closing never reopens ordinary dispatch. Drop queued data without executing it
            // or allocating a temporary collection.
            self.frame_driver.discard_window_input(window);
        }
        if self.recovery_requested() {
            return NativeWindowCloseOutcome::recovery_required(
                false,
                NativeEventLoopDirective::EXIT,
            );
        }
        if self.members[index].rebind.is_some() {
            if !poll {
                return NativeWindowCloseOutcome::pending(NativeEventLoopDirective::POLL);
            }
            let directive = self.poll_pending_rebind(index);
            if directive.exits() || self.recovery_requested() {
                return NativeWindowCloseOutcome::recovery_required(
                    false,
                    NativeEventLoopDirective::EXIT,
                );
            }
            if self.members[index].rebind.is_some() {
                return NativeWindowCloseOutcome::pending(NativeEventLoopDirective::POLL);
            }
        }
        let Some(window) = self.members[index].window else {
            return NativeWindowCloseOutcome::recovery_required(
                false,
                NativeEventLoopDirective::EXIT,
            );
        };
        let outcome = if self.members[index].close_started {
            self.lifecycle.poll_window_close(window)
        } else {
            self.members[index].close_started = true;
            self.lifecycle.close_window(window)
        };
        match outcome {
            LifecycleWindowCloseOutcome::Pending { .. } => {
                NativeWindowCloseOutcome::pending(NativeEventLoopDirective::POLL)
            }
            LifecycleWindowCloseOutcome::Closed { .. } => {
                self.members[index].window = None;
                self.members[index].accepted = false;
                self.members[index].cleanup = MemberCleanup::Released;
                if self
                    .members
                    .iter()
                    .all(|member| member.cleanup == MemberCleanup::Released)
                {
                    self.startup.state.borrow_mut().cleanup = NativeInitialWindowCleanup::Released;
                }
                NativeWindowCloseOutcome::released(NativeEventLoopDirective::WAIT)
            }
            LifecycleWindowCloseOutcome::RecoveryRequired { closed, .. } => {
                if closed {
                    self.members[index].window = None;
                    self.members[index].cleanup = MemberCleanup::Released;
                }
                NativeWindowCloseOutcome::recovery_required(closed, NativeEventLoopDirective::EXIT)
            }
            LifecycleWindowCloseOutcome::Rejected { .. } => {
                NativeWindowCloseOutcome::recovery_required(false, NativeEventLoopDirective::EXIT)
            }
        }
    }
}

impl<S, F, T> NativeEventLoopApplication for NativeLifecycleApplication<S, F, T>
where
    S: RenderBackendBootstrap,
    S::Future: Future<Output = Result<S::Backend, S::Error>> + 'static,
    S::Error: Debug,
    <S::Backend as RenderBackend>::Error: Debug,
    F: FnOnce(
        &mut ApplicationLifecycle<NativeLifecyclePort<S::Backend>>,
        &[NativeInitialWindowTarget],
    ) -> NativeInitialWindowPublication<T>,
{
    fn observe_window_occlusion(
        &mut self,
        binding: NativeWindowBinding,
        occluded: bool,
    ) -> NativeEventLoopDirective {
        let Some(index) = self.member_index(binding) else {
            return NativeEventLoopDirective::EXIT;
        };
        if self.stopping || self.members[index].close_requested {
            return NativeEventLoopDirective::WAIT;
        }
        let Some(window) = self.members[index]
            .window
            .filter(|_| self.members[index].accepted)
        else {
            return NativeEventLoopDirective::EXIT;
        };
        self.frame_driver.observe_window_occlusion(window, occluded);
        NativeEventLoopDirective::WAIT
    }

    fn take_window_open_requests(&mut self) -> Vec<NativeWindowOpenRequest> {
        if self.stopping {
            return Vec::new();
        }
        self.requests_issued = true;
        self.members
            .iter_mut()
            .filter_map(|member| member.initial.take_open_request())
            .collect()
    }

    fn take_window_redraw_requests(&mut self) -> Vec<AppWindowId> {
        mem::take(&mut self.redraw_requests)
    }

    fn install_window(
        &mut self,
        binding: NativeWindowBinding,
        target: NativeWindowTargetLease<'_>,
    ) -> NativeWindowInstallOutcome {
        if target.binding() != binding {
            return self.invalid_install();
        }
        let Some(index) = self.begin_member(binding) else {
            return self.invalid_install();
        };
        if self.stopping {
            return self.finish_cancelled_target(index, target);
        }
        let metrics = target.metrics();
        let pending = match target.begin_bootstrap(&mut self.backend_bootstrap) {
            Ok(pending) => pending,
            Err(failure) => return self.finish_start_failure(index, *failure),
        };
        self.members[index].metrics = Some(metrics);
        self.members[index].pending = Some(Box::pin(pending));
        NativeWindowInstallOutcome::pending(NativeEventLoopDirective::POLL)
    }

    fn poll_window_install(&mut self, binding: NativeWindowBinding) -> NativeWindowInstallOutcome {
        let Some(index) = self.member_index(binding) else {
            return self.invalid_install();
        };
        if self.recovery_requested() && !self.stopping {
            // A sibling can report loss after publication but before this receipt is consumed.
            // Preserve that first reason and every original target instead of opening a Window.
            self.retain_publication_targets();
            self.fail(NativeInitialWindowFailure::LifecycleUnavailable, false);
        }
        if self.stopping {
            return self.failed_install_outcome(index);
        }
        if self.members[index].accepted {
            return self.invalid_install();
        }
        if self.committed && self.members[index].window.is_some() {
            let Some(installed) = self.members[index].installed.take() else {
                return self.invalid_install();
            };
            self.members[index].accepted = true;
            return NativeWindowInstallOutcome::accepted(installed, NativeEventLoopDirective::WAIT);
        }
        if self.members[index].installed.is_some() {
            return NativeWindowInstallOutcome::pending(NativeEventLoopDirective::POLL);
        }
        self.poll_pending_install(index)
    }

    fn dispatch_window_event(
        &mut self,
        binding: NativeWindowBinding,
        event: &WindowEvent,
    ) -> NativeEventLoopDirective {
        let Some(index) = self.member_index(binding) else {
            return NativeEventLoopDirective::EXIT;
        };
        let Some(window) = self.members[index]
            .window
            .filter(|_| self.members[index].accepted && !self.members[index].close_requested)
        else {
            return NativeEventLoopDirective::EXIT;
        };
        if self.stopping || self.recovery_requested() {
            return NativeEventLoopDirective::EXIT;
        }
        if matches!(event, WindowEvent::Focused(false)) {
            let owner = self.owner.as_mut().expect("live native owner");
            let member = &mut owner.members[index];
            member
                .pointer_input
                .cancel_on_blur(member.text_input.modifiers(), |event| {
                    owner.frame_driver.enqueue_window_event(window, event);
                });
        }
        let translated = {
            let NativeLifecycleApplicationOwner {
                members,
                frame_driver,
                ..
            } = self.owner.as_mut().expect("live native owner");
            members[index].text_input.translate(event, |event| {
                frame_driver.enqueue_window_event(window, event);
            })
        };
        if translated {
            // Keep the existing exact-Window queue armed while a renderer rebind is pending.
            // Frame execution resumes only after the same native target is acknowledged again.
            return if self.members[index].rebind.is_some() {
                NativeEventLoopDirective::POLL
            } else {
                NativeEventLoopDirective::WAIT
            };
        }
        let deferred = self.members[index]
            .rebind
            .as_ref()
            .and_then(|pending| pending.deferred_metrics);
        let basis = match deferred.map(DeferredNativeMetricsEvent::metrics) {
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
        let pointer = {
            let NativeLifecycleApplicationOwner {
                members,
                frame_driver,
                ..
            } = self.owner.as_mut().expect("live native owner");
            let member = &mut members[index];
            member.pointer_input.translate(
                event,
                basis.scale_factor(),
                member.text_input.modifiers(),
                std::time::Instant::now(),
                |event| frame_driver.enqueue_window_event(window, event),
            )
        };
        match pointer {
            Ok(true) => {
                return if self.members[index].rebind.is_some() {
                    NativeEventLoopDirective::POLL
                } else {
                    NativeEventLoopDirective::WAIT
                };
            }
            Err(()) => {
                self.request_recovery();
                return NativeEventLoopDirective::EXIT;
            }
            Ok(false) => {}
        }
        if self.members[index].rebind.is_some() {
            if let Some(deferred) = DeferredNativeMetricsEvent::from_window_event(basis, event) {
                let Some((portable, resize)) = deferred.portable_events() else {
                    self.request_recovery();
                    return NativeEventLoopDirective::EXIT;
                };
                if let WindowEvent::ScaleFactorChanged { scale_factor, .. } = event {
                    self.members[index].pointer_input.admit_scale(*scale_factor);
                }
                self.members[index]
                    .rebind
                    .as_mut()
                    .expect("pending rebind")
                    .deferred_metrics = Some(deferred);
                self.frame_driver.enqueue_window_event(window, portable);
                if let Some(resize) = resize {
                    self.frame_driver.enqueue_window_event(window, resize);
                }
            }
            return NativeEventLoopDirective::POLL;
        }
        match self.lifecycle.with_window_target(window, |_, target| {
            crate::window_metrics::translate_event(target, event)
        }) {
            Ok(Ok(Some((portable, resize)))) => {
                if let WindowEvent::ScaleFactorChanged { scale_factor, .. } = event {
                    self.members[index].pointer_input.admit_scale(*scale_factor);
                }
                self.frame_driver.enqueue_window_event(window, portable);
                if let Some(resize) = resize {
                    self.frame_driver.enqueue_window_event(window, resize);
                }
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
        let Some(index) = self.member_index(binding) else {
            return NativeEventLoopDirective::EXIT;
        };
        let Some(window) = self.members[index]
            .window
            .filter(|_| self.members[index].accepted && !self.members[index].close_requested)
        else {
            return NativeEventLoopDirective::EXIT;
        };
        if self.members[index].rebind.is_some() {
            return NativeEventLoopDirective::POLL;
        }
        let owner = self.owner.as_mut().expect("live native owner");
        match owner
            .frame_driver
            .drive_window(&mut owner.lifecycle, window)
        {
            Ok(outcome) => {
                if outcome.needs_redraw() {
                    owner.redraw_requests.push(window.platform_window());
                }
                if outcome.needs_poll() || outcome.needs_redraw() {
                    NativeEventLoopDirective::POLL
                } else {
                    NativeEventLoopDirective::WAIT
                }
            }
            Err(error) if *error.source() == NativeLifecycleFrameFailure::RebindRequired => {
                self.begin_window_rebind(index)
            }
            Err(_) => NativeEventLoopDirective::EXIT,
        }
    }

    fn sync_window_ime(
        &mut self,
        binding: NativeWindowBinding,
        native_focused: bool,
        send: &mut dyn FnMut(
            winit::window::ImeRequest,
        ) -> Result<(), winit::window::ImeRequestError>,
    ) -> NativeEventLoopDirective {
        let Some(index) = self.member_index(binding) else {
            return NativeEventLoopDirective::WAIT;
        };
        let member = &self.members[index];
        if !native_focused
            || self.stopping
            || self.recovery_requested()
            || !member.accepted
            || member.close_requested
        {
            let _ = self.members[index].ime.sync(None, send);
            return NativeEventLoopDirective::WAIT;
        }
        if member.rebind.is_some() {
            // Renderer binding loss preserves the same logical Window's applied session.
            // Acknowledgement and fresh presentation must precede any new geometry request.
            return NativeEventLoopDirective::WAIT;
        }
        let Some(window) = member.window else {
            return NativeEventLoopDirective::WAIT;
        };
        if self.frame_driver.pending_input_count(window) != 0 {
            return NativeEventLoopDirective::WAIT;
        }
        let Some(publication) = self.lifecycle.current_window_publication(window) else {
            let _ = self.members[index].ime.sync(None, send);
            return NativeEventLoopDirective::WAIT;
        };
        let feedback = self.lifecycle.with_window_target(window, |_, target| {
            let feedback = target.text_input_feedback()?;
            (feedback.window == window && feedback.input.publication_id() == publication)
                .then(|| (feedback.input.clone(), feedback.metrics.revision()))
        });
        let Ok(Some((feedback, metrics_revision))) = feedback else {
            // No matching presented frame yet. Keep an existing same-target session while the
            // next frame prepares geometry; never apply stale or test-id-derived coordinates.
            return NativeEventLoopDirective::WAIT;
        };
        let desired = feedback
            .focus()
            .zip(feedback.cursor_area())
            .map(|(focus, cursor_area)| NativeImeTarget {
                focus,
                cursor_area,
                metrics_revision,
            });
        // The target/Application borrow above ended before any native call can reenter winit.
        // A platform request error is observable but does not imply runtime ownership failure.
        let _ = self.members[index].ime.sync(desired, send);
        NativeEventLoopDirective::WAIT
    }

    fn begin_window_close(&mut self, binding: NativeWindowBinding) -> NativeWindowCloseOutcome {
        self.close_member(binding, false)
    }

    fn poll_window_close(&mut self, binding: NativeWindowBinding) -> NativeWindowCloseOutcome {
        self.close_member(binding, true)
    }

    fn window_destroyed(
        &mut self,
        binding: NativeWindowBinding,
        disposition: NativeWindowDestroyedDisposition,
    ) -> NativeEventLoopDirective {
        let Some(index) = self.member_index(binding) else {
            return NativeEventLoopDirective::EXIT;
        };
        if let Some(window) = self.members[index].window {
            self.frame_driver.discard_window_input(window);
        }
        if disposition == NativeWindowDestroyedDisposition::BeforeRelease {
            self.fail(NativeInitialWindowFailure::TargetRelease, true);
            self.members[index].cleanup = MemberCleanup::Retained;
            NativeEventLoopDirective::EXIT
        } else if self.members[index].cleanup == MemberCleanup::Released {
            if self
                .members
                .iter()
                .all(|member| member.cleanup == MemberCleanup::Released)
            {
                self.startup.state.borrow_mut().cleanup = NativeInitialWindowCleanup::Released;
            }
            NativeEventLoopDirective::WAIT
        } else {
            self.request_recovery();
            NativeEventLoopDirective::EXIT
        }
    }

    fn window_request_rejected(
        &mut self,
        rejected: Box<crate::event_loop::NativeWindowOpenRejected>,
    ) -> NativeEventLoopDirective {
        let platform = rejected.request().application();
        if let Some(member) = self.members.iter_mut().find(|member| {
            member.initial.platform_window() == platform
                && member.cleanup == MemberCleanup::Unstarted
        }) {
            member.cleanup = MemberCleanup::Released;
        }
        self.fail(NativeInitialWindowFailure::HostWindowRequest, false);
        NativeEventLoopDirective::POLL
    }

    fn window_creation_failed(
        &mut self,
        application: AppWindowId,
        _error: &winit::error::RequestError,
    ) -> NativeEventLoopDirective {
        if let Some(member) = self.members.iter_mut().find(|member| {
            member.initial.platform_window() == application
                && member.cleanup == MemberCleanup::Unstarted
        }) {
            member.cleanup = MemberCleanup::Released;
        }
        self.fail(NativeInitialWindowFailure::HostWindowRequest, false);
        NativeEventLoopDirective::POLL
    }

    fn window_registration_failed(
        &mut self,
        _application: AppWindowId,
        _native: winit::window::WindowId,
        _error: crate::event_loop::NativeWindowRegistrationError,
    ) -> NativeEventLoopDirective {
        self.fail(NativeInitialWindowFailure::HostWindowRequest, true);
        NativeEventLoopDirective::POLL
    }

    fn poll_host(&mut self) -> NativeEventLoopDirective {
        if self.stopping {
            for index in 0..self.members.len() {
                self.poll_failed_member(index);
            }
            return self.settle_failed_startup();
        }
        if self.recovery_requested() {
            return NativeEventLoopDirective::EXIT;
        }
        let mut directive = NativeEventLoopDirective::WAIT;
        for index in 0..self.members.len() {
            directive = directive.merge(self.poll_pending_rebind(index));
        }
        let work = self.lifecycle.poll_async_work();
        if work.made_progress() {
            let owner = self.owner.as_mut().expect("live native owner");
            owner
                .redraw_requests
                .extend(owner.members.iter().filter_map(|member| {
                    (member.accepted && !member.close_requested)
                        .then_some(member.initial.platform_window())
                }));
        }
        if work.needs_repoll() {
            directive = directive.merge(NativeEventLoopDirective::POLL);
        }
        if let Some(deadline) = self.lifecycle.next_quiescence_deadline() {
            directive = directive.merge(NativeEventLoopDirective::wait_until(deadline));
        }
        directive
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
        if self
            .members
            .iter()
            .any(|member| member.cleanup == MemberCleanup::Active)
        {
            self.fail(NativeInitialWindowFailure::TargetRelease, true);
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
