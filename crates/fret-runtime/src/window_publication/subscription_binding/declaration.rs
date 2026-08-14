use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;
use std::sync::Arc;

use crate::application::{OwnerReapPolicy, RuntimeInner, UnwindFirstFaultReservation};
use crate::census::{CodeCarrierKind, TransferableCodeCarrier};
use crate::handler::HandlerCategory;
use crate::owner::CodeOrigin;
use crate::subscription::source::{
    SourceActivationError, SourceActivationReceipt, SourceDecodeError, SourceDescriptor,
    WindowSubscriptionActivation,
};
use crate::task::dispose_panic_payload;

use super::super::attempt::ViewRenderAttempt;
use super::super::handler_binding::{
    PendingWindowHandler, RejectedWindowCleanupKind, drop_rejected_window_value_without_reap,
    finish_rejected_window_cleanup,
};
use super::super::transaction::WindowPublicationCleanupBarrier;
use super::super::{
    RejectedWindowDeclaration, RenderAttemptId, ViewPlacementId, WindowHandlerBinding,
    WindowPublicationError, WindowPublicationId,
};
use super::contract::{
    WINDOW_SUBSCRIPTION_HANDLER_KIND, WINDOW_SUBSCRIPTION_PROTOCOL, WindowSubscriptionKey,
};

type WindowSubscriptionActivator = dyn FnOnce(WindowSubscriptionActivation) -> Result<SourceActivationReceipt, SourceActivationError>
    + 'static;
type RejectedWindowSubscriptionDeclaration<A, C> =
    Box<RejectedWindowDeclaration<(WindowSubscriptionKey, SourceDescriptor, A, C)>>;

struct PendingWindowSubscriptionSource {
    attempt: RenderAttemptId,
    activation: PendingWindowSourceActivator,
}

pub(in crate::window_publication) struct PendingWindowSourceActivator {
    window: crate::resource::ScopeId,
    publication: WindowPublicationId,
    origin: CodeOrigin,
    carrier: Option<TransferableCodeCarrier<Box<WindowSubscriptionActivator>>>,
    cleanup_barrier: WindowPublicationCleanupBarrier,
}

impl PendingWindowSourceActivator {
    #[cfg(test)]
    pub(super) fn carrier_id_for_test(&self) -> crate::census::CarrierId {
        self.carrier
            .as_ref()
            .expect("a pending source activation retains its carrier")
            .carrier_id()
    }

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
        first_fault: UnwindFirstFaultReservation,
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
        if runtime
            .reclassify_static_carrier(
                carrier.carrier_id(),
                self.origin,
                CodeCarrierKind::CodeRegistry,
                CodeCarrierKind::ActiveExecution,
                "Window Subscription source activation",
            )
            .is_err()
        {
            runtime.request_restart_no_unwind(
                crate::restart::RuntimeRestartReason::UiPlacementWorkFailed,
            );
            let _ = self.finish_with_policy(OwnerReapPolicy::Deferred);
            return Err(SourceActivationError::new(
                "activation accounting was stale",
            ));
        }
        let carrier = self
            .carrier
            .take()
            .expect("a source activation can run exactly once");
        let (carrier_origin, carrier_id, activation) =
            carrier.into_registered_parts(runtime.as_ref());
        debug_assert_eq!(carrier_origin, self.origin);
        let result = catch_unwind(AssertUnwindSafe(|| activation(activation_capability)));
        match &result {
            Err(_) if !first_fault.commit_captured_primary() => {
                runtime.request_restart_no_unwind(
                    crate::restart::RuntimeRestartReason::UiPlacementWorkFailed,
                );
            }
            Ok(Err(_)) => {
                runtime.request_restart_no_unwind(
                    crate::restart::RuntimeRestartReason::UiPlacementWorkFailed,
                );
            }
            Ok(Ok(_)) | Err(_) => {}
        }
        let (accounting_failed, accounting_panic) =
            match catch_unwind(AssertUnwindSafe(|| runtime.unregister_carrier(carrier_id))) {
                Ok(Ok(())) => (false, None),
                Ok(Err(_)) => (true, None),
                Err(panic) => (true, Some(panic)),
            };
        if accounting_failed {
            runtime.request_restart_no_unwind(
                crate::restart::RuntimeRestartReason::UiPlacementWorkFailed,
            );
            let poison_panic = catch_unwind(AssertUnwindSafe(|| {
                runtime.poison_owner(self.origin.owner())
            }))
            .err();
            if let Some(panic) = accounting_panic {
                let _ = dispose_panic_payload(panic);
            }
            if let Some(panic) = poison_panic {
                let _ = dispose_panic_payload(panic);
            }
        }
        match result {
            Ok(Ok(receipt)) if !accounting_failed => Ok(receipt),
            Ok(Ok(_)) => Err(SourceActivationError::new(
                "activation accounting could not be released",
            )),
            Ok(Err(error)) => Err(error),
            Err(panic) => {
                let _ = dispose_panic_payload(panic);
                if let Err(panic) = catch_unwind(AssertUnwindSafe(|| {
                    runtime.poison_owner(self.origin.owner())
                })) {
                    let _ = dispose_panic_payload(panic);
                }
                Err(SourceActivationError::new("the source activator panicked"))
            }
        }
    }

    pub(super) fn finish_without_reap(mut self) -> bool {
        self.finish_with_policy(OwnerReapPolicy::Deferred)
    }

    fn finish_with_policy(&mut self, reap: OwnerReapPolicy) -> bool {
        let Some(activation) = self.carrier.take() else {
            return true;
        };
        let runtime = activation.runtime();
        let cleanup = catch_unwind(AssertUnwindSafe(|| activation.finish(reap)));
        let released = match cleanup {
            Ok(outcome) if outcome.is_released() => true,
            Ok(outcome) => {
                if let Some(panic) = outcome.into_panic() {
                    let _ = dispose_panic_payload(panic);
                }
                false
            }
            Err(panic) => {
                let _ = dispose_panic_payload(panic);
                false
            }
        };
        if !released && let Some(runtime) = runtime {
            runtime.request_restart_no_unwind(
                crate::restart::RuntimeRestartReason::UiPublicationSubscriptionCleanupPanicked {
                    window: self.window,
                    publication: self.publication,
                },
            );
        }
        released
    }
}

