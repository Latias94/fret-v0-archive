use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;
use std::sync::Arc;

use crate::application::{OwnerReapPolicy, RuntimeInner};
use crate::census::{CodeCarrierKind, TransferableCodeCarrier};
use crate::handler::HandlerCategory;
use crate::owner::CodeOrigin;
use crate::subscription::source::{
    SourceActivationError, SourceActivationReceipt, SourceDecodeError, SourceDescriptor,
    WindowSubscriptionActivation,
};
use crate::task::dispose_panic_payload;

use super::super::attempt::ViewRenderAttempt;
use super::super::handler_binding::PendingWindowHandler;
use super::super::{
    RenderAttemptId, ViewPlacementId, WindowHandlerBinding, WindowPublicationError,
    WindowPublicationId,
};
use super::contract::{
    WINDOW_SUBSCRIPTION_HANDLER_KIND, WINDOW_SUBSCRIPTION_PROTOCOL, WindowSubscriptionKey,
};

type WindowSubscriptionActivator = dyn FnOnce(WindowSubscriptionActivation) -> Result<SourceActivationReceipt, SourceActivationError>
    + 'static;

struct PendingWindowSubscriptionSource {
    attempt: RenderAttemptId,
    activation: PendingWindowSourceActivator,
}

pub(in crate::window_publication) struct PendingWindowSourceActivator {
    window: crate::resource::ScopeId,
    publication: WindowPublicationId,
    origin: CodeOrigin,
    carrier: Option<TransferableCodeCarrier<Box<WindowSubscriptionActivator>>>,
}

impl PendingWindowSourceActivator {
    pub(super) fn prepare(&self, runtime: &RuntimeInner) -> Result<(), WindowPublicationError> {
        let carrier = self
            .carrier
            .as_ref()
            .expect("a pending source activation retains its carrier");
        if !carrier.belongs_to(runtime) {
            return Err(WindowPublicationError::SubscriptionSourceAccounting {
                publication: self.publication,
            });
        }
        runtime
            .reclassify_static_carrier(
                carrier.carrier_id(),
                self.origin,
                CodeCarrierKind::FrameLocal,
                CodeCarrierKind::CodeRegistry,
                "prepared Window Subscription source activator",
            )
            .map_err(|_| WindowPublicationError::SubscriptionSourceAccounting {
                publication: self.publication,
            })
    }

    pub(super) fn run(
        mut self,
        activation_capability: WindowSubscriptionActivation,
    ) -> Result<SourceActivationReceipt, SourceActivationError> {
        let runtime = self
            .carrier
            .as_ref()
            .expect("a prepared source activation retains its carrier")
            .runtime()
            .ok_or_else(|| SourceActivationError::new("the Application runtime was released"))?;
        let carrier = self
            .carrier
            .as_ref()
            .expect("a prepared source activation retains its carrier");
        runtime
            .reclassify_static_carrier(
                carrier.carrier_id(),
                self.origin,
                CodeCarrierKind::CodeRegistry,
                CodeCarrierKind::ActiveExecution,
                "Window Subscription source activation",
            )
            .map_err(|_| SourceActivationError::new("activation accounting was stale"))?;
        let carrier = self
            .carrier
            .take()
            .expect("a source activation can run exactly once");
        let (carrier_origin, carrier_id, activation) =
            carrier.into_registered_parts(runtime.as_ref());
        debug_assert_eq!(carrier_origin, self.origin);
        let result = catch_unwind(AssertUnwindSafe(|| activation(activation_capability)));
        let accounting_failed = runtime.unregister_carrier(carrier_id).is_err();
        if accounting_failed {
            runtime.poison_owner(self.origin.owner());
            runtime.request_restart(crate::restart::RuntimeRestartReason::UiPlacementWorkFailed);
        }
        match result {
            Ok(Ok(receipt)) if !accounting_failed => Ok(receipt),
            Ok(Ok(_)) => Err(SourceActivationError::new(
                "activation accounting could not be released",
            )),
            Ok(Err(error)) => Err(error),
            Err(panic) => {
                let _ = dispose_panic_payload(panic);
                runtime.poison_owner(self.origin.owner());
                Err(SourceActivationError::new("the source activator panicked"))
            }
        }
    }
}

impl Drop for PendingWindowSourceActivator {
    fn drop(&mut self) {
        let Some(activation) = self.carrier.take() else {
            return;
        };
        let runtime = activation.runtime();
        let reap = if std::thread::panicking() {
            OwnerReapPolicy::Deferred
        } else {
            OwnerReapPolicy::AfterSuccessfulRelease
        };
        let cleanup = catch_unwind(AssertUnwindSafe(|| activation.finish(reap)));
        let failed = match cleanup {
            Ok(outcome) if outcome.is_released() => false,
            Ok(outcome) => {
                if let Some(panic) = outcome.into_panic() {
                    let _ = dispose_panic_payload(panic);
                }
                true
            }
            Err(panic) => {
                let _ = dispose_panic_payload(panic);
                true
            }
        };
        if failed && let Some(runtime) = runtime {
            runtime.request_restart(
                crate::restart::RuntimeRestartReason::UiPublicationSubscriptionCleanupPanicked {
                    window: self.window,
                    publication: self.publication,
                },
            );
        }
    }
}

