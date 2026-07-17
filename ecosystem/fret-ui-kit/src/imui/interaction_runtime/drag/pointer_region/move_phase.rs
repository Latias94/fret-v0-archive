use fret_interaction::drag::DragThreshold as InteractionDragThreshold;
use fret_interaction::runtime_drag::{DragMoveOutcome, update_thresholded_move};
use fret_runtime::DragKindId;
use fret_ui::action::{PointerActionCx, PointerMoveCx};

pub(in crate::imui) fn handle_pointer_region_drag_move_with_threshold(
    action_cx: &mut PointerActionCx<'_>,
    mv: PointerMoveCx,
    drag_kind: DragKindId,
    drag_threshold: InteractionDragThreshold,
) -> bool {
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
    match outcome {
        DragMoveOutcome::Canceled => {
            if was_dragging {
                action_cx.record_transient_event(crate::imui::KEY_DRAG_STOPPED);
            }
            action_cx.cancel_drag(mv.pointer_id);
            action_cx.release_pointer_capture();
            action_cx.notify();
            return false;
        }
        DragMoveOutcome::StartedDragging => {
            action_cx.record_transient_event(crate::imui::KEY_DRAG_STARTED);
        }
        DragMoveOutcome::Continue => {}
    }

    action_cx.notify();
    false
}
