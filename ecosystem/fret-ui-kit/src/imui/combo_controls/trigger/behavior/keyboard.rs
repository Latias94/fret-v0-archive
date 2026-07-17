use std::sync::Arc;

use fret_runtime::{KeyChord, Model};
use fret_ui::{ElementContext, GlobalElementId};

use crate::imui::interaction_runtime::ImUiLifecycleSessionState;

mod context;
mod shortcut;

pub(super) struct ComboTriggerKeyboardInput {
    pub(super) activate_shortcut: Option<KeyChord>,
    pub(super) shortcut_repeat: bool,
    pub(super) lifecycle_model: Model<ImUiLifecycleSessionState>,
}

pub(super) fn install_combo_trigger_keyboard(
    cx: &mut ElementContext<'_>,
    id: GlobalElementId,
    input: ComboTriggerKeyboardInput,
) {
    let lifecycle_model_for_shortcut = input.lifecycle_model.clone();
    cx.key_on_key_down_for(
        id,
        Arc::new(move |host, down| {
            shortcut::handle_combo_trigger_activate_shortcut(
                host,
                down,
                input.activate_shortcut,
                input.shortcut_repeat,
                &lifecycle_model_for_shortcut,
            ) || context::handle_combo_trigger_context_menu_key(host, down)
        }),
    );
}
