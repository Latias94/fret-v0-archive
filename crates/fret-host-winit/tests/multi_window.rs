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
