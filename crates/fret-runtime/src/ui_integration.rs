//! Internal sibling runtime/UI integration hooks.
//!
//! Rust visibility ends at a crate boundary. This module is deliberately hidden from normal
//! rustdoc and never re-exported by a facade or prelude. These hooks let `fret-ui` complete counted
//! frame carriers and construct transitional handler contexts without widening the ordinary
//! authoring surface.

use crate::application::Application;
use crate::census::CodeLease;
use crate::handler::HandlerCx;

/// Destroys a sibling-UI frame carrier under runtime accounting.
#[doc(hidden)]
pub fn finish_frame_carrier<T>(app: &Application, lease: CodeLease, value: T) {
    let _ = app.finish_frame_carrier(lease, value);
}

/// Runs sibling-UI context construction inside an already validated handler invocation.
#[doc(hidden)]
pub fn with_handler_application<R>(
    cx: &mut HandlerCx<'_>,
    callback: impl FnOnce(&mut Application) -> R,
) -> R {
    callback(&mut *cx.app)
}
