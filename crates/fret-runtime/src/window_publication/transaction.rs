use std::cell::{Cell, RefCell, RefMut};
use std::collections::HashMap;
use std::marker::PhantomData;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::{Rc, Weak};

use crate::application::{Application, OwnedOwnerReapDeferralGuard, RuntimeInner};
use crate::census::{
    CodeCarrierKind, FrameCodeScope, FrameCodeScopeCleanupFaultReporter,
    FrameCodeScopeCleanupTransfer, TransferableCodeCarrier,
};
use crate::entity::{Entity, EntityId};
use crate::execution::{DispatcherHandle, FutureSpawner};
use crate::extension::ExtensionTransaction;
use crate::owner::{CodeOrigin, OwnerKind};
use crate::resource::ScopeId;
use crate::restart::RuntimeRestartReason;
use crate::task::dispose_panic_payload;

use super::attempt::{PreparedPinBatch, SealedViewRenderAttempt, ViewRenderAttempt};
use super::authority::{
    ExtensionWindowUiReconstructionAdmission, ExtensionWindowUiReconstructionBatch,
    ExtensionWindowUiReconstructionFinalizationExpectation,
    ExtensionWindowUiReconstructionFinalizationRequest, ExtensionWindowUiReconstructionProof,
    ExtensionWindowUiReconstructionTarget, UnpublishedWindowUiCleanupProof,
    UnpublishedWindowUiCleanupRequest, WindowUiRetentionRegistration,
};
use super::handler_binding::{InstalledWindowHandlerBatch, PublishedWindowHandler};
use super::integration::{InitialWindowPublicationAttemptLease, WindowPublicationFrameScope};
use super::store::{
    PlacementCarryForwardSnapshot, PreparedPlacementFreshness, PreparedPlacementProduct,
    ReservedFreshHeadBatch, WindowPublicationStore,
};
use super::subscription_binding::{
    ActivatedWindowSubscriptionSourceBatch, InstalledWindowSubscriptionBatch,
    PendingWindowSubscriptionParts, PreparedInitialWindowSubscriptionActivationBatch,
    PreparedWindowSubscriptionActivationBatch, PublishedWindowSubscription,
};
use super::{
    PendingWindowHandler, PendingWindowSubscription, PreparedWindowHandlerBinding, ViewPlacementId,
    WindowHandlerBinding, WindowHandlerBindingReplacement, WindowPublicationError,
    WindowPublicationId, WindowPublicationPlacementPlan, WindowSubscriptionActivationOutcome,
    WindowUiAuthority, WindowUiProductAttribution, WindowUiRetention,
};

#[derive(Clone)]
pub(crate) enum WindowPublicationAdmission {
    Ordinary,
    ExtensionReconstruction(ExtensionWindowUiReconstructionAdmission),
}

impl WindowPublicationAdmission {
    pub(crate) const fn ordinary() -> Self {
        Self::Ordinary
    }

    pub(crate) fn extension_reconstruction(
        admission: ExtensionWindowUiReconstructionAdmission,
    ) -> Self {
        Self::ExtensionReconstruction(admission)
    }

    pub(crate) fn matches(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Ordinary, Self::Ordinary) => true,
            (Self::ExtensionReconstruction(left), Self::ExtensionReconstruction(right)) => {
                left.matches(right)
            }
            _ => false,
        }
    }

    pub(crate) const fn reconstruction(&self) -> Option<&ExtensionWindowUiReconstructionAdmission> {
        match self {
            Self::Ordinary => None,
            Self::ExtensionReconstruction(admission) => Some(admission),
        }
    }
}

impl std::fmt::Debug for WindowPublicationAdmission {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Ordinary => formatter.write_str("Ordinary"),
            Self::ExtensionReconstruction(admission) => formatter
                .debug_tuple("ExtensionReconstruction")
                .field(admission)
                .finish(),
        }
    }
}

struct WindowPublicationCleanupBarrierInner {
    kind: WindowPublicationCleanupKind,
    state: Cell<WindowPublicationCleanupState>,
    reconstruction_target: RefCell<Option<ExtensionWindowUiReconstructionTarget>>,
    initial_attempt: Option<InitialWindowPublicationAttemptLease>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WindowPublicationCleanupKind {
    Ordinary,
    ExtensionReconstruction,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WindowPublicationCleanupState {
    Open,
    Sealed,
}

impl Drop for WindowPublicationCleanupBarrierInner {
    fn drop(&mut self) {
        if let Some(target) = self.reconstruction_target.get_mut().take() {
            let cleanup = catch_unwind(AssertUnwindSafe(|| target.fail_reconstruction()));
            if let Err(panic) = cleanup {
                let _ = dispose_panic_payload(panic);
            }
        }
    }
}

/// Shared fail-closed lifetime for one detached publication and every code-bearing value it
/// creates.
///
/// The reconstruction target remains inside the barrier until the last draft, render attempt,
/// pending declaration, or prepared candidate holder is released. This prevents the generic
/// reconstruction fault from winning before a later user-value or pin cleanup can report its more
/// precise failure.
#[derive(Clone)]
pub(super) struct WindowPublicationCleanupBarrier {
    inner: Rc<WindowPublicationCleanupBarrierInner>,
}

/// Exact cleanup lifetime for a detached sibling UI product before retention registration.
///
/// This guard keeps reconstruction failure and owner reaping behind sibling field destruction. It
/// exposes only precise failure attribution; it cannot publish or acknowledge a candidate.
#[doc(hidden)]
#[must_use = "retain the sibling cleanup guard until every detached UI field is destroyed"]
pub struct WindowPublicationSiblingCleanupGuard {
    reporter: WindowPublicationSiblingCleanupReporter,
    _owner_reap_deferral: OwnedOwnerReapDeferralGuard,
    _barrier: WindowPublicationCleanupBarrier,
    _frame_scope_transfer: Option<FrameCodeScopeCleanupTransfer>,
}

impl WindowPublicationSiblingCleanupGuard {
    #[doc(hidden)]
    pub fn reporter(&self) -> WindowPublicationSiblingCleanupReporter {
        self.reporter.clone()
    }

    #[doc(hidden)]
    pub fn request_cleanup_restart(&self) {
        self.reporter.request_cleanup_restart();
    }

    /// Runs the deferred owner reaper before either sibling can become externally reachable.
    #[doc(hidden)]
    pub fn flush_owner_reaping(&self) -> Result<(), WindowPublicationError> {
        let runtime =
            self.reporter
                .runtime
                .upgrade()
                .ok_or(WindowPublicationError::StalePublication {
                    publication: self.reporter.publication,
                })?;
        let allow_extension_closing = self._owner_reap_deferral.allows_extension_closing();
        runtime.require_owner_reap_checkpoint(allow_extension_closing)?;
        if self._owner_reap_deferral.flush() {
            return Ok(());
        }
        self.reporter.request_cleanup_restart();
        match runtime.require_owner_reap_checkpoint(allow_extension_closing) {
            Err(error) => Err(error.into()),
            Ok(()) => Err(WindowPublicationError::PublicationRetentionFailed {
                publication: self.reporter.publication,
            }),
        }
    }

    fn matches_preparation(&self, preparation: &WindowPublicationPreparation) -> bool {
        self.reporter.publication == preparation.id()
            && self.reporter.window == preparation.window()
            && self._barrier.matches(preparation.cleanup_barrier())
    }

    fn matches_prepared_window(&self, prepared: &PreparedWindowPublication<'_, '_>) -> bool {
        let Some(runtime) = self.reporter.runtime.upgrade() else {
            return false;
        };
        let Some(app) = prepared.app.as_deref() else {
            return false;
        };
        self.reporter.publication == prepared.id
            && self.reporter.window == prepared.window
            && Rc::ptr_eq(&runtime, app.runtime())
            && prepared
                .cleanup_barrier
                .as_ref()
                .is_some_and(|barrier| self._barrier.matches(barrier))
    }

    fn matches_prepared_extension(&self, prepared: &PreparedExtensionWindowPublication) -> bool {
        self.reporter.publication == prepared.id
            && self.reporter.window == prepared.window
            && self
                .reporter
                .runtime
                .upgrade()
                .is_some_and(|runtime| Rc::ptr_eq(&runtime, &prepared.runtime))
            && prepared
                .cleanup_barrier
                .as_ref()
                .is_some_and(|barrier| self._barrier.matches(barrier))
    }
}

/// Cloneable fault attribution retained by a detached sibling while its lifetime guard is owned by
/// the runtime preparation or registration transaction.
#[doc(hidden)]
#[derive(Clone)]
pub struct WindowPublicationSiblingCleanupReporter {
    runtime: Weak<RuntimeInner>,
    window: ScopeId,
    publication: WindowPublicationId,
    frame_scope_fault: Option<FrameCodeScopeCleanupFaultReporter>,
}

impl WindowPublicationSiblingCleanupReporter {
    #[doc(hidden)]
    pub fn request_cleanup_restart(&self) {
        self.request_cleanup_restart_inner();
    }

    /// Records that destroying the sibling UI value itself failed before requesting recovery.
    ///
    /// Owner-reap checkpoint failures already have their own exact accounting carrier and must not
    /// poison an otherwise clean outer frame scope. Only the UI sibling destructor path uses this
    /// stronger signal.
    #[doc(hidden)]
    pub fn request_sibling_cleanup_restart(&self) {
        if let Some(frame_scope_fault) = self.frame_scope_fault.as_ref() {
            frame_scope_fault.mark_failed();
        }
        self.request_cleanup_restart_inner();
    }

    /// Records the exact sibling cleanup failure without allowing Drop-time contention to unwind.
    #[doc(hidden)]
    pub fn request_sibling_cleanup_restart_no_unwind(&self) {
        if let Some(frame_scope_fault) = self.frame_scope_fault.as_ref() {
            frame_scope_fault.mark_failed();
        }
        if let Some(runtime) = self.runtime.upgrade() {
            runtime.request_restart_no_unwind(
                RuntimeRestartReason::UiPublicationRetirementFailed {
                    window: self.window,
                    publication: self.publication,
                },
            );
        }
    }

    fn request_cleanup_restart_inner(&self) {
        if std::thread::panicking() {
            return;
        }
        let Some(runtime) = self.runtime.upgrade() else {
            return;
        };
        let result = catch_unwind(AssertUnwindSafe(|| {
            runtime.request_restart(RuntimeRestartReason::UiPublicationRetirementFailed {
                window: self.window,
                publication: self.publication,
            });
        }));
        if let Err(panic) = result {
            let _ = dispose_panic_payload(panic);
        }
    }
}

impl std::fmt::Debug for WindowPublicationSiblingCleanupGuard {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("WindowPublicationSiblingCleanupGuard")
            .field("window", &self.reporter.window)
            .field("publication", &self.reporter.publication)
            .finish_non_exhaustive()
    }
}

impl WindowPublicationCleanupBarrier {
    pub(super) fn ordinary(initial_attempt: InitialWindowPublicationAttemptLease) -> Self {
        Self {
            inner: Rc::new(WindowPublicationCleanupBarrierInner {
                kind: WindowPublicationCleanupKind::Ordinary,
                state: Cell::new(WindowPublicationCleanupState::Open),
                reconstruction_target: RefCell::new(None),
                initial_attempt: Some(initial_attempt),
            }),
        }
    }

    pub(super) fn extension_reconstruction(target: ExtensionWindowUiReconstructionTarget) -> Self {
        Self {
            inner: Rc::new(WindowPublicationCleanupBarrierInner {
                kind: WindowPublicationCleanupKind::ExtensionReconstruction,
                state: Cell::new(WindowPublicationCleanupState::Open),
                reconstruction_target: RefCell::new(Some(target)),
                initial_attempt: None,
            }),
        }
    }

    pub(super) fn matches(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.inner, &other.inner)
    }

    pub(super) fn is_extension_reconstruction(&self) -> bool {
        self.inner.kind == WindowPublicationCleanupKind::ExtensionReconstruction
    }

    fn retain_initial_attempt(
        &self,
        publication: WindowPublicationId,
    ) -> Result<InitialWindowPublicationAttemptLease, WindowPublicationError> {
        self.inner
            .initial_attempt
            .as_ref()
            .ok_or(WindowPublicationError::PublicationAdmissionMismatch { publication })?
            .retain()
    }

    fn reconstruction_admission(&self) -> Option<ExtensionWindowUiReconstructionAdmission> {
        self.inner
            .reconstruction_target
            .borrow()
            .as_ref()
            .map(ExtensionWindowUiReconstructionTarget::admission)
    }

    fn take_reconstruction_target(&self) -> Option<ExtensionWindowUiReconstructionTarget> {
        self.inner.reconstruction_target.borrow_mut().take()
    }

    pub(super) fn seal(&self) {
        self.inner.state.set(WindowPublicationCleanupState::Sealed);
    }

    pub(super) fn require_open(
        &self,
        publication: WindowPublicationId,
    ) -> Result<(), WindowPublicationError> {
        if self.inner.state.get() == WindowPublicationCleanupState::Open {
            return Ok(());
        }
        Err(WindowPublicationError::PublicationDeclarationsClosed { publication })
    }

    fn ready_for_no_proof(&self) -> bool {
        self.inner.kind == WindowPublicationCleanupKind::ExtensionReconstruction
            && self.inner.state.get() == WindowPublicationCleanupState::Sealed
            && Rc::strong_count(&self.inner) == 1
            && self.inner.reconstruction_target.borrow().is_some()
    }

    fn ready_for_finalization(&self) -> bool {
        self.inner.kind == WindowPublicationCleanupKind::ExtensionReconstruction
            && self.inner.state.get() == WindowPublicationCleanupState::Sealed
            && Rc::strong_count(&self.inner) == 1
            && self.inner.reconstruction_target.borrow().is_none()
    }
}

impl std::fmt::Debug for WindowPublicationCleanupBarrier {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("WindowPublicationCleanupBarrier")
            .field(
                "extension_reconstruction",
                &self.is_extension_reconstruction(),
            )
            .finish_non_exhaustive()
    }
}

/// A detached Window candidate. Dropping it aborts the candidate.
#[doc(hidden)]
pub struct WindowPublicationDraft {
    pub(super) runtime: Weak<RuntimeInner>,
    pub(super) id: WindowPublicationId,
    pub(super) window: ScopeId,
    pub(super) handler_site_sequence: Rc<Cell<u32>>,
    pub(super) admission: WindowPublicationAdmission,
    pub(super) cleanup_barrier: Option<WindowPublicationCleanupBarrier>,
    pub(super) active: bool,
}

impl WindowPublicationDraft {
    pub const fn id(&self) -> WindowPublicationId {
        self.id
    }

    /// Returns the exact Window scope owned by this detached draft.
    #[doc(hidden)]
    pub const fn window_scope(&self) -> ScopeId {
        self.window
    }

    fn sibling_cleanup_guard_inner(
        &self,
        allow_extension_closing: bool,
    ) -> Result<WindowPublicationSiblingCleanupGuard, WindowPublicationError> {
        let runtime = self
            .runtime
            .upgrade()
            .ok_or(WindowPublicationError::StalePublication {
                publication: self.id,
            })?;
        self.cleanup_barrier().require_open(self.id)?;
        runtime.validate_window_publication_admission(&self.admission, self.window)?;
        let cleanup_barrier = self.cleanup_barrier().clone();
        Ok(WindowPublicationSiblingCleanupGuard {
            reporter: WindowPublicationSiblingCleanupReporter {
                runtime: Rc::downgrade(&runtime),
                window: self.window,
                publication: self.id,
                frame_scope_fault: None,
            },
            _owner_reap_deferral: runtime.defer_owner_reaping_owned(allow_extension_closing),
            _barrier: cleanup_barrier,
            _frame_scope_transfer: None,
        })
    }

    /// Retains sibling cleanup authority for an exact Extension reconstruction draft.
    ///
    /// Ordinary publication drafts must use
    /// [`Self::sibling_cleanup_guard_from_publication_frame`] so the complete authoring attempt
    /// remains inside one runtime-issued frame boundary.
    #[doc(hidden)]
    pub fn sibling_cleanup_guard_for_reconstruction(
        &self,
    ) -> Result<WindowPublicationSiblingCleanupGuard, WindowPublicationError> {
        if !self.cleanup_barrier().is_extension_reconstruction()
            || self.admission.reconstruction().is_none()
        {
            return Err(WindowPublicationError::PublicationAdmissionMismatch {
                publication: self.id,
            });
        }
        self.sibling_cleanup_guard_inner(true)
    }

    /// Transfers an entry-level owner-reap deferral into this exact sibling cleanup lifetime.
    ///
    /// Validation completes before the scope relinquishes its deferral, so an early error leaves
    /// the caller's root/drop ordering protected by the original frame scope.
    fn sibling_cleanup_guard_from_frame_scope(
        &self,
        frame_scope: &mut FrameCodeScope,
    ) -> Result<WindowPublicationSiblingCleanupGuard, WindowPublicationError> {
        let runtime = self
            .runtime
            .upgrade()
            .ok_or(WindowPublicationError::StalePublication {
                publication: self.id,
            })?;
        self.cleanup_barrier().require_open(self.id)?;
        runtime.validate_window_publication_admission(&self.admission, self.window)?;
        let cleanup_barrier = self.cleanup_barrier().clone();
        let Some((owner_reap_deferral, frame_scope_transfer)) =
            frame_scope.transfer_owner_reap_deferral_to(&runtime)
        else {
            return Err(WindowPublicationError::PublicationFrameCodeScopeMismatch {
                publication: self.id,
            });
        };
        let frame_scope_fault = frame_scope_transfer.fault_reporter();
        debug_assert!(!owner_reap_deferral.allows_extension_closing());
        Ok(WindowPublicationSiblingCleanupGuard {
            reporter: WindowPublicationSiblingCleanupReporter {
                runtime: Rc::downgrade(&runtime),
                window: self.window,
                publication: self.id,
                frame_scope_fault: Some(frame_scope_fault),
            },
            _owner_reap_deferral: owner_reap_deferral,
            _barrier: cleanup_barrier,
            _frame_scope_transfer: Some(frame_scope_transfer),
        })
    }

    /// Transfers cleanup authority from the exact ordinary Window publication frame.
    #[doc(hidden)]
    pub fn sibling_cleanup_guard_from_publication_frame(
        &self,
        publication_frame: &mut WindowPublicationFrameScope,
    ) -> Result<WindowPublicationSiblingCleanupGuard, WindowPublicationError> {
        let runtime = self
            .runtime
            .upgrade()
            .ok_or(WindowPublicationError::StalePublication {
                publication: self.id,
            })?;
        if !publication_frame.matches(&runtime, self.window, self.id) {
            return Err(WindowPublicationError::PublicationFrameCodeScopeMismatch {
                publication: self.id,
            });
        }
        runtime
            .window_publications
            .borrow()
            .validate_initial_publication_attempt(self.window, self.id)?;
        self.sibling_cleanup_guard_from_frame_scope(publication_frame.frame_code_scope_mut())
    }

    fn disarm(&mut self) {
        self.active = false;
    }

    pub(super) fn initial_attempt_lease(
        &self,
    ) -> Result<InitialWindowPublicationAttemptLease, WindowPublicationError> {
        self.cleanup_barrier().retain_initial_attempt(self.id)
    }

    pub(super) fn cleanup_barrier(&self) -> &WindowPublicationCleanupBarrier {
        self.cleanup_barrier
            .as_ref()
            .expect("an active publication draft must retain its cleanup barrier")
    }

    fn take_cleanup_barrier(&mut self) -> WindowPublicationCleanupBarrier {
        self.cleanup_barrier
            .take()
            .expect("a publication draft cleanup barrier can be consumed only once")
    }
}

impl std::fmt::Debug for WindowPublicationDraft {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("WindowPublicationDraft")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

impl Drop for WindowPublicationDraft {
    fn drop(&mut self) {
        if let Some(cleanup_barrier) = self.cleanup_barrier.as_ref() {
            cleanup_barrier.seal();
        }
        if self.active
            && let Some(runtime) = self.runtime.upgrade()
        {
            runtime.abort_window_publication(self.id);
        }
        drop(self.cleanup_barrier.take());
    }
}

pub(super) struct PreparedPlacementCarryForward {
    pub(super) source_publication: WindowPublicationId,
    pub(super) products: Vec<PreparedPlacementProduct>,
    pub(super) pins: Option<PreparedPinBatch>,
    pub(super) handlers: Vec<PublishedWindowHandler>,
    pub(super) subscriptions: Vec<PublishedWindowSubscription>,
    pub(super) subscription_origins: Vec<CodeOrigin>,
}

impl PreparedPlacementCarryForward {
    pub(super) fn new(
        snapshot: PlacementCarryForwardSnapshot,
        pins: PreparedPinBatch,
        subscription_origins: Vec<CodeOrigin>,
    ) -> Self {
        Self {
            source_publication: snapshot.source_publication,
            products: snapshot.products,
            pins: Some(pins),
            handlers: snapshot.handlers,
            subscriptions: snapshot.subscriptions,
            subscription_origins,
        }
    }

    fn rebind(
        self,
        publication: WindowPublicationId,
        first_slot: usize,
    ) -> Result<ReboundPlacementCarryForward, WindowPublicationError> {
        let total = first_slot
            .checked_add(self.handlers.len())
            .ok_or(WindowPublicationError::HandlerBindingCapacity { publication })?;
        if total > u32::MAX as usize {
            return Err(WindowPublicationError::HandlerBindingCapacity { publication });
        }

        let mut replacements = Vec::new();
        replacements
            .try_reserve_exact(self.handlers.len())
            .map_err(|_| WindowPublicationError::HandlerBindingCapacity { publication })?;
        let mut bindings = HashMap::new();
        bindings
            .try_reserve(self.handlers.len())
            .map_err(|_| WindowPublicationError::HandlerBindingCapacity { publication })?;
        let mut handlers = Vec::new();
        handlers
            .try_reserve_exact(self.handlers.len())
            .map_err(|_| WindowPublicationError::HandlerBindingCapacity { publication })?;
        for (index, handler) in self.handlers.into_iter().enumerate() {
            let slot = u32::try_from(first_slot + index)
                .expect("the complete carried handler count was prevalidated");
            let replacement = WindowHandlerBinding {
                publication,
                handler: handler.binding.handler,
                slot,
                kind: handler.binding.kind,
            };
            let prior = bindings.insert(handler.binding, replacement);
            debug_assert!(prior.is_none());
            replacements.push(WindowHandlerBindingReplacement {
                previous: handler.binding,
                replacement,
            });
            handlers.push(PublishedWindowHandler {
                binding: replacement,
                membership: handler.membership,
            });
        }

        let mut subscriptions = Vec::new();
        subscriptions
            .try_reserve_exact(self.subscriptions.len())
            .map_err(|_| WindowPublicationError::PublicationCapacity { publication })?;
        for mut subscription in self.subscriptions {
            subscription.callback = bindings.get(&subscription.callback).copied().ok_or(
                WindowPublicationError::StaleHandlerBinding {
                    binding: subscription.callback,
                },
            )?;
            subscriptions.push(subscription);
        }

        Ok(ReboundPlacementCarryForward {
            source_publication: Some(self.source_publication),
            handlers,
            subscriptions,
            replacements,
            subscription_origins: self.subscription_origins,
        })
    }
}

#[derive(Default)]
pub(super) struct ReboundPlacementCarryForward {
    pub(super) source_publication: Option<WindowPublicationId>,
    pub(super) handlers: Vec<PublishedWindowHandler>,
    pub(super) subscriptions: Vec<PublishedWindowSubscription>,
    pub(super) replacements: Vec<WindowHandlerBindingReplacement>,
    pub(super) subscription_origins: Vec<CodeOrigin>,
}

pub(super) struct WindowPublicationPreparation {
    draft: Option<WindowPublicationDraft>,
    attempts: Option<Vec<SealedViewRenderAttempt>>,
    pins: Option<PreparedPinBatch>,
    placement_plan: Option<WindowPublicationPlacementPlan>,
    carry_forward: Option<PreparedPlacementCarryForward>,
    pending_handlers: Option<Vec<PendingWindowHandler>>,
    pending_subscriptions: Option<Vec<PendingWindowSubscription>>,
    subscription_parts: Option<Vec<PendingWindowSubscriptionParts>>,
    installed_handlers: Option<InstalledWindowHandlerBatch>,
    installed_subscriptions: Option<InstalledWindowSubscriptionBatch>,
}

impl WindowPublicationPreparation {
    pub(super) fn new(
        draft: WindowPublicationDraft,
        attempts: Vec<SealedViewRenderAttempt>,
        pending_handlers: Vec<PendingWindowHandler>,
        pending_subscriptions: Vec<PendingWindowSubscription>,
    ) -> Self {
        draft.cleanup_barrier().seal();
        Self {
            draft: Some(draft),
            attempts: Some(attempts),
            pins: None,
            placement_plan: None,
            carry_forward: None,
            pending_handlers: Some(pending_handlers),
            pending_subscriptions: Some(pending_subscriptions),
            subscription_parts: None,
            installed_handlers: None,
            installed_subscriptions: None,
        }
    }

