use std::sync::Arc;

use fret::imui::kit::ImUiMultiSelectState;
use fret_ui::action::FocusActionCx;

use super::super::model_owner::ProofCollectionModelOwner;
use super::super::rename::ProofCollectionRenameSession;
use super::super::selection::{
    ProofCollectionDeleteResult, ProofCollectionDuplicateResult, ProofCollectionKeyboardState,
};
use super::ProofCollectionKeyboardHandlerModels;

pub(super) fn proof_collection_keyboard_apply_delete(
    action_cx: &mut FocusActionCx<'_>,
    models: &ProofCollectionKeyboardHandlerModels,
    delete: ProofCollectionDeleteResult,
) {
    ProofCollectionModelOwner::new(action_cx.as_action()).apply_delete(
        &models.assets,
        &models.selection,
        &models.keyboard,
        &models.command_status,
        delete,
    );
    action_cx.notify();
}

pub(super) fn proof_collection_keyboard_begin_rename(
    action_cx: &mut FocusActionCx<'_>,
    models: &ProofCollectionKeyboardHandlerModels,
    session: ProofCollectionRenameSession,
) {
    ProofCollectionModelOwner::new(action_cx.as_action()).begin_inline_rename(
        &models.rename_session,
        &models.rename_draft,
        &models.rename_focus_pending,
        &models.rename_status,
        &session,
    );
    action_cx.notify();
}

pub(super) fn proof_collection_keyboard_apply_select_all(
    action_cx: &mut FocusActionCx<'_>,
    models: &ProofCollectionKeyboardHandlerModels,
    next_selection: ImUiMultiSelectState<Arc<str>>,
    next_keyboard: ProofCollectionKeyboardState,
) {
    ProofCollectionModelOwner::new(action_cx.as_action()).apply_select_all(
        &models.selection,
        &models.keyboard,
        &models.command_status,
        next_selection,
        next_keyboard,
    );
    action_cx.notify();
}

pub(super) fn proof_collection_keyboard_apply_duplicate(
    action_cx: &mut FocusActionCx<'_>,
    models: &ProofCollectionKeyboardHandlerModels,
    duplicate: ProofCollectionDuplicateResult,
) {
    ProofCollectionModelOwner::new(action_cx.as_action()).apply_duplicate(
        &models.assets,
        &models.selection,
        &models.keyboard,
        &models.command_status,
        duplicate,
    );
    action_cx.notify();
}

pub(super) fn proof_collection_keyboard_apply_navigation(
    action_cx: &mut FocusActionCx<'_>,
    models: &ProofCollectionKeyboardHandlerModels,
    next_selection: ImUiMultiSelectState<Arc<str>>,
    next_keyboard: ProofCollectionKeyboardState,
) {
    ProofCollectionModelOwner::new(action_cx.as_action()).apply_navigation(
        &models.selection,
        &models.keyboard,
        next_selection,
        next_keyboard,
    );
    action_cx.notify();
}
