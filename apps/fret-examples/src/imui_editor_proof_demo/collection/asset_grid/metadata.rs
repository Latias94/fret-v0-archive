use fret::imui::ImUiFacade;

use super::super::super::Application;
use super::super::{ProofCollectionAsset, proof_collection_readout_text};

pub(super) fn render_collection_asset_metadata_readouts(
    ui: &mut ImUiFacade<'_, '_, Application>,
    asset: &ProofCollectionAsset,
) {
    proof_collection_readout_text(
        ui,
        format!("{} | {} KiB", asset.kind, asset.size_kib),
        "imui-editor-proof.authoring.imui.collection.asset.metadata",
    );
    proof_collection_readout_text(
        ui,
        asset.path.clone(),
        "imui-editor-proof.authoring.imui.collection.asset.path",
    );
}