impl Drop for PendingWindowSourceActivator {
    fn drop(&mut self) {
        let reap = if std::thread::panicking() {
            OwnerReapPolicy::Deferred
        } else {
            OwnerReapPolicy::AfterSuccessfulRelease
        };
        let _ = self.finish_with_policy(reap);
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
    pub(in crate::window_publication) fn placement(&self) -> ViewPlacementId {
        self.source.attempt.placement_id()
    }

    pub(in crate::window_publication) fn key(&self) -> &WindowSubscriptionKey {
        &self.key
    }

    pub(in crate::window_publication) fn handler(&self) -> &PendingWindowHandler {
        &self.handler
    }

    pub(in crate::window_publication) fn prepare_source(
        &self,
        runtime: &RuntimeInner,
    ) -> Result<(), WindowPublicationError> {
        self.source.activation.prepare(runtime)
    }

    pub(in crate::window_publication) fn validate_for(
        &self,
        runtime: &Rc<RuntimeInner>,
        publication: WindowPublicationId,
        cleanup_barrier: &WindowPublicationCleanupBarrier,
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
        if !source.activation.cleanup_barrier.matches(cleanup_barrier) {
            return Err(WindowPublicationError::PublicationCleanupBarrierMismatch { publication });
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
        match self.try_window_subscription(key, descriptor, activate, callback) {
            Ok(subscription) => subscription,
            Err(rejected) => {
                let (error, (key, descriptor, activate, callback)) = rejected.into_parts();
                drop(key);
                drop(descriptor);
                let runtime = self.runtime.upgrade();
                drop_rejected_window_subscription_values(
                    runtime.as_deref(),
                    self.window,
                    self.publication,
                    activate,
                    callback,
                );
                panic!(
                    "an active render attempt must accept Window Subscription declarations: {error}"
                );
            }
        }
    }

    /// Fallibly declare a source only while the originating draft and render attempt remain open.
    #[doc(hidden)]
    pub fn try_window_subscription<V: 'static, A, C>(
        &self,
        key: WindowSubscriptionKey,
        descriptor: SourceDescriptor,
        activate: A,
        callback: C,
    ) -> Result<PendingWindowSubscription, RejectedWindowSubscriptionDeclaration<A, C>>
    where
        A: FnOnce(
                WindowSubscriptionActivation,
            ) -> Result<SourceActivationReceipt, SourceActivationError>
            + 'static,
        C: for<'a> FnMut(
                &mut V,
                Arc<[u8]>,
                &mut crate::entity::UpdateCx<'a, V>,
            ) -> Result<(), SourceDecodeError>
            + 'static,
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
            let placement_owner = runtime
                .window_publications
                .borrow()
                .placement_owner(self.id.placement_id())?;
            let origin = runtime.owner_origin(placement_owner)?;
            Ok((runtime, origin))
        })();
        let (runtime, origin) = match admission {
            Ok(admission) => admission,
            Err(error) => {
                return Err(Box::new(RejectedWindowDeclaration::new(
                    error,
                    (key, descriptor, activate, callback),
                )));
            }
        };
        let handler = match self.try_listener(callback) {
            Ok(handler) => handler.bind(
                WINDOW_SUBSCRIPTION_HANDLER_KIND,
                HandlerCategory::Event,
                WINDOW_SUBSCRIPTION_PROTOCOL,
            ),
            Err(rejected) => {
                let (error, callback) = rejected.into_parts();
                return Err(Box::new(RejectedWindowDeclaration::new(
                    error,
                    (key, descriptor, activate, callback),
                )));
            }
        };
        let carrier = TransferableCodeCarrier::new(
            runtime.register_static_code(
                origin,
                CodeCarrierKind::FrameLocal,
                "pending Window Subscription source activator",
            ),
            Box::new(activate) as Box<WindowSubscriptionActivator>,
        );
        Ok(PendingWindowSubscription {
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
                    cleanup_barrier: self.cleanup_barrier.clone(),
                },
            },
        })
    }
}

