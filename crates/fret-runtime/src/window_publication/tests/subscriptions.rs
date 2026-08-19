use super::*;
use crate::lifecycle::LifecycleWindowInvalidationBatch;
use crate::window_publication::WindowHandlerKindId;

mod ready_index;

const RETIREMENT_ORDER_HANDLER_KIND: WindowHandlerKindId =
    WindowHandlerKindId::from_u128(0x3444_1010);
const RETIREMENT_ORDER_HANDLER_PROTOCOL: crate::handler::HandlerProtocolId =
    crate::handler::HandlerProtocolId::from_u128(0x3444_1011);

struct RetirementOrderDrop(Rc<RefCell<Vec<&'static str>>>);

impl Drop for RetirementOrderDrop {
    fn drop(&mut self) {
        self.0.borrow_mut().push("retired-handler");
    }
}

#[test]
fn dropping_uninstalled_source_reaps_a_placement_blocked_only_by_its_activator() {
    let mut app = test_application();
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
    let attempt = app.begin_view_render(&draft, placement).unwrap();
    let probe = TestSubscriptionProbe::new();
    let pending = test_window_subscription(&attempt, "uninstalled", 1, 1, &probe);

    app.runtime().fence_owner_closes([placement_owner]);
    assert_eq!(
        app.owner_state(placement_owner).unwrap(),
        OwnerState::Closing
    );

    drop(pending);

    assert!(matches!(
        app.owner_state(placement_owner),
        Err(OwnerError::Stale { owner }) if owner == placement_owner
    ));
    assert_eq!(app.restart_reason(), None);
}

#[test]
fn unbound_window_without_sources_completes_without_a_restart() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = unbound_window(&mut app);
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let swap = unsafe {
        app.prepare_window_publication_with_subscriptions(&authority, draft, vec![], vec![])
            .unwrap()
            .publish_code_free_for_test()
    };
    let spawner = RetainedDriverSpawner::default();

    assert_eq!(
        swap.complete_with_spawner(&spawner),
        WindowSubscriptionActivationOutcome::Activated
    );
    assert_eq!(app.restart_reason(), None);
    app.shutdown_ui_managed_window_scopes(&authority, &[window])
        .unwrap();
}

#[test]
fn retired_runtime_products_are_destroyed_before_new_sources_activate() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    let spawner = RetainedDriverSpawner::default();
    let probe = TestSubscriptionProbe::new();
    let order = probe.activation_order.clone();

    let first_draft = app.begin_window_publication(&authority, window).unwrap();
    let retirement = RetirementOrderDrop(order.clone());
    let retired_handler = first_draft
        .stateless_handler::<(), ()>(move |_, ()| {
            let _ = &retirement;
        })
        .bind(
            RETIREMENT_ORDER_HANDLER_KIND,
            HandlerCategory::Event,
            RETIREMENT_ORDER_HANDLER_PROTOCOL,
        );
    let first = unsafe {
        app.prepare_window_publication_with_handlers(
            &authority,
            first_draft,
            Vec::new(),
            vec![retired_handler],
        )
        .unwrap()
        .publish_code_free_for_test()
    };
    assert_eq!(
        first.complete_with_spawner(&spawner),
        WindowSubscriptionActivationOutcome::Activated
    );

    let entity = app.new_entity(0_u64).unwrap();
    let second_draft = app.begin_window_publication(&authority, window).unwrap();
    let placement = app
        .create_view_placement(&second_draft, entity.id())
        .unwrap();
    let attempt = app.begin_view_render(&second_draft, placement).unwrap();
    let pending = test_window_subscription(&attempt, "new-source", 1, 1, &probe);
    let second = unsafe {
        app.prepare_window_publication_with_subscriptions(
            &authority,
            second_draft,
            vec![attempt.seal()],
            vec![pending],
        )
        .unwrap()
        .publish_code_free_for_test()
    };

    assert_eq!(
        second.complete_with_spawner(&spawner),
        WindowSubscriptionActivationOutcome::Activated
    );
    assert_eq!(order.borrow().as_slice(), ["retired-handler", "new-source"]);
}

#[test]
fn runtime_retirement_failure_skips_new_source_activation() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    let spawner = RetainedDriverSpawner::default();
    let drops = Rc::new(Cell::new(0));

    let first_draft = app.begin_window_publication(&authority, window).unwrap();
    let retired = first_draft.id();
    let capture = PanickingHandlerCapture(drops.clone());
    let retired_handler = first_draft
        .stateless_handler::<(), ()>(move |_, ()| {
            let _ = &capture;
        })
        .bind(
            RETIREMENT_ORDER_HANDLER_KIND,
            HandlerCategory::Event,
            RETIREMENT_ORDER_HANDLER_PROTOCOL,
        );
    let first = unsafe {
        app.prepare_window_publication_with_handlers(
            &authority,
            first_draft,
            Vec::new(),
            vec![retired_handler],
        )
        .unwrap()
        .publish_code_free_for_test()
    };
    assert_eq!(
        first.complete_with_spawner(&spawner),
        WindowSubscriptionActivationOutcome::Activated
    );

    let entity = app.new_entity(0_u64).unwrap();
    let probe = TestSubscriptionProbe::new();
    let second_draft = app.begin_window_publication(&authority, window).unwrap();
    let placement = app
        .create_view_placement(&second_draft, entity.id())
        .unwrap();
    let attempt = app.begin_view_render(&second_draft, placement).unwrap();
    let pending = test_window_subscription(&attempt, "must-not-activate", 1, 1, &probe);
    let second = unsafe {
        app.prepare_window_publication_with_subscriptions(
            &authority,
            second_draft,
            vec![attempt.seal()],
            vec![pending],
        )
        .unwrap()
        .publish_code_free_for_test()
    };

    assert_eq!(drops.get(), 1);
    assert_eq!(probe.activations.get(), 0);
    assert_eq!(
        second.complete_with_spawner(&spawner),
        WindowSubscriptionActivationOutcome::RestartRequired
    );
    assert_eq!(probe.activations.get(), 0);
    assert_eq!(
        app.restart_reason(),
        Some(
            crate::restart::RuntimeRestartReason::UiPublicationHandlerCleanupPanicked {
                window,
                publication: retired,
            }
        )
    );
}

#[test]
fn unbound_window_aborts_prepared_sources_before_requesting_restart() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = unbound_window(&mut app);
    let entity = app.new_entity(0_u64).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let publication = draft.id();
    let placement = app.create_view_placement(&draft, entity.id()).unwrap();
    let placement_origin = app
        .owner_origin(
            app.runtime()
                .window_publications
                .borrow()
                .placement_owner(placement)
                .unwrap(),
        )
        .unwrap();
    let attempt = app.begin_view_render(&draft, placement).unwrap();
    let probe = TestSubscriptionProbe::new();
    let pending = test_window_subscription(&attempt, "unbound-source", 1, 1, &probe);
    let swap = unsafe {
        app.prepare_window_publication_with_subscriptions(
            &authority,
            draft,
            vec![attempt.seal()],
            vec![pending],
        )
        .unwrap()
        .publish_code_free_for_test()
    };
    let spawner = RetainedDriverSpawner::default();

    assert_eq!(
        swap.complete_with_spawner(&spawner),
        WindowSubscriptionActivationOutcome::RestartRequired
    );
    assert_eq!(
        app.window_publication_head(window).unwrap(),
        Some(publication)
    );
    assert_eq!(
        app.runtime().window_subscriptions.borrow().source_count(),
        0
    );
    assert!(probe.receivers.borrow().is_empty());
    assert_eq!(
        app.census()
            .count(placement_origin, CodeCarrierKind::ExternalRegistration),
        0
    );
    assert!(matches!(
        app.restart_reason(),
        Some(crate::restart::RuntimeRestartReason::UiPlacementWorkFailed)
    ));

    app.shutdown_ui_managed_window_scopes(&authority, &[window])
        .unwrap();
    assert!(matches!(
        app.scope_kind(window),
        Err(ScopeError::Stale { scope }) if scope == window
    ));
}

#[test]
fn discarded_candidate_never_activates_its_window_subscription_source() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    let entity = app.new_entity(0_u64).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let placement = app.create_view_placement(&draft, entity.id()).unwrap();
    let attempt = app.begin_view_render(&draft, placement).unwrap();
    let probe = TestSubscriptionProbe::new();
    let pending = test_window_subscription(&attempt, "workspace-events", 1, 1, &probe);
    let prepared = app
        .prepare_window_publication_with_subscriptions(
            &authority,
            draft,
            vec![attempt.seal()],
            vec![pending],
        )
        .unwrap();

    drop(prepared);

    assert_eq!(probe.activations.get(), 0);
    assert!(probe.receivers.borrow().is_empty());
    assert_eq!(app.window_publication_head(window).unwrap(), None);
}

