use super::*;

#[path = "render_disposition.rs"]
mod render_disposition;

struct BoundFixture<B: RenderBackend = MockBackend> {
    owner: SurfaceTargetOwner,
    coordinator: RenderCoordinator<B>,
    probes: Rc<BackendProbes>,
    render_failure: Rc<Cell<Option<BackendFailure>>>,
    target_drops: Rc<Cell<u32>>,
}

impl BoundFixture {
    fn new(action: SurfaceRecoveryAction) -> Self {
        Self::with_backend(action, |backend| backend)
    }
}

impl<B: RenderBackend> BoundFixture<B> {
    fn with_backend(action: SurfaceRecoveryAction, wrap: impl FnOnce(MockBackend) -> B) -> Self {
        let target_drops = Rc::new(Cell::new(0));
        let probes = Rc::new(BackendProbes::default());
        let render_failure = Rc::new(Cell::new(None));
        let mut owner = SurfaceTargetOwner::new_opaque(
            DropProbe(Rc::clone(&target_drops)),
            SurfaceMetrics::initial(320, 200),
            action,
        );
        let lease = owner.lease().expect("owner-issued lease");
        let mut coordinator = RenderCoordinator::new(wrap(MockBackend {
            release_polls: 0,
            render_failure: Rc::clone(&render_failure),
            services: fret_render::NullRenderServices,
            probes: Some(Rc::clone(&probes)),
        }));
        owner
            .with_target_thread(|token| coordinator.bind(&token, lease))
            .expect("target thread")
            .expect("bind the owner-issued lease");
        Self {
            owner,
            coordinator,
            probes,
            render_failure,
            target_drops,
        }
    }

    fn first_frame<'scene>(&self, scene: &'scene fret_core::Scene) -> RenderFrame<'scene> {
        RenderFrame::new(
            self.coordinator.coordinates().expect("bound coordinates"),
            RenderFrameId::first(),
            RenderFrameSource::FlatCompat { scene },
            ClearColor::default(),
            SurfaceMetrics::initial(320, 200),
        )
    }
}

