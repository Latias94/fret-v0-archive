//! Adapter from the backend-neutral render contract to the existing wgpu renderer.

use fret_render::{
    BackendFailure, BorrowedSurfaceTarget, RenderBackend, RenderCapabilities,
    RenderErrorDisposition, RenderFrame, RenderFrameSource, SurfaceCoordinates, SurfaceMetrics,
    SurfaceMetricsUpdate, SurfaceTargetError,
};
use raw_window_handle::{HandleError, HasDisplayHandle, HasWindowHandle};
use std::collections::HashMap;
use std::mem::ManuallyDrop;
use std::task::Poll;

use crate::renderer::{
    ClearColor as WgpuClearColor, RenderSceneParams, RenderSceneSourceSelection,
};
use crate::{RenderError, SurfaceAcquireError, SurfaceState, WgpuContext};

/// Concrete prepared frame retained between backend-neutral render and present calls.
pub struct WgpuPreparedFrame {
    frame: wgpu::SurfaceTexture,
    commands: wgpu::CommandBuffer,
}

#[derive(Debug)]
pub enum WgpuBackendError {
    Target(SurfaceTargetError),
    Render(RenderError),
    DeviceLost { reason: wgpu::DeviceLostReason },
    DeviceIdentityChanged,
    DevicePoll(wgpu::PollError),
}

/// Wgpu implementation of [`fret_render::RenderBackend`].
pub struct WgpuBackend {
    pub(crate) context: WgpuContext,
    pub(crate) renderer: crate::Renderer,
    pub(crate) images: HashMap<fret_core::ImageId, crate::contract_services::ManagedImage>,
    pub(crate) prebound_surface: Option<wgpu::Surface<'static>>,
    pub(crate) prebound_coordinates: Option<SurfaceCoordinates>,
}

impl WgpuBackend {
    /// Construct a renderer for the context's originally requested device and queue.
    ///
    /// # Panics
    ///
    /// Panics before renderer allocation if handles were replaced, loss is already reported, or
    /// the admission poll fails. This infallible constructor cannot return a typed health error.
    /// Successful admission does not make construction atomic with a later device fault.
    pub fn from_context(context: WgpuContext) -> Self {
        context
            .check_device_health()
            .expect("WgpuBackend requires its original device and queue without reported loss");
        let renderer = crate::Renderer::new(&context.adapter, &context.device);
        Self {
            context,
            renderer,
            images: HashMap::new(),
            prebound_surface: None,
            prebound_coordinates: None,
        }
    }

    pub(crate) fn from_context_with_surface(
        context: WgpuContext,
        surface: wgpu::Surface<'static>,
        coordinates: SurfaceCoordinates,
    ) -> Self {
        context
            .check_device_health()
            .expect("WgpuBackend requires its original device and queue without reported loss");
        let renderer = crate::Renderer::new(&context.adapter, &context.device);
        Self {
            context,
            renderer,
            images: HashMap::new(),
            prebound_surface: Some(surface),
            prebound_coordinates: Some(coordinates),
        }
    }

    pub fn context(&self) -> &WgpuContext {
        &self.context
    }

    pub fn renderer(&self) -> &crate::Renderer {
        &self.renderer
    }

    pub fn renderer_mut(&mut self) -> &mut crate::Renderer {
        &mut self.renderer
    }
}

pub struct WgpuSurface {
    state: SurfaceState<'static>,
}

#[cfg(feature = "scene-encoding-reference")]
impl WgpuSurface {
    /// Returns the actual wgpu configuration; desired latency is not a queue-depth proof.
    #[doc(hidden)]
    pub fn configuration(&self) -> &wgpu::SurfaceConfiguration {
        &self.state.config
    }
}

