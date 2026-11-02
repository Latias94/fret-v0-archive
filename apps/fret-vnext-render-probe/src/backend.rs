use std::cell::RefCell;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::mpsc::Sender;
use std::task::Poll;
use std::time::Instant;

use fret_render::{
    BackendFailure, BorrowedSurfaceTarget, RenderBackend, RenderBackendBootstrap,
    RenderCapabilities, RenderErrorDisposition, RenderFrame, RenderFrameSource, RenderServicePort,
    SurfaceMetrics, SurfaceMetricsUpdate,
};
use fret_render_wgpu::{
    WgpuBackend, WgpuBackendBootstrap, WgpuBackendError, WgpuPreparedFrame, WgpuSurface,
};

use crate::font_environment;
use crate::report::{FrameSample, GpuCompletion, ProbeState, micros};
use crate::unrelated_image::{Control, GpuFixture};

pub(crate) struct ObservedBootstrap {
    pub state: Rc<RefCell<ProbeState>>,
    pub completions: Sender<GpuCompletion>,
    pub diagnostics: bool,
    pub bundled_fonts: bool,
    pub direct_compact_reference: bool,
    pub unrelated_image: Option<Rc<RefCell<Control>>>,
}

impl RenderBackendBootstrap for ObservedBootstrap {
    type Backend = ObservedBackend;
    type Error = anyhow::Error;
    type Future = Pin<Box<dyn Future<Output = Result<ObservedBackend, Self::Error>>>>;

    fn begin(
        &mut self,
        target: &BorrowedSurfaceTarget<'_>,
        metrics: SurfaceMetrics,
    ) -> Result<Self::Future, Self::Error> {
        let future = WgpuBackendBootstrap
            .begin(target, metrics)
            .inspect_err(|error| {
                self.state
                    .borrow_mut()
                    .failure
                    .get_or_insert_with(|| format!("wgpu bootstrap start failed: {error:?}"));
            })?;
        let state = Rc::clone(&self.state);
        let completions = self.completions.clone();
        let diagnostics = self.diagnostics;
        let bundled_fonts = self.bundled_fonts;
        let direct_compact_reference = self.direct_compact_reference;
        let unrelated_image = self.unrelated_image.clone();
        Ok(Box::pin(observe_bootstrap_completion(
            future,
            state,
            completions,
            diagnostics,
            bundled_fonts,
            direct_compact_reference,
            unrelated_image,
        )))
    }
}

pub(crate) async fn observe_bootstrap_completion(
    future: <WgpuBackendBootstrap as RenderBackendBootstrap>::Future,
    state: Rc<RefCell<ProbeState>>,
    completions: Sender<GpuCompletion>,
    diagnostics: bool,
    bundled_fonts: bool,
    direct_compact_reference: bool,
    unrelated_image: Option<Rc<RefCell<Control>>>,
) -> anyhow::Result<ObservedBackend> {
    let mut inner = future.await.inspect_err(|error| {
        state
            .borrow_mut()
            .failure
            .get_or_insert_with(|| format!("wgpu bootstrap completion failed: {error:?}"));
    })?;
    #[cfg(feature = "scene-encoding-reference")]
    let selection_accepted =
        !direct_compact_reference || inner.renderer_mut().enable_direct_compact_reference();
    #[cfg(not(feature = "scene-encoding-reference"))]
    let selection_accepted = !direct_compact_reference;
    #[cfg(feature = "scene-encoding-reference")]
    let applied = inner.renderer().direct_compact_reference_enabled();
    #[cfg(not(feature = "scene-encoding-reference"))]
    let applied = false;
    state.borrow_mut().direct_compact_reference_applied = Some(applied);
    if !selection_accepted || applied != direct_compact_reference {
        let message = format!(
            "fresh Renderer reference configuration failed: requested={direct_compact_reference}, applied={applied}, feature_compiled={}",
            cfg!(feature = "scene-encoding-reference")
        );
        state
            .borrow_mut()
            .failure
            .get_or_insert_with(|| message.clone());
        anyhow::bail!(message);
    }
    if bundled_fonts {
        let environment =
            font_environment::configure(inner.renderer_mut()).inspect_err(|error| {
                state
                    .borrow_mut()
                    .failure
                    .get_or_insert_with(|| format!("bundled font bootstrap failed: {error:#}"));
            })?;
        state.borrow_mut().font_environment = Some(environment);
        if diagnostics {
            inner.renderer_mut().begin_text_diagnostics_frame();
        }
    }
    inner.renderer_mut().set_perf_enabled(diagnostics);
    let unrelated_image = unrelated_image
        .map(|control| GpuFixture::new(&mut inner, control))
        .transpose()
        .inspect_err(|error| {
            state
                .borrow_mut()
                .failure
                .get_or_insert_with(|| format!("image fixture bootstrap failed: {error:#}"));
        })?;
    let info = inner.context().adapter.get_info();
    {
        let mut state = state.borrow_mut();
        state.adapter = Some(format!("{} ({:?})", info.name, info.backend));
        state.device = Some(inner.context().device.as_ref().clone());
    }
    Ok(ObservedBackend {
        inner,
        state,
        completions,
        capture_font_resolution: bundled_fonts && diagnostics,
        unrelated_image,
        require_shared_surface_compatibility: false,
    })
}

