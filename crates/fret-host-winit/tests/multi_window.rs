mod support;

use fret_core::AppWindowId;
use fret_host_winit::{
    NativeLifecyclePort, NativePortRegistrationError, NativePortTargetBindError,
    begin_native_render_bootstrap_opaque,
};
use fret_render::{
    SurfaceClockTick, SurfaceMetrics, SurfaceReleaseDeadline, SurfaceReleaseDisposition,
};
use fret_runtime::lifecycle::ApplicationLifecyclePort;
use slotmap::KeyData;

use support::{BindMode, MockBackend, ReadyBootstrap, poll_once};

fn window(raw: u64) -> AppWindowId {
    AppWindowId::from(KeyData::from_ffi(raw))
}

#[test]
fn native_port_keeps_multi_window_targets_separate_and_exact() {
    let first = window(1);
    let second = window(2);
    let mut port = NativeLifecyclePort::<MockBackend>::new();
    port.register_opaque(
        first,
        "first",
        SurfaceMetrics::initial(100, 100),
        MockBackend::new(0),
    )
    .expect("first registration");
    port.register_opaque(
        second,
        "second",
        SurfaceMetrics::initial(200, 100),
        MockBackend::new(0),
    )
    .expect("second registration");
    assert_eq!(port.pending_target_count(), 2);

    let prepared_first = port.prepare_window_target(first).expect("first target");
    let prepared_second = port.prepare_window_target(second).expect("second target");
    assert_eq!(prepared_first.platform_window(), first);
    assert_eq!(prepared_second.platform_window(), second);
    assert_eq!(port.pending_target_count(), 0);
}

#[test]
fn duplicate_registration_returns_the_new_target_without_replacing_the_old_one() {
    let id = window(7);
    let mut port = NativeLifecyclePort::<MockBackend>::new();
    port.register_opaque(
        id,
        "old",
        SurfaceMetrics::initial(10, 10),
        MockBackend::new(0),
    )
    .expect("initial registration");
    let duplicate = port
        .register_opaque(
            id,
            "new",
            SurfaceMetrics::initial(20, 20),
            MockBackend::new(0),
        )
        .expect_err("duplicate registration");
    let NativePortRegistrationError::Duplicate {
        platform_window,
        target,
    } = duplicate;
    assert_eq!(platform_window, id);
    assert_eq!(target.renderer().metrics().physical_size(), (20, 20));
    assert_eq!(port.pending_target_count(), 1);
}

#[test]
fn asynchronously_bootstrapped_driver_enters_the_same_target_registry() {
    let id = window(9);
    let metrics = SurfaceMetrics::initial(120, 90);
    let mut bootstrap = ReadyBootstrap::new(0);
    let mut pending = begin_native_render_bootstrap_opaque("bootstrapped", metrics, &mut bootstrap)
        .expect("bootstrap starts");
    let coordinates = pending.coordinates();
    let driver = match poll_once(unsafe { std::pin::Pin::new_unchecked(&mut pending) }) {
        std::task::Poll::Ready(Ok(driver)) => driver,
        other => panic!("bootstrap should be ready, got {other:?}"),
    };

    let mut port = NativeLifecyclePort::new();
    port.register_driver(id, driver)
        .expect("driver registration");
    let mut target = port.prepare_window_target(id).expect("registered target");
    assert_eq!(target.renderer().coordinates().expect("bound"), coordinates);
    target
        .renderer_mut()
        .begin_release(
            SurfaceReleaseDisposition::CloseTarget,
            SurfaceReleaseDeadline::at(SurfaceClockTick::new(2)),
            SurfaceClockTick::new(0),
        )
        .expect("release starts");
    assert!(matches!(
        target.renderer_mut().poll_release(SurfaceClockTick::new(1)),
        std::task::Poll::Ready(Ok(SurfaceReleaseDisposition::CloseTarget))
    ));
}

#[test]
fn reversible_bind_failure_keeps_the_target_registered_for_retry() {
    let id = window(10);
    let mut port = NativeLifecyclePort::new();
    port.register_opaque(
        id,
        "retryable",
        SurfaceMetrics::initial(100, 60),
        MockBackend::new(0).with_bind_mode(BindMode::Reject),
    )
    .expect("registration");

    assert!(matches!(
        port.bind_registered_target(id),
        Err(NativePortTargetBindError::Rejected {
            platform_window,
            ..
        }) if platform_window == id
    ));
    assert_eq!(port.pending_target_count(), 1);
}

