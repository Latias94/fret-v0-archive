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
            SurfaceClockTick::new(0),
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
fn rejected_release_start_expires_without_a_false_ack_or_target_drop() {
    for disposition in [
        SurfaceReleaseDisposition::CloseTarget,
        SurfaceReleaseDisposition::Rebind,
    ] {
        let drops = std::rc::Rc::new(std::cell::Cell::new(0));
        let metrics = SurfaceMetrics::initial(320, 200);
        let backend = MockBackend::new(1);
        let release_polls = backend.release_polls.clone();
        let present_calls = backend.present_calls.clone();
        let mut driver = NativeRenderDriver::new_opaque(DropProbe(drops.clone()), metrics, backend);
        driver.bind().expect("bind");
        let coordinates = driver.coordinates().expect("bound coordinates");
        let pending_frame = driver
            .render(frame_for(coordinates, metrics, 1))
            .expect("pending presentation");
        assert!(matches!(
            driver.begin_release(
                disposition,
                SurfaceReleaseDeadline::at(SurfaceClockTick::new(3)),
                SurfaceClockTick::new(0),
            ),
            Err(NativeRenderError::ReleaseStartRejected(
                fret_render::SurfaceReleaseStartRejection::PresentationPending
            ))
        ));
        for now in [1, 2] {
            assert!(matches!(
                driver.poll_release(SurfaceClockTick::new(now)),
                Poll::Pending
            ));
            assert!(driver.is_bound());
            assert!(!driver.release_complete());
            assert!(!driver.can_drop_target());
        }
        assert!(
            matches!(
                driver.poll_release(SurfaceClockTick::new(3)),
                Poll::Ready(Err(NativeRenderError::ReleaseStart(
                    fret_render::SurfaceReleaseStartError::TimedOut {
                        coordinates: expired,
                        action: fret_render::SurfaceRecoveryAction::NativeSupervisedRestart,
                    }
                ))) if expired == coordinates
            ),
            "a presentation blocking release must not bypass the original deadline"
        );
        assert!(
            !driver.is_bound(),
            "timeout detaches the quarantined binding"
        );
        assert!(
            !driver.release_complete(),
            "timeout is not an acknowledgement"
        );
        assert!(!driver.can_drop_target());
        assert_eq!(
            release_polls.get(),
            1,
            "unstarted release must not poll the backend"
        );
        assert_eq!(present_calls.get(), 0);
        assert_eq!(drops.get(), 0);
        assert!(
            driver.present(pending_frame).is_err(),
            "the old presentation cannot revive a timed-out binding"
        );
        assert_eq!(present_calls.get(), 0);
        assert!(driver.rebind().is_err());
        drop(driver);
        assert_eq!(drops.get(), 0, "recovery retains the exact native target");
    }
}

#[test]
fn rejected_release_start_can_complete_after_its_exact_pending_presentation() {
    let metrics = SurfaceMetrics::initial(320, 200);
    let mut driver = NativeRenderDriver::new_opaque((), metrics, MockBackend::new(0));
    driver.bind().expect("bind");
    let coordinates = driver.coordinates().expect("bound coordinates");
    let pending_frame = driver
        .render(frame_for(coordinates, metrics, 1))
        .expect("render");
    assert!(matches!(
        driver.begin_release(
            SurfaceReleaseDisposition::CloseTarget,
            SurfaceReleaseDeadline::at(SurfaceClockTick::new(4)),
            SurfaceClockTick::new(0),
        ),
        Err(NativeRenderError::ReleaseStartRejected(
            fret_render::SurfaceReleaseStartRejection::PresentationPending
        ))
    ));
    driver
        .present(pending_frame)
        .expect("the outstanding exact presentation finishes");
    assert!(
        matches!(
            driver.render(frame_for(coordinates, metrics, 2)),
            Err(NativeRenderError::InvalidState(_))
        ),
        "new frames cannot prolong the admitted release"
    );
    assert!(
        driver
            .begin_release(
                SurfaceReleaseDisposition::CloseTarget,
                SurfaceReleaseDeadline::at(SurfaceClockTick::new(100)),
                SurfaceClockTick::new(1)
            )
            .is_err(),
        "a new deadline cannot replace the retained release ticket"
    );
    assert!(matches!(
        driver.poll_release(SurfaceClockTick::new(2)),
        Poll::Ready(Ok(SurfaceReleaseDisposition::CloseTarget))
    ));
    assert!(driver.release_complete());
    assert!(driver.can_drop_target());
    driver
        .into_target()
        .expect("only the exact accepted acknowledgement yields the target");
}

