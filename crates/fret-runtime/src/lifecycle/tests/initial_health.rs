use super::*;

#[test]
fn second_member_early_health_panic_keeps_primary_error_and_exact_target_custody() {
    let root_drops = [Rc::new(Cell::new(0)), Rc::new(Cell::new(0))];
    let target_drops = Rc::new(Cell::new(0));
    let publication_calls = Cell::new(0);
    let mut lifecycle = attach_bootstrap(ApplicationLifecycleBootstrap::new(FakePort {
        panic_initial_health_at: Some(2),
        target_drops: Some(Rc::clone(&target_drops)),
        panic_if_target_dropped_unreleased: true,
        ..FakePort::default()
    }));
    let allocation_baseline = lifecycle
        .app()
        .runtime()
        .lifecycle_entity_allocation_counts_for_test();
    let first_platform = platform_window(26_101);
    let second_platform = platform_window(26_102);

    let outcome = lifecycle.open_initial_window_batch(
        vec![
            LifecycleInitialWindowRequest::new(
                request(26_101),
                CountedRoot {
                    drops: Rc::clone(&root_drops[0]),
                },
            ),
            LifecycleInitialWindowRequest::new(
                request(26_102),
                CountedRoot {
                    drops: Rc::clone(&root_drops[1]),
                },
            ),
        ],
        |cx| {
            publication_calls.set(publication_calls.get() + 1);
            commit_initial_root_batch(cx)
        },
    );
    let (windows, values, error) = match outcome {
        LifecycleInitialWindowBatchOpenOutcome::RecoveryRequired {
            windows,
            values,
            error,
        } => (windows, values, error),
        _ => panic!("an early hook panic must retain the staged Window and original target"),
    };

    assert_eq!(error.member(), Some(1));
    assert!(matches!(
        error.cause(),
        LifecycleWindowOpenError::TargetPreparationPanicked {
            platform_window: failed,
        } if *failed == second_platform
    ));
    assert_eq!(publication_calls.get(), 0);
    assert_eq!(lifecycle.port().initial_health_calls, 2);
    assert_eq!(lifecycle.port().prepared, 2);
    assert_eq!(lifecycle.port().release_attempts, 0);
    assert_eq!(lifecycle.port().released, 0);
    assert_eq!(
        lifecycle.app().runtime().current_first_restart_reason(),
        Some(RuntimeRestartReason::UiPlacementWorkFailed)
    );
    assert_eq!(windows.len(), 1);
    assert_eq!(windows[0].platform_window(), first_platform);
    assert_eq!(lifecycle.windows.len(), 1);
    let first = lifecycle
        .window(first_platform)
        .expect("the first staged Window is retained");
    assert_eq!(first.id, windows[0]);
    assert_eq!(first.publication, LifecycleWindowPublication::None);
    assert_eq!(first.target.platform_window, first_platform);
    assert!(!first.target.released);
    assert!(first.root.is_none());
    assert_eq!(
        lifecycle
            .app()
            .window_publication_head(first.id.scope())
            .unwrap(),
        None
    );
    assert!(lifecycle.window(second_platform).is_none());
    assert_eq!(lifecycle.quarantined_targets.len(), 1);
    assert!(matches!(
        lifecycle.quarantined_targets.get(&second_platform),
        Some(QuarantinedWindowTarget::OpeningOutcomeUnknown(target))
            if target.platform_window == second_platform && !target.released
    ));
    assert_eq!(values.len(), 2);
    for (index, value) in values.iter().enumerate() {
        let value = value
            .as_ref()
            .expect("both original roots return before publication");
        assert!(Rc::ptr_eq(&value.drops, &root_drops[index]));
        assert_eq!(root_drops[index].get(), 0);
    }
    assert_eq!(
        lifecycle
            .app()
            .runtime()
            .lifecycle_entity_allocation_counts_for_test(),
        allocation_baseline
    );

    assert!(matches!(
        lifecycle.retry_quarantined_target_release(second_platform),
        LifecycleTargetReleaseOutcome::RecoveryRequired {
            platform_window: failed,
            error: LifecycleTargetReleaseError::OpeningPanicked {
                platform_window: nested,
            },
        } if failed == second_platform && nested == second_platform
    ));
    assert!(matches!(
        lifecycle.quarantined_targets.get(&second_platform),
        Some(QuarantinedWindowTarget::OpeningOutcomeUnknown(target))
            if target.platform_window == second_platform && !target.released
    ));
    assert_eq!(lifecycle.port().release_attempts, 0);
    assert_eq!(lifecycle.port().initial_health_calls, 2);
    assert_eq!(
        lifecycle.app().runtime().current_first_restart_reason(),
        Some(RuntimeRestartReason::UiPlacementWorkFailed)
    );
    assert_eq!(target_drops.get(), 0);
    drop(values);
    assert_eq!(root_drops[0].get(), 1);
    assert_eq!(root_drops[1].get(), 1);
    drop(lifecycle);
    assert_eq!(target_drops.get(), 0);
    assert_eq!(root_drops[0].get(), 1);
    assert_eq!(root_drops[1].get(), 1);
}

