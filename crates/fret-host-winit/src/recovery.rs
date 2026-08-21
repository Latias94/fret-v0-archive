//! Native translation of the runtime's host-neutral recovery handoff.

use fret_runtime::recovery::{
    RecoveryCheckpoint, RecoveryMode, RecoveryOutcome, RecoverySessionId, RecoveryShutdownReport,
    RecoveryTarget,
};
use fret_runtime::restart::RuntimeRestartReason;

/// Action understood by a native supervisor.  It contains no patch or in-process rebuild
/// authority; the supervisor may only restart the runtime or retain the process boundary.
#[derive(Debug, Clone)]
pub enum NativeRecoveryHandoff {
    SupervisedRestart {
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

/// Convert only native-mode outcomes. A web full-reload outcome is returned intact to its owner.
pub fn into_native_recovery_handoff(
    outcome: RecoveryOutcome,
) -> Result<NativeRecoveryHandoff, Box<RecoveryOutcome>> {
    match outcome {
        RecoveryOutcome::SupervisedRestart {
            session,
            target,
            checkpoint,
            shutdown,
            first_failure,
        } => Ok(NativeRecoveryHandoff::SupervisedRestart {
            session,
            target,
            checkpoint,
            shutdown,
            first_failure,
        }),
        RecoveryOutcome::RetainedAtProcessBoundary {
            session,
            mode: RecoveryMode::NativeRestart,
            target,
            checkpoint,
            shutdown,
            first_failure,
        } => Ok(NativeRecoveryHandoff::RetainedAtProcessBoundary {
            session,
            target,
            checkpoint,
            shutdown,
            first_failure,
        }),
        outcome => Err(Box::new(outcome)),
    }
}
