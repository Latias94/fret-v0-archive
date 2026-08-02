use std::cell::Cell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::{Rc, Weak};

use crate::application::{Application, RuntimeInner};
use crate::execution::{DispatcherHandle, FutureSpawner};
use crate::resource::ScopeId;
use crate::task::dispose_panic_payload;

use super::attempt::{PreparedPinBatch, SealedViewRenderAttempt};
use super::authority::WindowUiRetentionRegistration;
use super::store::PreparedPlacementProduct;
use super::{
    PreparedWindowHandlerBinding, WindowPublicationError, WindowPublicationId,
    WindowSubscriptionActivationOutcome, WindowUiAuthority, WindowUiRetention,
};

/// A detached Window candidate. Dropping it aborts the candidate.
#[doc(hidden)]
pub struct WindowPublicationDraft {
    pub(super) runtime: Weak<RuntimeInner>,
    pub(super) id: WindowPublicationId,
    pub(super) window: ScopeId,
    pub(super) handler_site_sequence: Rc<Cell<u32>>,
    pub(super) active: bool,
}

impl WindowPublicationDraft {
    pub const fn id(&self) -> WindowPublicationId {
        self.id
    }

    fn disarm(&mut self) {
        self.active = false;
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
        if self.active
            && let Some(runtime) = self.runtime.upgrade()
        {
            runtime.abort_window_publication(self.id);
        }
    }
}

pub(super) struct WindowPublicationPreparation {
    draft: Option<WindowPublicationDraft>,
    attempts: Option<Vec<SealedViewRenderAttempt>>,
    pins: Option<PreparedPinBatch>,
}

impl WindowPublicationPreparation {
    pub(super) fn new(
        draft: WindowPublicationDraft,
        attempts: Vec<SealedViewRenderAttempt>,
    ) -> Self {
        Self {
            draft: Some(draft),
            attempts: Some(attempts),
            pins: None,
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

    pub(super) fn finish(mut self) -> PreparedPinBatch {
        let mut draft = self
            .draft
            .take()
            .expect("a successful preparation must retain its draft");
        draft.disarm();
        drop(draft);
        self.pins
            .take()
            .expect("a successful preparation must retain its render pins")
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
    }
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
    pub(super) external_ui_retention: Option<Rc<WindowUiRetentionRegistration>>,
    pub(super) active: bool,
}

impl<'app> PreparedWindowPublication<'app, '_> {
    pub const fn id(&self) -> WindowPublicationId {
        self.id
    }

    #[doc(hidden)]
    pub fn handler_bindings(&self) -> &[PreparedWindowHandlerBinding] {
        &self.handler_bindings
    }

    /// Registers the sibling UI product before it becomes reachable outside the runtime.
    #[doc(hidden)]
    pub fn register_external_ui_retention(
        &mut self,
    ) -> Result<WindowUiRetention, WindowPublicationError> {
        if self.external_ui_retention.is_some() {
            return Err(WindowPublicationError::PublicationRetentionConflict {
                publication: self.id,
            });
        }
        let app = self
            .app
            .as_deref()
            .expect("a prepared publication retains its exclusive Application borrow");
        let (registration, retention) =
            WindowUiRetentionRegistration::register(app.runtime(), self.window, self.id);
        self.external_ui_retention = Some(registration);
        Ok(retention)
    }

    /// Performs the sole visibility operation: one infallible current-head swap.
    pub fn publish(mut self) -> WindowPublicationSwap<'app> {
        let app = self
            .app
            .take()
            .expect("a prepared publication retains its exclusive Application borrow");
        let runtime = Rc::clone(app.runtime());
        let retired = runtime.publish_window_publication(self.id);
        if let Some(retention) = self.external_ui_retention.take() {
            retention.mark_published();
        }
        self.active = false;
        let attempt_pins = self
            .attempt_pins
            .take()
            .expect("a prepared publication must own its render pins until publish");
        WindowPublicationSwap {
            app,
            window: self.window,
            publication: self.id,
            retired,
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
            if let Some(retention) = self.external_ui_retention.take() {
                retention.fail();
            }
            if let Some(app) = self.app.as_deref_mut() {
                app.runtime().abort_window_publication(self.id);
            }
            self.active = false;
        }
        drop(self.attempt_pins.take());
    }
}

/// Result of an already-completed Window head swap.
#[doc(hidden)]
pub struct WindowPublicationSwap<'app> {
    app: &'app mut Application,
    window: ScopeId,
    publication: WindowPublicationId,
    retired: Option<WindowPublicationId>,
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
            let runtime = Rc::clone(self.app.runtime());
            runtime.abandon_window_subscription_activation(self.publication);
            runtime.finish_window_publication_swap(self.publication, self.retired);
            self.active = false;
        }
        drop(self.attempt_pins.take());
    }
}

impl WindowPublicationSwap<'_> {
    pub const fn publication_id(&self) -> WindowPublicationId {
        self.publication
    }

    pub const fn retired_publication_id(&self) -> Option<WindowPublicationId> {
        self.retired
    }

    /// Fails closed when the sibling UI store lost the product named by the retired runtime head.
    ///
    /// The new head stays committed. Dropping this swap aborts every unstarted source and completes
    /// internal retirement without executing source activators.
    #[doc(hidden)]
    pub fn fail_missing_external_ui_retirement(self) {
        let retired = self
            .retired
            .expect("missing external retirement requires one retired publication");
        self.app
            .runtime()
            .fail_missing_window_ui_retention(self.window, retired);
    }

    /// Finish post-commit source activation and deferred retirement.
    ///
    /// The Window head has already changed. A restart outcome never means the old head was
    /// restored.
    #[doc(hidden)]
    pub fn complete(self) -> WindowSubscriptionActivationOutcome {
        let (dispatcher, spawner) = self.app.execution_ports().unzip();
        self.complete_with_optional_execution(dispatcher, spawner.as_deref())
    }

    #[cfg(test)]
    pub(crate) fn complete_with_spawner(
        self,
        spawner: &dyn FutureSpawner,
    ) -> WindowSubscriptionActivationOutcome {
        let dispatcher = self.app.execution_ports().map(|(dispatcher, _)| dispatcher);
        self.complete_with_optional_execution(dispatcher, Some(spawner))
    }

    fn complete_with_optional_execution(
        mut self,
        dispatcher: Option<DispatcherHandle>,
        spawner: Option<&dyn FutureSpawner>,
    ) -> WindowSubscriptionActivationOutcome {
        let runtime = Rc::clone(self.app.runtime());
        let outcome =
            self.app
                .activate_window_subscription_sources(self.publication, dispatcher, spawner);
        runtime.finish_window_publication_swap(self.publication, self.retired);
        self.active = false;
        outcome
    }
}
