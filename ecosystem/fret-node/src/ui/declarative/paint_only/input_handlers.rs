use std::sync::Arc;

use fret_core::MouseButton;
use fret_runtime::Model;
use fret_ui::GlobalElementId;
use fret_ui::action::{
    FocusActionCx, KeyDownCx, OnKeyDown, OnPinchGesture, OnPointerCancel, OnPointerDown,
    OnPointerMove, OnPointerUp, OnWheel, PinchGestureCx, PointerActionCx, PointerCancelCx,
    PointerDownCx, PointerMoveCx, PointerUpCx, WheelCx,
};

use crate::core::NodeId;
use crate::ui::paint_overrides::NodeGraphPaintOverridesMap;
use crate::ui::style::NodeGraphStyle;
use crate::ui::{NodeGraphEdgeTypesRef, NodeGraphSurfaceBinding};

use super::{
    DeclarativeDiagKeyAction, DeclarativeKeyboardZoomAction, DerivedGeometryCacheState, DragState,
    GridPaintCacheState, MarqueeDragState, NodeDragState, NodeGraphDeclarativeInteractionContext,
    NodeGraphDeclarativeInteractionHookRef, PendingSelectionState, PortalBoundsStore,
    PortalDebugFlags, ReconnectDragState, ReconnectDropContext, apply_pan_by_screen_delta,
    apply_zoom_about_screen_point, begin_left_pointer_down_action_cx,
    begin_pan_pointer_down_action_cx, cancel_reconnect_drag_action_cx,
    cancel_reconnect_drag_pointer_action_cx, finish_reconnect_drag_pointer_up_action_cx,
    handle_declarative_diag_key_action_cx, handle_declarative_escape_key_action_cx,
    handle_declarative_keyboard_zoom_action_cx, handle_declarative_pointer_cancel_action_cx,
    handle_declarative_pointer_up_action_cx, handle_marquee_pointer_move_action_cx,
    handle_node_drag_pointer_move_action_cx, handle_reconnect_drag_pointer_move_action_cx,
    invalidate_notify_and_redraw_pointer_action_cx, mouse_buttons_contains,
    notify_and_redraw_action_cx, read_left_pointer_down_snapshot_action_cx,
    update_hovered_node_pointer_move_action_cx, update_view_state_action_cx,
};
use fret_canvas::view::{PanZoom2D, wheel_zoom_factor};
use fret_ui::Invalidation;

type HoveredNodeModel = Model<Option<NodeId>>;
pub(super) type HoveredNodeScratch = Model<Vec<NodeId>>;

pub(super) struct KeyHandlerParams {
    pub(super) drag: Model<Option<DragState>>,
    pub(super) marquee_drag: Model<Option<MarqueeDragState>>,
    pub(super) node_drag: Model<Option<NodeDragState>>,
    pub(super) reconnect_drag: Model<Option<ReconnectDragState>>,
    pub(super) pending_selection: Model<Option<PendingSelectionState>>,
    pub(super) binding: NodeGraphSurfaceBinding,
    pub(super) portal_bounds_store: Model<PortalBoundsStore>,
    pub(super) portal_debug_flags: Model<PortalDebugFlags>,
    pub(super) diagnostics: super::NodeGraphDiagnosticsConfig,
    pub(super) diag_paint_overrides_value: Arc<NodeGraphPaintOverridesMap>,
    pub(super) diag_paint_overrides_enabled: Model<bool>,
    pub(super) interaction_hook: Option<NodeGraphDeclarativeInteractionHookRef>,
    pub(super) min_zoom: f32,
    pub(super) max_zoom: f32,
}

pub(super) struct PointerDownHandlerParams {
    pub(super) focus_target: GlobalElementId,
    pub(super) pan_button: MouseButton,
    pub(super) drag: Model<Option<DragState>>,
    pub(super) marquee_drag: Model<Option<MarqueeDragState>>,
    pub(super) node_drag: Model<Option<NodeDragState>>,
    pub(super) pending_selection: Model<Option<PendingSelectionState>>,
    pub(super) binding: NodeGraphSurfaceBinding,
    pub(super) grid_cache: Model<GridPaintCacheState>,
    pub(super) derived_cache: Model<DerivedGeometryCacheState>,
    pub(super) hovered_node: HoveredNodeModel,
    pub(super) hit_scratch: HoveredNodeScratch,
    pub(super) style_tokens: NodeGraphStyle,
    pub(super) edge_types: Option<NodeGraphEdgeTypesRef>,
}

