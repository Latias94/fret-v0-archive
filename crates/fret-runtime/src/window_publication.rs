mod attempt;
mod authority;
mod contract;
mod handler_binding;
mod integration;
mod store;
mod transaction;

pub use attempt::{SealedViewRenderAttempt, ViewRenderAttempt};
pub use authority::WindowUiAuthority;
pub use contract::{
    InvalidatedViewPlacement, RenderAttemptId, ViewPlacementId, WindowHandlerBinding,
    WindowHandlerKindId, WindowPublicationError, WindowPublicationId,
};
#[doc(hidden)]
pub use handler_binding::{PendingEntityHandler, PendingWindowHandler};
pub use transaction::{PreparedWindowPublication, WindowPublicationDraft, WindowPublicationSwap};

pub(crate) use store::WindowPublicationStore;

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::future::Future;
    use std::pin::Pin;
    use std::rc::{Rc, Weak};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::task::{Context, Poll, Waker};
    use std::time::Duration;

    use fret_core::AppWindowId;
    use slotmap::KeyData;

    use crate::ExecCapabilities;
    use crate::application::{Application, RuntimeInner};
    use crate::census::CodeCarrierKind;
    use crate::execution::{DispatchPriority, Dispatcher, Runnable, SendDriver};
    use crate::handler::{HandlerCategory, HandlerRoute, HandlerTarget};
    use crate::owner::{OwnerError, OwnerKind, OwnerState};
    use crate::resource::{
        Resource, ResourceError, ResourceId, ResourceScopes, ScopeError, ScopeId, ScopeKey,
    };
    use crate::subscription::{SubscriptionError, SubscriptionStatus};

    use super::{WindowPublicationError, WindowPublicationId};

    const WINDOW_DROP_PROBE: Resource<WindowDropProbe> = Resource::transient(
        ResourceId::from_u128(0x3444_0002),
        "tests.window-publication-drop-probe",
        ResourceScopes::WINDOW,
    );

    struct WindowDropProbe {
        observed_unregisters: Rc<Cell<Option<usize>>>,
        unregisters: Arc<AtomicUsize>,
    }

    struct PanickingHandlerCapture(Rc<Cell<usize>>);

    impl Drop for PanickingHandlerCapture {
        fn drop(&mut self) {
            self.0.set(self.0.get() + 1);
            panic!("placement handler capture drop panic");
        }
    }

    struct HandlerDropCapture(Rc<Cell<usize>>);

    impl Drop for HandlerDropCapture {
        fn drop(&mut self) {
            self.0.set(self.0.get() + 1);
        }
    }

    impl Drop for WindowDropProbe {
        fn drop(&mut self) {
            self.observed_unregisters
                .set(Some(self.unregisters.load(Ordering::SeqCst)));
        }
    }

    #[derive(Default)]
    struct NoopDispatcher;

    unsafe impl Dispatcher for NoopDispatcher {
        fn dispatch_on_main_thread(&self, _task: Runnable) {}

        fn dispatch_background(&self, _task: Runnable, _priority: DispatchPriority) {}

        fn dispatch_after(&self, _delay: Duration, _task: Runnable) {}

        fn wake(&self, _window: Option<fret_core::AppWindowId>) {}

        fn exec_capabilities(&self) -> ExecCapabilities {
            ExecCapabilities::default()
        }
    }

    fn poll_driver(driver: &mut SendDriver) -> Poll<()> {
        let waker = Waker::noop();
        let mut context = Context::from_waker(waker);
        Pin::new(driver).poll(&mut context)
    }

    struct CandidatePresenceProbe {
        runtime: Weak<RuntimeInner>,
        publication: WindowPublicationId,
        present_during_drop: Rc<Cell<Option<bool>>>,
    }

    impl Drop for CandidatePresenceProbe {
        fn drop(&mut self) {
            let present = self.runtime.upgrade().is_some_and(|runtime| {
                runtime
                    .window_publications
                    .borrow()
                    .publication(self.publication)
                    .is_ok()
            });
            self.present_during_drop.set(Some(present));
        }
    }

    fn window(app: &mut Application) -> ScopeId {
        app.create_window_scope(ScopeKey::from_u128(0x3444_0001), "window", None)
            .unwrap()
    }

    #[test]
    fn prepare_failure_aborts_the_candidate_before_releasing_render_pins() {
        let mut app = Application::new();
        let authority = app.acquire_window_ui_authority().unwrap();
        let window = window(&mut app);
        let draft = app.begin_window_publication(&authority, window).unwrap();
        let publication = draft.id();
        let present_during_drop = Rc::new(Cell::new(None));
        let entity = app
            .new_entity(CandidatePresenceProbe {
                runtime: Rc::downgrade(app.runtime()),
                publication,
                present_during_drop: present_during_drop.clone(),
            })
            .unwrap();
        let placement = app.create_view_placement(&draft, entity.id()).unwrap();
        let attempt = app.begin_view_render(&draft, placement).unwrap().seal();
        drop(entity);

        assert!(
            app.prepare_window_publication(&authority, draft, vec![attempt])
                .is_err()
        );

        assert_eq!(present_during_drop.get(), Some(false));
        assert_eq!(app.window_publication_head(window).unwrap(), None);
    }

    #[test]
    fn last_strong_release_does_not_mutate_the_current_publication_record() {
        let mut app = Application::new();
        let authority = app.acquire_window_ui_authority().unwrap();
        let window = window(&mut app);
        let entity = app.new_entity(0_u64).unwrap();
        let draft = app.begin_window_publication(&authority, window).unwrap();
        let publication = draft.id();
        let placement = app.create_view_placement(&draft, entity.id()).unwrap();
        let attempt = app.begin_view_render(&draft, placement).unwrap();
        let prepared = app
            .prepare_window_publication(&authority, draft, vec![attempt.seal()])
            .unwrap();
        drop(prepared.publish());

        drop(entity);

        let publications = app.runtime().window_publications.borrow();
        let current = publications
            .publication(publication)
            .expect("the current publication must remain live");
        assert!(
            current.placements.contains_key(&placement),
            "last-strong release must affect future publications without rewriting the current head"
        );
    }

    #[test]
    fn beginning_a_publication_enrolls_the_window_in_authority_managed_lifecycle() {
        let mut app = Application::new();
        let authority = app.acquire_window_ui_authority().unwrap();
        let window = window(&mut app);

        let draft = app.begin_window_publication(&authority, window).unwrap();

        assert!(matches!(
            app.close_window_scope(window),
            Err(ResourceError::UiManagedWindow { window: managed }) if managed == window
        ));
        drop(draft);
        app.close_ui_managed_window_scope(&authority, window)
            .unwrap();
    }

    #[test]
    fn poisoned_placement_cancels_async_work_and_platform_close_resumes_after_restart() {
        let mut app = Application::new();
        let authority = app.acquire_window_ui_authority().unwrap();
        let other_window = app
            .create_window_scope(ScopeKey::from_u128(0x3444_0004), "other Window", None)
            .unwrap();
        let unmanaged_window = app
            .create_window_scope(ScopeKey::from_u128(0x3444_0005), "unmanaged Window", None)
            .unwrap();
        let window = window(&mut app);
        drop(
            app.begin_window_publication(&authority, other_window)
                .unwrap(),
        );
        let platform_window = AppWindowId::from(KeyData::from_ffi(0x3444_0003));
        app.bind_platform_window(platform_window, window).unwrap();
        let entity = app.new_entity(0_u64).unwrap();
        let draft = app.begin_window_publication(&authority, window).unwrap();
        let placement = app.create_view_placement(&draft, entity.id()).unwrap();
        let placement_owner = app
            .runtime()
            .window_publications
            .borrow()
            .placement_owner(placement)
            .unwrap();
        let placement_origin = app.owner_origin(placement_owner).unwrap();
        let attempt = app.begin_view_render(&draft, placement).unwrap();
        drop(
            app.prepare_window_publication(&authority, draft, vec![attempt.seal()])
                .unwrap()
                .publish(),
        );

        let unregisters = Arc::new(AtomicUsize::new(0));
        let (subscription, ticket) = app
            .register_subscription(placement_origin, "poisoned placement watcher")
            .unwrap();
        let mut driver = ticket.into_send_driver(
            {
                let unregisters = unregisters.clone();
                move || async move {
                    unregisters.fetch_add(1, Ordering::SeqCst);
                    Ok(())
                }
            },
            Arc::new(NoopDispatcher),
            None,
        );
        assert!(matches!(poll_driver(&mut driver), Poll::Pending));
        app.runtime().poison_owner(placement_owner);

        assert!(matches!(
            app.close_ui_managed_platform_window(&authority, platform_window),
            Err(WindowPublicationError::UiWindowRetirementPending { window: pending })
                if pending == window
        ));
        assert!(subscription.is_cancel_requested());
        assert!(matches!(
            app.restart_reason(),
            Some(crate::restart::RuntimeRestartReason::UiPlacementWorkFailed)
        ));
        let managed_before_rejected_enrollment = authority.managed_window_scopes(&app).unwrap();
        assert!(!managed_before_rejected_enrollment.contains(&unmanaged_window));
        assert!(matches!(
            app.begin_window_publication(&authority, unmanaged_window),
            Err(WindowPublicationError::Runtime(
                crate::restart::RuntimeEntryError::RestartPending {
                    reason: crate::restart::RuntimeRestartReason::UiPlacementWorkFailed,
                },
            ))
        ));
        assert_eq!(
            authority.managed_window_scopes(&app).unwrap(),
            managed_before_rejected_enrollment
        );

        assert!(matches!(poll_driver(&mut driver), Poll::Ready(())));
        assert_eq!(
            app.close_ui_managed_platform_window(&authority, platform_window)
                .unwrap(),
            window
        );
        assert_eq!(unregisters.load(Ordering::SeqCst), 1);
        assert_eq!(subscription.status(), SubscriptionStatus::Quiescent);
        assert!(matches!(
            app.scope_kind(window),
            Err(ScopeError::Stale { scope }) if scope == window
        ));
        assert!(app.scope_kind(other_window).is_ok());
        assert_eq!(
            authority.managed_window_scopes(&app).unwrap(),
            vec![other_window]
        );
        app.shutdown_ui_managed_window_scopes(&authority, &[other_window])
            .unwrap();
    }

    #[test]
    fn candidate_abort_isolates_placement_carrier_drop_panic() {
        let mut app = Application::new();
        let authority = app.acquire_window_ui_authority().unwrap();
        let window = window(&mut app);
        let entity = app.new_entity(0_u64).unwrap();
        let draft = app.begin_window_publication(&authority, window).unwrap();
        let placement = app.create_view_placement(&draft, entity.id()).unwrap();
        let placement_owner = app
            .runtime()
            .window_publications
            .borrow()
            .placement_owner(placement)
            .unwrap();
        let origin = app.owner_origin(placement_owner).unwrap();
        let drops = Rc::new(Cell::new(0));
        let capture = PanickingHandlerCapture(drops.clone());
        app.register_handler(
            origin,
            HandlerRoute::new(HandlerCategory::Event, HandlerTarget::Application),
            move |_| {
                let _ = &capture;
            },
        )
        .unwrap();

        let cleanup = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(draft)));

        assert!(cleanup.is_ok());
        assert_eq!(drops.get(), 1);
        assert!(app.restart_reason().is_some());
        app.shutdown_ui_managed_window_scopes(&authority, &[window])
            .unwrap();
    }

    #[test]
    fn retired_head_isolates_placement_carrier_drop_panic() {
        let mut app = Application::new();
        let authority = app.acquire_window_ui_authority().unwrap();
        let window = window(&mut app);
        let entity = app.new_entity(0_u64).unwrap();
        let draft = app.begin_window_publication(&authority, window).unwrap();
        let placement = app.create_view_placement(&draft, entity.id()).unwrap();
        let placement_owner = app
            .runtime()
            .window_publications
            .borrow()
            .placement_owner(placement)
            .unwrap();
        let origin = app.owner_origin(placement_owner).unwrap();
        let attempt = app.begin_view_render(&draft, placement).unwrap();
        drop(
            app.prepare_window_publication(&authority, draft, vec![attempt.seal()])
                .unwrap()
                .publish(),
        );
        let drops = Rc::new(Cell::new(0));
        let capture = PanickingHandlerCapture(drops.clone());
        app.register_handler(
            origin,
            HandlerRoute::new(HandlerCategory::Event, HandlerTarget::Application),
            move |_| {
                let _ = &capture;
            },
        )
        .unwrap();
        let replacement = app.begin_window_publication(&authority, window).unwrap();
        let swap = app
            .prepare_window_publication(&authority, replacement, Vec::new())
            .unwrap()
            .publish();

        let cleanup = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(swap)));

        assert!(cleanup.is_ok());
        assert_eq!(drops.get(), 1);
        assert!(app.restart_reason().is_some());
        app.shutdown_ui_managed_window_scopes(&authority, &[window])
            .unwrap();
    }

    #[test]
    fn retiring_placement_then_dropping_last_entity_merges_owner_closures() {
        let mut app = Application::new();
        let authority = app.acquire_window_ui_authority().unwrap();
        let window = window(&mut app);
        let entity = app.new_entity(0_u64).unwrap();
        let entity_origin = app.entity_origin(entity.id()).unwrap();
        let weak_entity = entity.downgrade();

        let first_draft = app.begin_window_publication(&authority, window).unwrap();
        let placement = app
            .create_view_placement(&first_draft, entity.id())
            .unwrap();
        let placement_owner = app
            .runtime()
            .window_publications
            .borrow()
            .placement_owner(placement)
            .unwrap();
        let placement_origin = app.owner_origin(placement_owner).unwrap();
        assert_eq!(
            app.owner_kind(placement_owner).unwrap(),
            OwnerKind::ViewPlacement
        );
        let first_attempt = app.begin_view_render(&first_draft, placement).unwrap();
        drop(
            app.prepare_window_publication(&authority, first_draft, vec![first_attempt.seal()])
                .unwrap()
                .publish(),
        );

        let unregisters = Arc::new(AtomicUsize::new(0));
        let (subscription, ticket) = app
            .register_subscription(placement_origin, "placement-local watcher")
            .unwrap();
        let ingress = ticket.ingress();
        let mut driver = ticket.into_send_driver(
            {
                let unregisters = unregisters.clone();
                move || async move {
                    unregisters.fetch_add(1, Ordering::SeqCst);
                    Ok(())
                }
            },
            Arc::new(NoopDispatcher),
            None,
        );
        assert!(matches!(poll_driver(&mut driver), Poll::Pending));

        let aborted_draft = app.begin_window_publication(&authority, window).unwrap();
        let aborted_attempt = app.begin_view_render(&aborted_draft, placement).unwrap();
        let aborted = app
            .prepare_window_publication(&authority, aborted_draft, vec![aborted_attempt.seal()])
            .unwrap();
        drop(aborted);
        assert_eq!(app.owner_state(placement_owner).unwrap(), OwnerState::Open);
        assert_eq!(subscription.status(), SubscriptionStatus::Open);
        app.invoke_subscription(&ingress, |_| {}).unwrap();

        let second_draft = app.begin_window_publication(&authority, window).unwrap();
        let second_attempt = app.begin_view_render(&second_draft, placement).unwrap();
        drop(
            app.prepare_window_publication(&authority, second_draft, vec![second_attempt.seal()])
                .unwrap()
                .publish(),
        );
        assert_eq!(
            app.runtime()
                .window_publications
                .borrow()
                .placement_owner(placement)
                .unwrap(),
            placement_owner
        );
        assert_eq!(app.owner_state(placement_owner).unwrap(), OwnerState::Open);
        assert_eq!(subscription.status(), SubscriptionStatus::Open);
        app.invoke_subscription(&ingress, |_| {}).unwrap();

        let replacement = app.begin_window_publication(&authority, window).unwrap();
        let swap = app
            .prepare_window_publication(&authority, replacement, Vec::new())
            .unwrap()
            .publish();
        assert_eq!(app.owner_state(placement_owner).unwrap(), OwnerState::Open);
        drop(swap);
        assert_eq!(
            app.owner_state(placement_owner).unwrap(),
            OwnerState::Closing
        );
        assert!(subscription.is_cancel_requested());
        assert!(matches!(
            app.invoke_subscription(&ingress, |_| panic!("retired callback entered")),
            Err(SubscriptionError::Stale { .. } | SubscriptionError::Owner(_))
        ));

        drop(entity);
        assert!(weak_entity.upgrade().is_none());
        assert_eq!(
            app.owner_state(entity_origin.owner()).unwrap(),
            OwnerState::Closing
        );

        assert!(matches!(poll_driver(&mut driver), Poll::Ready(())));
        assert_eq!(unregisters.load(Ordering::SeqCst), 1);
        app.poll_async_work();

        assert_eq!(subscription.status(), SubscriptionStatus::Quiescent);
        for origin in [placement_origin, entity_origin] {
            assert_eq!(
                app.census()
                    .count(origin, CodeCarrierKind::ExternalRegistration),
                0
            );
            assert!(matches!(
                app.owner_state(origin.owner()),
                Err(OwnerError::Stale { owner }) if owner == origin.owner()
            ));
            assert_eq!(app.census().owner_total(origin.owner()), 0);
        }
    }

    #[test]
    fn window_close_waits_for_placement_subscription_ack_before_resource_drop() {
        let mut app = Application::new();
        let authority = app.acquire_window_ui_authority().unwrap();
        let window = window(&mut app);
        let unregisters = Arc::new(AtomicUsize::new(0));
        let observed_unregisters = Rc::new(Cell::new(None));
        app.provide_resource(
            window,
            WINDOW_DROP_PROBE,
            WindowDropProbe {
                observed_unregisters: observed_unregisters.clone(),
                unregisters: unregisters.clone(),
            },
        )
        .unwrap();
        let entity = app.new_entity(0_u64).unwrap();
        let draft = app.begin_window_publication(&authority, window).unwrap();
        let placement = app.create_view_placement(&draft, entity.id()).unwrap();
        let placement_owner = app
            .runtime()
            .window_publications
            .borrow()
            .placement_owner(placement)
            .unwrap();
        let placement_origin = app.owner_origin(placement_owner).unwrap();
        let attempt = app.begin_view_render(&draft, placement).unwrap();
        drop(
            app.prepare_window_publication(&authority, draft, vec![attempt.seal()])
                .unwrap()
                .publish(),
        );
        let (_subscription, ticket) = app
            .register_subscription(placement_origin, "Window close watcher")
            .unwrap();
        let mut driver = ticket.into_send_driver(
            {
                let unregisters = unregisters.clone();
                move || async move {
                    unregisters.fetch_add(1, Ordering::SeqCst);
                    Ok(())
                }
            },
            Arc::new(NoopDispatcher),
            None,
        );
        assert!(matches!(poll_driver(&mut driver), Poll::Pending));

        assert!(matches!(
            app.close_ui_managed_window_scope(&authority, window),
            Err(WindowPublicationError::UiWindowRetirementPending { window: pending })
                if pending == window
        ));
        assert_eq!(observed_unregisters.get(), None);
        assert_eq!(
            app.owner_state(placement_owner).unwrap(),
            OwnerState::Closing
        );

        assert!(matches!(poll_driver(&mut driver), Poll::Ready(())));
        app.close_ui_managed_window_scope(&authority, window)
            .unwrap();

        assert_eq!(observed_unregisters.get(), Some(1));
        assert!(matches!(
            app.scope_kind(window),
            Err(ScopeError::Stale { scope }) if scope == window
        ));
        assert!(matches!(
            app.owner_state(placement_owner),
            Err(OwnerError::Stale { owner }) if owner == placement_owner
        ));
    }

    #[test]
    fn window_retirement_fences_every_placement_before_isolating_drop_panics() {
        let mut app = Application::new();
        let authority = app.acquire_window_ui_authority().unwrap();
        let window = window(&mut app);
        let first_entity = app.new_entity(0_u64).unwrap();
        let second_entity = app.new_entity(0_u64).unwrap();
        let draft = app.begin_window_publication(&authority, window).unwrap();
        let first_placement = app
            .create_view_placement(&draft, first_entity.id())
            .unwrap();
        let second_placement = app
            .create_view_placement(&draft, second_entity.id())
            .unwrap();
        let (first_owner, second_owner) = {
            let publications = app.runtime().window_publications.borrow();
            (
                publications.placement_owner(first_placement).unwrap(),
                publications.placement_owner(second_placement).unwrap(),
            )
        };
        let first_origin = app.owner_origin(first_owner).unwrap();
        let second_origin = app.owner_origin(second_owner).unwrap();
        let first_attempt = app.begin_view_render(&draft, first_placement).unwrap();
        let second_attempt = app.begin_view_render(&draft, second_placement).unwrap();
        drop(
            app.prepare_window_publication(
                &authority,
                draft,
                vec![first_attempt.seal(), second_attempt.seal()],
            )
            .unwrap()
            .publish(),
        );

        let panicking_drops = Rc::new(Cell::new(0));
        let sibling_drops = Rc::new(Cell::new(0));
        let panicking_capture = PanickingHandlerCapture(panicking_drops.clone());
        let sibling_capture = HandlerDropCapture(sibling_drops.clone());
        let route = HandlerRoute::new(HandlerCategory::Event, HandlerTarget::Application);
        app.register_handler(first_origin, route, move |_| {
            let _ = &panicking_capture;
        })
        .unwrap();
        app.register_handler(second_origin, route, move |_| {
            let _ = &sibling_capture;
        })
        .unwrap();

        app.close_ui_managed_window_scope(&authority, window)
            .unwrap();

        assert_eq!(panicking_drops.get(), 1);
        assert_eq!(sibling_drops.get(), 1);
        assert_eq!(app.census().owner_total(first_owner), 1);
        assert_eq!(app.census().owner_total(second_owner), 0);
        assert_eq!(app.owner_state(first_owner).unwrap(), OwnerState::Poisoned);
        assert!(matches!(
            app.owner_state(second_owner),
            Err(OwnerError::Stale { owner }) if owner == second_owner
        ));
        assert!(matches!(
            app.restart_reason(),
            Some(crate::restart::RuntimeRestartReason::UiPlacementWorkFailed)
        ));
        assert!(matches!(
            app.scope_kind(window),
            Err(ScopeError::Stale { scope }) if scope == window
        ));
    }
}
