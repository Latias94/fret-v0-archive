use std::any::TypeId;
use std::collections::HashSet;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::rc::Rc;

use crate::application::{
    Application, OwnerReapDeferralGuard, PanicPayload, PendingUiWindowShutdown,
    PendingUiWindowShutdownTarget, RuntimeInner, remember_first_panic,
};
use crate::census::{CodeCarrierKind, CodeLease};
use crate::entity::EntityId;
use crate::extension::{
    ActiveScopeResourceMutationQuery, ExtensionChildSessionError, ExtensionError,
    ExtensionRestartReason, ExtensionScopeTarget,
};
use crate::owner::{CodeOrigin, OwnerError, OwnerId, OwnerKind, OwnerState};
use crate::task::dispose_panic_payload;
use crate::window_publication::{
    WindowPublicationAdmission, WindowPublicationError, WindowUiAuthority,
};

use super::{
    OwnedResourceDescriptor, PreparedScopeCommit, PreparedScopeOpen, RejectedPreparedScopeOpen,
    RejectedResource, Resource, ResourceChange, ResourceCodecError, ResourceDependency,
    ResourceDependencyError, ResourceError, ResourceMigrationRegistry, ResourceMutation,
    ResourceMutationError, ResourceObservation, ResourceObservationState,
    ResourceProviderAuthority, ResourceRestoreDisposition, ResourceRestoreError, ResourceRetention,
    ResourceSchemaSnapshot, ResourceSlot, ResourceSlotId, ResourceSnapshot, ResourceSnapshotError,
    RestoreResourceError, ScopeClosePlan, ScopeError, ScopeId, ScopeKey, ScopeKind, TakenResource,
    WindowAttachmentCoordinate, WorkspaceClosePolicy,
};

impl Application {
    pub fn app_scope(&self) -> ScopeId {
        self.runtime().resource_scopes.borrow().app_scope()
    }

    pub(crate) fn resolve_extension_scope_target(
        &self,
        target: ExtensionScopeTarget,
    ) -> Result<ScopeId, ScopeError> {
        self.runtime()
            .resource_scopes
            .borrow()
            .resolve_key(target.kind(), target.key())
    }

    pub fn create_workspace_scope(
        &mut self,
        key: ScopeKey,
        name: impl AsRef<str>,
    ) -> Result<ScopeId, ScopeError> {
        let prepared = self.prepare_workspace_scope(key, name)?;
        self.commit_prepared_scope(prepared)
    }

    pub(crate) fn prepare_workspace_scope(
        &mut self,
        key: ScopeKey,
        name: impl AsRef<str>,
    ) -> Result<PreparedScopeOpen, ScopeError> {
        self.require_user_dispatch_open()?;
        let owner = self.create_resource_scope_owner()?;
        let result = self
            .runtime()
            .resource_scopes
            .borrow_mut()
            .prepare_workspace(key, name, owner);
        if result.is_err() {
            self.discard_resource_scope_owner(owner);
        }
        result
    }

    pub fn create_window_scope(
        &mut self,
        key: ScopeKey,
        name: impl AsRef<str>,
        workspace: Option<ScopeId>,
    ) -> Result<ScopeId, ScopeError> {
        let prepared = self.prepare_window_scope(key, name, workspace)?;
        self.commit_prepared_scope(prepared)
    }

    pub(crate) fn prepare_window_scope(
        &mut self,
        key: ScopeKey,
        name: impl AsRef<str>,
        workspace: Option<ScopeId>,
    ) -> Result<PreparedScopeOpen, ScopeError> {
        self.require_user_dispatch_open()?;
        let owner = self.create_resource_scope_owner()?;
        let result = self
            .runtime()
            .resource_scopes
            .borrow_mut()
            .prepare_window(key, name, owner, workspace);
        if result.is_err() {
            self.discard_resource_scope_owner(owner);
        }
        result
    }

    pub(crate) fn commit_prepared_scope(
        &mut self,
        prepared: PreparedScopeOpen,
    ) -> Result<ScopeId, ScopeError> {
        self.commit_prepared_scope_with_extension_factories(prepared)
    }

    pub(crate) fn prepare_scope_commit(
        &mut self,
        prepared: PreparedScopeOpen,
    ) -> Result<PreparedScopeCommit, ScopeError> {
        let rejected = match self
            .runtime()
            .resource_scopes
            .borrow()
            .prepare_commit(prepared)
        {
            Ok(prepared) => return Ok(prepared),
            Err(rejected) => rejected,
        };
        Err(self.abort_rejected_scope_open(rejected))
    }

    pub(crate) fn publish_scope_commit(&self, prepared: &PreparedScopeCommit) -> ScopeId {
        self.runtime()
            .resource_scopes
            .borrow_mut()
            .commit_open(prepared)
    }

    pub(crate) fn abort_scope_commit_record(
        &self,
        prepared: &PreparedScopeCommit,
    ) -> Result<OwnerId, ScopeError> {
        self.runtime()
            .resource_scopes
            .borrow_mut()
            .abort_commit(prepared)
    }

    fn abort_rejected_scope_open(&mut self, rejected: RejectedPreparedScopeOpen) -> ScopeError {
        let (reason, prepared) = rejected.into_parts();
        let owner = self
            .runtime()
            .resource_scopes
            .borrow_mut()
            .abort_open(prepared)
            .expect("a rejected prepared scope must retain exact abort authority");
        self.discard_resource_scope_owner(owner);
        reason
    }

