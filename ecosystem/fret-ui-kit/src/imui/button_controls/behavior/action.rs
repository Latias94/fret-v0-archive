use std::{any::Any, sync::Arc};

use fret_runtime::ActionId;
use fret_ui::action::{ActionCx, ActivateReason};

#[derive(Clone)]
pub(in crate::imui::button_controls) struct ButtonAction {
    pub(in crate::imui::button_controls) action: ActionId,
    pub(in crate::imui::button_controls) payload:
        Option<Arc<dyn Fn() -> Box<dyn Any + Send + Sync> + 'static>>,
}

pub(super) fn dispatch_button_action(
    host: &mut ActionCx<'_>,
    reason: ActivateReason,
    action: Option<ButtonAction>,
) {
    if let Some(action) = action {
        let action_id = action.action;
        if host.dispatch_command(action_id.clone(), reason)
            && let Some(payload) = action.payload.as_ref()
        {
            host.record_pending_action_payload(&action_id, payload());
        }
    }
}