/// Frame-local declaration consumed only by Window publication preparation.
#[doc(hidden)]
pub struct PendingWindowSubscription {
    key: WindowSubscriptionKey,
    descriptor: SourceDescriptor,
    handler: PendingWindowHandler,
    source: PendingWindowSubscriptionSource,
}

impl PendingWindowSubscription {
    pub(in crate::window_publication) fn validate_for(
        &self,
        runtime: &Rc<RuntimeInner>,
        publication: WindowPublicationId,
    ) -> Result<(), WindowPublicationError> {
        let source = &self.source;
        let carrier = source
            .activation
            .carrier
            .as_ref()
            .expect("a pending source activation retains its carrier");
        if !carrier.belongs_to(runtime) || source.activation.publication != publication {
            return Err(
                WindowPublicationError::PendingSubscriptionPublicationMismatch {
                    attempt: source.attempt,
                },
            );
        }
        if self.handler.attempt_id() != source.attempt {
            return Err(
                WindowPublicationError::PendingSubscriptionPublicationMismatch {
                    attempt: source.attempt,
                },
            );
        }
        let placement_owner = runtime
            .window_publications
            .borrow()
            .placement_owner(source.attempt.placement_id())?;
        if source.activation.origin != runtime.owner_origin(placement_owner)? {
            return Err(WindowPublicationError::PendingSubscriptionOwnerMismatch {
                attempt: source.attempt,
            });
        }
        runtime.validate_origin(source.activation.origin)?;
        Ok(())
    }

    pub(in crate::window_publication) fn into_parts(
        self,
    ) -> (PendingWindowSubscriptionParts, PendingWindowHandler) {
        let Self {
            key,
            descriptor,
            handler,
            source,
        } = self;
        let PendingWindowSubscriptionSource {
            attempt,
            activation,
        } = source;
        let callback_site = handler.site_id();
        let parts = PendingWindowSubscriptionParts {
            placement: attempt.placement_id(),
            key,
            descriptor,
            origin: activation.origin,
            activation,
            callback_site,
        };
        (parts, handler)
    }
}

pub(in crate::window_publication) struct PendingWindowSubscriptionParts {
    pub(in crate::window_publication) placement: ViewPlacementId,
    pub(in crate::window_publication) key: WindowSubscriptionKey,
    pub(in crate::window_publication) descriptor: SourceDescriptor,
    pub(in crate::window_publication) origin: CodeOrigin,
    pub(in crate::window_publication) activation: PendingWindowSourceActivator,
    pub(in crate::window_publication) callback_site: super::super::WindowHandlerSiteId,
}

pub(in crate::window_publication) struct PendingWindowSubscriptionBinding {
    pub(in crate::window_publication) declaration: PendingWindowSubscriptionParts,
    pub(in crate::window_publication) callback: WindowHandlerBinding,
}

impl PendingWindowSubscriptionBinding {
    pub(in crate::window_publication) fn new(
        declaration: PendingWindowSubscriptionParts,
        callback: WindowHandlerBinding,
    ) -> Self {
        Self {
            declaration,
            callback,
        }
    }
}