    pub(super) fn with_placement_plan(
        draft: WindowPublicationDraft,
        attempts: Vec<SealedViewRenderAttempt>,
        pending_handlers: Vec<PendingWindowHandler>,
        pending_subscriptions: Vec<PendingWindowSubscription>,
        placement_plan: WindowPublicationPlacementPlan,
    ) -> Self {
        let mut preparation = Self::new(draft, attempts, pending_handlers, pending_subscriptions);
        preparation.placement_plan = Some(placement_plan);
        preparation
    }

    pub(super) fn id(&self) -> WindowPublicationId {
        self.draft
            .as_ref()
            .expect("an active preparation must retain its draft")
            .id
    }

    pub(super) fn window(&self) -> ScopeId {
        self.draft
            .as_ref()
            .expect("an active preparation must retain its draft")
            .window
    }

    pub(super) fn runtime(&self) -> Result<Rc<RuntimeInner>, WindowPublicationError> {
        self.draft
            .as_ref()
            .expect("an active preparation must retain its draft")
            .runtime
            .upgrade()
            .ok_or(WindowPublicationError::StalePublication {
                publication: self.id(),
            })
    }

    pub(super) fn attempts(&self) -> &[SealedViewRenderAttempt] {
        self.attempts
            .as_deref()
            .expect("an active preparation must retain its sealed attempts")
    }

    pub(super) fn placement_plan(&self) -> Option<&WindowPublicationPlacementPlan> {
        self.placement_plan.as_ref()
    }

    pub(super) fn set_carry_forward(&mut self, carry_forward: PreparedPlacementCarryForward) {
        assert!(
            self.carry_forward.is_none(),
            "placement carry-forward can be prepared only once"
        );
        self.carry_forward = Some(carry_forward);
    }

    pub(super) fn build_products(&mut self) -> Vec<PreparedPlacementProduct> {
        let attempt_count = self
            .attempts
            .as_ref()
            .expect("an active preparation must retain its sealed attempts")
            .len();
        let mut products = Vec::with_capacity(attempt_count);
        let mut pins = Vec::with_capacity(attempt_count);
        let attempts = self
            .attempts
            .take()
            .expect("sealed attempts can be converted only once");
        for attempt in attempts {
            products.push(PreparedPlacementProduct {
                placement: attempt.id.placement,
                owner: attempt.owner,
                owner_revision: attempt.owner_revision,
                attempt: attempt.id,
                scope_stamp: attempt.scope_stamp,
                resource_dependencies: attempt.resource_dependencies,
                extension_point_dependencies: attempt.extension_point_dependencies,
                entity_dependencies: attempt.entity_dependencies,
            });
            pins.push(attempt.pins);
        }
        self.pins = Some(PreparedPinBatch::new(pins));
        if let Some(carry_forward) = self.carry_forward.as_mut() {
            products.append(&mut carry_forward.products);
            self.pins
                .as_mut()
                .expect("render attempts install one prepared pin batch")
                .append(
                    carry_forward
                        .pins
                        .take()
                        .expect("prepared placement carry-forward retains its pins"),
                );
        }
        products
    }

    pub(super) fn take_rebound_carry_forward(
        &mut self,
        first_slot: usize,
    ) -> Result<ReboundPlacementCarryForward, WindowPublicationError> {
        match self.carry_forward.take() {
            Some(carry_forward) => carry_forward.rebind(self.id(), first_slot),
            None => Ok(ReboundPlacementCarryForward::default()),
        }
    }

    pub(super) fn admission(&self) -> &WindowPublicationAdmission {
        &self
            .draft
            .as_ref()
            .expect("an active preparation must retain its draft")
            .admission
    }

    pub(super) fn cleanup_barrier(&self) -> &WindowPublicationCleanupBarrier {
        self.draft
            .as_ref()
            .expect("an active preparation must retain its draft")
            .cleanup_barrier()
    }

    pub(super) fn pending_handlers(&self) -> &[PendingWindowHandler] {
        self.pending_handlers
            .as_deref()
            .expect("an active preparation must retain its pending handlers")
    }

    pub(super) fn pending_handlers_mut(&mut self) -> &mut Vec<PendingWindowHandler> {
        self.pending_handlers
            .as_mut()
            .expect("an active preparation must retain its pending handlers")
    }

    pub(super) fn pending_subscriptions(&self) -> &[PendingWindowSubscription] {
        self.pending_subscriptions
            .as_deref()
            .expect("an active preparation must retain its pending subscriptions")
    }

    pub(super) fn take_pending_handlers(&mut self) -> Vec<PendingWindowHandler> {
        self.pending_handlers
            .take()
            .expect("pending Window handlers can be consumed only once")
    }

    pub(super) fn take_pending_subscriptions(&mut self) -> Vec<PendingWindowSubscription> {
        self.pending_subscriptions
            .take()
            .expect("pending Window subscriptions can be consumed only once")
    }

    pub(super) fn set_subscription_parts(&mut self, parts: Vec<PendingWindowSubscriptionParts>) {
        assert!(
            self.subscription_parts.is_none(),
            "pending Window Subscription parts can be staged only once"
        );
        self.subscription_parts = Some(parts);
    }

    pub(super) fn subscription_parts(&self) -> &[PendingWindowSubscriptionParts] {
        self.subscription_parts
            .as_deref()
            .expect("an active preparation retains its staged Window Subscription parts")
    }

    pub(super) fn take_subscription_parts(&mut self) -> Vec<PendingWindowSubscriptionParts> {
        self.subscription_parts
            .take()
            .expect("staged Window Subscription parts can be consumed only once")
    }

    pub(super) fn set_installed_handlers(&mut self, batch: InstalledWindowHandlerBatch) {
        assert!(
            self.installed_handlers.is_none(),
            "Window handlers can be installed only once per preparation"
        );
        self.installed_handlers = Some(batch);
    }

    pub(super) fn installed_handlers(&self) -> &InstalledWindowHandlerBatch {
        self.installed_handlers
            .as_ref()
            .expect("an active preparation retains its installed Window handlers")
    }

    pub(super) fn set_installed_subscriptions(&mut self, batch: InstalledWindowSubscriptionBatch) {
        assert!(
            self.installed_subscriptions.is_none(),
            "Window Subscriptions can be installed only once per preparation"
        );
        self.installed_subscriptions = Some(batch);
    }

    pub(super) fn installed_subscriptions(&self) -> &InstalledWindowSubscriptionBatch {
        self.installed_subscriptions
            .as_ref()
            .expect("an active preparation retains its installed Window Subscriptions")
    }

    pub(super) fn prepare_installed_product_commit(
        &self,
        runtime: &RuntimeInner,
    ) -> Result<(), WindowPublicationError> {
        self.installed_subscriptions().prepare_commit(runtime)
    }

    pub(super) fn commit_installed_products(&mut self, runtime: &RuntimeInner) {
        self.installed_subscriptions
            .take()
            .expect("a successful preparation retains its installed Window Subscriptions")
            .commit(runtime);
        self.installed_handlers
            .take()
            .expect("a successful preparation retains its installed Window handlers")
            .disarm();
    }

    pub(super) fn finish(&mut self) -> (PreparedPinBatch, WindowPublicationCleanupBarrier) {
        let mut draft = self
            .draft
            .take()
            .expect("a successful preparation must retain its draft");
        let cleanup_barrier = draft.take_cleanup_barrier();
        draft.disarm();
        drop(draft);
        (
            self.pins
                .take()
                .expect("a successful preparation must retain its render pins"),
            cleanup_barrier,
        )
    }
}

pub(super) struct WindowPublicationSiblingPreparation<S> {
    sibling: Rc<RefCell<Option<S>>>,
    preparation: Option<WindowPublicationPreparation>,
    cleanup_guard: Option<WindowPublicationSiblingCleanupGuard>,
}

impl<S> WindowPublicationSiblingPreparation<S> {
    pub(super) fn new(
        sibling: S,
        preparation: WindowPublicationPreparation,
        cleanup_guard: WindowPublicationSiblingCleanupGuard,
    ) -> Self {
        Self {
            sibling: Rc::new(RefCell::new(Some(sibling))),
            preparation: Some(preparation),
            cleanup_guard: Some(cleanup_guard),
        }
    }

    pub(super) fn preparation_mut(&mut self) -> &mut WindowPublicationPreparation {
        self.preparation
            .as_mut()
            .expect("an active sibling preparation retains its runtime preparation")
    }

    pub(super) fn pair_is_exact(&self) -> bool {
        let preparation = self
            .preparation
            .as_ref()
            .expect("an active sibling preparation retains its runtime preparation");
        self.cleanup_guard
            .as_ref()
            .expect("an active sibling preparation retains its cleanup lifetime")
            .matches_preparation(preparation)
    }

    pub(super) fn sibling_cell(&self) -> Rc<RefCell<Option<S>>> {
        Rc::clone(&self.sibling)
    }

    pub(super) fn finish(mut self) -> (S, WindowPublicationSiblingCleanupGuard) {
        let sibling = self
            .sibling
            .borrow_mut()
            .take()
            .expect("a successful sibling preparation retains its sibling product");
        drop(self.preparation.take());
        let cleanup_guard = self
            .cleanup_guard
            .take()
            .expect("a successful sibling preparation retains its cleanup lifetime");
        (sibling, cleanup_guard)
    }
}

impl<S> Drop for WindowPublicationSiblingPreparation<S> {
    fn drop(&mut self) {
        let sibling = self.sibling.borrow_mut().take();
        drop(sibling);
        drop(self.preparation.take());
        drop(self.cleanup_guard.take());
    }
}

pub(super) struct WindowPublicationSiblingPreCleanup<S> {
    sibling: Option<Rc<RefCell<Option<S>>>>,
    active: bool,
}

impl<S> WindowPublicationSiblingPreCleanup<S> {
    pub(super) fn new(sibling: Option<Rc<RefCell<Option<S>>>>) -> Self {
        Self {
            sibling,
            active: true,
        }
    }

    pub(super) fn disarm(&mut self) {
        self.active = false;
    }
}

impl<S> Drop for WindowPublicationSiblingPreCleanup<S> {
    fn drop(&mut self) {
        if self.active
            && let Some(sibling) = self.sibling.as_ref()
        {
            let sibling = sibling.borrow_mut().take();
            drop(sibling);
        }
    }
}

struct WindowPublicationSiblingRegistration<P, S> {
    sibling: Rc<RefCell<Option<S>>>,
    prepared: Option<P>,
    cleanup_guard: Option<WindowPublicationSiblingCleanupGuard>,
}

impl<P, S> WindowPublicationSiblingRegistration<P, S> {
    fn new(sibling: S, prepared: P, cleanup_guard: WindowPublicationSiblingCleanupGuard) -> Self {
        Self {
            sibling: Rc::new(RefCell::new(Some(sibling))),
            prepared: Some(prepared),
            cleanup_guard: Some(cleanup_guard),
        }
    }

    fn prepared(&self) -> &P {
        self.prepared
            .as_ref()
            .expect("an active sibling registration retains its runtime candidate")
    }

    fn cleanup_guard(&self) -> &WindowPublicationSiblingCleanupGuard {
        self.cleanup_guard
            .as_ref()
            .expect("an active sibling registration retains its cleanup lifetime")
    }

    fn sibling_cell(&self) -> Rc<RefCell<Option<S>>> {
        Rc::clone(&self.sibling)
    }

    fn finish(mut self) -> (P, S, WindowPublicationSiblingCleanupGuard) {
        let prepared = self
            .prepared
            .take()
            .expect("a successful sibling registration retains its runtime candidate");
        let sibling = self
            .sibling
            .borrow_mut()
            .take()
            .expect("a successful sibling registration retains its sibling product");
        let cleanup_guard = self
            .cleanup_guard
            .take()
            .expect("a successful sibling registration retains its cleanup lifetime");
        (prepared, sibling, cleanup_guard)
    }
}

impl<P, S> Drop for WindowPublicationSiblingRegistration<P, S> {
    fn drop(&mut self) {
        let sibling = self.sibling.borrow_mut().take();
        drop(sibling);
        drop(self.prepared.take());
        drop(self.cleanup_guard.take());
    }
}

impl Drop for WindowPublicationPreparation {
    fn drop(&mut self) {
        let Some(mut draft) = self.draft.take() else {
            return;
        };
        let runtime = draft.runtime.clone();
        let window = draft.window;
        let publication = draft.id;
        let cleanup_barrier = draft.take_cleanup_barrier();
        drop(self.installed_subscriptions.take());
        drop(self.installed_handlers.take());
        if draft.active
            && let Some(runtime) = draft.runtime.upgrade()
        {
            runtime.abort_window_publication(draft.id);
        }
        draft.disarm();
        drop(draft);

        if let Some(mut attempts) = self.attempts.take() {
            let mut panicked = false;
            while let Some(attempt) = attempts.pop() {
                let SealedViewRenderAttempt { pins, .. } = attempt;
                let cleanup = catch_unwind(AssertUnwindSafe(|| drop(pins)));
                if let Err(panic) = cleanup {
                    let _ = dispose_panic_payload(panic);
                    panicked = true;
                }
            }
            if panicked && let Some(runtime) = runtime.upgrade() {
                runtime.request_restart(
                    crate::restart::RuntimeRestartReason::UiPublicationPinReleasePanicked {
                        window,
                        publication,
                    },
                );
            }
        }
        drop(self.pins.take());
        drop(self.subscription_parts.take());
        drop(self.pending_subscriptions.take());
        drop(self.pending_handlers.take());
        drop(cleanup_barrier);
    }
}

pub(super) struct PreparedWindowPublicationParts {
    pub(super) runtime: Rc<RuntimeInner>,
    pub(super) id: WindowPublicationId,
    pub(super) window: ScopeId,
    pub(super) attempt_pins: PreparedPinBatch,
    pub(super) handler_bindings: Vec<PreparedWindowHandlerBinding>,
    pub(super) handler_binding_replacements: Vec<WindowHandlerBindingReplacement>,
    pub(super) external_ui_attribution: WindowUiProductAttribution,
    pub(super) cleanup_barrier: WindowPublicationCleanupBarrier,
}

/// A fully validated inactive publication. Dropping it aborts the candidate.
///
/// The exclusive `Application` borrow is the commit capability. While this guard exists, safe
/// code cannot mutate Entity or Resource state, rebind scopes, close the Window, or prepare a
/// competing head through the same application.
#[doc(hidden)]
pub struct PreparedWindowPublication<'app, 'authority> {
    pub(super) app: Option<&'app mut Application>,
    pub(super) _authority: &'authority WindowUiAuthority,
    pub(super) id: WindowPublicationId,
    pub(super) window: ScopeId,
    pub(super) attempt_pins: Option<PreparedPinBatch>,
    pub(super) handler_bindings: Vec<PreparedWindowHandlerBinding>,
    pub(super) handler_binding_replacements: Vec<WindowHandlerBindingReplacement>,
    pub(super) external_ui_attribution: Option<WindowUiProductAttribution>,
    pub(super) cleanup_barrier: Option<WindowPublicationCleanupBarrier>,
    pub(super) active: bool,
}

/// Sealed witness that can restore one erased initial root to its exact typed handle.
///
/// The witness is minted only while converting the same typed root into an initial Window batch
/// candidate. It stays on the synchronous UI preparation stack and is never retained by the
/// runtime batch, lifecycle Window record, or a pending operation.
#[doc(hidden)]
#[must_use = "a rejected initial Window root must be restored through its exact witness"]
pub struct InitialWindowRootReifier<R> {
    entity: EntityId,
    _type: PhantomData<fn() -> R>,
}

impl<R> InitialWindowRootReifier<R> {
    fn new(root: &Entity<R>) -> Self {
        Self {
            entity: root.id(),
            _type: PhantomData,
        }
    }

    pub const fn id(&self) -> EntityId {
        self.entity
    }

    pub fn restore(self, root: Entity<()>) -> Result<Entity<R>, Entity<()>> {
        root.restore_initial_root_type(self.entity)
    }
}

/// Counted authoring capability for re-entering one lifecycle Window's typed root.
///
/// The carried value may contain a vtable, function pointer, or typed Entity handle. It therefore
/// remains paired with the exact root Entity origin that registered it and may execute only while
/// that origin and the Window UI authority are still admitted. UI owners retain this route outside
/// the code-free publication product and release it before the lifecycle root owner closes.
#[doc(hidden)]
#[must_use = "a Window root authoring route must remain owned until Window retirement"]
pub struct WindowRootAuthoringRoute<T> {
    window: ScopeId,
    anchor_publication: WindowPublicationId,
    root: EntityId,
    carrier: Option<TransferableCodeCarrier<T>>,
}

impl<T> WindowRootAuthoringRoute<T> {
    pub const fn window_scope(&self) -> ScopeId {
        self.window
    }

    pub const fn root_id(&self) -> EntityId {
        self.root
    }

    /// Executes one synchronous root-authoring operation under the route's exact code origin.
    ///
    /// The route stays registered as a code-registry carrier across frames. Each invocation adds a
    /// separate active-execution lease so Extension departure and final exit cannot mistake an
    /// in-flight render for quiescence.
    pub fn with_active<R>(
        &mut self,
        app: &mut Application,
        authority: &WindowUiAuthority,
        window: ScopeId,
        run: impl FnOnce(&mut T, &mut Application) -> R,
    ) -> Result<R, WindowPublicationError> {
        authority.validate(app)?;
        let carrier = self
            .carrier
            .as_mut()
            .expect("a live Window root authoring route retains its counted value");
        if window != self.window || !carrier.belongs_to(app.runtime()) {
            return Err(WindowPublicationError::PublicationAdmissionMismatch {
                publication: self.anchor_publication,
            });
        }
        let origin = carrier.origin();
        if app.entity_origin(self.root)? != origin {
            return Err(WindowPublicationError::InitialRootCommitReceiptMismatch {
                window,
                publication: self.anchor_publication,
                entity: self.root,
            });
        }
        let active = app
            .enter_user_code(
                origin,
                CodeCarrierKind::ActiveExecution,
                "Window root republication",
            )
            .map_err(|error| match error {
                crate::restart::UserDispatchError::Runtime(error) => {
                    WindowPublicationError::Runtime(error)
                }
                crate::restart::UserDispatchError::Owner(error) => {
                    WindowPublicationError::Owner(error)
                }
            })?;
        let result = run(carrier.value_mut(), app);
        drop(active);
        Ok(result)
    }
}

/// Counted authoring capability for one exact View placement occurrence.
///
/// The route owns a runtime-registered value under the View Entity's Application/Extension lifetime
/// domain without keeping the Entity itself alive. It is deliberately separate from
/// `WindowUiPublication`: publication swaps may replace code-free membership while the exact
/// placement remains the invocation fence for the typed View authoring value.
#[doc(hidden)]
#[must_use = "a View placement authoring route must remain owned until placement retirement"]
pub struct WindowPlacementAuthoringRoute<T> {
    window: ScopeId,
    anchor_publication: WindowPublicationId,
    placement: ViewPlacementId,
    entity: EntityId,
    carrier: Option<TransferableCodeCarrier<T>>,
}

impl<T> WindowPlacementAuthoringRoute<T> {
    pub(super) fn new(
        window: ScopeId,
        anchor_publication: WindowPublicationId,
        placement: ViewPlacementId,
        entity: EntityId,
        carrier: TransferableCodeCarrier<T>,
    ) -> Self {
        Self {
            window,
            anchor_publication,
            placement,
            entity,
            carrier: Some(carrier),
        }
    }

    pub const fn window_scope(&self) -> ScopeId {
        self.window
    }

    pub const fn anchor_publication(&self) -> WindowPublicationId {
        self.anchor_publication
    }

    pub const fn placement_id(&self) -> ViewPlacementId {
        self.placement
    }

    pub const fn entity_id(&self) -> EntityId {
        self.entity
    }

    /// Execute one typed placement authoring operation under a fresh active-execution lease.
    ///
    /// The render attempt supplies the exact publication admission. This path intentionally does
    /// not reopen ordinary dispatch; reconstruction may use it only while the runtime validates the
    /// attempt and placement owner together.
    #[doc(hidden)]
    pub fn with_render_attempt<R>(
        &mut self,
        attempt: ViewRenderAttempt,
        run: impl FnOnce(&mut T, ViewRenderAttempt) -> R,
    ) -> Result<R, WindowPublicationError> {
        let runtime = attempt.runtime_for_authoring()?;
        attempt.validate_cleanup_for_authoring()?;
        attempt.validate_admission_for_authoring(&runtime)?;
        if attempt.window_for_authoring() != self.window
            || attempt.placement_for_authoring() != self.placement
            || attempt.owner_for_authoring() != self.entity
        {
            return Err(WindowPublicationError::PlacementAuthoringRouteMismatch {
                placement: self.placement,
            });
        }
        let carrier = self
            .carrier
            .as_mut()
            .expect("a live placement authoring route retains one counted value");
        if !carrier.belongs_to(&runtime) {
            return Err(WindowPublicationError::ForeignPublication {
                publication: self.anchor_publication,
            });
        }
        let (placement_owner, placement_entity) = {
            let publications = runtime.window_publications.borrow();
            (
                publications.placement_owner(self.placement)?,
                publications.placement_entity(self.placement)?,
            )
        };
        if placement_entity != self.entity {
            return Err(WindowPublicationError::PlacementAuthoringRouteMismatch {
                placement: self.placement,
            });
        }
        if runtime.owner_kind(placement_owner)? != OwnerKind::ViewPlacement {
            return Err(WindowPublicationError::PlacementAuthoringRouteMismatch {
                placement: self.placement,
            });
        }
        let entity_origin = runtime.entity_origin(self.entity)?;
        let lifetime_domain = runtime.lifetime_domain(entity_origin.owner())?;
        if carrier.origin() != runtime.owner_origin(lifetime_domain)? {
            return Err(WindowPublicationError::PlacementAuthoringRouteMismatch {
                placement: self.placement,
            });
        }
        runtime.validate_origin(carrier.origin())?;
        let active = runtime.register_static_code(
            carrier.origin(),
            CodeCarrierKind::ActiveExecution,
            "View placement authoring route invocation",
        );
        let result = run(carrier.value_mut(), attempt);
        drop(active);
        Ok(result)
    }

