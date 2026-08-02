use std::sync::mpsc;

use super::*;

struct BlockingPanicWakeDispatcher {
    entered: Mutex<Option<mpsc::Sender<()>>>,
    release: Mutex<mpsc::Receiver<()>>,
}

#[derive(Default)]
struct PanicFirstWakeDispatcher {
    wakes: AtomicUsize,
}

unsafe impl Dispatcher for PanicFirstWakeDispatcher {
    fn dispatch_on_main_thread(&self, _task: Runnable) {}

    fn dispatch_background(&self, _task: Runnable, _priority: DispatchPriority) {}

    fn dispatch_after(&self, _delay: Duration, _task: Runnable) {}

    fn wake(&self, _window: Option<AppWindowId>) {
        if self.wakes.fetch_add(1, Ordering::SeqCst) == 0 {
            panic!("first Window source wake failed");
        }
    }

    fn exec_capabilities(&self) -> ExecCapabilities {
        ExecCapabilities::default()
    }
}

unsafe impl Dispatcher for BlockingPanicWakeDispatcher {
    fn dispatch_on_main_thread(&self, _task: Runnable) {}

    fn dispatch_background(&self, _task: Runnable, _priority: DispatchPriority) {}

    fn dispatch_after(&self, _delay: Duration, _task: Runnable) {}

    fn wake(&self, _window: Option<AppWindowId>) {
        if let Some(entered) = self.entered.lock().unwrap().take() {
            entered.send(()).unwrap();
            self.release.lock().unwrap().recv().unwrap();
            panic!("late Window source wake failed");
        }
    }

    fn exec_capabilities(&self) -> ExecCapabilities {
        ExecCapabilities::default()
    }
}

#[test]
fn idle_window_subscription_drain_visits_zero_source_records() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    let entity = app.new_entity(0_u64).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let placement = app.create_view_placement(&draft, entity.id()).unwrap();
    let attempt = app.begin_view_render(&draft, placement).unwrap();
    let probe = TestSubscriptionProbe::new();
    let first = test_window_subscription(&attempt, "first", 1, 1, &probe);
    let second = test_window_subscription(&attempt, "second", 2, 1, &probe);
    let third = test_window_subscription(&attempt, "third", 3, 1, &probe);
    let swap = unsafe {
        app.prepare_window_publication_with_subscriptions(
            &authority,
            draft,
            vec![attempt.seal()],
            vec![third, first, second],
        )
        .unwrap()
        .publish_code_free_for_test()
    };
    let spawner = RetainedDriverSpawner::default();

    assert_eq!(
        swap.complete_with_spawner(&spawner),
        WindowSubscriptionActivationOutcome::Activated
    );
    assert_eq!(app.drain_window_subscriptions(window).unwrap(), 0);
    assert_eq!(
        app.runtime()
            .window_subscriptions
            .borrow()
            .drain_source_visits(),
        0,
        "an idle drain must not inspect current source records"
    );
}

#[test]
fn sparse_window_subscription_drain_visits_only_the_ready_source_once() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    let entity = app.new_entity(0_u64).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let placement = app.create_view_placement(&draft, entity.id()).unwrap();
    let attempt = app.begin_view_render(&draft, placement).unwrap();
    let probe = TestSubscriptionProbe::new();
    let first = test_window_subscription(&attempt, "first", 1, 1, &probe);
    let second = test_window_subscription(&attempt, "second", 2, 10, &probe);
    let third = test_window_subscription(&attempt, "third", 3, 100, &probe);
    let swap = unsafe {
        app.prepare_window_publication_with_subscriptions(
            &authority,
            draft,
            vec![attempt.seal()],
            vec![third, first, second],
        )
        .unwrap()
        .publish_code_free_for_test()
    };
    let spawner = RetainedDriverSpawner::default();

    assert_eq!(
        swap.complete_with_spawner(&spawner),
        WindowSubscriptionActivationOutcome::Activated
    );
    probe.receiver(1).submit(Arc::<[u8]>::from([2_u8])).unwrap();
    probe.receiver(1).submit(Arc::<[u8]>::from([3_u8])).unwrap();

    assert_eq!(app.drain_window_subscriptions(window).unwrap(), 2);
    assert_eq!(entity.read(&app, |value| *value).unwrap(), 50);
    assert_eq!(
        app.runtime()
            .window_subscriptions
            .borrow()
            .drain_source_visits(),
        1,
        "one ready source must be deduplicated independently of its payload count"
    );
}