pub(super) struct PointerMoveHandlerParams {
    pub(super) drag: Model<Option<DragState>>,
    pub(super) marquee_drag: Model<Option<MarqueeDragState>>,
    pub(super) node_drag: Model<Option<NodeDragState>>,
    pub(super) reconnect_drag: Model<Option<ReconnectDragState>>,
    pub(super) pending_selection: Model<Option<PendingSelectionState>>,
    pub(super) binding: NodeGraphSurfaceBinding,
    pub(super) grid_cache: Model<GridPaintCacheState>,
    pub(super) derived_cache: Model<DerivedGeometryCacheState>,
    pub(super) hovered_node: HoveredNodeModel,
    pub(super) hit_scratch: HoveredNodeScratch,
}

pub(super) struct PointerFinishHandlerParams {
    pub(super) pan_button: MouseButton,
    pub(super) drag: Model<Option<DragState>>,
    pub(super) marquee_drag: Model<Option<MarqueeDragState>>,
    pub(super) node_drag: Model<Option<NodeDragState>>,
    pub(super) reconnect_drag: Model<Option<ReconnectDragState>>,
    pub(super) reconnect_drop_context: ReconnectDropContext,
    pub(super) interaction_hook: Option<NodeGraphDeclarativeInteractionHookRef>,
    pub(super) pending_selection: Model<Option<PendingSelectionState>>,
    pub(super) binding: NodeGraphSurfaceBinding,
}

pub(super) struct WheelHandlerParams {
    pub(super) binding: NodeGraphSurfaceBinding,
    pub(super) grid_cache: Model<GridPaintCacheState>,
    pub(super) wheel_zoom: super::NodeGraphWheelZoomConfig,
    pub(super) min_zoom: f32,
    pub(super) max_zoom: f32,
}

pub(super) struct PinchHandlerParams {
    pub(super) binding: NodeGraphSurfaceBinding,
    pub(super) grid_cache: Model<GridPaintCacheState>,
    pub(super) pinch_zoom_speed: f32,
    pub(super) min_zoom: f32,
    pub(super) max_zoom: f32,
}

pub(super) fn build_key_down_capture_handler(params: KeyHandlerParams) -> OnKeyDown {
    Arc::new(move |action_cx: &mut FocusActionCx<'_>, key: KeyDownCx| {
        if key.repeat || key.ime_composing {
            return false;
        }

        if let Some(interaction_hook) = params.interaction_hook.as_ref() {
            let handled = {
                let mut hook = interaction_hook.borrow_mut();
                let mut ctx =
                    NodeGraphDeclarativeInteractionContext::from_focus(action_cx, &params.binding);
                hook.handle_key_down(&mut ctx, key).is_handled()
            };
            if handled {
                return true;
            }
        }

        if key.key == fret_core::KeyCode::Escape {
            let handled = handle_declarative_escape_key_action_cx(
                action_cx.as_action(),
                &params.drag,
                &params.marquee_drag,
                &params.node_drag,
                &params.pending_selection,
            ) || cancel_reconnect_drag_action_cx(
                action_cx.as_action(),
                &params.reconnect_drag,
                &params.binding,
            );
            if handled {
                action_cx.request_redraw();
            }
            return handled;
        }

        if !(key.modifiers.ctrl || key.modifiers.meta) {
            return false;
        }

        if let Some(action) =
            DeclarativeDiagKeyAction::from_key(params.diagnostics.key_actions_enabled, key.key)
        {
            let handled = handle_declarative_diag_key_action_cx(
                action_cx.as_action(),
                action,
                &params.binding,
                &params.portal_bounds_store,
                &params.portal_debug_flags,
                &params.diag_paint_overrides_value,
                &params.diag_paint_overrides_enabled,
            );
            if handled {
                action_cx.request_redraw();
            }
            return handled;
        }

        let Some(action) = DeclarativeKeyboardZoomAction::from_key(key.key) else {
            return false;
        };
        let handled = handle_declarative_keyboard_zoom_action_cx(
            action_cx.as_action(),
            action,
            &params.binding,
            params.min_zoom,
            params.max_zoom,
        );
        if handled {
            action_cx.request_redraw();
        }
        handled
    })
}

