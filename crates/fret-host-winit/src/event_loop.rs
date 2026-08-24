//! Winit event-loop ownership and exact Window event admission.
//!
//! The event-loop owner retains OS Windows, maps every callback to one runtime Window generation,
//! and keeps logical close separate from physical destruction. Runtime/UI code is reached only
//! through [`NativeEventLoopApplication`]; the owner stores no author callback or raw handle.

use std::collections::{HashMap, HashSet, VecDeque};
use std::marker::PhantomData;
use std::rc::Rc;
use std::sync::Arc;

use fret_core::AppWindowId;
use fret_render::{
    RenderBackend, RenderTargetColorSpace, SurfaceMetrics, SurfaceMetricsRevision,
    SurfaceTargetError,
};
use winit::application::ApplicationHandler;
use winit::error::RequestError;
use winit::event::{StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow};
use winit::window::{Window, WindowAttributes, WindowId};

use crate::window_registry::{
    NativeWindowBinding, NativeWindowRegistry, NativeWindowRegistryError,
};
use crate::{NativeLifecyclePort, NativePortRegistrationError};

/// Event-loop scheduling requested by the framework-owned native composition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NativeEventLoopDirective {
    control_flow: ControlFlow,
    exit: bool,
}

impl NativeEventLoopDirective {
    pub const WAIT: Self = Self::continue_with(ControlFlow::Wait);
    pub const POLL: Self = Self::continue_with(ControlFlow::Poll);
    pub const EXIT: Self = Self {
        control_flow: ControlFlow::Wait,
        exit: true,
    };

    pub const fn continue_with(control_flow: ControlFlow) -> Self {
        Self {
            control_flow,
            exit: false,
        }
    }

    pub const fn control_flow(self) -> ControlFlow {
        self.control_flow
    }

    pub const fn exits(self) -> bool {
        self.exit
    }

    /// Combine independently requested work without letting an idle request hide an earlier exit
    /// or a stronger wake-up requirement.
    pub fn merge(self, other: Self) -> Self {
        if self.exit || other.exit {
            return Self::EXIT;
        }

        let control_flow = match (self.control_flow, other.control_flow) {
            (ControlFlow::Poll, _) | (_, ControlFlow::Poll) => ControlFlow::Poll,
            (ControlFlow::WaitUntil(left), ControlFlow::WaitUntil(right)) => {
                ControlFlow::WaitUntil(left.min(right))
            }
            (ControlFlow::WaitUntil(instant), ControlFlow::Wait)
            | (ControlFlow::Wait, ControlFlow::WaitUntil(instant)) => {
                ControlFlow::WaitUntil(instant)
            }
            (ControlFlow::Wait, ControlFlow::Wait) => ControlFlow::Wait,
        };
        Self::continue_with(control_flow)
    }

    fn apply(self, event_loop: &dyn ActiveEventLoop) {
        if self.exit {
            event_loop.exit();
        } else {
            event_loop.set_control_flow(self.control_flow);
        }
    }
}

/// One framework-owned request to create an OS Window.
#[must_use = "a native Window request must be queued or returned to its owner"]
#[derive(Debug)]
pub struct NativeWindowOpenRequest {
    application: AppWindowId,
    attributes: WindowAttributes,
}

impl NativeWindowOpenRequest {
    pub fn new(application: AppWindowId, attributes: WindowAttributes) -> Self {
        Self {
            application,
            attributes,
        }
    }

    pub const fn application(&self) -> AppWindowId {
        self.application
    }

    pub fn attributes(&self) -> &WindowAttributes {
        &self.attributes
    }

    pub fn into_parts(self) -> (AppWindowId, WindowAttributes) {
        (self.application, self.attributes)
    }
}

/// Reversible rejection before an OS Window creation request enters winit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeWindowOpenRejection {
    DuplicateApplication { application: AppWindowId },
    RecoveryBlockedApplication { application: AppWindowId },
}

/// Exact rejected request and its preflight reason.
#[must_use = "a rejected Window request retains its WindowAttributes"]
#[derive(Debug)]
pub struct NativeWindowOpenRejected {
    request: NativeWindowOpenRequest,
    reason: NativeWindowOpenRejection,
}

