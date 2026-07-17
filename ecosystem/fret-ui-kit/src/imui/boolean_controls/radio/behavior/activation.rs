use fret_runtime::Model;
use fret_ui::ElementContext;

use crate::imui::interaction_runtime::ImUiLifecycleSessionState;

pub(super) fn install_radio_activation(
    cx: &mut ElementContext<'_>,
    lifecycle_model: Model<ImUiLifecycleSessionState>,
) {
    cx.pressable_on_activate(crate::on_activate(move |host, _reason| {
        crate::imui::mark_lifecycle_instant_if_inactive(host, &lifecycle_model, false);
        host.record_transient_event(crate::imui::KEY_CLICKED);
        host.notify();
    }));
}
