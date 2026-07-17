use std::sync::Arc;

use fret_core::KeyCode;
use fret_runtime::{KeyChord, Model};
use fret_ui::action::ActivateReason;
use fret_ui::{ElementContext, GlobalElementId};

use super::action::{ButtonAction, dispatch_button_action};
use crate::imui::interaction_runtime::ImUiLifecycleSessionState;

pub(super) struct ButtonKeyboardBehaviorInput {
    pub(super) enabled: bool,
    pub(super) activate_shortcut: Option<KeyChord>,
    pub(super) shortcut_repeat: bool,
    pub(super) lifecycle_model: Model<ImUiLifecycleSessionState>,
    pub(super) action: Option<ButtonAction>,
}

pub(super) fn install_button_keyboard_behavior(
    cx: &mut ElementContext<'_>,
    id: GlobalElementId,
    input: ButtonKeyboardBehaviorInput,
) {
    if !input.enabled {
        return;
    }

    let lifecycle_model_for_shortcut = input.lifecycle_model.clone();
    let action_for_shortcut = input.action.clone();
    let activate_shortcut = input.activate_shortcut;
    let shortcut_repeat = input.shortcut_repeat;
    cx.key_on_key_down_for(
        id,
        Arc::new(move |host, down| {
            if let Some(shortcut) = activate_shortcut {
                let matches_shortcut = down.key == shortcut.key && down.modifiers == shortcut.mods;
                if matches_shortcut && (!down.repeat || shortcut_repeat) && !down.ime_composing {
                    crate::imui::mark_lifecycle_instant_if_inactive(
                        host.as_action(),
                        &lifecycle_model_for_shortcut,
                        false,
                    );
                    host.record_transient_event(crate::imui::KEY_CLICKED);
                    dispatch_button_action(
                        host.as_action(),
                        ActivateReason::Keyboard,
                        action_for_shortcut.clone(),
                    );
                    host.notify();
                    return true;
                }
            }

            let is_menu_key = down.key == KeyCode::ContextMenu;
            let is_shift_f10 = down.key == KeyCode::F10 && down.modifiers.shift;
            if !(is_menu_key || is_shift_f10) {
                return false;
            }

            host.record_transient_event(crate::imui::KEY_CONTEXT_MENU_REQUESTED);
            host.notify();
            true
        }),
    );
}