pub(super) fn build_pointer_down_handler(params: PointerDownHandlerParams) -> OnPointerDown {
    Arc::new(
        move |action_cx: &mut PointerActionCx<'_>, down: PointerDownCx| {
            if down.hit_pressable_target_in_descendant_subtree {
                return false;
            }

            action_cx.request_focus(params.focus_target);

            let bounds = action_cx.bounds();
            let _ = action_cx.update_model(&params.grid_cache, |state| {
                if state.bounds != bounds {
                    state.bounds = bounds;
                }
            });

            if down.button == params.pan_button {
                let handled = begin_pan_pointer_down_action_cx(
                    action_cx.as_action(),
                    &params.drag,
                    &params.marquee_drag,
                    &params.node_drag,
                    down,
                );
                if handled {
                    action_cx.capture_pointer();
                    notify_and_redraw_action_cx(action_cx.as_action());
                }
                return handled;
            }

            if down.button != MouseButton::Left {
                return false;
            }

            let snapshot = read_left_pointer_down_snapshot_action_cx(
                action_cx.as_action(),
                &params.binding,
                &params.derived_cache,
                &params.hit_scratch,
                &params.style_tokens,
                params.edge_types.as_deref(),
                down,
                bounds,
            );
            let outcome = begin_left_pointer_down_action_cx(
                action_cx.as_action(),
                &params.marquee_drag,
                &params.node_drag,
                &params.pending_selection,
                &params.hovered_node,
                &params.binding,
                down,
                &snapshot,
            );
            if outcome.capture_pointer() {
                action_cx.capture_pointer();
            }
            notify_and_redraw_action_cx(action_cx.as_action());
            true
        },
    )
}

pub(super) fn build_pointer_move_handler(params: PointerMoveHandlerParams) -> OnPointerMove {
    Arc::new(
        move |action_cx: &mut PointerActionCx<'_>, mv: PointerMoveCx| {
            let bounds = action_cx.bounds();
            let _ = action_cx.update_model(&params.grid_cache, |state| {
                if state.bounds != bounds {
                    state.bounds = bounds;
                }
            });

            let drag = action_cx.read_model(&params.drag, |state| *state).flatten();
            let Some(mut drag) = drag else {
                if handle_reconnect_drag_pointer_move_action_cx(
                    action_cx,
                    &params.reconnect_drag,
                    &params.binding,
                    mv,
                ) {
                    return true;
                }

                if let Some(outcome) = handle_node_drag_pointer_move_action_cx(
                    action_cx.as_action(),
                    &params.node_drag,
                    &params.pending_selection,
                    &params.hovered_node,
                    &params.binding,
                    mv,
                ) {
                    if outcome.capture_pointer {
                        action_cx.capture_pointer();
                    }
                    if outcome.needs_layout_redraw {
                        invalidate_notify_and_redraw_pointer_action_cx(
                            action_cx,
                            Invalidation::Layout,
                        );
                    }
                    return outcome.needs_layout_redraw;
                }

                if let Some(outcome) = handle_marquee_pointer_move_action_cx(
                    action_cx.as_action(),
                    &params.marquee_drag,
                    &params.hovered_node,
                    &params.binding,
                    &params.derived_cache,
                    mv,
                    bounds,
                ) {
                    match outcome {
                        super::MarqueePointerMoveOutcome::ReleaseCaptureRedrawOnly => {
                            action_cx.release_pointer_capture();
                            action_cx.request_redraw();
                        }
                        super::MarqueePointerMoveOutcome::NotifyRedraw => {
                            notify_and_redraw_action_cx(action_cx.as_action());
                        }
                    }
                    return true;
                }

                let changed = update_hovered_node_pointer_move_action_cx(
                    action_cx.as_action(),
                    &params.hovered_node,
                    &params.binding,
                    &params.derived_cache,
                    &params.hit_scratch,
                    mv,
                    bounds,
                );
                if changed {
                    invalidate_notify_and_redraw_pointer_action_cx(action_cx, Invalidation::Paint);
                }
                return changed;
            };

            if !mouse_buttons_contains(mv.buttons, drag.button) {
                return false;
            }

            let dx = mv.position.x.0 - drag.last_pos.x.0;
            let dy = mv.position.y.0 - drag.last_pos.y.0;
            if !dx.is_finite() || !dy.is_finite() {
                return false;
            }

            let updated =
                update_view_state_action_cx(action_cx.as_action(), &params.binding, |state| {
                    apply_pan_by_screen_delta(state, dx, dy);
                });
            if !updated {
                return false;
            }

            drag.last_pos = mv.position;
            let _ = action_cx.update_model(&params.drag, |state| {
                if let Some(state) = state.as_mut() {
                    *state = drag;
                }
            });

            invalidate_notify_and_redraw_pointer_action_cx(action_cx, Invalidation::Layout);
            true
        },
    )
}

