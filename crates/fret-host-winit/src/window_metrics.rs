//! Native surface-metrics translation at the exact lifecycle target boundary.
//!
//! Winit reports physical sizes and `f64` scale factors.  The renderer receives a host-assigned
//! monotonic metrics revision first; only after that update is accepted do we enqueue the portable
//! event consumed by the next lifecycle frame.

use fret_core::{Event, Px};
use fret_render::{MetricsUpdateOutcome, RenderBackend, SurfaceMetrics, SurfaceMetricsRevision};
use winit::event::WindowEvent;

use crate::lifecycle_port::NativeWindowTarget;
use crate::render_driver::NativeRenderError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NativeMetricsEvent {
    Resized,
    ScaleChanged,
}

/// Translate one native metrics event after the lifecycle has admitted the exact live target.
pub(crate) fn translate_event<B: RenderBackend>(
    target: &mut NativeWindowTarget<B>,
    event: &WindowEvent,
) -> Result<Option<Event>, NativeRenderError<B::Error>> {
    let (physical_width, physical_height, scale_factor, portable) = match event {
        WindowEvent::SurfaceResized(size) => {
            let scale_factor = target.renderer().metrics().scale_factor();
            (
                size.width,
                size.height,
                scale_factor,
                NativeMetricsEvent::Resized,
            )
        }
        WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
            let (width, height) = target.renderer().metrics().physical_size();
            (
                width,
                height,
                *scale_factor,
                NativeMetricsEvent::ScaleChanged,
            )
        }
        _ => return Ok(None),
    };

    let current = target.renderer().metrics();
    if current.physical_size() == (physical_width, physical_height)
        && current.scale_factor().to_bits() == scale_factor.to_bits()
    {
        return Ok(None);
    }
    let revision = current
        .revision()
        .get()
        .checked_add(1)
        .and_then(SurfaceMetricsRevision::new)
        .ok_or(NativeRenderError::InvalidState(
            "surface metrics revision exhausted",
        ))?;
    let metrics = SurfaceMetrics::new(
        revision,
        physical_width,
        physical_height,
        scale_factor,
        current.color_space(),
        current.visible(),
    )
    .map_err(NativeRenderError::Target)?;
    let portable = match portable {
        NativeMetricsEvent::Resized => {
            let Some((width, height)) = logical_dimensions(metrics) else {
                return Err(NativeRenderError::InvalidState(
                    "native resize has unrepresentable logical dimensions",
                ));
            };
            Event::WindowResized { width, height }
        }
        NativeMetricsEvent::ScaleChanged => {
            let scale_factor = metrics.scale_factor() as f32;
            if !scale_factor.is_finite()
                || scale_factor <= 0.0
                || logical_dimensions(metrics).is_none()
            {
                return Err(NativeRenderError::InvalidState(
                    "native scale change has unrepresentable logical geometry",
                ));
            }
            Event::WindowScaleFactorChanged(scale_factor)
        }
    };

    match target.renderer_mut().update_metrics(metrics)? {
        MetricsUpdateOutcome::Applied(_) => Ok(Some(portable)),
        MetricsUpdateOutcome::AppliedUnbound | MetricsUpdateOutcome::Stale => {
            Err(NativeRenderError::InvalidState(
                "live native target rejected the exact next metrics revision",
            ))
        }
    }
}

fn logical_dimensions(metrics: SurfaceMetrics) -> Option<(Px, Px)> {
    let (width, height) = metrics.physical_size();
    let scale = metrics.scale_factor();
    if !scale.is_finite() || scale <= 0.0 || scale > f64::from(f32::MAX) {
        return None;
    }
    let logical_width = f64::from(width) / scale;
    let logical_height = f64::from(height) / scale;
    if !logical_width.is_finite()
        || !logical_height.is_finite()
        || logical_width > f64::from(f32::MAX)
        || logical_height > f64::from(f32::MAX)
    {
        return None;
    }
    Some((Px(logical_width as f32), Px(logical_height as f32)))
}
