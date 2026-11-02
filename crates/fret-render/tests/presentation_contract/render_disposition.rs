use super::*;

struct ClassifiedRenderBackend {
    backend: MockBackend,
    disposition: RenderErrorDisposition,
}

// SAFETY: all resource operations delegate to the existing mock backend without raw handles.
unsafe impl RenderBackend for ClassifiedRenderBackend {
    type Surface = <MockBackend as RenderBackend>::Surface;
    type PreparedFrame = <MockBackend as RenderBackend>::PreparedFrame;
    type Error = <MockBackend as RenderBackend>::Error;

    fn capabilities(&self) -> RenderCapabilities {
        self.backend.capabilities()
    }

    fn check_health(&mut self) -> Result<(), Self::Error> {
        self.backend.check_health()
    }

    fn services(&mut self) -> &mut dyn RenderServicePort {
        self.backend.services()
    }

    fn create_surface(
        &mut self,
        target: &BorrowedSurfaceTarget<'_>,
        metrics: SurfaceMetrics,
    ) -> Result<Self::Surface, Self::Error> {
        self.backend.create_surface(target, metrics)
    }

    fn update_metrics(
        &mut self,
        surface: &mut Self::Surface,
        update: SurfaceMetricsUpdate,
    ) -> Result<(), Self::Error> {
        self.backend.update_metrics(surface, update)
    }

    fn render(
        &mut self,
        surface: &mut Self::Surface,
        frame: RenderFrame<'_>,
    ) -> Result<Self::PreparedFrame, Self::Error> {
        self.backend.render(surface, frame)
    }

    fn present(
        &mut self,
        surface: &mut Self::Surface,
        prepared: Self::PreparedFrame,
    ) -> Result<(), Self::Error> {
        self.backend.present(surface, prepared)
    }

    fn discard(&mut self, prepared: Self::PreparedFrame) {
        self.backend.discard(prepared);
    }

    fn classify_error(&self, error: &Self::Error) -> BackendFailure {
        self.backend.classify_error(error)
    }

    fn classify_render_error(&self, _error: &Self::Error) -> RenderErrorDisposition {
        let probes = self.backend.probes.as_ref().expect("injected probes");
        probes
            .render_error_classifications
            .set(probes.render_error_classifications.get() + 1);
        assert!(
            !probes.classifier_panics.get(),
            "render error classifier panicked"
        );
        self.disposition
    }

    fn begin_release(&mut self, surface: &mut Self::Surface) -> Result<(), Self::Error> {
        self.backend.begin_release(surface)
    }

    fn poll_release(&mut self, surface: &mut Self::Surface) -> Poll<Result<(), Self::Error>> {
        self.backend.poll_release(surface)
    }
}

