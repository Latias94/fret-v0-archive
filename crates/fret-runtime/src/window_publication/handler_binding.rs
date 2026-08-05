use std::any::TypeId;
use std::cell::Cell;
use std::collections::HashMap;
use std::marker::PhantomData;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::{Rc, Weak};

use crate::application::{OwnerReapPolicy, RuntimeInner};
use crate::census::{CodeCarrierKind, TransferableCodeCarrier};
use crate::code_registry::TakeCodeError;
use crate::entity::{EntityId, UpdateCx};
use crate::handler::{
    HandlerCategory, HandlerCx, HandlerError, HandlerFn, HandlerId, HandlerMetadata,
    HandlerProtocolId, HandlerRoute, HandlerTarget, fallible_typed_handler_fn, typed_handler_fn,
};
use crate::owner::CodeOrigin;
use crate::task::dispose_panic_payload;

use super::attempt::ViewRenderAttempt;
use super::transaction::WindowPublicationDraft;
use super::{
    RenderAttemptId, ViewPlacementId, WindowHandlerBinding, WindowHandlerKindId,
    WindowHandlerSiteId, WindowPublicationError, WindowPublicationId,
};

struct PendingHandlerCore {
    publication: WindowPublicationId,
    window: crate::resource::ScopeId,
    membership: PendingHandlerMembership,
    origin: CodeOrigin,
    site: WindowHandlerSiteId,
    carrier: Option<TransferableCodeCarrier<HandlerFn>>,
}

#[derive(Debug, Clone, Copy)]
enum PendingHandlerMembership {
    WindowRoot,
    Placement {
        attempt: RenderAttemptId,
        target: EntityId,
    },
}

impl PendingHandlerMembership {
    fn publication_mismatch(self, publication: WindowPublicationId) -> WindowPublicationError {
        match self {
            Self::WindowRoot => {
                WindowPublicationError::PendingWindowRootHandlerPublicationMismatch { publication }
            }
            Self::Placement { attempt, .. } => {
                WindowPublicationError::PendingHandlerPublicationMismatch { attempt }
            }
        }
    }

    fn published(self) -> WindowHandlerMembership {
        match self {
            Self::WindowRoot => WindowHandlerMembership::WindowRoot,
            Self::Placement { attempt, .. } => {
                WindowHandlerMembership::Placement(attempt.placement_id())
            }
        }
    }
}

impl PendingHandlerCore {
    fn drop_uninstalled(&mut self) {
        let Some(carrier) = self.carrier.take() else {
            return;
        };
        let runtime = carrier.runtime();
        let reap = if std::thread::panicking() {
            OwnerReapPolicy::Deferred
        } else {
            OwnerReapPolicy::AfterSuccessfulRelease
        };
        let cleanup = catch_unwind(AssertUnwindSafe(|| carrier.finish(reap)));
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
        let membership = self
            .core
            .as_ref()
            .expect("an uninstalled Entity handler must retain its render attempt")
            .membership;
        match membership {
            PendingHandlerMembership::Placement { attempt, .. } => attempt,
            PendingHandlerMembership::WindowRoot => {
                unreachable!("an Entity handler cannot carry Window-root membership")
            }
        }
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
        let target = match core.membership {
            PendingHandlerMembership::Placement { target, .. } => target,
            PendingHandlerMembership::WindowRoot => {
                unreachable!("an Entity handler cannot carry Window-root membership")
            }
        };
        let route = HandlerRoute::for_protocol(category, HandlerTarget::Entity(target), protocol);
        PendingWindowHandler {
            core: Some(core),
            kind,
            route,
            payload_type: TypeId::of::<P>(),
            response_type: TypeId::of::<R>(),
        }
    }
}

/// Frame-local stateless listener awaiting a concrete UI binding protocol.
#[doc(hidden)]
pub struct PendingWindowRootHandler<P: 'static, R: 'static> {
    core: Option<PendingHandlerCore>,
    _signature: PhantomData<fn(P) -> R>,
    _main_thread: PhantomData<Rc<()>>,
}

