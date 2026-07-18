use std::collections::HashSet;
use std::rc::Rc;

use fret_core::AppWindowId;

use crate::application::{Application, RuntimeInner};
use crate::entity::EntityId;
use crate::resource::{ScopeError, ScopeId, ScopeKind};

use super::attempt::{RenderPinBatch, SealedViewRenderAttempt, ViewRenderAttempt};
use super::authority::{WindowUiAuthority, WindowUiAuthorityLease};
use super::transaction::{
    PreparedWindowPublication, WindowPublicationDraft, WindowPublicationPreparation,
};
use super::{
    InvalidatedViewPlacement, ViewPlacementId, WindowPublicationError, WindowPublicationId,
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
                runtime: Rc::downgrade(self.runtime()),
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
        self.runtime()
            .window_publications
            .borrow_mut()
            .create_placement(draft.id, entity)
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
        window: ScopeId,
    ) -> Result<WindowPublicationDraft, WindowPublicationError> {
        self.require_user_dispatch_open()?;
        if self.scope_kind(window)? != ScopeKind::Window {
            return Err(ScopeError::KindMismatch {
                scope: window,
                expected: ScopeKind::Window,
                actual: self.scope_kind(window)?,
            }
            .into());
        }
        let id = self
            .runtime()
            .window_publications
            .borrow_mut()
            .begin_publication(window);
        Ok(WindowPublicationDraft {
            runtime: Rc::downgrade(self.runtime()),
            id,
            window,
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
        })
    }

    #[doc(hidden)]
    pub fn prepare_window_publication<'app, 'authority>(
        &'app mut self,
        authority: &'authority WindowUiAuthority,
        draft: WindowPublicationDraft,
        attempts: Vec<SealedViewRenderAttempt>,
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

        let products = preparation.build_products();
        let resource_dependencies = self
            .runtime()
            .window_publications
            .borrow_mut()
            .mark_prepared(preparation.id(), products)?;
        {
            let mut graph = self.runtime().resource_dependencies.borrow_mut();
            for (placement, dependencies) in resource_dependencies {
                graph.replace_view_placement(preparation.id(), placement, dependencies);
            }
        }
        let id = preparation.id();
        let attempt_pins = preparation.finish();
        Ok(PreparedWindowPublication {
            app: self,
            _authority: authority,
            id,
            attempt_pins: Some(attempt_pins),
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

    #[doc(hidden)]
    pub fn take_invalidated_view_placements(&mut self) -> Vec<InvalidatedViewPlacement> {
        self.runtime()
            .window_publications
            .borrow_mut()
            .take_invalidated()
    }
}

impl RuntimeInner {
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
            self.request_restart(crate::restart::RuntimeRestartReason::UiRuntimeAbandoned);
        }
    }

    pub(super) fn abandon_window_ui_authority(&self) {
        {
            let mut publications = self.window_publications.borrow_mut();
            publications.fail_close_ui_managed_heads();
            publications.release_ui_authority();
        }
        self.request_restart(crate::restart::RuntimeRestartReason::UiRuntimeAbandoned);
    }

    pub(super) fn abort_window_publication(&self, publication: WindowPublicationId) {
        let aborted = self.window_publications.borrow_mut().abort(publication);
        if aborted.is_some() {
            self.resource_dependencies
                .borrow_mut()
                .remove_publication(publication);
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
        _publication: WindowPublicationId,
        retired: Option<WindowPublicationId>,
    ) {
        if let Some(retired) = retired {
            self.resource_dependencies
                .borrow_mut()
                .remove_publication(retired);
            self.window_publications
                .borrow_mut()
                .remove_retired(retired);
        }
    }

    pub(crate) fn invalidate_view_placements_for_entity(&self, entity: EntityId) {
        self.window_publications
            .borrow_mut()
            .invalidate_entity(entity);
    }

    pub(crate) fn release_view_placements_for_entity(&self, entity: EntityId) {
        self.window_publications.borrow_mut().detach_entity(entity);
    }

    pub(crate) fn close_window_publication_state(&self, window: ScopeId) {
        let publications = self.window_publications.borrow_mut().remove_window(window);
        let mut dependencies = self.resource_dependencies.borrow_mut();
        for publication in publications {
            dependencies.remove_publication(publication);
        }
    }
}
