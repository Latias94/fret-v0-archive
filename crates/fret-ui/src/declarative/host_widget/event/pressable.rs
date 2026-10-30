use super::ElementKernelState;
use crate::authoring::ActivateOutcome;
use crate::declarative::prelude::*;

fn position_local(bounds: Rect, mapped: Point) -> Point {
    Point::new(
        fret_core::Px(mapped.x.0 - bounds.origin.x.0),
        fret_core::Px(mapped.y.0 - bounds.origin.y.0),
    )
}

fn invoke_pressable_activation(
    this: &ElementKernelState,
    cx: &mut EventCx<'_>,
    window: AppWindowId,
    props: &PressableProps,
    reason: ActivateReason,
    activation_handler: Option<crate::authoring::UiHandlerBinding>,
) {
    let element = this.record.element();
    if let Some(binding) = activation_handler {
        let context_outcome = if cx.requested_focus == Some(cx.node) {
            cx.requested_focus = None;
            ActivateOutcome::none().focus_self()
        } else {
            ActivateOutcome::none()
        };
        let result = binding.invoke_activate_in_phase(
            &mut *cx.app,
            cx.phase.reborrow(),
            window,
            element,
            reason,
            context_outcome,
            &mut cx.requested_focus_target,
        );
        if let Err(error) = result {
            cx.phase.reject_dispatch(error);
            cx.stop_propagation();
        }
        return;
    }

    let (hook, focus_hook) = cx
        .phase
        .try_with_element_state::<crate::action::PressableActionHooks, _>(
            &mut *cx.app,
            window,
            element,
            |hooks| (hooks.on_activate.clone(), hooks.on_activate_focus.clone()),
        )
        .unwrap_or((None, None));

    if let Some(hook) = hook {
        let mut action_cx = action::ActionCx::new_in_phase(
            &mut *cx.app,
            cx.phase.reborrow(),
            window,
            element,
            props.a11y.test_id.clone(),
            Some(&mut cx.notify_requested),
            Some(&mut cx.notify_requested_location),
        );
        hook(&mut action_cx, reason);
    }
    if let Some(hook) = focus_hook {
        let mut action_cx = action::FocusActionCx::new_in_phase(
            &mut *cx.app,
            cx.phase.reborrow(),
            window,
            element,
            props.a11y.test_id.clone(),
            Some(&mut cx.notify_requested),
            Some(&mut cx.notify_requested_location),
            &mut cx.requested_focus_target,
            Some(&mut cx.requested_focus),
        );
        hook(&mut action_cx, reason);
    }
}