#[test]
fn fatal_create_retention_quarantines_lease_without_returning_abort_authority() {
    let target_drops = Rc::new(Cell::new(0));
    let probes = Rc::new(BackendProbes::default());
    probes.create_failure.set(Some(BackendFailure::Fatal));
    let metrics = SurfaceMetrics::initial(320, 200);
    let action = SurfaceRecoveryAction::NativeSupervisedRestart;
    let mut owner =
        SurfaceTargetOwner::new_opaque(DropProbe(Rc::clone(&target_drops)), metrics, action);
    let lease = owner.lease().expect("owner-issued lease");
    let coordinates = lease.coordinates();
    let mut coordinator = RenderCoordinator::new(MockBackend {
        release_polls: 0,
        render_failure: Rc::new(Cell::new(None)),
        services: fret_render::NullRenderServices,
        probes: Some(Rc::clone(&probes)),
    });

    let error = owner
        .with_target_thread(|token| coordinator.bind(&token, lease))
        .expect("target thread")
        .expect_err("a retained surface requires fatal bind custody");
    assert!(matches!(
        error,
        fret_render::BindError::BackendFatal {
            coordinates: failed_coordinates,
            action: recovery_action,
            error: "fatal create failure",
        } if failed_coordinates == coordinates && recovery_action == action
    ));
    assert_eq!(coordinator.coordinates(), None);
    assert_eq!(coordinator.quarantined_count(), 1);
    assert_eq!(probes.surface_creates.get(), 1);
    assert_eq!(probes.retained_surfaces.get(), 1);
    assert_eq!(probes.surface_drops.get(), 0);
    assert_eq!(target_drops.get(), 0);
    assert_eq!(owner.coordinates(), Ok(coordinates));
    assert_eq!(
        owner.close_unbound(),
        Err(SurfaceTargetError::BindingAlreadyActive)
    );
    assert!(matches!(
        owner.lease(),
        Err(SurfaceTargetError::BindingAlreadyActive)
    ));

    let deadline = SurfaceReleaseDeadline::at(SurfaceClockTick::new(10));
    let release = owner
        .begin_release(SurfaceReleaseDisposition::CloseTarget, deadline)
        .expect("owner-issued release request cannot certify the retained surface");
    let rejected = coordinator
        .begin_release(release, SurfaceClockTick::new(0))
        .expect_err("a fatal bind cannot start ordinary release");
    let SurfaceReleaseStartError::Rejected(rejected) = rejected else {
        panic!("expected the authentic release ticket without release authority")
    };
    assert_eq!(rejected.reason, SurfaceReleaseStartRejection::NoBinding);
    assert_eq!(rejected.ticket.coordinates(), coordinates);
    assert_eq!(rejected.ticket.metrics_revision(), metrics.revision());
    assert_eq!(rejected.ticket.deadline(), deadline);
    assert!(matches!(
        coordinator.poll_release(SurfaceClockTick::new(1)),
        Poll::Ready(Err(SurfaceReleaseFailure::NoPendingRelease))
    ));

    let mut foreign = BoundFixture::new(action);
    let foreign_release = foreign
        .owner
        .begin_release(SurfaceReleaseDisposition::CloseTarget, deadline)
        .expect("foreign owner-issued release ticket");
    foreign
        .coordinator
        .begin_release(foreign_release, SurfaceClockTick::new(0))
        .expect("release the ordinary foreign binding");
    let foreign_ack = match foreign.coordinator.poll_release(SurfaceClockTick::new(1)) {
        Poll::Ready(Ok(ack)) => ack,
        other => panic!("expected authentic foreign acknowledgement, got {other:?}"),
    };
    assert_ne!(foreign_ack.coordinates(), coordinates);
    let rejected_ack = owner
        .accept_release_ack(foreign_ack)
        .expect_err("foreign acknowledgement cannot discharge the retained surface");
    assert_eq!(rejected_ack.error, SurfaceTargetError::CoordinatesMismatch);
    foreign
        .owner
        .accept_release_ack(rejected_ack.ack)
        .expect("the foreign owner accepts its own acknowledgement");
    assert_eq!(owner.coordinates(), Ok(coordinates));
    assert_eq!(
        owner.close_unbound(),
        Err(SurfaceTargetError::ReleaseAlreadyPending)
    );
    assert!(matches!(
        owner.lease(),
        Err(SurfaceTargetError::ReleaseAlreadyPending)
    ));

    drop(coordinator);
    drop(owner);
    assert_eq!(target_drops.get(), 0);
    assert_eq!(probes.surface_drops.get(), 0);
    assert_eq!(probes.prepared_drops.get(), 0);
    assert_eq!(probes.renders.get(), 0);
    assert_eq!(probes.presents.get(), 0);
    assert_eq!(probes.discards.get(), 0);
    assert_eq!(probes.release_starts.get(), 0);
    assert_eq!(probes.release_polls.get(), 0);
    drop(foreign.coordinator);
    drop(foreign.owner);
    assert_eq!(foreign.target_drops.get(), 1);
    assert_eq!(foreign.probes.surface_drops.get(), 1);
}

#[test]
fn transient_create_rejection_returns_an_abortable_lease_without_retained_surface() {
    let target_drops = Rc::new(Cell::new(0));
    let probes = Rc::new(BackendProbes::default());
    probes.create_failure.set(Some(BackendFailure::Transient));
    let metrics = SurfaceMetrics::initial(320, 200);
    let mut owner = SurfaceTargetOwner::new_opaque(
        DropProbe(Rc::clone(&target_drops)),
        metrics,
        SurfaceRecoveryAction::NativeSupervisedRestart,
    );
    let lease = owner.lease().expect("owner-issued lease");
    let coordinates = lease.coordinates();
    let mut coordinator = RenderCoordinator::new(MockBackend {
        release_polls: 0,
        render_failure: Rc::new(Cell::new(None)),
        services: fret_render::NullRenderServices,
        probes: Some(Rc::clone(&probes)),
    });

    let error = owner
        .with_target_thread(|token| coordinator.bind(&token, lease))
        .expect("target thread")
        .expect_err("ordinary rejection returns the unaccepted lease");
    let fret_render::BindError::Backend(rejected) = error else {
        panic!("expected an ordinary backend rejection with the original lease")
    };
    assert_eq!(rejected.failure, BackendFailure::Transient);
    assert_eq!(rejected.error, "transient create failure");
    assert_eq!(rejected.lease.coordinates(), coordinates);
    assert_eq!(rejected.lease.metrics(), metrics);
    assert_eq!(coordinator.coordinates(), None);
    assert_eq!(coordinator.quarantined_count(), 0);
    assert_eq!(probes.surface_creates.get(), 1);
    assert_eq!(probes.retained_surfaces.get(), 0);
    assert_eq!(probes.surface_drops.get(), 1);
    assert_eq!(target_drops.get(), 0);

    owner
        .abort_unaccepted_lease(rejected.lease)
        .expect("no retained surface prevents ordinary lease abort");
    owner
        .close_unbound()
        .expect("ordinary rejection permits close");
    assert!(matches!(owner.lease(), Err(SurfaceTargetError::Closed)));
    drop(coordinator);
    drop(owner);
    assert_eq!(target_drops.get(), 1);
    assert_eq!(probes.surface_drops.get(), 1);
    assert_eq!(probes.prepared_drops.get(), 0);
    assert_eq!(probes.renders.get(), 0);
    assert_eq!(probes.presents.get(), 0);
    assert_eq!(probes.discards.get(), 0);
    assert_eq!(probes.release_starts.get(), 0);
    assert_eq!(probes.release_polls.get(), 0);
}