pub(crate) struct ObservedBackend {
    inner: WgpuBackend,
    state: Rc<RefCell<ProbeState>>,
    completions: Sender<GpuCompletion>,
    capture_font_resolution: bool,
    unrelated_image: Option<GpuFixture>,
    require_shared_surface_compatibility: bool,
}

impl ObservedBackend {
    pub(crate) fn require_shared_surface_compatibility(mut self) -> Self {
        self.require_shared_surface_compatibility = true;
        self
    }
}

pub(crate) struct ObservedFrame {
    inner: WgpuPreparedFrame,
    sample: FrameSample,
}

// SAFETY: every target/surface/prepared frame is delegated to WgpuBackend unchanged. The probe
// retains only code-free observations and a Device clone, never a borrowed target handle.
unsafe impl RenderBackend for ObservedBackend {
    type Surface = WgpuSurface;
    type PreparedFrame = ObservedFrame;
    type Error = WgpuBackendError;

    fn check_health(&mut self) -> Result<(), Self::Error> {
        self.inner.check_health()
    }

    fn capabilities(&self) -> RenderCapabilities {
        self.inner.capabilities()
    }

    fn services(&mut self) -> &mut dyn RenderServicePort {
        self.inner.services()
    }

    fn create_surface(
        &mut self,
        target: &BorrowedSurfaceTarget<'_>,
        metrics: SurfaceMetrics,
    ) -> Result<Self::Surface, Self::Error> {
        let surface = self.inner.create_surface(target, metrics)?;
        let mut state = self.state.borrow_mut();
        state.surface_creations += 1;
        #[cfg(feature = "scene-encoding-reference")]
        state.observe_surface_configuration(surface.configuration());
        Ok(surface)
    }

    fn update_metrics(
        &mut self,
        surface: &mut Self::Surface,
        update: SurfaceMetricsUpdate,
    ) -> Result<(), Self::Error> {
        self.inner.update_metrics(surface, update)?;
        let mut state = self.state.borrow_mut();
        state.metrics_updates += 1;
        #[cfg(feature = "scene-encoding-reference")]
        state.observe_surface_configuration(surface.configuration());
        Ok(())
    }

