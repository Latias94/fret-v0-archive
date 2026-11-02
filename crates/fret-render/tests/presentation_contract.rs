use fret_render::{
    BackendFailure, BorrowedSurfaceTarget, ClearColor, RenderBackend, RenderCapabilities,
    RenderCoordinator, RenderErrorDisposition, RenderFrame, RenderFrameId, RenderFrameSource,
    RenderServicePort, SurfaceClockTick, SurfaceMetrics, SurfaceMetricsUpdate,
    SurfaceRecoveryAction, SurfaceReleaseDeadline, SurfaceReleaseDisposition,
    SurfaceReleaseFailure, SurfaceReleaseStartError, SurfaceReleaseStartRejection,
    SurfaceTargetError, SurfaceTargetOwner,
};
use std::cell::Cell;
use std::rc::Rc;
use std::task::Poll;

#[path = "presentation_contract/backend_health.rs"]
mod backend_health;

struct MockBackend {
    release_polls: u8,
    render_failure: Rc<Cell<Option<BackendFailure>>>,
    services: fret_render::NullRenderServices,
    probes: Option<Rc<BackendProbes>>,
}

#[derive(Clone, Copy, Default)]
enum BackendHealth {
    #[default]
    Ready,
    Fatal,
    Transient,
    RebindRequired,
    Panicking,
}

#[derive(Default)]
struct BackendProbes {
    create_failure: Cell<Option<BackendFailure>>,
    surface_creates: Cell<u32>,
    retained_surfaces: Cell<u32>,
    health: Cell<BackendHealth>,
    health_checks: Cell<u32>,
    error_classifications: Cell<u32>,
    render_error_classifications: Cell<u32>,
    classifier_panics: Cell<bool>,
    renders: Cell<u32>,
    service_accesses: Cell<u32>,
    surface_drops: Rc<Cell<u32>>,
    prepared_drops: Rc<Cell<u32>>,
    release_starts: Cell<u32>,
    release_polls: Cell<u32>,
    presents: Cell<u32>,
    discards: Cell<u32>,
    discarded_frame_id: Cell<Option<RenderFrameId>>,
}

unsafe impl RenderBackend for MockBackend {
    type Surface = Option<DropProbe>;
    type PreparedFrame = (RenderFrameId, Option<DropProbe>);
    type Error = &'static str;

    fn check_health(&mut self) -> Result<(), Self::Error> {
        let Some(probes) = &self.probes else {
            return Ok(());
        };
        probes.health_checks.set(probes.health_checks.get() + 1);
        match probes.health.get() {
            BackendHealth::Ready => Ok(()),
            BackendHealth::Fatal => Err("fatal health failure"),
            BackendHealth::Transient => Err("transient health failure"),
            BackendHealth::RebindRequired => Err("rebind health failure"),
            BackendHealth::Panicking => panic!("health check panicked"),
        }
    }

    fn capabilities(&self) -> RenderCapabilities {
        RenderCapabilities::default()
    }

    fn services(&mut self) -> &mut dyn RenderServicePort {
        if let Some(probes) = &self.probes {
            probes
                .service_accesses
                .set(probes.service_accesses.get() + 1);
        }
        &mut self.services
    }

    fn create_surface(
        &mut self,
        _target: &BorrowedSurfaceTarget<'_>,
        _metrics: SurfaceMetrics,
    ) -> Result<Self::Surface, Self::Error> {
        let surface = self
            .probes
            .as_ref()
            .map(|probes| DropProbe(Rc::clone(&probes.surface_drops)));
        if let Some(probes) = &self.probes {
            probes.surface_creates.set(probes.surface_creates.get() + 1);
            match probes.create_failure.get() {
                Some(BackendFailure::Fatal) => {
                    // Model a backend retaining an acquired surface after a late fatal error.
                    let _ = Box::leak(Box::new(surface));
                    probes
                        .retained_surfaces
                        .set(probes.retained_surfaces.get() + 1);
                    return Err("fatal create failure");
                }
                Some(BackendFailure::Transient) => return Err("transient create failure"),
                Some(BackendFailure::RebindRequired) => return Err("rebind create failure"),
                None => {}
            }
        }
        Ok(surface)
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
        if let Some(probes) = &self.probes {
            probes.renders.set(probes.renders.get() + 1);
        }
        if self.render_failure.get().is_some() {
            return Err("render failed");
        }
        Ok((
            frame.frame_id(),
            self.probes
                .as_ref()
                .map(|probes| DropProbe(Rc::clone(&probes.prepared_drops))),
        ))
    }