#[test]
fn explicit_fatal_health_quarantines_binding_before_normal_render() {
    let mut fixture = BoundFixture::new(SurfaceRecoveryAction::NativeSupervisedRestart);
    let coordinates = fixture.coordinator.coordinates().expect("coordinates");
    let scene = fret_core::Scene::default();
    let frame = fixture.first_frame(&scene);
    fixture.probes.health.set(BackendHealth::Fatal);

    assert!(matches!(
        fixture.coordinator.check_health(),
        Err(fret_render::RenderError::Backend {
            failure: BackendFailure::Fatal,
            error: "fatal health failure",
        })
    ));
    assert_eq!(fixture.probes.health_checks.get(), 1);
    assert_eq!(fixture.coordinator.coordinates(), None);
    assert_eq!(fixture.coordinator.quarantined_count(), 1);
    assert!(matches!(
        fixture.coordinator.render(frame),
        Err(fret_render::RenderError::NoBinding)
    ));
    assert_eq!(fixture.probes.health_checks.get(), 1);
    assert_eq!(fixture.probes.renders.get(), 0);
    assert_eq!(fixture.owner.coordinates(), Ok(coordinates));
    assert_eq!(
        fixture.owner.close_unbound(),
        Err(SurfaceTargetError::BindingAlreadyActive)
    );
    assert!(matches!(
        fixture.owner.lease(),
        Err(SurfaceTargetError::BindingAlreadyActive)
    ));
    assert_eq!(fixture.target_drops.get(), 0);
    assert_eq!(fixture.probes.surface_drops.get(), 0);

    drop(fixture.coordinator);
    drop(fixture.owner);
    assert_eq!(fixture.target_drops.get(), 0);
    assert_eq!(fixture.probes.surface_drops.get(), 0);
    assert_eq!(fixture.probes.prepared_drops.get(), 0);
    assert_eq!(fixture.probes.presents.get(), 0);
    assert_eq!(fixture.probes.discards.get(), 0);
    assert_eq!(fixture.probes.release_starts.get(), 0);
    assert_eq!(fixture.probes.release_polls.get(), 0);
}

#[test]
fn fatal_or_panicking_present_health_retains_prepared_surface_and_target() {
    for health in [BackendHealth::Fatal, BackendHealth::Panicking] {
        let action = SurfaceRecoveryAction::WebFullReload;
        let mut fixture = BoundFixture::new(action);
        let coordinates = fixture.coordinator.coordinates().expect("coordinates");
        let scene = fret_core::Scene::default();
        let frame = fixture.first_frame(&scene);
        let ticket = fixture.coordinator.render(frame).expect("prepared frame");
        assert_eq!(fixture.probes.health_checks.get(), 1);
        assert_eq!(fixture.probes.renders.get(), 1);
        fixture.probes.health.set(health);

        let result = fixture.coordinator.present(ticket);
        match health {
            BackendHealth::Fatal => assert!(matches!(
                result,
                Err(fret_render::RenderError::Backend {
                    failure: BackendFailure::Fatal,
                    error: "fatal health failure",
                })
            )),
            BackendHealth::Panicking => assert!(matches!(
                result,
                Err(fret_render::RenderError::BackendPanicked {
                    coordinates: failed_coordinates,
                    action: recovery_action,
                }) if failed_coordinates == coordinates && recovery_action == action
            )),
            _ => unreachable!("only fatal and panicking health are exercised"),
        }
        assert_eq!(fixture.probes.health_checks.get(), 2);
        assert_eq!(fixture.coordinator.coordinates(), None);
        assert_eq!(fixture.coordinator.quarantined_count(), 1);
        assert!(matches!(
            fixture.coordinator.poll_release(SurfaceClockTick::new(0)),
            Poll::Ready(Err(SurfaceReleaseFailure::NoPendingRelease))
        ));
        assert_eq!(fixture.target_drops.get(), 0);
        assert_eq!(fixture.probes.surface_drops.get(), 0);
        assert_eq!(fixture.probes.prepared_drops.get(), 0);

        drop(fixture.coordinator);
        drop(fixture.owner);
        assert_eq!(fixture.target_drops.get(), 0);
        assert_eq!(fixture.probes.surface_drops.get(), 0);
        assert_eq!(fixture.probes.prepared_drops.get(), 0);
        assert_eq!(fixture.probes.presents.get(), 0);
        assert_eq!(fixture.probes.discards.get(), 0);
        assert_eq!(fixture.probes.release_starts.get(), 0);
        assert_eq!(fixture.probes.release_polls.get(), 0);
    }
}

