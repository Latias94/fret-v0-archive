//! Web translation of the runtime's host-neutral recovery handoff.

use fret_runtime::recovery::{
    RecoveryCheckpoint, RecoveryMode, RecoveryOutcome, RecoverySessionId, RecoveryShutdownReport,
    RecoveryTarget,
};
use fret_runtime::restart::RuntimeRestartReason;

/// Action understood by the browser adapter.  A full reload is the only relaunch authority.
#[derive(Debug, Clone)]
pub enum WebRecoveryHandoff {
    FullReload {
        session: RecoverySessionId,
        target: RecoveryTarget,
        checkpoint: RecoveryCheckpoint,
        shutdown: RecoveryShutdownReport,
        first_failure: RuntimeRestartReason,
    },
    RetainedAtProcessBoundary {
        session: RecoverySessionId,
        target: RecoveryTarget,
        checkpoint: RecoveryCheckpoint,
        shutdown: RecoveryShutdownReport,
        first_failure: RuntimeRestartReason,
    },
}

/// Convert only web-mode outcomes. A native restart outcome is returned intact to its owner.
pub fn into_web_recovery_handoff(
    outcome: RecoveryOutcome,
) -> Result<WebRecoveryHandoff, Box<RecoveryOutcome>> {
    match outcome {
        RecoveryOutcome::FullReload {
            session,
            target,
            checkpoint,
            shutdown,
            first_failure,
        } => Ok(WebRecoveryHandoff::FullReload {
            session,
            target,
            checkpoint,
            shutdown,
            first_failure,
        }),
        RecoveryOutcome::RetainedAtProcessBoundary {
            session,
            mode: RecoveryMode::WebReload,
            target,
            checkpoint,
            shutdown,
            first_failure,
        } => Ok(WebRecoveryHandoff::RetainedAtProcessBoundary {
            session,
            target,
            checkpoint,
            shutdown,
            first_failure,
        }),
        outcome => Err(Box::new(outcome)),
    }
}
