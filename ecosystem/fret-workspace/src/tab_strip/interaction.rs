use std::sync::Arc;

use fret_core::{Modifiers, MouseButton};
use fret_runtime::{CommandId, Model};
use fret_ui::action::{
    ActivateReason, OnPressablePointerDown, OnPressablePointerUp, PointerActionCx,
    PressablePointerDownResult, PressablePointerUpResult,
};

use fret_ui_kit::dnd as ui_dnd;
use fret_ui_kit::headless::tab_strip_arbitration;

use crate::tab_drag::DRAG_KIND_WORKSPACE_TAB;

use super::consts::{TAB_CHROME_PAD_RIGHT, TAB_CLOSE_CLICK_SLOP, TAB_CLOSE_SIZE};
use super::drag_state::WorkspaceTabStripClosePress;
use super::drag_state::WorkspaceTabStripDragState;
use super::intent::{WorkspaceTabStripIntent, dispatch_intent};
use super::kernel::WorkspaceTabStripDropTarget;

pub(super) fn tab_pointer_down_handler(
    drag_model: Model<WorkspaceTabStripDragState>,
    tab_id: Arc<str>,
    tab_activate_command: CommandId,
    pane_activate_cmd: Option<CommandId>,
    tab_close_command: Option<CommandId>,
    close_visible: bool,
    dnd: ui_dnd::DndServiceModel,
    dnd_scope: ui_dnd::DndScopeId,
) -> OnPressablePointerDown {
    Arc::new(move |action_cx: &mut PointerActionCx<'_>, down| {
        action_cx.prevent_focus_on_pointer_down();

        if down.button == MouseButton::Left
            && down.modifiers == Modifiers::default()
            && close_visible
            && let Some(tab_close_command) = tab_close_command.clone()
            && tab_strip_arbitration::tab_close_hit_test(
                action_cx.bounds(),
                down.position,
                TAB_CLOSE_SIZE,
                TAB_CHROME_PAD_RIGHT,
            )
        {
            action_cx.capture_pointer();
            let close_command = tab_close_command.clone();
            let _ = action_cx.update_model(&drag_model, |st| {
                st.pointer = None;
                st.dragged_tab = None;
                st.dragging = false;
                st.drop_target = WorkspaceTabStripDropTarget::None;
                st.close_press = Some(WorkspaceTabStripClosePress {
                    pointer_id: down.pointer_id,
                    start_position: down.position,
                    start_position_window: down.position_window,
                    close_command,
                    pane_activate_cmd: pane_activate_cmd.clone(),
                });
            });
            ui_dnd::clear_pointer_in_scope_action(
                action_cx.as_action(),
                &dnd,
                DRAG_KIND_WORKSPACE_TAB,
                dnd_scope,
                down.pointer_id,
            );
            return PressablePointerDownResult::SkipDefaultAndStopPropagation;
        }

        // If a nested close affordance already armed a `close_press` for this pointer, do not
        // arm the tab pressable for activation or DnD (avoid clearing the close press state).
        if down.button == MouseButton::Left && down.modifiers == Modifiers::default() {
            let close_armed = action_cx
                .read_model(&drag_model, |st| {
                    st.close_press
                        .as_ref()
                        .is_some_and(|p| p.pointer_id == down.pointer_id)
                })
                .unwrap_or(false);
            if close_armed {
                return PressablePointerDownResult::SkipDefaultAndStopPropagation;
            }
        }

        match down.button {
            MouseButton::Middle => {
                if let Some(cmd) = pane_activate_cmd.clone() {
                    dispatch_intent(
                        action_cx.as_action(),
                        WorkspaceTabStripIntent::Activate(cmd),
                        ActivateReason::Pointer,
                    );
                }
                if let Some(cmd) = tab_close_command.clone() {
                    dispatch_intent(
                        action_cx.as_action(),
                        WorkspaceTabStripIntent::Close(cmd),
                        ActivateReason::Pointer,
                    );
                    dispatch_intent(
                        action_cx.as_action(),
                        WorkspaceTabStripIntent::RequestRedraw,
                        ActivateReason::Pointer,
                    );
                }
                action_cx.prevent_focus_on_pointer_down();
                return PressablePointerDownResult::SkipDefaultAndStopPropagation;
            }
            MouseButton::Right => {
                if let Some(cmd) = pane_activate_cmd.clone() {
                    dispatch_intent(
                        action_cx.as_action(),
                        WorkspaceTabStripIntent::Activate(cmd),
                        ActivateReason::Pointer,
                    );
                }
                dispatch_intent(
                    action_cx.as_action(),
                    WorkspaceTabStripIntent::Activate(tab_activate_command.clone()),
                    ActivateReason::Pointer,
                );
                dispatch_intent(
                    action_cx.as_action(),
                    WorkspaceTabStripIntent::RequestRedraw,
                    ActivateReason::Pointer,
                );
                action_cx.prevent_focus_on_pointer_down();
                // Allow the surrounding context-menu trigger to observe the right-click.
                return PressablePointerDownResult::Continue;
            }
            _ => {}
        }

        if down.button != MouseButton::Left {
            return PressablePointerDownResult::Continue;
        }
        if down.modifiers != Modifiers::default() {
            return PressablePointerDownResult::Continue;
        }

        action_cx.capture_pointer();
        let _ = action_cx.update_model(&drag_model, |st| {
            st.pointer = Some(down.pointer_id);
            st.start_tick = down.tick_id;
            st.start_position = down.position;
            st.start_position_window = down.position_window;
            st.dragged_tab = Some(tab_id.clone());
            st.dragging = false;
            st.drop_target = WorkspaceTabStripDropTarget::None;
            st.close_press = None;
        });
        ui_dnd::clear_pointer_in_scope_action(
            action_cx.as_action(),
            &dnd,
            DRAG_KIND_WORKSPACE_TAB,
            dnd_scope,
            down.pointer_id,
        );
        PressablePointerDownResult::Continue
    })
}