#[test]
fn concurrent_empty_to_ready_transition_enqueues_one_window_source() {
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
    let pending = test_window_subscription(&attempt, "concurrent", 1, 1, &probe);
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
    std::thread::scope(|scope| {
        for value in 1_u8..=8 {
            let receiver = receiver.clone();
            scope.spawn(move || receiver.submit(Arc::<[u8]>::from([value])).unwrap());
        }
    });

    assert_eq!(dispatcher.wakes(), vec![Some(test_platform_window())]);
    assert_eq!(app.drain_window_subscriptions(window).unwrap(), 8);
    assert_eq!(entity.read(&app, |value| *value).unwrap(), 36);
    assert_eq!(
        app.runtime()
            .window_subscriptions
            .borrow()
            .drain_source_visits(),
        1
    );
}

#[test]
fn ready_window_sources_drain_in_current_placement_then_key_order() {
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
    let spawner = RetainedDriverSpawner::default();

    assert_eq!(
        swap.complete_with_spawner(&spawner),
        WindowSubscriptionActivationOutcome::Activated
    );
    probe.callback_order.borrow_mut().clear();
    probe.receiver(2).submit(Arc::<[u8]>::from([1_u8])).unwrap();
    probe.receiver(1).submit(Arc::<[u8]>::from([1_u8])).unwrap();
    probe.receiver(0).submit(Arc::<[u8]>::from([1_u8])).unwrap();

    assert_eq!(app.drain_window_subscriptions(window).unwrap(), 3);
    assert_eq!(
        probe.callback_order.borrow().as_slice(),
        ["first-a", "first-z", "second-a"]
    );
}

#[test]
fn draining_an_idle_window_does_not_consume_another_windows_ready_source() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let first_window = window(&mut app);
    let second_window = app
        .create_window_scope(ScopeKey::from_u128(0x3444_0002), "second window", None)
        .unwrap();
    app.bind_platform_window(
        AppWindowId::from(KeyData::from_ffi(0x3444_0004)),
        second_window,
    )
    .unwrap();
    let first_entity = app.new_entity(0_u64).unwrap();
    let second_entity = app.new_entity(0_u64).unwrap();
    let probe = TestSubscriptionProbe::new();
    let spawner = RetainedDriverSpawner::default();

    let first_draft = app
        .begin_window_publication(&authority, first_window)
        .unwrap();
    let first_placement = app
        .create_view_placement(&first_draft, first_entity.id())
        .unwrap();
    let first_attempt = app
        .begin_view_render(&first_draft, first_placement)
        .unwrap();
    let first_pending = test_window_subscription(&first_attempt, "first-window", 1, 1, &probe);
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

    let second_draft = app
        .begin_window_publication(&authority, second_window)
        .unwrap();
    let second_placement = app
        .create_view_placement(&second_draft, second_entity.id())
        .unwrap();
    let second_attempt = app
        .begin_view_render(&second_draft, second_placement)
        .unwrap();
    let second_pending = test_window_subscription(&second_attempt, "second-window", 2, 1, &probe);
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
    assert_eq!(
        second_swap.complete_with_spawner(&spawner),
        WindowSubscriptionActivationOutcome::Activated
    );

    probe.receiver(0).submit(Arc::<[u8]>::from([5_u8])).unwrap();
    assert_eq!(app.drain_window_subscriptions(second_window).unwrap(), 0);
    assert_eq!(
        app.runtime()
            .window_subscriptions
            .borrow()
            .ready_source_count(first_window),
        1
    );
    assert_eq!(app.drain_window_subscriptions(first_window).unwrap(), 1);
    assert_eq!(first_entity.read(&app, |value| *value).unwrap(), 5);
    assert_eq!(second_entity.read(&app, |value| *value).unwrap(), 0);
}

