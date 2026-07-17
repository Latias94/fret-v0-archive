use fret_core::PointerId;
use fret_runtime::DragKindId;
use fret_ui::action::PointerActionCx;

pub(in crate::imui) fn finish_pointer_region_drag(
    action_cx: &mut PointerActionCx<'_>,
    pointer_id: PointerId,
    drag_kind: DragKindId,
) -> bool {
    if let Some(drag) = action_cx.drag(pointer_id)
        && drag.kind == drag_kind
        && drag.source_window == action_cx.window()
    {
        if drag.dragging {
            action_cx.record_transient_event(crate::imui::KEY_DRAG_STOPPED);
        }
        action_cx.cancel_drag(pointer_id);
    }
    action_cx.release_pointer_capture();
    action_cx.notify();
    false
}
