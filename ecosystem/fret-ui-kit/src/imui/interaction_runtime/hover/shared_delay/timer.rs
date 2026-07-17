use fret_runtime::{Model, TimerToken};
use fret_ui::action::FocusActionCx;

use super::state::ImUiSharedHoverDelayState;

pub(in crate::imui::interaction_runtime::hover) fn on_timer(
    action_cx: &mut FocusActionCx<'_>,
    token: TimerToken,
    shared_model: &Model<ImUiSharedHoverDelayState>,
) -> bool {
    let prev = action_cx
        .update_model(shared_model, |st| *st)
        .unwrap_or_default();

    if prev.short_timer == Some(token) {
        let mut next = prev;
        next.delay_short_met = true;
        next.short_timer = None;
        let _ = action_cx.update_model(shared_model, |st| *st = next);
        action_cx.notify();
        return true;
    }

    if prev.normal_timer == Some(token) {
        let mut next = prev;
        next.delay_normal_met = true;
        next.normal_timer = None;
        let _ = action_cx.update_model(shared_model, |st| *st = next);
        action_cx.notify();
        return true;
    }

    if prev.clear_timer == Some(token) {
        if let Some(token) = prev.short_timer {
            action_cx.cancel_timer(token);
        }
        if let Some(token) = prev.normal_timer {
            action_cx.cancel_timer(token);
        }
        let _ = action_cx.update_model(shared_model, |st| {
            *st = ImUiSharedHoverDelayState::default()
        });
        action_cx.notify();
        return true;
    }

    false
}