impl NativeWindowOpenRejected {
    pub fn request(&self) -> &NativeWindowOpenRequest {
        &self.request
    }

    pub const fn reason(&self) -> NativeWindowOpenRejection {
        self.reason
    }

    pub fn into_request(self) -> NativeWindowOpenRequest {
        self.request
    }
}

/// Failure to attach a newly created OS Window to the exact native/runtime registry.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NativeWindowRegistrationError {
    Registry(NativeWindowRegistryError),
    StateCollision { native: WindowId },
    RecoveryBlockedApplication { application: AppWindowId },
    InvalidMetrics(SurfaceTargetError),
}

/// Move-only native target authority issued by the event-loop owner.
///
/// The value exposes only code-free identity/metrics and one consuming installation operation. It
/// deliberately does not expose the retained winit Window or raw window/display handles.
#[must_use = "a native target lease must be installed or rejected with its Window request"]
pub struct NativeWindowTargetLease<'a> {
    binding: NativeWindowBinding,
    metrics: SurfaceMetrics,
    window: &'a Arc<dyn Window>,
    _event_loop_thread: PhantomData<Rc<()>>,
}

impl std::fmt::Debug for NativeWindowTargetLease<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("NativeWindowTargetLease")
            .field("binding", &self.binding)
            .field("metrics", &self.metrics)
            .finish()
    }
}

impl<'a> NativeWindowTargetLease<'a> {
    fn new(
        binding: NativeWindowBinding,
        window: &'a Arc<dyn Window>,
    ) -> Result<Self, SurfaceTargetError> {
        let size = window.surface_size();
        let metrics = SurfaceMetrics::new(
            SurfaceMetricsRevision::first(),
            size.width,
            size.height,
            window.scale_factor(),
            RenderTargetColorSpace::Srgb,
            true,
        )?;
        Ok(Self {
            binding,
            metrics,
            window,
            _event_loop_thread: PhantomData,
        })
    }

    pub const fn binding(&self) -> NativeWindowBinding {
        self.binding
    }

    pub const fn metrics(&self) -> SurfaceMetrics {
        self.metrics
    }

    /// Transfer the retained Window clone into the exact native lifecycle target registry.
    pub fn install<B: RenderBackend>(
        self,
        port: &mut NativeLifecyclePort<B>,
        backend: B,
    ) -> Result<(), NativePortRegistrationError<B>> {
        port.register_shared_window(
            self.binding.application(),
            Arc::clone(self.window),
            self.metrics,
            backend,
        )
    }
}

/// Event admission state retained only by the native host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeWindowEventState {
    Installing,
    Open,
    Closing,
    ReleasedAwaitingDestroyed,
}

/// Result of installing a newly created OS Window into the shared lifecycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeWindowInstallOutcome {
    Accepted { directive: NativeEventLoopDirective },
    Rejected { directive: NativeEventLoopDirective },
    RecoveryRequired { directive: NativeEventLoopDirective },
}

impl NativeWindowInstallOutcome {
    pub const fn accepted(directive: NativeEventLoopDirective) -> Self {
        Self::Accepted { directive }
    }

    pub const fn rejected(directive: NativeEventLoopDirective) -> Self {
        Self::Rejected { directive }
    }

    pub const fn recovery_required(directive: NativeEventLoopDirective) -> Self {
        Self::RecoveryRequired { directive }
    }
}

/// Result of starting or resuming one exact logical Window close.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeWindowCloseOutcome {
    Pending {
        directive: NativeEventLoopDirective,
    },
    Released {
        directive: NativeEventLoopDirective,
    },
    RecoveryRequired {
        released: bool,
        directive: NativeEventLoopDirective,
    },
}

impl NativeWindowCloseOutcome {
    pub const fn pending(directive: NativeEventLoopDirective) -> Self {
        Self::Pending { directive }
    }

    pub const fn released(directive: NativeEventLoopDirective) -> Self {
        Self::Released { directive }
    }

    pub const fn recovery_required(released: bool, directive: NativeEventLoopDirective) -> Self {
        Self::RecoveryRequired {
            released,
            directive,
        }
    }
}

