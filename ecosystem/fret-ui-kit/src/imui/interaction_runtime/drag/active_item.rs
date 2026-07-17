use fret_core::MouseButton;

pub(in crate::imui) fn mark_active_item_on_left_pointer_down(
    action_cx: &mut fret_ui::action::PointerActionCx<'_>,
    button: MouseButton,
    active_item_model: &fret_runtime::Model<super::super::ImUiActiveItemState>,
    request_focus: bool,
) {
    if button != MouseButton::Left {
        return;
    }
    if request_focus {
        action_cx.request_focus_self();
    }
    mark_active_item_for_target(action_cx, active_item_model);
    action_cx.notify();
}

pub(in crate::imui) fn clear_active_item_on_left_pointer_up(
    action_cx: &mut fret_ui::action::PointerActionCx<'_>,
    button: MouseButton,
    active_item_model: &fret_runtime::Model<super::super::ImUiActiveItemState>,
) {
    if button != MouseButton::Left {
        return;
    }
    clear_active_item_for_target(action_cx, active_item_model);
    action_cx.notify();
}

pub(super) fn mark_active_item_for_target(
    action_cx: &mut fret_ui::action::PointerActionCx<'_>,
    active_item_model: &fret_runtime::Model<super::super::ImUiActiveItemState>,
) {
    let target = action_cx.target();
    let _ = action_cx.update_model(active_item_model, |st| {
        st.active = Some(target);
    });
}

pub(super) fn clear_active_item_for_target(
    action_cx: &mut fret_ui::action::PointerActionCx<'_>,
    active_item_model: &fret_runtime::Model<super::super::ImUiActiveItemState>,
) {
    let target = action_cx.target();
    let _ = action_cx.update_model(active_item_model, |st| {
        if st.active == Some(target) {
            st.active = None;
        }
    });
}
