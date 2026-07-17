use std::sync::Arc;

use fret_core::Color;
use fret_runtime::Model;
use fret_ui::{ElementContext, Invalidation};

use super::ColorEditPopupRuntimeOptions;

#[track_caller]
pub(super) fn popup_open_model(cx: &mut ElementContext<'_>) -> Model<bool> {
    cx.local_model(|| false)
}

#[track_caller]
pub(super) fn tooltip_open_model(cx: &mut ElementContext<'_>) -> Model<bool> {
    cx.local_model_keyed("tooltip_open", || false)
}

#[track_caller]
pub(super) fn copy_menu_open_model(cx: &mut ElementContext<'_>) -> Model<bool> {
    cx.local_model_keyed("copy_menu_open", || false)
}

#[track_caller]
pub(super) fn reference_model(cx: &mut ElementContext<'_>) -> Model<Option<Color>> {
    cx.local_model(|| None::<Color>)
}

#[track_caller]
pub(super) fn draft_model(cx: &mut ElementContext<'_>) -> Model<String> {
    cx.local_model(String::new)
}

#[track_caller]
pub(super) fn error_model(cx: &mut ElementContext<'_>) -> Model<Option<Arc<str>>> {
    cx.local_model(|| None::<Arc<str>>)
}

#[track_caller]
pub(super) fn popup_runtime_options_model(
    cx: &mut ElementContext<'_>,
    defaults: ColorEditPopupRuntimeOptions,
) -> Model<ColorEditPopupRuntimeOptions> {
    cx.local_model_keyed("popup_runtime_options", move || defaults)
}

pub(super) fn sync_popup_runtime_options(
    cx: &mut ElementContext<'_>,
    model: &Model<ColorEditPopupRuntimeOptions>,
    defaults: ColorEditPopupRuntimeOptions,
) {
    let needs_sync = cx
        .read_model_ref(model, Invalidation::Paint, |runtime| {
            runtime.needs_default_sync(defaults)
        })
        .unwrap_or(true);
    if !needs_sync {
        return;
    }

    let _ = cx
        .app
        .models_mut()
        .update(model, |runtime| runtime.sync_defaults(defaults));
}