    fn reanchor_after_committed_swap(
        &mut self,
        runtime: &Rc<RuntimeInner>,
        window: ScopeId,
        source_publication: WindowPublicationId,
        target_publication: WindowPublicationId,
    ) -> Result<(), WindowPublicationError> {
        let placement = self.placement;
        let carrier = self
            .carrier
            .as_ref()
            .expect("a live placement authoring route retains one counted value");
        if self.window != window
            || self.anchor_publication != source_publication
            || !carrier.belongs_to(runtime)
        {
            return Err(WindowPublicationError::PlacementAuthoringRouteMismatch { placement });
        }
        runtime
            .window_publications
            .borrow()
            .validate_current_placement_authoring_route(
                window,
                target_publication,
                placement,
                self.entity,
            )?;
        self.anchor_publication = target_publication;
        Ok(())
    }
}

/// One inactive first-Window publication that no longer borrows `Application`.
///
/// This type is intentionally runtime-private. It may participate only in one fresh-head startup
/// batch and has no independent publish operation. The root handle is erased only after typed UI
/// lowering has finished; an exact UI-owned witness restores it on clean pre-commit rejection.
#[must_use = "the initial Window candidate must join one batch or be explicitly aborted"]
#[cfg_attr(not(test), allow(dead_code))]
#[doc(hidden)]
pub struct PreparedInitialWindowPublication {
    runtime: Rc<RuntimeInner>,
    id: WindowPublicationId,
    window: ScopeId,
    root: Option<Entity<()>>,
    root_placement: ViewPlacementId,
    freshness: Vec<PreparedPlacementFreshness>,
    attempt_pins: Option<PreparedPinBatch>,
    cleanup_barrier: Option<WindowPublicationCleanupBarrier>,
    external_ui_retention: Option<Rc<WindowUiRetentionRegistration>>,
    external_ui_retention_required: bool,
    active: bool,
}

impl PreparedInitialWindowPublication {
    /// Binds one UI-owned typed root route to this exact prepared initial Window candidate.
    ///
    /// The runtime candidate is the sole minting authority: ordinary publications and arbitrary
    /// Entity handles cannot create a lifecycle root route.
    #[doc(hidden)]
    pub fn bind_root_authoring_route<T>(
        &self,
        value: T,
    ) -> Result<WindowRootAuthoringRoute<T>, Box<super::RejectedWindowDeclaration<T>>> {
        let admission = (|| {
            if !self.active {
                return Err(WindowPublicationError::PublicationNotPrepared {
                    publication: self.id,
                });
            }
            let root =
                self.root
                    .as_ref()
                    .ok_or(WindowPublicationError::PublicationNotPrepared {
                        publication: self.id,
                    })?;
            self.runtime
                .window_publications
                .borrow()
                .prepared_retained_initial_publication_freshness(
                    self.window,
                    self.id,
                    root.id(),
                    self.root_placement,
                )?;
            let origin = self.runtime.entity_origin(root.id())?;
            Ok((root.id(), origin))
        })();
        let (root, origin) = match admission {
            Ok(admission) => admission,
            Err(error) => {
                return Err(Box::new(super::RejectedWindowDeclaration::new(
                    error, value,
                )));
            }
        };
        let lease = self.runtime.register_static_code(
            origin,
            CodeCarrierKind::CodeRegistry,
            "Window root authoring route",
        );
        Ok(WindowRootAuthoringRoute {
            window: self.window,
            anchor_publication: self.id,
            root,
            carrier: Some(TransferableCodeCarrier::new(lease, value)),
        })
    }
}

#[must_use = "a rejected initial Window candidate still owns the publication and root value"]
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) struct RejectedPreparedInitialWindowPublication<'app, 'authority, R> {
    reason: Option<WindowPublicationError>,
    prepared: Option<PreparedWindowPublication<'app, 'authority>>,
    root: Option<Entity<R>>,
    root_placement: Option<InitialWindowRootPlacement>,
}

/// Rejected conversion of one census-visible initial Window UI sibling.
///
/// The registered sibling and exact author root remain paired until the caller either fixes the
/// rejection or performs UI-first unpublished cleanup.
#[doc(hidden)]
#[must_use = "a rejected retained initial Window candidate still owns its sibling registration and root"]
pub struct RejectedPreparedInitialWindowPublicationWithUiRetention<'app, 'authority, R> {
    reason: Option<WindowPublicationError>,
    prepared: Option<PreparedWindowPublicationWithUiRetention<'app, 'authority>>,
    root: Option<Entity<R>>,
    root_placement: Option<InitialWindowRootPlacement>,
}

/// Complete ordered candidate set for one atomic initial-Window head transition.
#[must_use = "reserve, commit, or explicitly abort the complete initial Window batch"]
#[cfg_attr(not(test), allow(dead_code))]
#[doc(hidden)]
pub struct PreparedInitialWindowPublicationBatch {
    runtime: Rc<RuntimeInner>,
    members: Vec<PreparedInitialWindowPublication>,
    active: bool,
}

#[must_use = "a rejected initial Window batch still owns every unpublished root"]
#[cfg_attr(not(test), allow(dead_code))]
#[doc(hidden)]
pub struct RejectedInitialWindowPublicationBatch {
    reason: Option<WindowPublicationError>,
    runtime: Option<Rc<RuntimeInner>>,
    members: Vec<PreparedInitialWindowPublication>,
}

/// Exclusive allocation-free head commit for one validated startup batch.
#[must_use = "publish the reserved initial Window batch or let every candidate abort"]
#[cfg_attr(not(test), allow(dead_code))]
#[doc(hidden)]
pub struct InitialWindowPublicationHeadBatchCommit<'runtime, 'authority> {
    runtime: Weak<RuntimeInner>,
    _authority: &'authority WindowUiAuthority,
    store: Option<RefMut<'runtime, WindowPublicationStore>>,
    reservation: Option<ReservedFreshHeadBatch>,
    source_admission: Option<PreparedInitialWindowSubscriptionActivationBatch>,
    batch: Option<PreparedInitialWindowPublicationBatch>,
    committed_members: Vec<CommittedInitialWindowPublicationMember>,
    accepted_members: Vec<AcceptedInitialWindowPublication>,
    owner_reap_deferral: Option<OwnedOwnerReapDeferralGuard>,
    active: bool,
}

/// Outcome of the single post-reservation transition for one initial Window batch.
///
/// A successful transition returns every root already authenticated for lifecycle custody. A
/// recovery outcome means every head crossed the visibility boundary, but cleanup or final root
/// authentication failed; the roots remain fail-closed inside the returned batch.
#[must_use = "the committed initial Window batch outcome must enter lifecycle custody or recovery"]
#[cfg_attr(not(test), allow(dead_code))]
#[doc(hidden)]
pub enum InitialWindowPublicationBatchCommitOutcome {
    Rejected(RejectedInitialWindowPublicationBatch),
    Accepted(AcceptedInitialWindowPublicationBatch),
    RecoveryRequired(CommittedInitialWindowPublicationBatch),
}

struct CommittedInitialWindowPublicationMember {
    runtime: Weak<RuntimeInner>,
    publication: WindowPublicationId,
    window: ScopeId,
    root: Option<Entity<()>>,
    root_placement: ViewPlacementId,
    freshness: Vec<PreparedPlacementFreshness>,
    attempt_pins: Option<PreparedPinBatch>,
    cleanup_barrier: Option<WindowPublicationCleanupBarrier>,
}

impl Drop for CommittedInitialWindowPublicationMember {
    fn drop(&mut self) {
        if let Some(root) = self.root.take() {
            std::mem::forget(root);
        }
        if self.attempt_pins.is_none() && self.cleanup_barrier.is_none() {
            return;
        }
        let Some(runtime) = self.runtime.upgrade() else {
            if let Some(pins) = self.attempt_pins.take() {
                std::mem::forget(pins);
            }
            if let Some(barrier) = self.cleanup_barrier.take() {
                std::mem::forget(barrier);
            }
            return;
        };
        let reaper = runtime.defer_owner_reaping_owned(false);
        let clean = drop_initial_window_cleanup_field(self.attempt_pins.take())
            & drop_initial_window_cleanup_field(self.cleanup_barrier.take());
        reaper.release_without_flush();
        if !clean {
            runtime.request_restart_no_unwind(RuntimeRestartReason::UiPlacementWorkFailed);
        }
    }
}

/// Already-visible initial heads retained only after the synchronous custody transition failed.
#[must_use = "move the committed initial Window roots into lifecycle recovery custody"]
#[cfg_attr(not(test), allow(dead_code))]
#[doc(hidden)]
pub struct CommittedInitialWindowPublicationBatch {
    runtime: Rc<RuntimeInner>,
    members: Vec<AcceptedInitialWindowPublication>,
    source_admission: Option<PreparedInitialWindowSubscriptionActivationBatch>,
    armed: bool,
}

#[must_use = "the accepted initial Window root must move into lifecycle custody"]
#[cfg_attr(not(test), allow(dead_code))]
#[doc(hidden)]
pub(crate) struct AcceptedInitialWindowPublication {
    runtime: Weak<RuntimeInner>,
    window: ScopeId,
    publication: WindowPublicationId,
    root: Option<Entity<()>>,
    armed: bool,
}

#[must_use = "every accepted initial Window root must move into lifecycle custody"]
#[cfg_attr(not(test), allow(dead_code))]
#[doc(hidden)]
pub struct AcceptedInitialWindowPublicationBatch {
    runtime: Rc<RuntimeInner>,
    members: Vec<AcceptedInitialWindowPublication>,
    source_admission: Option<PreparedInitialWindowSubscriptionActivationBatch>,
    armed: bool,
}

/// Opaque source admission that may run only after lifecycle installed every committed Window.
#[must_use = "activate the admitted initial Window sources after lifecycle custody is complete"]
pub(crate) struct InitialWindowSourceActivationHandoff {
    prepared: Option<PreparedInitialWindowSubscriptionActivationBatch>,
}

#[derive(Debug)]
pub(crate) struct InitialWindowSourceActivationFailure {
    publication: Option<WindowPublicationId>,
    error: WindowPublicationError,
}

impl InitialWindowSourceActivationFailure {
    fn new(error: WindowPublicationError) -> Self {
        let publication = match &error {
            WindowPublicationError::ForeignPublication { publication }
            | WindowPublicationError::StalePublication { publication }
            | WindowPublicationError::SubscriptionSourceAccounting { publication } => {
                Some(*publication)
            }
            _ => None,
        };
        Self { publication, error }
    }

    fn accounting(publication: WindowPublicationId) -> Self {
        Self {
            publication: Some(publication),
            error: WindowPublicationError::SubscriptionSourceAccounting { publication },
        }
    }

    pub(crate) fn into_parts(self) -> (Option<WindowPublicationId>, WindowPublicationError) {
        (self.publication, self.error)
    }
}

impl InitialWindowSourceActivationHandoff {
    // Keep the exact error inline: this path runs after every initial head is visible, so boxing the
    // recovery value would add a fallible allocation before lifecycle custody can report it.
    #[allow(clippy::result_large_err)]
    pub(crate) fn activate_after_lifecycle_install(
        mut self,
        app: &mut Application,
        exact: &[(WindowPublicationId, ScopeId, fret_core::AppWindowId)],
    ) -> Result<(), InitialWindowSourceActivationFailure> {
        let prepared = self
            .prepared
            .take()
            .expect("an initial Window source handoff is consumed once");
        let membership = prepared
            .mint_lifecycle_membership(app, exact)
            .map_err(InitialWindowSourceActivationFailure::new)?;
        let mut active = prepared
            .activate_after_commit(app, membership)
            .map_err(InitialWindowSourceActivationFailure::accounting)?;
        active
            .validate_exact_active_set()
            .map_err(InitialWindowSourceActivationFailure::accounting)?;
        active.complete_success();
        Ok(())
    }
}

impl Drop for InitialWindowSourceActivationHandoff {
    fn drop(&mut self) {
        if let Some(prepared) = self.prepared.take() {
            prepared.abort();
        }
    }
}

/// A transaction-bound inactive replacement publication that owns no `Application` borrow.
///
/// Multiple exact Window candidates may coexist, but this typestate intentionally has no publish,
/// activation, acknowledgement, or proof-producing operation. Dropping it aborts the runtime
/// candidate and fails the originating reconstruction transaction closed.
#[doc(hidden)]
#[must_use = "the inactive reconstruction candidate must remain owned until a later atomic batch operation"]
pub struct PreparedExtensionWindowPublication {
    runtime: Rc<RuntimeInner>,
    id: WindowPublicationId,
    window: ScopeId,
    attempt_pins: Option<PreparedPinBatch>,
    handler_bindings: Vec<PreparedWindowHandlerBinding>,
    external_ui_attribution: Option<WindowUiProductAttribution>,
    cleanup_barrier: Option<WindowPublicationCleanupBarrier>,
    active: bool,
}

/// An inactive reconstruction runtime candidate paired with one census-visible sibling UI
/// product.
///
/// This typestate still cannot publish or acknowledge reconstruction. An explicit clean abort
/// requires the sibling product to consume the exact unpublished-cleanup request and return its
/// proof. Dropping the wrapper before sibling cleanup preserves the named external-retention
/// blocker and aborts fail-closed; dropping it after proof creation still aborts the runtime
/// candidate fail-closed.
#[doc(hidden)]
#[must_use = "clean the inactive sibling UI product before aborting its runtime candidate"]
pub struct PreparedExtensionWindowPublicationWithUiRetention {
    prepared: Option<PreparedExtensionWindowPublication>,
    retention: Rc<WindowUiRetentionRegistration>,
}

struct PreparedExtensionWindowPublicationBatchMember {
    publication: WindowPublicationId,
    window: ScopeId,
    admission: ExtensionWindowUiReconstructionAdmission,
}

/// Complete reconstruction candidate admission before any UI product or runtime head is visible.
///
/// This value owns every source permit for the batch, but it cannot publish a head by itself. The
/// final reservation consumes it while holding the publication store's exclusive borrow.
#[doc(hidden)]
#[must_use = "reserve and publish the exact reconstruction head batch or fail closed"]
pub struct PreparedExtensionWindowPublicationBatchAdmission {
    runtime: Rc<RuntimeInner>,
    members: Vec<PreparedExtensionWindowPublicationBatchMember>,
    publications: Vec<WindowPublicationId>,
    subscriptions: PreparedWindowSubscriptionActivationBatch,
}

/// Exclusive, allocation-free final commit boundary for one reconstruction batch.
#[doc(hidden)]
#[must_use = "insert every admitted sibling UI product, then publish the reserved head batch"]
pub struct ExtensionWindowPublicationHeadBatchCommit<'runtime> {
    store: RefMut<'runtime, WindowPublicationStore>,
    reservation: Option<ReservedFreshHeadBatch>,
    admission: PreparedExtensionWindowPublicationBatchAdmission,
    committed_members: Vec<CommittedExtensionWindowPublicationMember>,
}

struct CommittedExtensionWindowPublicationMember {
    publication: WindowPublicationId,
    window: ScopeId,
    admission: ExtensionWindowUiReconstructionAdmission,
    attempt_pins: Option<PreparedPinBatch>,
    cleanup_barrier: Option<WindowPublicationCleanupBarrier>,
}

/// Already-visible reconstruction heads whose sources have not yet been activated.
///
/// Dropping this state aborts every unstarted source and then releases the exact reconstruction
/// targets. It never rolls back the committed heads and cannot produce a reconstruction proof.
#[doc(hidden)]
#[must_use = "the committed reconstruction batch must later activate every source or restart"]
pub struct CommittedExtensionWindowPublicationBatch {
    runtime: Rc<RuntimeInner>,
    subscriptions: Option<PreparedWindowSubscriptionActivationBatch>,
    members: Vec<CommittedExtensionWindowPublicationMember>,
    publications: Vec<WindowPublicationId>,
}

/// Reconstruction heads whose complete source batch activated successfully.
///
/// This state still cannot acknowledge the Window products or construct an Extension
/// reconstruction proof. Dropping it preserves the committed heads, retires the new source batch,
/// releases the attempt pins and reconstruction cleanup barriers, and fails the transaction closed.
#[doc(hidden)]
#[must_use = "the activated reconstruction batch still requires kernel-ready validation and a later proof transition"]
pub struct ActivatedExtensionWindowPublicationBatch {
    runtime: Rc<RuntimeInner>,
    sources: Option<ActivatedWindowSubscriptionSourceBatch>,
    members: Vec<CommittedExtensionWindowPublicationMember>,
    publications: Vec<WindowPublicationId>,
    cleanup_armed: bool,
}

/// Committed reconstruction products whose render pins were released and whose runtime/UI/source
/// coordinates were revalidated, but whose reconstruction request remains unsealed.
///
/// This typestate does not itself carry a reconstruction acknowledgement or proof. It retains the
/// armed source guard and every cleanup barrier, so dropping it still retires the new sources and
/// fails the pending transaction closed. A consuming transition may revalidate the complete batch,
/// acknowledge every target, and retain the resulting proof until transaction acceptance. Host
/// presentation and further interaction transfer remain unavailable.
#[doc(hidden)]
#[must_use = "kernel-ready reconstruction state still requires a later proof transition"]
pub struct KernelReadyNoProofExtensionWindowPublicationBatch {
    runtime: Rc<RuntimeInner>,
    sources: Option<ActivatedWindowSubscriptionSourceBatch>,
    members: Vec<CommittedExtensionWindowPublicationMember>,
    publications: Vec<WindowPublicationId>,
    cleanup_armed: bool,
}

/// Ledger-owned authority between reconstruction acknowledgement and transaction commit.
///
/// The guard uses a weak runtime reference so storing it inside the runtime ledger cannot create a
/// cycle. It keeps the exact active-source witness, cleanup barriers, and finalization Entity pins
/// armed until a sealed all-Window finalization proof is accepted and the transaction commits.
#[must_use = "retain the finalization guard until the originating transaction commits or fails closed"]
pub(crate) struct ExtensionWindowUiReconstructionFinalizationGuard {
    runtime: Weak<RuntimeInner>,
    sources: Option<ActivatedWindowSubscriptionSourceBatch>,
    members: Vec<CommittedExtensionWindowPublicationMember>,
    preserved: Vec<(ScopeId, WindowPublicationId)>,
    finalization_pins: Option<Vec<PreparedPinBatch>>,
    finalization_validated: bool,
    commit_validated: bool,
    all_windows_bound: bool,
    cleanup_armed: bool,
}

impl ExtensionWindowUiReconstructionFinalizationGuard {
    fn new(
        runtime: &Rc<RuntimeInner>,
        sources: Option<ActivatedWindowSubscriptionSourceBatch>,
        members: Vec<CommittedExtensionWindowPublicationMember>,
        finalization_pins: Vec<PreparedPinBatch>,
    ) -> Self {
        Self {
            runtime: Rc::downgrade(runtime),
            sources,
            members,
            preserved: Vec::new(),
            finalization_pins: Some(finalization_pins),
            finalization_validated: false,
            commit_validated: false,
            all_windows_bound: false,
            cleanup_armed: true,
        }
    }

    fn first_publication(&self) -> WindowPublicationId {
        self.members
            .first()
            .map(|member| member.publication)
            .expect("a reconstruction finalization guard retains at least one Window member")
    }

    pub(crate) fn matches_reconstruction_expectation(
        &self,
        expectation: &super::authority::ExtensionWindowUiReconstructionExpectation,
    ) -> bool {
        !self.members.is_empty()
            && self
                .members
                .iter()
                .all(|member| expectation.matches_admission(&member.admission))
    }

    fn prepare_finalization_expectation(
        &self,
        proof: &ExtensionWindowUiReconstructionProof,
    ) -> Result<ExtensionWindowUiReconstructionFinalizationExpectation, WindowPublicationError>
    {
        let mut replacements = Vec::new();
        replacements
            .try_reserve_exact(self.members.len())
            .map_err(|_| WindowPublicationError::PublicationCapacity {
                publication: self.first_publication(),
            })?;
        replacements.extend(
            self.members
                .iter()
                .map(|member| (member.admission.coordinate(), member.publication)),
        );
        proof.prepare_finalization_expectation(&replacements)
    }

    fn bind_all_window_finalization(
        &mut self,
        runtime: &RuntimeInner,
        finalization: &ExtensionWindowUiReconstructionFinalizationExpectation,
    ) -> Result<(), WindowPublicationError> {
        if self.all_windows_bound || !Weak::ptr_eq(&self.runtime, &runtime.weak_self()) {
            finalization.request_restart();
            return Err(WindowPublicationError::ExtensionWindowUiParticipantMismatch);
        }
        runtime.validate_extension_window_ui_finalization_window_set(finalization)?;
        let preserved = finalization
            .windows()
            .iter()
            .filter_map(|window| {
                (!window.is_retirement_target())
                    .then(|| {
                        window
                            .source_publication()
                            .map(|publication| (window.window_scope(), publication))
                    })
                    .flatten()
            })
            .collect::<Vec<_>>();
        self.preserved
            .try_reserve_exact(preserved.len())
            .map_err(|_| {
                finalization.request_restart();
                WindowPublicationError::PublicationCapacity {
                    publication: self.first_publication(),
                }
            })?;
        let first_publication = self.first_publication();
        let pins = self.finalization_pins.as_mut().ok_or_else(|| {
            finalization.request_restart();
            WindowPublicationError::ExtensionWindowUiReconstructionFailed
        })?;
        pins.try_reserve_exact(preserved.len()).map_err(|_| {
            finalization.request_restart();
            WindowPublicationError::PublicationCapacity {
                publication: first_publication,
            }
        })?;
        let reap_deferral = runtime.defer_owner_reaping_owned(true);
        for (window, publication) in preserved {
            let pin = runtime.pin_preserved_window_publication_finalization_entities(
                finalization,
                window,
                publication,
            )?;
            pins.push(pin);
            self.preserved.push((window, publication));
        }
        drop(reap_deferral);
        self.all_windows_bound = true;
        self.validate_finalization_structure(runtime, finalization)?;
        Ok(())
    }

    pub(crate) fn accept_finalization(
        &mut self,
        runtime: &RuntimeInner,
        reconstruction: &super::authority::ExtensionWindowUiReconstructionExpectation,
        finalization: &ExtensionWindowUiReconstructionFinalizationExpectation,
    ) -> Result<(), WindowPublicationError> {
        if !Weak::ptr_eq(&self.runtime, &runtime.weak_self())
            || self.finalization_validated
            || !finalization.matches_reconstruction(reconstruction)
            || !self.matches_reconstruction_expectation(reconstruction)
            || !self.all_windows_bound
        {
            finalization.request_restart();
            return Err(WindowPublicationError::ExtensionWindowUiParticipantMismatch);
        }
        self.validate_finalization_structure(runtime, finalization)?;
        self.finalization_validated = true;
        Ok(())
    }

    pub(crate) fn prepare_commit(
        &mut self,
        runtime: &RuntimeInner,
        reconstruction: &super::authority::ExtensionWindowUiReconstructionExpectation,
        finalization: &ExtensionWindowUiReconstructionFinalizationExpectation,
    ) -> Result<(), WindowPublicationError> {
        if !self.finalization_validated
            || self.commit_validated
            || !finalization.matches_reconstruction(reconstruction)
        {
            finalization.request_restart();
            return Err(WindowPublicationError::ExtensionWindowUiParticipantMismatch);
        }
        self.validate_finalization_structure(runtime, finalization)?;
        let Some(finalization_pins) = self.finalization_pins.take() else {
            finalization.request_restart();
            return Err(WindowPublicationError::ExtensionWindowUiReconstructionFailed);
        };
        let reaper_succeeded = {
            let reap_deferral = runtime.defer_owner_reaping_owned(true);
            drop(finalization_pins);
            reap_deferral.flush_once_and_release()
        };
        if !reaper_succeeded {
            finalization.request_restart();
            return Err(WindowPublicationError::ExtensionWindowUiReconstructionFailed);
        }
        self.validate_finalization_structure(runtime, finalization)?;
        self.commit_validated = true;
        Ok(())
    }

