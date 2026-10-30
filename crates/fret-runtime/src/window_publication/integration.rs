use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::{Rc, Weak};

use fret_core::AppWindowId;

use crate::application::{Application, RuntimeInner, WindowEnrollmentRecoveryState};
use crate::census::FrameCodeScope;
use crate::code_registry::TakeCodeError;
use crate::entity::EntityId;
use crate::handler::{HandlerError, HandlerId, HandlerRoute, HandlerTarget};
use crate::owner::{CodeOrigin, OwnerId, OwnerKind};
use crate::resource::{
    Resource, ResourceDependency, ResourceError, ResourceId, ResourceObservationState,
    ResourceProviderAuthority, ScopeError, ScopeId, ScopeKind,
};
use crate::restart::{RuntimeEntryError, RuntimeRestartReason};
use crate::task::dispose_panic_payload;

#[cfg(test)]
use super::InitialWindowPublicationCommitReceipt;
use super::attempt::{
    PreparedPinBatch, RenderPinBatch, SealedViewRenderAttempt, ViewRenderAttempt,
};
use super::authority::{
    ExtensionWindowUiReconstructionAdmission, ExtensionWindowUiReconstructionBatch,
    ExtensionWindowUiReconstructionFinalizationExpectation, ExtensionWindowUiReconstructionTarget,
    ExtensionWindowUiRetiredProduct, ExtensionWindowUiRetirementTarget, WindowUiAuthority,
    WindowUiAuthorityLease, WindowUiProductAttribution,
};
use super::handler_binding::PendingWindowHandler;
use super::store::PlacementCarryForwardSnapshot;
use super::subscription_binding::{PendingWindowSubscription, PendingWindowSubscriptionBinding};
use super::transaction::{
    InitialWindowRootPlacement, PreparedExtensionWindowPublication,
    PreparedExtensionWindowPublicationBatchAdmission,
    PreparedExtensionWindowPublicationWithUiRetention, PreparedPlacementCarryForward,
    PreparedWindowPublication, PreparedWindowPublicationParts, WindowPublicationAdmission,
    WindowPublicationCleanupBarrier, WindowPublicationDraft, WindowPublicationPreparation,
    WindowPublicationSiblingCleanupGuard, WindowPublicationSiblingPreCleanup,
    WindowPublicationSiblingPreparation,
};
use super::{
    InvalidatedViewPlacement, PreparedWindowHandlerBinding, ViewPlacementId, WindowHandlerBinding,
    WindowHandlerKindId, WindowPublicationError, WindowPublicationId,
    WindowPublicationPlacementPlan,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum WindowPublicationPreparationKind {
    Ordinary,
    ExtensionReconstruction,
}

pub(super) struct InitialWindowPublicationAttemptLease {
    runtime: Weak<RuntimeInner>,
    window: ScopeId,
    publication: WindowPublicationId,
}

impl InitialWindowPublicationAttemptLease {
    fn new(runtime: &Rc<RuntimeInner>, window: ScopeId, publication: WindowPublicationId) -> Self {
        Self {
            runtime: Rc::downgrade(runtime),
            window,
            publication,
        }
    }

    pub(super) fn retain(&self) -> Result<Self, WindowPublicationError> {
        let runtime = self
            .runtime
            .upgrade()
            .ok_or(WindowPublicationError::StalePublication {
                publication: self.publication,
            })?;
        runtime
            .window_publications
            .borrow_mut()
            .retain_initial_publication_attempt(self.window, self.publication)?;
        Ok(Self::new(&runtime, self.window, self.publication))
    }

    fn matches(
        &self,
        runtime: &Rc<RuntimeInner>,
        window: ScopeId,
        publication: WindowPublicationId,
    ) -> bool {
        self.window == window
            && self.publication == publication
            && self
                .runtime
                .upgrade()
                .is_some_and(|candidate| Rc::ptr_eq(&candidate, runtime))
    }
}

impl Drop for InitialWindowPublicationAttemptLease {
    fn drop(&mut self) {
        let Some(runtime) = self.runtime.upgrade() else {
            return;
        };
        runtime.release_initial_window_publication_attempt(self.window, self.publication);
    }
}

/// Exact outer execution boundary for one ordinary Window publication attempt.
///
/// The boundary owns the frame-code scope and delays first-Window enrollment release until every
/// candidate value and cleanup temporary has been destroyed. Dropping it settles the frame scope
/// conservatively; callers that catch a panic must call [`Self::fail_closed`] before resuming it.
#[doc(hidden)]
#[must_use = "a Window publication frame must finish or fail closed"]
pub struct WindowPublicationFrameScope {
    runtime: Weak<RuntimeInner>,
    attempt: Option<InitialWindowPublicationAttemptLease>,
    frame_scope: Option<FrameCodeScope>,
}

impl WindowPublicationFrameScope {
    fn matches_runtime(&self, runtime: &Rc<RuntimeInner>) -> bool {
        self.runtime
            .upgrade()
            .is_some_and(|candidate| Rc::ptr_eq(&candidate, runtime))
    }

    pub(super) fn matches(
        &self,
        runtime: &Rc<RuntimeInner>,
        window: ScopeId,
        publication: WindowPublicationId,
    ) -> bool {
        self.attempt
            .as_ref()
            .is_some_and(|attempt| attempt.matches(runtime, window, publication))
            && self.matches_runtime(runtime)
    }

    pub(super) fn frame_code_scope_mut(&mut self) -> &mut FrameCodeScope {
        self.frame_scope
            .as_mut()
            .expect("an active Window publication frame owns its code scope")
    }

    fn record_settlement_recovery(&self) -> RuntimeRestartReason {
        let reason = RuntimeRestartReason::UiPlacementWorkFailed;
        let Some(runtime) = self.runtime.upgrade() else {
            return reason;
        };
        match self.attempt.as_ref() {
            Some(attempt) => {
                runtime.record_window_frame_recovery(attempt.window, attempt.publication)
            }
            None => {
                let reason = runtime.current_first_restart_reason().unwrap_or(reason);
                let result = catch_unwind(AssertUnwindSafe(|| {
                    runtime.request_restart(reason.clone());
                }));
                if let Err(panic) = result {
                    let _ = dispose_panic_payload(panic);
                }
                reason
            }
        }
    }

    pub fn finish(mut self) -> Result<(), RuntimeEntryError> {
        let frame_scope = self
            .frame_scope
            .take()
            .expect("a Window publication frame can finish only once");
        let outcome = catch_unwind(AssertUnwindSafe(|| frame_scope.finish()));
        let outcome = match outcome {
            Ok(outcome) => outcome,
            Err(panic) => {
                let reason = self.record_settlement_recovery();
                let _ = dispose_panic_payload(panic);
                Err(RuntimeEntryError::RestartPending { reason })
            }
        };
        drop(self.attempt.take());
        outcome
    }

    pub fn fail_closed(mut self) {
        self.record_settlement_recovery();
        let frame_scope = self
            .frame_scope
            .take()
            .expect("a Window publication frame can fail closed only once");
        if let Err(panic) = catch_unwind(AssertUnwindSafe(|| frame_scope.fail_closed())) {
            self.record_settlement_recovery();
            let _ = dispose_panic_payload(panic);
        }
        drop(self.attempt.take());
    }
}

impl Drop for WindowPublicationFrameScope {
    fn drop(&mut self) {
        let Some(frame_scope) = self.frame_scope.take() else {
            return;
        };
        let outcome = if std::thread::panicking() {
            self.record_settlement_recovery();
            catch_unwind(AssertUnwindSafe(|| frame_scope.fail_closed())).map(|_| ())
        } else {
            catch_unwind(AssertUnwindSafe(|| frame_scope.finish())).map(|_| ())
        };
        if let Err(panic) = outcome {
            self.record_settlement_recovery();
            let _ = dispose_panic_payload(panic);
        }
        drop(self.attempt.take());
    }
}

impl Application {
    pub(crate) fn acquire_window_ui_authority(
        &mut self,
    ) -> Result<WindowUiAuthority, WindowPublicationError> {
        self.require_user_dispatch_open()?;
        self.runtime()
            .window_publications
            .borrow_mut()
            .acquire_ui_authority()?;
        Ok(WindowUiAuthority {
            lease: Some(WindowUiAuthorityLease {
                anchor: self.lifetime_anchor(),
                active: true,
                #[cfg(test)]
                skip_runtime_release_on_drop: false,
            }),
        })
    }

    /// Acquires the sole Window UI authority outside the runtime-owned lifecycle coordinator.
    ///
    /// # Safety
    ///
    /// The caller must be an owner-crate integration that exclusively owns every Window target,
    /// scope, publication, and shutdown transition for this `Application`. It must not expose the
    /// authority through a safe downstream API or create a second lifecycle beside
    /// `ApplicationLifecycle`.
    #[doc(hidden)]
    pub unsafe fn acquire_window_ui_authority_unchecked(
        &mut self,
    ) -> Result<WindowUiAuthority, WindowPublicationError> {
        self.acquire_window_ui_authority()
    }

    #[doc(hidden)]
    pub fn bind_platform_window(
        &mut self,
        platform_window: AppWindowId,
        scope: ScopeId,
    ) -> Result<(), WindowPublicationError> {
        self.require_user_dispatch_open()?;
        if self.scope_kind(scope)? != ScopeKind::Window {
            return Err(ScopeError::KindMismatch {
                scope,
                expected: ScopeKind::Window,
                actual: self.scope_kind(scope)?,
            }
            .into());
        }
        self.ensure_scope_open(scope)?;
        self.runtime()
            .window_publications
            .borrow_mut()
            .bind_platform_window(platform_window, scope)
    }

    /// Roll back a Window scope and platform binding that never committed a first publication.
    ///
    /// The exact UI authority proves that no sibling lifecycle owner can concurrently claim the
    /// enrollment. A live draft, initial-publication lease, managed head, or recovery gate rejects
    /// rollback instead of deleting partially owned state.
    pub(crate) fn rollback_uncommitted_window_lifecycle_enrollment(
        &mut self,
        authority: &WindowUiAuthority,
        platform_window: AppWindowId,
        window: ScopeId,
    ) -> Result<(), WindowPublicationError> {
        authority.validate(self)?;
        self.require_user_dispatch_open()?;
        if self.scope_kind(window)? != ScopeKind::Window {
            return Err(ScopeError::KindMismatch {
                scope: window,
                expected: ScopeKind::Window,
                actual: self.scope_kind(window)?,
            }
            .into());
        }
        self.ensure_scope_open(window)?;
        {
            let mut publications = self.runtime().window_publications.borrow_mut();
            publications.release_uncommitted_window_if_empty(window);
            if publications.is_ui_managed(window) {
                return Err(WindowPublicationError::UncommittedWindowEnrollmentBusy { window });
            }
            publications.unbind_platform_window(platform_window, window)?;
        }
        let close = catch_unwind(AssertUnwindSafe(|| self.close_window_scope(window)));
        match close {
            Ok(Ok(())) => {}
            Ok(Err(error)) => {
                let restored = catch_unwind(AssertUnwindSafe(|| {
                    let managed = self
                        .runtime()
                        .window_publications
                        .borrow_mut()
                        .manage_window(window)
                        .is_ok();
                    let rebound = self.ensure_scope_open(window).is_ok()
                        && self
                            .runtime()
                            .window_publications
                            .borrow_mut()
                            .bind_platform_window(platform_window, window)
                            .is_ok();
                    managed && rebound
                }))
                .unwrap_or(false);
                if !restored {
                    self.runtime().request_restart_no_unwind(
                        RuntimeRestartReason::UiWindowShutdownPanicked { window },
                    );
                }
                return Err(WindowPublicationError::Resource(error));
            }
            Err(panic) => {
                let _ = catch_unwind(AssertUnwindSafe(|| {
                    let _ = self
                        .runtime()
                        .window_publications
                        .borrow_mut()
                        .manage_window(window);
                    if self.ensure_scope_open(window).is_ok() {
                        let _ = self
                            .runtime()
                            .window_publications
                            .borrow_mut()
                            .bind_platform_window(platform_window, window);
                    }
                }));
                self.runtime().request_restart_no_unwind(
                    RuntimeRestartReason::UiWindowShutdownPanicked { window },
                );
                let _ = dispose_panic_payload(panic);
                return Err(WindowPublicationError::UiWindowRetirementFailed { window });
            }
        }
        Ok(())
    }

    pub(crate) fn validate_window_lifecycle_retired(
        &self,
        authority: &WindowUiAuthority,
        platform_window: AppWindowId,
        window: ScopeId,
    ) -> Result<(), WindowPublicationError> {
        authority.validate(self)?;
        if !matches!(self.scope_kind(window), Err(ScopeError::Stale { .. })) {
            return Err(WindowPublicationError::UiWindowRetirementFailed { window });
        }
        if self
            .pending_ui_window_shutdown
            .as_ref()
            .is_some_and(|pending| pending.windows.contains(&window))
        {
            return Err(WindowPublicationError::UiWindowRetirementFailed { window });
        }
        let publications = self.runtime().window_publications.borrow();
        if publications.is_ui_managed(window) || publications.head(window).is_some() {
            return Err(WindowPublicationError::UiWindowRetirementFailed { window });
        }
        match publications.scope_for_platform_window(platform_window) {
            Err(WindowPublicationError::UnboundPlatformWindow { .. }) => Ok(()),
            Ok(actual) => Err(WindowPublicationError::PlatformWindowBindingMismatch {
                platform_window,
                expected: window,
                actual,
            }),
            Err(error) => Err(error),
        }
    }

    #[cfg(test)]
    pub(crate) fn accept_initial_window_publication_commit<R>(
        &self,
        authority: &WindowUiAuthority,
        window: ScopeId,
        root: &crate::entity::Entity<R>,
        receipt: InitialWindowPublicationCommitReceipt,
    ) -> Result<WindowPublicationId, WindowPublicationError> {
        authority.validate(self)?;
        let publication = receipt.publication();
        if !receipt.matches(self.runtime(), window, publication, root.id()) {
            return Err(WindowPublicationError::InitialRootCommitReceiptMismatch {
                window,
                publication,
                entity: root.id(),
            });
        }
        self.runtime()
            .window_publications
            .borrow()
            .validate_initial_root_publication(
                window,
                publication,
                root.id(),
                receipt.root_placement(),
            )?;
        if !root.lease_authority_is_exclusive() {
            return Err(WindowPublicationError::InitialRootLeaseEscaped { entity: root.id() });
        }
        Ok(receipt.disarm())
    }

    #[doc(hidden)]
    pub fn window_scope_for_platform_window(
        &self,
        platform_window: AppWindowId,
    ) -> Result<ScopeId, WindowPublicationError> {
        self.require_user_dispatch_open()?;
        self.runtime()
            .window_publications
            .borrow()
            .scope_for_platform_window(platform_window)
    }

    /// Validate the exact platform/scope/head coordinate retained by a lifecycle retirement port.
    ///
    /// Unlike ordinary Window lookup, this owner-crate seam remains available after the lifecycle
    /// has closed user dispatch for final exit. It performs no mutation and exposes no registry
    /// handle that could be retained by application authors.
    #[doc(hidden)]
    pub fn validate_lifecycle_window_publication_coordinate(
        &self,
        authority: &WindowUiAuthority,
        platform_window: AppWindowId,
        window: ScopeId,
        publication: WindowPublicationId,
    ) -> Result<(), WindowPublicationError> {
        authority.validate(self)?;
        if self.scope_kind(window)? != ScopeKind::Window {
            return Err(ScopeError::KindMismatch {
                scope: window,
                expected: ScopeKind::Window,
                actual: self.scope_kind(window)?,
            }
            .into());
        }
        let publications = self.runtime().window_publications.borrow();
        let actual = publications.scope_for_platform_window(platform_window)?;
        if actual != window {
            return Err(WindowPublicationError::PlatformWindowBindingMismatch {
                platform_window,
                expected: window,
                actual,
            });
        }
        if publications.head(window) != Some(publication) {
            return Err(WindowPublicationError::StalePublication { publication });
        }
        Ok(())
    }

    #[doc(hidden)]
    pub fn platform_window_for_scope(
        &self,
        scope: ScopeId,
    ) -> Result<AppWindowId, WindowPublicationError> {
        self.require_user_dispatch_open()?;
        if self.scope_kind(scope)? != ScopeKind::Window {
            return Err(ScopeError::KindMismatch {
                scope,
                expected: ScopeKind::Window,
                actual: self.scope_kind(scope)?,
            }
            .into());
        }
        self.runtime()
            .window_publications
            .borrow()
            .platform_window_for_scope(scope)
    }

    /// Starts the outer lexical boundary before any fallible Window publication intake.
    ///
    /// The boundary remains unbound until [`Self::bind_window_publication_frame_scope`] attaches
    /// one exact draft. Starting it first keeps early rejection and root-value destruction inside
    /// the same first-fault scope.
    #[doc(hidden)]
    pub fn begin_window_publication_frame_scope(&self) -> WindowPublicationFrameScope {
        WindowPublicationFrameScope {
            runtime: Rc::downgrade(self.runtime()),
            attempt: None,
            frame_scope: Some(self.begin_frame_code_scope(
                "detached Window UI lowering attempt",
                RuntimeRestartReason::UiPlacementWorkFailed,
            )),
        }
    }

    /// Binds an outer lexical frame to one exact ordinary Window publication attempt.
    #[doc(hidden)]
    pub fn bind_window_publication_frame_scope(
        &self,
        authority: &WindowUiAuthority,
        draft: &WindowPublicationDraft,
        frame: &mut WindowPublicationFrameScope,
    ) -> Result<(), WindowPublicationError> {
        authority.validate(self)?;
        if frame.attempt.is_some() || !frame.matches_runtime(self.runtime()) {
            return Err(WindowPublicationError::PublicationFrameCodeScopeMismatch {
                publication: draft.id,
            });
        }
        let runtime = draft
            .runtime
            .upgrade()
            .ok_or(WindowPublicationError::StalePublication {
                publication: draft.id,
            })?;
        if !Rc::ptr_eq(&runtime, self.runtime()) {
            return Err(WindowPublicationError::ForeignPublication {
                publication: draft.id,
            });
        }
        let window = draft.window;
        if self.scope_kind(window)? != ScopeKind::Window {
            return Err(ScopeError::KindMismatch {
                scope: window,
                expected: ScopeKind::Window,
                actual: self.scope_kind(window)?,
            }
            .into());
        }
        self.ensure_scope_open(window)?;
        runtime.validate_window_publication_admission(&draft.admission, window)?;
        frame.attempt = Some(draft.initial_attempt_lease()?);
        Ok(())
    }

    #[doc(hidden)]
    pub fn create_view_placement(
        &mut self,
        draft: &WindowPublicationDraft,
        entity: EntityId,
    ) -> Result<ViewPlacementId, WindowPublicationError> {
        let runtime = draft
            .runtime
            .upgrade()
            .ok_or(WindowPublicationError::StalePublication {
                publication: draft.id,
            })?;
        if !Rc::ptr_eq(&runtime, self.runtime()) {
            return Err(WindowPublicationError::ForeignPublication {
                publication: draft.id,
            });
        }
        runtime.validate_window_publication_admission(&draft.admission, draft.window)?;
        self.runtime().entity_revision(entity)?;
        let entity_owner = self.runtime().entity_origin(entity)?.owner();
        let placement_owner = self
            .create_owner_internal(OwnerKind::ViewPlacement, Some(entity_owner))
            .map_err(|_| WindowPublicationError::PlacementLifetimeUnavailable { entity })?;
        let placement = self
            .runtime()
            .window_publications
            .borrow_mut()
            .create_placement(draft.id, entity, placement_owner);
        if placement.is_err() {
            self.runtime().queue_owner_close(placement_owner);
        }
        placement
    }

    /// Begin rendering the exact stateful View occurrence designated as the first Window root.
    ///
    /// This is the only placement path that can mint [`InitialWindowRootPlacement`]. Generic child
    /// lowering remains unable to authenticate a lifecycle root commit.
    #[doc(hidden)]
    pub fn begin_initial_window_root_render<R>(
        &mut self,
        draft: &WindowPublicationDraft,
        root: &crate::entity::Entity<R>,
    ) -> Result<(InitialWindowRootPlacement, ViewRenderAttempt), WindowPublicationError> {
        let runtime = draft
            .runtime
            .upgrade()
            .ok_or(WindowPublicationError::StalePublication {
                publication: draft.id,
            })?;
        if !Rc::ptr_eq(&runtime, self.runtime()) {
            return Err(WindowPublicationError::ForeignPublication {
                publication: draft.id,
            });
        }
        runtime.validate_window_publication_admission(&draft.admission, draft.window)?;
        self.runtime().entity_revision(root.id())?;
        let entity_owner = self.runtime().entity_origin(root.id())?.owner();
        let placement_owner = self
            .create_owner_internal(OwnerKind::ViewPlacement, Some(entity_owner))
            .map_err(|_| WindowPublicationError::PlacementLifetimeUnavailable {
                entity: root.id(),
            })?;
        let placement = self
            .runtime()
            .window_publications
            .borrow_mut()
            .create_initial_root_placement(draft.id, root.id(), placement_owner);
        let placement = match placement {
            Ok(placement) => placement,
            Err(error) => {
                self.runtime().queue_owner_close(placement_owner);
                return Err(error);
            }
        };
        let attempt = self.begin_view_render(draft, placement)?;
        Ok((
            InitialWindowRootPlacement::new(
                self.runtime(),
                draft.window,
                draft.id,
                root.id(),
                placement,
            ),
            attempt,
        ))
    }

    #[doc(hidden)]
    pub fn view_placement_rank(
        &self,
        placement: ViewPlacementId,
    ) -> Result<u64, WindowPublicationError> {
        self.require_user_dispatch_open()?;
        self.runtime()
            .window_publications
            .borrow()
            .placement_rank(placement)
    }

    #[doc(hidden)]
    pub fn begin_window_publication(
        &mut self,
        authority: &WindowUiAuthority,
        window: ScopeId,
    ) -> Result<WindowPublicationDraft, WindowPublicationError> {
        self.require_user_dispatch_open()?;
        authority.validate(self)?;
        if self.scope_kind(window)? != ScopeKind::Window {
            return Err(ScopeError::KindMismatch {
                scope: window,
                expected: ScopeKind::Window,
                actual: self.scope_kind(window)?,
            }
            .into());
        }
        self.ensure_scope_open(window)?;
        let id = {
            let mut publications = self.runtime().window_publications.borrow_mut();
            publications.manage_window(window)?;
            let id = publications.begin_publication(window);
            if let Err(error) = publications.retain_initial_publication_attempt(window, id) {
                let _ = publications.abort(id);
                publications.release_uncommitted_window_if_empty(window);
                return Err(error);
            }
            id
        };
        let initial_attempt = InitialWindowPublicationAttemptLease::new(self.runtime(), window, id);
        Ok(WindowPublicationDraft {
            runtime: Rc::downgrade(self.runtime()),
            id,
            window,
            handler_site_sequence: Rc::new(std::cell::Cell::new(0)),
            admission: WindowPublicationAdmission::ordinary(),
            cleanup_barrier: Some(WindowPublicationCleanupBarrier::ordinary(initial_attempt)),
            active: true,
        })
    }

    /// Read a Runtime-provided kernel value through this exact pending publication's admission.
    ///
    /// The sibling UI owner uses this for immutable environment captures, including while an
    /// already-admitted reconstruction keeps ordinary dispatch closed. This grants no authority
    /// to read an Extension-provided value or to use another Window/Application/draft. View
    /// dependencies must still be recorded through their ordinary render attempts.
    ///
    /// Runtime provider identity is not a transitive code-free classification of `T`, the reader,
    /// or `R`. This trusted owner integration must classify any retained result separately. The
    /// pre/post checks require a pending admitted draft; head conflicts are still rejected by
    /// publication preparation, and reader side effects are not rolled back on post-check failure.
    #[doc(hidden)]
    pub fn read_optional_kernel_resource_for_publication<T: 'static, R>(
        &self,
        draft: &WindowPublicationDraft,
        resource: Resource<T>,
        read: impl FnOnce(&T) -> R,
    ) -> Result<(ResourceDependency, Option<R>), WindowPublicationError> {
        let runtime = draft
            .runtime
            .upgrade()
            .ok_or(WindowPublicationError::StalePublication {
                publication: draft.id,
            })?;
        if !Rc::ptr_eq(&runtime, self.runtime()) {
            return Err(WindowPublicationError::ForeignPublication {
                publication: draft.id,
            });
        }
        if resource.provider_authority() != ResourceProviderAuthority::Runtime {
            return Err(ResourceError::ProviderAuthorityMismatch {
                resource: resource.id(),
                expected: resource.provider_authority(),
                actual: ResourceProviderAuthority::Runtime,
            }
            .into());
        }
        let validate = || {
            draft.cleanup_barrier().require_open(draft.id)?;
            runtime.validate_window_publication_admission(&draft.admission, draft.window)?;
            runtime
                .window_publications
                .borrow()
                .validate_initial_publication_attempt(draft.window, draft.id)
        };
        validate()?;
        let result =
            runtime.read_optional_kernel_resource_for_publication(draft.window, resource, read)?;
        validate()?;
        Ok(result)
    }

    /// Begins one exact, transaction-bound replacement publication while ordinary dispatch is
    /// closed.
    ///
    /// The returned draft remains inactive and cannot use the ordinary publication commit path.
    #[doc(hidden)]
    pub fn begin_extension_window_ui_reconstruction_publication(
        &mut self,
        authority: &WindowUiAuthority,
        target: ExtensionWindowUiReconstructionTarget,
    ) -> Result<WindowPublicationDraft, WindowPublicationError> {
        let coordinate = target.coordinate();
        let admission = target.admission();
        let result = (|| {
            authority.validate(self)?;
            if self.scope_kind(coordinate.window())? != ScopeKind::Window {
                return Err(ScopeError::KindMismatch {
                    scope: coordinate.window(),
                    expected: ScopeKind::Window,
                    actual: self.scope_kind(coordinate.window())?,
                }
                .into());
            }
            self.ensure_scope_open(coordinate.window())?;
            self.runtime().validate_window_publication_admission(
                &WindowPublicationAdmission::extension_reconstruction(admission.clone()),
                coordinate.window(),
            )?;
            Ok(())
        })();
        if let Err(error) = result {
            target.fail_reconstruction();
            return Err(error);
        }
        let id = self
            .runtime()
            .window_publications
            .borrow_mut()
            .begin_publication(coordinate.window());
        Ok(WindowPublicationDraft {
            runtime: Rc::downgrade(self.runtime()),
            id,
            window: coordinate.window(),
            handler_site_sequence: Rc::new(std::cell::Cell::new(0)),
            admission: WindowPublicationAdmission::extension_reconstruction(admission),
            cleanup_barrier: Some(WindowPublicationCleanupBarrier::extension_reconstruction(
                target,
            )),
            active: true,
        })
    }

    /// Admits every inactive reconstruction candidate and reserves all source-driver permits
    /// before any sibling UI product or runtime head becomes visible.
    #[doc(hidden)]
    pub fn admit_extension_window_ui_reconstruction_publications(
        &self,
        reconstruction: &ExtensionWindowUiReconstructionBatch,
        candidates: &[&PreparedExtensionWindowPublicationWithUiRetention],
    ) -> Result<PreparedExtensionWindowPublicationBatchAdmission, WindowPublicationError> {
        let expected = reconstruction.targets().len();
        if expected == 0 || candidates.len() != expected {
            return Err(WindowPublicationError::ExtensionWindowUiParticipantMismatch);
        }
        let mut members = Vec::new();
        members.try_reserve_exact(expected).map_err(|_| {
            WindowPublicationError::PublicationCapacity {
                publication: candidates[0].id(),
            }
        })?;
        let mut publications = Vec::new();
        publications.try_reserve_exact(expected).map_err(|_| {
            WindowPublicationError::PublicationCapacity {
                publication: candidates[0].id(),
            }
        })?;

        for candidate in candidates {
            let publication = candidate.id();
            let window = candidate.window_scope();
            let admission = candidate.reconstruction_admission();
            if !candidate.matches_runtime(self.runtime())
                || !candidate.can_publish_after_batch_admission()
                || !reconstruction.admits(&admission)
                || members.iter().any(
                    |(prior_publication, prior_window, prior_admission): &(
                        WindowPublicationId,
                        ScopeId,
                        super::authority::ExtensionWindowUiReconstructionAdmission,
                    )| {
                        *prior_publication == publication
                            || *prior_window == window
                            || prior_admission.coordinate() == admission.coordinate()
                    },
                )
            {
                return Err(WindowPublicationError::ExtensionWindowUiParticipantMismatch);
            }
            self.runtime().validate_window_publication_admission(
                &WindowPublicationAdmission::extension_reconstruction(admission.clone()),
                window,
            )?;
            publications.push(publication);
            members.push((publication, window, admission));
        }
        if reconstruction.targets().iter().any(|coordinate| {
            !members
                .iter()
                .any(|(_, _, admission)| admission.coordinate() == *coordinate)
        }) {
            return Err(WindowPublicationError::ExtensionWindowUiParticipantMismatch);
        }

        let subscriptions = self.admit_extension_reconstruction_window_subscriptions(&members)?;
        Ok(PreparedExtensionWindowPublicationBatchAdmission::new(
            Rc::clone(self.runtime()),
            members,
            publications,
            subscriptions,
        ))
    }

    #[doc(hidden)]
    pub fn begin_view_render(
        &mut self,
        draft: &WindowPublicationDraft,
        placement: ViewPlacementId,
    ) -> Result<ViewRenderAttempt, WindowPublicationError> {
        let runtime = draft
            .runtime
            .upgrade()
            .ok_or(WindowPublicationError::StalePublication {
                publication: draft.id,
            })?;
        if !Rc::ptr_eq(&runtime, self.runtime()) {
            return Err(WindowPublicationError::ForeignPublication {
                publication: draft.id,
            });
        }
        runtime.validate_window_publication_admission(&draft.admission, draft.window)?;
        let (id, owner, window) = self
            .runtime()
            .window_publications
            .borrow_mut()
            .begin_attempt(draft.id, placement)?;
        let owner_revision = self.runtime().entity_revision(owner)?;
        let scope_stamp = self.runtime().window_scope_resolution_stamp(window)?;
        let runtime = Rc::downgrade(self.runtime());
        let owner_pin = self.runtime().pin_entity_for_render(owner)?;
        let pins = RenderPinBatch::new(runtime.clone(), window, draft.id, owner_pin);
        Ok(ViewRenderAttempt {
            runtime,
            publication: draft.id,
            window,
            id,
            owner,
            owner_revision,
            scope_stamp,
            resource_dependencies: Vec::new(),
            extension_point_dependencies: Vec::new(),
            entity_dependencies: Vec::new(),
            pins,
            handler_site_sequence: Rc::clone(&draft.handler_site_sequence),
            admission: draft.admission.clone(),
            cleanup_barrier: draft.cleanup_barrier().clone(),
        })
    }

    /// Validate one ordinary placement-local authoring attempt against its exact current source.
    ///
    /// This admission is stronger than ordinary render-attempt validation: the target draft must
    /// have been opened from `source_publication`, that source must still be the current head, and
    /// the exact placement/Entity product must remain reachable before any author code executes.
    #[doc(hidden)]
    pub fn validate_view_placement_authoring_patch(
        &self,
        draft: &WindowPublicationDraft,
        source_publication: WindowPublicationId,
        attempt: &ViewRenderAttempt,
        placement: ViewPlacementId,
        entity: EntityId,
    ) -> Result<(), WindowPublicationError> {
        let draft_runtime =
            draft
                .runtime
                .upgrade()
                .ok_or(WindowPublicationError::StalePublication {
                    publication: draft.id,
                })?;
        let attempt_runtime = attempt.runtime_for_authoring()?;
        if !Rc::ptr_eq(&draft_runtime, self.runtime())
            || !Rc::ptr_eq(&attempt_runtime, self.runtime())
        {
            return Err(WindowPublicationError::ForeignPublication {
                publication: draft.id,
            });
        }
        if draft.admission.reconstruction().is_some()
            || !draft.admission.matches(&attempt.admission)
            || !draft.cleanup_barrier().matches(&attempt.cleanup_barrier)
            || attempt.publication != draft.id
            || attempt.window != draft.window
            || attempt.id.placement != placement
            || attempt.owner != entity
        {
            return Err(WindowPublicationError::PlacementAuthoringRouteMismatch { placement });
        }
        draft.cleanup_barrier().require_open(draft.id)?;
        self.runtime()
            .validate_window_publication_admission(&draft.admission, draft.window)?;
        self.runtime()
            .window_publications
            .borrow()
            .validate_placement_authoring_patch(
                draft.id,
                source_publication,
                draft.window,
                attempt.id,
                entity,
            )
    }

    /// Freeze the exact current-head placement partition for one ordinary replacement draft.
    #[doc(hidden)]
    pub fn plan_window_publication_placements(
        &self,
        authority: &WindowUiAuthority,
        draft: &WindowPublicationDraft,
        source_publication: WindowPublicationId,
        invalidated_placements: &[ViewPlacementId],
        preserved: Vec<ViewPlacementId>,
        retired: Vec<ViewPlacementId>,
    ) -> Result<WindowPublicationPlacementPlan, WindowPublicationError> {
        authority.validate(self)?;
        let runtime = draft
            .runtime
            .upgrade()
            .ok_or(WindowPublicationError::StalePublication {
                publication: draft.id,
            })?;
        if !Rc::ptr_eq(&runtime, self.runtime()) || draft.admission.reconstruction().is_some() {
            return Err(WindowPublicationError::PublicationAdmissionMismatch {
                publication: draft.id,
            });
        }
        runtime.validate_window_publication_admission(&draft.admission, draft.window)?;
        self.validate_current_view_placement_batch_for_ui(
            source_publication,
            invalidated_placements,
        )?;
        if runtime.window_publications.borrow().head(draft.window) != Some(source_publication) {
            return Err(WindowPublicationError::PlacementPlanMismatch {
                publication: draft.id,
            });
        }
        let mut invalidated = Vec::new();
        invalidated
            .try_reserve_exact(invalidated_placements.len())
            .map_err(|_| WindowPublicationError::PublicationCapacity {
                publication: draft.id,
            })?;
        invalidated.extend_from_slice(invalidated_placements);
        Ok(WindowPublicationPlacementPlan {
            publication: draft.id,
            source_publication,
            invalidated,
            preserved,
            retired,
        })
    }

    fn prepare_placement_carry_forward(
        &self,
        publication: WindowPublicationId,
        window: ScopeId,
        snapshot: PlacementCarryForwardSnapshot,
    ) -> Result<PreparedPlacementCarryForward, WindowPublicationError> {
        let mut pins = Vec::new();
        pins.try_reserve_exact(snapshot.products.len())
            .map_err(|_| WindowPublicationError::PublicationCapacity { publication })?;
        for product in &snapshot.products {
            let placement_owner = self
                .runtime()
                .window_publications
                .borrow()
                .placement_owner(product.placement)?;
            if self.runtime().owner_kind(placement_owner)? != OwnerKind::ViewPlacement {
                return Err(WindowPublicationError::StalePlacement {
                    placement: product.placement,
                });
            }
            let placement_origin = self.runtime().owner_origin(placement_owner)?;
            self.runtime().validate_origin(placement_origin)?;
            if self.runtime().entity_revision(product.owner)? != product.owner_revision
                || !self.runtime().entity_is_live(product.owner)
            {
                return Err(WindowPublicationError::EntityRevisionChanged {
                    entity: product.owner,
                    placement: product.placement,
                });
            }
            if self.runtime().window_scope_resolution_stamp(window)? != product.scope_stamp {
                return Err(WindowPublicationError::ScopeResolutionChanged {
                    placement: product.placement,
                });
            }
            if product
                .resource_dependencies
                .iter()
                .copied()
                .any(|dependency| {
                    self.runtime()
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
                .any(|dependency| {
                    !self
                        .runtime()
                        .extension_point_dependency_is_current(dependency)
                })
            {
                return Err(WindowPublicationError::ExtensionPointDependencyChanged {
                    placement: product.placement,
                });
            }

            let owner_pin = self.runtime().pin_entity_for_render(product.owner)?;
            let mut placement_pins =
                RenderPinBatch::new(self.runtime().weak_self(), window, publication, owner_pin);
            placement_pins.reserve_sources(product.entity_dependencies.len());
            for (entity, revision) in &product.entity_dependencies {
                if self.runtime().entity_revision(*entity)? != *revision {
                    return Err(WindowPublicationError::EntityRevisionChanged {
                        entity: *entity,
                        placement: product.placement,
                    });
                }
                placement_pins.push_source(self.runtime().pin_entity_for_render(*entity)?);
            }
            pins.push(placement_pins);
        }

        let mut subscription_origins = Vec::<CodeOrigin>::new();
        subscription_origins
            .try_reserve_exact(snapshot.subscriptions.len())
            .map_err(|_| WindowPublicationError::PublicationCapacity { publication })?;
        {
            let registry = self.runtime().window_subscriptions.borrow();
            for subscription in &snapshot.subscriptions {
                let Some((source_window, origin, _)) =
                    registry.active_registration_metadata(subscription.source)
                else {
                    return Err(WindowPublicationError::StaleWindowSubscription {
                        source_id: subscription.source,
                    });
                };
                if source_window != window || self.runtime().validate_origin(origin).is_err() {
                    return Err(WindowPublicationError::StaleWindowSubscription {
                        source_id: subscription.source,
                    });
                }
                subscription_origins.push(origin);
            }
        }
        if self.runtime().window_publications.borrow().head(window)
            != Some(snapshot.source_publication)
        {
            return Err(WindowPublicationError::PlacementPlanMismatch { publication });
        }
        Ok(PreparedPlacementCarryForward::new(
            snapshot,
            PreparedPinBatch::new(pins),
            subscription_origins,
        ))
    }

    #[doc(hidden)]
    pub fn prepare_window_publication<'app, 'authority>(
        &'app mut self,
        authority: &'authority WindowUiAuthority,
        draft: WindowPublicationDraft,
        attempts: Vec<SealedViewRenderAttempt>,
    ) -> Result<PreparedWindowPublication<'app, 'authority>, WindowPublicationError> {
        self.prepare_window_publication_with_handlers_and_subscriptions(
            authority,
            draft,
            attempts,
            Vec::new(),
            Vec::new(),
        )
    }

    #[doc(hidden)]
    pub fn prepare_window_publication_with_handlers<'app, 'authority>(
        &'app mut self,
        authority: &'authority WindowUiAuthority,
        draft: WindowPublicationDraft,
        attempts: Vec<SealedViewRenderAttempt>,
        pending_handlers: Vec<PendingWindowHandler>,
    ) -> Result<PreparedWindowPublication<'app, 'authority>, WindowPublicationError> {
        self.prepare_window_publication_with_handlers_and_subscriptions(
            authority,
            draft,
            attempts,
            pending_handlers,
            Vec::new(),
        )
    }

    #[doc(hidden)]
    pub fn prepare_window_publication_with_subscriptions<'app, 'authority>(
        &'app mut self,
        authority: &'authority WindowUiAuthority,
        draft: WindowPublicationDraft,
        attempts: Vec<SealedViewRenderAttempt>,
        pending_subscriptions: Vec<PendingWindowSubscription>,
    ) -> Result<PreparedWindowPublication<'app, 'authority>, WindowPublicationError> {
        self.prepare_window_publication_with_handlers_and_subscriptions(
            authority,
            draft,
            attempts,
            Vec::new(),
            pending_subscriptions,
        )
    }

    #[doc(hidden)]
    pub fn prepare_window_publication_with_handlers_and_subscriptions<'app, 'authority>(
        &'app mut self,
        authority: &'authority WindowUiAuthority,
        draft: WindowPublicationDraft,
        attempts: Vec<SealedViewRenderAttempt>,
        pending_handlers: Vec<PendingWindowHandler>,
        pending_subscriptions: Vec<PendingWindowSubscription>,
    ) -> Result<PreparedWindowPublication<'app, 'authority>, WindowPublicationError> {
        let parts = self.prepare_window_publication_parts(
            authority,
            draft,
            attempts,
            pending_handlers,
            pending_subscriptions,
            WindowPublicationPreparationKind::Ordinary,
        )?;
        debug_assert!(!parts.cleanup_barrier.is_extension_reconstruction());
        Ok(PreparedWindowPublication {
            app: Some(self),
            _authority: authority,
            id: parts.id,
            window: parts.window,
            attempt_pins: Some(parts.attempt_pins),
            handler_bindings: parts.handler_bindings,
            handler_binding_replacements: parts.handler_binding_replacements,
            external_ui_attribution: Some(parts.external_ui_attribution),
            cleanup_barrier: Some(parts.cleanup_barrier),
            active: true,
        })
    }

    /// Prepare an ordinary publication that mechanically carries an exact current-head placement
    /// partition without rerunning those placements' author code.
    #[doc(hidden)]
    #[allow(clippy::too_many_arguments)]
    pub fn prepare_window_publication_with_placement_plan<'app, 'authority>(
        &'app mut self,
        authority: &'authority WindowUiAuthority,
        draft: WindowPublicationDraft,
        attempts: Vec<SealedViewRenderAttempt>,
        pending_handlers: Vec<PendingWindowHandler>,
        pending_subscriptions: Vec<PendingWindowSubscription>,
        placement_plan: WindowPublicationPlacementPlan,
    ) -> Result<PreparedWindowPublication<'app, 'authority>, WindowPublicationError> {
        let mut preparation = WindowPublicationPreparation::with_placement_plan(
            draft,
            attempts,
            pending_handlers,
            pending_subscriptions,
            placement_plan,
        );
        let parts = self.prepare_window_publication_parts_inner::<()>(
            authority,
            &mut preparation,
            WindowPublicationPreparationKind::Ordinary,
            None,
        )?;
        debug_assert!(!parts.cleanup_barrier.is_extension_reconstruction());
        Ok(PreparedWindowPublication {
            app: Some(self),
            _authority: authority,
            id: parts.id,
            window: parts.window,
            attempt_pins: Some(parts.attempt_pins),
            handler_bindings: parts.handler_bindings,
            handler_binding_replacements: parts.handler_binding_replacements,
            external_ui_attribution: Some(parts.external_ui_attribution),
            cleanup_barrier: Some(parts.cleanup_barrier),
            active: true,
        })
    }

    /// Prepares an ordinary runtime publication while owning its detached sibling cleanup order.
    #[doc(hidden)]
    #[allow(clippy::too_many_arguments)]
    pub fn prepare_window_publication_with_sibling_cleanup<'app, 'authority, S>(
        &'app mut self,
        authority: &'authority WindowUiAuthority,
        draft: WindowPublicationDraft,
        attempts: Vec<SealedViewRenderAttempt>,
        pending_handlers: Vec<PendingWindowHandler>,
        pending_subscriptions: Vec<PendingWindowSubscription>,
        sibling: S,
        cleanup_guard: WindowPublicationSiblingCleanupGuard,
    ) -> Result<
        (
            PreparedWindowPublication<'app, 'authority>,
            S,
            WindowPublicationSiblingCleanupGuard,
        ),
        WindowPublicationError,
    > {
        let preparation = WindowPublicationPreparation::new(
            draft,
            attempts,
            pending_handlers,
            pending_subscriptions,
        );
        let mut preparation =
            WindowPublicationSiblingPreparation::new(sibling, preparation, cleanup_guard);
        if !preparation.pair_is_exact() {
            return Err(WindowPublicationError::PublicationCleanupBarrierMismatch {
                publication: preparation.preparation_mut().id(),
            });
        }
        let sibling = preparation.sibling_cell();
        let parts = self.prepare_window_publication_parts_inner(
            authority,
            preparation.preparation_mut(),
            WindowPublicationPreparationKind::Ordinary,
            Some(sibling),
        )?;
        let (sibling, cleanup_guard) = preparation.finish();
        debug_assert!(!parts.cleanup_barrier.is_extension_reconstruction());
        Ok((
            PreparedWindowPublication {
                app: Some(self),
                _authority: authority,
                id: parts.id,
                window: parts.window,
                attempt_pins: Some(parts.attempt_pins),
                handler_bindings: parts.handler_bindings,
                handler_binding_replacements: parts.handler_binding_replacements,
                external_ui_attribution: Some(parts.external_ui_attribution),
                cleanup_barrier: Some(parts.cleanup_barrier),
                active: true,
            },
            sibling,
            cleanup_guard,
        ))
    }

    /// Prepare an exact placement-local replacement while retaining the detached UI sibling until
    /// runtime preparation has either completed or cleanly rejected.
    #[doc(hidden)]
    #[allow(clippy::too_many_arguments)]
    pub fn prepare_window_publication_with_placement_plan_and_sibling_cleanup<
        'app,
        'authority,
        S,
    >(
        &'app mut self,
        authority: &'authority WindowUiAuthority,
        draft: WindowPublicationDraft,
        attempts: Vec<SealedViewRenderAttempt>,
        pending_handlers: Vec<PendingWindowHandler>,
        pending_subscriptions: Vec<PendingWindowSubscription>,
        placement_plan: WindowPublicationPlacementPlan,
        sibling: S,
        cleanup_guard: WindowPublicationSiblingCleanupGuard,
    ) -> Result<
        (
            PreparedWindowPublication<'app, 'authority>,
            S,
            WindowPublicationSiblingCleanupGuard,
        ),
        WindowPublicationError,
    > {
        let preparation = WindowPublicationPreparation::with_placement_plan(
            draft,
            attempts,
            pending_handlers,
            pending_subscriptions,
            placement_plan,
        );
        let mut preparation =
            WindowPublicationSiblingPreparation::new(sibling, preparation, cleanup_guard);
        if !preparation.pair_is_exact() {
            return Err(WindowPublicationError::PublicationCleanupBarrierMismatch {
                publication: preparation.preparation_mut().id(),
            });
        }
        let sibling = preparation.sibling_cell();
        let parts = self.prepare_window_publication_parts_inner(
            authority,
            preparation.preparation_mut(),
            WindowPublicationPreparationKind::Ordinary,
            Some(sibling),
        )?;
        let (sibling, cleanup_guard) = preparation.finish();
        Ok((
            PreparedWindowPublication {
                app: Some(self),
                _authority: authority,
                id: parts.id,
                window: parts.window,
                attempt_pins: Some(parts.attempt_pins),
                handler_bindings: parts.handler_bindings,
                handler_binding_replacements: parts.handler_binding_replacements,
                external_ui_attribution: Some(parts.external_ui_attribution),
                cleanup_barrier: Some(parts.cleanup_barrier),
                active: true,
            },
            sibling,
            cleanup_guard,
        ))
    }

    /// Prepares one exact inactive replacement without publishing a Window head.
    #[doc(hidden)]
    pub fn prepare_extension_window_ui_reconstruction_publication(
        &mut self,
        authority: &WindowUiAuthority,
        draft: WindowPublicationDraft,
        attempts: Vec<SealedViewRenderAttempt>,
    ) -> Result<PreparedExtensionWindowPublication, WindowPublicationError> {
        self.prepare_extension_window_ui_reconstruction_publication_with_handlers_and_subscriptions(
            authority,
            draft,
            attempts,
            Vec::new(),
            Vec::new(),
        )
    }

    /// Prepares exact inactive replacement handlers and fresh Subscription sources.
    ///
    /// The returned candidate owns no `Application` borrow and exposes no publication or source
    /// activation operation.
    #[doc(hidden)]
    pub fn prepare_extension_window_ui_reconstruction_publication_with_handlers_and_subscriptions(
        &mut self,
        authority: &WindowUiAuthority,
        draft: WindowPublicationDraft,
        attempts: Vec<SealedViewRenderAttempt>,
        pending_handlers: Vec<PendingWindowHandler>,
        pending_subscriptions: Vec<PendingWindowSubscription>,
    ) -> Result<PreparedExtensionWindowPublication, WindowPublicationError> {
        let parts = self.prepare_window_publication_parts(
            authority,
            draft,
            attempts,
            pending_handlers,
            pending_subscriptions,
            WindowPublicationPreparationKind::ExtensionReconstruction,
        )?;
        Ok(PreparedExtensionWindowPublication::from_parts(parts))
    }

    /// Prepares an inactive reconstruction publication while owning its detached sibling cleanup
    /// order across rejection and unwind.
    #[doc(hidden)]
    #[allow(clippy::too_many_arguments)]
    pub fn prepare_extension_window_ui_reconstruction_publication_with_sibling_cleanup<S>(
        &mut self,
        authority: &WindowUiAuthority,
        draft: WindowPublicationDraft,
        attempts: Vec<SealedViewRenderAttempt>,
        pending_handlers: Vec<PendingWindowHandler>,
        pending_subscriptions: Vec<PendingWindowSubscription>,
        sibling: S,
        cleanup_guard: WindowPublicationSiblingCleanupGuard,
    ) -> Result<
        (
            PreparedExtensionWindowPublication,
            S,
            WindowPublicationSiblingCleanupGuard,
        ),
        WindowPublicationError,
    > {
        let preparation = WindowPublicationPreparation::new(
            draft,
            attempts,
            pending_handlers,
            pending_subscriptions,
        );
        let mut preparation =
            WindowPublicationSiblingPreparation::new(sibling, preparation, cleanup_guard);
        if !preparation.pair_is_exact() {
            return Err(WindowPublicationError::PublicationCleanupBarrierMismatch {
                publication: preparation.preparation_mut().id(),
            });
        }
        let sibling = preparation.sibling_cell();
        let parts = self.prepare_window_publication_parts_inner(
            authority,
            preparation.preparation_mut(),
            WindowPublicationPreparationKind::ExtensionReconstruction,
            Some(sibling),
        )?;
        let (sibling, cleanup_guard) = preparation.finish();
        Ok((
            PreparedExtensionWindowPublication::from_parts(parts),
            sibling,
            cleanup_guard,
        ))
    }

    fn prepare_window_publication_parts(
        &mut self,
        authority: &WindowUiAuthority,
        draft: WindowPublicationDraft,
        attempts: Vec<SealedViewRenderAttempt>,
        pending_handlers: Vec<PendingWindowHandler>,
        pending_subscriptions: Vec<PendingWindowSubscription>,
        kind: WindowPublicationPreparationKind,
    ) -> Result<PreparedWindowPublicationParts, WindowPublicationError> {
        let mut preparation = WindowPublicationPreparation::new(
            draft,
            attempts,
            pending_handlers,
            pending_subscriptions,
        );
        self.prepare_window_publication_parts_inner::<()>(authority, &mut preparation, kind, None)
    }

    fn prepare_window_publication_parts_inner<S>(
        &mut self,
        authority: &WindowUiAuthority,
        preparation: &mut WindowPublicationPreparation,
        kind: WindowPublicationPreparationKind,
        sibling: Option<Rc<RefCell<Option<S>>>>,
    ) -> Result<PreparedWindowPublicationParts, WindowPublicationError> {
        authority.validate(self)?;
        let runtime = preparation.runtime()?;
        if !Rc::ptr_eq(&runtime, self.runtime()) {
            return Err(WindowPublicationError::ForeignPublication {
                publication: preparation.id(),
            });
        }
        let reconstructing = preparation.admission().reconstruction().is_some();
        if reconstructing
            != matches!(
                kind,
                WindowPublicationPreparationKind::ExtensionReconstruction
            )
        {
            return Err(WindowPublicationError::PublicationAdmissionMismatch {
                publication: preparation.id(),
            });
        }
        runtime
            .validate_window_publication_admission(preparation.admission(), preparation.window())?;
        if reconstructing
            && preparation
                .pending_handlers()
                .iter()
                .any(PendingWindowHandler::is_window_root)
        {
            return Err(
                WindowPublicationError::ExtensionWindowUiReconstructionWindowRootHandlerUnsupported {
                    publication: preparation.id(),
                },
            );
        }
        let mut seen = HashSet::with_capacity(preparation.attempts().len());
        let mut attempt_owners = HashMap::with_capacity(preparation.attempts().len());
        for attempt in preparation.attempts() {
            if !attempt.admission.matches(preparation.admission()) {
                return Err(WindowPublicationError::PublicationAdmissionMismatch {
                    publication: preparation.id(),
                });
            }
            if !attempt
                .cleanup_barrier
                .matches(preparation.cleanup_barrier())
            {
                return Err(WindowPublicationError::PublicationCleanupBarrierMismatch {
                    publication: preparation.id(),
                });
            }
            self.runtime()
                .window_publications
                .borrow()
                .validate_attempt(preparation.id(), attempt)?;
            if !seen.insert(attempt.id.placement) {
                return Err(WindowPublicationError::DuplicatePlacement {
                    placement: attempt.id.placement,
                });
            }
            attempt_owners.insert(attempt.id, attempt.owner);
            if self.runtime().entity_revision(attempt.owner)? != attempt.owner_revision {
                return Err(WindowPublicationError::EntityRevisionChanged {
                    entity: attempt.owner,
                    placement: attempt.id.placement,
                });
            }
            if !self.runtime().entity_is_live(attempt.owner) {
                return Err(WindowPublicationError::StalePlacement {
                    placement: attempt.id.placement,
                });
            }
            for (entity, revision) in &attempt.entity_dependencies {
                if !self.runtime().entity_is_live(*entity)
                    || self.runtime().entity_revision(*entity)? != *revision
                {
                    return Err(WindowPublicationError::EntityRevisionChanged {
                        entity: *entity,
                        placement: attempt.id.placement,
                    });
                }
            }
            if self
                .runtime()
                .window_scope_resolution_stamp(attempt.window)?
                != attempt.scope_stamp
            {
                return Err(WindowPublicationError::ScopeResolutionChanged {
                    placement: attempt.id.placement,
                });
            }
            if attempt
                .resource_dependencies
                .iter()
                .copied()
                .any(|dependency| {
                    self.runtime()
                        .resource_dependency_state(dependency)
                        .map_or(true, |state| state != dependency.state())
                })
            {
                return Err(WindowPublicationError::ResourceDependencyChanged {
                    placement: attempt.id.placement,
                });
            }
            if attempt
                .extension_point_dependencies
                .iter()
                .any(|dependency| {
                    !self
                        .runtime()
                        .extension_point_dependency_is_current(dependency)
                })
            {
                return Err(WindowPublicationError::ExtensionPointDependencyChanged {
                    placement: attempt.id.placement,
                });
            }
        }

        if let Some(plan) = preparation.placement_plan() {
            if plan.publication != preparation.id()
                || plan.source_publication
                    != self
                        .runtime()
                        .window_publications
                        .borrow()
                        .head(preparation.window())
                        .ok_or(WindowPublicationError::PlacementPlanMismatch {
                            publication: preparation.id(),
                        })?
            {
                return Err(WindowPublicationError::PlacementPlanMismatch {
                    publication: preparation.id(),
                });
            }
            let snapshot = self
                .runtime()
                .window_publications
                .borrow()
                .prepare_placement_carry_forward(
                    preparation.id(),
                    plan.source_publication,
                    &plan.invalidated,
                    &plan.preserved,
                    &plan.retired,
                    &seen,
                )?;
            let carry_forward = self.prepare_placement_carry_forward(
                preparation.id(),
                preparation.window(),
                snapshot,
            )?;
            preparation.set_carry_forward(carry_forward);
        }

        let direct_handler_sites: Vec<_> = preparation
            .pending_handlers()
            .iter()
            .map(PendingWindowHandler::site_id)
            .collect();
        let mut handler_sites = HashSet::with_capacity(preparation.pending_handlers().len());
        let publication_window = preparation.window();
        for handler in preparation.pending_handlers() {
            handler.validate_for(
                &runtime,
                preparation.id(),
                publication_window,
                preparation.cleanup_barrier(),
                &attempt_owners,
            )?;
            if !handler_sites.insert(handler.site_id()) {
                return Err(WindowPublicationError::DuplicatePendingHandlerSite {
                    site: handler.site_id(),
                });
            }
            handler.prepare_install(&runtime)?;
        }

        let subscription_count = preparation.pending_subscriptions().len();
        if subscription_count != 0 && !self.has_execution_ports() {
            return Err(WindowPublicationError::SubscriptionExecutionUnavailable);
        }
        preparation
            .pending_handlers_mut()
            .try_reserve(subscription_count)
            .map_err(|_| WindowPublicationError::HandlerBindingCapacity {
                publication: preparation.id(),
            })?;
        let mut subscription_keys = HashSet::with_capacity(subscription_count);
        let mut subscription_parts = Vec::with_capacity(subscription_count);
        for subscription in preparation.pending_subscriptions() {
            subscription.validate_for(&runtime, preparation.id(), preparation.cleanup_barrier())?;
            let placement = subscription.placement();
            if !subscription_keys.insert((placement, subscription.key().clone())) {
                return Err(WindowPublicationError::DuplicateWindowSubscriptionKey {
                    placement,
                    key: subscription.key().clone(),
                });
            }
            let handler = subscription.handler();
            handler.validate_for(
                &runtime,
                preparation.id(),
                publication_window,
                preparation.cleanup_barrier(),
                &attempt_owners,
            )?;
            if !handler_sites.insert(handler.site_id()) {
                return Err(WindowPublicationError::DuplicatePendingHandlerSite {
                    site: handler.site_id(),
                });
            }
            handler.prepare_install(&runtime)?;
            subscription.prepare_source(&runtime)?;
        }
        for subscription in preparation.take_pending_subscriptions() {
            let (parts, handler) = subscription.into_parts();
            preparation.pending_handlers_mut().push(handler);
            subscription_parts.push(parts);
        }
        preparation.set_subscription_parts(subscription_parts);

        preparation
            .pending_handlers_mut()
            .sort_unstable_by_key(|handler| handler.site_id().sequence());
        let products = preparation.build_products();
        let pending_handlers = preparation.take_pending_handlers();
        let handler_batch = runtime.install_window_handlers(
            preparation.window(),
            preparation.id(),
            pending_handlers,
            sibling.as_ref().map(Rc::clone),
        )?;
        let mut handler_batch_cleanup =
            WindowPublicationSiblingPreCleanup::new(sibling.as_ref().map(Rc::clone));
        preparation.set_installed_handlers(handler_batch);
        handler_batch_cleanup.disarm();
        let mut products_by_site = preparation.installed_handlers().products_by_site();
        let installed_handler_bindings = direct_handler_sites
            .into_iter()
            .map(|site| {
                let product = products_by_site.remove(&site).ok_or(
                    WindowPublicationError::HandlerSiteAssociation {
                        publication: preparation.id(),
                    },
                )?;
                Ok(PreparedWindowHandlerBinding::new(
                    site,
                    product.binding,
                    match product.membership {
                        super::handler_binding::WindowHandlerMembership::WindowRoot { .. } => {
                            super::PreparedWindowHandlerInvocation::WindowRoot
                        }
                        super::handler_binding::WindowHandlerMembership::Placement(_) => {
                            super::PreparedWindowHandlerInvocation::Entity
                        }
                    },
                ))
            })
            .collect::<Result<Vec<_>, WindowPublicationError>>()?;
        let mut rebound = preparation.take_rebound_carry_forward(
            preparation.installed_handlers().published_products().len(),
        )?;
        if rebound.source_publication.is_some_and(|source| {
            self.runtime()
                .window_publications
                .borrow()
                .head(preparation.window())
                != Some(source)
        }) {
            return Err(WindowPublicationError::PlacementPlanMismatch {
                publication: preparation.id(),
            });
        }
        let mut subscription_origins: Vec<_> = preparation
            .subscription_parts()
            .iter()
            .map(|declaration| declaration.origin)
            .collect();
        subscription_origins.append(&mut rebound.subscription_origins);
        let mut subscription_bindings = Vec::with_capacity(preparation.subscription_parts().len());
        for declaration in preparation.take_subscription_parts() {
            let mut cleanup =
                WindowPublicationSiblingPreCleanup::new(sibling.as_ref().map(Rc::clone));
            let callback = products_by_site.remove(&declaration.callback_site).ok_or(
                WindowPublicationError::HandlerSiteAssociation {
                    publication: preparation.id(),
                },
            )?;
            debug_assert!(matches!(
                callback.membership,
                super::handler_binding::WindowHandlerMembership::Placement(_)
            ));
            subscription_bindings.push(PendingWindowSubscriptionBinding::new(
                declaration,
                callback.binding,
            ));
            cleanup.disarm();
        }
        let mut subscription_bindings_cleanup =
            WindowPublicationSiblingPreCleanup::new(sibling.as_ref().map(Rc::clone));
        if !products_by_site.is_empty() {
            return Err(WindowPublicationError::HandlerSiteAssociation {
                publication: preparation.id(),
            });
        }
        let subscription_batch = runtime.install_window_subscriptions(
            preparation.window(),
            preparation.id(),
            subscription_bindings,
            sibling.as_ref().map(Rc::clone),
        )?;
        let mut subscription_batch_cleanup =
            WindowPublicationSiblingPreCleanup::new(sibling.as_ref().map(Rc::clone));
        preparation.set_installed_subscriptions(subscription_batch);
        subscription_batch_cleanup.disarm();
        subscription_bindings_cleanup.disarm();
        let mut published_handlers = preparation.installed_handlers().published_products();
        published_handlers.append(&mut rebound.handlers);
        let mut published_subscriptions = preparation.installed_subscriptions().products().to_vec();
        published_subscriptions.append(&mut rebound.subscriptions);
        let mut retained_origins = Vec::new();
        for product in &products {
            retained_origins.push(self.runtime().entity_origin(product.owner)?);
            for (entity, _) in &product.entity_dependencies {
                retained_origins.push(self.runtime().entity_origin(*entity)?);
            }
            for dependency in &product.resource_dependencies {
                if let Some(slot) = dependency.resolved_slot() {
                    retained_origins.push(self.runtime().resources.borrow().origin(slot)?);
                }
            }
        }
        retained_origins.extend(
            published_handlers
                .iter()
                .map(|product| product.binding.handler_id().origin()),
        );
        retained_origins.extend(subscription_origins);
        let external_ui_attribution = WindowUiProductAttribution::from_runtime_origins(
            &runtime,
            preparation.window(),
            preparation.id(),
            retained_origins,
        )?;
        preparation.prepare_installed_product_commit(&runtime)?;
        let products = self
            .runtime()
            .window_publications
            .borrow_mut()
            .mark_prepared(
                preparation.id(),
                products,
                published_handlers,
                published_subscriptions,
                preparation.installed_subscriptions().new_sources(),
            )?;
        preparation.commit_installed_products(&runtime);
        self.runtime()
            .queue_owner_closes(products.removed_placement_owners);
        {
            let mut graph = self.runtime().resource_dependencies.borrow_mut();
            for (placement, dependencies) in products.resource_dependencies {
                graph.replace_view_placement(preparation.id(), placement, dependencies);
            }
        }
        let id = preparation.id();
        let window = preparation.window();
        let (attempt_pins, cleanup_barrier) = preparation.finish();
        Ok(PreparedWindowPublicationParts {
            runtime,
            id,
            window,
            attempt_pins,
            handler_bindings: installed_handler_bindings,
            handler_binding_replacements: rebound.replacements,
            external_ui_attribution,
            cleanup_barrier,
        })
    }

    #[doc(hidden)]
    pub fn window_publication_head(
        &self,
        window: ScopeId,
    ) -> Result<Option<WindowPublicationId>, WindowPublicationError> {
        if self.scope_kind(window)? != ScopeKind::Window {
            return Err(ScopeError::KindMismatch {
                scope: window,
                expected: ScopeKind::Window,
                actual: self.scope_kind(window)?,
            }
            .into());
        }
        Ok(self.runtime().window_publications.borrow().head(window))
    }

    #[cfg(test)]
    pub(crate) fn panic_next_window_publication_head_query_for_test(&self) {
        self.runtime()
            .window_publications
            .borrow()
            .panic_next_head_query_for_test();
    }

    /// Retires one exact current publication while preserving Window management and platform
    /// binding for post-close reconstruction.
    #[doc(hidden)]
    pub fn retire_extension_window_ui_publication(
        &mut self,
        target: ExtensionWindowUiRetirementTarget,
    ) -> Result<ExtensionWindowUiRetiredProduct, WindowPublicationError> {
        let coordinate = target.coordinate();
        if !target.matches_runtime(self.runtime())
            || !self.runtime().retire_current_window_ui_for_extension(
                coordinate.window(),
                coordinate.publication(),
            )
        {
            target.request_restart();
            return Err(
                WindowPublicationError::ExtensionWindowUiRetirementTargetUnavailable {
                    window: coordinate.window(),
                    publication: coordinate.publication(),
                },
            );
        }
        Ok(target.into_retired_product())
    }

    /// Invoke one handler only when its immutable binding belongs to the current Window head.
    #[doc(hidden)]
    pub fn invoke_window_typed_handler<P: 'static, R: 'static>(
        &mut self,
        binding: WindowHandlerBinding,
        expected_kind: WindowHandlerKindId,
        payload: P,
    ) -> Result<R, WindowPublicationError> {
        self.require_user_dispatch_open()?;
        let (handler, scope, route) =
            self.resolve_current_window_handler_invocation(binding, expected_kind)?;
        self.invoke_window_typed_handler_admitted(handler, route, scope, binding, payload)
            .map_err(WindowPublicationError::from)
    }

    /// Invoke one current Window handler with runtime-issued recovery attribution for the callback.
    #[doc(hidden)]
    pub fn invoke_window_typed_handler_with_admission<P: 'static, R: 'static>(
        &mut self,
        binding: WindowHandlerBinding,
        expected_kind: WindowHandlerKindId,
        admission: &mut crate::ui_integration::HandlerRequestAdmission,
        payload: P,
    ) -> Result<R, WindowPublicationError> {
        self.require_user_dispatch_open()?;
        let (handler, scope, route) =
            self.resolve_current_window_handler_invocation(binding, expected_kind)?;
        let recovery = admission
            .claim_reporter_for(self.runtime(), scope, binding)
            .ok_or(WindowPublicationError::StaleHandlerBinding { binding })?;
        self.invoke_window_typed_handler_admitted_with_recovery(
            handler, route, scope, binding, recovery, payload,
        )
        .map_err(WindowPublicationError::from)
    }

    fn resolve_current_window_handler_invocation(
        &self,
        binding: WindowHandlerBinding,
        expected_kind: WindowHandlerKindId,
    ) -> Result<(HandlerId, ScopeId, HandlerRoute), WindowPublicationError> {
        let (handler, scope) = self
            .runtime()
            .window_publications
            .borrow()
            .resolve_current_handler(binding, expected_kind)?;
        let route = {
            let handlers = self.runtime().handlers.borrow();
            let (origin, metadata) =
                handlers
                    .resolve(handler.slot)
                    .map_err(|error| match error {
                        TakeCodeError::Stale => HandlerError::Stale { handler },
                        TakeCodeError::Busy => HandlerError::Busy,
                    })?;
            if origin != handler.origin() {
                return Err(HandlerError::Stale { handler }.into());
            }
            metadata.require_window_binding(binding)?;
            metadata.route()
        };
        Ok((handler, scope, route))
    }

    pub(crate) fn validate_current_window_handler_for_ui_requests(
        &self,
        binding: WindowHandlerBinding,
        expected_kind: WindowHandlerKindId,
    ) -> Result<ScopeId, WindowPublicationError> {
        self.require_user_dispatch_open()?;
        let (handler, scope) = self
            .runtime()
            .window_publications
            .borrow()
            .resolve_current_handler(binding, expected_kind)?;
        let metadata = {
            let handlers = self.runtime().handlers.borrow();
            let (origin, metadata) =
                handlers
                    .resolve(handler.slot)
                    .map_err(|error| match error {
                        TakeCodeError::Stale => HandlerError::Stale { handler },
                        TakeCodeError::Busy => HandlerError::Busy,
                    })?;
            if origin != handler.origin() {
                return Err(HandlerError::Stale { handler }.into());
            }
            metadata.require_window_binding(binding)?;
            metadata
        };
        self.validate_origin(handler.origin())
            .map_err(HandlerError::Owner)?;
        match metadata.route().target() {
            HandlerTarget::Application => {}
            HandlerTarget::Entity(entity) if self.runtime().entity_is_live(entity) => {}
            HandlerTarget::Entity(_) => return Err(HandlerError::TargetStale.into()),
        }
        Ok(scope)
    }

    #[doc(hidden)]
    pub fn take_invalidated_view_placements(&mut self) -> Vec<InvalidatedViewPlacement> {
        self.runtime()
            .window_publications
            .borrow_mut()
            .take_invalidated()
    }

    pub(crate) fn try_take_invalidated_view_placements_for_window(
        &mut self,
        window: ScopeId,
    ) -> Result<Vec<InvalidatedViewPlacement>, ()> {
        self.runtime()
            .window_publications
            .borrow_mut()
            .try_take_invalidated_for_window(window)
            .map_err(|_| ())
    }

    /// Validate one exact current placement batch before a UI owner executes replacement code.
    ///
    /// The lifecycle is the only producer of the surrounding batch capability. This runtime
    /// check prevents an owner-crate adapter from widening stale, duplicate, foreign, or
    /// cross-publication coordinates into an ordinary Window rebuild.
    #[doc(hidden)]
    pub fn validate_current_view_placement_batch_for_ui(
        &self,
        publication: WindowPublicationId,
        placements: &[ViewPlacementId],
    ) -> Result<(), WindowPublicationError> {
        self.require_user_dispatch_open()?;
        if placements.is_empty() {
            return Err(WindowPublicationError::StalePublication { publication });
        }
        let publications = self.runtime().window_publications.borrow();
        let window = publications.publication_window(publication)?;
        if publications.head(window) != Some(publication) {
            return Err(WindowPublicationError::StalePublication { publication });
        }
        for (index, placement) in placements.iter().copied().enumerate() {
            if placements[..index].contains(&placement) {
                return Err(WindowPublicationError::DuplicatePlacement { placement });
            }
            if !publications.is_current(publication, placement) {
                return Err(WindowPublicationError::StalePlacement { placement });
            }
        }
        Ok(())
    }

    /// Reports whether one queued placement is still a live member of its current publication.
    ///
    /// Detached coordinates remain observable through the low-level invalidation queue for
    /// teardown diagnostics; lifecycle frame admission filters them before constructing an exact
    /// republish batch.
    #[doc(hidden)]
    pub fn current_view_placement_is_live_for_ui(
        &self,
        publication: WindowPublicationId,
        placement: ViewPlacementId,
    ) -> bool {
        self.runtime()
            .window_publications
            .borrow()
            .is_current(publication, placement)
    }

    /// Queue one exact current placement after a code-free UI phase changes its requested product.
    ///
    /// This owner-crate bridge deliberately accepts only runtime-issued opaque coordinates. Stale,
    /// detached, foreign, or no-longer-current coordinates are ignored before they can schedule a
    /// replacement publication.
    #[doc(hidden)]
    pub fn invalidate_current_view_placement_for_ui(
        &self,
        publication: WindowPublicationId,
        placement: ViewPlacementId,
    ) -> bool {
        let mut publications = self.runtime().window_publications.borrow_mut();
        if !publications.is_current(publication, placement) {
            return false;
        }
        publications.invalidate_view_placement(publication, placement);
        true
    }

    pub(crate) fn restore_invalidated_view_placements(
        &mut self,
        invalidated: impl IntoIterator<Item = InvalidatedViewPlacement>,
    ) {
        self.runtime()
            .window_publications
            .borrow_mut()
            .restore_invalidated(invalidated);
    }
}

impl RuntimeInner {
    fn release_initial_window_publication_attempt(
        &self,
        window: ScopeId,
        publication: WindowPublicationId,
    ) {
        let recovery = self.window_enrollment_recovery_state();
        if recovery == WindowEnrollmentRecoveryState::Contended {
            self.record_window_enrollment_recovery(window, publication);
            return;
        }
        let Ok(mut publications) = self.window_publications.try_borrow_mut() else {
            self.record_window_enrollment_recovery(window, publication);
            return;
        };
        publications.release_initial_publication_attempt(window, publication);
        if recovery == WindowEnrollmentRecoveryState::Clear {
            publications.release_uncommitted_window_if_empty(window);
        }
    }

    fn cleanup_window_publication_code(
        &self,
        window: ScopeId,
        publication: WindowPublicationId,
        handlers: impl IntoIterator<Item = HandlerId>,
    ) {
        let activators_released = self.release_retained_window_subscription_activators(publication);
        self.cleanup_window_handlers_after(
            window,
            publication,
            handlers,
            !activators_released,
            crate::restart::RuntimeRestartReason::UiPublicationRetirementFailed {
                window,
                publication,
            },
        );
    }

    pub(crate) fn validate_window_publication_admission(
        &self,
        admission: &WindowPublicationAdmission,
        window: ScopeId,
    ) -> Result<(), WindowPublicationError> {
        let Some(reconstruction) = admission.reconstruction() else {
            return self
                .require_user_dispatch_open()
                .map_err(WindowPublicationError::from);
        };
        let coordinate = reconstruction.coordinate();
        let gate_is_exact = matches!(
            self.require_user_dispatch_open(),
            Err(crate::restart::RuntimeEntryError::ExtensionClosing)
        );
        let graph_revision_matches = self.extensions.borrow().revision == reconstruction.revision();
        let transaction_matches = self
            .extension_transactions
            .borrow()
            .matches_window_ui_reconstruction_admission(reconstruction);
        let publications = self.window_publications.borrow();
        let window_matches = coordinate.window() == window;
        let publication_retired =
            !publications.contains_publication(coordinate.source_publication());
        let window_is_detached = publications.head(window).is_none();
        let window_is_managed = publications.is_ui_managed(window);
        let window_is_bound = publications.platform_window_for_scope(window).is_ok();
        drop(publications);
        if reconstruction.matches_runtime(self)
            && gate_is_exact
            && graph_revision_matches
            && transaction_matches
            && window_matches
            && publication_retired
            && window_is_detached
            && window_is_managed
            && window_is_bound
        {
            return Ok(());
        }
        reconstruction.request_restart();
        Err(
            WindowPublicationError::ExtensionWindowUiReconstructionTargetUnavailable {
                window: coordinate.window(),
                source_publication: coordinate.source_publication(),
            },
        )
    }

    pub(crate) fn validate_committed_window_publication_reconstruction_admission(
        &self,
        admission: &ExtensionWindowUiReconstructionAdmission,
        window: ScopeId,
        publication: WindowPublicationId,
    ) -> Result<(), WindowPublicationError> {
        self.validate_committed_window_publication_reconstruction_admission_inner(
            admission,
            None,
            window,
            publication,
        )
    }

    pub(crate) fn validate_committed_window_publication_reconstruction_admission_against_expectation(
        &self,
        admission: &ExtensionWindowUiReconstructionAdmission,
        expectation: &super::authority::ExtensionWindowUiReconstructionExpectation,
        window: ScopeId,
        publication: WindowPublicationId,
    ) -> Result<(), WindowPublicationError> {
        self.validate_committed_window_publication_reconstruction_admission_inner(
            admission,
            Some(expectation),
            window,
            publication,
        )
    }

    fn validate_committed_window_publication_reconstruction_admission_inner(
        &self,
        admission: &ExtensionWindowUiReconstructionAdmission,
        expectation: Option<&super::authority::ExtensionWindowUiReconstructionExpectation>,
        window: ScopeId,
        publication: WindowPublicationId,
    ) -> Result<(), WindowPublicationError> {
        let coordinate = admission.coordinate();
        let gate_is_exact = matches!(
            self.require_user_dispatch_open(),
            Err(crate::restart::RuntimeEntryError::ExtensionClosing)
        );
        let graph_revision_matches = self.extensions.borrow().revision == admission.revision();
        let transaction_matches = expectation.map_or_else(
            || {
                self.extension_transactions
                    .borrow()
                    .matches_window_ui_reconstruction_admission(admission)
            },
            |expectation| expectation.matches_admission(admission),
        );
        let publications = self.window_publications.borrow();
        let window_matches = coordinate.window() == window;
        let publication_retired =
            !publications.contains_publication(coordinate.source_publication());
        let replacement_is_current = publications.head(window) == Some(publication);
        let replacement_matches_window = publications.publication_window(publication) == Ok(window);
        let window_is_managed = publications.is_ui_managed(window);
        drop(publications);
        if admission.matches_runtime(self)
            && gate_is_exact
            && graph_revision_matches
            && transaction_matches
            && window_matches
            && publication_retired
            && replacement_is_current
            && replacement_matches_window
            && window_is_managed
        {
            return Ok(());
        }
        admission.request_restart();
        Err(
            WindowPublicationError::ExtensionWindowUiReconstructionTargetUnavailable {
                window: coordinate.window(),
                source_publication: coordinate.source_publication(),
            },
        )
    }

    pub(crate) fn validate_committed_window_publication_reconstruction_source_admission(
        &self,
        admission: &ExtensionWindowUiReconstructionAdmission,
        window: ScopeId,
        publication: WindowPublicationId,
        platform_window: AppWindowId,
    ) -> Result<(), WindowPublicationError> {
        self.validate_committed_window_publication_reconstruction_admission(
            admission,
            window,
            publication,
        )?;
        self.validate_committed_window_publication_reconstruction_platform_window(
            admission,
            window,
            platform_window,
        )
    }

    pub(crate) fn validate_committed_window_publication_reconstruction_source_admission_against_expectation(
        &self,
        admission: &ExtensionWindowUiReconstructionAdmission,
        expectation: &super::authority::ExtensionWindowUiReconstructionExpectation,
        window: ScopeId,
        publication: WindowPublicationId,
        platform_window: AppWindowId,
    ) -> Result<(), WindowPublicationError> {
        self.validate_committed_window_publication_reconstruction_admission_against_expectation(
            admission,
            expectation,
            window,
            publication,
        )?;
        self.validate_committed_window_publication_reconstruction_platform_window(
            admission,
            window,
            platform_window,
        )
    }

    fn validate_committed_window_publication_reconstruction_platform_window(
        &self,
        admission: &ExtensionWindowUiReconstructionAdmission,
        window: ScopeId,
        platform_window: AppWindowId,
    ) -> Result<(), WindowPublicationError> {
        if self
            .window_publications
            .borrow()
            .platform_window_for_scope(window)
            == Ok(platform_window)
        {
            return Ok(());
        }
        let coordinate = admission.coordinate();
        admission.request_restart();
        Err(
            WindowPublicationError::ExtensionWindowUiReconstructionTargetUnavailable {
                window: coordinate.window(),
                source_publication: coordinate.source_publication(),
            },
        )
    }

    pub(crate) fn validate_committed_window_publication_reconstruction_liveness_checkpoint(
        &self,
        admission: &ExtensionWindowUiReconstructionAdmission,
        window: ScopeId,
        publication: WindowPublicationId,
    ) -> Result<(), WindowPublicationError> {
        self.validate_committed_window_publication_reconstruction_admission(
            admission,
            window,
            publication,
        )?;
        self.validate_committed_window_publication_reconstruction_members(
            admission,
            window,
            publication,
        )
    }

    pub(crate) fn validate_committed_window_publication_reconstruction_liveness_against_expectation(
        &self,
        admission: &ExtensionWindowUiReconstructionAdmission,
        expectation: &super::authority::ExtensionWindowUiReconstructionExpectation,
        window: ScopeId,
        publication: WindowPublicationId,
    ) -> Result<(), WindowPublicationError> {
        self.validate_committed_window_publication_reconstruction_admission_against_expectation(
            admission,
            expectation,
            window,
            publication,
        )?;
        self.validate_committed_window_publication_reconstruction_members(
            admission,
            window,
            publication,
        )
    }

    pub(crate) fn validate_extension_window_ui_finalization_window_set(
        &self,
        expectation: &ExtensionWindowUiReconstructionFinalizationExpectation,
    ) -> Result<(), WindowPublicationError> {
        let result = (|| {
            let expected = expectation.windows();
            let scopes = self.resource_scopes.borrow();
            let store = self.window_publications.borrow();
            let managed = store.managed_window_scopes();
            if managed.len() != expected.len() {
                return Err(WindowPublicationError::ExtensionWindowUiParticipantMismatch);
            }
            for (index, window) in expected.iter().copied().enumerate() {
                if expected[..index].iter().any(|prior| {
                    prior.window_scope() == window.window_scope()
                        || prior.scope_key() == window.scope_key()
                        || prior.platform_window() == window.platform_window()
                }) || !managed.contains(&window.window_scope())
                    || !scopes
                        .key(window.window_scope())
                        .is_ok_and(|key| key == window.scope_key())
                    || scopes
                        .validate_window_attachment_coordinate(window.attachment())
                        .is_err()
                    || store.platform_window_for_scope(window.window_scope())
                        != Ok(window.platform_window())
                    || store.scope_for_platform_window(window.platform_window())
                        != Ok(window.window_scope())
                {
                    return Err(WindowPublicationError::ExtensionWindowUiParticipantMismatch);
                }
                let expected_head = match (
                    window.is_retirement_target(),
                    window.source_publication(),
                    window.replacement_publication(),
                ) {
                    (true, Some(_), Some(replacement)) => Some(replacement),
                    (false, source, None) => source,
                    _ => {
                        return Err(WindowPublicationError::ExtensionWindowUiParticipantMismatch);
                    }
                };
                if store.head(window.window_scope()) != expected_head {
                    return Err(WindowPublicationError::ExtensionWindowUiParticipantMismatch);
                }
            }
            Ok(())
        })();
        if result.is_err() {
            expectation.request_restart();
        }
        result
    }

    pub(crate) fn validate_preserved_window_publication_finalization_liveness(
        &self,
        expectation: &ExtensionWindowUiReconstructionFinalizationExpectation,
        window: ScopeId,
        publication: WindowPublicationId,
    ) -> Result<(), WindowPublicationError> {
        let admitted = expectation.windows().iter().any(|candidate| {
            !candidate.is_retirement_target()
                && candidate.window_scope() == window
                && candidate.source_publication() == Some(publication)
                && candidate.replacement_publication().is_none()
        });
        let members_are_live = admitted
            && self
                .window_publications
                .borrow()
                .reconstruction_members_are_live_at_checkpoint(
                    publication,
                    window,
                    |entity, revision| {
                        self.entity_is_live(entity) && self.entity_revision(entity) == Ok(revision)
                    },
                    |owner| {
                        self.owner_kind(owner) == Ok(OwnerKind::ViewPlacement)
                            && self
                                .owner_origin(owner)
                                .is_ok_and(|origin| self.validate_origin(origin).is_ok())
                    },
                );
        if !members_are_live
            || self
                .validate_active_window_subscription_sources_for_publication(window, publication)
                .is_err()
        {
            expectation.request_restart();
            return Err(
                WindowPublicationError::ExtensionWindowUiReconstructionTargetUnavailable {
                    window,
                    source_publication: publication,
                },
            );
        }
        Ok(())
    }

    pub(in crate::window_publication) fn pin_preserved_window_publication_finalization_entities(
        &self,
        expectation: &ExtensionWindowUiReconstructionFinalizationExpectation,
        window: ScopeId,
        publication: WindowPublicationId,
    ) -> Result<PreparedPinBatch, WindowPublicationError> {
        struct PinAcquisitionFailure<'a> {
            expectation: &'a ExtensionWindowUiReconstructionFinalizationExpectation,
            armed: bool,
        }

        impl Drop for PinAcquisitionFailure<'_> {
            fn drop(&mut self) {
                if self.armed {
                    self.expectation.request_restart();
                }
            }
        }

        let mut pins = Vec::new();
        // Declared after `pins` so the exact reconstruction fault wins before partial pin cleanup.
        let mut failure = PinAcquisitionFailure {
            expectation,
            armed: true,
        };
        self.validate_preserved_window_publication_finalization_liveness(
            expectation,
            window,
            publication,
        )?;
        let placements = self
            .window_publications
            .borrow()
            .reconstruction_entity_dependencies_at_checkpoint(publication, window)
            .ok_or(WindowPublicationError::StalePublication { publication })?;
        pins.try_reserve_exact(placements.len())
            .map_err(|_| WindowPublicationError::PublicationCapacity { publication })?;
        for placement in placements {
            if self.entity_revision(placement.owner)? != placement.owner_revision {
                return Err(WindowPublicationError::StalePublication { publication });
            }
            let owner = self.pin_entity_for_render(placement.owner)?;
            let mut placement_pins =
                RenderPinBatch::new(self.weak_self(), window, publication, owner);
            placement_pins.reserve_sources(placement.entity_dependencies.len());
            for (entity, revision) in placement.entity_dependencies {
                if self.entity_revision(entity)? != revision {
                    return Err(WindowPublicationError::StalePublication { publication });
                }
                placement_pins.push_source(self.pin_entity_for_render(entity)?);
            }
            pins.push(placement_pins);
        }
        self.validate_preserved_window_publication_finalization_liveness(
            expectation,
            window,
            publication,
        )?;
        failure.armed = false;
        Ok(PreparedPinBatch::new(pins))
    }

    fn validate_committed_window_publication_reconstruction_members(
        &self,
        admission: &ExtensionWindowUiReconstructionAdmission,
        window: ScopeId,
        publication: WindowPublicationId,
    ) -> Result<(), WindowPublicationError> {
        let members_are_live = self
            .window_publications
            .borrow()
            .reconstruction_members_are_live_at_checkpoint(
                publication,
                window,
                |entity, revision| {
                    self.entity_is_live(entity) && self.entity_revision(entity) == Ok(revision)
                },
                |owner| {
                    self.owner_kind(owner) == Ok(OwnerKind::ViewPlacement)
                        && self
                            .owner_origin(owner)
                            .is_ok_and(|origin| self.validate_origin(origin).is_ok())
                },
            );
        if members_are_live {
            return Ok(());
        }
        let coordinate = admission.coordinate();
        admission.request_restart();
        Err(
            WindowPublicationError::ExtensionWindowUiReconstructionTargetUnavailable {
                window: coordinate.window(),
                source_publication: coordinate.source_publication(),
            },
        )
    }

    pub(super) fn pin_committed_window_publication_reconstruction_entities(
        &self,
        admission: &ExtensionWindowUiReconstructionAdmission,
        window: ScopeId,
        publication: WindowPublicationId,
    ) -> Result<PreparedPinBatch, WindowPublicationError> {
        self.pin_committed_window_publication_reconstruction_entities_inner(
            admission,
            window,
            publication,
        )
    }

    fn pin_committed_window_publication_reconstruction_entities_inner(
        &self,
        admission: &ExtensionWindowUiReconstructionAdmission,
        window: ScopeId,
        publication: WindowPublicationId,
    ) -> Result<PreparedPinBatch, WindowPublicationError> {
        struct PinAcquisitionFailure<'a> {
            admission: &'a ExtensionWindowUiReconstructionAdmission,
            armed: bool,
        }

        impl PinAcquisitionFailure<'_> {
            fn disarm(&mut self) {
                self.armed = false;
            }
        }

        impl Drop for PinAcquisitionFailure<'_> {
            fn drop(&mut self) {
                if self.armed {
                    self.admission.request_restart();
                }
            }
        }

        let mut pins = Vec::new();
        // Declared after `pins` so exact reconstruction failure wins before partial pin cleanup.
        let mut failure = PinAcquisitionFailure {
            admission,
            armed: true,
        };
        self.validate_committed_window_publication_reconstruction_liveness_checkpoint(
            admission,
            window,
            publication,
        )?;
        let placements = self
            .window_publications
            .borrow()
            .reconstruction_entity_dependencies_at_checkpoint(publication, window)
            .ok_or(WindowPublicationError::StalePublication { publication })?;
        pins.try_reserve_exact(placements.len())
            .map_err(|_| WindowPublicationError::PublicationCapacity { publication })?;
        for placement in placements {
            if self.entity_revision(placement.owner)? != placement.owner_revision {
                return Err(WindowPublicationError::StalePublication { publication });
            }
            let owner = self.pin_entity_for_render(placement.owner)?;
            let mut placement_pins =
                RenderPinBatch::new(self.weak_self(), window, publication, owner);
            placement_pins.reserve_sources(placement.entity_dependencies.len());
            for (entity, revision) in placement.entity_dependencies {
                if self.entity_revision(entity)? != revision {
                    return Err(WindowPublicationError::StalePublication { publication });
                }
                placement_pins.push_source(self.pin_entity_for_render(entity)?);
            }
            pins.push(placement_pins);
        }
        self.validate_committed_window_publication_reconstruction_liveness_checkpoint(
            admission,
            window,
            publication,
        )?;
        failure.disarm();
        Ok(PreparedPinBatch::new(pins))
    }

    pub(crate) fn validate_view_render_attempt_admission(
        &self,
        admission: &WindowPublicationAdmission,
        window: ScopeId,
        publication: WindowPublicationId,
        attempt: super::RenderAttemptId,
    ) -> Result<(), WindowPublicationError> {
        self.validate_window_publication_admission(admission, window)?;
        if admission.reconstruction().is_none() {
            return Ok(());
        }
        self.window_publications
            .borrow()
            .validate_open_attempt(publication, window, attempt)
    }

    pub(crate) fn record_unsatisfied_resource_interest(
        &self,
        publication: WindowPublicationId,
        attempt: super::RenderAttemptId,
        request_scope: ScopeId,
        resource: ResourceId,
        resolution_stamp: u64,
    ) {
        if !self
            .window_scope_resolution_stamp(request_scope)
            .is_ok_and(|current| current == resolution_stamp)
        {
            return;
        }
        self.window_publications
            .borrow_mut()
            .record_unsatisfied_resource_interest(
                publication,
                attempt,
                request_scope,
                resource,
                resolution_stamp,
            );
    }

    pub(crate) fn clear_unsatisfied_resource_interest(
        &self,
        publication: WindowPublicationId,
        attempt: super::RenderAttemptId,
        resource: ResourceId,
    ) {
        self.window_publications
            .borrow_mut()
            .clear_unsatisfied_resource_interest(publication, attempt, resource);
    }

    pub(crate) fn invalidate_unsatisfied_resource_interests_for_resources(
        &self,
        resources: &HashSet<ResourceId>,
    ) {
        let candidates = self
            .window_publications
            .borrow()
            .unsatisfied_resource_interest_candidates(resources);
        let eligible = candidates
            .into_iter()
            .filter(|candidate| {
                self.window_scope_resolution_stamp(candidate.request_scope)
                    .is_ok_and(|stamp| stamp == candidate.resolution_stamp)
                    && self
                        .resource_dependency_state(ResourceDependency::new(
                            candidate.request_scope,
                            candidate.resource,
                            ResourceObservationState::Missing,
                        ))
                        .is_ok_and(|state| state != ResourceObservationState::Missing)
            })
            .collect::<Vec<_>>();
        self.window_publications
            .borrow_mut()
            .schedule_unsatisfied_resource_interests(&eligible);
    }

    pub(crate) fn clear_unsatisfied_resource_interests_for_scopes(
        &self,
        scopes: &HashSet<ScopeId>,
    ) {
        self.window_publications
            .borrow_mut()
            .clear_unsatisfied_resource_interests_for_scopes(scopes);
    }

    pub(crate) fn ui_window_scope_for_platform_window_cleanup(
        &self,
        platform_window: AppWindowId,
    ) -> Result<ScopeId, WindowPublicationError> {
        self.window_publications
            .borrow()
            .scope_for_platform_window(platform_window)
    }

    pub(super) fn release_or_abandon_window_ui_authority(&self) {
        let abandoned = {
            let mut publications = self.window_publications.borrow_mut();
            let abandoned = publications.has_managed_windows();
            if abandoned {
                publications.fail_close_ui_managed_heads();
            }
            publications.release_ui_authority();
            abandoned
        };
        if abandoned {
            self.poison_owner(self.root_origin().owner());
            self.request_restart(crate::restart::RuntimeRestartReason::UiRuntimeAbandoned);
        }
    }

    pub(super) fn abandon_window_ui_authority(&self) {
        {
            let mut publications = self.window_publications.borrow_mut();
            publications.fail_close_ui_managed_heads();
            publications.release_ui_authority();
        }
        self.poison_owner(self.root_origin().owner());
        self.request_restart(crate::restart::RuntimeRestartReason::UiRuntimeAbandoned);
    }

    pub(super) fn abort_window_publication(&self, publication: WindowPublicationId) {
        let aborted = self.window_publications.borrow_mut().abort(publication);
        if let Some(aborted) = aborted {
            self.resource_dependencies
                .borrow_mut()
                .remove_publication(publication);
            self.abort_prepared_window_subscription_sources(
                aborted.window,
                publication,
                &aborted.subscription_sources,
            );
            self.fence_owner_closes(aborted.placement_owners);
            self.cleanup_window_publication_code(
                aborted.window,
                publication,
                aborted
                    .handlers
                    .into_iter()
                    .map(WindowHandlerBinding::handler_id),
            );
            self.reap_window_publication_owner_closures(aborted.window, publication);
        }
    }

    pub(super) fn publish_window_publication(
        &self,
        publication: WindowPublicationId,
    ) -> Option<WindowPublicationId> {
        self.window_publications
            .borrow_mut()
            .publish_head(publication)
    }

    pub(super) fn finish_window_publication_swap(
        &self,
        publication: WindowPublicationId,
        retired: Option<WindowPublicationId>,
    ) {
        if let Some(retired_id) = retired {
            self.resource_dependencies
                .borrow_mut()
                .remove_publication(retired_id);
            let retired_products = self
                .window_publications
                .borrow_mut()
                .remove_retired(retired_id);
            if let Some(retired_products) = retired_products {
                self.begin_window_subscription_retirement(
                    Some(publication),
                    retired_products.subscription_sources.iter().copied(),
                );
                self.fence_owner_closes(retired_products.placement_owners);
                self.cleanup_window_publication_code(
                    retired_products.window,
                    retired_id,
                    retired_products
                        .handlers
                        .into_iter()
                        .map(WindowHandlerBinding::handler_id),
                );
                self.reap_window_publication_owner_closures(retired_products.window, retired_id);
            }
        }
    }

    pub(super) fn retire_current_window_ui_for_extension(
        &self,
        window: ScopeId,
        publication: WindowPublicationId,
    ) -> bool {
        let Some(products) = self
            .window_publications
            .borrow_mut()
            .retire_current_for_extension(window, publication)
        else {
            return false;
        };
        self.resource_dependencies
            .borrow_mut()
            .remove_publication(publication);
        self.begin_window_subscription_retirement(
            None,
            products.subscription_sources.iter().copied(),
        );
        self.fence_owner_closes(products.placement_owners);
        self.cleanup_window_publication_code(
            window,
            publication,
            products
                .handlers
                .into_iter()
                .map(WindowHandlerBinding::handler_id),
        );
        self.reap_window_publication_owner_closures(window, publication);
        true
    }

    pub(crate) fn invalidate_view_placements_for_entity(&self, entity: EntityId) {
        self.window_publications
            .borrow_mut()
            .invalidate_entity(entity);
    }

    pub(crate) fn release_view_placements_for_entity(&self, entity: EntityId) {
        self.window_publications.borrow_mut().detach_entity(entity);
    }

    pub(crate) fn begin_window_publication_retirements(
        &self,
        windows: &[ScopeId],
    ) -> Vec<(ScopeId, Vec<OwnerId>)> {
        let removed = windows
            .iter()
            .copied()
            .map(|window| {
                (
                    window,
                    self.window_publications
                        .borrow_mut()
                        .begin_window_retirement(window),
                )
            })
            .collect::<Vec<_>>();

        {
            let mut dependencies = self.resource_dependencies.borrow_mut();
            for (_, products) in &removed {
                for (publication, _, _) in &products.publications {
                    dependencies.remove_publication(*publication);
                }
            }
        }
        self.fence_owner_closes(
            removed
                .iter()
                .flat_map(|(_, products)| products.placement_owners.iter().copied()),
        );
        self.begin_window_subscription_retirement(
            None,
            removed
                .iter()
                .flat_map(|(_, products)| products.publications.iter())
                .flat_map(|(_, _, sources)| sources.iter().copied()),
        );
        for (window, products) in &removed {
            for (publication, bindings, _) in &products.publications {
                self.cleanup_window_publication_code(
                    *window,
                    *publication,
                    bindings.iter().map(|binding| binding.handler_id()),
                );
            }
        }
        if let Err(panic) = catch_unwind(AssertUnwindSafe(|| self.reap_pending_owner_closures())) {
            let _ = dispose_panic_payload(panic);
            if let Some((window, _)) = removed.first() {
                self.request_restart(
                    crate::restart::RuntimeRestartReason::UiWindowShutdownPanicked {
                        window: *window,
                    },
                );
            }
        }

        removed
            .into_iter()
            .map(|(window, products)| (window, products.placement_owners))
            .collect()
    }

    pub(crate) fn finish_window_publication_retirement(&self, window: ScopeId) {
        self.window_publications
            .borrow_mut()
            .finish_window_retirement(window);
    }

    pub(crate) fn close_window_publication_state(&self, window: ScopeId) {
        let _ = self.begin_window_publication_retirements(std::slice::from_ref(&window));
        self.finish_window_publication_retirement(window);
    }

    fn reap_window_publication_owner_closures(
        &self,
        window: ScopeId,
        publication: WindowPublicationId,
    ) {
        if let Err(panic) = catch_unwind(AssertUnwindSafe(|| self.reap_pending_owner_closures())) {
            let _ = dispose_panic_payload(panic);
            self.request_restart(
                crate::restart::RuntimeRestartReason::UiPublicationRetirementFailed {
                    window,
                    publication,
                },
            );
        }
    }
}
