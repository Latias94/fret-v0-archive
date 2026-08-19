use std::any::TypeId;
use std::cell::{Cell, RefCell};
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
use super::transaction::{
    WindowPublicationCleanupBarrier, WindowPublicationDraft, WindowPublicationSiblingPreCleanup,
};
use super::{
    RejectedWindowDeclaration, RenderAttemptId, ViewPlacementId, WindowHandlerBinding,
    WindowHandlerKindId, WindowHandlerSiteId, WindowPublicationError, WindowPublicationId,
};

struct PendingHandlerCore {
    publication: WindowPublicationId,
    window: crate::resource::ScopeId,
    membership: PendingHandlerMembership,
    origin: CodeOrigin,
    site: WindowHandlerSiteId,
    carrier: Option<TransferableCodeCarrier<HandlerFn>>,
    cleanup_barrier: WindowPublicationCleanupBarrier,
}

#[derive(Debug, Clone, Copy)]
enum PendingHandlerMembership {
    WindowRoot(PendingWindowRootProvenance),
    Placement {
        attempt: RenderAttemptId,
        target: EntityId,
    },
}

#[derive(Debug, Clone, Copy)]
enum PendingWindowRootProvenance {
    RuntimeRoot,
    EnclosingView {
        attempt: RenderAttemptId,
        target: EntityId,
    },
}

impl PendingHandlerMembership {
    fn publication_mismatch(self, publication: WindowPublicationId) -> WindowPublicationError {
        match self {
            Self::WindowRoot(_) => {
                WindowPublicationError::PendingWindowRootHandlerPublicationMismatch { publication }
            }
            Self::Placement { attempt, .. } => {
                WindowPublicationError::PendingHandlerPublicationMismatch { attempt }
            }
        }
    }