pub(super) fn build_pointer_up_handler(params: PointerFinishHandlerParams) -> OnPointerUp {
    Arc::new(
        move |action_cx: &mut PointerActionCx<'_>, up: PointerUpCx| {
            if finish_reconnect_drag_pointer_up_action_cx(
                action_cx,
                &params.reconnect_drag,
                &params.binding,
                &params.reconnect_drop_context,
                params.interaction_hook.as_ref(),
                up,
            ) {
                return true;
            }

            handle_declarative_pointer_up_action_cx(
                action_cx,
                up,
                params.pan_button,
                &params.drag,
                &params.marquee_drag,
                &params.node_drag,
                &params.pending_selection,
                &params.binding,
            )
        },
    )
}

pub(super) fn build_pointer_cancel_handler(params: PointerFinishHandlerParams) -> OnPointerCancel {
    Arc::new(
        move |action_cx: &mut PointerActionCx<'_>, cancel: PointerCancelCx| {
            let reconnect_cleared = cancel_reconnect_drag_pointer_action_cx(
                action_cx,
                &params.reconnect_drag,
                &params.binding,
            );
            handle_declarative_pointer_cancel_action_cx(
                action_cx,
                cancel,
                &params.drag,
                &params.marquee_drag,
                &params.node_drag,
                &params.pending_selection,
            ) || reconnect_cleared
        },
    )
}

pub(super) fn build_wheel_handler(params: WheelHandlerParams) -> OnWheel {
    Arc::new(move |action_cx: &mut PointerActionCx<'_>, wheel: WheelCx| {
        if !(wheel.modifiers.ctrl || wheel.modifiers.meta) {
            return false;
        }

        let Some(factor) = wheel_zoom_factor(
            wheel.delta.y.0,
            params.wheel_zoom.base,
            params.wheel_zoom.step,
            params.wheel_zoom.speed,
        ) else {
            return false;
        };

        let bounds = action_cx.bounds();
        let _ = action_cx.update_model(&params.grid_cache, |state| {
            if state.bounds != bounds {
                state.bounds = bounds;
            }
        });
        let updated =
            update_view_state_action_cx(action_cx.as_action(), &params.binding, |state| {
                let zoom = PanZoom2D::sanitize_zoom(state.zoom, 1.0);
                let new_zoom = (zoom * factor).clamp(params.min_zoom, params.max_zoom);
                apply_zoom_about_screen_point(
                    state,
                    bounds,
                    wheel.position,
                    new_zoom,
                    params.min_zoom,
                    params.max_zoom,
                );
            });
        if !updated {
            return false;
        }

        invalidate_notify_and_redraw_pointer_action_cx(action_cx, Invalidation::Layout);
        true
    })
}

pub(super) fn build_pinch_handler(params: PinchHandlerParams) -> OnPinchGesture {
    Arc::new(
        move |action_cx: &mut PointerActionCx<'_>, pinch: PinchGestureCx| {
            if !pinch.delta.is_finite() {
                return false;
            }
            let delta = pinch.delta * params.pinch_zoom_speed;
            if delta.abs() <= 1.0e-9 {
                return false;
            }

            let bounds = action_cx.bounds();
            let _ = action_cx.update_model(&params.grid_cache, |state| {
                if state.bounds != bounds {
                    state.bounds = bounds;
                }
            });
            let updated =
                update_view_state_action_cx(action_cx.as_action(), &params.binding, |state| {
                    let zoom = PanZoom2D::sanitize_zoom(state.zoom, 1.0);
                    let factor = (1.0 + delta).max(1.0e-6);
                    let new_zoom = (zoom * factor).clamp(params.min_zoom, params.max_zoom);
                    apply_zoom_about_screen_point(
                        state,
                        bounds,
                        pinch.position,
                        new_zoom,
                        params.min_zoom,
                        params.max_zoom,
                    );
                });
            if !updated {
                return false;
            }

            invalidate_notify_and_redraw_pointer_action_cx(action_cx, Invalidation::Layout);
            true
        },
    )
}
