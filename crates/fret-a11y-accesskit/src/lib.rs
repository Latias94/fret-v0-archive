//! AccessKit adapter for Fret semantics snapshots.
//!
//! This crate converts `fret-core`'s portable semantics tree (`SemanticsSnapshot`) into
//! AccessKit's `TreeUpdate` representation.
//!
//! Backend-specific wiring (e.g. hooking this into a windowing system) lives in runner crates such
//! as `fret-runner-winit`.

mod actions;
mod ids;
mod mapping;
mod roles;

pub use actions::{AccessKitActionDecodeError, decode_action_request};
pub use mapping::tree_update_from_published_snapshot;

#[cfg(test)]
mod tests;