    #[allow(
        dead_code,
        reason = "the U8a scope-factory coordinator owns provisional scope rollback"
    )]
    pub(crate) fn abort_prepared_scope(
        &mut self,
        prepared: PreparedScopeOpen,
    ) -> Result<(), ScopeError> {
        let owner = self
            .runtime()
            .resource_scopes
            .borrow_mut()
            .abort_open(prepared)?;
        self.discard_resource_scope_owner(owner);
        Ok(())
    }

    pub fn scope_kind(&self, scope: ScopeId) -> Result<ScopeKind, ScopeError> {
        self.runtime().resource_scopes.borrow().kind(scope)
    }

    pub(crate) fn ensure_scope_open(&self, scope: ScopeId) -> Result<(), ScopeError> {
        self.runtime().resource_scopes.borrow().ensure_open(scope)
    }

    pub fn scope_key(&self, scope: ScopeId) -> Result<ScopeKey, ScopeError> {
        self.runtime().resource_scopes.borrow().key(scope)
    }

    pub fn extension_scope_target(
        &self,
        scope: ScopeId,
    ) -> Result<ExtensionScopeTarget, ScopeError> {
        let kind = self.scope_kind(scope)?;
        let key = self.scope_key(scope)?;
        Ok(match kind {
            ScopeKind::App => ExtensionScopeTarget::App,
            ScopeKind::Workspace => ExtensionScopeTarget::Workspace(key),
            ScopeKind::Window => ExtensionScopeTarget::Window(key),
        })
    }

    pub fn scope_name(&self, scope: ScopeId) -> Result<String, ScopeError> {
        self.runtime()
            .resource_scopes
            .borrow()
            .name(scope)
            .map(str::to_owned)
    }

    pub fn window_workspace(&self, window: ScopeId) -> Result<Option<ScopeId>, ScopeError> {
        self.runtime()
            .resource_scopes
            .borrow()
            .window_workspace(window)
    }

    /// Capture the exact in-process Window-to-Workspace resolution coordinate.
    #[doc(hidden)]
    pub fn window_attachment_coordinate(
        &self,
        window: ScopeId,
    ) -> Result<WindowAttachmentCoordinate, ScopeError> {
        self.runtime()
            .resource_scopes
            .borrow()
            .window_attachment_coordinate(window)
    }

    /// Validate that an in-process Window-to-Workspace resolution edge is unchanged.
    #[doc(hidden)]
    pub fn validate_window_attachment_coordinate(
        &self,
        coordinate: WindowAttachmentCoordinate,
    ) -> Result<(), ScopeError> {
        self.runtime()
            .resource_scopes
            .borrow()
            .validate_window_attachment_coordinate(coordinate)
    }

    pub fn attached_windows(&self, workspace: ScopeId) -> Result<Vec<ScopeId>, ScopeError> {
        self.runtime()
            .resource_scopes
            .borrow()
            .attached_windows(workspace)
    }

    pub fn reattach_window_scope(
        &mut self,
        window: ScopeId,
        workspace: Option<ScopeId>,
    ) -> Result<(), ScopeError> {
        self.require_user_dispatch_open()?;
        let changed = self
            .runtime()
            .resource_scopes
            .borrow_mut()
            .reattach_window(window, workspace)?;
        if changed {
            self.runtime()
                .invalidate_resource_dependencies_for_scopes([window]);
            self.runtime().invalidate_extension_point_dependencies();
        }
        Ok(())
    }

    pub fn close_window_scope(&mut self, window: ScopeId) -> Result<(), ResourceError> {
        self.close_window_scope_impl(window)
    }

    #[doc(hidden)]
    pub fn close_ui_managed_window_scope(
        &mut self,
        authority: &WindowUiAuthority,
        window: ScopeId,
    ) -> Result<(), WindowPublicationError> {
        authority.validate(self)?;
        let resumes_pending = self
            .pending_ui_window_shutdown
            .as_ref()
            .is_some_and(|pending| pending.windows.as_slice() == [window]);
        if !resumes_pending {
            self.require_user_dispatch_open()?;
        }
        self.shutdown_ui_managed_window_scopes(authority, std::slice::from_ref(&window))
    }

    #[doc(hidden)]
    pub fn close_ui_managed_platform_window(
        &mut self,
        authority: &WindowUiAuthority,
        platform_window: fret_core::AppWindowId,
    ) -> Result<ScopeId, WindowPublicationError> {
        authority.validate(self)?;
        if self.pending_ui_window_shutdown.is_none() {
            self.require_user_dispatch_open()?;
        }
        let window = self
            .runtime()
            .ui_window_scope_for_platform_window_cleanup(platform_window)?;
        self.close_ui_managed_window_scope(authority, window)?;
        Ok(window)
    }

    /// Retire one lifecycle-owned Window while ordinary user dispatch is already closed.
    ///
    /// Only the hidden Application lifecycle and its host/UI retirement port retain both the
    /// private Application and singleton UI authority needed to call this entry point. Ordinary
    /// Window-close requests continue to use [`Self::close_ui_managed_platform_window`] and remain
    /// subject to user-dispatch admission.
    #[doc(hidden)]
    pub fn close_lifecycle_managed_platform_window(
        &mut self,
        authority: &WindowUiAuthority,
        platform_window: fret_core::AppWindowId,
    ) -> Result<ScopeId, WindowPublicationError> {
        authority.validate(self)?;
        let window = self
            .runtime()
            .ui_window_scope_for_platform_window_cleanup(platform_window)?;
        self.shutdown_ui_managed_window_scopes(authority, std::slice::from_ref(&window))?;
        Ok(window)
    }

    #[doc(hidden)]
    pub fn shutdown_ui_managed_window_scopes(
        &mut self,
        authority: &WindowUiAuthority,
        windows: &[ScopeId],
    ) -> Result<(), WindowPublicationError> {
        authority.validate(self)?;
        self.runtime().require_ui_shutdown_cleanup_admission()?;

        let mut ordered = windows
            .iter()
            .copied()
            .map(|window| Ok((self.scope_key(window)?, window)))
            .collect::<Result<Vec<_>, WindowPublicationError>>()?;
        ordered.sort_by_key(|(key, _)| *key);
        ordered.dedup_by_key(|(_, window)| *window);
        let requested_windows = ordered
            .iter()
            .map(|(_, window)| *window)
            .collect::<Vec<_>>();

        if let Some(pending) = self.pending_ui_window_shutdown.as_ref() {
            if pending.windows != requested_windows {
                return Err(WindowPublicationError::UiShutdownAlreadyPending);
            }
            return self.continue_ui_managed_window_shutdown();
        }

        let mut planned = Vec::with_capacity(ordered.len());
        for (_, window) in ordered {
            if !self
                .runtime()
                .window_publications
                .borrow()
                .is_ui_managed(window)
            {
                return Err(WindowPublicationError::WindowNotUiManaged { window });
            }
            let plan = self
                .runtime()
                .resource_scopes
                .borrow()
                .plan_close_window(window)?;
            self.preflight_extension_scope_close(&plan)?;
            let scope_owner = self.runtime().resource_scopes.borrow().owner(window)?;
            let teardown_owners = self
                .preflight_immediate_owner_close_internal(scope_owner)
                .map_err(ResourceError::from)?;
            let provider_owners = self
                .runtime()
                .resources
                .borrow()
                .provider_owners_for_scopes(plan.close_order())?;
            self.preflight_resource_scope_providers(&teardown_owners, &provider_owners)
                .map_err(ResourceError::from)?;
            self.runtime()
                .resources
                .borrow()
                .validate_remove_scopes_and_owners(plan.close_order(), &teardown_owners)?;
            self.runtime()
                .resource_migration_codecs
                .borrow()
                .validate_remove_scopes_and_owners(plan.close_order(), &teardown_owners)
                .map_err(|_| ResourceError::from(OwnerError::BusyCode { owner: scope_owner }))?;
            planned.push(PendingUiWindowShutdownTarget {
                window,
                close: plan,
                scope_owner,
                teardown_owners,
                placement_owners: Vec::new(),
            });
        }

        let child_scopes = planned
            .iter()
            .flat_map(|target| target.close.close_order().iter().copied())
            .collect::<Vec<_>>();
        self.begin_extension_scope_child_close(&child_scopes)
            .map_err(|error| {
                WindowPublicationError::Resource(
                    self.extension_scope_close_error(&child_scopes, error),
                )
            })?;

        for target in &planned {
            self.runtime()
                .resource_scopes
                .borrow_mut()
                .begin_close(&target.close)
                .expect("a fully preflighted Window scope shutdown must begin");
        }
        for target in &planned {
            self.begin_owner_recovery_close_internal(target.scope_owner)
                .expect("a fully preflighted Window scope owner shutdown must begin");
        }
        let retirements = self
            .runtime()
            .begin_window_publication_retirements(&requested_windows);
        for (target, (window, placement_owners)) in planned.iter_mut().zip(retirements) {
            debug_assert_eq!(target.window, window);
            target.placement_owners = placement_owners;
            self.runtime().invalidate_resource_dependencies_for_scopes(
                target.close.resolution_changed().iter().copied(),
            );
        }

        self.pending_ui_window_shutdown = Some(PendingUiWindowShutdown {
            windows: requested_windows,
            targets: planned,
        });
        self.continue_ui_managed_window_shutdown()
    }

    fn continue_ui_managed_window_shutdown(&mut self) -> Result<(), WindowPublicationError> {
        let pending = self
            .pending_ui_window_shutdown
            .take()
            .expect("a continued UI Window shutdown must retain its transaction");
        if let Err(panic) = catch_unwind(AssertUnwindSafe(|| {
            self.runtime().reap_pending_owner_closures()
        })) {
            let _ = dispose_panic_payload(panic);
            if let Some(target) = pending.targets.first() {
                self.runtime().request_restart(
                    crate::restart::RuntimeRestartReason::UiWindowShutdownPanicked {
                        window: target.window,
                    },
                );
            }
        }

        let child_scopes = pending
            .targets
            .iter()
            .flat_map(|target| target.close.close_order().iter().copied())
            .collect::<Vec<_>>();
        if let Err(error) = self.continue_extension_scope_child_close(&child_scopes) {
            let pending_async = match error {
                ExtensionChildSessionError::Owner(OwnerError::QuiescencePending { .. }) => true,
                // Runtime publication retirement already removed the exact heads. The sibling UI
                // owner may now destroy those products and release their child-origin receipts;
                // the same close claim is retried afterwards, so any unrelated carrier still
                // fails closed instead of being mistaken for UI cleanup.
                ExtensionChildSessionError::Owner(OwnerError::ActiveCarriers { owner }) => self
                    .runtime()
                    .window_ui_products
                    .borrow()
                    .retains_owner_for_windows(owner, &pending.windows),
                _ => false,
            };
            let window = pending
                .targets
                .first()
                .map(|target| target.window)
                .expect("a pending UI shutdown retains at least one Window");
            if !pending_async {
                self.runtime().request_restart_no_unwind(
                    crate::restart::RuntimeRestartReason::UiWindowShutdownPanicked { window },
                );
            }
            self.pending_ui_window_shutdown = Some(pending);
            return Err(if pending_async {
                WindowPublicationError::UiWindowRetirementPending { window }
            } else {
                WindowPublicationError::UiWindowRetirementFailed { window }
            });
        }

        let mut retirement_outcome = None;
        'targets: for target in &pending.targets {
            for owner in target.placement_owners.iter().copied() {
                match self.owner_state(owner) {
                    Err(OwnerError::Stale { .. }) => {}
                    Ok(OwnerState::Poisoned) => {
                        match self.runtime().owner_async_work_is_empty(owner) {
                            Ok(true) => {}
                            Ok(false) => {
                                retirement_outcome = Some((target.window, owner, true));
                                break 'targets;
                            }
                            Err(_) => {
                                retirement_outcome = Some((target.window, owner, false));
                                break 'targets;
                            }
                        }
                    }
                    Ok(OwnerState::Closing) => {
                        retirement_outcome = Some((target.window, owner, true));
                        break 'targets;
                    }
                    Ok(OwnerState::Open) | Err(_) => {
                        retirement_outcome = Some((target.window, owner, false));
                        break 'targets;
                    }
                }
            }
        }
        if let Some((window, owner, pending_async)) = retirement_outcome {
            if !pending_async {
                self.runtime().request_restart(
                    crate::restart::RuntimeRestartReason::AsyncWorkAccounting { owner },
                );
            }
            self.pending_ui_window_shutdown = Some(pending);
            return Err(if pending_async {
                WindowPublicationError::UiWindowRetirementPending { window }
            } else {
                WindowPublicationError::UiWindowRetirementFailed { window }
            });
        }

        for target in pending.targets {
            let proof = self
                .poll_immediate_owner_quiescence_internal(target.scope_owner)
                .expect("a preflighted Resource scope owner cannot gain asynchronous work");
            let teardown = catch_unwind(AssertUnwindSafe(|| {
                self.runtime().teardown_resource_scopes_for_ui_shutdown(
                    target.scope_owner,
                    &target.teardown_owners,
                    target.close.close_order(),
                )
            }));
            match teardown {
                Ok(Ok(())) => {}
                Ok(Err(_)) => {
                    self.runtime().request_restart(
                        crate::restart::RuntimeRestartReason::UiWindowShutdownPanicked {
                            window: target.window,
                        },
                    );
                }
                Err(panic) => {
                    let _ = dispose_panic_payload(panic);
                    self.runtime().request_restart(
                        crate::restart::RuntimeRestartReason::UiWindowShutdownPanicked {
                            window: target.window,
                        },
                    );
                }
            }

            let owner_finish = catch_unwind(AssertUnwindSafe(|| {
                self.finish_owner_close_internal(target.scope_owner, proof)
            }));
            if !matches!(owner_finish, Ok(Ok(()))) {
                if let Err(panic) = owner_finish {
                    let _ = dispose_panic_payload(panic);
                }
                self.runtime().request_restart(
                    crate::restart::RuntimeRestartReason::UiWindowShutdownPanicked {
                        window: target.window,
                    },
                );
            }

            if self
                .runtime()
                .resource_scopes
                .borrow_mut()
                .finish_close(&target.close)
                .is_err()
            {
                self.runtime().request_restart(
                    crate::restart::RuntimeRestartReason::UiWindowShutdownPanicked {
                        window: target.window,
                    },
                );
            }
            self.runtime()
                .finish_window_publication_retirement(target.window);
        }

        Ok(())
    }

    fn close_window_scope_impl(&mut self, window: ScopeId) -> Result<(), ResourceError> {
        self.require_user_dispatch_open()?;
        if self
            .runtime()
            .window_publications
            .borrow()
            .is_ui_managed(window)
        {
            return Err(ResourceError::UiManagedWindow { window });
        }
        let plan = self
            .runtime()
            .resource_scopes
            .borrow()
            .plan_close_window(window)?;
        self.preflight_extension_scope_close(&plan)?;
        self.begin_extension_scope_child_close(plan.close_order())
            .map_err(|error| self.extension_scope_close_error(plan.close_order(), error))?;
        self.runtime()
            .resource_scopes
            .borrow_mut()
            .begin_close(&plan)?;
        self.runtime().close_window_publication_state(window);
        self.runtime()
            .invalidate_resource_dependencies_for_scopes(plan.resolution_changed().iter().copied());
        self.runtime().invalidate_extension_point_dependencies();
        self.finish_resource_scope_close(plan)
    }

    pub fn close_workspace_scope(
        &mut self,
        workspace: ScopeId,
        policy: WorkspaceClosePolicy,
    ) -> Result<(), ResourceError> {
        self.require_user_dispatch_open()?;
        let plan = self
            .runtime()
            .resource_scopes
            .borrow()
            .plan_close_workspace(workspace, policy)?;
        let affected_windows: Vec<_> = plan
            .resolution_changed()
            .iter()
            .copied()
            .filter(|scope| self.scope_kind(*scope) == Ok(ScopeKind::Window))
            .collect();
        if matches!(policy, WorkspaceClosePolicy::CloseWindows)
            && let Some(window) = affected_windows.iter().copied().find(|window| {
                self.runtime()
                    .window_publications
                    .borrow()
                    .is_ui_managed(*window)
            })
        {
            return Err(ResourceError::UiManagedWindow { window });
        }
        self.preflight_extension_scope_close(&plan)?;
        self.begin_extension_scope_child_close(plan.close_order())
            .map_err(|error| self.extension_scope_close_error(plan.close_order(), error))?;
        self.runtime()
            .resource_scopes
            .borrow_mut()
            .begin_close(&plan)?;
        match policy {
            WorkspaceClosePolicy::CloseWindows => {
                for window in affected_windows {
                    self.runtime().close_window_publication_state(window);
                }
            }
            WorkspaceClosePolicy::DetachWindows => {}
        }
        self.runtime()
            .invalidate_resource_dependencies_for_scopes(plan.resolution_changed().iter().copied());
        self.runtime().invalidate_extension_point_dependencies();
        self.finish_resource_scope_close(plan)
    }

    pub fn provide_resource<T: 'static>(
        &mut self,
        scope: ScopeId,
        resource: Resource<T>,
        value: T,
    ) -> Result<ResourceSlot<T>, Box<RejectedResource<T>>> {
        if let Err(reason) = self.require_user_dispatch_open() {
            return Err(Box::new(RejectedResource::new(
                self.origin(),
                scope,
                resource.id(),
                reason.into(),
                value,
            )));
        }
        self.provide_resource_from(self.origin(), scope, resource, value)
    }

    pub(crate) fn provide_resource_from<T: 'static>(
        &mut self,
        origin: CodeOrigin,
        scope: ScopeId,
        resource: Resource<T>,
        value: T,
    ) -> Result<ResourceSlot<T>, Box<RejectedResource<T>>> {
        if let Err(reason) = self.validate_resource_provider_origin(origin, resource) {
            return Err(Box::new(RejectedResource::new(
                origin,
                scope,
                resource.id(),
                reason,
                value,
            )));
        }
        if let Err(reason) = self.validate_resource_insertion(scope, resource) {
            return Err(Box::new(RejectedResource::new(
                origin,
                scope,
                resource.id(),
                reason,
                value,
            )));
        }
        Ok(self.install_validated_resource(origin, scope, resource, value))
    }

    pub(crate) fn preflight_initial_window_resource<T: 'static>(
        &self,
        scope: ScopeId,
        resource: Resource<T>,
    ) -> Result<(), ResourceError> {
        self.require_user_dispatch_open()?;
        self.validate_resource_provider_origin(self.origin(), resource)?;
        self.validate_resource_insertion(scope, resource)
    }

    pub(crate) fn install_prevalidated_initial_window_resource<T: 'static>(
        &mut self,
        scope: ScopeId,
        resource: Resource<T>,
        value: T,
    ) -> Result<ResourceSlot<T>, (ResourceError, T)> {
        let origin = self.origin();
        let runtime = self.runtime();
        let mut resources = match runtime.resources.try_borrow_mut() {
            Ok(resources) => resources,
            Err(_) => {
                let reason = runtime.request_restart_no_unwind(
                    crate::restart::RuntimeRestartReason::AsyncWorkAccounting {
                        owner: origin.owner(),
                    },
                );
                return Err((
                    ResourceError::Runtime(crate::restart::RuntimeEntryError::RestartPending {
                        reason,
                    }),
                    value,
                ));
            }
        };
        let lease = match catch_unwind(AssertUnwindSafe(|| {
            runtime.register_code_carrier(
                origin,
                CodeCarrierKind::TypedState,
                resource.diagnostic_name(),
            )
        })) {
            Ok(lease) => lease,
            Err(panic) => {
                let _ = dispose_panic_payload(panic);
                let reason = runtime.request_restart_no_unwind(
                    crate::restart::RuntimeRestartReason::AsyncWorkAccounting {
                        owner: origin.owner(),
                    },
                );
                return Err((
                    ResourceError::Runtime(crate::restart::RuntimeEntryError::RestartPending {
                        reason,
                    }),
                    value,
                ));
            }
        };
        let carrier = lease.carrier_id();
        let slot = resources.insert_unannounced(scope, resource, origin, value, carrier);
        let (registered_origin, registered_carrier) = lease.into_registered_carrier();
        debug_assert_eq!(registered_origin, origin);
        debug_assert_eq!(registered_carrier, carrier);
        Ok(ResourceSlot::new(
            Rc::downgrade(runtime),
            slot,
            scope,
            resource,
        ))
    }

    pub(crate) fn reclaim_initial_window_resource<T: 'static>(
        &mut self,
        slot: &ResourceSlot<T>,
        resource: Resource<T>,
    ) -> Result<(T, Option<crate::restart::RuntimeRestartReason>), ResourceError> {
        let runtime = slot.runtime_for(self)?;
        if slot.resource_id() != resource.id() {
            return Err(ResourceError::TypeMismatch {
                resource: resource.id(),
            });
        }
        let provider_origin = self.validate_resource_slot_origin(slot.id())?;
        self.validate_resource_provider_origin(provider_origin, resource)?;
        if provider_origin != self.origin() {
            return Err(ResourceError::MutationExecutionOriginMismatch {
                resource: resource.id(),
                provider: provider_origin.owner(),
                execution: self.origin().owner(),
            });
        }

        let taken = runtime.resources.borrow_mut().take(slot.id(), resource)?;
        let (removed, value) = match runtime.resources.borrow_mut().finish_snapshot(taken) {
            Ok(finished) => finished,
            Err(failure) => {
                let (error, taken) = *failure;
                runtime.restore_taken_resource(taken, ResourceRestoreDisposition::Unchanged)?;
                return Err(error);
            }
        };
        runtime.invalidate_resource_dependencies_for_slots([removed.slot]);

        let recovery = match catch_unwind(AssertUnwindSafe(|| {
            runtime.unregister_carrier(removed.carrier)
        })) {
            Ok(Ok(())) => None,
            Ok(Err(_)) | Err(_) => Some(runtime.request_restart_no_unwind(
                crate::restart::RuntimeRestartReason::AsyncWorkAccounting {
                    owner: removed.origin.owner(),
                },
            )),
        };
        Ok((*value, recovery))
    }

    pub(crate) fn commit_initial_window_resource<T: 'static>(
        &self,
        slot: &ResourceSlot<T>,
        resource: Resource<T>,
    ) -> Result<(), ResourceError> {
        let runtime = slot.runtime_for(self)?;
        if slot.resource_id() != resource.id() {
            return Err(ResourceError::TypeMismatch {
                resource: resource.id(),
            });
        }
        let provider_origin = self.validate_resource_slot_origin(slot.id())?;
        self.validate_resource_provider_origin(provider_origin, resource)?;
        if provider_origin != self.origin() {
            return Err(ResourceError::MutationExecutionOriginMismatch {
                resource: resource.id(),
                provider: provider_origin.owner(),
                execution: self.origin().owner(),
            });
        }
        runtime
            .resources
            .borrow_mut()
            .commit_unannounced(slot.id())?;
        runtime.invalidate_resource_dependencies_for_resources([resource.id()]);
        Ok(())
    }

    fn install_validated_resource<T: 'static>(
        &mut self,
        origin: CodeOrigin,
        scope: ScopeId,
        resource: Resource<T>,
        value: T,
    ) -> ResourceSlot<T> {
        let carrier = self.runtime().register_carrier(
            origin,
            CodeCarrierKind::TypedState,
            resource.diagnostic_name(),
        );
        let slot = self
            .runtime()
            .resources
            .borrow_mut()
            .insert(scope, resource, origin, value, carrier);
        self.runtime()
            .invalidate_resource_dependencies_for_resources([resource.id()]);
        ResourceSlot::new(Rc::downgrade(self.runtime()), slot, scope, resource)
    }

    pub fn remove_resource<T: 'static>(
        &mut self,
        scope: ScopeId,
        resource: Resource<T>,
    ) -> Result<(), ResourceError> {
        self.require_user_dispatch_open()?;
        self.runtime()
            .resource_scopes
            .borrow()
            .resolution_chain(scope)?;
        let slot = self
            .runtime()
            .resources
            .borrow()
            .exact_slot(scope, resource)?;
        let provider_origin = self.runtime().resources.borrow().origin(slot)?;
        if self.owner_kind(provider_origin.owner())? == OwnerKind::Extension {
            return Err(ResourceError::ExtensionOwned {
                resource: resource.id(),
            });
        }
        self.validate_resource_slot_origin(slot)?;
        let removed = self
            .runtime()
            .resources
            .borrow_mut()
            .remove_slot(slot, resource)?;
        self.runtime()
            .invalidate_resource_dependencies_for_slots([removed.slot]);
        self.runtime()
            .drop_resource_entries(std::iter::once(removed));
        Ok(())
    }

    pub fn read_resource<T: 'static, R>(
        &self,
        scope: ScopeId,
        resource: Resource<T>,
        read: impl FnOnce(&T) -> R,
    ) -> Result<R, ResourceError> {
        self.require_user_dispatch_open()?;
        let slot = self
            .resolve_resource_slot(scope, resource)?
            .ok_or(ResourceError::Missing {
                resource: resource.id(),
                scope,
            })?;
        self.read_resource_slot(slot, resource, read)
    }

    pub fn read_optional_resource<T: 'static, R>(
        &self,
        scope: ScopeId,
        resource: Resource<T>,
        read: impl FnOnce(&T) -> R,
    ) -> Result<Option<R>, ResourceError> {
        self.require_user_dispatch_open()?;
        let Some(slot) = self.resolve_resource_slot(scope, resource)? else {
            return Ok(None);
        };
        self.read_resource_slot(slot, resource, read).map(Some)
    }

    pub fn update_resource<T: 'static, R>(
        &mut self,
        scope: ScopeId,
        resource: Resource<T>,
        update: impl FnOnce(&mut T, &mut crate::resource::ResourceUpdateCx<'_>) -> R,
    ) -> Result<R, ResourceError> {
        self.update_resource_from_origin(self.runtime().root_origin(), scope, resource, update)
    }

    /// Invoke a Resource mutation as code owned by the Resource's exact provider.
    ///
    /// This is an owner-crate escape hatch for low-level recovery tests. Ordinary authoring must
    /// use an admitted context so the runtime can derive the actual execution origin.
    ///
    /// # Safety
    ///
    /// The callback, its captures, and all destructor code that can run during the call must belong
    /// to the Resource provider's current admitted code epoch. Calling this with unrelated code can
    /// falsely attribute execution and poison the wrong owner.
    #[doc(hidden)]
    pub unsafe fn update_resource_as_provider_unchecked<T: 'static, R>(
        &mut self,
        scope: ScopeId,
        resource: Resource<T>,
        update: impl FnOnce(&mut T, &mut crate::resource::ResourceUpdateCx<'_>) -> R,
    ) -> Result<R, ResourceError> {
        self.require_user_dispatch_open()?;
        let slot = self
            .resolve_resource_slot(scope, resource)?
            .ok_or(ResourceError::Missing {
                resource: resource.id(),
                scope,
            })?;
        let provider_origin = self.validate_resource_slot_origin(slot)?;
        self.update_resource_from_origin(provider_origin, scope, resource, update)
    }

    pub(crate) fn update_resource_from_origin<T: 'static, R>(
        &mut self,
        execution_origin: CodeOrigin,
        scope: ScopeId,
        resource: Resource<T>,
        update: impl FnOnce(&mut T, &mut crate::resource::ResourceUpdateCx<'_>) -> R,
    ) -> Result<R, ResourceError> {
        self.require_user_dispatch_open()?;
        let slot = self
            .resolve_resource_slot(scope, resource)?
            .ok_or(ResourceError::Missing {
                resource: resource.id(),
                scope,
            })?;
        let (mut taken, active) =
            self.take_resource_for_access(slot, resource, execution_origin, "Resource update")?;
        let provider_origin = taken.origin;
        let runtime = Rc::clone(self.runtime());
        let reap_deferral = runtime.defer_owner_reaping();
        let result = catch_unwind(AssertUnwindSafe(|| {
            let mut cx = crate::resource::ResourceUpdateCx::new(self, execution_origin);
            update(taken.value.as_mut(), &mut cx)
        }));
        match result {
            Ok(value) => {
                let provider_status =
                    self.validate_resource_provider_origin(provider_origin, resource);
                let execution_status = self
                    .validate_origin(execution_origin)
                    .map_err(ResourceError::from);
                let disposition = if provider_status.is_ok() && execution_status.is_ok() {
                    ResourceRestoreDisposition::Changed
                } else {
                    ResourceRestoreDisposition::Poisoned
                };
                finish_resource_access(&runtime, taken, disposition, active, reap_deferral, None)?;
                provider_status?;
                execution_status?;
                runtime.invalidate_resource_dependencies_for_slots([slot]);
                Ok(value)
            }
            Err(panic) => {
                runtime.poison_owner(execution_origin.owner());
                if provider_origin.owner() != execution_origin.owner() {
                    runtime.poison_owner(provider_origin.owner());
                }
                let _ = finish_resource_access(
                    &runtime,
                    taken,
                    ResourceRestoreDisposition::Poisoned,
                    active,
                    reap_deferral,
                    Some(panic),
                );
                unreachable!("a captured Resource update panic must resume")
            }
        }
    }

    pub(crate) fn try_update_resource_from_origin<T: 'static, R>(
        &mut self,
        execution_origin: CodeOrigin,
        scope: ScopeId,
        resource: Resource<T>,
        update: impl FnOnce(
            &mut T,
            &mut crate::resource::ResourceUpdateCx<'_>,
        ) -> Result<R, crate::extension::ExtensionFailure>,
    ) -> Result<R, ResourceMutationError> {
        self.require_user_dispatch_open()
            .map_err(ResourceError::from)?;
        let slot = self
            .resolve_resource_slot(scope, resource)?
            .ok_or(ResourceError::Missing {
                resource: resource.id(),
                scope,
            })?;
        let (mut taken, active) =
            self.take_resource_for_access(slot, resource, execution_origin, "Resource mutation")?;
        let provider_origin = taken.origin;
        let runtime = Rc::clone(self.runtime());
        let reap_deferral = runtime.defer_owner_reaping();
        let result = catch_unwind(AssertUnwindSafe(|| {
            let mut cx = crate::resource::ResourceUpdateCx::new(self, execution_origin);
            update(taken.value.as_mut(), &mut cx)
        }));
        match result {
            Ok(Ok(value)) => {
                let provider_status =
                    self.validate_resource_provider_origin(provider_origin, resource);
                let execution_status = self
                    .validate_origin(execution_origin)
                    .map_err(ResourceError::from);
                let disposition = if provider_status.is_ok() && execution_status.is_ok() {
                    ResourceRestoreDisposition::Changed
                } else {
                    ResourceRestoreDisposition::Poisoned
                };
                finish_resource_access(&runtime, taken, disposition, active, reap_deferral, None)?;
                provider_status?;
                execution_status?;
                runtime.invalidate_resource_dependencies_for_slots([slot]);
                Ok(value)
            }
            Ok(Err(failure)) => {
                let provider_status =
                    self.validate_resource_provider_origin(provider_origin, resource);
                let execution_status = self
                    .validate_origin(execution_origin)
                    .map_err(ResourceError::from);
                let disposition = if provider_status.is_ok() && execution_status.is_ok() {
                    ResourceRestoreDisposition::Unchanged
                } else {
                    ResourceRestoreDisposition::Poisoned
                };
                finish_resource_access(&runtime, taken, disposition, active, reap_deferral, None)?;
                provider_status?;
                execution_status?;
                Err(ResourceMutationError::Provider(failure))
            }
            Err(panic) => {
                runtime.poison_owner(execution_origin.owner());
                if provider_origin.owner() != execution_origin.owner() {
                    runtime.poison_owner(provider_origin.owner());
                }
                let _ = finish_resource_access(
                    &runtime,
                    taken,
                    ResourceRestoreDisposition::Poisoned,
                    active,
                    reap_deferral,
                    Some(panic),
                );
                unreachable!("a captured provider-defined Resource mutation panic must resume")
            }
        }
    }

    pub(crate) fn invoke_scope_resource_mutation<T: 'static>(
        &mut self,
        execution_origin: CodeOrigin,
        scope: ScopeId,
        mutation: ResourceMutation<T>,
    ) -> Result<(), ResourceMutationError> {
        self.require_user_dispatch_open()
            .map_err(ResourceError::from)?;
        let resource = mutation.resource();
        resource.validate()?;
        let ResourceProviderAuthority::Extension(extension) = resource.provider_authority() else {
            return Err(ResourceMutationError::InvalidProvider {
                resource: resource.id(),
            });
        };
        let slot = self
            .resolve_resource_slot(scope, resource)?
            .ok_or(ResourceError::Missing {
                resource: resource.id(),
                scope,
            })?;
        let (slot_scope, slot_origin) = {
            let resources = self.runtime().resources.borrow();
            (resources.scope(slot)?, resources.origin(slot)?)
        };
        self.validate_resource_provider_origin(slot_origin, resource)?;
        self.validate_scoped_resource_mutation_caller_origin(
            slot_origin,
            execution_origin,
            slot_scope,
            resource,
        )?;
        let descriptor = OwnedResourceDescriptor::from_resource(resource);
        let factory = self
            .runtime()
            .extensions
            .borrow()
            .resolve_active_scope_resource_mutation(ActiveScopeResourceMutationQuery {
                extension,
                local_key: mutation.local_key(),
                factory_local_key: mutation.factory_local_key(),
                resource: descriptor,
                scope: slot_scope,
                origin: slot_origin,
                type_id: TypeId::of::<T>(),
            })
            .map_err(|error| match error {
                ExtensionError::ScopeResourceMutationDescriptorMismatch { .. } => {
                    ResourceMutationError::DescriptorMismatch {
                        local_key: mutation.local_key(),
                    }
                }
                _ => ResourceMutationError::Unavailable {
                    extension,
                    local_key: mutation.local_key(),
                },
            })?;
        let scope_kind = self.scope_kind(slot_scope).map_err(ResourceError::from)?;
        let runtime = Rc::clone(self.runtime());
        let entry = runtime
            .scope_factories
            .borrow_mut()
            .take(factory.slot())
            .map_err(|error| match error {
                crate::code_registry::TakeCodeError::Busy => ResourceMutationError::Busy {
                    local_key: mutation.local_key(),
                },
                crate::code_registry::TakeCodeError::Stale => ResourceMutationError::Unavailable {
                    extension,
                    local_key: mutation.local_key(),
                },
            })?;
        let exact = entry.origin == factory.origin()
            && entry.metadata.extension == extension
            && entry.metadata.local_key == mutation.factory_local_key()
            && entry.metadata.selector.scope_kind() == scope_kind
            && entry.value.has_resource_mutation(mutation.local_key());
        let mut factory_value = entry.value;
        if !exact {
            let restore = runtime
                .scope_factories
                .borrow_mut()
                .restore(factory.slot(), factory_value);
            if let Err(error) = restore {
                std::mem::forget(error.into_value());
            }
            return Err(ResourceMutationError::DescriptorMismatch {
                local_key: mutation.local_key(),
            });
        }
        let _first_fault = self.begin_unwind_first_fault_reservation(
            crate::restart::RuntimeRestartReason::Extension(
                ExtensionRestartReason::ScopeResourceMutationPanicked {
                    extension,
                    local_key: mutation.local_key(),
                    scope: slot_scope,
                },
            ),
        );
        let result = catch_unwind(AssertUnwindSafe(|| {
            self.try_update_resource_from_origin(factory.origin(), scope, resource, |current, _| {
                let next = factory_value.invoke_resource_mutation(mutation.local_key(), current)?;
                *current = next;
                Ok(())
            })
        }));
        let restore = runtime
            .scope_factories
            .borrow_mut()
            .restore(factory.slot(), factory_value);
        if let Err(error) = restore {
            std::mem::forget(error.into_value());
            let reason =
                runtime.request_restart_no_unwind(crate::restart::RuntimeRestartReason::Extension(
                    ExtensionRestartReason::ScopeResourceMutationFailed {
                        extension,
                        local_key: mutation.local_key(),
                        scope: slot_scope,
                    },
                ));
            if let Err(panic) = result {
                resume_unwind(panic);
            }
            return Err(ResourceError::Runtime(
                crate::restart::RuntimeEntryError::RestartPending { reason },
            )
            .into());
        }
        match result {
            Ok(result) => result,
            Err(panic) => resume_unwind(panic),
        }
    }

    pub fn observe_resource<T: 'static>(
        &self,
        scope: ScopeId,
        resource: Resource<T>,
    ) -> Result<ResourceObservation<T>, ResourceError> {
        self.require_user_dispatch_open()?;
        let state = self.resource_observation_state(scope, resource)?;
        if state.slot().is_none() {
            return Err(ResourceError::Missing {
                resource: resource.id(),
                scope,
            });
        }
        Ok(ResourceObservation::new(
            Rc::downgrade(self.runtime()),
            scope,
            resource,
            state,
        ))
    }

    pub fn observe_optional_resource<T: 'static>(
        &self,
        scope: ScopeId,
        resource: Resource<T>,
    ) -> Result<ResourceObservation<T>, ResourceError> {
        self.require_user_dispatch_open()?;
        let state = self.resource_observation_state(scope, resource)?;
        Ok(ResourceObservation::new(
            Rc::downgrade(self.runtime()),
            scope,
            resource,
            state,
        ))
    }

    pub fn take_resource_changes(&mut self) -> Vec<ResourceChange> {
        self.runtime()
            .resources
            .borrow_mut()
            .take_changes()
            .into_iter()
            .map(|(slot, resource, scope, revision)| {
                ResourceChange::new(slot, resource, scope, revision)
            })
            .collect()
    }

    pub fn commit_resource_dependencies(
        &mut self,
        entity: EntityId,
        dependencies: impl IntoIterator<Item = ResourceDependency>,
    ) -> Result<(), ResourceDependencyError> {
        self.require_user_dispatch_open()
            .map_err(ResourceError::from)?;
        self.runtime().entity_origin(entity)?;
        let mut seen = HashSet::new();
        let dependencies: Vec<_> = dependencies
            .into_iter()
            .filter(|dependency| seen.insert(*dependency))
            .collect();
        for dependency in dependencies.iter().copied() {
            let current = self.runtime().resource_dependency_state(dependency)?;
            if current != dependency.state() {
                self.runtime().mark_entity_changed(entity);
                return Err(ResourceDependencyError::Stale {
                    entity,
                    resource: dependency.resource_id(),
                    scope: dependency.request_scope(),
                });
            }
        }
        self.runtime()
            .resource_dependencies
            .borrow_mut()
            .replace(entity, dependencies);
        Ok(())
    }

    pub fn take_resource_snapshot<T: 'static>(
        &mut self,
        slot: &ResourceSlot<T>,
        encode: impl FnOnce(&T) -> Result<Vec<u8>, ResourceCodecError>,
    ) -> Result<ResourceSnapshot, ResourceSnapshotError> {
        self.require_user_dispatch_open()
            .map_err(ResourceError::from)?;
        slot.runtime_for(self)?;
        self.runtime()
            .resource_scopes
            .borrow()
            .resolution_chain(slot.scope())
            .map_err(ResourceError::from)?;
        let resource = slot.resource_id();
        if self.runtime().resources.borrow().retention(slot.id())?
            != ResourceRetention::SnapshotBytes
        {
            return Err(ResourceError::SnapshotNotAllowed { resource }.into());
        }
        let scope = self
            .runtime()
            .resource_scopes
            .borrow()
            .snapshot_descriptor(slot.scope())
            .map_err(ResourceError::from)?;
        if self.runtime().resources.borrow().scope(slot.id())? != slot.scope() {
            return Err(ResourceError::StaleSlot { slot: slot.id() }.into());
        }
        let (taken, active) = self.take_resource_slot_for_access::<T>(
            slot.id(),
            resource,
            "Resource snapshot encode",
        )?;
        let origin = taken.origin;
        let runtime = Rc::clone(self.runtime());
        let reap_deferral = runtime.defer_owner_reaping();
        let encoded = catch_unwind(AssertUnwindSafe(|| encode(taken.value.as_ref())));
        let payload = match encoded {
            Ok(Ok(payload)) => payload,
            Ok(Err(error)) => {
                finish_resource_access(
                    &runtime,
                    taken,
                    ResourceRestoreDisposition::Unchanged,
                    active,
                    reap_deferral,
                    None,
                )?;
                return Err(error.into());
            }
            Err(panic) => {
                runtime.poison_owner(origin.owner());
                let _ = finish_resource_access(
                    &runtime,
                    taken,
                    ResourceRestoreDisposition::Poisoned,
                    active,
                    reap_deferral,
                    Some(panic),
                );
                unreachable!("a captured Resource snapshot encode panic must resume")
            }
        };
        let finished = runtime.resources.borrow_mut().finish_snapshot(taken);
        let (removed, value) = match finished {
            Ok(finished) => finished,
            Err(failure) => {
                let (error, taken) = *failure;
                finish_resource_access(
                    &runtime,
                    taken,
                    ResourceRestoreDisposition::Unchanged,
                    active,
                    reap_deferral,
                    None,
                )?;
                return Err(error.into());
            }
        };
        debug_assert_eq!(removed.slot, slot.id());
        debug_assert_eq!(removed.scope, slot.scope());
        let snapshot = ResourceSnapshot::new(
            removed.descriptor.id,
            removed.descriptor.diagnostic_name.as_ref(),
            removed.descriptor.provider,
            ResourceSchemaSnapshot::new(
                removed.descriptor.schema_name.as_ref(),
                removed.descriptor.schema_version,
            ),
            removed.origin.epoch().get(),
            scope,
            payload,
        );
        runtime.invalidate_resource_dependencies_for_slots([removed.slot]);
        let outcome = runtime.drop_resource_value_deferred(removed.origin, removed.carrier, value);
        let cleanup_released = outcome.is_released();
        let first_panic = outcome.into_panic();
        drop(reap_deferral);
        runtime.finish_compound_execution(active, cleanup_released, first_panic);
        Ok(snapshot)
    }

    pub fn restore_resource<T: 'static>(
        &mut self,
        scope: ScopeId,
        resource: Resource<T>,
        snapshot: &ResourceSnapshot,
        migrations: &ResourceMigrationRegistry,
        decode: impl FnOnce(&ResourceSchemaSnapshot, &[u8]) -> Result<T, ResourceCodecError>,
    ) -> Result<ResourceSlot<T>, ResourceRestoreError> {
        self.require_user_dispatch_open()
            .map_err(ResourceError::from)?;
        self.restore_resource_from(self.origin(), scope, resource, snapshot, migrations, decode)
    }

    pub(crate) fn restore_resource_from<T: 'static>(
        &mut self,
        origin: CodeOrigin,
        scope: ScopeId,
        resource: Resource<T>,
        snapshot: &ResourceSnapshot,
        migrations: &ResourceMigrationRegistry,
        decode: impl FnOnce(&ResourceSchemaSnapshot, &[u8]) -> Result<T, ResourceCodecError>,
    ) -> Result<ResourceSlot<T>, ResourceRestoreError> {
        self.validate_resource_restore_preflight(origin, scope, resource, snapshot, migrations)?;

        let runtime = Rc::clone(self.runtime());
        let active = runtime.register_static_code(
            origin,
            CodeCarrierKind::ActiveExecution,
            "Resource snapshot decode",
        );
        let reap_deferral = runtime.defer_owner_reaping();
        let decoded = catch_unwind(AssertUnwindSafe(|| {
            decode(snapshot.source_schema(), snapshot.payload())
        }));
        let value = match decoded {
            Ok(Ok(value)) => value,
            Ok(Err(error)) => {
                drop(reap_deferral);
                runtime.finish_compound_execution(active, true, None);
                return Err(error.into());
            }
            Err(panic) => {
                runtime.poison_owner(origin.owner());
                drop(reap_deferral);
                runtime.finish_compound_execution(active, true, Some(panic));
                unreachable!("a captured Resource snapshot decode panic must resume")
            }
        };
        if let Err(error) =
            self.validate_resource_restore_preflight(origin, scope, resource, snapshot, migrations)
        {
            let dropped = catch_unwind(AssertUnwindSafe(|| drop(value)));
            match dropped {
                Ok(()) => {
                    drop(reap_deferral);
                    runtime.finish_compound_execution(active, true, None);
                    return Err(error);
                }
                Err(panic) => {
                    runtime.poison_owner(origin.owner());
                    drop(reap_deferral);
                    runtime.finish_compound_execution(active, false, Some(panic));
                    unreachable!("a captured Resource value-drop panic must resume")
                }
            }
        }
        let restored = self.install_validated_resource(origin, scope, resource, value);
        drop(reap_deferral);
        runtime.finish_compound_execution(active, true, None);
        Ok(restored)
    }

    fn validate_resource_restore_preflight<T: 'static>(
        &self,
        origin: CodeOrigin,
        scope: ScopeId,
        resource: Resource<T>,
        snapshot: &ResourceSnapshot,
        migrations: &ResourceMigrationRegistry,
    ) -> Result<(), ResourceRestoreError> {
        self.validate_resource_provider_origin(origin, resource)?;
        resource.validate_provider_authority(snapshot.provider_authority())?;
        if resource.retention() != ResourceRetention::SnapshotBytes {
            return Err(ResourceError::SnapshotNotAllowed {
                resource: resource.id(),
            }
            .into());
        }
        let current_epoch = self.code_epoch();
        if snapshot.source_epoch() > current_epoch.get() {
            return Err(ResourceRestoreError::SnapshotFromFutureEpoch {
                source_epoch: snapshot.source_epoch(),
                current_epoch,
            });
        }
        self.validate_resource_insertion(scope, resource)?;
        migrations.validate(snapshot, resource)?;
        let target_scope = self
            .runtime()
            .resource_scopes
            .borrow()
            .snapshot_descriptor(scope)
            .map_err(ResourceError::from)?;
        let snapshot_scope = snapshot.scope();
        if target_scope.kind() != snapshot_scope.kind()
            || target_scope.key() != snapshot_scope.key()
            || target_scope.attached_workspace() != snapshot_scope.attached_workspace()
        {
            return Err(ResourceError::SnapshotScopeMismatch { scope }.into());
        }
        Ok(())
    }

    pub(crate) fn resource_observation_state<T: 'static>(
        &self,
        scope: ScopeId,
        resource: Resource<T>,
    ) -> Result<ResourceObservationState, ResourceError> {
        self.runtime().resource_observation_state(scope, resource)
    }

    fn create_resource_scope_owner(&mut self) -> Result<OwnerId, ScopeError> {
        self.create_owner_internal(OwnerKind::ResourceScope, Some(self.owner()))
            .map_err(Into::into)
    }

    fn discard_resource_scope_owner(&mut self, owner: OwnerId) {
        self.retire_provisional_resource_scope_owner(owner)
            .expect("an empty Resource scope owner must close immediately");
    }

    pub(crate) fn retire_provisional_resource_scope_owner(
        &mut self,
        owner: OwnerId,
    ) -> Result<(), ScopeError> {
        match self.owner_state(owner) {
            Ok(OwnerState::Open) => self.begin_owner_close_internal(owner)?,
            Ok(OwnerState::Closing) => {}
            Ok(OwnerState::Poisoned) => return Err(OwnerError::Poisoned { owner }.into()),
            Err(OwnerError::Stale { owner: stale }) if stale == owner => return Ok(()),
            Err(error) => return Err(error.into()),
        }
        let proof = self.poll_owner_quiescence_internal(owner)?;
        self.finish_owner_close_internal(owner, proof)?;
        Ok(())
    }

    fn finish_resource_scope_close(&mut self, plan: ScopeClosePlan) -> Result<(), ResourceError> {
        self.preflight_extension_scope_close(&plan)?;
        self.continue_extension_scope_child_close(plan.close_order())
            .map_err(|error| self.extension_scope_close_error(plan.close_order(), error))?;
        let scopes = plan.close_order().to_vec();
        let owners = {
            let arena = self.runtime().resource_scopes.borrow();
            scopes
                .iter()
                .map(|scope| arena.owner(*scope))
                .collect::<Result<Vec<_>, _>>()?
        };
        for owner in &owners {
            match self.owner_state(*owner)? {
                OwnerState::Open => self.begin_owner_close_internal(*owner)?,
                OwnerState::Closing => {}
                OwnerState::Poisoned => {
                    return Err(OwnerError::Poisoned { owner: *owner }.into());
                }
            }
        }
        let mut quiescence = Vec::with_capacity(owners.len());
        for owner in &owners {
            quiescence.push((*owner, self.poll_owner_quiescence_internal(*owner)?));
        }
        for owner in &owners {
            self.preflight_owner_close(*owner)?;
        }
        let teardown_owners = self.runtime().closing_owner_subtrees_postorder(&owners)?;
        let provider_owners = self
            .runtime()
            .resources
            .borrow()
            .provider_owners_for_scopes(&scopes)?;
        self.preflight_resource_scope_providers(&teardown_owners, &provider_owners)?;
        let failure_owner = *owners
            .last()
            .expect("a Resource scope close plan must contain an owner");
        self.runtime()
            .teardown_resource_scopes(failure_owner, &teardown_owners, &scopes)?;
        for (owner, proof) in quiescence {
            self.finish_owner_close_internal(owner, proof)?;
        }
        self.runtime()
            .resource_scopes
            .borrow_mut()
            .finish_close(&plan)?;
        Ok(())
    }

    fn extension_scope_close_error(
        &self,
        scopes: &[ScopeId],
        error: ExtensionChildSessionError,
    ) -> ResourceError {
        match error {
            ExtensionChildSessionError::Scope(error) => error.into(),
            ExtensionChildSessionError::Owner(error) => error.into(),
            ExtensionChildSessionError::Extension(
                crate::extension::ExtensionError::RuntimeUnavailable(error),
            ) => error.into(),
            _ => ResourceError::ExtensionChildSessionClose {
                scope: scopes.first().copied().unwrap_or_else(|| self.app_scope()),
            },
        }
    }

    fn preflight_extension_scope_close(&self, plan: &ScopeClosePlan) -> Result<(), ResourceError> {
        let extension_scope = plan.close_order().iter().copied().find(|scope| {
            self.extension_scope_target(*scope).is_ok_and(|target| {
                self.runtime()
                    .extensions
                    .borrow()
                    .has_scope_contribution(target)
            })
        });
        if let Some(scope) = extension_scope {
            return Err(ResourceError::ExtensionContributions { scope });
        }
        Ok(())
    }

    fn preflight_resource_scope_providers(
        &self,
        scope_owners: &[OwnerId],
        provider_owners: &[OwnerId],
    ) -> Result<(), OwnerError> {
        let scope_owners: HashSet<_> = scope_owners.iter().copied().collect();
        let providers: Vec<_> = provider_owners
            .iter()
            .copied()
            .filter(|owner| !scope_owners.contains(owner))
            .collect();
        for owner in &providers {
            match self.owner_state(*owner)? {
                OwnerState::Open => {}
                OwnerState::Closing => return Err(OwnerError::Closing { owner: *owner }),
                OwnerState::Poisoned => return Err(OwnerError::Poisoned { owner: *owner }),
            }
        }
        if let Some(owner) = self.runtime().first_executing_owner(&providers) {
            return Err(OwnerError::ActiveCarriers { owner });
        }
        Ok(())
    }

    fn validate_resource_provider_origin<T: 'static>(
        &self,
        origin: CodeOrigin,
        resource: Resource<T>,
    ) -> Result<(), ResourceError> {
        resource.validate()?;
        self.validate_origin(origin)?;
        let kind = self.owner_kind(origin.owner())?;
        let actual = match kind {
            OwnerKind::Runtime => ResourceProviderAuthority::Runtime,
            OwnerKind::Extension => {
                let extension = self
                    .runtime()
                    .extensions
                    .borrow()
                    .extension_for_owner(origin.owner())
                    .ok_or(ResourceError::UnattributedExtensionProvider {
                        owner: origin.owner(),
                    })?;
                ResourceProviderAuthority::Extension(extension)
            }
            kind => {
                return Err(ResourceError::InvalidProviderOwner {
                    owner: origin.owner(),
                    kind,
                });
            }
        };
        resource.validate_provider_authority(actual)
    }

    fn validate_resource_insertion<T: 'static>(
        &self,
        scope: ScopeId,
        resource: Resource<T>,
    ) -> Result<(), ResourceError> {
        let kind = {
            let scopes = self.runtime().resource_scopes.borrow();
            scopes.resolution_chain(scope)?;
            scopes.kind(scope)?
        };
        self.runtime()
            .resources
            .borrow()
            .validate_insert(scope, kind, resource)
    }

    fn resolve_resource_slot<T: 'static>(
        &self,
        scope: ScopeId,
        resource: Resource<T>,
    ) -> Result<Option<ResourceSlotId>, ResourceError> {
        self.runtime().resolve_resource_slot(scope, resource)
    }

    fn validate_resource_slot_origin(
        &self,
        slot: ResourceSlotId,
    ) -> Result<CodeOrigin, ResourceError> {
        let origin = self.runtime().resources.borrow().origin(slot)?;
        self.validate_origin(origin)?;
        Ok(origin)
    }

    fn take_resource_for_access<T: 'static>(
        &self,
        slot: ResourceSlotId,
        resource: Resource<T>,
        execution_origin: CodeOrigin,
        label: &'static str,
    ) -> Result<(TakenResource<T>, CodeLease), ResourceError> {
        let provider_origin = self.validate_resource_slot_origin(slot)?;
        self.validate_resource_mutation_execution_origin(
            provider_origin,
            execution_origin,
            resource,
        )?;
        let taken = self.runtime().resources.borrow_mut().take(slot, resource)?;
        let active = self.runtime().register_static_code(
            execution_origin,
            CodeCarrierKind::ActiveExecution,
            label,
        );
        Ok((taken, active))
    }

    fn validate_resource_mutation_execution_origin<T: 'static>(
        &self,
        provider_origin: CodeOrigin,
        execution_origin: CodeOrigin,
        resource: Resource<T>,
    ) -> Result<(), ResourceError> {
        self.validate_resource_provider_origin(provider_origin, resource)?;
        self.validate_origin(execution_origin)?;

        let (provider_domain, execution_domain, execution_domain_kind, lifetime_domain) = {
            let runtime = self.runtime();
            let provider_domain = runtime.lifetime_domain(provider_origin.owner())?;
            let execution_domain = runtime.lifetime_domain(execution_origin.owner())?;
            let execution_domain_kind = runtime.owner_kind(execution_domain)?;
            let lifetime_domain = runtime.most_restrictive_comparable_lifetime_domain(
                provider_origin.owner(),
                execution_origin.owner(),
            )?;
            (
                provider_domain,
                execution_domain,
                execution_domain_kind,
                lifetime_domain,
            )
        };

        let execution_authority = match execution_domain_kind {
            OwnerKind::Runtime => ResourceProviderAuthority::Runtime,
            OwnerKind::Extension => {
                let extension = self
                    .runtime()
                    .extensions
                    .borrow()
                    .extension_for_owner(execution_domain)
                    .ok_or(ResourceError::UnattributedExtensionProvider {
                        owner: execution_domain,
                    })?;
                ResourceProviderAuthority::Extension(extension)
            }
            kind => {
                return Err(ResourceError::InvalidProviderOwner {
                    owner: execution_domain,
                    kind,
                });
            }
        };
        resource.validate_provider_authority(execution_authority)?;
        if lifetime_domain != Some(provider_domain) {
            return Err(ResourceError::MutationExecutionOriginMismatch {
                resource: resource.id(),
                provider: provider_origin.owner(),
                execution: execution_origin.owner(),
            });
        }
        Ok(())
    }

    fn validate_scoped_resource_mutation_caller_origin<T: 'static>(
        &self,
        provider_origin: CodeOrigin,
        execution_origin: CodeOrigin,
        target_scope: ScopeId,
        resource: Resource<T>,
    ) -> Result<(), ResourceError> {
        self.validate_origin(execution_origin)?;
        let runtime = self.runtime();
        let provider_domain = runtime.lifetime_domain(provider_origin.owner())?;
        let comparable = runtime.most_restrictive_comparable_lifetime_domain(
            provider_origin.owner(),
            execution_origin.owner(),
        )?;
        if comparable != Some(provider_domain) {
            return Err(ResourceError::MutationExecutionOriginMismatch {
                resource: resource.id(),
                provider: provider_origin.owner(),
                execution: execution_origin.owner(),
            });
        }
        if runtime
            .extensions
            .borrow()
            .child_session_scope_for_owner(execution_origin.owner())
            .is_some_and(|caller_scope| caller_scope != target_scope)
        {
            return Err(ResourceError::MutationExecutionOriginMismatch {
                resource: resource.id(),
                provider: provider_origin.owner(),
                execution: execution_origin.owner(),
            });
        }
        Ok(())
    }

    fn take_resource_slot_for_access<T: 'static>(
        &self,
        slot: ResourceSlotId,
        resource: super::ResourceId,
        label: &'static str,
    ) -> Result<(TakenResource<T>, CodeLease), ResourceError> {
        self.validate_resource_slot_origin(slot)?;
        let taken = self
            .runtime()
            .resources
            .borrow_mut()
            .take_slot(slot, resource)?;
        let active = self.runtime().register_static_code(
            taken.origin,
            CodeCarrierKind::ActiveExecution,
            label,
        );
        Ok((taken, active))
    }

    fn read_resource_slot<T: 'static, R>(
        &self,
        slot: ResourceSlotId,
        resource: Resource<T>,
        read: impl FnOnce(&T) -> R,
    ) -> Result<R, ResourceError> {
        self.validate_resource_slot_origin(slot)?;
        self.runtime()
            .read_validated_resource_slot(slot, resource, read)
    }
}