impl<P: 'static, R: 'static> PendingWindowRootHandler<P, R> {
    /// Return the exact publication-local site reserved for this handler.
    #[doc(hidden)]
    pub fn site_id(&self) -> WindowHandlerSiteId {
        self.core
            .as_ref()
            .expect("an uninstalled Window-root handler must retain its site")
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
            .expect("a pending Window-root handler can be bound only once");
        debug_assert!(matches!(
            core.membership,
            PendingHandlerMembership::WindowRoot
        ));
        PendingWindowHandler {
            core: Some(core),
            kind,
            route: HandlerRoute::for_protocol(category, HandlerTarget::Application, protocol),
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
    pub(super) fn is_window_root(&self) -> bool {
        matches!(
            self.core
                .as_ref()
                .expect("an uninstalled pending handler must retain its membership")
                .membership,
            PendingHandlerMembership::WindowRoot
        )
    }

    pub(super) fn attempt_id(&self) -> RenderAttemptId {
        let membership = self
            .core
            .as_ref()
            .expect("an uninstalled pending handler must retain its membership")
            .membership;
        match membership {
            PendingHandlerMembership::Placement { attempt, .. } => attempt,
            PendingHandlerMembership::WindowRoot => {
                unreachable!("a Window-root handler cannot back a placement Subscription")
            }
        }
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
        window: crate::resource::ScopeId,
        attempts: &HashMap<RenderAttemptId, EntityId>,
    ) -> Result<(), WindowPublicationError> {
        let core = self
            .core
            .as_ref()
            .expect("an uninstalled pending handler must retain its core");
        let carrier = core
            .carrier
            .as_ref()
            .expect("an uninstalled pending handler must retain its carrier");
        if !carrier.belongs_to(runtime) || core.publication != publication {
            return Err(core.membership.publication_mismatch(core.publication));
        }
        match core.membership {
            PendingHandlerMembership::WindowRoot => {
                if core.window != window
                    || self.route.target() != HandlerTarget::Application
                    || runtime.root_origin() != core.origin
                {
                    return Err(
                        WindowPublicationError::PendingWindowRootHandlerOwnerMismatch {
                            publication: core.publication,
                        },
                    );
                }
            }
            PendingHandlerMembership::Placement { attempt, target } => {
                let Some(owner) = attempts.get(&attempt) else {
                    return Err(WindowPublicationError::PendingHandlerPublicationMismatch {
                        attempt,
                    });
                };
                if *owner != target
                    || self.route.target() != HandlerTarget::Entity(target)
                    || runtime.entity_origin(target)? != core.origin
                {
                    return Err(WindowPublicationError::PendingHandlerOwnerMismatch { attempt });
                }
            }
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
            membership: core.membership.published(),
            origin: core.origin,
            site: core.site,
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
    membership: WindowHandlerMembership,
    origin: CodeOrigin,
    site: WindowHandlerSiteId,
    carrier: TransferableCodeCarrier<HandlerFn>,
    kind: WindowHandlerKindId,
    route: HandlerRoute,
    payload_type: TypeId,
    response_type: TypeId,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct PublishedWindowHandler {
    pub(super) binding: WindowHandlerBinding,
    pub(super) membership: WindowHandlerMembership,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum WindowHandlerMembership {
    WindowRoot,
    Placement(ViewPlacementId),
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

    pub(super) fn products_by_site(&self) -> HashMap<WindowHandlerSiteId, PublishedWindowHandler> {
        self.handlers
            .iter()
            .map(|handler| (handler.site, handler.product))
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
        let site = reserve_handler_site(&self.handler_site_sequence);
        let handler = fallible_typed_handler_fn(move |cx, payload| {
            cx.update_target(|view, update_cx| handler(view, payload, update_cx))
        });
        let carrier = TransferableCodeCarrier::new(
            runtime.register_static_code(
                origin,
                CodeCarrierKind::FrameLocal,
                "pending Window handler",
            ),
            handler,
        );
        PendingEntityHandler {
            core: Some(PendingHandlerCore {
                publication: self.publication,
                window: self.window,
                membership: PendingHandlerMembership::Placement {
                    attempt: self.id,
                    target: self.owner,
                },
                origin,
                site,
                carrier: Some(carrier),
            }),
            _signature: PhantomData,
            _main_thread: PhantomData,
        }
    }
}

impl WindowPublicationDraft {
    /// Create a frame-local handler with Window-root membership and no component state identity.
    #[doc(hidden)]
    pub fn stateless_handler<P: 'static, R: 'static>(
        &self,
        handler: impl for<'a> FnMut(&mut HandlerCx<'a>, P) -> R + 'static,
    ) -> PendingWindowRootHandler<P, R> {
        let runtime = self
            .runtime
            .upgrade()
            .expect("an active Window publication must retain its Application runtime");
        let origin = runtime.root_origin();
        let site = reserve_handler_site(&self.handler_site_sequence);
        let carrier = TransferableCodeCarrier::new(
            runtime.register_static_code(
                origin,
                CodeCarrierKind::FrameLocal,
                "pending Window-root handler",
            ),
            typed_handler_fn(handler),
        );
        PendingWindowRootHandler {
            core: Some(PendingHandlerCore {
                publication: self.id,
                window: self.window,
                membership: PendingHandlerMembership::WindowRoot,
                origin,
                site,
                carrier: Some(carrier),
            }),
            _signature: PhantomData,
            _main_thread: PhantomData,
        }
    }
}

fn reserve_handler_site(sequence: &Cell<u32>) -> WindowHandlerSiteId {
    let current = sequence.get();
    sequence.set(
        current
            .checked_add(1)
            .expect("one Window publication cannot reserve more than u32::MAX handler sites"),
    );
    WindowHandlerSiteId::new(current)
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
            let carrier = parts.carrier;
            assert!(
                carrier.belongs_to(self),
                "a validated pending handler must retain its registering runtime"
            );
            self.reclassify_static_carrier(
                carrier.carrier_id(),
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
            let mut handlers = self.handlers.borrow_mut();
            let (carrier_origin, carrier_id, handler) = carrier.into_registered_parts(self);
            debug_assert_eq!(carrier_origin, parts.origin);
            let code_slot = handlers.insert(handler, parts.origin, metadata, carrier_id);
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
                    membership: parts.membership,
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
        let mut cleanup_failed = false;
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
                    cleanup_failed = true;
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
                cleanup_failed = true;
            }
            let outcome = self.drop_carrier_value(
                entry.origin,
                entry.carrier,
                entry.value,
                OwnerReapPolicy::Deferred,
            );
            if !outcome.is_released() {
                cleanup_failed = true;
                if let Some(payload) = outcome.into_panic() {
                    let _ = dispose_panic_payload(payload);
                }
                self.request_restart(
                    crate::restart::RuntimeRestartReason::UiPublicationHandlerCleanupPanicked {
                        window,
                        publication,
                    },
                );
            }
        }
        if !cleanup_failed
            && let Err(panic) =
                catch_unwind(AssertUnwindSafe(|| self.reap_pending_owner_closures()))
        {
            let _ = dispose_panic_payload(panic);
            self.request_restart(
                crate::restart::RuntimeRestartReason::UiPublicationHandlerCleanupPanicked {
                    window,
                    publication,
                },
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use crate::application::Application;
    use crate::census::CodeCarrierKind;
    use crate::handler::{HandlerCategory, HandlerProtocolId};
    use crate::resource::{ScopeId, ScopeKey};
    use crate::restart::RuntimeRestartReason;
    use crate::window_publication::{WindowHandlerKindId, WindowPublicationError};

    const ROOT_HANDLER: WindowHandlerKindId = WindowHandlerKindId::from_u128(0x3441_9001);
    const ROOT_PROTOCOL: HandlerProtocolId = HandlerProtocolId::from_u128(0x3441_9002);

    struct PanickingCapture(Rc<Cell<u32>>);

    impl Drop for PanickingCapture {
        fn drop(&mut self) {
            self.0.set(self.0.get() + 1);
            panic!("intentional Window-root handler drop panic");
        }
    }

    struct DropCapture(Rc<Cell<u32>>);

    impl Drop for DropCapture {
        fn drop(&mut self) {
            self.0.set(self.0.get() + 1);
        }
    }

    fn window(app: &mut Application, index: u128) -> ScopeId {
        app.create_window_scope(
            ScopeKey::from_u128(0x3441_9100 + index),
            "Window-root handler test",
            None,
        )
        .unwrap()
    }

    #[test]
    fn prepared_window_root_handler_is_unreachable_before_the_head_swap() {
        let mut app = Application::new();
        let authority = app.acquire_window_ui_authority().unwrap();
        let window = window(&mut app, 1);
        let draft = app.begin_window_publication(&authority, window).unwrap();
        let pending = draft
            .stateless_handler::<u32, u32>(|_, value| value + 1)
            .bind(ROOT_HANDLER, HandlerCategory::Event, ROOT_PROTOCOL);
        let runtime = Rc::clone(app.runtime());

        let prepared = app
            .prepare_window_publication_with_handlers(&authority, draft, Vec::new(), vec![pending])
            .unwrap();
        let binding = prepared.handler_bindings()[0].binding();

        assert!(matches!(
            runtime
                .window_publications
                .borrow()
                .resolve_current_handler(binding, ROOT_HANDLER),
            Err(WindowPublicationError::StaleHandlerBinding { .. })
        ));
        drop(unsafe { prepared.publish_code_free_for_test() });
        assert_eq!(
            app.invoke_window_typed_handler::<u32, u32>(binding, ROOT_HANDLER, 4)
                .unwrap(),
            5
        );
    }

    #[test]
    fn window_root_cleanup_panic_keeps_its_census_blocker_and_cleans_siblings() {
        let mut app = Application::new();
        let authority = app.acquire_window_ui_authority().unwrap();
        let window = window(&mut app, 2);
        let origin = app.origin();
        let panicking_drops = Rc::new(Cell::new(0));
        let sibling_drops = Rc::new(Cell::new(0));
        let draft = app.begin_window_publication(&authority, window).unwrap();
        let publication = draft.id();
        let panicking_capture = PanickingCapture(panicking_drops.clone());
        let sibling_capture = DropCapture(sibling_drops.clone());
        let first = draft
            .stateless_handler::<(), ()>(move |_, ()| {
                let _ = &panicking_capture;
            })
            .bind(ROOT_HANDLER, HandlerCategory::Event, ROOT_PROTOCOL);
        let second = draft
            .stateless_handler::<(), ()>(move |_, ()| {
                let _ = &sibling_capture;
            })
            .bind(ROOT_HANDLER, HandlerCategory::Event, ROOT_PROTOCOL);
        assert_eq!(app.census().count(origin, CodeCarrierKind::FrameLocal), 2);
        let prepared = app
            .prepare_window_publication_with_handlers(
                &authority,
                draft,
                Vec::new(),
                vec![first, second],
            )
            .unwrap();
        drop(prepared);

        assert_eq!(panicking_drops.get(), 1);
        assert_eq!(sibling_drops.get(), 1);
        assert_eq!(app.census().count(origin, CodeCarrierKind::CodeRegistry), 1);
        assert!(matches!(
            app.restart_reason(),
            Some(RuntimeRestartReason::UiPublicationHandlerCleanupPanicked {
                window: failed_window,
                publication: failed_publication,
            }) if failed_window == window && failed_publication == publication
        ));
    }

    #[test]
    fn pending_window_root_handler_releases_original_ledger_after_application_drop() {
        let drops = Rc::new(Cell::new(0));
        let (pending, ledger, origin) = {
            let mut app = Application::new();
            let authority = app.acquire_window_ui_authority().unwrap();
            let window = window(&mut app, 3);
            let origin = app.origin();
            let draft = app.begin_window_publication(&authority, window).unwrap();
            let capture = DropCapture(Rc::clone(&drops));
            let pending = draft
                .stateless_handler::<(), ()>(move |_, ()| {
                    let _ = &capture;
                })
                .bind(ROOT_HANDLER, HandlerCategory::Event, ROOT_PROTOCOL);
            let ledger = pending
                .core
                .as_ref()
                .expect("a pending handler retains its core")
                .carrier
                .as_ref()
                .expect("a pending handler retains its carrier")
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
