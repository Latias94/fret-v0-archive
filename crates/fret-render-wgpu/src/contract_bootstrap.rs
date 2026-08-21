//! Surface-compatible asynchronous bootstrap for the backend-neutral render contract.

use crate::{RenderError, WgpuBackend, WgpuContext};
use fret_render::{BorrowedSurfaceTarget, RenderBackendBootstrap, SurfaceMetrics};
use std::future::Future;
use std::pin::Pin;

/// Default wgpu bootstrap used by host composition.
#[derive(Debug, Default, Clone, Copy)]
pub struct WgpuBackendBootstrap;

impl RenderBackendBootstrap for WgpuBackendBootstrap {
    type Backend = WgpuBackend;
    type Error = RenderError;
    type Future = Pin<Box<dyn Future<Output = Result<Self::Backend, Self::Error>>>>;

    fn begin(
        &mut self,
        target: &BorrowedSurfaceTarget<'_>,
        _metrics: SurfaceMetrics,
    ) -> Result<Self::Future, Self::Error> {
        let coordinates = target.coordinates();
        let future = WgpuContext::begin_with_surface_target(target)?;
        Ok(Box::pin(async move {
            let (context, surface) = future.await?;
            Ok(WgpuBackend::from_context_with_surface(
                context,
                surface,
                coordinates,
            ))
        }))
    }
}
