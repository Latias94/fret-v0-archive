use std::sync::Arc;

use fret_runtime::CommandId;
use fret_ui::action::{ActionCx, ActivateReason};

use crate::commands::{
    tab_move_after_tab_command, tab_move_before_tab_command, tab_pin_command, tab_unpin_command,
};
use crate::tab_drag::WorkspaceTabInsertionSide;

#[derive(Debug, Clone)]
pub(super) enum WorkspaceTabStripIntent {
    Activate(CommandId),
    Close(CommandId),
    ReorderTab {
        tab_id: Arc<str>,
        target_tab_id: Arc<str>,
        side: WorkspaceTabInsertionSide,
    },
    SetPinned {
        tab_id: Arc<str>,
        pinned: bool,
    },
    RequestRedraw,
}

pub(super) fn dispatch_intent(
    action_cx: &mut ActionCx<'_>,
    intent: WorkspaceTabStripIntent,
    reason: ActivateReason,
) {
    match intent {
        WorkspaceTabStripIntent::Activate(cmd) | WorkspaceTabStripIntent::Close(cmd) => {
            action_cx.dispatch_command(cmd, reason);
        }
        WorkspaceTabStripIntent::ReorderTab {
            tab_id,
            target_tab_id,
            side,
        } => {
            let cmd = match side {
                WorkspaceTabInsertionSide::Before => {
                    tab_move_before_tab_command(tab_id.as_ref(), target_tab_id.as_ref())
                }
                WorkspaceTabInsertionSide::After => {
                    tab_move_after_tab_command(tab_id.as_ref(), target_tab_id.as_ref())
                }
            };
            if let Some(cmd) = cmd {
                action_cx.dispatch_command(cmd, reason);
            }
        }
        WorkspaceTabStripIntent::SetPinned { tab_id, pinned } => {
            let cmd = if pinned {
                tab_pin_command(tab_id.as_ref())
            } else {
                tab_unpin_command(tab_id.as_ref())
            };
            if let Some(cmd) = cmd {
                action_cx.dispatch_command(cmd, reason);
            }
        }
        WorkspaceTabStripIntent::RequestRedraw => action_cx.request_redraw(),
    }
}
