use std::any::TypeId;
use std::collections::HashMap;
use std::marker::PhantomData;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::{Rc, Weak};

use crate::application::RuntimeInner;
use crate::census::{CarrierId, CodeCarrierKind};
use crate::code_registry::TakeCodeError;
use crate::entity::{EntityId, UpdateCx};
use crate::handler::{
    HandlerCategory, HandlerError, HandlerFn, HandlerId, HandlerMetadata, HandlerProtocolId,
    HandlerRoute, HandlerTarget, fallible_typed_handler_fn,
};
use crate::owner::CodeOrigin;
use crate::task::dispose_panic_payload;

use super::attempt::ViewRenderAttempt;
use super::{
    RenderAttemptId, ViewPlacementId, WindowHandlerBinding, WindowHandlerKindId,
    WindowHandlerSiteId, WindowPublicationError, WindowPublicationId,
};

struct PendingHandlerCore {
    runtime: Weak<RuntimeInner>,
    publication: WindowPublicationId,
    window: crate::resource::ScopeId,
    attempt: RenderAttemptId,
    target: EntityId,
    origin: CodeOrigin,
    site: WindowHandlerSiteId,
    handler: Option<HandlerFn>,
    carrier: Option<CarrierId>,
}

impl PendingHandlerCore {
    fn drop_uninstalled(&mut self) {
        let Some(handler) = self.handler.take() else {
            return;
        };
        let Some(carrier) = self.carrier.take() else {
            return;
        };
        let Some(runtime) = self.runtime.upgrade() else {
            if let Err(payload) = catch_unwind(AssertUnwindSafe(|| drop(handler))) {
                let _ = dispose_panic_payload(payload);
            }
            return;
        };
        let cleanup = catch_unwind(AssertUnwindSafe(|| {
            let panic = runtime.drop_carrier_value(self.origin, carrier, handler);
            if panic.is_none() {
                // This frame-local carrier may have been the final blocker for its View owner.
                runtime.reap_pending_owner_closures();
            }
            panic
        }));
        let panic = match cleanup {
            Ok(panic) => panic,
            Err(panic) => Some(panic),
        };
        if let Some(panic) = panic {
            let _ = dispose_panic_payload(panic);
            runtime.request_restart(
                crate::restart::RuntimeRestartReason::UiPublicationHandlerCleanupPanicked {
                    window: self.window,
                    publication: self.publication,
                },
            );
        }
    }
}

impl Drop for PendingHandlerCore {
    fn drop(&mut self) {
        self.drop_uninstalled();
    }
}

/// Frame-local owner-bound listener awaiting a concrete UI binding protocol.
#[doc(hidden)]
pub struct PendingEntityHandler<P: 'static, R: 'static> {
    core: Option<PendingHandlerCore>,
    _signature: PhantomData<fn(P) -> R>,
    _main_thread: PhantomData<Rc<()>>,
}

impl<P: 'static, R: 'static> PendingEntityHandler<P, R> {
    /// Return the render attempt that owns this frame-local reservation.
    #[doc(hidden)]
    pub fn attempt_id(&self) -> RenderAttemptId {
        self.core
            .as_ref()
            .expect("an uninstalled Entity handler must retain its render attempt")
            .attempt
    }

    /// Return the exact publication-local site reserved for this listener.
    #[doc(hidden)]
    pub fn site_id(&self) -> WindowHandlerSiteId {
        self.core
            .as_ref()
            .expect("an uninstalled Entity handler must retain its site")
            .site
    }

    /// Seal the protocol supplied by the receiving UI control.
    #[doc(hidden)]
    pub fn bind(
        mut self,
        kind: WindowHandlerKindId,
        category: HandlerCategory,
        protocol: HandlerProtocolId,
    ) -> PendingWindowHandler {
        let core = self
            .core
            .take()
            .expect("a pending Entity handler can be bound only once");
        let route =
            HandlerRoute::for_protocol(category, HandlerTarget::Entity(core.target), protocol);
        PendingWindowHandler {
            core: Some(core),
            kind,
            route,
            payload_type: TypeId::of::<P>(),
            response_type: TypeId::of::<R>(),
        }
    }
}

/// Type-erased pending handler consumed only by Window publication preparation.
#[doc(hidden)]
pub struct PendingWindowHandler {
    core: Option<PendingHandlerCore>,
    kind: WindowHandlerKindId,
    route: HandlerRoute,
    payload_type: TypeId,
    response_type: TypeId,
}