    fn validate_finalization_structure(
        &self,
        runtime: &RuntimeInner,
        finalization: &ExtensionWindowUiReconstructionFinalizationExpectation,
    ) -> Result<(), WindowPublicationError> {
        runtime.validate_extension_window_ui_finalization_window_set(finalization)?;
        let expected = finalization.windows();
        let target_count = expected
            .iter()
            .filter(|window| window.is_retirement_target())
            .count();
        let preserved_count = expected
            .iter()
            .filter(|window| {
                !window.is_retirement_target() && window.source_publication().is_some()
            })
            .count();
        if target_count != self.members.len()
            || preserved_count != self.preserved.len()
            || self.members.iter().any(|member| {
                let coordinate = member.admission.coordinate();
                !expected.iter().any(|window| {
                    window.is_retirement_target()
                        && window.window_scope() == member.window
                        && window.source_publication() == Some(coordinate.source_publication())
                        && window.replacement_publication() == Some(member.publication)
                })
            })
            || self.preserved.iter().any(|(window, publication)| {
                !expected.iter().any(|candidate| {
                    !candidate.is_retirement_target()
                        && candidate.window_scope() == *window
                        && candidate.source_publication() == Some(*publication)
                        && candidate.replacement_publication().is_none()
                })
            })
        {
            finalization.request_restart();
            return Err(WindowPublicationError::ExtensionWindowUiParticipantMismatch);
        }
        let Some(sources) = self.sources.as_ref() else {
            finalization.request_restart();
            return Err(WindowPublicationError::ExtensionWindowUiReconstructionFailed);
        };
        let reconstruction = finalization.reconstruction_expectation();
        if let Err(publication) =
            sources.validate_exact_active_set_against_expectation(&reconstruction)
        {
            finalization.request_restart();
            return Err(WindowPublicationError::StalePublication { publication });
        }
        for member in &self.members {
            if !member
                .cleanup_barrier
                .as_ref()
                .is_some_and(WindowPublicationCleanupBarrier::ready_for_finalization)
            {
                member.admission.request_restart();
                return Err(WindowPublicationError::ExtensionWindowUiReconstructionFailed);
            }
            runtime
                .validate_committed_window_publication_reconstruction_liveness_against_expectation(
                    &member.admission,
                    &reconstruction,
                    member.window,
                    member.publication,
                )?;
        }
        for (window, publication) in &self.preserved {
            runtime.validate_preserved_window_publication_finalization_liveness(
                finalization,
                *window,
                *publication,
            )?;
        }
        Ok(())
    }

    pub(crate) fn complete_success(mut self) {
        assert!(
            self.finalization_validated
                && self.commit_validated
                && self.finalization_pins.is_none(),
            "a reconstruction guard can commit only after finalization validation"
        );
        if let Some(sources) = self.sources.as_mut() {
            sources.complete_success();
        }
        self.sources.take();
        for member in &mut self.members {
            drop(member.cleanup_barrier.take());
        }
        self.members.clear();
        self.preserved.clear();
        self.cleanup_armed = false;
    }

    pub(crate) fn shutdown(&mut self, runtime: &RuntimeInner) {
        if !self.cleanup_armed {
            return;
        }
        drop(self.finalization_pins.take());
        if let Some(sources) = self.sources.as_mut() {
            sources.retire_without_reap_in(runtime);
        }
        self.sources.take();
        for member in &mut self.members {
            drop(member.cleanup_barrier.take());
        }
        self.members.clear();
        self.preserved.clear();
        self.cleanup_armed = false;
    }

    fn fail_closed_with_runtime(&mut self, runtime: &RuntimeInner) {
        if !self.cleanup_armed {
            return;
        }
        for member in &self.members {
            member.admission.request_restart();
        }
        let reaper_succeeded = {
            let reap_deferral = runtime.defer_owner_reaping_owned(true);
            drop(self.finalization_pins.take());
            if let Some(sources) = self.sources.as_mut() {
                sources.retire_without_reap();
            }
            self.sources.take();
            for member in &mut self.members {
                drop(member.cleanup_barrier.take());
            }
            self.members.clear();
            self.preserved.clear();
            reap_deferral.flush_once_and_release()
        };
        self.cleanup_armed = false;
        if !reaper_succeeded {
            runtime.request_restart(RuntimeRestartReason::UiPlacementWorkFailed);
        }
    }
}

impl Drop for ExtensionWindowUiReconstructionFinalizationGuard {
    fn drop(&mut self) {
        if !self.cleanup_armed {
            return;
        }
        if let Some(runtime) = self.runtime.upgrade() {
            self.fail_closed_with_runtime(&runtime);
        }
    }
}

#[must_use = "accept the reconstruction proof before releasing its finalization authority"]
struct PendingExtensionWindowUiReconstructionAcceptance {
    proof: Option<ExtensionWindowUiReconstructionProof>,
    guard: Option<ExtensionWindowUiReconstructionFinalizationGuard>,
}

impl PendingExtensionWindowUiReconstructionAcceptance {
    fn accept(
        mut self,
        app: &mut Application,
        transaction: &mut ExtensionTransaction,
    ) -> Result<ExtensionWindowUiReconstructionFinalizationRequest, WindowPublicationError> {
        let finalization = self
            .guard
            .as_ref()
            .expect("a pending reconstruction acceptance retains its runtime guard")
            .prepare_finalization_expectation(
                self.proof
                    .as_ref()
                    .expect("a pending reconstruction acceptance retains one proof"),
            )?;
        self.guard
            .as_mut()
            .expect("a pending reconstruction acceptance retains its runtime guard")
            .bind_all_window_finalization(app.runtime(), &finalization)?;
        let proof = self
            .proof
            .take()
            .expect("a pending reconstruction acceptance retains one proof");
        let guard = self
            .guard
            .take()
            .expect("a pending reconstruction acceptance retains its runtime guard");
        app.accept_extension_window_ui_reconstruction_with_finalization(
            transaction,
            proof,
            finalization,
            guard,
        )
        .map_err(|_| WindowPublicationError::ExtensionWindowUiReconstructionFailed)
    }
}

impl Drop for PendingExtensionWindowUiReconstructionAcceptance {
    fn drop(&mut self) {
        // Preserve the exact reconstruction fault before source cleanup can report a generic one.
        drop(self.proof.take());
        drop(self.guard.take());
    }
}

impl KernelReadyNoProofExtensionWindowPublicationBatch {
    #[doc(hidden)]
    pub fn publication_ids(&self) -> &[WindowPublicationId] {
        &self.publications
    }

    /// Revalidate and acknowledge every replacement, then atomically accept the sealed proof in
    /// the originating transaction while the exact source/cleanup guard remains armed.
    #[doc(hidden)]
    pub fn complete_reconstruction(
        self,
        app: &mut Application,
        reconstruction: &mut ExtensionWindowUiReconstructionBatch,
        transaction: &mut ExtensionTransaction,
    ) -> Result<ExtensionWindowUiReconstructionFinalizationRequest, WindowPublicationError> {
        let pending = self.prepare_reconstruction_proof(app, reconstruction)?;
        pending.accept(app, transaction)
    }

    fn prepare_reconstruction_proof(
        mut self,
        app: &Application,
        reconstruction: &mut ExtensionWindowUiReconstructionBatch,
    ) -> Result<PendingExtensionWindowUiReconstructionAcceptance, WindowPublicationError> {
        let first_publication = self
            .publications
            .first()
            .copied()
            .expect("a kernel-ready reconstruction batch retains at least one publication");
        if !Rc::ptr_eq(&self.runtime, app.runtime())
            || !matches!(
                self.runtime.require_user_dispatch_open(),
                Err(crate::restart::RuntimeEntryError::ExtensionClosing)
            )
        {
            self.runtime
                .request_restart(crate::restart::RuntimeRestartReason::UiPlacementWorkFailed);
            return Err(WindowPublicationError::ForeignPublication {
                publication: first_publication,
            });
        }
        if reconstruction.targets().len() != self.members.len()
            || self
                .members
                .iter()
                .any(|member| !reconstruction.admits(&member.admission))
        {
            for member in &self.members {
                member.admission.request_restart();
            }
            return Err(WindowPublicationError::ExtensionWindowUiParticipantMismatch);
        }
        for member in &self.members {
            self.runtime
                .validate_committed_window_publication_reconstruction_admission(
                    &member.admission,
                    member.window,
                    member.publication,
                )?;
        }
        let Some(sources) = self.sources.as_ref() else {
            self.runtime
                .request_restart(crate::restart::RuntimeRestartReason::UiPlacementWorkFailed);
            return Err(WindowPublicationError::ExtensionWindowUiParticipantMismatch);
        };
        if let Err(publication) = sources.validate_exact_active_set() {
            return Err(WindowPublicationError::StalePublication { publication });
        }
        for member in &self.members {
            if !member
                .cleanup_barrier
                .as_ref()
                .is_some_and(WindowPublicationCleanupBarrier::ready_for_no_proof)
            {
                member.admission.request_restart();
                return Err(WindowPublicationError::ExtensionWindowUiReconstructionFailed);
            }
            self.runtime
                .validate_committed_window_publication_reconstruction_liveness_checkpoint(
                    &member.admission,
                    member.window,
                    member.publication,
                )?;
        }

        let finalization_pins = {
            let reap_deferral = self.runtime.defer_owner_reaping_owned(true);
            let mut pins = Vec::new();
            if pins.try_reserve_exact(self.members.len()).is_err() {
                for member in &self.members {
                    member.admission.request_restart();
                }
                drop(reap_deferral);
                return Err(WindowPublicationError::PublicationCapacity {
                    publication: first_publication,
                });
            }
            let pinned = self.members.iter().try_for_each(|member| {
                self.runtime
                    .pin_committed_window_publication_reconstruction_entities(
                        &member.admission,
                        member.window,
                        member.publication,
                    )
                    .map(|batch| pins.push(batch))
            });
            if let Err(error) = pinned {
                drop(pins);
                drop(reap_deferral);
                return Err(error);
            }
            drop(reap_deferral);
            pins
        };

        let Some(sources) = self.sources.as_ref() else {
            self.runtime
                .request_restart(crate::restart::RuntimeRestartReason::UiPlacementWorkFailed);
            return Err(WindowPublicationError::ExtensionWindowUiParticipantMismatch);
        };
        if let Err(publication) = sources.validate_exact_active_set() {
            return Err(WindowPublicationError::StalePublication { publication });
        }
        for member in &self.members {
            if !member
                .cleanup_barrier
                .as_ref()
                .is_some_and(WindowPublicationCleanupBarrier::ready_for_no_proof)
            {
                member.admission.request_restart();
                return Err(WindowPublicationError::ExtensionWindowUiReconstructionFailed);
            }
            self.runtime
                .validate_committed_window_publication_reconstruction_liveness_checkpoint(
                    &member.admission,
                    member.window,
                    member.publication,
                )?;
        }

        self.cleanup_armed = false;
        let runtime = Rc::clone(&self.runtime);
        let sources = self.sources.take();
        let members = std::mem::take(&mut self.members);
        self.publications.clear();
        let mut guard = ExtensionWindowUiReconstructionFinalizationGuard::new(
            &runtime,
            sources,
            members,
            finalization_pins,
        );

        for member in &mut guard.members {
            let coordinate = member.admission.coordinate();
            let Some(barrier) = member.cleanup_barrier.as_ref() else {
                member.admission.request_restart();
                return Err(WindowPublicationError::ExtensionWindowUiParticipantMismatch);
            };
            let Some(target) = barrier.take_reconstruction_target() else {
                member.admission.request_restart();
                return Err(
                    WindowPublicationError::ExtensionWindowUiReconstructionTargetUnavailable {
                        window: coordinate.window(),
                        source_publication: coordinate.source_publication(),
                    },
                );
            };
            let item = target.acknowledge_replacement(member.publication);
            reconstruction.accept(item)?;
        }

        let proof = reconstruction.seal_in_place()?;
        Ok(PendingExtensionWindowUiReconstructionAcceptance {
            proof: Some(proof),
            guard: Some(guard),
        })
    }
}

impl PreparedExtensionWindowPublication {
    pub(super) fn from_parts(parts: PreparedWindowPublicationParts) -> Self {
        assert!(
            parts.cleanup_barrier.is_extension_reconstruction(),
            "an Extension reconstruction candidate retains its linear target"
        );
        Self {
            runtime: parts.runtime,
            id: parts.id,
            window: parts.window,
            attempt_pins: Some(parts.attempt_pins),
            handler_bindings: parts.handler_bindings,
            external_ui_attribution: Some(parts.external_ui_attribution),
            cleanup_barrier: Some(parts.cleanup_barrier),
            active: true,
        }
    }

    pub const fn id(&self) -> WindowPublicationId {
        self.id
    }

    pub const fn window_scope(&self) -> ScopeId {
        self.window
    }

    fn reconstruction_admission(&self) -> ExtensionWindowUiReconstructionAdmission {
        self.cleanup_barrier
            .as_ref()
            .and_then(WindowPublicationCleanupBarrier::reconstruction_admission)
            .expect("a live reconstruction candidate retains its exact admission")
    }

    #[doc(hidden)]
    pub fn handler_bindings(&self) -> &[PreparedWindowHandlerBinding] {
        &self.handler_bindings
    }

    /// Takes the runtime-derived provenance inventory for this exact inactive candidate.
    #[doc(hidden)]
    pub fn take_external_ui_product_attribution(
        &mut self,
    ) -> Result<WindowUiProductAttribution, WindowPublicationError> {
        self.external_ui_attribution.take().ok_or(
            WindowPublicationError::PublicationRetentionFailed {
                publication: self.id,
            },
        )
    }

    /// Registers the sibling UI candidate before either candidate becomes externally reachable.
    #[doc(hidden)]
    pub fn register_external_ui_retention(
        mut self,
    ) -> Result<
        (
            PreparedExtensionWindowPublicationWithUiRetention,
            WindowUiRetention,
        ),
        WindowPublicationError,
    > {
        let attribution = self.take_external_ui_product_attribution()?;
        // SAFETY: the runtime-derived inventory is bound to this exact prepared product. It is
        // deliberately incomplete until the sibling UI owner proves every retained field.
        unsafe { self.register_external_ui_retention_with_attribution(attribution) }
    }

    /// Registers a sibling reconstruction candidate with an audited Extension-origin inventory.
    ///
    /// # Safety
    ///
    /// A complete attribution must describe the exact sibling candidate that will retain the
    /// returned receipt. The caller must move the receipt into that candidate before making either
    /// candidate externally reachable.
    #[doc(hidden)]
    pub unsafe fn register_external_ui_retention_with_attribution(
        self,
        attribution: WindowUiProductAttribution,
    ) -> Result<
        (
            PreparedExtensionWindowPublicationWithUiRetention,
            WindowUiRetention,
        ),
        WindowPublicationError,
    > {
        // SAFETY: this method exposes the exact attribution and transfer obligation to its caller.
        let (registration, retention) = unsafe {
            WindowUiRetentionRegistration::register(
                &self.runtime,
                self.window,
                self.id,
                attribution,
            )
        }?;
        Ok((
            PreparedExtensionWindowPublicationWithUiRetention {
                prepared: Some(self),
                retention: registration,
            },
            retention,
        ))
    }

    /// Registers an inactive reconstruction sibling while owning UI-first failure cleanup.
    ///
    /// # Safety
    ///
    /// The attribution must describe `sibling`, and the returned retention receipt must be moved
    /// into that same sibling before either product becomes externally reachable.
    #[doc(hidden)]
    pub unsafe fn register_external_ui_retention_with_sibling_cleanup<S>(
        self,
        attribution: WindowUiProductAttribution,
        sibling: S,
        cleanup_guard: WindowPublicationSiblingCleanupGuard,
    ) -> Result<
        (
            PreparedExtensionWindowPublicationWithUiRetention,
            WindowUiRetention,
            S,
            WindowPublicationSiblingCleanupGuard,
        ),
        WindowPublicationError,
    > {
        let registration = WindowPublicationSiblingRegistration::new(sibling, self, cleanup_guard);
        if !registration
            .cleanup_guard()
            .matches_prepared_extension(registration.prepared())
        {
            return Err(WindowPublicationError::PublicationCleanupBarrierMismatch {
                publication: registration.prepared().id,
            });
        }
        // SAFETY: this method exposes the exact attribution and transfer obligation to its caller.
        let (retention_registration, retention) = unsafe {
            WindowUiRetentionRegistration::register_with_sibling_cleanup(
                &registration.prepared().runtime,
                registration.prepared().window,
                registration.prepared().id,
                attribution,
                registration.sibling_cell(),
            )
        }?;
        let (prepared, sibling, cleanup_guard) = registration.finish();
        Ok((
            PreparedExtensionWindowPublicationWithUiRetention {
                prepared: Some(prepared),
                retention: retention_registration,
            },
            retention,
            sibling,
            cleanup_guard,
        ))
    }
}

impl std::fmt::Debug for PreparedExtensionWindowPublication {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PreparedExtensionWindowPublication")
            .field("id", &self.id)
            .field("window", &self.window)
            .finish_non_exhaustive()
    }
}

impl Drop for PreparedExtensionWindowPublication {
    fn drop(&mut self) {
        if self.active {
            self.runtime.abort_window_publication(self.id);
            self.active = false;
        }
        drop(self.attempt_pins.take());
        drop(self.cleanup_barrier.take());
    }
}

impl PreparedExtensionWindowPublicationWithUiRetention {
    pub const fn id(&self) -> WindowPublicationId {
        self.prepared
            .as_ref()
            .expect("a live registered reconstruction candidate retains its runtime candidate")
            .id()
    }

    pub(crate) fn window_scope(&self) -> ScopeId {
        self.prepared
            .as_ref()
            .expect("a live registered reconstruction candidate retains its runtime candidate")
            .window_scope()
    }

    pub(crate) fn reconstruction_admission(&self) -> ExtensionWindowUiReconstructionAdmission {
        self.prepared
            .as_ref()
            .expect("a live registered reconstruction candidate retains its runtime candidate")
            .reconstruction_admission()
    }

    pub(crate) fn matches_runtime(&self, runtime: &Rc<RuntimeInner>) -> bool {
        self.prepared
            .as_ref()
            .is_some_and(|prepared| Rc::ptr_eq(&prepared.runtime, runtime))
    }

    pub(crate) fn can_publish_after_batch_admission(&self) -> bool {
        self.prepared.is_some() && self.retention.can_mark_published()
    }

    fn into_committed_member(mut self) -> CommittedExtensionWindowPublicationMember {
        self.retention.mark_published_after_batch_admission();
        let mut prepared = self
            .prepared
            .take()
            .expect("an admitted reconstruction candidate remains live until commit");
        let publication = prepared.id;
        let window = prepared.window;
        let admission = prepared.reconstruction_admission();
        prepared.active = false;
        drop(std::mem::take(&mut prepared.handler_bindings));
        CommittedExtensionWindowPublicationMember {
            publication,
            window,
            admission,
            attempt_pins: prepared.attempt_pins.take(),
            cleanup_barrier: prepared.cleanup_barrier.take(),
        }
    }

    /// Takes the exact request required to release the sibling product while it is still
    /// unpublished.
    #[doc(hidden)]
    pub fn take_unpublished_ui_cleanup_request(
        &mut self,
    ) -> Result<UnpublishedWindowUiCleanupRequest, WindowPublicationError> {
        WindowUiRetentionRegistration::issue_unpublished_cleanup_request(&self.retention)
    }

    /// Accepts proof that the sibling product was destroyed, then aborts the inactive runtime
    /// candidate.
    #[doc(hidden)]
    pub fn abort_after_unpublished_ui_cleanup(
        mut self,
        proof: UnpublishedWindowUiCleanupProof,
    ) -> Result<(), WindowPublicationError> {
        let publication = self.id();
        if !proof.matches_registration(&self.retention) {
            self.retention.fail_isolated();
            return Err(WindowPublicationError::PublicationRetentionFailed { publication });
        }
        let prepared = self
            .prepared
            .take()
            .expect("a live registered reconstruction candidate retains its runtime candidate");
        drop(prepared);
        Ok(())
    }
}

impl PreparedExtensionWindowPublicationBatchAdmission {
    pub(super) fn new(
        runtime: Rc<RuntimeInner>,
        members: Vec<(
            WindowPublicationId,
            ScopeId,
            ExtensionWindowUiReconstructionAdmission,
        )>,
        publications: Vec<WindowPublicationId>,
        subscriptions: PreparedWindowSubscriptionActivationBatch,
    ) -> Self {
        debug_assert_eq!(members.len(), publications.len());
        Self {
            runtime,
            members: members
                .into_iter()
                .map(|(publication, window, admission)| {
                    PreparedExtensionWindowPublicationBatchMember {
                        publication,
                        window,
                        admission,
                    }
                })
                .collect(),
            publications,
            subscriptions,
        }
    }

    /// Reserves the exclusive runtime-store boundary for the validated candidate set.
    ///
    /// # Safety
    ///
    /// Every value in `candidates` must remain live, unchanged, and in the same order until the
    /// returned commit is either consumed by
    /// [`ExtensionWindowPublicationHeadBatchCommit::publish`] or dropped. In particular, the
    /// caller must not issue an unpublished-cleanup request or drop a candidate while the commit
    /// retains the publication store's exclusive borrow.
    pub unsafe fn reserve_head_commit<'runtime>(
        self,
        app: &'runtime Application,
        candidates: &[&PreparedExtensionWindowPublicationWithUiRetention],
    ) -> Result<ExtensionWindowPublicationHeadBatchCommit<'runtime>, WindowPublicationError> {
        let first = self
            .publications
            .first()
            .copied()
            .ok_or(WindowPublicationError::ExtensionWindowUiParticipantMismatch)?;
        if !Rc::ptr_eq(&self.runtime, app.runtime()) {
            return Err(WindowPublicationError::ForeignPublication { publication: first });
        }
        if candidates.len() != self.members.len()
            || candidates
                .iter()
                .zip(&self.members)
                .any(|(candidate, expected)| {
                    candidate.id() != expected.publication
                        || candidate.window_scope() != expected.window
                        || !candidate.matches_runtime(&self.runtime)
                        || !candidate.can_publish_after_batch_admission()
                        || !candidate
                            .reconstruction_admission()
                            .matches(&expected.admission)
                })
        {
            return Err(WindowPublicationError::ExtensionWindowUiParticipantMismatch);
        }
        let mut committed_members = Vec::new();
        committed_members
            .try_reserve_exact(self.members.len())
            .map_err(|_| WindowPublicationError::PublicationCapacity { publication: first })?;
        let mut store = app.runtime().window_publications.borrow_mut();
        let reservation = store
            .reserve_fresh_head_batch(&self.publications)
            .map_err(|error| match error {
                WindowPublicationError::FreshWindowPublicationBatchMismatch => {
                    WindowPublicationError::ExtensionWindowUiParticipantMismatch
                }
                error => error,
            })?;
        Ok(ExtensionWindowPublicationHeadBatchCommit {
            store,
            reservation: Some(reservation),
            admission: self,
            committed_members,
        })
    }
}

impl ExtensionWindowPublicationHeadBatchCommit<'_> {
    /// Publishes the exact candidate set validated when this head reservation was created.
    ///
    /// # Safety
    ///
    /// `candidates` must be the same ordered, otherwise-unmodified values borrowed by
    /// [`PreparedExtensionWindowPublicationBatchAdmission::reserve_head_commit`]. Every matching
    /// sibling UI product must already be present in its pre-reserved external publication map,
    /// and no unpublished-cleanup request may have been issued since validation. The caller must
    /// retain those products until the committed runtime batch reaches its later retirement path.
    pub unsafe fn publish(
        self,
        candidates: Vec<PreparedExtensionWindowPublicationWithUiRetention>,
    ) -> CommittedExtensionWindowPublicationBatch {
        let ExtensionWindowPublicationHeadBatchCommit {
            mut store,
            mut reservation,
            mut admission,
            mut committed_members,
        } = self;
        for candidate in candidates {
            committed_members.push(candidate.into_committed_member());
        }
        store.publish_fresh_head_batch(
            reservation
                .take()
                .expect("a reserved reconstruction batch retains its fresh-head commit"),
        );
        CommittedExtensionWindowPublicationBatch {
            runtime: Rc::clone(&admission.runtime),
            subscriptions: Some(admission.subscriptions),
            members: committed_members,
            publications: std::mem::take(&mut admission.publications),
        }
    }
}

