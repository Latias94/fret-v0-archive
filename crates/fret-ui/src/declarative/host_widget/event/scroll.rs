use super::ElementKernelState;
use crate::declarative::prelude::*;
use fret_core::Modifiers;

const SCROLL_CONSUMED_EPS: f32 = 0.001;
const TOUCH_PAN_SCROLL_THRESHOLD_PX: f32 = 6.0;
static DEBUG_VLIST_WHEEL_PRINTED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

fn clear_pressed_pressable_if_any(cx: &mut EventCx<'_>, window: AppWindowId) {
    if let Some(prev_node) =
        crate::elements::set_pressed_pressable_in_phase(&mut cx.phase, &mut *cx.app, window, None)
    {
        cx.invalidate(prev_node, Invalidation::Paint);
    }
}

fn foreign_touch_capture_is_pressable(cx: &mut EventCx<'_>, window: AppWindowId) -> bool {
    let Some(captured) = cx.captured else {
        return false;
    };
    if captured == cx.node {
        return false;
    }
    cx.phase
        .frame_record_for_node(&mut *cx.app, window, captured)
        .is_some_and(|record| {
            matches!(
                &record.instance,
                crate::declarative::frame::ElementInstance::Pressable(_)
            )
        })
}

fn apply_virtual_list_scroll_delta(
    cx: &mut EventCx<'_>,
    window: AppWindowId,
    element: crate::GlobalElementId,
    props: &crate::element::VirtualListProps,
    delta: Point,
    modifiers: Modifiers,
) -> (bool, bool, Option<Px>) {
    cx.phase.with_window_state(&mut *cx.app, window, |window_state| {
        window_state.with_virtual_list_state(element, |state| {
        let axis = props.axis;
        state.metrics.ensure_with_mode(
            props.measure_mode,
            props.len,
            props.estimate_row_height,
            props.gap,
            props.scroll_margin,
        );
        let viewport = match axis {
            fret_core::Axis::Vertical => Px(state.viewport_h.0.max(0.0)),
            fret_core::Axis::Horizontal => Px(state.viewport_w.0.max(0.0)),
        };
        if viewport.0 <= 0.0 || props.len == 0 {
            return (false, false, None);
        }

        let prev = props.scroll_handle.offset();
        let prev_offset = match axis {
            fret_core::Axis::Vertical => state.offset_y,
            fret_core::Axis::Horizontal => state.offset_x,
        };
        let offset = state.metrics.clamp_offset(prev_offset, viewport);

        let delta = match axis {
            fret_core::Axis::Vertical => delta.y,
            fret_core::Axis::Horizontal => {
                if modifiers.shift {
                    delta.y
                } else {
                    delta.x
                }
            }
        };
        let next = state.metrics.clamp_offset(Px(offset.0 - delta.0), viewport);
        if crate::runtime_config::ui_runtime_config().debug_scroll_wheel_vlist
            && !DEBUG_VLIST_WHEEL_PRINTED.swap(true, std::sync::atomic::Ordering::Relaxed)
        {
            let max = props.scroll_handle.max_offset();
            let viewport_size = props.scroll_handle.viewport_size();
            let content_size = props.scroll_handle.content_size();
            eprintln!(
                "scroll wheel vlist element={:?} handle_key={} axis={:?} delta={:.3} prev={:.3} next={:.3} viewport=({:.3},{:.3}) content=({:.3},{:.3}) max=({:.3},{:.3})",
                element,
                props.scroll_handle.base_handle().binding_key(),
                axis,
                delta.0,
                prev_offset.0,
                next.0,
                viewport_size.width.0,
                viewport_size.height.0,
                content_size.width.0,
                content_size.height.0,
                max.x.0,
                max.y.0,
            );
        }

        if (prev_offset.0 - next.0).abs() > SCROLL_CONSUMED_EPS {
            let visible_range = state.metrics.visible_range(next, viewport, 0);
            let needs_visible_range_rerender =
                visible_range.is_some_and(|visible| match state.render_window_range {
                    None => visible.count > 0,
                    Some(rendered) => {
                        if rendered.count == 0 {
                            visible.count > 0
                        } else {
                            let rendered_start =
                                rendered.start_index.saturating_sub(rendered.overscan);
                            let rendered_end = (rendered.end_index + rendered.overscan)
                                .min(rendered.count.saturating_sub(1));
                            visible.start_index < rendered_start || visible.end_index > rendered_end
                        }
                    }
                });

            match axis {
                fret_core::Axis::Vertical => {
                    props
                        .scroll_handle
                        .set_offset_internal(fret_core::Point::new(prev.x, next));
                    state.offset_y = next;
                }
                fret_core::Axis::Horizontal => {
                    props
                        .scroll_handle
                        .set_offset_internal(fret_core::Point::new(next, prev.y));
                    state.offset_x = next;
                }
            }
            (true, needs_visible_range_rerender, Some(next))
        } else {
            (false, false, None)
        }
        })
    })
}