impl PendingWindowHandler {
    pub(super) fn attempt_id(&self) -> RenderAttemptId {
        self.core
            .as_ref()
            .expect("an uninstalled pending handler must retain its render attempt")
            .attempt
    }

    pub(super) fn site_id(&self) -> WindowHandlerSiteId {
        self.core
            .as_ref()
            .expect("an uninstalled pending handler must retain its site")
            .site
    }

    pub(super) fn validate_for(
        &self,
        runtime: &Rc<RuntimeInner>,
        publication: WindowPublicationId,
        attempts: &HashMap<RenderAttemptId, EntityId>,
    ) -> Result<(), WindowPublicationError> {
        let core = self
            .core
            .as_ref()
            .expect("an uninstalled pending handler must retain its core");
        let Some(handler_runtime) = core.runtime.upgrade() else {
            return Err(WindowPublicationError::PendingHandlerPublicationMismatch {
                attempt: core.attempt,
            });
        };
        if !Rc::ptr_eq(&handler_runtime, runtime) || core.publication != publication {
            return Err(WindowPublicationError::PendingHandlerPublicationMismatch {
                attempt: core.attempt,
            });
        }
        let Some(owner) = attempts.get(&core.attempt) else {
            return Err(WindowPublicationError::PendingHandlerPublicationMismatch {
                attempt: core.attempt,
            });
        };
        if *owner != core.target
            || self.route.target() != HandlerTarget::Entity(core.target)
            || runtime.entity_origin(core.target)? != core.origin
        {
            return Err(WindowPublicationError::PendingHandlerOwnerMismatch {
                attempt: core.attempt,
            });
        }
        runtime
            .validate_origin(core.origin)
            .map_err(HandlerError::from)?;
        Ok(())
    }

    fn into_parts(mut self) -> PendingHandlerParts {
        let mut core = self
            .core
            .take()
            .expect("a pending Window handler can be installed only once");
        PendingHandlerParts {
            publication: core.publication,
            attempt: core.attempt,
            origin: core.origin,
            site: core.site,
            handler: core
                .handler
                .take()
                .expect("an uninstalled pending handler must retain its callback"),
            carrier: core
                .carrier
                .take()
                .expect("an uninstalled pending handler must retain its census carrier"),
            kind: self.kind,
            route: self.route,
            payload_type: self.payload_type,
            response_type: self.response_type,
        }
    }
}

struct PendingHandlerParts {
    publication: WindowPublicationId,
    attempt: RenderAttemptId,
    origin: CodeOrigin,
    site: WindowHandlerSiteId,
    handler: HandlerFn,
    carrier: CarrierId,
    kind: WindowHandlerKindId,
    route: HandlerRoute,
    payload_type: TypeId,
    response_type: TypeId,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct PublishedWindowHandler {
    pub(super) binding: WindowHandlerBinding,
    pub(super) placement: ViewPlacementId,
}

struct InstalledWindowHandler {
    site: WindowHandlerSiteId,
    product: PublishedWindowHandler,
}

pub(super) struct InstalledWindowHandlerBatch {
    runtime: Weak<RuntimeInner>,
    window: crate::resource::ScopeId,
    publication: WindowPublicationId,
    handlers: Vec<InstalledWindowHandler>,
    active: bool,
}

impl InstalledWindowHandlerBatch {
    pub(super) fn published_products(&self) -> Vec<PublishedWindowHandler> {
        self.handlers
            .iter()
            .map(|handler| handler.product)
            .collect()
    }

    pub(super) fn bindings_by_site(&self) -> HashMap<WindowHandlerSiteId, WindowHandlerBinding> {
        self.handlers
            .iter()
            .map(|handler| (handler.site, handler.product.binding))
            .collect()
    }