    fn render(
        &mut self,
        surface: &mut Self::Surface,
        frame: RenderFrame<'_>,
    ) -> Result<Self::PreparedFrame, Self::Error> {
        let start = Instant::now();
        let image_upload_cpu_us = if let Some(fixture) = &mut self.unrelated_image {
            let upload_started = Instant::now();
            let applied = fixture.apply_pending(&mut self.inner).map_err(|error| {
                self.state
                    .borrow_mut()
                    .failure
                    .get_or_insert_with(|| format!("unrelated image update failed: {error:#}"));
                WgpuBackendError::Render(fret_render_wgpu::RenderError::WgpuBootstrapInvariant)
            })?;
            applied.then(|| micros(upload_started.elapsed()))
        } else {
            None
        };
        #[cfg(feature = "managed-validation-native")]
        if let Some(trace) = &mut self.state.borrow_mut().native_acquire_trace {
            trace.backend_render_attempts = trace.backend_render_attempts.saturating_add(1);
            trace.record(
                "backend-render-enter",
                serde_json::json!({
                    "attempt": trace.backend_render_attempts,
                    "frame_id": frame.frame_id().get(),
                    "physical_size": frame.metrics().physical_size(),
                }),
            );
        }
        let inner = self.inner.render(surface, frame).inspect_err(|error| {
            let occluded = matches!(
                self.classify_render_error(error),
                RenderErrorDisposition::Occluded
            );
            let mut state = self.state.borrow_mut();
            if !occluded {
                state
                    .failure
                    .get_or_insert_with(|| format!("wgpu render failed: {error:?}"));
            }
            #[cfg(feature = "managed-validation-native")]
            if let Some(trace) = &mut state.native_acquire_trace {
                trace.record(
                    "backend-render-error",
                    serde_json::json!({
                        "attempt": trace.backend_render_attempts, "error": format!("{error:?}"),
                    }),
                );
            }
        })?;
        #[cfg(feature = "managed-validation-native")]
        if let Some(trace) = &mut self.state.borrow_mut().native_acquire_trace {
            trace.record(
                "backend-render-prepared",
                serde_json::json!({
                    "attempt": trace.backend_render_attempts, "frame_id": frame.frame_id().get(),
                }),
            );
        }
        let render_cpu_us = micros(start.elapsed());
        if self.capture_font_resolution {
            let mut state = self.state.borrow_mut();
            let resolution = font_environment::first_frame_resolution(
                self.inner.renderer(),
                fret_core::FrameId(frame.frame_id().get()),
            );
            if let Err(error) = font_environment::validate_resolution(&resolution) {
                state.failure.get_or_insert_with(|| error.to_string());
            }
            state.font_resolution = Some(resolution);
            self.capture_font_resolution = false;
        }
        let perf = self.inner.renderer_mut().take_last_frame_perf_snapshot();
        let mut sample =
            FrameSample::new(frame.frame_id().get(), frame.metrics(), render_cpu_us, perf);
        sample.image_upload_cpu_us = image_upload_cpu_us;
        if let Some(fixture) = &mut self.unrelated_image {
            sample.image_observed = Some(fixture.observe(perf.as_ref()).map_err(|error| {
                self.state
                    .borrow_mut()
                    .failure
                    .get_or_insert_with(|| format!("image frame observation failed: {error:#}"));
                WgpuBackendError::Render(fret_render_wgpu::RenderError::WgpuBootstrapInvariant)
            })?);
        }
        match frame.source() {
            RenderFrameSource::FlatCompat { scene } => {
                sample.flat_scene_ops = Some(u64::try_from(scene.ops().len()).unwrap_or(u64::MAX));
            }
            RenderFrameSource::ChunkManifest { manifest, .. } => {
                sample.chunk_manifest_entries =
                    Some(u64::try_from(manifest.len()).unwrap_or(u64::MAX));
                sample.chunk_manifest_ops =
                    Some(u64::try_from(manifest.ops_len()).unwrap_or(u64::MAX));
            }
        }
        self.state.borrow().stamp_frame(&mut sample);
        Ok(ObservedFrame { inner, sample })
    }

    fn present(
        &mut self,
        surface: &mut Self::Surface,
        mut prepared: Self::PreparedFrame,
    ) -> Result<(), Self::Error> {
        let submitted = Instant::now();
        self.inner.present(surface, prepared.inner)?;
        prepared.sample.present_cpu_us = micros(submitted.elapsed());
        prepared.sample.input_to_present_return_us = prepared
            .sample
            .input_started
            .map(|started| micros(started.elapsed()));
        let frame_id = prepared.sample.frame_id;
        let completions = self.completions.clone();
        self.inner.context().queue.on_submitted_work_done(move || {
            let _ = completions.send(GpuCompletion {
                frame_id,
                observed_after_us: micros(submitted.elapsed()),
                observed_at: Instant::now(),
            });
        });
        self.state.borrow_mut().record_presented(prepared.sample);
        Ok(())
    }