impl RuntimeInner {
    pub(crate) fn window_scope_resolution_stamp(&self, window: ScopeId) -> Result<u64, ScopeError> {
        self.resource_scopes
            .borrow()
            .window_resolution_stamp(window)
    }

    pub(crate) fn read_optional_kernel_resource_for_publication<T: 'static, R>(
        &self,
        scope: ScopeId,
        resource: Resource<T>,
        read: impl FnOnce(&T) -> R,
    ) -> Result<(ResourceDependency, Option<R>), ResourceError> {
        let state = self.resource_observation_state(scope, resource)?;
        let value = state
            .slot()
            .map(|slot| self.read_validated_resource_slot(slot, resource, read))
            .transpose()?;
        Ok((ResourceDependency::new(scope, resource.id(), state), value))
    }

    pub(crate) fn read_resource_for_view<T: 'static, R>(
        &self,
        admission: &WindowPublicationAdmission,
        publication: crate::window_publication::WindowPublicationId,
        attempt: crate::window_publication::RenderAttemptId,
        scope: ScopeId,
        resource: Resource<T>,
        read: impl FnOnce(&T) -> R,
    ) -> Result<(ResourceDependency, R), WindowPublicationError> {
        self.validate_view_render_attempt_admission(admission, scope, publication, attempt)?;
        let state = self.resource_observation_state(scope, resource)?;
        let slot = state.slot().ok_or(ResourceError::Missing {
            resource: resource.id(),
            scope,
        })?;
        let value = self.read_validated_resource_slot(slot, resource, read)?;
        Ok((ResourceDependency::new(scope, resource.id(), state), value))
    }

    pub(crate) fn read_optional_resource_for_view<T: 'static, R>(
        &self,
        admission: &WindowPublicationAdmission,
        publication: crate::window_publication::WindowPublicationId,
        attempt: crate::window_publication::RenderAttemptId,
        scope: ScopeId,
        resource: Resource<T>,
        read: impl FnOnce(&T) -> R,
    ) -> Result<(ResourceDependency, Option<R>), WindowPublicationError> {
        self.validate_view_render_attempt_admission(admission, scope, publication, attempt)?;
        let state = self.resource_observation_state(scope, resource)?;
        let value = state
            .slot()
            .map(|slot| self.read_validated_resource_slot(slot, resource, read))
            .transpose()?;
        Ok((ResourceDependency::new(scope, resource.id(), state), value))
    }

    fn resource_observation_state<T: 'static>(
        &self,
        scope: ScopeId,
        resource: Resource<T>,
    ) -> Result<ResourceObservationState, ResourceError> {
        let chain = self.resource_scopes.borrow().resolution_chain(scope)?;
        let resources = self.resources.borrow();
        let Some(slot) = resources.resolve(chain.as_slice(), resource)? else {
            return Ok(ResourceObservationState::Missing);
        };
        let origin = resources.origin(slot)?;
        self.validate_origin(origin)?;
        Ok(ResourceObservationState::resolved(
            slot,
            resources.revision(slot)?,
        ))
    }

    fn resolve_resource_slot<T: 'static>(
        &self,
        scope: ScopeId,
        resource: Resource<T>,
    ) -> Result<Option<ResourceSlotId>, ResourceError> {
        let chain = self.resource_scopes.borrow().resolution_chain(scope)?;
        self.resources.borrow().resolve(chain.as_slice(), resource)
    }

    fn read_validated_resource_slot<T: 'static, R>(
        &self,
        slot: ResourceSlotId,
        resource: Resource<T>,
        read: impl FnOnce(&T) -> R,
    ) -> Result<R, ResourceError> {
        let taken = self.resources.borrow_mut().take(slot, resource)?;
        let active = self.register_static_code(
            taken.origin,
            CodeCarrierKind::ActiveExecution,
            "Resource read",
        );
        let reap_deferral = self.defer_owner_reaping();
        let result = catch_unwind(AssertUnwindSafe(|| read(taken.value.as_ref())));
        match result {
            Ok(value) => {
                finish_resource_access(
                    self,
                    taken,
                    ResourceRestoreDisposition::Unchanged,
                    active,
                    reap_deferral,
                    None,
                )?;
                Ok(value)
            }
            Err(panic) => {
                let _ = finish_resource_access(
                    self,
                    taken,
                    ResourceRestoreDisposition::Unchanged,
                    active,
                    reap_deferral,
                    Some(panic),
                );
                unreachable!("a captured Resource read panic must resume")
            }
        }
    }

    fn restore_taken_resource<T: 'static>(
        &self,
        taken: TakenResource<T>,
        disposition: ResourceRestoreDisposition,
    ) -> Result<u64, ResourceError> {
        let restored = self.resources.borrow_mut().restore(taken, disposition);
        match restored {
            Ok(revision) => Ok(revision),
            Err(RestoreResourceError::RestoredPoisoned { error, origin }) => {
                self.poison_owner(origin.owner());
                Err(error)
            }
            Err(RestoreResourceError::Unrestored { error, taken }) => {
                let taken = *taken;
                self.poison_owner(taken.origin.owner());
                self.drop_resource_value(taken.origin, taken.carrier, taken.value);
                Err(error)
            }
        }
    }
}

