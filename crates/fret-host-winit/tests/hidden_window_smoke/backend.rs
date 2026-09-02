use std::cell::Cell;
use std::future::{Ready, ready};
use std::rc::Rc;
use std::task::Poll;
use std::thread::{self, ThreadId};

use fret_render::{
    BackendFailure, BorrowedSurfaceTarget, NullRenderServices, RenderBackend,
    RenderBackendBootstrap, RenderCapabilities, RenderFrame, RenderFrameId, RenderServicePort,
    SurfaceMetrics, SurfaceMetricsUpdate,
};
use raw_window_handle::{HasDisplayHandle, HasWindowHandle};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SmokeBackendError {
    WrongThread,
    MissingWindowHandle,
    MissingDisplayHandle,
}

#[derive(Debug, Default)]
pub(super) struct BackendSignals {
    pub(super) bootstrap_target_calls: Cell<usize>,
    pub(super) create_surface_calls: Cell<usize>,
    pub(super) metrics_calls: Cell<usize>,
    pub(super) render_calls: Cell<usize>,
    pub(super) present_calls: Cell<usize>,
    pub(super) begin_release_calls: Cell<usize>,
    pub(super) poll_release_calls: Cell<usize>,
    pub(super) last_metrics: Cell<Option<SurfaceMetrics>>,
}

fn validate_target_thread_and_handles(
    target: &BorrowedSurfaceTarget<'_>,
    expected_thread: ThreadId,
) -> Result<(), SmokeBackendError> {
    if thread::current().id() != expected_thread {
        return Err(SmokeBackendError::WrongThread);
    }
    target
        .window_handle()
        .map_err(|_| SmokeBackendError::MissingWindowHandle)?;
    target
        .display_handle()
        .map_err(|_| SmokeBackendError::MissingDisplayHandle)?;
    Ok(())
}

#[derive(Debug)]
pub(super) struct SmokeBackend {
    signals: Rc<BackendSignals>,
    expected_thread: ThreadId,
    services: NullRenderServices,
}

// SAFETY: this backend only validates callback-scoped handles and never stores or returns them.
unsafe impl RenderBackend for SmokeBackend {
    type Surface = ();
    type PreparedFrame = RenderFrameId;
    type Error = SmokeBackendError;

    fn capabilities(&self) -> RenderCapabilities {
        RenderCapabilities::default()
    }

    fn services(&mut self) -> &mut dyn RenderServicePort {
        &mut self.services
    }

    fn create_surface(
        &mut self,
        target: &BorrowedSurfaceTarget<'_>,
        _metrics: SurfaceMetrics,
    ) -> Result<Self::Surface, Self::Error> {
        validate_target_thread_and_handles(target, self.expected_thread)?;
        self.signals
            .create_surface_calls
            .set(self.signals.create_surface_calls.get().saturating_add(1));
        Ok(())
    }

    fn update_metrics(
        &mut self,
        _surface: &mut Self::Surface,
        update: SurfaceMetricsUpdate,
    ) -> Result<(), Self::Error> {
        if thread::current().id() != self.expected_thread {
            return Err(SmokeBackendError::WrongThread);
        }
        self.signals
            .metrics_calls
            .set(self.signals.metrics_calls.get().saturating_add(1));
        self.signals.last_metrics.set(Some(update.metrics()));
        Ok(())
    }

    fn render(
        &mut self,
        _surface: &mut Self::Surface,
        frame: RenderFrame<'_>,
    ) -> Result<Self::PreparedFrame, Self::Error> {
        if thread::current().id() != self.expected_thread {
            return Err(SmokeBackendError::WrongThread);
        }
        self.signals
            .render_calls
            .set(self.signals.render_calls.get().saturating_add(1));
        Ok(frame.frame_id())
    }

    fn present(
        &mut self,
        _surface: &mut Self::Surface,
        _prepared: Self::PreparedFrame,
    ) -> Result<(), Self::Error> {
        if thread::current().id() != self.expected_thread {
            return Err(SmokeBackendError::WrongThread);
        }
        self.signals
            .present_calls
            .set(self.signals.present_calls.get().saturating_add(1));
        Ok(())
    }

    fn discard(&mut self, _prepared: Self::PreparedFrame) {}

    fn classify_error(&self, _error: &Self::Error) -> BackendFailure {
        BackendFailure::Fatal
    }

    fn begin_release(&mut self, _surface: &mut Self::Surface) -> Result<(), Self::Error> {
        if thread::current().id() != self.expected_thread {
            return Err(SmokeBackendError::WrongThread);
        }
        self.signals
            .begin_release_calls
            .set(self.signals.begin_release_calls.get().saturating_add(1));
        Ok(())
    }

    fn poll_release(&mut self, _surface: &mut Self::Surface) -> Poll<Result<(), Self::Error>> {
        if thread::current().id() != self.expected_thread {
            return Poll::Ready(Err(SmokeBackendError::WrongThread));
        }
        let calls = self.signals.poll_release_calls.get().saturating_add(1);
        self.signals.poll_release_calls.set(calls);
        if calls == 1 {
            Poll::Pending
        } else {
            Poll::Ready(Ok(()))
        }
    }
}

#[derive(Debug)]
pub(super) struct SmokeBootstrap {
    signals: Rc<BackendSignals>,
    expected_thread: ThreadId,
}

impl SmokeBootstrap {
    pub(super) fn new(signals: Rc<BackendSignals>, expected_thread: ThreadId) -> Self {
        Self {
            signals,
            expected_thread,
        }
    }
}

impl RenderBackendBootstrap for SmokeBootstrap {
    type Backend = SmokeBackend;
    type Error = SmokeBackendError;
    type Future = Ready<Result<Self::Backend, Self::Error>>;

    fn begin(
        &mut self,
        target: &BorrowedSurfaceTarget<'_>,
        _metrics: SurfaceMetrics,
    ) -> Result<Self::Future, Self::Error> {
        validate_target_thread_and_handles(target, self.expected_thread)?;
        self.signals
            .bootstrap_target_calls
            .set(self.signals.bootstrap_target_calls.get().saturating_add(1));
        Ok(ready(Ok(SmokeBackend {
            signals: Rc::clone(&self.signals),
            expected_thread: self.expected_thread,
            services: NullRenderServices,
        })))
    }
}
