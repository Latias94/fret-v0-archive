use std::time::Duration;

use fret_runtime::Model;
use fret_ui::action::ActionCx;

use super::state::ImUiSharedHoverDelayState;

const SHARED_HOVER_CLEAR_DELAY: Duration = Duration::from_millis(250);

pub(in crate::imui::interaction_runtime::hover) fn on_hover_change(
    action_cx: &mut ActionCx<'_>,
    hovered: bool,
    shared_model: &Model<ImUiSharedHoverDelayState>,
) {
    let prev = action_cx
        .update_model(shared_model, |st| *st)
        .unwrap_or_default();

    if hovered {
        if let Some(token) = prev.clear_timer {
            action_cx.cancel_timer(token);
        }

        let mut next = prev;
        next.clear_timer = None;

        if !prev.delay_short_met && prev.short_timer.is_none() {
            let token = action_cx.set_timer(crate::imui::HOVER_DELAY_SHORT, None);
            next.short_timer = Some(token);
        }

        if !prev.delay_normal_met && prev.normal_timer.is_none() {
            let token = action_cx.set_timer(crate::imui::HOVER_DELAY_NORMAL, None);
            next.normal_timer = Some(token);
        }

        let _ = action_cx.update_model(shared_model, |st| *st = next);
        return;
    }

    if prev.clear_timer.is_some() {
        return;
    }

    let token = action_cx.set_timer(SHARED_HOVER_CLEAR_DELAY, None);

    let mut next = prev;
    next.clear_timer = Some(token);
    let _ = action_cx.update_model(shared_model, |st| *st = next);
}