impl CommittedExtensionWindowPublicationBatch {
    pub fn publication_ids(&self) -> &[WindowPublicationId] {
        &self.publications
    }

    #[doc(hidden)]
    pub fn activate_sources(
        mut self,
        app: &mut Application,
    ) -> Result<ActivatedExtensionWindowPublicationBatch, WindowPublicationId> {
        let first_publication = self
            .publications
            .first()
            .copied()
            .expect("a committed reconstruction batch retains at least one publication");
        if !Rc::ptr_eq(&self.runtime, app.runtime()) {
            if let Some(subscriptions) = self.subscriptions.take() {
                subscriptions.abort_prepared_sources(&self.runtime);
            }
            self.runtime
                .request_restart(crate::restart::RuntimeRestartReason::UiPlacementWorkFailed);
            return Err(first_publication);
        }
        for member in &self.members {
            if self
                .runtime
                .validate_committed_window_publication_reconstruction_admission(
                    &member.admission,
                    member.window,
                    member.publication,
                )
                .is_err()
            {
                if let Some(subscriptions) = self.subscriptions.take() {
                    subscriptions.abort_prepared_sources(&self.runtime);
                }
                self.runtime
                    .request_restart(crate::restart::RuntimeRestartReason::UiPlacementWorkFailed);
                return Err(member.publication);
            }
        }
        let Some(subscriptions) = self.subscriptions.take() else {
            self.runtime
                .request_restart(crate::restart::RuntimeRestartReason::UiPlacementWorkFailed);
            return Err(first_publication);
        };
        let activated_sources = subscriptions.activate_after_commit(app)?;
        for member in &self.members {
            if self
                .runtime
                .validate_committed_window_publication_reconstruction_admission(
                    &member.admission,
                    member.window,
                    member.publication,
                )
                .is_err()
            {
                activated_sources.fail_closed();
                return Err(member.publication);
            }
        }
        if let Err(publication) = activated_sources.validate_exact_active_set() {
            activated_sources.fail_closed();
            return Err(publication);
        }
        Ok(ActivatedExtensionWindowPublicationBatch {
            runtime: Rc::clone(&self.runtime),
            sources: Some(activated_sources),
            members: std::mem::take(&mut self.members),
            publications: std::mem::take(&mut self.publications),
            cleanup_armed: true,
        })
    }
}

impl Drop for CommittedExtensionWindowPublicationBatch {
    fn drop(&mut self) {
        if let Some(subscriptions) = self.subscriptions.take() {
            subscriptions.abort_prepared_sources(&self.runtime);
        }
        for member in &mut self.members {
            drop(member.attempt_pins.take());
        }
        for member in &mut self.members {
            drop(member.cleanup_barrier.take());
        }
    }
}

impl ActivatedExtensionWindowPublicationBatch {
    #[doc(hidden)]
    pub fn publication_ids(&self) -> &[WindowPublicationId] {
        &self.publications
    }

    /// Release every render-attempt pin under one owner-reap deferral, run one final reaper, and
    /// revalidate the exact committed/source set plus point-in-time independent Entity/placement
    /// liveness without consuming any reconstruction target or producing durable proof.
    #[doc(hidden)]
    pub fn finish_kernel_ready_no_proof(
        mut self,
        app: &Application,
    ) -> Result<KernelReadyNoProofExtensionWindowPublicationBatch, WindowPublicationId> {
        let first_publication = self
            .publications
            .first()
            .copied()
            .expect("an activated reconstruction batch retains at least one publication");
        let runtime = Rc::clone(&self.runtime);
        if !Rc::ptr_eq(&runtime, app.runtime())
            || !matches!(
                runtime.require_user_dispatch_open(),
                Err(crate::restart::RuntimeEntryError::ExtensionClosing)
            )
        {
            runtime.request_restart(crate::restart::RuntimeRestartReason::UiPlacementWorkFailed);
            return Err(first_publication);
        }
        self.validate_kernel_ready_structure()?;
        let reaper_succeeded = {
            let reap_deferral = runtime.defer_owner_reaping_owned(true);
            for member in &mut self.members {
                drop(member.attempt_pins.take());
            }
            reap_deferral.flush_once_and_release()
        };
        if !reaper_succeeded {
            return Err(first_publication);
        }
        self.validate_kernel_ready_structure()?;
        self.validate_reconstruction_liveness_checkpoint()?;

        // A consuming Rust value still runs Drop after its fields move into the next typestate.
        // Disarm first so that success cannot enter a second, unvalidated owner-reap checkpoint.
        self.cleanup_armed = false;
        let runtime = Rc::clone(&self.runtime);
        let sources = self.sources.take();
        let members = std::mem::take(&mut self.members);
        let publications = std::mem::take(&mut self.publications);
        Ok(KernelReadyNoProofExtensionWindowPublicationBatch {
            runtime,
            sources,
            members,
            publications,
            cleanup_armed: true,
        })
    }

    fn validate_kernel_ready_structure(&self) -> Result<(), WindowPublicationId> {
        for member in &self.members {
            if self
                .runtime
                .validate_committed_window_publication_reconstruction_admission(
                    &member.admission,
                    member.window,
                    member.publication,
                )
                .is_err()
            {
                return Err(member.publication);
            }
        }
        self.sources
            .as_ref()
            .expect("an activated reconstruction batch retains its source guard")
            .validate_exact_active_set()?;
        for member in &self.members {
            if !member
                .cleanup_barrier
                .as_ref()
                .is_some_and(WindowPublicationCleanupBarrier::ready_for_no_proof)
            {
                member.admission.request_restart();
                return Err(member.publication);
            }
        }
        Ok(())
    }

    fn validate_reconstruction_liveness_checkpoint(&self) -> Result<(), WindowPublicationId> {
        for member in &self.members {
            if self
                .runtime
                .validate_committed_window_publication_reconstruction_liveness_checkpoint(
                    &member.admission,
                    member.window,
                    member.publication,
                )
                .is_err()
            {
                return Err(member.publication);
            }
        }
        Ok(())
    }
}

impl Drop for ActivatedExtensionWindowPublicationBatch {
    fn drop(&mut self) {
        if !self.cleanup_armed {
            return;
        }
        fail_closed_activated_reconstruction(&self.runtime, &mut self.sources, &mut self.members);
    }
}

impl Drop for KernelReadyNoProofExtensionWindowPublicationBatch {
    fn drop(&mut self) {
        if !self.cleanup_armed {
            return;
        }
        fail_closed_activated_reconstruction(&self.runtime, &mut self.sources, &mut self.members);
    }
}

fn fail_closed_activated_reconstruction(
    runtime: &Rc<RuntimeInner>,
    sources: &mut Option<ActivatedWindowSubscriptionSourceBatch>,
    members: &mut [CommittedExtensionWindowPublicationMember],
) {
    for member in members.iter() {
        member.admission.request_restart();
    }
    let reaper_succeeded = {
        let reap_deferral = runtime.defer_owner_reaping_owned(true);
        for member in members.iter_mut() {
            drop(member.attempt_pins.take());
        }
        if let Some(sources) = sources.as_mut() {
            sources.retire_without_reap();
        }
        sources.take();
        for member in members.iter_mut() {
            drop(member.cleanup_barrier.take());
        }
        reap_deferral.flush_once_and_release()
    };
    if !reaper_succeeded {
        runtime.request_restart(RuntimeRestartReason::UiPlacementWorkFailed);
    }
}

impl std::fmt::Debug for PreparedExtensionWindowPublicationWithUiRetention {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PreparedExtensionWindowPublicationWithUiRetention")
            .field("id", &self.prepared.as_ref().map(|prepared| prepared.id))
            .finish_non_exhaustive()
    }
}

impl Drop for PreparedExtensionWindowPublicationWithUiRetention {
    fn drop(&mut self) {
        if let Some(prepared) = self.prepared.take() {
            self.retention.fail_isolated();
            drop(prepared);
        }
    }
}

/// A prepared publication whose sibling UI product is already census-visible.
///
/// This state is intentionally separate from [`PreparedWindowPublication`]. Safe publication is
/// available only after the external product has received its linear retention receipt.
#[doc(hidden)]
pub struct PreparedWindowPublicationWithUiRetention<'app, 'authority> {
    prepared: Option<PreparedWindowPublication<'app, 'authority>>,
    retention: Rc<WindowUiRetentionRegistration>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct WindowPublicationSwapNonce(WindowPublicationId);

/// Single-use request identifying the external product that must retire before activation.
#[doc(hidden)]
#[must_use = "the retired external UI product must consume this request"]
pub struct WindowPublicationRetirementRequest {
    runtime: Weak<RuntimeInner>,
    window: ScopeId,
    retired: WindowPublicationId,
    nonce: WindowPublicationSwapNonce,
}

/// Single-use proof that the exact external product required by a committed swap was destroyed.
#[doc(hidden)]
#[must_use = "the committed Window publication swap must consume this retirement proof"]
pub struct WindowPublicationRetirementProof {
    runtime: Weak<RuntimeInner>,
    window: ScopeId,
    retired: WindowPublicationId,
    nonce: WindowPublicationSwapNonce,
}

/// Post-commit state for an externally retained Window publication.
#[doc(hidden)]
#[must_use = "post-commit retirement and source activation must finish or fail closed"]
pub enum WindowPublicationPostCommit<'app> {
    /// No previous external product exists, so source activation is ready.
    Ready(WindowPublicationActivation<'app>),
    /// The previous external product must produce the exact retirement proof first.
    RetirementRequired(WindowPublicationSwap<'app>),
}

impl WindowPublicationRetirementRequest {
    fn new(
        runtime: &Rc<RuntimeInner>,
        window: ScopeId,
        retired: WindowPublicationId,
        publication: WindowPublicationId,
    ) -> Self {
        Self {
            runtime: Rc::downgrade(runtime),
            window,
            retired,
            nonce: WindowPublicationSwapNonce(publication),
        }
    }

    pub(super) fn matches_registration(
        &self,
        runtime: &Weak<RuntimeInner>,
        window: ScopeId,
        publication: WindowPublicationId,
    ) -> bool {
        Weak::ptr_eq(&self.runtime, runtime) && self.window == window && self.retired == publication
    }

    pub(super) fn into_proof(self) -> WindowPublicationRetirementProof {
        WindowPublicationRetirementProof {
            runtime: self.runtime,
            window: self.window,
            retired: self.retired,
            nonce: self.nonce,
        }
    }
}

impl WindowPublicationRetirementProof {
    fn matches(
        &self,
        runtime: &Rc<RuntimeInner>,
        window: ScopeId,
        retired: WindowPublicationId,
        publication: WindowPublicationId,
    ) -> bool {
        self.runtime
            .upgrade()
            .is_some_and(|proof_runtime| Rc::ptr_eq(&proof_runtime, runtime))
            && self.window == window
            && self.retired == retired
            && self.nonce == WindowPublicationSwapNonce(publication)
    }
}

impl std::fmt::Debug for WindowPublicationRetirementRequest {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("WindowPublicationRetirementRequest")
            .field("window", &self.window)
            .field("retired", &self.retired)
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for WindowPublicationRetirementProof {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("WindowPublicationRetirementProof")
            .field("window", &self.window)
            .field("retired", &self.retired)
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for WindowPublicationPostCommit<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Ready(activation) => formatter.debug_tuple("Ready").field(activation).finish(),
            Self::RetirementRequired(swap) => formatter
                .debug_tuple("RetirementRequired")
                .field(swap)
                .finish(),
        }
    }
}

impl WindowPublicationPostCommit<'_> {
    /// Reanchor one exact counted placement route after the Window head has committed.
    ///
    /// A route can move only from the publication retired by this swap to an identical current
    /// placement/Entity member in the committed publication. The route remains unchanged on
    /// rejection. Initial publications have no previous route to reanchor and reject this seam.
    #[doc(hidden)]
    pub fn reanchor_placement_authoring_route<T>(
        &self,
        route: &mut WindowPlacementAuthoringRoute<T>,
    ) -> Result<(), WindowPublicationError> {
        let result = match self {
            Self::Ready(_) => Err(WindowPublicationError::PlacementAuthoringRouteMismatch {
                placement: route.placement_id(),
            }),
            Self::RetirementRequired(swap) => swap.reanchor_placement_authoring_route(route),
        };
        if result.is_err() {
            let runtime = match self {
                Self::Ready(activation) => activation
                    .app
                    .as_deref()
                    .expect("an active Window activation retains Application authority")
                    .runtime(),
                Self::RetirementRequired(swap) => swap
                    .app
                    .as_deref()
                    .expect("an active Window swap retains Application authority")
                    .runtime(),
            };
            runtime.request_restart_no_unwind(RuntimeRestartReason::UiPlacementWorkFailed);
        }
        result
    }
}

impl<'app, 'authority> PreparedWindowPublication<'app, 'authority> {
    pub const fn id(&self) -> WindowPublicationId {
        self.id
    }

    #[doc(hidden)]
    pub fn handler_bindings(&self) -> &[PreparedWindowHandlerBinding] {
        &self.handler_bindings
    }

    /// Exact runtime-issued rebinding for handlers carried from the current head without rerunning
    /// their author placements.
    #[doc(hidden)]
    pub fn handler_binding_replacements(&self) -> &[WindowHandlerBindingReplacement] {
        &self.handler_binding_replacements
    }

    /// Take the runtime-derived provenance inventory for this exact prepared publication.
    ///
    /// The inventory is bound to this Application, Window scope, and publication ID. The UI
    /// product owner may add only its own audited claims before consuming it through the unsafe
    /// registration seam.
    #[doc(hidden)]
    pub fn take_external_ui_product_attribution(
        &mut self,
    ) -> Result<WindowUiProductAttribution, WindowPublicationError> {
        self.external_ui_attribution.take().ok_or(
            WindowPublicationError::PublicationRetentionFailed {
                publication: self.id,
            },
        )
    }

    /// Registers the sibling UI product before it becomes reachable outside the runtime.
    #[doc(hidden)]
    pub fn register_external_ui_retention(
        mut self,
    ) -> Result<
        (
            PreparedWindowPublicationWithUiRetention<'app, 'authority>,
            WindowUiRetention,
        ),
        WindowPublicationError,
    > {
        let attribution = self.take_external_ui_product_attribution()?;
        // SAFETY: the runtime-derived inventory is bound to this exact prepared product. It is
        // deliberately incomplete until the sibling UI owner proves every retained field.
        unsafe { self.register_external_ui_retention_with_attribution(attribution) }
    }

    /// Registers a sibling product with an audited Extension-origin inventory.
    ///
    /// # Safety
    ///
    /// A complete attribution must describe the exact sibling product that will retain the returned
    /// receipt. It cannot have been audited for another product or publication. The caller must move
    /// the receipt into that product before making either product reachable.
    #[doc(hidden)]
    pub unsafe fn register_external_ui_retention_with_attribution(
        self,
        attribution: super::WindowUiProductAttribution,
    ) -> Result<
        (
            PreparedWindowPublicationWithUiRetention<'app, 'authority>,
            WindowUiRetention,
        ),
        WindowPublicationError,
    > {
        let app = self
            .app
            .as_deref()
            .expect("a prepared publication retains its exclusive Application borrow");
        // SAFETY: this method exposes the exact attribution and transfer obligation to its caller.
        let (registration, retention) = unsafe {
            WindowUiRetentionRegistration::register(
                app.runtime(),
                self.window,
                self.id,
                attribution,
            )
        }?;
        Ok((
            PreparedWindowPublicationWithUiRetention {
                prepared: Some(self),
                retention: registration,
            },
            retention,
        ))
    }

    /// Registers an ordinary sibling while owning UI-first failure cleanup.
    ///
    /// # Safety
    ///
    /// The attribution must describe `sibling`, and the returned retention receipt must be moved
    /// into that same sibling before either product becomes externally reachable.
    #[doc(hidden)]
    pub unsafe fn register_external_ui_retention_with_sibling_cleanup<S>(
        self,
        attribution: super::WindowUiProductAttribution,
        sibling: S,
        cleanup_guard: WindowPublicationSiblingCleanupGuard,
    ) -> Result<
        (
            PreparedWindowPublicationWithUiRetention<'app, 'authority>,
            WindowUiRetention,
            S,
            WindowPublicationSiblingCleanupGuard,
        ),
        WindowPublicationError,
    > {
        let registration = WindowPublicationSiblingRegistration::new(sibling, self, cleanup_guard);
        if !registration
            .cleanup_guard()
            .matches_prepared_window(registration.prepared())
        {
            return Err(WindowPublicationError::PublicationCleanupBarrierMismatch {
                publication: registration.prepared().id,
            });
        }
        let prepared = registration.prepared();
        let app = prepared
            .app
            .as_deref()
            .expect("a prepared publication retains its exclusive Application borrow");
        // SAFETY: this method exposes the exact attribution and transfer obligation to its caller.
        let (retention_registration, retention) = unsafe {
            WindowUiRetentionRegistration::register_with_sibling_cleanup(
                app.runtime(),
                prepared.window,
                prepared.id,
                attribution,
                registration.sibling_cell(),
            )
        }?;
        let (prepared, sibling, cleanup_guard) = registration.finish();
        Ok((
            PreparedWindowPublicationWithUiRetention {
                prepared: Some(prepared),
                retention: retention_registration,
            },
            retention,
            sibling,
            cleanup_guard,
        ))
    }

    /// Publishes a runtime-only product that has no sibling code-bearing state.
    ///
    /// # Safety
    ///
    /// No code-bearing value, callback, vtable, drop glue, or code-bearing external UI product
    /// associated with this publication may remain reachable outside the runtime census. A
    /// projection containing only closed IDs and value types may remain external. Use
    /// [`Self::register_external_ui_retention`] whenever a sibling product can retain code-bearing
    /// state.
    #[doc(hidden)]
    pub unsafe fn publish_code_free(self) -> WindowPublicationActivation<'app> {
        self.publish_inner(false).finish_runtime_retirement()
    }

    #[cfg(test)]
    /// # Safety
    ///
    /// No code-bearing sibling product associated with this publication may remain outside the
    /// runtime census.
    pub(crate) unsafe fn publish_code_free_for_test(self) -> WindowPublicationActivation<'app> {
        // SAFETY: fret-runtime has no dependency on fret-ui, and these crate-local tests construct
        // runtime products only; no sibling code-bearing UI product can escape the runtime census.
        unsafe { self.publish_code_free() }
    }

    /// Transfers one runtime-only initial Window candidate into the startup batch protocol.
    ///
    /// # Safety
    ///
    /// No external sibling product or source activator may retain code-bearing state for this
    /// publication. The returned candidate has no independent publish method and must remain
    /// inside one synchronous startup transaction until commit or explicit abort.
    #[cfg_attr(not(test), allow(dead_code))]
    #[allow(clippy::result_large_err)]
    pub(crate) unsafe fn into_initial_window_batch_candidate<R>(
        mut self,
        root: Entity<R>,
        root_placement: InitialWindowRootPlacement,
    ) -> Result<
        (
            PreparedInitialWindowPublication,
            InitialWindowRootReifier<R>,
        ),
        RejectedPreparedInitialWindowPublication<'app, 'authority, R>,
    > {
        let freshness = match self.initial_window_candidate_freshness(&root, &root_placement, false)
        {
            Ok(freshness) => freshness,
            Err(reason) => {
                return Err(RejectedPreparedInitialWindowPublication {
                    reason: Some(reason),
                    prepared: Some(self),
                    root: Some(root),
                    root_placement: Some(root_placement),
                });
            }
        };
        self.active = false;
        let runtime = Rc::clone(
            self.app
                .as_deref()
                .expect("a prepared publication retains its exclusive Application borrow")
                .runtime(),
        );
        self.app.take();
        drop(std::mem::take(&mut self.handler_bindings));
        drop(self.external_ui_attribution.take());
        let reifier = InitialWindowRootReifier::new(&root);
        Ok((
            PreparedInitialWindowPublication {
                runtime,
                id: self.id,
                window: self.window,
                root: Some(root.erase()),
                root_placement: root_placement.placement_id(),
                freshness,
                attempt_pins: self.attempt_pins.take(),
                cleanup_barrier: self.cleanup_barrier.take(),
                external_ui_retention: None,
                external_ui_retention_required: false,
                active: true,
            },
            reifier,
        ))
    }

    fn initial_window_candidate_freshness<R>(
        &self,
        root: &Entity<R>,
        root_placement: &InitialWindowRootPlacement,
        retained_ui: bool,
    ) -> Result<Vec<PreparedPlacementFreshness>, WindowPublicationError> {
        let app = self
            .app
            .as_deref()
            .expect("a prepared publication retains its exclusive Application borrow");
        if !root_placement.matches(app.runtime(), self.window, self.id, root.id()) {
            return Err(WindowPublicationError::InitialRootCommitReceiptMismatch {
                window: self.window,
                publication: self.id,
                entity: root.id(),
            });
        }
        if !retained_ui && self.external_ui_attribution.is_none() {
            return Err(WindowPublicationError::PublicationRetentionFailed {
                publication: self.id,
            });
        }
        let store = app.runtime().window_publications.borrow();
        if retained_ui {
            store.prepared_retained_initial_publication_freshness(
                self.window,
                self.id,
                root.id(),
                root_placement.placement_id(),
            )
        } else {
            store.prepared_initial_publication_freshness(
                self.window,
                self.id,
                root.id(),
                root_placement.placement_id(),
            )
        }
    }

    fn publish_inner(mut self, external_ui: bool) -> WindowPublicationSwap<'app> {
        let app = self
            .app
            .take()
            .expect("a prepared publication retains its exclusive Application borrow");
        let runtime = Rc::clone(app.runtime());
        let retired = runtime.publish_window_publication(self.id);
        self.active = false;
        let attempt_pins = self
            .attempt_pins
            .take()
            .expect("a prepared publication must own its render pins until publish");
        let retirement_request = retired.filter(|_| external_ui).map(|retired| {
            WindowPublicationRetirementRequest::new(&runtime, self.window, retired, self.id)
        });
        WindowPublicationSwap {
            app: Some(app),
            window: self.window,
            publication: self.id,
            retired,
            retirement_request,
            external_retirement_required: external_ui && retired.is_some(),
            retirement_failure_blocker_registered: false,
            attempt_pins: Some(attempt_pins),
            cleanup_barrier: self.cleanup_barrier.take(),
            active: true,
        }
    }
}

impl std::fmt::Debug for PreparedWindowPublication<'_, '_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PreparedWindowPublication")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

impl Drop for PreparedWindowPublication<'_, '_> {
    fn drop(&mut self) {
        if self.active {
            if let Some(app) = self.app.as_deref_mut() {
                app.runtime().abort_window_publication(self.id);
            }
            self.active = false;
        }
        drop(self.attempt_pins.take());
        drop(self.cleanup_barrier.take());
    }
}

#[cfg_attr(not(test), allow(dead_code))]
impl PreparedInitialWindowPublication {
    pub const fn id(&self) -> WindowPublicationId {
        self.id
    }

    pub const fn window_scope(&self) -> ScopeId {
        self.window
    }

    pub fn root(&self) -> &Entity<()> {
        self.root
            .as_ref()
            .expect("an active initial Window candidate retains its root Entity")
    }