fn source_selection(source: RenderFrameSource<'_>) -> RenderSceneSourceSelection<'_> {
    match source {
        RenderFrameSource::FlatCompat { scene } => RenderSceneSourceSelection::flat_compat(scene),
        RenderFrameSource::ChunkManifest {
            manifest,
            debug_scene,
        } => RenderSceneSourceSelection::chunk_manifest(manifest, debug_scene),
    }
}

fn clear_color(clear: fret_render::ClearColor) -> WgpuClearColor {
    WgpuClearColor(wgpu::Color {
        r: f64::from(clear.red),
        g: f64::from(clear.green),
        b: f64::from(clear.blue),
        a: f64::from(clear.alpha),
    })
}

fn target_handle_error(error: HandleError) -> SurfaceTargetError {
    match error {
        HandleError::NotSupported => SurfaceTargetError::HandleNotSupported,
        HandleError::Unavailable => SurfaceTargetError::HandleUnavailable,
        _ => SurfaceTargetError::HandleUnavailable,
    }
}

fn take_prebound_surface<S>(
    surface: &mut Option<S>,
    coordinates: &mut Option<SurfaceCoordinates>,
    requested: SurfaceCoordinates,
) -> Result<Option<S>, SurfaceTargetError> {
    if let Some(expected) = *coordinates
        && requested != expected
    {
        return Err(SurfaceTargetError::CoordinatesMismatch);
    }
    let surface = surface.take();
    // The guard authenticates only the one-shot bootstrap surface. Later binding generations
    // create their own surface under the current target-thread borrow.
    *coordinates = None;
    Ok(surface)
}

fn render_error_disposition(
    failure: BackendFailure,
    error: &WgpuBackendError,
) -> RenderErrorDisposition {
    match (failure, error) {
        (
            BackendFailure::Transient,
            WgpuBackendError::Render(RenderError::SurfaceAcquireFailed {
                source: SurfaceAcquireError::Occluded,
            }),
        ) => RenderErrorDisposition::Occluded,
        (failure, _) => RenderErrorDisposition::Failure(failure),
    }
}

// SAFETY: WgpuSurface is destroyed before the coordinator releases its target lease, and the
// adapter never returns or stores raw handles outside that lease-dominated surface.
unsafe impl RenderBackend for WgpuBackend {
    type Surface = WgpuSurface;
    type PreparedFrame = WgpuPreparedFrame;
    type Error = WgpuBackendError;

    fn capabilities(&self) -> RenderCapabilities {
        let capabilities = crate::RendererCapabilities::from_wgpu_context(&self.context);
        RenderCapabilities {
            chunk_manifest: true,
            external_images: capabilities.streaming_images.external_texture_import,
            transparent_target: true,
        }
    }

    fn services(&mut self) -> &mut dyn fret_render::RenderServicePort {
        self
    }

    fn check_health(&mut self) -> Result<(), Self::Error> {
        self.context.check_device_health()
    }

    fn create_surface(
        &mut self,
        target: &BorrowedSurfaceTarget<'_>,
        metrics: SurfaceMetrics,
    ) -> Result<Self::Surface, Self::Error> {
        self.context.check_device_health()?;
        let surface = if let Some(surface) = take_prebound_surface(
            &mut self.prebound_surface,
            &mut self.prebound_coordinates,
            target.coordinates(),
        )
        .map_err(WgpuBackendError::Target)?
        {
            surface
        } else {
            let window_handle = target
                .window_handle()
                .map_err(target_handle_error)
                .map_err(WgpuBackendError::Target)?
                .as_raw();
            let display_handle = match target.display_handle() {
                Ok(handle) => Some(handle.as_raw()),
                Err(HandleError::NotSupported) => None,
                Err(error) => return Err(WgpuBackendError::Target(target_handle_error(error))),
            };
            // SAFETY: the SurfaceTargetLease retains the host target for the entire lifetime of the
            // returned WgpuSurface.  The only raw-handle borrow is made inside the target-thread
            // callback supplied by fret-render.
            unsafe {
                self.context
                    .instance
                    .create_surface_unsafe(wgpu::SurfaceTargetUnsafe::RawHandle {
                        raw_display_handle: display_handle,
                        raw_window_handle: window_handle,
                    })
            }
            .map_err(|source| {
                WgpuBackendError::Render(RenderError::CreateSurfaceFailed { source })
            })?
        };
        // A late health failure keeps newly acquired surface custody at the process boundary,
        // matching the coordinator's quarantine retention rather than implying a safe release.
        let surface = ManuallyDrop::new(surface);
        self.context.check_reported_device_health()?;
        let (width, height) = metrics.physical_size();
        let state = ManuallyDrop::new(SurfaceState::new(
            &self.context.adapter,
            &self.context.device,
            ManuallyDrop::into_inner(surface),
            width,
            height,
        ));
        self.context.check_reported_device_health()?;
        let state = ManuallyDrop::into_inner(state).map_err(WgpuBackendError::Render)?;
        Ok(WgpuSurface { state })
    }

    fn update_metrics(
        &mut self,
        surface: &mut Self::Surface,
        update: SurfaceMetricsUpdate,
    ) -> Result<(), Self::Error> {
        self.context.check_device_health()?;
        let (width, height) = update.metrics().physical_size();
        let resized = surface
            .state
            .resize(&self.context.device, width, height)
            .map_err(WgpuBackendError::Render);
        self.context.check_reported_device_health()?;
        resized
    }

    fn render(
        &mut self,
        surface: &mut Self::Surface,
        frame: RenderFrame<'_>,
    ) -> Result<Self::PreparedFrame, Self::Error> {
        self.context.check_device_health()?;
        let acquired = ManuallyDrop::new(surface.state.get_current_frame_view());
        self.context.check_reported_device_health()?;
        let acquired = ManuallyDrop::new(ManuallyDrop::into_inner(acquired).map_err(|source| {
            WgpuBackendError::Render(RenderError::SurfaceAcquireFailed { source })
        })?);
        let command_buffer = ManuallyDrop::new(self.renderer.render_scene(
            &self.context.device,
            &self.context.queue,
            RenderSceneParams {
                format: surface.state.format(),
                target_view: &acquired.1,
                source: source_selection(frame.source()),
                clear: clear_color(frame.clear()),
                scale_factor: frame.metrics().scale_factor() as f32,
                viewport_size: frame.metrics().physical_size(),
            },
        ));
        self.context.check_reported_device_health()?;
        let (surface_texture, _target_view) = ManuallyDrop::into_inner(acquired);
        Ok(WgpuPreparedFrame {
            frame: surface_texture,
            commands: ManuallyDrop::into_inner(command_buffer),
        })
    }

    fn present(
        &mut self,
        _surface: &mut Self::Surface,
        prepared: Self::PreparedFrame,
    ) -> Result<(), Self::Error> {
        // The coordinator normally checks before transferring this frame. A callback can still
        // arrive afterward. Retain consumed custody until process/page teardown on a late error
        // or poll panic, as in coordinator quarantine; dropping this backend must not release it.
        let prepared = ManuallyDrop::new(prepared);
        self.context.check_device_health()?;
        let WgpuPreparedFrame { frame, commands } = ManuallyDrop::into_inner(prepared);
        let frame = ManuallyDrop::new(frame);
        self.context.queue.submit(Some(commands));
        self.context.check_reported_device_health()?;
        ManuallyDrop::into_inner(frame).present();
        Ok(())
    }

    fn discard(&mut self, prepared: Self::PreparedFrame) {
        let prepared = ManuallyDrop::new(prepared);
        if self.context.check_reported_device_health().is_ok() {
            drop(ManuallyDrop::into_inner(prepared));
        }
    }

    fn classify_error(&self, error: &Self::Error) -> BackendFailure {
        // Reported shared-device loss outranks a surface-only rebind, including a callback that
        // arrived after an operation returned its ordinary surface error.
        if self.context.check_reported_device_health().is_err() {
            return BackendFailure::Fatal;
        }
        match error {
            WgpuBackendError::DeviceLost { .. }
            | WgpuBackendError::DeviceIdentityChanged
            | WgpuBackendError::DevicePoll(_) => BackendFailure::Fatal,
            WgpuBackendError::Render(RenderError::SurfaceAcquireFailed {
                source: SurfaceAcquireError::Lost | SurfaceAcquireError::Outdated,
            }) => BackendFailure::RebindRequired,
            WgpuBackendError::Render(RenderError::SurfaceAcquireFailed {
                source: SurfaceAcquireError::OutOfMemory,
            }) => BackendFailure::Fatal,
            _ => BackendFailure::Transient,
        }
    }

    fn classify_render_error(&self, error: &Self::Error) -> RenderErrorDisposition {
        render_error_disposition(self.classify_error(error), error)
    }

    fn begin_release(&mut self, _surface: &mut Self::Surface) -> Result<(), Self::Error> {
        Ok(())
    }

    fn poll_release(&mut self, _surface: &mut Self::Surface) -> Poll<Result<(), Self::Error>> {
        Poll::Ready(Ok(()))
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod mixed_input_tests;

#[cfg(test)]
#[path = "contract_backend/prebound_tests.rs"]
mod prebound_tests;

#[cfg(test)]
#[path = "contract_backend/render_error_tests.rs"]
mod render_error_tests;

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "contract_backend/device_health_tests.rs"]
mod device_health_tests;