#[test]
fn window_subscription_activates_only_after_commit_and_dispatches_through_current_head() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    let entity = app.new_entity(0_u64).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let placement = app.create_view_placement(&draft, entity.id()).unwrap();
    let attempt = app.begin_view_render(&draft, placement).unwrap();
    let probe = TestSubscriptionProbe::new();
    let pending = test_window_subscription(&attempt, "workspace-events", 1, 2, &probe);
    let swap = unsafe {
        app.prepare_window_publication_with_subscriptions(
            &authority,
            draft,
            vec![attempt.seal()],
            vec![pending],
        )
        .unwrap()
        .publish_code_free_for_test()
    };

    assert_eq!(probe.activations.get(), 0);
    let spawner = RetainedDriverSpawner::default();
    assert_eq!(
        swap.complete_with_spawner(&spawner),
        WindowSubscriptionActivationOutcome::Activated
    );
    assert_eq!(probe.activations.get(), 1);
    assert_eq!(spawner.poll_drivers(), vec![Poll::Pending]);

    let receiver = probe.receiver(0);
    assert!(receiver.submit(Arc::<[u8]>::from([3_u8])).is_ok());
    assert_eq!(app.drain_window_subscriptions(window).unwrap(), 1);
    assert_eq!(entity.read(&app, |value| *value).unwrap(), 6);
}

#[test]
fn window_source_wakes_its_exact_window_only_on_empty_to_ready() {
    let dispatcher = Arc::new(RecordingDispatcher::default());
    let mut app = Application::new_with_execution_ports(
        dispatcher.clone(),
        Arc::new(RetainedDriverSpawner::default()),
    );
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    let entity = app.new_entity(0_u64).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let placement = app.create_view_placement(&draft, entity.id()).unwrap();
    let attempt = app.begin_view_render(&draft, placement).unwrap();
    let probe = TestSubscriptionProbe::new();
    let pending = test_window_subscription(&attempt, "wake-target", 1, 1, &probe);
    let swap = unsafe {
        app.prepare_window_publication_with_subscriptions(
            &authority,
            draft,
            vec![attempt.seal()],
            vec![pending],
        )
        .unwrap()
        .publish_code_free_for_test()
    };
    let spawner = RetainedDriverSpawner::default();

    assert_eq!(
        swap.complete_with_spawner(&spawner),
        WindowSubscriptionActivationOutcome::Activated
    );
    assert!(dispatcher.wakes().is_empty());

    let receiver = probe.receiver(0);
    receiver.submit(Arc::<[u8]>::from([1_u8])).unwrap();
    receiver.submit(Arc::<[u8]>::from([2_u8])).unwrap();
    assert_eq!(dispatcher.wakes(), vec![Some(test_platform_window())]);
    assert_eq!(app.drain_window_subscriptions(window).unwrap(), 2);

    receiver.submit(Arc::<[u8]>::from([3_u8])).unwrap();
    assert_eq!(
        dispatcher.wakes(),
        vec![Some(test_platform_window()), Some(test_platform_window())]
    );
    assert_eq!(app.drain_window_subscriptions(window).unwrap(), 1);
    assert_eq!(entity.read(&app, |value| *value).unwrap(), 6);
}

#[test]
fn matching_window_subscription_reuses_source_and_routes_to_the_new_callback() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    let entity = app.new_entity(0_u64).unwrap();
    let probe = TestSubscriptionProbe::new();
    let spawner = RetainedDriverSpawner::default();

    let first_draft = app.begin_window_publication(&authority, window).unwrap();
    let placement = app
        .create_view_placement(&first_draft, entity.id())
        .unwrap();
    let first_attempt = app.begin_view_render(&first_draft, placement).unwrap();
    let first_pending = test_window_subscription(&first_attempt, "workspace-events", 1, 1, &probe);
    let first_swap = unsafe {
        app.prepare_window_publication_with_subscriptions(
            &authority,
            first_draft,
            vec![first_attempt.seal()],
            vec![first_pending],
        )
        .unwrap()
        .publish_code_free_for_test()
    };
    assert_eq!(
        first_swap.complete_with_spawner(&spawner),
        WindowSubscriptionActivationOutcome::Activated
    );
    let receiver = probe.receiver(0);

    let second_draft = app.begin_window_publication(&authority, window).unwrap();
    let second_attempt = app.begin_view_render(&second_draft, placement).unwrap();
    let second_pending =
        test_window_subscription(&second_attempt, "workspace-events", 1, 10, &probe);
    let second_swap = unsafe {
        app.prepare_window_publication_with_subscriptions(
            &authority,
            second_draft,
            vec![second_attempt.seal()],
            vec![second_pending],
        )
        .unwrap()
        .publish_code_free_for_test()
    };

    assert!(receiver.submit(Arc::<[u8]>::from([2_u8])).is_ok());
    assert_eq!(
        second_swap.complete_with_spawner(&spawner),
        WindowSubscriptionActivationOutcome::Activated
    );
    assert_eq!(app.drain_window_subscriptions(window).unwrap(), 1);
    assert_eq!(entity.read(&app, |value| *value).unwrap(), 20);
    assert_eq!(probe.activations.get(), 1);
    assert_eq!(probe.receivers.borrow().len(), 1);
    assert_eq!(spawner.poll_drivers(), vec![Poll::Pending]);
}

