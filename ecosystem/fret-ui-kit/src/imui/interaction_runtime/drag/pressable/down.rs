use fret_core::MouseButton;
use fret_runtime::{DragKindId, Model};
use fret_ui::action::{PointerActionCx, PointerDownCx};

use super::super::super::{ImUiActiveItemState, LongPressSignalState};
use super::super::{active_item, long_press_timer};

pub(in crate::imui) fn prepare_pressable_drag_on_pointer_down(
    action_cx: &mut PointerActionCx<'_>,
    down: PointerDownCx,
    active_item_model: &Model<ImUiActiveItemState>,
    long_press_signal_model: &Model<LongPressSignalState>,
    drag_kind: DragKindId,
) {
    if down.button != MouseButton::Left {
        return;
    }

    active_item::mark_active_item_for_target(action_cx, active_item_model);
    long_press_timer::arm_for(action_cx, long_press_signal_model);

    if action_cx.drag(down.pointer_id).is_none() {
        action_cx.begin_drag(down.pointer_id, drag_kind, down.position);
    }
}
