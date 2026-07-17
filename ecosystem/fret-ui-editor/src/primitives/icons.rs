use fret_core::Px;
use fret_icons::IconId;
use fret_ui::ElementContext;
use fret_ui::element::AnyElement;

use crate::primitives::EditorDensity;

#[track_caller]
pub(crate) fn editor_icon(
    cx: &mut ElementContext<'_>,
    density: EditorDensity,
    icon: IconId,
    size: Option<Px>,
) -> AnyElement {
    editor_icon_with(cx, density, icon, size, None)
}

#[track_caller]
pub(crate) fn editor_icon_with(
    cx: &mut ElementContext<'_>,
    density: EditorDensity,
    icon: IconId,
    size: Option<Px>,
    color: Option<fret_ui_kit::ColorRef>,
) -> AnyElement {
    let size = size.unwrap_or(density.icon_size);
    fret_ui_kit::declarative::icon::icon_with(cx, icon, Some(size), color)
}
