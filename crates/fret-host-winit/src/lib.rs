//! Backend-neutral native host integration built on winit.
//!
//! This initial tracer owns native Window source adapters. It intentionally does not depend on a
//! concrete renderer or expose winit types to the portable runtime and UI crates.

pub mod recovery;
pub mod window_sources;
