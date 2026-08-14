use fret_runtime::lifecycle::LifecycleInitialWindowBatchPublishOutcome;

pub fn lifecycle_ui_outcome_cannot_be_decomposed<R>(
    outcome: LifecycleInitialWindowBatchPublishOutcome<R>,
) {
    let _ = outcome.disposition;
}
