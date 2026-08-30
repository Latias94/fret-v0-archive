use fret_render::{
    BackendFailure, BorrowedSurfaceTarget, ClearColor, RenderBackend, RenderCapabilities,
    RenderCoordinator, RenderFrame, RenderFrameId, RenderFrameSource, RenderServicePort,
    SurfaceClockTick, SurfaceMetrics, SurfaceMetricsUpdate, SurfaceRecoveryAction,
    SurfaceReleaseDeadline, SurfaceReleaseDisposition, SurfaceTargetOwner,
};
use std::cell::Cell;
use std::rc::Rc;
use std::task::Poll;

struct MockBackend {
    release_polls: u8,
    render_failure: Rc<Cell<Option<BackendFailure>>>,
    services: fret_render::NullRenderServices,
}

unsafe impl RenderBackend for MockBackend {
    type Surface = ();
    type PreparedFrame = RenderFrameId;
    type Error = &'static str;

    fn capabilities(&self) -> RenderCapabilities {
        RenderCapabilities::default()
    }

    fn services(&mut self) -> &mut dyn RenderServicePort {
        &mut self.services
    }

    fn create_surface(
        &mut self,
        _target: &BorrowedSurfaceTarget<'_>,
        _metrics: SurfaceMetrics,
    ) -> Result<Self::Surface, Self::Error> {
        Ok(())
    }

    fn update_metrics(
        &mut self,
        _surface: &mut Self::Surface,
        _update: SurfaceMetricsUpdate,
    ) -> Result<(), Self::Error> {
        Ok(())
    }

    fn render(
        &mut self,
        _surface: &mut Self::Surface,
        frame: RenderFrame<'_>,
    ) -> Result<Self::PreparedFrame, Self::Error> {
        if self.render_failure.get().is_some() {
            return Err("render failed");
        }
        Ok(frame.frame_id())
    }

    fn present(
        &mut self,
        _surface: &mut Self::Surface,
        _prepared: Self::PreparedFrame,
    ) -> Result<(), Self::Error> {
        Ok(())
    }

    fn discard(&mut self, _prepared: Self::PreparedFrame) {}

    fn classify_error(&self, _error: &Self::Error) -> BackendFailure {
        self.render_failure
            .get()
            .unwrap_or(BackendFailure::Transient)
    }

    fn begin_release(&mut self, _surface: &mut Self::Surface) -> Result<(), Self::Error> {
        Ok(())
    }

    fn poll_release(&mut self, _surface: &mut Self::Surface) -> Poll<Result<(), Self::Error>> {
        if self.release_polls > 0 {
            self.release_polls -= 1;
            Poll::Pending
        } else {
            Poll::Ready(Ok(()))
        }
    }
}

#[test]
fn stale_frame_and_release_coordinates_fail_closed() {
    let mut owner = SurfaceTargetOwner::new_opaque(
        (),
        SurfaceMetrics::initial(320, 200),
        SurfaceRecoveryAction::NativeSupervisedRestart,
    );
    let lease = owner.lease().expect("lease");
    let mut coordinator = RenderCoordinator::new(MockBackend {
        release_polls: 1,
        render_failure: Rc::new(Cell::new(None)),
        services: fret_render::NullRenderServices,
    });
    owner
        .with_target_thread(|token| coordinator.bind(&token, lease))
        .expect("target thread")
        .expect("bind");

    let coordinates = coordinator.coordinates().expect("coordinates");
    let scene = fret_core::Scene::default();
    let stale = RenderFrame::new(
        fret_render::SurfaceCoordinates::new(
            coordinates.target(),
            coordinates.target_generation(),
            coordinates.binding_generation().next(),
        ),
        RenderFrameId::first(),
        RenderFrameSource::FlatCompat { scene: &scene },
        ClearColor::default(),
        SurfaceMetrics::initial(320, 200),
    );
    assert!(matches!(
        coordinator.render(stale),
        Err(fret_render::RenderError::StaleCoordinates)
    ));

    let resized_metrics = SurfaceMetrics::new(
        SurfaceMetrics::initial(320, 200).revision().next(),
        640,
        400,
        2.0,
        fret_render::RenderTargetColorSpace::Srgb,
        true,
    )
    .expect("resized metrics");
    let stale_metrics = RenderFrame::new(
        coordinates,
        RenderFrameId::first(),
        RenderFrameSource::FlatCompat { scene: &scene },
        ClearColor::default(),
        resized_metrics,
    );
    assert!(matches!(
        coordinator.render(stale_metrics),
        Err(fret_render::RenderError::MetricsMismatch)
    ));

    let frame = RenderFrame::new(
        coordinates,
        RenderFrameId::first(),
        RenderFrameSource::FlatCompat { scene: &scene },
        ClearColor::default(),
        SurfaceMetrics::initial(320, 200),
    );
    let ticket = coordinator.render(frame).expect("render");
    assert!(matches!(
        coordinator.render(frame),
        Err(fret_render::RenderError::PresentationPending)
    ));
    coordinator.present(ticket).expect("present");
    assert!(matches!(
        coordinator.render(frame),
        Err(fret_render::RenderError::StaleFrame)
    ));

    let release = owner
        .begin_release(
            SurfaceReleaseDisposition::CloseTarget,
            SurfaceReleaseDeadline::at(SurfaceClockTick::new(20)),
        )
        .expect("release");
    coordinator.begin_release(release).expect("begin release");
    assert!(matches!(
        coordinator.poll_release(SurfaceClockTick::new(10)),
        Poll::Pending
    ));
    let ack = match coordinator.poll_release(SurfaceClockTick::new(11)) {
        Poll::Ready(Ok(ack)) => ack,
        other => panic!("expected release ack, got {other:?}"),
    };
    owner.accept_release_ack(ack).expect("accept ack");
}

