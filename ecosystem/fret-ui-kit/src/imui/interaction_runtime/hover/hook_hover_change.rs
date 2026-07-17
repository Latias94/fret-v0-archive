use std::sync::Arc;

use fret_ui::ElementContext;

use super::{shared_delay, timers};

pub(super) fn install_hover_change_hook(
    cx: &mut ElementContext<'_>,
    shared_delay_model: fret_runtime::Model<shared_delay::ImUiSharedHoverDelayState>,
    timer_tokens: fret_runtime::Model<timers::HoverTimerTokens>,
) {
    cx.pressable_add_on_hover_change(Arc::new(move |host, hovered| {
        if hovered {
            shared_delay::on_hover_change(host, true, &shared_delay_model);
            let tokens = timers::HoverTimerTokens {
                stationary: Some(host.set_timer(crate::imui::HOVER_STATIONARY_DELAY, None)),
                delay_short: Some(host.set_timer(crate::imui::HOVER_DELAY_SHORT, None)),
                delay_normal: Some(host.set_timer(crate::imui::HOVER_DELAY_NORMAL, None)),
            };
            let previous = host
                .update_model(&timer_tokens, |current| std::mem::replace(current, tokens))
                .unwrap_or_default();
            cancel_tokens(host, previous);
            return;
        }

        shared_delay::on_hover_change(host, false, &shared_delay_model);
        let previous = host
            .update_model(&timer_tokens, std::mem::take)
            .unwrap_or_default();
        cancel_tokens(host, previous);
    }));
}

fn cancel_tokens(action_cx: &mut fret_ui::action::ActionCx<'_>, tokens: timers::HoverTimerTokens) {
    for token in [tokens.stationary, tokens.delay_short, tokens.delay_normal]
        .into_iter()
        .flatten()
    {
        action_cx.cancel_timer(token);
    }
}
