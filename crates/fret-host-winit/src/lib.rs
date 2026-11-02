//! Backend-neutral native host integration built on winit.
//!
//! The host owns native event translation, target retention, and frame ordering. It intentionally
//! does not depend on a concrete renderer; composition supplies a [`fret_render::RenderBackend`].

#[cfg(target_arch = "wasm32")]
compile_error!("fret-host-winit is native-only; use fret-host-web for wasm targets");

pub mod completions;
pub mod event_loop;
pub mod frame;
mod lifecycle_application;
mod lifecycle_frame;
mod lifecycle_initial_window;
pub mod lifecycle_port;
mod native_event_loop;
mod native_ime;
mod native_pointer_input;
mod native_text_input;
pub mod recovery;
pub mod render_driver;
mod window_install;
mod window_metrics;
pub mod window_registry;
pub mod window_sources;

#[cfg(test)]
#[path = "../tests/support/mod.rs"]
mod test_support;

pub use completions::{NativePlatformCompletionDrainReport, NativePlatformCompletionQueue};
pub use event_loop::{
    NativeEventLoopApplication, NativeEventLoopCore, NativeEventLoopDirective,
    NativeEventLoopDisposition, NativeEventLoopOwner, NativeEventLoopPollReport,
    NativeEventLoopTransition, NativeWindowCloseOutcome, NativeWindowDestroyedDisposition,
    NativeWindowEventState, NativeWindowInstallOutcome, NativeWindowOpenRejected,
    NativeWindowOpenRejection, NativeWindowOpenRequest, NativeWindowRegistrationError,
    NativeWindowSurfaceSizeRequestError, NativeWindowSurfaceSizeRequestOutcome,
};
pub use frame::{
    NativeFrameDriver, NativeFrameError, NativeFramePhase, NativeFramePort,
    NativeFrameRenderOutcome, NativeFrameReport, NativeFrameTimings,
};
pub use lifecycle_application::{
    NativeLifecycleApplication, NativeLifecycleApplicationInitRejected,
    NativeLifecycleApplicationOwner, NativeLifecycleApplicationStartResult,
    NativeLifecycleTargetFailure,
};
pub use lifecycle_frame::{
    NativeLifecycleFrameDriver, NativeLifecycleFrameFailure, NativeLifecycleFrameOutcome,
};
pub use lifecycle_initial_window::{
    NativeInitialWindowCleanup, NativeInitialWindowFailure, NativeInitialWindowPublication,
    NativeInitialWindowPublicationDisposition, NativeInitialWindowStartup,
    NativeInitialWindowStartupOutcome, NativeInitialWindowTarget, NativeLifecycleInitialWindow,
};
pub use lifecycle_port::NativePortTargetBindError;
pub use lifecycle_port::{NativeLifecyclePort, NativePortRegistrationError, NativeWindowTarget};
pub use native_event_loop::{NativeEventLoop, NativeEventLoopError, NativeEventLoopWake};
pub use render_driver::{
    NativeRenderBootstrapFailure, NativeRenderBootstrapFailureKind,
    NativeRenderBootstrapStartFailure, NativeRenderDriver, NativeRenderError,
    PendingNativeRenderBootstrap, begin_native_render_bootstrap,
    begin_native_render_bootstrap_opaque,
};
pub use window_install::{
    NativeOpaqueWindowTargetLease, NativeWindowInstalled, NativeWindowTargetBootstrapFailure,
    NativeWindowTargetBootstrapStartFailure, NativeWindowTargetLease,
    PendingNativeWindowTargetBootstrap, PreparedNativeWindowTarget,
};
pub use window_registry::{
    NativeWindowBinding, NativeWindowGeneration, NativeWindowRegistry, NativeWindowRegistryError,
};