pub(super) fn handle_virtual_list(
    this: &mut ElementKernelState,
    cx: &mut EventCx<'_>,
    window: AppWindowId,
    props: crate::element::VirtualListProps,
    event: &Event,
) -> bool {
    let element = this.record.element();
    // Wheel events should be handled by the *innermost* scrollable under the pointer. If we scroll
    // ancestors during the capture phase, nested scrollables (code blocks, tables, editors) never
    // see the wheel delta.
    if cx.input_ctx.dispatch_phase == fret_runtime::InputDispatchPhase::Capture
        && matches!(event, Event::Pointer(fret_core::PointerEvent::Wheel { .. }))
    {
        return true;
    }

    if cx.input_ctx.dispatch_phase == fret_runtime::InputDispatchPhase::Bubble
        && matches!(
            event,
            Event::Pointer(fret_core::PointerEvent::Down { .. })
                | Event::Pointer(fret_core::PointerEvent::Up { .. })
                | Event::PointerCancel(_)
        )
    {
        return true;
    }

    let mut consumed = false;
    let mut needs_visible_range_rerender = false;
    let mut next_offset = None;

    match event {
        Event::Pointer(fret_core::PointerEvent::Wheel {
            delta, modifiers, ..
        }) => {
            (consumed, needs_visible_range_rerender, next_offset) =
                apply_virtual_list_scroll_delta(cx, window, element, &props, *delta, *modifiers);
        }
        Event::Pointer(fret_core::PointerEvent::Down {
            pointer_type,
            button,
            pointer_id,
            position,
            ..
        }) => {
            if *button == MouseButton::Left {
                cx.request_focus(cx.node);
            }
            if *pointer_type == fret_core::PointerType::Touch && *button == MouseButton::Left {
                cx.begin_touch_pan(*pointer_id, *position);
            }
        }
        Event::Pointer(fret_core::PointerEvent::Move {
            pointer_id,
            position,
            pointer_type,
            modifiers,
            ..
        }) => {
            if *pointer_type == fret_core::PointerType::Touch {
                let foreign_capture = cx.captured.is_some_and(|n| n != cx.node);
                let foreign_capture_is_pressable =
                    foreign_capture && foreign_touch_capture_is_pressable(cx, window);
                match cx.input_ctx.dispatch_phase {
                    fret_runtime::InputDispatchPhase::Capture
                        if !foreign_capture || foreign_capture_is_pressable =>
                    {
                        return true;
                    }
                    fret_runtime::InputDispatchPhase::Bubble
                        if foreign_capture && !foreign_capture_is_pressable =>
                    {
                        return true;
                    }
                    _ => {}
                }
            }

            if *pointer_type == fret_core::PointerType::Touch
                && let Some(delta) =
                    cx.update_touch_pan(*pointer_id, *position, TOUCH_PAN_SCROLL_THRESHOLD_PX)
            {
                (consumed, needs_visible_range_rerender, next_offset) =
                    apply_virtual_list_scroll_delta(cx, window, element, &props, delta, *modifiers);
                if consumed && cx.captured != Some(cx.node) {
                    cx.capture_pointer(cx.node);
                    cx.mark_touch_pan_captured(*pointer_id);
                    clear_pressed_pressable_if_any(cx, window);
                }
            }
        }
        Event::Pointer(fret_core::PointerEvent::Up {
            pointer_id,
            pointer_type,
            ..
        }) => {
            if *pointer_type == fret_core::PointerType::Touch {
                let captured_for_pan = cx.finish_touch_pan(*pointer_id);
                if captured_for_pan && cx.captured == Some(cx.node) {
                    cx.release_pointer_capture();
                }
            }
        }
        Event::PointerCancel(e) => {
            if e.pointer_type == fret_core::PointerType::Touch {
                let captured_for_pan = cx.finish_touch_pan(e.pointer_id);
                if captured_for_pan && cx.captured == Some(cx.node) {
                    cx.release_pointer_capture();
                }
            }
        }
        _ => {}
    }

    if consumed {
        if let Some(next_offset) = next_offset {
            this.set_virtual_list_scroll_offset(props.axis, next_offset);
        }
        let inv = Invalidation::HitTestOnly;
        // VirtualList scrolling is applied via a children-only render transform, so hit-testing
        // must be invalidated to refresh coordinate mapping under the updated offset. This does
        // not force a layout pass.
        cx.invalidate_self(inv);
        if needs_visible_range_rerender {
            if let Some(product) =
                cx.phase
                    .virtual_window_product(element, props.len, props.items_revision)
            {
                // Input precedes publication. Queue the exact current placement now so this
                // frame authors the visible rows before prepaint consumes the new offset.
                cx.app.invalidate_current_view_placement_for_ui(
                    product.binding.publication,
                    product.binding.placement,
                );
            } else {
                let retained = cx
                    .phase
                    .with_window_state(&mut *cx.app, window, |window_state| {
                        if !window_state.has_retained_virtual_list_host_state(element) {
                            return false;
                        }
                        window_state.mark_retained_virtual_list_needs_reconcile(
                            element,
                            crate::tree::UiDebugRetainedVirtualListReconcileKind::Escape,
                        );
                        true
                    });
                if !retained {
                    cx.notify();
                }
                // Legacy non-retained boundary shifts remain owned by prepaint, which observes
                // and attributes the old rendered window together with the new offset.
            }
        }
        cx.request_redraw();
        cx.stop_propagation();
    }

    true
}

