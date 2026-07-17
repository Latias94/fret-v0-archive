use std::sync::Arc;

use fret_ui::ElementContext;

use super::super::{KEY_FLOAT_WINDOW_ACTIVATE, OnFloatingAreaLeftDoubleClick};
use crate::imui::FloatingAreaContext;

pub(super) fn install_drag_surface_pointer_behavior(
    cx: &mut ElementContext<'_>,
    area: FloatingAreaContext,
    on_left_double_click: Option<OnFloatingAreaLeftDoubleClick>,
    enable_drag: bool,
    enable_activation: bool,
) {
    let drag_kind = area.drag_kind;
    cx.pointer_region_on_pointer_down(Arc::new(move |host, down| {
        if !super::super::super::prepare_pointer_region_drag_on_left_down(
            host,
            down,
            enable_drag.then_some(drag_kind),
            None,
        ) {
            return false;
        }
        if down.click_count == 2
            && let Some(on_left_double_click) = on_left_double_click.as_ref()
        {
            on_left_double_click(host);
        }
        if enable_activation {
            host.record_transient_event_for(area.id, KEY_FLOAT_WINDOW_ACTIVATE);
        }
        host.notify();
        false
    }));

    let drag_threshold = super::super::super::drag_threshold_for(cx);
    cx.pointer_region_on_pointer_move(Arc::new(move |host, mv| {
        if !enable_drag {
            return false;
        }
        super::super::super::handle_pointer_region_drag_move_with_threshold(
            host,
            mv,
            drag_kind,
            drag_threshold,
        )
    }));

    cx.pointer_region_on_pointer_up(Arc::new(move |host, up| {
        if !enable_drag {
            return false;
        }
        super::super::super::finish_pointer_region_drag(host, up.pointer_id, drag_kind)
    }));
}