pub(super) fn tab_close_pointer_down_handler(
    drag_model: Model<WorkspaceTabStripDragState>,
    pane_activate_cmd: Option<CommandId>,
    tab_close_command: CommandId,
    dnd: ui_dnd::DndServiceModel,
    dnd_scope: ui_dnd::DndScopeId,
) -> OnPressablePointerDown {
    Arc::new(move |action_cx: &mut PointerActionCx<'_>, down| {
        action_cx.prevent_focus_on_pointer_down();

        if down.button != MouseButton::Left || down.modifiers != Modifiers::default() {
            return PressablePointerDownResult::Continue;
        }

        action_cx.capture_pointer();
        let close_command = tab_close_command.clone();
        let _ = action_cx.update_model(&drag_model, |st| {
            st.pointer = None;
            st.dragged_tab = None;
            st.dragging = false;
            st.drop_target = WorkspaceTabStripDropTarget::None;
            st.close_press = Some(WorkspaceTabStripClosePress {
                pointer_id: down.pointer_id,
                start_position: down.position,
                start_position_window: down.position_window,
                close_command,
                pane_activate_cmd: pane_activate_cmd.clone(),
            });
        });
        ui_dnd::clear_pointer_in_scope_action(
            action_cx.as_action(),
            &dnd,
            DRAG_KIND_WORKSPACE_TAB,
            dnd_scope,
            down.pointer_id,
        );

        PressablePointerDownResult::SkipDefaultAndStopPropagation
    })
}

pub(super) fn tab_pointer_up_handler(
    drag_model: Model<WorkspaceTabStripDragState>,
) -> OnPressablePointerUp {
    Arc::new(move |action_cx: &mut PointerActionCx<'_>, up| {
        if up.button != MouseButton::Left || up.modifiers != Modifiers::default() {
            let _ = action_cx.update_model(&drag_model, |st| {
                if st
                    .close_press
                    .as_ref()
                    .is_some_and(|p| p.pointer_id == up.pointer_id)
                {
                    st.close_press = None;
                }
            });
            return PressablePointerUpResult::Continue;
        }

        let mut press: Option<WorkspaceTabStripClosePress> = None;
        let _ = action_cx.update_model(&drag_model, |st| {
            if st
                .close_press
                .as_ref()
                .is_some_and(|p| p.pointer_id == up.pointer_id)
            {
                press = st.close_press.take();
            }
        });

        let Some(press) = press else {
            return PressablePointerUpResult::Continue;
        };

        let start = press.start_position_window.unwrap_or(press.start_position);
        let end = up.position_window.unwrap_or(up.position);
        let within_slop =
            tab_strip_arbitration::pointer_move_within_slop(start, end, TAB_CLOSE_CLICK_SLOP);
        if !within_slop {
            return PressablePointerUpResult::Continue;
        }

        if let Some(cmd) = press.pane_activate_cmd {
            action_cx.dispatch_command(cmd, ActivateReason::Pointer);
        }

        action_cx.dispatch_command(press.close_command, ActivateReason::Pointer);
        action_cx.request_redraw();
        PressablePointerUpResult::SkipActivate
    })
}
