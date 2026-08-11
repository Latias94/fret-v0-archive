use super::*;
use crate::window_publication::{
    WindowPublicationDraft, WindowPublicationFrameScope, WindowPublicationPostCommit,
    WindowUiAuthority, WindowUiRetirementFinish,
};

fn bound_publication_frame(
    app: &Application,
    authority: &WindowUiAuthority,
    draft: &WindowPublicationDraft,
) -> WindowPublicationFrameScope {
    let mut frame = app.begin_window_publication_frame_scope();
    app.bind_window_publication_frame_scope(authority, draft, &mut frame)
        .unwrap();
    frame
}

#[test]
fn prepare_failure_aborts_the_candidate_before_releasing_render_pins() {
    let mut app = test_application();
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
fn dropping_a_registered_prepared_publication_fails_closed_without_publishing() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let publication = draft.id();
    let epoch = app.code_epoch();
    let prepared = app
        .prepare_window_publication(&authority, draft, Vec::new())
        .unwrap();
    let (prepared, retention) = prepared.register_external_ui_retention().unwrap();

    drop(prepared);

    assert_eq!(app.window_publication_head(window).unwrap(), None);
    assert_eq!(app.owner_state(app.owner()), Ok(OwnerState::Poisoned));
    assert_eq!(
        app.restart_reason(),
        Some(
            crate::restart::RuntimeRestartReason::UiPublicationRetirementFailed {
                window,
                publication,
            }
        )
    );
    let first = app.check_epoch_empty(epoch).unwrap_err();
    assert_eq!(first.blockers().len(), 1);
    assert!(first.blockers()[0].label().contains(&format!("{window:?}")));
    assert!(
        first.blockers()[0]
            .label()
            .contains(&format!("{publication:?}"))
    );

    drop(retention);
    assert_eq!(
        app.check_epoch_empty(epoch).unwrap_err().blockers().len(),
        1
    );
}

#[test]
fn dropping_retention_before_publish_cannot_commit_the_window_head() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let publication = draft.id();
    let prepared = app
        .prepare_window_publication(&authority, draft, Vec::new())
        .unwrap();
    let (prepared, retention) = prepared.register_external_ui_retention().unwrap();

    drop(retention);
    assert!(matches!(
        prepared.publish(),
        Err(WindowPublicationError::PublicationRetentionFailed { publication: failed })
            if failed == publication
    ));

    assert_eq!(app.window_publication_head(window).unwrap(), None);
    assert_eq!(
        app.restart_reason(),
        Some(
            crate::restart::RuntimeRestartReason::UiPublicationRetirementFailed {
                window,
                publication,
            }
        )
    );
}

#[test]
fn dropping_an_unaccepted_retirement_proof_fails_closed_with_a_named_blocker() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    let epoch = app.code_epoch();

    let first_draft = app.begin_window_publication(&authority, window).unwrap();
    let retired = first_draft.id();
    let first_prepared = app
        .prepare_window_publication(&authority, first_draft, Vec::new())
        .unwrap();
    let (first_prepared, retired_retention) =
        first_prepared.register_external_ui_retention().unwrap();
    let first_activation = match first_prepared.publish().unwrap() {
        WindowPublicationPostCommit::Ready(activation) => activation,
        WindowPublicationPostCommit::RetirementRequired(_) => {
            panic!("the first publication cannot require external retirement")
        }
    };
    assert_eq!(
        first_activation.complete(),
        WindowSubscriptionActivationOutcome::Activated
    );

    let second_draft = app.begin_window_publication(&authority, window).unwrap();
    let second_prepared = app
        .prepare_window_publication(&authority, second_draft, Vec::new())
        .unwrap();
    let (second_prepared, current_retention) =
        second_prepared.register_external_ui_retention().unwrap();
    let mut swap = match second_prepared.publish().unwrap() {
        WindowPublicationPostCommit::Ready(_) => {
            panic!("a replacement publication must require external retirement")
        }
        WindowPublicationPostCommit::RetirementRequired(swap) => swap,
    };
    let request = swap.take_retirement_request();
    let proof = match
        // SAFETY: this unit test registered no external UI product fields.
        unsafe { retired_retention.release_after_cleanup_for_retirement(request) }
    {
        WindowUiRetirementFinish::Retired(proof) => proof,
        WindowUiRetirementFinish::RestartRequired => {
            panic!("an empty external product must release successfully")
        }
    };

    drop(proof);
    drop(swap);

    assert_eq!(app.owner_state(app.owner()), Ok(OwnerState::Poisoned));
    assert_eq!(
        app.restart_reason(),
        Some(
            crate::restart::RuntimeRestartReason::UiPublicationRetirementFailed {
                window,
                publication: retired,
            }
        )
    );
    let blockers = app.check_epoch_empty(epoch).unwrap_err();
    assert!(blockers.blockers().iter().any(|blocker| {
        blocker.kind() == CodeCarrierKind::ExternalRegistration
            && blocker
                .label()
                .contains("missing WindowUiPublication retention accounting")
            && blocker.label().contains(&format!("{retired:?}"))
    }));

    drop(current_retention);
}

