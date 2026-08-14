use fret_runtime::window_publication::AcceptedInitialWindowPublicationBatch;

pub fn committed_roots_cannot_escape_lifecycle_custody(
    batch: AcceptedInitialWindowPublicationBatch<u64>,
) {
    let _ = batch.into_members();
}