#[test]
fn panicking_bind_returns_exact_recovery_custody() {
    let id = window(11);
    let mut port = NativeLifecyclePort::new();
    port.register_opaque(
        id,
        "quarantined",
        SurfaceMetrics::initial(100, 60),
        MockBackend::new(0).with_bind_mode(BindMode::Panic),
    )
    .expect("registration");

    let error = port
        .bind_registered_target(id)
        .expect_err("panic becomes recovery custody");
    let NativePortTargetBindError::RecoveryRequired { target, .. } = error else {
        panic!("panicking bind must not be retryable")
    };
    assert_eq!(target.platform_window(), id);
    assert_eq!(port.pending_target_count(), 0);
    drop(target);
}

#[test]
fn prepublication_release_waits_for_exact_ack_without_dropping_a_sibling_target() {
    let first = window(81);
    let second = window(82);
    let first_drops = std::rc::Rc::new(std::cell::Cell::new(0));
    let second_drops = std::rc::Rc::new(std::cell::Cell::new(0));
    let mut port = NativeLifecyclePort::new();
    for (id, drops) in [(first, &first_drops), (second, &second_drops)] {
        port.register_opaque(
            id,
            support::DropProbe(std::rc::Rc::clone(drops)),
            SurfaceMetrics::initial(320, 200),
            MockBackend::new(1),
        )
        .expect("registration");
        port.bind_registered_target(id).expect("bound target");
    }
    let mut target = port.prepare_window_target(first).expect("first target");
    assert!(port.release_window_target(&mut target).is_err());
    assert_eq!(first_drops.get(), 0);
    assert_eq!(second_drops.get(), 0);
    assert_eq!(port.pending_target_count(), 1);
    assert!(port.release_window_target(&mut target).is_ok());
    drop(target);
    assert_eq!(first_drops.get(), 1);
    assert_eq!(second_drops.get(), 0);
    let mut sibling = port
        .prepare_window_target(second)
        .expect("second target remains registered");
    assert!(port.release_window_target(&mut sibling).is_err());
    assert!(port.release_window_target(&mut sibling).is_ok());
    drop(sibling);
    assert_eq!(second_drops.get(), 1);
}

#[test]
fn prepublication_release_start_expires_while_a_sibling_acknowledges_normally() {
    let blocked_id = window(83);
    let sibling_id = window(84);
    let blocked_drops = std::rc::Rc::new(std::cell::Cell::new(0));
    let sibling_drops = std::rc::Rc::new(std::cell::Cell::new(0));
    let metrics = SurfaceMetrics::initial(320, 200);
    let mut port = NativeLifecyclePort::new().with_release_grace_ticks(2);
    for (id, drops) in [(blocked_id, &blocked_drops), (sibling_id, &sibling_drops)] {
        port.register_opaque(
            id,
            support::DropProbe(std::rc::Rc::clone(drops)),
            metrics,
            MockBackend::new(1),
        )
        .expect("registration");
        port.bind_registered_target(id).expect("bound target");
    }
    let mut blocked = port
        .prepare_window_target(blocked_id)
        .expect("blocked target");
    let coordinates = blocked.renderer().coordinates().expect("coordinates");
    let pending = blocked
        .renderer_mut()
        .render(support::frame_for(coordinates, metrics, 1))
        .expect("a presentation remains outstanding");
    assert!(port.release_window_target(&mut blocked).is_err());
    let mut sibling = port
        .prepare_window_target(sibling_id)
        .expect("sibling target");
    assert!(port.release_window_target(&mut sibling).is_err());
    port.release_window_target(&mut sibling)
        .expect("sibling's exact release ack");
    drop(sibling);
    assert_eq!(sibling_drops.get(), 1);
    assert_eq!(blocked_drops.get(), 0);

    assert!(port.release_window_target(&mut blocked).is_err());
    assert!(
        blocked.renderer().is_bound(),
        "sibling polls cannot spend this target's budget"
    );
    assert!(port.release_window_target(&mut blocked).is_err());
    assert!(
        !blocked.renderer().is_bound(),
        "original deadline also bounds release-start rejection"
    );
    assert!(!blocked.renderer().release_complete());
    assert!(!blocked.renderer().can_drop_target());
    assert!(blocked.renderer_mut().present(pending).is_err());
    assert!(port.release_window_target(&mut blocked).is_err());
    drop(blocked);
    assert_eq!(
        blocked_drops.get(),
        0,
        "timeout retains unresolved native target custody"
    );
}