#[test]
fn foreign_presentation_ticket_is_rejected_before_health_without_consuming_pending_frame() {
    let mut fixture = BoundFixture::new(SurfaceRecoveryAction::NativeSupervisedRestart);
    let mut foreign = BoundFixture::new(SurfaceRecoveryAction::NativeSupervisedRestart);
    let scene = fret_core::Scene::default();
    let frame = fixture.first_frame(&scene);
    let ticket = fixture
        .coordinator
        .render(frame)
        .expect("own pending frame");
    let foreign_frame = foreign.first_frame(&scene);
    let foreign_ticket = foreign
        .coordinator
        .render(foreign_frame)
        .expect("foreign coordinator-issued ticket");
    let coordinates = ticket.coordinates();
    assert_ne!(foreign_ticket.coordinates(), coordinates);
    assert_eq!(foreign_ticket.frame_id(), ticket.frame_id());
    assert_eq!(foreign_ticket.metrics_revision(), ticket.metrics_revision());
    fixture.probes.health.set(BackendHealth::Fatal);

    assert!(matches!(
        fixture.coordinator.present(foreign_ticket),
        Err(fret_render::RenderError::WrongPresentationTicket)
    ));
    assert!(matches!(
        fixture.coordinator.render(frame),
        Err(fret_render::RenderError::PresentationPending)
    ));
    assert_eq!(fixture.probes.health_checks.get(), 1);
    assert_eq!(fixture.coordinator.coordinates(), Some(coordinates));
    assert_eq!(fixture.coordinator.quarantined_count(), 0);
    assert_eq!(fixture.probes.renders.get(), 1);
    assert_eq!(fixture.probes.presents.get(), 0);
    assert_eq!(fixture.probes.discards.get(), 0);
    assert_eq!(fixture.target_drops.get(), 0);
    assert_eq!(fixture.probes.surface_drops.get(), 0);
    assert_eq!(fixture.probes.prepared_drops.get(), 0);

    assert!(matches!(
        fixture.coordinator.present(ticket),
        Err(fret_render::RenderError::Backend {
            failure: BackendFailure::Fatal,
            error: "fatal health failure",
        })
    ));
    assert_eq!(fixture.probes.health_checks.get(), 2);
    assert_eq!(fixture.coordinator.coordinates(), None);
    assert_eq!(fixture.coordinator.quarantined_count(), 1);
    drop(fixture.coordinator);
    drop(fixture.owner);
    assert_eq!(fixture.target_drops.get(), 0);
    assert_eq!(fixture.probes.surface_drops.get(), 0);
    assert_eq!(fixture.probes.prepared_drops.get(), 0);
    assert_eq!(fixture.probes.presents.get(), 0);
    assert_eq!(fixture.probes.discards.get(), 0);
    assert_eq!(fixture.probes.release_starts.get(), 0);
    assert_eq!(fixture.probes.release_polls.get(), 0);
}

