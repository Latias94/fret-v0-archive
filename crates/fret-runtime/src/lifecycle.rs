//! Host-neutral application lifecycle coordination.
//!
//! This module is an owner-crate integration seam. Public Fret application authors must not name
//! these types directly; the final `fret` facade and Test/native/web adapters consume this single
//! state machine instead of recreating scope, Window, publication, or recovery sequencing.

use std::collections::{HashMap, HashSet};
use std::mem::ManuallyDrop;
use std::ops::{Deref, DerefMut};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::{Rc, Weak};
use std::task::Poll;

use fret_core::time::Instant;
use fret_core::{AppWindowId, Event};
use slotmap::Key;

use crate::application::{
    Application, ApplicationLifetimeAnchor, LifecycleFinalExitGateState,
    LifecycleRuntimeShutdownState, LifecycleWindowUiShutdownState, RuntimeInner,
};
use crate::entity::{Entity, EntityError, EntityId, EntityReclaim, EntityReclaimError};
use crate::execution::{AsyncWorkPoll, DispatcherHandle, FutureSpawnerHandle};
use crate::extension::{
    Change as ExtensionControllerChange, Controller as ExtensionController,
    ControllerBackend as ExtensionControllerBackend, Extension, ExtensionCommit, ExtensionError,
    ExtensionId, ExtensionRestartReason, ExtensionStartupWindowOwner, ExtensionTransaction,
    InstallOutcome as ExtensionControllerInstallOutcome,
    InvalidOperation as InvalidExtensionControllerOperation,
    InvalidOperationReason as InvalidExtensionControllerOperationReason,
    LifecycleExtensionShutdown, LifecycleExtensionShutdownReceipt,
    Operation as ExtensionControllerOperation, OperationKind as ExtensionControllerOperationKind,
    PollOutcome as ExtensionControllerPollOutcome,
    RecoveryRequired as ExtensionControllerRecoveryRequired, RejectedChange, RejectedExtensions,
    Rejection as ExtensionControllerRejection, RejectionKind as ExtensionControllerRejectionKind,
    ReplaceOutcome as ExtensionControllerReplaceOutcome,
    UninstallOutcome as ExtensionControllerUninstallOutcome,
};
use crate::owner::CodeOrigin;
use crate::owner::{OwnerError, OwnerId};
use crate::platform_completion::{
    PlatformCompletion, PlatformCompletionDrainReport, PlatformCompletionPayload,
};
use crate::recovery::{
    LiveCodeSafePoint, RecoveryActivityGuard, RecoveryActivityKind, RecoveryCheckpoint,
    RecoveryCheckpointStatus, RecoveryExtensionOperationKind, RecoveryMode, RecoveryOutcome,
    RecoveryPhase, RecoveryPoll, RecoveryRequestSnapshot, RecoveryRuntimeBlocker,
    RecoverySafePointBlocker, RecoverySafePointPoll, RecoverySessionId,
    RecoveryShutdownDisposition, RecoveryShutdownReport, RecoveryTarget,
    RecoveryTargetTeardownPhase, RecoveryTeardownFailure, RecoveryWindowTeardownPhase,
};
use crate::resource::{
    Resource, ResourceError, ResourceId, ResourceSlot, ResourceSnapshot, ScopeError, ScopeId,
    ScopeKey,
};
use crate::restart::{RuntimeEntryError, RuntimeRestartReason, UiWindowExecutionPhase};
#[cfg(test)]
use crate::window_publication::InitialWindowPublicationCommitReceipt;
use crate::window_publication::{
    AcceptedInitialWindowPublication, AcceptedInitialWindowPublicationBatch,
    CommittedInitialWindowPublicationBatch, InitialWindowSourceActivationFailure,
    InitialWindowSourceActivationHandoff, ViewPlacementId, WindowPublicationError,
    WindowPublicationId, WindowUiAuthority,
};

/// Code-free identity for one host-owned Window retirement operation.
#[doc(hidden)]
#[derive(Debug, PartialEq, Eq, Hash)]
pub struct LifecycleWindowRetirementToken {
    raw: u64,
}

impl LifecycleWindowRetirementToken {
    const fn new(raw: u64) -> Self {
        Self { raw }
    }

    #[doc(hidden)]
    pub const fn raw(&self) -> u64 {
        self.raw
    }
}

/// Code-free, stable port failure data retained by the lifecycle across recovery polls.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LifecyclePortError {
    code: u32,
    kind: LifecyclePortErrorKind,
}

/// Code-free classification separating reversible failures, surface rebind and fatal recovery.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LifecyclePortErrorKind {
    Standard,
    RenderOccluded,
    RebindRequired,
    Fatal,
}

impl LifecyclePortError {
    /// Report an unavailable drawable without failure; recognized only by the render boundary.
    #[doc(hidden)]
    pub const fn render_occluded(code: u32) -> Self {
        Self {
            code,
            kind: LifecyclePortErrorKind::RenderOccluded,
        }
    }

    #[doc(hidden)]
    pub const fn is_render_occluded(self) -> bool {
        matches!(self.kind, LifecyclePortErrorKind::RenderOccluded)
    }

    /// Creates a stable numeric port error. The port must keep the code meaningful and
    /// code-free; human-readable diagnostics belong in a separate, runtime-owned sidecar.
    #[doc(hidden)]
    pub const fn new(code: u32) -> Self {
        Self {
            code,
            kind: LifecyclePortErrorKind::Standard,
        }
    }

    /// Creates a code-free port failure requesting a fresh renderer binding for the same target.
    /// The lifecycle keeps the Window/publication live and leaves recovery admission unchanged.
    #[doc(hidden)]
    pub const fn rebind_required(code: u32) -> Self {
        Self {
            code,
            kind: LifecyclePortErrorKind::RebindRequired,
        }
    }

    /// Reject normal work and enter sticky recovery through this same lifecycle owner.
    #[doc(hidden)]
    pub const fn fatal(code: u32) -> Self {
        Self {
            code,
            kind: LifecyclePortErrorKind::Fatal,
        }
    }

    #[doc(hidden)]
    pub const fn is_fatal(self) -> bool {
        matches!(self.kind, LifecyclePortErrorKind::Fatal)
    }

    #[doc(hidden)]
    pub const fn code(self) -> u32 {
        self.code
    }

    #[doc(hidden)]
    pub const fn kind(self) -> LifecyclePortErrorKind {
        self.kind
    }

    #[doc(hidden)]
    pub const fn is_rebind_required(self) -> bool {
        matches!(self.kind, LifecyclePortErrorKind::RebindRequired)
    }
}

/// Host-specific target ownership used by the runtime-owned lifecycle state machine.
///
/// The lifecycle retains only the kernel-owned `LifecycleWindowRetirementToken` and
/// `LifecyclePortError` DTOs. This trait therefore cannot smuggle callbacks, trait-object vtables,
/// or author Drop glue through an associated pending value. `WindowTarget` remains subject to the
/// explicit release/unknown-outcome protocol. Dropping the port must not implicitly release,
/// retry, or destroy a retained Window target; exact target authority lives in
/// [`ApplicationLifecycle`] until an acknowledged release or an explicit final-exit quarantine
/// disposition consumes it.
#[doc(hidden)]
pub trait ApplicationLifecyclePort {
    type WindowTarget;

    fn prepare_window_target(
        &mut self,
        platform_window: AppWindowId,
    ) -> Result<Self::WindowTarget, LifecyclePortError>;

    /// Admit initial CPU authoring against this exact already-prepared target.
    ///
    /// The lifecycle checks before allocating the root and again before the batch publication
    /// continuation. This does not borrow UI services, transfer target custody or certify atomic
    /// physical health. Fatal failure keeps the existing lifecycle responsible for recovery.
    fn check_initial_window_target(
        &mut self,
        target: &mut Self::WindowTarget,
    ) -> Result<(), LifecyclePortError>;

    /// Release a target that never became reachable or that has completed retirement.
    ///
    /// A returned error must leave the target value available for exact retry. A panic has unknown
    /// external disposition and is quarantined without another ordinary release attempt.
    fn release_window_target(
        &mut self,
        target: &mut Self::WindowTarget,
    ) -> Result<(), LifecyclePortError>;

    /// Begin one exact retirement using the token minted and retained by the lifecycle.
    ///
    /// The port must not cross an irreversible retirement boundary before returning `Ok`. An
    /// error or panic therefore means that no resumable operation was installed and the target
    /// remains under the lifecycle's existing recovery authority.
    fn begin_window_retirement(
        &mut self,
        app: &mut Application,
        authority: &WindowUiAuthority,
        target: &mut Self::WindowTarget,
        retirement: &LifecycleWindowRetirementToken,
        window: LifecycleWindowId,
        publication: LifecycleWindowPublication,
    ) -> Result<(), LifecyclePortError>;

    /// Poll the exact token previously admitted by [`Self::begin_window_retirement`].
    fn poll_window_retirement(
        &mut self,
        app: &mut Application,
        authority: &WindowUiAuthority,
        target: &mut Self::WindowTarget,
        retirement: &LifecycleWindowRetirementToken,
        window: LifecycleWindowId,
        publication: LifecycleWindowPublication,
    ) -> LifecycleWindowRetirement<LifecyclePortError>;
}

/// Host-neutral synchronous input ingress for a lifecycle-owned Window.
///
/// The lifecycle supplies the exact Application, UI authority, target, logical Window, and
/// current publication as one borrowed operation. Implementations must not retain any of those
/// values or the borrowed event beyond the call.
#[doc(hidden)]
pub trait ApplicationLifecycleInputPort: ApplicationLifecyclePort {
    /// Enqueue one sealed platform completion for a future host turn.
    #[doc(hidden)]
    fn enqueue_platform_completion(
        &mut self,
        completion: PlatformCompletion,
    ) -> Result<(), PlatformCompletion> {
        Err(completion)
    }

    /// Rebuild one exact current placement batch and return the newly committed Window identity.
    ///
    /// The lifecycle re-reads the runtime head after every return or panic, so an implementation
    /// may report either a reversible pre-commit rejection or a committed recovery failure without
    /// losing custody of the actual current head.
    fn republish_window(
        &mut self,
        app: &mut Application,
        authority: &WindowUiAuthority,
        target: &mut Self::WindowTarget,
        window: LifecycleWindowId,
        invalidations: &LifecycleWindowInvalidationBatch,
    ) -> Result<WindowPublicationId, LifecyclePortError>;

    fn dispatch_window_event(
        &mut self,
        app: &mut Application,
        authority: &WindowUiAuthority,
        target: &mut Self::WindowTarget,
        window: LifecycleWindowId,
        publication: LifecycleWindowPublication,
        event: &Event,
    ) -> Result<(), LifecyclePortError>;

    /// Drain host-owned platform completions through the runtime's origin validation boundary.
    ///
    /// Ports that do not provide platform completion ingress return an empty report. The host
    /// owns the queue and any retry policy; the runtime owns validation and user-code dispatch.
    #[doc(hidden)]
    fn drain_platform_completions<F>(
        &mut self,
        _app: &mut Application,
        _budget: usize,
        _dispatch: F,
    ) -> PlatformCompletionDrainReport
    where
        F: FnMut(&mut Application, CodeOrigin, AppWindowId, PlatformCompletionPayload),
    {
        PlatformCompletionDrainReport::empty()
    }
}

/// Host-neutral render/present seam for one exact lifecycle-owned Window.
///
/// The lifecycle supplies the current Application, UI authority, target, logical Window, and
/// publication only for the borrowed call. The port owns layout/paint integration and renderer
/// presentation authority; callers never receive the raw Application or Window target.
#[doc(hidden)]
pub trait ApplicationLifecycleFramePort: ApplicationLifecycleInputPort {
    /// Code-free move-only authorization for one backend-prepared frame. Dropping this value must
    /// not release or discard backend state; an unconsumed value leaves the target recovery-bound.
    type WindowPresentation;

    /// Build and render one frame for the exact current Window publication.
    fn render_window_frame(
        &mut self,
        app: &mut Application,
        authority: &WindowUiAuthority,
        target: &mut Self::WindowTarget,
        window: LifecycleWindowId,
        publication: LifecycleWindowPublication,
        frame_sequence: u64,
    ) -> Result<Self::WindowPresentation, LifecyclePortError>;

    /// Present the exact move-only frame authority returned by [`Self::render_window_frame`].
    fn present_window_frame(
        &mut self,
        app: &mut Application,
        authority: &WindowUiAuthority,
        target: &mut Self::WindowTarget,
        window: LifecycleWindowId,
        publication: LifecycleWindowPublication,
        presentation: &mut Option<Self::WindowPresentation>,
    ) -> Result<(), LifecyclePortError>;

    /// Quarantine an exact unconsumed presentation without invoking backend discard or Drop glue.
    ///
    /// The lifecycle retains ownership of `presentation` across this call. A successful return
    /// certifies that the backend no longer has a retryable pending frame, while the target remains
    /// recovery-bound until process/page teardown. An error or panic leaves exact target custody in
    /// the lifecycle, which will mark release outcome unknown instead of retrying ordinary close.
    fn abandon_window_frame(
        &mut self,
        target: &mut Self::WindowTarget,
        window: LifecycleWindowId,
        publication: LifecycleWindowPublication,
        presentation: &Self::WindowPresentation,
    ) -> Result<(), LifecyclePortError>;
}

/// One runtime-issued exact placement batch for a single current Window publication.
///
/// The constructor remains private to the lifecycle. Host/UI ports may inspect the code-free
/// coordinates only for the borrowed synchronous republish operation; they cannot widen a stale
/// placement request into another publication generation.
#[doc(hidden)]
#[derive(Debug)]
pub struct LifecycleWindowInvalidationBatch {
    publication: WindowPublicationId,
    placements: Vec<ViewPlacementId>,
}

impl LifecycleWindowInvalidationBatch {
    #[doc(hidden)]
    pub const fn publication_id(&self) -> WindowPublicationId {
        self.publication
    }

    #[doc(hidden)]
    pub fn placements(&self) -> &[ViewPlacementId] {
        &self.placements
    }
}

struct LifecycleWindowRepublishCandidate {
    window: LifecycleWindowId,
    invalidations: LifecycleWindowInvalidationBatch,
}

/// Runtime-private description of one logical Window requested by a host adapter.
#[doc(hidden)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LifecycleWindowRequest {
    platform_window: AppWindowId,
    scope_key: ScopeKey,
    name: String,
    workspace: Option<ScopeId>,
}

/// One homogeneous initial-Window request consumed by the lifecycle batch transaction.
#[doc(hidden)]
pub struct LifecycleInitialWindowRequest<R, A = LifecycleTypedInitialWindowRoot<R>> {
    request: LifecycleWindowRequest,
    root: Option<R>,
    root_extension: Option<ExtensionId>,
    _adapter: std::marker::PhantomData<fn() -> A>,
}

#[derive(Clone, Copy)]
enum LifecycleInitialWindowRootDomainError {
    MissingExtension,
    InvalidExtensionSession,
}

impl<R, A> LifecycleInitialWindowRequest<R, A> {
    pub fn new(request: LifecycleWindowRequest, root: R) -> Self {
        Self {
            request,
            root: Some(root),
            root_extension: None,
            _adapter: std::marker::PhantomData,
        }
    }

    pub fn new_for_extension(
        request: LifecycleWindowRequest,
        root: R,
        owner: ExtensionStartupWindowOwner,
    ) -> Self {
        Self {
            request,
            root: Some(root),
            root_extension: Some(owner.extension_id()),
            _adapter: std::marker::PhantomData,
        }
    }

    pub fn request(&self) -> &LifecycleWindowRequest {
        &self.request
    }
}

trait LifecycleInitialWindowResourceEntry {
    fn resource_id(&self) -> ResourceId;

    fn preflight(&self, app: &Application, scope: ScopeId) -> Result<(), ResourceError>;

    fn install(&mut self, app: &mut Application, scope: ScopeId) -> Result<(), ResourceError>;

    fn reclaim(
        &mut self,
        app: &mut Application,
    ) -> Result<Option<RuntimeRestartReason>, ResourceError>;

    fn commit(&self, app: &Application) -> Result<(), ResourceError>;
}

struct LifecycleTypedInitialWindowResource<T> {
    resource: Resource<T>,
    value: Option<T>,
    slot: Option<ResourceSlot<T>>,
}

impl<T: 'static> LifecycleInitialWindowResourceEntry for LifecycleTypedInitialWindowResource<T> {
    fn resource_id(&self) -> ResourceId {
        self.resource.id()
    }

    fn preflight(&self, app: &Application, scope: ScopeId) -> Result<(), ResourceError> {
        app.preflight_initial_window_resource(scope, self.resource)
    }

    fn install(&mut self, app: &mut Application, scope: ScopeId) -> Result<(), ResourceError> {
        let value = self
            .value
            .take()
            .expect("an uninstalled initial Window Resource retains its value");
        match app.install_prevalidated_initial_window_resource(scope, self.resource, value) {
            Ok(slot) => {
                self.slot = Some(slot);
                Ok(())
            }
            Err((error, value)) => {
                self.value = Some(value);
                Err(error)
            }
        }
    }

    fn reclaim(
        &mut self,
        app: &mut Application,
    ) -> Result<Option<RuntimeRestartReason>, ResourceError> {
        let slot = self
            .slot
            .take()
            .expect("an installed initial Window Resource retains its exact slot");
        let (value, recovery) = app.reclaim_initial_window_resource(&slot, self.resource)?;
        self.value = Some(value);
        Ok(recovery)
    }

    fn commit(&self, app: &Application) -> Result<(), ResourceError> {
        let slot = self
            .slot
            .as_ref()
            .expect("an installed initial Window Resource retains its exact slot");
        app.commit_initial_window_resource(slot, self.resource)
    }
}

/// Startup-only, move-only Runtime Resource values attached to one initial Window specification.
///
/// The set remains on the synchronous lifecycle intake stack. It never enters a Window record,
/// publication product, host token, or Extension graph.
#[doc(hidden)]
#[derive(Default)]
pub struct LifecycleInitialWindowResources {
    entries: Vec<Box<dyn LifecycleInitialWindowResourceEntry>>,
    scope: Option<ScopeId>,
}

impl LifecycleInitialWindowResources {
    pub fn push<T: 'static>(&mut self, resource: Resource<T>, value: T) {
        self.entries
            .push(Box::new(LifecycleTypedInitialWindowResource {
                resource,
                value: Some(value),
                slot: None,
            }));
    }

    fn preflight(&self, app: &Application, scope: ScopeId) -> Result<(), ResourceError> {
        let mut resources = HashSet::with_capacity(self.entries.len());
        for entry in &self.entries {
            if !resources.insert(entry.resource_id()) {
                return Err(ResourceError::DuplicateProvider {
                    resource: entry.resource_id(),
                    scope,
                });
            }
            entry.preflight(app, scope)?;
        }
        Ok(())
    }

    fn install_prevalidated(
        &mut self,
        app: &mut Application,
        scope: ScopeId,
    ) -> Result<(), ResourceError> {
        debug_assert!(self.scope.is_none());
        self.scope = Some(scope);
        for index in 0..self.entries.len() {
            if let Err(error) = self.entries[index].install(app, scope) {
                let mut recovery = None;
                for installed in (0..index).rev() {
                    match self.entries[installed].reclaim(app) {
                        Ok(reason) => recovery = recovery.or(reason),
                        Err(cleanup_error) => {
                            app.request_ui_placement_work_restart_no_unwind();
                            panic!(
                                "initial Window Resource admission cleanup failed: {cleanup_error}"
                            )
                        }
                    }
                }
                self.scope = None;
                return match recovery {
                    Some(reason) => {
                        Err(ResourceError::Runtime(RuntimeEntryError::RestartPending {
                            reason,
                        }))
                    }
                    None => Err(error),
                };
            }
        }
        Ok(())
    }

    fn reclaim(
        &mut self,
        app: &mut Application,
    ) -> Result<Option<RuntimeRestartReason>, ResourceError> {
        let scope = self
            .scope
            .expect("installed initial Window Resources retain their exact scope");
        let mut recovery = None;
        for index in (0..self.entries.len()).rev() {
            match self.entries[index].reclaim(app) {
                Ok(reason) => {
                    recovery = recovery.or(reason);
                }
                Err(error) => {
                    for restored in index + 1..self.entries.len() {
                        self.entries[restored].preflight(app, scope)?;
                        self.entries[restored].install(app, scope)?;
                    }
                    return Err(error);
                }
            }
        }
        self.scope = None;
        Ok(recovery)
    }

    fn commit(&self, app: &Application) -> Result<(), ResourceError> {
        for entry in &self.entries {
            entry.commit(app)?;
        }
        Ok(())
    }
}

/// Startup-only, move-only Runtime Resource values attached to the Application scope.
///
/// This wrapper intentionally shares the exact slot/carrier custody protocol with initial Window
/// Resources while keeping the author-facing target explicit. It never enters an Extension graph or
/// a pending lifecycle operation.
#[doc(hidden)]
#[derive(Default)]
pub struct LifecycleInitialApplicationResources {
    inner: LifecycleInitialWindowResources,
}

impl LifecycleInitialApplicationResources {
    pub fn push<T: 'static>(&mut self, resource: Resource<T>, value: T) {
        self.inner.push(resource, value);
    }

    fn preflight(&self, app: &Application) -> Result<(), ResourceError> {
        self.inner.preflight(app, app.app_scope())
    }

    fn install_prevalidated(&mut self, app: &mut Application) -> Result<(), ResourceError> {
        self.inner.install_prevalidated(app, app.app_scope())
    }

    fn reclaim(
        &mut self,
        app: &mut Application,
    ) -> Result<Option<RuntimeRestartReason>, ResourceError> {
        self.inner.reclaim(app)
    }

    fn commit(&self, app: &Application) -> Result<(), ResourceError> {
        self.inner.commit(app)
    }
}

fn initial_window_resource_open_error(
    error: ResourceError,
) -> LifecycleWindowOpenError<LifecyclePortError> {
    match error {
        ResourceError::Runtime(RuntimeEntryError::RestartPending { reason }) => {
            LifecycleWindowOpenError::RuntimeRecovery(reason)
        }
        error => LifecycleWindowOpenError::Resource(error),
    }
}

/// One typed initial root paired with its startup-only Runtime Resource intake.
#[doc(hidden)]
pub struct LifecycleInitialWindowValue<R> {
    root: R,
    resources: LifecycleInitialWindowResources,
}

impl<R> LifecycleInitialWindowValue<R> {
    pub fn new(root: R, resources: LifecycleInitialWindowResources) -> Self {
        Self { root, resources }
    }

    pub fn into_parts(self) -> (R, LifecycleInitialWindowResources) {
        (self.root, self.resources)
    }
}

mod initial_window_root_adapter_sealed {
    pub trait Sealed {}
}

/// Startup-only result for allocating one typed initial root and its adapter state.
#[doc(hidden)]
pub type LifecycleInitialWindowRootAllocation<R, H, S> =
    Result<(H, OwnerId, S), (LifecycleWindowOpenError<LifecyclePortError>, R)>;

/// Runtime-owned adapter for staging one family of typed initial root handles.
///
/// The adapter exists only on the synchronous startup stack. Implementations must allocate each
/// concrete value as its real `Entity<V>` and may erase only the handle family used by the atomic
/// publication kernel; no adapter value may enter a lifecycle Window or pending operation.
#[doc(hidden)]
pub trait LifecycleInitialWindowRootAdapter<R>: initial_window_root_adapter_sealed::Sealed {
    type Root;
    type State;

    fn allocate(
        app: &mut Application,
        scope: ScopeId,
        lifetime_domain: OwnerId,
        value: R,
    ) -> LifecycleInitialWindowRootAllocation<R, Self::Root, Self::State>;

    fn id(root: &Self::Root) -> EntityId;

    fn erase(root: Self::Root) -> Entity<()>;

    fn commit(app: &Application, state: Self::State) -> Result<(), ResourceError>;

    fn reclaim(
        app: &mut Application,
        root: Self::Root,
        state: Self::State,
    ) -> LifecycleInitialWindowRootReclaim<R, Self::Root>;
}

/// Root reclaim result used by the startup-only handle-family adapter.
#[doc(hidden)]
pub enum LifecycleInitialWindowRootReclaim<R, H> {
    Returned(R),
    RecoveryRequired {
        value: R,
        owner: OwnerId,
        reason: RuntimeRestartReason,
    },
    StillOwned {
        root: H,
        error: LifecycleRootReclaimError,
    },
}

/// Default adapter for one homogeneous initial-root type.
#[doc(hidden)]
pub struct LifecycleTypedInitialWindowRoot<R>(std::marker::PhantomData<fn() -> R>);

impl<R> initial_window_root_adapter_sealed::Sealed for LifecycleTypedInitialWindowRoot<R> {}

impl<R: 'static> LifecycleInitialWindowRootAdapter<R> for LifecycleTypedInitialWindowRoot<R> {
    type Root = Entity<R>;
    type State = ();

    fn allocate(
        app: &mut Application,
        _scope: ScopeId,
        lifetime_domain: OwnerId,
        value: R,
    ) -> LifecycleInitialWindowRootAllocation<R, Self::Root, Self::State> {
        app.new_lifecycle_root_entity_in_lifetime_domain(lifetime_domain, value)
            .map(|(root, owner)| (root, owner, ()))
            .map_err(|rejected| {
                let (error, value) = rejected.into_parts();
                (LifecycleWindowOpenError::RootAllocation(error), value)
            })
    }

    fn id(root: &Self::Root) -> EntityId {
        root.id()
    }

    fn erase(root: Self::Root) -> Entity<()> {
        root.erase()
    }

    fn commit(_app: &Application, _state: Self::State) -> Result<(), ResourceError> {
        Ok(())
    }

    fn reclaim(
        app: &mut Application,
        root: Self::Root,
        _state: Self::State,
    ) -> LifecycleInitialWindowRootReclaim<R, Self::Root> {
        match app.reclaim_initial_entity(root) {
            EntityReclaim::Returned(value) => LifecycleInitialWindowRootReclaim::Returned(value),
            EntityReclaim::RecoveryRequired {
                value,
                owner,
                reason,
            } => LifecycleInitialWindowRootReclaim::RecoveryRequired {
                value,
                owner,
                reason,
            },
            EntityReclaim::StillOwned { entity, error } => {
                LifecycleInitialWindowRootReclaim::StillOwned {
                    root: entity,
                    error: error.into(),
                }
            }
        }
    }
}

/// Initial-root adapter that provisions Runtime-owned Resource values at the exact Window scope.
#[doc(hidden)]
pub struct LifecycleInitialWindowResourceRootAdapter<R>(std::marker::PhantomData<fn() -> R>);

impl<R> initial_window_root_adapter_sealed::Sealed
    for LifecycleInitialWindowResourceRootAdapter<R>
{
}

impl<R: 'static> LifecycleInitialWindowRootAdapter<LifecycleInitialWindowValue<R>>
    for LifecycleInitialWindowResourceRootAdapter<R>
{
    type Root = Entity<R>;
    type State = LifecycleInitialWindowResources;

    fn allocate(
        app: &mut Application,
        scope: ScopeId,
        lifetime_domain: OwnerId,
        value: LifecycleInitialWindowValue<R>,
    ) -> LifecycleInitialWindowRootAllocation<LifecycleInitialWindowValue<R>, Self::Root, Self::State>
    {
        let (root_value, resources) = value.into_parts();
        let mut root_value = FailClosedTransfer::new(root_value);
        let mut resources = FailClosedTransfer::new(resources);
        if let Err(error) = resources.preflight(app, scope) {
            return Err((
                initial_window_resource_open_error(error),
                LifecycleInitialWindowValue::new(root_value.take(), resources.take()),
            ));
        }
        if let Err(error) = resources.install_prevalidated(app, scope) {
            return Err((
                initial_window_resource_open_error(error),
                LifecycleInitialWindowValue::new(root_value.take(), resources.take()),
            ));
        }
        match app.new_lifecycle_root_entity_in_lifetime_domain(lifetime_domain, root_value.take()) {
            Ok((root, owner)) => Ok((root, owner, resources.take())),
            Err(rejected) => {
                let (error, root_value) = rejected.into_parts();
                let mut root_value = FailClosedTransfer::new(root_value);
                match resources.reclaim(app) {
                    Ok(None) => Err((
                        LifecycleWindowOpenError::RootAllocation(error),
                        LifecycleInitialWindowValue::new(root_value.take(), resources.take()),
                    )),
                    Ok(Some(reason)) => Err((
                        LifecycleWindowOpenError::RuntimeRecovery(reason),
                        LifecycleInitialWindowValue::new(root_value.take(), resources.take()),
                    )),
                    Err(_) => {
                        app.request_ui_placement_work_restart_no_unwind();
                        panic!("initial Window Resource rollback failed after root rejection")
                    }
                }
            }
        }
    }

    fn id(root: &Self::Root) -> EntityId {
        root.id()
    }

    fn erase(root: Self::Root) -> Entity<()> {
        root.erase()
    }

    fn commit(app: &Application, state: Self::State) -> Result<(), ResourceError> {
        state.commit(app)
    }

    fn reclaim(
        app: &mut Application,
        root: Self::Root,
        resources: Self::State,
    ) -> LifecycleInitialWindowRootReclaim<LifecycleInitialWindowValue<R>, Self::Root> {
        let mut root = FailClosedTransfer::new(root);
        let mut resources = FailClosedTransfer::new(resources);
        let scope = resources
            .scope
            .expect("installed initial Window Resources retain their exact scope");
        let resource_recovery = match resources.reclaim(app) {
            Ok(recovery) => recovery,
            Err(error) => {
                return LifecycleInitialWindowRootReclaim::StillOwned {
                    root: root.take(),
                    error: LifecycleRootReclaimError::Resource(error),
                };
            }
        };
        match app.reclaim_initial_entity(root.take()) {
            EntityReclaim::Returned(root_value) => {
                let value = LifecycleInitialWindowValue::new(root_value, resources.take());
                match resource_recovery {
                    Some(reason) => LifecycleInitialWindowRootReclaim::RecoveryRequired {
                        value,
                        owner: app.owner(),
                        reason,
                    },
                    None => LifecycleInitialWindowRootReclaim::Returned(value),
                }
            }
            EntityReclaim::RecoveryRequired {
                value,
                owner,
                reason,
            } => LifecycleInitialWindowRootReclaim::RecoveryRequired {
                value: LifecycleInitialWindowValue::new(value, resources.take()),
                owner,
                reason,
            },
            EntityReclaim::StillOwned { entity, error } => {
                let mut entity = FailClosedTransfer::new(entity);
                if let Err(resource_error) = resources.preflight(app, scope) {
                    return LifecycleInitialWindowRootReclaim::StillOwned {
                        root: entity.take(),
                        error: LifecycleRootReclaimError::Resource(resource_error),
                    };
                }
                if let Err(resource_error) = resources.install_prevalidated(app, scope) {
                    return LifecycleInitialWindowRootReclaim::StillOwned {
                        root: entity.take(),
                        error: LifecycleRootReclaimError::Resource(resource_error),
                    };
                }
                std::mem::forget(resources.take());
                LifecycleInitialWindowRootReclaim::StillOwned {
                    root: entity.take(),
                    error: error.into(),
                }
            }
        }
    }
}

/// Startup-only sum used by the sealed heterogeneous initial-Window family.
///
/// The value exists only on the synchronous lifecycle intake stack. Each branch is still
/// allocated as its real typed Entity by [`LifecycleInitialWindowChoiceRootAdapter`].
#[doc(hidden)]
pub enum LifecycleInitialWindowChoiceValue<H, T> {
    Head(H),
    Tail(T),
}

/// Startup-only typed handle sum paired with [`LifecycleInitialWindowChoiceValue`].
#[doc(hidden)]
pub enum LifecycleInitialWindowChoiceRoot<H, T> {
    Head(H),
    Tail(T),
}

#[doc(hidden)]
pub enum LifecycleInitialWindowChoiceState<H, T> {
    Head(H),
    Tail(T),
}

/// Recursive root adapter for one heterogeneous head followed by another sealed root family.
type LifecycleInitialWindowChoiceAdapterMarker<H, HA, T, TA> = fn() -> (H, HA, T, TA);

#[doc(hidden)]
pub struct LifecycleInitialWindowChoiceRootAdapter<H, HA, T, TA>(
    std::marker::PhantomData<LifecycleInitialWindowChoiceAdapterMarker<H, HA, T, TA>>,
);

impl<H, HA, T, TA> initial_window_root_adapter_sealed::Sealed
    for LifecycleInitialWindowChoiceRootAdapter<H, HA, T, TA>
{
}

impl<H, HA, T, TA> LifecycleInitialWindowRootAdapter<LifecycleInitialWindowChoiceValue<H, T>>
    for LifecycleInitialWindowChoiceRootAdapter<H, HA, T, TA>
where
    H: 'static,
    T: 'static,
    HA: LifecycleInitialWindowRootAdapter<H>,
    TA: LifecycleInitialWindowRootAdapter<T>,
{
    type Root = LifecycleInitialWindowChoiceRoot<HA::Root, TA::Root>;
    type State = LifecycleInitialWindowChoiceState<HA::State, TA::State>;

    fn allocate(
        app: &mut Application,
        scope: ScopeId,
        lifetime_domain: OwnerId,
        value: LifecycleInitialWindowChoiceValue<H, T>,
    ) -> LifecycleInitialWindowRootAllocation<
        LifecycleInitialWindowChoiceValue<H, T>,
        Self::Root,
        Self::State,
    > {
        match value {
            LifecycleInitialWindowChoiceValue::Head(value) => {
                { HA::allocate(app, scope, lifetime_domain, value) }
                    .map(|(root, owner, state)| {
                        (
                            LifecycleInitialWindowChoiceRoot::Head(root),
                            owner,
                            LifecycleInitialWindowChoiceState::Head(state),
                        )
                    })
                    .map_err(|(error, value)| {
                        (error, LifecycleInitialWindowChoiceValue::Head(value))
                    })
            }
            LifecycleInitialWindowChoiceValue::Tail(value) => {
                { TA::allocate(app, scope, lifetime_domain, value) }
                    .map(|(root, owner, state)| {
                        (
                            LifecycleInitialWindowChoiceRoot::Tail(root),
                            owner,
                            LifecycleInitialWindowChoiceState::Tail(state),
                        )
                    })
                    .map_err(|(error, value)| {
                        (error, LifecycleInitialWindowChoiceValue::Tail(value))
                    })
            }
        }
    }

    fn id(root: &Self::Root) -> EntityId {
        match root {
            LifecycleInitialWindowChoiceRoot::Head(root) => HA::id(root),
            LifecycleInitialWindowChoiceRoot::Tail(root) => TA::id(root),
        }
    }

    fn erase(root: Self::Root) -> Entity<()> {
        match root {
            LifecycleInitialWindowChoiceRoot::Head(root) => HA::erase(root),
            LifecycleInitialWindowChoiceRoot::Tail(root) => TA::erase(root),
        }
    }

    fn commit(app: &Application, state: Self::State) -> Result<(), ResourceError> {
        match state {
            LifecycleInitialWindowChoiceState::Head(state) => HA::commit(app, state),
            LifecycleInitialWindowChoiceState::Tail(state) => TA::commit(app, state),
        }
    }

    fn reclaim(
        app: &mut Application,
        root: Self::Root,
        state: Self::State,
    ) -> LifecycleInitialWindowRootReclaim<LifecycleInitialWindowChoiceValue<H, T>, Self::Root>
    {
        match (root, state) {
            (
                LifecycleInitialWindowChoiceRoot::Head(root),
                LifecycleInitialWindowChoiceState::Head(state),
            ) => match HA::reclaim(app, root, state) {
                LifecycleInitialWindowRootReclaim::Returned(value) => {
                    LifecycleInitialWindowRootReclaim::Returned(
                        LifecycleInitialWindowChoiceValue::Head(value),
                    )
                }
                LifecycleInitialWindowRootReclaim::RecoveryRequired {
                    value,
                    owner,
                    reason,
                } => LifecycleInitialWindowRootReclaim::RecoveryRequired {
                    value: LifecycleInitialWindowChoiceValue::Head(value),
                    owner,
                    reason,
                },
                LifecycleInitialWindowRootReclaim::StillOwned { root, error } => {
                    LifecycleInitialWindowRootReclaim::StillOwned {
                        root: LifecycleInitialWindowChoiceRoot::Head(root),
                        error,
                    }
                }
            },
            (
                LifecycleInitialWindowChoiceRoot::Tail(root),
                LifecycleInitialWindowChoiceState::Tail(state),
            ) => match TA::reclaim(app, root, state) {
                LifecycleInitialWindowRootReclaim::Returned(value) => {
                    LifecycleInitialWindowRootReclaim::Returned(
                        LifecycleInitialWindowChoiceValue::Tail(value),
                    )
                }
                LifecycleInitialWindowRootReclaim::RecoveryRequired {
                    value,
                    owner,
                    reason,
                } => LifecycleInitialWindowRootReclaim::RecoveryRequired {
                    value: LifecycleInitialWindowChoiceValue::Tail(value),
                    owner,
                    reason,
                },
                LifecycleInitialWindowRootReclaim::StillOwned { root, error } => {
                    LifecycleInitialWindowRootReclaim::StillOwned {
                        root: LifecycleInitialWindowChoiceRoot::Tail(root),
                        error,
                    }
                }
            },
            (root, state) => {
                std::mem::forget(root);
                std::mem::forget(state);
                let reason = app.request_ui_placement_work_restart_no_unwind();
                panic!("initial Window root and adapter state families diverged: {reason:?}")
            }
        }
    }
}

mod initial_window_static_batch_sealed {
    pub trait Sealed {}
}

/// Sealed recursive family for a non-empty heterogeneous initial-Window batch.
///
/// A single [`LifecycleInitialWindowRequest`] is the terminal member. A heterogeneous prefix is
/// represented as `(head, tail)`, where `tail` is another sealed family. This is owner-crate
/// startup machinery, not the final ordinary facade spelling.
#[doc(hidden)]
pub trait LifecycleInitialWindowStaticBatch: initial_window_static_batch_sealed::Sealed {
    type Value: 'static;
    type Adapter: LifecycleInitialWindowRootAdapter<Self::Value>;
    type Values;
    type RecoveryValues;
    type Roots;

    const LEN: usize;

    fn into_requests(self) -> Vec<LifecycleInitialWindowRequest<Self::Value, Self::Adapter>>;

    fn decode_values(values: Vec<Self::Value>) -> Option<Self::Values>;

    fn decode_recovery_values(values: Vec<Option<Self::Value>>) -> Option<Self::RecoveryValues>;

    fn empty_recovery_values() -> Self::RecoveryValues;

    fn encode_roots(
        roots: Self::Roots,
    ) -> Vec<<Self::Adapter as LifecycleInitialWindowRootAdapter<Self::Value>>::Root>;

    fn decode_roots(
        roots: Vec<<Self::Adapter as LifecycleInitialWindowRootAdapter<Self::Value>>::Root>,
    ) -> Option<Self::Roots>;
}

fn take_single_fail_closed<T>(values: Vec<T>) -> Option<T> {
    match <Vec<T> as TryInto<[T; 1]>>::try_into(values) {
        Ok([value]) => Some(value),
        Err(values) => {
            for value in values {
                std::mem::forget(value);
            }
            None
        }
    }
}

impl<R, A> initial_window_static_batch_sealed::Sealed for LifecycleInitialWindowRequest<R, A> where
    A: LifecycleInitialWindowRootAdapter<R>
{
}

impl<R, A> LifecycleInitialWindowStaticBatch for LifecycleInitialWindowRequest<R, A>
where
    R: 'static,
    A: LifecycleInitialWindowRootAdapter<R>,
{
    type Value = R;
    type Adapter = A;
    type Values = R;
    type RecoveryValues = Option<R>;
    type Roots = A::Root;

    const LEN: usize = 1;

    fn into_requests(self) -> Vec<LifecycleInitialWindowRequest<Self::Value, Self::Adapter>> {
        vec![self]
    }

    fn decode_values(values: Vec<Self::Value>) -> Option<Self::Values> {
        take_single_fail_closed(values)
    }

    fn decode_recovery_values(values: Vec<Option<Self::Value>>) -> Option<Self::RecoveryValues> {
        take_single_fail_closed(values)
    }

    fn empty_recovery_values() -> Self::RecoveryValues {
        None
    }

    fn encode_roots(
        roots: Self::Roots,
    ) -> Vec<<Self::Adapter as LifecycleInitialWindowRootAdapter<Self::Value>>::Root> {
        vec![roots]
    }

    fn decode_roots(
        roots: Vec<<Self::Adapter as LifecycleInitialWindowRootAdapter<Self::Value>>::Root>,
    ) -> Option<Self::Roots> {
        take_single_fail_closed(roots)
    }
}

impl<H, HA, T> initial_window_static_batch_sealed::Sealed
    for (LifecycleInitialWindowRequest<H, HA>, T)
where
    HA: LifecycleInitialWindowRootAdapter<H>,
    T: LifecycleInitialWindowStaticBatch,
{
}

impl<H, HA, T> LifecycleInitialWindowStaticBatch for (LifecycleInitialWindowRequest<H, HA>, T)
where
    H: 'static,
    HA: LifecycleInitialWindowRootAdapter<H>,
    T: LifecycleInitialWindowStaticBatch,
{
    type Value = LifecycleInitialWindowChoiceValue<H, T::Value>;
    type Adapter = LifecycleInitialWindowChoiceRootAdapter<H, HA, T::Value, T::Adapter>;
    type Values = (H, T::Values);
    type RecoveryValues = (Option<H>, T::RecoveryValues);
    type Roots = (HA::Root, T::Roots);

    const LEN: usize = 1 + T::LEN;

    fn into_requests(self) -> Vec<LifecycleInitialWindowRequest<Self::Value, Self::Adapter>> {
        let (head, tail) = self;
        let LifecycleInitialWindowRequest {
            request,
            root,
            root_extension,
            ..
        } = head;
        let mut requests = Vec::with_capacity(Self::LEN);
        requests.push(LifecycleInitialWindowRequest {
            request,
            root: Some(LifecycleInitialWindowChoiceValue::Head(
                root.expect("an unstaged initial Window head retains its root"),
            )),
            root_extension,
            _adapter: std::marker::PhantomData,
        });
        requests.extend(T::into_requests(tail).into_iter().map(|request| {
            let LifecycleInitialWindowRequest {
                request,
                root,
                root_extension,
                ..
            } = request;
            LifecycleInitialWindowRequest {
                request,
                root: Some(LifecycleInitialWindowChoiceValue::Tail(
                    root.expect("an unstaged initial Window tail retains its root"),
                )),
                root_extension,
                _adapter: std::marker::PhantomData,
            }
        }));
        requests
    }

    fn decode_values(values: Vec<Self::Value>) -> Option<Self::Values> {
        let mut values = values.into_iter();
        let head = match values.next() {
            Some(LifecycleInitialWindowChoiceValue::Head(value)) => value,
            Some(value) => {
                std::mem::forget(value);
                for value in values {
                    std::mem::forget(value);
                }
                return None;
            }
            None => return None,
        };
        let mut tail = Vec::with_capacity(T::LEN);
        while let Some(value) = values.next() {
            match value {
                LifecycleInitialWindowChoiceValue::Tail(value) => tail.push(value),
                value => {
                    std::mem::forget(head);
                    std::mem::forget(value);
                    for value in tail {
                        std::mem::forget(value);
                    }
                    for value in values {
                        std::mem::forget(value);
                    }
                    return None;
                }
            }
        }
        match T::decode_values(tail) {
            Some(tail) => Some((head, tail)),
            None => {
                std::mem::forget(head);
                None
            }
        }
    }

    fn decode_recovery_values(values: Vec<Option<Self::Value>>) -> Option<Self::RecoveryValues> {
        let mut values = values.into_iter();
        let head = match values.next() {
            Some(Some(LifecycleInitialWindowChoiceValue::Head(value))) => Some(value),
            Some(None) => None,
            Some(Some(value)) => {
                std::mem::forget(value);
                for value in values.flatten() {
                    std::mem::forget(value);
                }
                return None;
            }
            None => return None,
        };
        let mut tail = Vec::with_capacity(T::LEN);
        while let Some(value) = values.next() {
            match value {
                Some(LifecycleInitialWindowChoiceValue::Tail(value)) => tail.push(Some(value)),
                None => tail.push(None),
                Some(value) => {
                    if let Some(head) = head {
                        std::mem::forget(head);
                    }
                    std::mem::forget(value);
                    for value in tail.into_iter().flatten() {
                        std::mem::forget(value);
                    }
                    for value in values.flatten() {
                        std::mem::forget(value);
                    }
                    return None;
                }
            }
        }
        match T::decode_recovery_values(tail) {
            Some(tail) => Some((head, tail)),
            None => {
                if let Some(head) = head {
                    std::mem::forget(head);
                }
                None
            }
        }
    }

    fn empty_recovery_values() -> Self::RecoveryValues {
        (None, T::empty_recovery_values())
    }

    fn encode_roots(
        roots: Self::Roots,
    ) -> Vec<<Self::Adapter as LifecycleInitialWindowRootAdapter<Self::Value>>::Root> {
        let (head, tail) = roots;
        let mut roots = Vec::with_capacity(Self::LEN);
        roots.push(LifecycleInitialWindowChoiceRoot::Head(head));
        roots.extend(
            T::encode_roots(tail)
                .into_iter()
                .map(LifecycleInitialWindowChoiceRoot::Tail),
        );
        roots
    }

    fn decode_roots(
        roots: Vec<<Self::Adapter as LifecycleInitialWindowRootAdapter<Self::Value>>::Root>,
    ) -> Option<Self::Roots> {
        let mut roots = roots.into_iter();
        let head = match roots.next() {
            Some(LifecycleInitialWindowChoiceRoot::Head(root)) => root,
            Some(root) => {
                std::mem::forget(root);
                for root in roots {
                    std::mem::forget(root);
                }
                return None;
            }
            None => return None,
        };
        let mut tail = Vec::with_capacity(T::LEN);
        while let Some(root) = roots.next() {
            match root {
                LifecycleInitialWindowChoiceRoot::Tail(root) => tail.push(root),
                root => {
                    std::mem::forget(head);
                    std::mem::forget(root);
                    for root in tail {
                        std::mem::forget(root);
                    }
                    for root in roots {
                        std::mem::forget(root);
                    }
                    return None;
                }
            }
        }
        match T::decode_roots(tail) {
            Some(tail) => Some((head, tail)),
            None => {
                std::mem::forget(head);
                None
            }
        }
    }
}

impl LifecycleWindowRequest {
    pub fn new(
        platform_window: AppWindowId,
        scope_key: ScopeKey,
        name: impl Into<String>,
        workspace: Option<ScopeId>,
    ) -> Self {
        Self {
            platform_window,
            scope_key,
            name: name.into(),
            workspace,
        }
    }

    pub const fn platform_window(&self) -> AppWindowId {
        self.platform_window
    }

    pub const fn scope_key(&self) -> ScopeKey {
        self.scope_key
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub const fn workspace(&self) -> Option<ScopeId> {
        self.workspace
    }
}

/// Opaque runtime identity for one lifecycle-owned Window.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LifecycleWindowId {
    platform_window: AppWindowId,
    scope: ScopeId,
}

/// Exact publication coordinate carried by a lifecycle Window.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LifecycleWindowPublication {
    Known(WindowPublicationId),
    None,
    Unknown,
}

impl LifecycleWindowId {
    pub const fn platform_window(self) -> AppWindowId {
        self.platform_window
    }

    pub const fn scope(self) -> ScopeId {
        self.scope
    }

    /// Stable process-local ordering key for deterministic host scheduling.
    #[doc(hidden)]
    pub fn stable_order_key(self) -> u64 {
        self.platform_window.data().as_ffi()
    }
}

/// Publication-side disposition returned to the lifecycle after detached preparation.
#[doc(hidden)]
#[must_use = "initial Window publication must be committed, rejected, or handed to recovery"]
#[cfg(test)]
pub enum InitialWindowPublication<E> {
    PrecommitRejected(E),
    Committed {
        receipt: InitialWindowPublicationCommitReceipt,
    },
    RecoveryRequired {
        receipt: Option<InitialWindowPublicationCommitReceipt>,
        error: E,
    },
}

/// Publication/renderer-side disposition for one lifecycle-owned Window retirement attempt.
#[doc(hidden)]
#[must_use = "Window retirement must remain pending, finish, or enter recovery"]
pub enum LifecycleWindowRetirement<E> {
    /// Exact retirement remains in progress and must be resumed for the same Window.
    Pending,
    /// UI products and runtime Window state are gone; lifecycle-owned root and target release may
    /// continue.
    Retired { recovery_required: bool },
    /// Retirement crossed an irreversible failure before the port could acknowledge completion.
    RecoveryRequired(E),
}

/// Internal failure category for one initial Window transaction.
#[doc(hidden)]
#[derive(Debug)]
pub enum LifecycleWindowOpenError<E> {
    Runtime(RuntimeEntryError),
    TargetPreparation(E),
    TargetPreparationPanicked {
        platform_window: AppWindowId,
    },
    TargetRelease(E),
    TargetReleasePanicked {
        platform_window: AppWindowId,
    },
    Scope(ScopeError),
    ScopeCreationPanicked {
        platform_window: AppWindowId,
    },
    Window(WindowPublicationError),
    WindowBindingPanicked {
        window: ScopeId,
    },
    Resource(ResourceError),
    RootAllocation(EntityError),
    RootReclaim {
        error: LifecycleRootReclaimError,
        publication: E,
    },
    PublicationPanicked {
        window: ScopeId,
    },
    Publication(E),
    Protocol(LifecycleProtocolError),
    RuntimeRecovery(RuntimeRestartReason),
}

/// Lifecycle-private reason that an initial root could not be returned as an unowned value.
#[doc(hidden)]
#[derive(Debug)]
pub enum LifecycleRootReclaimError {
    Entity(EntityError),
    Resource(ResourceError),
    WindowPlacementLive,
    LeaseNotUnique,
}

impl From<EntityReclaimError> for LifecycleRootReclaimError {
    fn from(error: EntityReclaimError) -> Self {
        match error {
            EntityReclaimError::Entity(error) => Self::Entity(error),
            EntityReclaimError::WindowPlacementLive => Self::WindowPlacementLive,
            EntityReclaimError::LeaseNotUnique => Self::LeaseNotUnique,
        }
    }
}

/// Failure while retrying one quarantined host target.
#[doc(hidden)]
#[derive(Debug)]
pub enum LifecycleTargetReleaseError<E> {
    Admission(E),
    PreparationPanicked { platform_window: AppWindowId },
    OpeningPanicked { platform_window: AppWindowId },
    Release(E),
    ReleasePanicked { platform_window: AppWindowId },
}

/// Internal failure category for one lifecycle-owned Window close.
#[doc(hidden)]
#[derive(Debug)]
pub enum LifecycleWindowCloseError<E> {
    Window(WindowPublicationError),
    Retirement(E),
    RetirementPanicked { window: ScopeId },
    RootRetirement(OwnerError),
    RootReleasePanicked { window: ScopeId },
    TargetRelease(E),
    TargetReleasePanicked { window: ScopeId },
    Protocol(LifecycleProtocolError),
    RuntimeRecovery(RuntimeRestartReason),
}

/// Runtime-owned protocol invariant violated by a host/UI adapter.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LifecycleProtocolError {
    InitialWindowBatchEmpty,
    InitialWindowBatchCapacity,
    InitialWindowBatchMemberMismatch,
    InitialWindowBatchAuthorizationAlreadyIssued,
    InitialWindowBatchAuthorizationMismatch,
    PlatformWindowAlreadyOpen {
        platform_window: AppWindowId,
    },
    MissingCommittedHead {
        window: ScopeId,
        publication: WindowPublicationId,
    },
    UnexpectedCommittedHead {
        window: ScopeId,
        publication: WindowPublicationId,
    },
    WindowNotOpen {
        platform_window: AppWindowId,
    },
    WindowIdentityMismatch {
        platform_window: AppWindowId,
        expected: ScopeId,
        actual: ScopeId,
    },
    WindowCloseAlreadyStarted {
        window: ScopeId,
    },
    WindowCloseNotStarted {
        window: ScopeId,
    },
    MissingRootOwner {
        window: ScopeId,
    },
    FinalExitTargetNotRetired {
        window: ScopeId,
    },
    FinalExitWindowStateIncomplete {
        window: ScopeId,
    },
    QuarantinedTargetMissing {
        platform_window: AppWindowId,
    },
    ExtensionOperationPending {
        extension: ExtensionId,
    },
    ExtensionRootUnavailable {
        extension: ExtensionId,
    },
    FinalExitStateNotEmpty {
        windows: usize,
        quarantined_targets: usize,
    },
    RetirementTokenOverflow,
}

/// Rejection produced before an owner-crate target-install operation may borrow the lifecycle
/// platform port.
///
/// This is deliberately narrower than exposing the port itself. The borrow is lexical, the
/// operation cannot retain it, and a panic is converted into the lifecycle's sticky recovery
/// state before the host receives the rejection.
#[doc(hidden)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LifecycleWindowTargetInstallError {
    RuntimeRecovery(RuntimeRestartReason),
    Protocol(LifecycleProtocolError),
    OperationPanicked,
}

/// Rejection produced before an owner-crate operation may borrow one live Window target.
///
/// The borrow is lexical and tied to the exact lifecycle generation.  This keeps host-side
/// metrics/rebind work on the lifecycle owner without exposing the runtime, UI authority, or a
/// target handle to ordinary application authors.
#[doc(hidden)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LifecycleWindowTargetAccessError {
    RuntimeRecovery(RuntimeRestartReason),
    Protocol(LifecycleProtocolError),
    OperationPanicked,
}

/// Complete author-value disposition for one initial Window request.
#[doc(hidden)]
#[must_use = "an initial Window request retains either its value or lifecycle ownership"]
#[cfg(test)]
pub enum LifecycleWindowOpenOutcome<R, E> {
    Rejected {
        value: R,
        error: LifecycleWindowOpenError<E>,
    },
    Committed {
        window: LifecycleWindowId,
    },
    RecoveryRequired {
        window: Option<LifecycleWindowId>,
        value: Option<R>,
        error: LifecycleWindowOpenError<E>,
    },
}

/// Complete author-value disposition for one homogeneous initial-Window batch.
#[doc(hidden)]
#[must_use = "an initial Window batch retains every value or lifecycle-owned Window"]
pub enum LifecycleInitialWindowBatchOpenOutcome<R, E> {
    Rejected {
        values: Vec<R>,
        error: LifecycleInitialWindowBatchOpenError<E>,
    },
    Committed {
        windows: Vec<LifecycleWindowId>,
    },
    RecoveryRequired {
        windows: Vec<LifecycleWindowId>,
        values: Vec<Option<R>>,
        error: LifecycleInitialWindowBatchOpenError<E>,
    },
}

/// Complete author-value disposition for one sealed static heterogeneous initial-Window batch.
#[doc(hidden)]
#[must_use = "a static initial Window batch retains every value or lifecycle-owned Window"]
pub enum LifecycleInitialWindowStaticOpenOutcome<V, RV, E> {
    Rejected {
        values: V,
        error: LifecycleInitialWindowBatchOpenError<E>,
    },
    Committed {
        windows: Vec<LifecycleWindowId>,
    },
    RecoveryRequired {
        windows: Vec<LifecycleWindowId>,
        values: RV,
        error: LifecycleInitialWindowBatchOpenError<E>,
    },
}

/// Static heterogeneous startup disposition for one exact sealed batch family.
#[doc(hidden)]
pub type LifecycleInitialWindowStaticBatchOpenOutcome<S, E> =
    LifecycleInitialWindowStaticOpenOutcome<
        <S as LifecycleInitialWindowStaticBatch>::Values,
        <S as LifecycleInitialWindowStaticBatch>::RecoveryValues,
        E,
    >;

/// Failure category and optional input member for one initial-Window batch.
#[doc(hidden)]
#[derive(Debug)]
pub struct LifecycleInitialWindowBatchOpenError<E> {
    member: Option<usize>,
    cause: LifecycleWindowOpenError<E>,
}

/// UI/host-side disposition handed back to the lifecycle at the atomic startup boundary.
///
/// A clean rejection returns the exact runtime Entity handles so the lifecycle can reclaim their
/// author values while rolling back targets, scopes, and bindings. Accepted and recovery batches
/// remain opaque and retain their admitted source handoff until lifecycle records exist.
#[doc(hidden)]
#[must_use = "initial Window publication must return roots or transfer committed custody"]
pub struct LifecycleInitialWindowBatchPublishOutcome<
    R,
    A: LifecycleInitialWindowRootAdapter<R> = LifecycleTypedInitialWindowRoot<R>,
> {
    disposition: Option<LifecycleInitialWindowBatchPublishDisposition<R, A>>,
}

/// Owner-crate context for one sealed static heterogeneous initial Window batch.
#[doc(hidden)]
pub type LifecycleInitialWindowStaticPublishCx<'a, P, S> = LifecycleInitialWindowBatchPublishCx<
    'a,
    P,
    <S as LifecycleInitialWindowStaticBatch>::Value,
    <S as LifecycleInitialWindowStaticBatch>::Adapter,
>;

/// UI/host disposition for one sealed static heterogeneous initial Window batch.
#[doc(hidden)]
pub type LifecycleInitialWindowStaticPublishOutcome<S> = LifecycleInitialWindowBatchPublishOutcome<
    <S as LifecycleInitialWindowStaticBatch>::Value,
    <S as LifecycleInitialWindowStaticBatch>::Adapter,
>;

enum LifecycleInitialWindowBatchPublishDisposition<R, A: LifecycleInitialWindowRootAdapter<R>> {
    PrecommitRejected {
        receipt: LifecycleInitialWindowBatchPublishReceipt,
        roots: Vec<A::Root>,
        error: LifecyclePortError,
    },
    PrecommitRecoveryRequired {
        receipt: LifecycleInitialWindowBatchPublishReceipt,
        member: Option<usize>,
        error: LifecyclePortError,
    },
    Accepted {
        receipt: LifecycleInitialWindowBatchPublishReceipt,
        batch: AcceptedInitialWindowPublicationBatch,
    },
    RecoveryRequired {
        receipt: LifecycleInitialWindowBatchPublishReceipt,
        batch: CommittedInitialWindowPublicationBatch,
    },
}

impl<R, A: LifecycleInitialWindowRootAdapter<R>> LifecycleInitialWindowBatchPublishOutcome<R, A> {
    fn precommit_rejected(
        receipt: LifecycleInitialWindowBatchPublishReceipt,
        roots: Vec<A::Root>,
        error: LifecyclePortError,
    ) -> Self {
        Self {
            disposition: Some(
                LifecycleInitialWindowBatchPublishDisposition::PrecommitRejected {
                    receipt,
                    roots,
                    error,
                },
            ),
        }
    }

    fn precommit_recovery_required(
        receipt: LifecycleInitialWindowBatchPublishReceipt,
        member: Option<usize>,
        error: LifecyclePortError,
    ) -> Self {
        Self {
            disposition: Some(
                LifecycleInitialWindowBatchPublishDisposition::PrecommitRecoveryRequired {
                    receipt,
                    member,
                    error,
                },
            ),
        }
    }

    fn accepted(
        receipt: LifecycleInitialWindowBatchPublishReceipt,
        batch: AcceptedInitialWindowPublicationBatch,
    ) -> Self {
        Self {
            disposition: Some(LifecycleInitialWindowBatchPublishDisposition::Accepted {
                receipt,
                batch,
            }),
        }
    }

    fn recovery_required(
        receipt: LifecycleInitialWindowBatchPublishReceipt,
        batch: CommittedInitialWindowPublicationBatch,
    ) -> Self {
        Self {
            disposition: Some(
                LifecycleInitialWindowBatchPublishDisposition::RecoveryRequired { receipt, batch },
            ),
        }
    }

    /// Wraps one exact clean UI rejection for direct lifecycle return.
    ///
    /// # Safety
    ///
    /// The receipt and roots must come from the same lifecycle authorization and ordered UI batch.
    #[doc(hidden)]
    pub unsafe fn precommit_rejected_unchecked(
        receipt: LifecycleInitialWindowBatchPublishReceipt,
        roots: Vec<A::Root>,
        error: LifecyclePortError,
    ) -> Self {
        Self::precommit_rejected(receipt, roots, error)
    }

    /// Wraps one exact precommit recovery disposition for direct lifecycle return.
    ///
    /// # Safety
    ///
    /// The receipt and recovery coordinates must come from the same lifecycle authorization and UI
    /// batch.
    #[doc(hidden)]
    pub unsafe fn precommit_recovery_required_unchecked(
        receipt: LifecycleInitialWindowBatchPublishReceipt,
        member: Option<usize>,
        error: LifecyclePortError,
    ) -> Self {
        Self::precommit_recovery_required(receipt, member, error)
    }

    /// Wraps one exact accepted UI batch for direct lifecycle return.
    ///
    /// # Safety
    ///
    /// The receipt and accepted batch must originate from the same lifecycle authorization.
    #[doc(hidden)]
    pub unsafe fn accepted_unchecked(
        receipt: LifecycleInitialWindowBatchPublishReceipt,
        batch: AcceptedInitialWindowPublicationBatch,
    ) -> Self {
        Self::accepted(receipt, batch)
    }

    /// Wraps one exact committed recovery batch for direct lifecycle return.
    ///
    /// # Safety
    ///
    /// The receipt and committed batch must originate from the same lifecycle authorization.
    #[doc(hidden)]
    pub unsafe fn recovery_required_unchecked(
        receipt: LifecycleInitialWindowBatchPublishReceipt,
        batch: CommittedInitialWindowPublicationBatch,
    ) -> Self {
        Self::recovery_required(receipt, batch)
    }

    #[cfg(test)]
    fn disposition(&self) -> &LifecycleInitialWindowBatchPublishDisposition<R, A> {
        self.disposition
            .as_ref()
            .expect("an active initial Window publication outcome retains its disposition")
    }

    fn into_disposition(mut self) -> LifecycleInitialWindowBatchPublishDisposition<R, A> {
        self.disposition
            .take()
            .expect("an active initial Window publication outcome retains its disposition")
    }
}

impl<R, A: LifecycleInitialWindowRootAdapter<R>> Drop
    for LifecycleInitialWindowBatchPublishOutcome<R, A>
{
    fn drop(&mut self) {
        let Some(disposition) = self.disposition.take() else {
            return;
        };
        match disposition {
            LifecycleInitialWindowBatchPublishDisposition::PrecommitRejected {
                receipt,
                roots,
                error: _,
            } => {
                drop(receipt);
                for root in roots {
                    std::mem::forget(root);
                }
            }
            LifecycleInitialWindowBatchPublishDisposition::PrecommitRecoveryRequired {
                receipt,
                member: _,
                error: _,
            } => drop(receipt),
            LifecycleInitialWindowBatchPublishDisposition::Accepted { receipt, batch } => {
                drop(receipt);
                drop(batch);
            }
            LifecycleInitialWindowBatchPublishDisposition::RecoveryRequired { receipt, batch } => {
                drop(receipt);
                drop(batch);
            }
        }
    }
}

impl<E> LifecycleInitialWindowBatchOpenError<E> {
    const fn new(member: Option<usize>, cause: LifecycleWindowOpenError<E>) -> Self {
        Self { member, cause }
    }

    pub const fn member(&self) -> Option<usize> {
        self.member
    }

    pub const fn cause(&self) -> &LifecycleWindowOpenError<E> {
        &self.cause
    }
}

struct StagedInitialWindow<P: ApplicationLifecyclePort, H, S> {
    index: usize,
    id: LifecycleWindowId,
    target: Option<P::WindowTarget>,
    root: Option<H>,
    adapter_state: Option<S>,
    root_owner: OwnerId,
    publication: Option<WindowPublicationId>,
    expected_root: Option<EntityId>,
    bound: bool,
}

/// Stack-borrowed owner-crate port used to prepare and commit one initial-Window batch.
///
/// This context is never retained. Ordinary facade authors must not receive or name it.
#[doc(hidden)]
pub struct LifecycleInitialWindowBatchPublishCx<
    'a,
    P: ApplicationLifecyclePort,
    R,
    A: LifecycleInitialWindowRootAdapter<R> = LifecycleTypedInitialWindowRoot<R>,
> {
    port: &'a mut P,
    app: &'a mut Application,
    authority: &'a WindowUiAuthority,
    members: &'a mut [StagedInitialWindow<P, A::Root, A::State>],
    authorized_members: &'a [LifecycleInitialWindowBatchAuthorizedMember],
    identity: Rc<LifecycleInitialWindowBatchIdentity>,
    authorization_issued: bool,
    _adapter: std::marker::PhantomData<fn() -> (R, A)>,
}

struct LifecycleInitialWindowBatchAuthorizedMember {
    window: LifecycleWindowId,
    root: EntityId,
}

struct LifecycleInitialWindowBatchIdentity {
    runtime: Weak<RuntimeInner>,
}

/// Linear proof that one exact lifecycle-issued startup capability reached the UI publisher.
///
/// The receipt is created only by consuming [`LifecycleInitialWindowBatchPublishAuthorization`]
/// and is checked by pointer identity before the lifecycle accepts any publication outcome.
#[doc(hidden)]
#[must_use = "the lifecycle must authenticate this initial Window publication receipt"]
pub struct LifecycleInitialWindowBatchPublishReceipt {
    identity: Rc<LifecycleInitialWindowBatchIdentity>,
    armed: bool,
}

impl LifecycleInitialWindowBatchPublishReceipt {
    fn matches(&self, expected: &Rc<LifecycleInitialWindowBatchIdentity>) -> bool {
        self.armed && Rc::ptr_eq(&self.identity, expected)
    }

    fn disarm(mut self) {
        self.armed = false;
    }
}

impl Drop for LifecycleInitialWindowBatchPublishReceipt {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        if let Some(runtime) = self.identity.runtime.upgrade() {
            runtime.request_restart_no_unwind(RuntimeRestartReason::UiPlacementWorkFailed);
        }
    }
}

/// Move-only authorization for one lifecycle-owned initial Window UI batch.
///
/// Only [`LifecycleInitialWindowBatchPublishCx`] can issue this value. UI owner crates must consume
/// it while publishing the exact staged platform Windows and root Entities; a raw `Application`
/// and UI authority are not sufficient.
#[doc(hidden)]
#[must_use = "initial Window UI authorization must be consumed by the lifecycle-owned publisher"]
pub struct LifecycleInitialWindowBatchPublishAuthorization<'a> {
    app: Option<&'a mut Application>,
    authority: &'a WindowUiAuthority,
    members: &'a [LifecycleInitialWindowBatchAuthorizedMember],
    identity: Rc<LifecycleInitialWindowBatchIdentity>,
    armed: bool,
}

impl<'a> LifecycleInitialWindowBatchPublishAuthorization<'a> {
    pub fn len(&self) -> usize {
        self.members.len()
    }

    pub fn is_empty(&self) -> bool {
        self.members.is_empty()
    }

    pub fn matches_member(
        &self,
        index: usize,
        platform_window: AppWindowId,
        root: EntityId,
    ) -> bool {
        let Some(expected) = self.members.get(index) else {
            return false;
        };
        expected.window.platform_window == platform_window
            && expected.root == root
            && self
                .app
                .as_deref()
                .expect("an armed initial Window authorization retains its Application")
                .window_scope_for_platform_window(platform_window)
                .is_ok_and(|scope| scope == expected.window.scope)
    }

    /// Rejects the batch without exposing the lifecycle-owned runtime parts.
    pub fn into_receipt(mut self) -> LifecycleInitialWindowBatchPublishReceipt {
        self.armed = false;
        LifecycleInitialWindowBatchPublishReceipt {
            identity: Rc::clone(&self.identity),
            armed: true,
        }
    }

    /// Returns the owner-crate runtime parts behind this exact authorization.
    ///
    /// # Safety
    ///
    /// The caller must use the returned references only to publish the exact ordered members
    /// validated by this authorization. It must not publish another Window, retain either
    /// reference beyond the publication call, or expose them through a safe downstream API.
    pub unsafe fn into_application_authority_and_receipt(
        mut self,
    ) -> (
        &'a mut Application,
        &'a WindowUiAuthority,
        LifecycleInitialWindowBatchPublishReceipt,
    ) {
        self.armed = false;
        let receipt = LifecycleInitialWindowBatchPublishReceipt {
            identity: Rc::clone(&self.identity),
            armed: true,
        };
        (
            self.app
                .take()
                .expect("an armed initial Window authorization retains its Application"),
            self.authority,
            receipt,
        )
    }
}

impl Drop for LifecycleInitialWindowBatchPublishAuthorization<'_> {
    fn drop(&mut self) {
        if self.armed {
            self.app
                .as_deref()
                .expect("an armed initial Window authorization retains its Application")
                .request_ui_placement_work_restart_no_unwind();
        }
    }
}

impl<P, R, A> LifecycleInitialWindowBatchPublishCx<'_, P, R, A>
where
    P: ApplicationLifecyclePort,
    A: LifecycleInitialWindowRootAdapter<R>,
{
    pub fn len(&self) -> usize {
        self.members.len()
    }

    pub fn is_empty(&self) -> bool {
        self.members.is_empty()
    }

    pub fn port(&mut self) -> &mut P {
        &mut *self.port
    }

    #[cfg(test)]
    fn application(&mut self) -> &mut Application {
        &mut *self.app
    }

    #[cfg(test)]
    fn application_and_authority(&mut self) -> (&mut Application, &WindowUiAuthority) {
        (&mut *self.app, self.authority)
    }

    pub fn take_port_and_ui_authorization(
        &mut self,
    ) -> Result<(&mut P, LifecycleInitialWindowBatchPublishAuthorization<'_>), LifecycleProtocolError>
    {
        if self.authorization_issued {
            return Err(LifecycleProtocolError::InitialWindowBatchAuthorizationAlreadyIssued);
        }
        self.authorization_issued = true;
        Ok((
            &mut *self.port,
            LifecycleInitialWindowBatchPublishAuthorization {
                app: Some(&mut *self.app),
                authority: self.authority,
                members: self.authorized_members,
                identity: Rc::clone(&self.identity),
                armed: true,
            },
        ))
    }

    pub fn window(&self, index: usize) -> Option<LifecycleWindowId> {
        self.members.get(index).map(|member| member.id)
    }

    pub fn target_mut(&mut self, index: usize) -> Option<&mut P::WindowTarget> {
        self.members.get_mut(index)?.target.as_mut()
    }

    pub fn take_root(&mut self, index: usize) -> Option<A::Root> {
        self.members.get_mut(index)?.root.take()
    }

    /// Takes every root in one sealed static heterogeneous batch and restores its typed family.
    ///
    /// A missing or mismatched member is forgotten fail closed; the armed authorization records
    /// recovery when the owner-crate publisher cannot return a matching disposition.
    #[doc(hidden)]
    pub fn take_static_roots<S>(&mut self) -> Option<S::Roots>
    where
        S: LifecycleInitialWindowStaticBatch<Value = R, Adapter = A>,
    {
        let mut roots = Vec::with_capacity(S::LEN);
        for index in 0..S::LEN {
            let Some(root) = self.take_root(index) else {
                for root in roots {
                    std::mem::forget(root);
                }
                return None;
            };
            roots.push(root);
        }
        S::decode_roots(roots)
    }
}

struct InitialWindowLifecycleMembership {
    members: Vec<InitialWindowLifecycleMembershipMember>,
    exact: Vec<(WindowPublicationId, ScopeId, AppWindowId)>,
}

struct InitialWindowLifecycleMembershipMember {
    window: LifecycleWindowId,
    publication: WindowPublicationId,
    root: EntityId,
}

struct InitialWindowBatchInstallation<R> {
    values: Vec<Option<R>>,
    accepted: Vec<AcceptedInitialWindowPublication>,
    source_activation: InitialWindowSourceActivationHandoff,
    committed_recovery: bool,
    committed_windows: Vec<LifecycleWindowId>,
    membership: InitialWindowLifecycleMembership,
}

fn take_complete_initial_window_values<R>(values: Vec<Option<R>>) -> Vec<R> {
    values
        .into_iter()
        .map(|value| value.expect("a clean initial Window batch rejection returns every value"))
        .collect()
}

/// Code-free graph change produced by one lifecycle-owned Extension installation.
#[doc(hidden)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LifecycleExtensionChange {
    revision: u64,
    installed: Vec<ExtensionId>,
    replaced: Vec<ExtensionId>,
    removed: Vec<ExtensionId>,
}

impl LifecycleExtensionChange {
    fn from_commit(commit: &ExtensionCommit) -> Self {
        Self {
            revision: commit.revision(),
            installed: commit.installed().to_vec(),
            replaced: commit.replaced().to_vec(),
            removed: commit.removed().to_vec(),
        }
    }

    pub const fn revision(&self) -> u64 {
        self.revision
    }

    pub fn installed(&self) -> &[ExtensionId] {
        &self.installed
    }

    pub fn replaced(&self) -> &[ExtensionId] {
        &self.replaced
    }

    pub fn removed(&self) -> &[ExtensionId] {
        &self.removed
    }
}

/// Failure to install one builder-complete Extension through the lifecycle bootstrap.
#[doc(hidden)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LifecycleExtensionInstallError {
    UnmanagedAuthoring {
        extension: ExtensionId,
    },
    Extension(ExtensionError),
    PendingActivationEscaped {
        extension: ExtensionId,
        pending: usize,
    },
    RejectedBatchMismatch {
        extension: ExtensionId,
        returned: usize,
    },
}

/// Complete value and recovery disposition for one lifecycle-owned fresh Extension install.
#[doc(hidden)]
#[must_use = "an Extension install retains either the original Extension or lifecycle ownership"]
pub enum LifecycleExtensionInstallOutcome {
    Rejected {
        extension: Extension,
        error: LifecycleExtensionInstallError,
    },
    Installed {
        change: LifecycleExtensionChange,
    },
    RecoveryRequired {
        extension: ExtensionId,
        value: Option<Extension>,
        error: LifecycleExtensionInstallError,
    },
}

/// Failure to install one complete startup Extension batch through the lifecycle bootstrap.
#[doc(hidden)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LifecycleExtensionBatchInstallError {
    UnmanagedAuthoring {
        member: usize,
        extension: ExtensionId,
    },
    Extension(ExtensionError),
    PendingActivationEscaped {
        extension: ExtensionId,
        pending: usize,
    },
    RejectedBatchMismatch {
        member: usize,
        expected: Option<ExtensionId>,
        returned: Option<ExtensionId>,
        expected_count: usize,
        returned_count: usize,
    },
}

/// Complete value and recovery disposition for one lifecycle-owned startup Extension batch.
///
/// A reversible rejection returns the complete ordered batch. Recovery returns the complete batch
/// only when the runtime authenticated that none of its members crossed the commit boundary;
/// otherwise `extensions` is empty and the lifecycle retains the committed graph.
#[doc(hidden)]
#[must_use = "an Extension batch retains either every original Extension or lifecycle ownership"]
pub enum LifecycleExtensionBatchInstallOutcome {
    Rejected {
        extensions: Vec<Extension>,
        error: LifecycleExtensionBatchInstallError,
    },
    Installed {
        change: LifecycleExtensionChange,
    },
    RecoveryRequired {
        extensions: Vec<Extension>,
        error: LifecycleExtensionBatchInstallError,
    },
}

/// Failure while combining startup Runtime App Resource custody with the Extension batch.
#[doc(hidden)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LifecycleApplicationStartupError {
    Resource(ResourceError),
    ResourcePanic,
    Extension(LifecycleExtensionBatchInstallError),
    ExtensionPanic,
}

/// Atomic pre-UI outcome for Runtime App Resources plus the ordered startup Extension batch.
#[doc(hidden)]
#[must_use = "startup custody must be accepted, retried, or handed to final-exit recovery"]
pub enum LifecycleApplicationStartupOutcome {
    Rejected {
        resources: LifecycleInitialApplicationResources,
        extensions: Vec<Extension>,
        error: LifecycleApplicationStartupError,
    },
    Installed {
        change: Option<LifecycleExtensionChange>,
    },
    RecoveryRequired {
        resources: Option<LifecycleInitialApplicationResources>,
        extensions: Vec<Extension>,
        error: LifecycleApplicationStartupError,
    },
}

fn extension_batch_identity_mismatch(
    expected: &[ExtensionId],
    returned: &[Extension],
) -> Option<LifecycleExtensionBatchInstallError> {
    let member = expected
        .iter()
        .copied()
        .zip(returned.iter().map(Extension::id))
        .position(|(expected, returned)| expected != returned)
        .or_else(|| {
            (expected.len() != returned.len()).then(|| expected.len().min(returned.len()))
        })?;
    Some(LifecycleExtensionBatchInstallError::RejectedBatchMismatch {
        member,
        expected: expected.get(member).copied(),
        returned: returned.get(member).map(Extension::id),
        expected_count: expected.len(),
        returned_count: returned.len(),
    })
}

fn single_extension_install_error(
    extension: ExtensionId,
    error: LifecycleExtensionBatchInstallError,
) -> LifecycleExtensionInstallError {
    match error {
        LifecycleExtensionBatchInstallError::UnmanagedAuthoring { extension, .. } => {
            LifecycleExtensionInstallError::UnmanagedAuthoring { extension }
        }
        LifecycleExtensionBatchInstallError::Extension(error) => {
            LifecycleExtensionInstallError::Extension(error)
        }
        LifecycleExtensionBatchInstallError::PendingActivationEscaped { extension, pending } => {
            LifecycleExtensionInstallError::PendingActivationEscaped { extension, pending }
        }
        LifecycleExtensionBatchInstallError::RejectedBatchMismatch { returned_count, .. } => {
            LifecycleExtensionInstallError::RejectedBatchMismatch {
                extension,
                returned: returned_count,
            }
        }
    }
}

/// Kind of one lifecycle-owned Extension graph operation.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LifecycleExtensionOperationKind {
    Install,
    Replace,
    Uninstall,
}

/// Code-free error surfaced by the lifecycle-owned Extension operation seam.
#[doc(hidden)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LifecycleExtensionOperationError {
    UnmanagedAuthoring {
        extension: ExtensionId,
    },
    Extension(ExtensionError),
    RuntimeRecovery(RuntimeRestartReason),
    OperationAlreadyPending {
        extension: ExtensionId,
    },
    WindowOperationPending {
        window: LifecycleWindowId,
    },
    PendingActivationEscaped {
        extension: ExtensionId,
        pending: usize,
    },
    RejectedBatchMismatch {
        extension: ExtensionId,
        returned: usize,
    },
}

/// Complete disposition for one lifecycle-owned Extension operation.
///
/// The lifecycle retains the opaque transaction while `Pending`; no caller-owned callback,
/// runtime handle, ticket, or executable value crosses the pending boundary.
#[doc(hidden)]
#[must_use = "an Extension operation must be completed, polled, or handed to recovery"]
pub enum LifecycleExtensionOperationOutcome {
    Rejected {
        kind: LifecycleExtensionOperationKind,
        extension: ExtensionId,
        value: Option<Extension>,
        error: LifecycleExtensionOperationError,
    },
    Pending {
        kind: LifecycleExtensionOperationKind,
        extension: ExtensionId,
        next_deadline: Option<Instant>,
        needs_repoll: bool,
    },
    Committed {
        kind: LifecycleExtensionOperationKind,
        change: LifecycleExtensionChange,
    },
    RecoveryRequired {
        kind: LifecycleExtensionOperationKind,
        extension: ExtensionId,
        value: Option<Extension>,
        error: LifecycleExtensionOperationError,
    },
}

enum LifecycleExtensionOperation {
    Replace {
        identity: Rc<()>,
        extension: ExtensionId,
        transaction: ExtensionTransaction,
    },
    Uninstall {
        identity: Rc<()>,
        extension: ExtensionId,
        transaction: ExtensionTransaction,
    },
}

enum LifecycleExtensionOperationStartFailure {
    Rejected(LifecycleExtensionOperationError),
    RecoveryRequired(LifecycleExtensionOperationError),
}

enum ControllerOperationDisposition {
    Rejected(RejectedChange),
    Pending(ExtensionControllerOperation),
    Committed(ExtensionControllerChange),
    RecoveryRequired(ExtensionControllerRecoveryRequired),
}

impl LifecycleExtensionOperation {
    const fn kind(&self) -> LifecycleExtensionOperationKind {
        match self {
            Self::Replace { .. } => LifecycleExtensionOperationKind::Replace,
            Self::Uninstall { .. } => LifecycleExtensionOperationKind::Uninstall,
        }
    }

    const fn extension(&self) -> ExtensionId {
        match self {
            Self::Replace { extension, .. } | Self::Uninstall { extension, .. } => *extension,
        }
    }

    fn identity(&self) -> &Rc<()> {
        match self {
            Self::Replace { identity, .. } | Self::Uninstall { identity, .. } => identity,
        }
    }

    fn transaction_mut(&mut self) -> &mut ExtensionTransaction {
        match self {
            Self::Replace { transaction, .. } | Self::Uninstall { transaction, .. } => transaction,
        }
    }
}

/// A healthy bootstrap cannot bypass lifecycle-owned Extension shutdown through the pre-UI
/// recovery exit.
#[doc(hidden)]
#[must_use = "a healthy bootstrap must attach UI or remain owned by its caller"]
pub struct LifecycleBootstrapFinalExitRejected<P: ApplicationLifecyclePort> {
    bootstrap: Box<ApplicationLifecycleBootstrap<P>>,
}

impl<P: ApplicationLifecyclePort> LifecycleBootstrapFinalExitRejected<P> {
    pub fn into_bootstrap(self) -> ApplicationLifecycleBootstrap<P> {
        *self.bootstrap
    }
}

/// Compact disposition for one synchronous event routed through a lifecycle-owned Window.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[must_use = "a dispatched Window event may require recovery"]
pub enum LifecycleWindowEventOutcome {
    Dispatched,
    Rejected,
    RecoveryRequired,
}

/// Bounded disposition for rebuilding every currently invalidated lifecycle Window once.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[must_use = "a lifecycle frame rejection must be retried and recovery must be handled"]
pub enum LifecycleWindowFrameOutcome {
    Idle,
    Published {
        windows: usize,
    },
    Rejected {
        window: LifecycleWindowId,
        published: usize,
    },
    RecoveryRequired {
        window: Option<LifecycleWindowId>,
        published: usize,
    },
}

/// Render disposition for one exact lifecycle-owned Window.
#[doc(hidden)]
#[must_use = "a rendered Window frame must be presented or recovery must be handled"]
pub enum LifecycleWindowRenderOutcome<T> {
    Rendered(T),
    Occluded,
    Rejected,
    RebindRequired,
    RecoveryRequired,
}

/// Lifecycle-issued exact authority for one rendered Window publication.
///
/// The wrapper prevents a host from presenting a backend ticket against a sibling Window or a
/// newer publication. Its payload remains opaque and move-only until the lifecycle consumes it.
#[doc(hidden)]
#[must_use = "a rendered Window presentation must be presented or abandoned through the lifecycle"]
pub struct LifecycleWindowPresentation<T> {
    window: LifecycleWindowId,
    publication: WindowPublicationId,
    value: ManuallyDrop<T>,
    runtime: ApplicationLifetimeAnchor,
    activity: Option<RecoveryActivityGuard>,
    armed: bool,
}

impl<T> LifecycleWindowPresentation<T> {
    fn new(
        window: LifecycleWindowId,
        publication: WindowPublicationId,
        value: T,
        runtime: ApplicationLifetimeAnchor,
        activity: Option<RecoveryActivityGuard>,
    ) -> Self {
        Self {
            window,
            publication,
            value: ManuallyDrop::new(value),
            runtime,
            activity,
            armed: true,
        }
    }

    fn belongs_to(&self, app: &Application) -> bool {
        Rc::ptr_eq(self.runtime.runtime(), app.runtime())
    }

    fn into_parts(
        mut self,
    ) -> (
        LifecycleWindowId,
        WindowPublicationId,
        T,
        ApplicationLifetimeAnchor,
        Option<RecoveryActivityGuard>,
    ) {
        self.armed = false;
        // SAFETY: `armed` prevents the wrapper's Drop fallback from observing or releasing the
        // payload after this single consuming path takes it.
        let value = unsafe { ManuallyDrop::take(&mut self.value) };
        let runtime = self.runtime.clone();
        let activity = self.activity.take();
        (self.window, self.publication, value, runtime, activity)
    }
}

impl<T> Drop for LifecycleWindowPresentation<T> {
    fn drop(&mut self) {
        if self.armed {
            self.runtime.runtime().request_restart_no_unwind(
                RuntimeRestartReason::UiWindowPresentationAbandoned {
                    window: self.window.scope,
                    publication: self.publication,
                },
            );
        }
        // `value` is deliberately ManuallyDrop. An unconsumed backend ticket may still name an
        // opaque prepared frame, so automatic Drop cannot certify discard or target release.
    }
}

/// Presentation disposition for one exact lifecycle-owned Window.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[must_use = "a Window presentation failure may require recovery"]
pub enum LifecycleWindowPresentOutcome {
    Presented,
    Rejected,
    RecoveryRequired,
}

/// Complete lifecycle disposition for one Window close attempt.
#[doc(hidden)]
#[must_use = "a Window close must be resumed while pending and recovery must be handled"]
pub enum LifecycleWindowCloseOutcome<E> {
    Rejected {
        window: LifecycleWindowId,
        error: LifecycleWindowCloseError<E>,
    },
    Pending {
        window: LifecycleWindowId,
    },
    Closed {
        window: LifecycleWindowId,
    },
    RecoveryRequired {
        window: LifecycleWindowId,
        closed: bool,
        error: Rc<LifecycleWindowCloseError<E>>,
    },
}

/// Disposition for an exact quarantined-target release retry.
#[doc(hidden)]
#[must_use = "a quarantined target must remain blocked until release or final exit"]
pub enum LifecycleTargetReleaseOutcome<E> {
    NotQuarantined {
        platform_window: AppWindowId,
    },
    Released {
        platform_window: AppWindowId,
        recovery_required: bool,
    },
    RecoveryRequired {
        platform_window: AppWindowId,
        error: LifecycleTargetReleaseError<E>,
    },
}

/// First failure retained while an explicit final exit continues best-effort teardown.
#[doc(hidden)]
#[derive(Debug)]
pub enum LifecycleFinalExitError {
    RuntimeRecovery(RuntimeRestartReason),
    RuntimeGatePanicked,
    RuntimeDrivePanicked,
    FutureScopeOpenRecovery {
        scope: ScopeId,
    },
    ExtensionScopeCloseRecovery {
        scope: ScopeId,
    },
    ExtensionShutdown(ExtensionError),
    ExtensionShutdownPanicked,
    ExtensionShutdownInvariant,
    ExtensionOperation {
        kind: LifecycleExtensionOperationKind,
        extension: ExtensionId,
        error: LifecycleExtensionOperationError,
    },
    WindowUiShutdownInvariant(LifecycleWindowUiShutdownState),
    WindowDrivePanicked {
        window: LifecycleWindowId,
    },
    Window {
        window: LifecycleWindowId,
        error: Rc<LifecycleWindowCloseError<LifecyclePortError>>,
    },
    QuarantinedTarget {
        platform_window: AppWindowId,
        error: Rc<LifecycleTargetReleaseError<LifecyclePortError>>,
    },
    QuarantinedTargetReleasedWithRecovery {
        platform_window: AppWindowId,
    },
    PortDropPanicked,
    AuthorityDropPanicked,
    ApplicationDropPanicked,
    Protocol(LifecycleProtocolError),
}

/// Exact runtime-side reason final exit must retain the connected lifecycle at process boundary.
#[doc(hidden)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LifecycleFinalExitRuntimeBlocker {
    WindowUiProductsLive(LifecycleWindowUiShutdownState),
    AuthorityDropPanicked,
    FutureScopeOpenRecovery { scope: ScopeId },
    ExtensionScopeCloseRecovery { scope: ScopeId },
    ExtensionShutdown(ExtensionError),
    ExtensionShutdownPanicked,
    ExtensionShutdownInvariant(LifecycleRuntimeShutdownState),
}

/// Progress and terminal disposition for one explicit, non-relaunching Application exit.
#[doc(hidden)]
#[derive(Clone)]
#[must_use = "final exit must be polled until it exits or retains recovery authority"]
pub enum LifecycleFinalExitOutcome {
    Pending {
        window: Option<LifecycleWindowId>,
        first_failure: Option<Rc<LifecycleFinalExitError>>,
        next_deadline: Option<Instant>,
        needs_repoll: bool,
    },
    Exited,
    ExitedWithFailure {
        first_failure: Rc<LifecycleFinalExitError>,
        leaked_unknown_targets: usize,
    },
    RetainedAtProcessBoundary {
        first_failure: Rc<LifecycleFinalExitError>,
        blocked_windows: usize,
        runtime_blocker: Option<Rc<LifecycleFinalExitRuntimeBlocker>>,
        leaked_unknown_targets: usize,
    },
}

enum QuarantinedWindowTarget<T> {
    AdmissionFailed {
        target: T,
        error: LifecyclePortError,
    },
    PreparationOutcomeUnknown,
    OpeningOutcomeUnknown(T),
    Retryable(T),
    ReleaseOutcomeUnknown(T),
}

/// Lexical ownership transfer that leaks an unresolved value if an unexpected unwind escapes.
///
/// Every expected failure path explicitly takes or durably stores the value. The fallback avoids
/// running target, root, or retirement-token Drop glue outside the lifecycle protocol.
struct FailClosedTransfer<T> {
    value: Option<T>,
}

impl<T> FailClosedTransfer<T> {
    fn new(value: T) -> Self {
        Self { value: Some(value) }
    }

    fn take(&mut self) -> T {
        self.value
            .take()
            .expect("a fail-closed transfer can be consumed only once")
    }
}

impl<T> Deref for FailClosedTransfer<T> {
    type Target = T;

    fn deref(&self) -> &Self::Target {
        self.value
            .as_ref()
            .expect("an active fail-closed transfer retains its value")
    }
}

impl<T> DerefMut for FailClosedTransfer<T> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.value
            .as_mut()
            .expect("an active fail-closed transfer retains its value")
    }
}

impl<T> Drop for FailClosedTransfer<T> {
    fn drop(&mut self) {
        if let Some(value) = self.value.take() {
            std::mem::forget(value);
        }
    }
}

struct LifecycleWindow<P: ApplicationLifecyclePort> {
    id: LifecycleWindowId,
    publication: LifecycleWindowPublication,
    target: P::WindowTarget,
    root: Option<Entity<()>>,
    root_owner: Option<OwnerId>,
    runtime_retired: bool,
    retirement: Option<LifecycleWindowRetirementToken>,
    retirement_recovery: bool,
    close_progress_blocked: bool,
    target_release_unknown: bool,
    presentation_pending: bool,
    first_close_fault: Option<Rc<LifecycleWindowCloseError<LifecyclePortError>>>,
}

/// Pre-UI lifecycle owner that installs validated Extensions before any Window authority exists.
///
/// Only builder-complete Extensions are accepted. Raw registrar artifacts are returned intact
/// before graph mutation so a maintainer activation ticket can never escape through the future
/// ordinary startup path.
#[doc(hidden)]
#[must_use = "attach the bootstrap to the one UI lifecycle or retain it for recovery"]
pub struct ApplicationLifecycleBootstrap<P: ApplicationLifecyclePort> {
    port: Option<P>,
    app: Option<Application>,
    recovery_required: bool,
}

/// Failed one-way transfer from the pre-UI bootstrap into the Window lifecycle.
#[doc(hidden)]
#[must_use = "the bootstrap still owns the Application and platform port"]
pub struct LifecycleBootstrapAttachFailure<P: ApplicationLifecyclePort> {
    bootstrap: Box<ApplicationLifecycleBootstrap<P>>,
    error: WindowPublicationError,
}

impl<P: ApplicationLifecyclePort> LifecycleBootstrapAttachFailure<P> {
    pub fn error(&self) -> &WindowPublicationError {
        &self.error
    }

    pub fn into_parts(self) -> (ApplicationLifecycleBootstrap<P>, WindowPublicationError) {
        (*self.bootstrap, self.error)
    }
}

/// Sole owner of the hidden Application, Window UI authority, and host targets.
#[doc(hidden)]
pub struct ApplicationLifecycle<P: ApplicationLifecyclePort> {
    windows: HashMap<AppWindowId, LifecycleWindow<P>>,
    quarantined_targets: HashMap<AppWindowId, QuarantinedWindowTarget<P::WindowTarget>>,
    extension_operation: Option<LifecycleExtensionOperation>,
    next_retirement_token: u64,
    // Options let Drop leak unresolved roots, targets, and runtime state as one fail-closed unit
    // instead of invoking user or platform destructors outside the release protocol.
    port: Option<P>,
    authority: Option<WindowUiAuthority>,
    app: Option<Application>,
}

/// Consuming final-exit typestate for one lifecycle-owned Application.
///
/// Entering this state permanently removes ordinary open/close access. Polling resumes exact
/// pending retirement tokens, processes every Window in a frozen deterministic order, and tears
/// down the port, UI authority, and Application only after no recoverable target remains.
#[doc(hidden)]
#[must_use = "an explicit final exit must be polled to a terminal disposition"]
pub struct ApplicationLifecycleFinalExit<P: ApplicationLifecyclePort> {
    lifecycle: Option<ApplicationLifecycle<P>>,
    window_order: Vec<LifecycleWindowId>,
    next_window: usize,
    quarantine_order: Vec<AppWindowId>,
    next_quarantine: usize,
    gate_ready: bool,
    first_failure: Option<Rc<LifecycleFinalExitError>>,
    first_teardown_failure: Option<Rc<LifecycleFinalExitError>>,
    blocked_windows: usize,
    extension_shutdown: FinalExitExtensionShutdown,
    runtime_blocker: Option<Rc<LifecycleFinalExitRuntimeBlocker>>,
    leaked_unknown_targets: usize,
    runtime_needs_repoll: bool,
    terminal: Option<LifecycleFinalExitOutcome>,
}

/// Result of asking the lifecycle to consume an already-recorded recovery request.
#[doc(hidden)]
#[must_use = "continue using the lifecycle or poll the recovery coordinator"]
pub enum LifecycleRecoveryBegin<P: ApplicationLifecyclePort> {
    Continue(Box<ApplicationLifecycle<P>>),
    Coordinating(Box<ApplicationRecovery<P>>),
}

/// Runtime-owned request -> safe-point -> checkpoint -> final-exit coordinator.
#[doc(hidden)]
#[must_use = "recovery must be polled to a host handoff or retained boundary"]
pub struct ApplicationRecovery<P: ApplicationLifecyclePort> {
    lifecycle: Option<ApplicationLifecycle<P>>,
    final_exit: Option<ApplicationLifecycleFinalExit<P>>,
    request: RecoveryRequestSnapshot,
    safe_point: Option<LiveCodeSafePoint>,
    checkpoint: Option<RecoveryCheckpoint>,
    terminal: Option<RecoveryOutcome>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FinalExitGateProgress {
    Ready,
    ExtensionClosing,
    Contended,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FinalExitWindowDisposition {
    Retryable,
    ForgetUnknownTarget,
    Blocked,
}

enum FinalExitExtensionShutdown {
    NotStarted,
    Pending(LifecycleExtensionShutdown),
    Complete(LifecycleExtensionShutdownReceipt),
    Blocked,
}

enum FinalExitExtensionShutdownProgress {
    Pending,
    Complete(LifecycleExtensionShutdownReceipt),
    Blocked,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FinalExitRuntimePreparation {
    AuthorityReleased,
    Pending,
    Blocked,
}

impl<P: ApplicationLifecyclePort> ApplicationLifecycleBootstrap<P> {
    /// Create the private pristine Application owned by this lifecycle bootstrap.
    pub fn new(port: P) -> Self {
        Self::from_application(Application::new(), port)
    }

    /// Create the private pristine Application with its process-lifetime execution ports bound.
    pub fn new_with_execution_ports(
        port: P,
        dispatcher: DispatcherHandle,
        spawner: FutureSpawnerHandle,
    ) -> Self {
        Self::from_application(
            Application::new_with_execution_ports(dispatcher, spawner),
            port,
        )
    }

    fn from_application(app: Application, port: P) -> Self {
        Self {
            port: Some(port),
            app: Some(app),
            recovery_required: false,
        }
    }

    fn mark_startup_resource_recovery(&mut self) {
        if let Some(app) = self.app.as_ref() {
            app.runtime()
                .request_restart_no_unwind(RuntimeRestartReason::AsyncWorkAccounting {
                    owner: app.owner(),
                });
        }
        self.recovery_required = true;
    }

    #[cfg(test)]
    fn from_application_for_test(app: Application, port: P) -> Self {
        Self::from_application(app, port)
    }

    /// Install Runtime-owned App Resources and the ordered startup Extension batch atomically.
    ///
    /// App Resource values remain unannounced until the Extension batch has either been accepted or
    /// the runtime has classified the operation as committed recovery. A clean rejection returns
    /// both exact inputs for retry; an uncertain carrier, cleanup, or commit boundary retains the
    /// runtime-owned state and returns `RecoveryRequired`.
    #[doc(hidden)]
    pub fn install_application_resources_and_extensions(
        &mut self,
        mut resources: LifecycleInitialApplicationResources,
        extensions: Vec<Extension>,
    ) -> LifecycleApplicationStartupOutcome {
        let preflight = catch_unwind(AssertUnwindSafe(|| {
            resources.preflight(
                self.app
                    .as_ref()
                    .expect("an active lifecycle bootstrap retains its Application"),
            )
        }));
        match preflight {
            Ok(Ok(())) => {}
            Ok(Err(error)) => {
                return LifecycleApplicationStartupOutcome::Rejected {
                    resources,
                    extensions,
                    error: LifecycleApplicationStartupError::Resource(error),
                };
            }
            Err(panic) => {
                std::mem::forget(resources);
                self.mark_startup_resource_recovery();
                let _ = crate::task::dispose_panic_payload(panic);
                return LifecycleApplicationStartupOutcome::RecoveryRequired {
                    resources: None,
                    extensions,
                    error: LifecycleApplicationStartupError::ResourcePanic,
                };
            }
        }

        let install = catch_unwind(AssertUnwindSafe(|| {
            resources.install_prevalidated(
                self.app
                    .as_mut()
                    .expect("an active lifecycle bootstrap retains its Application"),
            )
        }));
        match install {
            Ok(Ok(())) => {}
            Ok(Err(error)) => {
                let recovery = matches!(
                    error,
                    ResourceError::Runtime(RuntimeEntryError::RestartPending { .. })
                );
                if recovery {
                    self.recovery_required = true;
                    return LifecycleApplicationStartupOutcome::RecoveryRequired {
                        resources: Some(resources),
                        extensions,
                        error: LifecycleApplicationStartupError::Resource(error),
                    };
                }
                return LifecycleApplicationStartupOutcome::Rejected {
                    resources,
                    extensions,
                    error: LifecycleApplicationStartupError::Resource(error),
                };
            }
            Err(panic) => {
                std::mem::forget(resources);
                self.mark_startup_resource_recovery();
                let _ = crate::task::dispose_panic_payload(panic);
                return LifecycleApplicationStartupOutcome::RecoveryRequired {
                    resources: None,
                    extensions,
                    error: LifecycleApplicationStartupError::ResourcePanic,
                };
            }
        }

        if extensions.is_empty() {
            let commit = catch_unwind(AssertUnwindSafe(|| {
                resources.commit(
                    self.app
                        .as_ref()
                        .expect("an active lifecycle bootstrap retains its Application"),
                )
            }));
            return match commit {
                Ok(Ok(())) => LifecycleApplicationStartupOutcome::Installed { change: None },
                Ok(Err(error)) => {
                    std::mem::forget(resources);
                    self.mark_startup_resource_recovery();
                    LifecycleApplicationStartupOutcome::RecoveryRequired {
                        resources: None,
                        extensions: Vec::new(),
                        error: LifecycleApplicationStartupError::Resource(error),
                    }
                }
                Err(panic) => {
                    std::mem::forget(resources);
                    self.mark_startup_resource_recovery();
                    let _ = crate::task::dispose_panic_payload(panic);
                    LifecycleApplicationStartupOutcome::RecoveryRequired {
                        resources: None,
                        extensions: Vec::new(),
                        error: LifecycleApplicationStartupError::ResourcePanic,
                    }
                }
            };
        }

        let installed = catch_unwind(AssertUnwindSafe(|| self.install_extensions(extensions)));
        let installed = match installed {
            Ok(outcome) => outcome,
            Err(panic) => {
                std::mem::forget(resources);
                self.mark_startup_resource_recovery();
                let _ = crate::task::dispose_panic_payload(panic);
                return LifecycleApplicationStartupOutcome::RecoveryRequired {
                    resources: None,
                    extensions: Vec::new(),
                    error: LifecycleApplicationStartupError::ExtensionPanic,
                };
            }
        };

        match installed {
            LifecycleExtensionBatchInstallOutcome::Installed { change } => {
                let commit = catch_unwind(AssertUnwindSafe(|| {
                    resources.commit(
                        self.app
                            .as_ref()
                            .expect("an active lifecycle bootstrap retains its Application"),
                    )
                }));
                match commit {
                    Ok(Ok(())) => LifecycleApplicationStartupOutcome::Installed {
                        change: Some(change),
                    },
                    Ok(Err(error)) => {
                        std::mem::forget(resources);
                        self.mark_startup_resource_recovery();
                        LifecycleApplicationStartupOutcome::RecoveryRequired {
                            resources: None,
                            extensions: Vec::new(),
                            error: LifecycleApplicationStartupError::Resource(error),
                        }
                    }
                    Err(panic) => {
                        std::mem::forget(resources);
                        self.mark_startup_resource_recovery();
                        let _ = crate::task::dispose_panic_payload(panic);
                        LifecycleApplicationStartupOutcome::RecoveryRequired {
                            resources: None,
                            extensions: Vec::new(),
                            error: LifecycleApplicationStartupError::ResourcePanic,
                        }
                    }
                }
            }
            LifecycleExtensionBatchInstallOutcome::Rejected { extensions, error } => self
                .reclaim_startup_resources(
                    resources,
                    extensions,
                    LifecycleApplicationStartupError::Extension(error),
                    false,
                ),
            LifecycleExtensionBatchInstallOutcome::RecoveryRequired { extensions, error } => {
                if extensions.is_empty() {
                    let commit = catch_unwind(AssertUnwindSafe(|| {
                        resources.commit(
                            self.app
                                .as_ref()
                                .expect("an active lifecycle bootstrap retains its Application"),
                        )
                    }));
                    match commit {
                        Ok(Ok(())) => LifecycleApplicationStartupOutcome::RecoveryRequired {
                            resources: None,
                            extensions,
                            error: LifecycleApplicationStartupError::Extension(error),
                        },
                        Ok(Err(_)) => {
                            std::mem::forget(resources);
                            self.mark_startup_resource_recovery();
                            LifecycleApplicationStartupOutcome::RecoveryRequired {
                                resources: None,
                                extensions,
                                error: LifecycleApplicationStartupError::Extension(error),
                            }
                        }
                        Err(panic) => {
                            std::mem::forget(resources);
                            self.mark_startup_resource_recovery();
                            let _ = crate::task::dispose_panic_payload(panic);
                            LifecycleApplicationStartupOutcome::RecoveryRequired {
                                resources: None,
                                extensions,
                                error: LifecycleApplicationStartupError::Extension(error),
                            }
                        }
                    }
                } else {
                    self.reclaim_startup_resources(
                        resources,
                        extensions,
                        LifecycleApplicationStartupError::Extension(error),
                        true,
                    )
                }
            }
        }
    }

    fn reclaim_startup_resources(
        &mut self,
        mut resources: LifecycleInitialApplicationResources,
        extensions: Vec<Extension>,
        error: LifecycleApplicationStartupError,
        recovery: bool,
    ) -> LifecycleApplicationStartupOutcome {
        let reclaimed = catch_unwind(AssertUnwindSafe(|| {
            resources.reclaim(
                self.app
                    .as_mut()
                    .expect("an active lifecycle bootstrap retains its Application"),
            )
        }));
        match reclaimed {
            Ok(Ok(Some(_))) => {
                self.recovery_required = true;
                LifecycleApplicationStartupOutcome::RecoveryRequired {
                    resources: Some(resources),
                    extensions,
                    error,
                }
            }
            Ok(Ok(None)) if !recovery => LifecycleApplicationStartupOutcome::Rejected {
                resources,
                extensions,
                error,
            },
            Ok(Ok(None)) => {
                self.recovery_required = true;
                LifecycleApplicationStartupOutcome::RecoveryRequired {
                    resources: Some(resources),
                    extensions,
                    error,
                }
            }
            Ok(Err(resource_error)) => {
                std::mem::forget(resources);
                self.mark_startup_resource_recovery();
                LifecycleApplicationStartupOutcome::RecoveryRequired {
                    resources: None,
                    extensions,
                    error: LifecycleApplicationStartupError::Resource(resource_error),
                }
            }
            Err(panic) => {
                std::mem::forget(resources);
                self.mark_startup_resource_recovery();
                let _ = crate::task::dispose_panic_payload(panic);
                LifecycleApplicationStartupOutcome::RecoveryRequired {
                    resources: None,
                    extensions,
                    error: LifecycleApplicationStartupError::ResourcePanic,
                }
            }
        }
    }

    /// Install one complete builder-owned Extension set before Window startup consumes the
    /// bootstrap.
    ///
    /// The complete set is validated before graph mutation and enters one runtime transaction.
    /// Reversible rejection returns every Extension in input order; a committed activation failure
    /// retains the graph and returns no false rollback values.
    pub fn install_extensions(
        &mut self,
        extensions: Vec<Extension>,
    ) -> LifecycleExtensionBatchInstallOutcome {
        let expected = extensions.iter().map(Extension::id).collect::<Vec<_>>();
        if let Some((member, extension)) =
            extensions
                .iter()
                .enumerate()
                .find_map(|(member, extension)| {
                    (!extension.is_managed_builder_artifact()).then_some((member, extension.id()))
                })
        {
            return LifecycleExtensionBatchInstallOutcome::Rejected {
                extensions,
                error: LifecycleExtensionBatchInstallError::UnmanagedAuthoring {
                    member,
                    extension,
                },
            };
        }

        let mut extensions = FailClosedTransfer::new(extensions);
        let installed = catch_unwind(AssertUnwindSafe(|| {
            self.app
                .as_mut()
                .expect("an active lifecycle bootstrap retains its Application")
                .install_extensions(extensions.take())
        }));
        let installed = match installed {
            Ok(installed) => installed,
            Err(panic) => {
                self.app
                    .as_ref()
                    .expect("an active lifecycle bootstrap retains its Application")
                    .runtime()
                    .request_restart_no_unwind(ExtensionRestartReason::CommitPanic.into());
                self.recovery_required = true;
                std::panic::resume_unwind(panic);
            }
        };

        match installed {
            Ok(commit) => {
                let pending = commit.pending_activation_count();
                if pending != 0 {
                    let extension = commit.first_pending_activation_extension().expect(
                        "a non-empty pending activation set retains one Extension identity",
                    );
                    self.app
                        .as_ref()
                        .expect("an active lifecycle bootstrap retains its Application")
                        .runtime()
                        .request_restart_no_unwind(
                            ExtensionRestartReason::ActivationFailed { extension }.into(),
                        );
                    self.recovery_required = true;
                    return LifecycleExtensionBatchInstallOutcome::RecoveryRequired {
                        extensions: Vec::new(),
                        error: LifecycleExtensionBatchInstallError::PendingActivationEscaped {
                            extension,
                            pending,
                        },
                    };
                }
                LifecycleExtensionBatchInstallOutcome::Installed {
                    change: LifecycleExtensionChange::from_commit(&commit),
                }
            }
            Err(rejected) => {
                let error = rejected.reason().clone();
                let returned = rejected.into_extensions();
                let mismatch = extension_batch_identity_mismatch(&expected, &returned);
                let recovery = self
                    .app
                    .as_ref()
                    .expect("an active lifecycle bootstrap retains its Application")
                    .runtime()
                    .current_first_restart_reason();

                if mismatch.is_none() && recovery.is_none() {
                    return LifecycleExtensionBatchInstallOutcome::Rejected {
                        extensions: returned,
                        error: LifecycleExtensionBatchInstallError::Extension(error),
                    };
                }
                if mismatch.is_none() {
                    self.recovery_required = true;
                    return LifecycleExtensionBatchInstallOutcome::RecoveryRequired {
                        extensions: returned,
                        error: LifecycleExtensionBatchInstallError::Extension(error),
                    };
                }

                if returned.is_empty() {
                    if recovery.is_none() {
                        self.app
                            .as_ref()
                            .expect("an active lifecycle bootstrap retains its Application")
                            .runtime()
                            .request_restart_no_unwind(ExtensionRestartReason::CommitPanic.into());
                    }
                    self.recovery_required = true;
                    return LifecycleExtensionBatchInstallOutcome::RecoveryRequired {
                        extensions: Vec::new(),
                        error: LifecycleExtensionBatchInstallError::Extension(error),
                    };
                }

                for extension in returned {
                    std::mem::forget(extension);
                }
                if recovery.is_none() {
                    self.app
                        .as_ref()
                        .expect("an active lifecycle bootstrap retains its Application")
                        .runtime()
                        .request_restart_no_unwind(ExtensionRestartReason::CommitPanic.into());
                }
                self.recovery_required = true;
                LifecycleExtensionBatchInstallOutcome::RecoveryRequired {
                    extensions: Vec::new(),
                    error: mismatch.expect("an inexact returned batch retains its mismatch"),
                }
            }
        }
    }

    /// Install one builder-complete Extension before Window startup consumes the bootstrap.
    pub fn install_extension(&mut self, extension: Extension) -> LifecycleExtensionInstallOutcome {
        let extension_id = extension.id();
        match self.install_extensions(vec![extension]) {
            LifecycleExtensionBatchInstallOutcome::Rejected {
                mut extensions,
                error,
            } if extensions.len() == 1 && extensions[0].id() == extension_id => {
                LifecycleExtensionInstallOutcome::Rejected {
                    extension: extensions
                        .pop()
                        .expect("one rejected Extension remains available"),
                    error: single_extension_install_error(extension_id, error),
                }
            }
            LifecycleExtensionBatchInstallOutcome::Rejected {
                extensions,
                error: _,
            } => {
                let returned = extensions.len();
                for extension in extensions {
                    std::mem::forget(extension);
                }
                self.app
                    .as_ref()
                    .expect("an active lifecycle bootstrap retains its Application")
                    .runtime()
                    .request_restart_no_unwind(ExtensionRestartReason::CommitPanic.into());
                self.recovery_required = true;
                LifecycleExtensionInstallOutcome::RecoveryRequired {
                    extension: extension_id,
                    value: None,
                    error: LifecycleExtensionInstallError::RejectedBatchMismatch {
                        extension: extension_id,
                        returned,
                    },
                }
            }
            LifecycleExtensionBatchInstallOutcome::Installed { change } => {
                LifecycleExtensionInstallOutcome::Installed { change }
            }
            LifecycleExtensionBatchInstallOutcome::RecoveryRequired { extensions, error }
                if extensions.is_empty() =>
            {
                LifecycleExtensionInstallOutcome::RecoveryRequired {
                    extension: extension_id,
                    value: None,
                    error: single_extension_install_error(extension_id, error),
                }
            }
            LifecycleExtensionBatchInstallOutcome::RecoveryRequired {
                mut extensions,
                error,
            } if extensions.len() == 1 && extensions[0].id() == extension_id => {
                LifecycleExtensionInstallOutcome::RecoveryRequired {
                    extension: extension_id,
                    value: extensions.pop(),
                    error: single_extension_install_error(extension_id, error),
                }
            }
            LifecycleExtensionBatchInstallOutcome::RecoveryRequired {
                extensions,
                error: _,
            } => {
                let returned = extensions.len();
                for extension in extensions {
                    std::mem::forget(extension);
                }
                self.app
                    .as_ref()
                    .expect("an active lifecycle bootstrap retains its Application")
                    .runtime()
                    .request_restart_no_unwind(ExtensionRestartReason::CommitPanic.into());
                self.recovery_required = true;
                LifecycleExtensionInstallOutcome::RecoveryRequired {
                    extension: extension_id,
                    value: None,
                    error: LifecycleExtensionInstallError::RejectedBatchMismatch {
                        extension: extension_id,
                        returned,
                    },
                }
            }
        }
    }

    /// Acquire the sole UI authority and transfer into the Window-owning lifecycle state.
    pub fn attach_ui(
        mut self,
    ) -> Result<ApplicationLifecycle<P>, LifecycleBootstrapAttachFailure<P>> {
        let authority = match self
            .app
            .as_mut()
            .expect("an active lifecycle bootstrap retains its Application")
            .acquire_window_ui_authority()
        {
            Ok(authority) => authority,
            Err(error) => {
                return Err(LifecycleBootstrapAttachFailure {
                    bootstrap: Box::new(self),
                    error,
                });
            }
        };
        Ok(ApplicationLifecycle {
            windows: HashMap::new(),
            quarantined_targets: HashMap::new(),
            extension_operation: None,
            next_retirement_token: 0,
            port: self.port.take(),
            authority: Some(authority),
            app: self.app.take(),
        })
    }

    /// Permanently enter final exit without acquiring UI authority.
    ///
    /// This is the recovery path for a pre-UI failure such as an Extension activation error,
    /// panic, or deadline. No Window target or UI authority exists at this typestate, so the
    /// lifecycle can still release the host port and Application through the same explicit,
    /// non-relaunching exit protocol used after ordinary startup.
    pub fn begin_final_exit(
        mut self,
    ) -> Result<ApplicationLifecycleFinalExit<P>, LifecycleBootstrapFinalExitRejected<P>> {
        if !self.recovery_required {
            return Err(LifecycleBootstrapFinalExitRejected {
                bootstrap: Box::new(self),
            });
        }
        Ok(ApplicationLifecycle {
            windows: HashMap::new(),
            quarantined_targets: HashMap::new(),
            extension_operation: None,
            next_retirement_token: 0,
            port: self.port.take(),
            authority: None,
            app: self.app.take(),
        }
        .begin_final_exit())
    }

    /// Cancel a healthy pre-UI startup through the ordinary final-exit state machine.
    ///
    /// Owner adapters use this only after they have decided not to continue startup, for example
    /// after a reversible Extension rejection or a failed UI-authority acquisition. Unlike
    /// [`Self::begin_final_exit`], this path does not claim that recovery was already required and
    /// does not acquire UI authority merely to tear the pristine Application back down.
    #[doc(hidden)]
    pub fn begin_cancelled_final_exit(mut self) -> ApplicationLifecycleFinalExit<P> {
        ApplicationLifecycle {
            windows: HashMap::new(),
            quarantined_targets: HashMap::new(),
            extension_operation: None,
            next_retirement_token: 0,
            port: self.port.take(),
            authority: None,
            app: self.app.take(),
        }
        .begin_final_exit()
    }
}

impl<P: ApplicationLifecyclePort> Drop for ApplicationLifecycleBootstrap<P> {
    fn drop(&mut self) {
        if self.port.is_none() && self.app.is_none() {
            return;
        }
        if let Some(app) = self.app.as_ref() {
            app.request_ui_placement_work_restart_no_unwind();
        }
        std::mem::forget(self.port.take());
        std::mem::forget(self.app.take());
    }
}

impl<P: ApplicationLifecyclePort> ApplicationLifecycle<P> {
    #[cfg(test)]
    fn new(app: Application, port: P) -> Result<Self, WindowPublicationError> {
        ApplicationLifecycleBootstrap::from_application_for_test(app, port)
            .attach_ui()
            .map_err(|failure| failure.into_parts().1)
    }

    /// Record one code-free recovery request without transferring Window/UI authority to the
    /// host. Repeated calls return the first session and preserve its reason, target, and mode.
    #[doc(hidden)]
    pub fn request_recovery(
        &mut self,
        mode: RecoveryMode,
        target: RecoveryTarget,
        reason: RuntimeRestartReason,
    ) -> RecoverySessionId {
        self.app
            .as_ref()
            .expect("an active lifecycle retains its Application")
            .request_recovery(mode, target, reason)
    }

    /// Stage one already-encoded, code-free Resource snapshot for the next recovery checkpoint.
    /// Once a recovery request exists, the exact snapshot is returned and the checkpoint is
    /// immutable.
    #[doc(hidden)]
    pub fn stage_recovery_resource_snapshot(
        &mut self,
        snapshot: ResourceSnapshot,
    ) -> Result<(), Box<ResourceSnapshot>> {
        self.app
            .as_ref()
            .expect("an active lifecycle retains its Application")
            .stage_recovery_resource_snapshot(snapshot)
    }

    /// Consume a pending runtime recovery request, or return the still-running lifecycle.
    #[doc(hidden)]
    pub fn begin_recovery(self, mode: RecoveryMode) -> LifecycleRecoveryBegin<P> {
        let request = self
            .app
            .as_ref()
            .expect("an active lifecycle retains its Application")
            .ensure_recovery_request(mode, RecoveryTarget::Runtime);
        match request {
            None => LifecycleRecoveryBegin::Continue(Box::new(self)),
            Some(request) => LifecycleRecoveryBegin::Coordinating(Box::new(ApplicationRecovery {
                lifecycle: Some(self),
                final_exit: None,
                request,
                safe_point: None,
                checkpoint: None,
                terminal: None,
            })),
        }
    }

    /// Permanently enter the explicit, non-relaunching final-exit state.
    pub fn begin_final_exit(self) -> ApplicationLifecycleFinalExit<P> {
        let mut window_order: Vec<_> = self.windows.values().map(|window| window.id).collect();
        window_order.sort_by_key(|id| {
            let window = self
                .windows
                .get(&id.platform_window)
                .expect("a frozen lifecycle Window order references a live Window");
            let phase = if window.runtime_retired {
                0_u8
            } else if window.retirement.is_some() || window.retirement_recovery {
                1
            } else {
                2
            };
            let retirement = window
                .retirement
                .as_ref()
                .map_or(u64::MAX, LifecycleWindowRetirementToken::raw);
            (phase, retirement, id.platform_window.data().as_ffi())
        });
        let mut quarantine_order: Vec<_> = self.quarantined_targets.keys().copied().collect();
        quarantine_order.sort_by_key(|window| window.data().as_ffi());
        ApplicationLifecycleFinalExit {
            lifecycle: Some(self),
            window_order,
            next_window: 0,
            quarantine_order,
            next_quarantine: 0,
            gate_ready: false,
            first_failure: None,
            first_teardown_failure: None,
            blocked_windows: 0,
            extension_shutdown: FinalExitExtensionShutdown::NotStarted,
            runtime_blocker: None,
            leaked_unknown_targets: 0,
            runtime_needs_repoll: false,
            terminal: None,
        }
    }

    /// Borrow the focused Extension graph capability from this sole lifecycle owner.
    #[doc(hidden)]
    pub fn extension_controller(&mut self) -> ExtensionController<'_> {
        ExtensionController::new(self)
    }

    /// Advance the runtime-owned async fixed point for an owner adapter.
    ///
    /// This is deliberately an integration-only method. The public facade maps the compact
    /// result to its own test/native/web scheduler outcome and never exposes the runtime
    /// `Application` or executor handles.
    #[doc(hidden)]
    pub fn poll_async_work(&mut self) -> AsyncWorkPoll {
        self.app
            .as_mut()
            .expect("an active lifecycle retains its Application")
            .poll_async_work()
    }

    /// Earliest runtime-owned cleanup or Extension deadline for the host's wait decision.
    ///
    /// An empty dispatcher queue does not discharge these ledger obligations. The host schedules
    /// a poll at this instant without changing the original operation's deadline.
    #[doc(hidden)]
    pub fn next_quiescence_deadline(&self) -> Option<Instant> {
        self.app
            .as_ref()
            .expect("an active lifecycle retains its Application")
            .next_quiescence_deadline()
    }

    /// Begin one owner-adapter input batch without exposing or assigning the Application clock.
    ///
    /// The adapter calls this exactly once before draining a batch, not once per event or once
    /// per runtime fixed-point iteration. Cross-channel text echoes share that turn; the same
    /// committed bytes in a later turn remain new input. Rejected admission does not advance it.
    #[doc(hidden)]
    pub fn begin_input_turn(&mut self) -> Result<crate::TickId, RuntimeEntryError> {
        let app = self
            .app
            .as_mut()
            .expect("an active lifecycle retains its Application");
        app.require_user_dispatch_open()?;
        let Some(next) = app.tick_id().0.checked_add(1) else {
            let reason = RuntimeRestartReason::UiPlacementWorkFailed;
            app.runtime().request_restart_no_unwind(reason.clone());
            return Err(RuntimeEntryError::RestartPending { reason });
        };
        let tick = crate::TickId(next);
        app.set_tick_id(tick);
        Ok(tick)
    }

    /// Return the current runtime origin used to seal host-produced completions.
    #[doc(hidden)]
    pub fn origin(&self) -> CodeOrigin {
        self.app
            .as_ref()
            .expect("an active lifecycle retains its Application")
            .origin()
    }

    /// Lend the platform port for one owner-crate target-install operation.
    ///
    /// The operation is admitted only for a platform Window that is not already live or
    /// quarantined. It receives no `Application`, UI authority, or lifecycle handle and its return
    /// value must not retain the borrowed port. A panic means that the port may have crossed an
    /// unknown renderer boundary, so the lifecycle records sticky recovery and returns a typed
    /// rejection instead of unwinding through the host event loop.
    #[doc(hidden)]
    pub fn with_window_target_install<T, F>(
        &mut self,
        platform_window: AppWindowId,
        operation: F,
    ) -> Result<T, LifecycleWindowTargetInstallError>
    where
        F: FnOnce(&mut P) -> T,
    {
        if let Some(operation) = self.extension_operation.as_ref() {
            return Err(LifecycleWindowTargetInstallError::Protocol(
                LifecycleProtocolError::ExtensionOperationPending {
                    extension: operation.extension(),
                },
            ));
        }
        if let Some(reason) = self
            .app
            .as_ref()
            .expect("an active lifecycle retains its Application")
            .runtime()
            .current_first_restart_reason()
        {
            return Err(LifecycleWindowTargetInstallError::RuntimeRecovery(reason));
        }
        if self.windows.contains_key(&platform_window)
            || self.quarantined_targets.contains_key(&platform_window)
        {
            return Err(LifecycleWindowTargetInstallError::Protocol(
                LifecycleProtocolError::PlatformWindowAlreadyOpen { platform_window },
            ));
        }

        let result = catch_unwind(AssertUnwindSafe(|| {
            operation(
                self.port
                    .as_mut()
                    .expect("an active lifecycle retains its platform port"),
            )
        }));
        match result {
            Ok(value) => Ok(value),
            Err(panic) => {
                self.app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .request_ui_placement_work_restart_no_unwind();
                let _ = crate::task::dispose_panic_payload(panic);
                Err(LifecycleWindowTargetInstallError::OperationPanicked)
            }
        }
    }

    /// Lend one exact live Window target for an owner-crate operation.
    ///
    /// The caller must present the current [`LifecycleWindowId`], not merely a platform Window
    /// key.  Retirement, presentation, and recovery states are rejected before the callback is
    /// entered.  Both the platform port and target are borrowed only for the callback duration;
    /// the return value cannot retain either borrow.  A panic crosses into sticky lifecycle
    /// recovery and is returned as a typed rejection.
    #[doc(hidden)]
    pub fn with_window_target<T, F>(
        &mut self,
        id: LifecycleWindowId,
        operation: F,
    ) -> Result<T, LifecycleWindowTargetAccessError>
    where
        F: FnOnce(&mut P, &mut P::WindowTarget) -> T,
    {
        if let Some(operation) = self.extension_operation.as_ref() {
            return Err(LifecycleWindowTargetAccessError::Protocol(
                LifecycleProtocolError::ExtensionOperationPending {
                    extension: operation.extension(),
                },
            ));
        }
        if let Some(reason) = self
            .app
            .as_ref()
            .expect("an active lifecycle retains its Application")
            .runtime()
            .current_first_restart_reason()
        {
            return Err(LifecycleWindowTargetAccessError::RuntimeRecovery(reason));
        }

        let Some(window) = self.windows.get(&id.platform_window) else {
            return Err(LifecycleWindowTargetAccessError::Protocol(
                LifecycleProtocolError::WindowNotOpen {
                    platform_window: id.platform_window,
                },
            ));
        };
        if window.id != id {
            return Err(LifecycleWindowTargetAccessError::Protocol(
                LifecycleProtocolError::WindowIdentityMismatch {
                    platform_window: id.platform_window,
                    expected: window.id.scope(),
                    actual: id.scope(),
                },
            ));
        }
        if window.runtime_retired
            || window.retirement.is_some()
            || window.retirement_recovery
            || window.close_progress_blocked
            || window.target_release_unknown
            || window.presentation_pending
        {
            return Err(LifecycleWindowTargetAccessError::Protocol(
                LifecycleProtocolError::WindowNotOpen {
                    platform_window: id.platform_window,
                },
            ));
        }

        let Self {
            windows, port, app, ..
        } = self;
        let window = windows
            .get_mut(&id.platform_window)
            .expect("the validated lifecycle Window remains present");
        let port = port
            .as_mut()
            .expect("an active lifecycle retains its platform port");
        let result = catch_unwind(AssertUnwindSafe(|| operation(port, &mut window.target)));
        match result {
            Ok(value) => Ok(value),
            Err(panic) => {
                app.as_ref()
                    .expect("an active lifecycle retains its Application")
                    .request_ui_placement_work_restart_no_unwind();
                let _ = crate::task::dispose_panic_payload(panic);
                Err(LifecycleWindowTargetAccessError::OperationPanicked)
            }
        }
    }

    /// Install one builder-complete Extension through the running lifecycle owner.
    pub fn install_extension(
        &mut self,
        extension: Extension,
    ) -> LifecycleExtensionOperationOutcome {
        let kind = LifecycleExtensionOperationKind::Install;
        let extension_id = extension.id();
        if let Err(failure) = self.validate_extension_operation_start() {
            return Self::finish_extension_start_failure(
                kind,
                extension_id,
                Some(extension),
                failure,
            );
        }
        if !extension.is_managed_builder_artifact() {
            return LifecycleExtensionOperationOutcome::Rejected {
                kind,
                extension: extension_id,
                value: Some(extension),
                error: LifecycleExtensionOperationError::UnmanagedAuthoring {
                    extension: extension_id,
                },
            };
        }
        let mut extension = FailClosedTransfer::new(extension);
        let installed = catch_unwind(AssertUnwindSafe(|| {
            self.app
                .as_mut()
                .expect("an active lifecycle retains its Application")
                .install_extension(extension.take())
        }));
        match installed {
            Ok(Ok(commit)) => self.finish_extension_commit(kind, extension_id, commit),
            Ok(Err(rejected)) => self.finish_rejected_extension(kind, extension_id, *rejected),
            Err(panic) => {
                self.request_extension_operation_recovery();
                std::panic::resume_unwind(panic)
            }
        }
    }

    /// Begin replacement of one installed Extension generation.
    pub fn replace_extension(
        &mut self,
        extension: Extension,
    ) -> LifecycleExtensionOperationOutcome {
        let kind = LifecycleExtensionOperationKind::Replace;
        let extension_id = extension.id();
        if let Err(failure) = self.validate_extension_operation_start() {
            return Self::finish_extension_start_failure(
                kind,
                extension_id,
                Some(extension),
                failure,
            );
        }
        if !extension.is_managed_builder_artifact() {
            return LifecycleExtensionOperationOutcome::Rejected {
                kind,
                extension: extension_id,
                value: Some(extension),
                error: LifecycleExtensionOperationError::UnmanagedAuthoring {
                    extension: extension_id,
                },
            };
        }
        let mut extension = FailClosedTransfer::new(extension);
        let begun = catch_unwind(AssertUnwindSafe(|| {
            self.app
                .as_mut()
                .expect("an active lifecycle retains its Application")
                .begin_replace_extension(extension.take())
        }));
        match begun {
            Ok(Ok(transaction)) => {
                self.extension_operation = Some(LifecycleExtensionOperation::Replace {
                    identity: Rc::new(()),
                    extension: extension_id,
                    transaction,
                });
                self.poll_extension_operation().expect(
                    "a newly installed lifecycle Extension operation remains available to poll",
                )
            }
            Ok(Err(rejected)) => self.finish_rejected_extension(kind, extension_id, *rejected),
            Err(panic) => {
                self.request_extension_operation_recovery();
                std::panic::resume_unwind(panic)
            }
        }
    }

    /// Begin uninstall of one installed Extension with no dependent cascade.
    pub fn uninstall_extension(
        &mut self,
        extension: ExtensionId,
    ) -> LifecycleExtensionOperationOutcome {
        let kind = LifecycleExtensionOperationKind::Uninstall;
        if let Err(failure) = self.validate_extension_operation_start() {
            return Self::finish_extension_start_failure(kind, extension, None, failure);
        }
        let begun = catch_unwind(AssertUnwindSafe(|| {
            self.app
                .as_mut()
                .expect("an active lifecycle retains its Application")
                .begin_uninstall_extension(extension)
        }));
        match begun {
            Ok(Ok(transaction)) => {
                self.extension_operation = Some(LifecycleExtensionOperation::Uninstall {
                    identity: Rc::new(()),
                    extension,
                    transaction,
                });
                self.poll_extension_operation().expect(
                    "a newly installed lifecycle Extension operation remains available to poll",
                )
            }
            Ok(Err(error)) => self.finish_extension_start_error(kind, extension, None, error),
            Err(panic) => {
                self.request_extension_operation_recovery();
                std::panic::resume_unwind(panic)
            }
        }
    }

    /// Advance the exact lifecycle-owned replacement or uninstall transaction.
    pub fn poll_extension_operation(&mut self) -> Option<LifecycleExtensionOperationOutcome> {
        let mut operation = self.extension_operation.take()?;
        let kind = operation.kind();
        let extension = operation.extension();
        let runtime_poll = catch_unwind(AssertUnwindSafe(|| {
            self.app
                .as_mut()
                .expect("an active lifecycle retains its Application")
                .poll_async_work()
        }));
        let needs_repoll = match runtime_poll {
            Ok(poll) => poll.needs_repoll(),
            Err(panic) => {
                self.extension_operation = Some(operation);
                self.request_extension_operation_recovery();
                std::panic::resume_unwind(panic)
            }
        };
        let polled = catch_unwind(AssertUnwindSafe(|| {
            self.app
                .as_mut()
                .expect("an active lifecycle retains its Application")
                .poll_extension_transaction(operation.transaction_mut())
        }));
        match polled {
            Ok(Poll::Pending) => {
                self.extension_operation = Some(operation);
                let next_deadline = match catch_unwind(AssertUnwindSafe(|| {
                    self.app
                        .as_ref()
                        .expect("an active lifecycle retains its Application")
                        .next_quiescence_deadline()
                })) {
                    Ok(next_deadline) => next_deadline,
                    Err(panic) => {
                        self.request_extension_operation_recovery();
                        std::panic::resume_unwind(panic)
                    }
                };
                Some(LifecycleExtensionOperationOutcome::Pending {
                    kind,
                    extension,
                    next_deadline,
                    needs_repoll,
                })
            }
            Ok(Poll::Ready(Ok(commit))) => {
                Some(self.finish_extension_commit(kind, extension, commit))
            }
            Ok(Poll::Ready(Err(rejected))) => {
                Some(self.finish_rejected_extension(kind, extension, *rejected))
            }
            Err(panic) => {
                self.request_extension_operation_recovery();
                std::panic::resume_unwind(panic)
            }
        }
    }

    fn install_extension_through_controller(
        &mut self,
        extension: Extension,
    ) -> ExtensionControllerInstallOutcome {
        let expected_extension = extension.id();
        let outcome = ApplicationLifecycle::install_extension(self, extension);
        match outcome {
            LifecycleExtensionOperationOutcome::Rejected {
                kind: LifecycleExtensionOperationKind::Install,
                extension,
                value: Some(value),
                error,
            } if extension == expected_extension && value.id() == extension => {
                let Some(reason) = Self::controller_rejection(&error) else {
                    return ExtensionControllerInstallOutcome::RecoveryRequired(
                        self.controller_recovery(
                            ExtensionControllerOperationKind::Install,
                            extension,
                            Some(value),
                        ),
                    );
                };
                ExtensionControllerInstallOutcome::Rejected {
                    extension: value,
                    reason,
                }
            }
            LifecycleExtensionOperationOutcome::Committed {
                kind: LifecycleExtensionOperationKind::Install,
                change,
            } if Self::controller_change_matches(
                LifecycleExtensionOperationKind::Install,
                expected_extension,
                &change,
            ) =>
            {
                ExtensionControllerInstallOutcome::Installed(ExtensionControllerChange::new(
                    ExtensionControllerOperationKind::Install,
                    expected_extension,
                ))
            }
            LifecycleExtensionOperationOutcome::RecoveryRequired {
                kind: LifecycleExtensionOperationKind::Install,
                extension,
                value,
                ..
            } if extension == expected_extension => {
                ExtensionControllerInstallOutcome::RecoveryRequired(self.controller_recovery(
                    ExtensionControllerOperationKind::Install,
                    extension,
                    value,
                ))
            }
            LifecycleExtensionOperationOutcome::Rejected { value, .. }
            | LifecycleExtensionOperationOutcome::RecoveryRequired { value, .. } => {
                ExtensionControllerInstallOutcome::RecoveryRequired(self.controller_recovery(
                    ExtensionControllerOperationKind::Install,
                    expected_extension,
                    Self::normalize_controller_value(expected_extension, value),
                ))
            }
            LifecycleExtensionOperationOutcome::Pending { .. }
            | LifecycleExtensionOperationOutcome::Committed { .. } => {
                ExtensionControllerInstallOutcome::RecoveryRequired(self.controller_recovery(
                    ExtensionControllerOperationKind::Install,
                    expected_extension,
                    None,
                ))
            }
        }
    }

    fn replace_extension_through_controller(
        &mut self,
        extension: Extension,
    ) -> ExtensionControllerReplaceOutcome {
        let expected_extension = extension.id();
        let outcome = ApplicationLifecycle::replace_extension(self, extension);
        match self.map_controller_change_outcome(
            LifecycleExtensionOperationKind::Replace,
            expected_extension,
            outcome,
        ) {
            ControllerOperationDisposition::Rejected(RejectedChange::Replace {
                extension,
                reason,
            }) => ExtensionControllerReplaceOutcome::Rejected { extension, reason },
            ControllerOperationDisposition::Rejected(rejected) => {
                ExtensionControllerReplaceOutcome::RecoveryRequired(self.controller_recovery(
                    ExtensionControllerOperationKind::Replace,
                    expected_extension,
                    rejected.into_preserved_extension(),
                ))
            }
            ControllerOperationDisposition::Pending(operation) => {
                ExtensionControllerReplaceOutcome::Pending(operation)
            }
            ControllerOperationDisposition::Committed(change) => {
                ExtensionControllerReplaceOutcome::Committed(change)
            }
            ControllerOperationDisposition::RecoveryRequired(recovery) => {
                ExtensionControllerReplaceOutcome::RecoveryRequired(recovery)
            }
        }
    }

    fn uninstall_extension_through_controller(
        &mut self,
        extension: ExtensionId,
    ) -> ExtensionControllerUninstallOutcome {
        let outcome = ApplicationLifecycle::uninstall_extension(self, extension);
        match self.map_controller_change_outcome(
            LifecycleExtensionOperationKind::Uninstall,
            extension,
            outcome,
        ) {
            ControllerOperationDisposition::Rejected(RejectedChange::Uninstall {
                extension,
                reason,
            }) => ExtensionControllerUninstallOutcome::Rejected { extension, reason },
            ControllerOperationDisposition::Rejected(rejected) => {
                if let Some(value) = rejected.into_preserved_extension() {
                    std::mem::forget(value);
                }
                ExtensionControllerUninstallOutcome::RecoveryRequired(self.controller_recovery(
                    ExtensionControllerOperationKind::Uninstall,
                    extension,
                    None,
                ))
            }
            ControllerOperationDisposition::Pending(operation) => {
                ExtensionControllerUninstallOutcome::Pending(operation)
            }
            ControllerOperationDisposition::Committed(change) => {
                ExtensionControllerUninstallOutcome::Committed(change)
            }
            ControllerOperationDisposition::RecoveryRequired(mut recovery) => {
                if let Some(value) = recovery.take_preserved_extension() {
                    std::mem::forget(value);
                }
                ExtensionControllerUninstallOutcome::RecoveryRequired(recovery)
            }
        }
    }

    fn poll_extension_through_controller(
        &mut self,
        operation: ExtensionControllerOperation,
    ) -> ExtensionControllerPollOutcome {
        let expected_kind = operation.kind();
        let expected_extension = operation.extension();
        let exact = self.extension_operation.as_ref().is_some_and(|current| {
            operation.matches(
                current.identity(),
                Self::controller_operation_kind(current.kind()),
                current.extension(),
            )
        });
        if !exact {
            return ExtensionControllerPollOutcome::InvalidOperation(
                InvalidExtensionControllerOperation::new(
                    operation,
                    InvalidExtensionControllerOperationReason::StaleOrForeign,
                ),
            );
        }

        let expected_lifecycle_kind = match expected_kind {
            ExtensionControllerOperationKind::Replace => LifecycleExtensionOperationKind::Replace,
            ExtensionControllerOperationKind::Uninstall => {
                LifecycleExtensionOperationKind::Uninstall
            }
            ExtensionControllerOperationKind::Install => {
                return ExtensionControllerPollOutcome::InvalidOperation(
                    InvalidExtensionControllerOperation::new(
                        operation,
                        InvalidExtensionControllerOperationReason::StaleOrForeign,
                    ),
                );
            }
        };
        let outcome =
            match ApplicationLifecycle::poll_extension_operation(self) {
                Some(outcome) => outcome,
                None => {
                    return ExtensionControllerPollOutcome::RecoveryRequired(
                        self.controller_recovery(expected_kind, expected_extension, None),
                    );
                }
            };
        match self.map_controller_change_outcome(
            expected_lifecycle_kind,
            expected_extension,
            outcome,
        ) {
            ControllerOperationDisposition::Rejected(rejected) => {
                ExtensionControllerPollOutcome::Rejected(rejected)
            }
            ControllerOperationDisposition::Pending(operation) => {
                ExtensionControllerPollOutcome::Pending(operation)
            }
            ControllerOperationDisposition::Committed(change) => {
                ExtensionControllerPollOutcome::Committed(change)
            }
            ControllerOperationDisposition::RecoveryRequired(recovery) => {
                ExtensionControllerPollOutcome::RecoveryRequired(recovery)
            }
        }
    }

    fn map_controller_change_outcome(
        &mut self,
        expected_kind: LifecycleExtensionOperationKind,
        expected_extension: ExtensionId,
        outcome: LifecycleExtensionOperationOutcome,
    ) -> ControllerOperationDisposition {
        let public_kind = Self::controller_operation_kind(expected_kind);
        match outcome {
            LifecycleExtensionOperationOutcome::Rejected {
                kind,
                extension,
                value,
                error,
            } if kind == expected_kind && extension == expected_extension => {
                let Some(reason) = Self::controller_rejection(&error) else {
                    return ControllerOperationDisposition::RecoveryRequired(
                        self.controller_recovery(
                            public_kind,
                            extension,
                            Self::normalize_controller_value(extension, value),
                        ),
                    );
                };
                match (kind, value) {
                    (LifecycleExtensionOperationKind::Replace, Some(value))
                        if value.id() == extension =>
                    {
                        ControllerOperationDisposition::Rejected(RejectedChange::Replace {
                            extension: value,
                            reason,
                        })
                    }
                    (LifecycleExtensionOperationKind::Uninstall, None) => {
                        ControllerOperationDisposition::Rejected(RejectedChange::Uninstall {
                            extension,
                            reason,
                        })
                    }
                    (_, value) => {
                        ControllerOperationDisposition::RecoveryRequired(self.controller_recovery(
                            public_kind,
                            extension,
                            Self::normalize_controller_value(extension, value),
                        ))
                    }
                }
            }
            LifecycleExtensionOperationOutcome::Pending {
                kind, extension, ..
            } if kind == expected_kind && extension == expected_extension => {
                let Some(operation) = self.extension_operation.as_ref() else {
                    return ControllerOperationDisposition::RecoveryRequired(
                        self.controller_recovery(public_kind, extension, None),
                    );
                };
                if operation.kind() != kind || operation.extension() != extension {
                    return ControllerOperationDisposition::RecoveryRequired(
                        self.controller_recovery(public_kind, extension, None),
                    );
                }
                ControllerOperationDisposition::Pending(ExtensionControllerOperation::new(
                    Rc::clone(operation.identity()),
                    public_kind,
                    extension,
                ))
            }
            LifecycleExtensionOperationOutcome::Committed { kind, change }
                if kind == expected_kind
                    && Self::controller_change_matches(kind, expected_extension, &change) =>
            {
                ControllerOperationDisposition::Committed(ExtensionControllerChange::new(
                    public_kind,
                    expected_extension,
                ))
            }
            LifecycleExtensionOperationOutcome::RecoveryRequired {
                kind,
                extension,
                value,
                ..
            } if kind == expected_kind && extension == expected_extension => {
                ControllerOperationDisposition::RecoveryRequired(self.controller_recovery(
                    public_kind,
                    extension,
                    Self::normalize_controller_value(extension, value),
                ))
            }
            LifecycleExtensionOperationOutcome::Rejected { value, .. }
            | LifecycleExtensionOperationOutcome::RecoveryRequired { value, .. } => {
                ControllerOperationDisposition::RecoveryRequired(self.controller_recovery(
                    public_kind,
                    expected_extension,
                    Self::normalize_controller_value(expected_extension, value),
                ))
            }
            LifecycleExtensionOperationOutcome::Pending { .. }
            | LifecycleExtensionOperationOutcome::Committed { .. } => {
                ControllerOperationDisposition::RecoveryRequired(self.controller_recovery(
                    public_kind,
                    expected_extension,
                    None,
                ))
            }
        }
    }

    const fn controller_operation_kind(
        kind: LifecycleExtensionOperationKind,
    ) -> ExtensionControllerOperationKind {
        match kind {
            LifecycleExtensionOperationKind::Install => ExtensionControllerOperationKind::Install,
            LifecycleExtensionOperationKind::Replace => ExtensionControllerOperationKind::Replace,
            LifecycleExtensionOperationKind::Uninstall => {
                ExtensionControllerOperationKind::Uninstall
            }
        }
    }

    fn controller_change_matches(
        kind: LifecycleExtensionOperationKind,
        extension: ExtensionId,
        change: &LifecycleExtensionChange,
    ) -> bool {
        match kind {
            LifecycleExtensionOperationKind::Install => {
                change.installed() == [extension]
                    && change.replaced().is_empty()
                    && change.removed().is_empty()
            }
            LifecycleExtensionOperationKind::Replace => {
                change.installed().is_empty()
                    && change.replaced() == [extension]
                    && change.removed().is_empty()
            }
            LifecycleExtensionOperationKind::Uninstall => {
                change.installed().is_empty()
                    && change.replaced().is_empty()
                    && change.removed() == [extension]
            }
        }
    }

    fn normalize_controller_value(
        extension: ExtensionId,
        value: Option<Extension>,
    ) -> Option<Extension> {
        match value {
            Some(value) if value.id() == extension => Some(value),
            Some(value) => {
                std::mem::forget(value);
                None
            }
            None => None,
        }
    }

    fn controller_recovery(
        &self,
        kind: ExtensionControllerOperationKind,
        extension: ExtensionId,
        value: Option<Extension>,
    ) -> ExtensionControllerRecoveryRequired {
        self.request_extension_operation_recovery();
        ExtensionControllerRecoveryRequired::new(
            kind,
            extension,
            Self::normalize_controller_value(extension, value),
        )
    }

    fn controller_rejection(
        error: &LifecycleExtensionOperationError,
    ) -> Option<ExtensionControllerRejection> {
        let kind = match error {
            LifecycleExtensionOperationError::UnmanagedAuthoring { .. } => {
                ExtensionControllerRejectionKind::InvalidDefinition
            }
            LifecycleExtensionOperationError::OperationAlreadyPending { .. }
            | LifecycleExtensionOperationError::WindowOperationPending { .. } => {
                ExtensionControllerRejectionKind::Busy
            }
            LifecycleExtensionOperationError::Extension(error) => {
                Self::controller_extension_rejection_kind(error)?
            }
            LifecycleExtensionOperationError::RuntimeRecovery(_)
            | LifecycleExtensionOperationError::PendingActivationEscaped { .. }
            | LifecycleExtensionOperationError::RejectedBatchMismatch { .. } => return None,
        };
        Some(ExtensionControllerRejection::new(kind))
    }

    fn controller_extension_rejection_kind(
        error: &ExtensionError,
    ) -> Option<ExtensionControllerRejectionKind> {
        let kind = match error {
            ExtensionError::DuplicateExtension { .. } => {
                ExtensionControllerRejectionKind::AlreadyInstalled
            }
            ExtensionError::EmptyBatch => ExtensionControllerRejectionKind::InvalidDefinition,
            ExtensionError::MissingExtension { .. } => {
                ExtensionControllerRejectionKind::NotInstalled
            }
            ExtensionError::MissingDependency { .. } => {
                ExtensionControllerRejectionKind::MissingDependency
            }
            ExtensionError::DependencyVersionMismatch { .. } => {
                ExtensionControllerRejectionKind::DependencyVersion
            }
            ExtensionError::DependencyCycle { .. } => {
                ExtensionControllerRejectionKind::DependencyCycle
            }
            ExtensionError::ActiveDependents { .. } => {
                ExtensionControllerRejectionKind::ActiveDependents
            }
            ExtensionError::ReplacementVersionNotNewer { .. } => {
                ExtensionControllerRejectionKind::VersionMustAdvance
            }
            ExtensionError::ReplacementRejected { .. } => {
                ExtensionControllerRejectionKind::ReplacementDisabled
            }
            ExtensionError::RuntimeContractMismatch { .. } => {
                ExtensionControllerRejectionKind::RuntimeContract
            }
            ExtensionError::ContributionIdentityConflict { .. }
            | ExtensionError::ExclusiveConflict { .. }
            | ExtensionError::InvalidOverride { .. }
            | ExtensionError::PointOwnerDependencyMissing { .. } => {
                ExtensionControllerRejectionKind::ContributionConflict
            }
            ExtensionError::SafePointBusy { .. }
            | ExtensionError::RequiredActivationPending { .. } => {
                ExtensionControllerRejectionKind::Busy
            }
            ExtensionError::CapabilityNotDeclared { .. }
            | ExtensionError::HandlerCategoryMismatch { .. }
            | ExtensionError::ScopeFactoryDescriptorMismatch { .. }
            | ExtensionError::ScopeResourceMutationDescriptorMismatch { .. }
            | ExtensionError::ScopeResourceMutationUnavailable { .. }
            | ExtensionError::ScopeFactoryResourceConflict { .. }
            | ExtensionError::RequiredActivationIncomplete { .. }
            | ExtensionError::Resource(_)
            | ExtensionError::Migration(_)
            | ExtensionError::Point(_) => ExtensionControllerRejectionKind::InvalidDefinition,
            ExtensionError::WindowUiRetirementNotPending
            | ExtensionError::WindowUiRetirementRequestAlreadyIssued
            | ExtensionError::WindowUiRetirementProofMismatch
            | ExtensionError::WindowUiReconstructionNotPending
            | ExtensionError::WindowUiReconstructionRequestAlreadyIssued
            | ExtensionError::WindowUiReconstructionProofMismatch
            | ExtensionError::OwnerMappingMissing { .. }
            | ExtensionError::StaleActivation { .. }
            | ExtensionError::ActivationDeadlineExceeded { .. }
            | ExtensionError::ChildActivationIncomplete { .. }
            | ExtensionError::ChildSessionActivationFailed { .. }
            | ExtensionError::ScopeFactoryActivationFailed { .. }
            | ExtensionError::CapabilityAlreadyActivated { .. }
            | ExtensionError::CapabilityNotReserved { .. }
            | ExtensionError::LifecycleShutdownInvariant
            | ExtensionError::Owner(_)
            | ExtensionError::RestartRequired { .. }
            | ExtensionError::RuntimeUnavailable(_) => return None,
        };
        Some(kind)
    }

    fn validate_extension_operation_start(
        &self,
    ) -> Result<(), LifecycleExtensionOperationStartFailure> {
        let recovery = catch_unwind(AssertUnwindSafe(|| {
            self.app
                .as_ref()
                .expect("an active lifecycle retains its Application")
                .runtime()
                .current_first_restart_reason()
        }));
        match recovery {
            Ok(Some(reason)) => {
                return Err(LifecycleExtensionOperationStartFailure::RecoveryRequired(
                    LifecycleExtensionOperationError::RuntimeRecovery(reason),
                ));
            }
            Ok(None) => {}
            Err(panic) => {
                let _ = crate::task::dispose_panic_payload(panic);
                return Err(LifecycleExtensionOperationStartFailure::RecoveryRequired(
                    self.operation_panic_error(),
                ));
            }
        }
        if !self.quarantined_targets.is_empty()
            || self.windows.values().any(|window| {
                window.retirement_recovery
                    || window.close_progress_blocked
                    || window.target_release_unknown
                    || window.presentation_pending
                    || window.first_close_fault.is_some()
            })
        {
            return Err(LifecycleExtensionOperationStartFailure::RecoveryRequired(
                self.operation_panic_error(),
            ));
        }
        if let Some(pending) = self.extension_operation.as_ref() {
            return Err(LifecycleExtensionOperationStartFailure::Rejected(
                LifecycleExtensionOperationError::OperationAlreadyPending {
                    extension: pending.extension(),
                },
            ));
        }
        if let Some(window) = self
            .windows
            .values()
            .find(|window| window.retirement.is_some() || window.runtime_retired)
        {
            return Err(LifecycleExtensionOperationStartFailure::Rejected(
                LifecycleExtensionOperationError::WindowOperationPending { window: window.id },
            ));
        }
        Ok(())
    }

    fn finish_extension_start_failure(
        kind: LifecycleExtensionOperationKind,
        extension: ExtensionId,
        value: Option<Extension>,
        failure: LifecycleExtensionOperationStartFailure,
    ) -> LifecycleExtensionOperationOutcome {
        match failure {
            LifecycleExtensionOperationStartFailure::Rejected(error) => {
                LifecycleExtensionOperationOutcome::Rejected {
                    kind,
                    extension,
                    value,
                    error,
                }
            }
            LifecycleExtensionOperationStartFailure::RecoveryRequired(error) => {
                LifecycleExtensionOperationOutcome::RecoveryRequired {
                    kind,
                    extension,
                    value,
                    error,
                }
            }
        }
    }

    fn finish_extension_start_error(
        &self,
        kind: LifecycleExtensionOperationKind,
        extension: ExtensionId,
        value: Option<Extension>,
        error: ExtensionError,
    ) -> LifecycleExtensionOperationOutcome {
        if let Some(reason) = self
            .app
            .as_ref()
            .expect("an active lifecycle retains its Application")
            .runtime()
            .current_first_restart_reason()
        {
            LifecycleExtensionOperationOutcome::RecoveryRequired {
                kind,
                extension,
                value,
                error: LifecycleExtensionOperationError::RuntimeRecovery(reason),
            }
        } else {
            LifecycleExtensionOperationOutcome::Rejected {
                kind,
                extension,
                value,
                error: LifecycleExtensionOperationError::Extension(error),
            }
        }
    }

    fn finish_rejected_extension(
        &self,
        kind: LifecycleExtensionOperationKind,
        extension: ExtensionId,
        rejected: RejectedExtensions,
    ) -> LifecycleExtensionOperationOutcome {
        let error = rejected.reason().clone();
        let mut returned = rejected.into_extensions();
        let returned_count = returned.len();
        let exact_value = matches!(
            kind,
            LifecycleExtensionOperationKind::Install | LifecycleExtensionOperationKind::Replace
        ) && returned_count == 1
            && returned
                .first()
                .is_some_and(|value| value.id() == extension);
        let value = exact_value.then(|| {
            returned
                .pop()
                .expect("one exact rejected Extension remains available")
        });
        let valid_empty = matches!(kind, LifecycleExtensionOperationKind::Uninstall)
            || self
                .app
                .as_ref()
                .expect("an active lifecycle retains its Application")
                .runtime()
                .current_first_restart_reason()
                .is_some();
        for value in returned {
            std::mem::forget(value);
        }
        if !(exact_value || returned_count == 0 && valid_empty) {
            self.request_extension_operation_recovery();
            return LifecycleExtensionOperationOutcome::RecoveryRequired {
                kind,
                extension,
                value: None,
                error: LifecycleExtensionOperationError::RejectedBatchMismatch {
                    extension,
                    returned: returned_count,
                },
            };
        }
        self.finish_extension_start_error(kind, extension, value, error)
    }

    fn finish_extension_commit(
        &self,
        kind: LifecycleExtensionOperationKind,
        extension: ExtensionId,
        commit: ExtensionCommit,
    ) -> LifecycleExtensionOperationOutcome {
        let pending = commit.pending_activation_count();
        if pending != 0 {
            self.app
                .as_ref()
                .expect("an active lifecycle retains its Application")
                .runtime()
                .request_restart_no_unwind(
                    ExtensionRestartReason::ActivationFailed { extension }.into(),
                );
            return LifecycleExtensionOperationOutcome::RecoveryRequired {
                kind,
                extension,
                value: None,
                error: LifecycleExtensionOperationError::PendingActivationEscaped {
                    extension,
                    pending,
                },
            };
        }
        if let Some(reason) = self
            .app
            .as_ref()
            .expect("an active lifecycle retains its Application")
            .runtime()
            .current_first_restart_reason()
        {
            return LifecycleExtensionOperationOutcome::RecoveryRequired {
                kind,
                extension,
                value: None,
                error: LifecycleExtensionOperationError::RuntimeRecovery(reason),
            };
        }
        LifecycleExtensionOperationOutcome::Committed {
            kind,
            change: LifecycleExtensionChange::from_commit(&commit),
        }
    }

    fn request_extension_operation_recovery(&self) -> RuntimeRestartReason {
        self.app
            .as_ref()
            .expect("an active lifecycle retains its Application")
            .runtime()
            .request_restart_no_unwind(ExtensionRestartReason::CommitPanic.into())
    }

    fn initial_window_static_protocol_recovery<S>(
        &self,
        windows: Vec<LifecycleWindowId>,
    ) -> LifecycleInitialWindowStaticBatchOpenOutcome<S, LifecyclePortError>
    where
        S: LifecycleInitialWindowStaticBatch,
    {
        self.app
            .as_ref()
            .expect("an active lifecycle retains its Application")
            .request_ui_placement_work_restart_no_unwind();
        LifecycleInitialWindowStaticOpenOutcome::RecoveryRequired {
            windows,
            values: S::empty_recovery_values(),
            error: LifecycleInitialWindowBatchOpenError::new(
                None,
                LifecycleWindowOpenError::Protocol(
                    LifecycleProtocolError::InitialWindowBatchMemberMismatch,
                ),
            ),
        }
    }

    /// Atomically stages one non-empty sealed static heterogeneous initial-Window family.
    ///
    /// Each concrete value is allocated as its real typed Entity. The family is flattened only
    /// into the existing root-neutral lifecycle batch, so every member still shares one UI
    /// authorization, one source admission set, and one fresh-head visibility boundary.
    #[doc(hidden)]
    pub fn open_initial_window_static_batch<S, F>(
        &mut self,
        requests: S,
        publish: F,
    ) -> LifecycleInitialWindowStaticBatchOpenOutcome<S, LifecyclePortError>
    where
        S: LifecycleInitialWindowStaticBatch,
        F: FnOnce(
            &mut LifecycleInitialWindowStaticPublishCx<'_, P, S>,
        ) -> LifecycleInitialWindowStaticPublishOutcome<S>,
    {
        match self.open_initial_window_batch_with_adapter::<S::Value, S::Adapter, F>(
            S::into_requests(requests),
            publish,
        ) {
            LifecycleInitialWindowBatchOpenOutcome::Rejected { values, error } => {
                match S::decode_values(values) {
                    Some(values) => {
                        LifecycleInitialWindowStaticOpenOutcome::Rejected { values, error }
                    }
                    None => self.initial_window_static_protocol_recovery::<S>(Vec::new()),
                }
            }
            LifecycleInitialWindowBatchOpenOutcome::Committed { windows } => {
                LifecycleInitialWindowStaticOpenOutcome::Committed { windows }
            }
            LifecycleInitialWindowBatchOpenOutcome::RecoveryRequired {
                windows,
                values,
                error,
            } => match S::decode_recovery_values(values) {
                Some(values) => LifecycleInitialWindowStaticOpenOutcome::RecoveryRequired {
                    windows,
                    values,
                    error,
                },
                None => self.initial_window_static_protocol_recovery::<S>(windows),
            },
        }
    }

    /// Atomically stages a homogeneous set of host targets, logical Windows, roots, and first
    /// publications.
    ///
    /// The callback is an owner-crate integration seam. It must return the runtime-owned atomic
    /// batch outcome directly; no publication receipt or source activator is exposed separately.
    #[doc(hidden)]
    pub fn open_initial_window_batch<R, F>(
        &mut self,
        requests: Vec<LifecycleInitialWindowRequest<R>>,
        publish: F,
    ) -> LifecycleInitialWindowBatchOpenOutcome<R, LifecyclePortError>
    where
        R: 'static,
        F: FnOnce(
            &mut LifecycleInitialWindowBatchPublishCx<'_, P, R>,
        ) -> LifecycleInitialWindowBatchPublishOutcome<R>,
    {
        self.open_initial_window_batch_with_adapter::<R, LifecycleTypedInitialWindowRoot<R>, F>(
            requests, publish,
        )
    }

    fn open_initial_window_batch_with_adapter<R, A, F>(
        &mut self,
        mut requests: Vec<LifecycleInitialWindowRequest<R, A>>,
        publish: F,
    ) -> LifecycleInitialWindowBatchOpenOutcome<R, LifecyclePortError>
    where
        R: 'static,
        A: LifecycleInitialWindowRootAdapter<R>,
        F: FnOnce(
            &mut LifecycleInitialWindowBatchPublishCx<'_, P, R, A>,
        ) -> LifecycleInitialWindowBatchPublishOutcome<R, A>,
    {
        let count = requests.len();
        if count == 0 {
            return LifecycleInitialWindowBatchOpenOutcome::Rejected {
                values: Vec::new(),
                error: LifecycleInitialWindowBatchOpenError::new(
                    None,
                    LifecycleWindowOpenError::Protocol(
                        LifecycleProtocolError::InitialWindowBatchEmpty,
                    ),
                ),
            };
        }
        let mut values = Vec::new();
        let mut staged = Vec::new();
        let mut committed_windows = Vec::new();
        let mut root_lifetime_domains = Vec::new();
        let mut membership_members = Vec::new();
        let mut membership_exact = Vec::new();
        let mut authorized_members = Vec::new();
        let capacity_ready = values.try_reserve_exact(count).is_ok()
            && staged.try_reserve_exact(count).is_ok()
            && committed_windows.try_reserve_exact(count).is_ok()
            && root_lifetime_domains.try_reserve_exact(count).is_ok()
            && membership_members.try_reserve_exact(count).is_ok()
            && membership_exact.try_reserve_exact(count).is_ok()
            && authorized_members.try_reserve_exact(count).is_ok()
            && self.windows.try_reserve(count).is_ok();
        if !capacity_ready {
            return LifecycleInitialWindowBatchOpenOutcome::Rejected {
                values: requests
                    .into_iter()
                    .map(|mut request| {
                        request
                            .root
                            .take()
                            .expect("an unstaged initial Window request retains its root")
                    })
                    .collect(),
                error: LifecycleInitialWindowBatchOpenError::new(
                    None,
                    LifecycleWindowOpenError::Protocol(
                        LifecycleProtocolError::InitialWindowBatchCapacity,
                    ),
                ),
            };
        }
        values.extend((0..count).map(|_| None));

        let admission = catch_unwind(AssertUnwindSafe(|| {
            self.app
                .as_ref()
                .expect("an active lifecycle retains its Application")
                .require_user_dispatch_open()
        }));
        match admission {
            Ok(Ok(())) => {}
            Ok(Err(RuntimeEntryError::RestartPending { reason })) => {
                for (index, request) in requests.iter_mut().enumerate() {
                    values[index] = request.root.take();
                }
                return LifecycleInitialWindowBatchOpenOutcome::RecoveryRequired {
                    windows: committed_windows,
                    values,
                    error: LifecycleInitialWindowBatchOpenError::new(
                        None,
                        LifecycleWindowOpenError::RuntimeRecovery(reason),
                    ),
                };
            }
            Ok(Err(error)) => {
                for (index, request) in requests.iter_mut().enumerate() {
                    values[index] = request.root.take();
                }
                return LifecycleInitialWindowBatchOpenOutcome::Rejected {
                    values: take_complete_initial_window_values(values),
                    error: LifecycleInitialWindowBatchOpenError::new(
                        None,
                        LifecycleWindowOpenError::Runtime(error),
                    ),
                };
            }
            Err(panic) => {
                for (index, request) in requests.iter_mut().enumerate() {
                    values[index] = request.root.take();
                }
                let reason = self
                    .app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .request_ui_placement_work_restart_no_unwind();
                let _ = crate::task::dispose_panic_payload(panic);
                return LifecycleInitialWindowBatchOpenOutcome::RecoveryRequired {
                    windows: committed_windows,
                    values,
                    error: LifecycleInitialWindowBatchOpenError::new(
                        None,
                        LifecycleWindowOpenError::RuntimeRecovery(reason),
                    ),
                };
            }
        }

        if let Some(operation) = self.extension_operation.as_ref() {
            for (index, request) in requests.iter_mut().enumerate() {
                values[index] = request.root.take();
            }
            return LifecycleInitialWindowBatchOpenOutcome::Rejected {
                values: take_complete_initial_window_values(values),
                error: LifecycleInitialWindowBatchOpenError::new(
                    None,
                    LifecycleWindowOpenError::Protocol(
                        LifecycleProtocolError::ExtensionOperationPending {
                            extension: operation.extension(),
                        },
                    ),
                ),
            };
        }
        if let Some(reason) = self
            .app
            .as_ref()
            .expect("an active lifecycle retains its Application")
            .runtime()
            .current_first_restart_reason()
        {
            for (index, request) in requests.iter_mut().enumerate() {
                values[index] = request.root.take();
            }
            return LifecycleInitialWindowBatchOpenOutcome::RecoveryRequired {
                windows: committed_windows,
                values,
                error: LifecycleInitialWindowBatchOpenError::new(
                    None,
                    LifecycleWindowOpenError::RuntimeRecovery(reason),
                ),
            };
        }

        for index in 0..count {
            let Some(extension) = requests[index].root_extension else {
                root_lifetime_domains.push(
                    self.app
                        .as_ref()
                        .expect("an active lifecycle retains its Application")
                        .owner(),
                );
                continue;
            };
            let resolved = catch_unwind(AssertUnwindSafe(|| {
                let app = self
                    .app
                    .as_ref()
                    .expect("an active lifecycle retains its Application");
                let owner = match app.runtime().extensions.borrow().owner(extension) {
                    Ok(owner) => owner,
                    Err(ExtensionError::MissingExtension { .. }) => {
                        return Err(LifecycleInitialWindowRootDomainError::MissingExtension);
                    }
                    Err(_) => {
                        return Err(LifecycleInitialWindowRootDomainError::InvalidExtensionSession);
                    }
                };
                let origin = app
                    .owner_origin(owner)
                    .map_err(|_| LifecycleInitialWindowRootDomainError::InvalidExtensionSession)?;
                app.validate_origin(origin)
                    .map_err(|_| LifecycleInitialWindowRootDomainError::InvalidExtensionSession)?;
                Ok(owner)
            }));
            match resolved {
                Ok(Ok(owner)) => root_lifetime_domains.push(owner),
                Ok(Err(LifecycleInitialWindowRootDomainError::MissingExtension)) => {
                    for (value_index, request) in requests.iter_mut().enumerate() {
                        values[value_index] = request.root.take();
                    }
                    return LifecycleInitialWindowBatchOpenOutcome::Rejected {
                        values: take_complete_initial_window_values(values),
                        error: LifecycleInitialWindowBatchOpenError::new(
                            Some(index),
                            LifecycleWindowOpenError::Protocol(
                                LifecycleProtocolError::ExtensionRootUnavailable { extension },
                            ),
                        ),
                    };
                }
                Ok(Err(LifecycleInitialWindowRootDomainError::InvalidExtensionSession)) => {
                    for (value_index, request) in requests.iter_mut().enumerate() {
                        values[value_index] = request.root.take();
                    }
                    let reason = self
                        .app
                        .as_ref()
                        .expect("an active lifecycle retains its Application")
                        .request_ui_placement_work_restart_no_unwind();
                    return LifecycleInitialWindowBatchOpenOutcome::RecoveryRequired {
                        windows: committed_windows,
                        values,
                        error: LifecycleInitialWindowBatchOpenError::new(
                            Some(index),
                            LifecycleWindowOpenError::RuntimeRecovery(reason),
                        ),
                    };
                }
                Err(panic) => {
                    for (value_index, request) in requests.iter_mut().enumerate() {
                        values[value_index] = request.root.take();
                    }
                    let reason = self
                        .app
                        .as_ref()
                        .expect("an active lifecycle retains its Application")
                        .request_ui_placement_work_restart_no_unwind();
                    let _ = crate::task::dispose_panic_payload(panic);
                    return LifecycleInitialWindowBatchOpenOutcome::RecoveryRequired {
                        windows: committed_windows,
                        values,
                        error: LifecycleInitialWindowBatchOpenError::new(
                            Some(index),
                            LifecycleWindowOpenError::RuntimeRecovery(reason),
                        ),
                    };
                }
            }
        }

        for index in 0..count {
            let platform_window = requests[index].request.platform_window();
            let duplicate = requests[..index]
                .iter()
                .any(|prior| prior.request.platform_window() == platform_window);
            if duplicate
                || self.windows.contains_key(&platform_window)
                || self.quarantined_targets.contains_key(&platform_window)
            {
                for (remaining, request) in requests.iter_mut().enumerate().skip(index) {
                    values[remaining] = request.root.take();
                }
                return self.rollback_initial_window_batch::<R, A>(
                    staged,
                    values,
                    LifecycleInitialWindowBatchOpenError::new(
                        Some(index),
                        LifecycleWindowOpenError::Protocol(
                            LifecycleProtocolError::PlatformWindowAlreadyOpen { platform_window },
                        ),
                    ),
                );
            }
        }

        for index in 0..count {
            let request = &mut requests[index];
            let platform_window = request.request.platform_window();
            let root = request
                .root
                .take()
                .expect("an unstaged initial Window request retains its root");
            let prepared = catch_unwind(AssertUnwindSafe(|| {
                self.port
                    .as_mut()
                    .expect("an active lifecycle retains its platform port")
                    .prepare_window_target(platform_window)
            }));
            let mut target = match prepared {
                Ok(Ok(target)) => target,
                Ok(Err(error)) => {
                    values[index] = Some(root);
                    for (remaining, request) in requests.iter_mut().enumerate().skip(index + 1) {
                        values[remaining] = request.root.take();
                    }
                    return self.rollback_initial_window_batch::<R, A>(
                        staged,
                        values,
                        LifecycleInitialWindowBatchOpenError::new(
                            Some(index),
                            LifecycleWindowOpenError::TargetPreparation(error),
                        ),
                    );
                }
                Err(panic) => {
                    values[index] = Some(root);
                    for (remaining, request) in requests.iter_mut().enumerate().skip(index + 1) {
                        values[remaining] = request.root.take();
                    }
                    self.quarantined_targets.insert(
                        platform_window,
                        QuarantinedWindowTarget::PreparationOutcomeUnknown,
                    );
                    self.app
                        .as_ref()
                        .expect("an active lifecycle retains its Application")
                        .request_ui_placement_work_restart_no_unwind();
                    let _ = crate::task::dispose_panic_payload(panic);
                    return self.rollback_initial_window_batch_recovery::<R, A>(
                        staged,
                        values,
                        LifecycleInitialWindowBatchOpenError::new(
                            Some(index),
                            LifecycleWindowOpenError::TargetPreparationPanicked { platform_window },
                        ),
                    );
                }
            };

            let admitted = catch_unwind(AssertUnwindSafe(|| {
                self.port
                    .as_mut()
                    .expect("an active lifecycle retains its platform port")
                    .check_initial_window_target(&mut target)
            }));
            match admitted {
                Ok(Ok(())) => {}
                Ok(Err(error)) => {
                    values[index] = Some(root);
                    for (remaining, request) in requests.iter_mut().enumerate().skip(index + 1) {
                        values[remaining] = request.root.take();
                    }
                    let fatal = error.is_fatal();
                    let release_clean = if fatal {
                        self.quarantined_targets.insert(
                            platform_window,
                            QuarantinedWindowTarget::AdmissionFailed { target, error },
                        );
                        self.app
                            .as_ref()
                            .expect("an active lifecycle retains its Application")
                            .request_ui_placement_work_restart_no_unwind();
                        false
                    } else {
                        self.release_unenrolled_initial_target(platform_window, target)
                    };
                    let cause = LifecycleInitialWindowBatchOpenError::new(
                        Some(index),
                        LifecycleWindowOpenError::TargetPreparation(error),
                    );
                    return if release_clean {
                        self.rollback_initial_window_batch::<R, A>(staged, values, cause)
                    } else {
                        let mut outcome = self
                            .rollback_initial_window_batch_recovery::<R, A>(staged, values, cause);
                        if fatal {
                            // Cleanup can fail independently. Preserve this first admission error
                            // while keeping every cleanup-retained target/root in the outcome.
                            if let LifecycleInitialWindowBatchOpenOutcome::RecoveryRequired {
                                error: returned,
                                ..
                            } = &mut outcome
                            {
                                *returned = LifecycleInitialWindowBatchOpenError::new(
                                    Some(index),
                                    LifecycleWindowOpenError::TargetPreparation(error),
                                );
                            }
                        }
                        outcome
                    };
                }
                Err(panic) => {
                    values[index] = Some(root);
                    for (remaining, request) in requests.iter_mut().enumerate().skip(index + 1) {
                        values[remaining] = request.root.take();
                    }
                    self.quarantined_targets.insert(
                        platform_window,
                        QuarantinedWindowTarget::OpeningOutcomeUnknown(target),
                    );
                    self.app
                        .as_ref()
                        .expect("an active lifecycle retains its Application")
                        .request_ui_placement_work_restart_no_unwind();
                    let _ = crate::task::dispose_panic_payload(panic);
                    let mut outcome = self.rollback_initial_window_batch_recovery::<R, A>(
                        staged,
                        values,
                        LifecycleInitialWindowBatchOpenError::new(
                            Some(index),
                            LifecycleWindowOpenError::TargetPreparationPanicked { platform_window },
                        ),
                    );
                    if let LifecycleInitialWindowBatchOpenOutcome::RecoveryRequired {
                        error: returned,
                        ..
                    } = &mut outcome
                    {
                        *returned = LifecycleInitialWindowBatchOpenError::new(
                            Some(index),
                            LifecycleWindowOpenError::TargetPreparationPanicked { platform_window },
                        );
                    }
                    return outcome;
                }
            }

            let window = catch_unwind(AssertUnwindSafe(|| {
                self.app
                    .as_mut()
                    .expect("an active lifecycle retains its Application")
                    .create_window_scope(
                        request.request.scope_key(),
                        request.request.name(),
                        request.request.workspace(),
                    )
            }));
            let window = match window {
                Ok(Ok(window)) => window,
                Ok(Err(error)) => {
                    let recovery_required = matches!(
                        error,
                        ScopeError::Runtime(RuntimeEntryError::RestartPending { .. })
                    );
                    values[index] = Some(root);
                    let release_clean =
                        self.release_unenrolled_initial_target(platform_window, target);
                    for (remaining, request) in requests.iter_mut().enumerate().skip(index + 1) {
                        values[remaining] = request.root.take();
                    }
                    let error = LifecycleInitialWindowBatchOpenError::new(
                        Some(index),
                        LifecycleWindowOpenError::Scope(error),
                    );
                    return if release_clean && !recovery_required {
                        self.rollback_initial_window_batch::<R, A>(staged, values, error)
                    } else {
                        self.rollback_initial_window_batch_recovery::<R, A>(staged, values, error)
                    };
                }
                Err(panic) => {
                    values[index] = Some(root);
                    for (remaining, request) in requests.iter_mut().enumerate().skip(index + 1) {
                        values[remaining] = request.root.take();
                    }
                    self.quarantined_targets.insert(
                        platform_window,
                        QuarantinedWindowTarget::OpeningOutcomeUnknown(target),
                    );
                    self.app
                        .as_ref()
                        .expect("an active lifecycle retains its Application")
                        .request_ui_placement_work_restart_no_unwind();
                    let _ = crate::task::dispose_panic_payload(panic);
                    return self.rollback_initial_window_batch_recovery::<R, A>(
                        staged,
                        values,
                        LifecycleInitialWindowBatchOpenError::new(
                            Some(index),
                            LifecycleWindowOpenError::ScopeCreationPanicked { platform_window },
                        ),
                    );
                }
            };
            let id = LifecycleWindowId {
                platform_window,
                scope: window,
            };
            let binding = catch_unwind(AssertUnwindSafe(|| {
                self.app
                    .as_mut()
                    .expect("an active lifecycle retains its Application")
                    .bind_platform_window(platform_window, window)
            }));
            match binding {
                Ok(Ok(())) => {}
                Ok(Err(error)) => {
                    values[index] = Some(root);
                    staged.push(StagedInitialWindow {
                        index,
                        id,
                        target: Some(target),
                        root: None,
                        adapter_state: None,
                        root_owner: self
                            .app
                            .as_ref()
                            .expect("an active lifecycle retains its Application")
                            .owner(),
                        publication: None,
                        expected_root: None,
                        bound: false,
                    });
                    for (remaining, request) in requests.iter_mut().enumerate().skip(index + 1) {
                        values[remaining] = request.root.take();
                    }
                    return self.rollback_initial_window_batch::<R, A>(
                        staged,
                        values,
                        LifecycleInitialWindowBatchOpenError::new(
                            Some(index),
                            LifecycleWindowOpenError::Window(error),
                        ),
                    );
                }
                Err(panic) => {
                    values[index] = Some(root);
                    for (remaining, request) in requests.iter_mut().enumerate().skip(index + 1) {
                        values[remaining] = request.root.take();
                    }
                    self.store_recovery_window_unknown(id, target, None, None);
                    self.app
                        .as_ref()
                        .expect("an active lifecycle retains its Application")
                        .request_ui_placement_work_restart_no_unwind();
                    let _ = crate::task::dispose_panic_payload(panic);
                    return self.rollback_initial_window_batch_with_existing_recovery::<R, A>(
                        staged,
                        values,
                        id,
                        LifecycleInitialWindowBatchOpenError::new(
                            Some(index),
                            LifecycleWindowOpenError::WindowBindingPanicked { window },
                        ),
                    );
                }
            }

            let allocated = catch_unwind(AssertUnwindSafe(|| {
                A::allocate(
                    self.app
                        .as_mut()
                        .expect("an active lifecycle retains its Application"),
                    window,
                    root_lifetime_domains[index],
                    root,
                )
            }));
            let (root, root_owner, adapter_state) = match allocated {
                Ok(Ok(allocated)) => allocated,
                Ok(Err((error, root))) => {
                    let recovery_required =
                        matches!(error, LifecycleWindowOpenError::RuntimeRecovery(_));
                    values[index] = Some(root);
                    staged.push(StagedInitialWindow {
                        index,
                        id,
                        target: Some(target),
                        root: None,
                        adapter_state: None,
                        root_owner: self
                            .app
                            .as_ref()
                            .expect("an active lifecycle retains its Application")
                            .owner(),
                        publication: None,
                        expected_root: None,
                        bound: true,
                    });
                    for (remaining, request) in requests.iter_mut().enumerate().skip(index + 1) {
                        values[remaining] = request.root.take();
                    }
                    let error = LifecycleInitialWindowBatchOpenError::new(Some(index), error);
                    return if recovery_required {
                        self.rollback_initial_window_batch_recovery::<R, A>(staged, values, error)
                    } else {
                        self.rollback_initial_window_batch::<R, A>(staged, values, error)
                    };
                }
                Err(panic) => {
                    for (remaining, request) in requests.iter_mut().enumerate().skip(index + 1) {
                        values[remaining] = request.root.take();
                    }
                    self.store_recovery_window(id, None, target, None, None);
                    let reason = self
                        .app
                        .as_ref()
                        .expect("an active lifecycle retains its Application")
                        .request_ui_placement_work_restart_no_unwind();
                    let _ = crate::task::dispose_panic_payload(panic);
                    return self.rollback_initial_window_batch_with_existing_recovery::<R, A>(
                        staged,
                        values,
                        id,
                        LifecycleInitialWindowBatchOpenError::new(
                            Some(index),
                            LifecycleWindowOpenError::RootAllocation(EntityError::Runtime(
                                RuntimeEntryError::RestartPending { reason },
                            )),
                        ),
                    );
                }
            };
            let expected_root = A::id(&root);
            authorized_members.push(LifecycleInitialWindowBatchAuthorizedMember {
                window: id,
                root: expected_root,
            });
            staged.push(StagedInitialWindow {
                index,
                id,
                target: Some(target),
                root: Some(root),
                adapter_state: Some(adapter_state),
                root_owner,
                publication: None,
                expected_root: Some(expected_root),
                bound: true,
            });
        }

        // All members are staged before this sweep. A loss observed on a later member must
        // reject the entire continuation, before it can render or commit even the first root.
        for position in 0..staged.len() {
            let admitted = catch_unwind(AssertUnwindSafe(|| {
                self.port
                    .as_mut()
                    .expect("an active lifecycle retains its platform port")
                    .check_initial_window_target(
                        staged[position]
                            .target
                            .as_mut()
                            .expect("a staged initial Window retains its target"),
                    )
            }));
            match admitted {
                Ok(Ok(())) => {}
                Ok(Err(error)) => {
                    let index = staged[position].index;
                    let fatal = error.is_fatal();
                    if fatal {
                        self.app
                            .as_ref()
                            .expect("an active lifecycle retains its Application")
                            .request_ui_placement_work_restart_no_unwind();
                    }
                    let cause = LifecycleInitialWindowBatchOpenError::new(
                        Some(index),
                        LifecycleWindowOpenError::Publication(error),
                    );
                    if !fatal {
                        return self.rollback_initial_window_batch::<R, A>(staged, values, cause);
                    }
                    let mut outcome =
                        self.rollback_initial_window_batch_recovery::<R, A>(staged, values, cause);
                    if let LifecycleInitialWindowBatchOpenOutcome::RecoveryRequired {
                        error: returned,
                        ..
                    } = &mut outcome
                    {
                        *returned = LifecycleInitialWindowBatchOpenError::new(
                            Some(index),
                            LifecycleWindowOpenError::Publication(error),
                        );
                    }
                    return outcome;
                }
                Err(panic) => {
                    let member = &staged[position];
                    let error = LifecycleInitialWindowBatchOpenError::new(
                        Some(member.index),
                        LifecycleWindowOpenError::PublicationPanicked {
                            window: member.id.scope,
                        },
                    );
                    self.app
                        .as_ref()
                        .expect("an active lifecycle retains its Application")
                        .request_ui_placement_work_restart_no_unwind();
                    let _ = crate::task::dispose_panic_payload(panic);
                    return self.retain_unpublished_initial_window_batch_with_error::<R, A>(
                        staged, values, error,
                    );
                }
            }
        }

        let batch_identity = Rc::new(LifecycleInitialWindowBatchIdentity {
            runtime: Rc::downgrade(
                self.app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .runtime(),
            ),
        });
        let publication = catch_unwind(AssertUnwindSafe(|| {
            let mut context = LifecycleInitialWindowBatchPublishCx {
                port: self
                    .port
                    .as_mut()
                    .expect("an active lifecycle retains its platform port"),
                app: self
                    .app
                    .as_mut()
                    .expect("an active lifecycle retains its Application"),
                authority: self
                    .authority
                    .as_ref()
                    .expect("an active lifecycle retains its UI authority"),
                members: &mut staged,
                authorized_members: &authorized_members,
                identity: Rc::clone(&batch_identity),
                authorization_issued: false,
                _adapter: std::marker::PhantomData,
            };
            publish(&mut context)
        }));
        let publication = match publication {
            Ok(publication) => publication,
            Err(panic) => {
                self.app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .request_ui_placement_work_restart_no_unwind();
                let _ = crate::task::dispose_panic_payload(panic);
                return self.retain_panicked_initial_window_batch::<R, A>(staged, values);
            }
        };

        match publication.into_disposition() {
            LifecycleInitialWindowBatchPublishDisposition::PrecommitRejected {
                receipt,
                roots,
                error,
            } => {
                if !receipt.matches(&batch_identity) {
                    for root in roots {
                        std::mem::forget(root);
                    }
                    self.app
                        .as_ref()
                        .expect("an active lifecycle retains its Application")
                        .request_ui_placement_work_restart_no_unwind();
                    return self.retain_panicked_initial_window_batch_with_error::<R, A>(
                        staged,
                        values,
                        LifecycleInitialWindowBatchOpenError::new(
                            None,
                            LifecycleWindowOpenError::Protocol(
                                LifecycleProtocolError::InitialWindowBatchAuthorizationMismatch,
                            ),
                        ),
                    );
                }
                if roots.len() != staged.len() {
                    for root in roots {
                        std::mem::forget(root);
                    }
                    self.app
                        .as_ref()
                        .expect("an active lifecycle retains its Application")
                        .request_ui_placement_work_restart_no_unwind();
                    return self.retain_panicked_initial_window_batch_with_error::<R, A>(
                        staged,
                        values,
                        LifecycleInitialWindowBatchOpenError::new(
                            None,
                            LifecycleWindowOpenError::Protocol(
                                LifecycleProtocolError::InitialWindowBatchMemberMismatch,
                            ),
                        ),
                    );
                }
                let mismatched_member = staged.iter().zip(&roots).find_map(|(member, root)| {
                    if member.root.is_some() || member.expected_root != Some(A::id(root)) {
                        Some(member.index)
                    } else {
                        None
                    }
                });
                if let Some(member_index) = mismatched_member {
                    for root in roots {
                        std::mem::forget(root);
                    }
                    self.app
                        .as_ref()
                        .expect("an active lifecycle retains its Application")
                        .request_ui_placement_work_restart_no_unwind();
                    return self.retain_panicked_initial_window_batch_with_error::<R, A>(
                        staged,
                        values,
                        LifecycleInitialWindowBatchOpenError::new(
                            Some(member_index),
                            LifecycleWindowOpenError::Protocol(
                                LifecycleProtocolError::InitialWindowBatchMemberMismatch,
                            ),
                        ),
                    );
                }
                for (member, root) in staged.iter_mut().zip(roots) {
                    member.root = Some(root);
                }
                receipt.disarm();
                self.rollback_initial_window_batch::<R, A>(
                    staged,
                    values,
                    LifecycleInitialWindowBatchOpenError::new(
                        None,
                        LifecycleWindowOpenError::Publication(error),
                    ),
                )
            }
            LifecycleInitialWindowBatchPublishDisposition::PrecommitRecoveryRequired {
                receipt,
                member,
                error,
            } => {
                if !receipt.matches(&batch_identity) {
                    self.app
                        .as_ref()
                        .expect("an active lifecycle retains its Application")
                        .request_ui_placement_work_restart_no_unwind();
                    return self.retain_panicked_initial_window_batch_with_error::<R, A>(
                        staged,
                        values,
                        LifecycleInitialWindowBatchOpenError::new(
                            member,
                            LifecycleWindowOpenError::Protocol(
                                LifecycleProtocolError::InitialWindowBatchAuthorizationMismatch,
                            ),
                        ),
                    );
                }
                receipt.disarm();
                self.app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .request_ui_placement_work_restart_no_unwind();
                self.retain_panicked_initial_window_batch_with_error::<R, A>(
                    staged,
                    values,
                    LifecycleInitialWindowBatchOpenError::new(
                        member,
                        LifecycleWindowOpenError::Publication(error),
                    ),
                )
            }
            LifecycleInitialWindowBatchPublishDisposition::Accepted { receipt, batch } => {
                if !receipt.matches(&batch_identity) {
                    drop(batch);
                    self.app
                        .as_ref()
                        .expect("an active lifecycle retains its Application")
                        .request_ui_placement_work_restart_no_unwind();
                    return self.retain_panicked_initial_window_batch_with_error::<R, A>(
                        staged,
                        values,
                        LifecycleInitialWindowBatchOpenError::new(
                            None,
                            LifecycleWindowOpenError::Protocol(
                                LifecycleProtocolError::InitialWindowBatchAuthorizationMismatch,
                            ),
                        ),
                    );
                }
                receipt.disarm();
                let (accepted, source_activation) = batch.into_lifecycle_parts();
                self.install_committed_initial_window_batch::<R, A>(
                    staged,
                    InitialWindowBatchInstallation {
                        values,
                        accepted,
                        source_activation,
                        committed_recovery: false,
                        committed_windows,
                        membership: InitialWindowLifecycleMembership {
                            members: membership_members,
                            exact: membership_exact,
                        },
                    },
                )
            }
            LifecycleInitialWindowBatchPublishDisposition::RecoveryRequired { receipt, batch } => {
                if !receipt.matches(&batch_identity) {
                    drop(batch);
                    self.app
                        .as_ref()
                        .expect("an active lifecycle retains its Application")
                        .request_ui_placement_work_restart_no_unwind();
                    return self.retain_panicked_initial_window_batch_with_error::<R, A>(
                        staged,
                        values,
                        LifecycleInitialWindowBatchOpenError::new(
                            None,
                            LifecycleWindowOpenError::Protocol(
                                LifecycleProtocolError::InitialWindowBatchAuthorizationMismatch,
                            ),
                        ),
                    );
                }
                receipt.disarm();
                let (accepted, source_activation) = batch.into_lifecycle_parts();
                self.install_committed_initial_window_batch::<R, A>(
                    staged,
                    InitialWindowBatchInstallation {
                        values,
                        accepted,
                        source_activation,
                        committed_recovery: true,
                        committed_windows,
                        membership: InitialWindowLifecycleMembership {
                            members: membership_members,
                            exact: membership_exact,
                        },
                    },
                )
            }
        }
    }

    fn rollback_initial_window_batch<R, A>(
        &mut self,
        mut staged: Vec<StagedInitialWindow<P, A::Root, A::State>>,
        mut values: Vec<Option<R>>,
        error: LifecycleInitialWindowBatchOpenError<LifecyclePortError>,
    ) -> LifecycleInitialWindowBatchOpenOutcome<R, LifecyclePortError>
    where
        R: 'static,
        A: LifecycleInitialWindowRootAdapter<R>,
    {
        let mut original_error = Some(error);
        let mut recovery_windows = Vec::new();
        let _ = recovery_windows.try_reserve_exact(staged.len());
        let mut recovery_error = None;

        while let Some(mut member) = staged.pop() {
            if let Some(root) = member.root.take() {
                let adapter_state = member
                    .adapter_state
                    .take()
                    .expect("a staged initial root retains its adapter state");
                match A::reclaim(
                    self.app
                        .as_mut()
                        .expect("an active lifecycle retains its Application"),
                    root,
                    adapter_state,
                ) {
                    LifecycleInitialWindowRootReclaim::Returned(value) => {
                        values[member.index] = Some(value)
                    }
                    LifecycleInitialWindowRootReclaim::RecoveryRequired {
                        value,
                        owner,
                        reason,
                    } => {
                        values[member.index] = Some(value);
                        self.store_recovery_window(
                            member.id,
                            member.publication,
                            member
                                .target
                                .take()
                                .expect("a staged Window retains its target"),
                            None,
                            Some(owner),
                        );
                        recovery_windows.push(member.id);
                        recovery_error.get_or_insert_with(|| {
                            LifecycleInitialWindowBatchOpenError::new(
                                Some(member.index),
                                LifecycleWindowOpenError::RuntimeRecovery(reason),
                            )
                        });
                        continue;
                    }
                    LifecycleInitialWindowRootReclaim::StillOwned {
                        root,
                        error: reclaim_error,
                    } => {
                        self.store_recovery_window(
                            member.id,
                            member.publication,
                            member
                                .target
                                .take()
                                .expect("a staged Window retains its target"),
                            Some(A::erase(root)),
                            Some(member.root_owner),
                        );
                        recovery_windows.push(member.id);
                        let reason = self
                            .app
                            .as_ref()
                            .expect("an active lifecycle retains its Application")
                            .request_ui_placement_work_restart_no_unwind();
                        if recovery_error.is_none() {
                            let cause = if matches!(
                                original_error.as_ref().map(|error| &error.cause),
                                Some(LifecycleWindowOpenError::Publication(_))
                            ) {
                                let LifecycleInitialWindowBatchOpenError { cause, .. } =
                                    original_error
                                        .take()
                                        .expect("the original batch error remains available");
                                let LifecycleWindowOpenError::Publication(publication) = cause
                                else {
                                    unreachable!(
                                        "the batch cause was matched as a publication error"
                                    )
                                };
                                LifecycleWindowOpenError::RootReclaim {
                                    error: reclaim_error,
                                    publication,
                                }
                            } else {
                                LifecycleWindowOpenError::RuntimeRecovery(reason)
                            };
                            recovery_error = Some(LifecycleInitialWindowBatchOpenError::new(
                                Some(member.index),
                                cause,
                            ));
                        }
                        continue;
                    }
                }
            }

            let rolled_back = if member.bound {
                self.app
                    .as_mut()
                    .expect("an active lifecycle retains its Application")
                    .rollback_uncommitted_window_lifecycle_enrollment(
                        self.authority
                            .as_ref()
                            .expect("an active lifecycle retains its UI authority"),
                        member.id.platform_window,
                        member.id.scope,
                    )
            } else {
                self.app
                    .as_mut()
                    .expect("an active lifecycle retains its Application")
                    .close_window_scope(member.id.scope)
                    .map_err(WindowPublicationError::Resource)
            };
            if let Err(rollback_error) = rolled_back {
                self.store_recovery_window(
                    member.id,
                    member.publication,
                    member
                        .target
                        .take()
                        .expect("a staged Window retains its target"),
                    None,
                    None,
                );
                recovery_windows.push(member.id);
                self.app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .request_ui_placement_work_restart_no_unwind();
                recovery_error.get_or_insert_with(|| {
                    LifecycleInitialWindowBatchOpenError::new(
                        Some(member.index),
                        LifecycleWindowOpenError::Window(rollback_error),
                    )
                });
                continue;
            }

            if let Some(mut target) = member.target.take() {
                let released = catch_unwind(AssertUnwindSafe(|| {
                    self.port
                        .as_mut()
                        .expect("an active lifecycle retains its platform port")
                        .release_window_target(&mut target)
                }));
                match released {
                    Ok(Ok(())) => {
                        if !self.dispose_released_target(
                            target,
                            RuntimeRestartReason::UiPlacementWorkFailed,
                        ) {
                            recovery_error.get_or_insert_with(|| {
                                LifecycleInitialWindowBatchOpenError::new(
                                    Some(member.index),
                                    LifecycleWindowOpenError::TargetReleasePanicked {
                                        platform_window: member.id.platform_window,
                                    },
                                )
                            });
                        }
                    }
                    Ok(Err(release_error)) => {
                        self.quarantined_targets.insert(
                            member.id.platform_window,
                            QuarantinedWindowTarget::Retryable(target),
                        );
                        self.app
                            .as_ref()
                            .expect("an active lifecycle retains its Application")
                            .request_ui_placement_work_restart_no_unwind();
                        recovery_error.get_or_insert_with(|| {
                            LifecycleInitialWindowBatchOpenError::new(
                                Some(member.index),
                                LifecycleWindowOpenError::TargetRelease(release_error),
                            )
                        });
                    }
                    Err(panic) => {
                        self.quarantined_targets.insert(
                            member.id.platform_window,
                            QuarantinedWindowTarget::ReleaseOutcomeUnknown(target),
                        );
                        self.app
                            .as_ref()
                            .expect("an active lifecycle retains its Application")
                            .request_ui_placement_work_restart_no_unwind();
                        let _ = crate::task::dispose_panic_payload(panic);
                        recovery_error.get_or_insert_with(|| {
                            LifecycleInitialWindowBatchOpenError::new(
                                Some(member.index),
                                LifecycleWindowOpenError::TargetReleasePanicked {
                                    platform_window: member.id.platform_window,
                                },
                            )
                        });
                    }
                }
            }
        }

        if let Some(recovery_error) = recovery_error {
            recovery_windows.reverse();
            LifecycleInitialWindowBatchOpenOutcome::RecoveryRequired {
                windows: recovery_windows,
                values,
                error: recovery_error,
            }
        } else {
            LifecycleInitialWindowBatchOpenOutcome::Rejected {
                values: take_complete_initial_window_values(values),
                error: original_error
                    .expect("a clean batch rollback retains the original rejection"),
            }
        }
    }

    fn rollback_initial_window_batch_recovery<R, A>(
        &mut self,
        staged: Vec<StagedInitialWindow<P, A::Root, A::State>>,
        values: Vec<Option<R>>,
        error: LifecycleInitialWindowBatchOpenError<LifecyclePortError>,
    ) -> LifecycleInitialWindowBatchOpenOutcome<R, LifecyclePortError>
    where
        R: 'static,
        A: LifecycleInitialWindowRootAdapter<R>,
    {
        match self.rollback_initial_window_batch::<R, A>(staged, values, error) {
            LifecycleInitialWindowBatchOpenOutcome::Rejected { values, error } => {
                LifecycleInitialWindowBatchOpenOutcome::RecoveryRequired {
                    windows: Vec::new(),
                    values: values.into_iter().map(Some).collect(),
                    error,
                }
            }
            recovery => recovery,
        }
    }

    fn commit_initial_window_adapter_state<R, A>(
        &mut self,
        member: &mut StagedInitialWindow<P, A::Root, A::State>,
    ) where
        R: 'static,
        A: LifecycleInitialWindowRootAdapter<R>,
    {
        let Some(state) = member.adapter_state.take() else {
            return;
        };
        let committed = catch_unwind(AssertUnwindSafe(|| {
            A::commit(
                self.app
                    .as_ref()
                    .expect("an active lifecycle retains its Application"),
                state,
            )
        }));
        match committed {
            Ok(Ok(())) => {}
            Ok(Err(_)) => {
                self.app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .request_ui_placement_work_restart_no_unwind();
            }
            Err(panic) => {
                self.app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .request_ui_placement_work_restart_no_unwind();
                let _ = crate::task::dispose_panic_payload(panic);
            }
        }
    }

    fn release_unenrolled_initial_target(
        &mut self,
        platform_window: AppWindowId,
        mut target: P::WindowTarget,
    ) -> bool {
        match catch_unwind(AssertUnwindSafe(|| {
            self.port
                .as_mut()
                .expect("an active lifecycle retains its platform port")
                .release_window_target(&mut target)
        })) {
            Ok(Ok(())) => {
                self.dispose_released_target(target, RuntimeRestartReason::UiPlacementWorkFailed)
            }
            Ok(Err(_)) => {
                self.quarantined_targets
                    .insert(platform_window, QuarantinedWindowTarget::Retryable(target));
                self.app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .request_ui_placement_work_restart_no_unwind();
                false
            }
            Err(panic) => {
                self.quarantined_targets.insert(
                    platform_window,
                    QuarantinedWindowTarget::ReleaseOutcomeUnknown(target),
                );
                self.app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .request_ui_placement_work_restart_no_unwind();
                let _ = crate::task::dispose_panic_payload(panic);
                false
            }
        }
    }

    fn rollback_initial_window_batch_with_existing_recovery<R, A>(
        &mut self,
        staged: Vec<StagedInitialWindow<P, A::Root, A::State>>,
        values: Vec<Option<R>>,
        existing: LifecycleWindowId,
        error: LifecycleInitialWindowBatchOpenError<LifecyclePortError>,
    ) -> LifecycleInitialWindowBatchOpenOutcome<R, LifecyclePortError>
    where
        R: 'static,
        A: LifecycleInitialWindowRootAdapter<R>,
    {
        match self.rollback_initial_window_batch::<R, A>(staged, values, error) {
            LifecycleInitialWindowBatchOpenOutcome::Rejected { values, error } => {
                LifecycleInitialWindowBatchOpenOutcome::RecoveryRequired {
                    windows: vec![existing],
                    values: values.into_iter().map(Some).collect(),
                    error,
                }
            }
            LifecycleInitialWindowBatchOpenOutcome::RecoveryRequired {
                mut windows,
                values,
                error,
            } => {
                windows.push(existing);
                LifecycleInitialWindowBatchOpenOutcome::RecoveryRequired {
                    windows,
                    values,
                    error,
                }
            }
            LifecycleInitialWindowBatchOpenOutcome::Committed { .. } => {
                unreachable!("rollback cannot commit an initial Window batch")
            }
        }
    }

    fn retain_panicked_initial_window_batch<R, A>(
        &mut self,
        staged: Vec<StagedInitialWindow<P, A::Root, A::State>>,
        values: Vec<Option<R>>,
    ) -> LifecycleInitialWindowBatchOpenOutcome<R, LifecyclePortError>
    where
        R: 'static,
        A: LifecycleInitialWindowRootAdapter<R>,
    {
        let first_member = staged
            .first()
            .map(|member| (member.index, member.id.scope))
            .expect("an initial Window batch panic retains at least one member");
        self.retain_panicked_initial_window_batch_with_error::<R, A>(
            staged,
            values,
            LifecycleInitialWindowBatchOpenError::new(
                Some(first_member.0),
                LifecycleWindowOpenError::PublicationPanicked {
                    window: first_member.1,
                },
            ),
        )
    }

    // A health hook cannot publish: it receives neither Application nor UI authority. Keep
    // that known absence separate from a panic after the publication continuation has begun.
    fn retain_unpublished_initial_window_batch_with_error<R, A>(
        &mut self,
        staged: Vec<StagedInitialWindow<P, A::Root, A::State>>,
        values: Vec<Option<R>>,
        error: LifecycleInitialWindowBatchOpenError<LifecyclePortError>,
    ) -> LifecycleInitialWindowBatchOpenOutcome<R, LifecyclePortError>
    where
        R: 'static,
        A: LifecycleInitialWindowRootAdapter<R>,
    {
        let mut windows = Vec::new();
        let _ = windows.try_reserve_exact(staged.len());
        for mut member in staged {
            windows.push(member.id);
            self.commit_initial_window_adapter_state::<R, A>(&mut member);
            self.store_recovery_window(
                member.id,
                None,
                member
                    .target
                    .take()
                    .expect("a staged Window retains its target"),
                member.root.take().map(A::erase),
                Some(member.root_owner),
            );
        }
        LifecycleInitialWindowBatchOpenOutcome::RecoveryRequired {
            windows,
            values,
            error,
        }
    }

    fn retain_panicked_initial_window_batch_with_error<R, A>(
        &mut self,
        staged: Vec<StagedInitialWindow<P, A::Root, A::State>>,
        values: Vec<Option<R>>,
        error: LifecycleInitialWindowBatchOpenError<LifecyclePortError>,
    ) -> LifecycleInitialWindowBatchOpenOutcome<R, LifecyclePortError>
    where
        R: 'static,
        A: LifecycleInitialWindowRootAdapter<R>,
    {
        let mut windows = Vec::new();
        let _ = windows.try_reserve_exact(staged.len());
        for mut member in staged {
            windows.push(member.id);
            self.commit_initial_window_adapter_state::<R, A>(&mut member);
            self.store_recovery_window_with_publication(
                member.id,
                member.publication.map_or(
                    LifecycleWindowPublication::Unknown,
                    LifecycleWindowPublication::Known,
                ),
                member
                    .target
                    .take()
                    .expect("a staged Window retains its target"),
                member.root.take().map(A::erase),
                Some(member.root_owner),
            );
        }
        LifecycleInitialWindowBatchOpenOutcome::RecoveryRequired {
            windows,
            values,
            error,
        }
    }

    fn install_committed_initial_window_batch<R, A>(
        &mut self,
        mut staged: Vec<StagedInitialWindow<P, A::Root, A::State>>,
        installation: InitialWindowBatchInstallation<R>,
    ) -> LifecycleInitialWindowBatchOpenOutcome<R, LifecyclePortError>
    where
        R: 'static,
        A: LifecycleInitialWindowRootAdapter<R>,
    {
        let InitialWindowBatchInstallation {
            values,
            accepted,
            source_activation,
            committed_recovery,
            mut committed_windows,
            membership:
                InitialWindowLifecycleMembership {
                    members: mut membership_members,
                    exact: mut membership_exact,
                },
        } = installation;
        if accepted.len() != staged.len() {
            for accepted in accepted {
                let (_, _, root) = accepted.into_parts();
                std::mem::forget(root);
            }
            self.app
                .as_ref()
                .expect("an active lifecycle retains its Application")
                .request_ui_placement_work_restart_no_unwind();
            return self.retain_panicked_initial_window_batch_with_error::<R, A>(
                staged,
                values,
                LifecycleInitialWindowBatchOpenError::new(
                    None,
                    LifecycleWindowOpenError::Protocol(
                        LifecycleProtocolError::InitialWindowBatchMemberMismatch,
                    ),
                ),
            );
        }

        let mismatched_member = accepted.iter().enumerate().find_map(|(index, accepted)| {
            let member = &staged[index];
            (member.id.scope != accepted.window_scope()
                || member.root.is_some()
                || member.expected_root != Some(accepted.root_id()))
            .then_some(member.index)
        });
        if let Some(member_index) = mismatched_member {
            for accepted in accepted {
                let (_, _, root) = accepted.into_parts();
                std::mem::forget(root);
            }
            self.app
                .as_ref()
                .expect("an active lifecycle retains its Application")
                .request_ui_placement_work_restart_no_unwind();
            return self.retain_panicked_initial_window_batch_with_error::<R, A>(
                staged,
                values,
                LifecycleInitialWindowBatchOpenError::new(
                    Some(member_index),
                    LifecycleWindowOpenError::Protocol(
                        LifecycleProtocolError::InitialWindowBatchMemberMismatch,
                    ),
                ),
            );
        }

        for (member, accepted) in staged.iter_mut().zip(accepted) {
            let (window, publication, root) = accepted.into_parts();
            debug_assert_eq!(member.id.scope, window);
            self.commit_initial_window_adapter_state::<R, A>(member);
            member.publication = Some(publication);
            membership_members.push(InitialWindowLifecycleMembershipMember {
                window: member.id,
                publication,
                root: root.id(),
            });
            membership_exact.push((publication, member.id.scope, member.id.platform_window));
            committed_windows.push(member.id);
            let replaced = self.windows.insert(
                member.id.platform_window,
                LifecycleWindow {
                    id: member.id,
                    publication: LifecycleWindowPublication::Known(publication),
                    target: member
                        .target
                        .take()
                        .expect("a committed staged Window retains its target"),
                    root: Some(root),
                    root_owner: Some(member.root_owner),
                    runtime_retired: false,
                    retirement: None,
                    retirement_recovery: false,
                    close_progress_blocked: false,
                    target_release_unknown: false,
                    presentation_pending: false,
                    first_close_fault: None,
                },
            );
            debug_assert!(replaced.is_none(), "a lifecycle Window identity is unique");
        }

        let membership = InitialWindowLifecycleMembership {
            members: membership_members,
            exact: membership_exact,
        };
        if let Err((member, error)) =
            self.finish_initial_window_source_activation(membership, source_activation)
        {
            let runtime = self
                .app
                .as_ref()
                .expect("an active lifecycle retains its Application")
                .runtime();
            if runtime.current_first_restart_reason().is_none() {
                runtime.request_restart_no_unwind(RuntimeRestartReason::UiPlacementWorkFailed);
            }
            return LifecycleInitialWindowBatchOpenOutcome::RecoveryRequired {
                windows: committed_windows,
                values,
                error: LifecycleInitialWindowBatchOpenError::new(
                    member,
                    LifecycleWindowOpenError::Window(error),
                ),
            };
        }

        if committed_recovery
            || self
                .app
                .as_ref()
                .expect("an active lifecycle retains its Application")
                .runtime()
                .current_first_restart_reason()
                .is_some()
        {
            let reason = self
                .app
                .as_ref()
                .expect("an active lifecycle retains its Application")
                .runtime()
                .current_first_restart_reason()
                .unwrap_or_else(|| {
                    self.app
                        .as_ref()
                        .expect("an active lifecycle retains its Application")
                        .request_ui_placement_work_restart_no_unwind()
                });
            LifecycleInitialWindowBatchOpenOutcome::RecoveryRequired {
                windows: committed_windows,
                values,
                error: LifecycleInitialWindowBatchOpenError::new(
                    None,
                    LifecycleWindowOpenError::RuntimeRecovery(reason),
                ),
            }
        } else {
            LifecycleInitialWindowBatchOpenOutcome::Committed {
                windows: committed_windows,
            }
        }
    }

    fn finish_initial_window_source_activation(
        &mut self,
        membership: InitialWindowLifecycleMembership,
        source_activation: InitialWindowSourceActivationHandoff,
    ) -> Result<(), (Option<usize>, WindowPublicationError)> {
        if let Some(index) = membership.members.iter().position(|member| {
            !self
                .windows
                .get(&member.window.platform_window)
                .is_some_and(|window| {
                    window.id == member.window
                        && window.publication
                            == LifecycleWindowPublication::Known(member.publication)
                        && window
                            .root
                            .as_ref()
                            .is_some_and(|root| root.id() == member.root)
                })
        }) {
            return Err((
                Some(index),
                WindowPublicationError::FreshWindowPublicationBatchMismatch,
            ));
        }
        source_activation
            .activate_after_lifecycle_install(
                self.app
                    .as_mut()
                    .expect("an active lifecycle retains its Application"),
                &membership.exact,
            )
            .map_err(|failure: InitialWindowSourceActivationFailure| {
                let (publication, error) = failure.into_parts();
                let member = publication.and_then(|publication| {
                    membership
                        .exact
                        .iter()
                        .position(|(candidate, _, _)| *candidate == publication)
                });
                (member, error)
            })
    }

    fn operation_panic_error(&self) -> LifecycleExtensionOperationError {
        LifecycleExtensionOperationError::RuntimeRecovery(
            self.request_extension_operation_recovery(),
        )
    }

    /// Atomically enroll one host target, logical Window, root Entity, and first publication.
    ///
    /// The publication callback is an owner-crate port, not an author hook. It receives a cloned
    /// root Entity while this lifecycle retains the unique rollback candidate. A reversible
    /// rejection is reported only after the clone is gone, the root value is reclaimed, the
    /// platform binding and scope are removed, and the target acknowledges release.
    #[cfg(test)]
    fn open_initial_window<R, F>(
        &mut self,
        request: LifecycleWindowRequest,
        root: R,
        publish: F,
    ) -> LifecycleWindowOpenOutcome<R, LifecyclePortError>
    where
        R: 'static,
        F: FnOnce(
            &mut P,
            &mut Application,
            &WindowUiAuthority,
            &mut P::WindowTarget,
            LifecycleWindowId,
            Entity<R>,
        ) -> InitialWindowPublication<LifecyclePortError>,
    {
        let mut root = FailClosedTransfer::new(root);
        let platform_window = request.platform_window();
        if let Some(operation) = self.extension_operation.as_ref() {
            return LifecycleWindowOpenOutcome::Rejected {
                value: root.take(),
                error: LifecycleWindowOpenError::Protocol(
                    LifecycleProtocolError::ExtensionOperationPending {
                        extension: operation.extension(),
                    },
                ),
            };
        }
        if let Some(reason) = self
            .app
            .as_ref()
            .expect("an active lifecycle retains its Application")
            .runtime()
            .current_first_restart_reason()
        {
            return LifecycleWindowOpenOutcome::RecoveryRequired {
                window: None,
                value: Some(root.take()),
                error: LifecycleWindowOpenError::RuntimeRecovery(reason),
            };
        }
        if self.windows.contains_key(&platform_window)
            || self.quarantined_targets.contains_key(&platform_window)
        {
            return LifecycleWindowOpenOutcome::Rejected {
                value: root.take(),
                error: LifecycleWindowOpenError::Protocol(
                    LifecycleProtocolError::PlatformWindowAlreadyOpen { platform_window },
                ),
            };
        }
        let admission = catch_unwind(AssertUnwindSafe(|| {
            self.app
                .as_ref()
                .expect("an active lifecycle retains its Application")
                .require_user_dispatch_open()
        }));
        match admission {
            Ok(Ok(())) => {}
            Ok(Err(RuntimeEntryError::RestartPending { reason })) => {
                return LifecycleWindowOpenOutcome::RecoveryRequired {
                    window: None,
                    value: Some(root.take()),
                    error: LifecycleWindowOpenError::RuntimeRecovery(reason),
                };
            }
            Ok(Err(error)) => {
                return LifecycleWindowOpenOutcome::Rejected {
                    value: root.take(),
                    error: LifecycleWindowOpenError::Runtime(error),
                };
            }
            Err(panic) => {
                let reason = self
                    .app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .request_ui_placement_work_restart_no_unwind();
                let _ = crate::task::dispose_panic_payload(panic);
                return LifecycleWindowOpenOutcome::RecoveryRequired {
                    window: None,
                    value: Some(root.take()),
                    error: LifecycleWindowOpenError::RuntimeRecovery(reason),
                };
            }
        }

        let prepared = catch_unwind(AssertUnwindSafe(|| {
            self.port
                .as_mut()
                .expect("an active lifecycle retains its platform port")
                .prepare_window_target(platform_window)
        }));
        let target = match prepared {
            Ok(Ok(target)) => target,
            Ok(Err(error)) => {
                return LifecycleWindowOpenOutcome::Rejected {
                    value: root.take(),
                    error: LifecycleWindowOpenError::TargetPreparation(error),
                };
            }
            Err(panic) => {
                let replaced = self.quarantined_targets.insert(
                    platform_window,
                    QuarantinedWindowTarget::PreparationOutcomeUnknown,
                );
                debug_assert!(replaced.is_none(), "a platform Window identity is unique");
                self.app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .request_ui_placement_work_restart_no_unwind();
                let _ = crate::task::dispose_panic_payload(panic);
                return LifecycleWindowOpenOutcome::RecoveryRequired {
                    window: None,
                    value: Some(root.take()),
                    error: LifecycleWindowOpenError::TargetPreparationPanicked { platform_window },
                };
            }
        };
        let mut target = FailClosedTransfer::new(target);

        let admitted = catch_unwind(AssertUnwindSafe(|| {
            self.port
                .as_mut()
                .expect("an active lifecycle retains its platform port")
                .check_initial_window_target(&mut target)
        }));
        match admitted {
            Ok(Ok(())) => {}
            Ok(Err(error)) if !error.is_fatal() => {
                return self.reject_after_target(
                    root.take(),
                    target.take(),
                    platform_window,
                    LifecycleWindowOpenError::TargetPreparation(error),
                );
            }
            Ok(Err(error)) => {
                self.quarantined_targets.insert(
                    platform_window,
                    QuarantinedWindowTarget::AdmissionFailed {
                        target: target.take(),
                        error,
                    },
                );
                self.app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .request_ui_placement_work_restart_no_unwind();
                return LifecycleWindowOpenOutcome::RecoveryRequired {
                    window: None,
                    value: Some(root.take()),
                    error: LifecycleWindowOpenError::TargetPreparation(error),
                };
            }
            Err(panic) => {
                self.quarantined_targets.insert(
                    platform_window,
                    QuarantinedWindowTarget::OpeningOutcomeUnknown(target.take()),
                );
                self.app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .request_ui_placement_work_restart_no_unwind();
                let _ = crate::task::dispose_panic_payload(panic);
                return LifecycleWindowOpenOutcome::RecoveryRequired {
                    window: None,
                    value: Some(root.take()),
                    error: LifecycleWindowOpenError::TargetPreparationPanicked { platform_window },
                };
            }
        }

        let window = catch_unwind(AssertUnwindSafe(|| {
            self.app
                .as_mut()
                .expect("an active lifecycle retains its Application")
                .create_window_scope(request.scope_key(), request.name(), request.workspace())
        }));
        let window = match window {
            Ok(Ok(window)) => window,
            Ok(Err(error)) => {
                let recovery_required = matches!(
                    error,
                    ScopeError::Runtime(RuntimeEntryError::RestartPending { .. })
                );
                let outcome = self.reject_after_target(
                    root.take(),
                    target.take(),
                    platform_window,
                    LifecycleWindowOpenError::Scope(error),
                );
                return if recovery_required {
                    match outcome {
                        LifecycleWindowOpenOutcome::Rejected { value, error } => {
                            LifecycleWindowOpenOutcome::RecoveryRequired {
                                window: None,
                                value: Some(value),
                                error,
                            }
                        }
                        outcome => outcome,
                    }
                } else {
                    outcome
                };
            }
            Err(panic) => {
                let replaced = self.quarantined_targets.insert(
                    platform_window,
                    QuarantinedWindowTarget::OpeningOutcomeUnknown(target.take()),
                );
                debug_assert!(replaced.is_none(), "a platform Window identity is unique");
                self.app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .request_ui_placement_work_restart_no_unwind();
                let _ = crate::task::dispose_panic_payload(panic);
                return LifecycleWindowOpenOutcome::RecoveryRequired {
                    window: None,
                    value: Some(root.take()),
                    error: LifecycleWindowOpenError::ScopeCreationPanicked { platform_window },
                };
            }
        };
        let id = LifecycleWindowId {
            platform_window,
            scope: window,
        };
        let binding = catch_unwind(AssertUnwindSafe(|| {
            self.app
                .as_mut()
                .expect("an active lifecycle retains its Application")
                .bind_platform_window(platform_window, window)
        }));
        match binding {
            Ok(Ok(())) => {}
            Ok(Err(error)) => {
                return self.reject_after_scope(
                    id,
                    root.take(),
                    target.take(),
                    LifecycleWindowOpenError::Window(error),
                );
            }
            Err(panic) => {
                self.store_recovery_window(id, None, target.take(), None, None);
                self.app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .request_ui_placement_work_restart_no_unwind();
                let _ = crate::task::dispose_panic_payload(panic);
                return LifecycleWindowOpenOutcome::RecoveryRequired {
                    window: Some(id),
                    value: Some(root.take()),
                    error: LifecycleWindowOpenError::WindowBindingPanicked { window },
                };
            }
        }

        let allocated = catch_unwind(AssertUnwindSafe(|| {
            self.app
                .as_mut()
                .expect("an active lifecycle retains its Application")
                .new_lifecycle_root_entity(root.take())
        }));
        let (candidate, candidate_owner) = match allocated {
            Ok(Ok(candidate)) => candidate,
            Ok(Err(rejected)) => {
                let (error, root) = rejected.into_parts();
                if let EntityError::Runtime(RuntimeEntryError::RestartPending { reason }) = error {
                    self.store_recovery_window(id, None, target.take(), None, None);
                    return LifecycleWindowOpenOutcome::RecoveryRequired {
                        window: Some(id),
                        value: Some(root),
                        error: LifecycleWindowOpenError::RootAllocation(EntityError::Runtime(
                            RuntimeEntryError::RestartPending { reason },
                        )),
                    };
                }
                return self.reject_after_enrollment(
                    id,
                    root,
                    target.take(),
                    LifecycleWindowOpenError::RootAllocation(error),
                );
            }
            Err(panic) => {
                self.store_recovery_window(id, None, target.take(), None, None);
                let reason = self
                    .app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .runtime()
                    .request_restart_no_unwind(RuntimeRestartReason::UiPlacementWorkFailed);
                let _ = crate::task::dispose_panic_payload(panic);
                return LifecycleWindowOpenOutcome::RecoveryRequired {
                    window: Some(id),
                    value: None,
                    error: LifecycleWindowOpenError::RootAllocation(EntityError::Runtime(
                        RuntimeEntryError::RestartPending { reason },
                    )),
                };
            }
        };
        let mut candidate = FailClosedTransfer::new(candidate);
        let admitted = catch_unwind(AssertUnwindSafe(|| {
            self.port
                .as_mut()
                .expect("an active lifecycle retains its platform port")
                .check_initial_window_target(&mut target)
        }));
        let publication = match admitted {
            Ok(Ok(())) => catch_unwind(AssertUnwindSafe(|| {
                publish(
                    self.port
                        .as_mut()
                        .expect("an active lifecycle retains its platform port"),
                    self.app
                        .as_mut()
                        .expect("an active lifecycle retains its Application"),
                    self.authority
                        .as_ref()
                        .expect("an active lifecycle retains its UI authority"),
                    &mut target,
                    id,
                    candidate.clone(),
                )
            })),
            Ok(Err(error)) if !error.is_fatal() => {
                Ok(InitialWindowPublication::PrecommitRejected(error))
            }
            Ok(Err(error)) => {
                self.store_recovery_window(
                    id,
                    None,
                    target.take(),
                    Some(candidate.take().erase()),
                    Some(candidate_owner),
                );
                self.app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .request_ui_placement_work_restart_no_unwind();
                return LifecycleWindowOpenOutcome::RecoveryRequired {
                    window: Some(id),
                    value: None,
                    error: LifecycleWindowOpenError::Publication(error),
                };
            }
            Err(panic) => {
                self.store_recovery_window(
                    id,
                    None,
                    target.take(),
                    Some(candidate.take().erase()),
                    Some(candidate_owner),
                );
                self.app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .request_ui_placement_work_restart_no_unwind();
                let _ = crate::task::dispose_panic_payload(panic);
                return LifecycleWindowOpenOutcome::RecoveryRequired {
                    window: Some(id),
                    value: None,
                    error: LifecycleWindowOpenError::PublicationPanicked { window },
                };
            }
        };
        let publication = match publication {
            Ok(publication) => publication,
            Err(panic) => {
                self.store_recovery_window_unknown(
                    id,
                    target.take(),
                    Some(candidate.take().erase()),
                    Some(candidate_owner),
                );
                self.app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .request_ui_placement_work_restart_no_unwind();
                let _ = crate::task::dispose_panic_payload(panic);
                return LifecycleWindowOpenOutcome::RecoveryRequired {
                    window: Some(id),
                    value: None,
                    error: LifecycleWindowOpenError::PublicationPanicked { window },
                };
            }
        };

        match publication {
            InitialWindowPublication::Committed { receipt } => {
                let accepted = catch_unwind(AssertUnwindSafe(|| {
                    self.app
                        .as_ref()
                        .expect("an active lifecycle retains its Application")
                        .accept_initial_window_publication_commit(
                            self.authority
                                .as_ref()
                                .expect("an active lifecycle retains its UI authority"),
                            window,
                            &candidate,
                            receipt,
                        )
                }));
                let publication = match accepted {
                    Ok(Ok(publication)) => publication,
                    Ok(Err(error)) => {
                        self.store_recovery_window_unknown(
                            id,
                            target.take(),
                            Some(candidate.take().erase()),
                            Some(candidate_owner),
                        );
                        self.app
                            .as_ref()
                            .expect("an active lifecycle retains its Application")
                            .request_ui_placement_work_restart_no_unwind();
                        return LifecycleWindowOpenOutcome::RecoveryRequired {
                            window: Some(id),
                            value: None,
                            error: LifecycleWindowOpenError::Window(error),
                        };
                    }
                    Err(panic) => {
                        self.store_recovery_window_unknown(
                            id,
                            target.take(),
                            Some(candidate.take().erase()),
                            Some(candidate_owner),
                        );
                        self.app
                            .as_ref()
                            .expect("an active lifecycle retains its Application")
                            .request_ui_placement_work_restart_no_unwind();
                        let _ = crate::task::dispose_panic_payload(panic);
                        return LifecycleWindowOpenOutcome::RecoveryRequired {
                            window: Some(id),
                            value: None,
                            error: LifecycleWindowOpenError::PublicationPanicked { window },
                        };
                    }
                };
                self.store_recovery_window(
                    id,
                    Some(publication),
                    target.take(),
                    Some(candidate.take().erase()),
                    Some(candidate_owner),
                );
                if let Some(reason) = self
                    .app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .runtime()
                    .current_first_restart_reason()
                {
                    LifecycleWindowOpenOutcome::RecoveryRequired {
                        window: Some(id),
                        value: None,
                        error: LifecycleWindowOpenError::RuntimeRecovery(reason),
                    }
                } else {
                    LifecycleWindowOpenOutcome::Committed { window: id }
                }
            }
            InitialWindowPublication::RecoveryRequired { receipt, error } => {
                let publication = match receipt {
                    Some(receipt) => {
                        match catch_unwind(AssertUnwindSafe(|| {
                            self.app
                                .as_ref()
                                .expect("an active lifecycle retains its Application")
                                .accept_initial_window_publication_commit(
                                    self.authority
                                        .as_ref()
                                        .expect("an active lifecycle retains its UI authority"),
                                    window,
                                    &candidate,
                                    receipt,
                                )
                        })) {
                            Ok(Ok(publication)) => LifecycleWindowPublication::Known(publication),
                            Ok(Err(validation_error)) => {
                                self.store_recovery_window_unknown(
                                    id,
                                    target.take(),
                                    Some(candidate.take().erase()),
                                    Some(candidate_owner),
                                );
                                self.app
                                    .as_ref()
                                    .expect("an active lifecycle retains its Application")
                                    .request_ui_placement_work_restart_no_unwind();
                                return LifecycleWindowOpenOutcome::RecoveryRequired {
                                    window: Some(id),
                                    value: None,
                                    error: LifecycleWindowOpenError::Window(validation_error),
                                };
                            }
                            Err(panic) => {
                                self.store_recovery_window_unknown(
                                    id,
                                    target.take(),
                                    Some(candidate.take().erase()),
                                    Some(candidate_owner),
                                );
                                self.app
                                    .as_ref()
                                    .expect("an active lifecycle retains its Application")
                                    .request_ui_placement_work_restart_no_unwind();
                                let _ = crate::task::dispose_panic_payload(panic);
                                return LifecycleWindowOpenOutcome::RecoveryRequired {
                                    window: Some(id),
                                    value: None,
                                    error: LifecycleWindowOpenError::PublicationPanicked { window },
                                };
                            }
                        }
                    }
                    None => LifecycleWindowPublication::Unknown,
                };
                self.store_recovery_window_with_publication(
                    id,
                    publication,
                    target.take(),
                    Some(candidate.take().erase()),
                    Some(candidate_owner),
                );
                self.app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .request_ui_placement_work_restart_no_unwind();
                LifecycleWindowOpenOutcome::RecoveryRequired {
                    window: Some(id),
                    value: None,
                    error: LifecycleWindowOpenError::Publication(error),
                }
            }
            InitialWindowPublication::PrecommitRejected(error) => {
                let head = catch_unwind(AssertUnwindSafe(|| {
                    self.app
                        .as_ref()
                        .expect("an active lifecycle retains its Application")
                        .window_publication_head(window)
                }));
                let head = match head {
                    Ok(head) => head,
                    Err(panic) => {
                        self.store_recovery_window_unknown(
                            id,
                            target.take(),
                            Some(candidate.take().erase()),
                            Some(candidate_owner),
                        );
                        let reason = self
                            .app
                            .as_ref()
                            .expect("an active lifecycle retains its Application")
                            .request_ui_placement_work_restart_no_unwind();
                        let _ = crate::task::dispose_panic_payload(panic);
                        return LifecycleWindowOpenOutcome::RecoveryRequired {
                            window: Some(id),
                            value: None,
                            error: LifecycleWindowOpenError::RuntimeRecovery(reason),
                        };
                    }
                };
                if let Ok(Some(publication)) = head {
                    self.store_recovery_window(
                        id,
                        Some(publication),
                        target.take(),
                        Some(candidate.take().erase()),
                        Some(candidate_owner),
                    );
                    self.app
                        .as_ref()
                        .expect("an active lifecycle retains its Application")
                        .request_ui_placement_work_restart_no_unwind();
                    return LifecycleWindowOpenOutcome::RecoveryRequired {
                        window: Some(id),
                        value: None,
                        error: LifecycleWindowOpenError::Protocol(
                            LifecycleProtocolError::UnexpectedCommittedHead {
                                window,
                                publication,
                            },
                        ),
                    };
                }
                if head.is_err() {
                    self.store_recovery_window_unknown(
                        id,
                        target.take(),
                        Some(candidate.take().erase()),
                        Some(candidate_owner),
                    );
                    let reason = self
                        .app
                        .as_ref()
                        .expect("an active lifecycle retains its Application")
                        .request_ui_placement_work_restart_no_unwind();
                    return LifecycleWindowOpenOutcome::RecoveryRequired {
                        window: Some(id),
                        value: None,
                        error: LifecycleWindowOpenError::RuntimeRecovery(reason),
                    };
                }
                if let Some(reason) = self
                    .app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .runtime()
                    .current_first_restart_reason()
                {
                    self.store_recovery_window(
                        id,
                        None,
                        target.take(),
                        Some(candidate.take().erase()),
                        Some(candidate_owner),
                    );
                    return LifecycleWindowOpenOutcome::RecoveryRequired {
                        window: Some(id),
                        value: None,
                        error: LifecycleWindowOpenError::RuntimeRecovery(reason),
                    };
                }
                match self
                    .app
                    .as_mut()
                    .expect("an active lifecycle retains its Application")
                    .reclaim_initial_entity(candidate.take())
                {
                    EntityReclaim::Returned(root) => self.reject_after_enrollment(
                        id,
                        root,
                        target.take(),
                        LifecycleWindowOpenError::Publication(error),
                    ),
                    EntityReclaim::RecoveryRequired {
                        value,
                        owner,
                        reason,
                    } => {
                        self.store_recovery_window(id, None, target.take(), None, Some(owner));
                        LifecycleWindowOpenOutcome::RecoveryRequired {
                            window: Some(id),
                            value: Some(value),
                            error: LifecycleWindowOpenError::RuntimeRecovery(reason),
                        }
                    }
                    EntityReclaim::StillOwned {
                        entity,
                        error: reclaim_error,
                    } => {
                        self.store_recovery_window(
                            id,
                            None,
                            target.take(),
                            Some(entity.erase()),
                            Some(candidate_owner),
                        );
                        self.app
                            .as_ref()
                            .expect("an active lifecycle retains its Application")
                            .request_ui_placement_work_restart_no_unwind();
                        LifecycleWindowOpenOutcome::RecoveryRequired {
                            window: Some(id),
                            value: None,
                            error: LifecycleWindowOpenError::RootReclaim {
                                error: reclaim_error.into(),
                                publication: error,
                            },
                        }
                    }
                }
            }
        }
    }

    /// Start one exact lifecycle-owned Window retirement operation.
    ///
    /// A `Pending` operation remains stored in the lifecycle. Call [`Self::poll_window_close`] to
    /// resume that same value; another operation cannot replace it.
    pub fn close_window(
        &mut self,
        id: LifecycleWindowId,
    ) -> LifecycleWindowCloseOutcome<LifecyclePortError> {
        if let Some(operation) = self.extension_operation.as_ref() {
            return LifecycleWindowCloseOutcome::Rejected {
                window: id,
                error: LifecycleWindowCloseError::Protocol(
                    LifecycleProtocolError::ExtensionOperationPending {
                        extension: operation.extension(),
                    },
                ),
            };
        }
        let Some(window) = self.windows.remove(&id.platform_window) else {
            return LifecycleWindowCloseOutcome::Rejected {
                window: id,
                error: LifecycleWindowCloseError::Protocol(LifecycleProtocolError::WindowNotOpen {
                    platform_window: id.platform_window,
                }),
            };
        };
        let mut window = FailClosedTransfer::new(window);
        if window.id != id {
            let actual = window.id.scope;
            self.windows
                .insert(window.id.platform_window, window.take());
            return LifecycleWindowCloseOutcome::Rejected {
                window: id,
                error: LifecycleWindowCloseError::Protocol(
                    LifecycleProtocolError::WindowIdentityMismatch {
                        platform_window: id.platform_window,
                        expected: id.scope,
                        actual,
                    },
                ),
            };
        }
        if window.presentation_pending {
            let fallback = match window.publication {
                LifecycleWindowPublication::Known(publication) => {
                    RuntimeRestartReason::UiWindowPresentationAbandoned {
                        window: id.scope,
                        publication,
                    }
                }
                LifecycleWindowPublication::None | LifecycleWindowPublication::Unknown => {
                    RuntimeRestartReason::UiPlacementWorkFailed
                }
            };
            let reason = self
                .app
                .as_ref()
                .expect("an active lifecycle retains its Application")
                .runtime()
                .request_restart_no_unwind(fallback);
            let error = window
                .first_close_fault
                .get_or_insert_with(|| Rc::new(LifecycleWindowCloseError::RuntimeRecovery(reason)))
                .clone();
            self.windows.insert(id.platform_window, window.take());
            return LifecycleWindowCloseOutcome::RecoveryRequired {
                window: id,
                closed: false,
                error,
            };
        }
        if window.retirement.is_some()
            || window.retirement_recovery
            || window.runtime_retired
            || window.target_release_unknown
        {
            self.windows.insert(id.platform_window, window.take());
            return LifecycleWindowCloseOutcome::Rejected {
                window: id,
                error: LifecycleWindowCloseError::Protocol(
                    LifecycleProtocolError::WindowCloseAlreadyStarted { window: id.scope },
                ),
            };
        }
        let retirement = match self.next_retirement_token() {
            Ok(retirement) => retirement,
            Err(error) => {
                window.retirement_recovery = true;
                let fault = window
                    .first_close_fault
                    .get_or_insert_with(|| Rc::new(LifecycleWindowCloseError::Protocol(error)))
                    .clone();
                self.windows.insert(id.platform_window, window.take());
                self.app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .request_ui_placement_work_restart_no_unwind();
                return LifecycleWindowCloseOutcome::RecoveryRequired {
                    window: id,
                    closed: false,
                    error: fault,
                };
            }
        };
        let publication = window.publication;
        let begun = catch_unwind(AssertUnwindSafe(|| {
            self.port
                .as_mut()
                .expect("an active lifecycle retains its platform port")
                .begin_window_retirement(
                    self.app
                        .as_mut()
                        .expect("an active lifecycle retains its Application"),
                    self.authority
                        .as_ref()
                        .expect("an active lifecycle retains its UI authority"),
                    &mut window.target,
                    &retirement,
                    id,
                    publication,
                )
        }));
        match begun {
            Ok(Ok(())) => {
                window.retirement = Some(retirement);
                self.windows.insert(id.platform_window, window.take());
            }
            Ok(Err(error)) => {
                window.retirement_recovery = true;
                let fault = window
                    .first_close_fault
                    .get_or_insert_with(|| Rc::new(LifecycleWindowCloseError::Retirement(error)))
                    .clone();
                self.windows.insert(id.platform_window, window.take());
                self.app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .request_ui_placement_work_restart_no_unwind();
                return LifecycleWindowCloseOutcome::RecoveryRequired {
                    window: id,
                    closed: false,
                    error: fault,
                };
            }
            Err(panic) => {
                window.retirement_recovery = true;
                let fault = window
                    .first_close_fault
                    .get_or_insert_with(|| {
                        Rc::new(LifecycleWindowCloseError::RetirementPanicked { window: id.scope })
                    })
                    .clone();
                self.windows.insert(id.platform_window, window.take());
                self.app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .runtime()
                    .request_restart_no_unwind(RuntimeRestartReason::UiWindowShutdownPanicked {
                        window: id.scope,
                    });
                let _ = crate::task::dispose_panic_payload(panic);
                return LifecycleWindowCloseOutcome::RecoveryRequired {
                    window: id,
                    closed: false,
                    error: fault,
                };
            }
        }
        self.poll_window_close(id)
    }

    /// Resume the exact retirement operation previously installed by [`Self::close_window`].
    pub fn poll_window_close(
        &mut self,
        id: LifecycleWindowId,
    ) -> LifecycleWindowCloseOutcome<LifecyclePortError> {
        let Some(window) = self.windows.remove(&id.platform_window) else {
            return LifecycleWindowCloseOutcome::Rejected {
                window: id,
                error: LifecycleWindowCloseError::Protocol(LifecycleProtocolError::WindowNotOpen {
                    platform_window: id.platform_window,
                }),
            };
        };
        let mut window = FailClosedTransfer::new(window);
        if window.id != id {
            let actual = window.id.scope;
            self.windows
                .insert(window.id.platform_window, window.take());
            return LifecycleWindowCloseOutcome::Rejected {
                window: id,
                error: LifecycleWindowCloseError::Protocol(
                    LifecycleProtocolError::WindowIdentityMismatch {
                        platform_window: id.platform_window,
                        expected: id.scope,
                        actual,
                    },
                ),
            };
        }

        if window.presentation_pending {
            let fallback = match window.publication {
                LifecycleWindowPublication::Known(publication) => {
                    RuntimeRestartReason::UiWindowPresentationAbandoned {
                        window: id.scope,
                        publication,
                    }
                }
                LifecycleWindowPublication::None | LifecycleWindowPublication::Unknown => {
                    RuntimeRestartReason::UiPlacementWorkFailed
                }
            };
            let reason = self
                .app
                .as_ref()
                .expect("an active lifecycle retains its Application")
                .runtime()
                .request_restart_no_unwind(fallback);
            let error = window
                .first_close_fault
                .get_or_insert_with(|| Rc::new(LifecycleWindowCloseError::RuntimeRecovery(reason)))
                .clone();
            self.windows.insert(id.platform_window, window.take());
            return LifecycleWindowCloseOutcome::RecoveryRequired {
                window: id,
                closed: false,
                error,
            };
        }

        if window.retirement_recovery || window.close_progress_blocked {
            let error = window.first_close_fault.clone().unwrap_or_else(|| {
                Rc::new(LifecycleWindowCloseError::RuntimeRecovery(
                    self.app
                        .as_ref()
                        .expect("an active lifecycle retains its Application")
                        .runtime()
                        .current_first_restart_reason()
                        .unwrap_or(RuntimeRestartReason::UiWindowShutdownPanicked {
                            window: id.scope,
                        }),
                ))
            });
            self.windows.insert(id.platform_window, window.take());
            return LifecycleWindowCloseOutcome::RecoveryRequired {
                window: id,
                closed: false,
                error,
            };
        }

        if !window.runtime_retired {
            let Some(retirement_token) = window.retirement.take() else {
                self.windows.insert(id.platform_window, window.take());
                return LifecycleWindowCloseOutcome::Rejected {
                    window: id,
                    error: LifecycleWindowCloseError::Protocol(
                        LifecycleProtocolError::WindowCloseNotStarted { window: id.scope },
                    ),
                };
            };
            let mut retirement_token = FailClosedTransfer::new(retirement_token);
            let publication = window.publication;
            let retirement_result = catch_unwind(AssertUnwindSafe(|| {
                self.port
                    .as_mut()
                    .expect("an active lifecycle retains its platform port")
                    .poll_window_retirement(
                        self.app
                            .as_mut()
                            .expect("an active lifecycle retains its Application"),
                        self.authority
                            .as_ref()
                            .expect("an active lifecycle retains its UI authority"),
                        &mut window.target,
                        &retirement_token,
                        id,
                        publication,
                    )
            }));
            let retirement = match retirement_result {
                Ok(retirement) => retirement,
                Err(panic) => {
                    window.retirement = Some(retirement_token.take());
                    window.retirement_recovery = true;
                    let fault = window
                        .first_close_fault
                        .get_or_insert_with(|| {
                            Rc::new(LifecycleWindowCloseError::RetirementPanicked {
                                window: id.scope,
                            })
                        })
                        .clone();
                    self.windows.insert(id.platform_window, window.take());
                    self.app
                        .as_ref()
                        .expect("an active lifecycle retains its Application")
                        .runtime()
                        .request_restart_no_unwind(
                            RuntimeRestartReason::UiWindowShutdownPanicked { window: id.scope },
                        );
                    let _ = crate::task::dispose_panic_payload(panic);
                    return LifecycleWindowCloseOutcome::RecoveryRequired {
                        window: id,
                        closed: false,
                        error: fault,
                    };
                }
            };

            match retirement {
                LifecycleWindowRetirement::Pending => {
                    window.retirement = Some(retirement_token.take());
                    let recovery = self
                        .app
                        .as_ref()
                        .expect("an active lifecycle retains its Application")
                        .runtime()
                        .current_first_restart_reason()
                        .map(|reason| {
                            window
                                .first_close_fault
                                .get_or_insert_with(|| {
                                    Rc::new(LifecycleWindowCloseError::RuntimeRecovery(reason))
                                })
                                .clone()
                        });
                    self.windows.insert(id.platform_window, window.take());
                    return match recovery {
                        Some(error) => LifecycleWindowCloseOutcome::RecoveryRequired {
                            window: id,
                            closed: false,
                            error,
                        },
                        None => LifecycleWindowCloseOutcome::Pending { window: id },
                    };
                }
                LifecycleWindowRetirement::RecoveryRequired(error) => {
                    window.retirement = Some(retirement_token.take());
                    window.retirement_recovery = true;
                    let fault = window
                        .first_close_fault
                        .get_or_insert_with(|| {
                            Rc::new(LifecycleWindowCloseError::Retirement(error))
                        })
                        .clone();
                    self.windows.insert(id.platform_window, window.take());
                    self.app
                        .as_ref()
                        .expect("an active lifecycle retains its Application")
                        .request_ui_placement_work_restart_no_unwind();
                    return LifecycleWindowCloseOutcome::RecoveryRequired {
                        window: id,
                        closed: false,
                        error: fault,
                    };
                }
                LifecycleWindowRetirement::Retired { recovery_required } => {
                    let _ = retirement_token.take();
                    if recovery_required
                        && self
                            .app
                            .as_ref()
                            .expect("an active lifecycle retains its Application")
                            .runtime()
                            .current_first_restart_reason()
                            .is_none()
                    {
                        let reason = self
                            .app
                            .as_ref()
                            .expect("an active lifecycle retains its Application")
                            .request_ui_placement_work_restart_no_unwind();
                        window.first_close_fault.get_or_insert_with(|| {
                            Rc::new(LifecycleWindowCloseError::RuntimeRecovery(reason))
                        });
                    }
                }
            }

            let validation = catch_unwind(AssertUnwindSafe(|| {
                self.app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .validate_window_lifecycle_retired(
                        self.authority
                            .as_ref()
                            .expect("an active lifecycle retains its UI authority"),
                        id.platform_window,
                        id.scope,
                    )
            }));
            match validation {
                Ok(Ok(())) => {}
                Ok(Err(error)) => {
                    window.retirement_recovery = true;
                    let fault = window
                        .first_close_fault
                        .get_or_insert_with(|| Rc::new(LifecycleWindowCloseError::Window(error)))
                        .clone();
                    self.windows.insert(id.platform_window, window.take());
                    self.app
                        .as_ref()
                        .expect("an active lifecycle retains its Application")
                        .request_ui_placement_work_restart_no_unwind();
                    return LifecycleWindowCloseOutcome::RecoveryRequired {
                        window: id,
                        closed: false,
                        error: fault,
                    };
                }
                Err(panic) => {
                    window.retirement_recovery = true;
                    let fault = window
                        .first_close_fault
                        .get_or_insert_with(|| {
                            Rc::new(LifecycleWindowCloseError::RetirementPanicked {
                                window: id.scope,
                            })
                        })
                        .clone();
                    self.windows.insert(id.platform_window, window.take());
                    self.app
                        .as_ref()
                        .expect("an active lifecycle retains its Application")
                        .runtime()
                        .request_restart_no_unwind(
                            RuntimeRestartReason::UiWindowShutdownPanicked { window: id.scope },
                        );
                    let _ = crate::task::dispose_panic_payload(panic);
                    return LifecycleWindowCloseOutcome::RecoveryRequired {
                        window: id,
                        closed: false,
                        error: fault,
                    };
                }
            }
            window.publication = LifecycleWindowPublication::None;
            window.runtime_retired = true;
        }

        if window.target_release_unknown {
            let error = window.first_close_fault.clone().unwrap_or_else(|| {
                Rc::new(LifecycleWindowCloseError::TargetReleasePanicked { window: id.scope })
            });
            self.windows.insert(id.platform_window, window.take());
            return LifecycleWindowCloseOutcome::RecoveryRequired {
                window: id,
                closed: false,
                error,
            };
        }

        if window.root.is_some() && window.root_owner.is_none() {
            window.close_progress_blocked = true;
            let fault = window
                .first_close_fault
                .get_or_insert_with(|| {
                    Rc::new(LifecycleWindowCloseError::Protocol(
                        LifecycleProtocolError::MissingRootOwner { window: id.scope },
                    ))
                })
                .clone();
            self.windows.insert(id.platform_window, window.take());
            self.app
                .as_ref()
                .expect("an active lifecycle retains its Application")
                .request_ui_placement_work_restart_no_unwind();
            return LifecycleWindowCloseOutcome::RecoveryRequired {
                window: id,
                closed: false,
                error: fault,
            };
        }

        if let Some(root) = window.root.take()
            && let Err(panic) = catch_unwind(AssertUnwindSafe(|| drop(root)))
        {
            self.app
                .as_ref()
                .expect("an active lifecycle retains its Application")
                .runtime()
                .request_restart_no_unwind(RuntimeRestartReason::UiWindowShutdownPanicked {
                    window: id.scope,
                });
            let _ = crate::task::dispose_panic_payload(panic);
            window.first_close_fault.get_or_insert_with(|| {
                Rc::new(LifecycleWindowCloseError::RootReleasePanicked { window: id.scope })
            });
        }

        if let Some(owner) = window.root_owner {
            let retired = catch_unwind(AssertUnwindSafe(|| {
                self.app
                    .as_mut()
                    .expect("an active lifecycle retains its Application")
                    .poll_lifecycle_entity_owner_retirement(owner)
            }));
            match retired {
                Ok(Ok(true)) => window.root_owner = None,
                Ok(Ok(false)) => {
                    let recovery = window.first_close_fault.clone().or_else(|| {
                        self.app
                            .as_ref()
                            .expect("an active lifecycle retains its Application")
                            .runtime()
                            .current_first_restart_reason()
                            .map(|reason| {
                                Rc::new(LifecycleWindowCloseError::RuntimeRecovery(reason))
                            })
                    });
                    if let Some(error) = &recovery {
                        window
                            .first_close_fault
                            .get_or_insert_with(|| Rc::clone(error));
                    }
                    self.windows.insert(id.platform_window, window.take());
                    return match recovery {
                        Some(error) => LifecycleWindowCloseOutcome::RecoveryRequired {
                            window: id,
                            closed: false,
                            error,
                        },
                        None => LifecycleWindowCloseOutcome::Pending { window: id },
                    };
                }
                Ok(Err(error)) => {
                    window.close_progress_blocked = true;
                    let fault = window
                        .first_close_fault
                        .get_or_insert_with(|| {
                            Rc::new(LifecycleWindowCloseError::RootRetirement(error))
                        })
                        .clone();
                    self.windows.insert(id.platform_window, window.take());
                    self.app
                        .as_ref()
                        .expect("an active lifecycle retains its Application")
                        .runtime()
                        .request_restart_no_unwind(RuntimeRestartReason::AsyncWorkAccounting {
                            owner,
                        });
                    return LifecycleWindowCloseOutcome::RecoveryRequired {
                        window: id,
                        closed: false,
                        error: fault,
                    };
                }
                Err(panic) => {
                    window.close_progress_blocked = true;
                    let fault = window
                        .first_close_fault
                        .get_or_insert_with(|| {
                            Rc::new(LifecycleWindowCloseError::RootReleasePanicked {
                                window: id.scope,
                            })
                        })
                        .clone();
                    self.windows.insert(id.platform_window, window.take());
                    self.app
                        .as_ref()
                        .expect("an active lifecycle retains its Application")
                        .runtime()
                        .request_restart_no_unwind(RuntimeRestartReason::AsyncWorkAccounting {
                            owner,
                        });
                    let _ = crate::task::dispose_panic_payload(panic);
                    return LifecycleWindowCloseOutcome::RecoveryRequired {
                        window: id,
                        closed: false,
                        error: fault,
                    };
                }
            }
        }

        let target_release = catch_unwind(AssertUnwindSafe(|| {
            self.port
                .as_mut()
                .expect("an active lifecycle retains its platform port")
                .release_window_target(&mut window.target)
        }));
        match target_release {
            Ok(Ok(())) => {}
            Ok(Err(error)) => {
                let error = window
                    .first_close_fault
                    .get_or_insert_with(|| Rc::new(LifecycleWindowCloseError::TargetRelease(error)))
                    .clone();
                self.windows.insert(id.platform_window, window.take());
                self.app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .request_ui_placement_work_restart_no_unwind();
                return LifecycleWindowCloseOutcome::RecoveryRequired {
                    window: id,
                    closed: false,
                    error,
                };
            }
            Err(panic) => {
                window.target_release_unknown = true;
                window.first_close_fault.get_or_insert_with(|| {
                    Rc::new(LifecycleWindowCloseError::TargetReleasePanicked { window: id.scope })
                });
                let error = window
                    .first_close_fault
                    .clone()
                    .expect("a target release panic records a close fault");
                self.windows.insert(id.platform_window, window.take());
                self.app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .runtime()
                    .request_restart_no_unwind(RuntimeRestartReason::UiWindowShutdownPanicked {
                        window: id.scope,
                    });
                let _ = crate::task::dispose_panic_payload(panic);
                return LifecycleWindowCloseOutcome::RecoveryRequired {
                    window: id,
                    closed: false,
                    error,
                };
            }
        }

        let first_close_fault = window.first_close_fault.clone();
        if let Err(panic) = catch_unwind(AssertUnwindSafe(|| drop(window.take()))) {
            self.app
                .as_ref()
                .expect("an active lifecycle retains its Application")
                .runtime()
                .request_restart_no_unwind(RuntimeRestartReason::UiWindowShutdownPanicked {
                    window: id.scope,
                });
            let _ = crate::task::dispose_panic_payload(panic);
            return LifecycleWindowCloseOutcome::RecoveryRequired {
                window: id,
                closed: true,
                error: first_close_fault.unwrap_or_else(|| {
                    Rc::new(LifecycleWindowCloseError::TargetReleasePanicked { window: id.scope })
                }),
            };
        }
        if let Some(error) = first_close_fault {
            return LifecycleWindowCloseOutcome::RecoveryRequired {
                window: id,
                closed: true,
                error,
            };
        }
        match self
            .app
            .as_ref()
            .expect("an active lifecycle retains its Application")
            .runtime()
            .current_first_restart_reason()
        {
            Some(reason) => LifecycleWindowCloseOutcome::RecoveryRequired {
                window: id,
                closed: true,
                error: Rc::new(LifecycleWindowCloseError::RuntimeRecovery(reason)),
            },
            None => LifecycleWindowCloseOutcome::Closed { window: id },
        }
    }

    #[cfg(test)]
    fn reject_after_enrollment<R>(
        &mut self,
        id: LifecycleWindowId,
        root: R,
        target: P::WindowTarget,
        error: LifecycleWindowOpenError<LifecyclePortError>,
    ) -> LifecycleWindowOpenOutcome<R, LifecyclePortError> {
        let mut root = FailClosedTransfer::new(root);
        let mut target = FailClosedTransfer::new(target);
        let rollback = catch_unwind(AssertUnwindSafe(|| {
            self.app
                .as_mut()
                .expect("an active lifecycle retains its Application")
                .rollback_uncommitted_window_lifecycle_enrollment(
                    self.authority
                        .as_ref()
                        .expect("an active lifecycle retains its UI authority"),
                    id.platform_window,
                    id.scope,
                )
        }));
        match rollback {
            Ok(Ok(())) => {
                self.reject_after_target(root.take(), target.take(), id.platform_window, error)
            }
            Ok(Err(rollback_error)) => {
                self.store_recovery_window(id, None, target.take(), None, None);
                self.app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .request_ui_placement_work_restart_no_unwind();
                LifecycleWindowOpenOutcome::RecoveryRequired {
                    window: Some(id),
                    value: Some(root.take()),
                    error: LifecycleWindowOpenError::Window(rollback_error),
                }
            }
            Err(panic) => {
                self.store_recovery_window(id, None, target.take(), None, None);
                self.app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .runtime()
                    .request_restart_no_unwind(RuntimeRestartReason::UiWindowShutdownPanicked {
                        window: id.scope,
                    });
                let _ = crate::task::dispose_panic_payload(panic);
                LifecycleWindowOpenOutcome::RecoveryRequired {
                    window: Some(id),
                    value: Some(root.take()),
                    error: LifecycleWindowOpenError::Window(
                        WindowPublicationError::UiWindowRetirementFailed { window: id.scope },
                    ),
                }
            }
        }
    }

    #[cfg(test)]
    fn reject_after_scope<R>(
        &mut self,
        id: LifecycleWindowId,
        root: R,
        target: P::WindowTarget,
        error: LifecycleWindowOpenError<LifecyclePortError>,
    ) -> LifecycleWindowOpenOutcome<R, LifecyclePortError> {
        let mut root = FailClosedTransfer::new(root);
        let mut target = FailClosedTransfer::new(target);
        let rollback = catch_unwind(AssertUnwindSafe(|| {
            self.app
                .as_mut()
                .expect("an active lifecycle retains its Application")
                .close_window_scope(id.scope)
        }));
        match rollback {
            Ok(Ok(())) => {
                self.reject_after_target(root.take(), target.take(), id.platform_window, error)
            }
            Ok(Err(rollback_error)) => {
                self.store_recovery_window(id, None, target.take(), None, None);
                self.app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .request_ui_placement_work_restart_no_unwind();
                LifecycleWindowOpenOutcome::RecoveryRequired {
                    window: Some(id),
                    value: Some(root.take()),
                    error: LifecycleWindowOpenError::Window(WindowPublicationError::Resource(
                        rollback_error,
                    )),
                }
            }
            Err(panic) => {
                self.store_recovery_window(id, None, target.take(), None, None);
                self.app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .runtime()
                    .request_restart_no_unwind(RuntimeRestartReason::UiWindowShutdownPanicked {
                        window: id.scope,
                    });
                let _ = crate::task::dispose_panic_payload(panic);
                LifecycleWindowOpenOutcome::RecoveryRequired {
                    window: Some(id),
                    value: Some(root.take()),
                    error: LifecycleWindowOpenError::Window(
                        WindowPublicationError::UiWindowRetirementFailed { window: id.scope },
                    ),
                }
            }
        }
    }

    #[cfg(test)]
    fn reject_after_target<R>(
        &mut self,
        root: R,
        target: P::WindowTarget,
        platform_window: AppWindowId,
        error: LifecycleWindowOpenError<LifecyclePortError>,
    ) -> LifecycleWindowOpenOutcome<R, LifecyclePortError> {
        let mut root = FailClosedTransfer::new(root);
        let mut target = FailClosedTransfer::new(target);
        let release = catch_unwind(AssertUnwindSafe(|| {
            self.port
                .as_mut()
                .expect("an active lifecycle retains its platform port")
                .release_window_target(&mut target)
        }));
        match release {
            Ok(Ok(())) => {
                if self.dispose_released_target(
                    target.take(),
                    RuntimeRestartReason::UiPlacementWorkFailed,
                ) {
                    LifecycleWindowOpenOutcome::Rejected {
                        value: root.take(),
                        error,
                    }
                } else {
                    LifecycleWindowOpenOutcome::RecoveryRequired {
                        window: None,
                        value: Some(root.take()),
                        error: LifecycleWindowOpenError::TargetReleasePanicked { platform_window },
                    }
                }
            }
            Ok(Err(release_error)) => {
                let replaced = self.quarantined_targets.insert(
                    platform_window,
                    QuarantinedWindowTarget::Retryable(target.take()),
                );
                debug_assert!(replaced.is_none(), "a platform Window identity is unique");
                self.app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .request_ui_placement_work_restart_no_unwind();
                LifecycleWindowOpenOutcome::RecoveryRequired {
                    window: None,
                    value: Some(root.take()),
                    error: LifecycleWindowOpenError::TargetRelease(release_error),
                }
            }
            Err(panic) => {
                let replaced = self.quarantined_targets.insert(
                    platform_window,
                    QuarantinedWindowTarget::ReleaseOutcomeUnknown(target.take()),
                );
                debug_assert!(replaced.is_none(), "a platform Window identity is unique");
                self.app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .request_ui_placement_work_restart_no_unwind();
                let _ = crate::task::dispose_panic_payload(panic);
                LifecycleWindowOpenOutcome::RecoveryRequired {
                    window: None,
                    value: Some(root.take()),
                    error: LifecycleWindowOpenError::TargetReleasePanicked { platform_window },
                }
            }
        }
    }

    /// Retry release of one exact target quarantined before a logical Window became owned.
    pub fn retry_quarantined_target_release(
        &mut self,
        platform_window: AppWindowId,
    ) -> LifecycleTargetReleaseOutcome<LifecyclePortError> {
        let Some(target) = self.quarantined_targets.remove(&platform_window) else {
            return LifecycleTargetReleaseOutcome::NotQuarantined { platform_window };
        };
        let target = match target {
            QuarantinedWindowTarget::AdmissionFailed { target, error } => {
                self.quarantined_targets.insert(
                    platform_window,
                    QuarantinedWindowTarget::AdmissionFailed { target, error },
                );
                return LifecycleTargetReleaseOutcome::RecoveryRequired {
                    platform_window,
                    error: LifecycleTargetReleaseError::Admission(error),
                };
            }
            QuarantinedWindowTarget::PreparationOutcomeUnknown => {
                self.quarantined_targets.insert(
                    platform_window,
                    QuarantinedWindowTarget::PreparationOutcomeUnknown,
                );
                return LifecycleTargetReleaseOutcome::RecoveryRequired {
                    platform_window,
                    error: LifecycleTargetReleaseError::PreparationPanicked { platform_window },
                };
            }
            QuarantinedWindowTarget::OpeningOutcomeUnknown(target) => {
                self.quarantined_targets.insert(
                    platform_window,
                    QuarantinedWindowTarget::OpeningOutcomeUnknown(target),
                );
                return LifecycleTargetReleaseOutcome::RecoveryRequired {
                    platform_window,
                    error: LifecycleTargetReleaseError::OpeningPanicked { platform_window },
                };
            }
            QuarantinedWindowTarget::ReleaseOutcomeUnknown(target) => {
                self.quarantined_targets.insert(
                    platform_window,
                    QuarantinedWindowTarget::ReleaseOutcomeUnknown(target),
                );
                return LifecycleTargetReleaseOutcome::RecoveryRequired {
                    platform_window,
                    error: LifecycleTargetReleaseError::ReleasePanicked { platform_window },
                };
            }
            QuarantinedWindowTarget::Retryable(target) => target,
        };
        let mut target = FailClosedTransfer::new(target);
        let release = catch_unwind(AssertUnwindSafe(|| {
            self.port
                .as_mut()
                .expect("an active lifecycle retains its platform port")
                .release_window_target(&mut target)
        }));
        match release {
            Ok(Ok(())) => {
                let dropped = self.dispose_released_target(
                    target.take(),
                    RuntimeRestartReason::UiPlacementWorkFailed,
                );
                LifecycleTargetReleaseOutcome::Released {
                    platform_window,
                    recovery_required: !dropped
                        || self
                            .app
                            .as_ref()
                            .expect("an active lifecycle retains its Application")
                            .runtime()
                            .current_first_restart_reason()
                            .is_some(),
                }
            }
            Ok(Err(error)) => {
                self.quarantined_targets.insert(
                    platform_window,
                    QuarantinedWindowTarget::Retryable(target.take()),
                );
                self.app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .request_ui_placement_work_restart_no_unwind();
                LifecycleTargetReleaseOutcome::RecoveryRequired {
                    platform_window,
                    error: LifecycleTargetReleaseError::Release(error),
                }
            }
            Err(panic) => {
                self.quarantined_targets.insert(
                    platform_window,
                    QuarantinedWindowTarget::ReleaseOutcomeUnknown(target.take()),
                );
                self.app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .request_ui_placement_work_restart_no_unwind();
                let _ = crate::task::dispose_panic_payload(panic);
                LifecycleTargetReleaseOutcome::RecoveryRequired {
                    platform_window,
                    error: LifecycleTargetReleaseError::ReleasePanicked { platform_window },
                }
            }
        }
    }

    fn dispose_released_target(
        &self,
        target: P::WindowTarget,
        restart_reason: RuntimeRestartReason,
    ) -> bool {
        match catch_unwind(AssertUnwindSafe(|| drop(target))) {
            Ok(()) => true,
            Err(panic) => {
                self.app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .runtime()
                    .request_restart_no_unwind(restart_reason);
                let _ = crate::task::dispose_panic_payload(panic);
                false
            }
        }
    }

    fn next_retirement_token(
        &mut self,
    ) -> Result<LifecycleWindowRetirementToken, LifecycleProtocolError> {
        let raw = self.next_retirement_token;
        self.next_retirement_token = raw
            .checked_add(1)
            .ok_or(LifecycleProtocolError::RetirementTokenOverflow)?;
        Ok(LifecycleWindowRetirementToken::new(raw))
    }

    fn store_recovery_window(
        &mut self,
        id: LifecycleWindowId,
        publication: Option<WindowPublicationId>,
        target: P::WindowTarget,
        root: Option<Entity<()>>,
        root_owner: Option<OwnerId>,
    ) {
        self.store_recovery_window_with_publication(
            id,
            publication.map_or(
                LifecycleWindowPublication::None,
                LifecycleWindowPublication::Known,
            ),
            target,
            root,
            root_owner,
        );
    }

    fn store_recovery_window_unknown(
        &mut self,
        id: LifecycleWindowId,
        target: P::WindowTarget,
        root: Option<Entity<()>>,
        root_owner: Option<OwnerId>,
    ) {
        self.store_recovery_window_with_publication(
            id,
            LifecycleWindowPublication::Unknown,
            target,
            root,
            root_owner,
        );
    }

    fn store_recovery_window_with_publication(
        &mut self,
        id: LifecycleWindowId,
        publication: LifecycleWindowPublication,
        target: P::WindowTarget,
        root: Option<Entity<()>>,
        root_owner: Option<OwnerId>,
    ) {
        let replaced = self.windows.insert(
            id.platform_window,
            LifecycleWindow {
                id,
                publication,
                target,
                root,
                root_owner,
                runtime_retired: false,
                retirement: None,
                retirement_recovery: false,
                close_progress_blocked: false,
                target_release_unknown: false,
                presentation_pending: false,
                first_close_fault: None,
            },
        );
        debug_assert!(replaced.is_none(), "a lifecycle Window identity is unique");
    }

    #[cfg(test)]
    fn app(&self) -> &Application {
        self.app
            .as_ref()
            .expect("an active lifecycle retains its Application")
    }

    #[cfg(test)]
    fn app_mut(&mut self) -> &mut Application {
        self.app
            .as_mut()
            .expect("an active lifecycle retains its Application")
    }

    #[cfg(test)]
    fn expire_extension_operation_now_for_test(&mut self) {
        let mut operation = self
            .extension_operation
            .take()
            .expect("the lifecycle retains one pending Extension operation");
        self.app_mut()
            .expire_extension_transaction_now_for_test(operation.transaction_mut());
        self.extension_operation = Some(operation);
    }

    #[cfg(test)]
    fn port(&self) -> &P {
        self.port
            .as_ref()
            .expect("an active lifecycle retains its platform port")
    }

    #[cfg(test)]
    fn port_mut(&mut self) -> &mut P {
        self.port
            .as_mut()
            .expect("an active lifecycle retains its platform port")
    }

    #[cfg(test)]
    fn window(&self, platform_window: AppWindowId) -> Option<&LifecycleWindow<P>> {
        self.windows.get(&platform_window)
    }
}

impl<P: ApplicationLifecycleInputPort> ApplicationLifecycle<P> {
    /// Enqueue one origin-bearing platform completion in the host-owned port.
    #[doc(hidden)]
    pub fn enqueue_platform_completion(
        &mut self,
        completion: PlatformCompletion,
    ) -> Result<(), PlatformCompletion> {
        self.port
            .as_mut()
            .expect("an active lifecycle retains its platform port")
            .enqueue_platform_completion(completion)
    }

    /// Drain host-owned platform completions through the runtime's exact origin boundary.
    ///
    /// The port retains the queue and decides whether returned rejections should be retried. This
    /// method only coordinates the one-turn borrow of the lifecycle's Application and port; it
    /// never exposes either value to the public authoring facade.
    #[doc(hidden)]
    pub fn drain_platform_completions<F>(
        &mut self,
        budget: usize,
        dispatch: F,
    ) -> PlatformCompletionDrainReport
    where
        F: FnMut(&mut Application, CodeOrigin, AppWindowId, PlatformCompletionPayload),
    {
        let Self { port, app, .. } = self;
        port.as_mut()
            .expect("an active lifecycle retains its platform port")
            .drain_platform_completions(
                app.as_mut()
                    .expect("an active lifecycle retains its Application"),
                budget,
                dispatch,
            )
    }

    /// Rebuild every Window whose current View placements were invalidated since the last frame.
    ///
    /// Multiple placements in one publication share one deterministic port call, but their exact
    /// current placement IDs remain in the borrowed [`LifecycleWindowInvalidationBatch`]. A
    /// reversible pre-commit rejection restores the original invalidation entries for exact retry;
    /// a failed port call that changed its head, runtime recovery, or panic preserves the actual
    /// committed head and returns a recovery disposition instead of pretending the frame rolled
    /// back. The current UI adapter still rebuilds the Window shell; a later U9c slice may consume
    /// this same batch through a detached placement patch.
    #[doc(hidden)]
    pub fn republish_invalidated_windows(&mut self) -> LifecycleWindowFrameOutcome {
        self.republish_invalidated_windows_inner(None)
    }

    /// Rebuild only one exact lifecycle Window while leaving every sibling invalidation queued.
    #[doc(hidden)]
    pub fn republish_invalidated_window(
        &mut self,
        window: LifecycleWindowId,
    ) -> LifecycleWindowFrameOutcome {
        self.republish_invalidated_windows_inner(Some(window))
    }

    fn republish_invalidated_windows_inner(
        &mut self,
        exact_window: Option<LifecycleWindowId>,
    ) -> LifecycleWindowFrameOutcome {
        let _recovery_activity = match self
            .app
            .as_ref()
            .expect("an active lifecycle retains its Application")
            .begin_recovery_activity(RecoveryActivityKind::Render)
        {
            Ok(activity) => activity,
            Err(_) => {
                return LifecycleWindowFrameOutcome::RecoveryRequired {
                    window: exact_window,
                    published: 0,
                };
            }
        };
        if self
            .app
            .as_ref()
            .expect("an active lifecycle retains its Application")
            .runtime()
            .current_first_restart_reason()
            .is_some()
        {
            return LifecycleWindowFrameOutcome::RecoveryRequired {
                window: exact_window,
                published: 0,
            };
        }

        if let Some(id) = exact_window {
            let live = self.windows.get(&id.platform_window).is_some_and(|window| {
                window.id == id
                    && !window.runtime_retired
                    && window.retirement.is_none()
                    && !window.retirement_recovery
                    && !window.close_progress_blocked
                    && !window.target_release_unknown
                    && !window.presentation_pending
            });
            if !live {
                return LifecycleWindowFrameOutcome::Rejected {
                    window: id,
                    published: 0,
                };
            }
        }

        let invalidated = catch_unwind(AssertUnwindSafe(|| {
            let app = self
                .app
                .as_mut()
                .expect("an active lifecycle retains its Application");
            match exact_window {
                Some(window) => app.try_take_invalidated_view_placements_for_window(window.scope),
                None => Ok(app.take_invalidated_view_placements()),
            }
        }));
        let invalidated = match invalidated {
            Ok(Ok(invalidated)) => invalidated,
            Ok(Err(())) => {
                self.app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .request_ui_placement_work_restart_no_unwind();
                return LifecycleWindowFrameOutcome::RecoveryRequired {
                    window: exact_window,
                    published: 0,
                };
            }
            Err(panic) => {
                self.app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .request_ui_placement_work_restart_no_unwind();
                let _ = crate::task::dispose_panic_payload(panic);
                return LifecycleWindowFrameOutcome::RecoveryRequired {
                    window: exact_window,
                    published: 0,
                };
            }
        };
        let mut live_invalidated = Vec::new();
        if live_invalidated.try_reserve(invalidated.len()).is_err() {
            self.app
                .as_ref()
                .expect("an active lifecycle retains its Application")
                .request_ui_placement_work_restart_no_unwind();
            return LifecycleWindowFrameOutcome::RecoveryRequired {
                window: exact_window,
                published: 0,
            };
        }
        for entry in invalidated {
            let is_live = catch_unwind(AssertUnwindSafe(|| {
                self.app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .current_view_placement_is_live_for_ui(
                        entry.publication_id(),
                        entry.placement_id(),
                    )
            }));
            match is_live {
                Ok(true) => live_invalidated.push(entry),
                Ok(false) => {}
                Err(panic) => {
                    self.app
                        .as_ref()
                        .expect("an active lifecycle retains its Application")
                        .request_ui_placement_work_restart_no_unwind();
                    let _ = crate::task::dispose_panic_payload(panic);
                    return LifecycleWindowFrameOutcome::RecoveryRequired {
                        window: exact_window,
                        published: 0,
                    };
                }
            }
        }
        let invalidated = live_invalidated;
        if invalidated.is_empty() {
            return LifecycleWindowFrameOutcome::Idle;
        }

        let mut candidates: Vec<LifecycleWindowRepublishCandidate> = Vec::new();
        if candidates.try_reserve(invalidated.len()).is_err() {
            self.app
                .as_ref()
                .expect("an active lifecycle retains its Application")
                .request_ui_placement_work_restart_no_unwind();
            return LifecycleWindowFrameOutcome::RecoveryRequired {
                window: exact_window,
                published: 0,
            };
        }
        for entry in &invalidated {
            let current_head = catch_unwind(AssertUnwindSafe(|| {
                self.app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .window_publication_head(entry.window_scope())
            }));
            let current_head = match current_head {
                Ok(Ok(head)) => head,
                Ok(Err(_)) => {
                    self.app
                        .as_ref()
                        .expect("an active lifecycle retains its Application")
                        .request_ui_placement_work_restart_no_unwind();
                    return LifecycleWindowFrameOutcome::RecoveryRequired {
                        window: exact_window,
                        published: 0,
                    };
                }
                Err(panic) => {
                    self.app
                        .as_ref()
                        .expect("an active lifecycle retains its Application")
                        .request_ui_placement_work_restart_no_unwind();
                    let _ = crate::task::dispose_panic_payload(panic);
                    return LifecycleWindowFrameOutcome::RecoveryRequired {
                        window: exact_window,
                        published: 0,
                    };
                }
            };
            if current_head != Some(entry.publication_id()) {
                continue;
            }
            let Some(window) = self
                .windows
                .values()
                .find(|window| window.id.scope == entry.window_scope())
            else {
                self.app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .request_ui_placement_work_restart_no_unwind();
                return LifecycleWindowFrameOutcome::RecoveryRequired {
                    window: exact_window,
                    published: 0,
                };
            };
            if window.publication != LifecycleWindowPublication::Known(entry.publication_id()) {
                let id = window.id;
                self.app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .request_ui_placement_work_restart_no_unwind();
                return LifecycleWindowFrameOutcome::RecoveryRequired {
                    window: Some(id),
                    published: 0,
                };
            }
            if window.runtime_retired
                || window.retirement.is_some()
                || window.retirement_recovery
                || window.close_progress_blocked
                || window.target_release_unknown
                || window.presentation_pending
            {
                let id = window.id;
                self.app
                    .as_mut()
                    .expect("an active lifecycle retains its Application")
                    .restore_invalidated_view_placements(invalidated.iter().copied());
                return LifecycleWindowFrameOutcome::Rejected {
                    window: id,
                    published: 0,
                };
            }
            if let Some(candidate) = candidates.iter_mut().find(|candidate| {
                candidate.window == window.id
                    && candidate.invalidations.publication == entry.publication_id()
            }) {
                if !candidate
                    .invalidations
                    .placements
                    .contains(&entry.placement_id())
                {
                    if candidate.invalidations.placements.try_reserve(1).is_err() {
                        self.app
                            .as_ref()
                            .expect("an active lifecycle retains its Application")
                            .request_ui_placement_work_restart_no_unwind();
                        return LifecycleWindowFrameOutcome::RecoveryRequired {
                            window: Some(window.id),
                            published: 0,
                        };
                    }
                    candidate
                        .invalidations
                        .placements
                        .push(entry.placement_id());
                }
                continue;
            }
            let mut placements = Vec::new();
            if placements.try_reserve(1).is_err() {
                self.app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .request_ui_placement_work_restart_no_unwind();
                return LifecycleWindowFrameOutcome::RecoveryRequired {
                    window: Some(window.id),
                    published: 0,
                };
            }
            placements.push(entry.placement_id());
            candidates.push(LifecycleWindowRepublishCandidate {
                window: window.id,
                invalidations: LifecycleWindowInvalidationBatch {
                    publication: entry.publication_id(),
                    placements,
                },
            });
        }
        candidates.sort_by_key(|candidate| candidate.window.platform_window.data().as_ffi());
        if candidates.is_empty() {
            return LifecycleWindowFrameOutcome::Idle;
        }

        let mut published = 0;
        for candidate in candidates {
            let id = candidate.window;
            let expected_publication = candidate.invalidations.publication;
            let still_current = self.windows.get(&id.platform_window).is_some_and(|window| {
                window.id == id
                    && window.publication == LifecycleWindowPublication::Known(expected_publication)
                    && !window.runtime_retired
                    && window.retirement.is_none()
                    && !window.retirement_recovery
                    && !window.close_progress_blocked
                    && !window.target_release_unknown
                    && !window.presentation_pending
            });
            if !still_current {
                self.app
                    .as_mut()
                    .expect("an active lifecycle retains its Application")
                    .restore_invalidated_view_placements(invalidated.iter().copied());
                return LifecycleWindowFrameOutcome::Rejected {
                    window: id,
                    published,
                };
            }

            let result = {
                let Self {
                    windows,
                    port,
                    authority,
                    app,
                    ..
                } = self;
                let window = windows
                    .get_mut(&id.platform_window)
                    .expect("the validated lifecycle Window remains present");
                let port = port
                    .as_mut()
                    .expect("an active lifecycle retains its platform port");
                let authority = authority
                    .as_ref()
                    .expect("an active lifecycle retains its UI authority");
                let app = app
                    .as_mut()
                    .expect("an active lifecycle retains its Application");
                let result = catch_unwind(AssertUnwindSafe(|| {
                    port.republish_window(
                        app,
                        authority,
                        &mut window.target,
                        id,
                        &candidate.invalidations,
                    )
                }));
                let head = catch_unwind(AssertUnwindSafe(|| app.window_publication_head(id.scope)));
                let head = match head {
                    Ok(head) => Some(head),
                    Err(panic) => {
                        window.publication = LifecycleWindowPublication::Unknown;
                        let reason = if result.is_err() {
                            RuntimeRestartReason::UiWindowExecutionPanicked {
                                window: id.scope,
                                publication: expected_publication,
                                phase: UiWindowExecutionPhase::Publication,
                            }
                        } else {
                            RuntimeRestartReason::UiPlacementWorkFailed
                        };
                        app.runtime().request_restart_no_unwind(reason);
                        let _ = crate::task::dispose_panic_payload(panic);
                        None
                    }
                };
                if let Some(Ok(Some(publication))) = head {
                    window.publication = LifecycleWindowPublication::Known(publication);
                } else if matches!(head, Some(Err(_))) {
                    window.publication = LifecycleWindowPublication::Unknown;
                }
                (result, head, app.runtime().current_first_restart_reason())
            };

            let (result, head, restart_reason) = result;
            let Some(head) = head else {
                if let Err(panic) = result {
                    let _ = crate::task::dispose_panic_payload(panic);
                }
                return LifecycleWindowFrameOutcome::RecoveryRequired {
                    window: Some(id),
                    published,
                };
            };
            let committed_head = head.ok().flatten();
            let head_changed = committed_head.is_some_and(|head| head != expected_publication);
            if head_changed {
                published += 1;
            }
            match result {
                Ok(Ok(returned))
                    if committed_head == Some(returned)
                        && returned != expected_publication
                        && restart_reason.is_none() => {}
                Ok(Err(error)) if error.is_fatal() => {
                    self.app
                        .as_ref()
                        .expect("an active lifecycle retains its Application")
                        .runtime()
                        .request_restart_no_unwind(RuntimeRestartReason::UiWindowExecutionFailed {
                            window: id.scope,
                            publication: committed_head.unwrap_or(expected_publication),
                            phase: UiWindowExecutionPhase::Publication,
                            port_code: error.code(),
                        });
                    return LifecycleWindowFrameOutcome::RecoveryRequired {
                        window: Some(id),
                        published,
                    };
                }
                Ok(Err(_))
                    if committed_head == Some(expected_publication) && restart_reason.is_none() =>
                {
                    self.app
                        .as_mut()
                        .expect("an active lifecycle retains its Application")
                        .restore_invalidated_view_placements(invalidated.iter().copied());
                    return LifecycleWindowFrameOutcome::Rejected {
                        window: id,
                        published,
                    };
                }
                Err(panic) => {
                    let publication = committed_head.unwrap_or(expected_publication);
                    self.app
                        .as_ref()
                        .expect("an active lifecycle retains its Application")
                        .runtime()
                        .request_restart_no_unwind(
                            RuntimeRestartReason::UiWindowExecutionPanicked {
                                window: id.scope,
                                publication,
                                phase: UiWindowExecutionPhase::Publication,
                            },
                        );
                    let _ = crate::task::dispose_panic_payload(panic);
                    return LifecycleWindowFrameOutcome::RecoveryRequired {
                        window: Some(id),
                        published,
                    };
                }
                _ => {
                    if restart_reason.is_none() {
                        self.app
                            .as_ref()
                            .expect("an active lifecycle retains its Application")
                            .request_ui_placement_work_restart_no_unwind();
                    }
                    return LifecycleWindowFrameOutcome::RecoveryRequired {
                        window: Some(id),
                        published,
                    };
                }
            }
        }

        LifecycleWindowFrameOutcome::Published { windows: published }
    }

    /// Route one synchronous input event through the exact current lifecycle Window.
    ///
    /// The port receives the Application and UI authority only for the duration of this call.
    /// A port panic is contained at the lifecycle boundary and converted into the exact current
    /// publication's dispatch recovery disposition.
    #[doc(hidden)]
    pub fn dispatch_window_event(
        &mut self,
        id: LifecycleWindowId,
        event: &Event,
    ) -> LifecycleWindowEventOutcome {
        let _recovery_activity = match self
            .app
            .as_ref()
            .expect("an active lifecycle retains its Application")
            .begin_recovery_activity(RecoveryActivityKind::Dispatch)
        {
            Ok(activity) => activity,
            Err(_) => return LifecycleWindowEventOutcome::RecoveryRequired,
        };
        if self
            .app
            .as_ref()
            .expect("an active lifecycle retains its Application")
            .runtime()
            .current_first_restart_reason()
            .is_some()
        {
            return LifecycleWindowEventOutcome::RecoveryRequired;
        }

        let publication_id = {
            let Some(window) = self.windows.get(&id.platform_window) else {
                return LifecycleWindowEventOutcome::Rejected;
            };
            if window.id != id
                || window.runtime_retired
                || window.retirement.is_some()
                || window.retirement_recovery
                || window.close_progress_blocked
                || window.target_release_unknown
                || window.presentation_pending
            {
                return LifecycleWindowEventOutcome::Rejected;
            }
            let LifecycleWindowPublication::Known(publication) = window.publication else {
                return LifecycleWindowEventOutcome::Rejected;
            };
            publication
        };

        let Self {
            windows,
            port,
            authority,
            app,
            ..
        } = self;
        let window = windows
            .get_mut(&id.platform_window)
            .expect("the validated lifecycle Window remains present");
        let port = port
            .as_mut()
            .expect("an active lifecycle retains its platform port");
        let authority = authority
            .as_ref()
            .expect("an active lifecycle retains its UI authority");
        let app = app
            .as_mut()
            .expect("an active lifecycle retains its Application");
        let result = catch_unwind(AssertUnwindSafe(|| {
            port.dispatch_window_event(
                app,
                authority,
                &mut window.target,
                id,
                LifecycleWindowPublication::Known(publication_id),
                event,
            )
        }));

        match result {
            Ok(Ok(())) => {
                if app.runtime().current_first_restart_reason().is_some() {
                    LifecycleWindowEventOutcome::RecoveryRequired
                } else {
                    LifecycleWindowEventOutcome::Dispatched
                }
            }
            Ok(Err(error)) => {
                if error.is_fatal() {
                    app.runtime().request_restart_no_unwind(
                        RuntimeRestartReason::UiWindowExecutionFailed {
                            window: id.scope,
                            publication: publication_id,
                            phase: UiWindowExecutionPhase::Dispatch,
                            port_code: error.code(),
                        },
                    );
                }
                if app.runtime().current_first_restart_reason().is_some() {
                    LifecycleWindowEventOutcome::RecoveryRequired
                } else {
                    LifecycleWindowEventOutcome::Rejected
                }
            }
            Err(panic) => {
                app.runtime().request_restart_no_unwind(
                    RuntimeRestartReason::UiWindowExecutionPanicked {
                        window: id.scope,
                        publication: publication_id,
                        phase: UiWindowExecutionPhase::Dispatch,
                    },
                );
                let _ = crate::task::dispose_panic_payload(panic);
                LifecycleWindowEventOutcome::RecoveryRequired
            }
        }
    }
}

impl<P: ApplicationLifecycleFramePort> ApplicationLifecycle<P> {
    /// Render one exact current lifecycle Window and return its move-only presentation authority.
    #[doc(hidden)]
    pub fn render_window_frame(
        &mut self,
        id: LifecycleWindowId,
        frame_sequence: u64,
    ) -> LifecycleWindowRenderOutcome<LifecycleWindowPresentation<P::WindowPresentation>> {
        let _recovery_activity = match self
            .app
            .as_ref()
            .expect("an active lifecycle retains its Application")
            .begin_recovery_activity(RecoveryActivityKind::Render)
        {
            Ok(activity) => activity,
            Err(_) => return LifecycleWindowRenderOutcome::RecoveryRequired,
        };
        if self
            .app
            .as_ref()
            .expect("an active lifecycle retains its Application")
            .runtime()
            .current_first_restart_reason()
            .is_some()
        {
            return LifecycleWindowRenderOutcome::RecoveryRequired;
        }

        let publication_id = {
            let Some(window) = self.windows.get(&id.platform_window) else {
                return LifecycleWindowRenderOutcome::Rejected;
            };
            if window.id != id
                || window.runtime_retired
                || window.retirement.is_some()
                || window.retirement_recovery
                || window.close_progress_blocked
                || window.target_release_unknown
                || window.presentation_pending
            {
                return LifecycleWindowRenderOutcome::Rejected;
            }
            let LifecycleWindowPublication::Known(publication) = window.publication else {
                return LifecycleWindowRenderOutcome::Rejected;
            };
            publication
        };

        let Self {
            windows,
            port,
            authority,
            app,
            ..
        } = self;
        let window = windows
            .get_mut(&id.platform_window)
            .expect("the validated lifecycle Window remains present");
        let port = port
            .as_mut()
            .expect("an active lifecycle retains its platform port");
        let authority = authority
            .as_ref()
            .expect("an active lifecycle retains its UI authority");
        let app = app
            .as_mut()
            .expect("an active lifecycle retains its Application");
        let result = catch_unwind(AssertUnwindSafe(|| {
            port.render_window_frame(
                app,
                authority,
                &mut window.target,
                id,
                LifecycleWindowPublication::Known(publication_id),
                frame_sequence,
            )
        }));

        match result {
            Ok(Ok(presentation)) => {
                let runtime = self
                    .app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .lifetime_anchor();
                let mut presentation = LifecycleWindowPresentation::new(
                    id,
                    publication_id,
                    presentation,
                    runtime,
                    None,
                );
                self.windows
                    .get_mut(&id.platform_window)
                    .expect("the rendered lifecycle Window remains present")
                    .presentation_pending = true;
                let activity = self
                    .app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .begin_recovery_activity(RecoveryActivityKind::Present);
                let Ok(activity) = activity else {
                    self.abandon_window_presentation(presentation);
                    return LifecycleWindowRenderOutcome::RecoveryRequired;
                };
                presentation.activity = Some(activity);
                if self
                    .app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .runtime()
                    .current_first_restart_reason()
                    .is_some()
                {
                    self.abandon_window_presentation(presentation);
                    LifecycleWindowRenderOutcome::RecoveryRequired
                } else {
                    LifecycleWindowRenderOutcome::Rendered(presentation)
                }
            }
            Ok(Err(error)) => {
                if error.is_render_occluded()
                    && app.runtime().current_first_restart_reason().is_none()
                {
                    return LifecycleWindowRenderOutcome::Occluded;
                }
                if error.is_rebind_required() {
                    return LifecycleWindowRenderOutcome::RebindRequired;
                }
                app.runtime().request_restart_no_unwind(
                    RuntimeRestartReason::UiWindowExecutionFailed {
                        window: id.scope,
                        publication: publication_id,
                        phase: UiWindowExecutionPhase::Render,
                        port_code: error.code(),
                    },
                );
                LifecycleWindowRenderOutcome::RecoveryRequired
            }
            Err(panic) => {
                app.runtime().request_restart_no_unwind(
                    RuntimeRestartReason::UiWindowExecutionPanicked {
                        window: id.scope,
                        publication: publication_id,
                        phase: UiWindowExecutionPhase::Render,
                    },
                );
                let _ = crate::task::dispose_panic_payload(panic);
                LifecycleWindowRenderOutcome::RecoveryRequired
            }
        }
    }

    /// Present one exact frame authority previously returned by [`Self::render_window_frame`].
    #[doc(hidden)]
    pub fn present_window_frame(
        &mut self,
        id: LifecycleWindowId,
        presentation: &mut Option<LifecycleWindowPresentation<P::WindowPresentation>>,
    ) -> LifecycleWindowPresentOutcome {
        let Some(pending) = presentation.as_ref() else {
            return LifecycleWindowPresentOutcome::Rejected;
        };
        let expected_window = pending.window;
        let expected_publication = pending.publication;
        let belongs_to_lifecycle = pending.belongs_to(
            self.app
                .as_ref()
                .expect("an active lifecycle retains its Application"),
        );
        if !belongs_to_lifecycle {
            self.abandon_pending_window_presentation(presentation);
            return LifecycleWindowPresentOutcome::RecoveryRequired;
        }
        if self
            .app
            .as_ref()
            .expect("an active lifecycle retains its Application")
            .runtime()
            .current_first_restart_reason()
            .is_some()
        {
            self.abandon_pending_window_presentation(presentation);
            return LifecycleWindowPresentOutcome::RecoveryRequired;
        }
        if id != expected_window {
            self.abandon_pending_window_presentation(presentation);
            return LifecycleWindowPresentOutcome::RecoveryRequired;
        }

        let current_publication = {
            let Some(window) = self.windows.get(&id.platform_window) else {
                self.abandon_pending_window_presentation(presentation);
                return LifecycleWindowPresentOutcome::RecoveryRequired;
            };
            if window.id != id
                || window.runtime_retired
                || window.retirement.is_some()
                || window.retirement_recovery
                || window.close_progress_blocked
                || window.target_release_unknown
                || !window.presentation_pending
            {
                self.abandon_pending_window_presentation(presentation);
                return LifecycleWindowPresentOutcome::RecoveryRequired;
            }
            let LifecycleWindowPublication::Known(publication) = window.publication else {
                self.abandon_pending_window_presentation(presentation);
                return LifecycleWindowPresentOutcome::RecoveryRequired;
            };
            publication
        };
        if current_publication != expected_publication {
            self.abandon_pending_window_presentation(presentation);
            return LifecycleWindowPresentOutcome::RecoveryRequired;
        }

        let presentation = presentation
            .take()
            .expect("the validated lifecycle presentation remains available");
        let (_, _, value, runtime, activity) = presentation.into_parts();
        let mut port_presentation = Some(value);
        let result = {
            let Self {
                windows,
                port,
                authority,
                app,
                ..
            } = self;
            let window = windows
                .get_mut(&id.platform_window)
                .expect("the validated lifecycle Window remains present");
            let port = port
                .as_mut()
                .expect("an active lifecycle retains its platform port");
            let authority = authority
                .as_ref()
                .expect("an active lifecycle retains its UI authority");
            let app = app
                .as_mut()
                .expect("an active lifecycle retains its Application");
            catch_unwind(AssertUnwindSafe(|| {
                port.present_window_frame(
                    app,
                    authority,
                    &mut window.target,
                    id,
                    LifecycleWindowPublication::Known(expected_publication),
                    &mut port_presentation,
                )
            }))
        };

        match result {
            Ok(Ok(())) => {
                if let Some(value) = port_presentation.take() {
                    self.abandon_window_presentation(LifecycleWindowPresentation::new(
                        id,
                        expected_publication,
                        value,
                        runtime,
                        activity,
                    ));
                    LifecycleWindowPresentOutcome::RecoveryRequired
                } else {
                    self.clear_window_presentation_pending(id);
                    drop(activity);
                    drop(runtime);
                    if self
                        .app
                        .as_ref()
                        .expect("an active lifecycle retains its Application")
                        .runtime()
                        .current_first_restart_reason()
                        .is_some()
                    {
                        LifecycleWindowPresentOutcome::RecoveryRequired
                    } else {
                        LifecycleWindowPresentOutcome::Presented
                    }
                }
            }
            Ok(Err(error)) => {
                self.app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .runtime()
                    .request_restart_no_unwind(RuntimeRestartReason::UiWindowExecutionFailed {
                        window: id.scope,
                        publication: expected_publication,
                        phase: UiWindowExecutionPhase::Present,
                        port_code: error.code(),
                    });
                if let Some(value) = port_presentation.take() {
                    self.abandon_window_presentation(LifecycleWindowPresentation::new(
                        id,
                        expected_publication,
                        value,
                        runtime,
                        activity,
                    ));
                } else {
                    self.mark_window_target_release_unknown(id);
                    drop(activity);
                    drop(runtime);
                }
                LifecycleWindowPresentOutcome::RecoveryRequired
            }
            Err(panic) => {
                self.app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .runtime()
                    .request_restart_no_unwind(RuntimeRestartReason::UiWindowExecutionPanicked {
                        window: id.scope,
                        publication: expected_publication,
                        phase: UiWindowExecutionPhase::Present,
                    });
                if let Some(value) = port_presentation.take() {
                    self.abandon_window_presentation(LifecycleWindowPresentation::new(
                        id,
                        expected_publication,
                        value,
                        runtime,
                        activity,
                    ));
                } else {
                    self.mark_window_target_release_unknown(id);
                    drop(activity);
                    drop(runtime);
                }
                let _ = crate::task::dispose_panic_payload(panic);
                LifecycleWindowPresentOutcome::RecoveryRequired
            }
        }
    }

    fn abandon_pending_window_presentation(
        &mut self,
        presentation: &mut Option<LifecycleWindowPresentation<P::WindowPresentation>>,
    ) {
        if let Some(presentation) = presentation.take() {
            self.abandon_window_presentation(presentation);
        }
    }

    fn mark_window_target_release_unknown(&mut self, window: LifecycleWindowId) {
        if let Some(record) = self.windows.get_mut(&window.platform_window)
            && record.id == window
        {
            record.presentation_pending = false;
            record.target_release_unknown = true;
        }
    }

    fn clear_window_presentation_pending(&mut self, window: LifecycleWindowId) {
        if let Some(record) = self.windows.get_mut(&window.platform_window)
            && record.id == window
        {
            record.presentation_pending = false;
        }
    }

    /// Abandon one rendered backend ticket after recording its exact Window/publication recovery.
    #[doc(hidden)]
    pub fn abandon_window_presentation(
        &mut self,
        presentation: LifecycleWindowPresentation<P::WindowPresentation>,
    ) {
        let (window, publication, value, runtime, _activity) = presentation.into_parts();
        runtime.runtime().request_restart_no_unwind(
            RuntimeRestartReason::UiWindowPresentationAbandoned {
                window: window.scope,
                publication,
            },
        );
        let belongs_to_lifecycle = Rc::ptr_eq(
            runtime.runtime(),
            self.app
                .as_ref()
                .expect("an active lifecycle retains its Application")
                .runtime(),
        );
        if !belongs_to_lifecycle {
            self.app
                .as_ref()
                .expect("an active lifecycle retains its Application")
                .runtime()
                .request_restart_no_unwind(RuntimeRestartReason::UiPlacementWorkFailed);
            std::mem::forget(value);
            return;
        }
        let result = {
            let Self { windows, port, .. } = self;
            let Some(record) = windows.get_mut(&window.platform_window) else {
                std::mem::forget(value);
                return;
            };
            if record.id != window {
                std::mem::forget(value);
                return;
            }
            record.presentation_pending = false;
            let port = port
                .as_mut()
                .expect("an active lifecycle retains its platform port");
            catch_unwind(AssertUnwindSafe(|| {
                port.abandon_window_frame(
                    &mut record.target,
                    window,
                    LifecycleWindowPublication::Known(publication),
                    &value,
                )
            }))
        };
        if !matches!(result, Ok(Ok(())))
            && let Some(record) = self.windows.get_mut(&window.platform_window)
            && record.id == window
        {
            record.target_release_unknown = true;
        }
        if let Err(panic) = result {
            let _ = crate::task::dispose_panic_payload(panic);
        }
        std::mem::forget(value);
    }

    /// Whether ordinary frame work must hand the lifecycle to recovery at the next safe point.
    #[doc(hidden)]
    pub fn recovery_requested(&self) -> bool {
        self.app
            .as_ref()
            .expect("an active lifecycle retains its Application")
            .runtime()
            .current_first_restart_reason()
            .is_some()
    }

    /// Resolve only a currently live exact lifecycle Window identity.
    #[doc(hidden)]
    pub fn window_for_platform(&self, platform_window: AppWindowId) -> Option<LifecycleWindowId> {
        if self
            .app
            .as_ref()
            .expect("an active lifecycle retains its Application")
            .runtime()
            .current_first_restart_reason()
            .is_some()
        {
            return None;
        }
        self.windows.get(&platform_window).and_then(|window| {
            (!window.runtime_retired
                && window.retirement.is_none()
                && !window.retirement_recovery
                && !window.close_progress_blocked
                && !window.target_release_unknown
                && !window.presentation_pending)
                .then_some(window.id)
        })
    }

    /// Observe the exact current publication only while ordinary Window work is admissible.
    /// This is read-only data for a host feedback fence, not publication or dispatch authority.
    #[doc(hidden)]
    pub fn current_window_publication(&self, id: LifecycleWindowId) -> Option<WindowPublicationId> {
        let app = self
            .app
            .as_ref()
            .expect("an active lifecycle retains its Application");
        if !app.user_dispatch_open()
            || self.extension_operation.is_some()
            || self.window_for_platform(id.platform_window()) != Some(id)
        {
            return None;
        }
        match self.windows.get(&id.platform_window())?.publication {
            LifecycleWindowPublication::Known(publication) => Some(publication),
            _ => None,
        }
    }
}

impl<P: ApplicationLifecyclePort> ApplicationRecovery<P> {
    /// Advance recovery through the exact live-code safe point, code-free checkpoint capture, and
    /// the lifecycle's existing final-exit state machine.
    #[doc(hidden)]
    pub fn poll(&mut self) -> RecoveryPoll {
        if let Some(outcome) = &self.terminal {
            return RecoveryPoll::Outcome(Box::new(outcome.clone()));
        }

        if self.final_exit.is_none() {
            if self.safe_point.is_none() && self.checkpoint.is_none() {
                let safe_point = self
                    .lifecycle
                    .as_ref()
                    .expect("pre-exit recovery retains its lifecycle")
                    .app
                    .as_ref()
                    .expect("an active lifecycle retains its Application")
                    .poll_recovery_safe_point();
                match safe_point {
                    RecoverySafePointPoll::NotRequested => {
                        let failure = crate::recovery::RecoveryCheckpointFailure::SessionMismatch;
                        let blockers = vec![RecoverySafePointBlocker::OrdinaryAdmissionOpen];
                        self.checkpoint = Some(RecoveryCheckpoint::unavailable(
                            self.request.session(),
                            failure,
                        ));
                        return self.finish(RecoveryShutdownReport::retained_before_safe_point(
                            failure, blockers,
                        ));
                    }
                    RecoverySafePointPoll::Pending { session, blockers } => {
                        return RecoveryPoll::Pending {
                            session,
                            phase: RecoveryPhase::SafePoint,
                            blockers,
                            shutdown_window: None,
                            next_deadline: Some(self.request.safe_point_deadline()),
                            needs_repoll: true,
                        };
                    }
                    RecoverySafePointPoll::Ready(safe_point) => {
                        if safe_point.session() != self.request.session() {
                            let failure =
                                crate::recovery::RecoveryCheckpointFailure::SessionMismatch;
                            let blockers = vec![RecoverySafePointBlocker::RuntimeStateContended];
                            self.checkpoint = Some(RecoveryCheckpoint::unavailable(
                                self.request.session(),
                                failure,
                            ));
                            return self.finish(
                                RecoveryShutdownReport::retained_before_safe_point(
                                    failure, blockers,
                                ),
                            );
                        }
                        self.safe_point = Some(safe_point);
                        return RecoveryPoll::Pending {
                            session: self.request.session(),
                            phase: RecoveryPhase::Checkpoint,
                            blockers: Vec::new(),
                            shutdown_window: None,
                            next_deadline: None,
                            needs_repoll: true,
                        };
                    }
                    RecoverySafePointPoll::TimedOut { session, blockers } => {
                        let failure = if session == self.request.session() {
                            crate::recovery::RecoveryCheckpointFailure::SafePointTimedOut
                        } else {
                            crate::recovery::RecoveryCheckpointFailure::SessionMismatch
                        };
                        self.checkpoint = Some(RecoveryCheckpoint::unavailable(
                            self.request.session(),
                            failure,
                        ));
                        return self.finish(RecoveryShutdownReport::retained_before_safe_point(
                            failure, blockers,
                        ));
                    }
                    RecoverySafePointPoll::AlreadyClaimed { session } => {
                        let failure = if session == self.request.session() {
                            crate::recovery::RecoveryCheckpointFailure::SafePointAlreadyClaimed
                        } else {
                            crate::recovery::RecoveryCheckpointFailure::SessionMismatch
                        };
                        self.checkpoint = Some(RecoveryCheckpoint::unavailable(
                            self.request.session(),
                            failure,
                        ));
                        return self.finish(RecoveryShutdownReport::retained_before_safe_point(
                            failure,
                            vec![RecoverySafePointBlocker::RuntimeStateContended],
                        ));
                    }
                }
            }

            if self.checkpoint.is_none() {
                let session = self.request.session();
                let safe_point = self
                    .safe_point
                    .take()
                    .expect("checkpoint capture consumes one exact live-code safe point");
                let safe_point_ordinal = safe_point.ordinal();
                let lifecycle = self
                    .lifecycle
                    .as_ref()
                    .expect("pre-exit recovery retains its lifecycle");
                let app = lifecycle
                    .app
                    .as_ref()
                    .expect("an active lifecycle retains its Application");
                let mut checkpoint =
                    app.capture_recovery_checkpoint(safe_point)
                        .unwrap_or_else(|failure| {
                            RecoveryCheckpoint::unavailable_at_safe_point(
                                session,
                                safe_point_ordinal,
                                failure,
                            )
                        });
                if checkpoint.status() == RecoveryCheckpointStatus::Captured {
                    let window_scopes: Vec<_> = lifecycle
                        .windows
                        .values()
                        .map(|window| window.id.scope())
                        .collect();
                    match app.capture_recovery_window_attachments(&window_scopes) {
                        Ok(attachments) => {
                            if let Err(failure) = checkpoint.set_window_attachments(attachments) {
                                checkpoint.mark_unavailable(failure);
                            }
                        }
                        Err(failure) => checkpoint.mark_unavailable(failure),
                    }
                }
                self.checkpoint = Some(checkpoint);
                return RecoveryPoll::Pending {
                    session: self.request.session(),
                    phase: RecoveryPhase::Checkpoint,
                    blockers: Vec::new(),
                    shutdown_window: None,
                    next_deadline: None,
                    needs_repoll: true,
                };
            }

            let lifecycle = self
                .lifecycle
                .take()
                .expect("recovery starts final exit only once");
            self.final_exit = Some(lifecycle.begin_final_exit());
        }

        let final_exit = self
            .final_exit
            .as_mut()
            .expect("post-safe-point recovery retains final-exit authority");
        let outcome = final_exit.poll();
        let first_teardown_failure = final_exit
            .first_teardown_failure
            .as_deref()
            .map(Self::map_final_exit_failure);
        match outcome {
            LifecycleFinalExitOutcome::Pending {
                window,
                next_deadline,
                needs_repoll,
                ..
            } => RecoveryPoll::Pending {
                session: self.request.session(),
                phase: RecoveryPhase::FinalExit,
                blockers: Vec::new(),
                shutdown_window: window.map(LifecycleWindowId::scope),
                next_deadline,
                needs_repoll,
            },
            LifecycleFinalExitOutcome::Exited => self.finish(RecoveryShutdownReport::new(
                RecoveryShutdownDisposition::Clean,
                0,
                0,
                None,
            )),
            LifecycleFinalExitOutcome::ExitedWithFailure {
                leaked_unknown_targets,
                ..
            } => self.finish(
                RecoveryShutdownReport::new(
                    RecoveryShutdownDisposition::CompletedWithFailure,
                    0,
                    leaked_unknown_targets,
                    None,
                )
                .with_first_teardown_failure(first_teardown_failure),
            ),
            LifecycleFinalExitOutcome::RetainedAtProcessBoundary {
                blocked_windows,
                runtime_blocker,
                leaked_unknown_targets,
                ..
            } => {
                let blocked_window_scopes = final_exit.retained_window_scopes();
                self.finish(
                    RecoveryShutdownReport::new(
                        RecoveryShutdownDisposition::RetainedAtProcessBoundary,
                        blocked_windows,
                        leaked_unknown_targets,
                        runtime_blocker
                            .as_deref()
                            .map(Self::map_final_exit_runtime_blocker),
                    )
                    .with_first_teardown_failure(first_teardown_failure)
                    .with_blocked_window_scopes(blocked_window_scopes),
                )
            }
        }
    }

    fn map_final_exit_failure(failure: &LifecycleFinalExitError) -> RecoveryTeardownFailure {
        match failure {
            LifecycleFinalExitError::RuntimeRecovery(reason) => {
                RecoveryTeardownFailure::RuntimeRecovery {
                    reason: reason.clone(),
                }
            }
            LifecycleFinalExitError::RuntimeGatePanicked => {
                RecoveryTeardownFailure::RuntimeGatePanicked
            }
            LifecycleFinalExitError::RuntimeDrivePanicked => {
                RecoveryTeardownFailure::RuntimeDrivePanicked
            }
            LifecycleFinalExitError::FutureScopeOpenRecovery { scope } => {
                RecoveryTeardownFailure::FutureScopeOpenRecovery { scope: *scope }
            }
            LifecycleFinalExitError::ExtensionScopeCloseRecovery { scope } => {
                RecoveryTeardownFailure::ExtensionScopeCloseRecovery { scope: *scope }
            }
            LifecycleFinalExitError::ExtensionShutdown(_) => {
                RecoveryTeardownFailure::ExtensionShutdown
            }
            LifecycleFinalExitError::ExtensionShutdownPanicked => {
                RecoveryTeardownFailure::ExtensionShutdownPanicked
            }
            LifecycleFinalExitError::ExtensionShutdownInvariant => {
                RecoveryTeardownFailure::ExtensionShutdownInvariant
            }
            LifecycleFinalExitError::ExtensionOperation {
                kind, extension, ..
            } => RecoveryTeardownFailure::ExtensionOperation {
                kind: match kind {
                    LifecycleExtensionOperationKind::Install => {
                        RecoveryExtensionOperationKind::Install
                    }
                    LifecycleExtensionOperationKind::Replace => {
                        RecoveryExtensionOperationKind::Replace
                    }
                    LifecycleExtensionOperationKind::Uninstall => {
                        RecoveryExtensionOperationKind::Uninstall
                    }
                },
                extension: *extension,
            },
            LifecycleFinalExitError::WindowUiShutdownInvariant(_) => {
                RecoveryTeardownFailure::WindowUiShutdownInvariant
            }
            LifecycleFinalExitError::WindowDrivePanicked { window } => {
                RecoveryTeardownFailure::WindowDrivePanicked {
                    scope: window.scope(),
                }
            }
            LifecycleFinalExitError::Window { window, error } => RecoveryTeardownFailure::Window {
                scope: window.scope(),
                phase: Self::map_window_teardown_phase(error),
            },
            LifecycleFinalExitError::QuarantinedTarget {
                platform_window,
                error,
            } => RecoveryTeardownFailure::QuarantinedTarget {
                platform_window: *platform_window,
                phase: match error.as_ref() {
                    LifecycleTargetReleaseError::Admission(_) => {
                        RecoveryTargetTeardownPhase::Preparation
                    }
                    LifecycleTargetReleaseError::PreparationPanicked { .. } => {
                        RecoveryTargetTeardownPhase::Preparation
                    }
                    LifecycleTargetReleaseError::OpeningPanicked { .. } => {
                        RecoveryTargetTeardownPhase::Opening
                    }
                    LifecycleTargetReleaseError::Release(_)
                    | LifecycleTargetReleaseError::ReleasePanicked { .. } => {
                        RecoveryTargetTeardownPhase::Release
                    }
                },
            },
            LifecycleFinalExitError::QuarantinedTargetReleasedWithRecovery { platform_window } => {
                RecoveryTeardownFailure::QuarantinedTarget {
                    platform_window: *platform_window,
                    phase: RecoveryTargetTeardownPhase::ReleasedValueDrop,
                }
            }
            LifecycleFinalExitError::PortDropPanicked => RecoveryTeardownFailure::PortDropPanicked,
            LifecycleFinalExitError::AuthorityDropPanicked => {
                RecoveryTeardownFailure::AuthorityDropPanicked
            }
            LifecycleFinalExitError::ApplicationDropPanicked => {
                RecoveryTeardownFailure::ApplicationDropPanicked
            }
            LifecycleFinalExitError::Protocol(_) => RecoveryTeardownFailure::Protocol,
        }
    }

    fn map_window_teardown_phase(
        error: &LifecycleWindowCloseError<LifecyclePortError>,
    ) -> RecoveryWindowTeardownPhase {
        match error {
            LifecycleWindowCloseError::Window(_) => RecoveryWindowTeardownPhase::Publication,
            LifecycleWindowCloseError::Retirement(_)
            | LifecycleWindowCloseError::RetirementPanicked { .. } => {
                RecoveryWindowTeardownPhase::Retirement
            }
            LifecycleWindowCloseError::RootRetirement(_) => {
                RecoveryWindowTeardownPhase::RootRetirement
            }
            LifecycleWindowCloseError::RootReleasePanicked { .. } => {
                RecoveryWindowTeardownPhase::RootRelease
            }
            LifecycleWindowCloseError::TargetRelease(_)
            | LifecycleWindowCloseError::TargetReleasePanicked { .. } => {
                RecoveryWindowTeardownPhase::TargetRelease
            }
            LifecycleWindowCloseError::Protocol(_) => RecoveryWindowTeardownPhase::Protocol,
            LifecycleWindowCloseError::RuntimeRecovery(_) => {
                RecoveryWindowTeardownPhase::RuntimeRecovery
            }
        }
    }

    fn map_final_exit_runtime_blocker(
        blocker: &LifecycleFinalExitRuntimeBlocker,
    ) -> RecoveryRuntimeBlocker {
        match blocker {
            LifecycleFinalExitRuntimeBlocker::WindowUiProductsLive(_) => {
                RecoveryRuntimeBlocker::WindowUiProductsLive
            }
            LifecycleFinalExitRuntimeBlocker::AuthorityDropPanicked => {
                RecoveryRuntimeBlocker::AuthorityDropPanicked
            }
            LifecycleFinalExitRuntimeBlocker::FutureScopeOpenRecovery { scope } => {
                RecoveryRuntimeBlocker::FutureScopeOpenRecovery { scope: *scope }
            }
            LifecycleFinalExitRuntimeBlocker::ExtensionScopeCloseRecovery { scope } => {
                RecoveryRuntimeBlocker::ExtensionScopeCloseRecovery { scope: *scope }
            }
            LifecycleFinalExitRuntimeBlocker::ExtensionShutdown(_) => {
                RecoveryRuntimeBlocker::ExtensionShutdown
            }
            LifecycleFinalExitRuntimeBlocker::ExtensionShutdownPanicked => {
                RecoveryRuntimeBlocker::ExtensionShutdownPanicked
            }
            LifecycleFinalExitRuntimeBlocker::ExtensionShutdownInvariant(_) => {
                RecoveryRuntimeBlocker::ExtensionShutdownInvariant
            }
        }
    }

    fn finish(&mut self, mut shutdown: RecoveryShutdownReport) -> RecoveryPoll {
        let checkpoint = self
            .checkpoint
            .as_ref()
            .expect("final exit starts after checkpoint capture")
            .clone();
        if matches!(
            checkpoint.status(),
            RecoveryCheckpointStatus::Unavailable(_)
        ) && shutdown.disposition() == RecoveryShutdownDisposition::Clean
        {
            shutdown = RecoveryShutdownReport::new(
                RecoveryShutdownDisposition::CompletedWithFailure,
                shutdown.blocked_windows(),
                shutdown.leaked_unknown_targets(),
                shutdown.runtime_blocker(),
            );
        }
        let session = self.request.session();
        let first_failure = self.request.reason().clone();
        let outcome = match shutdown.disposition() {
            RecoveryShutdownDisposition::RetainedAtProcessBoundary => {
                RecoveryOutcome::RetainedAtProcessBoundary {
                    session,
                    mode: self.request.mode(),
                    target: self.request.target(),
                    checkpoint,
                    shutdown,
                    first_failure,
                }
            }
            RecoveryShutdownDisposition::Clean
            | RecoveryShutdownDisposition::CompletedWithFailure => match self.request.mode() {
                RecoveryMode::NativeRestart => RecoveryOutcome::SupervisedRestart {
                    session,
                    target: self.request.target(),
                    checkpoint,
                    shutdown,
                    first_failure,
                },
                RecoveryMode::WebReload => RecoveryOutcome::FullReload {
                    session,
                    target: self.request.target(),
                    checkpoint,
                    shutdown,
                    first_failure,
                },
            },
        };
        self.terminal = Some(outcome.clone());
        RecoveryPoll::Outcome(Box::new(outcome))
    }
}

impl<P: ApplicationLifecyclePort> ApplicationLifecycleFinalExit<P> {
    fn retained_window_scopes(&self) -> Vec<ScopeId> {
        self.window_order
            .iter()
            .filter_map(|window| {
                self.lifecycle()
                    .windows
                    .contains_key(&window.platform_window())
                    .then_some(window.scope())
            })
            .collect()
    }

    /// Advance bounded final-exit work until one exact operation remains pending or teardown ends.
    pub fn poll(&mut self) -> LifecycleFinalExitOutcome {
        if let Some(outcome) = &self.terminal {
            return outcome.clone();
        }

        match self.ensure_final_exit_gate() {
            FinalExitGateProgress::Ready => {}
            FinalExitGateProgress::Contended => {
                return self.gate_pending_outcome(self.current_window());
            }
            FinalExitGateProgress::ExtensionClosing => {
                // ExtensionClosing already fences ordinary user dispatch. If this lifecycle owns
                // the exact transaction, advance that same handle before falling back to generic
                // runtime progress for an owner-crate transaction outside this coordinator.
                if self.lifecycle().extension_operation.is_some() {
                    if !self.poll_active_extension_operation() {
                        return self.pending_outcome(self.current_window());
                    }
                } else {
                    self.drive_runtime();
                }
                match self.ensure_final_exit_gate() {
                    FinalExitGateProgress::Ready => {}
                    FinalExitGateProgress::ExtensionClosing => {
                        return self.pending_outcome(self.current_window());
                    }
                    FinalExitGateProgress::Contended => {
                        return self.gate_pending_outcome(self.current_window());
                    }
                }
            }
        }
        if self.lifecycle().extension_operation.is_some() && !self.poll_active_extension_operation()
        {
            return self.pending_outcome(self.current_window());
        }
        self.drive_runtime();

        if let Some(scope) = self
            .lifecycle()
            .app
            .as_ref()
            .expect("an active lifecycle retains its Application")
            .pending_future_scope_open()
        {
            let cleanup = catch_unwind(AssertUnwindSafe(|| {
                self.lifecycle_mut()
                    .app
                    .as_mut()
                    .expect("an active lifecycle retains its Application")
                    .settle_pending_future_scope_open()
            }));
            match cleanup {
                Ok(Ok(())) => {}
                Ok(Err(())) => {
                    self.request_final_exit_recovery();
                    self.block_extension_shutdown(
                        LifecycleFinalExitRuntimeBlocker::FutureScopeOpenRecovery { scope },
                        LifecycleFinalExitError::FutureScopeOpenRecovery { scope },
                    );
                    return self.retained_outcome();
                }
                Err(panic) => {
                    let _ = crate::task::dispose_panic_payload(panic);
                    self.request_final_exit_recovery();
                    self.block_extension_shutdown(
                        LifecycleFinalExitRuntimeBlocker::FutureScopeOpenRecovery { scope },
                        LifecycleFinalExitError::FutureScopeOpenRecovery { scope },
                    );
                    return self.retained_outcome();
                }
            }
        }

        if let Some(scope) = self
            .lifecycle()
            .app
            .as_ref()
            .expect("an active lifecycle retains its Application")
            .pending_extension_scope_close_scope()
        {
            let cleanup = catch_unwind(AssertUnwindSafe(|| {
                self.lifecycle_mut()
                    .app
                    .as_mut()
                    .expect("an active lifecycle retains its Application")
                    .continue_pending_extension_scope_child_close_for_final_exit()
            }));
            match cleanup {
                Ok(Ok(())) => {}
                Ok(Err(crate::extension::ExtensionChildSessionError::Owner(
                    OwnerError::QuiescencePending { .. },
                ))) => return self.pending_outcome(None),
                Ok(Err(_)) => {
                    self.request_final_exit_recovery();
                    self.block_extension_shutdown(
                        LifecycleFinalExitRuntimeBlocker::ExtensionScopeCloseRecovery { scope },
                        LifecycleFinalExitError::ExtensionScopeCloseRecovery { scope },
                    );
                    return self.retained_outcome();
                }
                Err(panic) => {
                    let _ = crate::task::dispose_panic_payload(panic);
                    self.request_final_exit_recovery();
                    self.block_extension_shutdown(
                        LifecycleFinalExitRuntimeBlocker::ExtensionScopeCloseRecovery { scope },
                        LifecycleFinalExitError::ExtensionScopeCloseRecovery { scope },
                    );
                    return self.retained_outcome();
                }
            }
        }

        while self.next_window < self.window_order.len() {
            let window = self.window_order[self.next_window];
            let exists = self
                .lifecycle()
                .windows
                .contains_key(&window.platform_window());
            if !exists {
                self.next_window += 1;
                continue;
            }

            let started = {
                let record = self
                    .lifecycle()
                    .windows
                    .get(&window.platform_window())
                    .expect("a frozen final-exit Window remains addressable");
                record.retirement.is_some()
                    || record.retirement_recovery
                    || record.runtime_retired
                    || record.target_release_unknown
                    || record.presentation_pending
            };
            let outcome = catch_unwind(AssertUnwindSafe(|| {
                if started {
                    self.lifecycle_mut().poll_window_close(window)
                } else {
                    self.lifecycle_mut().close_window(window)
                }
            }));
            let outcome = match outcome {
                Ok(outcome) => outcome,
                Err(panic) => {
                    self.request_final_exit_recovery();
                    let _ = crate::task::dispose_panic_payload(panic);
                    self.record_failure(LifecycleFinalExitError::WindowDrivePanicked { window });
                    // A missing record after an escaping panic does not prove that only the target
                    // was lost. The fail-closed transfer may retain the entire Window/root/owner
                    // bundle, so terminal teardown must keep the connected lifecycle alive.
                    self.blocked_windows += 1;
                    self.next_window += 1;
                    continue;
                }
            };

            match outcome {
                LifecycleWindowCloseOutcome::Pending { .. } => {
                    return self.pending_outcome(Some(window));
                }
                LifecycleWindowCloseOutcome::Closed { .. } => {
                    self.next_window += 1;
                }
                LifecycleWindowCloseOutcome::RecoveryRequired {
                    closed: true,
                    error,
                    ..
                } => {
                    self.record_failure(LifecycleFinalExitError::Window { window, error });
                    self.next_window += 1;
                }
                LifecycleWindowCloseOutcome::Rejected { error, .. } => {
                    self.record_failure(LifecycleFinalExitError::Window {
                        window,
                        error: Rc::new(error),
                    });
                    self.blocked_windows += 1;
                    self.next_window += 1;
                }
                LifecycleWindowCloseOutcome::RecoveryRequired {
                    closed: false,
                    error,
                    ..
                } => {
                    let disposition = self.classify_unclosed_window(window);
                    self.record_failure(LifecycleFinalExitError::Window { window, error });
                    match disposition {
                        FinalExitWindowDisposition::ForgetUnknownTarget => {
                            match self.forget_unknown_retired_window_target(window) {
                                Ok(()) => self.leaked_unknown_targets += 1,
                                Err(error) => {
                                    self.record_failure(LifecycleFinalExitError::Protocol(error));
                                    self.blocked_windows += 1;
                                }
                            }
                            self.next_window += 1;
                        }
                        FinalExitWindowDisposition::Blocked => {
                            self.blocked_windows += 1;
                            self.next_window += 1;
                        }
                        FinalExitWindowDisposition::Retryable => {
                            return self.pending_outcome(Some(window));
                        }
                    }
                }
            }
        }

        while self.next_quarantine < self.quarantine_order.len() {
            let platform_window = self.quarantine_order[self.next_quarantine];
            if !self
                .lifecycle()
                .quarantined_targets
                .contains_key(&platform_window)
            {
                self.next_quarantine += 1;
                continue;
            }
            if self.process_quarantined_target(platform_window) {
                self.next_quarantine += 1;
            } else {
                return self.pending_outcome(None);
            }
        }

        if self
            .lifecycle()
            .quarantined_targets
            .values()
            .any(|target| matches!(target, QuarantinedWindowTarget::AdmissionFailed { .. }))
        {
            return self.retained_outcome();
        }

        if self.blocked_windows != 0 {
            let first_failure = self
                .first_failure
                .clone()
                .expect("a blocked final-exit Window records a failure");
            let outcome = LifecycleFinalExitOutcome::RetainedAtProcessBoundary {
                first_failure,
                blocked_windows: self.blocked_windows,
                runtime_blocker: self.runtime_blocker.clone(),
                leaked_unknown_targets: self.leaked_unknown_targets,
            };
            self.terminal = Some(outcome.clone());
            return outcome;
        }

        match self.prepare_runtime_shutdown() {
            FinalExitRuntimePreparation::AuthorityReleased => {}
            FinalExitRuntimePreparation::Pending => return self.pending_outcome(None),
            FinalExitRuntimePreparation::Blocked => return self.retained_outcome(),
        }

        match self.poll_extension_shutdown() {
            FinalExitExtensionShutdownProgress::Pending => self.pending_outcome(None),
            FinalExitExtensionShutdownProgress::Blocked => {
                let first_failure = self
                    .first_failure
                    .clone()
                    .expect("a blocked final-exit runtime records a failure");
                let outcome = LifecycleFinalExitOutcome::RetainedAtProcessBoundary {
                    first_failure,
                    blocked_windows: self.blocked_windows,
                    runtime_blocker: self.runtime_blocker.clone(),
                    leaked_unknown_targets: self.leaked_unknown_targets,
                };
                self.terminal = Some(outcome.clone());
                outcome
            }
            FinalExitExtensionShutdownProgress::Complete(receipt) => self.finish_teardown(receipt),
        }
    }

    fn lifecycle(&self) -> &ApplicationLifecycle<P> {
        self.lifecycle
            .as_ref()
            .expect("a non-terminal final exit retains its lifecycle")
    }

    fn lifecycle_mut(&mut self) -> &mut ApplicationLifecycle<P> {
        self.lifecycle
            .as_mut()
            .expect("a non-terminal final exit retains its lifecycle")
    }

    fn poll_active_extension_operation(&mut self) -> bool {
        let Some(operation) = self.lifecycle().extension_operation.as_ref() else {
            return true;
        };
        let kind = operation.kind();
        let extension = operation.extension();
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            self.lifecycle_mut().poll_extension_operation()
        }));
        let Some(outcome) = (match outcome {
            Ok(outcome) => outcome,
            Err(panic) => {
                let error = self.lifecycle().operation_panic_error();
                let _ = crate::task::dispose_panic_payload(panic);
                self.record_failure(LifecycleFinalExitError::ExtensionOperation {
                    kind,
                    extension,
                    error,
                });
                return self.lifecycle().extension_operation.is_none();
            }
        }) else {
            return true;
        };
        match outcome {
            LifecycleExtensionOperationOutcome::Pending { needs_repoll, .. } => {
                self.runtime_needs_repoll = needs_repoll;
                false
            }
            LifecycleExtensionOperationOutcome::Committed { .. } => true,
            LifecycleExtensionOperationOutcome::Rejected {
                kind,
                extension,
                value,
                error,
            }
            | LifecycleExtensionOperationOutcome::RecoveryRequired {
                kind,
                extension,
                value,
                error,
            } => {
                // A transaction that has already returned Pending crossed the runtime-owned close
                // gate, so no retryable Extension should re-emerge here. Retain any impossible
                // value at process boundary rather than running author Drop glue during final exit.
                if let Some(value) = value {
                    std::mem::forget(value);
                }
                self.record_failure(LifecycleFinalExitError::ExtensionOperation {
                    kind,
                    extension,
                    error,
                });
                self.lifecycle().extension_operation.is_none()
            }
        }
    }

    fn poll_extension_shutdown(&mut self) -> FinalExitExtensionShutdownProgress {
        let state = std::mem::replace(
            &mut self.extension_shutdown,
            FinalExitExtensionShutdown::Blocked,
        );
        let mut shutdown = match state {
            FinalExitExtensionShutdown::NotStarted => {
                let begun = catch_unwind(AssertUnwindSafe(|| {
                    self.lifecycle_mut()
                        .app
                        .as_mut()
                        .expect("an active lifecycle retains its Application")
                        .begin_lifecycle_extension_shutdown()
                }));
                match begun {
                    Ok(Ok(None)) => {
                        let receipt = LifecycleExtensionShutdownReceipt::empty();
                        self.extension_shutdown =
                            FinalExitExtensionShutdown::Complete(receipt.clone());
                        return FinalExitExtensionShutdownProgress::Complete(receipt);
                    }
                    Ok(Ok(Some(shutdown))) => shutdown,
                    Ok(Err(ExtensionError::SafePointBusy { .. })) => {
                        self.extension_shutdown = FinalExitExtensionShutdown::NotStarted;
                        return FinalExitExtensionShutdownProgress::Pending;
                    }
                    Ok(Err(error)) => {
                        self.block_extension_shutdown(
                            LifecycleFinalExitRuntimeBlocker::ExtensionShutdown(error.clone()),
                            LifecycleFinalExitError::ExtensionShutdown(error),
                        );
                        return FinalExitExtensionShutdownProgress::Blocked;
                    }
                    Err(panic) => {
                        self.request_final_exit_recovery();
                        let _ = crate::task::dispose_panic_payload(panic);
                        self.block_extension_shutdown(
                            LifecycleFinalExitRuntimeBlocker::ExtensionShutdownPanicked,
                            LifecycleFinalExitError::ExtensionShutdownPanicked,
                        );
                        return FinalExitExtensionShutdownProgress::Blocked;
                    }
                }
            }
            FinalExitExtensionShutdown::Pending(shutdown) => shutdown,
            FinalExitExtensionShutdown::Complete(receipt) => {
                self.extension_shutdown = FinalExitExtensionShutdown::Complete(receipt.clone());
                return FinalExitExtensionShutdownProgress::Complete(receipt);
            }
            FinalExitExtensionShutdown::Blocked => {
                self.extension_shutdown = FinalExitExtensionShutdown::Blocked;
                return FinalExitExtensionShutdownProgress::Blocked;
            }
        };

        let polled = catch_unwind(AssertUnwindSafe(|| {
            self.lifecycle_mut()
                .app
                .as_mut()
                .expect("an active lifecycle retains its Application")
                .poll_lifecycle_extension_shutdown(&mut shutdown)
        }));
        match polled {
            Ok(Poll::Pending) => {
                self.extension_shutdown = FinalExitExtensionShutdown::Pending(shutdown);
                FinalExitExtensionShutdownProgress::Pending
            }
            Ok(Poll::Ready(Ok(receipt))) => {
                self.extension_shutdown = FinalExitExtensionShutdown::Complete(receipt.clone());
                FinalExitExtensionShutdownProgress::Complete(receipt)
            }
            Ok(Poll::Ready(Err(rejected))) => {
                let error = rejected.reason().clone();
                for extension in rejected.into_extensions() {
                    std::mem::forget(extension);
                }
                self.block_extension_shutdown(
                    LifecycleFinalExitRuntimeBlocker::ExtensionShutdown(error.clone()),
                    LifecycleFinalExitError::ExtensionShutdown(error),
                );
                FinalExitExtensionShutdownProgress::Blocked
            }
            Err(panic) => {
                self.request_final_exit_recovery();
                let _ = crate::task::dispose_panic_payload(panic);
                self.block_extension_shutdown(
                    LifecycleFinalExitRuntimeBlocker::ExtensionShutdownPanicked,
                    LifecycleFinalExitError::ExtensionShutdownPanicked,
                );
                FinalExitExtensionShutdownProgress::Blocked
            }
        }
    }

    fn prepare_runtime_shutdown(&mut self) -> FinalExitRuntimePreparation {
        let before = self
            .lifecycle()
            .app
            .as_ref()
            .expect("an active lifecycle retains its Application")
            .try_lifecycle_window_ui_state();
        let Some(before) = before else {
            return FinalExitRuntimePreparation::Pending;
        };
        let authority_attached = self.lifecycle().authority.is_some();
        if !before.has_empty_ui_state() || before.ui_authority_attached != authority_attached {
            self.block_extension_shutdown(
                LifecycleFinalExitRuntimeBlocker::WindowUiProductsLive(before),
                LifecycleFinalExitError::WindowUiShutdownInvariant(before),
            );
            return FinalExitRuntimePreparation::Blocked;
        }
        if let Some(authority) = self.lifecycle_mut().authority.take()
            && let Err(panic) = catch_unwind(AssertUnwindSafe(|| drop(authority)))
        {
            let _ = crate::task::dispose_panic_payload(panic);
            self.block_extension_shutdown(
                LifecycleFinalExitRuntimeBlocker::AuthorityDropPanicked,
                LifecycleFinalExitError::AuthorityDropPanicked,
            );
            return FinalExitRuntimePreparation::Blocked;
        }
        let after = self
            .lifecycle()
            .app
            .as_ref()
            .expect("an active lifecycle retains its Application")
            .try_lifecycle_window_ui_state();
        let Some(after) = after else {
            return FinalExitRuntimePreparation::Pending;
        };
        if !after.has_empty_ui_state() || after.ui_authority_attached {
            self.block_extension_shutdown(
                LifecycleFinalExitRuntimeBlocker::WindowUiProductsLive(after),
                LifecycleFinalExitError::WindowUiShutdownInvariant(after),
            );
            return FinalExitRuntimePreparation::Blocked;
        }
        FinalExitRuntimePreparation::AuthorityReleased
    }

    fn block_extension_shutdown(
        &mut self,
        blocker: LifecycleFinalExitRuntimeBlocker,
        failure: LifecycleFinalExitError,
    ) {
        self.runtime_blocker.get_or_insert_with(|| Rc::new(blocker));
        self.record_failure(failure);
    }

    fn ensure_final_exit_gate(&mut self) -> FinalExitGateProgress {
        if self.gate_ready {
            return FinalExitGateProgress::Ready;
        }
        let gate = catch_unwind(AssertUnwindSafe(|| {
            self.lifecycle()
                .app
                .as_ref()
                .expect("an active lifecycle retains its Application")
                .begin_lifecycle_final_exit()
        }));
        match gate {
            Ok(LifecycleFinalExitGateState::Ready { recovery }) => {
                self.gate_ready = true;
                if let Some(reason) = recovery {
                    self.record_failure(LifecycleFinalExitError::RuntimeRecovery(reason));
                }
                FinalExitGateProgress::Ready
            }
            Ok(LifecycleFinalExitGateState::ExtensionClosing) => {
                FinalExitGateProgress::ExtensionClosing
            }
            Ok(LifecycleFinalExitGateState::Contended) => FinalExitGateProgress::Contended,
            Err(panic) => {
                self.request_final_exit_recovery();
                let _ = crate::task::dispose_panic_payload(panic);
                self.record_failure(LifecycleFinalExitError::RuntimeGatePanicked);
                FinalExitGateProgress::Contended
            }
        }
    }

    fn current_window(&self) -> Option<LifecycleWindowId> {
        self.window_order
            .iter()
            .copied()
            .skip(self.next_window)
            .find(|window| {
                self.lifecycle()
                    .windows
                    .contains_key(&window.platform_window())
            })
    }

    fn pending_outcome(&mut self, window: Option<LifecycleWindowId>) -> LifecycleFinalExitOutcome {
        let deadline = catch_unwind(AssertUnwindSafe(|| {
            self.lifecycle()
                .app
                .as_ref()
                .expect("an active lifecycle retains its Application")
                .next_quiescence_deadline()
        }));
        let next_deadline = match deadline {
            Ok(deadline) => deadline,
            Err(panic) => {
                self.request_final_exit_recovery();
                let _ = crate::task::dispose_panic_payload(panic);
                self.record_failure(LifecycleFinalExitError::RuntimeDrivePanicked);
                None
            }
        };
        LifecycleFinalExitOutcome::Pending {
            window,
            first_failure: self.first_failure.clone(),
            next_deadline,
            needs_repoll: self.runtime_needs_repoll,
        }
    }

    fn gate_pending_outcome(
        &mut self,
        window: Option<LifecycleWindowId>,
    ) -> LifecycleFinalExitOutcome {
        self.runtime_needs_repoll = true;
        LifecycleFinalExitOutcome::Pending {
            window,
            first_failure: self.first_failure.clone(),
            next_deadline: None,
            needs_repoll: true,
        }
    }

    fn drive_runtime(&mut self) {
        let poll = catch_unwind(AssertUnwindSafe(|| {
            self.lifecycle_mut()
                .app
                .as_mut()
                .expect("an active lifecycle retains its Application")
                .poll_async_work()
        }));
        match poll {
            Ok(poll) => self.runtime_needs_repoll = poll.needs_repoll(),
            Err(panic) => {
                self.runtime_needs_repoll = false;
                self.request_final_exit_recovery();
                let _ = crate::task::dispose_panic_payload(panic);
                self.record_failure(LifecycleFinalExitError::RuntimeDrivePanicked);
            }
        }
        let recovery = catch_unwind(AssertUnwindSafe(|| {
            self.lifecycle()
                .app
                .as_ref()
                .expect("an active lifecycle retains its Application")
                .runtime()
                .current_first_restart_reason()
        }));
        match recovery {
            Ok(Some(reason)) => {
                self.record_failure(LifecycleFinalExitError::RuntimeRecovery(reason));
            }
            Ok(None) => {}
            Err(panic) => {
                self.request_final_exit_recovery();
                let _ = crate::task::dispose_panic_payload(panic);
                self.record_failure(LifecycleFinalExitError::RuntimeDrivePanicked);
            }
        }
    }

    fn record_failure(&mut self, error: LifecycleFinalExitError) {
        let is_teardown_failure = !matches!(&error, LifecycleFinalExitError::RuntimeRecovery(_));
        if self.first_failure.is_none() {
            let error = Rc::new(error);
            self.first_failure = Some(Rc::clone(&error));
            if is_teardown_failure && self.first_teardown_failure.is_none() {
                self.first_teardown_failure = Some(error);
            }
        } else if is_teardown_failure && self.first_teardown_failure.is_none() {
            self.first_teardown_failure = Some(Rc::new(error));
        }
    }

    fn request_final_exit_recovery(&self) {
        if let Some(app) = self.lifecycle().app.as_ref() {
            app.request_ui_placement_work_restart_no_unwind();
        }
    }

    fn classify_unclosed_window(&self, id: LifecycleWindowId) -> FinalExitWindowDisposition {
        let Some(window) = self.lifecycle().windows.get(&id.platform_window()) else {
            return FinalExitWindowDisposition::Blocked;
        };

        if window.target_release_unknown {
            let exact_unknown_target = window.runtime_retired
                && window.root.is_none()
                && window.root_owner.is_none()
                && window.retirement.is_none()
                && window.publication == LifecycleWindowPublication::None;
            return if exact_unknown_target {
                FinalExitWindowDisposition::ForgetUnknownTarget
            } else {
                FinalExitWindowDisposition::Blocked
            };
        }

        if window.presentation_pending {
            return FinalExitWindowDisposition::Blocked;
        }

        if window.retirement_recovery || window.close_progress_blocked {
            return FinalExitWindowDisposition::Blocked;
        }

        if !window.runtime_retired {
            return if window.retirement.is_some() {
                FinalExitWindowDisposition::Retryable
            } else {
                FinalExitWindowDisposition::Blocked
            };
        }

        if window.root.is_some() && window.root_owner.is_none() {
            return FinalExitWindowDisposition::Blocked;
        }

        if window.root_owner.is_some() {
            return FinalExitWindowDisposition::Retryable;
        }

        let exact_retryable_target = window.root.is_none()
            && window.retirement.is_none()
            && window.publication == LifecycleWindowPublication::None;
        if exact_retryable_target {
            FinalExitWindowDisposition::Retryable
        } else {
            FinalExitWindowDisposition::Blocked
        }
    }

    fn forget_unknown_retired_window_target(
        &mut self,
        id: LifecycleWindowId,
    ) -> Result<(), LifecycleProtocolError> {
        let Some(window) = self.lifecycle_mut().windows.remove(&id.platform_window()) else {
            return Err(LifecycleProtocolError::WindowNotOpen {
                platform_window: id.platform_window(),
            });
        };
        let mut window = FailClosedTransfer::new(window);
        if window.id != id
            || !window.runtime_retired
            || !window.target_release_unknown
            || window.presentation_pending
        {
            self.lifecycle_mut()
                .windows
                .insert(window.id.platform_window(), window.take());
            return Err(LifecycleProtocolError::FinalExitTargetNotRetired { window: id.scope() });
        }
        if window.root.is_some()
            || window.root_owner.is_some()
            || window.retirement.is_some()
            || window.publication != LifecycleWindowPublication::None
        {
            self.lifecycle_mut()
                .windows
                .insert(window.id.platform_window(), window.take());
            return Err(LifecycleProtocolError::FinalExitWindowStateIncomplete {
                window: id.scope(),
            });
        }
        let LifecycleWindow { target, .. } = window.take();
        std::mem::forget(target);
        Ok(())
    }

    /// Returns `true` when the frozen quarantine coordinate reached a terminal disposition.
    fn process_quarantined_target(&mut self, platform_window: AppWindowId) -> bool {
        let target = self
            .lifecycle_mut()
            .quarantined_targets
            .remove(&platform_window);
        let Some(target) = target else {
            self.record_failure(LifecycleFinalExitError::Protocol(
                LifecycleProtocolError::QuarantinedTargetMissing { platform_window },
            ));
            return true;
        };
        match target {
            QuarantinedWindowTarget::AdmissionFailed { target, error } => {
                self.lifecycle_mut().quarantined_targets.insert(
                    platform_window,
                    QuarantinedWindowTarget::AdmissionFailed { target, error },
                );
                self.record_failure(LifecycleFinalExitError::QuarantinedTarget {
                    platform_window,
                    error: Rc::new(LifecycleTargetReleaseError::Admission(error)),
                });
                // This coordinate is terminal, but still retained in the same owner. Advancing
                // the iterator permits sibling cleanup; final teardown cannot report it empty.
                true
            }
            QuarantinedWindowTarget::PreparationOutcomeUnknown => {
                self.record_failure(LifecycleFinalExitError::QuarantinedTarget {
                    platform_window,
                    error: Rc::new(LifecycleTargetReleaseError::PreparationPanicked {
                        platform_window,
                    }),
                });
                self.leaked_unknown_targets += 1;
                true
            }
            QuarantinedWindowTarget::OpeningOutcomeUnknown(target) => {
                self.record_failure(LifecycleFinalExitError::QuarantinedTarget {
                    platform_window,
                    error: Rc::new(LifecycleTargetReleaseError::OpeningPanicked {
                        platform_window,
                    }),
                });
                std::mem::forget(target);
                self.leaked_unknown_targets += 1;
                true
            }
            QuarantinedWindowTarget::ReleaseOutcomeUnknown(target) => {
                self.record_failure(LifecycleFinalExitError::QuarantinedTarget {
                    platform_window,
                    error: Rc::new(LifecycleTargetReleaseError::ReleasePanicked {
                        platform_window,
                    }),
                });
                std::mem::forget(target);
                self.leaked_unknown_targets += 1;
                true
            }
            QuarantinedWindowTarget::Retryable(target) => {
                let mut target = FailClosedTransfer::new(target);
                let release = catch_unwind(AssertUnwindSafe(|| {
                    self.lifecycle_mut()
                        .port
                        .as_mut()
                        .expect("an active lifecycle retains its platform port")
                        .release_window_target(&mut target)
                }));
                match release {
                    Ok(Ok(())) => {
                        let target = target.take();
                        if let Err(panic) = catch_unwind(AssertUnwindSafe(|| drop(target))) {
                            self.request_final_exit_recovery();
                            let _ = crate::task::dispose_panic_payload(panic);
                            self.record_failure(
                                LifecycleFinalExitError::QuarantinedTargetReleasedWithRecovery {
                                    platform_window,
                                },
                            );
                        }
                        true
                    }
                    Ok(Err(error)) => {
                        self.lifecycle_mut().quarantined_targets.insert(
                            platform_window,
                            QuarantinedWindowTarget::Retryable(target.take()),
                        );
                        self.request_final_exit_recovery();
                        self.record_failure(LifecycleFinalExitError::QuarantinedTarget {
                            platform_window,
                            error: Rc::new(LifecycleTargetReleaseError::Release(error)),
                        });
                        false
                    }
                    Err(panic) => {
                        self.request_final_exit_recovery();
                        let _ = crate::task::dispose_panic_payload(panic);
                        self.record_failure(LifecycleFinalExitError::QuarantinedTarget {
                            platform_window,
                            error: Rc::new(LifecycleTargetReleaseError::ReleasePanicked {
                                platform_window,
                            }),
                        });
                        std::mem::forget(target.take());
                        self.leaked_unknown_targets += 1;
                        true
                    }
                }
            }
        }
    }

    fn finish_teardown(
        &mut self,
        receipt: LifecycleExtensionShutdownReceipt,
    ) -> LifecycleFinalExitOutcome {
        let remaining_windows = self.lifecycle().windows.len();
        let remaining_quarantined_targets = self.lifecycle().quarantined_targets.len();
        if let Some(operation) = self.lifecycle().extension_operation.as_ref() {
            self.record_failure(LifecycleFinalExitError::Protocol(
                LifecycleProtocolError::ExtensionOperationPending {
                    extension: operation.extension(),
                },
            ));
            return self.retained_outcome();
        }
        if remaining_windows != 0 || remaining_quarantined_targets != 0 {
            self.record_failure(LifecycleFinalExitError::Protocol(
                LifecycleProtocolError::FinalExitStateNotEmpty {
                    windows: remaining_windows,
                    quarantined_targets: remaining_quarantined_targets,
                },
            ));
            self.blocked_windows += remaining_windows;
            let first_failure = self
                .first_failure
                .clone()
                .expect("an incomplete final-exit state records a protocol failure");
            let outcome = LifecycleFinalExitOutcome::RetainedAtProcessBoundary {
                first_failure,
                blocked_windows: self.blocked_windows,
                runtime_blocker: self.runtime_blocker.clone(),
                leaked_unknown_targets: self.leaked_unknown_targets,
            };
            self.terminal = Some(outcome.clone());
            return outcome;
        }

        let shutdown_state = self
            .lifecycle()
            .app
            .as_ref()
            .expect("an active lifecycle retains its Application")
            .try_lifecycle_runtime_shutdown_state(&receipt);
        let Some(shutdown_state) = shutdown_state else {
            return self.pending_outcome(None);
        };
        if !shutdown_state.is_terminal() {
            self.block_extension_shutdown(
                LifecycleFinalExitRuntimeBlocker::ExtensionShutdownInvariant(shutdown_state),
                LifecycleFinalExitError::ExtensionShutdownInvariant,
            );
            return self.retained_outcome();
        }

        if let Some(port) = self.lifecycle_mut().port.take()
            && let Err(panic) = catch_unwind(AssertUnwindSafe(|| drop(port)))
        {
            let _ = crate::task::dispose_panic_payload(panic);
            self.record_failure(LifecycleFinalExitError::PortDropPanicked);
        }
        if let Some(app) = self.lifecycle_mut().app.take()
            && let Err(panic) = catch_unwind(AssertUnwindSafe(|| drop(app)))
        {
            let _ = crate::task::dispose_panic_payload(panic);
            self.record_failure(LifecycleFinalExitError::ApplicationDropPanicked);
        }

        let outcome = match self.first_failure.clone() {
            Some(first_failure) => LifecycleFinalExitOutcome::ExitedWithFailure {
                first_failure,
                leaked_unknown_targets: self.leaked_unknown_targets,
            },
            None => LifecycleFinalExitOutcome::Exited,
        };
        self.terminal = Some(outcome.clone());
        outcome
    }

    fn retained_outcome(&mut self) -> LifecycleFinalExitOutcome {
        let first_failure = self
            .first_failure
            .clone()
            .expect("a retained final exit records one exact failure");
        let outcome = LifecycleFinalExitOutcome::RetainedAtProcessBoundary {
            first_failure,
            blocked_windows: self.blocked_windows,
            runtime_blocker: self.runtime_blocker.clone(),
            leaked_unknown_targets: self.leaked_unknown_targets,
        };
        self.terminal = Some(outcome.clone());
        outcome
    }

    #[cfg(test)]
    fn app(&self) -> &Application {
        self.lifecycle()
            .app
            .as_ref()
            .expect("an active final exit retains its Application")
    }

    #[cfg(test)]
    fn port_mut(&mut self) -> &mut P {
        self.lifecycle_mut()
            .port
            .as_mut()
            .expect("an active final exit retains its platform port")
    }

    #[cfg(test)]
    fn skip_authority_runtime_release_on_drop(&mut self) {
        self.lifecycle_mut()
            .authority
            .as_mut()
            .expect("an active final exit retains its UI authority")
            .skip_runtime_release_on_drop_for_test();
    }
}

impl<P: ApplicationLifecyclePort> ExtensionControllerBackend for ApplicationLifecycle<P> {
    fn install(&mut self, extension: Extension) -> ExtensionControllerInstallOutcome {
        self.install_extension_through_controller(extension)
    }

    fn replace(&mut self, extension: Extension) -> ExtensionControllerReplaceOutcome {
        self.replace_extension_through_controller(extension)
    }

    fn uninstall(&mut self, extension: ExtensionId) -> ExtensionControllerUninstallOutcome {
        self.uninstall_extension_through_controller(extension)
    }

    fn poll(&mut self, operation: ExtensionControllerOperation) -> ExtensionControllerPollOutcome {
        self.poll_extension_through_controller(operation)
    }
}

impl<P: ApplicationLifecyclePort> Drop for ApplicationLifecycle<P> {
    fn drop(&mut self) {
        if self.windows.is_empty()
            && self.quarantined_targets.is_empty()
            && self.extension_operation.is_none()
            && self.port.is_none()
            && self.authority.is_none()
            && self.app.is_none()
        {
            return;
        }
        if let Some(app) = self.app.as_ref() {
            app.request_ui_placement_work_restart_no_unwind();
        }
        // An unresolved target has no authenticated release acknowledgement. Leaking the entire
        // connected state is the fail-closed fallback until the explicit final-exit transaction
        // lands; automatic field Drop could otherwise run platform or user destructors out of
        // protocol order, or double-release a target whose panic outcome is unknown.
        std::mem::forget(std::mem::take(&mut self.windows));
        std::mem::forget(std::mem::take(&mut self.quarantined_targets));
        self.extension_operation = None;
        std::mem::forget(self.port.take());
        std::mem::forget(self.authority.take());
        std::mem::forget(self.app.take());
    }
}

#[cfg(test)]
mod tests {
    mod initial_health;
    mod render_occluded;

    use std::cell::{Cell, RefCell};
    use std::pin::Pin;
    use std::rc::Rc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use std::task::{Context, Poll, Waker};

    use slotmap::KeyData;

    use super::*;
    use crate::ExecCapabilities;
    use crate::execution::{
        DispatchPriority, Dispatcher, FutureDrain, FutureDrainClaimed, FutureSpawnRejectReason,
        FutureSpawnRejected, FutureSpawner, Runnable, SendDriver, SendDriverPermit,
    };
    use crate::extension::{
        ExtensionBuilderReplacementPolicy, ExtensionContributionKind, ExtensionFailure,
        ExtensionManifest, ExtensionRegistrar, ExtensionVersion, LocalContributionKey,
        ScopeFactorySelector, scoped_task,
    };
    use crate::owner::{OwnerKind, OwnerState};
    use crate::resource::{
        Resource, ResourceId, ResourceProviderAuthority, ResourceRetention, ResourceSchema,
        ResourceSchemaSnapshot, ResourceScopes, ResourceSnapshotScope, ScopeKind,
    };
    use crate::subscription::source::{
        Source, SourceActivation, SourceActivationError, SourceActivationReceipt, SourceCodec,
        SourceDecodeError, SourceDriverKind, SourceKindId, byte_channel,
    };
    use crate::task::{Task, TaskCancellation};
    use crate::window_publication::InitialWindowPublicationBatchCommitOutcome;
    use crate::window_publication::{
        PreparedInitialWindowPublicationBatch, WindowPublicationPostCommit,
        WindowSubscriptionActivationOutcome, WindowUiRetention, WindowUiRetentionFinish,
    };

    #[derive(Default)]
    struct LifecycleTestDispatcher;

    unsafe impl Dispatcher for LifecycleTestDispatcher {
        fn dispatch_on_main_thread(&self, task: Runnable) {
            task();
        }

        fn dispatch_background(&self, task: Runnable, _priority: DispatchPriority) {
            task();
        }

        fn dispatch_after(&self, _delay: std::time::Duration, task: Runnable) {
            task();
        }

        fn wake(&self, _window: Option<AppWindowId>) {}

        fn exec_capabilities(&self) -> ExecCapabilities {
            ExecCapabilities::default()
        }
    }

    #[derive(Clone, Default)]
    struct RetainedSpawner {
        drivers: Arc<Mutex<Vec<SendDriver>>>,
    }

    unsafe impl FutureSpawner for RetainedSpawner {
        fn spawn_send(&self, driver: SendDriver) -> Result<(), FutureSpawnRejected<SendDriver>> {
            self.drivers
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push(driver);
            Ok(())
        }

        fn reserve_send(&self) -> Result<SendDriverPermit, FutureSpawnRejectReason> {
            let drivers = Arc::clone(&self.drivers);
            Ok(unsafe {
                SendDriverPermit::new(
                    move |driver| {
                        drivers
                            .lock()
                            .unwrap_or_else(|poisoned| poisoned.into_inner())
                            .push(driver);
                    },
                    || {},
                )
            })
        }

        fn begin_close(&self) -> Result<FutureDrain, FutureDrainClaimed> {
            Ok(Box::pin(std::future::ready(Ok(()))))
        }
    }

    impl RetainedSpawner {
        fn poll_drivers(&self) -> Vec<Poll<()>> {
            let mut drivers = self
                .drivers
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let mut outcomes = Vec::with_capacity(drivers.len());
            drivers.retain_mut(|driver| {
                let mut cx = Context::from_waker(Waker::noop());
                let outcome = Pin::new(driver).poll(&mut cx);
                outcomes.push(outcome);
                outcome.is_pending()
            });
            outcomes
        }

        fn drop_all(&self) {
            self.drivers
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .clear();
        }
    }

    #[derive(Debug)]
    struct FakeTarget {
        platform_window: AppWindowId,
        released: bool,
        drops: Option<Rc<Cell<usize>>>,
        panic_if_dropped_unreleased: bool,
        panic_on_drop: bool,
    }

    impl Drop for FakeTarget {
        fn drop(&mut self) {
            if let Some(drops) = &self.drops {
                drops.set(drops.get() + 1);
            }
            assert!(
                !self.panic_if_dropped_unreleased || self.released,
                "an unacknowledged target was dropped"
            );
            assert!(!self.panic_on_drop, "target wrapper destructor failed");
        }
    }

    #[derive(Default)]
    struct FakePort {
        render_error: Option<LifecyclePortError>,
        restart_during_render: bool,
        initial_health_calls: usize,
        fail_initial_health_at: Option<(usize, LifecyclePortError)>,
        panic_initial_health_at: Option<usize>,
        prepared: usize,
        released: usize,
        release_attempts: usize,
        retirement_begun: usize,
        retirement_polls: usize,
        retirement_pending_polls: usize,
        republish_attempts: usize,
        republish_batches: Vec<(WindowPublicationId, Vec<ViewPlacementId>)>,
        fail_prepare: bool,
        fail_prepare_at: Option<usize>,
        fail_release: bool,
        panic_prepare: bool,
        panic_release: bool,
        panic_release_after_side_effect: bool,
        target_drops: Option<Rc<Cell<usize>>>,
        panic_if_target_dropped_unreleased: bool,
        panic_on_target_drop: bool,
        skip_runtime_retirement: bool,
        fail_retirement: bool,
        panic_retirement: bool,
        panic_republish: bool,
        panic_head_query_after_republish: bool,
        active_retirement: Option<(u64, LifecycleWindowId, LifecycleWindowPublication)>,
        retirement_order: Option<Rc<RefCell<Vec<AppWindowId>>>>,
        release_attempt_observer: Option<Rc<Cell<usize>>>,
        ui_retentions: HashMap<AppWindowId, WindowUiRetention>,
        _drop_probe: Option<PortDropProbe>,
    }

    struct PortDropProbe {
        drops: Rc<Cell<usize>>,
        panic_on_drop: bool,
    }

    #[derive(Debug)]
    struct StaticBatchDecodeDropProbe(Rc<Cell<usize>>);

    impl Drop for StaticBatchDecodeDropProbe {
        fn drop(&mut self) {
            self.0.set(self.0.get().saturating_add(1));
        }
    }

    impl PortDropProbe {
        fn new(drops: Rc<Cell<usize>>) -> Self {
            Self {
                drops,
                panic_on_drop: false,
            }
        }

        fn panicking(drops: Rc<Cell<usize>>) -> Self {
            Self {
                drops,
                panic_on_drop: true,
            }
        }
    }

    impl Drop for PortDropProbe {
        fn drop(&mut self) {
            self.drops.set(self.drops.get() + 1);
            assert!(!self.panic_on_drop, "lifecycle port destructor failed");
        }
    }

    const PREPARE_ERROR: LifecyclePortError = LifecyclePortError::new(1);
    const RELEASE_ERROR: LifecyclePortError = LifecyclePortError::new(2);
    const PUBLISH_ERROR: LifecyclePortError = LifecyclePortError::new(3);
    const MANAGED_EXTENSION: ExtensionId = ExtensionId::from_u128(0x1a11);
    const SECOND_MANAGED_EXTENSION: ExtensionId = ExtensionId::from_u128(0x1a15);
    const MANAGED_RESOURCE_KEY: LocalContributionKey = LocalContributionKey::from_u128(0x1a12);
    const RAW_CAPABILITY_KEY: LocalContributionKey = LocalContributionKey::from_u128(0x1a13);
    const MANAGED_RESOURCE: Resource<u32> = Resource::new(
        ResourceId::from_u128(0x1a14),
        "lifecycle-managed-resource",
        ResourceSchema::new("lifecycle-managed-resource", 1),
        ResourceScopes::APP,
        ResourceRetention::Transient,
    )
    .provided_by_extension(MANAGED_EXTENSION);
    const RUNTIME_APP_RESOURCE: Resource<u32> = Resource::new(
        ResourceId::from_u128(0x1a17),
        "lifecycle-runtime-app-resource",
        ResourceSchema::new("lifecycle-runtime-app-resource", 1),
        ResourceScopes::APP,
        ResourceRetention::Transient,
    );
    const SECOND_MANAGED_RESOURCE: Resource<CountedExtensionValue> = Resource::new(
        ResourceId::from_u128(0x1a16),
        "lifecycle-managed-counted-resource",
        ResourceSchema::new("lifecycle-managed-counted-resource", 1),
        ResourceScopes::APP,
        ResourceRetention::Transient,
    )
    .provided_by_extension(SECOND_MANAGED_EXTENSION);

    #[allow(non_upper_case_globals)]
    struct FakeError;

    #[allow(non_upper_case_globals)]
    impl FakeError {
        const Prepare: LifecyclePortError = PREPARE_ERROR;
        const Release: LifecyclePortError = RELEASE_ERROR;
        const Publish: LifecyclePortError = PUBLISH_ERROR;
    }

    struct PanicRoot {
        drops: Rc<Cell<usize>>,
    }

    impl Drop for PanicRoot {
        fn drop(&mut self) {
            self.drops.set(self.drops.get() + 1);
            panic!("root destructor failed");
        }
    }

    struct CountedRoot {
        drops: Rc<Cell<usize>>,
    }

    impl Drop for CountedRoot {
        fn drop(&mut self) {
            self.drops.set(self.drops.get() + 1);
        }
    }

    struct CountedExtensionValue {
        drops: Rc<Cell<usize>>,
    }

    impl Drop for CountedExtensionValue {
        fn drop(&mut self) {
            self.drops.set(self.drops.get() + 1);
        }
    }

    struct FailingBootstrapSource;

    struct PanickingBootstrapSource;

    struct LateFailingBootstrapSource;

    struct SubmittedThenPanickingBootstrapSource {
        unregister_ready: Arc<AtomicBool>,
    }

    macro_rules! impl_bootstrap_source_codec {
        ($source:ty, $kind:expr) => {
            impl SourceCodec for $source {
                type Event = ();
                const KIND: SourceKindId = SourceKindId::from_u128($kind);
                const SCHEMA: u32 = 1;

                fn decode(_payload: Arc<[u8]>) -> Result<Self::Event, SourceDecodeError> {
                    Ok(())
                }
            }
        };
    }

    impl_bootstrap_source_codec!(FailingBootstrapSource, 0x1a20);
    impl_bootstrap_source_codec!(PanickingBootstrapSource, 0x1a21);
    impl_bootstrap_source_codec!(LateFailingBootstrapSource, 0x1a22);
    impl_bootstrap_source_codec!(SubmittedThenPanickingBootstrapSource, 0x1a23);

    unsafe impl Source for FailingBootstrapSource {
        fn driver_kind(&self) -> SourceDriverKind {
            SourceDriverKind::Send
        }

        fn canonical_config(&self) -> Arc<[u8]> {
            Arc::from([])
        }

        fn activate(
            self,
            _activation: SourceActivation,
        ) -> Result<SourceActivationReceipt, SourceActivationError> {
            Err(SourceActivationError::new(
                "bootstrap source activation failed",
            ))
        }
    }

    unsafe impl Source for PanickingBootstrapSource {
        fn driver_kind(&self) -> SourceDriverKind {
            SourceDriverKind::Send
        }

        fn canonical_config(&self) -> Arc<[u8]> {
            Arc::from([])
        }

        fn activate(
            self,
            _activation: SourceActivation,
        ) -> Result<SourceActivationReceipt, SourceActivationError> {
            panic!("bootstrap source activation panicked");
        }
    }

    unsafe impl Source for LateFailingBootstrapSource {
        fn driver_kind(&self) -> SourceDriverKind {
            SourceDriverKind::Send
        }

        fn canonical_config(&self) -> Arc<[u8]> {
            Arc::from([])
        }

        fn activate(
            self,
            _activation: SourceActivation,
        ) -> Result<SourceActivationReceipt, SourceActivationError> {
            std::thread::sleep(std::time::Duration::from_millis(10));
            Err(SourceActivationError::new(
                "late bootstrap source activation failed",
            ))
        }
    }

    unsafe impl Source for SubmittedThenPanickingBootstrapSource {
        fn driver_kind(&self) -> SourceDriverKind {
            SourceDriverKind::Send
        }

        fn canonical_config(&self) -> Arc<[u8]> {
            Arc::from([])
        }

        fn activate(
            self,
            activation: SourceActivation,
        ) -> Result<SourceActivationReceipt, SourceActivationError> {
            let ready = Arc::clone(&self.unregister_ready);
            let _activated = activation.into_send()?.submit_unregister(move || {
                std::future::poll_fn(move |_| {
                    if ready.load(Ordering::Acquire) {
                        Poll::Ready(Ok(()))
                    } else {
                        Poll::Pending
                    }
                })
            })?;
            panic!("bootstrap source panicked after submitting unregister")
        }
    }

    impl ApplicationLifecyclePort for FakePort {
        type WindowTarget = FakeTarget;

        fn check_initial_window_target(
            &mut self,
            _target: &mut Self::WindowTarget,
        ) -> Result<(), LifecyclePortError> {
            self.initial_health_calls += 1;
            assert!(
                self.panic_initial_health_at != Some(self.initial_health_calls),
                "initial target health hook panicked",
            );
            if let Some((call, error)) = self.fail_initial_health_at
                && self.initial_health_calls == call
            {
                return Err(error);
            }
            Ok(())
        }

        fn prepare_window_target(
            &mut self,
            platform_window: AppWindowId,
        ) -> Result<Self::WindowTarget, LifecyclePortError> {
            assert!(!self.panic_prepare, "target preparation panicked");
            if self.fail_prepare
                || self
                    .fail_prepare_at
                    .is_some_and(|attempt| attempt == self.prepared + 1)
            {
                return Err(PREPARE_ERROR);
            }
            self.prepared += 1;
            Ok(FakeTarget {
                platform_window,
                released: false,
                drops: self.target_drops.clone(),
                panic_if_dropped_unreleased: self.panic_if_target_dropped_unreleased,
                panic_on_drop: self.panic_on_target_drop,
            })
        }

        fn release_window_target(
            &mut self,
            target: &mut Self::WindowTarget,
        ) -> Result<(), LifecyclePortError> {
            self.release_attempts += 1;
            if let Some(attempts) = &self.release_attempt_observer {
                attempts.set(attempts.get() + 1);
            }
            assert!(!self.panic_release, "target release panicked");
            if self.fail_release {
                return Err(RELEASE_ERROR);
            }
            target.released = true;
            assert!(
                !self.panic_release_after_side_effect,
                "target release panicked after its external side effect"
            );
            self.released += 1;
            Ok(())
        }

        fn begin_window_retirement(
            &mut self,
            _app: &mut Application,
            _authority: &WindowUiAuthority,
            target: &mut Self::WindowTarget,
            retirement: &LifecycleWindowRetirementToken,
            window: LifecycleWindowId,
            publication: LifecycleWindowPublication,
        ) -> Result<(), LifecyclePortError> {
            assert_eq!(target.platform_window, window.platform_window());
            self.retirement_begun += 1;
            if let Some(order) = &self.retirement_order {
                order.borrow_mut().push(window.platform_window());
            }
            if self.fail_retirement {
                return Err(RELEASE_ERROR);
            }
            self.active_retirement = Some((retirement.raw(), window, publication));
            Ok(())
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
            assert!(!self.panic_retirement, "Window retirement panicked");
            assert_eq!(target.platform_window, window.platform_window());
            assert_eq!(
                self.active_retirement,
                Some((retirement.raw(), window, publication))
            );
            self.retirement_polls += 1;
            if self.retirement_pending_polls != 0 {
                self.retirement_pending_polls -= 1;
                return LifecycleWindowRetirement::Pending;
            }
            let mut recovery_required = app.restart_reason().is_some();
            if !self.skip_runtime_retirement {
                match app
                    .close_lifecycle_managed_platform_window(authority, window.platform_window())
                {
                    Ok(retired) => assert_eq!(retired, window.scope()),
                    Err(WindowPublicationError::UiWindowRetirementPending { window: pending })
                        if pending == window.scope() =>
                    {
                        if let Some(retention) =
                            self.ui_retentions.remove(&window.platform_window())
                        {
                            // SAFETY: the fake sibling product retains no field other than this
                            // receipt, and runtime retirement already removed the exact head.
                            let _ = unsafe { retention.release_after_cleanup() };
                        }
                        return LifecycleWindowRetirement::Pending;
                    }
                    Err(error) => panic!("fake Window retirement failed: {error}"),
                }
                if let Some(retention) = self.ui_retentions.remove(&window.platform_window()) {
                    // SAFETY: the fake sibling product retains no field other than this receipt.
                    recovery_required |= matches!(
                        unsafe { retention.release_after_cleanup() },
                        WindowUiRetentionFinish::RestartRequired
                    );
                }
            }
            LifecycleWindowRetirement::Retired {
                recovery_required: recovery_required || app.restart_reason().is_some(),
            }
        }
    }

    impl ApplicationLifecycleInputPort for FakePort {
        fn republish_window(
            &mut self,
            app: &mut Application,
            _authority: &WindowUiAuthority,
            target: &mut Self::WindowTarget,
            window: LifecycleWindowId,
            invalidations: &LifecycleWindowInvalidationBatch,
        ) -> Result<WindowPublicationId, LifecyclePortError> {
            assert_eq!(target.platform_window, window.platform_window());
            let publication = invalidations.publication_id();
            assert!(!invalidations.placements().is_empty());
            assert_eq!(
                app.window_publication_head(window.scope()),
                Ok(Some(publication))
            );
            self.republish_attempts = self.republish_attempts.saturating_add(1);
            self.republish_batches
                .push((publication, invalidations.placements().to_vec()));
            assert!(!self.panic_republish, "Window republication panicked");
            if self.panic_head_query_after_republish {
                app.panic_next_window_publication_head_query_for_test();
            }
            Err(PUBLISH_ERROR)
        }

        fn dispatch_window_event(
            &mut self,
            _app: &mut Application,
            _authority: &WindowUiAuthority,
            target: &mut Self::WindowTarget,
            window: LifecycleWindowId,
            _publication: LifecycleWindowPublication,
            _event: &Event,
        ) -> Result<(), LifecyclePortError> {
            assert_eq!(target.platform_window, window.platform_window());
            Err(PUBLISH_ERROR)
        }
    }

    fn platform_window(raw: u64) -> AppWindowId {
        AppWindowId::from(KeyData::from_ffi(raw))
    }

    fn request(raw: u64) -> LifecycleWindowRequest {
        LifecycleWindowRequest::new(
            platform_window(raw),
            ScopeKey::from_u128(raw as u128),
            format!("window-{raw}"),
            None,
        )
    }

    fn commit_initial_root<T: 'static>(
        app: &mut Application,
        authority: &WindowUiAuthority,
        id: LifecycleWindowId,
        entity: Entity<T>,
    ) -> InitialWindowPublication<LifecyclePortError> {
        let draft = app.begin_window_publication(authority, id.scope()).unwrap();
        let publication = draft.id();
        let (root_placement, attempt) = app
            .begin_initial_window_root_render(&draft, &entity)
            .unwrap();
        let attempt = attempt.seal();
        let activation = unsafe {
            app.prepare_window_publication(authority, draft, vec![attempt])
                .unwrap()
                .publish_code_free_for_test()
        };
        let (receipt, outcome) = activation
            .complete_initial_root(&entity, root_placement)
            .unwrap();
        assert_eq!(outcome, WindowSubscriptionActivationOutcome::Activated);
        debug_assert_eq!(receipt.publication(), publication);
        InitialWindowPublication::Committed { receipt }
    }

    fn commit_initial_root_batch<T: 'static>(
        cx: &mut LifecycleInitialWindowBatchPublishCx<'_, FakePort, T>,
    ) -> LifecycleInitialWindowBatchPublishOutcome<T> {
        let mut candidates = Vec::with_capacity(cx.len());
        let mut reifiers = Vec::with_capacity(cx.len());
        for index in 0..cx.len() {
            let id = cx
                .window(index)
                .expect("the staged Window coordinate exists");
            let root = cx
                .take_root(index)
                .expect("the staged root transfers exactly once");
            let candidate = {
                let (app, authority) = cx.application_and_authority();
                let draft = app.begin_window_publication(authority, id.scope()).unwrap();
                let (root_placement, attempt) =
                    app.begin_initial_window_root_render(&draft, &root).unwrap();
                let prepared = app
                    .prepare_window_publication(authority, draft, vec![attempt.seal()])
                    .unwrap();
                // SAFETY: the fake product is runtime-only and retains no external sibling or
                // source.
                unsafe {
                    prepared
                        .into_initial_window_batch_candidate(root, root_placement)
                        .unwrap_or_else(|_| {
                            panic!("the fake initial candidate must enter its batch")
                        })
                }
            };
            let (candidate, reifier) = candidate;
            candidates.push(candidate);
            reifiers.push(reifier);
        }
        let first = candidates.remove(0);
        let batch = PreparedInitialWindowPublicationBatch::new(first, candidates)
            .unwrap_or_else(|rejected| panic!("initial batch rejected: {}", rejected.reason()));
        let (_, authorization) = cx
            .take_port_and_ui_authorization()
            .expect("one lifecycle callback issues one UI authorization");
        let receipt = authorization.into_receipt();
        {
            let (app, authority) = cx.application_and_authority();
            match batch
                .reserve_head_commit(app, authority)
                .unwrap_or_else(|rejected| {
                    panic!("initial batch reservation rejected: {}", rejected.reason())
                })
                .publish_and_accept()
            {
                InitialWindowPublicationBatchCommitOutcome::Accepted(accepted) => {
                    LifecycleInitialWindowBatchPublishOutcome::accepted(receipt, accepted)
                }
                InitialWindowPublicationBatchCommitOutcome::RecoveryRequired(committed) => {
                    LifecycleInitialWindowBatchPublishOutcome::recovery_required(receipt, committed)
                }
                InitialWindowPublicationBatchCommitOutcome::Rejected(rejected) => {
                    let (error, roots) = rejected
                        .abort()
                        .unwrap_or_else(|error| panic!("initial batch abort failed: {error}"));
                    let _ = error;
                    let roots = roots
                        .into_iter()
                        .zip(reifiers)
                        .map(|(root, reifier)| {
                            reifier.restore(root).unwrap_or_else(|_| {
                                panic!("the exact fake root reifier must match")
                            })
                        })
                        .collect();
                    LifecycleInitialWindowBatchPublishOutcome::precommit_rejected(
                        receipt,
                        roots,
                        PREPARE_ERROR,
                    )
                }
            }
        }
    }

    fn commit_initial_root_observing_managed_resource<T: 'static>(
        port: &mut FakePort,
        app: &mut Application,
        authority: &WindowUiAuthority,
        id: LifecycleWindowId,
        entity: Entity<T>,
        expected: u32,
    ) -> InitialWindowPublication<LifecyclePortError> {
        let draft = app.begin_window_publication(authority, id.scope()).unwrap();
        let publication = draft.id();
        let (root_placement, mut attempt) = app
            .begin_initial_window_root_render(&draft, &entity)
            .unwrap();
        assert_eq!(
            attempt
                .read_resource(MANAGED_RESOURCE, |value| *value)
                .unwrap(),
            expected
        );
        let mut prepared = app
            .prepare_window_publication(authority, draft, vec![attempt.seal()])
            .unwrap();
        let mut attribution = prepared.take_external_ui_product_attribution().unwrap();
        // SAFETY: this fake sibling retains only the framework-issued retention receipt. The
        // runtime-derived inventory already contains the exact Resource provider origin.
        unsafe { attribution.mark_complete() };
        let (prepared, retention) =
            unsafe { prepared.register_external_ui_retention_with_attribution(attribution) }
                .unwrap();
        let replaced = port.ui_retentions.insert(id.platform_window(), retention);
        assert!(replaced.is_none());
        let activation = match prepared.publish().unwrap() {
            WindowPublicationPostCommit::Ready(activation) => activation,
            WindowPublicationPostCommit::RetirementRequired(_) => {
                panic!("the first retained publication cannot require retirement")
            }
        };
        let (receipt, outcome) = activation
            .complete_initial_root(&entity, root_placement)
            .unwrap();
        assert_eq!(outcome, WindowSubscriptionActivationOutcome::Activated);
        debug_assert_eq!(receipt.publication(), publication);
        InitialWindowPublication::Committed { receipt }
    }

    fn open_committed_window(
        lifecycle: &mut ApplicationLifecycle<FakePort>,
        raw: u64,
    ) -> LifecycleWindowId {
        open_committed_window_request(lifecycle, request(raw), raw)
    }

    fn open_committed_window_request(
        lifecycle: &mut ApplicationLifecycle<FakePort>,
        request: LifecycleWindowRequest,
        root: u64,
    ) -> LifecycleWindowId {
        match lifecycle.open_initial_window(request, root, |_, app, authority, _, id, entity| {
            commit_initial_root(app, authority, id, entity)
        }) {
            LifecycleWindowOpenOutcome::Committed { window } => window,
            _ => panic!("the fake Window must commit"),
        }
    }

    fn mutate_lifecycle_root(
        lifecycle: &mut ApplicationLifecycle<FakePort>,
        window: LifecycleWindowId,
    ) {
        let root = lifecycle
            .window(window.platform_window())
            .and_then(|window| window.root.as_ref())
            .map(Entity::id)
            .expect("one committed lifecycle Window retains its root Entity");
        let scope = lifecycle.app().app_scope();
        lifecycle
            .app_mut()
            .update_entity_by_id::<u64, _>(
                root,
                scope,
                "lifecycle frame invalidation",
                |value, _| {
                    *value = value.saturating_add(1);
                },
            )
            .expect("the lifecycle root remains updateable before retirement");
    }

    #[test]
    fn lifecycle_frame_rejection_restores_exact_invalidation_for_retry() {
        let mut lifecycle =
            attach_bootstrap(ApplicationLifecycleBootstrap::new(FakePort::default()));
        let window = open_committed_window(&mut lifecycle, 790);
        mutate_lifecycle_root(&mut lifecycle, window);

        assert_eq!(
            lifecycle.republish_invalidated_windows(),
            LifecycleWindowFrameOutcome::Rejected {
                window,
                published: 0,
            }
        );
        assert_eq!(lifecycle.port().republish_attempts, 1);
        assert_eq!(lifecycle.app().restart_reason(), None);
        let first_batch = lifecycle
            .port()
            .republish_batches
            .first()
            .cloned()
            .expect("one rejected frame retains the exact attempted placement batch");
        assert_eq!(first_batch.1.len(), 1);
        lifecycle
            .app()
            .validate_current_view_placement_batch_for_ui(first_batch.0, &first_batch.1)
            .expect("the rejected batch still names exact current placement membership");

        assert_eq!(
            lifecycle.republish_invalidated_windows(),
            LifecycleWindowFrameOutcome::Rejected {
                window,
                published: 0,
            }
        );
        assert_eq!(lifecycle.port().republish_attempts, 2);
        assert_eq!(lifecycle.port().republish_batches[1], first_batch);
        assert_eq!(lifecycle.app().restart_reason(), None);

        assert!(matches!(
            lifecycle.close_window(window),
            LifecycleWindowCloseOutcome::Closed { window: closed } if closed == window
        ));
        let mut exit = lifecycle.begin_final_exit();
        assert!(matches!(exit.poll(), LifecycleFinalExitOutcome::Exited));
    }

    #[test]
    fn lifecycle_frame_exact_window_keeps_sibling_invalidation_queued() {
        let mut lifecycle =
            attach_bootstrap(ApplicationLifecycleBootstrap::new(FakePort::default()));
        let first = open_committed_window(&mut lifecycle, 794);
        let second = open_committed_window(&mut lifecycle, 795);
        let first_publication = match lifecycle
            .window(first.platform_window())
            .expect("the first Window remains live")
            .publication
        {
            LifecycleWindowPublication::Known(publication) => publication,
            _ => panic!("the first Window must retain a known publication"),
        };
        let second_publication = match lifecycle
            .window(second.platform_window())
            .expect("the second Window remains live")
            .publication
        {
            LifecycleWindowPublication::Known(publication) => publication,
            _ => panic!("the second Window must retain a known publication"),
        };
        mutate_lifecycle_root(&mut lifecycle, first);
        mutate_lifecycle_root(&mut lifecycle, second);

        assert_eq!(
            lifecycle.republish_invalidated_window(first),
            LifecycleWindowFrameOutcome::Rejected {
                window: first,
                published: 0,
            }
        );
        assert_eq!(lifecycle.port().republish_attempts, 1);
        assert_eq!(lifecycle.port().republish_batches[0].0, first_publication);

        assert_eq!(
            lifecycle.republish_invalidated_window(second),
            LifecycleWindowFrameOutcome::Rejected {
                window: second,
                published: 0,
            }
        );
        assert_eq!(lifecycle.port().republish_attempts, 2);
        assert_eq!(lifecycle.port().republish_batches[1].0, second_publication);
        assert_eq!(lifecycle.app().restart_reason(), None);

        assert!(matches!(
            lifecycle.close_window(first),
            LifecycleWindowCloseOutcome::Closed { window: closed } if closed == first
        ));
        assert!(matches!(
            lifecycle.close_window(second),
            LifecycleWindowCloseOutcome::Closed { window: closed } if closed == second
        ));
        let mut exit = lifecycle.begin_final_exit();
        assert!(matches!(exit.poll(), LifecycleFinalExitOutcome::Exited));
    }

    #[test]
    fn lifecycle_frame_panic_records_exact_publication_phase_recovery() {
        let mut lifecycle =
            attach_bootstrap(ApplicationLifecycleBootstrap::new(FakePort::default()));
        let window = open_committed_window(&mut lifecycle, 791);
        let publication = lifecycle
            .window(window.platform_window())
            .and_then(|window| match window.publication {
                LifecycleWindowPublication::Known(publication) => Some(publication),
                _ => None,
            })
            .expect("one committed lifecycle Window retains its current publication");
        lifecycle.port_mut().panic_republish = true;
        mutate_lifecycle_root(&mut lifecycle, window);

        assert_eq!(
            lifecycle.republish_invalidated_windows(),
            LifecycleWindowFrameOutcome::RecoveryRequired {
                window: Some(window),
                published: 0,
            }
        );
        assert_eq!(lifecycle.port().republish_attempts, 1);
        assert_eq!(
            lifecycle.app().restart_reason(),
            Some(RuntimeRestartReason::UiWindowExecutionPanicked {
                window: window.scope(),
                publication,
                phase: UiWindowExecutionPhase::Publication,
            })
        );

        lifecycle.port_mut().panic_republish = false;
        let mut exit = lifecycle.begin_final_exit();
        assert!(matches!(
            exit.poll(),
            LifecycleFinalExitOutcome::ExitedWithFailure { .. }
        ));
    }

    #[test]
    fn lifecycle_frame_head_query_panic_enters_recovery_without_unwinding() {
        let mut lifecycle =
            attach_bootstrap(ApplicationLifecycleBootstrap::new(FakePort::default()));
        let window = open_committed_window(&mut lifecycle, 792);
        mutate_lifecycle_root(&mut lifecycle, window);
        lifecycle
            .app()
            .panic_next_window_publication_head_query_for_test();

        assert_eq!(
            lifecycle.republish_invalidated_windows(),
            LifecycleWindowFrameOutcome::RecoveryRequired {
                window: None,
                published: 0,
            }
        );
        assert_eq!(lifecycle.port().republish_attempts, 0);
        assert_eq!(
            lifecycle.app().restart_reason(),
            Some(RuntimeRestartReason::UiPlacementWorkFailed)
        );

        let mut exit = lifecycle.begin_final_exit();
        assert!(matches!(
            exit.poll(),
            LifecycleFinalExitOutcome::ExitedWithFailure { .. }
        ));
    }

    #[test]
    fn lifecycle_frame_post_port_head_query_panic_keeps_window_for_recovery() {
        let mut lifecycle =
            attach_bootstrap(ApplicationLifecycleBootstrap::new(FakePort::default()));
        let window = open_committed_window(&mut lifecycle, 793);
        lifecycle.port_mut().panic_head_query_after_republish = true;
        mutate_lifecycle_root(&mut lifecycle, window);

        assert_eq!(
            lifecycle.republish_invalidated_windows(),
            LifecycleWindowFrameOutcome::RecoveryRequired {
                window: Some(window),
                published: 0,
            }
        );
        assert_eq!(lifecycle.port().republish_attempts, 1);
        assert!(matches!(
            lifecycle
                .window(window.platform_window())
                .map(|window| window.publication),
            Some(LifecycleWindowPublication::Unknown)
        ));
        assert_eq!(
            lifecycle.app().restart_reason(),
            Some(RuntimeRestartReason::UiPlacementWorkFailed)
        );

        lifecycle.port_mut().panic_head_query_after_republish = false;
        let mut exit = lifecycle.begin_final_exit();
        assert!(matches!(
            exit.poll(),
            LifecycleFinalExitOutcome::ExitedWithFailure { .. }
        ));
    }

    #[test]
    fn initial_window_batch_commits_two_records_in_input_order() {
        let mut lifecycle =
            attach_bootstrap(ApplicationLifecycleBootstrap::new(FakePort::default()));

        let outcome = lifecycle.open_initial_window_batch(
            vec![
                LifecycleInitialWindowRequest::new(request(801), 11_u64),
                LifecycleInitialWindowRequest::new(request(802), 22_u64),
            ],
            commit_initial_root_batch,
        );
        let windows = match outcome {
            LifecycleInitialWindowBatchOpenOutcome::Committed { windows } => windows,
            _ => panic!("the two-Window initial batch must commit"),
        };

        assert_eq!(windows.len(), 2);
        assert_eq!(windows[0].platform_window(), platform_window(801));
        assert_eq!(windows[1].platform_window(), platform_window(802));
        assert_eq!(lifecycle.windows.len(), 2);
        assert!(lifecycle.windows.contains_key(&platform_window(801)));
        assert!(lifecycle.windows.contains_key(&platform_window(802)));
        assert_eq!(lifecycle.port_mut().prepared, 2);
        assert_eq!(lifecycle.port_mut().released, 0);
    }

    #[test]
    fn static_initial_window_batch_protocol_mismatch_forgets_every_unconsumed_transfer() {
        type StaticBatch = (
            LifecycleInitialWindowRequest<StaticBatchDecodeDropProbe>,
            LifecycleInitialWindowRequest<StaticBatchDecodeDropProbe>,
        );

        let drops = Rc::new(Cell::new(0));
        let values = vec![
            LifecycleInitialWindowChoiceValue::Head(StaticBatchDecodeDropProbe(Rc::clone(&drops))),
            LifecycleInitialWindowChoiceValue::Head(StaticBatchDecodeDropProbe(Rc::clone(&drops))),
            LifecycleInitialWindowChoiceValue::Tail(StaticBatchDecodeDropProbe(Rc::clone(&drops))),
        ];
        assert!(
            <StaticBatch as LifecycleInitialWindowStaticBatch>::decode_values(values).is_none()
        );
        assert_eq!(drops.get(), 0);

        let recovery_values = vec![
            Some(LifecycleInitialWindowChoiceValue::Head(
                StaticBatchDecodeDropProbe(Rc::clone(&drops)),
            )),
            Some(LifecycleInitialWindowChoiceValue::Head(
                StaticBatchDecodeDropProbe(Rc::clone(&drops)),
            )),
            Some(LifecycleInitialWindowChoiceValue::Tail(
                StaticBatchDecodeDropProbe(Rc::clone(&drops)),
            )),
        ];
        assert!(
            <StaticBatch as LifecycleInitialWindowStaticBatch>::decode_recovery_values(
                recovery_values,
            )
            .is_none()
        );
        assert_eq!(drops.get(), 0);

        let mut app = Application::new();
        let first = app
            .new_entity(StaticBatchDecodeDropProbe(Rc::clone(&drops)))
            .unwrap();
        let mismatched = app
            .new_entity(StaticBatchDecodeDropProbe(Rc::clone(&drops)))
            .unwrap();
        let remaining = app
            .new_entity(StaticBatchDecodeDropProbe(Rc::clone(&drops)))
            .unwrap();
        let roots = vec![
            LifecycleInitialWindowChoiceRoot::Head(first),
            LifecycleInitialWindowChoiceRoot::Head(mismatched),
            LifecycleInitialWindowChoiceRoot::Tail(remaining),
        ];
        assert!(<StaticBatch as LifecycleInitialWindowStaticBatch>::decode_roots(roots).is_none());
        assert_eq!(drops.get(), 0);
        std::mem::forget(app);
    }

    #[test]
    fn initial_window_batch_issues_exactly_one_ui_authorization() {
        let mut lifecycle =
            attach_bootstrap(ApplicationLifecycleBootstrap::new(FakePort::default()));

        let outcome = lifecycle.open_initial_window_batch(
            vec![LifecycleInitialWindowRequest::new(request(806), 16_u64)],
            |cx| {
                let receipt = {
                    let (_, authorization) = cx
                        .take_port_and_ui_authorization()
                        .expect("the lifecycle issues the first UI authorization");
                    authorization.into_receipt()
                };
                assert!(matches!(
                    cx.take_port_and_ui_authorization(),
                    Err(LifecycleProtocolError::InitialWindowBatchAuthorizationAlreadyIssued)
                ));
                let root = cx
                    .take_root(0)
                    .expect("the staged root returns after the duplicate request");
                LifecycleInitialWindowBatchPublishOutcome::precommit_rejected(
                    receipt,
                    vec![root],
                    PREPARE_ERROR,
                )
            },
        );

        assert!(matches!(
            outcome,
            LifecycleInitialWindowBatchOpenOutcome::Rejected { values, .. }
                if values == vec![16]
        ));
        assert!(lifecycle.windows.is_empty());
        assert_eq!(lifecycle.port_mut().prepared, 1);
        assert_eq!(lifecycle.port_mut().released, 1);
        assert_eq!(lifecycle.app().restart_reason(), None);
    }

    #[test]
    fn dropping_initial_window_batch_authorization_requests_recovery() {
        let mut lifecycle =
            attach_bootstrap(ApplicationLifecycleBootstrap::new(FakePort::default()));

        let outcome = lifecycle.open_initial_window_batch(
            vec![LifecycleInitialWindowRequest::new(request(807), 17_u64)],
            |cx| {
                let (_, authorization) = cx
                    .take_port_and_ui_authorization()
                    .expect("the lifecycle issues one UI authorization");
                drop(authorization);
                assert_eq!(
                    cx.application().restart_reason(),
                    Some(RuntimeRestartReason::UiPlacementWorkFailed)
                );
                LifecycleInitialWindowBatchPublishOutcome::precommit_recovery_required(
                    LifecycleInitialWindowBatchPublishReceipt {
                        identity: Rc::clone(&cx.identity),
                        armed: true,
                    },
                    Some(0),
                    PREPARE_ERROR,
                )
            },
        );

        assert!(matches!(
            outcome,
            LifecycleInitialWindowBatchOpenOutcome::RecoveryRequired { windows, error, .. }
                if windows.len() == 1
                    && error.member() == Some(0)
                    && matches!(
                        error.cause(),
                        LifecycleWindowOpenError::Publication(error) if *error == PREPARE_ERROR
                    )
        ));
        assert_eq!(
            lifecycle.app().restart_reason(),
            Some(RuntimeRestartReason::UiPlacementWorkFailed)
        );
    }

    #[test]
    fn initial_window_batch_rejects_a_foreign_authorization_receipt() {
        let mut lifecycle =
            attach_bootstrap(ApplicationLifecycleBootstrap::new(FakePort::default()));

        let outcome = lifecycle.open_initial_window_batch(
            vec![LifecycleInitialWindowRequest::new(request(808), 18_u64)],
            |_| {
                LifecycleInitialWindowBatchPublishOutcome::precommit_recovery_required(
                    LifecycleInitialWindowBatchPublishReceipt {
                        identity: Rc::new(LifecycleInitialWindowBatchIdentity {
                            runtime: Weak::new(),
                        }),
                        armed: true,
                    },
                    Some(0),
                    PREPARE_ERROR,
                )
            },
        );

        assert!(matches!(
            outcome,
            LifecycleInitialWindowBatchOpenOutcome::RecoveryRequired { windows, error, .. }
                if windows.len() == 1
                    && error.member() == Some(0)
                    && matches!(
                        error.cause(),
                        LifecycleWindowOpenError::Protocol(
                            LifecycleProtocolError::InitialWindowBatchAuthorizationMismatch
                        )
                    )
        ));
        assert_eq!(
            lifecycle.app().restart_reason(),
            Some(RuntimeRestartReason::UiPlacementWorkFailed)
        );
    }

    #[test]
    fn foreign_accepted_initial_window_batch_receipt_mismatch_fails_both_runtimes_closed() {
        let mut foreign_app = Application::new();
        let foreign_authority = foreign_app.acquire_window_ui_authority().unwrap();
        let foreign_platform = platform_window(809);
        let foreign_scope = foreign_app
            .create_window_scope(ScopeKey::from_u128(809), "foreign initial batch", None)
            .unwrap();
        foreign_app
            .bind_platform_window(foreign_platform, foreign_scope)
            .unwrap();
        let foreign_root = foreign_app.new_entity(19_u64).unwrap();
        let foreign_draft = foreign_app
            .begin_window_publication(&foreign_authority, foreign_scope)
            .unwrap();
        let (foreign_root_placement, foreign_attempt) = foreign_app
            .begin_initial_window_root_render(&foreign_draft, &foreign_root)
            .unwrap();
        let foreign_prepared = foreign_app
            .prepare_window_publication(
                &foreign_authority,
                foreign_draft,
                vec![foreign_attempt.seal()],
            )
            .unwrap();
        let (foreign_candidate, _foreign_reifier) = unsafe {
            foreign_prepared
                .into_initial_window_batch_candidate(foreign_root, foreign_root_placement)
                .unwrap_or_else(|_| panic!("the foreign candidate must enter its initial batch"))
        };
        let foreign_batch =
            PreparedInitialWindowPublicationBatch::new(foreign_candidate, Vec::new())
                .unwrap_or_else(|rejected| panic!("foreign batch rejected: {}", rejected.reason()));
        let foreign_accepted = match foreign_batch
            .reserve_head_commit(&foreign_app, &foreign_authority)
            .unwrap_or_else(|rejected| {
                panic!("foreign reservation rejected: {}", rejected.reason())
            })
            .publish_and_accept()
        {
            InitialWindowPublicationBatchCommitOutcome::Accepted(accepted) => accepted,
            InitialWindowPublicationBatchCommitOutcome::Rejected(_) => {
                panic!("the foreign initial batch must commit")
            }
            InitialWindowPublicationBatchCommitOutcome::RecoveryRequired(_) => {
                panic!("the foreign initial batch must start recovery-free")
            }
        };
        assert_eq!(foreign_app.restart_reason(), None);
        let foreign_receipt_identity = Rc::new(LifecycleInitialWindowBatchIdentity {
            runtime: Rc::downgrade(foreign_app.runtime()),
        });

        let mut lifecycle =
            attach_bootstrap(ApplicationLifecycleBootstrap::new(FakePort::default()));
        let outcome = lifecycle.open_initial_window_batch(
            vec![LifecycleInitialWindowRequest::new(request(809), 20_u64)],
            move |_| {
                LifecycleInitialWindowBatchPublishOutcome::accepted(
                    LifecycleInitialWindowBatchPublishReceipt {
                        identity: foreign_receipt_identity,
                        armed: true,
                    },
                    foreign_accepted,
                )
            },
        );

        assert!(matches!(
            outcome,
            LifecycleInitialWindowBatchOpenOutcome::RecoveryRequired { windows, error, .. }
                if windows.len() == 1
                    && matches!(
                        error.cause(),
                        LifecycleWindowOpenError::Protocol(
                            LifecycleProtocolError::InitialWindowBatchAuthorizationMismatch
                        )
                    )
        ));
        assert_eq!(
            lifecycle.app().restart_reason(),
            Some(RuntimeRestartReason::UiPlacementWorkFailed)
        );
        assert_eq!(
            foreign_app.restart_reason(),
            Some(RuntimeRestartReason::UiPlacementWorkFailed)
        );
    }

    #[test]
    fn initial_window_batch_second_prepare_failure_rolls_back_first_in_reverse() {
        let mut lifecycle = attach_bootstrap(ApplicationLifecycleBootstrap::new(FakePort {
            fail_prepare_at: Some(2),
            ..FakePort::default()
        }));

        let outcome = lifecycle.open_initial_window_batch(
            vec![
                LifecycleInitialWindowRequest::new(request(811), 31_u64),
                LifecycleInitialWindowRequest::new(request(812), 32_u64),
            ],
            |_| panic!("publication must not run after the second target rejects"),
        );
        let (values, member) = match outcome {
            LifecycleInitialWindowBatchOpenOutcome::Rejected { values, error } => {
                (values, error.member())
            }
            _ => panic!("a clean second-member rejection must return every input value"),
        };

        assert_eq!(values, vec![31, 32]);
        assert_eq!(member, Some(1));
        assert!(lifecycle.windows.is_empty());
        assert_eq!(lifecycle.port_mut().prepared, 1);
        assert_eq!(lifecycle.port_mut().released, 1);
        assert!(
            lifecycle
                .app()
                .window_scope_for_platform_window(platform_window(811))
                .is_err()
        );
    }

    #[test]
    fn escaped_batch_root_preserves_the_publication_rejection_during_recovery() {
        let retained = Rc::new(RefCell::new(None));
        let retained_from_publish = Rc::clone(&retained);
        let mut lifecycle =
            attach_bootstrap(ApplicationLifecycleBootstrap::new(FakePort::default()));

        let outcome = lifecycle.open_initial_window_batch(
            vec![
                LifecycleInitialWindowRequest::new(request(816), 36_u64),
                LifecycleInitialWindowRequest::new(request(817), 37_u64),
            ],
            move |cx| {
                let first = cx.take_root(0).expect("the first staged root exists");
                *retained_from_publish.borrow_mut() = Some(first.clone());
                let second = cx.take_root(1).expect("the second staged root exists");
                let (_, authorization) = cx
                    .take_port_and_ui_authorization()
                    .expect("one lifecycle callback issues one UI authorization");
                LifecycleInitialWindowBatchPublishOutcome::precommit_rejected(
                    authorization.into_receipt(),
                    vec![first, second],
                    PREPARE_ERROR,
                )
            },
        );

        assert!(matches!(
            outcome,
            LifecycleInitialWindowBatchOpenOutcome::RecoveryRequired {
                windows,
                values,
                error,
            } if windows.len() == 1
                && windows[0].platform_window() == platform_window(816)
                && values == vec![None, Some(37)]
                && error.member() == Some(0)
                && matches!(
                    error.cause(),
                    LifecycleWindowOpenError::RootReclaim {
                        error: LifecycleRootReclaimError::LeaseNotUnique,
                        publication: PREPARE_ERROR,
                    }
                )
        ));
        assert_eq!(
            lifecycle.app().restart_reason(),
            Some(RuntimeRestartReason::UiPlacementWorkFailed)
        );
        drop(retained.borrow_mut().take());
    }

    #[test]
    fn committed_initial_window_batch_recovery_retains_every_record() {
        let mut lifecycle =
            attach_bootstrap(ApplicationLifecycleBootstrap::new(FakePort::default()));

        let outcome = lifecycle.open_initial_window_batch(
            vec![
                LifecycleInitialWindowRequest::new(request(821), 41_u64),
                LifecycleInitialWindowRequest::new(request(822), 42_u64),
            ],
            |cx| {
                let outcome = commit_initial_root_batch(cx);
                if matches!(
                    outcome.disposition(),
                    LifecycleInitialWindowBatchPublishDisposition::Accepted { .. }
                ) {
                    cx.application()
                        .request_ui_placement_work_restart_no_unwind();
                }
                outcome
            },
        );
        let windows = match outcome {
            LifecycleInitialWindowBatchOpenOutcome::RecoveryRequired {
                windows, values, ..
            } => {
                assert_eq!(values, vec![None, None]);
                windows
            }
            _ => panic!("a committed runtime recovery must retain the complete lifecycle batch"),
        };

        assert_eq!(windows.len(), 2);
        assert_eq!(lifecycle.windows.len(), 2);
        assert!(lifecycle.windows.contains_key(&platform_window(821)));
        assert!(lifecycle.windows.contains_key(&platform_window(822)));
        assert_eq!(lifecycle.port_mut().released, 0);
    }

    fn managed_extension(id: ExtensionId, value: Option<u32>) -> Extension {
        managed_extension_version(
            id,
            ExtensionVersion::new(1, 0, 0),
            ExtensionBuilderReplacementPolicy::Reject,
            value,
        )
    }

    fn managed_extension_version(
        id: ExtensionId,
        version: ExtensionVersion,
        replacement_policy: ExtensionBuilderReplacementPolicy,
        value: Option<u32>,
    ) -> Extension {
        let mut builder = Extension::builder(id, "lifecycle-managed-extension", version).unwrap();
        builder.replacement_policy(replacement_policy).unwrap();
        if let Some(value) = value {
            builder
                .provide_app_resource(MANAGED_RESOURCE_KEY, MANAGED_RESOURCE, value)
                .unwrap();
        }
        builder.finish().unwrap()
    }

    fn managed_extension_with_resource(
        id: ExtensionId,
        local_key: LocalContributionKey,
        resource: Resource<u32>,
        value: u32,
    ) -> Extension {
        let mut builder = Extension::builder(
            id,
            "lifecycle-managed-resource-extension",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        builder
            .provide_app_resource(local_key, resource, value)
            .unwrap();
        builder.finish().unwrap()
    }

    fn managed_counted_extension_version(
        version: ExtensionVersion,
        replacement_policy: ExtensionBuilderReplacementPolicy,
        drops: Rc<Cell<usize>>,
    ) -> Extension {
        let mut builder = Extension::builder(
            SECOND_MANAGED_EXTENSION,
            "lifecycle-managed-counted-extension",
            version,
        )
        .unwrap();
        builder.replacement_policy(replacement_policy).unwrap();
        builder
            .provide_app_resource(
                LocalContributionKey::from_u128(0x1a17),
                SECOND_MANAGED_RESOURCE,
                CountedExtensionValue { drops },
            )
            .unwrap();
        builder.finish().unwrap()
    }

    fn managed_subscription_extension<S: Source>(id: ExtensionId, source: S) -> Extension {
        managed_subscription_extension_version(
            id,
            ExtensionVersion::new(1, 0, 0),
            ExtensionBuilderReplacementPolicy::Reject,
            source,
        )
    }

    fn managed_subscription_extension_version<S: Source>(
        id: ExtensionId,
        version: ExtensionVersion,
        replacement_policy: ExtensionBuilderReplacementPolicy,
        source: S,
    ) -> Extension {
        let mut builder =
            Extension::builder(id, "lifecycle-managed-subscription", version).unwrap();
        builder.replacement_policy(replacement_policy).unwrap();
        builder
            .subscription(RAW_CAPABILITY_KEY)
            .unwrap()
            .bind(crate::extension::subscription::listen(
                "lifecycle bootstrap source",
                source,
                |_, _| Ok(()),
            ))
            .unwrap();
        builder.finish().unwrap()
    }

    fn managed_scoped_subscription_extension(id: ExtensionId) -> Extension {
        let mut builder = Extension::builder(
            id,
            "lifecycle-managed-scoped-subscription",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        builder
            .each_workspace_subscription(RAW_CAPABILITY_KEY)
            .unwrap()
            .bind(crate::extension::scoped_subscription::listen(
                "lifecycle scoped source",
                || {
                    let (_sender, source) = byte_channel();
                    Ok((source, |_event| Ok(())))
                },
            ))
            .unwrap();
        builder.finish().unwrap()
    }

    fn attach_bootstrap(
        bootstrap: ApplicationLifecycleBootstrap<FakePort>,
    ) -> ApplicationLifecycle<FakePort> {
        match bootstrap.attach_ui() {
            Ok(lifecycle) => lifecycle,
            Err(_) => panic!("the fake bootstrap must acquire its sole UI authority"),
        }
    }

    #[test]
    fn lifecycle_input_turn_advances_once_and_rejects_closed_dispatch_without_advancing() {
        let mut lifecycle =
            attach_bootstrap(ApplicationLifecycleBootstrap::new(FakePort::default()));
        assert_eq!(lifecycle.begin_input_turn(), Ok(crate::TickId(1)));
        assert_eq!(lifecycle.begin_input_turn(), Ok(crate::TickId(2)));
        let reason = RuntimeRestartReason::UiPlacementWorkFailed;
        lifecycle
            .app()
            .runtime()
            .request_restart_no_unwind(reason.clone());
        assert_eq!(
            lifecycle.begin_input_turn(),
            Err(RuntimeEntryError::RestartPending { reason })
        );
        assert_eq!(lifecycle.app().tick_id(), crate::TickId(2));
        let mut exit = lifecycle.begin_final_exit();
        match exit.poll() {
            LifecycleFinalExitOutcome::ExitedWithFailure {
                first_failure,
                leaked_unknown_targets: 0,
            } => assert!(matches!(
                first_failure.as_ref(),
                LifecycleFinalExitError::RuntimeRecovery(
                    RuntimeRestartReason::UiPlacementWorkFailed
                )
            )),
            _ => panic!("final exit must retain the input-turn recovery reason"),
        }
    }

    #[test]
    fn lifecycle_input_turn_exhaustion_fences_instead_of_reusing_an_ime_dedupe_turn() {
        let mut lifecycle =
            attach_bootstrap(ApplicationLifecycleBootstrap::new(FakePort::default()));
        lifecycle.app_mut().set_tick_id(crate::TickId(u64::MAX));
        assert_eq!(
            lifecycle.begin_input_turn(),
            Err(RuntimeEntryError::RestartPending {
                reason: RuntimeRestartReason::UiPlacementWorkFailed,
            })
        );
        assert_eq!(lifecycle.app().tick_id(), crate::TickId(u64::MAX));
        assert_eq!(
            lifecycle.app().restart_reason(),
            Some(RuntimeRestartReason::UiPlacementWorkFailed)
        );
        let mut exit = lifecycle.begin_final_exit();
        match exit.poll() {
            LifecycleFinalExitOutcome::ExitedWithFailure {
                first_failure,
                leaked_unknown_targets: 0,
            } => assert!(matches!(
                first_failure.as_ref(),
                LifecycleFinalExitError::RuntimeRecovery(
                    RuntimeRestartReason::UiPlacementWorkFailed
                )
            )),
            _ => panic!("final exit must retain the input-turn recovery reason"),
        }
    }

    #[test]
    fn target_install_seam_lends_only_the_active_platform_port() {
        let mut lifecycle =
            attach_bootstrap(ApplicationLifecycleBootstrap::new(FakePort::default()));

        let value = lifecycle
            .with_window_target_install(platform_window(71), |port| {
                port.prepared += 1;
                73_u32
            })
            .expect("a fresh platform Window may borrow the active port once");

        assert_eq!(value, 73);
        assert_eq!(lifecycle.port_mut().prepared, 1);
        assert!(lifecycle.app().restart_reason().is_none());
    }

    #[test]
    fn target_install_seam_rejects_an_existing_window_before_calling_the_port() {
        let mut lifecycle =
            attach_bootstrap(ApplicationLifecycleBootstrap::new(FakePort::default()));
        let opened = lifecycle.open_initial_window(
            request(72),
            String::from("root"),
            |_, app, authority, _, id, entity| commit_initial_root(app, authority, id, entity),
        );
        let window = match opened {
            LifecycleWindowOpenOutcome::Committed { window } => window,
            _ => panic!("the fake Window must commit"),
        };
        let called = Cell::new(false);

        let error = lifecycle
            .with_window_target_install(window.platform_window(), |_| {
                called.set(true);
            })
            .expect_err("an existing lifecycle Window rejects another target install");

        assert_eq!(
            error,
            LifecycleWindowTargetInstallError::Protocol(
                LifecycleProtocolError::PlatformWindowAlreadyOpen {
                    platform_window: window.platform_window(),
                },
            )
        );
        assert!(!called.get());
    }

    #[test]
    fn target_install_panic_is_contained_and_requests_sticky_recovery() {
        let mut lifecycle =
            attach_bootstrap(ApplicationLifecycleBootstrap::new(FakePort::default()));

        let error = lifecycle
            .with_window_target_install(platform_window(73), |_| -> () {
                panic!("target install panicked after entering the owner port")
            })
            .expect_err("a target-install panic must become a typed rejection");

        assert_eq!(error, LifecycleWindowTargetInstallError::OperationPanicked);
        assert!(lifecycle.app().restart_reason().is_some());
        let called = Cell::new(false);
        let rejected = lifecycle
            .with_window_target_install(platform_window(74), |_| {
                called.set(true);
            })
            .expect_err("sticky recovery rejects later target installation");
        assert!(matches!(
            rejected,
            LifecycleWindowTargetInstallError::RuntimeRecovery(_)
        ));
        assert!(!called.get());
    }

    #[test]
    fn live_target_seam_lends_the_exact_window_target_and_platform_port() {
        let mut lifecycle =
            attach_bootstrap(ApplicationLifecycleBootstrap::new(FakePort::default()));
        let window = open_committed_window(&mut lifecycle, 75);

        let borrowed = lifecycle
            .with_window_target(window, |port, target| {
                port.prepared += 1;
                target.platform_window
            })
            .expect("an exact live Window may lend its port and target lexically");

        assert_eq!(borrowed, window.platform_window());
        assert_eq!(lifecycle.port().prepared, 2);
        assert!(lifecycle.app().restart_reason().is_none());
    }

    #[test]
    fn live_target_seam_rejects_a_mismatched_window_generation_before_calling() {
        let mut lifecycle =
            attach_bootstrap(ApplicationLifecycleBootstrap::new(FakePort::default()));
        let current = open_committed_window(&mut lifecycle, 76);
        let other = open_committed_window(&mut lifecycle, 77);
        let mismatched = LifecycleWindowId {
            platform_window: current.platform_window(),
            scope: other.scope(),
        };
        let called = Cell::new(false);

        let error = lifecycle
            .with_window_target(mismatched, |_, _| {
                called.set(true);
            })
            .expect_err("a mismatched lifecycle generation must reject before target access");

        assert_eq!(
            error,
            LifecycleWindowTargetAccessError::Protocol(
                LifecycleProtocolError::WindowIdentityMismatch {
                    platform_window: current.platform_window(),
                    expected: current.scope(),
                    actual: other.scope(),
                },
            )
        );
        assert!(!called.get());
        assert!(lifecycle.app().restart_reason().is_none());
    }

    #[test]
    fn live_target_operation_panic_is_contained_and_requests_sticky_recovery() {
        let mut lifecycle =
            attach_bootstrap(ApplicationLifecycleBootstrap::new(FakePort::default()));
        let window = open_committed_window(&mut lifecycle, 78);

        let error = lifecycle
            .with_window_target(window, |_, _| -> () {
                panic!("live target operation panicked after exact admission")
            })
            .expect_err("a live target panic must become a typed rejection");

        assert_eq!(error, LifecycleWindowTargetAccessError::OperationPanicked);
        assert!(lifecycle.app().restart_reason().is_some());
        let called = Cell::new(false);
        let rejected = lifecycle
            .with_window_target(window, |_, _| {
                called.set(true);
            })
            .expect_err("sticky recovery rejects later live target access");
        assert!(matches!(
            rejected,
            LifecycleWindowTargetAccessError::RuntimeRecovery(_)
        ));
        assert!(!called.get());
    }

    #[test]
    fn bootstrap_installs_managed_extension_before_ui_authority_and_root_startup() {
        let mut bootstrap = ApplicationLifecycleBootstrap::new(FakePort::default());

        let change =
            match bootstrap.install_extension(managed_extension(MANAGED_EXTENSION, Some(73))) {
                LifecycleExtensionInstallOutcome::Installed { change } => change,
                _ => panic!("a builder-complete Extension must install during bootstrap"),
            };

        assert_eq!(change.revision(), 1);
        assert_eq!(change.installed(), &[MANAGED_EXTENSION]);
        assert!(change.replaced().is_empty());
        assert!(change.removed().is_empty());

        let mut lifecycle = attach_bootstrap(bootstrap);
        let app_scope = lifecycle.app().app_scope();
        assert_eq!(
            lifecycle
                .app()
                .read_resource(app_scope, MANAGED_RESOURCE, |value| *value)
                .unwrap(),
            73
        );
        let window = match lifecycle.open_initial_window(
            request(70),
            (),
            |_, app, authority, _, id, entity| {
                assert_eq!(
                    app.read_resource(app.app_scope(), MANAGED_RESOURCE, |value| *value)
                        .unwrap(),
                    73
                );
                commit_initial_root(app, authority, id, entity)
            },
        ) {
            LifecycleWindowOpenOutcome::Committed { window } => window,
            _ => panic!("root startup must observe the already active Extension Resource"),
        };
        assert!(matches!(
            lifecycle.close_window(window),
            LifecycleWindowCloseOutcome::Closed { window: closed } if closed == window
        ));
        let mut exit = lifecycle.begin_final_exit();
        assert!(matches!(exit.poll(), LifecycleFinalExitOutcome::Exited));
    }

    #[test]
    fn extension_startup_window_root_uses_exact_active_session_lifetime_domain() {
        let extension = managed_extension(MANAGED_EXTENSION, None);
        let startup_owner = extension.startup_window_owner();
        let mut bootstrap = ApplicationLifecycleBootstrap::new(FakePort::default());
        assert!(matches!(
            bootstrap.install_extension(extension),
            LifecycleExtensionInstallOutcome::Installed { .. }
        ));
        let mut lifecycle = attach_bootstrap(bootstrap);
        let extension_owner = lifecycle
            .app()
            .runtime()
            .extensions
            .borrow()
            .owner(MANAGED_EXTENSION)
            .expect("the installed Extension retains one exact root owner");

        let outcome = lifecycle.open_initial_window_batch(
            vec![LifecycleInitialWindowRequest::new_for_extension(
                request(71),
                71_u64,
                startup_owner,
            )],
            commit_initial_root_batch,
        );
        let window = match outcome {
            LifecycleInitialWindowBatchOpenOutcome::Committed { mut windows } => {
                assert_eq!(windows.len(), 1);
                windows.remove(0)
            }
            _ => panic!("an active Extension startup root must commit"),
        };
        let root = lifecycle
            .window(window.platform_window())
            .and_then(|window| window.root.as_ref())
            .expect("the committed lifecycle Window retains its root Entity");
        let entity_owner = lifecycle
            .app()
            .entity_origin(root.id())
            .expect("the committed root retains an exact code origin")
            .owner();

        assert_eq!(
            lifecycle
                .app()
                .runtime()
                .lifetime_domain(entity_owner)
                .unwrap(),
            extension_owner
        );
        assert_eq!(
            lifecycle
                .app()
                .runtime()
                .nearest_extension_ancestor(entity_owner)
                .unwrap(),
            Some(extension_owner)
        );

        assert!(matches!(
            lifecycle.close_window(window),
            LifecycleWindowCloseOutcome::Closed { window: closed } if closed == window
        ));
        let mut exit = lifecycle.begin_final_exit();
        assert!(matches!(exit.poll(), LifecycleFinalExitOutcome::Exited));
    }

    #[test]
    fn missing_extension_startup_window_root_rejects_before_any_window_side_effect() {
        let drops = Rc::new(Cell::new(0));
        let extension = managed_extension(SECOND_MANAGED_EXTENSION, None);
        let startup_owner = extension.startup_window_owner();
        let mut lifecycle =
            attach_bootstrap(ApplicationLifecycleBootstrap::new(FakePort::default()));
        let root_census = lifecycle
            .app()
            .census()
            .owner_total(lifecycle.app().owner());

        let outcome = lifecycle.open_initial_window_batch(
            vec![LifecycleInitialWindowRequest::new_for_extension(
                request(72),
                StaticBatchDecodeDropProbe(Rc::clone(&drops)),
                startup_owner,
            )],
            |_| panic!("a missing Extension root must reject before publication"),
        );
        let values = match outcome {
            LifecycleInitialWindowBatchOpenOutcome::Rejected { values, error } => {
                assert_eq!(error.member(), Some(0));
                assert!(matches!(
                    error.cause(),
                    LifecycleWindowOpenError::Protocol(
                        LifecycleProtocolError::ExtensionRootUnavailable { extension }
                    ) if *extension == SECOND_MANAGED_EXTENSION
                ));
                values
            }
            _ => panic!("a missing Extension startup root must be reversibly rejected"),
        };

        assert_eq!(values.len(), 1);
        assert_eq!(drops.get(), 0);
        assert_eq!(lifecycle.port().prepared, 0);
        assert!(lifecycle.windows.is_empty());
        assert_eq!(lifecycle.app().restart_reason(), None);
        assert_eq!(
            lifecycle
                .app()
                .census()
                .owner_total(lifecycle.app().owner()),
            root_census
        );
        drop(values);
        assert_eq!(drops.get(), 1);

        let mut exit = lifecycle.begin_final_exit();
        assert!(matches!(exit.poll(), LifecycleFinalExitOutcome::Exited));
    }

    #[test]
    fn bootstrap_installs_complete_managed_extension_batch_before_root_startup() {
        let mut bootstrap = ApplicationLifecycleBootstrap::new(FakePort::default());

        let change = match bootstrap.install_extensions(vec![
            managed_extension(SECOND_MANAGED_EXTENSION, None),
            managed_extension(MANAGED_EXTENSION, Some(73)),
        ]) {
            LifecycleExtensionBatchInstallOutcome::Installed { change } => change,
            _ => panic!("one complete managed Extension batch must install atomically"),
        };

        assert_eq!(change.revision(), 1);
        assert_eq!(
            change.installed(),
            &[MANAGED_EXTENSION, SECOND_MANAGED_EXTENSION]
        );
        assert!(change.replaced().is_empty());
        assert!(change.removed().is_empty());
        assert_eq!(
            bootstrap
                .port
                .as_ref()
                .expect("bootstrap retains its port")
                .prepared,
            0
        );

        let mut lifecycle = attach_bootstrap(bootstrap);
        let app_scope = lifecycle.app().app_scope();
        assert_eq!(
            lifecycle
                .app()
                .read_resource(app_scope, MANAGED_RESOURCE, |value| *value)
                .unwrap(),
            73
        );
        {
            let ledger = lifecycle.app().runtime().extensions.borrow();
            assert!(ledger.owner(MANAGED_EXTENSION).is_ok());
            assert!(ledger.owner(SECOND_MANAGED_EXTENSION).is_ok());
        }

        let window = match lifecycle.open_initial_window(
            request(71),
            (),
            |_, app, authority, _, id, entity| {
                assert_eq!(app.extension_graph_revision(), 1);
                assert_eq!(
                    app.read_resource(app.app_scope(), MANAGED_RESOURCE, |value| *value)
                        .unwrap(),
                    73
                );
                let ledger = app.runtime().extensions.borrow();
                assert!(ledger.owner(MANAGED_EXTENSION).is_ok());
                assert!(ledger.owner(SECOND_MANAGED_EXTENSION).is_ok());
                drop(ledger);
                commit_initial_root(app, authority, id, entity)
            },
        ) {
            LifecycleWindowOpenOutcome::Committed { window } => window,
            _ => panic!("root startup must observe the complete active Extension batch"),
        };
        assert!(matches!(
            lifecycle.close_window(window),
            LifecycleWindowCloseOutcome::Closed { window: closed } if closed == window
        ));
        let mut exit = lifecycle.begin_final_exit();
        assert!(matches!(exit.poll(), LifecycleFinalExitOutcome::Exited));
    }

    #[test]
    fn running_lifecycle_installs_replaces_and_uninstalls_managed_extension() {
        let mut lifecycle =
            attach_bootstrap(ApplicationLifecycleBootstrap::new(FakePort::default()));

        let installed = lifecycle.install_extension(managed_extension(MANAGED_EXTENSION, Some(7)));
        let LifecycleExtensionOperationOutcome::Committed { kind, change } = installed else {
            panic!("a fresh managed Extension must install through the running lifecycle")
        };
        assert_eq!(kind, LifecycleExtensionOperationKind::Install);
        assert_eq!(change.installed(), &[MANAGED_EXTENSION]);
        assert_eq!(
            lifecycle
                .app()
                .read_resource(lifecycle.app().app_scope(), MANAGED_RESOURCE, |value| {
                    *value
                })
                .unwrap(),
            7
        );

        let replacement = managed_extension_version(
            MANAGED_EXTENSION,
            ExtensionVersion::new(1, 1, 0),
            ExtensionBuilderReplacementPolicy::Reset,
            Some(11),
        );
        let replaced = lifecycle.replace_extension(replacement);
        let LifecycleExtensionOperationOutcome::Committed { kind, change } = replaced else {
            panic!("a UI-free reset replacement must commit in process")
        };
        assert_eq!(kind, LifecycleExtensionOperationKind::Replace);
        assert_eq!(change.replaced(), &[MANAGED_EXTENSION]);
        assert_eq!(
            lifecycle
                .app()
                .read_resource(lifecycle.app().app_scope(), MANAGED_RESOURCE, |value| {
                    *value
                })
                .unwrap(),
            11
        );

        let removed = lifecycle.uninstall_extension(MANAGED_EXTENSION);
        let LifecycleExtensionOperationOutcome::Committed { kind, change } = removed else {
            panic!("a UI-free managed uninstall must commit in process")
        };
        assert_eq!(kind, LifecycleExtensionOperationKind::Uninstall);
        assert_eq!(change.removed(), &[MANAGED_EXTENSION]);
        assert!(
            lifecycle
                .app()
                .read_resource(lifecycle.app().app_scope(), MANAGED_RESOURCE, |value| {
                    *value
                })
                .is_err()
        );

        let mut exit = lifecycle.begin_final_exit();
        assert!(matches!(exit.poll(), LifecycleFinalExitOutcome::Exited));
    }

    #[test]
    fn focused_extension_controller_installs_replaces_and_uninstalls() {
        let mut lifecycle =
            attach_bootstrap(ApplicationLifecycleBootstrap::new(FakePort::default()));

        let installed = lifecycle
            .extension_controller()
            .install(managed_extension(MANAGED_EXTENSION, Some(7)));
        assert!(matches!(
            installed,
            ExtensionControllerInstallOutcome::Installed(change)
                if change.operation() == ExtensionControllerOperationKind::Install
                    && change.extension() == MANAGED_EXTENSION
        ));

        let replacement = managed_extension_version(
            MANAGED_EXTENSION,
            ExtensionVersion::new(1, 1, 0),
            ExtensionBuilderReplacementPolicy::Reset,
            Some(11),
        );
        let replaced = lifecycle.extension_controller().replace(replacement);
        assert!(matches!(
            replaced,
            ExtensionControllerReplaceOutcome::Committed(change)
                if change.operation() == ExtensionControllerOperationKind::Replace
                    && change.extension() == MANAGED_EXTENSION
        ));

        let removed = lifecycle
            .extension_controller()
            .uninstall(MANAGED_EXTENSION);
        assert!(matches!(
            removed,
            ExtensionControllerUninstallOutcome::Committed(change)
                if change.operation() == ExtensionControllerOperationKind::Uninstall
                    && change.extension() == MANAGED_EXTENSION
        ));

        let mut exit = lifecycle.begin_final_exit();
        assert!(matches!(exit.poll(), LifecycleFinalExitOutcome::Exited));
    }

    #[test]
    fn focused_extension_controller_returns_exact_rejected_replacement() {
        let mut bootstrap = ApplicationLifecycleBootstrap::new(FakePort::default());
        assert!(matches!(
            bootstrap.install_extension(managed_extension(MANAGED_EXTENSION, Some(7))),
            LifecycleExtensionInstallOutcome::Installed { .. }
        ));
        let mut lifecycle = attach_bootstrap(bootstrap);
        let revision = lifecycle.app().extension_graph_revision();
        let replacement = managed_extension_version(
            MANAGED_EXTENSION,
            ExtensionVersion::new(1, 1, 0),
            ExtensionBuilderReplacementPolicy::Reject,
            Some(11),
        );

        let returned = match lifecycle.extension_controller().replace(replacement) {
            ExtensionControllerReplaceOutcome::Rejected { extension, reason } => {
                assert_eq!(
                    reason.kind(),
                    ExtensionControllerRejectionKind::ReplacementDisabled
                );
                extension
            }
            outcome => panic!("a Reject replacement returned {outcome:?}"),
        };
        assert_eq!(returned.id(), MANAGED_EXTENSION);
        assert_eq!(lifecycle.app().extension_graph_revision(), revision);
        assert!(lifecycle.app().restart_reason().is_none());

        let mut exit = lifecycle.begin_final_exit();
        assert!(matches!(exit.poll(), LifecycleFinalExitOutcome::Exited));
    }

    #[test]
    fn focused_extension_operation_is_exact_across_lifecycles() {
        let spawner = RetainedSpawner::default();
        let mut bootstrap = ApplicationLifecycleBootstrap::new_with_execution_ports(
            FakePort::default(),
            Arc::new(LifecycleTestDispatcher),
            Arc::new(spawner.clone()),
        );
        let (_sender, source) = byte_channel();
        assert!(matches!(
            bootstrap.install_extension(managed_subscription_extension(MANAGED_EXTENSION, source,)),
            LifecycleExtensionInstallOutcome::Installed { .. }
        ));
        assert_eq!(spawner.poll_drivers(), [Poll::Pending]);
        let mut lifecycle = attach_bootstrap(bootstrap);

        let operation = match lifecycle
            .extension_controller()
            .uninstall(MANAGED_EXTENSION)
        {
            ExtensionControllerUninstallOutcome::Pending(operation) => operation,
            outcome => panic!("managed unregister must remain pending, got {outcome:?}"),
        };

        let mut foreign = attach_bootstrap(ApplicationLifecycleBootstrap::new(FakePort::default()));
        let operation = match foreign.extension_controller().poll(operation) {
            ExtensionControllerPollOutcome::InvalidOperation(invalid) => {
                assert_eq!(
                    invalid.reason(),
                    InvalidExtensionControllerOperationReason::StaleOrForeign
                );
                invalid.into_operation()
            }
            outcome => panic!("a foreign lifecycle accepted an operation: {outcome:?}"),
        };

        assert_eq!(spawner.poll_drivers(), [Poll::Ready(())]);
        assert!(matches!(
            lifecycle.extension_controller().poll(operation),
            ExtensionControllerPollOutcome::Committed(change)
                if change.operation() == ExtensionControllerOperationKind::Uninstall
                    && change.extension() == MANAGED_EXTENSION
        ));

        let mut foreign_exit = foreign.begin_final_exit();
        assert!(matches!(
            foreign_exit.poll(),
            LifecycleFinalExitOutcome::Exited
        ));
        let mut exit = lifecycle.begin_final_exit();
        assert!(matches!(exit.poll(), LifecycleFinalExitOutcome::Exited));
    }

    #[test]
    fn focused_extension_operation_becomes_stale_after_owner_driven_completion() {
        let spawner = RetainedSpawner::default();
        let mut bootstrap = ApplicationLifecycleBootstrap::new_with_execution_ports(
            FakePort::default(),
            Arc::new(LifecycleTestDispatcher),
            Arc::new(spawner.clone()),
        );
        let (_sender, source) = byte_channel();
        assert!(matches!(
            bootstrap.install_extension(managed_subscription_extension(MANAGED_EXTENSION, source,)),
            LifecycleExtensionInstallOutcome::Installed { .. }
        ));
        assert_eq!(spawner.poll_drivers(), [Poll::Pending]);
        let mut lifecycle = attach_bootstrap(bootstrap);
        let operation = match lifecycle
            .extension_controller()
            .uninstall(MANAGED_EXTENSION)
        {
            ExtensionControllerUninstallOutcome::Pending(operation) => operation,
            outcome => panic!("managed unregister must remain pending, got {outcome:?}"),
        };

        assert_eq!(spawner.poll_drivers(), [Poll::Ready(())]);
        assert!(matches!(
            lifecycle.poll_extension_operation(),
            Some(LifecycleExtensionOperationOutcome::Committed {
                kind: LifecycleExtensionOperationKind::Uninstall,
                ..
            })
        ));
        assert!(matches!(
            lifecycle.extension_controller().poll(operation),
            ExtensionControllerPollOutcome::InvalidOperation(invalid)
                if invalid.reason()
                    == InvalidExtensionControllerOperationReason::StaleOrForeign
        ));

        let mut exit = lifecycle.begin_final_exit();
        assert!(matches!(exit.poll(), LifecycleFinalExitOutcome::Exited));
    }

    #[test]
    fn focused_extension_operation_cannot_drive_a_later_operation_in_the_same_lifecycle() {
        let spawner = RetainedSpawner::default();
        let mut bootstrap = ApplicationLifecycleBootstrap::new_with_execution_ports(
            FakePort::default(),
            Arc::new(LifecycleTestDispatcher),
            Arc::new(spawner.clone()),
        );
        let (_first_sender, first_source) = byte_channel();
        assert!(matches!(
            bootstrap.install_extension(managed_subscription_extension(
                MANAGED_EXTENSION,
                first_source,
            )),
            LifecycleExtensionInstallOutcome::Installed { .. }
        ));
        assert_eq!(spawner.poll_drivers(), [Poll::Pending]);
        let mut lifecycle = attach_bootstrap(bootstrap);

        let stale = match lifecycle
            .extension_controller()
            .uninstall(MANAGED_EXTENSION)
        {
            ExtensionControllerUninstallOutcome::Pending(operation) => operation,
            outcome => panic!("the first unregister must remain pending, got {outcome:?}"),
        };
        assert_eq!(spawner.poll_drivers(), [Poll::Ready(())]);
        assert!(matches!(
            lifecycle.poll_extension_operation(),
            Some(LifecycleExtensionOperationOutcome::Committed {
                kind: LifecycleExtensionOperationKind::Uninstall,
                ..
            })
        ));

        let (_second_sender, second_source) = byte_channel();
        assert!(matches!(
            lifecycle
                .extension_controller()
                .install(managed_subscription_extension(
                    MANAGED_EXTENSION,
                    second_source,
                )),
            ExtensionControllerInstallOutcome::Installed(_)
        ));
        assert_eq!(spawner.poll_drivers(), [Poll::Pending]);
        let current = match lifecycle
            .extension_controller()
            .uninstall(MANAGED_EXTENSION)
        {
            ExtensionControllerUninstallOutcome::Pending(operation) => operation,
            outcome => panic!("the second unregister must remain pending, got {outcome:?}"),
        };

        let stale = match lifecycle.extension_controller().poll(stale) {
            ExtensionControllerPollOutcome::InvalidOperation(invalid) => {
                assert_eq!(
                    invalid.reason(),
                    InvalidExtensionControllerOperationReason::StaleOrForeign
                );
                invalid.into_operation()
            }
            outcome => panic!("an old operation advanced a later transaction: {outcome:?}"),
        };
        drop(stale);

        assert_eq!(spawner.poll_drivers(), [Poll::Ready(())]);
        assert!(matches!(
            lifecycle.extension_controller().poll(current),
            ExtensionControllerPollOutcome::Committed(change)
                if change.operation() == ExtensionControllerOperationKind::Uninstall
                    && change.extension() == MANAGED_EXTENSION
        ));

        let mut exit = lifecycle.begin_final_exit();
        assert!(matches!(exit.poll(), LifecycleFinalExitOutcome::Exited));
    }

    #[test]
    fn forgotten_extension_operation_does_not_cancel_lifecycle_teardown() {
        let spawner = RetainedSpawner::default();
        let mut bootstrap = ApplicationLifecycleBootstrap::new_with_execution_ports(
            FakePort::default(),
            Arc::new(LifecycleTestDispatcher),
            Arc::new(spawner.clone()),
        );
        let (_sender, source) = byte_channel();
        assert!(matches!(
            bootstrap.install_extension(managed_subscription_extension(MANAGED_EXTENSION, source,)),
            LifecycleExtensionInstallOutcome::Installed { .. }
        ));
        assert_eq!(spawner.poll_drivers(), [Poll::Pending]);
        let mut lifecycle = attach_bootstrap(bootstrap);
        let operation = match lifecycle
            .extension_controller()
            .uninstall(MANAGED_EXTENSION)
        {
            ExtensionControllerUninstallOutcome::Pending(operation) => operation,
            outcome => panic!("managed unregister must remain pending, got {outcome:?}"),
        };
        std::mem::forget(operation);

        let mut exit = lifecycle.begin_final_exit();
        assert!(matches!(
            exit.poll(),
            LifecycleFinalExitOutcome::Pending { .. }
        ));
        assert_eq!(spawner.poll_drivers(), [Poll::Ready(())]);
        assert!(matches!(exit.poll(), LifecycleFinalExitOutcome::Exited));
    }

    #[test]
    fn focused_extension_controller_prioritizes_sticky_recovery_over_busy() {
        let spawner = RetainedSpawner::default();
        let mut bootstrap = ApplicationLifecycleBootstrap::new_with_execution_ports(
            FakePort::default(),
            Arc::new(LifecycleTestDispatcher),
            Arc::new(spawner.clone()),
        );
        let (_sender, source) = byte_channel();
        assert!(matches!(
            bootstrap.install_extension(managed_subscription_extension(MANAGED_EXTENSION, source,)),
            LifecycleExtensionInstallOutcome::Installed { .. }
        ));
        assert_eq!(spawner.poll_drivers(), [Poll::Pending]);
        let mut lifecycle = attach_bootstrap(bootstrap);
        let operation = match lifecycle
            .extension_controller()
            .uninstall(MANAGED_EXTENSION)
        {
            ExtensionControllerUninstallOutcome::Pending(operation) => operation,
            outcome => panic!("managed unregister must remain pending, got {outcome:?}"),
        };
        let reason = RuntimeRestartReason::Extension(ExtensionRestartReason::CommitPanic);
        lifecycle
            .app()
            .runtime()
            .request_restart_no_unwind(reason.clone());

        let outcome = lifecycle
            .extension_controller()
            .install(managed_extension(SECOND_MANAGED_EXTENSION, None));
        let ExtensionControllerInstallOutcome::RecoveryRequired(mut recovery) = outcome else {
            panic!("sticky recovery was hidden behind a reversible busy outcome")
        };
        assert_eq!(
            recovery.operation(),
            ExtensionControllerOperationKind::Install
        );
        assert_eq!(recovery.extension(), SECOND_MANAGED_EXTENSION);
        assert!(recovery.take_preserved_extension().is_some());
        assert_eq!(lifecycle.app().restart_reason(), Some(reason));
        drop(operation);

        assert_eq!(spawner.poll_drivers(), [Poll::Ready(())]);
        let mut exit = lifecycle.begin_final_exit();
        assert!(matches!(
            exit.poll(),
            LifecycleFinalExitOutcome::ExitedWithFailure { .. }
        ));
    }

    #[test]
    fn running_lifecycle_install_preflight_panic_does_not_drop_the_transferred_extension() {
        let drops = Rc::new(Cell::new(0));
        let mut lifecycle =
            attach_bootstrap(ApplicationLifecycleBootstrap::new(FakePort::default()));

        let runtime = Rc::clone(lifecycle.app().runtime());
        let extensions = runtime.borrow_extensions_for_test();
        let panic = catch_unwind(AssertUnwindSafe(|| {
            lifecycle.install_extension(managed_counted_extension_version(
                ExtensionVersion::new(1, 0, 0),
                ExtensionBuilderReplacementPolicy::Reject,
                Rc::clone(&drops),
            ))
        }));
        drop(extensions);

        assert!(panic.is_err());
        assert_eq!(
            drops.get(),
            0,
            "a transferred Extension must remain fail-closed when runtime preflight panics"
        );
        assert_eq!(
            lifecycle.app().restart_reason(),
            Some(RuntimeRestartReason::Extension(
                ExtensionRestartReason::CommitPanic
            ))
        );
        assert_eq!(lifecycle.app().extension_graph_revision(), 0);
        assert!(
            lifecycle
                .app()
                .runtime()
                .extensions
                .borrow()
                .live
                .snapshot
                .extensions
                .is_empty()
        );

        let mut exit = lifecycle.begin_final_exit();
        assert!(matches!(
            exit.poll(),
            LifecycleFinalExitOutcome::ExitedWithFailure { .. }
        ));
        assert_eq!(drops.get(), 0);
    }

    #[test]
    fn running_lifecycle_replace_preflight_panic_does_not_drop_the_transferred_extension() {
        let installed_drops = Rc::new(Cell::new(0));
        let incoming_drops = Rc::new(Cell::new(0));
        let mut bootstrap = ApplicationLifecycleBootstrap::new(FakePort::default());
        assert!(matches!(
            bootstrap.install_extension(managed_counted_extension_version(
                ExtensionVersion::new(1, 0, 0),
                ExtensionBuilderReplacementPolicy::Reject,
                Rc::clone(&installed_drops),
            )),
            LifecycleExtensionInstallOutcome::Installed { .. }
        ));
        let mut lifecycle = attach_bootstrap(bootstrap);
        let revision = lifecycle.app().extension_graph_revision();
        let runtime = Rc::clone(lifecycle.app().runtime());
        let extensions = runtime.borrow_extensions_for_test();

        let panic = catch_unwind(AssertUnwindSafe(|| {
            lifecycle.replace_extension(managed_counted_extension_version(
                ExtensionVersion::new(1, 1, 0),
                ExtensionBuilderReplacementPolicy::Reset,
                Rc::clone(&incoming_drops),
            ))
        }));
        drop(extensions);

        assert!(panic.is_err());
        assert_eq!(incoming_drops.get(), 0);
        assert_eq!(installed_drops.get(), 0);
        assert_eq!(lifecycle.app().extension_graph_revision(), revision);
        assert_eq!(
            lifecycle.app().restart_reason(),
            Some(RuntimeRestartReason::Extension(
                ExtensionRestartReason::CommitPanic
            ))
        );

        let mut exit = lifecycle.begin_final_exit();
        assert!(matches!(
            exit.poll(),
            LifecycleFinalExitOutcome::ExitedWithFailure { .. }
        ));
        assert_eq!(incoming_drops.get(), 0);
        assert_eq!(installed_drops.get(), 1);
    }

    #[test]
    fn running_lifecycle_returns_exact_preclose_replacement_rejection() {
        let mut bootstrap = ApplicationLifecycleBootstrap::new(FakePort::default());
        assert!(matches!(
            bootstrap.install_extension(managed_extension(MANAGED_EXTENSION, Some(7))),
            LifecycleExtensionInstallOutcome::Installed { .. }
        ));
        let mut lifecycle = attach_bootstrap(bootstrap);
        let revision = lifecycle.app().extension_graph_revision();
        let replacement = managed_extension_version(
            MANAGED_EXTENSION,
            ExtensionVersion::new(1, 1, 0),
            ExtensionBuilderReplacementPolicy::Reject,
            Some(11),
        );

        let returned = match lifecycle.replace_extension(replacement) {
            LifecycleExtensionOperationOutcome::Rejected {
                kind: LifecycleExtensionOperationKind::Replace,
                extension: MANAGED_EXTENSION,
                value: Some(extension),
                error:
                    LifecycleExtensionOperationError::Extension(ExtensionError::ReplacementRejected {
                        extension: MANAGED_EXTENSION,
                    }),
            } => extension,
            _ => panic!("a Reject replacement must return the exact staged Extension"),
        };
        assert_eq!(returned.id(), MANAGED_EXTENSION);
        assert_eq!(lifecycle.app().extension_graph_revision(), revision);
        assert!(lifecycle.app().restart_reason().is_none());

        let mut exit = lifecycle.begin_final_exit();
        assert!(matches!(exit.poll(), LifecycleFinalExitOutcome::Exited));
    }

    #[test]
    fn focused_extension_controller_retained_ui_requires_recovery_before_owner_closing() {
        let mut bootstrap = ApplicationLifecycleBootstrap::new(FakePort::default());
        assert!(matches!(
            bootstrap.install_extension(managed_extension(MANAGED_EXTENSION, Some(7))),
            LifecycleExtensionInstallOutcome::Installed { .. }
        ));
        let mut lifecycle = attach_bootstrap(bootstrap);
        let revision = lifecycle.app().extension_graph_revision();
        let graph = lifecycle.app().extension_graph_fingerprint();
        let owner = lifecycle
            .app()
            .runtime()
            .extensions
            .borrow()
            .owner(MANAGED_EXTENSION)
            .unwrap();
        let window = match lifecycle.open_initial_window(
            request(72),
            (),
            |port, app, authority, _, id, entity| {
                commit_initial_root_observing_managed_resource(port, app, authority, id, entity, 7)
            },
        ) {
            LifecycleWindowOpenOutcome::Committed { window } => window,
            _ => panic!("the resource-observing Window must commit"),
        };
        let reason = RuntimeRestartReason::Extension(
            ExtensionRestartReason::WindowUiReconstructionUnavailable {
                departing: vec![MANAGED_EXTENSION],
                product_count: 1,
            },
        );
        let replacement = managed_extension_version(
            MANAGED_EXTENSION,
            ExtensionVersion::new(1, 1, 0),
            ExtensionBuilderReplacementPolicy::Reset,
            Some(11),
        );

        assert_eq!(
            lifecycle
                .app()
                .runtime()
                .outstanding_window_ui_product_count(),
            1
        );
        let returned = match lifecycle.extension_controller().replace(replacement) {
            ExtensionControllerReplaceOutcome::RecoveryRequired(mut recovery)
                if recovery.operation() == ExtensionControllerOperationKind::Replace
                    && recovery.extension() == MANAGED_EXTENSION =>
            {
                recovery
                    .take_preserved_extension()
                    .expect("retained UI cleanup authenticates the incoming Extension")
            }
            ExtensionControllerReplaceOutcome::Rejected { extension, reason } => {
                panic!(
                    "retained UI was reversibly rejected: extension={:?}, reason={reason:?}",
                    extension.id()
                )
            }
            ExtensionControllerReplaceOutcome::Pending(_) => {
                panic!("retained UI unexpectedly entered a pending transaction")
            }
            ExtensionControllerReplaceOutcome::Committed(_) => {
                panic!("retained UI unexpectedly committed in process")
            }
            _ => panic!("retained UI returned an unknown controller outcome"),
        };
        assert_eq!(returned.id(), MANAGED_EXTENSION);
        assert_eq!(lifecycle.app().extension_graph_revision(), revision);
        assert_eq!(lifecycle.app().extension_graph_fingerprint(), graph);
        assert_eq!(lifecycle.app().owner_state(owner), Ok(OwnerState::Open));
        assert_eq!(lifecycle.app().restart_reason(), Some(reason.clone()));
        assert_eq!(
            lifecycle.window(window.platform_window()).unwrap().id,
            window
        );

        let mut exit = lifecycle.begin_final_exit();
        match exit.poll() {
            LifecycleFinalExitOutcome::ExitedWithFailure { first_failure, .. } => {
                assert!(matches!(
                    first_failure.as_ref(),
                    LifecycleFinalExitError::RuntimeRecovery(observed) if observed == &reason
                ));
            }
            _ => panic!("restart-only retained UI must exit with the preserved failure"),
        }
    }

    #[test]
    fn running_lifecycle_retains_exact_pending_uninstall_and_blocks_window_changes() {
        let spawner = RetainedSpawner::default();
        let mut bootstrap = ApplicationLifecycleBootstrap::new_with_execution_ports(
            FakePort::default(),
            Arc::new(LifecycleTestDispatcher),
            Arc::new(spawner.clone()),
        );
        let (_sender, source) = byte_channel();
        assert!(matches!(
            bootstrap.install_extension(managed_subscription_extension(MANAGED_EXTENSION, source,)),
            LifecycleExtensionInstallOutcome::Installed { .. }
        ));
        assert_eq!(spawner.poll_drivers(), [Poll::Pending]);
        let mut lifecycle = attach_bootstrap(bootstrap);

        let deadline = match lifecycle.uninstall_extension(MANAGED_EXTENSION) {
            LifecycleExtensionOperationOutcome::Pending {
                kind: LifecycleExtensionOperationKind::Uninstall,
                extension: MANAGED_EXTENSION,
                next_deadline: Some(deadline),
                ..
            } => deadline,
            _ => panic!("the original uninstall must retain its finite scheduling obligation"),
        };
        assert_eq!(lifecycle.next_quiescence_deadline(), Some(deadline));
        let _ = lifecycle.poll_async_work();
        assert_eq!(lifecycle.next_quiescence_deadline(), Some(deadline));
        assert!(matches!(
            lifecycle.install_extension(managed_extension(SECOND_MANAGED_EXTENSION, None)),
            LifecycleExtensionOperationOutcome::Rejected {
                value: Some(_),
                error: LifecycleExtensionOperationError::OperationAlreadyPending {
                    extension: MANAGED_EXTENSION,
                },
                ..
            }
        ));
        assert!(matches!(
            lifecycle.open_initial_window(
                request(71),
                71_u64,
                |_, app, authority, _, id, entity| {
                    commit_initial_root(app, authority, id, entity)
                },
            ),
            LifecycleWindowOpenOutcome::Rejected {
                value: 71,
                error: LifecycleWindowOpenError::Protocol(
                    LifecycleProtocolError::ExtensionOperationPending {
                        extension: MANAGED_EXTENSION,
                    }
                ),
            }
        ));

        assert_eq!(spawner.poll_drivers(), [Poll::Ready(())]);
        let completed = lifecycle
            .poll_extension_operation()
            .expect("the lifecycle retains the exact pending uninstall");
        assert!(matches!(
            completed,
            LifecycleExtensionOperationOutcome::Committed {
                kind: LifecycleExtensionOperationKind::Uninstall,
                change,
            } if change.removed() == [MANAGED_EXTENSION]
        ));
        assert!(lifecycle.poll_extension_operation().is_none());

        let mut exit = lifecycle.begin_final_exit();
        assert!(matches!(exit.poll(), LifecycleFinalExitOutcome::Exited));
    }

    #[test]
    fn final_exit_completes_the_exact_pending_lifecycle_extension_operation() {
        let spawner = RetainedSpawner::default();
        let mut bootstrap = ApplicationLifecycleBootstrap::new_with_execution_ports(
            FakePort::default(),
            Arc::new(LifecycleTestDispatcher),
            Arc::new(spawner.clone()),
        );
        let (sender, source) = byte_channel();
        assert!(matches!(
            bootstrap.install_extension(managed_subscription_extension(MANAGED_EXTENSION, source,)),
            LifecycleExtensionInstallOutcome::Installed { .. }
        ));
        assert_eq!(spawner.poll_drivers(), [Poll::Pending]);
        let mut lifecycle = attach_bootstrap(bootstrap);
        assert!(matches!(
            lifecycle.uninstall_extension(MANAGED_EXTENSION),
            LifecycleExtensionOperationOutcome::Pending { .. }
        ));

        let mut exit = lifecycle.begin_final_exit();
        assert!(matches!(
            exit.poll(),
            LifecycleFinalExitOutcome::Pending { .. }
        ));
        assert!(sender.try_send([1_u8]).is_err());
        assert_eq!(spawner.poll_drivers(), [Poll::Ready(())]);
        assert!(matches!(exit.poll(), LifecycleFinalExitOutcome::Exited));
    }

    #[test]
    fn running_lifecycle_preserves_activation_panic_and_canonical_recovery() {
        let mut lifecycle =
            attach_bootstrap(ApplicationLifecycleBootstrap::new_with_execution_ports(
                FakePort::default(),
                Arc::new(LifecycleTestDispatcher),
                Arc::new(RetainedSpawner::default()),
            ));
        let reason = RuntimeRestartReason::Extension(ExtensionRestartReason::ActivationPanic {
            extension: MANAGED_EXTENSION,
        });

        let panic = match catch_unwind(AssertUnwindSafe(|| {
            lifecycle.install_extension(managed_subscription_extension(
                MANAGED_EXTENSION,
                PanickingBootstrapSource,
            ))
        })) {
            Ok(_) => panic!("the running lifecycle must resume the original activation panic"),
            Err(panic) => panic,
        };
        assert_eq!(
            panic.downcast_ref::<&str>(),
            Some(&"bootstrap source activation panicked")
        );
        assert_eq!(lifecycle.app().restart_reason(), Some(reason.clone()));

        let mut exit = lifecycle.begin_final_exit();
        assert!(matches!(
            exit.poll(),
            LifecycleFinalExitOutcome::ExitedWithFailure { .. }
        ));
    }

    #[test]
    fn pending_lifecycle_extension_deadline_clears_the_exact_operation_for_final_exit() {
        let spawner = RetainedSpawner::default();
        let mut bootstrap = ApplicationLifecycleBootstrap::new_with_execution_ports(
            FakePort::default(),
            Arc::new(LifecycleTestDispatcher),
            Arc::new(spawner.clone()),
        );
        let (_sender, source) = byte_channel();
        assert!(matches!(
            bootstrap.install_extension(managed_subscription_extension(MANAGED_EXTENSION, source,)),
            LifecycleExtensionInstallOutcome::Installed { .. }
        ));
        assert_eq!(spawner.poll_drivers(), [Poll::Pending]);
        let mut lifecycle = attach_bootstrap(bootstrap);
        assert!(matches!(
            lifecycle.uninstall_extension(MANAGED_EXTENSION),
            LifecycleExtensionOperationOutcome::Pending { .. }
        ));
        lifecycle.expire_extension_operation_now_for_test();
        let reason =
            RuntimeRestartReason::Extension(ExtensionRestartReason::TransactionDeadlineExceeded {
                departing: vec![MANAGED_EXTENSION],
            });

        assert!(matches!(
            lifecycle
                .poll_extension_operation()
                .expect("the expired operation still has one terminal disposition"),
            LifecycleExtensionOperationOutcome::RecoveryRequired {
                kind: LifecycleExtensionOperationKind::Uninstall,
                extension: MANAGED_EXTENSION,
                value: None,
                error: LifecycleExtensionOperationError::RuntimeRecovery(observed),
            } if observed == reason
        ));
        assert!(lifecycle.poll_extension_operation().is_none());
        assert_eq!(lifecycle.app().restart_reason(), Some(reason));
        assert_eq!(spawner.poll_drivers(), [Poll::Ready(())]);

        let mut exit = lifecycle.begin_final_exit();
        assert!(matches!(
            exit.poll(),
            LifecycleFinalExitOutcome::ExitedWithFailure { .. }
        ));
    }

    #[test]
    fn final_exit_waits_for_managed_subscription_unregister_acknowledgement() {
        let spawner = RetainedSpawner::default();
        let mut bootstrap = ApplicationLifecycleBootstrap::new_with_execution_ports(
            FakePort::default(),
            Arc::new(LifecycleTestDispatcher),
            Arc::new(spawner.clone()),
        );
        let (sender, source) = byte_channel();

        assert!(matches!(
            bootstrap.install_extension(managed_subscription_extension(MANAGED_EXTENSION, source,)),
            LifecycleExtensionInstallOutcome::Installed { .. }
        ));
        assert_eq!(spawner.poll_drivers(), [Poll::Pending]);

        let mut exit = attach_bootstrap(bootstrap).begin_final_exit();
        assert!(matches!(
            exit.poll(),
            LifecycleFinalExitOutcome::Pending { .. }
        ));
        assert!(sender.try_send([1_u8]).is_err());

        assert_eq!(spawner.poll_drivers(), [Poll::Ready(())]);
        assert!(matches!(exit.poll(), LifecycleFinalExitOutcome::Exited));
    }

    #[test]
    fn final_exit_waits_for_every_scoped_subscription_unregister_acknowledgement() {
        let spawner = RetainedSpawner::default();
        let mut bootstrap = ApplicationLifecycleBootstrap::new_with_execution_ports(
            FakePort::default(),
            Arc::new(LifecycleTestDispatcher),
            Arc::new(spawner.clone()),
        );
        let app = bootstrap
            .app
            .as_mut()
            .expect("an active bootstrap retains its Application");
        let _ = app
            .create_workspace_scope(
                crate::resource::ScopeKey::from_u128(0x5c01),
                "first lifecycle scoped Subscription",
            )
            .unwrap();
        let _ = app
            .create_workspace_scope(
                crate::resource::ScopeKey::from_u128(0x5c02),
                "second lifecycle scoped Subscription",
            )
            .unwrap();

        assert!(matches!(
            bootstrap.install_extension(managed_scoped_subscription_extension(MANAGED_EXTENSION)),
            LifecycleExtensionInstallOutcome::Installed { .. }
        ));
        assert_eq!(spawner.poll_drivers(), [Poll::Pending, Poll::Pending]);

        let mut exit = attach_bootstrap(bootstrap).begin_final_exit();
        assert!(matches!(
            exit.poll(),
            LifecycleFinalExitOutcome::Pending { .. }
        ));
        assert_eq!(spawner.poll_drivers(), [Poll::Ready(()), Poll::Ready(())]);
        assert!(matches!(exit.poll(), LifecycleFinalExitOutcome::Exited));
    }

    #[test]
    fn final_exit_retains_an_unacknowledged_managed_subscription_after_its_deadline() {
        let spawner = RetainedSpawner::default();
        let mut bootstrap = ApplicationLifecycleBootstrap::new_with_execution_ports(
            FakePort::default(),
            Arc::new(LifecycleTestDispatcher),
            Arc::new(spawner.clone()),
        );
        let (_sender, source) = byte_channel();

        assert!(matches!(
            bootstrap.install_extension(managed_subscription_extension(MANAGED_EXTENSION, source,)),
            LifecycleExtensionInstallOutcome::Installed { .. }
        ));
        assert_eq!(spawner.poll_drivers(), [Poll::Pending]);
        let owner = bootstrap
            .app
            .as_ref()
            .expect("bootstrap retains its Application")
            .runtime()
            .extensions
            .borrow()
            .owner(MANAGED_EXTENSION)
            .unwrap();

        let mut exit = attach_bootstrap(bootstrap).begin_final_exit();
        assert!(matches!(
            exit.poll(),
            LifecycleFinalExitOutcome::Pending { .. }
        ));
        exit.app().expire_owner_quiescence_now_for_test(owner);

        assert!(matches!(
            exit.poll(),
            LifecycleFinalExitOutcome::RetainedAtProcessBoundary {
                runtime_blocker: Some(blocker),
                ..
            } if matches!(
                blocker.as_ref(),
                LifecycleFinalExitRuntimeBlocker::ExtensionShutdown(
                    ExtensionError::RuntimeUnavailable(RuntimeEntryError::RestartPending {
                        reason: RuntimeRestartReason::Quiescence(reason),
                    })
                ) if reason.blockers().iter().any(|blocker| {
                    blocker.label() == "lifecycle bootstrap source"
                })
            )
        ));
    }

    #[test]
    fn final_exit_preserves_managed_subscription_driver_failure_before_timeout() {
        let spawner = RetainedSpawner::default();
        let mut bootstrap = ApplicationLifecycleBootstrap::new_with_execution_ports(
            FakePort::default(),
            Arc::new(LifecycleTestDispatcher),
            Arc::new(spawner.clone()),
        );
        let (_sender, source) = byte_channel();

        assert!(matches!(
            bootstrap.install_extension(managed_subscription_extension(MANAGED_EXTENSION, source,)),
            LifecycleExtensionInstallOutcome::Installed { .. }
        ));
        assert_eq!(spawner.poll_drivers(), [Poll::Pending]);
        let owner = bootstrap
            .app
            .as_ref()
            .expect("bootstrap retains its Application")
            .runtime()
            .extensions
            .borrow()
            .owner(MANAGED_EXTENSION)
            .unwrap();

        let mut exit = attach_bootstrap(bootstrap).begin_final_exit();
        assert!(matches!(
            exit.poll(),
            LifecycleFinalExitOutcome::Pending { .. }
        ));
        spawner.drop_all();
        exit.app().expire_owner_quiescence_now_for_test(owner);

        assert!(matches!(
            exit.poll(),
            LifecycleFinalExitOutcome::RetainedAtProcessBoundary {
                first_failure,
                runtime_blocker: Some(blocker),
                ..
            } if matches!(
                first_failure.as_ref(),
                LifecycleFinalExitError::RuntimeRecovery(
                    RuntimeRestartReason::SubscriptionDriverFailed {
                        owner: failed_owner,
                        ..
                    }
                ) if *failed_owner == owner
            ) && matches!(
                blocker.as_ref(),
                LifecycleFinalExitRuntimeBlocker::ExtensionShutdown(
                    ExtensionError::RuntimeUnavailable(RuntimeEntryError::RestartPending {
                        reason: RuntimeRestartReason::SubscriptionDriverFailed {
                            owner: failed_owner,
                            ..
                        },
                    })
                ) if *failed_owner == owner
            )
        ));
    }

    #[test]
    fn final_exit_blocks_when_runtime_authority_state_disagrees_with_lifecycle_ownership() {
        let lifecycle = attach_bootstrap(ApplicationLifecycleBootstrap::new(FakePort::default()));
        lifecycle.app().runtime().release_ui_authority_for_test();

        let mut exit = lifecycle.begin_final_exit();
        assert!(matches!(
            exit.poll(),
            LifecycleFinalExitOutcome::RetainedAtProcessBoundary {
                runtime_blocker: Some(blocker),
                ..
            } if matches!(
                blocker.as_ref(),
                LifecycleFinalExitRuntimeBlocker::WindowUiProductsLive(state)
                    if !state.ui_authority_attached
            )
        ));
    }

    #[test]
    fn final_exit_rechecks_authority_detachment_after_dropping_the_local_lease() {
        let lifecycle = attach_bootstrap(ApplicationLifecycleBootstrap::new(FakePort::default()));
        let mut exit = lifecycle.begin_final_exit();
        exit.skip_authority_runtime_release_on_drop();

        assert!(matches!(
            exit.poll(),
            LifecycleFinalExitOutcome::RetainedAtProcessBoundary {
                runtime_blocker: Some(blocker),
                ..
            } if matches!(
                blocker.as_ref(),
                LifecycleFinalExitRuntimeBlocker::WindowUiProductsLive(state)
                    if state.ui_authority_attached
            )
        ));
    }

    #[test]
    fn final_exit_blocks_window_subscription_ready_index_residue() {
        let lifecycle = attach_bootstrap(ApplicationLifecycleBootstrap::new(FakePort::default()));
        lifecycle
            .app()
            .runtime()
            .inject_window_subscription_ready_residue_for_test(lifecycle.app().app_scope());

        let mut exit = lifecycle.begin_final_exit();
        assert!(matches!(
            exit.poll(),
            LifecycleFinalExitOutcome::RetainedAtProcessBoundary {
                runtime_blocker: Some(blocker),
                ..
            } if matches!(
                blocker.as_ref(),
                LifecycleFinalExitRuntimeBlocker::WindowUiProductsLive(state)
                    if state.window_subscriptions.ready_sources == 1
            )
        ));
    }

    #[test]
    fn final_exit_blocks_an_empty_extension_graph_with_orphan_ledger_state() {
        let mut lifecycle =
            attach_bootstrap(ApplicationLifecycleBootstrap::new(FakePort::default()));
        let root_owner = lifecycle.app().owner();
        let orphan = lifecycle
            .app
            .as_mut()
            .expect("an active lifecycle retains its Application")
            .create_owner_internal(OwnerKind::Extension, Some(root_owner))
            .unwrap();
        lifecycle
            .app()
            .runtime()
            .extensions
            .borrow_mut()
            .bind_owner_for_test(
                MANAGED_EXTENSION,
                lifecycle.app().owner_origin(orphan).unwrap(),
            );

        let mut exit = lifecycle.begin_final_exit();
        assert!(matches!(
            exit.poll(),
            LifecycleFinalExitOutcome::RetainedAtProcessBoundary {
                runtime_blocker: Some(blocker),
                ..
            } if matches!(
                blocker.as_ref(),
                LifecycleFinalExitRuntimeBlocker::ExtensionShutdown(
                    ExtensionError::LifecycleShutdownInvariant
                )
            )
        ));
    }

    #[test]
    fn final_exit_blocks_an_empty_extension_graph_with_an_orphan_owner() {
        let mut lifecycle =
            attach_bootstrap(ApplicationLifecycleBootstrap::new(FakePort::default()));
        let root_owner = lifecycle.app().owner();
        lifecycle
            .app
            .as_mut()
            .expect("an active lifecycle retains its Application")
            .create_owner_internal(OwnerKind::Extension, Some(root_owner))
            .unwrap();

        let mut exit = lifecycle.begin_final_exit();
        assert!(matches!(
            exit.poll(),
            LifecycleFinalExitOutcome::RetainedAtProcessBoundary {
                runtime_blocker: Some(blocker),
                ..
            } if matches!(
                blocker.as_ref(),
                LifecycleFinalExitRuntimeBlocker::ExtensionShutdown(
                    ExtensionError::LifecycleShutdownInvariant
                )
            )
        ));
    }

    #[test]
    fn bootstrap_rejects_maintainer_activation_artifact_before_graph_mutation() {
        let mut registrar = ExtensionRegistrar::new(ExtensionManifest::new(
            MANAGED_EXTENSION,
            "raw-maintainer-extension",
            ExtensionVersion::new(1, 0, 0),
        ))
        .unwrap();
        registrar
            .declare_owned_capability(RAW_CAPABILITY_KEY, ExtensionContributionKind::Subscription)
            .unwrap();
        let mut bootstrap = ApplicationLifecycleBootstrap::new(FakePort::default());

        let returned = match bootstrap.install_extension(registrar.finish()) {
            LifecycleExtensionInstallOutcome::Rejected { extension, error } => {
                assert!(matches!(
                    error,
                    LifecycleExtensionInstallError::UnmanagedAuthoring {
                        extension: MANAGED_EXTENSION
                    }
                ));
                extension
            }
            _ => panic!("a maintainer registrar artifact must be returned before install"),
        };
        assert_eq!(returned.id(), MANAGED_EXTENSION);
        drop(returned);

        let lifecycle = attach_bootstrap(bootstrap);
        assert_eq!(lifecycle.app().extension_graph_revision(), 0);
        assert!(lifecycle.app().restart_reason().is_none());
        let mut exit = lifecycle.begin_final_exit();
        assert!(matches!(exit.poll(), LifecycleFinalExitOutcome::Exited));
    }

    #[test]
    fn bootstrap_app_resource_survives_extension_rejection_and_commits_on_retry() {
        let mut registrar = ExtensionRegistrar::new(ExtensionManifest::new(
            MANAGED_EXTENSION,
            "raw-maintainer-extension",
            ExtensionVersion::new(1, 0, 0),
        ))
        .unwrap();
        registrar
            .declare_owned_capability(RAW_CAPABILITY_KEY, ExtensionContributionKind::Subscription)
            .unwrap();
        let mut resources = LifecycleInitialApplicationResources::default();
        resources.push(RUNTIME_APP_RESOURCE, 73);
        let mut bootstrap = ApplicationLifecycleBootstrap::new(FakePort::default());

        let (resources, extensions) = match bootstrap
            .install_application_resources_and_extensions(resources, vec![registrar.finish()])
        {
            LifecycleApplicationStartupOutcome::Rejected {
                resources,
                extensions,
                error,
            } => {
                assert!(matches!(
                    error,
                    LifecycleApplicationStartupError::Extension(
                        LifecycleExtensionBatchInstallError::UnmanagedAuthoring {
                            member: 0,
                            extension: MANAGED_EXTENSION,
                        }
                    )
                ));
                (resources, extensions)
            }
            _ => panic!("a maintainer Extension must return the complete startup intake"),
        };
        assert_eq!(extensions.len(), 1);
        assert_eq!(extensions[0].id(), MANAGED_EXTENSION);
        drop(extensions);
        assert!(
            bootstrap
                .app
                .as_ref()
                .expect("bootstrap retains its Application")
                .read_resource(
                    bootstrap
                        .app
                        .as_ref()
                        .expect("bootstrap retains its Application")
                        .app_scope(),
                    RUNTIME_APP_RESOURCE,
                    |value| *value,
                )
                .is_err()
        );

        assert!(matches!(
            bootstrap.install_application_resources_and_extensions(resources, Vec::new()),
            LifecycleApplicationStartupOutcome::Installed { change: None }
        ));
        let lifecycle = attach_bootstrap(bootstrap);
        assert_eq!(
            lifecycle
                .app()
                .read_resource(lifecycle.app().app_scope(), RUNTIME_APP_RESOURCE, |value| {
                    *value
                },)
                .unwrap(),
            73
        );
        let mut exit = lifecycle.begin_final_exit();
        assert!(matches!(exit.poll(), LifecycleFinalExitOutcome::Exited));
    }

    #[test]
    fn bootstrap_rejects_one_unmanaged_batch_member_before_any_graph_mutation() {
        let mut registrar = ExtensionRegistrar::new(ExtensionManifest::new(
            SECOND_MANAGED_EXTENSION,
            "raw-maintainer-extension",
            ExtensionVersion::new(1, 0, 0),
        ))
        .unwrap();
        registrar
            .declare_owned_capability(RAW_CAPABILITY_KEY, ExtensionContributionKind::Subscription)
            .unwrap();
        let mut bootstrap = ApplicationLifecycleBootstrap::new(FakePort::default());
        let graph = bootstrap
            .app
            .as_ref()
            .expect("bootstrap retains its Application")
            .extension_graph_fingerprint();

        let returned = match bootstrap.install_extensions(vec![
            managed_extension(MANAGED_EXTENSION, Some(73)),
            registrar.finish(),
        ]) {
            LifecycleExtensionBatchInstallOutcome::Rejected { extensions, error } => {
                assert!(matches!(
                    error,
                    LifecycleExtensionBatchInstallError::UnmanagedAuthoring {
                        member: 1,
                        extension: SECOND_MANAGED_EXTENSION
                    }
                ));
                extensions
            }
            _ => panic!("one unmanaged member must reject the complete startup batch"),
        };
        assert_eq!(
            returned.iter().map(Extension::id).collect::<Vec<_>>(),
            vec![MANAGED_EXTENSION, SECOND_MANAGED_EXTENSION]
        );
        drop(returned);
        assert_eq!(
            bootstrap
                .app
                .as_ref()
                .expect("bootstrap retains its Application")
                .extension_graph_revision(),
            0
        );
        assert_eq!(
            bootstrap
                .app
                .as_ref()
                .expect("bootstrap retains its Application")
                .extension_graph_fingerprint(),
            graph
        );
        assert!(
            bootstrap
                .app
                .as_ref()
                .expect("bootstrap retains its Application")
                .restart_reason()
                .is_none()
        );
        assert_eq!(
            bootstrap
                .port
                .as_ref()
                .expect("bootstrap retains its port")
                .prepared,
            0
        );

        let lifecycle = attach_bootstrap(bootstrap);
        let mut exit = lifecycle.begin_final_exit();
        assert!(matches!(exit.poll(), LifecycleFinalExitOutcome::Exited));
    }

    #[test]
    fn bootstrap_runtime_rejection_returns_the_complete_managed_batch_atomically() {
        let resource_id = ResourceId::from_u128(0x1a18);
        let first_resource = Resource::new(
            resource_id,
            "lifecycle-conflicting-resource",
            ResourceSchema::new("lifecycle-conflicting-resource", 1),
            ResourceScopes::APP,
            ResourceRetention::Transient,
        )
        .provided_by_extension(MANAGED_EXTENSION);
        let second_resource = Resource::new(
            resource_id,
            "lifecycle-conflicting-resource",
            ResourceSchema::new("lifecycle-conflicting-resource", 1),
            ResourceScopes::APP,
            ResourceRetention::Transient,
        )
        .provided_by_extension(SECOND_MANAGED_EXTENSION);
        let mut bootstrap = ApplicationLifecycleBootstrap::new(FakePort::default());
        let graph = bootstrap
            .app
            .as_ref()
            .expect("bootstrap retains its Application")
            .extension_graph_fingerprint();

        let returned = match bootstrap.install_extensions(vec![
            managed_extension_with_resource(
                SECOND_MANAGED_EXTENSION,
                LocalContributionKey::from_u128(0x1a19),
                second_resource,
                2,
            ),
            managed_extension_with_resource(
                MANAGED_EXTENSION,
                LocalContributionKey::from_u128(0x1a1a),
                first_resource,
                1,
            ),
        ]) {
            LifecycleExtensionBatchInstallOutcome::Rejected { extensions, error } => {
                assert!(matches!(
                    error,
                    LifecycleExtensionBatchInstallError::Extension(
                        ExtensionError::ExclusiveConflict { .. }
                    )
                ));
                extensions
            }
            _ => panic!("a conflicting managed batch must reject without a prefix commit"),
        };
        assert_eq!(
            returned.iter().map(Extension::id).collect::<Vec<_>>(),
            vec![SECOND_MANAGED_EXTENSION, MANAGED_EXTENSION]
        );
        drop(returned);
        assert_eq!(
            bootstrap
                .app
                .as_ref()
                .expect("bootstrap retains its Application")
                .extension_graph_revision(),
            0
        );
        assert_eq!(
            bootstrap
                .app
                .as_ref()
                .expect("bootstrap retains its Application")
                .extension_graph_fingerprint(),
            graph
        );
        assert!(
            bootstrap
                .app
                .as_ref()
                .expect("bootstrap retains its Application")
                .restart_reason()
                .is_none()
        );
        assert_eq!(
            bootstrap
                .port
                .as_ref()
                .expect("bootstrap retains its port")
                .prepared,
            0
        );

        let lifecycle = attach_bootstrap(bootstrap);
        let mut exit = lifecycle.begin_final_exit();
        assert!(matches!(exit.poll(), LifecycleFinalExitOutcome::Exited));
    }

    #[test]
    fn bootstrap_duplicate_install_returns_the_exact_builder_artifact() {
        let mut bootstrap = ApplicationLifecycleBootstrap::new(FakePort::default());
        assert!(matches!(
            bootstrap.install_extension(managed_extension(MANAGED_EXTENSION, None)),
            LifecycleExtensionInstallOutcome::Installed { .. }
        ));

        let returned = match bootstrap.install_extension(managed_extension(MANAGED_EXTENSION, None))
        {
            LifecycleExtensionInstallOutcome::Rejected { extension, error } => {
                assert!(matches!(
                    error,
                    LifecycleExtensionInstallError::Extension(ExtensionError::DuplicateExtension {
                        extension: MANAGED_EXTENSION
                    })
                ));
                extension
            }
            _ => panic!("a duplicate fresh install must return its exact staged Extension"),
        };
        assert_eq!(returned.id(), MANAGED_EXTENSION);
        drop(returned);

        let lifecycle = attach_bootstrap(bootstrap);
        assert!(lifecycle.app().restart_reason().is_none());
        let mut exit = lifecycle.begin_final_exit();
        assert!(matches!(exit.poll(), LifecycleFinalExitOutcome::Exited));
    }

    #[test]
    fn healthy_bootstrap_cannot_skip_extension_shutdown_through_pre_ui_final_exit() {
        let bootstrap = ApplicationLifecycleBootstrap::new(FakePort::default());

        let bootstrap = match bootstrap.begin_final_exit() {
            Ok(_) => panic!("a healthy bootstrap must attach instead of bypassing shutdown"),
            Err(rejected) => rejected.into_bootstrap(),
        };

        let lifecycle = attach_bootstrap(bootstrap);
        let mut exit = lifecycle.begin_final_exit();
        assert!(matches!(exit.poll(), LifecycleFinalExitOutcome::Exited));
    }

    #[test]
    fn healthy_bootstrap_can_be_explicitly_cancelled_without_acquiring_ui_authority() {
        let bootstrap = ApplicationLifecycleBootstrap::new(FakePort::default());

        let mut exit = bootstrap.begin_cancelled_final_exit();

        assert!(matches!(exit.poll(), LifecycleFinalExitOutcome::Exited));
    }

    #[test]
    fn bootstrap_activation_error_enters_recovery_before_any_window_target_exists() {
        let mut bootstrap = ApplicationLifecycleBootstrap::new_with_execution_ports(
            FakePort::default(),
            Arc::new(LifecycleTestDispatcher),
            Arc::new(RetainedSpawner::default()),
        );

        let outcome = bootstrap.install_extension(managed_subscription_extension(
            MANAGED_EXTENSION,
            FailingBootstrapSource,
        ));

        assert!(matches!(
            outcome,
            LifecycleExtensionInstallOutcome::RecoveryRequired {
                extension: MANAGED_EXTENSION,
                value: None,
                error: LifecycleExtensionInstallError::Extension(ExtensionError::RestartRequired {
                    reason: ExtensionRestartReason::ActivationFailed {
                        extension: MANAGED_EXTENSION
                    }
                })
            }
        ));
        assert_eq!(
            bootstrap
                .app
                .as_ref()
                .expect("bootstrap retains its Application")
                .extension_restart_reason(),
            Some(ExtensionRestartReason::ActivationFailed {
                extension: MANAGED_EXTENSION,
            })
        );
        assert_eq!(
            bootstrap
                .port
                .as_ref()
                .expect("bootstrap retains its port")
                .prepared,
            0
        );
        let mut exit = match bootstrap.begin_final_exit() {
            Ok(exit) => exit,
            Err(_) => panic!("a recovery bootstrap must enter pre-UI final exit"),
        };
        match exit.poll() {
            LifecycleFinalExitOutcome::ExitedWithFailure { .. } => {}
            LifecycleFinalExitOutcome::Pending { .. } => panic!("unexpected pending final exit"),
            LifecycleFinalExitOutcome::Exited => panic!("unexpected clean final exit"),
            LifecycleFinalExitOutcome::RetainedAtProcessBoundary {
                blocked_windows,
                runtime_blocker,
                ..
            } => panic!(
                "unexpected retained final exit: blocked_windows={blocked_windows}, runtime_blocker={runtime_blocker:?}"
            ),
        }
    }

    #[test]
    fn bootstrap_scope_factory_failure_retires_the_partial_child_cohort_during_final_exit() {
        let factory = LocalContributionKey::from_u128(0x1a31);
        let low_key = crate::resource::ScopeKey::from_u128(0x1a32);
        let high_key = crate::resource::ScopeKey::from_u128(0x1a33);
        let mut bootstrap = ApplicationLifecycleBootstrap::new(FakePort::default());
        let app = bootstrap
            .app
            .as_mut()
            .expect("the bootstrap retains its private Application");
        let high_scope = app
            .create_workspace_scope(high_key, "scope-factory-high")
            .unwrap();
        let low_scope = app
            .create_workspace_scope(low_key, "scope-factory-low")
            .unwrap();
        let calls = Rc::new(RefCell::new(Vec::new()));
        let drops = Rc::new(Cell::new(0));
        let calls_by_factory = Rc::clone(&calls);
        let drop_probe = CountedExtensionValue {
            drops: Rc::clone(&drops),
        };
        let mut builder = Extension::builder(
            MANAGED_EXTENSION,
            "lifecycle-scope-factory-failure",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        builder
            .scope_factory(factory, ScopeFactorySelector::EachWorkspace)
            .unwrap()
            .bind(move |cx| {
                let _ = &drop_probe;
                let scope = cx.scope_for_test();
                calls_by_factory.borrow_mut().push(scope);
                if scope == high_scope {
                    return Err(ExtensionFailure::new(
                        "current-workspace-failed",
                        "the second current Workspace rejected its child session",
                    ));
                }
                Ok(())
            })
            .unwrap();

        let outcome = bootstrap.install_extension(builder.finish().unwrap());

        assert!(matches!(
            outcome,
            LifecycleExtensionInstallOutcome::RecoveryRequired {
                extension: MANAGED_EXTENSION,
                value: None,
                error: LifecycleExtensionInstallError::Extension(
                    ExtensionError::ScopeFactoryActivationFailed {
                        extension: MANAGED_EXTENSION,
                        local_key,
                        scope,
                        ref failure,
                    }
                ),
            } if local_key == factory
                && scope == high_scope
                && failure.code() == "current-workspace-failed"
        ));
        assert_eq!(calls.borrow().as_slice(), [low_scope, high_scope]);
        assert_eq!(drops.get(), 1);
        {
            let app = bootstrap
                .app
                .as_ref()
                .expect("the recovery bootstrap retains its Application");
            let state = app.runtime().extensions.borrow().lifecycle_shutdown_state();
            assert_eq!(state.child_sessions, 2);
            assert_eq!(state.child_reverse_owner_mappings, 2);
            assert_eq!(state.child_scope_mappings, 2);
            assert_eq!(state.child_extension_mappings, 2);
            assert_eq!(app.runtime().scope_factories.borrow().entry_count(), 0);
            assert_eq!(
                app.extension_restart_reason(),
                Some(ExtensionRestartReason::ActivationFailed {
                    extension: MANAGED_EXTENSION,
                })
            );
        }

        let mut exit = match bootstrap.begin_final_exit() {
            Ok(exit) => exit,
            Err(_) => panic!("a failed current-scope cohort must enter pre-UI final exit"),
        };
        assert!(matches!(
            exit.poll(),
            LifecycleFinalExitOutcome::ExitedWithFailure { .. }
        ));
        assert_eq!(drops.get(), 1);
    }

    #[test]
    fn final_exit_waits_for_every_scoped_task_child_acknowledgement() {
        let factory = LocalContributionKey::from_u128(0x1a34);
        let spawner = RetainedSpawner::default();
        let mut bootstrap = ApplicationLifecycleBootstrap::new_with_execution_ports(
            FakePort::default(),
            Arc::new(LifecycleTestDispatcher),
            Arc::new(spawner.clone()),
        );
        let app = bootstrap
            .app
            .as_mut()
            .expect("the bootstrap retains its private Application");
        let _ = app
            .create_workspace_scope(
                crate::resource::ScopeKey::from_u128(0x1a35),
                "final-exit scoped Task",
            )
            .unwrap();
        let mut builder = Extension::builder(
            MANAGED_EXTENSION,
            "lifecycle-scoped-task-final-exit",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        builder
            .each_workspace_task(factory)
            .unwrap()
            .bind(scoped_task::run("final-exit scoped Task", || {
                Ok(|cancel: TaskCancellation| async move {
                    std::future::poll_fn(|_| {
                        cancel
                            .is_cancelled()
                            .then_some(())
                            .map_or(Poll::Pending, Poll::Ready)
                    })
                    .await;
                })
            }))
            .unwrap();
        assert!(matches!(
            bootstrap.install_extension(builder.finish().unwrap()),
            LifecycleExtensionInstallOutcome::Installed { .. }
        ));

        let lifecycle = attach_bootstrap(bootstrap);
        let mut exit = lifecycle.begin_final_exit();
        assert!(matches!(
            exit.poll(),
            LifecycleFinalExitOutcome::Pending { .. }
        ));
        assert_eq!(spawner.poll_drivers(), [Poll::Ready(())]);
        assert!(matches!(exit.poll(), LifecycleFinalExitOutcome::Exited));
    }

    #[test]
    fn bootstrap_batch_activation_failure_keeps_the_complete_committed_graph_for_recovery() {
        let mut bootstrap = ApplicationLifecycleBootstrap::new_with_execution_ports(
            FakePort::default(),
            Arc::new(LifecycleTestDispatcher),
            Arc::new(RetainedSpawner::default()),
        );

        let outcome = bootstrap.install_extensions(vec![
            managed_extension(MANAGED_EXTENSION, Some(73)),
            managed_subscription_extension(SECOND_MANAGED_EXTENSION, FailingBootstrapSource),
        ]);

        assert!(matches!(
            outcome,
            LifecycleExtensionBatchInstallOutcome::RecoveryRequired {
                ref extensions,
                error: LifecycleExtensionBatchInstallError::Extension(
                    ExtensionError::RestartRequired {
                        reason: ExtensionRestartReason::ActivationFailed {
                            extension: SECOND_MANAGED_EXTENSION
                        }
                    }
                )
            } if extensions.is_empty()
        ));
        let app = bootstrap
            .app
            .as_ref()
            .expect("bootstrap retains its Application");
        assert_eq!(app.extension_graph_revision(), 1);
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::ActivationFailed {
                extension: SECOND_MANAGED_EXTENSION,
            })
        );
        {
            let ledger = app.runtime().extensions.borrow();
            assert!(ledger.owner(MANAGED_EXTENSION).is_ok());
            assert!(ledger.owner(SECOND_MANAGED_EXTENSION).is_ok());
        }
        assert_eq!(
            bootstrap
                .port
                .as_ref()
                .expect("bootstrap retains its port")
                .prepared,
            0
        );

        let mut exit = match bootstrap.begin_final_exit() {
            Ok(exit) => exit,
            Err(_) => panic!("a recovery bootstrap must enter pre-UI final exit"),
        };
        assert!(matches!(
            exit.poll(),
            LifecycleFinalExitOutcome::ExitedWithFailure { .. }
        ));
    }

    #[test]
    fn restart_pending_bootstrap_returns_the_next_builder_artifact_with_recovery() {
        let mut bootstrap = ApplicationLifecycleBootstrap::new_with_execution_ports(
            FakePort::default(),
            Arc::new(LifecycleTestDispatcher),
            Arc::new(RetainedSpawner::default()),
        );
        assert!(matches!(
            bootstrap.install_extension(managed_subscription_extension(
                MANAGED_EXTENSION,
                FailingBootstrapSource,
            )),
            LifecycleExtensionInstallOutcome::RecoveryRequired { value: None, .. }
        ));

        let returned = match bootstrap
            .install_extension(managed_extension(SECOND_MANAGED_EXTENSION, None))
        {
            LifecycleExtensionInstallOutcome::RecoveryRequired {
                extension,
                value: Some(extension_value),
                error:
                    LifecycleExtensionInstallError::Extension(ExtensionError::RuntimeUnavailable(
                        RuntimeEntryError::RestartPending {
                            reason:
                                RuntimeRestartReason::Extension(
                                    ExtensionRestartReason::ActivationFailed {
                                        extension: MANAGED_EXTENSION,
                                    },
                                ),
                        },
                    )),
            } => {
                assert_eq!(extension, SECOND_MANAGED_EXTENSION);
                extension_value
            }
            _ => panic!("restart-pending install must retain the exact incoming Extension"),
        };
        assert_eq!(returned.id(), SECOND_MANAGED_EXTENSION);
        drop(returned);
        assert_eq!(
            bootstrap
                .port
                .as_ref()
                .expect("bootstrap retains its port")
                .prepared,
            0
        );

        let mut exit = match bootstrap.begin_final_exit() {
            Ok(exit) => exit,
            Err(_) => panic!("a recovery bootstrap must enter pre-UI final exit"),
        };
        assert!(matches!(
            exit.poll(),
            LifecycleFinalExitOutcome::ExitedWithFailure { .. }
        ));
    }

    #[test]
    fn bootstrap_activation_panic_resumes_without_preparing_a_window_target() {
        let mut bootstrap = ApplicationLifecycleBootstrap::new_with_execution_ports(
            FakePort::default(),
            Arc::new(LifecycleTestDispatcher),
            Arc::new(RetainedSpawner::default()),
        );

        let panic = catch_unwind(AssertUnwindSafe(|| {
            let _ = bootstrap.install_extension(managed_subscription_extension(
                MANAGED_EXTENSION,
                PanickingBootstrapSource,
            ));
        }))
        .expect_err("the original activation panic must resume through the bootstrap");
        assert_eq!(
            panic.downcast_ref::<&'static str>(),
            Some(&"bootstrap source activation panicked")
        );
        assert_eq!(
            bootstrap
                .app
                .as_ref()
                .expect("bootstrap retains its Application")
                .extension_restart_reason(),
            Some(ExtensionRestartReason::ActivationPanic {
                extension: MANAGED_EXTENSION,
            })
        );
        assert_eq!(
            bootstrap
                .port
                .as_ref()
                .expect("bootstrap retains its port")
                .prepared,
            0
        );
        let mut exit = match bootstrap.begin_final_exit() {
            Ok(exit) => exit,
            Err(_) => panic!("a panicked bootstrap must enter pre-UI final exit"),
        };
        assert!(matches!(
            exit.poll(),
            LifecycleFinalExitOutcome::ExitedWithFailure { .. }
        ));
    }

    #[test]
    fn final_exit_waits_for_a_submitted_driver_after_activation_panics() {
        let spawner = RetainedSpawner::default();
        let unregister_ready = Arc::new(AtomicBool::new(false));
        let mut bootstrap = ApplicationLifecycleBootstrap::new_with_execution_ports(
            FakePort::default(),
            Arc::new(LifecycleTestDispatcher),
            Arc::new(spawner.clone()),
        );

        let panic = catch_unwind(AssertUnwindSafe(|| {
            let _ = bootstrap.install_extension(managed_subscription_extension(
                MANAGED_EXTENSION,
                SubmittedThenPanickingBootstrapSource {
                    unregister_ready: Arc::clone(&unregister_ready),
                },
            ));
        }))
        .expect_err("the original post-submission activation panic must resume");
        assert_eq!(
            panic.downcast_ref::<&'static str>(),
            Some(&"bootstrap source panicked after submitting unregister")
        );
        assert_eq!(spawner.poll_drivers(), [Poll::Pending]);

        let mut exit = match bootstrap.begin_final_exit() {
            Ok(exit) => exit,
            Err(_) => panic!("a panicked bootstrap must enter pre-UI final exit"),
        };
        assert!(matches!(
            exit.poll(),
            LifecycleFinalExitOutcome::Pending { .. }
        ));

        unregister_ready.store(true, Ordering::Release);
        assert_eq!(spawner.poll_drivers(), [Poll::Ready(())]);
        assert!(matches!(
            exit.poll(),
            LifecycleFinalExitOutcome::ExitedWithFailure { .. }
        ));
    }

    #[test]
    fn bootstrap_activation_deadline_wins_before_window_startup() {
        let mut bootstrap = ApplicationLifecycleBootstrap::new_with_execution_ports(
            FakePort::default(),
            Arc::new(LifecycleTestDispatcher),
            Arc::new(RetainedSpawner::default()),
        );
        bootstrap
            .app
            .as_mut()
            .expect("bootstrap retains its Application")
            .set_extension_activation_timeout_for_test(std::time::Duration::from_millis(1));

        let outcome = bootstrap.install_extension(managed_subscription_extension(
            MANAGED_EXTENSION,
            LateFailingBootstrapSource,
        ));

        assert!(matches!(
            outcome,
            LifecycleExtensionInstallOutcome::RecoveryRequired {
                extension: MANAGED_EXTENSION,
                value: None,
                error: LifecycleExtensionInstallError::Extension(
                    ExtensionError::RestartRequired {
                        reason: ExtensionRestartReason::ActivationDeadlineExceeded { ref extensions }
                    }
                )
            } if extensions == &vec![MANAGED_EXTENSION]
        ));
        assert_eq!(
            bootstrap
                .app
                .as_ref()
                .expect("bootstrap retains its Application")
                .extension_restart_reason(),
            Some(ExtensionRestartReason::ActivationDeadlineExceeded {
                extensions: vec![MANAGED_EXTENSION],
            })
        );
        assert_eq!(
            bootstrap
                .port
                .as_ref()
                .expect("bootstrap retains its port")
                .prepared,
            0
        );
        let mut exit = match bootstrap.begin_final_exit() {
            Ok(exit) => exit,
            Err(_) => panic!("a deadline-failed bootstrap must enter pre-UI final exit"),
        };
        assert!(matches!(
            exit.poll(),
            LifecycleFinalExitOutcome::ExitedWithFailure { .. }
        ));
    }

    #[test]
    fn target_prepare_rejection_returns_the_unowned_root_without_runtime_residue() {
        let mut lifecycle = ApplicationLifecycle::new(
            Application::new(),
            FakePort {
                fail_prepare: true,
                ..FakePort::default()
            },
        )
        .unwrap();

        let outcome =
            lifecycle.open_initial_window(request(1), String::from("root"), |_, _, _, _, _, _| {
                panic!("publication must not run after target rejection")
            });

        match outcome {
            LifecycleWindowOpenOutcome::Rejected { value, error } => {
                assert_eq!(value, "root");
                assert!(matches!(
                    error,
                    LifecycleWindowOpenError::TargetPreparation(FakeError::Prepare)
                ));
            }
            _ => panic!("target rejection must return the original root"),
        }
        assert_eq!(lifecycle.port().prepared, 0);
        assert!(lifecycle.windows.is_empty());
        assert!(lifecycle.app().restart_reason().is_none());
    }

    #[test]
    fn target_prepare_panic_returns_the_root_and_blocks_platform_identity() {
        let platform = platform_window(9);
        let mut lifecycle = ApplicationLifecycle::new(
            Application::new(),
            FakePort {
                panic_prepare: true,
                ..FakePort::default()
            },
        )
        .unwrap();

        let outcome =
            lifecycle.open_initial_window(request(9), String::from("root"), |_, _, _, _, _, _| {
                panic!("publication must not run after target preparation panic")
            });
        assert!(matches!(
            outcome,
            LifecycleWindowOpenOutcome::RecoveryRequired {
                window: None,
                value: Some(value),
                error: LifecycleWindowOpenError::TargetPreparationPanicked {
                    platform_window: failed,
                },
            } if value == "root" && failed == platform
        ));
        assert!(lifecycle.quarantined_targets.contains_key(&platform));
        lifecycle.port_mut().panic_prepare = false;

        assert!(matches!(
            lifecycle.open_initial_window(request(9), 29_u32, |_, _, _, _, _, _| {
                panic!("a quarantined platform identity must not prepare again")
            }),
            LifecycleWindowOpenOutcome::RecoveryRequired {
                window: None,
                value: Some(29),
                error: LifecycleWindowOpenError::RuntimeRecovery(
                    RuntimeRestartReason::UiPlacementWorkFailed,
                ),
            }
        ));
        assert!(matches!(
            lifecycle.retry_quarantined_target_release(platform),
            LifecycleTargetReleaseOutcome::RecoveryRequired {
                platform_window: failed,
                error: LifecycleTargetReleaseError::PreparationPanicked {
                    platform_window: nested,
                },
            } if failed == platform && nested == platform
        ));
    }

    #[test]
    fn scope_creation_panic_returns_root_and_quarantines_the_exact_target() {
        let platform = platform_window(24);
        let root_drops = Rc::new(Cell::new(0));
        let target_drops = Rc::new(Cell::new(0));
        let mut lifecycle = ApplicationLifecycle::new(
            Application::new(),
            FakePort {
                target_drops: Some(Rc::clone(&target_drops)),
                panic_if_target_dropped_unreleased: true,
                ..FakePort::default()
            },
        )
        .unwrap();
        let runtime = Rc::clone(lifecycle.app().runtime());

        let outcome = runtime.with_resource_scopes_borrowed_for_test(|| {
            lifecycle.open_initial_window(
                request(24),
                CountedRoot {
                    drops: Rc::clone(&root_drops),
                },
                |_, _, _, _, _, _| panic!("publication must not run after scope panic"),
            )
        });

        let root = match outcome {
            LifecycleWindowOpenOutcome::RecoveryRequired {
                window: None,
                value: Some(root),
                error:
                    LifecycleWindowOpenError::ScopeCreationPanicked {
                        platform_window: failed,
                    },
            } if failed == platform => root,
            _ => panic!("scope creation panic must preserve root and target identity"),
        };
        assert!(matches!(
            lifecycle.quarantined_targets.get(&platform),
            Some(QuarantinedWindowTarget::OpeningOutcomeUnknown(target))
                if target.platform_window == platform && !target.released
        ));
        assert!(matches!(
            lifecycle.retry_quarantined_target_release(platform),
            LifecycleTargetReleaseOutcome::RecoveryRequired {
                platform_window: failed,
                error: LifecycleTargetReleaseError::OpeningPanicked {
                    platform_window: nested,
                },
            } if failed == platform && nested == platform
        ));
        assert_eq!(root_drops.get(), 0);
        assert_eq!(target_drops.get(), 0);
        drop(root);
        assert_eq!(root_drops.get(), 1);
        assert!(catch_unwind(AssertUnwindSafe(|| drop(lifecycle))).is_ok());
        assert_eq!(target_drops.get(), 0);
    }

    #[test]
    fn platform_binding_panic_retains_window_target_and_returns_unowned_root() {
        let platform = platform_window(25);
        let root_drops = Rc::new(Cell::new(0));
        let target_drops = Rc::new(Cell::new(0));
        let mut lifecycle = ApplicationLifecycle::new(
            Application::new(),
            FakePort {
                target_drops: Some(Rc::clone(&target_drops)),
                panic_if_target_dropped_unreleased: true,
                ..FakePort::default()
            },
        )
        .unwrap();
        let runtime = Rc::clone(lifecycle.app().runtime());

        let outcome = runtime.with_window_publications_borrowed_for_test(|| {
            lifecycle.open_initial_window(
                request(25),
                CountedRoot {
                    drops: Rc::clone(&root_drops),
                },
                |_, _, _, _, _, _| panic!("publication must not run after binding panic"),
            )
        });

        let (window, root) = match outcome {
            LifecycleWindowOpenOutcome::RecoveryRequired {
                window: Some(window),
                value: Some(root),
                error: LifecycleWindowOpenError::WindowBindingPanicked { window: failed },
            } if failed == window.scope() && window.platform_window() == platform => (window, root),
            _ => panic!("binding panic must retain the exact Window and return the root"),
        };
        let retained = lifecycle.window(platform).unwrap();
        assert_eq!(retained.id, window);
        assert!(retained.root.is_none());
        assert!(retained.root_owner.is_none());
        assert!(!retained.target.released);
        assert_eq!(root_drops.get(), 0);
        assert_eq!(target_drops.get(), 0);
        drop(root);
        assert_eq!(root_drops.get(), 1);
        assert!(catch_unwind(AssertUnwindSafe(|| drop(lifecycle))).is_ok());
        assert_eq!(target_drops.get(), 0);
    }

    #[test]
    fn root_allocation_contention_returns_the_root_without_owner_or_carrier_residue() {
        let platform = platform_window(23);
        let root_drops = Rc::new(Cell::new(0));
        let target_drops = Rc::new(Cell::new(0));
        let mut lifecycle = ApplicationLifecycle::new(
            Application::new(),
            FakePort {
                target_drops: Some(Rc::clone(&target_drops)),
                panic_if_target_dropped_unreleased: true,
                ..FakePort::default()
            },
        )
        .unwrap();
        let runtime = Rc::clone(lifecycle.app().runtime());
        let allocation_baseline = runtime.lifecycle_entity_allocation_counts_for_test();

        let outcome = runtime.with_entities_borrowed_for_test(|| {
            lifecycle.open_initial_window(
                request(23),
                CountedRoot {
                    drops: Rc::clone(&root_drops),
                },
                |_, _, _, _, _, _| panic!("publication must not run after allocation panic"),
            )
        });

        let root = match outcome {
            LifecycleWindowOpenOutcome::RecoveryRequired {
                window: Some(window),
                value: Some(root),
                error:
                    LifecycleWindowOpenError::RootAllocation(EntityError::Runtime(
                        RuntimeEntryError::RestartPending { .. },
                    )),
            } if window.platform_window() == platform => root,
            _ => panic!("allocation contention must return the unowned root under recovery"),
        };
        let retained = lifecycle.window(platform).unwrap();
        assert!(matches!(
            retained.publication,
            LifecycleWindowPublication::None
        ));
        assert!(retained.root.is_none());
        assert!(retained.root_owner.is_none());
        assert!(!retained.target.released);
        assert_eq!(
            runtime.lifecycle_entity_allocation_counts_for_test(),
            allocation_baseline
        );
        assert_eq!(root_drops.get(), 0);
        assert_eq!(target_drops.get(), 0);
        assert!(lifecycle.app().restart_reason().is_some());
        drop(root);
        assert_eq!(root_drops.get(), 1);
        assert!(catch_unwind(AssertUnwindSafe(|| drop(lifecycle))).is_ok());
        assert_eq!(root_drops.get(), 1);
        assert_eq!(target_drops.get(), 0);
    }

    #[test]
    fn precommit_rejection_returns_root_and_removes_entity_scope_binding_and_target() {
        let platform = platform_window(2);
        let mut lifecycle =
            ApplicationLifecycle::new(Application::new(), FakePort::default()).unwrap();
        let observed = Rc::new(RefCell::new(None));
        let observed_from_publish = Rc::clone(&observed);

        let outcome = lifecycle.open_initial_window(
            request(2),
            String::from("root"),
            move |_, app, _, target, id, entity| {
                assert_eq!(target.platform_window, platform);
                *observed_from_publish.borrow_mut() = Some((
                    id,
                    entity.id(),
                    app.entity_origin(entity.id()).unwrap().owner(),
                ));
                InitialWindowPublication::PrecommitRejected(FakeError::Publish)
            },
        );

        let (window, entity, owner) = observed
            .borrow()
            .expect("publication must observe the candidate");
        match outcome {
            LifecycleWindowOpenOutcome::Rejected { value, error } => {
                assert_eq!(value, "root");
                assert!(matches!(
                    error,
                    LifecycleWindowOpenError::Publication(FakeError::Publish)
                ));
            }
            _ => panic!("clean precommit rejection must return the original root"),
        }
        assert_eq!(lifecycle.port().prepared, 1);
        assert_eq!(lifecycle.port().released, 1);
        assert!(lifecycle.windows.is_empty());
        assert!(matches!(
            lifecycle.app().scope_kind(window.scope()),
            Err(ScopeError::Stale { .. })
        ));
        assert!(matches!(
            lifecycle.app().window_scope_for_platform_window(platform),
            Err(WindowPublicationError::UnboundPlatformWindow { .. })
        ));
        assert!(matches!(
            lifecycle.app().entity_origin(entity),
            Err(EntityError::Stale { .. })
        ));
        assert_eq!(
            lifecycle.app().owner_state(owner),
            Err(crate::owner::OwnerError::Stale { owner })
        );
        assert!(lifecycle.app().restart_reason().is_none());
    }

    #[test]
    fn precommit_target_release_panic_quarantines_an_unknown_outcome_without_retry() {
        let platform = platform_window(10);
        let target_drops = Rc::new(Cell::new(0));
        let mut lifecycle = ApplicationLifecycle::new(
            Application::new(),
            FakePort {
                panic_release_after_side_effect: true,
                target_drops: Some(Rc::clone(&target_drops)),
                panic_if_target_dropped_unreleased: true,
                ..FakePort::default()
            },
        )
        .unwrap();

        let outcome =
            lifecycle.open_initial_window(request(10), String::from("root"), |_, _, _, _, _, _| {
                InitialWindowPublication::PrecommitRejected(FakeError::Publish)
            });
        assert!(matches!(
            outcome,
            LifecycleWindowOpenOutcome::RecoveryRequired {
                window: None,
                value: Some(value),
                error: LifecycleWindowOpenError::TargetReleasePanicked {
                    platform_window: failed,
                },
            } if value == "root" && failed == platform
        ));
        assert!(matches!(
            lifecycle.quarantined_targets.get(&platform),
            Some(QuarantinedWindowTarget::ReleaseOutcomeUnknown(target))
                if target.platform_window == platform && target.released
        ));
        assert!(matches!(
            lifecycle.open_initial_window(request(10), 31_u32, |_, _, _, _, _, _| {
                panic!("a quarantined platform identity must not prepare again")
            }),
            LifecycleWindowOpenOutcome::RecoveryRequired {
                window: None,
                value: Some(31),
                error: LifecycleWindowOpenError::RuntimeRecovery(
                    RuntimeRestartReason::UiPlacementWorkFailed,
                ),
            }
        ));

        lifecycle.port_mut().panic_release_after_side_effect = false;
        assert!(matches!(
            lifecycle.retry_quarantined_target_release(platform),
            LifecycleTargetReleaseOutcome::RecoveryRequired {
                platform_window: failed,
                error: LifecycleTargetReleaseError::ReleasePanicked {
                    platform_window: nested,
                },
            } if failed == platform && nested == platform
        ));
        assert!(lifecycle.quarantined_targets.contains_key(&platform));
        assert_eq!(lifecycle.port().released, 0);
        assert_eq!(lifecycle.port().release_attempts, 1);
        assert!(catch_unwind(AssertUnwindSafe(|| drop(lifecycle))).is_ok());
        assert_eq!(target_drops.get(), 0);
    }

    #[test]
    fn acknowledged_precommit_target_drop_panic_returns_root_with_recovery() {
        let platform = platform_window(16);
        let target_drops = Rc::new(Cell::new(0));
        let mut lifecycle = ApplicationLifecycle::new(
            Application::new(),
            FakePort {
                target_drops: Some(Rc::clone(&target_drops)),
                panic_on_target_drop: true,
                ..FakePort::default()
            },
        )
        .unwrap();

        let outcome =
            lifecycle.open_initial_window(request(16), String::from("root"), |_, _, _, _, _, _| {
                InitialWindowPublication::PrecommitRejected(FakeError::Publish)
            });

        assert!(matches!(
            outcome,
            LifecycleWindowOpenOutcome::RecoveryRequired {
                window: None,
                value: Some(value),
                error: LifecycleWindowOpenError::TargetReleasePanicked {
                    platform_window: failed,
                },
            } if value == "root" && failed == platform
        ));
        assert!(lifecycle.windows.is_empty());
        assert!(lifecycle.quarantined_targets.is_empty());
        assert_eq!(lifecycle.port().release_attempts, 1);
        assert_eq!(lifecycle.port().released, 1);
        assert_eq!(target_drops.get(), 1);
        assert!(lifecycle.app().restart_reason().is_some());
    }

    #[test]
    fn publication_panic_enters_structured_recovery_without_losing_root_or_target() {
        let platform = platform_window(11);
        let mut lifecycle =
            ApplicationLifecycle::new(Application::new(), FakePort::default()).unwrap();

        let outcome =
            lifecycle.open_initial_window(request(11), String::from("root"), |_, _, _, _, _, _| {
                panic!("initial publication failed")
            });

        let window = match outcome {
            LifecycleWindowOpenOutcome::RecoveryRequired {
                window: Some(window),
                value: None,
                error: LifecycleWindowOpenError::PublicationPanicked { window: failed },
            } if failed == window.scope() => window,
            _ => panic!("a publication panic must enter structured lifecycle recovery"),
        };
        let retained = lifecycle
            .window(platform)
            .expect("the failed Window must remain owned for recovery");
        assert_eq!(retained.id, window);
        assert!(matches!(
            retained.publication,
            LifecycleWindowPublication::Unknown
        ));
        assert!(retained.root.is_some());
        assert!(!retained.target.released);
        assert_eq!(lifecycle.port().prepared, 1);
        assert_eq!(lifecycle.port().released, 0);
        assert_eq!(
            lifecycle.app().restart_reason(),
            Some(RuntimeRestartReason::UiPlacementWorkFailed)
        );
    }

    #[test]
    fn precommit_head_query_panic_keeps_root_target_and_unknown_publication_for_recovery() {
        let platform = platform_window(26);
        let mut lifecycle =
            ApplicationLifecycle::new(Application::new(), FakePort::default()).unwrap();

        let outcome = lifecycle.open_initial_window(request(26), 61_u32, |_, app, _, _, _, _| {
            app.panic_next_window_publication_head_query_for_test();
            InitialWindowPublication::PrecommitRejected(FakeError::Publish)
        });

        let window = match outcome {
            LifecycleWindowOpenOutcome::RecoveryRequired {
                window: Some(window),
                value: None,
                error: LifecycleWindowOpenError::RuntimeRecovery(_),
            } if window.platform_window() == platform => window,
            _ => panic!("head query panic must enter exact Window recovery"),
        };
        let retained = lifecycle.window(platform).unwrap();
        assert_eq!(retained.id, window);
        assert!(matches!(
            retained.publication,
            LifecycleWindowPublication::Unknown
        ));
        assert!(retained.root.is_some());
        assert!(retained.root_owner.is_some());
        assert!(!retained.target.released);
        assert!(lifecycle.app().restart_reason().is_some());
    }

    #[test]
    fn escaped_root_entity_turns_precommit_rejection_into_recovery() {
        let platform = platform_window(3);
        let retained = Rc::new(RefCell::new(None));
        let retained_from_publish = Rc::clone(&retained);
        let mut lifecycle =
            ApplicationLifecycle::new(Application::new(), FakePort::default()).unwrap();

        let outcome =
            lifecycle.open_initial_window(request(3), 7_u32, move |_, _, _, _, _, entity| {
                *retained_from_publish.borrow_mut() = Some(entity);
                InitialWindowPublication::PrecommitRejected(FakeError::Publish)
            });

        assert!(matches!(
            outcome,
            LifecycleWindowOpenOutcome::RecoveryRequired {
                window: Some(_),
                value: None,
                error: LifecycleWindowOpenError::RootReclaim {
                    error: LifecycleRootReclaimError::LeaseNotUnique,
                    publication: FakeError::Publish,
                },
            }
        ));
        assert!(lifecycle.window(platform).is_some());
        assert!(matches!(
            lifecycle.window(platform).unwrap().publication,
            LifecycleWindowPublication::None
        ));
        assert!(lifecycle.app().restart_reason().is_some());
        drop(retained.borrow_mut().take());
    }

    #[test]
    fn escaped_weak_root_entity_turns_precommit_rejection_into_recovery() {
        let platform = platform_window(31);
        let retained = Rc::new(RefCell::new(None));
        let retained_from_publish = Rc::clone(&retained);
        let mut lifecycle =
            ApplicationLifecycle::new(Application::new(), FakePort::default()).unwrap();

        let outcome =
            lifecycle.open_initial_window(request(31), 11_u32, move |_, _, _, _, _, entity| {
                *retained_from_publish.borrow_mut() = Some(entity.downgrade());
                InitialWindowPublication::PrecommitRejected(FakeError::Publish)
            });

        assert!(matches!(
            outcome,
            LifecycleWindowOpenOutcome::RecoveryRequired {
                window: Some(window),
                value: None,
                error: LifecycleWindowOpenError::RootReclaim {
                    error: LifecycleRootReclaimError::LeaseNotUnique,
                    publication: FakeError::Publish,
                },
            } if window.platform_window() == platform
        ));
        assert!(lifecycle.window(platform).is_some());
        assert!(
            retained
                .borrow()
                .as_ref()
                .is_some_and(|weak| weak.upgrade().is_some())
        );
        drop(retained.borrow_mut().take());
    }

    #[test]
    fn committed_first_publication_keeps_target_scope_and_root_under_one_lifecycle() {
        let platform = platform_window(4);
        let mut lifecycle =
            ApplicationLifecycle::new(Application::new(), FakePort::default()).unwrap();

        let outcome =
            lifecycle.open_initial_window(request(4), 9_u32, |_, app, authority, _, id, entity| {
                commit_initial_root(app, authority, id, entity)
            });

        let window = match outcome {
            LifecycleWindowOpenOutcome::Committed { window } => window,
            _ => panic!("a committed head must enter lifecycle ownership"),
        };
        let record = lifecycle.window(platform).unwrap();
        assert_eq!(record.id, window);
        assert_eq!(record.target.platform_window, platform);
        assert!(!record.target.released);
        assert!(matches!(
            record.publication,
            LifecycleWindowPublication::Known(_)
        ));
        assert!(record.root.is_some());
        assert_eq!(
            lifecycle
                .app()
                .window_publication_head(window.scope())
                .unwrap(),
            match record.publication {
                LifecycleWindowPublication::Known(publication) => Some(publication),
                LifecycleWindowPublication::None | LifecycleWindowPublication::Unknown => None,
            }
        );
        assert_eq!(lifecycle.port().released, 0);
        assert!(lifecycle.app().restart_reason().is_none());
    }

    #[test]
    fn initial_root_proof_is_unique_when_the_same_entity_has_another_placement() {
        let platform = platform_window(27);
        let mut lifecycle =
            ApplicationLifecycle::new(Application::new(), FakePort::default()).unwrap();

        let outcome = lifecycle.open_initial_window(
            request(27),
            67_u32,
            |_, app, authority, _, id, entity| {
                let draft = app.begin_window_publication(authority, id.scope()).unwrap();
                let publication = draft.id();
                let (root_proof, root_attempt) = app
                    .begin_initial_window_root_render(&draft, &entity)
                    .unwrap();
                let root_placement = root_proof.placement_id();
                assert!(matches!(
                    app.begin_initial_window_root_render(&draft, &entity),
                    Err(WindowPublicationError::InitialRootAlreadyDesignated {
                        publication: duplicate,
                    }) if duplicate == publication
                ));
                let nested_placement = app.create_view_placement(&draft, entity.id()).unwrap();
                let nested_attempt = app
                    .begin_view_render(&draft, nested_placement)
                    .unwrap()
                    .seal();
                let activation = unsafe {
                    app.prepare_window_publication(
                        authority,
                        draft,
                        vec![root_attempt.seal(), nested_attempt],
                    )
                    .unwrap()
                    .publish_code_free_for_test()
                };
                let (receipt, activation) = activation
                    .complete_initial_root(&entity, root_proof)
                    .unwrap();
                assert_eq!(receipt.root_placement(), root_placement);
                assert_ne!(receipt.root_placement(), nested_placement);
                assert_eq!(activation, WindowSubscriptionActivationOutcome::Activated);
                InitialWindowPublication::Committed { receipt }
            },
        );

        assert!(matches!(
            outcome,
            LifecycleWindowOpenOutcome::Committed { window }
                if window.platform_window() == platform
        ));
        assert!(lifecycle.app().restart_reason().is_none());
    }

    #[test]
    fn initial_root_receipt_is_rejected_after_the_callback_replaces_its_head() {
        let platform = platform_window(12);
        let mut lifecycle =
            ApplicationLifecycle::new(Application::new(), FakePort::default()).unwrap();

        let outcome = lifecycle.open_initial_window(
            request(12),
            37_u32,
            |_, app, authority, _, id, entity| {
                let first = app.begin_window_publication(authority, id.scope()).unwrap();
                let (root_placement, attempt) = app
                    .begin_initial_window_root_render(&first, &entity)
                    .unwrap();
                let placement = root_placement.placement_id();
                let attempt = attempt.seal();
                let activation = unsafe {
                    app.prepare_window_publication(authority, first, vec![attempt])
                        .unwrap()
                        .publish_code_free_for_test()
                };
                let (receipt, outcome) = activation
                    .complete_initial_root(&entity, root_placement)
                    .unwrap();
                assert_eq!(outcome, WindowSubscriptionActivationOutcome::Activated);

                let replacement = app.begin_window_publication(authority, id.scope()).unwrap();
                let replacement_attempt = app
                    .begin_view_render(&replacement, placement)
                    .unwrap()
                    .seal();
                let replacement_activation = unsafe {
                    app.prepare_window_publication(
                        authority,
                        replacement,
                        vec![replacement_attempt],
                    )
                    .unwrap()
                    .publish_code_free_for_test()
                };
                assert_eq!(
                    replacement_activation.complete(),
                    WindowSubscriptionActivationOutcome::Activated
                );
                InitialWindowPublication::Committed { receipt }
            },
        );

        match outcome {
            LifecycleWindowOpenOutcome::RecoveryRequired {
                window: Some(window),
                value: None,
                error:
                    LifecycleWindowOpenError::Window(WindowPublicationError::StalePublication {
                        ..
                    }),
            } => assert_eq!(window.platform_window(), platform),
            _ => panic!("a stale initial-root receipt must not authenticate a replacement head"),
        }
        assert!(lifecycle.window(platform).is_some());
        assert!(matches!(
            lifecycle.window(platform).unwrap().publication,
            LifecycleWindowPublication::Unknown
        ));
        assert!(lifecycle.app().restart_reason().is_some());
    }

    #[test]
    fn initial_root_receipt_rejects_a_sibling_entity_placement() {
        let platform = platform_window(17);
        let mut lifecycle =
            ApplicationLifecycle::new(Application::new(), FakePort::default()).unwrap();

        let outcome =
            lifecycle.open_initial_window(request(17), 47_u32, |_, app, authority, _, id, root| {
                let sibling = app.new_entity(53_u32).unwrap();
                let draft = app.begin_window_publication(authority, id.scope()).unwrap();
                let (sibling_root_placement, attempt) = app
                    .begin_initial_window_root_render(&draft, &sibling)
                    .unwrap();
                let attempt = attempt.seal();
                let activation = unsafe {
                    app.prepare_window_publication(authority, draft, vec![attempt])
                        .unwrap()
                        .publish_code_free_for_test()
                };
                match activation.complete_initial_root(&root, sibling_root_placement) {
                    Err(WindowPublicationError::InitialRootCommitReceiptMismatch {
                        window,
                        entity,
                        ..
                    }) => {
                        assert_eq!(window, id.scope());
                        assert_eq!(entity, root.id());
                    }
                    _ => panic!("a sibling placement must not authenticate the initial root"),
                }
                InitialWindowPublication::RecoveryRequired {
                    receipt: None,
                    error: FakeError::Publish,
                }
            });

        assert!(matches!(
            outcome,
            LifecycleWindowOpenOutcome::RecoveryRequired {
                window: Some(window),
                value: None,
                error: LifecycleWindowOpenError::Publication(FakeError::Publish),
            } if window.platform_window() == platform
        ));
        assert!(lifecycle.window(platform).is_some());
        assert!(matches!(
            lifecycle.window(platform).unwrap().publication,
            LifecycleWindowPublication::Unknown
        ));
        assert!(lifecycle.app().restart_reason().is_some());
    }

    #[test]
    fn dropping_an_unaccepted_initial_root_receipt_fails_closed_during_gate_contention() {
        let platform = platform_window(18);
        let mut lifecycle =
            ApplicationLifecycle::new(Application::new(), FakePort::default()).unwrap();

        let outcome = lifecycle.open_initial_window(
            request(18),
            59_u32,
            |_, app, authority, _, id, entity| {
                let InitialWindowPublication::Committed { receipt } =
                    commit_initial_root(app, authority, id, entity)
                else {
                    unreachable!("the helper always commits an initial root")
                };
                assert!(app.restart_reason().is_none());
                let runtime = Rc::clone(app.runtime());
                runtime.with_runtime_gate_borrowed_for_test(|| drop(receipt));
                assert_eq!(
                    app.restart_reason(),
                    Some(RuntimeRestartReason::UiPlacementWorkFailed)
                );
                InitialWindowPublication::RecoveryRequired {
                    receipt: None,
                    error: FakeError::Publish,
                }
            },
        );

        assert!(matches!(
            outcome,
            LifecycleWindowOpenOutcome::RecoveryRequired {
                window: Some(window),
                value: None,
                error: LifecycleWindowOpenError::Publication(FakeError::Publish),
            } if window.platform_window() == platform
        ));
        assert!(lifecycle.window(platform).is_some());
        assert!(matches!(
            lifecycle.window(platform).unwrap().publication,
            LifecycleWindowPublication::Unknown
        ));
    }

    #[test]
    fn committed_root_strong_or_weak_lease_escape_enters_recovery() {
        let strong_platform = platform_window(13);
        let strong = Rc::new(RefCell::new(None));
        let strong_from_publish = Rc::clone(&strong);
        let mut strong_lifecycle =
            ApplicationLifecycle::new(Application::new(), FakePort::default()).unwrap();
        let strong_outcome = strong_lifecycle.open_initial_window(
            request(13),
            41_u32,
            move |_, app, authority, _, id, entity| {
                *strong_from_publish.borrow_mut() = Some(entity.clone());
                commit_initial_root(app, authority, id, entity)
            },
        );
        assert!(matches!(
            strong_outcome,
            LifecycleWindowOpenOutcome::RecoveryRequired {
                window: Some(_),
                value: None,
                error: LifecycleWindowOpenError::Window(
                    WindowPublicationError::InitialRootLeaseEscaped { .. },
                ),
            }
        ));
        assert!(strong_lifecycle.window(strong_platform).is_some());
        drop(strong.borrow_mut().take());

        let weak_platform = platform_window(14);
        let weak = Rc::new(RefCell::new(None));
        let weak_from_publish = Rc::clone(&weak);
        let mut weak_lifecycle =
            ApplicationLifecycle::new(Application::new(), FakePort::default()).unwrap();
        let weak_outcome = weak_lifecycle.open_initial_window(
            request(14),
            43_u32,
            move |_, app, authority, _, id, entity| {
                *weak_from_publish.borrow_mut() = Some(entity.downgrade());
                commit_initial_root(app, authority, id, entity)
            },
        );
        assert!(matches!(
            weak_outcome,
            LifecycleWindowOpenOutcome::RecoveryRequired {
                window: Some(_),
                value: None,
                error: LifecycleWindowOpenError::Window(
                    WindowPublicationError::InitialRootLeaseEscaped { .. },
                ),
            }
        ));
        assert!(weak_lifecycle.window(weak_platform).is_some());
        assert!(
            weak.borrow()
                .as_ref()
                .and_then(crate::entity::WeakEntity::upgrade)
                .is_some()
        );
        drop(weak.borrow_mut().take());
    }

    #[test]
    fn pending_close_retains_the_exact_window_until_runtime_retirement_and_target_release() {
        let platform = platform_window(5);
        let mut lifecycle =
            ApplicationLifecycle::new(Application::new(), FakePort::default()).unwrap();
        let opened = lifecycle.open_initial_window(
            request(5),
            11_u32,
            |_, app, authority, _, id, entity| commit_initial_root(app, authority, id, entity),
        );
        let window = match opened {
            LifecycleWindowOpenOutcome::Committed { window } => window,
            _ => panic!("the fake Window must commit before close"),
        };
        let root = lifecycle
            .window(platform)
            .and_then(|record| record.root.as_ref())
            .map(Entity::id)
            .unwrap();
        let publication = lifecycle.window(platform).unwrap().publication;

        lifecycle.port_mut().retirement_pending_polls = 1;
        assert!(matches!(
            lifecycle.close_window(window),
            LifecycleWindowCloseOutcome::Pending { window: pending } if pending == window
        ));
        let retained = lifecycle.window(platform).unwrap();
        assert_eq!(retained.id, window);
        assert_eq!(retained.publication, publication);
        assert!(retained.root.is_some());
        assert!(!retained.target.released);
        assert_eq!(lifecycle.port().released, 0);
        assert_eq!(lifecycle.port().retirement_begun, 1);
        assert_eq!(lifecycle.port().retirement_polls, 1);

        assert!(matches!(
            lifecycle.close_window(window),
            LifecycleWindowCloseOutcome::Rejected {
                window: rejected,
                error: LifecycleWindowCloseError::Protocol(
                    LifecycleProtocolError::WindowCloseAlreadyStarted { window: scope },
                ),
            } if rejected == window && scope == window.scope()
        ));
        assert_eq!(lifecycle.port().retirement_begun, 1);
        assert_eq!(lifecycle.port().retirement_polls, 1);

        assert!(matches!(
            lifecycle.poll_window_close(window),
            LifecycleWindowCloseOutcome::Closed { window: closed } if closed == window
        ));
        assert_eq!(lifecycle.port().retirement_begun, 1);
        assert_eq!(lifecycle.port().retirement_polls, 2);
        assert!(lifecycle.window(platform).is_none());
        assert_eq!(lifecycle.port().released, 1);
        assert!(matches!(
            lifecycle.app().scope_kind(window.scope()),
            Err(ScopeError::Stale { .. })
        ));
        assert!(matches!(
            lifecycle.app().entity_origin(root),
            Err(EntityError::Stale { .. })
        ));
        assert!(matches!(
            lifecycle.app().window_scope_for_platform_window(platform),
            Err(WindowPublicationError::UnboundPlatformWindow { .. })
        ));
        assert!(lifecycle.app().restart_reason().is_none());
    }

    #[test]
    fn close_waits_for_root_async_owner_quiescence_before_releasing_target() {
        struct RootWithTask {
            task: Option<Task>,
        }

        let platform = platform_window(32);
        let spawner = RetainedSpawner::default();
        let app = Application::new_with_execution_ports(
            Arc::new(LifecycleTestDispatcher),
            Arc::new(spawner.clone()),
        );
        let mut lifecycle = ApplicationLifecycle::new(app, FakePort::default()).unwrap();
        let opened = lifecycle.open_initial_window(
            request(32),
            RootWithTask { task: None },
            |_, app, authority, _, id, entity| {
                entity
                    .update(app, |state, cx| {
                        state.task = Some(
                            cx.task(
                                "lifecycle root pending task",
                                std::future::pending::<()>(),
                                |state, (), _| state.task = None,
                            )
                            .unwrap(),
                        );
                    })
                    .unwrap();
                commit_initial_root(app, authority, id, entity)
            },
        );
        let window = match opened {
            LifecycleWindowOpenOutcome::Committed { window } => window,
            _ => panic!("the pending-task Window must commit before close"),
        };

        assert!(matches!(
            lifecycle.close_window(window),
            LifecycleWindowCloseOutcome::Pending { window: pending } if pending == window
        ));
        let retained = lifecycle.window(platform).unwrap();
        assert!(retained.runtime_retired);
        assert!(retained.root.is_none());
        assert!(retained.root_owner.is_some());
        assert_eq!(lifecycle.port().release_attempts, 0);

        spawner.drop_all();
        assert!(matches!(
            lifecycle.poll_window_close(window),
            LifecycleWindowCloseOutcome::Closed { window: closed } if closed == window
        ));
        assert!(lifecycle.window(platform).is_none());
        assert_eq!(lifecycle.port().release_attempts, 1);
        assert_eq!(lifecycle.port().released, 1);
    }

    #[test]
    fn false_retirement_acknowledgement_keeps_root_and_target_for_recovery() {
        let platform = platform_window(6);
        let mut lifecycle =
            ApplicationLifecycle::new(Application::new(), FakePort::default()).unwrap();
        let opened = lifecycle.open_initial_window(
            request(6),
            13_u32,
            |_, app, authority, _, id, entity| commit_initial_root(app, authority, id, entity),
        );
        let window = match opened {
            LifecycleWindowOpenOutcome::Committed { window } => window,
            _ => panic!("the fake Window must commit before close"),
        };
        let root = lifecycle
            .window(platform)
            .and_then(|record| record.root.as_ref())
            .map(Entity::id)
            .unwrap();

        lifecycle.port_mut().skip_runtime_retirement = true;
        match lifecycle.close_window(window) {
            LifecycleWindowCloseOutcome::RecoveryRequired {
                window: failed,
                closed: false,
                error,
            } => {
                assert_eq!(failed, window);
                assert!(matches!(
                    error.as_ref(),
                    LifecycleWindowCloseError::Window(
                        WindowPublicationError::UiWindowRetirementFailed { window: failed_scope }
                    ) if *failed_scope == window.scope()
                ));
            }
            _ => panic!("a false retirement acknowledgement must enter recovery"),
        }
        let retained = lifecycle.window(platform).unwrap();
        assert!(retained.root.is_some());
        assert!(!retained.target.released);
        assert!(lifecycle.app().entity_origin(root).is_ok());
        assert_eq!(lifecycle.port().released, 0);
        assert!(lifecycle.app().restart_reason().is_some());
    }

    #[test]
    fn target_release_failure_retains_only_the_retired_target_for_exact_retry() {
        let platform = platform_window(7);
        let mut lifecycle =
            ApplicationLifecycle::new(Application::new(), FakePort::default()).unwrap();
        let opened = lifecycle.open_initial_window(
            request(7),
            17_u32,
            |_, app, authority, _, id, entity| commit_initial_root(app, authority, id, entity),
        );
        let window = match opened {
            LifecycleWindowOpenOutcome::Committed { window } => window,
            _ => panic!("the fake Window must commit before close"),
        };
        lifecycle.port_mut().fail_release = true;

        match lifecycle.close_window(window) {
            LifecycleWindowCloseOutcome::RecoveryRequired {
                window: failed,
                closed: false,
                error,
            } => {
                assert_eq!(failed, window);
                assert!(matches!(
                    error.as_ref(),
                    LifecycleWindowCloseError::TargetRelease(FakeError::Release)
                ));
            }
            _ => panic!("target release failure must retain the exact retired target"),
        }
        let retained = lifecycle.window(platform).unwrap();
        assert!(retained.runtime_retired);
        assert!(matches!(
            retained.publication,
            LifecycleWindowPublication::None
        ));
        assert!(retained.root.is_none());
        assert!(!retained.target.released);

        lifecycle.port_mut().fail_release = false;
        match lifecycle.poll_window_close(window) {
            LifecycleWindowCloseOutcome::RecoveryRequired {
                window: closed,
                closed: true,
                error,
            } => {
                assert_eq!(closed, window);
                assert!(matches!(
                    error.as_ref(),
                    LifecycleWindowCloseError::TargetRelease(FakeError::Release)
                ));
            }
            _ => panic!("a successful retry must preserve the first target release fault"),
        }
        assert!(lifecycle.window(platform).is_none());
        assert_eq!(lifecycle.port().released, 1);
    }

    #[test]
    fn root_destructor_panic_retains_target_until_owner_recovery_is_resolved() {
        let platform = platform_window(8);
        let drops = Rc::new(Cell::new(0));
        let mut lifecycle =
            ApplicationLifecycle::new(Application::new(), FakePort::default()).unwrap();
        let opened = lifecycle.open_initial_window(
            request(8),
            PanicRoot {
                drops: Rc::clone(&drops),
            },
            |_, app, authority, _, id, entity| commit_initial_root(app, authority, id, entity),
        );
        let window = match opened {
            LifecycleWindowOpenOutcome::Committed { window } => window,
            _ => panic!("the fake Window must commit before close"),
        };

        match lifecycle.close_window(window) {
            LifecycleWindowCloseOutcome::RecoveryRequired {
                window: closed,
                closed: false,
                error,
            } => {
                assert_eq!(closed, window);
                assert!(matches!(
                    error.as_ref(),
                    LifecycleWindowCloseError::RootReleasePanicked { window: scope }
                        if *scope == window.scope()
                ));
            }
            _ => panic!("root destructor panic must retain lifecycle ownership for recovery"),
        }
        assert_eq!(drops.get(), 1);
        assert!(lifecycle.window(platform).is_some());
        assert_eq!(lifecycle.port().released, 0);
        assert!(lifecycle.app().restart_reason().is_some());
    }

    #[test]
    fn root_destructor_panic_remains_the_first_fault_across_target_release_retry() {
        let platform = platform_window(15);
        let drops = Rc::new(Cell::new(0));
        let mut lifecycle = ApplicationLifecycle::new(
            Application::new(),
            FakePort {
                fail_release: true,
                ..FakePort::default()
            },
        )
        .unwrap();
        let opened = lifecycle.open_initial_window(
            request(15),
            PanicRoot {
                drops: Rc::clone(&drops),
            },
            |_, app, authority, _, id, entity| commit_initial_root(app, authority, id, entity),
        );
        let window = match opened {
            LifecycleWindowOpenOutcome::Committed { window } => window,
            _ => panic!("the fake Window must commit before close"),
        };

        match lifecycle.close_window(window) {
            LifecycleWindowCloseOutcome::RecoveryRequired {
                window: failed,
                closed: false,
                error,
            } => {
                assert_eq!(failed, window);
                assert!(matches!(
                    error.as_ref(),
                    LifecycleWindowCloseError::RootReleasePanicked { window: scope }
                        if *scope == window.scope()
                ));
            }
            _ => panic!("root panic must win over the first target release error"),
        }
        assert_eq!(drops.get(), 1);
        assert_eq!(lifecycle.port().release_attempts, 0);

        lifecycle.port_mut().fail_release = false;
        match lifecycle.poll_window_close(window) {
            LifecycleWindowCloseOutcome::RecoveryRequired {
                window: closed,
                closed: false,
                error,
            } => {
                assert_eq!(closed, window);
                assert!(matches!(
                    error.as_ref(),
                    LifecycleWindowCloseError::RootReleasePanicked { window: scope }
                        if *scope == window.scope()
                ));
            }
            _ => panic!("owner recovery must preserve the root destructor first fault"),
        }
        assert_eq!(lifecycle.port().release_attempts, 0);
        assert_eq!(lifecycle.port().released, 0);
        assert!(lifecycle.window(platform).is_some());
    }

    #[test]
    fn committed_target_release_panic_is_never_retried_or_dropped() {
        let platform = platform_window(19);
        let target_drops = Rc::new(Cell::new(0));
        let mut lifecycle = ApplicationLifecycle::new(
            Application::new(),
            FakePort {
                panic_release_after_side_effect: true,
                target_drops: Some(Rc::clone(&target_drops)),
                panic_if_target_dropped_unreleased: true,
                ..FakePort::default()
            },
        )
        .unwrap();
        let opened = lifecycle.open_initial_window(
            request(19),
            61_u32,
            |_, app, authority, _, id, entity| commit_initial_root(app, authority, id, entity),
        );
        let window = match opened {
            LifecycleWindowOpenOutcome::Committed { window } => window,
            _ => panic!("the fake Window must commit before close"),
        };

        match lifecycle.close_window(window) {
            LifecycleWindowCloseOutcome::RecoveryRequired {
                window: failed,
                closed: false,
                error,
            } => {
                assert_eq!(failed, window);
                assert!(matches!(
                    error.as_ref(),
                    LifecycleWindowCloseError::TargetReleasePanicked { window: scope }
                        if *scope == window.scope()
                ));
            }
            _ => panic!("an unknown target release outcome must remain under recovery authority"),
        }
        let retained = lifecycle.window(platform).unwrap();
        assert!(retained.runtime_retired);
        assert!(retained.root.is_none());
        assert!(retained.target.released);
        assert!(retained.target_release_unknown);
        assert_eq!(lifecycle.port().release_attempts, 1);

        assert!(matches!(
            lifecycle.poll_window_close(window),
            LifecycleWindowCloseOutcome::RecoveryRequired {
                window: failed,
                closed: false,
                ..
            } if failed == window
        ));
        assert_eq!(lifecycle.port().release_attempts, 1);
        assert!(catch_unwind(AssertUnwindSafe(|| drop(lifecycle))).is_ok());
        assert_eq!(target_drops.get(), 0);
    }

    #[test]
    fn explicit_final_exit_closes_windows_in_stable_platform_order() {
        let retirement_order = Rc::new(RefCell::new(Vec::new()));
        let target_drops = Rc::new(Cell::new(0));
        let port_drops = Rc::new(Cell::new(0));
        let mut lifecycle = ApplicationLifecycle::new(
            Application::new(),
            FakePort {
                retirement_order: Some(Rc::clone(&retirement_order)),
                target_drops: Some(Rc::clone(&target_drops)),
                _drop_probe: Some(PortDropProbe::new(Rc::clone(&port_drops))),
                ..FakePort::default()
            },
        )
        .unwrap();
        open_committed_window(&mut lifecycle, 30);
        open_committed_window(&mut lifecycle, 10);
        open_committed_window(&mut lifecycle, 20);

        let mut exit = lifecycle.begin_final_exit();
        assert!(matches!(exit.poll(), LifecycleFinalExitOutcome::Exited));
        assert_eq!(
            retirement_order.borrow().as_slice(),
            &[
                platform_window(10),
                platform_window(20),
                platform_window(30)
            ]
        );
        assert_eq!(target_drops.get(), 3);
        assert_eq!(port_drops.get(), 1);
        assert!(matches!(exit.poll(), LifecycleFinalExitOutcome::Exited));
        assert_eq!(port_drops.get(), 1);
    }

    #[test]
    fn final_exit_resumes_existing_pending_window_before_fresh_windows() {
        let retirement_order = Rc::new(RefCell::new(Vec::new()));
        let port_drops = Rc::new(Cell::new(0));
        let mut lifecycle = ApplicationLifecycle::new(
            Application::new(),
            FakePort {
                retirement_order: Some(Rc::clone(&retirement_order)),
                _drop_probe: Some(PortDropProbe::new(Rc::clone(&port_drops))),
                ..FakePort::default()
            },
        )
        .unwrap();
        let fresh = open_committed_window(&mut lifecycle, 10);
        let pending = open_committed_window(&mut lifecycle, 20);
        lifecycle.port_mut().retirement_pending_polls = 3;
        assert!(matches!(
            lifecycle.close_window(pending),
            LifecycleWindowCloseOutcome::Pending { window } if window == pending
        ));
        let token = lifecycle
            .window(pending.platform_window())
            .and_then(|window| window.retirement.as_ref())
            .map(LifecycleWindowRetirementToken::raw)
            .unwrap();

        let mut exit = lifecycle.begin_final_exit();
        assert!(matches!(
            exit.poll(),
            LifecycleFinalExitOutcome::Pending {
                window: Some(window),
                ..
            } if window == pending
        ));
        assert!(matches!(
            exit.app().require_user_dispatch_open(),
            Err(RuntimeEntryError::FinalExit)
        ));
        assert_eq!(
            exit.lifecycle()
                .window(pending.platform_window())
                .and_then(|window| window.retirement.as_ref())
                .map(LifecycleWindowRetirementToken::raw),
            Some(token)
        );
        assert_eq!(exit.lifecycle().port().retirement_begun, 1);
        assert_eq!(
            retirement_order.borrow().as_slice(),
            &[pending.platform_window()]
        );

        assert!(matches!(
            exit.poll(),
            LifecycleFinalExitOutcome::Pending {
                window: Some(window),
                ..
            } if window == pending
        ));
        assert!(matches!(exit.poll(), LifecycleFinalExitOutcome::Exited));
        assert_eq!(
            retirement_order.borrow().as_slice(),
            &[pending.platform_window(), fresh.platform_window()]
        );
        assert_eq!(port_drops.get(), 1);
    }

    #[test]
    fn final_exit_retries_the_exact_retired_target_after_release_error() {
        let release_attempts = Rc::new(Cell::new(0));
        let port_drops = Rc::new(Cell::new(0));
        let mut lifecycle = ApplicationLifecycle::new(
            Application::new(),
            FakePort {
                fail_release: true,
                release_attempt_observer: Some(Rc::clone(&release_attempts)),
                _drop_probe: Some(PortDropProbe::new(Rc::clone(&port_drops))),
                ..FakePort::default()
            },
        )
        .unwrap();
        let window = open_committed_window(&mut lifecycle, 40);

        let mut exit = lifecycle.begin_final_exit();
        match exit.poll() {
            LifecycleFinalExitOutcome::Pending {
                window: Some(pending),
                first_failure: Some(error),
                ..
            } => {
                assert_eq!(pending, window);
                assert!(matches!(
                    error.as_ref(),
                    LifecycleFinalExitError::Window {
                        error,
                        ..
                    } if matches!(
                        error.as_ref(),
                        LifecycleWindowCloseError::TargetRelease(FakeError::Release)
                    )
                ));
            }
            _ => panic!("a retryable target release must remain pending"),
        }
        assert_eq!(release_attempts.get(), 1);
        assert_eq!(exit.port_mut().retirement_begun, 1);
        exit.port_mut().fail_release = false;

        assert!(matches!(
            exit.poll(),
            LifecycleFinalExitOutcome::ExitedWithFailure {
                leaked_unknown_targets: 0,
                ..
            }
        ));
        assert_eq!(release_attempts.get(), 2);
        assert_eq!(port_drops.get(), 1);
    }

    #[test]
    fn final_exit_forgets_an_unknown_retired_target_without_retry_or_drop() {
        let release_attempts = Rc::new(Cell::new(0));
        let target_drops = Rc::new(Cell::new(0));
        let port_drops = Rc::new(Cell::new(0));
        let mut lifecycle = ApplicationLifecycle::new(
            Application::new(),
            FakePort {
                panic_release_after_side_effect: true,
                release_attempt_observer: Some(Rc::clone(&release_attempts)),
                target_drops: Some(Rc::clone(&target_drops)),
                panic_if_target_dropped_unreleased: true,
                _drop_probe: Some(PortDropProbe::new(Rc::clone(&port_drops))),
                ..FakePort::default()
            },
        )
        .unwrap();
        open_committed_window(&mut lifecycle, 50);

        let mut exit = lifecycle.begin_final_exit();
        assert!(matches!(
            exit.poll(),
            LifecycleFinalExitOutcome::ExitedWithFailure {
                leaked_unknown_targets: 1,
                ..
            }
        ));
        assert_eq!(release_attempts.get(), 1);
        assert_eq!(target_drops.get(), 0);
        assert_eq!(port_drops.get(), 1);
    }

    #[test]
    fn final_exit_retains_unretired_window_at_the_process_boundary() {
        let target_drops = Rc::new(Cell::new(0));
        let port_drops = Rc::new(Cell::new(0));
        let mut lifecycle = ApplicationLifecycle::new(
            Application::new(),
            FakePort {
                fail_retirement: true,
                target_drops: Some(Rc::clone(&target_drops)),
                panic_if_target_dropped_unreleased: true,
                _drop_probe: Some(PortDropProbe::new(Rc::clone(&port_drops))),
                ..FakePort::default()
            },
        )
        .unwrap();
        open_committed_window(&mut lifecycle, 60);

        let mut exit = lifecycle.begin_final_exit();
        assert!(matches!(
            exit.poll(),
            LifecycleFinalExitOutcome::RetainedAtProcessBoundary {
                blocked_windows: 1,
                leaked_unknown_targets: 0,
                ..
            }
        ));
        assert!(matches!(
            exit.poll(),
            LifecycleFinalExitOutcome::RetainedAtProcessBoundary {
                blocked_windows: 1,
                ..
            }
        ));
        assert_eq!(port_drops.get(), 0);
        drop(exit);
        assert_eq!(target_drops.get(), 0);
        assert_eq!(port_drops.get(), 0);
    }

    #[test]
    fn final_exit_forgets_quarantined_unknown_target_and_never_retries_it() {
        let release_attempts = Rc::new(Cell::new(0));
        let target_drops = Rc::new(Cell::new(0));
        let port_drops = Rc::new(Cell::new(0));
        let mut lifecycle = ApplicationLifecycle::new(
            Application::new(),
            FakePort {
                panic_release_after_side_effect: true,
                release_attempt_observer: Some(Rc::clone(&release_attempts)),
                target_drops: Some(Rc::clone(&target_drops)),
                panic_if_target_dropped_unreleased: true,
                _drop_probe: Some(PortDropProbe::new(Rc::clone(&port_drops))),
                ..FakePort::default()
            },
        )
        .unwrap();
        assert!(matches!(
            lifecycle.open_initial_window(request(70), String::from("root"), |_, _, _, _, _, _| {
                InitialWindowPublication::PrecommitRejected(FakeError::Publish)
            },),
            LifecycleWindowOpenOutcome::RecoveryRequired {
                window: None,
                value: Some(_),
                error: LifecycleWindowOpenError::TargetReleasePanicked { .. },
            }
        ));
        assert_eq!(release_attempts.get(), 1);

        let mut exit = lifecycle.begin_final_exit();
        assert!(matches!(
            exit.poll(),
            LifecycleFinalExitOutcome::ExitedWithFailure {
                leaked_unknown_targets: 1,
                ..
            }
        ));
        assert_eq!(release_attempts.get(), 1);
        assert_eq!(target_drops.get(), 0);
        assert_eq!(port_drops.get(), 1);
    }

    #[test]
    fn only_explicit_final_exit_drops_a_connected_empty_lifecycle() {
        let abandoned_port_drops = Rc::new(Cell::new(0));
        let lifecycle = ApplicationLifecycle::new(
            Application::new(),
            FakePort {
                _drop_probe: Some(PortDropProbe::new(Rc::clone(&abandoned_port_drops))),
                ..FakePort::default()
            },
        )
        .unwrap();
        drop(lifecycle);
        assert_eq!(abandoned_port_drops.get(), 0);

        let exited_port_drops = Rc::new(Cell::new(0));
        let lifecycle = ApplicationLifecycle::new(
            Application::new(),
            FakePort {
                _drop_probe: Some(PortDropProbe::new(Rc::clone(&exited_port_drops))),
                ..FakePort::default()
            },
        )
        .unwrap();
        let mut exit = lifecycle.begin_final_exit();
        assert!(matches!(exit.poll(), LifecycleFinalExitOutcome::Exited));
        assert_eq!(exited_port_drops.get(), 1);
    }

    fn drive_recovery<P: ApplicationLifecyclePort>(
        recovery: &mut ApplicationRecovery<P>,
    ) -> RecoveryOutcome {
        for _ in 0..16 {
            if let RecoveryPoll::Outcome(outcome) = recovery.poll() {
                return *outcome;
            }
        }
        panic!("bounded recovery did not reach a host disposition");
    }

    #[test]
    fn lifecycle_recovery_waits_for_live_activity_and_preserves_the_first_request() {
        let mut lifecycle =
            ApplicationLifecycle::new(Application::new(), FakePort::default()).unwrap();
        let dispatch = lifecycle
            .app()
            .begin_recovery_activity(RecoveryActivityKind::Dispatch)
            .unwrap();
        let first = lifecycle.request_recovery(
            RecoveryMode::NativeRestart,
            RecoveryTarget::Runtime,
            RuntimeRestartReason::UiPlacementWorkFailed,
        );
        let second = lifecycle.request_recovery(
            RecoveryMode::WebReload,
            RecoveryTarget::Runtime,
            RuntimeRestartReason::UiRuntimeAbandoned,
        );
        assert_eq!(first, second);

        let mut recovery = match lifecycle.begin_recovery(RecoveryMode::WebReload) {
            LifecycleRecoveryBegin::Continue(_) => panic!("a recorded request must coordinate"),
            LifecycleRecoveryBegin::Coordinating(recovery) => recovery,
        };
        match recovery.poll() {
            RecoveryPoll::Pending {
                blockers,
                needs_repoll: true,
                ..
            } => assert!(blockers.iter().any(|blocker| matches!(
                blocker,
                RecoverySafePointBlocker::Activity {
                    kind: RecoveryActivityKind::Dispatch,
                    count: 1
                }
            ))),
            _ => panic!("the active dispatch must block the live-code safe point"),
        }
        drop(dispatch);

        match drive_recovery(&mut recovery) {
            RecoveryOutcome::SupervisedRestart {
                session,
                target: RecoveryTarget::Runtime,
                checkpoint,
                shutdown,
                first_failure: RuntimeRestartReason::UiPlacementWorkFailed,
            } => {
                assert_eq!(session, first);
                assert_eq!(checkpoint.session(), first);
                assert_eq!(checkpoint.safe_point_ordinal(), Some(1));
                assert_eq!(checkpoint.status(), RecoveryCheckpointStatus::Captured);
                assert_eq!(
                    shutdown.disposition(),
                    RecoveryShutdownDisposition::CompletedWithFailure
                );
            }
            _ => panic!("the first native request must determine the host handoff"),
        }
    }

    #[test]
    fn lifecycle_recovery_waits_for_an_uncommitted_window_publication() {
        let mut lifecycle =
            ApplicationLifecycle::new(Application::new(), FakePort::default()).unwrap();
        let window = open_committed_window(&mut lifecycle, 0x1a35);
        let draft = {
            let authority = lifecycle
                .authority
                .as_ref()
                .expect("the active lifecycle retains Window UI authority");
            lifecycle
                .app
                .as_mut()
                .expect("the active lifecycle retains its Application")
                .begin_window_publication(authority, window.scope())
                .unwrap()
        };
        lifecycle.request_recovery(
            RecoveryMode::NativeRestart,
            RecoveryTarget::Runtime,
            RuntimeRestartReason::UiPlacementWorkFailed,
        );
        let mut recovery = match lifecycle.begin_recovery(RecoveryMode::NativeRestart) {
            LifecycleRecoveryBegin::Continue(_) => panic!("a recorded request must coordinate"),
            LifecycleRecoveryBegin::Coordinating(recovery) => recovery,
        };

        match recovery.poll() {
            RecoveryPoll::Pending {
                blockers,
                needs_repoll: true,
                ..
            } => assert!(blockers.iter().any(|blocker| matches!(
                blocker,
                RecoverySafePointBlocker::WindowPublicationCandidate { count: 1 }
            ))),
            _ => panic!("the uncommitted publication must block the live-code safe point"),
        }
        drop(draft);

        assert!(matches!(
            drive_recovery(&mut recovery),
            RecoveryOutcome::SupervisedRestart { .. }
        ));
    }

    #[test]
    fn lifecycle_recovery_maps_the_same_checkpoint_contract_to_full_reload() {
        let mut lifecycle =
            ApplicationLifecycle::new(Application::new(), FakePort::default()).unwrap();
        let snapshot = ResourceSnapshot::new(
            ResourceId::from_u128(0x1a40),
            "recovery-checkpoint",
            ResourceProviderAuthority::Runtime,
            ResourceSchemaSnapshot::new("recovery-checkpoint", 1),
            1,
            ResourceSnapshotScope::new(ScopeKind::App, ScopeKey::APP, None),
            vec![1, 2, 3, 4],
        );
        lifecycle
            .stage_recovery_resource_snapshot(snapshot)
            .unwrap();
        let session = lifecycle.request_recovery(
            RecoveryMode::WebReload,
            RecoveryTarget::Runtime,
            RuntimeRestartReason::UiPlacementWorkFailed,
        );
        let rejected = lifecycle
            .stage_recovery_resource_snapshot(ResourceSnapshot::new(
                ResourceId::from_u128(0x1a41),
                "late-recovery-checkpoint",
                ResourceProviderAuthority::Runtime,
                ResourceSchemaSnapshot::new("late-recovery-checkpoint", 1),
                1,
                ResourceSnapshotScope::new(ScopeKind::App, ScopeKey::APP, None),
                vec![9],
            ))
            .expect_err("a recorded recovery request freezes the checkpoint");
        assert_eq!(rejected.payload(), &[9]);
        let mut recovery = match lifecycle.begin_recovery(RecoveryMode::NativeRestart) {
            LifecycleRecoveryBegin::Continue(_) => panic!("a recorded request must coordinate"),
            LifecycleRecoveryBegin::Coordinating(recovery) => recovery,
        };

        match drive_recovery(&mut recovery) {
            RecoveryOutcome::FullReload {
                session: actual,
                checkpoint,
                first_failure: RuntimeRestartReason::UiPlacementWorkFailed,
                ..
            } => {
                assert_eq!(actual, session);
                assert_eq!(checkpoint.session(), session);
                assert_eq!(checkpoint.safe_point_ordinal(), Some(1));
                assert_eq!(checkpoint.resource_snapshots().len(), 1);
                assert_eq!(checkpoint.resource_snapshots()[0].payload(), &[1, 2, 3, 4]);
                assert!(checkpoint.window_attachments().is_empty());
            }
            _ => panic!("the web request must produce a full-reload handoff"),
        }
    }

    #[test]
    fn recovery_checkpoint_captures_stable_window_workspace_attachments() {
        let mut lifecycle =
            ApplicationLifecycle::new(Application::new(), FakePort::default()).unwrap();
        let workspace_key = ScopeKey::from_u128(0x1a50);
        let workspace = lifecycle
            .app_mut()
            .create_workspace_scope(workspace_key, "recovery-workspace")
            .unwrap();
        let attached_window_key = ScopeKey::from_u128(0x1a52);
        open_committed_window_request(
            &mut lifecycle,
            LifecycleWindowRequest::new(
                platform_window(0x1a52),
                attached_window_key,
                "attached-recovery-window",
                Some(workspace),
            ),
            0x1a52,
        );
        let detached_window_key = ScopeKey::from_u128(0x1a51);
        open_committed_window_request(
            &mut lifecycle,
            LifecycleWindowRequest::new(
                platform_window(0x1a51),
                detached_window_key,
                "detached-recovery-window",
                None,
            ),
            0x1a51,
        );
        lifecycle.request_recovery(
            RecoveryMode::NativeRestart,
            RecoveryTarget::Runtime,
            RuntimeRestartReason::UiPlacementWorkFailed,
        );
        let mut recovery = match lifecycle.begin_recovery(RecoveryMode::NativeRestart) {
            LifecycleRecoveryBegin::Continue(_) => panic!("a recorded request must coordinate"),
            LifecycleRecoveryBegin::Coordinating(recovery) => recovery,
        };

        match drive_recovery(&mut recovery) {
            RecoveryOutcome::SupervisedRestart { checkpoint, .. } => {
                let attachments = checkpoint.window_attachments();
                assert_eq!(attachments.len(), 2);
                assert_eq!(attachments[0].window_key(), detached_window_key);
                assert_eq!(attachments[0].workspace_key(), None);
                assert_eq!(attachments[1].window_key(), attached_window_key);
                assert_eq!(attachments[1].workspace_key(), Some(workspace_key));
            }
            _ => panic!("native recovery must carry the stable attachment checkpoint"),
        }
    }

    #[test]
    fn recovery_checkpoint_rejects_a_window_snapshot_without_a_live_attachment() {
        let mut lifecycle =
            ApplicationLifecycle::new(Application::new(), FakePort::default()).unwrap();
        lifecycle
            .stage_recovery_resource_snapshot(ResourceSnapshot::new(
                ResourceId::from_u128(0x1a60),
                "orphan-window-checkpoint",
                ResourceProviderAuthority::Runtime,
                ResourceSchemaSnapshot::new("orphan-window-checkpoint", 1),
                1,
                ResourceSnapshotScope::new(ScopeKind::Window, ScopeKey::from_u128(0x1a61), None),
                vec![5, 6],
            ))
            .unwrap();
        lifecycle.request_recovery(
            RecoveryMode::WebReload,
            RecoveryTarget::Runtime,
            RuntimeRestartReason::UiPlacementWorkFailed,
        );
        let mut recovery = match lifecycle.begin_recovery(RecoveryMode::WebReload) {
            LifecycleRecoveryBegin::Continue(_) => panic!("a recorded request must coordinate"),
            LifecycleRecoveryBegin::Coordinating(recovery) => recovery,
        };

        match drive_recovery(&mut recovery) {
            RecoveryOutcome::FullReload { checkpoint, .. } => {
                assert_eq!(
                    checkpoint.status(),
                    RecoveryCheckpointStatus::Unavailable(
                        crate::recovery::RecoveryCheckpointFailure::WindowAttachmentUnavailable
                    )
                );
                assert!(checkpoint.resource_snapshots().is_empty());
                assert!(checkpoint.window_attachments().is_empty());
            }
            _ => panic!("web recovery must retain the unavailable attachment disposition"),
        }
    }

    #[test]
    fn checkpoint_contention_is_visible_but_does_not_block_final_exit() {
        let mut lifecycle =
            ApplicationLifecycle::new(Application::new(), FakePort::default()).unwrap();
        let runtime = Rc::clone(lifecycle.app().runtime());
        lifecycle.request_recovery(
            RecoveryMode::NativeRestart,
            RecoveryTarget::Runtime,
            RuntimeRestartReason::UiPlacementWorkFailed,
        );
        let mut recovery = match lifecycle.begin_recovery(RecoveryMode::NativeRestart) {
            LifecycleRecoveryBegin::Continue(_) => panic!("a recorded request must coordinate"),
            LifecycleRecoveryBegin::Coordinating(recovery) => recovery,
        };
        assert!(matches!(recovery.poll(), RecoveryPoll::Pending { .. }));
        runtime.with_recovery_checkpoint_borrowed_for_test(|| {
            assert!(matches!(recovery.poll(), RecoveryPoll::Pending { .. }));
        });

        match drive_recovery(&mut recovery) {
            RecoveryOutcome::SupervisedRestart { checkpoint, .. } => assert_eq!(
                checkpoint.status(),
                RecoveryCheckpointStatus::Unavailable(
                    crate::recovery::RecoveryCheckpointFailure::RuntimeStateContended
                )
            ),
            _ => panic!("checkpoint failure must retain native restart authority"),
        }
    }

    #[test]
    fn recovery_request_gate_contention_never_reopens_ordinary_admission() {
        let mut lifecycle =
            ApplicationLifecycle::new(Application::new(), FakePort::default()).unwrap();
        let runtime = Rc::clone(lifecycle.app().runtime());
        runtime.with_runtime_gate_borrowed_for_test(|| {
            lifecycle.request_recovery(
                RecoveryMode::NativeRestart,
                RecoveryTarget::Runtime,
                RuntimeRestartReason::UiPlacementWorkFailed,
            );
        });

        let mut recovery = match lifecycle.begin_recovery(RecoveryMode::NativeRestart) {
            LifecycleRecoveryBegin::Continue(_) => panic!("a recorded request must coordinate"),
            LifecycleRecoveryBegin::Coordinating(recovery) => recovery,
        };
        assert!(matches!(recovery.poll(), RecoveryPoll::Pending { .. }));
        assert!(matches!(
            runtime.require_user_dispatch_open(),
            Err(RuntimeEntryError::RestartPending {
                reason: RuntimeRestartReason::UiPlacementWorkFailed
            })
        ));
        assert!(matches!(
            drive_recovery(&mut recovery),
            RecoveryOutcome::SupervisedRestart { .. }
        ));
    }

    #[test]
    fn recovery_safe_point_timeout_stays_closed_and_reaches_the_host() {
        let mut lifecycle =
            ApplicationLifecycle::new(Application::new(), FakePort::default()).unwrap();
        let runtime = Rc::clone(lifecycle.app().runtime());
        runtime.set_recovery_safe_point_timeout_for_test(std::time::Duration::ZERO);
        let present = lifecycle
            .app()
            .begin_recovery_activity(RecoveryActivityKind::Present)
            .unwrap();
        lifecycle.request_recovery(
            RecoveryMode::NativeRestart,
            RecoveryTarget::Runtime,
            RuntimeRestartReason::UiPlacementWorkFailed,
        );
        let mut recovery = match lifecycle.begin_recovery(RecoveryMode::NativeRestart) {
            LifecycleRecoveryBegin::Continue(_) => panic!("a recorded request must coordinate"),
            LifecycleRecoveryBegin::Coordinating(recovery) => recovery,
        };

        let outcome = match recovery.poll() {
            RecoveryPoll::Outcome(outcome) => *outcome,
            _ => panic!("the expired safe point must reach the host boundary immediately"),
        };
        assert!(matches!(
            runtime.require_user_dispatch_open(),
            Err(RuntimeEntryError::RestartPending {
                reason: RuntimeRestartReason::UiPlacementWorkFailed
            })
        ));

        match outcome {
            RecoveryOutcome::RetainedAtProcessBoundary {
                mode: RecoveryMode::NativeRestart,
                checkpoint,
                shutdown,
                ..
            } => {
                assert_eq!(
                    checkpoint.status(),
                    RecoveryCheckpointStatus::Unavailable(
                        crate::recovery::RecoveryCheckpointFailure::SafePointTimedOut
                    )
                );
                assert_eq!(checkpoint.safe_point_ordinal(), None);
                assert!(checkpoint.resource_snapshots().is_empty());
                assert_eq!(
                    shutdown.disposition(),
                    RecoveryShutdownDisposition::RetainedAtProcessBoundary
                );
                assert_eq!(
                    shutdown.runtime_blocker(),
                    Some(RecoveryRuntimeBlocker::SafePointUnavailable {
                        failure: crate::recovery::RecoveryCheckpointFailure::SafePointTimedOut,
                    })
                );
                assert!(
                    shutdown
                        .safe_point_blockers()
                        .iter()
                        .any(|blocker| matches!(
                            blocker,
                            RecoverySafePointBlocker::Activity {
                                kind: RecoveryActivityKind::Present,
                                count: 1,
                            }
                        ))
                );
            }
            _ => panic!("a safe-point timeout must retain the process boundary for supervision"),
        }
        drop(present);
    }

    #[test]
    fn recovery_names_each_retained_window_without_replacing_the_first_reason() {
        let mut lifecycle =
            ApplicationLifecycle::new(Application::new(), FakePort::default()).unwrap();
        let window = open_committed_window(&mut lifecycle, 0x1a70);
        lifecycle
            .windows
            .get_mut(&window.platform_window())
            .expect("the committed Window remains lifecycle-owned")
            .root_owner = None;
        let session = lifecycle.request_recovery(
            RecoveryMode::NativeRestart,
            RecoveryTarget::Window {
                scope: window.scope(),
                publication: None,
            },
            RuntimeRestartReason::UiPlacementWorkFailed,
        );
        let mut recovery = match lifecycle.begin_recovery(RecoveryMode::NativeRestart) {
            LifecycleRecoveryBegin::Continue(_) => panic!("a recorded request must coordinate"),
            LifecycleRecoveryBegin::Coordinating(recovery) => recovery,
        };

        match drive_recovery(&mut recovery) {
            RecoveryOutcome::RetainedAtProcessBoundary {
                session: actual,
                target:
                    RecoveryTarget::Window {
                        scope,
                        publication: None,
                    },
                shutdown,
                first_failure: RuntimeRestartReason::UiPlacementWorkFailed,
                ..
            } => {
                assert_eq!(actual, session);
                assert_eq!(scope, window.scope());
                assert_eq!(shutdown.blocked_windows(), 1);
                assert_eq!(shutdown.blocked_window_scopes(), &[window.scope()]);
                assert!(matches!(
                    shutdown.first_teardown_failure(),
                    Some(RecoveryTeardownFailure::Window {
                        scope: actual,
                        phase: RecoveryWindowTeardownPhase::Protocol,
                    }) if *actual == window.scope()
                ));
            }
            _ => panic!("the exact blocked Window must remain visible to the native supervisor"),
        }
    }

    #[test]
    fn recovery_reports_final_exit_cleanup_failure_without_replacing_request_reason() {
        let drops = Rc::new(Cell::new(0));
        let mut app = Application::new();
        let entity = app
            .new_entity(PanicRoot {
                drops: Rc::clone(&drops),
            })
            .expect("the panic-probe root can be admitted before recovery");
        std::mem::forget(entity);

        let mut lifecycle = ApplicationLifecycle::new(app, FakePort::default()).unwrap();
        lifecycle.request_recovery(
            RecoveryMode::NativeRestart,
            RecoveryTarget::Runtime,
            RuntimeRestartReason::UiPlacementWorkFailed,
        );
        let mut recovery = match lifecycle.begin_recovery(RecoveryMode::NativeRestart) {
            LifecycleRecoveryBegin::Continue(_) => panic!("a recorded request must coordinate"),
            LifecycleRecoveryBegin::Coordinating(recovery) => recovery,
        };

        match drive_recovery(&mut recovery) {
            RecoveryOutcome::SupervisedRestart {
                first_failure: RuntimeRestartReason::UiPlacementWorkFailed,
                shutdown,
                ..
            } => {
                assert_eq!(
                    shutdown.disposition(),
                    RecoveryShutdownDisposition::CompletedWithFailure
                );
                assert!(matches!(
                    shutdown.first_teardown_failure(),
                    Some(RecoveryTeardownFailure::ApplicationDropPanicked)
                ));
            }
            _ => panic!("native recovery must preserve the request and report cleanup failure"),
        }
        assert_eq!(drops.get(), 1);
    }

    #[test]
    fn lifecycle_recovery_probe_returns_continue_without_a_request() {
        let lifecycle = ApplicationLifecycle::new(Application::new(), FakePort::default()).unwrap();
        let lifecycle = match lifecycle.begin_recovery(RecoveryMode::NativeRestart) {
            LifecycleRecoveryBegin::Continue(lifecycle) => lifecycle,
            LifecycleRecoveryBegin::Coordinating(_) => {
                panic!("a healthy lifecycle has no recovery request")
            }
        };
        let mut exit = lifecycle.begin_final_exit();
        assert!(matches!(exit.poll(), LifecycleFinalExitOutcome::Exited));
    }

    #[test]
    fn final_exit_waits_for_runtime_gate_contention_without_reopening_dispatch() {
        let lifecycle = ApplicationLifecycle::new(Application::new(), FakePort::default()).unwrap();
        let mut exit = lifecycle.begin_final_exit();
        let runtime = Rc::clone(exit.app().runtime());

        runtime.with_runtime_gate_borrowed_for_test(|| {
            assert!(matches!(
                exit.poll(),
                LifecycleFinalExitOutcome::Pending {
                    window: None,
                    first_failure: None,
                    ..
                }
            ));
            assert!(matches!(
                exit.app().require_user_dispatch_open(),
                Err(RuntimeEntryError::FinalExit)
            ));
        });
        assert!(matches!(exit.poll(), LifecycleFinalExitOutcome::Exited));
    }

    #[test]
    fn finishing_an_extension_close_hands_the_gate_directly_to_final_exit() {
        let lifecycle = ApplicationLifecycle::new(Application::new(), FakePort::default()).unwrap();
        lifecycle.app().runtime().begin_extension_close().unwrap();
        let mut exit = lifecycle.begin_final_exit();

        assert!(matches!(
            exit.poll(),
            LifecycleFinalExitOutcome::Pending {
                window: None,
                needs_repoll: false,
                ..
            }
        ));
        assert!(matches!(
            exit.app().require_user_dispatch_open(),
            Err(RuntimeEntryError::FinalExit)
        ));

        exit.app().runtime().finish_extension_close();
        assert!(matches!(
            exit.app().require_user_dispatch_open(),
            Err(RuntimeEntryError::FinalExit)
        ));
        assert!(matches!(exit.poll(), LifecycleFinalExitOutcome::Exited));
    }

    #[test]
    fn final_exit_reports_existing_runtime_recovery_without_relaunching() {
        let lifecycle = ApplicationLifecycle::new(Application::new(), FakePort::default()).unwrap();
        lifecycle
            .app()
            .request_ui_placement_work_restart_no_unwind();
        let mut exit = lifecycle.begin_final_exit();

        match exit.poll() {
            LifecycleFinalExitOutcome::ExitedWithFailure {
                first_failure,
                leaked_unknown_targets: 0,
            } => assert!(matches!(
                first_failure.as_ref(),
                LifecycleFinalExitError::RuntimeRecovery(
                    RuntimeRestartReason::UiPlacementWorkFailed
                )
            )),
            _ => panic!("an existing recovery reason must remain a final-exit failure"),
        }
    }

    #[test]
    fn final_exit_gate_remains_sticky_when_recovery_is_requested_during_shutdown() {
        let mut lifecycle = ApplicationLifecycle::new(
            Application::new(),
            FakePort {
                retirement_pending_polls: 1,
                ..FakePort::default()
            },
        )
        .unwrap();
        let window = open_committed_window(&mut lifecycle, 82);
        let mut exit = lifecycle.begin_final_exit();

        assert!(matches!(
            exit.poll(),
            LifecycleFinalExitOutcome::Pending {
                window: Some(pending),
                first_failure: None,
                ..
            } if pending == window
        ));
        assert!(matches!(
            exit.app().require_user_dispatch_open(),
            Err(RuntimeEntryError::FinalExit)
        ));

        exit.app().request_ui_placement_work_restart_no_unwind();
        assert!(matches!(
            exit.app().require_user_dispatch_open(),
            Err(RuntimeEntryError::FinalExit)
        ));
        assert_eq!(
            exit.app().restart_reason(),
            Some(RuntimeRestartReason::UiPlacementWorkFailed)
        );

        match exit.poll() {
            LifecycleFinalExitOutcome::ExitedWithFailure {
                first_failure,
                leaked_unknown_targets: 0,
            } => assert!(matches!(
                first_failure.as_ref(),
                LifecycleFinalExitError::RuntimeRecovery(
                    RuntimeRestartReason::UiPlacementWorkFailed
                )
            )),
            _ => panic!("final exit must preserve recovery without reopening dispatch"),
        }
    }

    #[test]
    fn final_exit_blocks_a_window_with_missing_root_owner() {
        let target_drops = Rc::new(Cell::new(0));
        let port_drops = Rc::new(Cell::new(0));
        let mut lifecycle = ApplicationLifecycle::new(
            Application::new(),
            FakePort {
                target_drops: Some(Rc::clone(&target_drops)),
                panic_if_target_dropped_unreleased: true,
                _drop_probe: Some(PortDropProbe::new(Rc::clone(&port_drops))),
                ..FakePort::default()
            },
        )
        .unwrap();
        let window = open_committed_window(&mut lifecycle, 83);
        lifecycle
            .windows
            .get_mut(&window.platform_window())
            .expect("the committed Window remains lifecycle-owned")
            .root_owner = None;

        let mut exit = lifecycle.begin_final_exit();
        match exit.poll() {
            LifecycleFinalExitOutcome::RetainedAtProcessBoundary {
                first_failure,
                blocked_windows: 1,
                leaked_unknown_targets: 0,
                ..
            } => assert!(matches!(
                first_failure.as_ref(),
                LifecycleFinalExitError::Window { error, .. }
                    if matches!(
                        error.as_ref(),
                        LifecycleWindowCloseError::Protocol(
                            LifecycleProtocolError::MissingRootOwner { .. }
                        )
                    )
            )),
            _ => panic!("a Window with no exact root owner must remain process-bound"),
        }
        assert_eq!(target_drops.get(), 0);
        assert_eq!(port_drops.get(), 0);
        drop(exit);
        assert_eq!(target_drops.get(), 0);
        assert_eq!(port_drops.get(), 0);
    }

    #[test]
    fn final_exit_does_not_retry_a_preexisting_structural_window_blocker() {
        let target_drops = Rc::new(Cell::new(0));
        let mut lifecycle = ApplicationLifecycle::new(
            Application::new(),
            FakePort {
                target_drops: Some(Rc::clone(&target_drops)),
                panic_if_target_dropped_unreleased: true,
                ..FakePort::default()
            },
        )
        .unwrap();
        let window = open_committed_window(&mut lifecycle, 87);
        lifecycle
            .windows
            .get_mut(&window.platform_window())
            .expect("the committed Window remains lifecycle-owned")
            .root_owner = None;

        assert!(matches!(
            lifecycle.close_window(window),
            LifecycleWindowCloseOutcome::RecoveryRequired {
                closed: false,
                error,
                ..
            } if matches!(
                error.as_ref(),
                LifecycleWindowCloseError::Protocol(
                    LifecycleProtocolError::MissingRootOwner { .. }
                )
            )
        ));
        assert!(
            lifecycle
                .window(window.platform_window())
                .expect("the blocked Window remains retained")
                .close_progress_blocked
        );
        assert_eq!(lifecycle.port().release_attempts, 0);

        let mut exit = lifecycle.begin_final_exit();
        assert!(matches!(
            exit.poll(),
            LifecycleFinalExitOutcome::RetainedAtProcessBoundary {
                blocked_windows: 1,
                leaked_unknown_targets: 0,
                ..
            }
        ));
        assert_eq!(exit.lifecycle().port().release_attempts, 0);
        assert_eq!(target_drops.get(), 0);
    }

    #[test]
    fn final_exit_continues_later_windows_after_one_is_blocked() {
        let target_drops = Rc::new(Cell::new(0));
        let mut lifecycle = ApplicationLifecycle::new(
            Application::new(),
            FakePort {
                target_drops: Some(Rc::clone(&target_drops)),
                panic_if_target_dropped_unreleased: true,
                ..FakePort::default()
            },
        )
        .unwrap();
        let blocked = open_committed_window(&mut lifecycle, 84);
        let closed = open_committed_window(&mut lifecycle, 85);
        lifecycle
            .windows
            .get_mut(&blocked.platform_window())
            .expect("the committed Window remains lifecycle-owned")
            .root_owner = None;

        let mut exit = lifecycle.begin_final_exit();
        assert!(matches!(
            exit.poll(),
            LifecycleFinalExitOutcome::RetainedAtProcessBoundary {
                blocked_windows: 1,
                leaked_unknown_targets: 0,
                ..
            }
        ));
        assert!(
            exit.lifecycle()
                .windows
                .contains_key(&blocked.platform_window())
        );
        assert!(
            !exit
                .lifecycle()
                .windows
                .contains_key(&closed.platform_window())
        );
        assert_eq!(exit.lifecycle().port().released, 1);
        assert_eq!(target_drops.get(), 1);
    }

    #[test]
    fn final_exit_progress_blocker_is_independent_from_the_sticky_first_fault() {
        struct RootWithTask {
            task: Option<Task>,
        }

        let spawner = RetainedSpawner::default();
        let app = Application::new_with_execution_ports(
            Arc::new(LifecycleTestDispatcher),
            Arc::new(spawner.clone()),
        );
        let mut lifecycle = ApplicationLifecycle::new(app, FakePort::default()).unwrap();
        let opened = lifecycle.open_initial_window(
            request(86),
            RootWithTask { task: None },
            |_, app, authority, _, id, entity| {
                entity
                    .update(app, |state, cx| {
                        state.task = Some(
                            cx.task(
                                "final-exit blocked root task",
                                std::future::pending::<()>(),
                                |state, (), _| state.task = None,
                            )
                            .unwrap(),
                        );
                    })
                    .unwrap();
                commit_initial_root(app, authority, id, entity)
            },
        );
        let window = match opened {
            LifecycleWindowOpenOutcome::Committed { window } => window,
            _ => panic!("the pending-task Window must commit before final exit"),
        };
        lifecycle
            .app()
            .request_ui_placement_work_restart_no_unwind();
        let mut exit = lifecycle.begin_final_exit();

        assert!(matches!(
            exit.poll(),
            LifecycleFinalExitOutcome::Pending {
                window: Some(pending),
                first_failure: Some(_),
                ..
            } if pending == window
        ));
        let owner = exit
            .lifecycle()
            .window(window.platform_window())
            .and_then(|window| window.root_owner)
            .expect("the pending root owner remains addressable");
        exit.app().runtime().poison_owner(owner);

        assert!(matches!(
            exit.poll(),
            LifecycleFinalExitOutcome::RetainedAtProcessBoundary {
                blocked_windows: 1,
                leaked_unknown_targets: 0,
                ..
            }
        ));
        let retained = exit
            .lifecycle()
            .window(window.platform_window())
            .expect("the structurally blocked Window remains retained");
        assert!(retained.close_progress_blocked);
        assert!(matches!(
            retained.first_close_fault.as_deref(),
            Some(LifecycleWindowCloseError::RuntimeRecovery(
                RuntimeRestartReason::UiPlacementWorkFailed
            ))
        ));
    }

    #[test]
    fn final_exit_catches_application_destructor_panic_after_dropping_the_port() {
        let value_drops = Rc::new(Cell::new(0));
        let port_drops = Rc::new(Cell::new(0));
        let mut app = Application::new();
        let entity = app
            .new_entity(PanicRoot {
                drops: Rc::clone(&value_drops),
            })
            .unwrap();
        std::mem::forget(entity);
        let lifecycle = ApplicationLifecycle::new(
            app,
            FakePort {
                _drop_probe: Some(PortDropProbe::new(Rc::clone(&port_drops))),
                ..FakePort::default()
            },
        )
        .unwrap();
        let mut exit = lifecycle.begin_final_exit();

        match exit.poll() {
            LifecycleFinalExitOutcome::ExitedWithFailure {
                first_failure,
                leaked_unknown_targets: 0,
            } => assert!(matches!(
                first_failure.as_ref(),
                LifecycleFinalExitError::ApplicationDropPanicked
            )),
            _ => panic!("Application destructor panic must be isolated by final exit"),
        }
        assert_eq!(port_drops.get(), 1);
        assert_eq!(value_drops.get(), 1);
    }

    #[test]
    fn final_exit_catches_port_destructor_panic_and_finishes_teardown() {
        let port_drops = Rc::new(Cell::new(0));
        let lifecycle = ApplicationLifecycle::new(
            Application::new(),
            FakePort {
                _drop_probe: Some(PortDropProbe::panicking(Rc::clone(&port_drops))),
                ..FakePort::default()
            },
        )
        .unwrap();
        let mut exit = lifecycle.begin_final_exit();
        match exit.poll() {
            LifecycleFinalExitOutcome::ExitedWithFailure {
                first_failure,
                leaked_unknown_targets: 0,
            } => assert!(matches!(
                first_failure.as_ref(),
                LifecycleFinalExitError::PortDropPanicked
            )),
            _ => panic!("a port destructor panic must be reported as final-exit failure"),
        }
        assert_eq!(port_drops.get(), 1);
        assert!(matches!(
            exit.poll(),
            LifecycleFinalExitOutcome::ExitedWithFailure { .. }
        ));
    }
}