#[test]
fn placement_carry_forward_abort_then_commit_preserves_handler_source_and_attempt_identity() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    let preserved_entity = app.new_entity(0_u64).unwrap();
    let rebuilt_entity = app.new_entity(0_u64).unwrap();
    let probe = TestSubscriptionProbe::new();
    let spawner = RetainedDriverSpawner::default();
    let runtime = Rc::clone(app.runtime());

    let first_draft = app.begin_window_publication(&authority, window).unwrap();
    let first_publication = first_draft.id();
    let preserved_placement = app
        .create_view_placement(&first_draft, preserved_entity.id())
        .unwrap();
    let rebuilt_placement = app
        .create_view_placement(&first_draft, rebuilt_entity.id())
        .unwrap();
    let preserved_attempt = app
        .begin_view_render(&first_draft, preserved_placement)
        .unwrap();
    let preserved_attempt_id = preserved_attempt.id();
    let rebuilt_attempt = app
        .begin_view_render(&first_draft, rebuilt_placement)
        .unwrap();
    let rebuilt_attempt_id = rebuilt_attempt.id();
    let handler = first_draft
        .stateless_handler_from_view::<u32, u32>(&preserved_attempt, |_, value| value + 1)
        .bind(
            RETIREMENT_ORDER_HANDLER_KIND,
            HandlerCategory::Event,
            RETIREMENT_ORDER_HANDLER_PROTOCOL,
        );
    let subscription = test_window_subscription(&preserved_attempt, "carried-source", 1, 1, &probe);
    let first = app
        .prepare_window_publication_with_handlers_and_subscriptions(
            &authority,
            first_draft,
            vec![preserved_attempt.seal(), rebuilt_attempt.seal()],
            vec![handler],
            vec![subscription],
        )
        .unwrap();
    let first_binding = first.handler_bindings()[0].binding();
    let first = unsafe { first.publish_code_free_for_test() };
    assert_eq!(
        first.complete_with_spawner(&spawner),
        WindowSubscriptionActivationOutcome::Activated
    );
    assert_eq!(probe.activations.get(), 1);
    let receiver = probe.receiver(0);
    let first_sources = app
        .runtime()
        .window_publications
        .borrow()
        .publication_subscription_sources(first_publication)
        .unwrap();
    assert_eq!(first_sources.len(), 1);
    assert_eq!(
        app.runtime()
            .window_publications
            .borrow()
            .publication_placement_attempt_for_test(first_publication, preserved_placement)
            .unwrap(),
        preserved_attempt_id
    );
    assert_eq!(
        app.runtime()
            .window_publications
            .borrow()
            .publication_placement_attempt_for_test(first_publication, rebuilt_placement)
            .unwrap(),
        rebuilt_attempt_id
    );

    let invalidations =
        LifecycleWindowInvalidationBatch::for_test(first_publication, vec![rebuilt_placement]);
    let discarded_draft = app.begin_window_publication(&authority, window).unwrap();
    let discarded_publication = discarded_draft.id();
    let discarded_rebuilt_attempt = app
        .begin_view_render(&discarded_draft, rebuilt_placement)
        .unwrap();
    let discarded_rebuilt_attempt_id = discarded_rebuilt_attempt.id();
    let discarded_plan = app
        .plan_window_publication_placements(
            &authority,
            &discarded_draft,
            &invalidations,
            vec![preserved_placement],
            Vec::new(),
        )
        .unwrap();
    let discarded = app
        .prepare_window_publication_with_placement_plan(
            &authority,
            discarded_draft,
            vec![discarded_rebuilt_attempt.seal()],
            Vec::new(),
            Vec::new(),
            discarded_plan,
        )
        .unwrap();
    let discarded_binding = discarded
        .handler_binding_replacements()
        .iter()
        .copied()
        .find(|replacement| replacement.previous() == first_binding)
        .expect("the preserved View handler must receive one candidate binding")
        .replacement();
    assert_eq!(discarded_binding.handler_id(), first_binding.handler_id());
    assert_eq!(
        runtime
            .window_publications
            .borrow()
            .publication_subscription_sources(discarded_publication)
            .unwrap(),
        first_sources
    );
    assert_eq!(
        runtime
            .window_publications
            .borrow()
            .publication_placement_attempt_for_test(discarded_publication, preserved_placement)
            .unwrap(),
        preserved_attempt_id
    );
    assert_eq!(
        runtime
            .window_publications
            .borrow()
            .publication_placement_attempt_for_test(discarded_publication, rebuilt_placement)
            .unwrap(),
        discarded_rebuilt_attempt_id
    );
    assert_eq!(
        runtime
            .window_publications
            .borrow()
            .resolve_current_handler(first_binding, RETIREMENT_ORDER_HANDLER_KIND)
            .unwrap()
            .0,
        first_binding.handler_id()
    );
    assert!(matches!(
        runtime
            .window_publications
            .borrow()
            .resolve_current_handler(discarded_binding, RETIREMENT_ORDER_HANDLER_KIND),
        Err(WindowPublicationError::StaleHandlerBinding { .. })
    ));

    drop(discarded);

    assert_eq!(
        app.window_publication_head(window).unwrap(),
        Some(first_publication)
    );
    assert_eq!(probe.activations.get(), 1);
    assert_eq!(probe.unregisters.load(Ordering::SeqCst), 0);
    assert_eq!(
        app.runtime().window_subscriptions.borrow().source_count(),
        1
    );
    assert_eq!(
        app.invoke_window_typed_handler::<u32, u32>(
            first_binding,
            RETIREMENT_ORDER_HANDLER_KIND,
            7,
        )
        .unwrap(),
        8
    );
    assert!(matches!(
        app.invoke_window_typed_handler::<u32, u32>(
            discarded_binding,
            RETIREMENT_ORDER_HANDLER_KIND,
            7,
        ),
        Err(WindowPublicationError::StalePublication { publication })
            if publication == discarded_publication
    ));
    assert!(receiver.submit(Arc::<[u8]>::from([2_u8])).is_ok());
    assert_eq!(preserved_entity.read(&app, |value| *value).unwrap(), 0);

    let committed_draft = app.begin_window_publication(&authority, window).unwrap();
    let committed_publication = committed_draft.id();
    let committed_rebuilt_attempt = app
        .begin_view_render(&committed_draft, rebuilt_placement)
        .unwrap();
    let committed_rebuilt_attempt_id = committed_rebuilt_attempt.id();
    let committed_plan = app
        .plan_window_publication_placements(
            &authority,
            &committed_draft,
            &invalidations,
            vec![preserved_placement],
            Vec::new(),
        )
        .unwrap();
    let committed = app
        .prepare_window_publication_with_placement_plan(
            &authority,
            committed_draft,
            vec![committed_rebuilt_attempt.seal()],
            Vec::new(),
            Vec::new(),
            committed_plan,
        )
        .unwrap();
    let committed_binding = committed
        .handler_binding_replacements()
        .iter()
        .copied()
        .find(|replacement| replacement.previous() == first_binding)
        .expect("the preserved View handler must receive one committed binding")
        .replacement();
    assert_eq!(committed_binding.handler_id(), first_binding.handler_id());
    assert_eq!(
        runtime
            .window_publications
            .borrow()
            .publication_subscription_sources(committed_publication)
            .unwrap(),
        first_sources
    );
    let committed = unsafe { committed.publish_code_free_for_test() };

    assert_eq!(
        runtime.window_publications.borrow().head(window),
        Some(committed_publication)
    );
    assert!(matches!(
        runtime
            .window_publications
            .borrow()
            .resolve_current_handler(first_binding, RETIREMENT_ORDER_HANDLER_KIND),
        Err(WindowPublicationError::StalePublication { publication })
            if publication == first_publication
    ));
    assert_eq!(
        runtime
            .window_publications
            .borrow()
            .resolve_current_handler(committed_binding, RETIREMENT_ORDER_HANDLER_KIND)
            .unwrap()
            .0,
        committed_binding.handler_id()
    );
    assert_eq!(
        runtime
            .window_publications
            .borrow()
            .publication_placement_attempt_for_test(committed_publication, preserved_placement)
            .unwrap(),
        preserved_attempt_id
    );
    assert_eq!(
        runtime
            .window_publications
            .borrow()
            .publication_placement_attempt_for_test(committed_publication, rebuilt_placement)
            .unwrap(),
        committed_rebuilt_attempt_id
    );
    assert_eq!(probe.activations.get(), 1);
    assert_eq!(probe.unregisters.load(Ordering::SeqCst), 0);
    assert_eq!(runtime.window_subscriptions.borrow().source_count(), 1);
    assert_eq!(
        committed.complete_with_spawner(&spawner),
        WindowSubscriptionActivationOutcome::Activated
    );
    assert_eq!(probe.activations.get(), 1);
    assert!(matches!(
        app.invoke_window_typed_handler::<u32, u32>(
            first_binding,
            RETIREMENT_ORDER_HANDLER_KIND,
            9,
        ),
        Err(WindowPublicationError::StalePublication { publication })
            if publication == first_publication
    ));
    assert_eq!(
        app.invoke_window_typed_handler::<u32, u32>(
            committed_binding,
            RETIREMENT_ORDER_HANDLER_KIND,
            9,
        )
        .unwrap(),
        10
    );
    assert!(receiver.submit(Arc::<[u8]>::from([3_u8])).is_ok());
    assert_eq!(app.drain_window_subscriptions(window).unwrap(), 2);
    assert_eq!(preserved_entity.read(&app, |value| *value).unwrap(), 5);
    assert_eq!(app.restart_reason(), None);
}

#[test]
fn placement_carry_forward_rejects_overlapping_fresh_and_preserved_members() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    let preserved_entity = app.new_entity(()).unwrap();
    let rebuilt_entity = app.new_entity(()).unwrap();
    let spawner = RetainedDriverSpawner::default();

    let first_draft = app.begin_window_publication(&authority, window).unwrap();
    let first_publication = first_draft.id();
    let preserved_placement = app
        .create_view_placement(&first_draft, preserved_entity.id())
        .unwrap();
    let rebuilt_placement = app
        .create_view_placement(&first_draft, rebuilt_entity.id())
        .unwrap();
    let preserved_attempt = app
        .begin_view_render(&first_draft, preserved_placement)
        .unwrap();
    let rebuilt_attempt = app
        .begin_view_render(&first_draft, rebuilt_placement)
        .unwrap();
    let first = unsafe {
        app.prepare_window_publication(
            &authority,
            first_draft,
            vec![preserved_attempt.seal(), rebuilt_attempt.seal()],
        )
        .unwrap()
        .publish_code_free_for_test()
    };
    assert_eq!(
        first.complete_with_spawner(&spawner),
        WindowSubscriptionActivationOutcome::Activated
    );

    let invalidations =
        LifecycleWindowInvalidationBatch::for_test(first_publication, vec![rebuilt_placement]);
    let candidate = app.begin_window_publication(&authority, window).unwrap();
    let candidate_publication = candidate.id();
    let candidate_attempt = app
        .begin_view_render(&candidate, rebuilt_placement)
        .unwrap();
    let plan = app
        .plan_window_publication_placements(
            &authority,
            &candidate,
            &invalidations,
            vec![preserved_placement, rebuilt_placement],
            Vec::new(),
        )
        .unwrap();
    let error = match app.prepare_window_publication_with_placement_plan(
        &authority,
        candidate,
        vec![candidate_attempt.seal()],
        Vec::new(),
        Vec::new(),
        plan,
    ) {
        Ok(_) => {
            panic!("an exact placement plan must reject overlapping fresh and preserved members")
        }
        Err(error) => error,
    };

    assert!(matches!(
        error,
        WindowPublicationError::PlacementPlanMismatch { publication }
            if publication == candidate_publication
    ));
    assert_eq!(
        app.window_publication_head(window).unwrap(),
        Some(first_publication)
    );
    assert!(
        !app.runtime()
            .window_publications
            .borrow()
            .contains_publication(candidate_publication)
    );
    assert_eq!(app.restart_reason(), None);
}