#[test]
fn already_bound_rejection_returns_the_unaccepted_lease() {
    let mut first = SurfaceTargetOwner::new_opaque(
        (),
        SurfaceMetrics::initial(320, 200),
        SurfaceRecoveryAction::NativeSupervisedRestart,
    );
    let first_lease = first.lease().expect("first lease");
    let mut coordinator = RenderCoordinator::new(MockBackend {
        release_polls: 0,
        render_failure: Rc::new(Cell::new(None)),
        services: fret_render::NullRenderServices,
    });
    first
        .with_target_thread(|token| coordinator.bind(&token, first_lease))
        .expect("first target thread")
        .expect("first bind");

    let mut second = SurfaceTargetOwner::new_opaque(
        (),
        SurfaceMetrics::initial(640, 480),
        SurfaceRecoveryAction::WebFullReload,
    );
    let second_lease = second.lease().expect("second lease");
    let rejected = second
        .with_target_thread(|token| coordinator.bind(&token, second_lease))
        .expect("second target thread")
        .expect_err("coordinator is already bound");
    let fret_render::BindError::AlreadyBound(second_lease) = rejected else {
        panic!("expected the rejected lease to be returned")
    };
    second
        .abort_unaccepted_lease(second_lease)
        .expect("second owner recovers lease");
}

#[test]
fn surface_loss_requires_release_and_a_fresh_target_generation() {
    let mut owner = SurfaceTargetOwner::new_opaque(
        (),
        SurfaceMetrics::initial(320, 200),
        SurfaceRecoveryAction::NativeSupervisedRestart,
    );
    let lease = owner.lease().expect("lease");
    let first = lease.coordinates();
    let render_failure = Rc::new(Cell::new(Some(BackendFailure::RebindRequired)));
    let mut coordinator = RenderCoordinator::new(MockBackend {
        release_polls: 0,
        render_failure: Rc::clone(&render_failure),
        services: fret_render::NullRenderServices,
    });
    owner
        .with_target_thread(|token| coordinator.bind(&token, lease))
        .expect("target thread")
        .expect("bind");

    let scene = fret_core::Scene::default();
    let frame = RenderFrame::new(
        first,
        RenderFrameId::first(),
        RenderFrameSource::FlatCompat { scene: &scene },
        ClearColor::default(),
        SurfaceMetrics::initial(320, 200),
    );
    assert!(matches!(
        coordinator.render(frame),
        Err(fret_render::RenderError::Backend {
            failure: BackendFailure::RebindRequired,
            error: "render failed",
        })
    ));
    render_failure.set(None);
    assert!(matches!(
        coordinator.render(frame),
        Err(fret_render::RenderError::RebindRequired)
    ));

    let release = owner
        .begin_release(
            SurfaceReleaseDisposition::Rebind,
            SurfaceReleaseDeadline::at(SurfaceClockTick::new(10)),
        )
        .expect("release");
    coordinator.begin_release(release).expect("begin release");
    let ack = match coordinator.poll_release(SurfaceClockTick::new(1)) {
        Poll::Ready(Ok(ack)) => ack,
        other => panic!("expected release acknowledgement, got {other:?}"),
    };
    owner.accept_release_ack(ack).expect("accept ack");
    let mut owner = owner
        .recreate_opaque((), SurfaceMetrics::initial(640, 480))
        .expect("recreate target");
    let lease = owner.lease().expect("fresh lease");
    let recreated = lease.coordinates();
    assert_eq!(recreated.target(), first.target());
    assert_ne!(recreated.target_generation(), first.target_generation());
    assert_ne!(recreated.binding_generation(), first.binding_generation());
    owner.abort_unaccepted_lease(lease).expect("abort lease");
}