#[test]
fn transient_health_preserves_binding_and_same_frame_retry() {
    let mut fixture = BoundFixture::new(SurfaceRecoveryAction::NativeSupervisedRestart);
    let coordinates = fixture.coordinator.coordinates().expect("coordinates");
    let scene = fret_core::Scene::default();
    let frame = fixture.first_frame(&scene);
    fixture.probes.health.set(BackendHealth::Transient);

    assert!(matches!(
        fixture.coordinator.check_health(),
        Err(fret_render::RenderError::Backend {
            failure: BackendFailure::Transient,
            error: "transient health failure",
        })
    ));
    assert!(matches!(
        fixture.coordinator.render(frame),
        Err(fret_render::RenderError::Backend {
            failure: BackendFailure::Transient,
            error: "transient health failure",
        })
    ));
    assert_eq!(fixture.probes.health_checks.get(), 2);
    assert_eq!(fixture.probes.renders.get(), 0);
    assert_eq!(fixture.coordinator.coordinates(), Some(coordinates));
    assert_eq!(fixture.coordinator.quarantined_count(), 0);
    assert_eq!(fixture.target_drops.get(), 0);
    assert_eq!(fixture.probes.surface_drops.get(), 0);
    assert_eq!(fixture.probes.prepared_drops.get(), 0);

    fixture.probes.health.set(BackendHealth::Ready);
    let ticket = fixture
        .coordinator
        .render(frame)
        .expect("retry the same frame on the original binding");
    let outcome = fixture.coordinator.present(ticket).expect("present retry");
    assert_eq!(outcome.frame_id, frame.frame_id());
    assert_eq!(outcome.metrics_revision, frame.metrics_revision());
    assert_eq!(fixture.coordinator.coordinates(), Some(coordinates));
    assert_eq!(fixture.coordinator.quarantined_count(), 0);
    assert_eq!(fixture.probes.health_checks.get(), 4);
    assert_eq!(fixture.probes.renders.get(), 1);
    assert_eq!(fixture.probes.presents.get(), 1);
    assert_eq!(fixture.probes.prepared_drops.get(), 1);

    fixture.probes.health.set(BackendHealth::Transient);
    assert!(matches!(
        fixture.coordinator.render(frame),
        Err(fret_render::RenderError::StaleFrame)
    ));
    assert_eq!(fixture.probes.health_checks.get(), 4);
    let release = fixture
        .owner
        .begin_release(
            SurfaceReleaseDisposition::CloseTarget,
            SurfaceReleaseDeadline::at(SurfaceClockTick::new(10)),
        )
        .expect("owner-issued release ticket");
    fixture
        .coordinator
        .begin_release(release, SurfaceClockTick::new(0))
        .expect("cleanup remains available during transient health failure");
    let ack = match fixture.coordinator.poll_release(SurfaceClockTick::new(1)) {
        Poll::Ready(Ok(ack)) => ack,
        other => panic!("expected exact release acknowledgement, got {other:?}"),
    };
    assert_eq!(ack.coordinates(), coordinates);
    fixture
        .owner
        .accept_release_ack(ack)
        .expect("accept own ack");
    assert_eq!(fixture.probes.health_checks.get(), 4);
    assert_eq!(fixture.probes.release_starts.get(), 1);
    assert_eq!(fixture.probes.release_polls.get(), 1);
    assert_eq!(fixture.probes.discards.get(), 0);
    drop(fixture.coordinator);
    drop(fixture.owner);
    assert_eq!(fixture.target_drops.get(), 1);
    assert_eq!(fixture.probes.surface_drops.get(), 1);
    assert_eq!(fixture.probes.prepared_drops.get(), 1);
}

