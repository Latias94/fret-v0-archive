use std::cell::RefCell;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::mpsc::Sender;
use std::task::Poll;
use std::time::Instant;

use fret_render::{
    BackendFailure, BorrowedSurfaceTarget, RenderBackend, RenderBackendBootstrap,
    RenderCapabilities, RenderFrame, RenderFrameSource, RenderServicePort, SurfaceMetrics,
    SurfaceMetricsUpdate,
};
use fret_render_wgpu::{
    RenderError, WgpuBackend, WgpuBackendBootstrap, WgpuBackendError, WgpuPreparedFrame,
    WgpuSurface,
};

use crate::report::{FrameSample, GpuCompletion, ProbeState, micros};

pub(crate) struct ObservedBootstrap {
    pub state: Rc<RefCell<ProbeState>>,
    pub completions: Sender<GpuCompletion>,
    pub diagnostics: bool,
}

impl RenderBackendBootstrap for ObservedBootstrap {
    type Backend = ObservedBackend;
    type Error = RenderError;
    type Future = Pin<Box<dyn Future<Output = Result<ObservedBackend, RenderError>>>>;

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
        Ok(Box::pin(observe_bootstrap_completion(
            future,
            state,
            completions,
            diagnostics,
        )))
    }
}

async fn observe_bootstrap_completion(
    future: <WgpuBackendBootstrap as RenderBackendBootstrap>::Future,
    state: Rc<RefCell<ProbeState>>,
    completions: Sender<GpuCompletion>,
    diagnostics: bool,
) -> Result<ObservedBackend, RenderError> {
    let mut inner = future.await.inspect_err(|error| {
        state
            .borrow_mut()
            .failure
            .get_or_insert_with(|| format!("wgpu bootstrap completion failed: {error:?}"));
    })?;
    inner.renderer_mut().set_perf_enabled(diagnostics);
    let info = inner.context().adapter.get_info();
    {
        let mut state = state.borrow_mut();
        state.adapter = Some(format!("{} ({:?})", info.name, info.backend));
        state.device = Some(inner.context().device.clone());
    }
    Ok(ObservedBackend {
        inner,
        state,
        completions,
    })
}

pub(crate) struct ObservedBackend {
    inner: WgpuBackend,
    state: Rc<RefCell<ProbeState>>,
    completions: Sender<GpuCompletion>,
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
        self.state.borrow_mut().surface_creations += 1;
        Ok(surface)
    }

    fn update_metrics(
        &mut self,
        surface: &mut Self::Surface,
        update: SurfaceMetricsUpdate,
    ) -> Result<(), Self::Error> {
        self.inner.update_metrics(surface, update)?;
        self.state.borrow_mut().metrics_updates += 1;
        Ok(())
    }

    fn render(
        &mut self,
        surface: &mut Self::Surface,
        frame: RenderFrame<'_>,
    ) -> Result<Self::PreparedFrame, Self::Error> {
        let start = Instant::now();
        let inner = self.inner.render(surface, frame).inspect_err(|error| {
            self.state
                .borrow_mut()
                .failure
                .get_or_insert_with(|| format!("wgpu render failed: {error:?}"));
        })?;
        let render_cpu_us = micros(start.elapsed());
        let perf = self.inner.renderer_mut().take_last_frame_perf_snapshot();
        let mut sample =
            FrameSample::new(frame.frame_id().get(), frame.metrics(), render_cpu_us, perf);
        sample.flat_scene_ops = match frame.source() {
            RenderFrameSource::FlatCompat { scene } => {
                Some(u64::try_from(scene.ops().len()).unwrap_or(u64::MAX))
            }
            RenderFrameSource::ChunkManifest { .. } => None,
        };
        {
            let state = self.state.borrow();
            sample.input_started = state.pending_input;
            sample.local_revision = state.pending_revision;
        }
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
        self.inner.classify_error(error)
    }

    fn begin_release(&mut self, surface: &mut Self::Surface) -> Result<(), Self::Error> {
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
            ));
            let mut context = Context::from_waker(Waker::noop());
            assert!(matches!(
                observed.as_mut().poll(&mut context),
                Poll::Ready(Err(RenderError::WgpuBootstrapInvariant))
            ));
            let state = state.borrow();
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