#[test]
fn reused_source_cleans_unused_activator_only_after_commit_and_reports_reaper_failure() {
    struct PanickingActivatorOwner(Rc<Cell<usize>>);

    impl Drop for PanickingActivatorOwner {
        fn drop(&mut self) {
            self.0.set(self.0.get() + 1);
            panic!("unused source activator owner drop panic");
        }
    }

    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    let entity = app.new_entity(0_u64).unwrap();
    let probe = TestSubscriptionProbe::new();
    let spawner = RetainedDriverSpawner::default();

    let first_draft = app.begin_window_publication(&authority, window).unwrap();
    let placement = app
        .create_view_placement(&first_draft, entity.id())
        .unwrap();
    let first_attempt = app.begin_view_render(&first_draft, placement).unwrap();
    let first_pending = test_window_subscription(&first_attempt, "retained-reuse", 1, 1, &probe);
    let first = unsafe {
        app.prepare_window_publication_with_subscriptions(
            &authority,
            first_draft,
            vec![first_attempt.seal()],
            vec![first_pending],
        )
        .unwrap()
        .publish_code_free_for_test()
    };
    assert_eq!(
        first.complete_with_spawner(&spawner),
        WindowSubscriptionActivationOutcome::Activated
    );

    let drops = Rc::new(Cell::new(0));
    let captured = app
        .new_entity(PanickingActivatorOwner(Rc::clone(&drops)))
        .unwrap();
    let captured_origin = app.entity_origin(captured.id()).unwrap();
    let second_draft = app.begin_window_publication(&authority, window).unwrap();
    let publication = second_draft.id();
    let second_attempt = app.begin_view_render(&second_draft, placement).unwrap();
    let descriptor = SourceDescriptor::new(
        TEST_SUBSCRIPTION_SOURCE,
        1,
        SourceDriverKind::Send,
        Arc::<[u8]>::from([1_u8]),
    );
    let second_pending = second_attempt.window_subscription(
        WindowSubscriptionKey::new("retained-reuse"),
        descriptor,
        move |_activation| {
            let _ = &captured;
            panic!("a reused source must not run its replacement activator");
        },
        |_value: &mut u64, _payload, _cx| Ok(()),
    );
    let runtime = Rc::clone(app.runtime());
    let second = unsafe {
        app.prepare_window_publication_with_subscriptions(
            &authority,
            second_draft,
            vec![second_attempt.seal()],
            vec![second_pending],
        )
        .unwrap()
        .publish_code_free_for_test()
    };

    assert_eq!(drops.get(), 0);
    assert!(runtime.require_user_dispatch_open().is_ok());
    assert_eq!(
        runtime.window_publications.borrow().head(window),
        Some(publication)
    );
    assert_eq!(
        runtime
            .window_subscriptions
            .borrow()
            .retained_reuse_activator_count(publication),
        1
    );

    assert_eq!(
        second.complete_with_spawner(&spawner),
        WindowSubscriptionActivationOutcome::RestartRequired
    );
    assert_eq!(drops.get(), 1);
    assert_eq!(
        runtime
            .window_subscriptions
            .borrow()
            .retained_reuse_activator_count(publication),
        0
    );
    assert_eq!(
        app.window_publication_head(window).unwrap(),
        Some(publication)
    );
    assert!(matches!(
        app.restart_reason(),
        Some(crate::restart::RuntimeRestartReason::AsyncWorkAccounting { owner })
            if owner == captured_origin.owner()
    ));
}

#[test]
fn changed_window_subscription_retires_before_new_source_activation() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    let entity = app.new_entity(0_u64).unwrap();
    let probe = TestSubscriptionProbe::new();
    let spawner = RetainedDriverSpawner::default();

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
    let first_attempt = app.begin_view_render(&first_draft, placement).unwrap();
    let first_pending = test_window_subscription(&first_attempt, "workspace-events", 1, 1, &probe);
    let first_swap = unsafe {
        app.prepare_window_publication_with_subscriptions(
            &authority,
            first_draft,
            vec![first_attempt.seal()],
            vec![first_pending],
        )
        .unwrap()
        .publish_code_free_for_test()
    };
    assert_eq!(
        first_swap.complete_with_spawner(&spawner),
        WindowSubscriptionActivationOutcome::Activated
    );
    let old_receiver = probe.receiver(0);

    let second_draft = app.begin_window_publication(&authority, window).unwrap();
    let second_attempt = app.begin_view_render(&second_draft, placement).unwrap();
    let second_pending =
        test_window_subscription_with_schema(&second_attempt, "workspace-events", 2, 1, 10, &probe);
    let second_swap = unsafe {
        app.prepare_window_publication_with_subscriptions(
            &authority,
            second_draft,
            vec![second_attempt.seal()],
            vec![second_pending],
        )
        .unwrap()
        .publish_code_free_for_test()
    };

    let payload = Arc::<[u8]>::from([9_u8]);
    let error = old_receiver.submit(payload.clone()).unwrap_err();
    assert_eq!(error.kind(), SourceSubmitErrorKind::Closed);
    assert!(Arc::ptr_eq(&error.into_payload(), &payload));
    assert_eq!(probe.unregisters.load(Ordering::SeqCst), 0);
    assert_eq!(
        second_swap.complete_with_spawner(&spawner),
        WindowSubscriptionActivationOutcome::Activated
    );
    assert_eq!(
        app.runtime()
            .window_subscriptions
            .borrow()
            .ready_source_count(window),
        0,
        "retiring a queued source must remove its ready ID before any drain"
    );
    assert_eq!(app.drain_window_subscriptions(window).unwrap(), 0);
    assert_eq!(
        app.runtime()
            .window_subscriptions
            .borrow()
            .drain_source_visits(),
        0,
        "retiring a queued source must remove its ready-index entry"
    );
    assert_eq!(entity.read(&app, |value| *value).unwrap(), 0);
    assert_eq!(probe.activations.get(), 2);
    assert_eq!(spawner.poll_drivers(), vec![Poll::Ready(()), Poll::Pending]);
    assert_eq!(probe.unregisters.load(Ordering::SeqCst), 1);
    let _ = app.poll_async_work();
    assert_eq!(
        app.runtime().window_subscriptions.borrow().source_count(),
        1
    );
    assert_eq!(
        app.census()
            .count(placement_origin, CodeCarrierKind::ExternalRegistration),
        1
    );

    let replacement_receiver = probe.receiver(1);
    assert!(
        replacement_receiver
            .submit(Arc::<[u8]>::from([2_u8]))
            .is_ok()
    );
    assert_eq!(app.drain_window_subscriptions(window).unwrap(), 1);
    assert_eq!(
        app.runtime()
            .window_subscriptions
            .borrow()
            .drain_source_visits(),
        1
    );
    assert_eq!(entity.read(&app, |value| *value).unwrap(), 20);
}

#[test]
fn duplicate_window_subscription_key_fails_prepare_without_activation() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    let entity = app.new_entity(0_u64).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let placement = app.create_view_placement(&draft, entity.id()).unwrap();
    let attempt = app.begin_view_render(&draft, placement).unwrap();
    let probe = TestSubscriptionProbe::new();
    let first = test_window_subscription(&attempt, "duplicate", 1, 1, &probe);
    let second = test_window_subscription(&attempt, "duplicate", 1, 2, &probe);

    assert!(matches!(
        app.prepare_window_publication_with_subscriptions(
            &authority,
            draft,
            vec![attempt.seal()],
            vec![first, second],
        ),
        Err(WindowPublicationError::DuplicateWindowSubscriptionKey {
            placement: duplicate_placement,
            ..
        }) if duplicate_placement == placement
    ));
    assert_eq!(probe.activations.get(), 0);
    assert!(probe.receivers.borrow().is_empty());
    assert_eq!(app.window_publication_head(window).unwrap(), None);
}

#[test]
fn reversed_equal_subscription_keys_on_distinct_placements_keep_exact_callbacks() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    let entity = app.new_entity(0_u64).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let first_placement = app.create_view_placement(&draft, entity.id()).unwrap();
    let second_placement = app.create_view_placement(&draft, entity.id()).unwrap();
    let first_attempt = app.begin_view_render(&draft, first_placement).unwrap();
    let second_attempt = app.begin_view_render(&draft, second_placement).unwrap();
    let probe = TestSubscriptionProbe::new();
    let first = test_window_subscription(&first_attempt, "shared-key", 1, 1, &probe);
    let second = test_window_subscription(&second_attempt, "shared-key", 1, 10, &probe);
    let swap = unsafe {
        app.prepare_window_publication_with_subscriptions(
            &authority,
            draft,
            vec![first_attempt.seal(), second_attempt.seal()],
            vec![second, first],
        )
        .unwrap()
        .publish_code_free_for_test()
    };
    let spawner = RetainedDriverSpawner::default();

    assert_eq!(
        swap.complete_with_spawner(&spawner),
        WindowSubscriptionActivationOutcome::Activated
    );
    assert_eq!(probe.activations.get(), 2);
    let first_receiver = probe.receiver(0);
    let second_receiver = probe.receiver(1);
    first_receiver.submit(Arc::<[u8]>::from([2_u8])).unwrap();
    second_receiver.submit(Arc::<[u8]>::from([3_u8])).unwrap();
    assert_eq!(app.drain_window_subscriptions(window).unwrap(), 2);
    assert_eq!(entity.read(&app, |value| *value).unwrap(), 32);
}

