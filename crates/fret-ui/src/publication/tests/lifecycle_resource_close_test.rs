//! Same-plan close polling after an ambiguous renderer-service release.

use super::*;
use crate::publication::storage_safety_tests::TrackedServices;

/// Execute only through the one-shot lifecycle input-port hook documented above.
pub(super) fn assert_same_plan_close_poll_failure(
    port: &mut LifecycleUiPort,
    app: &mut Application,
    authority: &WindowUiAuthority,
    target: &mut LifecycleUiTarget,
    window: LifecycleWindowId,
    publication: LifecycleWindowPublication,
) -> AuthoringError {
    let LifecycleWindowPublication::Known(source) = publication else {
        panic!("the accepted lifecycle Window must name its exact publication");
    };
    assert_eq!(target.platform_window, window.platform_window());
    assert!(!target.released);
    assert!(port.retirement.is_none());
    assert_eq!(port.released_targets.get(), 0);
    assert_eq!(port.retired_products.get(), 0);
    assert_eq!(
        app.window_publication_head(window.scope()).unwrap(),
        Some(source)
    );
    assert_eq!(app.restart_reason(), None);

    let bounds = Rect::new(
        Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(320.0), Px(180.0)),
    );
    let mut services = TrackedServices::default();
    port.ui
        .layout_window(
            app,
            authority,
            window.platform_window(),
            &mut services,
            bounds,
            1.0,
        )
        .unwrap();
    let manifest = port
        .ui
        .paint_window(
            app,
            authority,
            window.platform_window(),
            &mut services,
            bounds,
            1.0,
        )
        .unwrap();
    assert_eq!(manifest.manifest().len(), 1);
    let text_blob_ids = manifest.manifest().entries()[0].chunk().text_blob_ids();
    assert_eq!(text_blob_ids.len(), 1, "InitialBatchView emits one Text");
    // Select the actual installed Text's primary blob, not a random live-set entry. The
    // synthetic root has no resources, so this is the first release during whole-tree disposal.
    let blob = text_blob_ids[0];
    assert!(services.live.contains(&blob));
    assert!(!services.released.contains(&blob));
    assert_eq!(
        services.live,
        HashSet::from([blob]),
        "this bounded fixture has one warm owner slot"
    );
    let before_live = services.live.clone();
    let before_released = services.released.clone();
    let before_calls = services.release_calls;
    assert_eq!(app.restart_reason(), None);

    let mut prepared = port
        .ui
        .prepare_window_retirement(
            app,
            authority,
            window.platform_window(),
            window.scope(),
            source,
        )
        .unwrap();
    assert_eq!(prepared.publications, vec![source]);
    assert!(!prepared.runtime_started);
    assert!(!prepared.ui_products_released);
    assert!(!prepared.resource_cleanup_failed);
    assert!(!prepared.completed);
    // Preparation itself must not release an active product's warm resources.
    assert_eq!(services.live, before_live);
    assert_eq!(services.released, before_released);
    assert_eq!(services.release_calls, before_calls);
    services.panic_after_release = Some(blob);

    let first = port
        .ui
        .poll_window_retirement(app, &mut services, authority, &mut prepared)
        .expect_err("a completed release followed by panic cannot acknowledge close");
    assert!(matches!(first,
        AuthoringError::WindowPublication(
            WindowPublicationError::UiWindowRetirementFailed { window: failed }
        ) if failed == window.scope()
    ));
    let reason = RuntimeRestartReason::UiPublicationRetirementFailed {
        window: window.scope(),
        publication: source,
    };
    assert_eq!(app.restart_reason(), Some(reason.clone()));
    assert_eq!(
        services.panic_after_release, None,
        "the armed service fault really ran"
    );
    assert_eq!(services.release_calls, before_calls + 1);
    let mut expected_live = before_live;
    assert!(expected_live.remove(&blob));
    let mut expected_released = before_released;
    assert!(expected_released.insert(blob));
    assert_eq!(
        services.live, expected_live,
        "only the completed release changed ownership"
    );
    assert_eq!(services.released, expected_released);
    assert!(prepared.runtime_started);
    assert!(prepared.resource_cleanup_failed);
    assert!(prepared.recovery_required);
    assert!(
        !prepared.ui_products_released,
        "resource cleanup did not produce a success proof"
    );
    assert!(!prepared.completed);
    assert!(!target.released);
    assert_eq!(port.released_targets.get(), 0);
    assert_eq!(port.retired_products.get(), 0);

    let calls_after_failure = services.release_calls;
    let live_after_failure = services.live.clone();
    let released_after_failure = services.released.clone();
    // Reuse the exact failed plan. Do not prepare a new plan or try to reacquire current-head
    // execution: recovery rejects those ingresses before they can exercise this failure latch.
    let second = port
        .ui
        .poll_window_retirement(app, &mut services, authority, &mut prepared)
        .expect_err("a failed close plan must remain a typed failure on repeated poll");
    assert!(matches!(&second,
        AuthoringError::WindowPublication(
            WindowPublicationError::UiWindowRetirementFailed { window: failed }
        ) if *failed == window.scope()
    ));
    assert_eq!(
        services.release_calls, calls_after_failure,
        "ambiguous release is never retried"
    );
    assert_eq!(services.live, live_after_failure);
    assert_eq!(services.released, released_after_failure);
    assert_eq!(app.restart_reason(), Some(reason));
    assert!(prepared.resource_cleanup_failed && prepared.recovery_required);
    assert!(!prepared.ui_products_released && !prepared.completed);
    assert!(!target.released);
    assert_eq!(port.released_targets.get(), 0);
    assert_eq!(port.retired_products.get(), 0);
    // Return the typed failure through the port; the lifecycle must observe recovery, never
    // a successful target-release acknowledgement. The failed product stays quarantined.
    second
}