fn drop_rejected_window_subscription_values<A, C>(
    runtime: Option<&RuntimeInner>,
    window: crate::resource::ScopeId,
    publication: WindowPublicationId,
    activate: A,
    callback: C,
) {
    let reap_deferral = runtime.map(RuntimeInner::defer_owner_reaping);
    let callback_released = drop_rejected_window_value_without_reap(callback);
    let source_released = drop_rejected_window_value_without_reap(activate);
    drop(reap_deferral);

    if !callback_released {
        finish_rejected_window_cleanup(
            runtime,
            window,
            publication,
            RejectedWindowCleanupKind::Handler,
            false,
        );
    }
    if !source_released {
        finish_rejected_window_cleanup(
            runtime,
            window,
            publication,
            RejectedWindowCleanupKind::Subscription,
            false,
        );
    }
    if callback_released && source_released {
        finish_rejected_window_cleanup(
            runtime,
            window,
            publication,
            RejectedWindowCleanupKind::Subscription,
            true,
        );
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

    struct SiblingDropObservation {
        sibling: crate::entity::WeakEntity<DropCapture>,
        sibling_released: Rc<Cell<bool>>,
        drops: Rc<Cell<usize>>,
    }

    impl Drop for SiblingDropObservation {
        fn drop(&mut self) {
            self.drops.set(self.drops.get() + 1);
            self.sibling_released.set(self.sibling.upgrade().is_none());
        }
    }

    #[test]
    fn rejected_subscription_cleanup_reaps_only_after_both_sibling_values() {
        let mut app = Application::new();
        let authority = app.acquire_window_ui_authority().unwrap();
        let window = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_5a04),
                "rejected Subscription cleanup",
                None,
            )
            .unwrap();
        let draft = app.begin_window_publication(&authority, window).unwrap();
        let publication = draft.id();
        let callback_drops = Rc::new(Cell::new(0));
        let source_drops = Rc::new(Cell::new(0));
        let sibling_released = Rc::new(Cell::new(false));
        let source = app
            .new_entity(DropCapture(Rc::clone(&source_drops)))
            .unwrap();
        let callback = app
            .new_entity(SiblingDropObservation {
                sibling: source.downgrade(),
                sibling_released: Rc::clone(&sibling_released),
                drops: Rc::clone(&callback_drops),
            })
            .unwrap();
        let activate = move || {
            let _ = &source;
        };
        let callback = move || {
            let _ = &callback;
        };

        drop_rejected_window_subscription_values(
            Some(app.runtime().as_ref()),
            window,
            publication,
            activate,
            callback,
        );

        assert_eq!(callback_drops.get(), 1);
        assert_eq!(source_drops.get(), 1);
        assert!(
            sibling_released.get(),
            "the final reaper must not run between callback and source cleanup"
        );
        assert_eq!(app.restart_reason(), None);
    }

    #[test]
    fn rejected_subscription_cleanup_preserves_callback_first_fault_across_siblings() {
        let mut app = Application::new();
        let authority = app.acquire_window_ui_authority().unwrap();
        let window = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_5a05),
                "rejected Subscription first fault",
                None,
            )
            .unwrap();
        let draft = app.begin_window_publication(&authority, window).unwrap();
        let publication = draft.id();
        let callback_drops = Rc::new(Cell::new(0));
        let source_drops = Rc::new(Cell::new(0));

        drop_rejected_window_subscription_values(
            Some(app.runtime().as_ref()),
            window,
            publication,
            PanickingDropCapture(Rc::clone(&source_drops)),
            PanickingDropCapture(Rc::clone(&callback_drops)),
        );

        assert_eq!(callback_drops.get(), 1);
        assert_eq!(source_drops.get(), 1);
        assert_eq!(
            app.restart_reason(),
            Some(
                crate::restart::RuntimeRestartReason::UiPublicationHandlerCleanupPanicked {
                    window,
                    publication,
                }
            )
        );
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

        let cleanup = app
            .runtime()
            .with_pending_restart_reason_borrowed_for_test(|| {
                catch_unwind(AssertUnwindSafe(|| drop(pending)))
            });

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