pub(super) fn handle_scroll(
    this: &mut ElementKernelState,
    cx: &mut EventCx<'_>,
    window: AppWindowId,
    props: crate::element::ScrollProps,
    event: &Event,
) -> bool {
    let element = this.record.element();
    // Same rationale as `handle_virtual_list`: let the deepest scrollable consume wheel deltas
    // first, then fall back to ancestors in bubble.
    if cx.input_ctx.dispatch_phase == fret_runtime::InputDispatchPhase::Capture
        && matches!(event, Event::Pointer(fret_core::PointerEvent::Wheel { .. }))
    {
        return true;
    }

    if cx.input_ctx.dispatch_phase == fret_runtime::InputDispatchPhase::Bubble
        && matches!(
            event,
            Event::Pointer(fret_core::PointerEvent::Down { .. })
                | Event::Pointer(fret_core::PointerEvent::Up { .. })
                | Event::PointerCancel(_)
        )
    {
        return true;
    }

    if let Event::Pointer(fret_core::PointerEvent::Wheel {
        delta, modifiers, ..
    }) = event
    {
        let (delta_x, delta_y) = match props.axis {
            crate::element::ScrollAxis::X => {
                // Trackpads often report diagonal deltas. If the gesture is primarily vertical and
                // Shift is not held, let the parent (typically a Y-scroll) handle it.
                if !modifiers.shift && delta.y.0.abs() > delta.x.0.abs() {
                    (Px(0.0), Px(0.0))
                } else if modifiers.shift && delta.x.0.abs() < 0.01 {
                    (delta.y, Px(0.0))
                } else {
                    (delta.x, Px(0.0))
                }
            }
            crate::element::ScrollAxis::Y => (Px(0.0), delta.y),
            crate::element::ScrollAxis::Both => (delta.x, delta.y),
        };

        let (consumed, clamped_at_edge) = if let Some(handle) = props.scroll_handle.as_ref() {
            let prev = handle.offset();
            let max = handle.max_offset();
            let desired = Point::new(Px(prev.x.0 - delta_x.0), Px(prev.y.0 - delta_y.0));
            handle.set_offset(desired);
            let next = handle.offset();
            if crate::runtime_config::ui_runtime_config().debug_scroll_wheel {
                eprintln!(
                    "scroll wheel element={:?} handle_key={} axis={:?} delta=({:.3},{:.3}) prev=({:.3},{:.3}) next=({:.3},{:.3}) max=({:.3},{:.3})",
                    element,
                    handle.binding_key(),
                    props.axis,
                    delta_x.0,
                    delta_y.0,
                    prev.x.0,
                    prev.y.0,
                    next.x.0,
                    next.y.0,
                    max.x.0,
                    max.y.0,
                );
            }
            let has_delta =
                delta_x.0.abs() > SCROLL_CONSUMED_EPS || delta_y.0.abs() > SCROLL_CONSUMED_EPS;
            let moved = (prev.x.0 - next.x.0).abs() > SCROLL_CONSUMED_EPS
                || (prev.y.0 - next.y.0).abs() > SCROLL_CONSUMED_EPS;
            let consumed = has_delta && moved;
            // If a wheel delta is clamped at the scroll extent edge, the scroll container may be
            // relying on cached content extents even though descendants have grown (e.g. expanding
            // a tabs panel near the bottom of a docs page). Schedule an extent probe so the next
            // layout pass remeasures the subtree and updates max offsets.
            let clamp_x_max = props.axis.scroll_x()
                && delta_x.0 < -SCROLL_CONSUMED_EPS
                && desired.x.0 > max.x.0 + 0.5
                && next.x.0 + 0.5 >= max.x.0;
            let clamp_x_min = props.axis.scroll_x()
                && delta_x.0 > SCROLL_CONSUMED_EPS
                && desired.x.0 < -0.5
                && next.x.0 <= 0.5;
            let clamp_y_max = props.axis.scroll_y()
                && delta_y.0 < -SCROLL_CONSUMED_EPS
                && desired.y.0 > max.y.0 + 0.5
                && next.y.0 + 0.5 >= max.y.0;
            let clamp_y_min = props.axis.scroll_y()
                && delta_y.0 > SCROLL_CONSUMED_EPS
                && desired.y.0 < -0.5
                && next.y.0 <= 0.5;
            let clamped_at_edge =
                has_delta && (clamp_x_max || clamp_x_min || clamp_y_max || clamp_y_min);
            (consumed, clamped_at_edge)
        } else {
            cx.phase
                .with_window_state(&mut *cx.app, window, |window_state| {
                    window_state.with_scroll_state(element, |state| {
                        let prev = state.scroll_handle.offset();
                        let max = state.scroll_handle.max_offset();
                        let desired =
                            Point::new(Px(prev.x.0 - delta_x.0), Px(prev.y.0 - delta_y.0));
                        state.scroll_handle.set_offset(desired);
                        let next = state.scroll_handle.offset();
                        let has_delta = delta_x.0.abs() > SCROLL_CONSUMED_EPS
                            || delta_y.0.abs() > SCROLL_CONSUMED_EPS;
                        let moved = (prev.x.0 - next.x.0).abs() > SCROLL_CONSUMED_EPS
                            || (prev.y.0 - next.y.0).abs() > SCROLL_CONSUMED_EPS;
                        let consumed = has_delta && moved;
                        let clamp_x_max = props.axis.scroll_x()
                            && delta_x.0 < -SCROLL_CONSUMED_EPS
                            && desired.x.0 > max.x.0 + 0.5
                            && next.x.0 + 0.5 >= max.x.0;
                        let clamp_x_min = props.axis.scroll_x()
                            && delta_x.0 > SCROLL_CONSUMED_EPS
                            && desired.x.0 < -0.5
                            && next.x.0 <= 0.5;
                        let clamp_y_max = props.axis.scroll_y()
                            && delta_y.0 < -SCROLL_CONSUMED_EPS
                            && desired.y.0 > max.y.0 + 0.5
                            && next.y.0 + 0.5 >= max.y.0;
                        let clamp_y_min = props.axis.scroll_y()
                            && delta_y.0 > SCROLL_CONSUMED_EPS
                            && desired.y.0 < -0.5
                            && next.y.0 <= 0.5;
                        let clamped_at_edge =
                            has_delta && (clamp_x_max || clamp_x_min || clamp_y_max || clamp_y_min);
                        (consumed, clamped_at_edge)
                    })
                })
        };

        if consumed {
            if let Some(handle) = props.scroll_handle.as_ref() {
                super::invalidate_scroll_handle_bindings(
                    cx,
                    window,
                    handle.binding_key(),
                    Invalidation::HitTestOnly,
                );
            }
            cx.invalidate_self(Invalidation::HitTestOnly);
            cx.request_redraw();
            cx.stop_propagation();
        } else if clamped_at_edge {
            // A wheel delta clamped at the current edge warrants a follow-up layout pass, but it
            // should not force an unbounded extent probe by itself. Real growth cases are already
            // surfaced via descendant layout dirtiness / subtree-dirty aggregation during layout,
            // while budget-hit recovery uses `pending_extent_probe` from the layout path.
            cx.invalidate_self(Invalidation::Layout);
            cx.request_redraw();
        }
        return true;
    }

    match event {
        Event::Pointer(fret_core::PointerEvent::Down {
            pointer_type,
            button,
            pointer_id,
            position,
            ..
        }) => {
            if *pointer_type == fret_core::PointerType::Touch && *button == MouseButton::Left {
                cx.begin_touch_pan(*pointer_id, *position);
            }
        }
        Event::Pointer(fret_core::PointerEvent::Move {
            pointer_id,
            position,
            pointer_type,
            ..
        }) => {
            if *pointer_type != fret_core::PointerType::Touch {
                return true;
            }
            let foreign_capture = cx.captured.is_some_and(|n| n != cx.node);
            let foreign_capture_is_pressable =
                foreign_capture && foreign_touch_capture_is_pressable(cx, window);
            match cx.input_ctx.dispatch_phase {
                fret_runtime::InputDispatchPhase::Capture
                    if !foreign_capture || foreign_capture_is_pressable =>
                {
                    return true;
                }
                fret_runtime::InputDispatchPhase::Bubble
                    if foreign_capture && !foreign_capture_is_pressable =>
                {
                    return true;
                }
                _ => {}
            }
            let Some(delta) =
                cx.update_touch_pan(*pointer_id, *position, TOUCH_PAN_SCROLL_THRESHOLD_PX)
            else {
                return true;
            };

            let delta_x = if props.axis.scroll_x() {
                delta.x
            } else {
                Px(0.0)
            };
            let delta_y = if props.axis.scroll_y() {
                delta.y
            } else {
                Px(0.0)
            };

            let consumed = if let Some(handle) = props.scroll_handle.as_ref() {
                let prev = handle.offset();
                let desired = Point::new(Px(prev.x.0 - delta_x.0), Px(prev.y.0 - delta_y.0));
                handle.set_offset(desired);
                let next = handle.offset();
                (prev.x.0 - next.x.0).abs() > SCROLL_CONSUMED_EPS
                    || (prev.y.0 - next.y.0).abs() > SCROLL_CONSUMED_EPS
            } else {
                cx.phase
                    .with_window_state(&mut *cx.app, window, |window_state| {
                        window_state.with_scroll_state(element, |state| {
                            let prev = state.scroll_handle.offset();
                            let desired =
                                Point::new(Px(prev.x.0 - delta_x.0), Px(prev.y.0 - delta_y.0));
                            state.scroll_handle.set_offset(desired);
                            let next = state.scroll_handle.offset();
                            (prev.x.0 - next.x.0).abs() > SCROLL_CONSUMED_EPS
                                || (prev.y.0 - next.y.0).abs() > SCROLL_CONSUMED_EPS
                        })
                    })
            };

            if consumed {
                if cx.captured != Some(cx.node) {
                    cx.capture_pointer(cx.node);
                    cx.mark_touch_pan_captured(*pointer_id);
                    clear_pressed_pressable_if_any(cx, window);
                }
                if let Some(handle) = props.scroll_handle.as_ref() {
                    super::invalidate_scroll_handle_bindings(
                        cx,
                        window,
                        handle.binding_key(),
                        Invalidation::HitTestOnly,
                    );
                }
                cx.invalidate_self(Invalidation::HitTestOnly);
                cx.request_redraw();
                cx.stop_propagation();
            }
        }
        Event::Pointer(fret_core::PointerEvent::Up {
            pointer_id,
            pointer_type,
            ..
        }) => {
            if *pointer_type == fret_core::PointerType::Touch {
                let captured_for_pan = cx.finish_touch_pan(*pointer_id);
                if captured_for_pan && cx.captured == Some(cx.node) {
                    cx.release_pointer_capture();
                }
            }
        }
        Event::PointerCancel(e) => {
            if e.pointer_type == fret_core::PointerType::Touch {
                let captured_for_pan = cx.finish_touch_pan(e.pointer_id);
                if captured_for_pan && cx.captured == Some(cx.node) {
                    cx.release_pointer_capture();
                }
            }
        }
        _ => {}
    }

    true
}
