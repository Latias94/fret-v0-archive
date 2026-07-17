use std::sync::Arc;

use fret_core::{CursorIcon, MouseButton};
use fret_runtime::DragKindId;
use fret_ui::{ElementContext, GlobalElementId};

use super::super::super::super::super::KEY_FLOAT_WINDOW_ACTIVATE;

pub(super) fn install_resize_handle_pointer_down(
    cx: &mut ElementContext<'_>,
    window_id: GlobalElementId,
    kind: DragKindId,
    cursor: CursorIcon,
    enable_activation: bool,
) {
    cx.pointer_region_on_pointer_down(Arc::new(move |host, down| {
        if down.button != MouseButton::Left {
            return false;
        }

        host.request_focus_self();
        host.capture_pointer();
        host.set_cursor_icon(cursor);
        if host.drag(down.pointer_id).is_none() {
            host.begin_drag(down.pointer_id, kind, down.position);
        }
        if enable_activation {
            host.record_transient_event_for(window_id, KEY_FLOAT_WINDOW_ACTIVATE);
        }
        host.notify();
        false
    }));
}
