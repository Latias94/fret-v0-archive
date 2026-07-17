use super::ElementHostWidget;
use crate::declarative::frame::LayerInteractionRootProps;
use crate::declarative::prelude::*;

pub(super) fn handle_layer_interaction_root_observer(
    this: &mut ElementHostWidget,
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
            let hook = crate::elements::with_element_state(
                &mut *cx.app,
                window,
                this.element,
                crate::action::LayerInteractionActionHooks::default,
                |hooks| hooks.on_request.clone(),
            );

            if let Some(h) = hook {
                let mut action_cx = action::ActionCx::new(
                    &mut *cx.app,
                    window,
                    this.element,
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
                let tick_id = cx.app.tick_id();
                let reason = req.reason;
                let default_prevented = req.default_prevented();
                crate::elements::with_element_state(
                    &mut *cx.app,
                    window,
                    this.element,
                    crate::action::LayerInteractionLastRequest::default,
                    |st| {
                        st.tick_id = tick_id;
                        st.reason = Some(reason);
                        st.default_prevented = default_prevented;
                    },
                );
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

            let hook = crate::elements::with_element_state(
                &mut *cx.app,
                window,
                this.element,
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

            let mut action_cx = action::ActionCx::new(
                &mut *cx.app,
                window,
                this.element,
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
    this: &mut ElementHostWidget,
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
            let hook = crate::elements::with_element_state(
                &mut *cx.app,
                window,
                this.element,
                crate::action::LayerInteractionActionHooks::default,
                |hooks| hooks.on_request.clone(),
            );

            if let Some(h) = hook {
                let mut action_cx = action::ActionCx::new(
                    &mut *cx.app,
                    window,
                    this.element,
                    None,
                    Some(&mut cx.notify_requested),
                    Some(&mut cx.notify_requested_location),
                );
                let mut req =
                    action::LayerInteractionRequestCx::new(LayerInteractionReason::Escape);
                h(&mut action_cx, &mut req);
                let tick_id = cx.app.tick_id();
                let reason = req.reason;
                let default_prevented = req.default_prevented();
                crate::elements::with_element_state(
                    &mut *cx.app,
                    window,
                    this.element,
                    crate::action::LayerInteractionLastRequest::default,
                    |st| {
                        st.tick_id = tick_id;
                        st.reason = Some(reason);
                        st.default_prevented = default_prevented;
                    },
                );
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

            let hook = crate::elements::with_element_state(
                &mut *cx.app,
                window,
                this.element,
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

            let mut action_cx = action::ActionCx::new(
                &mut *cx.app,
                window,
                this.element,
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