#[test]
fn exact_close_ack_for_one_installed_target_cannot_release_its_pending_sibling() {
    use fret_host_winit::{
        NativeEventLoopCore, NativeEventLoopDirective, NativeEventLoopDisposition,
        NativeWindowEventState, NativeWindowInstallOutcome,
    };
    use winit::window::WindowId;

    let first_drops = std::rc::Rc::new(std::cell::Cell::new(0));
    let second_drops = std::rc::Rc::new(std::cell::Cell::new(0));
    let mut core = NativeEventLoopCore::new(NativeLifecyclePort::<MockBackend>::new());
    let first = core
        .begin_window_install(WindowId::from_raw(823), window(823))
        .expect("first binding");
    let second = core
        .begin_window_install(WindowId::from_raw(824), window(824))
        .expect("second binding");
    // SAFETY: this complete headless composition owns no real winit Window.
    let first_lease = unsafe { core.opaque_target_lease_unchecked(first) }.expect("first lease");
    // SAFETY: the sibling is also an opaque headless target, never a real Window substitute.
    let second_lease = unsafe { core.opaque_target_lease_unchecked(second) }.expect("second lease");
    let first_installed = first_lease
        .install(
            core.application_mut(),
            support::DropProbe(std::rc::Rc::clone(&first_drops)),
            SurfaceMetrics::initial(320, 200),
            MockBackend::new(1),
        )
        .expect("first installed");
    let second_installed = second_lease
        .install(
            core.application_mut(),
            support::DropProbe(std::rc::Rc::clone(&second_drops)),
            SurfaceMetrics::initial(320, 200),
            MockBackend::new(1),
        )
        .expect("second installed");
    core.application_mut()
        .bind_registered_target(first.application())
        .expect("first bound");
    core.application_mut()
        .bind_registered_target(second.application())
        .expect("second bound");
    let mut first_target = core
        .application_mut()
        .prepare_window_target(first.application())
        .expect("first target");
    let mut second_target = core
        .application_mut()
        .prepare_window_target(second.application())
        .expect("second target");
    assert!(
        core.application_mut()
            .release_window_target(&mut first_target)
            .is_err()
    );
    assert!(
        core.application_mut()
            .release_window_target(&mut second_target)
            .is_err()
    );
    assert_eq!(first_drops.get(), 0);
    assert_eq!(second_drops.get(), 0);
    core.application_mut()
        .release_window_target(&mut first_target)
        .expect("first exact ack");
    assert!(first_target.renderer().release_complete());
    assert!(!second_target.renderer().release_complete());
    assert!(!second_target.renderer().can_drop_target());
    drop(first_target);
    assert_eq!(first_drops.get(), 1);

    let transition = core.finish_window_install(
        second,
        NativeWindowInstallOutcome::released_after_install(
            first_installed,
            NativeEventLoopDirective::WAIT,
        ),
    );
    assert_eq!(
        transition.disposition(),
        NativeEventLoopDisposition::InstallProofRejected
    );
    assert!(!transition.releases_window());
    assert!(!transition.requests_redraw());
    assert_eq!(core.state(first), Some(NativeWindowEventState::Installing));
    assert_eq!(core.state(second), Some(NativeWindowEventState::Closing));
    assert!(!second_target.renderer().release_complete());
    assert_eq!(second_drops.get(), 0);
    core.application_mut()
        .release_window_target(&mut second_target)
        .expect("second exact ack");
    drop(second_target);
    assert_eq!(second_drops.get(), 1);
    // A genuine released receipt for B is still not a receipt for A.
    let transition = core.finish_window_install(
        first,
        NativeWindowInstallOutcome::released_after_install(
            second_installed,
            NativeEventLoopDirective::WAIT,
        ),
    );
    assert_eq!(
        transition.disposition(),
        NativeEventLoopDisposition::InstallProofRejected
    );
    assert!(!transition.releases_window());
    assert!(!transition.requests_redraw());
}