impl ViewRenderAttempt {
    /// Declare a placement-local external source without installing it during rendering.
    ///
    #[doc(hidden)]
    pub fn window_subscription<V: 'static>(
        &self,
        key: WindowSubscriptionKey,
        descriptor: SourceDescriptor,
        activate: impl FnOnce(
            WindowSubscriptionActivation,
        ) -> Result<SourceActivationReceipt, SourceActivationError>
        + 'static,
        callback: impl for<'a> FnMut(
            &mut V,
            Arc<[u8]>,
            &mut crate::entity::UpdateCx<'a, V>,
        ) -> Result<(), SourceDecodeError>
        + 'static,
    ) -> PendingWindowSubscription {
        let runtime = self
            .runtime
            .upgrade()
            .expect("an active render attempt retains its Application runtime");
        let placement_owner = runtime
            .window_publications
            .borrow()
            .placement_owner(self.id.placement_id())
            .expect("an active render attempt retains its placement owner");
        let origin = runtime
            .owner_origin(placement_owner)
            .expect("an active placement retains its code origin");
        let carrier = TransferableCodeCarrier::new(
            runtime.register_static_code(
                origin,
                CodeCarrierKind::FrameLocal,
                "pending Window Subscription source activator",
            ),
            Box::new(activate) as Box<WindowSubscriptionActivator>,
        );
        let handler = self.listener(callback).bind(
            WINDOW_SUBSCRIPTION_HANDLER_KIND,
            HandlerCategory::Event,
            WINDOW_SUBSCRIPTION_PROTOCOL,
        );
        PendingWindowSubscription {
            key,
            descriptor,
            handler,
            source: PendingWindowSubscriptionSource {
                attempt: self.id,
                activation: PendingWindowSourceActivator {
                    window: self.window,
                    publication: self.publication,
                    origin,
                    carrier: Some(carrier),
                },
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::Application;
    use crate::resource::ScopeKey;
    use crate::subscription::source::{SourceDriverKind, SourceKindId};
    use std::cell::Cell;

    const TERMINAL_SOURCE: SourceKindId = SourceKindId::from_u128(0x3444_5a01);

    struct DropCapture(Rc<Cell<usize>>);

    impl Drop for DropCapture {
        fn drop(&mut self) {
            self.0.set(self.0.get() + 1);
        }
    }

    struct PanickingDropCapture(Rc<Cell<usize>>);

    impl Drop for PanickingDropCapture {
        fn drop(&mut self) {
            self.0.set(self.0.get() + 1);
            panic!("intentional pending source capture drop panic");
        }
    }

    #[test]
    fn pending_window_source_drop_panic_keeps_carrier_and_specific_restart_reason() {
        let mut app = Application::new();
        let authority = app.acquire_window_ui_authority().unwrap();
        let window = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_5a03),
                "panicking pending source",
                None,
            )
            .unwrap();
        let entity = app.new_entity(0_u64).unwrap();
        let draft = app.begin_window_publication(&authority, window).unwrap();
        let publication = draft.id();
        let placement = app.create_view_placement(&draft, entity.id()).unwrap();
        let attempt = app.begin_view_render(&draft, placement).unwrap();
        let drops = Rc::new(Cell::new(0));
        let capture = PanickingDropCapture(Rc::clone(&drops));
        let pending = attempt.window_subscription::<u64>(
            WindowSubscriptionKey::new("panicking-drop"),
            SourceDescriptor::new(
                TERMINAL_SOURCE,
                1,
                SourceDriverKind::Send,
                Arc::<[u8]>::from([]),
            ),
            move |_| {
                let _ = &capture;
                Err(SourceActivationError::new(
                    "the test source is never activated",
                ))
            },
            |_, _, _| Ok(()),
        );
        let origin = pending.source.activation.origin;
        let ledger = pending
            .source
            .activation
            .carrier
            .as_ref()
            .expect("a pending source retains its carrier")
            .ledger_for_test();

        let cleanup = catch_unwind(AssertUnwindSafe(|| drop(pending)));

        assert!(cleanup.is_ok());
        assert_eq!(drops.get(), 1);
        assert_eq!(
            ledger.borrow().count(origin, CodeCarrierKind::FrameLocal),
            1,
            "a failed source destructor must keep its carrier as a restart blocker"
        );
        assert!(matches!(
            app.restart_reason(),
            Some(
                crate::restart::RuntimeRestartReason::UiPublicationSubscriptionCleanupPanicked {
                    window: failed_window,
                    publication: failed_publication,
                }
            ) if failed_window == window && failed_publication == publication
        ));
    }

    #[test]
    fn pending_window_source_releases_original_ledger_after_application_drop() {
        let drops = Rc::new(Cell::new(0));
        let (pending, ledger, origin) = {
            let mut app = Application::new();
            let authority = app.acquire_window_ui_authority().unwrap();
            let window = app
                .create_window_scope(
                    ScopeKey::from_u128(0x3444_5a02),
                    "terminal pending source",
                    None,
                )
                .unwrap();
            let entity = app.new_entity(0_u64).unwrap();
            let draft = app.begin_window_publication(&authority, window).unwrap();
            let placement = app.create_view_placement(&draft, entity.id()).unwrap();
            let attempt = app.begin_view_render(&draft, placement).unwrap();
            let capture = DropCapture(Rc::clone(&drops));
            let pending = attempt.window_subscription::<u64>(
                WindowSubscriptionKey::new("terminal"),
                SourceDescriptor::new(
                    TERMINAL_SOURCE,
                    1,
                    SourceDriverKind::Send,
                    Arc::<[u8]>::from([]),
                ),
                move |_| {
                    let _ = &capture;
                    Err(SourceActivationError::new(
                        "the test source is never activated",
                    ))
                },
                |_, _, _| Ok(()),
            );
            let origin = pending.source.activation.origin;
            let ledger = pending
                .source
                .activation
                .carrier
                .as_ref()
                .expect("a pending source retains its carrier")
                .ledger_for_test();
            (pending, ledger, origin)
        };

        assert_eq!(drops.get(), 0);
        assert_eq!(
            ledger.borrow().count(origin, CodeCarrierKind::FrameLocal),
            1
        );
        drop(pending);

        assert_eq!(drops.get(), 1);
        assert_eq!(
            ledger.borrow().count(origin, CodeCarrierKind::FrameLocal),
            0
        );
    }
}