    fn published(self) -> WindowHandlerMembership {
        match self {
            Self::WindowRoot(PendingWindowRootProvenance::RuntimeRoot) => {
                WindowHandlerMembership::WindowRoot { authored_by: None }
            }
            Self::WindowRoot(PendingWindowRootProvenance::EnclosingView { attempt, .. }) => {
                WindowHandlerMembership::WindowRoot {
                    authored_by: Some(attempt.placement_id()),
                }
            }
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
            PendingHandlerMembership::WindowRoot(_) => {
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
            PendingHandlerMembership::WindowRoot(_) => {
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
            PendingHandlerMembership::WindowRoot(_)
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
            PendingHandlerMembership::WindowRoot(_)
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
            PendingHandlerMembership::WindowRoot(_) => {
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
        cleanup_barrier: &WindowPublicationCleanupBarrier,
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
        if !core.cleanup_barrier.matches(cleanup_barrier) {
            return Err(WindowPublicationError::PublicationCleanupBarrierMismatch { publication });
        }
        match core.membership {
            PendingHandlerMembership::WindowRoot(provenance) => {
                if core.window != window || self.route.target() != HandlerTarget::Application {
                    return Err(
                        WindowPublicationError::PendingWindowRootHandlerOwnerMismatch {
                            publication: core.publication,
                        },
                    );
                }
                let provenance_matches = match provenance {
                    PendingWindowRootProvenance::RuntimeRoot => {
                        runtime.root_origin() == core.origin
                    }
                    PendingWindowRootProvenance::EnclosingView { attempt, target } => {
                        attempts.get(&attempt).copied() == Some(target)
                            && runtime.entity_origin(target)? == core.origin
                    }
                };
                if !provenance_matches {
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

    pub(super) fn prepare_install(
        &self,
        runtime: &RuntimeInner,
    ) -> Result<(), WindowPublicationError> {
        let core = self
            .core
            .as_ref()
            .expect("an uninstalled pending handler must retain its core");
        let carrier = core
            .carrier
            .as_ref()
            .expect("an uninstalled pending handler must retain its carrier");
        runtime
            .reclassify_static_carrier(
                carrier.carrier_id(),
                core.origin,
                CodeCarrierKind::FrameLocal,
                CodeCarrierKind::CodeRegistry,
                "Window publication handler",
            )
            .map_err(|_| WindowPublicationError::HandlerSiteAssociation {
                publication: core.publication,
            })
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
    WindowRoot {
        authored_by: Option<ViewPlacementId>,
    },
    Placement(ViewPlacementId),
}

impl WindowHandlerMembership {
    pub(super) const fn authored_by(self) -> Option<ViewPlacementId> {
        match self {
            Self::WindowRoot { authored_by } => authored_by,
            Self::Placement(placement) => Some(placement),
        }
    }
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
        handler: impl for<'a> FnMut(&mut V, P, &mut UpdateCx<'a, V>) -> R + 'static,
    ) -> PendingEntityHandler<P, R> {
        match self.try_listener(handler) {
            Ok(handler) => handler,
            Err(rejected) => {
                let (error, handler) = rejected.into_parts();
                let runtime = self.runtime.upgrade();
                drop_rejected_handler_value(
                    runtime.as_deref(),
                    self.window,
                    self.publication,
                    handler,
                );
                panic!("an active render attempt must accept frame-local listeners: {error}");
            }
        }
    }

    /// Fallibly create a listener only while the originating draft still accepts declarations.
    #[doc(hidden)]
    pub fn try_listener<V: 'static, P: 'static, R: 'static, F>(
        &self,
        mut handler: F,
    ) -> Result<PendingEntityHandler<P, R>, Box<RejectedWindowDeclaration<F>>>
    where
        F: for<'a> FnMut(&mut V, P, &mut UpdateCx<'a, V>) -> R + 'static,
    {
        let admission = (|| {
            let runtime =
                self.runtime
                    .upgrade()
                    .ok_or(WindowPublicationError::StalePublication {
                        publication: self.publication,
                    })?;
            self.cleanup_barrier.require_open(self.publication)?;
            runtime.validate_view_render_attempt_admission(
                &self.admission,
                self.window,
                self.publication,
                self.id,
            )?;
            let origin = runtime.entity_origin(self.owner)?;
            Ok((runtime, origin))
        })();
        let (runtime, origin) = match admission {
            Ok(admission) => admission,
            Err(error) => {
                return Err(Box::new(RejectedWindowDeclaration::new(error, handler)));
            }
        };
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
        Ok(PendingEntityHandler {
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
                cleanup_barrier: self.cleanup_barrier.clone(),
            }),
            _signature: PhantomData,
            _main_thread: PhantomData,
        })
    }
}

impl WindowPublicationDraft {
    /// Create a frame-local handler with Window-root membership and no component state identity.
    #[doc(hidden)]
    pub fn stateless_handler<P: 'static, R: 'static>(
        &self,
        handler: impl for<'a> FnMut(&mut HandlerCx<'a>, P) -> R + 'static,
    ) -> PendingWindowRootHandler<P, R> {
        match self.try_stateless_handler(handler) {
            Ok(handler) => handler,
            Err(rejected) => {
                let (error, handler) = rejected.into_parts();
                let runtime = self.runtime.upgrade();
                drop_rejected_handler_value(runtime.as_deref(), self.window, self.id, handler);
                panic!("an active Window publication must accept frame-local handlers: {error}");
            }
        }
    }

    /// Fallibly create a Window-root handler only while this draft accepts declarations.
    #[doc(hidden)]
    pub fn try_stateless_handler<P: 'static, R: 'static, F>(
        &self,
        handler: F,
    ) -> Result<PendingWindowRootHandler<P, R>, Box<RejectedWindowDeclaration<F>>>
    where
        F: for<'a> FnMut(&mut HandlerCx<'a>, P) -> R + 'static,
    {
        self.try_stateless_handler_with_provenance(
            PendingWindowRootProvenance::RuntimeRoot,
            handler,
        )
    }

    /// Create a Window-root handler whose code is owned by the enclosing View render attempt.
    ///
    /// The interaction membership remains Window-root, while the callback carrier and invocation
    /// origin remain bound to the exact Entity generation that authored the nested component.
    #[doc(hidden)]
    pub fn stateless_handler_from_view<P: 'static, R: 'static>(
        &self,
        attempt: &ViewRenderAttempt,
        handler: impl for<'a> FnMut(&mut HandlerCx<'a>, P) -> R + 'static,
    ) -> PendingWindowRootHandler<P, R> {
        match self.try_stateless_handler_from_view(attempt, handler) {
            Ok(handler) => handler,
            Err(rejected) => {
                let (error, handler) = rejected.into_parts();
                let runtime = self.runtime.upgrade();
                drop_rejected_handler_value(runtime.as_deref(), self.window, self.id, handler);
                panic!("an active View render attempt must accept stateless handlers: {error}");
            }
        }
    }

