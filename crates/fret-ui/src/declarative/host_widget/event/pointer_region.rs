use super::ElementHostWidget;
use crate::declarative::prelude::*;

fn position_local(bounds: Rect, mapped: Point) -> Point {
    Point::new(
        fret_core::Px(mapped.x.0 - bounds.origin.x.0),
        fret_core::Px(mapped.y.0 - bounds.origin.y.0),
    )
}

pub(super) fn handle_pointer_region(
    this: &mut ElementHostWidget,
    cx: &mut EventCx<'_>,
    window: AppWindowId,
    props: PointerRegionProps,
    event: &Event,
) {
    if !props.enabled {
        return;
    }

    // PointerRegion pointer hooks run during the capture phase (root → target) so wrappers can
    // observe activation even when a descendant pressable stops bubble propagation.
    //
    // Bubble-phase handling is skipped to avoid double-dispatch (capture + bubble) once
    // `event_capture_impl` opts a given event into capture-phase dispatch for PointerRegion.
    if cx.input_ctx.dispatch_phase == fret_runtime::InputDispatchPhase::Bubble {
        match event {
            Event::Pointer(fret_core::PointerEvent::Down { .. })
            | Event::Pointer(fret_core::PointerEvent::Up { .. })
            | Event::PointerCancel(_) => return,
            Event::Pointer(fret_core::PointerEvent::Move { .. })
                if props.capture_phase_pointer_moves || cx.captured.is_some() =>
            {
                return;
            }
            _ => {}
        }
    }

    let pixels_per_point = cx
        .app
        .global::<fret_core::WindowMetricsService>()
        .and_then(|svc| svc.scale_factor(window))
        .unwrap_or(1.0);

    match event {
        Event::Pointer(fret_core::PointerEvent::Down {
            position,
            button,
            modifiers,
            pointer_type,
            click_count,
            pointer_id,
            ..
        }) => {
            let hook = crate::elements::with_element_state(
                &mut *cx.app,
                window,
                this.element,
                crate::action::PointerActionHooks::default,
                |hooks| hooks.on_pointer_down.clone(),
            );

            let down = action::PointerDownCx {
                pointer_id: *pointer_id,
                position: *position,
                position_local: position_local(cx.bounds, *position),
                position_window: cx.event_window_position,
                tick_id: cx.app.tick_id(),
                pixels_per_point,
                button: *button,
                modifiers: *modifiers,
                click_count: *click_count,
                pointer_type: *pointer_type,
                hit_is_text_input: cx.pointer_hit_is_text_input,
                hit_is_pressable: cx.pointer_hit_is_pressable,
                hit_pressable_target: cx.pointer_hit_pressable_target,
                hit_pressable_target_in_descendant_subtree: cx
                    .pointer_hit_pressable_target_in_descendant_subtree,
            };

            let Some(h) = hook else {
                return;
            };

            crate::elements::with_element_state(
                &mut *cx.app,
                window,
                this.element,
                crate::element::PointerRegionState::default,
                |state| {
                    state.last_down = Some(down);
                },
            );

            let mut action_cx = action::PointerActionCx::new(
                &mut *cx.app,
                window,
                this.element,
                None,
                Some(&mut cx.notify_requested),
                Some(&mut cx.notify_requested_location),
                cx.node,
                cx.bounds,
                cx.input_ctx.caps.ui.cursor_icons,
                cx.prevented_default_actions,
                &mut cx.requested_focus_target,
                &mut cx.requested_capture,
                &mut cx.requested_cursor,
                &mut cx.invalidations,
            );
            let handled = h(&mut action_cx, down);

            if handled {
                cx.stop_propagation();
            }
        }
        Event::Pointer(fret_core::PointerEvent::Move {
            position,
            buttons,
            modifiers,
            pointer_type,
            pointer_id,
            ..
        }) => {
            // PointerRegion hooks are bubble-phase interactions. Suppress them during preview-phase
            // observer dispatch (used for hover bookkeeping) so underlay hooks do not fire while
            // occluded (e.g. Radix `disableOutsidePointerEvents` outcomes).
            if cx.input_ctx.dispatch_phase == fret_runtime::InputDispatchPhase::Preview {
                return;
            }

            let hook = crate::elements::with_element_state(
                &mut *cx.app,
                window,
                this.element,
                crate::action::PointerActionHooks::default,
                |hooks| hooks.on_pointer_move.clone(),
            );

            let Some(h) = hook else {
                return;
            };

            let velocity_window = cx
                .app
                .global::<crate::pointer_motion::WindowPointerMotionService>()
                .and_then(|svc| svc.velocity_window(window, *pointer_id));
            let mv = action::PointerMoveCx {
                pointer_id: *pointer_id,
                position: *position,
                position_local: position_local(cx.bounds, *position),
                position_window: cx.event_window_position,
                tick_id: cx.app.tick_id(),
                pixels_per_point,
                velocity_window,
                buttons: *buttons,
                modifiers: *modifiers,
                pointer_type: *pointer_type,
            };

            #[cfg(debug_assertions)]
            if crate::runtime_config::ui_runtime_config().debug_pointer_region_move_hook {
                eprintln!(
                    "pointer_region_move_hook: element={:?} node={:?} phase={:?} pos={:?} buttons={:?}",
                    this.element, cx.node, cx.input_ctx.dispatch_phase, position, buttons
                );
            }
            #[cfg(debug_assertions)]
            if crate::runtime_config::ui_runtime_config().debug_pointer_region_move_backtrace {
                eprintln!(
                    "pointer_region_move_hook backtrace:\n{}",
                    std::backtrace::Backtrace::force_capture()
                );
            }

            let mut action_cx = action::PointerActionCx::new(
                &mut *cx.app,
                window,
                this.element,
                None,
                Some(&mut cx.notify_requested),
                Some(&mut cx.notify_requested_location),
                cx.node,
                cx.bounds,
                cx.input_ctx.caps.ui.cursor_icons,
                cx.prevented_default_actions,
                &mut cx.requested_focus_target,
                &mut cx.requested_capture,
                &mut cx.requested_cursor,
                &mut cx.invalidations,
            );
            let handled = h(&mut action_cx, mv);

            if handled {
                cx.stop_propagation();
            }
        }
        Event::Pointer(fret_core::PointerEvent::Wheel {
            position,
            delta,
            modifiers,
            pointer_id,
            pointer_type,
            ..
        }) => {
            let hook = crate::elements::with_element_state(
                &mut *cx.app,
                window,
                this.element,
                crate::action::PointerActionHooks::default,
                |hooks| hooks.on_wheel.clone(),
            );

            let Some(h) = hook else {
                return;
            };

            let wheel = action::WheelCx {
                pointer_id: *pointer_id,
                position: *position,
                position_local: position_local(cx.bounds, *position),
                position_window: cx.event_window_position,
                tick_id: cx.app.tick_id(),
                pixels_per_point,
                delta: *delta,
                delta_window: cx.event_window_wheel_delta,
                modifiers: *modifiers,
                pointer_type: *pointer_type,
            };

            let mut action_cx = action::PointerActionCx::new(
                &mut *cx.app,
                window,
                this.element,
                None,
                Some(&mut cx.notify_requested),
                Some(&mut cx.notify_requested_location),
                cx.node,
                cx.bounds,
                cx.input_ctx.caps.ui.cursor_icons,
                cx.prevented_default_actions,
                &mut cx.requested_focus_target,
                &mut cx.requested_capture,
                &mut cx.requested_cursor,
                &mut cx.invalidations,
            );
            let handled = h(&mut action_cx, wheel);

            if handled {
                cx.stop_propagation();
            }
        }
        Event::Pointer(fret_core::PointerEvent::PinchGesture {
            position,
            delta,
            modifiers,
            pointer_type,
            pointer_id,
            ..
        }) => {
            let hook = crate::elements::with_element_state(
                &mut *cx.app,
                window,
                this.element,
                crate::action::PointerActionHooks::default,
                |hooks| hooks.on_pinch_gesture.clone(),
            );

            let Some(h) = hook else {
                return;
            };

            let pinch = action::PinchGestureCx {
                pointer_id: *pointer_id,
                position: *position,
                position_local: position_local(cx.bounds, *position),
                position_window: cx.event_window_position,
                tick_id: cx.app.tick_id(),
                pixels_per_point,
                delta: *delta,
                modifiers: *modifiers,
                pointer_type: *pointer_type,
            };

            let mut action_cx = action::PointerActionCx::new(
                &mut *cx.app,
                window,
                this.element,
                None,
                Some(&mut cx.notify_requested),
                Some(&mut cx.notify_requested_location),
                cx.node,
                cx.bounds,
                cx.input_ctx.caps.ui.cursor_icons,
                cx.prevented_default_actions,
                &mut cx.requested_focus_target,
                &mut cx.requested_capture,
                &mut cx.requested_cursor,
                &mut cx.invalidations,
            );
            let handled = h(&mut action_cx, pinch);

            if handled {
                cx.stop_propagation();
            }
        }
        Event::Pointer(fret_core::PointerEvent::Up {
            position,
            button,
            modifiers,
            is_click,
            pointer_type,
            click_count,
            pointer_id,
            ..
        }) => {
            let was_captured = cx.captured == Some(cx.node);

            let hook = crate::elements::with_element_state(
                &mut *cx.app,
                window,
                this.element,
                crate::action::PointerActionHooks::default,
                |hooks| hooks.on_pointer_up.clone(),
            );

            let up = action::PointerUpCx {
                pointer_id: *pointer_id,
                position: *position,
                position_local: position_local(cx.bounds, *position),
                position_window: cx.event_window_position,
                tick_id: cx.app.tick_id(),
                pixels_per_point,
                velocity_window: cx
                    .app
                    .global::<crate::pointer_motion::WindowPointerMotionService>()
                    .and_then(|svc| svc.velocity_window(window, *pointer_id)),
                button: *button,
                modifiers: *modifiers,
                is_click: *is_click,
                click_count: *click_count,
                pointer_type: *pointer_type,
                down_hit_pressable_target: crate::elements::with_element_state(
                    &mut *cx.app,
                    window,
                    this.element,
                    crate::element::PointerRegionState::default,
                    |state| state.last_down.and_then(|down| down.hit_pressable_target),
                ),
                down_hit_pressable_target_in_descendant_subtree:
                    crate::elements::with_element_state(
                        &mut *cx.app,
                        window,
                        this.element,
                        crate::element::PointerRegionState::default,
                        |state| {
                            state
                                .last_down
                                .is_some_and(|down| down.hit_pressable_target_in_descendant_subtree)
                        },
                    ),
                down_hit_is_text_input: crate::elements::with_element_state(
                    &mut *cx.app,
                    window,
                    this.element,
                    crate::element::PointerRegionState::default,
                    |state| state.last_down.is_some_and(|down| down.hit_is_text_input),
                ),
                down_hit_is_pressable: crate::elements::with_element_state(
                    &mut *cx.app,
                    window,
                    this.element,
                    crate::element::PointerRegionState::default,
                    |state| state.last_down.is_some_and(|down| down.hit_is_pressable),
                ),
            };

            if let Some(h) = hook {
                let mut action_cx = action::PointerActionCx::new(
                    &mut *cx.app,
                    window,
                    this.element,
                    None,
                    Some(&mut cx.notify_requested),
                    Some(&mut cx.notify_requested_location),
                    cx.node,
                    cx.bounds,
                    cx.input_ctx.caps.ui.cursor_icons,
                    cx.prevented_default_actions,
                    &mut cx.requested_focus_target,
                    &mut cx.requested_capture,
                    &mut cx.requested_cursor,
                    &mut cx.invalidations,
                );
                let handled = h(&mut action_cx, up);

                if handled {
                    cx.stop_propagation();
                }
            }

            if was_captured {
                cx.release_pointer_capture();
            }
        }
        Event::PointerCancel(e) => {
            let was_captured = cx.captured == Some(cx.node);

            let hook = crate::elements::with_element_state(
                &mut *cx.app,
                window,
                this.element,
                crate::action::PointerActionHooks::default,
                |hooks| hooks.on_pointer_cancel.clone(),
            );

            if let Some(h) = hook {
                let cancel = action::PointerCancelCx {
                    pointer_id: e.pointer_id,
                    position: e.position,
                    position_local: e.position.map(|p| position_local(cx.bounds, p)),
                    position_window: cx.event_window_position,
                    tick_id: cx.app.tick_id(),
                    pixels_per_point,
                    buttons: e.buttons,
                    modifiers: e.modifiers,
                    pointer_type: e.pointer_type,
                    reason: e.reason,
                };

                let mut action_cx = action::PointerActionCx::new(
                    &mut *cx.app,
                    window,
                    this.element,
                    None,
                    Some(&mut cx.notify_requested),
                    Some(&mut cx.notify_requested_location),
                    cx.node,
                    cx.bounds,
                    cx.input_ctx.caps.ui.cursor_icons,
                    cx.prevented_default_actions,
                    &mut cx.requested_focus_target,
                    &mut cx.requested_capture,
                    &mut cx.requested_cursor,
                    &mut cx.invalidations,
                );
                let handled = h(&mut action_cx, cancel);

                if handled {
                    cx.stop_propagation();
                }
            }

            if was_captured {
                cx.release_pointer_capture();
            }
        }
        _ => {}
    }
}
