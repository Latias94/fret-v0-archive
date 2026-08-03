use super::ElementKernelState;
use crate::declarative::prelude::*;

pub(super) fn handle_external_drag_region(
    this: &mut ElementKernelState,
    cx: &mut EventCx<'_>,
    window: AppWindowId,
    props: crate::element::ExternalDragRegionProps,
    event: &Event,
) {
    if !props.enabled {
        return;
    }

    let Event::ExternalDrag(e) = event else {
        return;
    };

    let hook = cx.phase.with_element_state(
        &mut *cx.app,
        window,
        this.record.element(),
        crate::action::ExternalDragActionHooks::default,
        |hooks| hooks.on_external_drag.clone(),
    );

    let Some(h) = hook else {
        return;
    };

    let mut action_cx = action::ExternalDragActionCx::new_in_phase(
        &mut *cx.app,
        cx.phase.reborrow(),
        window,
        this.record.element(),
        None,
        Some(&mut cx.notify_requested),
        Some(&mut cx.notify_requested_location),
    );
    let handled = h(&mut action_cx, e);

    if handled {
        cx.stop_propagation();
    }
}
