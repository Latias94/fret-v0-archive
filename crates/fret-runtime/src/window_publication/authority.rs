use std::cell::Cell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::{Rc, Weak};

use crate::application::{Application, ApplicationLifetimeAnchor, RuntimeInner};
use crate::census::{CarrierId, CodeCarrierKind};
use crate::resource::ScopeId;
use crate::task::dispose_panic_payload;

use super::transaction::{WindowPublicationRetirementProof, WindowPublicationRetirementRequest};
use super::{WindowPublicationError, WindowPublicationId};

/// Exclusive integration capability for one Application's Window UI publication owner.
#[doc(hidden)]
pub struct WindowUiAuthority {
    pub(super) lease: Option<WindowUiAuthorityLease>,
}

pub(super) struct WindowUiAuthorityLease {
    pub(super) anchor: ApplicationLifetimeAnchor,
    pub(super) active: bool,
}

pub(super) struct WindowUiRetentionRegistration {
    runtime: Weak<RuntimeInner>,
    window: ScopeId,
    publication: WindowPublicationId,
    carrier: CarrierId,
    state: Cell<WindowUiRetentionState>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum WindowUiRetentionState {
    Registered,
    Published,
    Failed,
    Released,
}

/// Linear proof that one sibling-owned Window UI product remains counted by the runtime census.
///
/// The receipt is intentionally opaque and non-cloneable. It must live inside the external UI
/// product and can release its carrier only after the runtime head was published and every field of
/// that product was destroyed. Dropping it at any other point fails closed.
#[doc(hidden)]
#[must_use = "an external Window UI product must retain this receipt until complete destruction"]
pub struct WindowUiRetention {
    registration: Option<Rc<WindowUiRetentionRegistration>>,
}

/// Outcome of consuming one external Window UI retention receipt after product cleanup.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowUiRetentionFinish {
    Released,
    RestartRequired,
}

/// Outcome of destroying an external UI product for one exact committed replacement.
#[doc(hidden)]
#[derive(Debug)]
pub enum WindowUiRetirementFinish {
    Retired(WindowPublicationRetirementProof),
    RestartRequired,
}

impl WindowUiAuthority {
    pub fn validate(&self, app: &Application) -> Result<(), WindowPublicationError> {
        let lease = self
            .lease
            .as_ref()
            .filter(|lease| lease.active)
            .ok_or(WindowPublicationError::InvalidUiAuthority)?;
        let runtime = lease.anchor.runtime();
        if !Rc::ptr_eq(runtime, app.runtime())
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
        if let Some(lease) = self.lease.as_mut()
            && std::mem::replace(&mut lease.active, false)
        {
            lease.anchor.runtime().abandon_window_ui_authority();
        }
    }
}

impl WindowUiRetentionRegistration {
    /// Registers one external Window UI product before it becomes reachable from a publication
    /// head or the sibling UI product store.
    pub(super) fn register(
        runtime: &Rc<RuntimeInner>,
        window: ScopeId,
        publication: WindowPublicationId,
    ) -> (Rc<Self>, WindowUiRetention) {
        let origin = runtime.root_origin();
        let carrier = runtime.register_carrier(
            origin,
            CodeCarrierKind::ExternalRegistration,
            format!(
                "external WindowUiPublication retention: window={window:?} publication={publication:?}"
            ),
        );
        runtime.register_external_window_ui_product();
        let registration = Rc::new(Self {
            runtime: Rc::downgrade(runtime),
            window,
            publication,
            carrier,
            state: Cell::new(WindowUiRetentionState::Registered),
        });
        (
            Rc::clone(&registration),
            WindowUiRetention {
                registration: Some(registration),
            },
        )
    }

    pub(super) fn mark_published(&self) -> Result<(), WindowPublicationError> {
        if self.state.get() == WindowUiRetentionState::Registered {
            self.state.set(WindowUiRetentionState::Published);
            return Ok(());
        }
        Err(WindowPublicationError::PublicationRetentionFailed {
            publication: self.publication,
        })
    }

