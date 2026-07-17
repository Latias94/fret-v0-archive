use std::sync::{Arc, Mutex};
use std::time::Duration;

use fret_runtime::{Model, TimerToken};
use fret_ui::action::FocusActionCx;
use fret_ui::{ElementContext, GlobalElementId};

use super::super::model_owner::ProofCollectionModelOwner;

#[derive(Debug, Default)]
pub(in super::super) struct ProofCollectionInlineRenameFocusState {
    timer: Option<TimerToken>,
}

#[track_caller]
pub(in super::super) fn proof_collection_inline_rename_focus_state(
    cx: &mut ElementContext<'_>,
) -> Arc<Mutex<ProofCollectionInlineRenameFocusState>> {
    cx.slot_state(
        || Arc::new(Mutex::new(ProofCollectionInlineRenameFocusState::default())),
        |state| state.clone(),
    )
}

pub(in super::super) fn proof_collection_sync_inline_rename_focus(
    cx: &mut ElementContext<'_>,
    input_id: GlobalElementId,
    pending_focus: bool,
    pending_focus_model: &Model<bool>,
    focus_state: &Arc<Mutex<ProofCollectionInlineRenameFocusState>>,
) {
    let (cancel_token, arm_token) = {
        let mut state = focus_state.lock().unwrap_or_else(|err| err.into_inner());
        match (pending_focus, state.timer) {
            (true, None) => {
                let token = cx.app.next_timer_token();
                state.timer = Some(token);
                (None, Some(token))
            }
            (false, Some(token)) => {
                state.timer = None;
                (Some(token), None)
            }
            _ => (None, None),
        }
    };

    if let Some(token) = cancel_token {
        cx.cancel_timer(token);
    }
    if let Some(token) = arm_token {
        cx.set_timer_for(input_id, token, Duration::ZERO);
    }

    let focus_state_for_timer = focus_state.clone();
    let pending_focus_model_for_timer = pending_focus_model.clone();
    cx.timer_add_on_timer_for(
        input_id,
        Arc::new(move |action_cx, token| {
            {
                let mut state = focus_state_for_timer
                    .lock()
                    .unwrap_or_else(|err| err.into_inner());
                if state.timer != Some(token) {
                    return false;
                }
                state.timer = None;
            }

            let pending = ProofCollectionModelOwner::new(action_cx.as_action())
                .take_inline_rename_focus_pending(&pending_focus_model_for_timer);
            if !pending {
                return false;
            }

            action_cx.request_focus(input_id);
            action_cx.request_redraw();
            false
        }),
    );
}

pub(in super::super) fn proof_collection_restore_focus_after_inline_rename(
    action_cx: &mut FocusActionCx<'_>,
    focus_target_model: &Model<Option<GlobalElementId>>,
) {
    let target = action_cx
        .read_model(focus_target_model, |state| *state)
        .flatten();
    if let Some(target) = target {
        action_cx.request_focus(target);
        action_cx.request_redraw();
    }
}
