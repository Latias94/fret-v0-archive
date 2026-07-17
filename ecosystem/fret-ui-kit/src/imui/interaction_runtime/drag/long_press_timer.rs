pub(super) fn arm_for(
    action_cx: &mut fret_ui::action::PointerActionCx<'_>,
    model: &fret_runtime::Model<super::super::LongPressSignalState>,
) {
    let token = action_cx.set_timer(crate::imui::LONG_PRESS_DELAY, None);
    let previous = action_cx
        .update_model(model, |state| {
            let previous = state.timer.take();
            state.timer = Some(token);
            state.holding = false;
            previous
        })
        .flatten();
    if let Some(previous) = previous {
        action_cx.cancel_timer(previous);
    }
}

pub(super) fn cancel_for(
    action_cx: &mut fret_ui::action::PointerActionCx<'_>,
    model: &fret_runtime::Model<super::super::LongPressSignalState>,
) {
    let previous = action_cx
        .update_model(model, |state| {
            let previous = state.timer.take();
            state.holding = false;
            previous
        })
        .flatten();
    if let Some(previous) = previous {
        action_cx.cancel_timer(previous);
    }
}
