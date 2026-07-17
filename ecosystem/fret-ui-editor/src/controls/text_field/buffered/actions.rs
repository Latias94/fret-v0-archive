//! Buffered TextField commit/cancel action finalizers.

use std::sync::{Arc, Mutex};

use fret_runtime::{CommandId, Model};
use fret_ui::action::{ActionCx, ActivateReason, FocusActionCx};

use super::super::{OnTextFieldOutcome, TextFieldOutcome};
use super::BufferedTextFieldState;

fn clear_buffered_text_field_pending_blur(state: &mut BufferedTextFieldState) {
    state.blur_timer = None;
    state.pending_blur = None;
}

pub(in crate::controls::text_field) fn clear_buffered_text_field_state(
    state: &mut BufferedTextFieldState,
) {
    state.was_focused = false;
    clear_buffered_text_field_pending_blur(state);
    let _ = state.session.commit();
}

fn sync_string_model_if_needed(
    host: &mut ActionCx<'_>,
    model: &Model<String>,
    next_text: &str,
) -> bool {
    if host
        .read_model(model, |text| text.as_str() == next_text)
        .unwrap_or(false)
    {
        return false;
    }

    let next = next_text.to_owned();
    host.update_model(model, move |text| *text = next).is_some()
}

pub(in crate::controls::text_field) fn commit_buffered_text_field(
    host: &mut FocusActionCx<'_>,
    model: &Model<String>,
    draft: &Model<String>,
    buffered_state: &Arc<Mutex<BufferedTextFieldState>>,
    on_outcome: Option<&OnTextFieldOutcome>,
    submit_command: Option<&CommandId>,
) -> bool {
    let next = host.read_model(draft, Clone::clone).unwrap_or_default();
    let should_emit_outcome = {
        let mut state = buffered_state.lock().unwrap_or_else(|e| e.into_inner());
        let changed = state.session.changed_from(&next);
        clear_buffered_text_field_pending_blur(&mut state);
        let _ = state.session.commit();
        changed
    };

    let _ = sync_string_model_if_needed(host.as_action(), model, next.as_str());
    if should_emit_outcome && let Some(cb) = on_outcome {
        cb(host, TextFieldOutcome::Committed);
    }
    if let Some(command) = submit_command {
        host.dispatch_command(command.clone(), ActivateReason::Keyboard);
    }
    host.request_redraw();
    true
}

pub(in crate::controls::text_field) fn commit_buffered_text_field_from_controller(
    host: &mut ActionCx<'_>,
    model: &Model<String>,
    draft: &Model<String>,
    buffered_state: &Arc<Mutex<BufferedTextFieldState>>,
    submit_command: Option<&CommandId>,
) -> bool {
    commit_buffered_text_field_from_controller_impl(
        host,
        model,
        draft,
        buffered_state,
        submit_command,
        false,
    )
}

pub(in crate::controls::text_field) fn commit_buffered_text_field_from_controller_if_dirty(
    host: &mut ActionCx<'_>,
    model: &Model<String>,
    draft: &Model<String>,
    buffered_state: &Arc<Mutex<BufferedTextFieldState>>,
    submit_command: Option<&CommandId>,
) -> bool {
    commit_buffered_text_field_from_controller_impl(
        host,
        model,
        draft,
        buffered_state,
        submit_command,
        true,
    )
}

fn commit_buffered_text_field_from_controller_impl(
    host: &mut ActionCx<'_>,
    model: &Model<String>,
    draft: &Model<String>,
    buffered_state: &Arc<Mutex<BufferedTextFieldState>>,
    submit_command: Option<&CommandId>,
    require_dirty: bool,
) -> bool {
    let next = host.read_model(draft, Clone::clone).unwrap_or_default();
    let committed = require_dirty.then(|| host.read_model(model, Clone::clone).unwrap_or_default());
    {
        let mut state = buffered_state.lock().unwrap_or_else(|e| e.into_inner());
        if committed
            .as_ref()
            .is_some_and(|committed| !state.session.is_active() || committed == &next)
        {
            return false;
        }
        clear_buffered_text_field_pending_blur(&mut state);
        let _ = state.session.commit();
    }

    let _ = sync_string_model_if_needed(host, model, next.as_str());
    if let Some(command) = submit_command {
        host.dispatch_command(command.clone(), ActivateReason::Keyboard);
    }
    host.request_redraw();
    true
}

pub(in crate::controls::text_field) fn cancel_buffered_text_field(
    host: &mut FocusActionCx<'_>,
    model: &Model<String>,
    draft: &Model<String>,
    buffered_state: &Arc<Mutex<BufferedTextFieldState>>,
    on_outcome: Option<&OnTextFieldOutcome>,
) -> bool {
    let current_draft = host.read_model(draft, Clone::clone).unwrap_or_default();
    let current_model = host.read_model(model, Clone::clone).unwrap_or_default();
    let (revert, should_emit_outcome) = {
        let mut state = buffered_state.lock().unwrap_or_else(|e| e.into_inner());
        let changed = state.session.changed_from(&current_draft);
        clear_buffered_text_field_pending_blur(&mut state);
        let revert = state
            .session
            .cancel()
            .unwrap_or_else(|| current_model.clone());
        (revert, changed)
    };

    let _ = sync_string_model_if_needed(host.as_action(), draft, revert.as_str());
    let _ = sync_string_model_if_needed(host.as_action(), model, revert.as_str());
    if should_emit_outcome && let Some(cb) = on_outcome {
        cb(host, TextFieldOutcome::Canceled);
    }
    host.request_redraw();
    true
}

pub(in crate::controls::text_field) fn cancel_buffered_text_field_from_controller(
    host: &mut ActionCx<'_>,
    model: &Model<String>,
    draft: &Model<String>,
    buffered_state: &Arc<Mutex<BufferedTextFieldState>>,
) -> bool {
    cancel_buffered_text_field_from_controller_impl(host, model, draft, buffered_state, false)
}

pub(in crate::controls::text_field) fn cancel_buffered_text_field_from_controller_if_dirty(
    host: &mut ActionCx<'_>,
    model: &Model<String>,
    draft: &Model<String>,
    buffered_state: &Arc<Mutex<BufferedTextFieldState>>,
) -> bool {
    cancel_buffered_text_field_from_controller_impl(host, model, draft, buffered_state, true)
}

fn cancel_buffered_text_field_from_controller_impl(
    host: &mut ActionCx<'_>,
    model: &Model<String>,
    draft: &Model<String>,
    buffered_state: &Arc<Mutex<BufferedTextFieldState>>,
    require_dirty: bool,
) -> bool {
    let current_model = host.read_model(model, Clone::clone).unwrap_or_default();
    let current_draft =
        require_dirty.then(|| host.read_model(draft, Clone::clone).unwrap_or_default());
    let revert = {
        let mut state = buffered_state.lock().unwrap_or_else(|e| e.into_inner());
        if current_draft
            .as_ref()
            .is_some_and(|draft| !state.session.is_active() || draft == &current_model)
        {
            return false;
        }
        clear_buffered_text_field_pending_blur(&mut state);
        state
            .session
            .cancel()
            .unwrap_or_else(|| current_model.clone())
    };

    let _ = sync_string_model_if_needed(host, draft, revert.as_str());
    let _ = sync_string_model_if_needed(host, model, revert.as_str());
    host.request_redraw();
    true
}