#[test]
fn last_strong_release_does_not_mutate_the_current_publication_record() {
    let mut app = test_application();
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
    drop(unsafe { prepared.publish_code_free_for_test() });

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
fn failed_first_publication_rolls_back_window_enrollment_at_attempt_boundary() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let frame = bound_publication_frame(&app, &authority, &draft);

    assert!(matches!(
        app.close_window_scope(window),
        Err(ResourceError::UiManagedWindow { window: managed }) if managed == window
    ));
    drop(draft);
    assert!(
        authority
            .managed_window_scopes(&app)
            .unwrap()
            .contains(&window),
        "candidate cleanup cannot release enrollment before the outer attempt settles"
    );
    frame.finish().unwrap();
    assert!(
        !authority
            .managed_window_scopes(&app)
            .unwrap()
            .contains(&window)
    );
    app.close_window_scope(window).unwrap();
}

#[test]
fn frame_cleanup_fault_retains_failed_first_window_enrollment_for_recovery() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let mut frame = bound_publication_frame(&app, &authority, &draft);
    let cleanup_guard = draft
        .sibling_cleanup_guard_from_publication_frame(&mut frame)
        .unwrap();

    cleanup_guard.reporter().request_sibling_cleanup_restart();
    drop(cleanup_guard);
    drop(draft);
    assert!(frame.finish().is_err());

    assert!(
        authority
            .managed_window_scopes(&app)
            .unwrap()
            .contains(&window),
        "a cleanup fault after candidate destruction must retain exact recovery enrollment"
    );
    app.shutdown_ui_managed_window_scopes(&authority, &[window])
        .unwrap();
    assert!(matches!(
        app.scope_kind(window),
        Err(ScopeError::Stale { scope }) if scope == window
    ));
}

#[test]
fn publication_frame_rejects_another_window_without_consuming_its_scope() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let frame_window = window(&mut app);
    let candidate_window = unbound_window(&mut app);
    let frame_draft = app
        .begin_window_publication(&authority, frame_window)
        .unwrap();
    let mut frame = bound_publication_frame(&app, &authority, &frame_draft);
    let draft = app
        .begin_window_publication(&authority, candidate_window)
        .unwrap();
    let publication = draft.id();

    assert!(matches!(
        draft.sibling_cleanup_guard_from_publication_frame(&mut frame),
        Err(WindowPublicationError::PublicationFrameCodeScopeMismatch {
            publication: mismatch,
        }) if mismatch == publication
    ));
    drop(frame_draft);
    frame.finish().unwrap();

    assert_eq!(app.restart_reason(), None);
    assert!(
        authority
            .managed_window_scopes(&app)
            .unwrap()
            .contains(&candidate_window),
        "a foreign frame cannot claim another Window's enrollment completion"
    );
    drop(draft);
    assert!(
        !authority
            .managed_window_scopes(&app)
            .unwrap()
            .contains(&candidate_window)
    );
    app.close_window_scope(candidate_window).unwrap();
    app.close_window_scope(frame_window).unwrap();
}

#[test]
fn failed_first_publication_rolls_back_while_an_extension_close_is_in_progress() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let frame = bound_publication_frame(&app, &authority, &draft);
    app.runtime().begin_extension_close().unwrap();

    drop(draft);
    frame.finish().unwrap();

    assert!(
        !authority
            .managed_window_scopes(&app)
            .unwrap()
            .contains(&window)
    );
    app.runtime().finish_extension_close();
    app.close_window_scope(window).unwrap();
}