/// Whether the OS destruction event arrived after the renderer/runtime release proof.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeWindowDestroyedDisposition {
    AfterRelease,
    BeforeRelease,
}

/// Observable result of one event-loop state transition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeEventLoopDisposition {
    InstallAccepted,
    InstallRejected,
    InstallRecoveryRequired,
    EventDispatched,
    FrameDriven,
    ClosePending,
    CloseRecoveryRequired,
    ReleaseAwaitingDestroyed,
    DestroyedAfterRelease,
    DestroyedBeforeRelease,
    RejectedUnknownWindow,
    RejectedStaleBinding,
    RejectedWindowState,
}

/// State change plus the two Window-handle actions understood by the concrete owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NativeEventLoopTransition {
    binding: Option<NativeWindowBinding>,
    disposition: NativeEventLoopDisposition,
    directive: NativeEventLoopDirective,
    request_redraw: bool,
    release_window: bool,
}

impl NativeEventLoopTransition {
    const fn rejected(disposition: NativeEventLoopDisposition) -> Self {
        Self {
            binding: None,
            disposition,
            directive: NativeEventLoopDirective::WAIT,
            request_redraw: false,
            release_window: false,
        }
    }

    const fn for_binding(
        binding: NativeWindowBinding,
        disposition: NativeEventLoopDisposition,
        directive: NativeEventLoopDirective,
        request_redraw: bool,
        release_window: bool,
    ) -> Self {
        Self {
            binding: Some(binding),
            disposition,
            directive,
            request_redraw,
            release_window,
        }
    }

    pub const fn binding(self) -> Option<NativeWindowBinding> {
        self.binding
    }

    pub const fn disposition(self) -> NativeEventLoopDisposition {
        self.disposition
    }

    pub const fn directive(self) -> NativeEventLoopDirective {
        self.directive
    }

    pub const fn requests_redraw(self) -> bool {
        self.request_redraw
    }

    pub const fn releases_window(self) -> bool {
        self.release_window
    }
}

/// Framework-owned composition invoked only after exact native Window admission.
///
/// Implementations own `ApplicationLifecycle`, renderer composition, event translation, and
/// supervised recovery. They must convert their internal failures into the code-free outcomes
/// below and must not retain borrowed `WindowEvent` values.
#[doc(hidden)]
pub trait NativeEventLoopApplication {
    /// Drain dynamic Window requests produced by runtime effects since the previous host turn.
    fn take_window_open_requests(&mut self) -> Vec<NativeWindowOpenRequest> {
        Vec::new()
    }

    /// Hand one exact OS Window to the lifecycle/renderer composition.
    fn install_window(
        &mut self,
        binding: NativeWindowBinding,
        target: NativeWindowTargetLease<'_>,
    ) -> NativeWindowInstallOutcome;

    /// Translate one ordinary winit event after native generation admission.
    fn dispatch_window_event(
        &mut self,
        binding: NativeWindowBinding,
        event: &WindowEvent,
    ) -> NativeEventLoopDirective;

    /// Drive the complete Input → Runtime → Publication → Render → Present → Completion → Safe
    /// Point frame sequence. This is called only for `WindowEvent::RedrawRequested`.
    fn drive_window_frame(&mut self, binding: NativeWindowBinding) -> NativeEventLoopDirective;

    fn begin_window_close(&mut self, binding: NativeWindowBinding) -> NativeWindowCloseOutcome;

    fn poll_window_close(&mut self, binding: NativeWindowBinding) -> NativeWindowCloseOutcome;

    fn window_destroyed(
        &mut self,
        binding: NativeWindowBinding,
        disposition: NativeWindowDestroyedDisposition,
    ) -> NativeEventLoopDirective;

    fn window_request_rejected(
        &mut self,
        _rejected: Box<NativeWindowOpenRejected>,
    ) -> NativeEventLoopDirective {
        NativeEventLoopDirective::EXIT
    }

    fn window_creation_failed(
        &mut self,
        _application: AppWindowId,
        _error: &RequestError,
    ) -> NativeEventLoopDirective {
        NativeEventLoopDirective::EXIT
    }

