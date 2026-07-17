use fret_ui::action::PointerActionCx;

pub(super) fn record_disclosure_trigger_double_click(host: &mut PointerActionCx<'_>) {
    host.record_transient_event(crate::imui::KEY_DOUBLE_CLICKED);
    host.notify();
}
