//! Design-system-neutral UI primitives for Fret.
//!
//! Components in this crate use the typed `RenderOnce`/`IntoElement` authoring path. Pure state
//! machines belong in `fret-ui-headless`; design-system styling belongs in recipe crates.

mod aspect_ratio;
mod container;
mod dialog;
mod flex;
mod grid;
mod node;
mod pressable;
mod scroll;
mod text;
mod text_input;
mod visually_hidden;

pub use aspect_ratio::AspectRatio;
pub use container::{Container, container};
pub use dialog::{Dialog, DialogDismissReason, dialog};
pub use flex::{Flex, column, row};
pub use grid::{Grid, grid};
pub use pressable::{Pressable, pressable};
pub use scroll::{Scroll, scroll};
pub use text::{Text, text};
pub use text_input::{TextInput, text_input};
pub use visually_hidden::VisuallyHidden;
