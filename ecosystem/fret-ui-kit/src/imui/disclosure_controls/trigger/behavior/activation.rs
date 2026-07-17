use fret_runtime::Model;
use fret_ui::ElementContext;

pub(super) fn install_disclosure_trigger_activation(
    cx: &mut ElementContext<'_>,
    open_model: Model<bool>,
    has_children: bool,
) {
    cx.pressable_on_activate(crate::on_activate(move |host, _reason| {
        host.record_transient_event(crate::imui::KEY_CLICKED);
        if has_children {
            let _ = host.update_model(&open_model, |value| *value = !*value);
        }
        host.notify();
    }));
}
