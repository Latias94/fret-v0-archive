//! Design-system-neutral UI primitives for Fret.
//!
//! Components in this crate use the typed `RenderOnce`/`IntoElement` authoring path. Pure state
//! machines belong in `fret-ui-headless`; design-system styling belongs in recipe crates.

mod aspect_ratio;
mod visually_hidden;

pub use aspect_ratio::AspectRatio;
pub use visually_hidden::VisuallyHidden;