#[test]
fn release_timeout_quarantines_without_dropping_target() {
    let drops = Rc::new(Cell::new(0));
    let mut owner = SurfaceTargetOwner::new_opaque(
        DropProbe(Rc::clone(&drops)),
        SurfaceMetrics::initial(320, 200),
        SurfaceRecoveryAction::WebFullReload,
    );
    let lease = owner.lease().expect("lease");
    let mut coordinator = RenderCoordinator::new(MockBackend {
        release_polls: 10,
        render_failure: Rc::new(Cell::new(None)),
        services: fret_render::NullRenderServices,
    });
    owner
        .with_target_thread(|token| coordinator.bind(&token, lease))
        .expect("target thread")
        .expect("bind");
    let release = owner
        .begin_release(
            SurfaceReleaseDisposition::CloseTarget,
            SurfaceReleaseDeadline::at(SurfaceClockTick::new(1)),
        )
        .expect("release");
    coordinator.begin_release(release).expect("begin release");
    assert!(matches!(
        coordinator.poll_release(SurfaceClockTick::new(1)),
        Poll::Ready(Err(fret_render::SurfaceReleaseFailure::TimedOut {
            action: SurfaceRecoveryAction::WebFullReload,
            ..
        }))
    ));
    drop(coordinator);
    drop(owner);
    assert_eq!(drops.get(), 0);
}

#[test]
fn explicit_presentation_quarantine_retains_target_and_detaches_binding() {
    let drops = Rc::new(Cell::new(0));
    let mut owner = SurfaceTargetOwner::new_opaque(
        DropProbe(Rc::clone(&drops)),
        SurfaceMetrics::initial(320, 200),
        SurfaceRecoveryAction::WebFullReload,
    );
    let lease = owner.lease().expect("lease");
    let mut coordinator = RenderCoordinator::new(MockBackend {
        release_polls: 0,
        render_failure: Rc::new(Cell::new(None)),
        services: fret_render::NullRenderServices,
    });
    owner
        .with_target_thread(|token| coordinator.bind(&token, lease))
        .expect("target thread")
        .expect("bind");

    let coordinates = coordinator.coordinates().expect("coordinates");
    let scene = fret_core::Scene::default();
    let frame = RenderFrame::new(
        coordinates,
        RenderFrameId::first(),
        RenderFrameSource::FlatCompat { scene: &scene },
        ClearColor::default(),
        SurfaceMetrics::initial(320, 200),
    );
    let ticket = coordinator.render(frame).expect("render");
    coordinator
        .quarantine_pending_presentation(&ticket)
        .expect("exact presentation quarantine");

    assert_eq!(coordinator.coordinates(), None);
    assert_eq!(coordinator.quarantined_count(), 1);
    drop(coordinator);
    drop(owner);
    assert_eq!(drops.get(), 0, "quarantine must retain the target");
}

#[test]
fn release_start_rejection_returns_the_exact_ticket_to_the_bound_coordinator() {
    let mut owner = SurfaceTargetOwner::new_opaque(
        (),
        SurfaceMetrics::initial(320, 200),
        SurfaceRecoveryAction::NativeSupervisedRestart,
    );
    let lease = owner.lease().expect("lease");
    let mut bound = RenderCoordinator::new(MockBackend {
        release_polls: 0,
        render_failure: Rc::new(Cell::new(None)),
        services: fret_render::NullRenderServices,
    });
    owner
        .with_target_thread(|token| bound.bind(&token, lease))
        .expect("target thread")
        .expect("bind");

    let mut foreign = RenderCoordinator::new(MockBackend {
        release_polls: 0,
        render_failure: Rc::new(Cell::new(None)),
        services: fret_render::NullRenderServices,
    });
    let ticket = owner
        .begin_release(
            SurfaceReleaseDisposition::CloseTarget,
            SurfaceReleaseDeadline::at(SurfaceClockTick::new(10)),
        )
        .expect("release ticket");
    let rejected = foreign
        .begin_release(ticket)
        .expect_err("an unbound coordinator must reject the ticket");
    let fret_render::SurfaceReleaseStartError::Rejected(rejected) = rejected else {
        panic!("expected a typed preflight rejection")
    };
    assert_eq!(
        rejected.reason,
        fret_render::SurfaceReleaseStartRejection::NoBinding
    );
    bound
        .begin_release(rejected.ticket)
        .expect("the originating coordinator accepts the returned ticket");
    let ack = match bound.poll_release(SurfaceClockTick::new(1)) {
        Poll::Ready(Ok(ack)) => ack,
        other => panic!("expected release acknowledgement, got {other:?}"),
    };
    owner.accept_release_ack(ack).expect("accept ack");
}

struct DropProbe(Rc<Cell<u32>>);

impl Drop for DropProbe {
    fn drop(&mut self) {
        self.0.set(self.0.get() + 1);
    }
}
