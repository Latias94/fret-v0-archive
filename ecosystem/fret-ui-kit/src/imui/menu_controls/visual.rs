use std::sync::Arc;

use fret_ui::ElementContext;
use fret_ui::element::AnyElement;

pub(super) fn menu_item_label_text(cx: &mut ElementContext<'_>, label: Arc<str>) -> AnyElement {
    crate::declarative::text::text_list_row_label(cx, label)
}

pub(super) fn menu_item_shortcut_text(
    cx: &mut ElementContext<'_>,
    shortcut: Arc<str>,
) -> AnyElement {
    crate::declarative::text::text_control_readout(cx, shortcut)
}

pub(super) fn menu_item_indicator_text(
    cx: &mut ElementContext<'_>,
    indicator: Arc<str>,
) -> AnyElement {
    crate::declarative::text::text_chrome_glyph(cx, indicator)
}
