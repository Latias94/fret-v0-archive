//! Internal sibling runtime/UI integration hooks.
//!
//! Rust visibility ends at a crate boundary. This module is deliberately hidden from normal
//! rustdoc and never re-exported by a facade or prelude; it is the narrow bridge that lets
//! `fret-ui` complete counted frame carriers without widening `Application`'s authoring API.

use crate::application::Application;
use crate::census::CodeLease;

/// Destroys a sibling-UI frame carrier under runtime accounting.
#[doc(hidden)]
pub fn finish_frame_carrier<T>(app: &Application, lease: CodeLease, value: T) {
    let _ = app.finish_frame_carrier(lease, value);
}
