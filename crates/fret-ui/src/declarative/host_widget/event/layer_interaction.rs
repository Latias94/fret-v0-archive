use super::ElementKernelState;
use crate::declarative::frame::LayerInteractionRootProps;
use crate::declarative::prelude::*;

pub(super) fn handle_layer_interaction_root_observer(
    this: &mut ElementKernelState,
    cx: &mut crate::widget::ObserverCx<'_>,
    window: AppWindowId,
    props: LayerInteractionRootProps,
    event: &Event,
) {
    if !props.enabled {
        return;
    }

    match event {
        Event::Pointer(fret_core::PointerEvent::Down {
            button,
            modifiers,
            click_count,
            pointer_id,
            pointer_type,
            ..
        }) => {
            if let Some(binding) = cx.overlay_dismiss_handler {
                let result = binding.invoke_overlay_dismiss_in_phase(
                    &mut *cx.app,
                    cx.phase.reborrow(),
                    window,
                    this.record.element(),
                    crate::authoring::OverlayDismissReason::OutsidePress,
                    None,
                );
                // Publication needs the closing modal's source focus to restore its trigger.
                cx.prevent_default(fret_runtime::DefaultAction::ClearFocusOnOutsidePress);
                if let Err(error) = result {
                    cx.phase.reject_dispatch(error);
                }
                cx.invalidate_self(Invalidation::Paint);
                cx.request_redraw();
                return;
            }

            let hook = cx.phase.with_element_state(
                &mut *cx.app,
                window,
                this.record.element(),
                crate::action::LayerInteractionActionHooks::default,
                |hooks| hooks.on_request.clone(),
            );

            if let Some(h) = hook {
                let mut action_cx = action::ActionCx::new_in_phase(
                    &mut *cx.app,
                    cx.phase.reborrow(),
                    window,
                    this.record.element(),
                    None,
                    Some(&mut cx.notify_requested),
                    Some(&mut cx.notify_requested_location),
                );
                let mut req =
                    action::LayerInteractionRequestCx::new(LayerInteractionReason::OutsidePress {
                        pointer: Some(action::OutsidePressCx {
                            pointer_id: *pointer_id,
                            pointer_type: *pointer_type,
                            button: *button,
                            modifiers: *modifiers,
                            click_count: *click_count,
                        }),
                    });
                h(&mut action_cx, &mut req);
                if matches!(req.reason, LayerInteractionReason::OutsidePress { .. })
                    && req.default_prevented()
                {
                    cx.prevent_default(fret_runtime::DefaultAction::ClearFocusOnOutsidePress);
                }
                cx.invalidate_self(Invalidation::Paint);
                cx.request_redraw();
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
            let pixels_per_point = cx
                .app
                .global::<fret_core::WindowMetricsService>()
                .and_then(|svc| svc.scale_factor(window))
                .unwrap_or(1.0);

            let hook = cx.phase.with_element_state(
                &mut *cx.app,
                window,
                this.record.element(),
                crate::action::LayerInteractionActionHooks::default,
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
                position_local: Point::new(
                    Px(position.x.0 - cx.bounds.origin.x.0),
                    Px(position.y.0 - cx.bounds.origin.y.0),
                ),
                position_window: None,
                tick_id: cx.app.tick_id(),
                pixels_per_point,
                velocity_window,
                buttons: *buttons,
                modifiers: *modifiers,
                pointer_type: *pointer_type,
            };

            let mut action_cx = action::ActionCx::new_in_phase(
                &mut *cx.app,
                cx.phase.reborrow(),
                window,
                this.record.element(),
                None,
                Some(&mut cx.notify_requested),
                Some(&mut cx.notify_requested_location),
            );
            let handled = h(&mut action_cx, mv);

            if handled {
                cx.invalidate_self(Invalidation::Paint);
                cx.request_redraw();
            }
        }
        _ => {}
    }
}

pub(super) fn handle_layer_interaction_root(
    this: &mut ElementKernelState,
    cx: &mut EventCx<'_>,
    window: AppWindowId,
    props: LayerInteractionRootProps,
    event: &Event,
) {
    if !props.enabled {
        return;
    }

    match event {
        Event::KeyDown {
            key: fret_core::KeyCode::Escape,
            repeat: false,
            ..
        } => {
            let hook = cx.phase.with_element_state(
                &mut *cx.app,
                window,
                this.record.element(),
                crate::action::LayerInteractionActionHooks::default,
                |hooks| hooks.on_request.clone(),
            );

            if let Some(h) = hook {
                let mut action_cx = action::ActionCx::new_in_phase(
                    &mut *cx.app,
                    cx.phase.reborrow(),
                    window,
                    this.record.element(),
                    None,
                    Some(&mut cx.notify_requested),
                    Some(&mut cx.notify_requested_location),
                );
                let mut req =
                    action::LayerInteractionRequestCx::new(LayerInteractionReason::Escape);
                h(&mut action_cx, &mut req);
                cx.invalidate_self(Invalidation::Paint);
                cx.request_redraw();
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
            let pixels_per_point = cx
                .app
                .global::<fret_core::WindowMetricsService>()
                .and_then(|svc| svc.scale_factor(window))
                .unwrap_or(1.0);

            let hook = cx.phase.with_element_state(
                &mut *cx.app,
                window,
                this.record.element(),
                crate::action::LayerInteractionActionHooks::default,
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
                position_local: Point::new(
                    Px(position.x.0 - cx.bounds.origin.x.0),
                    Px(position.y.0 - cx.bounds.origin.y.0),
                ),
                position_window: None,
                tick_id: cx.app.tick_id(),
                pixels_per_point,
                velocity_window,
                buttons: *buttons,
                modifiers: *modifiers,
                pointer_type: *pointer_type,
            };

            let mut action_cx = action::ActionCx::new_in_phase(
                &mut *cx.app,
                cx.phase.reborrow(),
                window,
                this.record.element(),
                None,
                Some(&mut cx.notify_requested),
                Some(&mut cx.notify_requested_location),
            );
            let handled = h(&mut action_cx, mv);

            if handled {
                cx.invalidate_self(Invalidation::Paint);
                cx.request_redraw();
            }
        }
        _ => {}
    }
}
