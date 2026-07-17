pub(super) fn emit_if_matching(
    action_cx: &mut fret_ui::action::FocusActionCx<'_>,
    model: &fret_runtime::Model<super::super::LongPressSignalState>,
    token: fret_runtime::TimerToken,
) -> bool {
    let fired = action_cx
        .update_model(model, |state| {
            if state.timer != Some(token) {
                return false;
            }
            state.timer = None;
            state.holding = true;
            true
        })
        .unwrap_or(false);
    if fired {
        action_cx.record_transient_event(crate::imui::KEY_LONG_PRESSED);
        action_cx.notify();
    }
    fired
}
