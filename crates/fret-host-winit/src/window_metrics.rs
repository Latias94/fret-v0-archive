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

/// Owned native metrics state that can survive an acknowledged renderer rebind.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct NativeSurfaceMetricState {
    physical_width: u32,
    physical_height: u32,
    scale_factor: f64,
}

impl NativeSurfaceMetricState {
    pub(crate) const fn from_metrics(metrics: SurfaceMetrics) -> Self {
        let (physical_width, physical_height) = metrics.physical_size();
        Self {
            physical_width,
            physical_height,
            scale_factor: metrics.scale_factor(),
        }
    }
}

/// One owned metrics event deferred while a renderer binding is being recreated.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct DeferredNativeMetricsEvent {
    metrics: NativeSurfaceMetricState,
    event: NativeMetricsEvent,
}

impl DeferredNativeMetricsEvent {
    /// Copy a winit metrics event without borrowing the event beyond this call.
    pub(crate) fn from_window_event(
        basis: NativeSurfaceMetricState,
        event: &WindowEvent,
    ) -> Option<Self> {
        let (metrics, event) = match event {
            WindowEvent::SurfaceResized(size) => (
                NativeSurfaceMetricState {
                    physical_width: size.width,
                    physical_height: size.height,
                    scale_factor: basis.scale_factor,
                },
                NativeMetricsEvent::Resized,
            ),
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => (
                NativeSurfaceMetricState {
                    physical_width: basis.physical_width,
                    physical_height: basis.physical_height,
                    scale_factor: *scale_factor,
                },
                NativeMetricsEvent::ScaleChanged,
            ),
            _ => return None,
        };
        (metrics != basis).then_some(Self { metrics, event })
    }

    pub(crate) const fn metrics(self) -> NativeSurfaceMetricState {
        self.metrics
    }

    /// Apply this owned update only after the exact target has a bound renderer again.
    pub(crate) fn apply<B: RenderBackend>(
        self,
        target: &mut NativeWindowTarget<B>,
    ) -> Result<Option<Event>, NativeRenderError<B::Error>> {
        let current = target.renderer().metrics();
        if NativeSurfaceMetricState::from_metrics(current) == self.metrics {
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
            self.metrics.physical_width,
            self.metrics.physical_height,
            self.metrics.scale_factor,
            current.color_space(),
            current.visible(),
        )
        .map_err(NativeRenderError::Target)?;
        let portable = match self.event {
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
}

/// Translate one native metrics event after the lifecycle has admitted the exact live target.
pub(crate) fn translate_event<B: RenderBackend>(
    target: &mut NativeWindowTarget<B>,
    event: &WindowEvent,
) -> Result<Option<Event>, NativeRenderError<B::Error>> {
    let basis = NativeSurfaceMetricState::from_metrics(target.renderer().metrics());
    let Some(event) = DeferredNativeMetricsEvent::from_window_event(basis, event) else {
        return Ok(None);
    };
    event.apply(target)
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