    fn window_registration_failed(
        &mut self,
        _application: AppWindowId,
        _native: WindowId,
        _error: NativeWindowRegistrationError,
    ) -> NativeEventLoopDirective {
        NativeEventLoopDirective::EXIT
    }

    fn poll_host(&mut self) -> NativeEventLoopDirective {
        NativeEventLoopDirective::WAIT
    }

    fn new_events(&mut self, _cause: StartCause) -> NativeEventLoopDirective {
        NativeEventLoopDirective::WAIT
    }

    fn resumed(&mut self) -> NativeEventLoopDirective {
        NativeEventLoopDirective::WAIT
    }

    fn suspended(&mut self) -> NativeEventLoopDirective {
        NativeEventLoopDirective::WAIT
    }

    fn surfaces_available(&mut self) -> NativeEventLoopDirective {
        NativeEventLoopDirective::WAIT
    }

    fn surfaces_destroyed(&mut self) -> NativeEventLoopDirective {
        NativeEventLoopDirective::WAIT
    }

    fn memory_warning(&mut self) -> NativeEventLoopDirective {
        NativeEventLoopDirective::WAIT
    }
}

/// Testable event-loop state machine. The concrete owner below supplies OS Window retention and
/// delegates every winit callback to this core.
#[doc(hidden)]
pub struct NativeEventLoopCore<A> {
    application: A,
    registry: NativeWindowRegistry,
    states: HashMap<WindowId, NativeWindowEventState>,
    recovery_blocked_applications: HashSet<AppWindowId>,
}

impl<A> NativeEventLoopCore<A> {
    pub fn new(application: A) -> Self {
        Self {
            application,
            registry: NativeWindowRegistry::default(),
            states: HashMap::new(),
            recovery_blocked_applications: HashSet::new(),
        }
    }

    pub fn application(&self) -> &A {
        &self.application
    }

    pub fn application_mut(&mut self) -> &mut A {
        &mut self.application
    }

    pub fn registry(&self) -> &NativeWindowRegistry {
        &self.registry
    }

    pub fn state(&self, binding: NativeWindowBinding) -> Option<NativeWindowEventState> {
        self.registry
            .validate(binding)
            .then(|| self.states.get(&binding.native()).copied())
            .flatten()
    }

    pub fn application_is_recovery_blocked(&self, application: AppWindowId) -> bool {
        self.recovery_blocked_applications.contains(&application)
    }

    pub fn begin_window_install(
        &mut self,
        native: WindowId,
        application: AppWindowId,
    ) -> Result<NativeWindowBinding, NativeWindowRegistrationError> {
        if self.recovery_blocked_applications.contains(&application) {
            return Err(NativeWindowRegistrationError::RecoveryBlockedApplication { application });
        }
        if self.states.contains_key(&native) {
            return Err(NativeWindowRegistrationError::StateCollision { native });
        }
        let binding = self
            .registry
            .bind(native, application)
            .map_err(NativeWindowRegistrationError::Registry)?;
        self.states
            .insert(native, NativeWindowEventState::Installing);
        Ok(binding)
    }

    pub fn install_window(
        &mut self,
        binding: NativeWindowBinding,
        target: NativeWindowTargetLease<'_>,
    ) -> NativeEventLoopTransition
    where
        A: NativeEventLoopApplication,
    {
        let outcome = self.application.install_window(binding, target);
        self.finish_window_install(binding, outcome)
    }