#[test]
fn final_health_panic_keeps_both_staged_publications_known_absent() {
    let root_drops = [Rc::new(Cell::new(0)), Rc::new(Cell::new(0))];
    let target_drops = Rc::new(Cell::new(0));
    let publication_calls = Cell::new(0);
    let mut lifecycle = attach_bootstrap(ApplicationLifecycleBootstrap::new(FakePort {
        panic_initial_health_at: Some(4),
        target_drops: Some(Rc::clone(&target_drops)),
        panic_if_target_dropped_unreleased: true,
        ..FakePort::default()
    }));
    let allocation_baseline = lifecycle
        .app()
        .runtime()
        .lifecycle_entity_allocation_counts_for_test();
    let platforms = [platform_window(26_111), platform_window(26_112)];

    let outcome = lifecycle.open_initial_window_batch(
        vec![
            LifecycleInitialWindowRequest::new(
                request(26_111),
                CountedRoot {
                    drops: Rc::clone(&root_drops[0]),
                },
            ),
            LifecycleInitialWindowRequest::new(
                request(26_112),
                CountedRoot {
                    drops: Rc::clone(&root_drops[1]),
                },
            ),
        ],
        |cx| {
            publication_calls.set(publication_calls.get() + 1);
            commit_initial_root_batch(cx)
        },
    );
    let (windows, values, error) = match outcome {
        LifecycleInitialWindowBatchOpenOutcome::RecoveryRequired {
            windows,
            values,
            error,
        } => (windows, values, error),
        _ => panic!("a final health panic must retain the complete unpublished batch"),
    };

    assert_eq!(windows.len(), 2);
    assert_eq!(error.member(), Some(1));
    assert!(matches!(
        error.cause(),
        LifecycleWindowOpenError::PublicationPanicked { window }
            if *window == windows[1].scope()
    ));
    assert_eq!(values.len(), 2);
    assert!(values.iter().all(Option::is_none));
    assert_eq!(publication_calls.get(), 0);
    assert_eq!(lifecycle.port().initial_health_calls, 4);
    assert_eq!(lifecycle.port().prepared, 2);
    assert_eq!(lifecycle.port().release_attempts, 0);
    assert_eq!(lifecycle.port().released, 0);
    assert_eq!(lifecycle.windows.len(), 2);
    assert!(lifecycle.quarantined_targets.is_empty());
    for (index, window) in windows.iter().enumerate() {
        assert_eq!(window.platform_window(), platforms[index]);
        let retained = lifecycle
            .window(platforms[index])
            .expect("the staged member remains owned");
        assert_eq!(retained.id, *window);
        assert_eq!(retained.publication, LifecycleWindowPublication::None);
        assert_eq!(retained.target.platform_window, platforms[index]);
        assert!(!retained.target.released);
        assert!(retained.root.is_some());
        assert!(retained.root_owner.is_some());
        assert_eq!(
            lifecycle
                .app()
                .window_publication_head(window.scope())
                .unwrap(),
            None
        );
        assert_eq!(root_drops[index].get(), 0);
    }
    assert_eq!(
        lifecycle
            .app()
            .runtime()
            .lifecycle_entity_allocation_counts_for_test(),
        (
            allocation_baseline.0 + 2,
            allocation_baseline.1 + 2,
            allocation_baseline.2 + 2,
        )
    );
    assert_eq!(
        lifecycle.app().runtime().current_first_restart_reason(),
        Some(RuntimeRestartReason::UiPlacementWorkFailed)
    );
    assert_eq!(target_drops.get(), 0);
    drop(values);
    drop(lifecycle);
    assert_eq!(target_drops.get(), 0);
    assert_eq!(root_drops[0].get(), 0);
    assert_eq!(root_drops[1].get(), 0);
}