#[test]
fn rejected_release_start_resolved_at_deadline_still_times_out() {
    let metrics = SurfaceMetrics::initial(320, 200);
    let mut driver = NativeRenderDriver::new_opaque((), metrics, MockBackend::new(0));
    driver.bind().expect("bind");
    let coordinates = driver.coordinates().expect("coordinates");
    let pending = driver
        .render(frame_for(coordinates, metrics, 1))
        .expect("render");
    assert!(matches!(
        driver.begin_release(
            SurfaceReleaseDisposition::CloseTarget,
            SurfaceReleaseDeadline::at(SurfaceClockTick::new(2)),
            SurfaceClockTick::new(0)
        ),
        Err(NativeRenderError::ReleaseStartRejected(_))
    ));
    driver
        .present(pending)
        .expect("exact pending presentation finishes");
    assert!(matches!(
        driver.poll_release(SurfaceClockTick::new(2)),
        Poll::Ready(Err(NativeRenderError::ReleaseStart(
            fret_render::SurfaceReleaseStartError::TimedOut { .. }
        )))
    ));
    assert!(!driver.release_complete());
    assert!(!driver.can_drop_target());
    assert!(!driver.is_bound());
}

#[test]
fn release_start_zero_budget_and_saturation_do_not_create_an_ack() {
    for tick in [0, u64::MAX] {
        let drops = std::rc::Rc::new(std::cell::Cell::new(0));
        let mut driver = NativeRenderDriver::new_opaque(
            DropProbe(drops.clone()),
            SurfaceMetrics::initial(100, 100),
            MockBackend::new(0),
        );
        driver.bind().expect("bind");
        assert!(matches!(
            driver.begin_release(
                SurfaceReleaseDisposition::CloseTarget,
                SurfaceReleaseDeadline::at(SurfaceClockTick::new(tick)),
                SurfaceClockTick::new(tick)
            ),
            Err(NativeRenderError::ReleaseStart(
                fret_render::SurfaceReleaseStartError::TimedOut { .. }
            ))
        ));
        assert!(!driver.release_complete());
        assert!(!driver.can_drop_target());
        assert!(!driver.is_bound());
        drop(driver);
        assert_eq!(drops.get(), 0);
    }
    let mut unbound =
        NativeRenderDriver::new_opaque((), SurfaceMetrics::initial(100, 100), MockBackend::new(0));
    unbound
        .begin_release(
            SurfaceReleaseDisposition::CloseTarget,
            SurfaceReleaseDeadline::at(SurfaceClockTick::new(0)),
            SurfaceClockTick::new(0),
        )
        .expect("never-bound target needs no backend acknowledgement");
    assert!(unbound.release_complete());
    assert!(unbound.can_drop_target());
}

#[test]
fn release_start_metrics_rejection_is_terminal_for_poll_without_quarantining_another_revision() {
    let metrics = SurfaceMetrics::initial(100, 100);
    let backend = MockBackend::new(0).with_metrics_mode(support::FrameMode::Reject);
    let mut driver = NativeRenderDriver::new_opaque((), metrics, backend);
    driver.bind().expect("bind");
    let coordinates = driver.coordinates().expect("coordinates");
    let resized = SurfaceMetrics::new(
        metrics.revision().next(),
        200,
        100,
        1.0,
        fret_render::RenderTargetColorSpace::Srgb,
        true,
    )
    .expect("resized metrics");
    assert!(driver.update_metrics(resized).is_err());
    assert!(matches!(
        driver.begin_release(
            SurfaceReleaseDisposition::CloseTarget,
            SurfaceReleaseDeadline::at(SurfaceClockTick::new(2)),
            SurfaceClockTick::new(0)
        ),
        Err(NativeRenderError::ReleaseStartRejected(
            fret_render::SurfaceReleaseStartRejection::StaleMetrics
        ))
    ));
    for now in [1, 2, 3] {
        assert!(matches!(
            driver.poll_release(SurfaceClockTick::new(now)),
            Poll::Ready(Err(NativeRenderError::ReleaseStartRejected(
                fret_render::SurfaceReleaseStartRejection::StaleMetrics
            )))
        ));
        assert_eq!(
            driver
                .coordinates()
                .expect("mismatched ticket cannot isolate this binding"),
            coordinates
        );
        assert!(!driver.release_complete());
        assert!(!driver.can_drop_target());
    }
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
            SurfaceClockTick::new(0),
        )
        .expect("release");
    let error = driver
        .render_present(frame_for(coordinates, metrics, 1))
        .expect_err("render after release must reject");
    assert!(matches!(error, NativeRenderError::InvalidState(_)));
}