    fn discard(&mut self, prepared: Self::PreparedFrame) {
        self.inner.discard(prepared.inner);
    }

    fn classify_error(&self, error: &Self::Error) -> BackendFailure {
        // A later lifecycle target must use the original shared adapter/device. Failure to
        // configure its fresh surface cannot be repaired by silently selecting another device.
        if self.require_shared_surface_compatibility
            && matches!(
                error,
                WgpuBackendError::Render(
                    fret_render_wgpu::RenderError::SurfaceNoFormats
                        | fret_render_wgpu::RenderError::SurfaceNoPresentModes
                        | fret_render_wgpu::RenderError::SurfaceNoAlphaModes
                        | fret_render_wgpu::RenderError::SurfaceConfigureFailed { .. }
                )
            )
        {
            return BackendFailure::Fatal;
        }
        self.inner.classify_error(error)
    }

    fn classify_render_error(&self, error: &Self::Error) -> RenderErrorDisposition {
        if matches!(
            self.inner.classify_render_error(error),
            RenderErrorDisposition::Occluded
        ) && self.classify_error(error) == BackendFailure::Transient
        {
            RenderErrorDisposition::Occluded
        } else {
            RenderErrorDisposition::Failure(self.classify_error(error))
        }
    }

    fn begin_release(&mut self, surface: &mut Self::Surface) -> Result<(), Self::Error> {
        if let Some(fixture) = self.unrelated_image.take() {
            fixture.release(&mut self.inner).map_err(|error| {
                self.state
                    .borrow_mut()
                    .failure
                    .get_or_insert_with(|| format!("image resource release failed: {error:#}"));
                WgpuBackendError::Render(fret_render_wgpu::RenderError::WgpuBootstrapInvariant)
            })?;
        }
        self.inner.begin_release(surface)?;
        self.state.borrow_mut().releases_started += 1;
        Ok(())
    }

    fn poll_release(&mut self, surface: &mut Self::Surface) -> Poll<Result<(), Self::Error>> {
        let result = self.inner.poll_release(surface);
        if matches!(&result, Poll::Ready(Ok(()))) {
            self.state.borrow_mut().releases_acknowledged += 1;
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use fret_render_wgpu::RenderError;
    use std::sync::mpsc;
    use std::task::{Context, Waker};

    use super::*;

    #[test]
    fn asynchronous_bootstrap_failure_preserves_the_original_first_error() {
        for existing in [None, Some("earlier GPU failure".to_string())] {
            let mut initial = ProbeState::default();
            initial.failure = existing.clone();
            let state = Rc::new(RefCell::new(initial));
            let (sender, _receiver) = mpsc::channel();
            let future = Box::pin(async { Err(RenderError::WgpuBootstrapInvariant) });
            let mut observed = std::pin::pin!(observe_bootstrap_completion(
                future,
                Rc::clone(&state),
                sender,
                false,
                false,
                false,
                None,
            ));
            let mut context = Context::from_waker(Waker::noop());
            assert!(matches!(
                observed.as_mut().poll(&mut context),
                Poll::Ready(Err(error))
                    if matches!(error.downcast_ref::<RenderError>(), Some(RenderError::WgpuBootstrapInvariant))
            ));
            let state = state.borrow();
            assert!(state.direct_compact_reference_applied.is_none());
            if let Some(existing) = existing {
                assert_eq!(state.failure.as_deref(), Some(existing.as_str()));
            } else {
                let failure = state
                    .failure
                    .as_deref()
                    .expect("original initialization error");
                assert!(failure.contains("bootstrap completion"));
                assert!(failure.contains("WgpuBootstrapInvariant"));
            }
        }
    }
}
