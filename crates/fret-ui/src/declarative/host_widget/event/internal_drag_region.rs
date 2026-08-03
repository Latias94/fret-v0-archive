use super::ElementKernelState;
use crate::declarative::prelude::*;

pub(super) fn handle_internal_drag_region(
    this: &mut ElementKernelState,
    cx: &mut EventCx<'_>,
    window: AppWindowId,
    props: crate::element::InternalDragRegionProps,
    event: &Event,
) {
    if !props.enabled {
        return;
    }

    let Event::InternalDrag(e) = event else {
        return;
    };

    let hook = cx.phase.with_element_state(
        &mut *cx.app,
        window,
        this.record.element(),
        crate::action::InternalDragActionHooks::default,
        |hooks| hooks.on_internal_drag.clone(),
    );

    let Some(h) = hook else {
        return;
    };

    let internal = action::InternalDragCx {
        pointer_id: e.pointer_id,
        position: e.position,
        position_window: cx.event_window_position,
        tick_id: cx.app.tick_id(),
        kind: e.kind,
        modifiers: e.modifiers,
    };

    let mut action_cx = action::DragActionCx::new_in_phase(
        &mut *cx.app,
        cx.phase.reborrow(),
        window,
        this.record.element(),
        None,
        Some(&mut cx.notify_requested),
        Some(&mut cx.notify_requested_location),
    );
    let handled = h(&mut action_cx, internal);

    if handled {
        cx.stop_propagation();
    }
}
