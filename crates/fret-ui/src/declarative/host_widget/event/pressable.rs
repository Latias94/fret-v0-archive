use super::ElementHostWidget;
use crate::declarative::prelude::*;

fn position_local(bounds: Rect, mapped: Point) -> Point {
    Point::new(
        fret_core::Px(mapped.x.0 - bounds.origin.x.0),
        fret_core::Px(mapped.y.0 - bounds.origin.y.0),
    )
}

#[derive(Debug, Default, Clone, Copy)]
struct PressablePressTracking {
    pointer_id: Option<fret_core::PointerId>,
    down_position: Option<Point>,
    down_hit_is_text_input: bool,
    down_hit_is_pressable: bool,
    down_hit_pressable_target: Option<crate::GlobalElementId>,
    down_hit_pressable_target_in_descendant_subtree: bool,
}

pub(super) fn handle_pressable(
    this: &mut ElementHostWidget,
    cx: &mut EventCx<'_>,
    window: AppWindowId,
    props: PressableProps,
    event: &Event,
) {
    if !props.enabled {
        return;
    }

    let pixels_per_point = cx
        .app
        .global::<fret_core::WindowMetricsService>()
        .and_then(|svc| svc.scale_factor(window))
        .unwrap_or(1.0);

    match event {
        Event::Pointer(pe) => match pe {
            fret_core::PointerEvent::Move {
                pointer_id,
                position,
                buttons,
                modifiers,
                pointer_type,
            } => {
                cx.set_cursor_icon(CursorIcon::Pointer);

                // If we captured the pointer on down but never receive a matching pointer-up,
                // a subsequent move can report no pressed buttons while this pressable remains
                // globally pressed. Clear pressed + capture to avoid stuck Active visuals.
                if cx.captured == Some(cx.node)
                    && !buttons.left
                    && crate::elements::is_pressed_pressable(&mut *cx.app, window, this.element)
                {
                    cx.release_pointer_capture();
                    if let Some(prev_node) =
                        crate::elements::set_pressed_pressable(&mut *cx.app, window, None)
                    {
                        cx.invalidate(prev_node, Invalidation::Paint);
                    }
                    cx.invalidate_self(Invalidation::Paint);
                    cx.request_redraw();
                }

                let hook = crate::elements::with_element_state(
                    &mut *cx.app,
                    window,
                    this.element,
                    crate::action::PressableActionHooks::default,
                    |hooks| hooks.on_pointer_move.clone(),
                );

                if let Some(h) = hook {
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

                    let mut action_cx = action::PointerActionCx::new(
                        &mut *cx.app,
                        window,
                        this.element,
                        props.a11y.test_id.clone(),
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
                    if h(&mut action_cx, mv) {
                        cx.stop_propagation();
                    }
                }
            }
            fret_core::PointerEvent::Down {
                position,
                button,
                modifiers,
                pointer_type,
                click_count,
                pointer_id,
                ..
            } => {
                let hook = crate::elements::with_element_state(
                    &mut *cx.app,
                    window,
                    this.element,
                    crate::action::PressableActionHooks::default,
                    |hooks| hooks.on_pointer_down.clone(),
                );

                if let Some(h) = hook {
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

                    let mut action_cx = action::PointerActionCx::new(
                        &mut *cx.app,
                        window,
                        this.element,
                        props.a11y.test_id.clone(),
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

                    match h(&mut action_cx, down) {
                        action::PressablePointerDownResult::Continue => {}
                        action::PressablePointerDownResult::SkipDefault => {
                            return;
                        }
                        action::PressablePointerDownResult::SkipDefaultAndStopPropagation => {
                            cx.stop_propagation();
                            return;
                        }
                    }
                }

                if *button != MouseButton::Left {
                    return;
                }
                // Defer focus until pointer-up activation:
                // focusing on pointer-down can trigger scroll-to-focus policies that move content
                // under a stationary cursor, causing the subsequent pointer-up to miss and cancel
                // activation.
                cx.prevent_default(fret_runtime::DefaultAction::FocusOnPointerDown);
                cx.capture_pointer(cx.node);
                if let Some(prev_node) = crate::elements::set_pressed_pressable_with_node(
                    &mut *cx.app,
                    window,
                    Some((this.element, cx.node)),
                ) {
                    cx.invalidate(prev_node, Invalidation::Paint);
                }
                crate::elements::with_element_state(
                    &mut *cx.app,
                    window,
                    this.element,
                    PressablePressTracking::default,
                    |st| {
                        st.pointer_id = Some(*pointer_id);
                        st.down_position = Some(*position);
                        st.down_hit_is_text_input = cx.pointer_hit_is_text_input;
                        st.down_hit_is_pressable = cx.pointer_hit_is_pressable;
                        st.down_hit_pressable_target = cx.pointer_hit_pressable_target;
                        st.down_hit_pressable_target_in_descendant_subtree =
                            cx.pointer_hit_pressable_target_in_descendant_subtree;
                    },
                );
                cx.invalidate_self(Invalidation::Paint);
                cx.request_redraw();
                cx.stop_propagation();
            }
            fret_core::PointerEvent::Up {
                pointer_id,
                position,
                button,
                modifiers,
                is_click,
                click_count,
                pointer_type,
            } => {
                let hook = crate::elements::with_element_state(
                    &mut *cx.app,
                    window,
                    this.element,
                    crate::action::PressableActionHooks::default,
                    |hooks| hooks.on_pointer_up.clone(),
                );

                let (
                    down_pointer_id,
                    down_position,
                    down_hit_is_text_input,
                    down_hit_is_pressable,
                    down_hit_pressable_target,
                    down_hit_pressable_target_in_descendant_subtree,
                ) = crate::elements::with_element_state(
                    &mut *cx.app,
                    window,
                    this.element,
                    PressablePressTracking::default,
                    |st| {
                        let out = (
                            st.pointer_id,
                            st.down_position,
                            st.down_hit_is_text_input,
                            st.down_hit_is_pressable,
                            st.down_hit_pressable_target,
                            st.down_hit_pressable_target_in_descendant_subtree,
                        );
                        st.pointer_id = None;
                        st.down_position = None;
                        st.down_hit_is_text_input = false;
                        st.down_hit_is_pressable = false;
                        st.down_hit_pressable_target = None;
                        st.down_hit_pressable_target_in_descendant_subtree = false;
                        out
                    },
                );

                let mut skip_activate = false;
                if let Some(h) = hook.clone() {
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
                        down_hit_pressable_target,
                        down_hit_pressable_target_in_descendant_subtree,
                        down_hit_is_text_input,
                        down_hit_is_pressable,
                    };

                    let mut action_cx = action::PointerActionCx::new(
                        &mut *cx.app,
                        window,
                        this.element,
                        props.a11y.test_id.clone(),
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

                    skip_activate = matches!(
                        h(&mut action_cx, up),
                        action::PressablePointerUpResult::SkipActivate
                    );
                }

                if *button != MouseButton::Left {
                    if hook.is_some() {
                        cx.request_redraw();
                    }
                    return;
                }

                let pressed =
                    crate::elements::is_pressed_pressable(&mut *cx.app, window, this.element);

                cx.release_pointer_capture();
                if let Some(prev_node) =
                    crate::elements::set_pressed_pressable(&mut *cx.app, window, None)
                {
                    cx.invalidate(prev_node, Invalidation::Paint);
                }
                cx.invalidate_self(Invalidation::Paint);
                cx.request_redraw();

                // Activate based on the pointer-up position, not the cached hovered state. This
                // keeps click-through outside-press dismissal semantics (ADR 0069) robust even
                // when overlay policies update hover state in an observer pass.
                //
                // If the pointer did not move between down/up, treat the interaction as "hovered"
                // even if the node moved (e.g. scroll-to-focus policies).
                let moved = if down_pointer_id == Some(*pointer_id)
                    && let Some(prev) = down_position
                {
                    let dx = position.x.0 - prev.x.0;
                    let dy = position.y.0 - prev.y.0;
                    (dx * dx + dy * dy).sqrt()
                } else {
                    f32::INFINITY
                };
                let hovered = cx.bounds.contains(*position) || moved <= 2.0;

                let is_touch = *pointer_type == fret_core::PointerType::Touch;
                if pressed && hovered && (!is_touch || *is_click) && !down_hit_is_text_input {
                    // Pointer interactions should move focus to the pressable even when
                    // activation is handled by component-owned pointer hooks. When the press
                    // started inside a text-input descendant, keep focus on that descendant so
                    // text input / IME routing is not stolen by an ancestor pressable.
                    //
                    // Note: `PressableProps.focusable` models the Tab-order "focus traversal stop"
                    // (Radix roving-focus `tabIndex=0` vs `-1`), not whether pointer clicks can
                    // focus the node.
                    cx.request_focus(cx.node);
                }
                if pressed && hovered && (!is_touch || *is_click) && !skip_activate {
                    let (hook, focus_hook) = crate::elements::with_element_state(
                        &mut *cx.app,
                        window,
                        this.element,
                        crate::action::PressableActionHooks::default,
                        |hooks| (hooks.on_activate.clone(), hooks.on_activate_focus.clone()),
                    );

                    if let Some(h) = hook {
                        let mut action_cx = action::ActionCx::new(
                            &mut *cx.app,
                            window,
                            this.element,
                            props.a11y.test_id.clone(),
                            Some(&mut cx.notify_requested),
                            Some(&mut cx.notify_requested_location),
                        );
                        h(&mut action_cx, ActivateReason::Pointer);
                    }
                    if let Some(h) = focus_hook {
                        let mut action_cx = action::FocusActionCx::new(
                            &mut *cx.app,
                            window,
                            this.element,
                            props.a11y.test_id.clone(),
                            Some(&mut cx.notify_requested),
                            Some(&mut cx.notify_requested_location),
                            &mut cx.requested_focus_target,
                            Some(&mut cx.requested_focus),
                        );
                        h(&mut action_cx, ActivateReason::Pointer);
                    }
                }
                cx.release_pointer_capture();
                cx.invalidate_self(Invalidation::Paint);
                cx.request_redraw();
                cx.stop_propagation();
            }
            _ => {}
        },
        Event::PointerCancel(_) => {
            if !crate::elements::is_pressed_pressable(&mut *cx.app, window, this.element) {
                return;
            }
            crate::elements::with_element_state(
                &mut *cx.app,
                window,
                this.element,
                PressablePressTracking::default,
                |st| {
                    st.pointer_id = None;
                    st.down_position = None;
                    st.down_hit_is_text_input = false;
                    st.down_hit_is_pressable = false;
                    st.down_hit_pressable_target = None;
                    st.down_hit_pressable_target_in_descendant_subtree = false;
                },
            );
            if cx.captured == Some(cx.node) {
                cx.release_pointer_capture();
            }
            if let Some(prev_node) =
                crate::elements::set_pressed_pressable(&mut *cx.app, window, None)
            {
                cx.invalidate(prev_node, Invalidation::Paint);
            }
            cx.invalidate_self(Invalidation::Paint);
            cx.request_redraw();
        }
        Event::KeyDown { key, repeat, .. } => {
            if *repeat {
                return;
            }
            if cx.focus != Some(cx.node) {
                return;
            }
            if !props.key_activation.allows(*key) {
                return;
            }
            if let Some(prev_node) = crate::elements::set_pressed_pressable_with_node(
                &mut *cx.app,
                window,
                Some((this.element, cx.node)),
            ) {
                cx.invalidate(prev_node, Invalidation::Paint);
            }
            cx.invalidate_self(Invalidation::Paint);
            cx.request_redraw();
            cx.stop_propagation();
        }
        Event::KeyUp { key, .. } => {
            if cx.focus != Some(cx.node) {
                return;
            }
            if !props.key_activation.allows(*key) {
                return;
            }
            let pressed = crate::elements::is_pressed_pressable(&mut *cx.app, window, this.element);
            if !pressed {
                return;
            }
            if let Some(prev_node) =
                crate::elements::set_pressed_pressable(&mut *cx.app, window, None)
            {
                cx.invalidate(prev_node, Invalidation::Paint);
            }
            cx.invalidate_self(Invalidation::Paint);
            cx.request_redraw();
            let (hook, focus_hook) = crate::elements::with_element_state(
                &mut *cx.app,
                window,
                this.element,
                crate::action::PressableActionHooks::default,
                |hooks| (hooks.on_activate.clone(), hooks.on_activate_focus.clone()),
            );

            if let Some(h) = hook {
                let mut action_cx = action::ActionCx::new(
                    &mut *cx.app,
                    window,
                    this.element,
                    props.a11y.test_id.clone(),
                    Some(&mut cx.notify_requested),
                    Some(&mut cx.notify_requested_location),
                );
                h(&mut action_cx, ActivateReason::Keyboard);
            }
            if let Some(h) = focus_hook {
                let mut action_cx = action::FocusActionCx::new(
                    &mut *cx.app,
                    window,
                    this.element,
                    props.a11y.test_id.clone(),
                    Some(&mut cx.notify_requested),
                    Some(&mut cx.notify_requested_location),
                    &mut cx.requested_focus_target,
                    Some(&mut cx.requested_focus),
                );
                h(&mut action_cx, ActivateReason::Keyboard);
            }
            cx.invalidate_self(Invalidation::Paint);
            cx.request_redraw();
            cx.stop_propagation();
        }
        Event::ClipboardWriteCompleted { token, outcome } => {
            let hook = crate::elements::with_element_state(
                &mut *cx.app,
                window,
                this.element,
                crate::action::PressableActionHooks::default,
                |hooks| hooks.on_clipboard_write_completed.clone(),
            );

            let Some(hook) = hook else {
                return;
            };

            let mut action_cx = action::ActionCx::new(
                &mut *cx.app,
                window,
                this.element,
                props.a11y.test_id.clone(),
                Some(&mut cx.notify_requested),
                Some(&mut cx.notify_requested_location),
            );
            if hook(&mut action_cx, *token, outcome) {
                cx.stop_propagation();
            }
        }
        _ => {}
    };
}