#[test]
fn transient_present_health_discards_exact_pending_frame_and_allows_the_next_frame() {
    let mut fixture = BoundFixture::new(SurfaceRecoveryAction::NativeSupervisedRestart);
    let scene = fret_core::Scene::default();
    let frame = fixture.first_frame(&scene);
    let coordinates = frame.coordinates();
    let ticket = fixture
        .coordinator
        .render(frame)
        .expect("first prepared frame");
    fixture.probes.health.set(BackendHealth::Transient);

    assert!(matches!(
        fixture.coordinator.present(ticket),
        Err(fret_render::RenderError::Backend {
            failure: BackendFailure::Transient,
            error: "transient health failure",
        })
    ));
    assert_eq!(fixture.probes.health_checks.get(), 2);
    assert_eq!(fixture.probes.discards.get(), 1);
    assert_eq!(
        fixture.probes.discarded_frame_id.get(),
        Some(frame.frame_id())
    );
    assert_eq!(fixture.probes.prepared_drops.get(), 1);
    assert_eq!(fixture.probes.renders.get(), 1);
    assert_eq!(fixture.probes.presents.get(), 0);
    assert_eq!(fixture.coordinator.coordinates(), Some(coordinates));
    assert_eq!(fixture.coordinator.quarantined_count(), 0);
    assert_eq!(fixture.target_drops.get(), 0);
    assert_eq!(fixture.probes.surface_drops.get(), 0);

    fixture.probes.health.set(BackendHealth::Ready);
    assert!(matches!(
        fixture.coordinator.render(frame),
        Err(fret_render::RenderError::StaleFrame)
    ));
    assert_eq!(fixture.probes.health_checks.get(), 2);
    let next_frame = RenderFrame::new(
        coordinates,
        frame.frame_id().next(),
        RenderFrameSource::FlatCompat { scene: &scene },
        ClearColor::default(),
        frame.metrics(),
    );
    let next_ticket = fixture
        .coordinator
        .render(next_frame)
        .expect("the next frame is admitted after the consuming present rejection");
    let outcome = fixture
        .coordinator
        .present(next_ticket)
        .expect("present the next frame");
    assert_eq!(outcome.frame_id, next_frame.frame_id());
    assert_eq!(outcome.metrics_revision, frame.metrics_revision());
    assert_eq!(fixture.probes.health_checks.get(), 4);
    assert_eq!(fixture.probes.renders.get(), 2);
    assert_eq!(fixture.probes.presents.get(), 1);
    assert_eq!(fixture.probes.discards.get(), 1);
    assert_eq!(fixture.probes.prepared_drops.get(), 2);
    assert_eq!(fixture.target_drops.get(), 0);
    assert_eq!(fixture.probes.surface_drops.get(), 0);

    let release = fixture
        .owner
        .begin_release(
            SurfaceReleaseDisposition::CloseTarget,
            SurfaceReleaseDeadline::at(SurfaceClockTick::new(10)),
        )
        .expect("owner-issued release ticket");
    fixture
        .coordinator
        .begin_release(release, SurfaceClockTick::new(0))
        .expect("release after the next frame");
    let ack = match fixture.coordinator.poll_release(SurfaceClockTick::new(1)) {
        Poll::Ready(Ok(ack)) => ack,
        other => panic!("expected exact release acknowledgement, got {other:?}"),
    };
    assert_eq!(ack.coordinates(), coordinates);
    fixture
        .owner
        .accept_release_ack(ack)
        .expect("accept own ack");
    assert_eq!(fixture.probes.release_starts.get(), 1);
    assert_eq!(fixture.probes.release_polls.get(), 1);
    assert_eq!(fixture.coordinator.quarantined_count(), 0);
    drop(fixture.coordinator);
    drop(fixture.owner);
    assert_eq!(fixture.target_drops.get(), 1);
    assert_eq!(fixture.probes.surface_drops.get(), 1);
    assert_eq!(fixture.probes.prepared_drops.get(), 2);
    assert_eq!(fixture.probes.discards.get(), 1);
}