    /// Complete an install whose lifecycle work was driven by an enclosing owner. This is also
    /// the narrow seam used by headless composition tests after they install an opaque target.
    pub fn finish_window_install(
        &mut self,
        binding: NativeWindowBinding,
        outcome: NativeWindowInstallOutcome,
    ) -> NativeEventLoopTransition {
        if !self.registry.validate(binding) {
            return NativeEventLoopTransition::rejected(
                NativeEventLoopDisposition::RejectedStaleBinding,
            );
        }
        if self.states.get(&binding.native()) != Some(&NativeWindowEventState::Installing) {
            return NativeEventLoopTransition::for_binding(
                binding,
                NativeEventLoopDisposition::RejectedWindowState,
                NativeEventLoopDirective::WAIT,
                false,
                false,
            );
        }

        match outcome {
            NativeWindowInstallOutcome::Accepted { directive } => {
                self.states
                    .insert(binding.native(), NativeWindowEventState::Open);
                NativeEventLoopTransition::for_binding(
                    binding,
                    NativeEventLoopDisposition::InstallAccepted,
                    directive,
                    true,
                    false,
                )
            }
            NativeWindowInstallOutcome::Rejected { directive } => {
                self.states.insert(
                    binding.native(),
                    NativeWindowEventState::ReleasedAwaitingDestroyed,
                );
                NativeEventLoopTransition::for_binding(
                    binding,
                    NativeEventLoopDisposition::InstallRejected,
                    directive,
                    false,
                    true,
                )
            }
            NativeWindowInstallOutcome::RecoveryRequired { directive } => {
                self.states
                    .insert(binding.native(), NativeWindowEventState::Closing);
                NativeEventLoopTransition::for_binding(
                    binding,
                    NativeEventLoopDisposition::InstallRecoveryRequired,
                    directive.merge(NativeEventLoopDirective::POLL),
                    false,
                    false,
                )
            }
        }
    }
}

impl<A: NativeEventLoopApplication> NativeEventLoopCore<A> {
    pub fn handle_window_event(
        &mut self,
        native: WindowId,
        event: &WindowEvent,
    ) -> NativeEventLoopTransition {
        let Some(binding) = self.registry.resolve_native(native) else {
            return NativeEventLoopTransition::rejected(
                NativeEventLoopDisposition::RejectedUnknownWindow,
            );
        };
        self.handle_captured_window_event(binding, event)
    }

    /// Revalidate an event binding captured by a deferred native translator immediately before it
    /// enters lifecycle code.
    pub fn handle_captured_window_event(
        &mut self,
        binding: NativeWindowBinding,
        event: &WindowEvent,
    ) -> NativeEventLoopTransition {
        if !self.registry.validate(binding) {
            return NativeEventLoopTransition::rejected(
                NativeEventLoopDisposition::RejectedStaleBinding,
            );
        }
        let Some(state) = self.states.get(&binding.native()).copied() else {
            return NativeEventLoopTransition::for_binding(
                binding,
                NativeEventLoopDisposition::RejectedWindowState,
                NativeEventLoopDirective::WAIT,
                false,
                false,
            );
        };

        match event {
            WindowEvent::Destroyed => self.handle_destroyed(binding, state),
            WindowEvent::CloseRequested => self.handle_close_requested(binding, state),
            WindowEvent::RedrawRequested if state == NativeWindowEventState::Open => {
                let directive = self.application.drive_window_frame(binding);
                NativeEventLoopTransition::for_binding(
                    binding,
                    NativeEventLoopDisposition::FrameDriven,
                    directive,
                    false,
                    false,
                )
            }
            _ if state == NativeWindowEventState::Open => {
                let directive = self.application.dispatch_window_event(binding, event);
                NativeEventLoopTransition::for_binding(
                    binding,
                    NativeEventLoopDisposition::EventDispatched,
                    directive,
                    true,
                    false,
                )
            }
            _ => NativeEventLoopTransition::for_binding(
                binding,
                NativeEventLoopDisposition::RejectedWindowState,
                NativeEventLoopDirective::WAIT,
                false,
                false,
            ),
        }
    }

    fn handle_close_requested(
        &mut self,
        binding: NativeWindowBinding,
        state: NativeWindowEventState,
    ) -> NativeEventLoopTransition {
        let outcome = match state {
            NativeWindowEventState::Open => {
                self.states
                    .insert(binding.native(), NativeWindowEventState::Closing);
                self.application.begin_window_close(binding)
            }
            NativeWindowEventState::Closing => self.application.poll_window_close(binding),
            NativeWindowEventState::Installing
            | NativeWindowEventState::ReleasedAwaitingDestroyed => {
                return NativeEventLoopTransition::for_binding(
                    binding,
                    NativeEventLoopDisposition::RejectedWindowState,
                    NativeEventLoopDirective::WAIT,
                    false,
                    false,
                );
            }
        };
        self.apply_close_outcome(binding, outcome)
    }

