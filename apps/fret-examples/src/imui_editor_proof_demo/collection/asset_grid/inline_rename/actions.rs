use fret_runtime::Model;
use fret_ui::GlobalElementId;
use fret_ui::action::FocusActionCx;
use fret_ui_editor::controls::TextFieldOutcome;
use fret_ui_editor::primitives::EditSessionOutcome;

use super::super::super::ProofCollectionAsset;
use super::super::super::model_owner::ProofCollectionModelOwner;
use super::super::super::rename::{
    ProofCollectionRenameSession, proof_collection_commit_rename,
    proof_collection_restore_focus_after_inline_rename,
};

pub(super) struct ProofCollectionInlineRenameOutcomeModels {
    pub(super) assets: Model<Vec<ProofCollectionAsset>>,
    pub(super) rename_session: Model<Option<ProofCollectionRenameSession>>,
    pub(super) rename_draft: Model<String>,
    pub(super) rename_focus_pending: Model<bool>,
    pub(super) rename_status: Model<String>,
    pub(super) active_focus_target: Model<Option<GlobalElementId>>,
}

pub(super) fn proof_collection_inline_rename_apply_outcome(
    action_cx: &mut FocusActionCx<'_>,
    models: &ProofCollectionInlineRenameOutcomeModels,
    outcome: TextFieldOutcome,
) {
    let session = action_cx
        .read_model(&models.rename_session, Clone::clone)
        .flatten();
    let Some(session) = session else {
        return;
    };

    match outcome {
        EditSessionOutcome::Committed => {
            proof_collection_inline_rename_apply_commit(action_cx, models, session);
        }
        EditSessionOutcome::Canceled => {
            proof_collection_inline_rename_apply_cancel(action_cx, models, session);
        }
    }
}

fn proof_collection_inline_rename_apply_commit(
    action_cx: &mut FocusActionCx<'_>,
    models: &ProofCollectionInlineRenameOutcomeModels,
    session: ProofCollectionRenameSession,
) {
    let draft = action_cx
        .read_model(&models.rename_draft, Clone::clone)
        .unwrap_or_default();
    let stored_assets = action_cx
        .read_model(&models.assets, Clone::clone)
        .unwrap_or_default();
    if let Some(commit) = proof_collection_commit_rename(&stored_assets, &session, &draft) {
        ProofCollectionModelOwner::new(action_cx.as_action()).apply_inline_rename_commit(
            &models.assets,
            &models.rename_session,
            &models.rename_focus_pending,
            &models.rename_status,
            commit,
        );
        proof_collection_restore_focus_after_inline_rename(action_cx, &models.active_focus_target);
    } else {
        ProofCollectionModelOwner::new(action_cx.as_action()).reject_inline_rename(
            &models.rename_focus_pending,
            &models.rename_status,
            &session,
        );
        action_cx.request_redraw();
    }
}

fn proof_collection_inline_rename_apply_cancel(
    action_cx: &mut FocusActionCx<'_>,
    models: &ProofCollectionInlineRenameOutcomeModels,
    session: ProofCollectionRenameSession,
) {
    ProofCollectionModelOwner::new(action_cx.as_action()).cancel_inline_rename(
        &models.rename_session,
        &models.rename_focus_pending,
        &models.rename_status,
        &session,
    );
    proof_collection_restore_focus_after_inline_rename(action_cx, &models.active_focus_target);
}