    /// Fallibly create a Window-root handler from one exact enclosing View render attempt.
    #[doc(hidden)]
    pub fn try_stateless_handler_from_view<P: 'static, R: 'static, F>(
        &self,
        attempt: &ViewRenderAttempt,
        handler: F,
    ) -> Result<PendingWindowRootHandler<P, R>, Box<RejectedWindowDeclaration<F>>>
    where
        F: for<'a> FnMut(&mut HandlerCx<'a>, P) -> R + 'static,
    {
        if attempt.publication != self.id
            || attempt.window != self.window
            || !attempt.admission.matches(&self.admission)
            || !attempt.cleanup_barrier.matches(self.cleanup_barrier())
        {
            return Err(Box::new(RejectedWindowDeclaration::new(
                WindowPublicationError::PendingWindowRootHandlerPublicationMismatch {
                    publication: self.id,
                },
                handler,
            )));
        }
        self.try_stateless_handler_with_provenance(
            PendingWindowRootProvenance::EnclosingView {
                attempt: attempt.id,
                target: attempt.owner,
            },
            handler,
        )
    }

    fn try_stateless_handler_with_provenance<P: 'static, R: 'static, F>(
        &self,
        provenance: PendingWindowRootProvenance,
        handler: F,
    ) -> Result<PendingWindowRootHandler<P, R>, Box<RejectedWindowDeclaration<F>>>
    where
        F: for<'a> FnMut(&mut HandlerCx<'a>, P) -> R + 'static,
    {
        let admission = (|| {
            let runtime =
                self.runtime
                    .upgrade()
                    .ok_or(WindowPublicationError::StalePublication {
                        publication: self.id,
                    })?;
            self.cleanup_barrier().require_open(self.id)?;
            runtime.validate_window_publication_admission(&self.admission, self.window)?;
            let origin = match provenance {
                PendingWindowRootProvenance::RuntimeRoot => runtime.root_origin(),
                PendingWindowRootProvenance::EnclosingView { attempt, target } => {
                    runtime.validate_view_render_attempt_admission(
                        &self.admission,
                        self.window,
                        self.id,
                        attempt,
                    )?;
                    runtime.entity_origin(target)?
                }
            };
            Ok((runtime, origin))
        })();
        let (runtime, origin) = match admission {
            Ok(runtime) => runtime,
            Err(error) => {
                return Err(Box::new(RejectedWindowDeclaration::new(error, handler)));
            }
        };
        let site = reserve_handler_site(&self.handler_site_sequence);
        let carrier = TransferableCodeCarrier::new(
            runtime.register_static_code(
                origin,
                CodeCarrierKind::FrameLocal,
                "pending Window-root handler",
            ),
            typed_handler_fn(handler),
        );
        Ok(PendingWindowRootHandler {
            core: Some(PendingHandlerCore {
                publication: self.id,
                window: self.window,
                membership: PendingHandlerMembership::WindowRoot(provenance),
                origin,
                site,
                carrier: Some(carrier),
                cleanup_barrier: self.cleanup_barrier().clone(),
            }),
            _signature: PhantomData,
            _main_thread: PhantomData,
        })
    }
}

pub(super) fn drop_rejected_handler_value<T>(
    runtime: Option<&RuntimeInner>,
    window: crate::resource::ScopeId,
    publication: WindowPublicationId,
    value: T,
) {
    let reap_deferral = runtime.map(RuntimeInner::defer_owner_reaping);
    let released = drop_rejected_window_value_without_reap(value);
    drop(reap_deferral);
    finish_rejected_window_cleanup(
        runtime,
        window,
        publication,
        RejectedWindowCleanupKind::Handler,
        released,
    );
}

#[derive(Clone, Copy)]
pub(super) enum RejectedWindowCleanupKind {
    Handler,
    Subscription,
}

impl RejectedWindowCleanupKind {
    fn restart_reason(
        self,
        window: crate::resource::ScopeId,
        publication: WindowPublicationId,
    ) -> crate::restart::RuntimeRestartReason {
        match self {
            Self::Handler => {
                crate::restart::RuntimeRestartReason::UiPublicationHandlerCleanupPanicked {
                    window,
                    publication,
                }
            }
            Self::Subscription => {
                crate::restart::RuntimeRestartReason::UiPublicationSubscriptionCleanupPanicked {
                    window,
                    publication,
                }
            }
        }
    }
}