fn finish_resource_access<T: 'static>(
    runtime: &RuntimeInner,
    taken: TakenResource<T>,
    disposition: ResourceRestoreDisposition,
    active: CodeLease,
    reap_deferral: OwnerReapDeferralGuard<'_>,
    mut first_panic: Option<PanicPayload>,
) -> Result<u64, ResourceError> {
    let restored = catch_unwind(AssertUnwindSafe(|| {
        runtime.restore_taken_resource(taken, disposition)
    }));
    let (restored, cleanup_released) = match restored {
        Ok(restored) => {
            let cleanup_released = restored.is_ok();
            (Some(restored), cleanup_released)
        }
        Err(panic) => {
            remember_first_panic(&mut first_panic, Some(panic));
            (None, false)
        }
    };
    drop(reap_deferral);
    runtime.finish_compound_execution(active, cleanup_released, first_panic);
    restored.expect("a panicking Resource restore must resume before returning")
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::collections::HashSet;
    use std::panic::{AssertUnwindSafe, catch_unwind, panic_any};
    use std::rc::Rc;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering};

    use crate::application::Application;
    use crate::census::CodeCarrierKind;
    use crate::extension::ExtensionId;
    use crate::handler::{HandlerCategory, HandlerRoute, HandlerTarget};
    use crate::owner::{CodeOrigin, OwnerError, OwnerKind, OwnerState};
    use crate::restart::{RuntimeEntryError, RuntimeRestartReason};

    use super::super::{
        Resource, ResourceDependencyConsumer, ResourceError, ResourceId, ResourceMigrationRegistry,
        ResourceProviderAuthority, ResourceRestoreError, ResourceScopes, ResourceSnapshotError,
        ScopeError, ScopeKey, WorkspaceClosePolicy,
    };

    struct DropProbe(Rc<Cell<u32>>);

    impl Drop for DropProbe {
        fn drop(&mut self) {
            self.0.set(self.0.get() + 1);
        }
    }

    #[test]
    fn ui_shutdown_cleanup_admission_rejects_extension_close_and_allows_restart_pending() {
        let app = Application::new();
        assert!(
            app.runtime()
                .require_ui_shutdown_cleanup_admission()
                .is_ok()
        );

        let guard = app.begin_extension_close_guard(Vec::new()).unwrap();
        assert!(matches!(
            app.runtime().require_ui_shutdown_cleanup_admission(),
            Err(RuntimeEntryError::ExtensionClosing)
        ));
        guard.finish();

        app.runtime()
            .request_restart(RuntimeRestartReason::UiRuntimeAbandoned);
        assert!(
            app.runtime()
                .require_ui_shutdown_cleanup_admission()
                .is_ok()
        );
    }

    #[test]
    fn rejected_prepared_scope_commit_discards_the_exact_scope_owner() {
        let mut app = Application::new();
        let workspace = app
            .create_workspace_scope(ScopeKey::from_u128(0x60f0), "workspace")
            .unwrap();
        let window_key = ScopeKey::from_u128(0x60f1);
        let prepared = app
            .prepare_window_scope(window_key, "window", Some(workspace))
            .unwrap();
        let opening = prepared.scope();
        let provisional_owner = prepared.owner();
        let close = app
            .runtime()
            .resource_scopes
            .borrow()
            .plan_close_workspace(workspace, WorkspaceClosePolicy::DetachWindows)
            .unwrap();
        app.runtime()
            .resource_scopes
            .borrow_mut()
            .begin_close(&close)
            .unwrap();

        assert!(matches!(
            app.commit_prepared_scope(prepared),
            Err(ScopeError::Closing { scope }) if scope == workspace
        ));
        assert!(matches!(
            app.scope_kind(opening),
            Err(ScopeError::Stale { scope }) if scope == opening
        ));
        assert!(matches!(
            app.owner_state(provisional_owner),
            Err(OwnerError::Stale { owner }) if owner == provisional_owner
        ));

        let replacement = app
            .create_window_scope(window_key, "replacement", None)
            .unwrap();
        assert_ne!(replacement, opening);
        app.close_window_scope(replacement).unwrap();
        app.close_workspace_scope(workspace, WorkspaceClosePolicy::DetachWindows)
            .unwrap();
    }

    struct OrderProbe {
        label: &'static str,
        log: Rc<RefCell<Vec<&'static str>>>,
        panic_on_drop: bool,
    }

    impl Drop for OrderProbe {
        fn drop(&mut self) {
            self.log.borrow_mut().push(self.label);
            if self.panic_on_drop {
                panic!("ordered teardown panic");
            }
        }
    }

    struct RestoreDropProbe(Rc<Cell<u32>>);

    impl Drop for RestoreDropProbe {
        fn drop(&mut self) {
            self.0.set(self.0.get() + 1);
        }
    }

    struct PanicPayloadBomb(Arc<AtomicU32>);

    impl Drop for PanicPayloadBomb {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::SeqCst);
            panic!("secondary panic payload drop");
        }
    }

    struct PanicPayloadProbe {
        log: Rc<RefCell<Vec<&'static str>>>,
        payload_drops: Arc<AtomicU32>,
    }

    impl Drop for PanicPayloadProbe {
        fn drop(&mut self) {
            self.log.borrow_mut().push("second");
            panic_any(PanicPayloadBomb(self.payload_drops.clone()));
        }
    }

    const WINDOW_STATE: Resource<DropProbe> = Resource::transient(
        ResourceId::from_u128(0x6001),
        "tests.window-state",
        ResourceScopes::WINDOW,
    );

    const SNAPSHOT_WINDOW_STATE: Resource<DropProbe> = Resource::snapshot_bytes(
        ResourceId::from_u128(0x6005),
        "tests.snapshot-window-state",
        1,
        ResourceScopes::WINDOW,
    );

    const ORDER_STATE: Resource<OrderProbe> = Resource::transient(
        ResourceId::from_u128(0x6007),
        "tests.order-state",
        ResourceScopes::ALL,
    );

    const INDEXED_STATE: Resource<u32> = Resource::transient(
        ResourceId::from_u128(0x6009),
        "tests.indexed-state",
        ResourceScopes::ALL,
    );

    const RESTORE_DROP_STATE: Resource<RestoreDropProbe> = Resource::snapshot_bytes(
        ResourceId::from_u128(0x600a),
        "tests.restore-drop-state",
        1,
        ResourceScopes::APP,
    );
    const RESTORE_EXTENSION: ExtensionId = ExtensionId::from_u128(0x600b);
    const ORDER_EXTENSION: ExtensionId = ExtensionId::from_u128(0x600c);

    #[test]
    fn runtime_provider_rejects_an_extension_declaration_without_taking_the_value() {
        let resource = Resource::transient(
            ResourceId::from_u128(0x600d),
            "tests.extension-provider-only",
            ResourceScopes::APP,
        )
        .provided_by_extension(RESTORE_EXTENSION);
        let drops = Rc::new(Cell::new(0));
        let mut app = Application::new();
        let scope = app.app_scope();

        let rejected = app
            .provide_resource(scope, resource, DropProbe(Rc::clone(&drops)))
            .unwrap_err();

        assert!(matches!(
            rejected.reason(),
            ResourceError::ProviderAuthorityMismatch {
                resource: rejected_resource,
                expected: ResourceProviderAuthority::Extension(RESTORE_EXTENSION),
                actual: ResourceProviderAuthority::Runtime,
            } if *rejected_resource == resource.id()
        ));
        assert_eq!(drops.get(), 0);
        assert!(
            app.read_optional_resource(scope, resource, |_| ())
                .unwrap()
                .is_none()
        );
        assert!(app.take_resource_changes().is_empty());

        drop(rejected.into_value());
        assert_eq!(drops.get(), 1);
    }

    #[test]
    fn initial_window_resource_admission_contention_returns_the_value_without_residue() {
        fn assert_contention_return(
            resource: Resource<DropProbe>,
            contend: impl FnOnce(
                &mut Application,
                super::ScopeId,
                DropProbe,
            )
                -> Result<super::ResourceSlot<DropProbe>, (ResourceError, DropProbe)>,
        ) {
            let mut app = Application::new();
            let drops = Rc::new(Cell::new(0));
            let scope = app
                .create_window_scope(ScopeKey::from_u128(0x6012), "Window", None)
                .unwrap();
            app.preflight_initial_window_resource(scope, resource)
                .unwrap();
            let origin = app.origin();
            let census_before = app.census().count(origin, CodeCarrierKind::TypedState);

            let result = contend(&mut app, scope, DropProbe(Rc::clone(&drops)));
            let (error, value) = match result {
                Ok(_) => panic!("contention must reject before Resource ownership transfer"),
                Err(rejected) => rejected,
            };

            assert!(matches!(
                error,
                ResourceError::Runtime(RuntimeEntryError::RestartPending { .. })
            ));
            assert_eq!(drops.get(), 0);
            assert_eq!(
                app.census().count(origin, CodeCarrierKind::TypedState),
                census_before
            );
            assert!(matches!(
                app.runtime().resources.borrow().exact_slot(scope, resource),
                Err(ResourceError::NotProvided { .. })
            ));

            drop(value);
            assert_eq!(drops.get(), 1);
        }

        let resource_store = Resource::transient(
            ResourceId::from_u128(0x6010),
            "tests.initial-window-resource-store-contention",
            ResourceScopes::WINDOW,
        );
        assert_contention_return(resource_store, {
            move |app, scope, value| {
                let runtime = Rc::clone(app.runtime());
                let _resources = runtime.resources.borrow_mut();
                app.install_prevalidated_initial_window_resource(scope, resource_store, value)
            }
        });

        let census = Resource::transient(
            ResourceId::from_u128(0x6011),
            "tests.initial-window-resource-census-contention",
            ResourceScopes::WINDOW,
        );
        assert_contention_return(census, {
            move |app, scope, value| {
                let runtime = Rc::clone(app.runtime());
                runtime.with_census_borrowed_for_test(|| {
                    app.install_prevalidated_initial_window_resource(scope, census, value)
                })
            }
        });
    }

    fn register_drop_handler(app: &mut Application, origin: CodeOrigin, probe: OrderProbe) {
        app.register_handler_from(
            origin,
            HandlerRoute::new(HandlerCategory::Event, HandlerTarget::Application),
            move |_| {
                let _ = &probe;
            },
        )
        .unwrap();
    }

    #[test]
    fn releasing_an_entity_removes_absent_resource_dependencies_before_epoch_advance() {
        let mut app = Application::new();
        let old_epoch = app.code_epoch();
        let entity = app.new_entity(()).unwrap();
        let dependency = app
            .observe_optional_resource(app.app_scope(), INDEXED_STATE)
            .unwrap()
            .dependency();
        app.commit_resource_dependencies(entity.id(), [dependency])
            .unwrap();

        drop(entity);

        app.check_epoch_empty(old_epoch).unwrap();
        assert_eq!(
            app.advance_code_epoch_after_zero().unwrap(),
            old_epoch.checked_next().unwrap()
        );
    }

    struct OldWorkspaceState {
        value: u32,
        drops: Rc<Cell<u32>>,
    }

    impl Drop for OldWorkspaceState {
        fn drop(&mut self) {
            self.drops.set(self.drops.get() + 1);
        }
    }

    #[derive(Debug, PartialEq, Eq)]
    struct NewWorkspaceState(u32);

    const EPOCH_STATE_ID: ResourceId = ResourceId::from_u128(0x6003);
    const OLD_EPOCH_STATE: Resource<OldWorkspaceState> = Resource::snapshot_bytes(
        EPOCH_STATE_ID,
        "tests.epoch-state",
        1,
        ResourceScopes::WORKSPACE,
    );
    const NEW_EPOCH_STATE: Resource<NewWorkspaceState> = Resource::snapshot_bytes(
        EPOCH_STATE_ID,
        "tests.epoch-state",
        2,
        ResourceScopes::WORKSPACE,
    );

    #[test]
    fn exact_slot_dependency_index_excludes_same_resource_consumers_of_other_slots() {
        let mut app = Application::new();
        let app_scope = app.app_scope();
        let window = app
            .create_window_scope(ScopeKey::from_u128(0x6013), "window", None)
            .unwrap();
        let app_slot = app.provide_resource(app_scope, INDEXED_STATE, 1).unwrap();
        app.provide_resource(window, INDEXED_STATE, 2).unwrap();
        let app_consumer = app.new_entity(()).unwrap();
        let window_consumer = app.new_entity(()).unwrap();
        let app_dependency = app
            .observe_resource(app_scope, INDEXED_STATE)
            .unwrap()
            .dependency();
        let window_dependency = app
            .observe_resource(window, INDEXED_STATE)
            .unwrap()
            .dependency();
        app.commit_resource_dependencies(app_consumer.id(), [app_dependency])
            .unwrap();
        app.commit_resource_dependencies(window_consumer.id(), [window_dependency])
            .unwrap();

        let candidates = app
            .runtime()
            .resource_dependencies
            .borrow()
            .candidates_for_slots(&HashSet::from([app_slot.id()]));

        assert_eq!(
            candidates,
            vec![(
                ResourceDependencyConsumer::Entity(app_consumer.id()),
                vec![app_dependency],
            )]
        );
    }

    #[test]
    fn restore_revalidates_origin_after_decode_before_publishing() {
        let resource = RESTORE_DROP_STATE.provided_by_extension(RESTORE_EXTENSION);
        let old_drops = Rc::new(Cell::new(0));
        let mut old_app = Application::new();
        let old_scope = old_app.app_scope();
        let old_provider = old_app
            .create_owner_internal(OwnerKind::Extension, Some(old_app.owner()))
            .unwrap();
        let old_origin = old_app.owner_origin(old_provider).unwrap();
        old_app
            .runtime()
            .extensions
            .borrow_mut()
            .bind_owner_for_test(RESTORE_EXTENSION, old_origin);
        let old_slot = old_app
            .provide_resource_from(
                old_origin,
                old_scope,
                resource,
                RestoreDropProbe(old_drops.clone()),
            )
            .unwrap();
        let snapshot = old_app
            .take_resource_snapshot(&old_slot, |_| Ok(vec![1]))
            .unwrap();
        assert_eq!(old_drops.get(), 1);

        let decoded_drops = Rc::new(Cell::new(0));
        let mut app = Application::new();
        let scope = app.app_scope();
        let entity = app.new_entity(()).unwrap();
        let entity_origin = app.runtime().entity_origin(entity.id()).unwrap();
        let provider = app
            .create_owner_internal(OwnerKind::Extension, Some(entity_origin.owner()))
            .unwrap();
        let origin = app.owner_origin(provider).unwrap();
        app.runtime()
            .extensions
            .borrow_mut()
            .bind_owner_for_test(RESTORE_EXTENSION, origin);
        let result = app.restore_resource_from(
            origin,
            scope,
            resource,
            &snapshot,
            &ResourceMigrationRegistry::new(),
            |_, _| {
                drop(entity);
                Ok(RestoreDropProbe(decoded_drops.clone()))
            },
        );

        assert!(matches!(
            result,
            Err(ResourceRestoreError::Resource(ResourceError::Owner(
                OwnerError::Closing { owner }
            ))) if owner == provider
        ));
        assert_eq!(decoded_drops.get(), 1);
        assert!(
            app.read_optional_resource(scope, resource, |_| ())
                .unwrap()
                .is_none()
        );
        assert!(app.take_resource_changes().is_empty());
        assert_eq!(
            app.census().count(origin, CodeCarrierKind::ActiveExecution),
            0
        );
        assert_eq!(app.census().count(origin, CodeCarrierKind::TypedState), 0);
        assert!(matches!(
            app.owner_state(provider),
            Err(OwnerError::Stale { owner }) if owner == provider
        ));
    }

    #[test]
    fn restore_revalidates_duplicate_provider_after_decode_before_publishing() {
        let old_drops = Rc::new(Cell::new(0));
        let mut old_app = Application::new();
        let old_scope = old_app.app_scope();
        let old_slot = old_app
            .provide_resource(
                old_scope,
                RESTORE_DROP_STATE,
                RestoreDropProbe(old_drops.clone()),
            )
            .unwrap();
        let snapshot = old_app
            .take_resource_snapshot(&old_slot, |_| Ok(vec![1]))
            .unwrap();
        assert_eq!(old_drops.get(), 1);

        let duplicate_drops = Rc::new(Cell::new(0));
        let decoded_drops = Rc::new(Cell::new(0));
        let mut app = Application::new();
        let scope = app.app_scope();
        let origin = app.origin();
        let runtime = Rc::clone(app.runtime());
        let duplicate_drops_for_decode = duplicate_drops.clone();
        let decoded_drops_for_decode = decoded_drops.clone();
        let result = app.restore_resource_from(
            origin,
            scope,
            RESTORE_DROP_STATE,
            &snapshot,
            &ResourceMigrationRegistry::new(),
            move |_, _| {
                let carrier = runtime.register_carrier(
                    origin,
                    CodeCarrierKind::TypedState,
                    RESTORE_DROP_STATE.diagnostic_name(),
                );
                runtime.resources.borrow_mut().insert(
                    scope,
                    RESTORE_DROP_STATE,
                    origin,
                    RestoreDropProbe(duplicate_drops_for_decode),
                    carrier,
                );
                Ok(RestoreDropProbe(decoded_drops_for_decode))
            },
        );

        assert!(matches!(
            result,
            Err(ResourceRestoreError::Resource(
                ResourceError::DuplicateProvider {
                    resource,
                    scope: duplicate_scope,
                }
            )) if resource == RESTORE_DROP_STATE.id() && duplicate_scope == scope
        ));
        assert_eq!(decoded_drops.get(), 1);
        assert_eq!(duplicate_drops.get(), 0);
        assert!(
            app.read_optional_resource(scope, RESTORE_DROP_STATE, |_| ())
                .unwrap()
                .is_some()
        );
        assert_eq!(app.take_resource_changes().len(), 1);
        assert_eq!(
            app.census().count(origin, CodeCarrierKind::ActiveExecution),
            0
        );
        assert_eq!(app.census().count(origin, CodeCarrierKind::TypedState), 1);

        app.remove_resource(scope, RESTORE_DROP_STATE).unwrap();
        assert_eq!(duplicate_drops.get(), 1);
    }

    #[test]
    fn owner_teardown_orders_child_resources_before_parent_handlers() {
        let log = Rc::new(RefCell::new(Vec::new()));
        let mut app = Application::new();
        let parent = app
            .create_owner_internal(OwnerKind::Extension, Some(app.owner()))
            .unwrap();
        let child = app
            .create_owner_internal(OwnerKind::Extension, Some(parent))
            .unwrap();
        let parent_origin = app.owner_origin(parent).unwrap();
        let child_origin = app.owner_origin(child).unwrap();
        app.runtime()
            .extensions
            .borrow_mut()
            .bind_owner_for_test(ORDER_EXTENSION, child_origin);
        let scope = app.app_scope();
        register_drop_handler(
            &mut app,
            parent_origin,
            OrderProbe {
                label: "parent-handler",
                log: log.clone(),
                panic_on_drop: false,
            },
        );
        app.provide_resource_from(
            child_origin,
            scope,
            ORDER_STATE.provided_by_extension(ORDER_EXTENSION),
            OrderProbe {
                label: "child-resource",
                log: log.clone(),
                panic_on_drop: false,
            },
        )
        .unwrap();

        app.begin_owner_close_internal(parent).unwrap();
        let proof = app.poll_owner_quiescence_internal(parent).unwrap();
        app.finish_owner_close_internal(parent, proof).unwrap();

        assert_eq!(&*log.borrow(), &["child-resource", "parent-handler"]);
    }

    #[test]
    fn secondary_panic_payload_cannot_interrupt_later_teardown() {
        let log = Rc::new(RefCell::new(Vec::new()));
        let payload_drops = Arc::new(AtomicU32::new(0));
        let mut app = Application::new();
        let owner = app
            .create_owner_internal(OwnerKind::Extension, Some(app.owner()))
            .unwrap();
        let origin = app.owner_origin(owner).unwrap();
        register_drop_handler(
            &mut app,
            origin,
            OrderProbe {
                label: "first",
                log: log.clone(),
                panic_on_drop: true,
            },
        );
        let second = PanicPayloadProbe {
            log: log.clone(),
            payload_drops: payload_drops.clone(),
        };
        app.register_handler_from(
            origin,
            HandlerRoute::new(HandlerCategory::Event, HandlerTarget::Application),
            move |_| {
                let _ = &second;
            },
        )
        .unwrap();
        register_drop_handler(
            &mut app,
            origin,
            OrderProbe {
                label: "third",
                log: log.clone(),
                panic_on_drop: false,
            },
        );

        app.begin_owner_close_internal(owner).unwrap();
        let proof = app.poll_owner_quiescence_internal(owner).unwrap();
        let panic = catch_unwind(AssertUnwindSafe(|| {
            app.finish_owner_close_internal(owner, proof)
        }));

        assert!(panic.is_err());
        assert_eq!(&*log.borrow(), &["first", "second", "third"]);
        assert_eq!(payload_drops.load(Ordering::SeqCst), 0);
        assert_eq!(app.census().count(origin, CodeCarrierKind::CodeRegistry), 2);
        assert_eq!(app.owner_state(owner).unwrap(), OwnerState::Poisoned);
    }

    #[test]
    fn active_frame_defers_scope_resource_drop_until_close_can_resume() {
        let drops = Rc::new(Cell::new(0));
        let mut app = Application::new();
        let window = app
            .create_window_scope(ScopeKey::from_u128(0x6002), "window", None)
            .unwrap();
        let owner = app
            .runtime()
            .resource_scopes
            .borrow()
            .owner(window)
            .unwrap();
        let origin = app.owner_origin(owner).unwrap();
        let slot = app
            .provide_resource(window, WINDOW_STATE, DropProbe(drops.clone()))
            .unwrap();
        let active = app.begin_frame(origin, "active Window frame").unwrap();

        assert!(matches!(
            app.close_window_scope(window),
            Err(crate::resource::ResourceError::Owner(
                OwnerError::ActiveCarriers { owner: blocked }
            )) if blocked == owner
        ));
        assert!(slot.is_live(&app));
        assert_eq!(drops.get(), 0);

        drop(active);
        app.close_window_scope(window).unwrap();
        assert!(!slot.is_live(&app));
        assert_eq!(drops.get(), 1);
    }

    #[test]
    fn closing_scope_rejects_public_snapshot_before_encode() {
        let drops = Rc::new(Cell::new(0));
        let encoded = Cell::new(false);
        let mut app = Application::new();
        let window = app
            .create_window_scope(ScopeKey::from_u128(0x6006), "window", None)
            .unwrap();
        let owner = app
            .runtime()
            .resource_scopes
            .borrow()
            .owner(window)
            .unwrap();
        let origin = app.owner_origin(owner).unwrap();
        let slot = app
            .provide_resource(window, SNAPSHOT_WINDOW_STATE, DropProbe(drops.clone()))
            .unwrap();
        let active = app.begin_frame(origin, "active Window frame").unwrap();

        assert!(matches!(
            app.close_window_scope(window),
            Err(ResourceError::Owner(OwnerError::ActiveCarriers { owner: blocked }))
                if blocked == owner
        ));
        drop(active);
        let snapshot = app.take_resource_snapshot(&slot, |_| {
            encoded.set(true);
            Ok(Vec::new())
        });

        assert!(matches!(
            snapshot,
            Err(ResourceSnapshotError::Resource(ResourceError::Scope(
                ScopeError::Closing { scope }
            ))) if scope == window
        ));
        assert!(!encoded.get());
        assert!(slot.is_live(&app));
        assert_eq!(drops.get(), 0);

        app.close_window_scope(window).unwrap();
        assert_eq!(drops.get(), 1);
    }

    #[test]
    fn scope_close_drops_owner_handlers_before_scope_resources() {
        let log = Rc::new(RefCell::new(Vec::new()));
        let mut app = Application::new();
        let window = app
            .create_window_scope(ScopeKey::from_u128(0x6008), "window", None)
            .unwrap();
        let owner = app
            .runtime()
            .resource_scopes
            .borrow()
            .owner(window)
            .unwrap();
        let origin = app.owner_origin(owner).unwrap();
        register_drop_handler(
            &mut app,
            origin,
            OrderProbe {
                label: "handler",
                log: log.clone(),
                panic_on_drop: false,
            },
        );
        app.provide_resource(
            window,
            ORDER_STATE,
            OrderProbe {
                label: "resource",
                log: log.clone(),
                panic_on_drop: false,
            },
        )
        .unwrap();

        app.close_window_scope(window).unwrap();

        assert_eq!(&*log.borrow(), &["handler", "resource"]);
    }

    #[test]
    fn scope_close_continues_sibling_teardown_after_handler_drop_panic() {
        let log = Rc::new(RefCell::new(Vec::new()));
        let mut app = Application::new();
        let workspace = app
            .create_workspace_scope(ScopeKey::from_u128(0x6010), "workspace")
            .unwrap();
        let first = app
            .create_window_scope(ScopeKey::from_u128(0x6011), "first", Some(workspace))
            .unwrap();
        let second = app
            .create_window_scope(ScopeKey::from_u128(0x6012), "second", Some(workspace))
            .unwrap();
        let scoped = [
            (first, "first-handler", "first-resource", true),
            (second, "second-handler", "second-resource", false),
            (workspace, "workspace-handler", "workspace-resource", false),
        ];
        let mut slots = Vec::new();
        let mut owners = Vec::new();
        for (scope, handler, resource, panic_on_drop) in scoped {
            let owner = app.runtime().resource_scopes.borrow().owner(scope).unwrap();
            owners.push(owner);
            let origin = app.owner_origin(owner).unwrap();
            register_drop_handler(
                &mut app,
                origin,
                OrderProbe {
                    label: handler,
                    log: log.clone(),
                    panic_on_drop,
                },
            );
            slots.push(
                app.provide_resource(
                    scope,
                    ORDER_STATE,
                    OrderProbe {
                        label: resource,
                        log: log.clone(),
                        panic_on_drop: false,
                    },
                )
                .unwrap(),
            );
        }

        let panic = catch_unwind(AssertUnwindSafe(|| {
            app.close_workspace_scope(workspace, WorkspaceClosePolicy::CloseWindows)
        }));

        assert!(panic.is_err());
        assert_eq!(
            &*log.borrow(),
            &[
                "first-handler",
                "first-resource",
                "second-handler",
                "second-resource",
                "workspace-handler",
                "workspace-resource",
            ]
        );
        assert!(slots.iter().all(|slot| !slot.is_live(&app)));
        assert_eq!(app.owner_state(owners[0]).unwrap(), OwnerState::Poisoned);
        assert_eq!(app.owner_state(owners[1]).unwrap(), OwnerState::Closing);
        assert_eq!(app.owner_state(owners[2]).unwrap(), OwnerState::Closing);
    }

    #[test]
    fn same_kernel_next_epoch_restores_a_changed_rust_type() {
        let drops = Rc::new(Cell::new(0));
        let mut app = Application::new();
        let old_epoch = app.code_epoch();
        let old_origin = app.origin();
        let workspace = app
            .create_workspace_scope(ScopeKey::from_u128(0x6004), "workspace")
            .unwrap();
        let slot = app
            .provide_resource(
                workspace,
                OLD_EPOCH_STATE,
                OldWorkspaceState {
                    value: 41,
                    drops: drops.clone(),
                },
            )
            .unwrap();
        let entity = app.new_entity(()).unwrap();
        let dependency = app
            .observe_resource(workspace, OLD_EPOCH_STATE)
            .unwrap()
            .dependency();
        app.commit_resource_dependencies(entity.id(), [dependency])
            .unwrap();
        drop(entity);
        let snapshot = app
            .take_resource_snapshot(&slot, |state| Ok(state.value.to_le_bytes().to_vec()))
            .unwrap();

        assert_eq!(drops.get(), 1);
        app.check_epoch_empty(old_epoch).unwrap();
        let new_epoch = app.advance_code_epoch_after_zero().unwrap();
        assert_eq!(new_epoch, old_epoch.checked_next().unwrap());
        assert_eq!(app.code_epoch(), new_epoch);
        assert_eq!(
            app.scope_key(workspace).unwrap(),
            ScopeKey::from_u128(0x6004)
        );
        assert!(matches!(
            app.validate_origin(old_origin),
            Err(OwnerError::EpochMismatch { .. })
        ));

        let mut migrations = crate::resource::ResourceMigrationRegistry::new();
        migrations
            .register(OLD_EPOCH_STATE.schema(), NEW_EPOCH_STATE)
            .unwrap();
        let restored = app
            .restore_resource(
                workspace,
                NEW_EPOCH_STATE,
                &snapshot,
                &migrations,
                |source, payload| {
                    assert_eq!(source.name(), "tests.epoch-state");
                    assert_eq!(source.version(), 1);
                    let bytes: [u8; 4] = payload.try_into().map_err(|_| {
                        crate::resource::ResourceCodecError::new("invalid state bytes")
                    })?;
                    Ok(NewWorkspaceState(u32::from_le_bytes(bytes) + 1))
                },
            )
            .unwrap();

        assert_eq!(
            app.read_resource(workspace, NEW_EPOCH_STATE, |state| state.0)
                .unwrap(),
            42
        );
        assert_eq!(
            app.runtime()
                .resources
                .borrow()
                .origin(restored.id())
                .unwrap()
                .epoch(),
            new_epoch
        );
        app.check_epoch_empty(old_epoch).unwrap();
    }
}
