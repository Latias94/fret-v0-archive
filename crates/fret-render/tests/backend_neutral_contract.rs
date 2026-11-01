use fret_render::{
    BorrowedSurfaceTarget, ClearColor, RenderBackend, RenderBackendBootstrap, RenderCapabilities,
    RenderFrame, RenderFrameId, RenderFrameSource, RenderServicePort, RenderTargetColorSpace,
    SurfaceMetrics, SurfaceRecoveryAction, SurfaceTargetOwner, begin_backend_bootstrap,
};
use std::future::{Ready, ready};
use std::pin::Pin;
use std::task::{Context, Poll, RawWaker, RawWakerVTable, Waker};

#[derive(Debug)]
struct Mock {
    services: fret_render::NullRenderServices,
}

unsafe impl RenderBackend for Mock {
    type Surface = ();
    type PreparedFrame = ();
    type Error = &'static str;

    fn check_health(&mut self) -> Result<(), Self::Error> {
        Ok(())
    }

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

    fn poll_release(&mut self, _surface: &mut Self::Surface) -> Poll<Result<(), Self::Error>> {
        Poll::Ready(Ok(()))
    }
}

#[derive(Debug, Default, Clone, Copy)]
struct ReadyBootstrap;

impl RenderBackendBootstrap for ReadyBootstrap {
    type Backend = Mock;
    type Error = &'static str;
    type Future = Ready<Result<Self::Backend, Self::Error>>;

    fn begin(
        &mut self,
        _target: &BorrowedSurfaceTarget<'_>,
        _metrics: SurfaceMetrics,
    ) -> Result<Self::Future, Self::Error> {
        Ok(ready(Ok(Mock {
            services: fret_render::NullRenderServices,
        })))
    }
}

fn noop_waker() -> Waker {
    // SAFETY: all operations are no-ops and the raw pointer is never dereferenced.
    unsafe fn clone(_: *const ()) -> RawWaker {
        RawWaker::new(std::ptr::null(), &VTABLE)
    }
    unsafe fn wake(_: *const ()) {}
    unsafe fn wake_by_ref(_: *const ()) {}
    unsafe fn drop(_: *const ()) {}
    static VTABLE: RawWakerVTable = RawWakerVTable::new(clone, wake, wake_by_ref, drop);
    // SAFETY: `VTABLE` describes a valid no-op raw waker.
    unsafe { Waker::from_raw(RawWaker::new(std::ptr::null(), &VTABLE)) }
}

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

    let _ = fret_render::RenderCoordinator::new(Mock {
        services: fret_render::NullRenderServices,
    });
}

#[test]
fn backend_neutral_service_port_does_not_expose_concrete_renderer_state() {
    let mut coordinator = fret_render::RenderCoordinator::new(Mock {
        services: fret_render::NullRenderServices,
    });

    assert_eq!(coordinator.services().fonts().font_stack_key(), 0);
    assert!(matches!(
        coordinator
            .services()
            .images()
            .register_image(fret_render::RenderImageRegistration {
                width: 1,
                height: 1,
                bytes: &[0, 0, 0, 255],
                color_info: fret_core::ImageColorInfo::srgb_rgba(),
                alpha_mode: fret_core::AlphaMode::Opaque,
            }),
        Err(fret_render::RenderImageRegistrationError::Unsupported)
    ));
}

#[test]
fn async_bootstrap_retains_the_exact_lease_until_binding() {
    let mut owner = SurfaceTargetOwner::new_opaque(
        (),
        SurfaceMetrics::initial(320, 200),
        SurfaceRecoveryAction::NativeSupervisedRestart,
    );
    let mut bootstrap = ReadyBootstrap;
    let mut pending = begin_backend_bootstrap(&mut owner, &mut bootstrap).expect("bootstrap");
    assert!(
        owner.coordinates().is_ok(),
        "pending bootstrap must retain binding"
    );

    let waker = noop_waker();
    let mut context = Context::from_waker(&waker);
    let ready = match unsafe { Pin::new_unchecked(&mut pending) }.poll(&mut context) {
        Poll::Ready(Ok(ready)) => ready,
        other => panic!("expected ready bootstrap, got {other:?}"),
    };
    let coordinator = owner
        .with_target_thread(|token| ready.bind(&token))
        .expect("target thread")
        .expect("bind");
    assert!(coordinator.coordinates().is_some());
}
