use std::sync::Arc;

use fret_ui::{ElementContext, GlobalElementId};

use super::{long_press, shared_delay, timers};

pub(super) fn install_hover_timer_hook(
    cx: &mut ElementContext<'_>,
    id: GlobalElementId,
    shared_delay_model: fret_runtime::Model<shared_delay::ImUiSharedHoverDelayState>,
    timer_tokens: fret_runtime::Model<timers::HoverTimerTokens>,
    long_press_signal_model: Option<fret_runtime::Model<super::super::LongPressSignalState>>,
) {
    cx.timer_add_on_timer_for(
        id,
        Arc::new(move |host, token| {
            let local_kind = host
                .update_model(&timer_tokens, |tokens| tokens.take_matching(token))
                .flatten();
            if let Some(kind) = local_kind {
                let key = match kind {
                    timers::HoverTimerKind::Stationary => crate::imui::KEY_HOVER_STATIONARY_MET,
                    timers::HoverTimerKind::DelayShort => crate::imui::KEY_HOVER_DELAY_SHORT_MET,
                    timers::HoverTimerKind::DelayNormal => crate::imui::KEY_HOVER_DELAY_NORMAL_MET,
                };
                host.record_transient_event(key);
                host.notify();
                return true;
            }

            if shared_delay::on_timer(host, token, &shared_delay_model) {
                return true;
            }

            if let Some(model) = long_press_signal_model.as_ref() {
                return long_press::emit_if_matching(host, model, token);
            }

            false
        }),
    );
}