#[test]
fn final_fatal_health_keeps_primary_error_and_accounts_for_every_unpublished_root() {
    let fatal = LifecyclePortError::fatal(0x13_0f);
    let root_drops = [Rc::new(Cell::new(0)), Rc::new(Cell::new(0))];
    let target_drops = Rc::new(Cell::new(0));
    let publication_calls = Cell::new(0);
    let mut lifecycle = attach_bootstrap(ApplicationLifecycleBootstrap::new(FakePort {
        fail_initial_health_at: Some((4, fatal)),
        target_drops: Some(Rc::clone(&target_drops)),
        panic_if_target_dropped_unreleased: true,
        ..FakePort::default()
    }));
    let allocation_baseline = lifecycle
        .app()
        .runtime()
        .lifecycle_entity_allocation_counts_for_test();
    let platforms = [platform_window(26_121), platform_window(26_122)];

    let outcome = lifecycle.open_initial_window_batch(
        vec![
            LifecycleInitialWindowRequest::new(
                request(26_121),
                CountedRoot {
                    drops: Rc::clone(&root_drops[0]),
                },
            ),
            LifecycleInitialWindowRequest::new(
                request(26_122),
                CountedRoot {
                    drops: Rc::clone(&root_drops[1]),
                },
            ),
        ],
        |cx| {
            publication_calls.set(publication_calls.get() + 1);
            commit_initial_root_batch(cx)
        },
    );
    let (windows, values, error) = match outcome {
        LifecycleInitialWindowBatchOpenOutcome::RecoveryRequired {
            windows,
            values,
            error,
        } => (windows, values, error),
        _ => panic!("fatal admission must preserve recovery custody and the original error"),
    };

    assert_eq!(error.member(), Some(1));
    assert!(matches!(
        error.cause(),
        LifecycleWindowOpenError::Publication(error) if *error == fatal
    ));
    assert_eq!(publication_calls.get(), 0);
    assert_eq!(lifecycle.port().initial_health_calls, 4);
    assert_eq!(lifecycle.port().prepared, 2);
    assert_eq!(lifecycle.port().release_attempts, 0);
    assert_eq!(lifecycle.port().released, 0);
    assert_eq!(
        lifecycle.app().runtime().current_first_restart_reason(),
        Some(RuntimeRestartReason::UiPlacementWorkFailed)
    );
    assert!(matches!(
        lifecycle.app().require_user_dispatch_open(),
        Err(RuntimeEntryError::RestartPending {
            reason: RuntimeRestartReason::UiPlacementWorkFailed,
        })
    ));
    assert_eq!(windows.len(), 2);
    assert_eq!(values.len(), 2);
    assert_eq!(lifecycle.windows.len(), 2);
    assert!(lifecycle.quarantined_targets.is_empty());
    let mut retained_roots = 0;
    for (index, window) in windows.iter().enumerate() {
        assert_eq!(window.platform_window(), platforms[index]);
        let retained = lifecycle
            .window(platforms[index])
            .expect("rollback retains the enrolled Window");
        assert_eq!(retained.id, *window);
        assert_eq!(retained.publication, LifecycleWindowPublication::None);
        assert_eq!(retained.target.platform_window, platforms[index]);
        assert!(!retained.target.released);
        assert_eq!(
            lifecycle
                .app()
                .window_publication_head(window.scope())
                .unwrap(),
            None
        );
        match &values[index] {
            Some(value) => {
                assert!(Rc::ptr_eq(&value.drops, &root_drops[index]));
                assert!(retained.root.is_none());
            }
            None => {
                assert!(retained.root.is_some());
                assert!(retained.root_owner.is_some());
                retained_roots += 1;
            }
        }
        assert_eq!(root_drops[index].get(), 0);
    }
    let allocations = lifecycle
        .app()
        .runtime()
        .lifecycle_entity_allocation_counts_for_test();
    assert_eq!(allocations.1, allocation_baseline.1 + retained_roots);
    assert_eq!(allocations.2, allocation_baseline.2 + retained_roots);
    let returned = [values[0].is_some(), values[1].is_some()];
    assert_eq!(target_drops.get(), 0);
    drop(values);
    for (index, returned) in returned.iter().enumerate() {
        assert_eq!(root_drops[index].get(), usize::from(*returned));
    }
    drop(lifecycle);
    assert_eq!(target_drops.get(), 0);
    for (index, returned) in returned.iter().enumerate() {
        assert_eq!(root_drops[index].get(), usize::from(*returned));
    }
}