#[test]
fn occluded_render_preserves_same_frame_retry_and_exact_release_without_pending_custody() {
    for retry in [false, true] {
        let mut fixture =
            BoundFixture::with_backend(SurfaceRecoveryAction::NativeSupervisedRestart, |backend| {
                ClassifiedRenderBackend {
                    backend,
                    disposition: RenderErrorDisposition::Occluded,
                }
            });
        let scene = fret_core::Scene::default();
        let frame = fixture.first_frame(&scene);
        let coordinates = frame.coordinates();
        fixture.render_failure.set(Some(BackendFailure::Transient));

        assert!(matches!(
            fixture.coordinator.render(frame),
            Err(fret_render::RenderError::Occluded {
                error: "render failed",
            })
        ));
        assert_eq!(fixture.probes.render_error_classifications.get(), 1);
        assert_eq!(fixture.probes.error_classifications.get(), 0);
        assert_eq!(fixture.probes.renders.get(), 1);
        assert_eq!(fixture.probes.presents.get(), 0);
        assert_eq!(fixture.probes.discards.get(), 0);
        assert_eq!(fixture.probes.prepared_drops.get(), 0);
        assert_eq!(fixture.probes.surface_drops.get(), 0);
        assert_eq!(fixture.target_drops.get(), 0);
        assert_eq!(fixture.coordinator.coordinates(), Some(coordinates));
        assert_eq!(fixture.coordinator.quarantined_count(), 0);

        if retry {
            fixture.render_failure.set(None);
            let ticket = fixture
                .coordinator
                .render(frame)
                .expect("occlusion consumes neither the frame ID nor pending presentation");
            assert_eq!(ticket.coordinates(), coordinates);
            assert_eq!(ticket.frame_id(), frame.frame_id());
            let outcome = fixture.coordinator.present(ticket).expect("present retry");
            assert_eq!(outcome.frame_id, frame.frame_id());
            assert_eq!(outcome.metrics_revision, frame.metrics_revision());
        }

        let release = fixture
            .owner
            .begin_release(
                SurfaceReleaseDisposition::CloseTarget,
                SurfaceReleaseDeadline::at(SurfaceClockTick::new(10)),
            )
            .expect("exact release ticket");
        fixture
            .coordinator
            .begin_release(release, SurfaceClockTick::new(0))
            .expect("occlusion leaves no pending ticket that can block release");
        let ack = match fixture.coordinator.poll_release(SurfaceClockTick::new(1)) {
            Poll::Ready(Ok(ack)) => ack,
            other => panic!("expected exact release acknowledgement, got {other:?}"),
        };
        assert_eq!(ack.coordinates(), coordinates);
        assert_eq!(ack.metrics_revision(), frame.metrics_revision());
        assert_eq!(ack.disposition(), SurfaceReleaseDisposition::CloseTarget);
        fixture.owner.accept_release_ack(ack).expect("accept ack");
        assert_eq!(fixture.coordinator.coordinates(), None);
        assert_eq!(fixture.coordinator.quarantined_count(), 0);
        assert_eq!(fixture.probes.render_error_classifications.get(), 1);
        assert_eq!(fixture.probes.error_classifications.get(), 0);
        assert_eq!(fixture.probes.release_starts.get(), 1);
        assert_eq!(fixture.probes.release_polls.get(), 1);
        assert_eq!(fixture.probes.renders.get(), if retry { 2 } else { 1 });
        assert_eq!(fixture.probes.presents.get(), u32::from(retry));
        assert_eq!(fixture.probes.discards.get(), 0);
        drop(fixture.coordinator);
        drop(fixture.owner);
        assert_eq!(fixture.probes.prepared_drops.get(), u32::from(retry));
        assert_eq!(fixture.probes.surface_drops.get(), 1);
        assert_eq!(fixture.target_drops.get(), 1);
    }
}

#[test]
fn default_render_classifier_keeps_transient_as_an_error_and_classifies_once() {
    let mut fixture = BoundFixture::new(SurfaceRecoveryAction::NativeSupervisedRestart);
    let scene = fret_core::Scene::default();
    let frame = fixture.first_frame(&scene);
    fixture.render_failure.set(Some(BackendFailure::Transient));

    assert!(matches!(
        fixture.coordinator.render(frame),
        Err(fret_render::RenderError::Backend {
            failure: BackendFailure::Transient,
            error: "render failed",
        })
    ));
    assert_eq!(fixture.probes.error_classifications.get(), 1);
    assert_eq!(fixture.probes.render_error_classifications.get(), 0);
    assert_eq!(fixture.coordinator.coordinates(), Some(frame.coordinates()));
    assert_eq!(fixture.coordinator.quarantined_count(), 0);
    assert_eq!(fixture.probes.presents.get(), 0);
    assert_eq!(fixture.probes.discards.get(), 0);
    assert_eq!(fixture.probes.prepared_drops.get(), 0);

    fixture.render_failure.set(None);
    let ticket = fixture.coordinator.render(frame).expect("retry same frame");
    fixture.coordinator.present(ticket).expect("present retry");
    assert_eq!(fixture.probes.error_classifications.get(), 1);
}

