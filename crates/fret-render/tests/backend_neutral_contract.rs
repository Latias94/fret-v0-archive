use fret_render::{
    ClearColor, RenderBackend, RenderCapabilities, RenderFrame, RenderFrameId, RenderFrameSource,
    RenderTargetColorSpace, SurfaceMetrics,
};

#[test]
fn backend_neutral_contract_has_no_concrete_renderer_types() {
    let _ = ClearColor::default();
    let _ = RenderFrameId::first();
    let metrics = SurfaceMetrics::initial(320, 200);
    let _frame = RenderFrame::new(
        fret_render::SurfaceCoordinates::new(
            fret_render::SurfaceTargetId::allocate(),
            fret_render::SurfaceTargetGeneration::first(),
            fret_render::SurfaceBindingGeneration::first(),
        ),
        RenderFrameId::first(),
        RenderFrameSource::FlatCompat {
            scene: &fret_core::Scene::default(),
        },
        ClearColor::default(),
        metrics,
    );
    assert_eq!(metrics.color_space(), RenderTargetColorSpace::Srgb);

    struct Mock;
    unsafe impl RenderBackend for Mock {
        type Surface = ();
        type PreparedFrame = ();
        type Error = &'static str;

        fn capabilities(&self) -> RenderCapabilities {
            RenderCapabilities::default()
        }

        fn create_surface(
            &mut self,
            _target: &fret_render::BorrowedSurfaceTarget<'_>,
            _metrics: SurfaceMetrics,
        ) -> Result<Self::Surface, Self::Error> {
            Ok(())
        }

        fn update_metrics(
            &mut self,
            _surface: &mut Self::Surface,
            _update: fret_render::SurfaceMetricsUpdate,
        ) -> Result<(), Self::Error> {
            Ok(())
        }

        fn render(
            &mut self,
            _surface: &mut Self::Surface,
            _frame: RenderFrame<'_>,
        ) -> Result<Self::PreparedFrame, Self::Error> {
            Ok(())
        }

        fn present(
            &mut self,
            _surface: &mut Self::Surface,
            _prepared: Self::PreparedFrame,
        ) -> Result<(), Self::Error> {
            Ok(())
        }

        fn discard(&mut self, _prepared: Self::PreparedFrame) {}

        fn classify_error(&self, _error: &Self::Error) -> fret_render::BackendFailure {
            fret_render::BackendFailure::Transient
        }

        fn begin_release(&mut self, _surface: &mut Self::Surface) -> Result<(), Self::Error> {
            Ok(())
        }

        fn poll_release(
            &mut self,
            _surface: &mut Self::Surface,
        ) -> std::task::Poll<Result<(), Self::Error>> {
            std::task::Poll::Ready(Ok(()))
        }
    }

    let _ = fret_render::RenderCoordinator::new(Mock);
}