#[test]
fn rebind_present_health_discards_exact_pending_frame_and_allows_release_and_fresh_bind() {
    let mut fixture = BoundFixture::new(SurfaceRecoveryAction::NativeSupervisedRestart);
    let scene = fret_core::Scene::default();
    let frame = fixture.first_frame(&scene);
    let coordinates = frame.coordinates();
    let ticket = fixture
        .coordinator
        .render(frame)
        .expect("first prepared frame");
    fixture.probes.health.set(BackendHealth::RebindRequired);

    assert!(matches!(
        fixture.coordinator.present(ticket),
        Err(fret_render::RenderError::Backend {
            failure: BackendFailure::RebindRequired,
            error: "rebind health failure",
        })
    ));
    assert_eq!(fixture.probes.health_checks.get(), 2);
    assert_eq!(fixture.probes.discards.get(), 1);
    assert_eq!(
        fixture.probes.discarded_frame_id.get(),
        Some(frame.frame_id())
    );
    assert_eq!(fixture.probes.prepared_drops.get(), 1);
    assert_eq!(fixture.probes.renders.get(), 1);
    assert_eq!(fixture.probes.presents.get(), 0);
    assert_eq!(fixture.coordinator.coordinates(), Some(coordinates));
    assert_eq!(fixture.coordinator.quarantined_count(), 0);
    assert_eq!(fixture.target_drops.get(), 0);
    assert_eq!(fixture.probes.surface_drops.get(), 0);
    let next_frame = RenderFrame::new(
        coordinates,
        frame.frame_id().next(),
        RenderFrameSource::FlatCompat { scene: &scene },
        ClearColor::default(),
        frame.metrics(),
    );
    assert!(matches!(
        fixture.coordinator.render(next_frame),
        Err(fret_render::RenderError::RebindRequired)
    ));
    assert_eq!(fixture.probes.health_checks.get(), 2);

    let release = fixture
        .owner
        .begin_release(
            SurfaceReleaseDisposition::Rebind,
            SurfaceReleaseDeadline::at(SurfaceClockTick::new(10)),
        )
        .expect("owner-issued rebind release ticket");
    fixture
        .coordinator
        .begin_release(release, SurfaceClockTick::new(0))
        .expect("no inaccessible pending frame prevents release");
    let ack = match fixture.coordinator.poll_release(SurfaceClockTick::new(1)) {
        Poll::Ready(Ok(ack)) => ack,
        other => panic!("expected exact rebind acknowledgement, got {other:?}"),
    };
    assert_eq!(ack.coordinates(), coordinates);
    assert_eq!(ack.metrics_revision(), frame.metrics_revision());
    assert_eq!(ack.disposition(), SurfaceReleaseDisposition::Rebind);
    assert_eq!(fixture.probes.surface_drops.get(), 1);
    assert_eq!(fixture.target_drops.get(), 0);
    assert_eq!(
        fixture
            .owner
            .accept_release_ack(ack)
            .expect("accept rebind ack"),
        SurfaceReleaseDisposition::Rebind
    );
    assert_eq!(fixture.probes.health_checks.get(), 2);
    assert_eq!(fixture.probes.release_starts.get(), 1);
    assert_eq!(fixture.probes.release_polls.get(), 1);

    fixture.probes.health.set(BackendHealth::Ready);
    let lease = fixture.owner.lease().expect("fresh owner-issued lease");
    let fresh_coordinates = lease.coordinates();
    assert_eq!(fresh_coordinates.target(), coordinates.target());
    assert_eq!(
        fresh_coordinates.target_generation(),
        coordinates.target_generation()
    );
    assert_ne!(
        fresh_coordinates.binding_generation(),
        coordinates.binding_generation()
    );
    fixture
        .owner
        .with_target_thread(|token| fixture.coordinator.bind(&token, lease))
        .expect("fresh target thread")
        .expect("fresh bind after the exact release acknowledgement");
    assert_eq!(fixture.coordinator.coordinates(), Some(fresh_coordinates));
    assert_eq!(fixture.probes.surface_creates.get(), 2);
    let fresh_frame = fixture.first_frame(&scene);
    let fresh_ticket = fixture
        .coordinator
        .render(fresh_frame)
        .expect("the fresh binding starts with the first frame ID");
    let outcome = fixture
        .coordinator
        .present(fresh_ticket)
        .expect("present after rebind");
    assert_eq!(outcome.frame_id, fresh_frame.frame_id());
    assert_eq!(fixture.probes.health_checks.get(), 4);
    assert_eq!(fixture.probes.renders.get(), 2);
    assert_eq!(fixture.probes.presents.get(), 1);
    assert_eq!(fixture.probes.discards.get(), 1);
    assert_eq!(fixture.probes.prepared_drops.get(), 2);
    assert_eq!(fixture.probes.surface_drops.get(), 1);
    assert_eq!(fixture.target_drops.get(), 0);

    let release = fixture
        .owner
        .begin_release(
            SurfaceReleaseDisposition::CloseTarget,
            SurfaceReleaseDeadline::at(SurfaceClockTick::new(20)),
        )
        .expect("release the fresh binding");
    fixture
        .coordinator
        .begin_release(release, SurfaceClockTick::new(11))
        .expect("close after successful rebind");
    let ack = match fixture.coordinator.poll_release(SurfaceClockTick::new(12)) {
        Poll::Ready(Ok(ack)) => ack,
        other => panic!("expected final release acknowledgement, got {other:?}"),
    };
    assert_eq!(ack.coordinates(), fresh_coordinates);
    fixture
        .owner
        .accept_release_ack(ack)
        .expect("accept final ack");
    assert_eq!(fixture.probes.release_starts.get(), 2);
    assert_eq!(fixture.probes.release_polls.get(), 2);
    assert_eq!(fixture.coordinator.quarantined_count(), 0);
    drop(fixture.coordinator);
    drop(fixture.owner);
    assert_eq!(fixture.target_drops.get(), 1);
    assert_eq!(fixture.probes.surface_drops.get(), 2);
    assert_eq!(fixture.probes.prepared_drops.get(), 2);
    assert_eq!(fixture.probes.discards.get(), 1);
}