    pub(super) fn disarm(mut self) {
        self.active = false;
    }
}

impl Drop for InstalledWindowHandlerBatch {
    fn drop(&mut self) {
        if !self.active {
            return;
        }
        if let Some(runtime) = self.runtime.upgrade() {
            runtime.cleanup_window_handlers(
                self.window,
                self.publication,
                self.handlers
                    .iter()
                    .map(|handler| handler.product.binding.handler),
            );
        }
    }
}

impl ViewRenderAttempt {
    /// Create a frame-local listener reservation for the current View owner.
    #[doc(hidden)]
    pub fn listener<V: 'static, P: 'static, R: 'static>(
        &self,
        mut handler: impl for<'a> FnMut(&mut V, P, &mut UpdateCx<'a, V>) -> R + 'static,
    ) -> PendingEntityHandler<P, R> {
        let runtime = self
            .runtime
            .upgrade()
            .expect("an active render attempt must retain its Application runtime");
        let origin = runtime
            .entity_origin(self.owner)
            .expect("an active render attempt must retain its owner Entity");
        let sequence = self.handler_site_sequence.get();
        self.handler_site_sequence.set(
            sequence
                .checked_add(1)
                .expect("one Window publication cannot reserve more than u32::MAX handler sites"),
        );
        let site = WindowHandlerSiteId::new(sequence);
        let carrier = runtime.register_static_carrier(
            origin,
            CodeCarrierKind::FrameLocal,
            "pending Window handler",
        );
        let handler = fallible_typed_handler_fn(move |cx, payload| {
            cx.update_target(|view, update_cx| handler(view, payload, update_cx))
        });
        PendingEntityHandler {
            core: Some(PendingHandlerCore {
                runtime: Rc::downgrade(&runtime),
                publication: self.publication,
                window: self.window,
                attempt: self.id,
                target: self.owner,
                origin,
                site,
                handler: Some(handler),
                carrier: Some(carrier),
            }),
            _signature: PhantomData,
            _main_thread: PhantomData,
        }
    }
}

impl RuntimeInner {
    pub(super) fn install_window_handlers(
        &self,
        window: crate::resource::ScopeId,
        publication: WindowPublicationId,
        handlers: Vec<PendingWindowHandler>,
    ) -> Result<InstalledWindowHandlerBatch, WindowPublicationError> {
        if handlers.len() > u32::MAX as usize {
            return Err(WindowPublicationError::HandlerBindingCapacity { publication });
        }
        let mut batch = InstalledWindowHandlerBatch {
            runtime: self.weak_self(),
            window,
            publication,
            handlers: Vec::with_capacity(handlers.len()),
            active: true,
        };
        for (index, handler) in handlers.into_iter().enumerate() {
            let slot = u32::try_from(index)
                .expect("handler count was checked against the publication slot width");
            let parts = handler.into_parts();
            debug_assert_eq!(parts.publication, publication);
            self.reclassify_static_carrier(
                parts.carrier,
                parts.origin,
                CodeCarrierKind::FrameLocal,
                CodeCarrierKind::CodeRegistry,
                "Window publication handler",
            )
            .expect("a validated pending handler must retain its frame-local carrier");
            let metadata = HandlerMetadata::new_window_erased(
                parts.route,
                publication,
                slot,
                parts.payload_type,
                parts.response_type,
            );
            let code_slot = self.handlers.borrow_mut().insert(
                parts.handler,
                parts.origin,
                metadata,
                parts.carrier,
            );
            let binding = WindowHandlerBinding {
                publication,
                handler: HandlerId::new(parts.origin, code_slot),
                slot,
                kind: parts.kind,
            };
            batch.handlers.push(InstalledWindowHandler {
                site: parts.site,
                product: PublishedWindowHandler {
                    binding,
                    placement: parts.attempt.placement_id(),
                },
            });
        }
        Ok(batch)
    }

    pub(super) fn cleanup_window_handlers(
        &self,
        window: crate::resource::ScopeId,
        publication: WindowPublicationId,
        handlers: impl IntoIterator<Item = HandlerId>,
    ) {
        for handler in handlers {
            let entry = match self.handlers.borrow_mut().remove(handler.slot) {
                Ok(entry) => entry,
                Err(TakeCodeError::Stale) => continue,
                Err(TakeCodeError::Busy) => {
                    self.poison_owner(handler.origin().owner());
                    self.request_restart(
                        crate::restart::RuntimeRestartReason::UiPublicationHandlerCleanupPanicked {
                            window,
                            publication,
                        },
                    );
                    continue;
                }
            };
            if entry.origin != handler.origin() {
                self.poison_owner(entry.origin.owner());
                self.poison_owner(handler.origin().owner());
                self.request_restart(
                    crate::restart::RuntimeRestartReason::UiPublicationHandlerCleanupPanicked {
                        window,
                        publication,
                    },
                );
            }
            if let Some(payload) = self.drop_carrier_value(entry.origin, entry.carrier, entry.value)
            {
                let _ = dispose_panic_payload(payload);
                self.request_restart(
                    crate::restart::RuntimeRestartReason::UiPublicationHandlerCleanupPanicked {
                        window,
                        publication,
                    },
                );
            }
        }
    }
}