#[test]
fn concurrent_first_publication_aborts_wait_for_last_candidate_and_attempt_boundary() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);

    let first = app.begin_window_publication(&authority, window).unwrap();
    let first_frame = bound_publication_frame(&app, &authority, &first);
    let second = app.begin_window_publication(&authority, window).unwrap();

    drop(first);
    assert!(
        authority
            .managed_window_scopes(&app)
            .unwrap()
            .contains(&window)
    );

    drop(second);
    assert!(
        authority
            .managed_window_scopes(&app)
            .unwrap()
            .contains(&window),
        "a sibling attempt cannot release enrollment while the first exact frame remains active"
    );
    first_frame.finish().unwrap();
    assert!(
        !authority
            .managed_window_scopes(&app)
            .unwrap()
            .contains(&window)
    );
    app.close_window_scope(window).unwrap();
}

#[test]
fn exact_cleanup_lifetime_blocks_same_window_attempt_release_after_frame_finish() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);

    let draft = app.begin_window_publication(&authority, window).unwrap();
    let frame = bound_publication_frame(&app, &authority, &draft);
    let cleanup_lifetime = draft.cleanup_barrier().clone();

    drop(draft);
    frame.finish().unwrap();
    assert!(
        authority
            .managed_window_scopes(&app)
            .unwrap()
            .contains(&window),
        "the exact cleanup lifetime must outlive the frame before enrollment can be released"
    );

    let successor = app.begin_window_publication(&authority, window).unwrap();
    let successor_frame = bound_publication_frame(&app, &authority, &successor);

    drop(cleanup_lifetime);
    assert!(
        authority
            .managed_window_scopes(&app)
            .unwrap()
            .contains(&window),
        "an old attempt lease cannot release a later same-Window enrollment"
    );

    drop(successor);
    successor_frame.finish().unwrap();
    assert!(
        !authority
            .managed_window_scopes(&app)
            .unwrap()
            .contains(&window)
    );
    app.close_window_scope(window).unwrap();
}

#[test]
fn attempt_release_borrow_contention_retains_enrollment_and_requests_recovery() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);

    let draft = app.begin_window_publication(&authority, window).unwrap();
    let publication = draft.id();
    let cleanup_lifetime = draft.cleanup_barrier().clone();
    drop(draft);

    {
        let _publications = app.runtime().window_publications.borrow_mut();
        drop(cleanup_lifetime);
    }

    assert_eq!(
        app.restart_reason(),
        Some(
            crate::restart::RuntimeRestartReason::UiPublicationRetirementFailed {
                window,
                publication,
            }
        )
    );
    assert!(
        authority
            .managed_window_scopes(&app)
            .unwrap()
            .contains(&window),
        "borrow contention must retain exact enrollment for recovery shutdown"
    );
    app.shutdown_ui_managed_window_scopes(&authority, &[window])
        .unwrap();
}

#[test]
fn pending_reason_borrow_contention_retains_exact_attempt_for_recovery() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);

    let draft = app.begin_window_publication(&authority, window).unwrap();
    let publication = draft.id();
    let cleanup_lifetime = draft.cleanup_barrier().clone();
    drop(draft);

    app.runtime()
        .with_pending_restart_reason_borrowed_for_test(|| drop(cleanup_lifetime));

    assert_eq!(
        app.restart_reason(),
        Some(
            crate::restart::RuntimeRestartReason::UiPublicationRetirementFailed {
                window,
                publication,
            }
        )
    );
    assert!(
        authority
            .managed_window_scopes(&app)
            .unwrap()
            .contains(&window),
        "pending-reason contention must preserve enrollment and the exact attempt count"
    );
    app.shutdown_ui_managed_window_scopes(&authority, &[window])
        .unwrap();
}

#[test]
fn frame_settlement_gate_contention_preserves_first_window_recovery() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);

    let draft = app.begin_window_publication(&authority, window).unwrap();
    let frame = bound_publication_frame(&app, &authority, &draft);
    drop(draft);

    let error = app
        .runtime()
        .with_runtime_gate_borrowed_for_test(|| frame.finish())
        .expect_err("frame settlement contention must require recovery");

    assert_eq!(
        error.restart_reason(),
        Some(&crate::restart::RuntimeRestartReason::UiPlacementWorkFailed)
    );
    assert_eq!(
        app.restart_reason(),
        Some(crate::restart::RuntimeRestartReason::UiPlacementWorkFailed)
    );
    assert!(
        authority
            .managed_window_scopes(&app)
            .unwrap()
            .contains(&window),
        "frame settlement failure must retain the uncommitted Window for recovery"
    );
    assert_eq!(app.window_publication_head(window).unwrap(), None);
    assert_eq!(
        app.census()
            .count(app.origin(), crate::census::CodeCarrierKind::FrameLocal),
        1,
        "the failed frame boundary must retain its named blocker"
    );
    app.shutdown_ui_managed_window_scopes(&authority, &[window])
        .unwrap();
    assert_eq!(
        app.restart_reason(),
        Some(crate::restart::RuntimeRestartReason::UiPlacementWorkFailed)
    );
}