#[test]
fn acknowledged_rebind_preserves_target_and_advances_binding_generation() {
    let metrics = SurfaceMetrics::initial(100, 100);
    let backend = MockBackend::new(0);
    let create_surface_calls = backend.create_surface_calls.clone();
    let mut driver = NativeRenderDriver::new_opaque((), metrics, backend);
    driver.bind().expect("initial bind");
    let first = driver.coordinates().expect("initial coordinates");

    driver
        .begin_release(
            SurfaceReleaseDisposition::Rebind,
            SurfaceReleaseDeadline::at(SurfaceClockTick::new(4)),
            SurfaceClockTick::new(0),
        )
        .expect("rebind release begins");
    assert!(matches!(
        driver.poll_release(SurfaceClockTick::new(1)),
        Poll::Ready(Ok(SurfaceReleaseDisposition::Rebind))
    ));
    assert!(driver.release_complete());
    assert!(!driver.is_bound());

    driver.rebind().expect("acknowledged release can rebind");
    let second = driver.coordinates().expect("rebound coordinates");
    assert_eq!(first.target(), second.target());
    assert_eq!(first.target_generation(), second.target_generation());
    assert_eq!(
        first.binding_generation().next(),
        second.binding_generation()
    );
    assert_eq!(create_surface_calls.get(), 2);
    assert!(!driver.release_started());
    assert!(!driver.release_complete());

    let stale = driver
        .render_present(frame_for(first, metrics, 1))
        .expect_err("the released binding must stay stale");
    assert!(matches!(
        stale,
        NativeRenderError::Render(fret_render::RenderError::StaleCoordinates)
    ));
    driver
        .render_present(frame_for(second, metrics, 1))
        .expect("the fresh binding accepts new work");
}

#[test]
fn reversible_rebind_rejection_preserves_acknowledged_state_for_retry() {
    let metrics = SurfaceMetrics::initial(100, 100);
    let backend = MockBackend::new(0).with_rebind_mode(BindMode::Reject);
    let rebind_mode = backend.rebind_mode.clone();
    let mut driver = NativeRenderDriver::new_opaque((), metrics, backend);
    driver.bind().expect("initial bind");
    driver
        .begin_release(
            SurfaceReleaseDisposition::Rebind,
            SurfaceReleaseDeadline::at(SurfaceClockTick::new(4)),
            SurfaceClockTick::new(0),
        )
        .expect("rebind release begins");
    assert!(matches!(
        driver.poll_release(SurfaceClockTick::new(1)),
        Poll::Ready(Ok(SurfaceReleaseDisposition::Rebind))
    ));

    assert!(matches!(
        driver.rebind(),
        Err(NativeRenderError::BindBackend { .. })
    ));
    assert!(driver.release_complete());
    assert!(!driver.is_bound());
    assert!(driver.can_drop_target());

    rebind_mode.set(None);
    driver
        .rebind()
        .expect("a reversible bind rejection can retry");
    assert!(driver.is_bound());
    assert!(!driver.release_complete());
}

