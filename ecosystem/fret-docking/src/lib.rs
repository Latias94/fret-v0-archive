//! Docking Extension contracts and the temporary pre-vNext docking runtime.
//!
//! `extension-contract` exposes code-free panel descriptors without UI or host dependencies.
//! U21 replaces the explicit `legacy-runtime` implementation; default features select neither.

#[cfg(feature = "extension-contract")]
pub mod extension;

#[cfg(feature = "legacy-runtime")]
mod dock;
#[cfg(feature = "legacy-runtime")]
mod facade;
#[cfg(feature = "legacy-runtime")]
mod invalidation;
#[cfg(feature = "legacy-runtime")]
mod runtime;

#[cfg(feature = "imui")]
pub mod imui;

#[cfg(feature = "imui")]
pub use dock::imui_dock_space_element;
#[cfg(feature = "legacy-runtime")]
pub use dock::{
    DockPanel, DockPanelElementRegistry, DockViewportLayout, DockViewportOverlayHooks,
    DockingPolicy, ViewportPanel,
};
#[cfg(feature = "legacy-runtime")]
pub use facade::{
    DockHostOptions, DockSurface, DockSurfaceChange, DockSurfaceHostSession, DockSurfacePanelError,
    DockSurfacePanelLocation, DockSurfacePanelOutcome, DockSurfacePanelPlacement,
    DockSurfacePanelSnapshot, DockSurfaceSnapshot, DockSurfaceViewportCloseOutcome,
    DockSurfaceViewportError, DockSurfaceViewportOpenOutcome, DockSurfaceViewportOpenStatus,
    DockSurfaceViewportPlatformReadiness, DockSurfaceViewportReadiness,
    DockSurfaceViewportReadinessStatus, DockSurfaceViewportSession,
    DockSurfaceViewportUnsupportedReason,
};
#[cfg(feature = "legacy-runtime")]
pub use fret_core::{DockPanelPlacement, DockPanelPlacementTarget};

/// Explicit low-level docking access for framework tests and advanced first-party integrations.
///
/// Ordinary apps should use [`DockSurface`]. This module is intentionally narrower than the old
/// crate root: service globals, free runtime handlers, and direct host constructors are not part of
/// the common public surface.
#[cfg(feature = "legacy-runtime")]
pub mod advanced {
    pub use crate::dock::{
        ActivatePanelOptions, DockManager, DockPanelCatalog, DockPanelCatalogError, DockWorkspace,
    };
    pub use crate::facade::DockSurfaceDriver;
    pub use crate::runtime::{
        DockRuntimeCommand, recenter_in_window_floatings, request_dock_invalidation,
    };
}
