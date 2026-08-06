use std::cell::{Cell, RefCell};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::{Rc, Weak};

use crate::application::{Application, RuntimeInner};
use crate::execution::{DispatcherHandle, FutureSpawner};
use crate::resource::ScopeId;
use crate::task::dispose_panic_payload;

use super::attempt::{PreparedPinBatch, SealedViewRenderAttempt};
use super::authority::{
    ExtensionWindowUiReconstructionAdmission, ExtensionWindowUiReconstructionCandidateCleanupProof,
    ExtensionWindowUiReconstructionCandidateCleanupRequest, ExtensionWindowUiReconstructionTarget,
    WindowUiRetentionRegistration,
};
use super::store::PreparedPlacementProduct;
use super::{
    PendingWindowHandler, PendingWindowSubscription, PreparedWindowHandlerBinding,
    WindowPublicationError, WindowPublicationId, WindowSubscriptionActivationOutcome,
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

impl WindowPublicationCleanupBarrier {
    pub(super) fn ordinary() -> Self {
        Self {
            inner: Rc::new(WindowPublicationCleanupBarrierInner {
                kind: WindowPublicationCleanupKind::Ordinary,
                state: Cell::new(WindowPublicationCleanupState::Open),
                reconstruction_target: RefCell::new(None),
            }),
        }
    }

    pub(super) fn extension_reconstruction(target: ExtensionWindowUiReconstructionTarget) -> Self {
        Self {
            inner: Rc::new(WindowPublicationCleanupBarrierInner {
                kind: WindowPublicationCleanupKind::ExtensionReconstruction,
                state: Cell::new(WindowPublicationCleanupState::Open),
                reconstruction_target: RefCell::new(Some(target)),
            }),
        }
    }

    pub(super) fn matches(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.inner, &other.inner)
    }

    pub(super) fn is_extension_reconstruction(&self) -> bool {
        self.inner.kind == WindowPublicationCleanupKind::ExtensionReconstruction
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

    fn disarm(&mut self) {
        self.active = false;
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

pub(super) struct WindowPublicationPreparation {
    draft: Option<WindowPublicationDraft>,
    attempts: Option<Vec<SealedViewRenderAttempt>>,
    pins: Option<PreparedPinBatch>,
    pending_handlers: Option<Vec<PendingWindowHandler>>,
    pending_subscriptions: Option<Vec<PendingWindowSubscription>>,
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
            pending_handlers: Some(pending_handlers),
            pending_subscriptions: Some(pending_subscriptions),
        }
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
                attempt: attempt.id,
                resource_dependencies: attempt.resource_dependencies,
                entity_dependencies: attempt.entity_dependencies,
            });
            pins.push(attempt.pins);
        }
        self.pins = Some(PreparedPinBatch::new(pins));
        products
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

    pub(super) fn finish(mut self) -> (PreparedPinBatch, WindowPublicationCleanupBarrier) {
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

impl Drop for WindowPublicationPreparation {
    fn drop(&mut self) {
        let Some(mut draft) = self.draft.take() else {
            return;
        };
        let runtime = draft.runtime.clone();
        let window = draft.window;
        let publication = draft.id;
        let cleanup_barrier = draft.take_cleanup_barrier();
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
    pub(super) external_ui_attribution: Option<WindowUiProductAttribution>,
    pub(super) active: bool,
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
        // SAFETY: this method exposes the same proof obligation to its caller and consumes the
        // attribution for this exact inactive publication.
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

    /// Takes the exact request required to release the sibling product while it is still
    /// unpublished.
    #[doc(hidden)]
    pub fn take_unpublished_ui_cleanup_request(
        &mut self,
    ) -> Result<ExtensionWindowUiReconstructionCandidateCleanupRequest, WindowPublicationError>
    {
        WindowUiRetentionRegistration::unpublished_reconstruction_cleanup_request(&self.retention)
    }

    /// Accepts proof that the sibling product was destroyed, then aborts the inactive runtime
    /// candidate.
    #[doc(hidden)]
    pub fn abort_after_unpublished_ui_cleanup(
        mut self,
        proof: ExtensionWindowUiReconstructionCandidateCleanupProof,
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

impl<'app, 'authority> PreparedWindowPublication<'app, 'authority> {
    pub const fn id(&self) -> WindowPublicationId {
        self.id
    }

    #[doc(hidden)]
    pub fn handler_bindings(&self) -> &[PreparedWindowHandlerBinding] {
        &self.handler_bindings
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
        // SAFETY: this method exposes the same proof obligation to its caller and consumes the
        // attribution for this exact prepared publication.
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
    }
}

impl<'app> PreparedWindowPublicationWithUiRetention<'app, '_> {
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
    active: bool,
}

/// A committed Window publication whose old products are fully retired and may activate sources.
#[doc(hidden)]
#[must_use = "the committed Window publication must activate or fail closed"]
pub struct WindowPublicationActivation<'app> {
    app: Option<&'app mut Application>,
    publication: WindowPublicationId,
    attempt_pins: Option<PreparedPinBatch>,
    active: bool,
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
            publication: self.publication,
            attempt_pins: self.attempt_pins.take(),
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
    use crate::resource::ScopeKey;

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
}
