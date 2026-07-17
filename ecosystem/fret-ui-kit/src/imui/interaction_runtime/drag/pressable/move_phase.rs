use fret_interaction::drag::DragThreshold as InteractionDragThreshold;
use fret_interaction::runtime_drag::{DragMoveOutcome, update_thresholded_move};
use fret_runtime::{DragKindId, Model};
use fret_ui::action::{PointerActionCx, PointerMoveCx};

use super::super::super::{ImUiActiveItemState, LongPressSignalState};
use super::super::{active_item, long_press_timer};

pub(in crate::imui) fn handle_pressable_drag_move_with_threshold(
    action_cx: &mut PointerActionCx<'_>,
    mv: PointerMoveCx,
    active_item_model: &Model<ImUiActiveItemState>,
    long_press_signal_model: &Model<LongPressSignalState>,
    drag_kind: DragKindId,
    drag_threshold: InteractionDragThreshold,
) -> bool {
    let (outcome, was_dragging) = {
        let window = action_cx.window();
        let Some(drag) = action_cx.drag_mut(mv.pointer_id) else {
            return false;
        };
        if drag.kind != drag_kind || drag.source_window != window {
            return false;
        }

        let was_dragging = drag.dragging;
        let outcome =
            update_thresholded_move(drag, window, mv.position, mv.buttons.left, drag_threshold);
        (outcome, was_dragging)
    };

    match outcome {
        DragMoveOutcome::Canceled => {
            if was_dragging {
                action_cx.record_transient_event(crate::imui::KEY_DRAG_STOPPED);
            }
            active_item::clear_active_item_for_target(action_cx, active_item_model);
            action_cx.cancel_drag(mv.pointer_id);
            long_press_timer::cancel_for(action_cx, long_press_signal_model);
            action_cx.notify();
            false
        }
        DragMoveOutcome::StartedDragging => {
            long_press_timer::cancel_for(action_cx, long_press_signal_model);
            action_cx.record_transient_event(crate::imui::KEY_DRAG_STARTED);
            action_cx.notify();
            false
        }
        DragMoveOutcome::Continue => {
            action_cx.notify();
            false
        }
    }
}