    fn apply_close_outcome(
        &mut self,
        binding: NativeWindowBinding,
        outcome: NativeWindowCloseOutcome,
    ) -> NativeEventLoopTransition {
        match outcome {
            NativeWindowCloseOutcome::Pending { directive } => {
                self.states
                    .insert(binding.native(), NativeWindowEventState::Closing);
                NativeEventLoopTransition::for_binding(
                    binding,
                    NativeEventLoopDisposition::ClosePending,
                    directive.merge(NativeEventLoopDirective::POLL),
                    false,
                    false,
                )
            }
            NativeWindowCloseOutcome::Released { directive } => {
                self.mark_released(binding, directive, false)
            }
            NativeWindowCloseOutcome::RecoveryRequired {
                released,
                directive,
            } => {
                if released {
                    self.mark_released(binding, directive, true)
                } else {
                    self.states
                        .insert(binding.native(), NativeWindowEventState::Closing);
                    NativeEventLoopTransition::for_binding(
                        binding,
                        NativeEventLoopDisposition::CloseRecoveryRequired,
                        directive,
                        false,
                        false,
                    )
                }
            }
        }
    }

    fn mark_released(
        &mut self,
        binding: NativeWindowBinding,
        directive: NativeEventLoopDirective,
        recovery_required: bool,
    ) -> NativeEventLoopTransition {
        self.states.insert(
            binding.native(),
            NativeWindowEventState::ReleasedAwaitingDestroyed,
        );
        NativeEventLoopTransition::for_binding(
            binding,
            if recovery_required {
                NativeEventLoopDisposition::CloseRecoveryRequired
            } else {
                NativeEventLoopDisposition::ReleaseAwaitingDestroyed
            },
            directive,
            false,
            true,
        )
    }

    fn handle_destroyed(
        &mut self,
        binding: NativeWindowBinding,
        state: NativeWindowEventState,
    ) -> NativeEventLoopTransition {
        let disposition = if state == NativeWindowEventState::ReleasedAwaitingDestroyed {
            NativeWindowDestroyedDisposition::AfterRelease
        } else {
            NativeWindowDestroyedDisposition::BeforeRelease
        };
        if disposition == NativeWindowDestroyedDisposition::BeforeRelease {
            self.recovery_blocked_applications
                .insert(binding.application());
        }
        self.states.remove(&binding.native());
        if self
            .registry
            .unbind(binding.native(), binding.generation())
            .is_err()
        {
            return NativeEventLoopTransition::rejected(
                NativeEventLoopDisposition::RejectedStaleBinding,
            );
        }
        let directive = self.application.window_destroyed(binding, disposition);
        NativeEventLoopTransition::for_binding(
            binding,
            match disposition {
                NativeWindowDestroyedDisposition::AfterRelease => {
                    NativeEventLoopDisposition::DestroyedAfterRelease
                }
                NativeWindowDestroyedDisposition::BeforeRelease => {
                    NativeEventLoopDisposition::DestroyedBeforeRelease
                }
            },
            directive,
            false,
            true,
        )
    }

    /// Resume every exact close in deterministic native-ID order, then poll host/runtime work once.
    pub fn poll_host_turn(&mut self) -> NativeEventLoopPollReport {
        let mut bindings: Vec<_> = self
            .states
            .iter()
            .filter_map(|(native, state)| {
                (*state == NativeWindowEventState::Closing)
                    .then(|| self.registry.resolve_native(*native))
                    .flatten()
            })
            .collect();
        bindings.sort_by_key(|binding| binding.native().into_raw());

        let mut transitions = Vec::with_capacity(bindings.len());
        let mut directive = NativeEventLoopDirective::WAIT;
        for binding in bindings {
            if !self.registry.validate(binding)
                || self.states.get(&binding.native()) != Some(&NativeWindowEventState::Closing)
            {
                continue;
            }
            let outcome = self.application.poll_window_close(binding);
            let transition = self.apply_close_outcome(binding, outcome);
            directive = directive.merge(transition.directive());
            transitions.push(transition);
        }
        directive = directive.merge(self.application.poll_host());
        let pending_closes = self
            .states
            .values()
            .filter(|state| **state == NativeWindowEventState::Closing)
            .count();
        if pending_closes != 0 {
            directive = directive.merge(NativeEventLoopDirective::POLL);
        }

        NativeEventLoopPollReport {
            transitions,
            pending_closes,
            directive,
        }
    }
}

