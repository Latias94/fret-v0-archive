use std::sync::Arc;

use crate::subscription::source::{SourceDecodeError, SourceFailurePhase};

use super::super::WindowPublicationError;
use super::contract::{WINDOW_SUBSCRIPTION_HANDLER_KIND, WindowSubscriptionSourceId};

impl crate::application::Application {
    fn drain_window_subscription_source(
        &mut self,
        source: WindowSubscriptionSourceId,
    ) -> Result<usize, WindowPublicationError> {
        let identity = self
            .runtime()
            .window_subscriptions
            .borrow()
            .identity(source)
            .ok_or(WindowPublicationError::StaleWindowSubscription { source_id: source })?;
        let callback = self
            .runtime()
            .window_publications
            .borrow()
            .resolve_current_subscription(&identity, source)?;
        let (ingress, inbox, capability) = self
            .runtime()
            .active_window_subscription_parts(source)
            .ok_or(WindowPublicationError::StaleWindowSubscription { source_id: source })?;
        if inbox.take_accounting_failure() {
            self.runtime().window_subscriptions.borrow().record_failure(
                source,
                SourceFailurePhase::Accounting,
                "the Window source wake path lost its exact ready notification",
            );
            self.runtime()
                .window_subscriptions
                .borrow_mut()
                .begin_retire(source);
            self.runtime()
                .request_restart(crate::restart::RuntimeRestartReason::UiPlacementWorkFailed);
            return Err(WindowPublicationError::SubscriptionIngressAccounting {
                source_id: source,
            });
        }
        let payloads = inbox.take_all();
        let count = payloads.len();
        for payload in payloads {
            let decoded = self.invoke_managed_subscription_ingress(
                capability,
                &ingress,
                "Window Subscription callback",
                |app| {
                    app.invoke_window_typed_handler::<Arc<[u8]>, Result<(), SourceDecodeError>>(
                        callback,
                        WINDOW_SUBSCRIPTION_HANDLER_KIND,
                        payload,
                    )
                },
            )??;
            if let Err(error) = decoded {
                self.runtime().window_subscriptions.borrow().record_failure(
                    source,
                    SourceFailurePhase::Decode,
                    error.message(),
                );
                self.runtime()
                    .window_subscriptions
                    .borrow_mut()
                    .begin_retire(source);
                break;
            }
        }
        Ok(count)
    }

    /// Drain ready sources in stable placement/key order for one current Window head.
    #[doc(hidden)]
    pub fn drain_window_subscriptions(
        &mut self,
        window: crate::resource::ScopeId,
    ) -> Result<usize, WindowPublicationError> {
        self.require_user_dispatch_open()?;
        let ready_sources = self
            .runtime()
            .window_subscriptions
            .borrow()
            .take_ready_sources(window);
        if ready_sources.is_empty() {
            return Ok(0);
        }
        let mut sources = match self
            .runtime()
            .window_publications
            .borrow()
            .current_ready_subscription_sources(window, ready_sources.iter().copied())
        {
            Ok(sources) => sources,
            Err(error) => {
                self.runtime()
                    .window_subscriptions
                    .borrow()
                    .restore_ready_sources(window, ready_sources);
                return Err(error);
            }
        };
        {
            let subscriptions = self.runtime().window_subscriptions.borrow();
            sources.retain(|source| {
                #[cfg(test)]
                subscriptions.note_drain_source_visit();
                subscriptions.is_active(*source)
            });
        }
        let mut drained = 0_usize;
        let mut active_sources = sources.into_iter();
        while let Some(source) = active_sources.next() {
            match self.drain_window_subscription_source(source) {
                Ok(count) => drained = drained.saturating_add(count),
                Err(error) => {
                    self.runtime()
                        .window_subscriptions
                        .borrow()
                        .restore_ready_sources(window, active_sources);
                    return Err(error);
                }
            }
        }
        Ok(drained)
    }
}
