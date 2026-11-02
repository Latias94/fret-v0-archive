//! Backend-neutral rendering contracts for Fret.
//!
//! This crate owns frame input, target identity/lifetime, renderer capabilities, presentation
//! tickets, and exact release acknowledgement.  It deliberately has no GPU, window toolkit, web,
//! or host dependency.  Concrete backends implement [`RenderBackend`] in their own crates.

mod bootstrap;
mod frame;
mod presentation;
mod services;
mod surface_target;
mod target_metadata;

pub use bootstrap::{
    PendingRenderBootstrap, ReadyRenderBootstrap, RenderBackendBootstrap,
    RenderBackendBootstrapPending, RenderBootstrapError, RenderBootstrapStartError,
    begin_backend_bootstrap,
};
pub use frame::{ClearColor, RenderFrame, RenderFrameId, RenderFrameSource};
pub use presentation::{
    BackendFailure, BindError, BindingRejected, PresentationOutcome, PresentationTicket,
    RenderBackend, RenderCapabilities, RenderCoordinator, RenderError, RenderErrorDisposition,
    SurfaceReleaseFailure, SurfaceReleaseStartError, SurfaceReleaseStartRejected,
    SurfaceReleaseStartRejection,
};
pub use services::{
    NullRenderServices, RenderFontAxisMetadata, RenderFontCatalogEntry, RenderFontService,
    RenderI420ImageUpdate, RenderImageRegistration, RenderImageRegistrationError,
    RenderImageService, RenderImageUpdate, RenderImageUpdateOutcome, RenderNv12ImageUpdate,
    RenderRgba8ImageUpdate, RenderServicePort,
};
pub use surface_target::{
    BorrowedSurfaceTarget, LeaseAbortRejected, MetricsUpdateOutcome, ReleaseAckRejected,
    SurfaceBindingGeneration, SurfaceClockTick, SurfaceCoordinates, SurfaceMetrics,
    SurfaceMetricsRevision, SurfaceMetricsUpdate, SurfaceRecoveryAction, SurfaceReleaseAck,
    SurfaceReleaseDeadline, SurfaceReleaseDisposition, SurfaceReleaseTicket, SurfaceTargetError,
    SurfaceTargetGeneration, SurfaceTargetId, SurfaceTargetLease, SurfaceTargetOwner,
    SurfaceTargetRecreationRejected, TargetThreadToken,
};
pub use target_metadata::{
    RenderTargetAlphaMode, RenderTargetColorEncoding, RenderTargetColorPrimaries,
    RenderTargetColorRange, RenderTargetColorSpace, RenderTargetIngestStrategy,
    RenderTargetMatrixCoefficients, RenderTargetMetadata, RenderTargetOrientation,
    RenderTargetRotation, RenderTargetTransferFunction,
};
