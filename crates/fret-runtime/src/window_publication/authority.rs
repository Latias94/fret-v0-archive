use std::rc::{Rc, Weak};

use crate::application::{Application, RuntimeInner};
use crate::resource::ScopeId;

use super::{WindowPublicationError, WindowPublicationId};

/// Exclusive integration capability for one Application's Window UI publication owner.
#[doc(hidden)]
pub struct WindowUiAuthority {
    pub(super) lease: Option<WindowUiAuthorityLease>,
}

pub(super) struct WindowUiAuthorityLease {
    pub(super) runtime: Weak<RuntimeInner>,
    pub(super) active: bool,
}

impl WindowUiAuthority {
    pub fn validate(&self, app: &Application) -> Result<(), WindowPublicationError> {
        let lease = self
            .lease
            .as_ref()
            .filter(|lease| lease.active)
            .ok_or(WindowPublicationError::InvalidUiAuthority)?;
        let runtime = lease
            .runtime
            .upgrade()
            .ok_or(WindowPublicationError::InvalidUiAuthority)?;
        if !Rc::ptr_eq(&runtime, app.runtime())
            || !runtime.window_publications.borrow().ui_authority_attached()
        {
            return Err(WindowPublicationError::InvalidUiAuthority);
        }
        Ok(())
    }

    pub fn managed_window_scopes(
        &self,
        app: &Application,
    ) -> Result<Vec<ScopeId>, WindowPublicationError> {
        self.validate(app)?;
        Ok(app
            .runtime()
            .window_publications
            .borrow()
            .managed_window_scopes())
    }

    pub fn request_retirement_restart(
        &self,
        app: &Application,
        window: ScopeId,
        publication: WindowPublicationId,
    ) -> Result<(), WindowPublicationError> {
        self.validate(app)?;
        app.runtime().request_restart(
            crate::restart::RuntimeRestartReason::UiPublicationRetirementPanicked {
                window,
                publication,
            },
        );
        Ok(())
    }

    /// Fence ordinary runtime work after current-head UI execution panics.
    #[doc(hidden)]
    pub fn request_execution_restart(
        &self,
        app: &Application,
        window: ScopeId,
        publication: WindowPublicationId,
        phase: crate::restart::UiWindowExecutionPhase,
    ) -> Result<(), WindowPublicationError> {
        self.validate(app)?;
        app.runtime().request_restart(
            crate::restart::RuntimeRestartReason::UiWindowExecutionPanicked {
                window,
                publication,
                phase,
            },
        );
        Ok(())
    }

    pub fn abandon(&mut self) {
        if let Some(mut lease) = self.lease.take()
            && std::mem::replace(&mut lease.active, false)
            && let Some(runtime) = lease.runtime.upgrade()
        {
            runtime.abandon_window_ui_authority();
        }
    }
}

impl std::fmt::Debug for WindowUiAuthority {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("WindowUiAuthority")
            .field(
                "active",
                &self.lease.as_ref().is_some_and(|lease| lease.active),
            )
            .finish_non_exhaustive()
    }
}

impl Drop for WindowUiAuthorityLease {
    fn drop(&mut self) {
        if std::mem::replace(&mut self.active, false)
            && let Some(runtime) = self.runtime.upgrade()
        {
            runtime.release_or_abandon_window_ui_authority();
        }
    }
}
