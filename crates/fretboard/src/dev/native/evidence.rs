use std::fs::OpenOptions;
use std::io::Write as _;
use std::path::Path;

use fret_core::time::Duration;
use serde::Serialize;

use super::build_watch::NativeExecutableArtifact;
use super::checkpoint::{NativeCheckpointEvidence, NativeRecoveryHandoff, NativeRestartReason};
use super::recovery::NativeChildHandoff;
use super::supervisor::{NativeFirstFrameCommit, NativeRestartFailureKind};

pub(super) struct CommittedRestartEvidence<'a> {
    pub(super) session_id: &'a str,
    pub(super) attempt: u64,
    pub(super) restart_reason: NativeRestartReason,
    pub(super) target_label: &'a str,
    pub(super) artifact: &'a NativeExecutableArtifact,
    pub(super) old_child_pid: u32,
    pub(super) new_child_pid: u32,
    pub(super) handoff: &'a NativeChildHandoff,
    pub(super) first_frame: NativeFirstFrameCommit,
    pub(super) elapsed: Duration,
}

pub(super) struct FailedRestartEvidence<'a> {
    pub(super) session_id: &'a str,
    pub(super) attempt: u64,
    pub(super) restart_reason: NativeRestartReason,
    pub(super) target_label: &'a str,
    pub(super) artifact: &'a NativeExecutableArtifact,
    pub(super) old_child_pid: u32,
    pub(super) new_child_pid: Option<u32>,
    pub(super) handoff: Option<&'a NativeChildHandoff>,
    pub(super) kind: NativeRestartFailureKind,
    pub(super) message: &'a str,
    pub(super) elapsed: Duration,
}

pub(super) fn write_committed_evidence(
    path: &Path,
    input: CommittedRestartEvidence<'_>,
) -> Result<(), String> {
    let evidence = NativeRestartEvidenceV1 {
        schema_version: 1,
        mode: "supervised_restart",
        session_id: input.session_id,
        attempt: input.attempt,
        restart_reason: input.restart_reason,
        target_label: input.target_label,
        artifact_path: input.artifact.path().display().to_string(),
        artifact_sha256: input.artifact.sha256(),
        artifact_size_bytes: input.artifact.size_bytes(),
        old_child_pid: input.old_child_pid,
        new_child_pid: Some(input.new_child_pid),
        handoff: HandoffEvidence::from_handoff(Some(input.handoff)),
        first_frame: Some(FirstFrameEvidence::from(input.first_frame)),
        outcome: "committed",
        failure_kind: None,
        failure_message: None,
        elapsed_ms: input.elapsed.as_secs_f64() * 1_000.0,
    };
    write_evidence(path, &evidence)
}

pub(super) fn write_failed_evidence(
    path: &Path,
    input: FailedRestartEvidence<'_>,
) -> Result<(), String> {
    let evidence = NativeRestartEvidenceV1 {
        schema_version: 1,
        mode: "supervised_restart",
        session_id: input.session_id,
        attempt: input.attempt,
        restart_reason: input.restart_reason,
        target_label: input.target_label,
        artifact_path: input.artifact.path().display().to_string(),
        artifact_sha256: input.artifact.sha256(),
        artifact_size_bytes: input.artifact.size_bytes(),
        old_child_pid: input.old_child_pid,
        new_child_pid: input.new_child_pid,
        handoff: HandoffEvidence::from_handoff(input.handoff),
        first_frame: None,
        outcome: "failed",
        failure_kind: Some(input.kind),
        failure_message: Some(input.message),
        elapsed_ms: input.elapsed.as_secs_f64() * 1_000.0,
    };
    write_evidence(path, &evidence)
}

#[derive(Serialize)]
#[serde(deny_unknown_fields)]
struct NativeRestartEvidenceV1<'a> {
    schema_version: u32,
    mode: &'static str,
    session_id: &'a str,
    attempt: u64,
    restart_reason: NativeRestartReason,
    target_label: &'a str,
    artifact_path: String,
    artifact_sha256: &'a str,
    artifact_size_bytes: u64,
    old_child_pid: u32,
    new_child_pid: Option<u32>,
    handoff: HandoffEvidence<'a>,
    first_frame: Option<FirstFrameEvidence>,
    outcome: &'static str,
    failure_kind: Option<NativeRestartFailureKind>,
    failure_message: Option<&'a str>,
    elapsed_ms: f64,
}