    fn validate(&self, runtime: &Rc<RuntimeInner>) -> Result<(), WindowPublicationError> {
        if !Rc::ptr_eq(&self.runtime, runtime) {
            return Err(WindowPublicationError::ForeignPublication {
                publication: self.id,
            });
        }
        let root = self.root();
        root.validate_runtime_affinity(runtime)?;
        if !root.lease_authority_is_exclusive() {
            return Err(WindowPublicationError::InitialRootLeaseEscaped { entity: root.id() });
        }
        if !self.can_publish_after_batch_admission() {
            return Err(WindowPublicationError::PublicationRetentionFailed {
                publication: self.id,
            });
        }
        let store = runtime.window_publications.borrow();
        if self.external_ui_retention_required {
            store.validate_prepared_retained_initial_root_publication(
                self.window,
                self.id,
                root.id(),
                self.root_placement,
            )?;
        } else {
            store.validate_prepared_initial_root_publication(
                self.window,
                self.id,
                root.id(),
                self.root_placement,
            )?;
        }
        drop(store);
        self.validate_freshness(runtime)
    }

    fn validate_freshness(&self, runtime: &Rc<RuntimeInner>) -> Result<(), WindowPublicationError> {
        validate_initial_window_freshness(runtime, self.window, &self.freshness)
    }

    fn into_committed_member(mut self) -> CommittedInitialWindowPublicationMember {
        if let Some(retention) = self.external_ui_retention.take() {
            retention.mark_published_after_batch_admission();
        }
        self.active = false;
        CommittedInitialWindowPublicationMember {
            runtime: Rc::downgrade(&self.runtime),
            publication: self.id,
            window: self.window,
            root: self.root.take(),
            root_placement: self.root_placement,
            freshness: std::mem::take(&mut self.freshness),
            attempt_pins: self.attempt_pins.take(),
            cleanup_barrier: self.cleanup_barrier.take(),
        }
    }

    fn abort_runtime_and_cleanup_without_reap(&mut self) -> Result<bool, ()> {
        if let Some(retention) = self.external_ui_retention.take() {
            retention.fail_isolated();
            drop(retention);
            if let Some(root) = self.root.take() {
                std::mem::forget(root);
            }
            if self.active {
                let aborted = catch_unwind(AssertUnwindSafe(|| {
                    self.runtime.abort_window_publication(self.id)
                }));
                self.active = false;
                if let Err(panic) = aborted {
                    let _ = dispose_panic_payload(panic);
                }
            }
            if let Some(pins) = self.attempt_pins.take() {
                std::mem::forget(pins);
            }
            if let Some(barrier) = self.cleanup_barrier.take() {
                std::mem::forget(barrier);
            }
            return Err(());
        }
        if self.active {
            let aborted = catch_unwind(AssertUnwindSafe(|| {
                self.runtime.abort_window_publication(self.id)
            }));
            if let Err(panic) = aborted {
                let _ = dispose_panic_payload(panic);
                if let Some(pins) = self.attempt_pins.take() {
                    std::mem::forget(pins);
                }
                if let Some(barrier) = self.cleanup_barrier.take() {
                    std::mem::forget(barrier);
                }
                self.active = false;
                return Err(());
            }
            self.active = false;
        }
        let mut clean = true;
        clean &= drop_initial_window_cleanup_field(self.attempt_pins.take());
        clean &= drop_initial_window_cleanup_field(self.cleanup_barrier.take());
        Ok(clean)
    }

    fn fail_closed_without_reap(&mut self) -> Result<bool, ()> {
        if let Some(root) = self.root.take() {
            std::mem::forget(root);
        }
        self.abort_runtime_and_cleanup_without_reap()
    }

    pub(crate) fn abort(mut self) -> Result<Entity<()>, WindowPublicationError> {
        let window = self.window;
        let reaper = self.runtime.defer_owner_reaping_owned(false);
        let clean = match self.abort_runtime_and_cleanup_without_reap() {
            Ok(clean) => clean,
            Err(()) => {
                self.runtime
                    .request_restart_no_unwind(RuntimeRestartReason::UiPlacementWorkFailed);
                if let Some(root) = self.root.take() {
                    std::mem::forget(root);
                }
                reaper.release_without_flush();
                return Err(WindowPublicationError::UiWindowRetirementFailed { window });
            }
        };
        let reaped = reaper.flush_once_and_release();
        if !(clean && reaped) {
            self.runtime
                .request_restart_no_unwind(RuntimeRestartReason::UiPlacementWorkFailed);
            if let Some(root) = self.root.take() {
                std::mem::forget(root);
            }
            return Err(WindowPublicationError::UiWindowRetirementFailed { window });
        }
        Ok(self
            .root
            .take()
            .expect("an active initial Window candidate retains its root Entity"))
    }

    /// Returns whether the registered sibling can cross the allocation-free batch boundary.
    #[doc(hidden)]
    pub fn can_publish_after_batch_admission(&self) -> bool {
        match (
            self.external_ui_retention_required,
            self.external_ui_retention.as_ref(),
        ) {
            (false, None) => true,
            (true, Some(retention)) => retention.can_mark_published(),
            (false, Some(_)) | (true, None) => false,
        }
    }

    /// Issues the exact request required to destroy a registered but unpublished sibling.
    #[doc(hidden)]
    pub(crate) fn take_unpublished_ui_cleanup_request(
        &mut self,
    ) -> Result<UnpublishedWindowUiCleanupRequest, WindowPublicationError> {
        let retention = self.external_ui_retention.as_ref().ok_or(
            WindowPublicationError::PublicationRetentionFailed {
                publication: self.id,
            },
        )?;
        WindowUiRetentionRegistration::issue_unpublished_cleanup_request(retention)
    }

    /// Accepts UI-first cleanup proof before the inactive runtime publication may abort cleanly.
    #[doc(hidden)]
    pub(crate) fn accept_unpublished_ui_cleanup(
        &mut self,
        proof: UnpublishedWindowUiCleanupProof,
    ) -> Result<(), WindowPublicationError> {
        let publication = self.id;
        let retention = self
            .external_ui_retention
            .as_ref()
            .ok_or(WindowPublicationError::PublicationRetentionFailed { publication })?;
        if !proof.matches_registration(retention) {
            retention.fail_isolated();
            return Err(WindowPublicationError::PublicationRetentionFailed { publication });
        }
        drop(self.external_ui_retention.take());
        Ok(())
    }
}

fn validate_initial_window_freshness(
    runtime: &Rc<RuntimeInner>,
    window: ScopeId,
    freshness: &[PreparedPlacementFreshness],
) -> Result<(), WindowPublicationError> {
    for product in freshness {
        if runtime.owner_kind(product.lifetime_owner)? != OwnerKind::ViewPlacement {
            return Err(WindowPublicationError::PlacementLifetimeUnavailable {
                entity: product.owner,
            });
        }
        runtime.validate_origin(runtime.owner_origin(product.lifetime_owner)?)?;
        runtime.entity_origin(product.owner)?;
        if !runtime.entity_is_live(product.owner)
            || runtime.entity_revision(product.owner)? != product.owner_revision
        {
            return Err(WindowPublicationError::EntityRevisionChanged {
                entity: product.owner,
                placement: product.placement,
            });
        }
        for (entity, revision) in &product.entity_dependencies {
            runtime.entity_origin(*entity)?;
            if !runtime.entity_is_live(*entity) || runtime.entity_revision(*entity)? != *revision {
                return Err(WindowPublicationError::EntityRevisionChanged {
                    entity: *entity,
                    placement: product.placement,
                });
            }
        }
        if runtime.window_scope_resolution_stamp(window)? != product.scope_stamp {
            return Err(WindowPublicationError::ScopeResolutionChanged {
                placement: product.placement,
            });
        }
        if product
            .resource_dependencies
            .iter()
            .copied()
            .any(|dependency| {
                runtime
                    .resource_dependency_state(dependency)
                    .map_or(true, |state| state != dependency.state())
            })
        {
            return Err(WindowPublicationError::ResourceDependencyChanged {
                placement: product.placement,
            });
        }
        if product
            .extension_point_dependencies
            .iter()
            .any(|dependency| !runtime.extension_point_dependency_is_current(dependency))
        {
            return Err(WindowPublicationError::ExtensionPointDependencyChanged {
                placement: product.placement,
            });
        }
    }
    Ok(())
}

#[cfg_attr(not(test), allow(dead_code))]
impl<'app, 'authority, R> RejectedPreparedInitialWindowPublication<'app, 'authority, R> {
    pub(crate) fn reason(&self) -> &WindowPublicationError {
        self.reason
            .as_ref()
            .expect("an armed rejected initial Window candidate retains its reason")
    }

    pub(crate) fn into_parts(
        mut self,
    ) -> (
        WindowPublicationError,
        PreparedWindowPublication<'app, 'authority>,
        Entity<R>,
        InitialWindowRootPlacement,
    ) {
        (
            self.reason
                .take()
                .expect("a rejected initial Window candidate reason is consumed once"),
            self.prepared
                .take()
                .expect("a rejected initial Window candidate retains its prepared publication"),
            self.root
                .take()
                .expect("a rejected initial Window candidate retains its root Entity"),
            self.root_placement
                .take()
                .expect("a rejected initial Window candidate retains its root placement"),
        )
    }
}

impl<R> Drop for RejectedPreparedInitialWindowPublication<'_, '_, R> {
    fn drop(&mut self) {
        if let Some(root) = self.root.take() {
            std::mem::forget(root);
        }
        let Some(prepared) = self.prepared.take() else {
            return;
        };
        let runtime = prepared.app.as_deref().map(|app| Rc::clone(app.runtime()));
        if let Some(runtime) = runtime.as_ref() {
            runtime.request_restart_no_unwind(RuntimeRestartReason::UiPlacementWorkFailed);
        }
        let reaper = runtime
            .as_ref()
            .map(|runtime| runtime.defer_owner_reaping_owned(false));
        let clean = if let Err(panic) = catch_unwind(AssertUnwindSafe(|| drop(prepared))) {
            let _ = dispose_panic_payload(panic);
            false
        } else {
            true
        };
        if let (Some(runtime), Some(reaper)) = (runtime, reaper)
            && !(clean && reaper.flush_once_and_release())
        {
            runtime.request_restart_no_unwind(RuntimeRestartReason::UiPlacementWorkFailed);
        }
    }
}

impl Drop for PreparedInitialWindowPublication {
    fn drop(&mut self) {
        if !self.active
            && self.root.is_none()
            && self.attempt_pins.is_none()
            && self.cleanup_barrier.is_none()
        {
            return;
        }
        if self.root.is_some() {
            self.runtime
                .request_restart_no_unwind(RuntimeRestartReason::UiPlacementWorkFailed);
        }
        let reaper = self.runtime.defer_owner_reaping_owned(false);
        let clean = match self.fail_closed_without_reap() {
            Ok(clean) => clean,
            Err(()) => {
                reaper.release_without_flush();
                self.runtime
                    .request_restart_no_unwind(RuntimeRestartReason::UiPlacementWorkFailed);
                return;
            }
        };
        let reaped = reaper.flush_once_and_release();
        if !(clean && reaped) {
            self.runtime
                .request_restart_no_unwind(RuntimeRestartReason::UiPlacementWorkFailed);
        }
    }
}

#[cfg_attr(not(test), allow(dead_code))]
impl PreparedInitialWindowPublicationBatch {
    // Rejection deliberately owns every linear candidate so the caller can recover the exact
    // author roots without allocating another error container on the rejection path.
    #[allow(clippy::result_large_err)]
    #[doc(hidden)]
    pub fn new(
        first: PreparedInitialWindowPublication,
        mut remaining: Vec<PreparedInitialWindowPublication>,
    ) -> Result<Self, RejectedInitialWindowPublicationBatch> {
        let runtime = Rc::clone(&first.runtime);
        let mut members = Vec::with_capacity(remaining.len().saturating_add(1));
        members.push(first);
        members.append(&mut remaining);
        let batch = Self {
            runtime,
            members,
            active: true,
        };
        let duplicate_or_foreign = batch.members.iter().enumerate().any(|(index, member)| {
            !Rc::ptr_eq(&member.runtime, &batch.runtime)
                || batch.members[..index]
                    .iter()
                    .any(|prior| prior.id == member.id || prior.window == member.window)
        });
        if duplicate_or_foreign {
            let mut batch = batch;
            batch.active = false;
            let one_runtime = batch
                .members
                .iter()
                .all(|member| Rc::ptr_eq(&member.runtime, &batch.runtime));
            return Err(RejectedInitialWindowPublicationBatch {
                reason: Some(WindowPublicationError::FreshWindowPublicationBatchMismatch),
                runtime: one_runtime.then(|| Rc::clone(&batch.runtime)),
                members: std::mem::take(&mut batch.members),
            });
        }
        Ok(batch)
    }

    #[doc(hidden)]
    pub fn members(&self) -> &[PreparedInitialWindowPublication] {
        &self.members
    }

    #[doc(hidden)]
    pub fn abort(mut self) -> Result<Vec<Entity<()>>, WindowPublicationError> {
        self.active = false;
        abort_initial_window_members(&self.runtime, std::mem::take(&mut self.members))
    }

    /// Destroys every registered but unpublished sibling before returning all author roots.
    #[doc(hidden)]
    pub fn abort_after_unpublished_ui_cleanup<F>(
        mut self,
        mut cleanup: F,
    ) -> Result<Vec<Entity<()>>, WindowPublicationError>
    where
        F: FnMut(
            WindowPublicationId,
            UnpublishedWindowUiCleanupRequest,
        ) -> Result<UnpublishedWindowUiCleanupProof, WindowPublicationError>,
    {
        for member in &mut self.members {
            if member.external_ui_retention.is_none() {
                continue;
            }
            let publication = member.id;
            let request = member.take_unpublished_ui_cleanup_request()?;
            let proof = cleanup(publication, request)?;
            member.accept_unpublished_ui_cleanup(proof)?;
        }
        self.abort()
    }

    // Rejection deliberately owns every linear candidate so the caller can recover the exact
    // author roots without allocating another error container on the rejection path.
    #[allow(clippy::result_large_err)]
    #[doc(hidden)]
    pub fn reserve_head_commit<'runtime, 'authority>(
        mut self,
        app: &'runtime Application,
        authority: &'authority WindowUiAuthority,
    ) -> Result<
        InitialWindowPublicationHeadBatchCommit<'runtime, 'authority>,
        RejectedInitialWindowPublicationBatch,
    > {
        let mut owner_reap_deferral = None;
        let mut source_admission = None;
        let validation = (|| {
            authority.validate(app)?;
            app.require_user_dispatch_open()?;
            if !Rc::ptr_eq(&self.runtime, app.runtime()) {
                return Err(WindowPublicationError::ForeignPublication {
                    publication: self.members[0].id,
                });
            }
            owner_reap_deferral = Some(app.runtime().defer_owner_reaping_owned(false));
            if !owner_reap_deferral
                .as_ref()
                .expect("initial Window reservation installed its owner-reap deferral")
                .flush()
            {
                return match app.require_user_dispatch_open() {
                    Err(error) => Err(error.into()),
                    Ok(()) => Err(WindowPublicationError::PublicationRetentionFailed {
                        publication: self.members[0].id,
                    }),
                };
            }
            for member in &self.members {
                member.validate(&self.runtime)?;
            }
            let mut source_coordinates = Vec::new();
            source_coordinates
                .try_reserve_exact(self.members.len())
                .map_err(|_| WindowPublicationError::PublicationCapacity {
                    publication: self.members[0].id,
                })?;
            source_coordinates.extend(self.members.iter().map(|member| (member.id, member.window)));
            source_admission = Some(app.admit_initial_window_subscriptions(&source_coordinates)?);
            let mut publications = Vec::new();
            publications
                .try_reserve_exact(self.members.len())
                .map_err(|_| WindowPublicationError::PublicationCapacity {
                    publication: self.members[0].id,
                })?;
            publications.extend(self.members.iter().map(|member| member.id));
            let mut committed_members = Vec::new();
            committed_members
                .try_reserve_exact(self.members.len())
                .map_err(|_| WindowPublicationError::PublicationCapacity {
                    publication: self.members[0].id,
                })?;
            let mut accepted_members = Vec::new();
            accepted_members
                .try_reserve_exact(self.members.len())
                .map_err(|_| WindowPublicationError::PublicationCapacity {
                    publication: self.members[0].id,
                })?;
            let mut store = app.runtime().window_publications.borrow_mut();
            let reservation = store.reserve_fresh_head_batch(&publications)?;
            Ok((store, reservation, committed_members, accepted_members))
        })();
        match validation {
            Ok((store, reservation, committed_members, accepted_members)) => {
                self.active = false;
                Ok(InitialWindowPublicationHeadBatchCommit {
                    runtime: Rc::downgrade(&self.runtime),
                    _authority: authority,
                    store: Some(store),
                    reservation: Some(reservation),
                    source_admission,
                    batch: Some(self),
                    committed_members,
                    accepted_members,
                    owner_reap_deferral,
                    active: true,
                })
            }
            Err(reason) => {
                if let Some(sources) = source_admission.take() {
                    sources.abort();
                }
                if let Some(deferral) = owner_reap_deferral.take() {
                    deferral.release_without_flush();
                }
                self.active = false;
                Err(RejectedInitialWindowPublicationBatch {
                    reason: Some(reason),
                    runtime: Some(Rc::clone(&self.runtime)),
                    members: std::mem::take(&mut self.members),
                })
            }
        }
    }
}

impl Drop for PreparedInitialWindowPublicationBatch {
    fn drop(&mut self) {
        if !self.active || self.members.is_empty() {
            return;
        }
        self.runtime
            .request_restart_no_unwind(RuntimeRestartReason::UiPlacementWorkFailed);
        let reaper = self.runtime.defer_owner_reaping_owned(false);
        let clean = match fail_closed_initial_window_members_without_reap(&mut self.members) {
            Ok(clean) => clean,
            Err(()) => {
                reaper.release_without_flush();
                self.runtime
                    .request_restart_no_unwind(RuntimeRestartReason::UiPlacementWorkFailed);
                self.active = false;
                return;
            }
        };
        let reaped = reaper.flush_once_and_release();
        if !(clean && reaped) {
            self.runtime
                .request_restart_no_unwind(RuntimeRestartReason::UiPlacementWorkFailed);
        }
        self.active = false;
    }
}

#[cfg_attr(not(test), allow(dead_code))]
impl RejectedInitialWindowPublicationBatch {
    #[doc(hidden)]
    pub fn reason(&self) -> &WindowPublicationError {
        self.reason
            .as_ref()
            .expect("an armed rejected initial Window batch retains its reason")
    }

    #[doc(hidden)]
    pub fn abort(
        mut self,
    ) -> Result<(WindowPublicationError, Vec<Entity<()>>), WindowPublicationError> {
        let reason = self
            .reason
            .take()
            .expect("a rejected initial Window batch reason is consumed once");
        let members = std::mem::take(&mut self.members);
        let roots = match self.runtime.take() {
            Some(runtime) => abort_initial_window_members(&runtime, members)?,
            None => abort_foreign_initial_window_members(members)?,
        };
        Ok((reason, roots))
    }

    /// Destroys every registered but unpublished UI sibling before aborting the runtime batch.
    ///
    /// The callback must consume the exact cleanup request by destroying the matching sibling and
    /// return the resulting proof. Runtime-only members are skipped. Any callback error leaves the
    /// remaining batch armed so its `Drop` path fails closed instead of returning roots whose UI
    /// products may still be retained.
    #[doc(hidden)]
    pub fn abort_after_unpublished_ui_cleanup<F>(
        mut self,
        mut cleanup: F,
    ) -> Result<(WindowPublicationError, Vec<Entity<()>>), WindowPublicationError>
    where
        F: FnMut(
            WindowPublicationId,
            UnpublishedWindowUiCleanupRequest,
        ) -> Result<UnpublishedWindowUiCleanupProof, WindowPublicationError>,
    {
        for member in &mut self.members {
            if member.external_ui_retention.is_none() {
                continue;
            }
            let publication = member.id;
            let request = member.take_unpublished_ui_cleanup_request()?;
            let proof = cleanup(publication, request)?;
            member.accept_unpublished_ui_cleanup(proof)?;
        }
        self.abort()
    }
}

impl Drop for RejectedInitialWindowPublicationBatch {
    fn drop(&mut self) {
        if self.members.is_empty() {
            return;
        }
        let Some(runtime) = self.runtime.take() else {
            for member in std::mem::take(&mut self.members) {
                drop(member);
            }
            return;
        };
        runtime.request_restart_no_unwind(RuntimeRestartReason::UiPlacementWorkFailed);
        forget_initial_window_member_roots(&mut self.members);
        let reaper = runtime.defer_owner_reaping_owned(false);
        let clean = match cleanup_initial_window_members_without_reap(&mut self.members) {
            Ok(clean) => clean,
            Err(()) => {
                reaper.release_without_flush();
                runtime.request_restart_no_unwind(RuntimeRestartReason::UiPlacementWorkFailed);
                return;
            }
        };
        let reaped = reaper.flush_once_and_release();
        if !(clean && reaped) {
            runtime.request_restart_no_unwind(RuntimeRestartReason::UiPlacementWorkFailed);
        }
    }
}

#[cfg_attr(not(test), allow(dead_code))]
impl InitialWindowPublicationHeadBatchCommit<'_, '_> {
    #[doc(hidden)]
    pub fn publish_and_accept(mut self) -> InitialWindowPublicationBatchCommitOutcome {
        let batch = self
            .batch
            .as_ref()
            .expect("a reserved initial Window batch remains owned until publish");
        let precommit_validation = (|| {
            batch.runtime.require_user_dispatch_open()?;
            for member in &batch.members {
                let root = member.root();
                if !root.lease_authority_is_exclusive() {
                    return Err(WindowPublicationError::InitialRootLeaseEscaped {
                        entity: root.id(),
                    });
                }
                if !member.can_publish_after_batch_admission() {
                    return Err(WindowPublicationError::PublicationRetentionFailed {
                        publication: member.id,
                    });
                }
                member.validate_freshness(&batch.runtime)?;
            }
            Ok(())
        })();
        if let Err(reason) = precommit_validation {
            drop(self.store.take());
            self.reservation.take();
            if let Some(sources) = self.source_admission.take() {
                sources.abort();
            }
            self.owner_reap_deferral
                .take()
                .expect("a reserved initial Window batch retains one owner-reap deferral")
                .release_without_flush();
            self.active = false;
            let mut batch = self
                .batch
                .take()
                .expect("a rejected initial Window commit retains its complete candidate batch");
            return InitialWindowPublicationBatchCommitOutcome::Rejected(
                RejectedInitialWindowPublicationBatch {
                    reason: Some(reason),
                    runtime: Some(Rc::clone(&batch.runtime)),
                    members: std::mem::take(&mut batch.members),
                },
            );
        }
        let runtime = Rc::clone(
            &self
                .batch
                .as_ref()
                .expect("a validated initial Window commit retains its complete candidate batch")
                .runtime,
        );
        let members = std::mem::take(
            &mut self
                .batch
                .as_mut()
                .expect("a validated initial Window commit retains its complete candidate batch")
                .members,
        );
        for member in members {
            self.committed_members.push(member.into_committed_member());
        }
        self.store
            .as_deref_mut()
            .expect("a reserved initial Window batch retains its exclusive store borrow")
            .publish_fresh_head_batch(
                self.reservation
                    .take()
                    .expect("a reserved initial Window batch retains its fresh-head commit"),
            );
        drop(self.store.take());
        for member in &self.committed_members {
            runtime.finish_window_publication_swap(member.publication, None);
        }
        let cleanup_clean =
            release_committed_initial_window_cleanup_without_reap(&mut self.committed_members);
        let reaped = self
            .owner_reap_deferral
            .take()
            .expect("a reserved initial Window batch retains one owner-reap deferral")
            .flush_once_and_release();
        let validation = cleanup_clean
            && reaped
            && runtime.require_user_dispatch_open().is_ok()
            && self.committed_members.iter().all(|member| {
                let Some(root) = member.root.as_ref() else {
                    return false;
                };
                root.lease_authority_is_exclusive()
                    && validate_initial_window_freshness(&runtime, member.window, &member.freshness)
                        .is_ok()
                    && runtime
                        .window_publications
                        .borrow()
                        .validate_initial_root_publication(
                            member.window,
                            member.publication,
                            root.id(),
                            member.root_placement,
                        )
                        .is_ok()
            });
        if !validation {
            runtime.request_restart_no_unwind(RuntimeRestartReason::UiPlacementWorkFailed);
        }
        for mut member in self.committed_members.drain(..) {
            self.accepted_members
                .push(AcceptedInitialWindowPublication {
                    runtime: Rc::downgrade(&runtime),
                    window: member.window,
                    publication: member.publication,
                    root: Some(
                        member
                            .root
                            .take()
                            .expect("a committed initial Window member retains its root Entity"),
                    ),
                    armed: true,
                });
        }
        drop(self.batch.take());
        self.active = false;
        if validation {
            InitialWindowPublicationBatchCommitOutcome::Accepted(
                AcceptedInitialWindowPublicationBatch {
                    runtime: Rc::clone(&runtime),
                    members: std::mem::take(&mut self.accepted_members),
                    source_admission: self.source_admission.take(),
                    armed: true,
                },
            )
        } else {
            InitialWindowPublicationBatchCommitOutcome::RecoveryRequired(
                CommittedInitialWindowPublicationBatch {
                    runtime: Rc::clone(&runtime),
                    members: std::mem::take(&mut self.accepted_members),
                    source_admission: self.source_admission.take(),
                    armed: true,
                },
            )
        }
    }
}