    fn present(
        &mut self,
        _surface: &mut Self::Surface,
        _prepared: Self::PreparedFrame,
    ) -> Result<(), Self::Error> {
        if let Some(probes) = &self.probes {
            probes.presents.set(probes.presents.get() + 1);
        }
        Ok(())
    }

    fn discard(&mut self, prepared: Self::PreparedFrame) {
        if let Some(probes) = &self.probes {
            probes.discards.set(probes.discards.get() + 1);
            probes.discarded_frame_id.set(Some(prepared.0));
        }
    }

    fn classify_error(&self, error: &Self::Error) -> BackendFailure {
        if let Some(probes) = &self.probes {
            probes
                .error_classifications
                .set(probes.error_classifications.get() + 1);
            assert!(!probes.classifier_panics.get(), "error classifier panicked");
        }
        match *error {
            "fatal health failure" | "fatal create failure" => BackendFailure::Fatal,
            "transient health failure" | "transient create failure" => BackendFailure::Transient,
            "rebind health failure" | "rebind create failure" => BackendFailure::RebindRequired,
            _ => self
                .render_failure
                .get()
                .unwrap_or(BackendFailure::Transient),
        }
    }

    fn begin_release(&mut self, _surface: &mut Self::Surface) -> Result<(), Self::Error> {
        if let Some(probes) = &self.probes {
            probes.release_starts.set(probes.release_starts.get() + 1);
        }
        Ok(())
    }

