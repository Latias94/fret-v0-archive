use fret_core::MouseButton;
use fret_runtime::{DragKindId, Model};
use fret_ui::action::{PointerActionCx, PointerUpCx};

use super::super::super::{ImUiActiveItemState, LongPressSignalState};
use super::super::{active_item, long_press_timer};

pub(in crate::imui) fn finish_pressable_drag_on_pointer_up(
    action_cx: &mut PointerActionCx<'_>,
    up: PointerUpCx,
    active_item_model: &Model<ImUiActiveItemState>,
    long_press_signal_model: &Model<LongPressSignalState>,
    drag_kind: DragKindId,
) {
    if up.button == MouseButton::Left {
        active_item::clear_active_item_for_target(action_cx, active_item_model);
        long_press_timer::cancel_for(action_cx, long_press_signal_model);
    }

    if let Some(drag) = action_cx.drag(up.pointer_id)
        && drag.kind == drag_kind
        && drag.source_window == action_cx.window()
    {
        if drag.dragging {
            action_cx.record_transient_event(crate::imui::KEY_DRAG_STOPPED);
        }
        action_cx.cancel_drag(up.pointer_id);
        action_cx.notify();
    }
}