#[test]
fn subscription_activation_uses_stable_placement_then_key_order() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    let entity = app.new_entity(0_u64).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let first_placement = app.create_view_placement(&draft, entity.id()).unwrap();
    let second_placement = app.create_view_placement(&draft, entity.id()).unwrap();
    let first_attempt = app.begin_view_render(&draft, first_placement).unwrap();
    let second_attempt = app.begin_view_render(&draft, second_placement).unwrap();
    let probe = TestSubscriptionProbe::new();
    let first_z = test_window_subscription(&first_attempt, "first-z", 1, 1, &probe);
    let first_a = test_window_subscription(&first_attempt, "first-a", 2, 1, &probe);
    let second_a = test_window_subscription(&second_attempt, "second-a", 3, 1, &probe);
    let swap = unsafe {
        app.prepare_window_publication_with_subscriptions(
            &authority,
            draft,
            vec![second_attempt.seal(), first_attempt.seal()],
            vec![second_a, first_z, first_a],
        )
        .unwrap()
        .publish_code_free_for_test()
    };

    assert_eq!(
        swap.complete_with_spawner(&RetainedDriverSpawner::default()),
        WindowSubscriptionActivationOutcome::Activated
    );
    assert_eq!(
        probe.activation_order.borrow().as_slice(),
        ["first-a", "first-z", "second-a"]
    );
}

#[test]
fn removing_one_window_subscription_retires_only_that_source() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    let entity = app.new_entity(0_u64).unwrap();
    let probe = TestSubscriptionProbe::new();
    let spawner = RetainedDriverSpawner::default();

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
    let first_attempt = app.begin_view_render(&first_draft, placement).unwrap();
    let keep = test_window_subscription(&first_attempt, "keep", 1, 1, &probe);
    let remove = test_window_subscription(&first_attempt, "remove", 1, 100, &probe);
    let first_swap = unsafe {
        app.prepare_window_publication_with_subscriptions(
            &authority,
            first_draft,
            vec![first_attempt.seal()],
            vec![keep, remove],
        )
        .unwrap()
        .publish_code_free_for_test()
    };
    assert_eq!(
        first_swap.complete_with_spawner(&spawner),
        WindowSubscriptionActivationOutcome::Activated
    );
    let keep_receiver = probe.receiver(0);
    let removed_receiver = probe.receiver(1);

    let second_draft = app.begin_window_publication(&authority, window).unwrap();
    let second_attempt = app.begin_view_render(&second_draft, placement).unwrap();
    let keep = test_window_subscription(&second_attempt, "keep", 1, 10, &probe);
    let second_swap = unsafe {
        app.prepare_window_publication_with_subscriptions(
            &authority,
            second_draft,
            vec![second_attempt.seal()],
            vec![keep],
        )
        .unwrap()
        .publish_code_free_for_test()
    };

    let payload = Arc::<[u8]>::from([1_u8]);
    let error = removed_receiver.submit(payload.clone()).unwrap_err();
    assert_eq!(error.kind(), SourceSubmitErrorKind::Closed);
    assert!(Arc::ptr_eq(&error.into_payload(), &payload));
    assert!(keep_receiver.submit(Arc::<[u8]>::from([2_u8])).is_ok());

    assert_eq!(
        second_swap.complete_with_spawner(&spawner),
        WindowSubscriptionActivationOutcome::Activated
    );
    assert_eq!(app.drain_window_subscriptions(window).unwrap(), 1);
    assert_eq!(entity.read(&app, |value| *value).unwrap(), 20);
    assert_eq!(probe.activations.get(), 2);
    assert_eq!(spawner.poll_drivers(), vec![Poll::Pending, Poll::Ready(())]);
    assert_eq!(probe.unregisters.load(Ordering::SeqCst), 1);
    let _ = app.poll_async_work();
    assert_eq!(
        app.runtime().window_subscriptions.borrow().source_count(),
        1
    );
    assert_eq!(
        app.census()
            .count(placement_origin, CodeCarrierKind::ExternalRegistration),
        1
    );
    assert_eq!(app.owner_state(placement_owner).unwrap(), OwnerState::Open);
}

#[test]
fn final_entity_release_reaps_active_window_source_before_publication_replacement() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    let removed_entity = app.new_entity(0_u64).unwrap();
    let sibling_entity = app.new_entity(0_u64).unwrap();
    let probe = TestSubscriptionProbe::new();
    let spawner = RetainedDriverSpawner::default();

    let draft = app.begin_window_publication(&authority, window).unwrap();
    let removed_placement = app
        .create_view_placement(&draft, removed_entity.id())
        .unwrap();
    let sibling_placement = app
        .create_view_placement(&draft, sibling_entity.id())
        .unwrap();
    let removed_owner = app
        .runtime()
        .window_publications
        .borrow()
        .placement_owner(removed_placement)
        .unwrap();
    let sibling_owner = app
        .runtime()
        .window_publications
        .borrow()
        .placement_owner(sibling_placement)
        .unwrap();
    let removed_origin = app.owner_origin(removed_owner).unwrap();
    let sibling_origin = app.owner_origin(sibling_owner).unwrap();
    let removed_attempt = app.begin_view_render(&draft, removed_placement).unwrap();
    let sibling_attempt = app.begin_view_render(&draft, sibling_placement).unwrap();
    let removed = test_window_subscription(&removed_attempt, "entity-release", 1, 1, &probe);
    let sibling = test_window_subscription(&sibling_attempt, "sibling", 1, 10, &probe);
    let swap = unsafe {
        app.prepare_window_publication_with_subscriptions(
            &authority,
            draft,
            vec![removed_attempt.seal(), sibling_attempt.seal()],
            vec![removed, sibling],
        )
        .unwrap()
        .publish_code_free_for_test()
    };
    assert_eq!(
        swap.complete_with_spawner(&spawner),
        WindowSubscriptionActivationOutcome::Activated
    );
    let removed_receiver = probe.receiver(0);
    let sibling_receiver = probe.receiver(1);

    drop(removed_entity);

    assert_eq!(app.owner_state(removed_owner).unwrap(), OwnerState::Closing);
    assert_eq!(app.owner_state(sibling_owner).unwrap(), OwnerState::Open);
    assert_eq!(spawner.poll_drivers(), vec![Poll::Ready(()), Poll::Pending]);
    assert_eq!(probe.unregisters.load(Ordering::SeqCst), 1);
    assert!(app.poll_async_work().made_progress());
    assert_eq!(
        app.runtime().window_subscriptions.borrow().source_count(),
        1
    );
    assert_eq!(
        app.census()
            .count(removed_origin, CodeCarrierKind::ExternalRegistration),
        0
    );
    assert_eq!(
        app.census()
            .count(sibling_origin, CodeCarrierKind::ExternalRegistration),
        1
    );
    let payload = Arc::<[u8]>::from([1_u8]);
    let error = removed_receiver.submit(payload.clone()).unwrap_err();
    assert_eq!(error.kind(), SourceSubmitErrorKind::Closed);
    assert!(Arc::ptr_eq(&error.into_payload(), &payload));
    sibling_receiver.submit(Arc::<[u8]>::from([3_u8])).unwrap();
    assert_eq!(app.drain_window_subscriptions(window).unwrap(), 1);
    assert_eq!(sibling_entity.read(&app, |value| *value).unwrap(), 30);

    let replacement = app.begin_window_publication(&authority, window).unwrap();
    let replacement = unsafe {
        app.prepare_window_publication_with_subscriptions(
            &authority,
            replacement,
            Vec::new(),
            Vec::new(),
        )
        .unwrap()
        .publish_code_free_for_test()
    };
    assert_eq!(
        replacement.complete_with_spawner(&spawner),
        WindowSubscriptionActivationOutcome::Activated
    );
    assert_eq!(spawner.poll_drivers(), vec![Poll::Ready(())]);
    assert_eq!(probe.unregisters.load(Ordering::SeqCst), 2);
    assert!(app.poll_async_work().made_progress());
    assert_eq!(
        app.runtime().window_subscriptions.borrow().source_count(),
        0
    );
    app.shutdown_ui_managed_window_scopes(&authority, &[window])
        .unwrap();
    assert!(matches!(
        app.scope_kind(window),
        Err(ScopeError::Stale { scope }) if scope == window
    ));
}

