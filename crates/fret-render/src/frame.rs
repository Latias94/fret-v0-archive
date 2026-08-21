//! Backend-neutral frame input.

use fret_core::{Scene, SceneChunkManifest};

use crate::{SurfaceCoordinates, SurfaceMetrics, SurfaceMetricsRevision};

/// Monotonic identity for one submitted render frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RenderFrameId(u64);

impl RenderFrameId {
    pub const fn new(value: u64) -> Option<Self> {
        if value == 0 { None } else { Some(Self(value)) }
    }

    pub const fn first() -> Self {
        Self(1)
    }

    pub const fn next(self) -> Self {
        Self(self.0.saturating_add(1))
    }

    pub const fn get(self) -> u64 {
        self.0
    }
}

/// The portable scene representations a backend may consume.
#[derive(Debug, Clone, Copy)]
pub enum RenderFrameSource<'a> {
    FlatCompat {
        scene: &'a Scene,
    },
    ChunkManifest {
        manifest: &'a SceneChunkManifest,
        debug_scene: Option<&'a Scene>,
    },
}

/// Backend-neutral clear color.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClearColor {
    pub red: f32,
    pub green: f32,
    pub blue: f32,
    pub alpha: f32,
}

impl Default for ClearColor {
    fn default() -> Self {
        Self {
            red: 0.08,
            green: 0.09,
            blue: 0.10,
            alpha: 1.0,
        }
    }
}

/// Immutable frame input bound to one exact target and renderer binding.
#[derive(Debug, Clone, Copy)]
pub struct RenderFrame<'a> {
    coordinates: SurfaceCoordinates,
    frame_id: RenderFrameId,
    source: RenderFrameSource<'a>,
    clear: ClearColor,
    metrics: SurfaceMetrics,
}

impl<'a> RenderFrame<'a> {
    pub fn new(
        coordinates: SurfaceCoordinates,
        frame_id: RenderFrameId,
        source: RenderFrameSource<'a>,
        clear: ClearColor,
        metrics: SurfaceMetrics,
    ) -> Self {
        Self {
            coordinates,
            frame_id,
            source,
            clear,
            metrics,
        }
    }

    pub const fn coordinates(self) -> SurfaceCoordinates {
        self.coordinates
    }

    pub const fn frame_id(self) -> RenderFrameId {
        self.frame_id
    }

    pub const fn source(self) -> RenderFrameSource<'a> {
        self.source
    }

    pub const fn clear(self) -> ClearColor {
        self.clear
    }

    pub const fn metrics(self) -> SurfaceMetrics {
        self.metrics
    }

    pub const fn metrics_revision(self) -> SurfaceMetricsRevision {
        self.metrics.revision()
    }
}
