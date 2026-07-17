use fret_ui::{ElementContext, GlobalElementId};

use super::{hook_hover_change, hook_timer, read, shared_delay, timers};

pub(in crate::imui) fn install_hover_query_hooks_for_pressable(
    cx: &mut ElementContext<'_>,
    id: GlobalElementId,
    hovered_raw: bool,
    long_press_signal_model: Option<fret_runtime::Model<super::super::LongPressSignalState>>,
) -> read::HoverQueryDelayRead {
    let shared_delay_model = shared_delay::model_for_window(cx);
    let timer_tokens = cx.model_for(id, timers::HoverTimerTokens::default);
    hook_hover_change::install_hover_change_hook(
        cx,
        shared_delay_model.clone(),
        timer_tokens.clone(),
    );
    hook_timer::install_hover_timer_hook(
        cx,
        id,
        shared_delay_model.clone(),
        timer_tokens,
        long_press_signal_model,
    );

    read::read_hover_query_delay(cx, id, hovered_raw, &shared_delay_model)
}