#[test]
fn activation_reservation_failure_keeps_committed_head_and_requests_restart() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    let entity = app.new_entity(0_u64).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let publication = draft.id();
    let placement = app.create_view_placement(&draft, entity.id()).unwrap();
    let attempt = app.begin_view_render(&draft, placement).unwrap();
    let probe = TestSubscriptionProbe::new();
    let pending = test_window_subscription(&attempt, "workspace-events", 1, 1, &probe);
    let swap = unsafe {
        app.prepare_window_publication_with_subscriptions(
            &authority,
            draft,
            vec![attempt.seal()],
            vec![pending],
        )
        .unwrap()
        .publish_code_free_for_test()
    };

    assert_eq!(
        swap.complete_with_spawner(&RejectingReservationSpawner),
        WindowSubscriptionActivationOutcome::RestartRequired
    );
    assert_eq!(
        app.window_publication_head(window).unwrap(),
        Some(publication)
    );
    assert_eq!(probe.activations.get(), 0);
    assert!(probe.receivers.borrow().is_empty());
    assert!(matches!(
        app.restart_reason(),
        Some(crate::restart::RuntimeRestartReason::UiPlacementWorkFailed)
    ));
}

#[test]
fn synchronously_dropped_window_driver_retains_restart_blocker_without_receiver_leakage() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    let entity = app.new_entity(0_u64).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let placement = app.create_view_placement(&draft, entity.id()).unwrap();
    let attempt = app.begin_view_render(&draft, placement).unwrap();
    let probe = TestSubscriptionProbe::new();
    let pending = test_window_subscription(&attempt, "dropped-driver", 1, 1, &probe);
    let swap = unsafe {
        app.prepare_window_publication_with_subscriptions(
            &authority,
            draft,
            vec![attempt.seal()],
            vec![pending],
        )
        .unwrap()
        .publish_code_free_for_test()
    };

    assert_eq!(
        swap.complete_with_spawner(&DroppingReservationSpawner),
        WindowSubscriptionActivationOutcome::RestartRequired
    );
    assert!(probe.receivers.borrow().is_empty());
    assert_eq!(probe.unregisters.load(Ordering::SeqCst), 0);
    assert!(matches!(
        app.restart_reason(),
        Some(crate::restart::RuntimeRestartReason::UiPlacementWorkFailed)
    ));

    let _ = app.poll_async_work();
    assert_eq!(
        app.runtime().window_subscriptions.borrow().source_count(),
        1
    );
}

#[test]
fn partial_activation_reservation_failure_abandons_permits_without_activating_any_source() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    let entity = app.new_entity(0_u64).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let publication = draft.id();
    let placement = app.create_view_placement(&draft, entity.id()).unwrap();
    let attempt = app.begin_view_render(&draft, placement).unwrap();
    let probe = TestSubscriptionProbe::new();
    let first = test_window_subscription(&attempt, "first", 1, 1, &probe);
    let second = test_window_subscription(&attempt, "second", 1, 1, &probe);
    let swap = unsafe {
        app.prepare_window_publication_with_subscriptions(
            &authority,
            draft,
            vec![attempt.seal()],
            vec![first, second],
        )
        .unwrap()
        .publish_code_free_for_test()
    };
    let spawner = PartiallyRejectingReservationSpawner::default();

    assert_eq!(
        swap.complete_with_spawner(&spawner),
        WindowSubscriptionActivationOutcome::RestartRequired
    );
    assert_eq!(spawner.reserve_calls.load(Ordering::SeqCst), 2);
    assert_eq!(spawner.abandoned.load(Ordering::SeqCst), 1);
    assert_eq!(probe.activations.get(), 0);
    assert!(probe.receivers.borrow().is_empty());
    assert_eq!(
        app.runtime().window_subscriptions.borrow().source_count(),
        0
    );
    assert_eq!(
        app.window_publication_head(window).unwrap(),
        Some(publication)
    );
    assert!(matches!(
        app.restart_reason(),
        Some(crate::restart::RuntimeRestartReason::UiPlacementWorkFailed)
    ));
}

#[test]
fn mixed_driver_reservation_failure_abandons_send_before_any_source_activation() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    let entity = app.new_entity(0_u64).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let publication = draft.id();
    let placement = app.create_view_placement(&draft, entity.id()).unwrap();
    let attempt = app.begin_view_render(&draft, placement).unwrap();
    let activations = Rc::new(Cell::new(0_usize));

    let send_activations = activations.clone();
    let send_descriptor = SourceDescriptor::new(
        TEST_SUBSCRIPTION_SOURCE,
        1,
        SourceDriverKind::Send,
        Arc::<[u8]>::from([1_u8]),
    );
    let send = attempt.window_subscription(
        WindowSubscriptionKey::new("a-send"),
        send_descriptor,
        move |_activation| {
            send_activations.set(send_activations.get() + 1);
            panic!("a rejected reservation batch must not activate its send source")
        },
        |_value: &mut u64, _payload, _cx| Ok(()),
    );

    let local_activations = activations.clone();
    let local_descriptor = SourceDescriptor::new(
        TEST_SUBSCRIPTION_SOURCE,
        1,
        SourceDriverKind::Local,
        Arc::<[u8]>::from([2_u8]),
    );
    let local = attempt.window_subscription(
        WindowSubscriptionKey::new("b-local"),
        local_descriptor,
        move |_activation| {
            local_activations.set(local_activations.get() + 1);
            panic!("a rejected reservation batch must not activate its local source")
        },
        |_value: &mut u64, _payload, _cx| Ok(()),
    );
    let swap = unsafe {
        app.prepare_window_publication_with_subscriptions(
            &authority,
            draft,
            vec![attempt.seal()],
            vec![send, local],
        )
        .unwrap()
        .publish_code_free_for_test()
    };
    let spawner = SendThenRejectLocalReservationSpawner::default();

    assert_eq!(
        swap.complete_with_spawner(&spawner),
        WindowSubscriptionActivationOutcome::RestartRequired
    );
    assert_eq!(spawner.send_reserve_calls.load(Ordering::SeqCst), 1);
    assert_eq!(spawner.local_reserve_calls.load(Ordering::SeqCst), 1);
    assert_eq!(spawner.abandoned_send.load(Ordering::SeqCst), 1);
    assert_eq!(activations.get(), 0);
    assert_eq!(
        app.runtime().window_subscriptions.borrow().source_count(),
        0
    );
    assert_eq!(
        app.window_publication_head(window).unwrap(),
        Some(publication)
    );
    assert!(matches!(
        app.restart_reason(),
        Some(crate::restart::RuntimeRestartReason::UiPlacementWorkFailed)
    ));
}

#[test]
fn source_activation_error_keeps_committed_head_failed_and_is_not_retried() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    let entity = app.new_entity(0_u64).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let publication = draft.id();
    let placement = app.create_view_placement(&draft, entity.id()).unwrap();
    let attempt = app.begin_view_render(&draft, placement).unwrap();
    let activations = Rc::new(Cell::new(0));
    let observed_activations = activations.clone();
    let descriptor = SourceDescriptor::new(
        TEST_SUBSCRIPTION_SOURCE,
        1,
        SourceDriverKind::Send,
        Arc::<[u8]>::from([7_u8]),
    );
    let pending = attempt.window_subscription(
        WindowSubscriptionKey::new("failing-source"),
        descriptor,
        move |_activation| {
            observed_activations.set(observed_activations.get() + 1);
            Err(SourceActivationError::new("source unavailable"))
        },
        |_value: &mut u64, _payload, _cx| Ok(()),
    );
    let swap = unsafe {
        app.prepare_window_publication_with_subscriptions(
            &authority,
            draft,
            vec![attempt.seal()],
            vec![pending],
        )
        .unwrap()
        .publish_code_free_for_test()
    };
    let spawner = RetainedDriverSpawner::default();

    assert_eq!(
        swap.complete_with_spawner(&spawner),
        WindowSubscriptionActivationOutcome::RestartRequired
    );
    assert_eq!(activations.get(), 1);
    let diagnostics = app.source_failure_diagnostics();
    assert_eq!(diagnostics.live().len(), 1);
    assert!(diagnostics.recent().is_empty());
    let diagnostic = &diagnostics.live()[0];
    assert_eq!(diagnostic.failure().phase(), SourceFailurePhase::Activation);
    assert_eq!(diagnostic.failure().message(), "source unavailable");
    assert_eq!(diagnostic.descriptor().kind(), TEST_SUBSCRIPTION_SOURCE);
    assert_eq!(diagnostic.descriptor().canonical_config_len(), 1);
    assert!(matches!(
        diagnostic.target(),
        SourceFailureTarget::Window {
            window: target_window,
            placement: target_placement,
            key,
        } if *target_window == window
            && *target_placement == placement
            && key.as_ref() == "failing-source"
    ));
    assert_eq!(
        app.window_publication_head(window).unwrap(),
        Some(publication)
    );
    assert!(matches!(
        app.restart_reason(),
        Some(crate::restart::RuntimeRestartReason::UiPlacementWorkFailed)
    ));
}