#[test]
fn frame_reservation_drop_contention_preserves_frame_recovery() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);

    let draft = app.begin_window_publication(&authority, window).unwrap();
    let frame = bound_publication_frame(&app, &authority, &draft);
    drop(draft);

    let error = app
        .runtime()
        .with_unwind_first_fault_reservations_borrowed_for_test(|| frame.finish())
        .expect_err("reservation teardown contention must require recovery");

    assert_eq!(
        error.restart_reason(),
        Some(&crate::restart::RuntimeRestartReason::UiPlacementWorkFailed)
    );
    assert_eq!(
        app.restart_reason(),
        Some(crate::restart::RuntimeRestartReason::UiPlacementWorkFailed)
    );
    assert!(
        authority
            .managed_window_scopes(&app)
            .unwrap()
            .contains(&window)
    );
    app.shutdown_ui_managed_window_scopes(&authority, &[window])
        .unwrap();
}

#[test]
fn frame_fail_closed_contention_preserves_the_frame_first_fault() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);

    let draft = app.begin_window_publication(&authority, window).unwrap();
    let frame = bound_publication_frame(&app, &authority, &draft);
    drop(draft);

    app.runtime()
        .with_pending_restart_reason_borrowed_for_test(|| frame.fail_closed());

    assert_eq!(
        app.restart_reason(),
        Some(crate::restart::RuntimeRestartReason::UiPlacementWorkFailed)
    );
    assert!(
        authority
            .managed_window_scopes(&app)
            .unwrap()
            .contains(&window)
    );
    app.shutdown_ui_managed_window_scopes(&authority, &[window])
        .unwrap();
}

#[test]
fn frame_settlement_returns_an_existing_enrollment_first_fault() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);

    let draft = app.begin_window_publication(&authority, window).unwrap();
    let publication = draft.id();
    let frame = bound_publication_frame(&app, &authority, &draft);
    drop(draft);
    app.runtime()
        .record_window_enrollment_recovery(window, publication);

    let error = app
        .runtime()
        .with_pending_restart_reason_borrowed_for_test(|| frame.finish())
        .expect_err("an existing enrollment fault must remain the settlement result");
    let expected = crate::restart::RuntimeRestartReason::UiPublicationRetirementFailed {
        window,
        publication,
    };

    assert_eq!(error.restart_reason(), Some(&expected));
    assert_eq!(app.restart_reason(), Some(expected));
    app.shutdown_ui_managed_window_scopes(&authority, &[window])
        .unwrap();
}

#[test]
fn frame_settlement_returns_a_sticky_gate_fault_during_gate_contention() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);

    let draft = app.begin_window_publication(&authority, window).unwrap();
    let frame = bound_publication_frame(&app, &authority, &draft);
    drop(draft);
    let expected = crate::restart::RuntimeRestartReason::UiRuntimeAbandoned;
    app.runtime().request_restart(expected.clone());

    let error = app
        .runtime()
        .with_runtime_gate_borrowed_for_test(|| frame.finish())
        .expect_err("gate contention must retain the earlier sticky first fault");

    assert_eq!(error.restart_reason(), Some(&expected));
    assert_eq!(app.restart_reason(), Some(expected));
    app.shutdown_ui_managed_window_scopes(&authority, &[window])
        .unwrap();
}

#[test]
fn ordinary_publication_cannot_mint_reconstruction_cleanup_authority() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);

    let draft = app.begin_window_publication(&authority, window).unwrap();
    let publication = draft.id();
    let frame = bound_publication_frame(&app, &authority, &draft);

    assert!(matches!(
        draft.sibling_cleanup_guard_for_reconstruction(),
        Err(WindowPublicationError::PublicationAdmissionMismatch {
            publication: rejected,
        }) if rejected == publication
    ));

    drop(draft);
    frame.finish().unwrap();
    assert!(
        !authority
            .managed_window_scopes(&app)
            .unwrap()
            .contains(&window)
    );
    app.close_window_scope(window).unwrap();
}