#[test]
fn lifecycle_close_poll_does_not_retry_a_release_that_completed_before_panic() {
    let prepared_targets = Rc::new(Cell::new(0));
    let released_targets = Rc::new(Cell::new(0));
    let retired_products = Rc::new(Cell::new(0));
    let completed = Rc::new(Cell::new(false));
    let port = LifecycleUiPort::new(
        Rc::clone(&prepared_targets),
        Rc::clone(&released_targets),
        Rc::clone(&retired_products),
    );
    let mut lifecycle = ApplicationLifecycleBootstrap::new(port)
        .attach_ui()
        .unwrap_or_else(|_| panic!("the lifecycle must acquire its sole UI authority"));
    let bounds = Rect::new(
        Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(320.0), Px(180.0)),
    );
    let windows = open_lifecycle_ui_batch_with_requests(
        &mut lifecycle,
        bounds,
        vec![LifecycleInitialWindowRequest::new(
            lifecycle_ui_request(0x27_5700_0031),
            InitialBatchView("lifecycle close resource owner"),
        )],
    );
    assert_eq!(windows.len(), 1);
    let window = windows[0];
    assert_eq!(prepared_targets.get(), 1);
    lifecycle
        .with_window_target(window, |port, target| {
            assert!(!target.released);
            assert!(
                port.resource_close_poll_probe
                    .replace(Rc::clone(&completed))
                    .is_none()
            );
        })
        .unwrap();
    assert_eq!(
        lifecycle.dispatch_window_event(window, &Event::WindowFocusChanged(true)),
        LifecycleWindowEventOutcome::RecoveryRequired,
    );
    assert!(
        completed.get(),
        "all direct-poll assertions must finish; a caught panic is not proof"
    );
    assert_eq!(
        released_targets.get(),
        0,
        "the failed Window target stays under lifecycle custody"
    );
    assert_eq!(retired_products.get(), 0);
    // Preserve the deliberate recovery state. Calling final exit here could destroy the target
    // and hide the distinction between repeated UI-poll fencing and renderer/process teardown.
    std::mem::forget(lifecycle);
}
