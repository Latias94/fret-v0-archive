//! Browser-owned adapters for Fret's portable host contracts.
//!
//! DOM objects stay private to this crate. Views consume safe source values while
//! `fret-runtime` and `fret-ui` retain only code-free descriptors and payloads.

#[cfg(target_arch = "wasm32")]
mod document_visibility;
#[cfg(target_arch = "wasm32")]
mod recovery;

#[cfg(target_arch = "wasm32")]
pub use document_visibility::{
    DocumentGeneration, DocumentVisibility, DocumentVisibilityHub, DocumentVisibilitySource,
};
#[cfg(target_arch = "wasm32")]
pub use recovery::{WebRecoveryHandoff, into_web_recovery_handoff};