#[test]
fn stale_ordinary_draft_cannot_retain_a_new_frame_attempt() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);

    let draft = app.begin_window_publication(&authority, window).unwrap();
    let publication = draft.id();
    assert!(
        app.runtime()
            .window_publications
            .borrow_mut()
            .abort(publication)
            .is_some()
    );

    let mut frame = app.begin_window_publication_frame_scope();
    assert_eq!(
        app.bind_window_publication_frame_scope(&authority, &draft, &mut frame),
        Err(WindowPublicationError::StalePublication { publication })
    );

    drop(draft);
    frame.finish().unwrap();
    assert!(
        !authority
            .managed_window_scopes(&app)
            .unwrap()
            .contains(&window),
        "the final original attempt must still release an uncommitted stale publication"
    );
    app.close_window_scope(window).unwrap();
}

#[test]
fn bound_frame_cannot_transfer_cleanup_after_its_draft_is_removed() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);

    let draft = app.begin_window_publication(&authority, window).unwrap();
    let publication = draft.id();
    let mut frame = bound_publication_frame(&app, &authority, &draft);
    assert!(
        app.runtime()
            .window_publications
            .borrow_mut()
            .abort(publication)
            .is_some()
    );

    assert!(matches!(
        draft.sibling_cleanup_guard_from_publication_frame(&mut frame),
        Err(WindowPublicationError::StalePublication {
            publication: rejected,
        }) if rejected == publication
    ));

    drop(draft);
    frame.finish().unwrap();
    assert!(
        !authority
            .managed_window_scopes(&app)
            .unwrap()
            .contains(&window)
    );
    app.close_window_scope(window).unwrap();
}

#[test]
fn successful_first_publication_keeps_enrollment_after_sibling_abort() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);

    let first = app.begin_window_publication(&authority, window).unwrap();
    let publication = first.id();
    let sibling = app.begin_window_publication(&authority, window).unwrap();
    let sibling_frame = bound_publication_frame(&app, &authority, &sibling);
    drop(unsafe {
        app.prepare_window_publication(&authority, first, Vec::new())
            .unwrap()
            .publish_code_free_for_test()
    });

    drop(sibling);
    sibling_frame.finish().unwrap();

    assert_eq!(
        app.window_publication_head(window).unwrap(),
        Some(publication)
    );
    assert!(
        authority
            .managed_window_scopes(&app)
            .unwrap()
            .contains(&window)
    );
    app.shutdown_ui_managed_window_scopes(&authority, &[window])
        .unwrap();
}

#[test]
fn established_window_enrollment_survives_a_headless_reconstruction_gap() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    let first = app.begin_window_publication(&authority, window).unwrap();
    let publication = first.id();
    drop(unsafe {
        app.prepare_window_publication(&authority, first, Vec::new())
            .unwrap()
            .publish_code_free_for_test()
    });
    drop(
        app.runtime()
            .window_publications
            .borrow_mut()
            .retire_current_for_extension(window, publication)
            .unwrap(),
    );

    let replacement = app.begin_window_publication(&authority, window).unwrap();
    let replacement_frame = bound_publication_frame(&app, &authority, &replacement);
    drop(replacement);
    replacement_frame.finish().unwrap();

    assert_eq!(app.window_publication_head(window).unwrap(), None);
    assert!(
        authority
            .managed_window_scopes(&app)
            .unwrap()
            .contains(&window)
    );
    app.shutdown_ui_managed_window_scopes(&authority, &[window])
        .unwrap();
}

#[test]
fn dropping_the_authority_after_managing_a_window_poisons_the_root_owner() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    let draft = app.begin_window_publication(&authority, window).unwrap();
    drop(unsafe {
        app.prepare_window_publication(&authority, draft, Vec::new())
            .unwrap()
            .publish_code_free_for_test()
    });

    drop(authority);

    assert_eq!(app.window_publication_head(window).unwrap(), None);
    assert_eq!(app.owner_state(app.owner()), Ok(OwnerState::Poisoned));
    assert_eq!(
        app.restart_reason(),
        Some(crate::restart::RuntimeRestartReason::UiRuntimeAbandoned)
    );
}