#[test]
fn dropping_activated_window_source_before_finish_cancels_and_acknowledges_it() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    let entity = app.new_entity(0_u64).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let placement = app.create_view_placement(&draft, entity.id()).unwrap();
    let attempt = app.begin_view_render(&draft, placement).unwrap();
    let receivers = Rc::new(RefCell::new(Vec::new()));
    let captured_receivers = receivers.clone();
    let unregisters = Arc::new(AtomicUsize::new(0));
    let captured_unregisters = unregisters.clone();
    let descriptor = SourceDescriptor::new(
        TEST_SUBSCRIPTION_SOURCE,
        1,
        SourceDriverKind::Send,
        Arc::<[u8]>::from([9_u8]),
    );
    let pending = attempt.window_subscription(
        WindowSubscriptionKey::new("unfinished-install"),
        descriptor,
        move |activation| {
            let activated = activation.into_send()?.submit_unregister(move || {
                let unregisters = captured_unregisters.clone();
                async move {
                    unregisters.fetch_add(1, Ordering::SeqCst);
                    Ok(())
                }
            })?;
            captured_receivers.borrow_mut().push(activated.receiver());
            drop(activated);
            Err(SourceActivationError::new(
                "external installation failed after driver submission",
            ))
        },
        |_value: &mut u64, _payload, _cx| Ok(()),
    );
    let swap = unsafe {
        app.prepare_window_publication_with_subscriptions(
            &authority,
            draft,
            vec![attempt.seal()],
            vec![pending],
        )
        .unwrap()
        .publish_code_free_for_test()
    };
    let spawner = RetainedDriverSpawner::default();

    assert_eq!(
        swap.complete_with_spawner(&spawner),
        WindowSubscriptionActivationOutcome::RestartRequired
    );
    let receiver = receivers.borrow()[0].clone();
    let payload = Arc::<[u8]>::from([1_u8]);
    let error = receiver.submit(payload.clone()).unwrap_err();
    assert_eq!(error.kind(), SourceSubmitErrorKind::Closed);
    assert!(Arc::ptr_eq(&error.into_payload(), &payload));
    assert_eq!(spawner.poll_drivers(), vec![Poll::Ready(())]);
    assert_eq!(unregisters.load(Ordering::SeqCst), 1);

    let _ = app.poll_async_work();
    assert_eq!(
        app.runtime().window_subscriptions.borrow().source_count(),
        0
    );
}

#[test]
fn decode_failure_retires_only_the_exact_window_source_and_next_publication_rebuilds_it() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    let entity = app.new_entity(0_u64).unwrap();
    let probe = TestSubscriptionProbe::new();
    let spawner = RetainedDriverSpawner::default();

    let first_draft = app.begin_window_publication(&authority, window).unwrap();
    let placement = app
        .create_view_placement(&first_draft, entity.id())
        .unwrap();
    let first_attempt = app.begin_view_render(&first_draft, placement).unwrap();
    let activations = probe.activations.clone();
    let activation_order = probe.activation_order.clone();
    let receivers = probe.receivers.clone();
    let unregisters = probe.unregisters.clone();
    let descriptor = SourceDescriptor::new(
        TEST_SUBSCRIPTION_SOURCE,
        1,
        SourceDriverKind::Send,
        Arc::<[u8]>::from([1_u8]),
    );
    let failing = first_attempt.window_subscription(
        WindowSubscriptionKey::new("a-decode-failure"),
        descriptor,
        move |activation| {
            let activated = activation.into_send()?.submit_unregister(move || {
                let unregisters = unregisters.clone();
                async move {
                    unregisters.fetch_add(1, Ordering::SeqCst);
                    Ok(())
                }
            })?;
            receivers.borrow_mut().push(activated.receiver());
            activation_order.borrow_mut().push("a-decode-failure");
            activations.set(activations.get() + 1);
            Ok(activated.finish())
        },
        |_value: &mut u64, _payload, _cx| Err(SourceDecodeError::new("malformed test payload")),
    );
    let sibling = test_window_subscription(&first_attempt, "b-sibling", 2, 1, &probe);
    let first_swap = unsafe {
        app.prepare_window_publication_with_subscriptions(
            &authority,
            first_draft,
            vec![first_attempt.seal()],
            vec![sibling, failing],
        )
        .unwrap()
        .publish_code_free_for_test()
    };
    assert_eq!(
        first_swap.complete_with_spawner(&spawner),
        WindowSubscriptionActivationOutcome::Activated
    );

    let failed_receiver = probe.receiver(0);
    let sibling_receiver = probe.receiver(1);
    failed_receiver.submit(Arc::<[u8]>::from([1_u8])).unwrap();
    sibling_receiver.submit(Arc::<[u8]>::from([2_u8])).unwrap();
    assert_eq!(app.drain_window_subscriptions(window).unwrap(), 2);
    assert_eq!(entity.read(&app, |value| *value).unwrap(), 2);
    assert_eq!(app.restart_reason(), None);
    let diagnostics = app.source_failure_diagnostics();
    assert_eq!(diagnostics.live().len(), 1);
    assert_eq!(
        diagnostics.live()[0].failure().phase(),
        SourceFailurePhase::Decode
    );
    assert_eq!(
        diagnostics.live()[0].failure().message(),
        "malformed test payload"
    );

    let rejected = Arc::<[u8]>::from([3_u8]);
    let error = failed_receiver.submit(rejected.clone()).unwrap_err();
    assert_eq!(error.kind(), SourceSubmitErrorKind::Closed);
    assert!(Arc::ptr_eq(&error.into_payload(), &rejected));
    sibling_receiver.submit(Arc::<[u8]>::from([3_u8])).unwrap();
    assert_eq!(app.drain_window_subscriptions(window).unwrap(), 1);
    assert_eq!(entity.read(&app, |value| *value).unwrap(), 5);
    assert_eq!(spawner.poll_drivers(), vec![Poll::Ready(()), Poll::Pending]);
    let _ = app.poll_async_work();
    assert_eq!(probe.unregisters.load(Ordering::SeqCst), 1);
    let diagnostics = app.source_failure_diagnostics();
    assert!(diagnostics.live().is_empty());
    assert_eq!(diagnostics.recent().len(), 1);
    assert_eq!(
        diagnostics.recent()[0].failure().phase(),
        SourceFailurePhase::Decode
    );
    assert_eq!(
        app.runtime().window_subscriptions.borrow().source_count(),
        1
    );

    let second_draft = app.begin_window_publication(&authority, window).unwrap();
    let second_attempt = app.begin_view_render(&second_draft, placement).unwrap();
    let rebuilt = test_window_subscription(&second_attempt, "a-decode-failure", 1, 10, &probe);
    let reused = test_window_subscription(&second_attempt, "b-sibling", 2, 100, &probe);
    let second_swap = unsafe {
        app.prepare_window_publication_with_subscriptions(
            &authority,
            second_draft,
            vec![second_attempt.seal()],
            vec![reused, rebuilt],
        )
        .unwrap()
        .publish_code_free_for_test()
    };
    assert_eq!(
        second_swap.complete_with_spawner(&spawner),
        WindowSubscriptionActivationOutcome::Activated
    );
    assert_eq!(probe.activations.get(), 3);
    assert_eq!(probe.receivers.borrow().len(), 3);

    probe.receiver(2).submit(Arc::<[u8]>::from([1_u8])).unwrap();
    sibling_receiver.submit(Arc::<[u8]>::from([1_u8])).unwrap();
    assert_eq!(app.drain_window_subscriptions(window).unwrap(), 2);
    assert_eq!(entity.read(&app, |value| *value).unwrap(), 115);
    assert_eq!(app.restart_reason(), None);
}

