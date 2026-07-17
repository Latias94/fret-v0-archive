use super::surface_support::read_authoritative_interaction_config_action_cx;
use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct NodeDragPointerMoveOutcome {
    pub(super) capture_pointer: bool,
    pub(super) needs_layout_redraw: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MarqueePointerMoveOutcome {
    ReleaseCaptureRedrawOnly,
    NotifyRedraw,
}

pub(super) fn handle_node_drag_pointer_move_action_cx(
    host: &mut fret_ui::action::ActionCx<'_>,
    node_drag: &Model<Option<NodeDragState>>,
    pending_selection: &Model<Option<PendingSelectionState>>,
    hovered: &Model<Option<crate::core::NodeId>>,
    binding: &NodeGraphSurfaceBinding,
    mv: fret_ui::action::PointerMoveCx,
) -> Option<NodeDragPointerMoveOutcome> {
    let node_drag_value = host
        .read_model(node_drag, |state| state.clone())
        .flatten()?;

    if !mouse_buttons_contains(mv.buttons, MouseButton::Left) {
        return Some(NodeDragPointerMoveOutcome {
            capture_pointer: false,
            needs_layout_redraw: false,
        });
    }

    if node_drag_value.is_canceled() {
        let _ = host.update_model(hovered, |state| *state = None);
        return Some(NodeDragPointerMoveOutcome {
            capture_pointer: false,
            needs_layout_redraw: false,
        });
    }

    let interaction = read_authoritative_interaction_config_action_cx(host, binding, Clone::clone)
        .unwrap_or_default();
    let should_activate = pointer_crossed_threshold(
        node_drag_value.start_screen,
        mv.position,
        interaction.node_drag_threshold,
    );
    let capture_pointer = should_activate && node_drag_value.is_armed();

    if capture_pointer {
        let pending_selection_value = host
            .read_model(pending_selection, |state| state.clone())
            .flatten();
        if let Some(pending_selection_value) = pending_selection_value.as_ref() {
            let _ = commit_pending_selection_action_cx(host, binding, pending_selection_value);
            let _ = host.update_model(pending_selection, |state| *state = None);
        }
    }

    let mut needs_layout_redraw = false;
    let _ = host.update_model(node_drag, |state| {
        if let Some(state) = state.as_mut() {
            if should_activate && state.activate(mv.position) {
                needs_layout_redraw = true;
            }
            if state.update_active_position(mv.position) {
                needs_layout_redraw = true;
            }
        }
    });
    let _ = host.update_model(hovered, |state| *state = None);

    Some(NodeDragPointerMoveOutcome {
        capture_pointer,
        needs_layout_redraw,
    })
}

pub(super) fn handle_marquee_pointer_move_action_cx(
    host: &mut fret_ui::action::ActionCx<'_>,
    marquee: &Model<Option<MarqueeDragState>>,
    hovered: &Model<Option<crate::core::NodeId>>,
    binding: &NodeGraphSurfaceBinding,
    derived_cache: &Model<DerivedGeometryCacheState>,
    mv: fret_ui::action::PointerMoveCx,
    bounds: Rect,
) -> Option<MarqueePointerMoveOutcome> {
    let marquee_value = host.read_model(marquee, |state| state.clone()).flatten()?;
    let interaction = read_authoritative_interaction_config_action_cx(host, binding, Clone::clone)
        .unwrap_or_default();
    let view =
        read_authoritative_view_state_action_cx(host, binding, view_from_state).unwrap_or_default();

    if !interaction.elements_selectable {
        let _ = host.update_model(marquee, |state| *state = None);
        return Some(MarqueePointerMoveOutcome::ReleaseCaptureRedrawOnly);
    }

    let should_activate = pointer_crossed_threshold(
        marquee_value.start_screen,
        mv.position,
        interaction.node_click_distance,
    );
    let active_now = marquee_value.active || should_activate;

    let _ = host.update_model(marquee, |state| {
        if let Some(state) = state.as_mut() {
            if should_activate {
                state.active = true;
            }
            if state.active {
                state.current_screen = mv.position;
            }
        }
    });

    if active_now {
        let (geom, index) = host
            .read_model(derived_cache, |state| {
                (state.geom.clone(), state.index.clone())
            })
            .unwrap_or((None, None));

        if let (Some(geom), Some(index)) = (geom.as_deref(), index.as_deref()) {
            let start_canvas = view.screen_to_canvas(bounds, marquee_value.start_screen);
            let cur_canvas = view.screen_to_canvas(bounds, mv.position);
            let rect_canvas = rect_from_points(start_canvas, cur_canvas);
            let preview_selected_nodes = build_marquee_preview_selected_nodes(
                &marquee_value,
                rect_canvas,
                interaction.selection_mode,
                geom,
                index,
            );
            let _ = host.update_model(marquee, |state| {
                if let Some(state) = state.as_mut() {
                    state.preview_selected_nodes = preview_selected_nodes.clone();
                }
            });
        }
    }

    let _ = host.update_model(hovered, |state| *state = None);
    Some(MarqueePointerMoveOutcome::NotifyRedraw)
}

pub(super) fn update_hovered_node_pointer_move_action_cx(
    host: &mut fret_ui::action::ActionCx<'_>,
    hovered: &Model<Option<crate::core::NodeId>>,
    binding: &NodeGraphSurfaceBinding,
    derived_cache: &Model<DerivedGeometryCacheState>,
    hit_scratch: &Model<Vec<crate::core::NodeId>>,
    mv: fret_ui::action::PointerMoveCx,
    bounds: Rect,
) -> bool {
    let node_click_distance_screen_px = interaction_node_click_distance(host, binding);
    let view =
        read_authoritative_view_state_action_cx(host, binding, view_from_state).unwrap_or_default();

    let (geom, index) = host
        .read_model(derived_cache, |state| {
            (state.geom.clone(), state.index.clone())
        })
        .unwrap_or((None, None));

    let hit = if let (Some(geom), Some(index)) = (geom.as_deref(), index.as_deref()) {
        host.update_model(hit_scratch, |scratch| {
            hit_test_node_at_point(
                view,
                bounds,
                node_click_distance_screen_px,
                geom,
                index,
                mv.position,
                scratch,
            )
        })
        .flatten()
    } else {
        None
    };

    host.update_model(hovered, |state| {
        if *state == hit {
            false
        } else {
            *state = hit;
            true
        }
    })
    .unwrap_or(false)
}

fn interaction_node_click_distance(
    host: &mut fret_ui::action::ActionCx<'_>,
    binding: &NodeGraphSurfaceBinding,
) -> f32 {
    read_authoritative_interaction_config_action_cx(host, binding, |state| {
        state.node_click_distance
    })
    .unwrap_or(6.0)
}