/// Drop one caller-owned rejected declaration value while an outer boundary defers owner reaping.
pub(super) fn drop_rejected_window_value_without_reap<T>(value: T) -> bool {
    match catch_unwind(AssertUnwindSafe(|| drop(value))) {
        Ok(()) => true,
        Err(panic) => {
            let _ = dispose_panic_payload(panic);
            false
        }
    }
}

/// Finish one rejected declaration cleanup after every sibling value has been released.
pub(super) fn finish_rejected_window_cleanup(
    runtime: Option<&RuntimeInner>,
    window: crate::resource::ScopeId,
    publication: WindowPublicationId,
    kind: RejectedWindowCleanupKind,
    cleanup_released: bool,
) {
    let Some(runtime) = runtime else {
        return;
    };
    if !cleanup_released {
        request_rejected_window_cleanup_restart(runtime, window, publication, kind);
        return;
    }
    if let Err(panic) = catch_unwind(AssertUnwindSafe(|| runtime.reap_pending_owner_closures())) {
        let _ = dispose_panic_payload(panic);
        request_rejected_window_cleanup_restart(runtime, window, publication, kind);
    }
}

fn request_rejected_window_cleanup_restart(
    runtime: &RuntimeInner,
    window: crate::resource::ScopeId,
    publication: WindowPublicationId,
    kind: RejectedWindowCleanupKind,
) {
    let restart = catch_unwind(AssertUnwindSafe(|| {
        runtime.request_restart(kind.restart_reason(window, publication));
    }));
    if let Err(panic) = restart {
        let _ = dispose_panic_payload(panic);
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
    pub(super) fn install_window_handlers<S>(
        &self,
        window: crate::resource::ScopeId,
        publication: WindowPublicationId,
        handlers: Vec<PendingWindowHandler>,
        sibling: Option<Rc<RefCell<Option<S>>>>,
    ) -> Result<InstalledWindowHandlerBatch, WindowPublicationError> {
        let mut initial_cleanup =
            WindowPublicationSiblingPreCleanup::new(sibling.as_ref().map(Rc::clone));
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
        initial_cleanup.disarm();
        for (index, handler) in handlers.into_iter().enumerate() {
            let slot = u32::try_from(index)
                .expect("handler count was checked against the publication slot width");
            let parts = handler.into_parts();
            let mut cleanup =
                WindowPublicationSiblingPreCleanup::new(sibling.as_ref().map(Rc::clone));
            debug_assert_eq!(parts.publication, publication);
            let carrier = parts.carrier;
            assert!(
                carrier.belongs_to(self),
                "a validated pending handler must retain its registering runtime"
            );
            let metadata = HandlerMetadata::new_window_erased(
                parts.route,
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
            cleanup.disarm();
        }
        Ok(batch)
    }

    pub(super) fn cleanup_window_handlers(
        &self,
        window: crate::resource::ScopeId,
        publication: WindowPublicationId,
        handlers: impl IntoIterator<Item = HandlerId>,
    ) {
        self.cleanup_window_handlers_after(
            window,
            publication,
            handlers,
            false,
            crate::restart::RuntimeRestartReason::UiPublicationHandlerCleanupPanicked {
                window,
                publication,
            },
        );
    }

    pub(super) fn cleanup_window_handlers_after(
        &self,
        window: crate::resource::ScopeId,
        publication: WindowPublicationId,
        handlers: impl IntoIterator<Item = HandlerId>,
        mut cleanup_failed: bool,
        reaper_failure_reason: crate::restart::RuntimeRestartReason,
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
            self.request_restart(reaper_failure_reason);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    use crate::application::Application;
    use crate::census::CodeCarrierKind;
    use crate::entity::Entity;
    use crate::extension::{ExtensionId, ExtensionManifest, ExtensionRegistrar, ExtensionVersion};
    use crate::handler::{HandlerCategory, HandlerProtocolId};
    use crate::owner::OwnerId;
    use crate::resource::{ScopeId, ScopeKey};
    use crate::restart::RuntimeRestartReason;
    use crate::window_publication::{WindowHandlerKindId, WindowPublicationError};

    const ROOT_HANDLER: WindowHandlerKindId = WindowHandlerKindId::from_u128(0x3441_9001);
    const ROOT_PROTOCOL: HandlerProtocolId = HandlerProtocolId::from_u128(0x3441_9002);
    const VIEW_HANDLER_EXTENSION: ExtensionId = ExtensionId::from_u128(0x3441_9003);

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

    fn extension_owned_entity(app: &mut Application) -> (OwnerId, Entity<()>) {
        let extension = ExtensionRegistrar::new(ExtensionManifest::new(
            VIEW_HANDLER_EXTENSION,
            "View handler origin test",
            ExtensionVersion::new(1, 0, 0),
        ))
        .unwrap()
        .finish();
        let _ = app.install_extension(extension).unwrap();
        let extension = app
            .runtime()
            .extensions
            .borrow()
            .owner(VIEW_HANDLER_EXTENSION)
            .unwrap();
        let extension_origin = app.owner_origin(extension).unwrap();
        let app_target = app.new_entity(()).unwrap();
        let target_origin = app.entity_origin(app_target.id()).unwrap();
        let entity = app
            .try_new_entity_from_update(target_origin, extension_origin, ())
            .unwrap();
        (extension, entity)
    }

    #[test]
    fn rejected_handler_cleanup_reaps_owner_after_value_release() {
        let mut app = Application::new();
        let authority = app.acquire_window_ui_authority().unwrap();
        let window = window(&mut app, 0);
        let draft = app.begin_window_publication(&authority, window).unwrap();
        let publication = draft.id();
        let drops = Rc::new(Cell::new(0));
        let captured = app.new_entity(DropCapture(Rc::clone(&drops))).unwrap();
        let captured_id = captured.id();
        let handler = move || {
            let _ = &captured;
        };

        super::drop_rejected_handler_value(
            Some(app.runtime().as_ref()),
            window,
            publication,
            handler,
        );

        assert_eq!(drops.get(), 1);
        assert!(matches!(
            app.entity_origin(captured_id),
            Err(crate::entity::EntityError::Stale { entity }) if entity == captured_id
        ));
        assert_eq!(app.restart_reason(), None);
    }

    #[test]
    fn rejected_handler_cleanup_preserves_the_final_reaper_first_fault() {
        let mut app = Application::new();
        let authority = app.acquire_window_ui_authority().unwrap();
        let window = window(&mut app, 10);
        let draft = app.begin_window_publication(&authority, window).unwrap();
        let publication = draft.id();
        let drops = Rc::new(Cell::new(0));
        let captured = app.new_entity(PanickingCapture(Rc::clone(&drops))).unwrap();
        let owner = app.entity_origin(captured.id()).unwrap().owner();
        let handler = move || {
            let _ = &captured;
        };

        super::drop_rejected_handler_value(
            Some(app.runtime().as_ref()),
            window,
            publication,
            handler,
        );

        assert_eq!(drops.get(), 1);
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::AsyncWorkAccounting { owner })
        );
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
    fn view_nested_window_root_handler_preserves_the_view_execution_origin() {
        let mut app = Application::new();
        let (extension, view) = extension_owned_entity(&mut app);
        let app_target = app.new_entity(()).unwrap();
        let view_origin = app.entity_origin(view.id()).unwrap();
        let authority = app.acquire_window_ui_authority().unwrap();
        let window = window(&mut app, 11);
        let draft = app.begin_window_publication(&authority, window).unwrap();
        let placement = app.create_view_placement(&draft, view.id()).unwrap();
        let attempt = app.begin_view_render(&draft, placement).unwrap();
        let created = Rc::new(RefCell::new(None));
        let handler_created = Rc::clone(&created);
        let handler_target = app_target.clone();
        let pending = draft
            .stateless_handler_from_view::<(), ()>(&attempt, move |cx, ()| {
                let child = cx
                    .update(&handler_target, |_, update| update.try_new_entity(7_u32))
                    .unwrap()
                    .unwrap();
                handler_created.borrow_mut().replace(child);
            })
            .bind(ROOT_HANDLER, HandlerCategory::Event, ROOT_PROTOCOL);
        let ledger = pending
            .core
            .as_ref()
            .expect("the pending handler should retain its core")
            .carrier
            .as_ref()
            .expect("the pending handler should retain its carrier")
            .ledger_for_test();

        assert_eq!(
            ledger
                .borrow()
                .count(view_origin, CodeCarrierKind::FrameLocal),
            1
        );
        assert_eq!(
            ledger
                .borrow()
                .count(app.origin(), CodeCarrierKind::FrameLocal),
            0
        );

        let prepared = app
            .prepare_window_publication_with_handlers(
                &authority,
                draft,
                vec![attempt.seal()],
                vec![pending],
            )
            .unwrap();
        let binding = prepared.handler_bindings()[0].binding();
        assert_eq!(
            ledger
                .borrow()
                .count(view_origin, CodeCarrierKind::CodeRegistry),
            1
        );
        drop(unsafe { prepared.publish_code_free_for_test() });

        app.invoke_window_typed_handler::<(), ()>(binding, ROOT_HANDLER, ())
            .unwrap();
        let child = created
            .borrow_mut()
            .take()
            .expect("the View-authored handler should create one child Entity");
        let child_origin = app.entity_origin(child.id()).unwrap();
        assert_eq!(
            app.runtime()
                .nearest_extension_ancestor(child_origin.owner())
                .unwrap(),
            Some(extension)
        );
    }

    #[test]
    fn view_nested_window_root_handler_rejects_a_foreign_render_attempt_without_residue() {
        let mut source = Application::new();
        let source_authority = source.acquire_window_ui_authority().unwrap();
        let source_window = window(&mut source, 12);
        let source_view = source.new_entity(()).unwrap();
        let source_draft = source
            .begin_window_publication(&source_authority, source_window)
            .unwrap();
        let source_placement = source
            .create_view_placement(&source_draft, source_view.id())
            .unwrap();
        let source_attempt = source
            .begin_view_render(&source_draft, source_placement)
            .unwrap();

        let mut foreign = Application::new();
        let foreign_authority = foreign.acquire_window_ui_authority().unwrap();
        let foreign_window = window(&mut foreign, 13);
        let foreign_draft = foreign
            .begin_window_publication(&foreign_authority, foreign_window)
            .unwrap();
        let foreign_publication = foreign_draft.id();

        let rejected = match foreign_draft
            .try_stateless_handler_from_view::<(), (), _>(&source_attempt, |_, ()| ())
        {
            Ok(_) => panic!("a foreign render attempt must not authorize a handler"),
            Err(rejected) => rejected,
        };
        let (error, _handler) = rejected.into_parts();

        assert_eq!(
            error,
            WindowPublicationError::PendingWindowRootHandlerPublicationMismatch {
                publication: foreign_publication,
            }
        );
        assert_eq!(
            source
                .census()
                .count(source.origin(), CodeCarrierKind::FrameLocal),
            0
        );
        assert_eq!(
            foreign
                .census()
                .count(foreign.origin(), CodeCarrierKind::FrameLocal),
            0
        );
    }

    #[test]
    fn view_nested_window_root_handler_requires_the_exact_sealed_attempt() {
        let mut app = Application::new();
        let (_, view) = extension_owned_entity(&mut app);
        let view_origin = app.entity_origin(view.id()).unwrap();
        let authority = app.acquire_window_ui_authority().unwrap();
        let window = window(&mut app, 14);
        let draft = app.begin_window_publication(&authority, window).unwrap();
        let publication = draft.id();
        let placement = app.create_view_placement(&draft, view.id()).unwrap();
        let attempt = app.begin_view_render(&draft, placement).unwrap();
        let pending = draft
            .stateless_handler_from_view::<(), ()>(&attempt, |_, ()| ())
            .bind(ROOT_HANDLER, HandlerCategory::Event, ROOT_PROTOCOL);
        let ledger = pending
            .core
            .as_ref()
            .expect("the pending handler should retain its core")
            .carrier
            .as_ref()
            .expect("the pending handler should retain its carrier")
            .ledger_for_test();

        let error = match app.prepare_window_publication_with_handlers(
            &authority,
            draft,
            Vec::new(),
            vec![pending],
        ) {
            Ok(_) => panic!("the exact sealed render attempt must be present"),
            Err(error) => error,
        };

        assert_eq!(
            error,
            WindowPublicationError::PendingWindowRootHandlerOwnerMismatch { publication }
        );
        assert_eq!(
            ledger
                .borrow()
                .count(view_origin, CodeCarrierKind::FrameLocal),
            0
        );
        assert_eq!(
            ledger
                .borrow()
                .count(view_origin, CodeCarrierKind::CodeRegistry),
            0
        );
        assert_eq!(app.restart_reason(), None);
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