#[test]
fn poisoned_placement_cancels_async_work_and_platform_close_resumes_after_restart() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let other_window = app
        .create_window_scope(ScopeKey::from_u128(0x3444_0004), "other Window", None)
        .unwrap();
    let unmanaged_window = app
        .create_window_scope(ScopeKey::from_u128(0x3444_0005), "unmanaged Window", None)
        .unwrap();
    let window = window(&mut app);
    let other_draft = app
        .begin_window_publication(&authority, other_window)
        .unwrap();
    drop(unsafe {
        app.prepare_window_publication(&authority, other_draft, Vec::new())
            .unwrap()
            .publish_code_free_for_test()
    });
    let platform_window = AppWindowId::from(KeyData::from_ffi(0x3444_0003));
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
    drop(unsafe {
        app.prepare_window_publication(&authority, draft, vec![attempt.seal()])
            .unwrap()
            .publish_code_free_for_test()
    });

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
fn current_head_execution_reservation_rejects_a_detached_or_missing_head() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let frame = bound_publication_frame(&app, &authority, &draft);
    let publication = draft.id();
    drop(draft);
    frame.finish().unwrap();

    assert!(matches!(
        authority.begin_current_head_execution_first_fault(
            &app,
            window,
            publication,
            crate::restart::UiWindowExecutionPhase::Layout,
        ),
        Err(WindowPublicationError::StalePublication { publication: stale })
            if stale == publication
    ));
    assert_eq!(app.restart_reason(), None);

    app.close_window_scope(window).unwrap();
}

#[test]
fn candidate_abort_isolates_placement_carrier_drop_panic() {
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
    let origin = app.owner_origin(placement_owner).unwrap();
    let attempt = app.begin_view_render(&draft, placement).unwrap();
    drop(unsafe {
        app.prepare_window_publication(&authority, draft, vec![attempt.seal()])
            .unwrap()
            .publish_code_free_for_test()
    });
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
    let swap = unsafe {
        app.prepare_window_publication(&authority, replacement, Vec::new())
            .unwrap()
            .publish_code_free_for_test()
    };

    let cleanup = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(swap)));

    assert!(cleanup.is_ok());
    assert_eq!(drops.get(), 1);
    assert!(app.restart_reason().is_some());
    app.shutdown_ui_managed_window_scopes(&authority, &[window])
        .unwrap();
}

#[test]
fn retiring_placement_then_dropping_last_entity_merges_owner_closures() {
    let mut app = test_application();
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
    drop(unsafe {
        app.prepare_window_publication(&authority, first_draft, vec![first_attempt.seal()])
            .unwrap()
            .publish_code_free_for_test()
    });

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
    drop(unsafe {
        app.prepare_window_publication(&authority, second_draft, vec![second_attempt.seal()])
            .unwrap()
            .publish_code_free_for_test()
    });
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
    let swap = unsafe {
        app.prepare_window_publication(&authority, replacement, Vec::new())
            .unwrap()
            .publish_code_free_for_test()
    };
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
    let _ = app.poll_async_work();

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
    let mut app = test_application();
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
    drop(unsafe {
        app.prepare_window_publication(&authority, draft, vec![attempt.seal()])
            .unwrap()
            .publish_code_free_for_test()
    });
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
fn window_close_waits_for_managed_source_ack_before_resource_drop() {
    let mut app = test_application();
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
    let attempt = app.begin_view_render(&draft, placement).unwrap();
    let probe = TestSubscriptionProbe {
        activations: Rc::new(Cell::new(0)),
        activation_order: Rc::new(RefCell::new(Vec::new())),
        callback_order: Rc::new(RefCell::new(Vec::new())),
        receivers: Rc::new(RefCell::new(Vec::new())),
        unregisters: unregisters.clone(),
    };
    let pending = test_window_subscription(&attempt, "managed-source", 1, 1, &probe);
    let spawner = RetainedDriverSpawner::default();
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
        swap.complete_with_spawner(&spawner),
        WindowSubscriptionActivationOutcome::Activated
    );

    assert!(matches!(
        app.close_ui_managed_window_scope(&authority, window),
        Err(WindowPublicationError::UiWindowRetirementPending { window: pending })
            if pending == window
    ));
    assert_eq!(observed_unregisters.get(), None);
    assert_eq!(probe.unregisters.load(Ordering::SeqCst), 0);

    assert_eq!(spawner.poll_drivers(), vec![Poll::Ready(())]);
    app.close_ui_managed_window_scope(&authority, window)
        .unwrap();

    assert_eq!(observed_unregisters.get(), Some(1));
    assert!(matches!(
        app.scope_kind(window),
        Err(ScopeError::Stale { scope }) if scope == window
    ));
}

#[test]
fn window_retirement_fences_every_placement_before_isolating_drop_panics() {
    let mut app = test_application();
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
    drop(unsafe {
        app.prepare_window_publication(
            &authority,
            draft,
            vec![first_attempt.seal(), second_attempt.seal()],
        )
        .unwrap()
        .publish_code_free_for_test()
    });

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