#[test]
fn middle_activation_failure_aborts_the_unstarted_batch_tail() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    let entity = app.new_entity(0_u64).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let publication = draft.id();
    let placement = app.create_view_placement(&draft, entity.id()).unwrap();
    let attempt = app.begin_view_render(&draft, placement).unwrap();
    let probe = TestSubscriptionProbe::new();
    let first = test_window_subscription(&attempt, "a-active", 1, 1, &probe);

    let activation_order = probe.activation_order.clone();
    let descriptor = SourceDescriptor::new(
        TEST_SUBSCRIPTION_SOURCE,
        1,
        SourceDriverKind::Send,
        Arc::<[u8]>::from([2_u8]),
    );
    let second = attempt.window_subscription(
        WindowSubscriptionKey::new("b-fail"),
        descriptor,
        move |_activation| {
            activation_order.borrow_mut().push("b-fail");
            Err(SourceActivationError::new("middle source failed"))
        },
        |_value: &mut u64, _payload, _cx| Ok(()),
    );
    let third = test_window_subscription(&attempt, "c-tail", 3, 1, &probe);
    let swap = unsafe {
        app.prepare_window_publication_with_subscriptions(
            &authority,
            draft,
            vec![attempt.seal()],
            vec![third, second, first],
        )
        .unwrap()
        .publish_code_free_for_test()
    };
    let spawner = RetainedDriverSpawner::default();

    assert_eq!(
        swap.complete_with_spawner(&spawner),
        WindowSubscriptionActivationOutcome::RestartRequired
    );
    assert_eq!(
        app.window_publication_head(window).unwrap(),
        Some(publication)
    );
    assert_eq!(
        probe.activation_order.borrow().as_slice(),
        ["a-active", "b-fail"]
    );
    assert_eq!(probe.activations.get(), 1);
    assert_eq!(probe.receivers.borrow().len(), 1);
    {
        let state = spawner
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        assert_eq!(state.reservations, 0);
        assert_eq!(state.drivers.len(), 1);
    }
    assert_eq!(
        app.runtime().window_subscriptions.borrow().source_count(),
        2
    );
    assert!(matches!(
        app.restart_reason(),
        Some(crate::restart::RuntimeRestartReason::UiPlacementWorkFailed)
    ));
}

#[test]
fn source_activation_panic_is_normalized_after_commit_and_requests_restart() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    let entity = app.new_entity(0_u64).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let publication = draft.id();
    let placement = app.create_view_placement(&draft, entity.id()).unwrap();
    let placement_owner = app
        .runtime()
        .window_publications
        .borrow()
        .placement_owner(placement)
        .unwrap();
    let attempt = app.begin_view_render(&draft, placement).unwrap();
    let descriptor = SourceDescriptor::new(
        TEST_SUBSCRIPTION_SOURCE,
        1,
        SourceDriverKind::Send,
        Arc::<[u8]>::from([8_u8]),
    );
    let pending = attempt.window_subscription(
        WindowSubscriptionKey::new("panicking-source"),
        descriptor,
        |_activation| panic!("source activator panic"),
        |_value: &mut u64, _payload, _cx| Ok(()),
    );
    let swap = unsafe {
        app.prepare_window_publication_with_subscriptions(
            &authority,
            draft,
            vec![attempt.seal()],
            vec![pending],
        )
        .unwrap()
        .publish_code_free_for_test()
    };

    assert_eq!(
        swap.complete_with_spawner(&RetainedDriverSpawner::default()),
        WindowSubscriptionActivationOutcome::RestartRequired
    );
    assert_eq!(
        app.window_publication_head(window).unwrap(),
        Some(publication)
    );
    assert_eq!(
        app.owner_state(placement_owner).unwrap(),
        OwnerState::Poisoned
    );
    assert!(matches!(
        app.restart_reason(),
        Some(crate::restart::RuntimeRestartReason::UiPlacementWorkFailed)
    ));
}

#[test]
fn owner_reap_panic_after_activation_keeps_the_source_cancellation_reachable() {
    struct PanickingOwnerValue(Rc<Cell<usize>>);

    impl Drop for PanickingOwnerValue {
        fn drop(&mut self) {
            self.0.set(self.0.get() + 1);
            panic!("owner value drop panic at the subscription activation boundary");
        }
    }

    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    let blocked_drops = Rc::new(Cell::new(0));
    let blocked = app
        .new_entity(PanickingOwnerValue(blocked_drops.clone()))
        .unwrap();
    let blocked_origin = app.entity_origin(blocked.id()).unwrap();
    let runtime = Rc::clone(app.runtime());
    let blocker = runtime.register_carrier(
        blocked_origin,
        CodeCarrierKind::FrameLocal,
        "owner reaper panic blocker",
    );
    drop(blocked);
    assert_eq!(
        app.owner_state(blocked_origin.owner()).unwrap(),
        OwnerState::Closing
    );

    let entity = app.new_entity(0_u64).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let publication = draft.id();
    let placement = app.create_view_placement(&draft, entity.id()).unwrap();
    let attempt = app.begin_view_render(&draft, placement).unwrap();
    let probe = TestSubscriptionProbe::new();
    let pending = test_window_subscription(&attempt, "owner-reap-panic", 1, 1, &probe);
    let swap = unsafe {
        app.prepare_window_publication_with_subscriptions(
            &authority,
            draft,
            vec![attempt.seal()],
            vec![pending],
        )
        .unwrap()
        .publish_code_free_for_test()
    };
    runtime.unregister_carrier(blocker).unwrap();
    let spawner = RetainedDriverSpawner::default();

    assert_eq!(
        swap.complete_with_spawner(&spawner),
        WindowSubscriptionActivationOutcome::RestartRequired
    );
    assert_eq!(blocked_drops.get(), 1);
    assert_eq!(probe.activations.get(), 1);
    let receiver = probe.receiver(0);
    let payload = Arc::<[u8]>::from([1_u8]);
    let error = receiver.submit(payload.clone()).unwrap_err();
    assert_eq!(error.kind(), SourceSubmitErrorKind::Closed);
    assert!(Arc::ptr_eq(&error.into_payload(), &payload));
    assert_eq!(spawner.poll_drivers(), vec![Poll::Ready(())]);
    let _ = app.poll_async_work();
    assert_eq!(
        app.runtime().window_subscriptions.borrow().source_count(),
        0
    );
    assert_eq!(probe.unregisters.load(Ordering::SeqCst), 1);
    assert_eq!(
        app.window_publication_head(window).unwrap(),
        Some(publication)
    );
    assert!(matches!(
        app.restart_reason(),
        Some(crate::restart::RuntimeRestartReason::AsyncWorkAccounting { owner })
            if owner == blocked_origin.owner()
    ));
}

#[test]
fn application_shutdown_closes_external_window_subscription_receivers() {
    let receiver = {
        let mut app = test_application();
        let authority = app.acquire_window_ui_authority().unwrap();
        let window = window(&mut app);
        let entity = app.new_entity(0_u64).unwrap();
        let draft = app.begin_window_publication(&authority, window).unwrap();
        let placement = app.create_view_placement(&draft, entity.id()).unwrap();
        let attempt = app.begin_view_render(&draft, placement).unwrap();
        let probe = TestSubscriptionProbe::new();
        let pending = test_window_subscription(&attempt, "shutdown-source", 1, 1, &probe);
        let swap = unsafe {
            app.prepare_window_publication_with_subscriptions(
                &authority,
                draft,
                vec![attempt.seal()],
                vec![pending],
            )
            .unwrap()
            .publish_code_free_for_test()
        };
        let spawner = RetainedDriverSpawner::default();
        assert_eq!(
            swap.complete_with_spawner(&spawner),
            WindowSubscriptionActivationOutcome::Activated
        );
        let receiver = probe.receiver(0);
        drop(app);
        receiver
    };

    let payload = Arc::<[u8]>::from([1_u8]);
    let error = receiver.submit(payload.clone()).unwrap_err();
    assert_eq!(error.kind(), SourceSubmitErrorKind::Closed);
    assert!(Arc::ptr_eq(&error.into_payload(), &payload));
}

#[test]
fn dropping_committed_activation_plan_never_runs_the_source_activator() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    let entity = app.new_entity(0_u64).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let publication = draft.id();
    let placement = app.create_view_placement(&draft, entity.id()).unwrap();
    let attempt = app.begin_view_render(&draft, placement).unwrap();
    let probe = TestSubscriptionProbe::new();
    let pending = test_window_subscription(&attempt, "abandoned", 1, 1, &probe);
    let swap = unsafe {
        app.prepare_window_publication_with_subscriptions(
            &authority,
            draft,
            vec![attempt.seal()],
            vec![pending],
        )
        .unwrap()
        .publish_code_free_for_test()
    };

    drop(swap);

    assert_eq!(probe.activations.get(), 0);
    assert!(probe.receivers.borrow().is_empty());
    assert_eq!(
        app.window_publication_head(window).unwrap(),
        Some(publication)
    );
    assert!(matches!(
        app.restart_reason(),
        Some(crate::restart::RuntimeRestartReason::UiPlacementWorkFailed)
    ));
}