#[test]
fn panicking_rebind_keeps_the_rebound_target_quarantined() {
    let drops = std::rc::Rc::new(std::cell::Cell::new(0));
    let metrics = SurfaceMetrics::initial(100, 100);
    let backend = MockBackend::new(0).with_rebind_mode(BindMode::Panic);
    let mut driver = NativeRenderDriver::new_opaque(DropProbe(drops.clone()), metrics, backend);
    driver.bind().expect("initial bind");
    driver
        .begin_release(
            SurfaceReleaseDisposition::Rebind,
            SurfaceReleaseDeadline::at(SurfaceClockTick::new(4)),
            SurfaceClockTick::new(0),
        )
        .expect("rebind release begins");
    assert!(matches!(
        driver.poll_release(SurfaceClockTick::new(1)),
        Poll::Ready(Ok(SurfaceReleaseDisposition::Rebind))
    ));

    let error = driver
        .rebind()
        .expect_err("a backend panic must remain a typed recovery boundary");
    assert!(matches!(error, NativeRenderError::BindPanicked { .. }));
    assert!(driver.release_complete());
    assert!(!driver.is_bound());
    assert!(!driver.can_drop_target());
    assert_eq!(drops.get(), 0, "a panicking rebind retains target custody");
}

#[test]
fn rebind_requires_the_exact_acknowledged_disposition() {
    let metrics = SurfaceMetrics::initial(100, 100);
    let mut driver = NativeRenderDriver::new_opaque((), metrics, MockBackend::new(0));
    driver.bind().expect("bind");

    assert!(matches!(
        driver.rebind(),
        Err(NativeRenderError::InvalidState(_))
    ));
    driver
        .begin_release(
            SurfaceReleaseDisposition::CloseTarget,
            SurfaceReleaseDeadline::at(SurfaceClockTick::new(4)),
            SurfaceClockTick::new(0),
        )
        .expect("close release begins");
    assert!(matches!(
        driver.poll_release(SurfaceClockTick::new(1)),
        Poll::Ready(Ok(SurfaceReleaseDisposition::CloseTarget))
    ));
    assert!(matches!(
        driver.rebind(),
        Err(NativeRenderError::InvalidState(_))
    ));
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
fn fatal_initial_bind_retains_the_native_owner_lease_without_a_release_ack() {
    let drops = std::rc::Rc::new(std::cell::Cell::new(0));
    let metrics = SurfaceMetrics::initial(80, 80);
    let backend = MockBackend::new(0)
        .with_bind_mode(BindMode::Fatal)
        .with_rebind_mode(BindMode::Accept);
    assert_eq!(
        fret_render::RenderBackend::classify_error(&backend, &"mock bind fatal"),
        fret_render::BackendFailure::Fatal
    );
    let create_surface_calls = backend.create_surface_calls.clone();
    let ordinary_and_release_calls = [
        backend.services_calls.clone(),
        backend.metrics_calls.clone(),
        backend.render_calls.clone(),
        backend.present_calls.clone(),
        backend.discard_calls.clone(),
        backend.begin_release_calls.clone(),
        backend.poll_release_calls.clone(),
    ];
    let mut driver = NativeRenderDriver::new_opaque(DropProbe(drops.clone()), metrics, backend);

    let coordinates = match driver.bind() {
        Err(NativeRenderError::BindFatal {
            coordinates,
            action,
            error,
        }) => {
            assert_eq!(
                action,
                fret_render::SurfaceRecoveryAction::NativeSupervisedRestart
            );
            assert_eq!(error, "mock bind fatal");
            coordinates
        }
        other => panic!("fatal creation must retain custody in a typed bind failure: {other:?}"),
    };
    assert_eq!(coordinates.target(), driver.target_id());
    assert_eq!(coordinates.target_generation(), driver.target_generation());
    assert_eq!(
        driver.coordinates().expect("the owner retains its lease"),
        coordinates
    );
    assert_eq!(create_surface_calls.get(), 1);
    assert!(
        !driver.is_bound(),
        "failed creation produced no usable binding"
    );
    assert!(!driver.can_drop_target());
    assert!(!driver.release_started());
    assert!(!driver.release_complete());
    assert_eq!(drops.get(), 0);

    // A second backend call would accept, so retries must be stopped by the real target owner.
    for _ in 0..2 {
        assert!(matches!(
            driver.bind(),
            Err(NativeRenderError::Target(
                fret_render::SurfaceTargetError::BindingAlreadyActive
            ))
        ));
        assert_eq!(create_surface_calls.get(), 1);
        assert_eq!(driver.coordinates().unwrap(), coordinates);
    }
    assert!(matches!(
        driver.rebind(),
        Err(NativeRenderError::InvalidState(_))
    ));
    for disposition in [
        SurfaceReleaseDisposition::CloseTarget,
        SurfaceReleaseDisposition::Rebind,
    ] {
        assert!(
            driver
                .begin_release(
                    disposition,
                    SurfaceReleaseDeadline::at(SurfaceClockTick::new(4)),
                    SurfaceClockTick::new(0),
                )
                .is_err()
        );
        assert!(matches!(
            driver.poll_release(SurfaceClockTick::new(1)),
            Poll::Ready(Err(_))
        ));
        assert!(!driver.release_started());
        assert!(
            !driver.release_complete(),
            "fatal bind cannot synthesize an acknowledgement"
        );
        assert!(!driver.can_drop_target());
        assert_eq!(driver.coordinates().unwrap(), coordinates);
        assert_eq!(drops.get(), 0);
    }
    let driver = match driver.into_target() {
        Ok(_) => panic!("an unacknowledged fatal bind cannot return a disposable target"),
        Err(driver) => driver,
    };
    drop(driver);
    assert_eq!(
        drops.get(),
        0,
        "driver Drop must retain the exact native target"
    );
    assert_eq!(create_surface_calls.get(), 1);
    assert_eq!(
        ordinary_and_release_calls
            .each_ref()
            .map(|calls| calls.get()),
        [0; 7]
    );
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
fn async_fatal_bind_returns_the_original_target_without_reclaiming_its_lease() {
    struct FatalBindingBootstrap;

    impl fret_render::RenderBackendBootstrap for FatalBindingBootstrap {
        type Backend = MockBackend;
        type Error = &'static str;
        type Future = std::future::Ready<Result<Self::Backend, Self::Error>>;

        fn begin(
            &mut self,
            _target: &fret_render::BorrowedSurfaceTarget<'_>,
            _metrics: SurfaceMetrics,
        ) -> Result<Self::Future, Self::Error> {
            Ok(std::future::ready(Ok(
                MockBackend::new(0).with_bind_mode(BindMode::Fatal)
            )))
        }
    }

    let drops = std::rc::Rc::new(std::cell::Cell::new(0));
    let mut bootstrap = FatalBindingBootstrap;
    let mut pending = Box::pin(
        begin_native_render_bootstrap_opaque(
            DropProbe(drops.clone()),
            SurfaceMetrics::initial(96, 64),
            &mut bootstrap,
        )
        .expect("ready mock bootstrap starts"),
    );
    let coordinates = pending.coordinates();
    let action = pending.recovery_action();
    assert_eq!(
        action,
        fret_render::SurfaceRecoveryAction::NativeSupervisedRestart
    );
    let failure = match poll_once(pending.as_mut()) {
        Poll::Ready(Err(failure)) => failure,
        other => panic!("ready bootstrap must report its fatal bind in one poll: {other:?}"),
    };
    assert_eq!(
        failure
            .target()
            .expect("failure returns the original owner")
            .coordinates()
            .unwrap(),
        coordinates
    );
    assert!(matches!(
        failure.error(),
        NativeRenderBootstrapFailureKind::Bind(NativeRenderError::BindFatal {
            coordinates: failed,
            action: recovery,
            error,
        }) if *failed == coordinates && *recovery == action && *error == "mock bind fatal"
    ));
    let failure = match failure.try_reclaim() {
        Ok(_) => panic!("fatal binding is not a reversible bootstrap rejection"),
        Err(failure) => *failure,
    };
    let (target, error) = failure.into_parts();
    let mut target = target.expect("the recovery failure retains its exact owner");
    drop(error);
    assert_eq!(target.coordinates().unwrap(), coordinates);
    assert!(matches!(
        target.close_unbound(),
        Err(fret_render::SurfaceTargetError::BindingAlreadyActive)
    ));
    assert!(matches!(
        target.lease(),
        Err(fret_render::SurfaceTargetError::BindingAlreadyActive)
    ));
    assert_eq!(target.coordinates().unwrap(), coordinates);
    assert_eq!(drops.get(), 0);
    drop(target);
    drop(pending);
    assert_eq!(
        drops.get(),
        0,
        "fatal ready-bind custody outlives its returned error and owner"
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
