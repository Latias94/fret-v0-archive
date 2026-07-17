use fret_icons::IconId;
use fret_ui::ElementContext;
use fret_ui::SvgSource;

use fret_ui_kit::declarative::icon as icon_runtime;

pub(crate) fn svg_source_for_icon(cx: &mut ElementContext<'_>, icon: &IconId) -> SvgSource {
    icon_runtime::resolve_svg_source_from_globals(cx.app, icon, "fret_ui_material3.foundation")
}