#[test]
fn single_window_final_health_failure_keeps_publication_known_absent() {
    for panic_at_final_check in [false, true] {
        let fatal = LifecyclePortError::fatal(0x13_0f);
        let root_drops = Rc::new(Cell::new(0));
        let target_drops = Rc::new(Cell::new(0));
        let publication_calls = Cell::new(0);
        let mut lifecycle = attach_bootstrap(ApplicationLifecycleBootstrap::new(FakePort {
            fail_initial_health_at: (!panic_at_final_check).then_some((2, fatal)),
            panic_initial_health_at: panic_at_final_check.then_some(2),
            target_drops: Some(Rc::clone(&target_drops)),
            panic_if_target_dropped_unreleased: true,
            ..FakePort::default()
        }));
        let platform = platform_window(26_131);

        let outcome = lifecycle.open_initial_window(
            request(26_131),
            CountedRoot {
                drops: Rc::clone(&root_drops),
            },
            |_, app, authority, _, id, entity| {
                publication_calls.set(publication_calls.get() + 1);
                commit_initial_root(app, authority, id, entity)
            },
        );
        let (window, error) = match outcome {
            LifecycleWindowOpenOutcome::RecoveryRequired {
                window: Some(window),
                value: None,
                error,
            } => (window, error),
            _ => panic!("single-Window final admission must retain an unpublished root and target"),
        };

        assert_eq!(window.platform_window(), platform);
        if panic_at_final_check {
            assert!(matches!(
                error,
                LifecycleWindowOpenError::PublicationPanicked { window: failed }
                    if failed == window.scope()
            ));
        } else {
            assert!(matches!(
                error,
                LifecycleWindowOpenError::Publication(error) if error == fatal
            ));
        }
        assert_eq!(publication_calls.get(), 0);
        assert_eq!(lifecycle.port().initial_health_calls, 2);
        assert_eq!(lifecycle.port().prepared, 1);
        assert_eq!(lifecycle.port().release_attempts, 0);
        assert_eq!(lifecycle.port().released, 0);
        assert_eq!(lifecycle.windows.len(), 1);
        assert!(lifecycle.quarantined_targets.is_empty());
        let retained = lifecycle
            .window(platform)
            .expect("the unpublished Window remains owned");
        assert_eq!(retained.id, window);
        assert_eq!(retained.publication, LifecycleWindowPublication::None);
        assert_eq!(retained.target.platform_window, platform);
        assert!(!retained.target.released);
        assert!(retained.root.is_some());
        assert!(retained.root_owner.is_some());
        assert_eq!(
            lifecycle
                .app()
                .window_publication_head(window.scope())
                .unwrap(),
            None
        );
        assert_eq!(
            lifecycle.app().runtime().current_first_restart_reason(),
            Some(RuntimeRestartReason::UiPlacementWorkFailed)
        );
        assert_eq!(root_drops.get(), 0);
        assert_eq!(target_drops.get(), 0);
        drop(lifecycle);
        assert_eq!(root_drops.get(), 0);
        assert_eq!(target_drops.get(), 0);
    }
}

