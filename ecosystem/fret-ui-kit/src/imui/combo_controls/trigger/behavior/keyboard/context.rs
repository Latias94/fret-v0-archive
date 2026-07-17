use fret_core::KeyCode;
use fret_ui::action::{FocusActionCx, KeyDownCx};

pub(super) fn handle_combo_trigger_context_menu_key(
    action_cx: &mut FocusActionCx<'_>,
    down: KeyDownCx,
) -> bool {
    let is_menu_key = down.key == KeyCode::ContextMenu;
    let is_shift_f10 = down.key == KeyCode::F10 && down.modifiers.shift;
    if !(is_menu_key || is_shift_f10) {
        return false;
    }

    action_cx.record_transient_event(crate::imui::KEY_CONTEXT_MENU_REQUESTED);
    action_cx.notify();
    true
}