    fn poll_release(&mut self, _surface: &mut Self::Surface) -> Poll<Result<(), Self::Error>> {
        if let Some(probes) = &self.probes {
            probes.release_polls.set(probes.release_polls.get() + 1);
        }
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
        probes: None,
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
    coordinator
        .begin_release(release, SurfaceClockTick::new(0))
        .expect("begin release");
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
        probes: None,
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
        probes: None,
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
    coordinator
        .begin_release(release, SurfaceClockTick::new(0))
        .expect("begin release");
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
        probes: None,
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
    coordinator
        .begin_release(release, SurfaceClockTick::new(0))
        .expect("begin release");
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
        probes: None,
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
fn pending_presentation_release_start_at_original_deadline_quarantines_without_drops() {
    let target_drops = Rc::new(Cell::new(0));
    let probes = Rc::new(BackendProbes::default());
    let metrics = SurfaceMetrics::initial(320, 200);
    let mut owner = SurfaceTargetOwner::new_opaque(
        DropProbe(Rc::clone(&target_drops)),
        metrics,
        SurfaceRecoveryAction::WebFullReload,
    );
    let lease = owner.lease().expect("lease");
    let coordinates = lease.coordinates();
    let mut coordinator = RenderCoordinator::new(MockBackend {
        release_polls: 0,
        render_failure: Rc::new(Cell::new(None)),
        services: fret_render::NullRenderServices,
        probes: Some(Rc::clone(&probes)),
    });
    owner
        .with_target_thread(|token| coordinator.bind(&token, lease))
        .expect("target thread")
        .expect("bind");

    let scene = fret_core::Scene::default();
    let frame = RenderFrame::new(
        coordinates,
        RenderFrameId::first(),
        RenderFrameSource::FlatCompat { scene: &scene },
        ClearColor::default(),
        metrics,
    );
    let presentation = coordinator.render(frame).expect("pending presentation");
    let deadline = SurfaceReleaseDeadline::at(SurfaceClockTick::new(10));
    let ticket = owner
        .begin_release(SurfaceReleaseDisposition::CloseTarget, deadline)
        .expect("release ticket");
    let rejected = coordinator
        .begin_release(ticket, SurfaceClockTick::new(9))
        .expect_err("the exact presentation is still pending before the deadline");
    let SurfaceReleaseStartError::Rejected(rejected) = rejected else {
        panic!("expected the original release ticket before the deadline")
    };
    assert_eq!(
        rejected.reason,
        SurfaceReleaseStartRejection::PresentationPending
    );
    assert_eq!(rejected.ticket.deadline(), deadline);

    let error = coordinator
        .begin_release(rejected.ticket, SurfaceClockTick::new(10))
        .expect_err("the original deadline expires even while presentation stays pending");
    assert!(matches!(
        error,
        SurfaceReleaseStartError::TimedOut {
            coordinates: timed_out_coordinates,
            action: SurfaceRecoveryAction::WebFullReload,
        } if timed_out_coordinates == coordinates
    ));
    assert_eq!(coordinator.coordinates(), None);
    assert_eq!(coordinator.quarantined_count(), 1);
    assert!(matches!(
        coordinator.poll_release(SurfaceClockTick::new(10)),
        Poll::Ready(Err(SurfaceReleaseFailure::NoPendingRelease))
    ));
    assert_eq!(owner.coordinates(), Ok(coordinates));
    assert_eq!(
        owner.close_unbound(),
        Err(SurfaceTargetError::ReleaseAlreadyPending)
    );
    assert_eq!(target_drops.get(), 0);
    assert_eq!(probes.surface_drops.get(), 0);
    assert_eq!(probes.prepared_drops.get(), 0);

    assert_eq!(presentation.coordinates(), coordinates);
    drop(coordinator);
    drop(owner);
    assert_eq!(target_drops.get(), 0, "quarantine must retain the target");
    assert_eq!(
        probes.surface_drops.get(),
        0,
        "quarantine must retain the surface"
    );
    assert_eq!(
        probes.prepared_drops.get(),
        0,
        "quarantine must retain the prepared frame"
    );
    assert_eq!(probes.release_starts.get(), 0);
    assert_eq!(probes.release_polls.get(), 0);
    assert_eq!(probes.presents.get(), 0);
    assert_eq!(probes.discards.get(), 0);
}

#[test]
fn expired_foreign_coordinates_and_stale_metrics_preserve_the_pending_presentation() {
    let target_drops = Rc::new(Cell::new(0));
    let probes = Rc::new(BackendProbes::default());
    let original_metrics = SurfaceMetrics::initial(320, 200);
    let mut owner = SurfaceTargetOwner::new_opaque(
        DropProbe(Rc::clone(&target_drops)),
        original_metrics,
        SurfaceRecoveryAction::NativeSupervisedRestart,
    );
    let lease = owner.lease().expect("lease");
    let coordinates = lease.coordinates();
    let mut coordinator = RenderCoordinator::new(MockBackend {
        release_polls: 0,
        render_failure: Rc::new(Cell::new(None)),
        services: fret_render::NullRenderServices,
        probes: Some(Rc::clone(&probes)),
    });
    owner
        .with_target_thread(|token| coordinator.bind(&token, lease))
        .expect("target thread")
        .expect("bind");
    let current_metrics = SurfaceMetrics::new(
        original_metrics.revision().next(),
        640,
        400,
        2.0,
        fret_render::RenderTargetColorSpace::Srgb,
        true,
    )
    .expect("current renderer metrics");
    // Model a stale host snapshot after the renderer has accepted a newer metrics revision.
    owner
        .with_target_thread(|token| {
            coordinator.update_metrics(
                &token,
                SurfaceMetricsUpdate::new(coordinates, current_metrics),
            )
        })
        .expect("target thread")
        .expect("update renderer metrics");
    let scene = fret_core::Scene::default();
    let frame = RenderFrame::new(
        coordinates,
        RenderFrameId::first(),
        RenderFrameSource::FlatCompat { scene: &scene },
        ClearColor::default(),
        current_metrics,
    );
    let presentation = coordinator
        .render(frame)
        .expect("pending current presentation");

    let deadline = SurfaceReleaseDeadline::at(SurfaceClockTick::new(10));
    let mut foreign_owner =
        SurfaceTargetOwner::new_opaque((), original_metrics, SurfaceRecoveryAction::WebFullReload);
    let foreign_lease = foreign_owner.lease().expect("foreign lease");
    let foreign_coordinates = foreign_lease.coordinates();
    let foreign_ticket = foreign_owner
        .begin_release(SurfaceReleaseDisposition::CloseTarget, deadline)
        .expect("authentic foreign release ticket");
    let rejected = coordinator
        .begin_release(foreign_ticket, SurfaceClockTick::new(10))
        .expect_err("an expired foreign ticket cannot authorize recovery of the current binding");
    let SurfaceReleaseStartError::Rejected(foreign_rejected) = rejected else {
        panic!("expected a foreign-coordinate rejection before the deadline check")
    };
    assert_eq!(
        foreign_rejected.reason,
        SurfaceReleaseStartRejection::StaleCoordinates
    );
    assert_eq!(foreign_rejected.ticket.coordinates(), foreign_coordinates);
    assert_eq!(
        foreign_rejected.ticket.metrics_revision(),
        original_metrics.revision()
    );
    assert_eq!(foreign_rejected.ticket.deadline(), deadline);
    assert_eq!(coordinator.coordinates(), Some(coordinates));
    assert_eq!(coordinator.quarantined_count(), 0);

    let stale_ticket = owner
        .begin_release(SurfaceReleaseDisposition::CloseTarget, deadline)
        .expect("authentic release ticket from the stale owner snapshot");
    assert_eq!(stale_ticket.coordinates(), coordinates);
    assert_ne!(stale_ticket.metrics_revision(), current_metrics.revision());
    let rejected = coordinator
        .begin_release(stale_ticket, SurfaceClockTick::new(10))
        .expect_err("expired stale metrics cannot authorize recovery of the current binding");
    let SurfaceReleaseStartError::Rejected(stale_rejected) = rejected else {
        panic!("expected a stale-metrics rejection before the deadline check")
    };
    assert_eq!(
        stale_rejected.reason,
        SurfaceReleaseStartRejection::StaleMetrics
    );
    assert_eq!(stale_rejected.ticket.coordinates(), coordinates);
    assert_eq!(
        stale_rejected.ticket.metrics_revision(),
        original_metrics.revision()
    );
    assert_eq!(stale_rejected.ticket.deadline(), deadline);
    assert_eq!(coordinator.coordinates(), Some(coordinates));
    assert_eq!(coordinator.quarantined_count(), 0);
    assert!(matches!(
        coordinator.poll_release(SurfaceClockTick::new(10)),
        Poll::Ready(Err(SurfaceReleaseFailure::NoPendingRelease))
    ));
    assert_eq!(probes.release_starts.get(), 0);
    assert_eq!(probes.release_polls.get(), 0);
    assert_eq!(probes.presents.get(), 0);
    assert_eq!(probes.discards.get(), 0);
    assert_eq!(target_drops.get(), 0);
    assert_eq!(probes.surface_drops.get(), 0);
    assert_eq!(probes.prepared_drops.get(), 0);

    let outcome = coordinator
        .present(presentation)
        .expect("the current presentation is intact");
    assert_eq!(outcome.frame_id, RenderFrameId::first());
    assert_eq!(outcome.metrics_revision, current_metrics.revision());
    assert_eq!(coordinator.coordinates(), Some(coordinates));
    assert_eq!(coordinator.quarantined_count(), 0);
    assert_eq!(probes.presents.get(), 1);
    assert_eq!(probes.prepared_drops.get(), 1);
    drop(coordinator);
    drop(owner);
    assert_eq!(probes.surface_drops.get(), 1);
    assert_eq!(
        target_drops.get(),
        0,
        "rejected starts cannot acknowledge release"
    );
}

#[test]
fn release_start_rejection_returns_the_exact_ticket_to_the_bound_coordinator() {
    let target_drops = Rc::new(Cell::new(0));
    let probes = Rc::new(BackendProbes::default());
    let metrics = SurfaceMetrics::initial(320, 200);
    let mut owner = SurfaceTargetOwner::new_opaque(
        DropProbe(Rc::clone(&target_drops)),
        metrics,
        SurfaceRecoveryAction::NativeSupervisedRestart,
    );
    let lease = owner.lease().expect("lease");
    let coordinates = lease.coordinates();
    let mut bound = RenderCoordinator::new(MockBackend {
        release_polls: 0,
        render_failure: Rc::new(Cell::new(None)),
        services: fret_render::NullRenderServices,
        probes: Some(Rc::clone(&probes)),
    });
    owner
        .with_target_thread(|token| bound.bind(&token, lease))
        .expect("target thread")
        .expect("bind");

    let scene = fret_core::Scene::default();
    let frame = RenderFrame::new(
        coordinates,
        RenderFrameId::first(),
        RenderFrameSource::FlatCompat { scene: &scene },
        ClearColor::default(),
        metrics,
    );
    let presentation = bound.render(frame).expect("pending presentation");
    let mut foreign = RenderCoordinator::new(MockBackend {
        release_polls: 0,
        render_failure: Rc::new(Cell::new(None)),
        services: fret_render::NullRenderServices,
        probes: None,
    });
    let deadline = SurfaceReleaseDeadline::at(SurfaceClockTick::new(10));
    let ticket = owner
        .begin_release(SurfaceReleaseDisposition::CloseTarget, deadline)
        .expect("release ticket");
    let rejected = foreign
        .begin_release(ticket, SurfaceClockTick::new(0))
        .expect_err("an unbound coordinator must reject the ticket");
    let SurfaceReleaseStartError::Rejected(rejected) = rejected else {
        panic!("expected a typed preflight rejection")
    };
    assert_eq!(rejected.reason, SurfaceReleaseStartRejection::NoBinding);
    let rejected = bound
        .begin_release(rejected.ticket, SurfaceClockTick::new(0))
        .expect_err("the exact pending presentation must return the release ticket");
    let SurfaceReleaseStartError::Rejected(rejected) = rejected else {
        panic!("expected the same move-only release ticket while presentation is pending")
    };
    assert_eq!(
        rejected.reason,
        SurfaceReleaseStartRejection::PresentationPending
    );
    assert_eq!(rejected.ticket.coordinates(), coordinates);
    assert_eq!(rejected.ticket.metrics_revision(), metrics.revision());
    assert_eq!(
        rejected.ticket.disposition(),
        SurfaceReleaseDisposition::CloseTarget
    );
    assert_eq!(rejected.ticket.deadline(), deadline);
    assert_eq!(
        rejected.ticket.recovery_action(),
        SurfaceRecoveryAction::NativeSupervisedRestart
    );
    assert_eq!(bound.coordinates(), Some(coordinates));
    assert_eq!(bound.quarantined_count(), 0);
    assert!(matches!(
        bound.poll_release(SurfaceClockTick::new(0)),
        Poll::Ready(Err(SurfaceReleaseFailure::NoPendingRelease))
    ));
    assert_eq!(probes.release_starts.get(), 0);
    assert_eq!(probes.release_polls.get(), 0);
    assert_eq!(probes.presents.get(), 0);
    assert_eq!(probes.discards.get(), 0);
    assert_eq!(target_drops.get(), 0);
    assert_eq!(probes.surface_drops.get(), 0);
    assert_eq!(probes.prepared_drops.get(), 0);

    let outcome = bound
        .present(presentation)
        .expect("finish the exact pending presentation");
    assert_eq!(outcome.frame_id, RenderFrameId::first());
    assert_eq!(outcome.metrics_revision, metrics.revision());
    bound
        .begin_release(rejected.ticket, SurfaceClockTick::new(9))
        .expect("the originating coordinator accepts the returned ticket");
    let ack = match bound.poll_release(SurfaceClockTick::new(9)) {
        Poll::Ready(Ok(ack)) => ack,
        other => panic!("expected release acknowledgement, got {other:?}"),
    };
    assert_eq!(ack.coordinates(), coordinates);
    assert_eq!(ack.metrics_revision(), metrics.revision());
    assert_eq!(ack.disposition(), SurfaceReleaseDisposition::CloseTarget);
    assert_eq!(
        owner.accept_release_ack(ack).expect("accept the exact ack"),
        SurfaceReleaseDisposition::CloseTarget
    );
    assert!(matches!(owner.lease(), Err(SurfaceTargetError::Closed)));
    assert_eq!(bound.coordinates(), None);
    assert_eq!(bound.quarantined_count(), 0);
    drop(bound);
    drop(owner);
    assert_eq!(target_drops.get(), 1);
    assert_eq!(probes.surface_drops.get(), 1);
    assert_eq!(probes.prepared_drops.get(), 1);
    assert_eq!(probes.release_starts.get(), 1);
    assert_eq!(probes.release_polls.get(), 1);
    assert_eq!(probes.presents.get(), 1);
    assert_eq!(probes.discards.get(), 0);
}

struct DropProbe(Rc<Cell<u32>>);

impl Drop for DropProbe {
    fn drop(&mut self) {
        self.0.set(self.0.get() + 1);
    }
}