#[test]
fn early_fatal_health_retains_target_and_reaches_terminal_recovery_without_a_window() {
    let fatal = LifecyclePortError::fatal(0x13_0f);
    let root_drops = Rc::new(Cell::new(0));
    let target_drops = Rc::new(Cell::new(0));
    let publication_calls = Cell::new(0);
    let mut lifecycle = attach_bootstrap(ApplicationLifecycleBootstrap::new(FakePort {
        fail_initial_health_at: Some((1, fatal)),
        target_drops: Some(Rc::clone(&target_drops)),
        panic_if_target_dropped_unreleased: true,
        ..FakePort::default()
    }));
    let runtime = Rc::clone(lifecycle.app().runtime());
    let allocation_baseline = runtime.lifecycle_entity_allocation_counts_for_test();
    let platform = platform_window(26_141);

    let outcome = lifecycle.open_initial_window_batch(
        vec![LifecycleInitialWindowRequest::new(
            request(26_141),
            CountedRoot {
                drops: Rc::clone(&root_drops),
            },
        )],
        |cx| {
            publication_calls.set(publication_calls.get() + 1);
            commit_initial_root_batch(cx)
        },
    );
    let root = match outcome {
        LifecycleInitialWindowBatchOpenOutcome::RecoveryRequired {
            windows,
            values,
            error,
        } => {
            assert!(windows.is_empty());
            assert_eq!(error.member(), Some(0));
            assert!(matches!(
                error.cause(),
                LifecycleWindowOpenError::TargetPreparation(error) if *error == fatal
            ));
            assert_eq!(values.len(), 1);
            values
                .into_iter()
                .next()
                .expect("the failed member keeps its value slot")
                .expect("early admission returns the original unallocated root")
        }
        _ => panic!("fatal early admission must retain target custody before creating a Window"),
    };
    assert!(Rc::ptr_eq(&root.drops, &root_drops));
    assert_eq!(publication_calls.get(), 0);
    assert_eq!(lifecycle.port().prepared, 1);
    assert_eq!(lifecycle.port().initial_health_calls, 1);
    assert_eq!(lifecycle.port().release_attempts, 0);
    assert_eq!(lifecycle.port().released, 0);
    assert!(lifecycle.windows.is_empty());
    assert!(
        runtime
            .resource_scopes
            .borrow()
            .open_scopes_of_kind(ScopeKind::Window)
            .is_empty()
    );
    assert_eq!(
        runtime.lifecycle_entity_allocation_counts_for_test(),
        allocation_baseline
    );
    assert_eq!(
        runtime.current_first_restart_reason(),
        Some(RuntimeRestartReason::UiPlacementWorkFailed)
    );

    for _ in 0..2 {
        assert!(matches!(
            lifecycle.retry_quarantined_target_release(platform),
            LifecycleTargetReleaseOutcome::RecoveryRequired {
                platform_window: failed,
                error: LifecycleTargetReleaseError::Admission(error),
            } if failed == platform && error == fatal
        ));
        assert_eq!(lifecycle.quarantined_targets.len(), 1);
        assert!(matches!(
            lifecycle.quarantined_targets.get(&platform),
            Some(QuarantinedWindowTarget::AdmissionFailed { target, error })
                if *error == fatal
                    && target.platform_window == platform
                    && !target.released
                    && Rc::ptr_eq(
                        target.drops.as_ref().expect("the original target retains its Drop probe"),
                        &target_drops,
                    )
        ));
        assert_eq!(lifecycle.port().release_attempts, 0);
        assert_eq!(lifecycle.port().released, 0);
        assert_eq!(lifecycle.port().initial_health_calls, 1);
        assert_eq!(target_drops.get(), 0);
        assert_eq!(root_drops.get(), 0);
    }

    let mut recovery = match lifecycle.begin_recovery(RecoveryMode::NativeRestart) {
        LifecycleRecoveryBegin::Coordinating(recovery) => recovery,
        LifecycleRecoveryBegin::Continue(_) => panic!("fatal admission must coordinate recovery"),
    };
    let mut terminal = None;
    for _ in 0..64 {
        match recovery.poll() {
            RecoveryPoll::Pending {
                shutdown_window, ..
            } => assert!(shutdown_window.is_none()),
            RecoveryPoll::Outcome(outcome) => {
                terminal = Some(*outcome);
                break;
            }
        }
    }
    let outcome = terminal.expect("fatal admission must reach a retained boundary within 64 polls");
    match outcome {
        RecoveryOutcome::RetainedAtProcessBoundary {
            session,
            mode: RecoveryMode::NativeRestart,
            target: RecoveryTarget::Runtime,
            checkpoint,
            shutdown,
            first_failure: RuntimeRestartReason::UiPlacementWorkFailed,
        } => {
            assert_eq!(checkpoint.session(), session);
            assert_eq!(checkpoint.status(), RecoveryCheckpointStatus::Captured);
            assert_eq!(checkpoint.safe_point_ordinal(), Some(1));
            assert!(checkpoint.window_attachments().is_empty());
            assert_eq!(
                shutdown.disposition(),
                RecoveryShutdownDisposition::RetainedAtProcessBoundary
            );
            assert_eq!(shutdown.blocked_windows(), 0);
            assert!(shutdown.blocked_window_scopes().is_empty());
            assert_eq!(shutdown.leaked_unknown_targets(), 0);
            assert_eq!(shutdown.runtime_blocker(), None);
            assert!(shutdown.safe_point_blockers().is_empty());
            assert!(matches!(
                shutdown.first_teardown_failure(),
                Some(RecoveryTeardownFailure::QuarantinedTarget {
                    platform_window: failed,
                    phase: RecoveryTargetTeardownPhase::Preparation,
                }) if *failed == platform
            ));
        }
        other => panic!("fatal admission must retain its existing recovery owner, got {other:?}"),
    }

    let exit = recovery
        .final_exit
        .as_ref()
        .expect("recovery reached the real final-exit protocol");
    assert!(matches!(
        &exit.extension_shutdown,
        FinalExitExtensionShutdown::NotStarted
    ));
    assert!(matches!(
        exit.first_teardown_failure.as_deref(),
        Some(LifecycleFinalExitError::QuarantinedTarget { platform_window: failed, error })
            if *failed == platform
                && matches!(error.as_ref(), LifecycleTargetReleaseError::Admission(error) if *error == fatal)
    ));
    let retained = exit.lifecycle();
    assert!(Rc::ptr_eq(retained.app().runtime(), &runtime));
    assert!(retained.windows.is_empty());
    assert_eq!(retained.quarantined_targets.len(), 1);
    assert!(matches!(
        retained.quarantined_targets.get(&platform),
        Some(QuarantinedWindowTarget::AdmissionFailed { target, error })
            if *error == fatal && target.platform_window == platform && !target.released
    ));
    assert_eq!(retained.port().initial_health_calls, 1);
    assert_eq!(retained.port().release_attempts, 0);
    assert_eq!(retained.port().released, 0);
    assert_eq!(
        runtime.lifecycle_entity_allocation_counts_for_test(),
        allocation_baseline
    );
    assert_eq!(
        runtime.current_first_restart_reason(),
        Some(RuntimeRestartReason::UiPlacementWorkFailed)
    );
    assert_eq!(publication_calls.get(), 0);
    assert_eq!(root_drops.get(), 0);
    assert_eq!(target_drops.get(), 0);
    drop(recovery);
    assert_eq!(target_drops.get(), 0);
    assert_eq!(root_drops.get(), 0);
    drop(root);
    assert_eq!(root_drops.get(), 1);
    assert_eq!(target_drops.get(), 0);
}
