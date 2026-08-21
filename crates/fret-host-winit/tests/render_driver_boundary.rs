mod support;

use std::task::Poll;

use fret_host_winit::{
    NativeRenderBootstrapFailureKind, NativeRenderDriver, NativeRenderError,
    begin_native_render_bootstrap_opaque,
};
use fret_render::{
    SurfaceClockTick, SurfaceMetrics, SurfaceReleaseDeadline, SurfaceReleaseDisposition,
};

use support::{BindMode, DropProbe, MockBackend, ReadyBootstrap, frame_for, poll_once};

#[test]
fn injected_renderer_consumes_only_the_backend_neutral_target_contract() {
    let metrics = SurfaceMetrics::initial(640, 480);
    let mut driver = NativeRenderDriver::new_opaque((), metrics, MockBackend::new(0));
    driver.bind().expect("mock backend binds");
    let coordinates = driver.coordinates().expect("bound coordinates");
    let outcome = driver
        .render_present(frame_for(coordinates, metrics, 1))
        .expect("render and present");
    assert_eq!(outcome.frame_id.get(), 1);
    assert_eq!(outcome.metrics_revision, metrics.revision());
}

#[test]
fn release_ack_is_required_before_the_native_target_can_be_dropped() {
    let metrics = SurfaceMetrics::initial(320, 200);
    let mut driver = NativeRenderDriver::new_opaque((), metrics, MockBackend::new(1));
    driver.bind().expect("mock backend binds");
    let coordinates = driver.coordinates().expect("bound coordinates");
    driver
        .render_present(frame_for(coordinates, metrics, 1))
        .expect("first frame");
    driver
        .begin_release(
            SurfaceReleaseDisposition::CloseTarget,
            SurfaceReleaseDeadline::at(SurfaceClockTick::new(4)),
        )
        .expect("release begins");

    assert!(matches!(
        driver.poll_release(SurfaceClockTick::new(1)),
        Poll::Pending
    ));
    assert!(!driver.release_complete());
    driver = match driver.into_target() {
        Ok(_) => panic!("a pending release cannot yield its target"),
        Err(driver) => *driver,
    };

    assert!(matches!(
        driver.poll_release(SurfaceClockTick::new(2)),
        Poll::Ready(Ok(SurfaceReleaseDisposition::CloseTarget))
    ));
    assert!(driver.release_complete());
    let target = driver.into_target().expect("acknowledged target");
    drop(target);
}

#[test]
fn stale_render_after_release_is_rejected_without_backend_access() {
    let metrics = SurfaceMetrics::initial(100, 100);
    let mut driver = NativeRenderDriver::new_opaque((), metrics, MockBackend::new(0));
    driver.bind().expect("bind");
    let coordinates = driver.coordinates().expect("coordinates");
    driver
        .begin_release(
            SurfaceReleaseDisposition::CloseTarget,
            SurfaceReleaseDeadline::at(SurfaceClockTick::new(4)),
        )
        .expect("release");
    let error = driver
        .render_present(frame_for(coordinates, metrics, 1))
        .expect_err("render after release must reject");
    assert!(matches!(error, NativeRenderError::InvalidState(_)));
}

#[test]
fn reversible_bind_rejection_releases_the_unaccepted_lease() {
    let drops = std::rc::Rc::new(std::cell::Cell::new(0));
    let metrics = SurfaceMetrics::initial(80, 80);
    let mut driver = NativeRenderDriver::new_opaque(
        DropProbe(drops.clone()),
        metrics,
        MockBackend::new(0).with_bind_mode(BindMode::Reject),
    );

    assert!(matches!(
        driver.bind(),
        Err(NativeRenderError::BindBackend { .. })
    ));
    assert!(driver.can_drop_target());
    assert!(driver.coordinates().is_err());
    drop(driver);
    assert_eq!(drops.get(), 1, "a rejected bind must not retain its lease");
}