#[test]
fn fatal_health_keeps_cleanup_services_without_fabricating_release_acknowledgement() {
    let mut fixture = BoundFixture::new(SurfaceRecoveryAction::NativeSupervisedRestart);
    let scene = fret_core::Scene::default();
    let frame = fixture.first_frame(&scene);
    let presentation = fixture.coordinator.render(frame).expect("pending frame");
    let coordinates = presentation.coordinates();
    let (service_namespace, svg) = {
        let services = fixture.coordinator.services();
        let namespace = services as *mut dyn RenderServicePort as *mut ();
        let svg = services
            .ui()
            .register_svg(b"<svg xmlns='http://www.w3.org/2000/svg'/>");
        (namespace, svg)
    };
    let deadline = SurfaceReleaseDeadline::at(SurfaceClockTick::new(10));
    let release = fixture
        .owner
        .begin_release(SurfaceReleaseDisposition::CloseTarget, deadline)
        .expect("owner-issued release ticket");
    fixture.probes.health.set(BackendHealth::Fatal);

    assert!(matches!(
        fixture.coordinator.check_health(),
        Err(fret_render::RenderError::Backend {
            failure: BackendFailure::Fatal,
            error: "fatal health failure",
        })
    ));
    {
        let services = fixture.coordinator.services();
        assert_eq!(
            services as *mut dyn RenderServicePort as *mut (),
            service_namespace
        );
        // Null services remain callable for disposal without claiming a resource was released.
        assert!(!services.ui().unregister_svg(svg));
    }
    assert_eq!(fixture.probes.service_accesses.get(), 2);
    assert_eq!(fixture.probes.health_checks.get(), 2);

    let rejected = fixture
        .coordinator
        .begin_release(release, SurfaceClockTick::new(0))
        .expect_err("quarantine cannot authorize ordinary surface release");
    let SurfaceReleaseStartError::Rejected(rejected) = rejected else {
        panic!("expected the original release ticket to be returned")
    };
    assert_eq!(rejected.reason, SurfaceReleaseStartRejection::NoBinding);
    assert_eq!(rejected.ticket.coordinates(), coordinates);
    assert_eq!(rejected.ticket.metrics_revision(), frame.metrics_revision());
    assert_eq!(rejected.ticket.deadline(), deadline);
    assert_eq!(
        rejected.ticket.disposition(),
        SurfaceReleaseDisposition::CloseTarget
    );
    assert!(matches!(
        fixture.coordinator.poll_release(SurfaceClockTick::new(10)),
        Poll::Ready(Err(SurfaceReleaseFailure::NoPendingRelease))
    ));

    let mut foreign = BoundFixture::new(SurfaceRecoveryAction::NativeSupervisedRestart);
    let foreign_release = foreign
        .owner
        .begin_release(SurfaceReleaseDisposition::CloseTarget, deadline)
        .expect("foreign owner-issued release ticket");
    foreign
        .coordinator
        .begin_release(foreign_release, SurfaceClockTick::new(0))
        .expect("release foreign binding");
    let foreign_ack = match foreign.coordinator.poll_release(SurfaceClockTick::new(1)) {
        Poll::Ready(Ok(ack)) => ack,
        other => panic!("expected authentic foreign acknowledgement, got {other:?}"),
    };
    assert_ne!(foreign_ack.coordinates(), coordinates);
    let rejected_ack = fixture
        .owner
        .accept_release_ack(foreign_ack)
        .expect_err("another binding's acknowledgement cannot release quarantine");
    assert_eq!(rejected_ack.error, SurfaceTargetError::CoordinatesMismatch);
    foreign
        .owner
        .accept_release_ack(rejected_ack.ack)
        .expect("return the authentic acknowledgement to its issuing owner");
    assert_eq!(fixture.owner.coordinates(), Ok(coordinates));
    assert_eq!(
        fixture.owner.close_unbound(),
        Err(SurfaceTargetError::ReleaseAlreadyPending)
    );
    assert!(matches!(
        fixture.owner.lease(),
        Err(SurfaceTargetError::ReleaseAlreadyPending)
    ));
    assert_eq!(fixture.coordinator.coordinates(), None);
    assert_eq!(fixture.coordinator.quarantined_count(), 1);
    assert_eq!(fixture.probes.health_checks.get(), 2);
    assert_eq!(fixture.target_drops.get(), 0);
    assert_eq!(fixture.probes.surface_drops.get(), 0);
    assert_eq!(fixture.probes.prepared_drops.get(), 0);

    drop(fixture.coordinator);
    drop(fixture.owner);
    assert_eq!(fixture.target_drops.get(), 0);
    assert_eq!(fixture.probes.surface_drops.get(), 0);
    assert_eq!(fixture.probes.prepared_drops.get(), 0);
    assert_eq!(fixture.probes.presents.get(), 0);
    assert_eq!(fixture.probes.discards.get(), 0);
    assert_eq!(fixture.probes.release_starts.get(), 0);
    assert_eq!(fixture.probes.release_polls.get(), 0);
    drop(foreign.coordinator);
    drop(foreign.owner);
    assert_eq!(foreign.target_drops.get(), 1);
    assert_eq!(foreign.probes.surface_drops.get(), 1);
}
