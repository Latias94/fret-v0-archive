use fret_runtime::Model;
use fret_ui::action::ActionCx;

use super::super::ImUiLifecycleSessionState;

fn mark_edit(state: &mut ImUiLifecycleSessionState) -> bool {
    if state.active {
        state.edited_during_active = true;
        true
    } else {
        false
    }
}

pub(in crate::imui) fn mark_lifecycle_edit(
    action_cx: &mut ActionCx<'_>,
    lifecycle_model: &Model<ImUiLifecycleSessionState>,
) {
    if action_cx
        .update_model(lifecycle_model, mark_edit)
        .unwrap_or(false)
    {
        return;
    }
    record_instant_edit_action(action_cx);
}

fn record_instant_edit_action(action_cx: &mut ActionCx<'_>) {
    action_cx.record_transient_event(crate::imui::KEY_ACTIVATED);
    action_cx.record_transient_event(crate::imui::KEY_DEACTIVATED);
    action_cx.record_transient_event(crate::imui::KEY_DEACTIVATED_AFTER_EDIT);
}