#[test]
fn source_failure_restores_only_the_unprocessed_ready_tail() {
    let dispatcher = Arc::new(PanicFirstWakeDispatcher::default());
    let mut app = Application::new_with_execution_ports(
        dispatcher,
        Arc::new(RetainedDriverSpawner::default()),
    );
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    let entity = app.new_entity(0_u64).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let placement = app.create_view_placement(&draft, entity.id()).unwrap();
    let attempt = app.begin_view_render(&draft, placement).unwrap();
    let probe = TestSubscriptionProbe::new();
    let first = test_window_subscription(&attempt, "a-first", 1, 1, &probe);
    let second = test_window_subscription(&attempt, "b-second", 2, 1, &probe);
    let third = test_window_subscription(&attempt, "c-third", 3, 1, &probe);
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
        WindowSubscriptionActivationOutcome::Activated
    );
    for index in 0..3 {
        probe
            .receiver(index)
            .submit(Arc::<[u8]>::from([1_u8]))
            .unwrap();
    }

    assert!(matches!(
        app.drain_window_subscriptions(window),
        Err(WindowPublicationError::SubscriptionIngressAccounting { .. })
    ));
    assert_eq!(
        app.runtime()
            .window_subscriptions
            .borrow()
            .ready_source_count(window),
        2,
        "only the unprocessed healthy sources remain ready after the first source fails"
    );
    assert!(
        probe.callback_order.borrow().is_empty(),
        "an accounting failure must retire the source before user code runs"
    );
    assert_eq!(
        spawner.poll_drivers(),
        vec![Poll::Ready(()), Poll::Pending, Poll::Pending]
    );
}

#[test]
fn late_window_wake_panic_requeues_accounting_failure_after_payload_drain() {
    let (entered_tx, entered_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let dispatcher = Arc::new(BlockingPanicWakeDispatcher {
        entered: Mutex::new(Some(entered_tx)),
        release: Mutex::new(release_rx),
    });
    let mut app = Application::new_with_execution_ports(
        dispatcher,
        Arc::new(RetainedDriverSpawner::default()),
    );
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    let entity = app.new_entity(0_u64).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let placement = app.create_view_placement(&draft, entity.id()).unwrap();
    let attempt = app.begin_view_render(&draft, placement).unwrap();
    let probe = TestSubscriptionProbe::new();
    let pending = test_window_subscription(&attempt, "late-wake-panic", 1, 1, &probe);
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
    let submitting_receiver = receiver.clone();
    let submitter =
        std::thread::spawn(move || submitting_receiver.submit(Arc::<[u8]>::from([7_u8])));

    entered_rx.recv_timeout(Duration::from_secs(1)).unwrap();
    assert_eq!(app.drain_window_subscriptions(window).unwrap(), 1);
    assert_eq!(entity.read(&app, |value| *value).unwrap(), 7);
    assert_eq!(
        app.runtime()
            .window_subscriptions
            .borrow()
            .ready_source_count(window),
        0
    );

    release_tx.send(()).unwrap();
    assert!(submitter.join().unwrap().is_ok());
    assert_eq!(
        app.runtime()
            .window_subscriptions
            .borrow()
            .ready_source_count(window),
        1
    );
    assert!(matches!(
        app.drain_window_subscriptions(window),
        Err(WindowPublicationError::SubscriptionIngressAccounting { .. })
    ));
    assert_eq!(
        app.runtime()
            .window_subscriptions
            .borrow()
            .ready_source_count(window),
        0,
        "a final-source failure must not create an empty ready bucket"
    );
    assert!(matches!(
        app.restart_reason(),
        Some(crate::restart::RuntimeRestartReason::UiPlacementWorkFailed)
    ));
    let closed = receiver.submit(Arc::<[u8]>::from([1_u8])).unwrap_err();
    assert_eq!(closed.kind(), SourceSubmitErrorKind::Closed);
    assert_eq!(spawner.poll_drivers(), vec![Poll::Ready(())]);
    let _ = app.poll_async_work();
    app.shutdown_ui_managed_window_scopes(&authority, &[window])
        .unwrap();
}
