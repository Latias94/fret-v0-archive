use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::{Rc, Weak};
use std::sync::Arc;

use crate::application::RuntimeInner;
use crate::census::{CarrierId, CodeCarrierKind};
use crate::execution::{DispatcherHandle, LocalDriverPermit, SendDriverPermit};
use crate::handler::HandlerCategory;
use crate::owner::CodeOrigin;
use crate::subscription::SubscriptionTicket;
use crate::task::dispose_panic_payload;

use super::super::attempt::ViewRenderAttempt;
use super::super::handler_binding::PendingWindowHandler;
use super::super::{
    RenderAttemptId, ViewPlacementId, WindowHandlerBinding, WindowPublicationError,
    WindowPublicationId,
};
use super::contract::{
    WINDOW_SUBSCRIPTION_HANDLER_KIND, WINDOW_SUBSCRIPTION_PROTOCOL, WindowSubscriptionKey,
    WindowSubscriptionReceiver, WindowSubscriptionSourceDescriptor, WindowSubscriptionSourceError,
};

/// Reserved executor capability selected by a source descriptor.
#[doc(hidden)]
pub enum WindowSubscriptionDriverPermit {
    Send(SendDriverPermit),
    Local(LocalDriverPermit),
}

type WindowSubscriptionActivator = dyn FnOnce(
        fret_core::AppWindowId,
        WindowSubscriptionReceiver,
        SubscriptionTicket,
        WindowSubscriptionDriverPermit,
        DispatcherHandle,
    ) -> Result<(), WindowSubscriptionSourceError>
    + 'static;

struct PendingWindowSubscriptionSource {
    attempt: RenderAttemptId,
    activation: WindowSubscriptionActivation,
}

pub(in crate::window_publication) struct WindowSubscriptionActivation {
    runtime: Weak<RuntimeInner>,
    window: crate::resource::ScopeId,
    publication: WindowPublicationId,
    origin: CodeOrigin,
    activation: Option<Box<WindowSubscriptionActivator>>,
    carrier: Option<CarrierId>,
}

impl WindowSubscriptionActivation {
    pub(super) fn prepare(&self, runtime: &RuntimeInner) -> Result<(), WindowPublicationError> {
        let carrier = self
            .carrier
            .expect("a pending source activation retains its carrier");
        runtime
            .reclassify_static_carrier(
                carrier,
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
        window: fret_core::AppWindowId,
        receiver: WindowSubscriptionReceiver,
        ticket: SubscriptionTicket,
        permit: WindowSubscriptionDriverPermit,
        dispatcher: DispatcherHandle,
    ) -> Result<(), WindowSubscriptionSourceError> {
        let runtime = self.runtime.upgrade().ok_or_else(|| {
            WindowSubscriptionSourceError::new("the Application runtime was released")
        })?;
        let carrier = self
            .carrier
            .expect("a prepared source activation retains its carrier");
        runtime
            .reclassify_static_carrier(
                carrier,
                self.origin,
                CodeCarrierKind::CodeRegistry,
                CodeCarrierKind::ActiveExecution,
                "Window Subscription source activation",
            )
            .map_err(|_| WindowSubscriptionSourceError::new("activation accounting was stale"))?;
        self.carrier.take();
        let activation = self
            .activation
            .take()
            .expect("a source activation can run exactly once");
        let result = catch_unwind(AssertUnwindSafe(|| {
            activation(window, receiver, ticket, permit, dispatcher)
        }));
        let accounting_failed = runtime.unregister_static_carrier(carrier).is_err();
        if accounting_failed {
            runtime.poison_owner(self.origin.owner());
            runtime.request_restart(crate::restart::RuntimeRestartReason::UiPlacementWorkFailed);
        }
        match result {
            Ok(Ok(())) if !accounting_failed => Ok(()),
            Ok(Ok(())) => Err(WindowSubscriptionSourceError::new(
                "activation accounting could not be released",
            )),
            Ok(Err(error)) => Err(error),
            Err(panic) => {
                let _ = dispose_panic_payload(panic);
                runtime.poison_owner(self.origin.owner());
                Err(WindowSubscriptionSourceError::new(
                    "the source activator panicked",
                ))
            }
        }
    }
}

impl Drop for WindowSubscriptionActivation {
    fn drop(&mut self) {
        let Some(activation) = self.activation.take() else {
            return;
        };
        let Some(carrier) = self.carrier.take() else {
            return;
        };
        let Some(runtime) = self.runtime.upgrade() else {
            let _ =
                catch_unwind(AssertUnwindSafe(|| drop(activation))).map_err(dispose_panic_payload);
            return;
        };
        let panic = runtime.drop_carrier_value(self.origin, carrier, activation);
        if let Some(panic) = panic {
            let _ = dispose_panic_payload(panic);
            runtime.request_restart(
                crate::restart::RuntimeRestartReason::UiPublicationSubscriptionCleanupPanicked {
                    window: self.window,
                    publication: self.publication,
                },
            );
        } else if let Err(panic) = catch_unwind(AssertUnwindSafe(|| {
            runtime.reap_pending_owner_closures();
        })) {
            let _ = dispose_panic_payload(panic);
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
    descriptor: WindowSubscriptionSourceDescriptor,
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
        let Some(source_runtime) = source.activation.runtime.upgrade() else {
            return Err(
                WindowPublicationError::PendingSubscriptionPublicationMismatch {
                    attempt: source.attempt,
                },
            );
        };
        if !Rc::ptr_eq(&source_runtime, runtime) || source.activation.publication != publication {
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
    pub(in crate::window_publication) descriptor: WindowSubscriptionSourceDescriptor,
    pub(in crate::window_publication) origin: CodeOrigin,
    pub(in crate::window_publication) activation: WindowSubscriptionActivation,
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
    /// # Safety
    ///
    /// The activator must retain a complete unregister path in the submitted driver before it
    /// makes the receiver reachable by an external source. If it returns or panics before driver
    /// submission, it must not have installed any external side effect.
    #[doc(hidden)]
    pub unsafe fn window_subscription<V: 'static>(
        &self,
        key: WindowSubscriptionKey,
        descriptor: WindowSubscriptionSourceDescriptor,
        activate: impl FnOnce(
            fret_core::AppWindowId,
            WindowSubscriptionReceiver,
            SubscriptionTicket,
            WindowSubscriptionDriverPermit,
            DispatcherHandle,
        ) -> Result<(), WindowSubscriptionSourceError>
        + 'static,
        callback: impl for<'a> FnMut(&mut V, Arc<[u8]>, &mut crate::entity::UpdateCx<'a, V>) + 'static,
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
        let carrier = runtime.register_static_carrier(
            origin,
            CodeCarrierKind::FrameLocal,
            "pending Window Subscription source activator",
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
                activation: WindowSubscriptionActivation {
                    runtime: Rc::downgrade(&runtime),
                    window: self.window,
                    publication: self.publication,
                    origin,
                    activation: Some(Box::new(activate)),
                    carrier: Some(carrier),
                },
            },
        }
    }
}