impl Drop for InitialWindowPublicationHeadBatchCommit<'_, '_> {
    fn drop(&mut self) {
        if !self.active {
            return;
        }
        drop(self.store.take());
        if let Some(sources) = self.source_admission.take() {
            sources.abort();
        }
        if let Some(runtime) = self.runtime.upgrade() {
            runtime.request_restart_no_unwind(RuntimeRestartReason::UiPlacementWorkFailed);
            if let Some(mut batch) = self.batch.take() {
                batch.active = false;
                let _ = fail_closed_initial_window_members_without_reap(&mut batch.members);
            }
            fail_closed_committed_initial_window_members_without_reap(&mut self.committed_members);
            if let Some(reaper) = self.owner_reap_deferral.take() {
                if std::thread::panicking() {
                    reaper.release_without_flush();
                } else {
                    let _ = reaper.flush_once_and_release();
                }
            }
        }
        self.active = false;
    }
}

#[cfg_attr(not(test), allow(dead_code))]
impl CommittedInitialWindowPublicationBatch {
    pub(crate) fn into_members(mut self) -> Vec<AcceptedInitialWindowPublication> {
        self.armed = false;
        if let Some(sources) = self.source_admission.take() {
            sources.abort();
        }
        std::mem::take(&mut self.members)
    }

    pub(crate) fn into_lifecycle_parts(
        mut self,
    ) -> (
        Vec<AcceptedInitialWindowPublication>,
        InitialWindowSourceActivationHandoff,
    ) {
        self.armed = false;
        (
            std::mem::take(&mut self.members),
            InitialWindowSourceActivationHandoff {
                prepared: Some(
                    self.source_admission
                        .take()
                        .expect("a committed initial Window batch retains its admitted sources"),
                ),
            },
        )
    }
}

impl Drop for CommittedInitialWindowPublicationBatch {
    fn drop(&mut self) {
        if self.armed {
            self.runtime
                .request_restart_no_unwind(RuntimeRestartReason::UiPlacementWorkFailed);
        }
    }
}

#[cfg_attr(not(test), allow(dead_code))]
impl AcceptedInitialWindowPublicationBatch {
    pub(crate) fn into_members(mut self) -> Vec<AcceptedInitialWindowPublication> {
        self.armed = false;
        if let Some(sources) = self.source_admission.take() {
            sources.abort();
        }
        std::mem::take(&mut self.members)
    }

    pub(crate) fn into_lifecycle_parts(
        mut self,
    ) -> (
        Vec<AcceptedInitialWindowPublication>,
        InitialWindowSourceActivationHandoff,
    ) {
        self.armed = false;
        (
            std::mem::take(&mut self.members),
            InitialWindowSourceActivationHandoff {
                prepared: Some(
                    self.source_admission
                        .take()
                        .expect("an accepted initial Window batch retains its admitted sources"),
                ),
            },
        )
    }
}

#[cfg_attr(not(test), allow(dead_code))]
impl AcceptedInitialWindowPublication {
    pub(crate) const fn window_scope(&self) -> ScopeId {
        self.window
    }

    pub(crate) fn root_id(&self) -> EntityId {
        self.root
            .as_ref()
            .expect("an accepted initial Window member retains its root Entity")
            .id()
    }

    pub(crate) fn into_parts(mut self) -> (ScopeId, WindowPublicationId, Entity<()>) {
        self.armed = false;
        (
            self.window,
            self.publication,
            self.root
                .take()
                .expect("an accepted initial Window member retains its root Entity"),
        )
    }
}

impl Drop for AcceptedInitialWindowPublication {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        if let Some(runtime) = self.runtime.upgrade() {
            runtime.request_restart_no_unwind(RuntimeRestartReason::UiPlacementWorkFailed);
        }
        if let Some(root) = self.root.take() {
            std::mem::forget(root);
        }
        self.armed = false;
    }
}

impl Drop for AcceptedInitialWindowPublicationBatch {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        self.runtime
            .request_restart_no_unwind(RuntimeRestartReason::UiPlacementWorkFailed);
        self.armed = false;
    }
}

fn abort_initial_window_members(
    runtime: &Rc<RuntimeInner>,
    mut members: Vec<PreparedInitialWindowPublication>,
) -> Result<Vec<Entity<()>>, WindowPublicationError> {
    let first_window = members
        .first()
        .map(|member| member.window)
        .ok_or(WindowPublicationError::FreshWindowPublicationBatchMismatch)?;
    let reaper = runtime.defer_owner_reaping_owned(false);
    let clean = match cleanup_initial_window_members_without_reap(&mut members) {
        Ok(clean) => clean,
        Err(()) => {
            runtime.request_restart_no_unwind(RuntimeRestartReason::UiPlacementWorkFailed);
            forget_initial_window_member_roots(&mut members);
            reaper.release_without_flush();
            return Err(WindowPublicationError::UiWindowRetirementFailed {
                window: first_window,
            });
        }
    };
    let reaped = reaper.flush_once_and_release();
    if !(clean && reaped) {
        runtime.request_restart_no_unwind(RuntimeRestartReason::UiPlacementWorkFailed);
        forget_initial_window_member_roots(&mut members);
        std::mem::forget(members);
        return Err(WindowPublicationError::UiWindowRetirementFailed {
            window: first_window,
        });
    }
    Ok(take_initial_window_member_roots(members))
}

fn abort_foreign_initial_window_members(
    members: Vec<PreparedInitialWindowPublication>,
) -> Result<Vec<Entity<()>>, WindowPublicationError> {
    let mut roots = Vec::with_capacity(members.len());
    for member in members.into_iter().rev() {
        match member.abort() {
            Ok(root) => roots.push(root),
            Err(error) => {
                for root in roots.drain(..) {
                    std::mem::forget(root);
                }
                return Err(error);
            }
        }
    }
    roots.reverse();
    Ok(roots)
}

fn cleanup_initial_window_members_without_reap(
    members: &mut [PreparedInitialWindowPublication],
) -> Result<bool, ()> {
    let mut clean = true;
    let mut failed = false;
    for member in members.iter_mut().rev() {
        match member.abort_runtime_and_cleanup_without_reap() {
            Ok(member_clean) => clean &= member_clean,
            Err(()) => failed = true,
        }
    }
    if failed { Err(()) } else { Ok(clean) }
}

fn forget_initial_window_member_roots(members: &mut [PreparedInitialWindowPublication]) {
    for member in members {
        if let Some(root) = member.root.take() {
            std::mem::forget(root);
        }
    }
}

fn take_initial_window_member_roots(
    mut members: Vec<PreparedInitialWindowPublication>,
) -> Vec<Entity<()>> {
    let mut roots = Vec::with_capacity(members.len());
    for member in &mut members {
        roots.push(
            member
                .root
                .take()
                .expect("a clean initial Window batch abort returns every root Entity"),
        );
    }
    roots
}

fn fail_closed_initial_window_members_without_reap(
    members: &mut [PreparedInitialWindowPublication],
) -> Result<bool, ()> {
    forget_initial_window_member_roots(members);
    cleanup_initial_window_members_without_reap(members)
}

fn drop_initial_window_cleanup_field<T>(value: Option<T>) -> bool {
    match catch_unwind(AssertUnwindSafe(|| drop(value))) {
        Ok(()) => true,
        Err(panic) => {
            let _ = dispose_panic_payload(panic);
            false
        }
    }
}

fn release_committed_initial_window_cleanup_without_reap(
    members: &mut [CommittedInitialWindowPublicationMember],
) -> bool {
    let mut clean = true;
    for member in members.iter_mut() {
        clean &= drop_initial_window_cleanup_field(member.attempt_pins.take());
    }
    for member in members.iter_mut() {
        clean &= drop_initial_window_cleanup_field(member.cleanup_barrier.take());
    }
    clean
}

fn fail_closed_committed_initial_window_members_without_reap(
    members: &mut Vec<CommittedInitialWindowPublicationMember>,
) {
    for member in members.iter_mut() {
        if let Some(root) = member.root.take() {
            std::mem::forget(root);
        }
    }
    let _ = release_committed_initial_window_cleanup_without_reap(members);
    members.clear();
}

impl<'app, 'authority> PreparedWindowPublicationWithUiRetention<'app, 'authority> {
    /// Returns the exact inactive publication owned by this retained sibling.
    #[doc(hidden)]
    pub fn id(&self) -> WindowPublicationId {
        self.prepared
            .as_ref()
            .expect("a registered prepared publication retains its runtime candidate")
            .id()
    }

    /// Returns the exact Window scope owned by this inactive retained sibling.
    #[doc(hidden)]
    pub fn window_scope(&self) -> ScopeId {
        self.prepared
            .as_ref()
            .expect("a registered prepared publication retains its runtime candidate")
            .window
    }

    /// Returns a cloneable fail-closed reporter for this exact sibling coordinate.
    #[doc(hidden)]
    pub fn cleanup_reporter(&self) -> WindowPublicationSiblingCleanupReporter {
        WindowPublicationSiblingCleanupReporter {
            runtime: self
                .prepared
                .as_ref()
                .expect("a registered prepared publication retains its runtime candidate")
                .app
                .as_deref()
                .map_or_else(Weak::new, |app| Rc::downgrade(app.runtime())),
            window: self.window_scope(),
            publication: self.id(),
            frame_scope_fault: None,
        }
    }

    /// Takes the exact request required to release the sibling product while it is unpublished.
    #[doc(hidden)]
    pub fn take_unpublished_ui_cleanup_request(
        &mut self,
    ) -> Result<UnpublishedWindowUiCleanupRequest, WindowPublicationError> {
        WindowUiRetentionRegistration::issue_unpublished_cleanup_request(&self.retention)
    }

    /// Accepts proof that the sibling product was destroyed, then aborts the runtime candidate.
    #[doc(hidden)]
    pub fn abort_after_unpublished_ui_cleanup(
        mut self,
        proof: UnpublishedWindowUiCleanupProof,
    ) -> Result<(), WindowPublicationError> {
        let publication = self.id();
        if !proof.matches_registration(&self.retention) {
            self.retention.fail_isolated();
            return Err(WindowPublicationError::PublicationRetentionFailed { publication });
        }
        let prepared = self
            .prepared
            .take()
            .expect("a registered prepared publication retains its runtime candidate");
        drop(prepared);
        Ok(())
    }

    /// Transfers one census-visible initial Window sibling into the startup batch protocol.
    ///
    /// # Safety
    ///
    /// The exact sibling UI product must already own the matching [`WindowUiRetention`] receipt
    /// and remain unreachable except through the startup transaction. The returned candidate may
    /// cross a head commit only after the complete startup source batch has been admitted.
    #[doc(hidden)]
    #[allow(clippy::result_large_err)]
    pub unsafe fn into_retained_initial_window_batch_candidate<R>(
        mut self,
        root: Entity<R>,
        root_placement: InitialWindowRootPlacement,
    ) -> Result<
        (
            PreparedInitialWindowPublication,
            InitialWindowRootReifier<R>,
        ),
        RejectedPreparedInitialWindowPublicationWithUiRetention<'app, 'authority, R>,
    > {
        if !self.retention.can_mark_published() {
            return Err(RejectedPreparedInitialWindowPublicationWithUiRetention {
                reason: Some(WindowPublicationError::PublicationRetentionFailed {
                    publication: self.id(),
                }),
                prepared: Some(self),
                root: Some(root),
                root_placement: Some(root_placement),
            });
        }
        let prepared = self
            .prepared
            .as_ref()
            .expect("a registered prepared publication retains its runtime candidate");
        let freshness =
            match prepared.initial_window_candidate_freshness(&root, &root_placement, true) {
                Ok(freshness) => freshness,
                Err(reason) => {
                    return Err(RejectedPreparedInitialWindowPublicationWithUiRetention {
                        reason: Some(reason),
                        prepared: Some(self),
                        root: Some(root),
                        root_placement: Some(root_placement),
                    });
                }
            };
        let mut prepared = self
            .prepared
            .take()
            .expect("a registered prepared publication retains its runtime candidate");
        prepared.active = false;
        let runtime = Rc::clone(
            prepared
                .app
                .as_deref()
                .expect("a prepared publication retains its exclusive Application borrow")
                .runtime(),
        );
        prepared.app.take();
        drop(std::mem::take(&mut prepared.handler_bindings));
        drop(prepared.external_ui_attribution.take());
        let reifier = InitialWindowRootReifier::new(&root);
        Ok((
            PreparedInitialWindowPublication {
                runtime,
                id: prepared.id,
                window: prepared.window,
                root: Some(root.erase()),
                root_placement: root_placement.placement_id(),
                freshness,
                attempt_pins: prepared.attempt_pins.take(),
                cleanup_barrier: prepared.cleanup_barrier.take(),
                external_ui_retention: Some(Rc::clone(&self.retention)),
                external_ui_retention_required: true,
                active: true,
            },
            reifier,
        ))
    }

    /// Performs the sole visibility operation after validating the linear retention receipt.
    pub fn publish(mut self) -> Result<WindowPublicationPostCommit<'app>, WindowPublicationError> {
        self.retention.mark_published()?;
        Ok(self
            .prepared
            .take()
            .expect("a registered prepared publication owns its inactive publication")
            .publish_inner(true)
            .into_external_post_commit())
    }
}

impl<'app, 'authority, R>
    RejectedPreparedInitialWindowPublicationWithUiRetention<'app, 'authority, R>
{
    pub fn reason(&self) -> &WindowPublicationError {
        self.reason
            .as_ref()
            .expect("an armed rejected retained initial Window candidate retains its reason")
    }

    pub fn into_parts(
        mut self,
    ) -> (
        WindowPublicationError,
        PreparedWindowPublicationWithUiRetention<'app, 'authority>,
        Entity<R>,
        InitialWindowRootPlacement,
    ) {
        (
            self.reason
                .take()
                .expect("a rejected retained initial Window reason is consumed once"),
            self.prepared
                .take()
                .expect("a rejected retained initial Window retains its runtime candidate"),
            self.root
                .take()
                .expect("a rejected retained initial Window retains its root Entity"),
            self.root_placement
                .take()
                .expect("a rejected retained initial Window retains its root placement"),
        )
    }
}

impl<R> Drop for RejectedPreparedInitialWindowPublicationWithUiRetention<'_, '_, R> {
    fn drop(&mut self) {
        if let Some(root) = self.root.take() {
            std::mem::forget(root);
        }
        drop(self.prepared.take());
    }
}

impl std::fmt::Debug for PreparedWindowPublicationWithUiRetention<'_, '_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PreparedWindowPublicationWithUiRetention")
            .field(
                "id",
                &self.prepared.as_ref().map(PreparedWindowPublication::id),
            )
            .finish_non_exhaustive()
    }
}

impl Drop for PreparedWindowPublicationWithUiRetention<'_, '_> {
    fn drop(&mut self) {
        if let Some(prepared) = self.prepared.take() {
            self.retention.fail_isolated();
            drop(prepared);
        }
    }
}

/// Result of an already-completed Window head swap.
///
/// The exact ordinary cleanup barrier remains owned through retirement and later source
/// activation. This keeps child source cleanup from becoming the last provisional-attempt lease
/// while runtime publication state is borrowed, even though the committed head already makes the
/// Window enrollment permanent.
#[doc(hidden)]
pub struct WindowPublicationSwap<'app> {
    app: Option<&'app mut Application>,
    window: ScopeId,
    publication: WindowPublicationId,
    retired: Option<WindowPublicationId>,
    retirement_request: Option<WindowPublicationRetirementRequest>,
    external_retirement_required: bool,
    retirement_failure_blocker_registered: bool,
    attempt_pins: Option<PreparedPinBatch>,
    cleanup_barrier: Option<WindowPublicationCleanupBarrier>,
    active: bool,
}

/// A committed Window publication whose old products are fully retired and may activate sources.
///
/// Retaining the cleanup barrier until activation settles gives post-commit source teardown one
/// outer linear owner. The barrier cannot roll back the committed head or Window enrollment.
#[doc(hidden)]
#[must_use = "the committed Window publication must activate or fail closed"]
pub struct WindowPublicationActivation<'app> {
    app: Option<&'app mut Application>,
    #[cfg(test)]
    window: ScopeId,
    publication: WindowPublicationId,
    attempt_pins: Option<PreparedPinBatch>,
    cleanup_barrier: Option<WindowPublicationCleanupBarrier>,
    active: bool,
}

/// Move-only proof minted by the initial Window root-lowering boundary.
///
/// Ordinary placement creation cannot produce this value. It binds the lifecycle root Entity to
/// one exact root View occurrence before the first Window publication is prepared.
#[doc(hidden)]
#[must_use = "an initial Window root placement must commit or be abandoned with its draft"]
pub struct InitialWindowRootPlacement {
    runtime: Weak<RuntimeInner>,
    window: ScopeId,
    publication: WindowPublicationId,
    root: EntityId,
    placement: ViewPlacementId,
}

impl InitialWindowRootPlacement {
    pub(crate) fn new(
        runtime: &Rc<RuntimeInner>,
        window: ScopeId,
        publication: WindowPublicationId,
        root: EntityId,
        placement: ViewPlacementId,
    ) -> Self {
        Self {
            runtime: Rc::downgrade(runtime),
            window,
            publication,
            root,
            placement,
        }
    }

    fn matches(
        &self,
        runtime: &Rc<RuntimeInner>,
        window: ScopeId,
        publication: WindowPublicationId,
        root: EntityId,
    ) -> bool {
        self.window == window
            && self.publication == publication
            && self.root == root
            && self
                .runtime
                .upgrade()
                .is_some_and(|candidate| Rc::ptr_eq(&candidate, runtime))
    }

    pub(crate) const fn placement_id(&self) -> ViewPlacementId {
        self.placement
    }
}

/// Linear proof that one exact initial root placement committed as the first Window publication.
#[doc(hidden)]
#[must_use = "the committed initial Window publication must be accepted by its lifecycle"]
#[cfg(test)]
pub struct InitialWindowPublicationCommitReceipt {
    runtime: Weak<RuntimeInner>,
    window: ScopeId,
    publication: WindowPublicationId,
    root: EntityId,
    root_placement: ViewPlacementId,
    armed: bool,
}

#[cfg(test)]
impl InitialWindowPublicationCommitReceipt {
    pub(crate) fn matches(
        &self,
        runtime: &Rc<RuntimeInner>,
        window: ScopeId,
        publication: WindowPublicationId,
        root: EntityId,
    ) -> bool {
        self.armed
            && self.window == window
            && self.publication == publication
            && self.root == root
            && self
                .runtime
                .upgrade()
                .is_some_and(|candidate| Rc::ptr_eq(&candidate, runtime))
    }

    pub(crate) const fn publication(&self) -> WindowPublicationId {
        self.publication
    }

    pub(crate) const fn root_placement(&self) -> ViewPlacementId {
        self.root_placement
    }

    pub(crate) fn disarm(mut self) -> WindowPublicationId {
        self.armed = false;
        self.publication
    }
}

#[cfg(test)]
impl Drop for InitialWindowPublicationCommitReceipt {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        if let Some(runtime) = self.runtime.upgrade() {
            runtime.request_restart_no_unwind(RuntimeRestartReason::UiPlacementWorkFailed);
        }
        self.armed = false;
    }
}

impl std::fmt::Debug for WindowPublicationSwap<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("WindowPublicationSwap")
            .field("window", &self.window)
            .field("publication", &self.publication)
            .field("retired", &self.retired)
            .finish_non_exhaustive()
    }
}

impl Drop for WindowPublicationSwap<'_> {
    fn drop(&mut self) {
        if self.active {
            let runtime = Rc::clone(
                self.app
                    .as_deref()
                    .expect("an active Window publication swap retains Application authority")
                    .runtime(),
            );
            if self.external_retirement_required
                && let Some(retired) = self.retired
            {
                if self.retirement_failure_blocker_registered {
                    runtime.fence_window_ui_retirement(self.window, retired);
                } else {
                    runtime.fail_missing_window_ui_retention(self.window, retired);
                    self.retirement_failure_blocker_registered = true;
                }
            }
            runtime.abandon_window_subscription_activation(self.publication);
            runtime.finish_window_publication_swap(self.publication, self.retired);
            self.active = false;
        }
        drop(self.attempt_pins.take());
        drop(self.cleanup_barrier.take());
    }
}

impl<'app> WindowPublicationSwap<'app> {
    pub const fn publication_id(&self) -> WindowPublicationId {
        self.publication
    }

    pub fn retired_publication_id(&self) -> WindowPublicationId {
        self.retired
            .expect("a public Window publication swap always retires one external product")
    }

    fn reanchor_placement_authoring_route<T>(
        &self,
        route: &mut WindowPlacementAuthoringRoute<T>,
    ) -> Result<(), WindowPublicationError> {
        let app = self
            .app
            .as_deref()
            .expect("an active Window publication swap retains Application authority");
        route.reanchor_after_committed_swap(
            app.runtime(),
            self.window,
            self.retired_publication_id(),
            self.publication,
        )
    }

    /// Takes the exact request that the retired external product must consume after destruction.
    #[doc(hidden)]
    pub fn take_retirement_request(&mut self) -> WindowPublicationRetirementRequest {
        self.retirement_request
            .take()
            .expect("a Window publication retirement request can be taken exactly once")
    }

    /// Fails closed when the sibling UI store lost the product named by the retired runtime head.
    ///
    /// The new head stays committed. Dropping this swap aborts every unstarted source and completes
    /// internal retirement without executing source activators.
    #[doc(hidden)]
    pub fn fail_missing_external_ui_retirement(mut self) {
        let retired = self
            .retired
            .expect("missing external retirement requires one retired publication");
        self.app
            .as_deref()
            .expect("an active Window publication swap retains Application authority")
            .runtime()
            .fail_missing_window_ui_retention(self.window, retired);
        self.retirement_failure_blocker_registered = true;
    }