#[test]
fn panicking_bind_keeps_the_target_quarantined() {
    let drops = std::rc::Rc::new(std::cell::Cell::new(0));
    let metrics = SurfaceMetrics::initial(80, 80);
    let mut driver = NativeRenderDriver::new_opaque(
        DropProbe(drops.clone()),
        metrics,
        MockBackend::new(0).with_bind_mode(BindMode::Panic),
    );

    let error = driver
        .bind()
        .expect_err("backend panic must become a typed bind failure");
    assert!(matches!(error, NativeRenderError::BindPanicked { .. }));
    assert_eq!(drops.get(), 0, "a panicking bind remains quarantined");
    drop(driver);
    assert_eq!(
        drops.get(),
        0,
        "quarantined target must not be force-dropped"
    );
}

#[test]
fn async_bootstrap_binds_the_same_target_coordinates() {
    let metrics = SurfaceMetrics::initial(96, 64);
    let mut bootstrap = ReadyBootstrap::new(0);
    let mut pending = begin_native_render_bootstrap_opaque((), metrics, &mut bootstrap)
        .expect("bootstrap starts");
    let coordinates = pending.coordinates();
    let mut driver = match poll_once(unsafe { std::pin::Pin::new_unchecked(&mut pending) }) {
        std::task::Poll::Ready(Ok(driver)) => driver,
        other => panic!("bootstrap should be ready, got {other:?}"),
    };
    assert_eq!(driver.coordinates().expect("bound"), coordinates);
    assert!(
        driver
            .render_present(frame_for(coordinates, metrics, 1))
            .is_ok()
    );
}

#[test]
fn async_bootstrap_failure_returns_exact_target_custody() {
    #[derive(Debug, Clone, Copy)]
    struct RejectingBootstrap;

    impl fret_render::RenderBackendBootstrap for RejectingBootstrap {
        type Backend = MockBackend;
        type Error = &'static str;
        type Future = std::future::Ready<Result<Self::Backend, Self::Error>>;

        fn begin(
            &mut self,
            _target: &fret_render::BorrowedSurfaceTarget<'_>,
            _metrics: SurfaceMetrics,
        ) -> Result<Self::Future, Self::Error> {
            Ok(std::future::ready(Err("bootstrap rejected")))
        }
    }

    let mut bootstrap = RejectingBootstrap;
    let mut pending =
        begin_native_render_bootstrap_opaque((), SurfaceMetrics::initial(96, 64), &mut bootstrap)
            .expect("bootstrap starts");
    let failure = match poll_once(unsafe { std::pin::Pin::new_unchecked(&mut pending) }) {
        std::task::Poll::Ready(Err(failure)) => failure,
        other => panic!("bootstrap should reject, got {other:?}"),
    };
    assert!(failure.target().is_some());
    assert!(matches!(
        failure.error(),
        NativeRenderBootstrapFailureKind::Bootstrap(
            fret_render::RenderBootstrapError::Backend { .. }
        )
    ));
    let target = failure
        .try_reclaim()
        .expect("a backend error before binding is reversible");
    drop(target);
}

#[test]
fn async_bootstrap_start_rejection_can_reclaim_the_target() {
    #[derive(Debug, Clone, Copy)]
    struct StartRejectingBootstrap;

    impl fret_render::RenderBackendBootstrap for StartRejectingBootstrap {
        type Backend = MockBackend;
        type Error = &'static str;
        type Future = std::future::Ready<Result<Self::Backend, Self::Error>>;

        fn begin(
            &mut self,
            _target: &fret_render::BorrowedSurfaceTarget<'_>,
            _metrics: SurfaceMetrics,
        ) -> Result<Self::Future, Self::Error> {
            Err("start rejected")
        }
    }

    let drops = std::rc::Rc::new(std::cell::Cell::new(0));
    let mut bootstrap = StartRejectingBootstrap;
    let failure = begin_native_render_bootstrap_opaque(
        DropProbe(drops.clone()),
        SurfaceMetrics::initial(48, 48),
        &mut bootstrap,
    )
    .expect_err("start rejection");
    let failure = *failure;
    let target = failure
        .try_reclaim()
        .expect("start rejection is reversible");
    drop(target);
    assert_eq!(drops.get(), 1);
}