#[test]
fn explicit_render_failure_dispositions_apply_once_without_reclassification() {
    for failure in [
        BackendFailure::Transient,
        BackendFailure::RebindRequired,
        BackendFailure::Fatal,
    ] {
        let mut fixture =
            BoundFixture::with_backend(SurfaceRecoveryAction::NativeSupervisedRestart, |backend| {
                ClassifiedRenderBackend {
                    backend,
                    disposition: RenderErrorDisposition::Failure(failure),
                }
            });
        let scene = fret_core::Scene::default();
        let frame = fixture.first_frame(&scene);
        fixture.render_failure.set(Some(BackendFailure::Transient));

        assert!(matches!(
            fixture.coordinator.render(frame),
            Err(fret_render::RenderError::Backend {
                failure: classified,
                error: "render failed",
            }) if classified == failure
        ));
        assert_eq!(fixture.probes.render_error_classifications.get(), 1);
        assert_eq!(fixture.probes.error_classifications.get(), 0);
        fixture.render_failure.set(None);
        match failure {
            BackendFailure::Transient => {
                let ticket = fixture.coordinator.render(frame).expect("retry transient");
                fixture
                    .coordinator
                    .discard_presentation(ticket)
                    .expect("discard retry");
                assert_eq!(fixture.coordinator.coordinates(), Some(frame.coordinates()));
                assert_eq!(fixture.coordinator.quarantined_count(), 0);
            }
            BackendFailure::RebindRequired => {
                assert!(matches!(
                    fixture.coordinator.render(frame),
                    Err(fret_render::RenderError::RebindRequired)
                ));
                assert_eq!(fixture.coordinator.coordinates(), Some(frame.coordinates()));
                assert_eq!(fixture.coordinator.quarantined_count(), 0);
            }
            BackendFailure::Fatal => {
                assert!(matches!(
                    fixture.coordinator.render(frame),
                    Err(fret_render::RenderError::NoBinding)
                ));
                assert_eq!(fixture.coordinator.coordinates(), None);
                assert_eq!(fixture.coordinator.quarantined_count(), 1);
                drop(fixture.coordinator);
                drop(fixture.owner);
                assert_eq!(fixture.probes.surface_drops.get(), 0);
                assert_eq!(fixture.target_drops.get(), 0);
            }
        }
        assert_eq!(fixture.probes.render_error_classifications.get(), 1);
        assert_eq!(fixture.probes.error_classifications.get(), 0);
    }
}

#[test]
fn fatal_health_admission_keeps_priority_over_render_disposition() {
    let mut fixture =
        BoundFixture::with_backend(SurfaceRecoveryAction::NativeSupervisedRestart, |backend| {
            ClassifiedRenderBackend {
                backend,
                disposition: RenderErrorDisposition::Occluded,
            }
        });
    let scene = fret_core::Scene::default();
    let frame = fixture.first_frame(&scene);
    fixture.probes.health.set(BackendHealth::Fatal);

    assert!(matches!(
        fixture.coordinator.render(frame),
        Err(fret_render::RenderError::Backend {
            failure: BackendFailure::Fatal,
            error: "fatal health failure",
        })
    ));
    assert_eq!(fixture.probes.error_classifications.get(), 1);
    assert_eq!(fixture.probes.render_error_classifications.get(), 0);
    assert_eq!(fixture.probes.renders.get(), 0);
    assert_eq!(fixture.coordinator.coordinates(), None);
    assert_eq!(fixture.coordinator.quarantined_count(), 1);
    drop(fixture.coordinator);
    drop(fixture.owner);
    assert_eq!(fixture.probes.surface_drops.get(), 0);
    assert_eq!(fixture.target_drops.get(), 0);
}

#[test]
fn both_render_classifier_panics_quarantine_the_exact_binding() {
    fn assert_quarantined<B: RenderBackend>(mut fixture: BoundFixture<B>) {
        let scene = fret_core::Scene::default();
        let frame = fixture.first_frame(&scene);
        fixture.render_failure.set(Some(BackendFailure::Transient));
        fixture.probes.classifier_panics.set(true);

        assert!(matches!(
            fixture.coordinator.render(frame),
            Err(fret_render::RenderError::BackendPanicked {
                coordinates,
                action: SurfaceRecoveryAction::NativeSupervisedRestart,
            }) if coordinates == frame.coordinates()
        ));
        assert_eq!(fixture.coordinator.coordinates(), None);
        assert_eq!(fixture.coordinator.quarantined_count(), 1);
        assert_eq!(fixture.probes.renders.get(), 1);
        assert_eq!(fixture.probes.presents.get(), 0);
        assert_eq!(fixture.probes.discards.get(), 0);
        assert_eq!(fixture.probes.prepared_drops.get(), 0);
        assert_eq!(
            fixture.probes.error_classifications.get()
                + fixture.probes.render_error_classifications.get(),
            1
        );
        drop(fixture.coordinator);
        drop(fixture.owner);
        assert_eq!(fixture.probes.surface_drops.get(), 0);
        assert_eq!(fixture.target_drops.get(), 0);
    }

    assert_quarantined(BoundFixture::new(
        SurfaceRecoveryAction::NativeSupervisedRestart,
    ));
    assert_quarantined(BoundFixture::with_backend(
        SurfaceRecoveryAction::NativeSupervisedRestart,
        |backend| ClassifiedRenderBackend {
            backend,
            disposition: RenderErrorDisposition::Occluded,
        },
    ));
}
