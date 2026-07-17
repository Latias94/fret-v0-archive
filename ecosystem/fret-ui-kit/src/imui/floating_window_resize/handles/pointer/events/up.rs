use std::sync::Arc;

use fret_runtime::DragKindId;
use fret_ui::ElementContext;

pub(super) fn install_resize_handle_pointer_up(cx: &mut ElementContext<'_>, kind: DragKindId) {
    cx.pointer_region_on_pointer_up(Arc::new(move |host, up| {
        let window = host.window();
        if let Some(drag) = host.drag(up.pointer_id)
            && drag.kind == kind
            && drag.source_window == window
        {
            host.cancel_drag(up.pointer_id);
        }
        host.release_pointer_capture();
        host.notify();
        false
    }));
}
