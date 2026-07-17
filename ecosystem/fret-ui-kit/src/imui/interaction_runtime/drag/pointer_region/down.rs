use fret_core::{CursorIcon, MouseButton};
use fret_runtime::DragKindId;
use fret_ui::action::{PointerActionCx, PointerDownCx};

pub(in crate::imui) fn prepare_pointer_region_drag_on_left_down(
    action_cx: &mut PointerActionCx<'_>,
    down: PointerDownCx,
    drag_kind: Option<DragKindId>,
    cursor: Option<CursorIcon>,
) -> bool {
    if down.button != MouseButton::Left {
        return false;
    }

    action_cx.request_focus_self();
    if let Some(cursor) = cursor {
        action_cx.set_cursor_icon(cursor);
    }
    if let Some(drag_kind) = drag_kind {
        action_cx.capture_pointer();
        if action_cx.drag(down.pointer_id).is_none() {
            action_cx.begin_drag(down.pointer_id, drag_kind, down.position);
        }
    }
    true
}