/// Bounded host-poll result; release actions are applied by the concrete Window owner.
#[derive(Debug)]
pub struct NativeEventLoopPollReport {
    transitions: Vec<NativeEventLoopTransition>,
    pending_closes: usize,
    directive: NativeEventLoopDirective,
}

impl NativeEventLoopPollReport {
    pub fn transitions(&self) -> &[NativeEventLoopTransition] {
        &self.transitions
    }

    pub const fn pending_closes(&self) -> usize {
        self.pending_closes
    }

    pub const fn directive(&self) -> NativeEventLoopDirective {
        self.directive
    }
}

/// Real winit [`ApplicationHandler`] retaining every OS Window until the lifecycle reports exact
/// renderer/runtime release and winit subsequently reports `Destroyed`.
pub struct NativeEventLoopOwner<A: NativeEventLoopApplication> {
    core: NativeEventLoopCore<A>,
    windows: HashMap<WindowId, Arc<dyn Window>>,
    open_requests: VecDeque<NativeWindowOpenRequest>,
    surfaces_available: bool,
}

impl<A: NativeEventLoopApplication> NativeEventLoopOwner<A> {
    pub fn new(application: A) -> Self {
        Self {
            core: NativeEventLoopCore::new(application),
            windows: HashMap::new(),
            open_requests: VecDeque::new(),
            surfaces_available: false,
        }
    }

    pub fn application(&self) -> &A {
        self.core.application()
    }

    pub fn application_mut(&mut self) -> &mut A {
        self.core.application_mut()
    }

    pub fn queue_window(
        &mut self,
        request: NativeWindowOpenRequest,
    ) -> Result<(), Box<NativeWindowOpenRejected>> {
        let application = request.application();
        let reason = if self
            .core
            .registry()
            .resolve_application(application)
            .is_some()
            || self
                .open_requests
                .iter()
                .any(|queued| queued.application() == application)
        {
            Some(NativeWindowOpenRejection::DuplicateApplication { application })
        } else if self.core.application_is_recovery_blocked(application) {
            Some(NativeWindowOpenRejection::RecoveryBlockedApplication { application })
        } else {
            None
        };
        if let Some(reason) = reason {
            return Err(Box::new(NativeWindowOpenRejected { request, reason }));
        }
        self.open_requests.push_back(request);
        Ok(())
    }

    pub fn binding_for_application(&self, application: AppWindowId) -> Option<NativeWindowBinding> {
        self.core.registry().resolve_application(application)
    }

    pub fn window_count(&self) -> usize {
        self.windows.len()
    }

    fn collect_application_window_requests(&mut self) -> NativeEventLoopDirective {
        let requests = self.core.application_mut().take_window_open_requests();
        let mut directive = NativeEventLoopDirective::WAIT;
        for request in requests {
            if let Err(rejected) = self.queue_window(request) {
                directive = directive.merge(
                    self.core
                        .application_mut()
                        .window_request_rejected(rejected),
                );
            }
        }
        directive
    }