#[derive(Serialize)]
#[serde(deny_unknown_fields)]
struct HandoffEvidence<'a> {
    disposition: &'static str,
    forced: bool,
    checkpoint_status: &'static str,
    checkpoint_reason: Option<&'a str>,
    checkpoint_artifact: Option<&'a str>,
    checkpoint_sha256: Option<&'a str>,
    reset_classes: usize,
    first_failure: Option<&'a str>,
}

impl<'a> HandoffEvidence<'a> {
    fn from_handoff(handoff: Option<&'a NativeChildHandoff>) -> Self {
        let Some(handoff) = handoff else {
            return Self {
                disposition: "not_started",
                forced: false,
                checkpoint_status: "not_available",
                checkpoint_reason: None,
                checkpoint_artifact: None,
                checkpoint_sha256: None,
                reset_classes: 0,
                first_failure: None,
            };
        };
        let disposition = match handoff {
            NativeChildHandoff::Acknowledged { .. } => "acknowledged",
            NativeChildHandoff::ExitedWithoutAcknowledgement { .. } => {
                "exited_without_acknowledgement"
            }
            NativeChildHandoff::ForcedAfterGrace { .. } => "forced_after_grace",
            NativeChildHandoff::InvalidAcknowledgement { .. } => "invalid_acknowledgement",
            NativeChildHandoff::AlreadyExited { .. } => "already_exited",
        };
        let valid = handoff.valid_handoff();
        let (checkpoint_status, checkpoint_reason, checkpoint_artifact, checkpoint_sha256) =
            match valid.map(NativeRecoveryHandoff::checkpoint) {
                Some(NativeCheckpointEvidence::Captured {
                    artifact,
                    sha256,
                    resource_snapshots: _,
                    window_attachments: _,
                }) => (
                    "captured",
                    None,
                    Some(artifact.as_str()),
                    Some(sha256.as_str()),
                ),
                Some(NativeCheckpointEvidence::Unavailable { reason }) => {
                    ("unavailable", Some(reason.as_str()), None, None)
                }
                None => ("not_available", None, None, None),
            };
        Self {
            disposition,
            forced: handoff.forced(),
            checkpoint_status,
            checkpoint_reason,
            checkpoint_artifact,
            checkpoint_sha256,
            reset_classes: valid.map_or(0, |handoff| handoff.reset_classes().len()),
            first_failure: valid.map(NativeRecoveryHandoff::first_failure),
        }
    }
}

#[derive(Serialize)]
#[serde(deny_unknown_fields)]
struct FirstFrameEvidence {
    present_returned_at_unix_ns: u64,
    committed_frame_id: u64,
    window_id: u64,
    child_pid: u32,
}

impl From<NativeFirstFrameCommit> for FirstFrameEvidence {
    fn from(value: NativeFirstFrameCommit) -> Self {
        Self {
            present_returned_at_unix_ns: value.present_returned_at_unix_ns(),
            committed_frame_id: value.committed_frame_id(),
            window_id: value.window_id(),
            child_pid: value.child_pid(),
        }
    }
}

fn write_evidence(path: &Path, evidence: &NativeRestartEvidenceV1<'_>) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(evidence).map_err(|error| error.to_string())?;
    let mut temporary_name = path
        .file_name()
        .ok_or_else(|| "restart evidence path has no file name".to_string())?
        .to_os_string();
    temporary_name.push(format!(".{}.tmp", std::process::id()));
    let temporary = path.with_file_name(temporary_name);
    let result = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
            .map_err(|error| error.to_string())?;
        file.write_all(&bytes).map_err(|error| error.to_string())?;
        file.sync_all().map_err(|error| error.to_string())?;
        drop(file);
        std::fs::hard_link(&temporary, path).map_err(|error| error.to_string())
    })();
    let _ = std::fs::remove_file(&temporary);
    result
}
