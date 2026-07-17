use fret_runtime::Model;
use fret_ui::action::ActionCx;

use super::super::ImUiLifecycleSessionState;

fn mark_active_edit(state: &mut ImUiLifecycleSessionState, edited: bool) -> bool {
    if !state.active {
        return false;
    }
    if edited {
        state.edited_during_active = true;
    }
    true
}

pub(in crate::imui) fn mark_lifecycle_instant_if_inactive(
    action_cx: &mut ActionCx<'_>,
    lifecycle_model: &Model<ImUiLifecycleSessionState>,
    edited: bool,
) {
    if action_cx
        .update_model(lifecycle_model, |state| mark_active_edit(state, edited))
        .unwrap_or(false)
    {
        return;
    }
    action_cx.record_transient_event(crate::imui::KEY_ACTIVATED);
    action_cx.record_transient_event(crate::imui::KEY_DEACTIVATED);
    if edited {
        action_cx.record_transient_event(crate::imui::KEY_DEACTIVATED_AFTER_EDIT);
    }
}