    fn create_queued_windows(
        &mut self,
        event_loop: &dyn ActiveEventLoop,
    ) -> NativeEventLoopDirective {
        if !self.surfaces_available {
            return NativeEventLoopDirective::WAIT;
        }

        let mut directive = NativeEventLoopDirective::WAIT;
        while let Some(request) = self.open_requests.pop_front() {
            let (application, attributes) = request.into_parts();
            let window = match event_loop.create_window(attributes) {
                Ok(window) => window,
                Err(error) => {
                    directive = directive.merge(
                        self.core
                            .application_mut()
                            .window_creation_failed(application, &error),
                    );
                    continue;
                }
            };
            let window: Arc<dyn Window> = Arc::from(window);
            let native = window.id();
            let binding = match self.core.begin_window_install(native, application) {
                Ok(binding) => binding,
                Err(error) => {
                    directive =
                        directive.merge(self.core.application_mut().window_registration_failed(
                            application,
                            native,
                            error,
                        ));
                    drop(window);
                    continue;
                }
            };
            self.windows.insert(native, window);
            let Some(window) = self.windows.get(&native) else {
                let rejected = self.core.application_mut().window_registration_failed(
                    application,
                    native,
                    NativeWindowRegistrationError::StateCollision { native },
                );
                let transition = self
                    .core
                    .finish_window_install(binding, NativeWindowInstallOutcome::rejected(rejected));
                directive = directive.merge(self.apply_transition(transition));
                continue;
            };
            let target = match NativeWindowTargetLease::new(binding, window) {
                Ok(target) => target,
                Err(error) => {
                    let registration_error = NativeWindowRegistrationError::InvalidMetrics(error);
                    let rejected = self.core.application_mut().window_registration_failed(
                        application,
                        native,
                        registration_error,
                    );
                    let transition = self.core.finish_window_install(
                        binding,
                        NativeWindowInstallOutcome::rejected(rejected),
                    );
                    directive = directive.merge(self.apply_transition(transition));
                    continue;
                }
            };
            let transition = self.core.install_window(binding, target);
            directive = directive.merge(self.apply_transition(transition));
        }
        directive
    }

    fn apply_transition(
        &mut self,
        transition: NativeEventLoopTransition,
    ) -> NativeEventLoopDirective {
        if let Some(binding) = transition.binding() {
            if transition.requests_redraw()
                && let Some(window) = self.windows.get(&binding.native())
            {
                window.request_redraw();
            }
            if transition.releases_window() {
                self.windows.remove(&binding.native());
            }
        }
        transition.directive()
    }

    fn poll_host(&mut self, event_loop: &dyn ActiveEventLoop) {
        let mut directive = self.collect_application_window_requests();
        directive = directive.merge(self.create_queued_windows(event_loop));
        let report = self.core.poll_host_turn();
        for transition in report.transitions().iter().copied() {
            directive = directive.merge(self.apply_transition(transition));
        }
        directive = directive.merge(report.directive());
        directive.apply(event_loop);
    }
}

impl<A: NativeEventLoopApplication> ApplicationHandler for NativeEventLoopOwner<A> {
    fn new_events(&mut self, event_loop: &dyn ActiveEventLoop, cause: StartCause) {
        self.core
            .application_mut()
            .new_events(cause)
            .apply(event_loop);
    }

    fn resumed(&mut self, event_loop: &dyn ActiveEventLoop) {
        self.core.application_mut().resumed().apply(event_loop);
    }

    fn can_create_surfaces(&mut self, event_loop: &dyn ActiveEventLoop) {
        self.surfaces_available = true;
        let mut directive = self.core.application_mut().surfaces_available();
        directive = directive.merge(self.collect_application_window_requests());
        directive = directive.merge(self.create_queued_windows(event_loop));
        directive.apply(event_loop);
    }

    fn proxy_wake_up(&mut self, event_loop: &dyn ActiveEventLoop) {
        self.poll_host(event_loop);
    }

    fn window_event(
        &mut self,
        event_loop: &dyn ActiveEventLoop,
        window_id: WindowId,
        event: WindowEvent,
    ) {
        let transition = self.core.handle_window_event(window_id, &event);
        let mut directive = self.apply_transition(transition);
        directive = directive.merge(self.collect_application_window_requests());
        directive = directive.merge(self.create_queued_windows(event_loop));
        directive.apply(event_loop);
    }

    fn about_to_wait(&mut self, event_loop: &dyn ActiveEventLoop) {
        self.poll_host(event_loop);
    }

    fn suspended(&mut self, event_loop: &dyn ActiveEventLoop) {
        self.core.application_mut().suspended().apply(event_loop);
    }

    fn destroy_surfaces(&mut self, event_loop: &dyn ActiveEventLoop) {
        self.surfaces_available = false;
        self.core
            .application_mut()
            .surfaces_destroyed()
            .apply(event_loop);
    }

    fn memory_warning(&mut self, event_loop: &dyn ActiveEventLoop) {
        self.core
            .application_mut()
            .memory_warning()
            .apply(event_loop);
    }
}
