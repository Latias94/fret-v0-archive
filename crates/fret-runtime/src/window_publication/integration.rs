use std::collections::{HashMap, HashSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;

use fret_core::AppWindowId;

use crate::application::{Application, RuntimeInner};
use crate::code_registry::TakeCodeError;
use crate::entity::EntityId;
use crate::handler::HandlerError;
use crate::owner::{OwnerId, OwnerKind};
use crate::resource::{
    ResourceDependency, ResourceId, ResourceObservationState, ScopeError, ScopeId, ScopeKind,
};
use crate::task::dispose_panic_payload;

use super::attempt::{RenderPinBatch, SealedViewRenderAttempt, ViewRenderAttempt};
use super::authority::{
    ExtensionWindowUiRetiredProduct, ExtensionWindowUiRetirementTarget, WindowUiAuthority,
    WindowUiAuthorityLease, WindowUiProductAttribution,
};
use super::handler_binding::PendingWindowHandler;
use super::subscription_binding::{PendingWindowSubscription, PendingWindowSubscriptionBinding};
use super::transaction::{
    PreparedWindowPublication, WindowPublicationDraft, WindowPublicationPreparation,
};
use super::{
    InvalidatedViewPlacement, PreparedWindowHandlerBinding, ViewPlacementId, WindowHandlerBinding,
    WindowHandlerKindId, WindowPublicationError, WindowPublicationId,
};

impl Application {
    #[doc(hidden)]
    pub fn acquire_window_ui_authority(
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
            }),
        })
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
        self.runtime()
            .window_publications
            .borrow_mut()
            .bind_platform_window(platform_window, scope)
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

    #[doc(hidden)]
    pub fn create_view_placement(
        &mut self,
        draft: &WindowPublicationDraft,
        entity: EntityId,
    ) -> Result<ViewPlacementId, WindowPublicationError> {
        self.require_user_dispatch_open()?;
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
            publications.begin_publication(window)
        };
        Ok(WindowPublicationDraft {
            runtime: Rc::downgrade(self.runtime()),
            id,
            window,
            handler_site_sequence: Rc::new(std::cell::Cell::new(0)),
            active: true,
        })
    }

    #[doc(hidden)]
    pub fn begin_view_render(
        &mut self,
        draft: &WindowPublicationDraft,
        placement: ViewPlacementId,
    ) -> Result<ViewRenderAttempt, WindowPublicationError> {
        self.require_user_dispatch_open()?;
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
            entity_dependencies: Vec::new(),
            pins,
            handler_site_sequence: Rc::clone(&draft.handler_site_sequence),
        })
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
        mut pending_handlers: Vec<PendingWindowHandler>,
        pending_subscriptions: Vec<PendingWindowSubscription>,
    ) -> Result<PreparedWindowPublication<'app, 'authority>, WindowPublicationError> {
        let mut preparation = WindowPublicationPreparation::new(draft, attempts);
        self.require_user_dispatch_open()?;
        authority.validate(self)?;
        let runtime = preparation.runtime()?;
        if !Rc::ptr_eq(&runtime, self.runtime()) {
            return Err(WindowPublicationError::ForeignPublication {
                publication: preparation.id(),
            });
        }
        let mut seen = HashSet::with_capacity(preparation.attempts().len());
        let mut attempt_owners = HashMap::with_capacity(preparation.attempts().len());
        for attempt in preparation.attempts() {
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
        }

        let direct_handler_sites: Vec<_> = pending_handlers
            .iter()
            .map(PendingWindowHandler::site_id)
            .collect();
        let mut handler_sites = HashSet::with_capacity(pending_handlers.len());
        let publication_window = preparation.window();
        for handler in &pending_handlers {
            handler.validate_for(
                &runtime,
                preparation.id(),
                publication_window,
                &attempt_owners,
            )?;
            if !handler_sites.insert(handler.site_id()) {
                return Err(WindowPublicationError::DuplicatePendingHandlerSite {
                    site: handler.site_id(),
                });
            }
        }

        let mut subscription_keys = HashSet::with_capacity(pending_subscriptions.len());
        let mut subscription_parts = Vec::with_capacity(pending_subscriptions.len());
        for subscription in pending_subscriptions {
            subscription.validate_for(&runtime, preparation.id())?;
            let (parts, handler) = subscription.into_parts();
            if !subscription_keys.insert((parts.placement, parts.key.clone())) {
                return Err(WindowPublicationError::DuplicateWindowSubscriptionKey {
                    placement: parts.placement,
                    key: parts.key,
                });
            }
            handler.validate_for(
                &runtime,
                preparation.id(),
                publication_window,
                &attempt_owners,
            )?;
            if !handler_sites.insert(handler.site_id()) {
                return Err(WindowPublicationError::DuplicatePendingHandlerSite {
                    site: handler.site_id(),
                });
            }
            pending_handlers.push(handler);
            subscription_parts.push(parts);
        }
        if !subscription_parts.is_empty() && !self.has_execution_ports() {
            return Err(WindowPublicationError::SubscriptionExecutionUnavailable);
        }

        pending_handlers.sort_unstable_by_key(|handler| handler.site_id().sequence());
        let products = preparation.build_products();
        let handler_batch = runtime.install_window_handlers(
            preparation.window(),
            preparation.id(),
            pending_handlers,
        )?;
        let mut products_by_site = handler_batch.products_by_site();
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
                        super::handler_binding::WindowHandlerMembership::WindowRoot => {
                            super::PreparedWindowHandlerInvocation::WindowRoot
                        }
                        super::handler_binding::WindowHandlerMembership::Placement(_) => {
                            super::PreparedWindowHandlerInvocation::Entity
                        }
                    },
                ))
            })
            .collect::<Result<Vec<_>, WindowPublicationError>>()?;
        let subscription_origins: Vec<_> = subscription_parts
            .iter()
            .map(|declaration| declaration.origin)
            .collect();
        let subscription_bindings = subscription_parts
            .into_iter()
            .map(|declaration| {
                let callback = products_by_site.remove(&declaration.callback_site).ok_or(
                    WindowPublicationError::HandlerSiteAssociation {
                        publication: preparation.id(),
                    },
                )?;
                debug_assert!(matches!(
                    callback.membership,
                    super::handler_binding::WindowHandlerMembership::Placement(_)
                ));
                Ok(PendingWindowSubscriptionBinding::new(
                    declaration,
                    callback.binding,
                ))
            })
            .collect::<Result<Vec<_>, WindowPublicationError>>()?;
        if !products_by_site.is_empty() {
            return Err(WindowPublicationError::HandlerSiteAssociation {
                publication: preparation.id(),
            });
        }
        let subscription_batch = runtime.install_window_subscriptions(
            preparation.window(),
            preparation.id(),
            subscription_bindings,
        )?;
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
            handler_batch
                .published_products()
                .into_iter()
                .map(|product| product.binding.handler_id().origin()),
        );
        retained_origins.extend(subscription_origins);
        let external_ui_attribution = WindowUiProductAttribution::from_runtime_origins(
            &runtime,
            preparation.window(),
            preparation.id(),
            retained_origins,
        )?;
        let products = self
            .runtime()
            .window_publications
            .borrow_mut()
            .mark_prepared(
                preparation.id(),
                products,
                handler_batch.published_products(),
                subscription_batch.products().to_vec(),
                subscription_batch.new_sources(),
            )?;
        handler_batch.disarm();
        subscription_batch.disarm();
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
        let attempt_pins = preparation.finish();
        Ok(PreparedWindowPublication {
            app: Some(self),
            _authority: authority,
            id,
            window,
            attempt_pins: Some(attempt_pins),
            handler_bindings: installed_handler_bindings,
            external_ui_attribution: Some(external_ui_attribution),
            active: true,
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
        self.invoke_window_typed_handler_admitted(handler, route, scope, binding, payload)
            .map_err(WindowPublicationError::from)
    }

    /// Invoke one current Window handler with a stack-borrowed UI action-state port.
    #[doc(hidden)]
    pub fn invoke_window_typed_handler_with_action_port<'a, P: 'static, R: 'static>(
        &'a mut self,
        binding: WindowHandlerBinding,
        expected_kind: WindowHandlerKindId,
        action_port: crate::ui_integration::HandlerActionPort<'a>,
        payload: P,
    ) -> Result<R, WindowPublicationError> {
        self.require_user_dispatch_open()?;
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
        self.invoke_window_typed_handler_admitted_with_action_port(
            handler,
            route,
            scope,
            binding,
            action_port,
            payload,
        )
        .map_err(WindowPublicationError::from)
    }

    #[doc(hidden)]
    pub fn take_invalidated_view_placements(&mut self) -> Vec<InvalidatedViewPlacement> {
        self.runtime()
            .window_publications
            .borrow_mut()
            .take_invalidated()
    }
}

impl RuntimeInner {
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
            let abandoned = !publications.ui_managed_windows.is_empty();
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
            self.cleanup_window_handlers(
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
                self.cleanup_window_handlers(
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
        self.cleanup_window_handlers(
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
                self.cleanup_window_handlers(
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
