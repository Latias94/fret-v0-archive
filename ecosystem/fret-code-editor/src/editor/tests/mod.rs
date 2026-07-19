use super::paint;
use super::*;
use fret_core::{
    AppWindowId, Event, FrameId, MaterialRegistrationError, MaterialService, Modifiers,
    PathCommand, PathConstraints, PathId, PathMetrics, PathService, PathStyle, Point, Px, Rect,
    Size, SvgId, SvgService, TextBlobId, TextConstraints, TextMetrics, TextService,
};
use fret_runtime::{Application, TickId};
use fret_ui::tree::UiTree;
use fret_ui_kit::declarative::windowed_rows_surface::{
    WindowedRowsSurfaceDiagnosticsStore, WindowedRowsSurfaceWindowTelemetry,
};
use std::sync::Arc;

mod accessibility;
mod caret_navigation;
mod display_navigation;
mod edit_refresh;
mod feature_payloads;
mod fold_lifecycle;
mod geometry;
mod keyboard_commands;
mod paint_guards;
mod platform_text_input;
mod platform_text_input_roundtrip;
mod pointer_helpers;
mod pointer_selection;
mod preedit_paint;
mod row_geom_cache;
mod row_text_cache;
mod scroll_window;
mod state_lifecycle;
mod support;
#[cfg(feature = "syntax-rust")]
mod syntax;
#[cfg(feature = "syntax")]
mod syntax_window;
mod word_navigation;

use support::*;

fn invoke_action<R>(
    app: &mut Application,
    invoke: impl FnOnce(&mut fret_ui::action::ActionCx<'_>) -> R,
) -> R {
    let window = AppWindowId::default();
    let mut ui = UiTree::new();
    ui.set_window(window);
    ui.invoke_action(app, window, fret_ui::GlobalElementId(1), invoke)
}

#[derive(Default)]
struct FakeServices {
    track_text_resources: bool,
    next_text_blob: u64,
    released_text_blobs: Vec<TextBlobId>,
}

impl FakeServices {
    #[cfg(feature = "syntax-rust")]
    fn tracking_text_resources() -> Self {
        Self {
            track_text_resources: true,
            ..Default::default()
        }
    }

    fn allocate_text_blob(&mut self) -> TextBlobId {
        if !self.track_text_resources {
            return TextBlobId::default();
        }
        self.next_text_blob = self.next_text_blob.saturating_add(1).max(1);
        TextBlobId::from(slotmap::KeyData::from_ffi(self.next_text_blob))
    }

    #[cfg(feature = "syntax-rust")]
    fn text_blob_was_released(&self, blob: TextBlobId) -> bool {
        self.released_text_blobs.contains(&blob)
    }
}

impl TextService for FakeServices {
    fn prepare(
        &mut self,
        _input: &fret_core::TextInput,
        _constraints: TextConstraints,
    ) -> (TextBlobId, TextMetrics) {
        let blob = self.allocate_text_blob();
        (
            blob,
            TextMetrics {
                size: Size::new(Px(10.0), Px(16.0)),
                baseline: Px(8.0),
            },
        )
    }

    fn release(&mut self, blob: TextBlobId) {
        self.released_text_blobs.push(blob);
    }
}

impl PathService for FakeServices {
    fn prepare(
        &mut self,
        _commands: &[PathCommand],
        _style: PathStyle,
        _constraints: PathConstraints,
    ) -> (PathId, PathMetrics) {
        (PathId::default(), PathMetrics::default())
    }

    fn release(&mut self, _path: PathId) {}
}

impl SvgService for FakeServices {
    fn register_svg(&mut self, _bytes: &[u8]) -> SvgId {
        SvgId::default()
    }

    fn unregister_svg(&mut self, _svg: SvgId) -> bool {
        true
    }
}

impl MaterialService for FakeServices {
    fn register_material(
        &mut self,
        _desc: fret_core::MaterialDescriptor,
    ) -> Result<fret_core::MaterialId, MaterialRegistrationError> {
        Ok(fret_core::MaterialId::default())
    }

    fn unregister_material(&mut self, _id: fret_core::MaterialId) -> bool {
        true
    }
}
