//! Native surface-metrics translation at the exact lifecycle target boundary.
//!
//! Winit reports physical sizes and `f64` scale factors. Ordinary callbacks update the renderer
//! before enqueueing input. During rebind, validated portable geometry stays ordered with input
//! while the renderer coalesces its latest deferred metrics until acknowledgement.

use fret_core::{Event, Point, Px, Rect, Size};
use fret_render::{MetricsUpdateOutcome, RenderBackend, SurfaceMetrics, SurfaceMetricsRevision};
use winit::event::WindowEvent;

use crate::lifecycle_port::NativeWindowTarget;
use crate::render_driver::NativeRenderError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NativeMetricsEvent {
    Resized,
    ScaleChanged,
}

type PortableMetricEvents = (Event, Option<Event>);

/// Logical geometry of the input prefix, independently of a renderer's later metrics.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct NativeInputGeometry {
    pub(crate) bounds: Rect,
    pub(crate) scale_factor: f32,
}

impl NativeInputGeometry {
    pub(crate) fn with_event(self, event: &Event) -> Result<Self, ()> {
        let mut next = self;
        match event {
            Event::WindowResized { width, height } => {
                if !width.0.is_finite() || !height.0.is_finite() || width.0 < 0.0 || height.0 < 0.0
                {
                    return Err(());
                }
                next.bounds.size = Size::new(*width, *height);
            }
            Event::WindowScaleFactorChanged(scale) => {
                if !scale.is_finite() || *scale <= 0.0 {
                    return Err(());
                }
                next.scale_factor = *scale;
            }
            _ => {}
        }
        Ok(next)
    }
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

    pub(crate) const fn scale_factor(self) -> f64 {
        self.scale_factor
    }

    pub(crate) fn input_geometry(self) -> Option<NativeInputGeometry> {
        let (width, height) = logical_dimensions(self)?;
        Some(NativeInputGeometry {
            bounds: Rect::new(Point::default(), Size::new(width, height)),
            scale_factor: self.scale_factor as f32,
        })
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

    /// A scale transition includes its logical size; the queue finishes this adjacent packet.
    pub(crate) fn portable_events(self) -> Option<PortableMetricEvents> {
        let (width, height) = logical_dimensions(self.metrics)?;
        let resize = Event::WindowResized { width, height };
        match self.event {
            NativeMetricsEvent::Resized => Some((resize, None)),
            NativeMetricsEvent::ScaleChanged => Some((
                Event::WindowScaleFactorChanged(self.metrics.scale_factor as f32),
                Some(resize),
            )),
        }
    }

    /// Apply this owned update only after the exact target has a bound renderer again.
    pub(crate) fn apply<B: RenderBackend>(
        self,
        target: &mut NativeWindowTarget<B>,
    ) -> Result<Option<PortableMetricEvents>, NativeRenderError<B::Error>> {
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
        let portable = self
            .portable_events()
            .ok_or(NativeRenderError::InvalidState(
                "native metrics have unrepresentable logical geometry",
            ))?;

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
) -> Result<Option<PortableMetricEvents>, NativeRenderError<B::Error>> {
    let basis = NativeSurfaceMetricState::from_metrics(target.renderer().metrics());
    let Some(event) = DeferredNativeMetricsEvent::from_window_event(basis, event) else {
        return Ok(None);
    };
    event.apply(target)
}

fn logical_dimensions(metrics: NativeSurfaceMetricState) -> Option<(Px, Px)> {
    let width = metrics.physical_width;
    let height = metrics.physical_height;
    let scale = metrics.scale_factor;
    if !scale.is_finite() || scale <= 0.0 || scale > f64::from(f32::MAX) || scale as f32 <= 0.0 {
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