    /// Consumes the exact old-product proof and retires runtime products before source activation.
    #[doc(hidden)]
    pub fn accept_retirement(
        mut self,
        proof: WindowPublicationRetirementProof,
    ) -> Result<WindowPublicationActivation<'app>, WindowPublicationError> {
        let retired = self.retired_publication_id();
        let runtime = self
            .app
            .as_deref()
            .expect("an active Window publication swap retains Application authority")
            .runtime();
        if !proof.matches(runtime, self.window, retired, self.publication) {
            runtime.fail_missing_window_ui_retention(self.window, retired);
            self.retirement_failure_blocker_registered = true;
            return Err(WindowPublicationError::PublicationRetirementProofMismatch {
                publication: retired,
            });
        }
        Ok(self.finish_runtime_retirement())
    }

    fn into_external_post_commit(self) -> WindowPublicationPostCommit<'app> {
        if self.retired.is_some() {
            WindowPublicationPostCommit::RetirementRequired(self)
        } else {
            WindowPublicationPostCommit::Ready(self.finish_runtime_retirement())
        }
    }

    fn finish_runtime_retirement(mut self) -> WindowPublicationActivation<'app> {
        let runtime = Rc::clone(
            self.app
                .as_deref()
                .expect("an active Window publication swap retains Application authority")
                .runtime(),
        );
        runtime.finish_window_publication_swap(self.publication, self.retired);
        self.active = false;
        self.external_retirement_required = false;
        WindowPublicationActivation {
            app: self.app.take(),
            #[cfg(test)]
            window: self.window,
            publication: self.publication,
            attempt_pins: self.attempt_pins.take(),
            cleanup_barrier: self.cleanup_barrier.take(),
            active: true,
        }
    }
}

impl std::fmt::Debug for WindowPublicationActivation<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("WindowPublicationActivation")
            .field("publication", &self.publication)
            .finish_non_exhaustive()
    }
}

impl Drop for WindowPublicationActivation<'_> {
    fn drop(&mut self) {
        if self.active {
            self.app
                .as_deref()
                .expect("an active Window publication activation retains Application authority")
                .runtime()
                .abandon_window_subscription_activation(self.publication);
            self.active = false;
        }
        drop(self.attempt_pins.take());
        drop(self.cleanup_barrier.take());
    }
}

impl WindowPublicationActivation<'_> {
    pub const fn publication_id(&self) -> WindowPublicationId {
        self.publication
    }

    /// Finish post-commit source activation after old-product retirement.
    ///
    /// The Window head has already changed. A restart outcome never means the old head was
    /// restored.
    #[doc(hidden)]
    pub fn complete(self) -> WindowSubscriptionActivationOutcome {
        let (dispatcher, spawner) = self
            .app
            .as_deref()
            .expect("an active Window publication activation retains Application authority")
            .execution_ports()
            .unzip();
        self.complete_with_optional_execution(dispatcher, spawner.as_deref())
    }

    /// Finish one initial root activation and issue the only commit receipt accepted by the
    /// runtime-owned application lifecycle.
    #[cfg(test)]
    pub fn complete_initial_root<R>(
        mut self,
        root: &Entity<R>,
        root_placement: InitialWindowRootPlacement,
    ) -> Result<
        (
            InitialWindowPublicationCommitReceipt,
            WindowSubscriptionActivationOutcome,
        ),
        WindowPublicationError,
    > {
        let app = self
            .app
            .as_deref_mut()
            .expect("an active Window publication activation retains Application authority");
        if !root_placement.matches(app.runtime(), self.window, self.publication, root.id()) {
            return Err(WindowPublicationError::InitialRootCommitReceiptMismatch {
                window: self.window,
                publication: self.publication,
                entity: root.id(),
            });
        }
        let root_placement = root_placement.placement_id();
        app.runtime()
            .window_publications
            .borrow()
            .validate_initial_root_publication(
                self.window,
                self.publication,
                root.id(),
                root_placement,
            )?;
        let receipt = InitialWindowPublicationCommitReceipt {
            runtime: Rc::downgrade(app.runtime()),
            window: self.window,
            publication: self.publication,
            root: root.id(),
            root_placement,
            armed: true,
        };
        let (dispatcher, spawner) = app.execution_ports().unzip();
        let outcome = app.activate_window_subscription_sources(
            self.publication,
            dispatcher,
            spawner.as_deref(),
        );
        self.active = false;
        Ok((receipt, outcome))
    }

    #[cfg(test)]
    pub(crate) fn complete_with_spawner(
        self,
        spawner: &dyn FutureSpawner,
    ) -> WindowSubscriptionActivationOutcome {
        let dispatcher = self
            .app
            .as_deref()
            .expect("an active Window publication activation retains Application authority")
            .execution_ports()
            .map(|(dispatcher, _)| dispatcher);
        self.complete_with_optional_execution(dispatcher, Some(spawner))
    }

    fn complete_with_optional_execution(
        mut self,
        dispatcher: Option<DispatcherHandle>,
        spawner: Option<&dyn FutureSpawner>,
    ) -> WindowSubscriptionActivationOutcome {
        let outcome = self
            .app
            .as_deref_mut()
            .expect("an active Window publication activation retains Application authority")
            .activate_window_subscription_sources(self.publication, dispatcher, spawner);
        self.active = false;
        outcome
    }
}

#[cfg(test)]
mod retirement_proof_tests {
    use crate::census::CodeCarrierKind;
    use crate::owner::{OwnerError, OwnerKind, OwnerState};
    use crate::resource::ScopeKey;
    use crate::restart::{RuntimeEntryError, RuntimeRestartReason};

    use super::*;

    #[test]
    fn proof_binds_runtime_window_retired_publication_and_swap_nonce() {
        let mut app = Application::new();
        let authority = app.acquire_window_ui_authority().unwrap();
        let window = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_7001),
                "retirement proof coordinates",
                None,
            )
            .unwrap();
        let other_window = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_7002),
                "other retirement proof window",
                None,
            )
            .unwrap();
        let retired = app
            .begin_window_publication(&authority, window)
            .unwrap()
            .id();
        let publication = app
            .begin_window_publication(&authority, window)
            .unwrap()
            .id();
        let other_publication = app
            .begin_window_publication(&authority, window)
            .unwrap()
            .id();
        let proof =
            WindowPublicationRetirementRequest::new(app.runtime(), window, retired, publication)
                .into_proof();

        assert!(proof.matches(app.runtime(), window, retired, publication));
        assert!(!proof.matches(app.runtime(), other_window, retired, publication));
        assert!(!proof.matches(app.runtime(), window, publication, publication));
        assert!(!proof.matches(app.runtime(), window, retired, other_publication));

        let other_app = Application::new();
        assert!(!proof.matches(other_app.runtime(), window, retired, publication));
    }

    #[test]
    fn placement_authoring_route_is_counted_and_requires_exact_attempt() {
        let mut app = Application::new();
        let origin = app.origin();
        let authority = app.acquire_window_ui_authority().unwrap();
        let window = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_7010),
                "placement authoring route",
                None,
            )
            .unwrap();
        let draft = app.begin_window_publication(&authority, window).unwrap();
        let mut frame = app.begin_window_publication_frame_scope();
        app.bind_window_publication_frame_scope(&authority, &draft, &mut frame)
            .unwrap();
        let entity = app.new_entity(7_u32).unwrap();
        let placement = app.create_view_placement(&draft, entity.id()).unwrap();
        let attempt = app.begin_view_render(&draft, placement).unwrap();
        let placement_origin = {
            let owner = app
                .runtime()
                .window_publications
                .borrow()
                .placement_owner(placement)
                .unwrap();
            app.owner_origin(owner).unwrap()
        };

        let mut route = attempt.bind_authoring_route(11_u32).unwrap();
        drop(attempt);
        assert_eq!(app.census().count(origin, CodeCarrierKind::CodeRegistry), 1);
        assert_eq!(
            app.census()
                .count(placement_origin, CodeCarrierKind::CodeRegistry),
            0
        );
        assert_eq!(route.window_scope(), window);
        assert_eq!(route.anchor_publication(), draft.id());
        assert_eq!(route.placement_id(), placement);
        assert_eq!(route.entity_id(), entity.id());

        let other_entity = app.new_entity(9_u32).unwrap();
        let other_placement = app
            .create_view_placement(&draft, other_entity.id())
            .unwrap();
        let wrong_attempt_called = Cell::new(false);
        let error = route
            .with_render_attempt(
                app.begin_view_render(&draft, other_placement).unwrap(),
                |_value, _attempt| wrong_attempt_called.set(true),
            )
            .unwrap_err();
        assert!(matches!(
            error,
            WindowPublicationError::PlacementAuthoringRouteMismatch { placement: rejected }
                if rejected == placement
        ));
        assert!(!wrong_attempt_called.get());

        let result = route
            .with_render_attempt(
                app.begin_view_render(&draft, placement).unwrap(),
                |value, _attempt| {
                    *value += 1;
                    *value
                },
            )
            .unwrap();
        assert_eq!(result, 12);
        assert_eq!(
            app.census().count(origin, CodeCarrierKind::ActiveExecution),
            0
        );
        assert_eq!(app.census().count(origin, CodeCarrierKind::CodeRegistry), 1);

        let closed_attempt = app.begin_view_render(&draft, placement).unwrap();
        drop(route);
        assert_eq!(app.census().count(origin, CodeCarrierKind::CodeRegistry), 0);
        drop(draft);
        let rejected = match closed_attempt.bind_authoring_route(17_u32) {
            Ok(_) => panic!("a closed publication must return the unbound authoring value"),
            Err(rejected) => rejected,
        };
        let (_error, value) = rejected.into_parts();
        assert_eq!(value, 17);
        drop(closed_attempt);
        frame.finish().unwrap();
        drop(entity);
        drop(other_entity);
        assert_eq!(
            app.census().count(origin, CodeCarrierKind::ActiveExecution),
            0
        );
        app.close_window_scope(window).unwrap();
        drop(authority);
    }

    #[test]
    fn committed_swap_reanchors_only_the_exact_current_placement_route() {
        let mut app = Application::new();
        let authority = app.acquire_window_ui_authority().unwrap();
        let window = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_7012),
                "placement authoring route reanchor",
                None,
            )
            .unwrap();
        let entity = app.new_entity(7_u32).unwrap();

        let source_draft = app.begin_window_publication(&authority, window).unwrap();
        let source_publication = source_draft.id();
        let placement = app
            .create_view_placement(&source_draft, entity.id())
            .unwrap();
        let source_attempt = app.begin_view_render(&source_draft, placement).unwrap();
        let mut route = source_attempt.bind_authoring_route(11_u32).unwrap();
        let source = app
            .prepare_window_publication_with_handlers_and_subscriptions(
                &authority,
                source_draft,
                vec![source_attempt.seal()],
                Vec::new(),
                Vec::new(),
            )
            .unwrap();
        let source = unsafe { source.publish_code_free_for_test() };
        assert_eq!(
            source.complete(),
            WindowSubscriptionActivationOutcome::Activated
        );
        assert_eq!(route.anchor_publication(), source_publication);

        {
            let invalidations = crate::lifecycle::LifecycleWindowInvalidationBatch::for_test(
                source_publication,
                vec![placement],
            );
            let target_draft = app.begin_window_publication(&authority, window).unwrap();
            let target_publication = target_draft.id();
            let target_attempt = app.begin_view_render(&target_draft, placement).unwrap();
            let placement_plan = app
                .plan_window_publication_placements(
                    &authority,
                    &target_draft,
                    &invalidations,
                    Vec::new(),
                    Vec::new(),
                )
                .unwrap();
            let target = app
                .prepare_window_publication_with_placement_plan(
                    &authority,
                    target_draft,
                    vec![target_attempt.seal()],
                    Vec::new(),
                    Vec::new(),
                    placement_plan,
                )
                .unwrap();
            let post_commit = target.publish_inner(false).into_external_post_commit();

            post_commit
                .reanchor_placement_authoring_route(&mut route)
                .unwrap();
            assert_eq!(route.anchor_publication(), target_publication);

            let activation = match post_commit {
                WindowPublicationPostCommit::RetirementRequired(swap) => {
                    swap.finish_runtime_retirement()
                }
                WindowPublicationPostCommit::Ready(_) => {
                    panic!("a replacement publication must retain its retired source")
                }
            };
            assert_eq!(
                activation.complete(),
                WindowSubscriptionActivationOutcome::Activated
            );
        }

        drop(route);
        drop(entity);
        app.shutdown_ui_managed_window_scopes(&authority, &[window])
            .unwrap();
        drop(authority);
    }

    #[test]
    fn rejected_committed_route_reanchor_preserves_the_route_and_requests_restart() {
        let mut app = Application::new();
        let authority = app.acquire_window_ui_authority().unwrap();
        let window = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_7013),
                "rejected placement authoring route reanchor",
                None,
            )
            .unwrap();
        let entity = app.new_entity(7_u32).unwrap();

        let source_draft = app.begin_window_publication(&authority, window).unwrap();
        let placement = app
            .create_view_placement(&source_draft, entity.id())
            .unwrap();
        let source_attempt = app.begin_view_render(&source_draft, placement).unwrap();
        let mut route = source_attempt.bind_authoring_route(11_u32).unwrap();
        let source = app
            .prepare_window_publication_with_handlers_and_subscriptions(
                &authority,
                source_draft,
                vec![source_attempt.seal()],
                Vec::new(),
                Vec::new(),
            )
            .unwrap();
        let source = unsafe { source.publish_code_free_for_test() };
        let source_publication = source.publication_id();
        assert_eq!(
            source.complete(),
            WindowSubscriptionActivationOutcome::Activated
        );

        {
            let invalidations = crate::lifecycle::LifecycleWindowInvalidationBatch::for_test(
                source_publication,
                vec![placement],
            );
            let target_draft = app.begin_window_publication(&authority, window).unwrap();
            let target_publication = target_draft.id();
            let target_attempt = app.begin_view_render(&target_draft, placement).unwrap();
            let placement_plan = app
                .plan_window_publication_placements(
                    &authority,
                    &target_draft,
                    &invalidations,
                    Vec::new(),
                    Vec::new(),
                )
                .unwrap();
            let target = app
                .prepare_window_publication_with_placement_plan(
                    &authority,
                    target_draft,
                    vec![target_attempt.seal()],
                    Vec::new(),
                    Vec::new(),
                    placement_plan,
                )
                .unwrap();
            let post_commit = target.publish_inner(false).into_external_post_commit();
            post_commit
                .reanchor_placement_authoring_route(&mut route)
                .unwrap();

            let error = post_commit
                .reanchor_placement_authoring_route(&mut route)
                .unwrap_err();
            assert!(matches!(
                error,
                WindowPublicationError::PlacementAuthoringRouteMismatch {
                    placement: rejected
                } if rejected == placement
            ));
            assert_eq!(route.anchor_publication(), target_publication);

            let activation = match post_commit {
                WindowPublicationPostCommit::RetirementRequired(swap) => {
                    swap.finish_runtime_retirement()
                }
                WindowPublicationPostCommit::Ready(_) => {
                    panic!("a replacement publication must retain its retired source")
                }
            };
            assert_eq!(
                activation.complete(),
                WindowSubscriptionActivationOutcome::RestartRequired
            );
        }
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::UiPlacementWorkFailed)
        );

        drop(route);
        drop(entity);
        app.shutdown_ui_managed_window_scopes(&authority, &[window])
            .unwrap();
        drop(authority);
    }

    #[test]
    fn placement_authoring_route_registration_panic_forgets_unowned_author_value() {
        struct DropProbe(Rc<Cell<usize>>);

        impl Drop for DropProbe {
            fn drop(&mut self) {
                self.0.set(self.0.get().saturating_add(1));
            }
        }

        let mut app = Application::new();
        let authority = app.acquire_window_ui_authority().unwrap();
        let window = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_7011),
                "placement authoring registration panic",
                None,
            )
            .unwrap();
        let draft = app.begin_window_publication(&authority, window).unwrap();
        let mut frame = app.begin_window_publication_frame_scope();
        app.bind_window_publication_frame_scope(&authority, &draft, &mut frame)
            .unwrap();
        let entity = app.new_entity(7_u32).unwrap();
        let placement = app.create_view_placement(&draft, entity.id()).unwrap();
        let attempt = app.begin_view_render(&draft, placement).unwrap();
        let drops = Rc::new(Cell::new(0));
        let runtime = Rc::clone(app.runtime());

        let panic = catch_unwind(AssertUnwindSafe(|| {
            runtime.with_census_borrowed_for_test(|| {
                let _ = attempt.bind_authoring_route(DropProbe(Rc::clone(&drops)));
            });
        }));

        assert!(panic.is_err());
        assert_eq!(drops.get(), 0);
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::UiPlacementWorkFailed)
        );
        drop(attempt);
        drop(draft);
        drop(frame);
        drop(entity);
        drop(authority);
    }

    #[test]
    fn sibling_cleanup_guard_rejects_a_foreign_frame_scope_without_consuming_it() {
        let app_a = Application::new();
        let origin_a = app_a.origin();
        let mut frame_scope = app_a.begin_frame_code_scope(
            "foreign frame-code scope",
            RuntimeRestartReason::UiPlacementWorkFailed,
        );
        assert_eq!(
            app_a.census().count(origin_a, CodeCarrierKind::FrameLocal),
            1
        );

        let mut app_b = Application::new();
        let authority = app_b.acquire_window_ui_authority().unwrap();
        let window = app_b
            .create_window_scope(
                ScopeKey::from_u128(0x3444_7003),
                "foreign frame-code cleanup scope",
                None,
            )
            .unwrap();
        let mut publication_frame = app_b.begin_window_publication_frame_scope();
        let draft = app_b.begin_window_publication(&authority, window).unwrap();
        app_b
            .bind_window_publication_frame_scope(&authority, &draft, &mut publication_frame)
            .unwrap();
        let publication = draft.id();

        assert!(matches!(
            draft.sibling_cleanup_guard_from_frame_scope(&mut frame_scope),
            Err(WindowPublicationError::PublicationFrameCodeScopeMismatch {
                publication: mismatch,
            }) if mismatch == publication
        ));
        assert_eq!(
            app_a.census().count(origin_a, CodeCarrierKind::FrameLocal),
            1,
            "foreign rejection must leave the original frame scope usable"
        );
        frame_scope.finish().unwrap();
        assert_eq!(
            app_a.census().count(origin_a, CodeCarrierKind::FrameLocal),
            0
        );

        drop(draft);
        publication_frame.finish().unwrap();
        app_b.close_window_scope(window).unwrap();
        drop(authority);
    }

    #[test]
    fn frame_scope_finish_while_cleanup_transfer_is_live_fails_closed() {
        let mut app = Application::new();
        let origin = app.origin();
        let authority = app.acquire_window_ui_authority().unwrap();
        let window = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_7004),
                "live frame cleanup transfer",
                None,
            )
            .unwrap();
        let mut frame_scope = app.begin_frame_code_scope(
            "live frame cleanup transfer",
            RuntimeRestartReason::UiPlacementWorkFailed,
        );
        let draft = app.begin_window_publication(&authority, window).unwrap();
        let cleanup_guard = draft
            .sibling_cleanup_guard_from_frame_scope(&mut frame_scope)
            .unwrap();

        let error = frame_scope
            .finish()
            .expect_err("a live cleanup transfer must prevent frame carrier release");
        assert!(matches!(
            error,
            RuntimeEntryError::RestartPending {
                reason: RuntimeRestartReason::UiPlacementWorkFailed,
            }
        ));
        assert_eq!(app.census().count(origin, CodeCarrierKind::FrameLocal), 1);

        drop(cleanup_guard);
        drop(draft);
        assert_eq!(
            app.census().count(origin, CodeCarrierKind::FrameLocal),
            1,
            "releasing the late cleanup guard cannot recover discarded unregister authority"
        );
    }

    #[test]
    fn released_cleanup_transfer_allows_frame_scope_to_return_to_zero() {
        let mut app = Application::new();
        let origin = app.origin();
        let authority = app.acquire_window_ui_authority().unwrap();
        let window = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_7005),
                "released frame cleanup transfer",
                None,
            )
            .unwrap();
        let mut frame_scope = app.begin_frame_code_scope(
            "released frame cleanup transfer",
            RuntimeRestartReason::UiPlacementWorkFailed,
        );
        let draft = app.begin_window_publication(&authority, window).unwrap();
        let cleanup_guard = draft
            .sibling_cleanup_guard_from_frame_scope(&mut frame_scope)
            .unwrap();

        drop(cleanup_guard);
        frame_scope.finish().unwrap();
        assert_eq!(app.census().count(origin, CodeCarrierKind::FrameLocal), 0);
        drop(draft);
    }

    #[test]
    fn second_cleanup_transfer_is_rejected_without_disturbing_the_first() {
        let mut app = Application::new();
        let origin = app.origin();
        let authority = app.acquire_window_ui_authority().unwrap();
        let window = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_7006),
                "single frame cleanup transfer",
                None,
            )
            .unwrap();
        let mut frame_scope = app.begin_frame_code_scope(
            "single frame cleanup transfer",
            RuntimeRestartReason::UiPlacementWorkFailed,
        );
        let first = app.begin_window_publication(&authority, window).unwrap();
        let first_guard = first
            .sibling_cleanup_guard_from_frame_scope(&mut frame_scope)
            .unwrap();
        let second = app.begin_window_publication(&authority, window).unwrap();
        let second_publication = second.id();

        assert!(matches!(
            second.sibling_cleanup_guard_from_frame_scope(&mut frame_scope),
            Err(WindowPublicationError::PublicationFrameCodeScopeMismatch {
                publication,
            }) if publication == second_publication
        ));
        drop(first_guard);
        frame_scope.finish().unwrap();
        assert_eq!(app.census().count(origin, CodeCarrierKind::FrameLocal), 0);
        drop(first);
        drop(second);
    }

    #[test]
    fn forgotten_cleanup_transfer_keeps_the_frame_scope_counted() {
        let mut app = Application::new();
        let origin = app.origin();
        let authority = app.acquire_window_ui_authority().unwrap();
        let window = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_7007),
                "forgotten frame cleanup transfer",
                None,
            )
            .unwrap();
        let mut frame_scope = app.begin_frame_code_scope(
            "forgotten frame cleanup transfer",
            RuntimeRestartReason::UiPlacementWorkFailed,
        );
        let draft = app.begin_window_publication(&authority, window).unwrap();
        let cleanup_guard = draft
            .sibling_cleanup_guard_from_frame_scope(&mut frame_scope)
            .unwrap();
        std::mem::forget(cleanup_guard);

        assert!(matches!(
            frame_scope.finish(),
            Err(RuntimeEntryError::RestartPending {
                reason: RuntimeRestartReason::UiPlacementWorkFailed,
            })
        ));
        assert_eq!(app.census().count(origin, CodeCarrierKind::FrameLocal), 1);
        drop(draft);
    }

    #[test]
    fn disarmed_reconstruction_transfers_do_not_enter_a_second_owner_reaper() {
        let mut app = Application::new();
        let owner = app
            .create_owner_internal(OwnerKind::Entity, Some(app.owner()))
            .unwrap();
        app.runtime().fence_owner_closes([owner]);
        assert_eq!(app.owner_state(owner), Ok(OwnerState::Closing));

        drop(ActivatedExtensionWindowPublicationBatch {
            runtime: Rc::clone(app.runtime()),
            sources: None,
            members: Vec::new(),
            publications: Vec::new(),
            cleanup_armed: false,
        });
        drop(KernelReadyNoProofExtensionWindowPublicationBatch {
            runtime: Rc::clone(app.runtime()),
            sources: None,
            members: Vec::new(),
            publications: Vec::new(),
            cleanup_armed: false,
        });
        drop(PendingExtensionWindowUiReconstructionAcceptance {
            proof: None,
            guard: None,
        });

        assert_eq!(app.owner_state(owner), Ok(OwnerState::Closing));
        assert!(app.runtime().reap_pending_owner_closures());
        assert!(matches!(
            app.owner_state(owner),
            Err(OwnerError::Stale { owner: stale }) if stale == owner
        ));
    }
}
