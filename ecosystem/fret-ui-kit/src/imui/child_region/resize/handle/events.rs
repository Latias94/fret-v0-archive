use std::sync::Arc;

use fret_core::CursorIcon;
use fret_ui::{ElementContext, GlobalElementId};

use crate::imui::{
    drag_kind_for_element, drag_threshold_for, finish_pointer_region_drag,
    handle_pointer_region_drag_move_with_threshold, prepare_pointer_region_drag_on_left_down,
};

pub(super) fn install_child_region_resize_handle_pointer_events(
    cx: &mut ElementContext<'_>,
    region_id: GlobalElementId,
    enabled: bool,
    cursor: CursorIcon,
) {
    let drag_kind = drag_kind_for_element(region_id);
    let drag_threshold = drag_threshold_for(cx);

    cx.pointer_region_on_pointer_down(Arc::new(move |host, down| {
        prepare_pointer_region_drag_on_left_down(
            host,
            down,
            enabled.then_some(drag_kind),
            Some(cursor),
        )
    }));
    cx.pointer_region_on_pointer_move(Arc::new(move |host, mv| {
        if !enabled {
            return false;
        }
        host.set_cursor_icon(cursor);
        handle_pointer_region_drag_move_with_threshold(host, mv, drag_kind, drag_threshold)
    }));
    cx.pointer_region_on_pointer_up(Arc::new(move |host, up| {
        if !enabled {
            return false;
        }
        finish_pointer_region_drag(host, up.pointer_id, drag_kind)
    }));
}