    pub(super) fn fail(&self) {
        if matches!(
            self.state.get(),
            WindowUiRetentionState::Failed | WindowUiRetentionState::Released
        ) {
            return;
        }
        self.state.set(WindowUiRetentionState::Failed);
        let Some(runtime) = self.runtime.upgrade() else {
            return;
        };
        if let Err(payload) = catch_unwind(AssertUnwindSafe(|| {
            runtime.require_carrier_registered(self.carrier)
        })) {
            let _ = dispose_panic_payload(payload);
        }
        runtime.fence_window_ui_retirement(self.window, self.publication);
    }

    fn release(&self) -> WindowUiRetentionFinish {
        if self.state.get() != WindowUiRetentionState::Published {
            self.fail();
            return WindowUiRetentionFinish::RestartRequired;
        }
        let Some(runtime) = self.runtime.upgrade() else {
            self.state.set(WindowUiRetentionState::Released);
            return WindowUiRetentionFinish::Released;
        };
        let unregister = catch_unwind(AssertUnwindSafe(|| {
            runtime.unregister_carrier(self.carrier)
        }));
        match unregister {
            Ok(Ok(())) => {
                if !runtime.release_external_window_ui_product() {
                    self.fail();
                    return WindowUiRetentionFinish::RestartRequired;
                }
                self.state.set(WindowUiRetentionState::Released);
                WindowUiRetentionFinish::Released
            }
            Ok(Err(_)) => {
                self.fail();
                WindowUiRetentionFinish::RestartRequired
            }
            Err(payload) => {
                let _ = dispose_panic_payload(payload);
                self.fail();
                WindowUiRetentionFinish::RestartRequired
            }
        }
    }

    fn release_for_retirement(
        &self,
        request: WindowPublicationRetirementRequest,
    ) -> WindowUiRetirementFinish {
        if !request.matches_registration(&self.runtime, self.window, self.publication) {
            self.fail();
            return WindowUiRetirementFinish::RestartRequired;
        }
        match self.release() {
            WindowUiRetentionFinish::Released => {
                WindowUiRetirementFinish::Retired(request.into_proof())
            }
            WindowUiRetentionFinish::RestartRequired => WindowUiRetirementFinish::RestartRequired,
        }
    }
}

impl WindowUiRetention {
    /// Releases the receipt after every field in the external UI product was destroyed.
    ///
    /// # Safety
    ///
    /// The caller must have destroyed every code-bearing field associated with this receipt. If
    /// any field failed cleanup, dropping the receipt is the required fail-closed path.
    #[doc(hidden)]
    pub unsafe fn release_after_cleanup(mut self) -> WindowUiRetentionFinish {
        self.registration
            .take()
            .expect("a live Window UI retention receipt owns one registration")
            .release()
    }

    /// Releases the receipt and produces proof for one exact post-commit replacement.
    ///
    /// # Safety
    ///
    /// The caller must have destroyed every code-bearing field associated with this receipt. If
    /// any field failed cleanup, dropping the receipt is the required fail-closed path.
    #[doc(hidden)]
    pub unsafe fn release_after_cleanup_for_retirement(
        mut self,
        request: WindowPublicationRetirementRequest,
    ) -> WindowUiRetirementFinish {
        self.registration
            .take()
            .expect("a live Window UI retention receipt owns one registration")
            .release_for_retirement(request)
    }

    #[cfg(test)]
    pub(crate) fn carrier_for_test(&self) -> CarrierId {
        self.registration
            .as_ref()
            .expect("a live Window UI retention receipt owns one registration")
            .carrier
    }
}

impl RuntimeInner {
    pub(super) fn fence_window_ui_retirement(
        &self,
        window: ScopeId,
        publication: WindowPublicationId,
    ) {
        self.poison_owner(self.root_origin().owner());
        self.request_restart(
            crate::restart::RuntimeRestartReason::UiPublicationRetirementFailed {
                window,
                publication,
            },
        );
    }

    pub(super) fn fail_missing_window_ui_retention(
        &self,
        window: ScopeId,
        publication: WindowPublicationId,
    ) {
        let origin = self.root_origin();
        self.register_carrier(
            origin,
            CodeCarrierKind::ExternalRegistration,
            format!(
                "missing WindowUiPublication retention accounting: window={window:?} publication={publication:?}"
            ),
        );
        self.fence_window_ui_retirement(window, publication);
    }
}

