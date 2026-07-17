use fret_runtime::Model;
use fret_ui::ElementContext;
use fret_ui::action::ActivateReason;

use super::action::{ButtonAction, dispatch_button_action};
use crate::imui::interaction_runtime::ImUiLifecycleSessionState;

pub(super) struct ButtonActivationBehaviorInput {
    pub(super) lifecycle_model: Model<ImUiLifecycleSessionState>,
    pub(super) action: Option<ButtonAction>,
}

pub(super) fn install_button_activation_behavior(
    cx: &mut ElementContext<'_>,
    input: ButtonActivationBehaviorInput,
) {
    let lifecycle_model_for_activate = input.lifecycle_model.clone();
    let action_for_activate = input.action.clone();
    cx.pressable_on_activate(crate::on_activate(move |host, reason| {
        if reason == ActivateReason::Keyboard {
            crate::imui::mark_lifecycle_instant_if_inactive(
                host,
                &lifecycle_model_for_activate,
                false,
            );
        }
        host.record_transient_event(crate::imui::KEY_CLICKED);
        dispatch_button_action(host, reason, action_for_activate.clone());
        host.notify();
    }));
}
