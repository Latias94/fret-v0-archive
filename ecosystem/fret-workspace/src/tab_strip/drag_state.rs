use std::sync::Arc;

use fret_core::{Point, PointerId, Rect};
use fret_runtime::TickId;

use crate::tab_drag::WorkspaceTabHitRect;

use super::kernel::WorkspaceTabStripDropTarget;

#[derive(Debug, Clone)]
pub(super) struct WorkspaceTabStripClosePress {
    pub(super) pointer_id: PointerId,
    pub(super) start_position: Point,
    pub(super) start_position_window: Option<Point>,
    pub(super) close_command: fret_runtime::CommandId,
    pub(super) pane_activate_cmd: Option<fret_runtime::CommandId>,
}

#[derive(Debug, Default, Clone)]
pub(super) struct WorkspaceTabStripDragState {
    pub(super) pointer: Option<PointerId>,
    pub(super) start_tick: TickId,
    pub(super) start_position: Point,
    pub(super) start_position_window: Option<Point>,
    pub(super) dragged_tab: Option<Arc<str>>,
    pub(super) dragging: bool,
    pub(super) drop_target: WorkspaceTabStripDropTarget,
    pub(super) close_press: Option<WorkspaceTabStripClosePress>,
    pub(super) tab_rects: Vec<WorkspaceTabHitRect>,
    pub(super) pinned_boundary_rect: Option<Rect>,
    pub(super) end_drop_target_rect: Option<Rect>,
    pub(super) scroll_viewport_rect: Option<Rect>,
    pub(super) overflow_control_rect: Option<Rect>,
    pub(super) scroll_left_control_rect: Option<Rect>,
    pub(super) scroll_right_control_rect: Option<Rect>,
}

#[derive(Debug, Clone)]
pub(super) struct WorkspaceTabStripDragSnapshot {
    pub(super) start_tick: TickId,
    pub(super) start_position: Point,
    pub(super) start_position_window: Option<Point>,
    pub(super) dragging: bool,
    pub(super) dragged_tab: Option<Arc<str>>,
    pub(super) tab_rects: Vec<WorkspaceTabHitRect>,
    pub(super) pinned_boundary_rect: Option<Rect>,
    pub(super) end_drop_target_rect: Option<Rect>,
    pub(super) scroll_viewport_rect: Option<Rect>,
    pub(super) overflow_control_rect: Option<Rect>,
    pub(super) scroll_left_control_rect: Option<Rect>,
    pub(super) scroll_right_control_rect: Option<Rect>,
}

pub(super) fn read_drag_snapshot_for_pointer(
    state: &WorkspaceTabStripDragState,
    pointer_id: PointerId,
) -> Option<WorkspaceTabStripDragSnapshot> {
    (state.pointer == Some(pointer_id)).then(|| WorkspaceTabStripDragSnapshot {
        start_tick: state.start_tick,
        start_position: state.start_position,
        start_position_window: state.start_position_window,
        dragging: state.dragging,
        dragged_tab: state.dragged_tab.clone(),
        tab_rects: state.tab_rects.clone(),
        pinned_boundary_rect: state.pinned_boundary_rect,
        end_drop_target_rect: state.end_drop_target_rect,
        scroll_viewport_rect: state.scroll_viewport_rect,
        overflow_control_rect: state.overflow_control_rect,
        scroll_left_control_rect: state.scroll_left_control_rect,
        scroll_right_control_rect: state.scroll_right_control_rect,
    })
}