impl Drop for WindowUiRetention {
    fn drop(&mut self) {
        if let Some(registration) = self.registration.take() {
            registration.fail();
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
        if std::mem::replace(&mut self.active, false) {
            self.anchor
                .runtime()
                .release_or_abandon_window_ui_authority();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use crate::census::EpochCensusError;
    use crate::owner::OwnerState;
    use crate::resource::ScopeKey;
    use crate::restart::RuntimeRestartReason;

    use super::*;

    #[test]
    fn ui_authority_anchors_runtime_accounting_after_application_drop() {
        let mut app = Application::new();
        let runtime = Rc::downgrade(app.runtime());
        let authority = app.acquire_window_ui_authority().unwrap();

        drop(app);

        assert!(runtime.upgrade().is_some());
        drop(authority);
        assert!(runtime.upgrade().is_none());
    }

    #[test]
    fn published_retention_releases_only_when_its_receipt_is_consumed() {
        let mut app = Application::new();
        let window = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_6001),
                "publication retention release",
                None,
            )
            .unwrap();
        let authority = app.acquire_window_ui_authority().unwrap();
        let draft = app.begin_window_publication(&authority, window).unwrap();
        let publication = draft.id();
        let epoch = app.code_epoch();
        let (registration, retention) =
            WindowUiRetentionRegistration::register(app.runtime(), window, publication);
        registration.mark_published().unwrap();
        assert_eq!(app.runtime().outstanding_window_ui_product_count(), 1);

        let blocked = app.check_epoch_empty(epoch).unwrap_err();
        assert_eq!(blocked.blockers().len(), 1);
        assert_eq!(
            // SAFETY: this unit test registered no external UI product fields.
            unsafe { retention.release_after_cleanup() },
            WindowUiRetentionFinish::Released
        );

        app.check_epoch_empty(epoch).unwrap();
        assert_eq!(app.runtime().outstanding_window_ui_product_count(), 0);
        assert_eq!(app.restart_reason(), None);
    }

    #[test]
    fn unconsumed_publication_retention_fails_closed_and_stays_blocking() {
        let mut app = Application::new();
        let window = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_6002),
                "unconsumed publication retention",
                None,
            )
            .unwrap();
        let authority = app.acquire_window_ui_authority().unwrap();
        let publication = app
            .begin_window_publication(&authority, window)
            .unwrap()
            .id();
        let epoch = app.code_epoch();
        let (registration, retention) =
            WindowUiRetentionRegistration::register(app.runtime(), window, publication);
        registration.mark_published().unwrap();

        drop(retention);

        let error = app.check_epoch_empty(epoch).unwrap_err();
        assert_eq!(error.blockers().len(), 1);
        assert!(error.blockers()[0].label().contains(&format!("{window:?}")));
        assert!(
            error.blockers()[0]
                .label()
                .contains(&format!("{publication:?}"))
        );
        assert_eq!(app.owner_state(app.owner()), Ok(OwnerState::Poisoned));
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::UiPublicationRetirementFailed {
                window,
                publication,
            })
        );
    }

    #[test]
    fn cleanup_failure_after_carrier_loss_poisons_the_census_ledger() {
        let mut app = Application::new();
        let window = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_6003),
                "publication accounting fault",
                None,
            )
            .unwrap();
        let authority = app.acquire_window_ui_authority().unwrap();
        let publication = app
            .begin_window_publication(&authority, window)
            .unwrap()
            .id();
        let epoch = app.code_epoch();
        let (registration, retention) =
            WindowUiRetentionRegistration::register(app.runtime(), window, publication);
        registration.mark_published().unwrap();
        app.runtime()
            .unregister_carrier(retention.carrier_for_test())
            .unwrap();

        assert_eq!(
            // SAFETY: this unit test registered no external UI product fields.
            unsafe { retention.release_after_cleanup() },
            WindowUiRetentionFinish::RestartRequired
        );

        assert!(matches!(
            app.check_epoch_empty(epoch),
            Err(EpochCensusError::LedgerPoisoned { .. })
        ));
        assert_eq!(app.owner_state(app.owner()), Ok(OwnerState::Poisoned));
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::UiPublicationRetirementFailed {
                window,
                publication,
            })
        );
    }
}