pub(super) fn handle_pressable(
    this: &mut ElementKernelState,
    cx: &mut EventCx<'_>,
    window: AppWindowId,
    props: PressableProps,
    event: &Event,
    activation_handler: Option<crate::authoring::UiHandlerBinding>,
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
                    && crate::elements::is_pressed_pressable_in_phase(
                        &mut cx.phase,
                        &mut *cx.app,
                        window,
                        this.record.element(),
                    )
                {
                    let _ = cx.take_pointer_down(*pointer_id, MouseButton::Left);
                    cx.release_pointer_capture();
                    if let Some(prev_node) = crate::elements::set_pressed_pressable_in_phase(
                        &mut cx.phase,
                        &mut *cx.app,
                        window,
                        None,
                    ) {
                        cx.invalidate(prev_node, Invalidation::Paint);
                    }
                    cx.invalidate_self(Invalidation::Paint);
                    cx.request_redraw();
                }

                let hook = cx
                    .phase
                    .try_with_element_state::<crate::action::PressableActionHooks, _>(
                        &mut *cx.app,
                        window,
                        this.record.element(),
                        |hooks| hooks.on_pointer_move.clone(),
                    )
                    .flatten();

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

                    let mut action_cx = action::PointerActionCx::new_in_phase(
                        &mut *cx.app,
                        cx.phase.reborrow(),
                        window,
                        this.record.element(),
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
                let hook = cx
                    .phase
                    .try_with_element_state::<crate::action::PressableActionHooks, _>(
                        &mut *cx.app,
                        window,
                        this.record.element(),
                        |hooks| hooks.on_pointer_down.clone(),
                    )
                    .flatten();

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

                if let Some(h) = hook {
                    let mut action_cx = action::PointerActionCx::new_in_phase(
                        &mut *cx.app,
                        cx.phase.reborrow(),
                        window,
                        this.record.element(),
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
                if let Some(prev_node) = crate::elements::set_pressed_pressable_with_node_in_phase(
                    &mut cx.phase,
                    &mut *cx.app,
                    window,
                    Some((this.record.element(), cx.node)),
                ) {
                    cx.invalidate(prev_node, Invalidation::Paint);
                }
                cx.record_pointer_down(down);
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
                let hook = cx
                    .phase
                    .try_with_element_state::<crate::action::PressableActionHooks, _>(
                        &mut *cx.app,
                        window,
                        this.record.element(),
                        |hooks| hooks.on_pointer_up.clone(),
                    )
                    .flatten();

                let down = cx.take_pointer_down(*pointer_id, *button);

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
                        down_hit_pressable_target: down.and_then(|down| down.hit_pressable_target),
                        down_hit_pressable_target_in_descendant_subtree: down
                            .is_some_and(|down| down.hit_pressable_target_in_descendant_subtree),
                        down_hit_is_text_input: down.is_some_and(|down| down.hit_is_text_input),
                        down_hit_is_pressable: down.is_some_and(|down| down.hit_is_pressable),
                    };

                    let mut action_cx = action::PointerActionCx::new_in_phase(
                        &mut *cx.app,
                        cx.phase.reborrow(),
                        window,
                        this.record.element(),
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

                let pressed = crate::elements::is_pressed_pressable_in_phase(
                    &mut cx.phase,
                    &mut *cx.app,
                    window,
                    this.record.element(),
                );

                cx.release_pointer_capture();
                if let Some(prev_node) = crate::elements::set_pressed_pressable_in_phase(
                    &mut cx.phase,
                    &mut *cx.app,
                    window,
                    None,
                ) {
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
                let moved = if let Some(prev) = down.map(|down| down.position) {
                    let dx = position.x.0 - prev.x.0;
                    let dy = position.y.0 - prev.y.0;
                    (dx * dx + dy * dy).sqrt()
                } else {
                    f32::INFINITY
                };
                let hovered = cx.bounds.contains(*position) || moved <= 2.0;

                let is_touch = *pointer_type == fret_core::PointerType::Touch;
                if pressed
                    && hovered
                    && (!is_touch || *is_click)
                    && !down.is_some_and(|down| down.hit_is_text_input)
                {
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
                    invoke_pressable_activation(
                        this,
                        cx,
                        window,
                        &props,
                        ActivateReason::Pointer,
                        activation_handler,
                    );
                }
                cx.release_pointer_capture();
                cx.invalidate_self(Invalidation::Paint);
                cx.request_redraw();
                cx.stop_propagation();
            }
            _ => {}
        },
        Event::PointerCancel(_) => {
            if !crate::elements::is_pressed_pressable_in_phase(
                &mut cx.phase,
                &mut *cx.app,
                window,
                this.record.element(),
            ) {
                return;
            }
            if cx.captured == Some(cx.node) {
                cx.release_pointer_capture();
            }
            if let Some(prev_node) = crate::elements::set_pressed_pressable_in_phase(
                &mut cx.phase,
                &mut *cx.app,
                window,
                None,
            ) {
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
            if let Some(prev_node) = crate::elements::set_pressed_pressable_with_node_in_phase(
                &mut cx.phase,
                &mut *cx.app,
                window,
                Some((this.record.element(), cx.node)),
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
            let pressed = crate::elements::is_pressed_pressable_in_phase(
                &mut cx.phase,
                &mut *cx.app,
                window,
                this.record.element(),
            );
            if !pressed {
                return;
            }
            if let Some(prev_node) = crate::elements::set_pressed_pressable_in_phase(
                &mut cx.phase,
                &mut *cx.app,
                window,
                None,
            ) {
                cx.invalidate(prev_node, Invalidation::Paint);
            }
            cx.invalidate_self(Invalidation::Paint);
            cx.request_redraw();
            invoke_pressable_activation(
                this,
                cx,
                window,
                &props,
                ActivateReason::Keyboard,
                activation_handler,
            );
            cx.invalidate_self(Invalidation::Paint);
            cx.request_redraw();
            cx.stop_propagation();
        }
        Event::ClipboardWriteCompleted { token, outcome } => {
            let hook = cx
                .phase
                .try_with_element_state::<crate::action::PressableActionHooks, _>(
                    &mut *cx.app,
                    window,
                    this.record.element(),
                    |hooks| hooks.on_clipboard_write_completed.clone(),
                )
                .flatten();

            let Some(hook) = hook else {
                return;
            };

            let mut action_cx = action::ActionCx::new_in_phase(
                &mut *cx.app,
                cx.phase.reborrow(),
                window,
                this.record.element(),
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
