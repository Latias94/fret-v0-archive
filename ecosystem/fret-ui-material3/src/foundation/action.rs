use fret_runtime::ActionId;
use fret_ui::action::{ActionCx, ActivateReason};

/// Dispatch a unit action through the existing runtime command pipeline.
pub(crate) fn dispatch_action(
    action_cx: &mut ActionCx<'_>,
    reason: ActivateReason,
    action: &ActionId,
) {
    let _ = action_cx.dispatch_command(action.clone(), reason);
}
