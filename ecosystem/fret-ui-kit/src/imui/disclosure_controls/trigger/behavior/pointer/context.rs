use fret_core::Point;
use fret_runtime::Model;
use fret_ui::action::{PointerActionCx, PointerUpCx};

pub(super) fn record_disclosure_trigger_context_menu(
    host: &mut PointerActionCx<'_>,
    context_anchor_model: &Model<Option<Point>>,
    up: PointerUpCx,
) {
    let _ = host.update_model(context_anchor_model, |value| *value = Some(up.position));
    host.record_transient_event(crate::imui::KEY_SECONDARY_CLICKED);
    host.record_transient_event(crate::imui::KEY_CONTEXT_MENU_REQUESTED);
    host.notify();
}
