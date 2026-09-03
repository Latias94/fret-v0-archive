use std::fs::OpenOptions;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use fret_core::time::{Duration, Instant, SystemTime};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

const SCHEMA_VERSION: u32 = 1;
const SAVE_MARKER_NAME: &str = "pending-save.json";
const MODE: &str = "supervised_restart";

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct SaveMarkerV1 {
    schema_version: u32,
    status: String,
    session_id: String,
    run_id: u64,
    sample_id: u64,
    case_id: String,
    source_path: String,
    source_digest: String,
    saved_at_unix_ns: u64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct CommittedFrameAckV1 {
    schema_version: u32,
    session_id: String,
    run_id: u64,
    sample_id: u64,
    mode: String,
    case_id: String,
    source_digest: String,
    saved_at_unix_ns: u64,
    present_returned_at_unix_ns: u64,
    committed_frame_id: u64,
    window_id: u64,
    child_pid: u32,
    outcome: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct CommittedFrameObservation {
    present_returned_at_unix_ns: u64,
    committed_frame_id: u64,
    window_id: u64,
    child_pid: u32,
}

impl CommittedFrameObservation {
    pub(super) const fn present_returned_at_unix_ns(self) -> u64 {
        self.present_returned_at_unix_ns
    }

    pub(super) const fn committed_frame_id(self) -> u64 {
        self.committed_frame_id
    }

    pub(super) const fn window_id(self) -> u64 {
        self.window_id
    }

    pub(super) const fn child_pid(self) -> u32 {
        self.child_pid
    }
}

/// Exact environment tuple and acknowledgement path for one replacement's first committed frame.
///
/// The ordinary supervisor and the latency campaign share this code-free protocol so a measured
/// sample cannot report a weaker startup boundary than the public restart path.
#[derive(Debug, Clone)]
pub(super) struct FirstFrameExpectation {
    session_id: String,
    run_id: u64,
    sample_id: u64,
    case_id: String,
    source_digest: String,
    saved_at_unix_ns: u64,
    candidate_path: PathBuf,
}

impl FirstFrameExpectation {
    pub(super) fn new(
        session_id: impl Into<String>,
        run_id: u64,
        sample_id: u64,
        case_id: impl Into<String>,
        source_digest: impl Into<String>,
        saved_at_unix_ns: u64,
        candidate_path: PathBuf,
    ) -> Result<Self, String> {
        let expectation = Self {
            session_id: session_id.into(),
            run_id,
            sample_id,
            case_id: case_id.into(),
            source_digest: source_digest.into(),
            saved_at_unix_ns,
            candidate_path,
        };
        expectation.validate()?;
        Ok(expectation)
    }

    pub(super) fn configure_child(&self, command: &mut Command) {
        command
            .env("FRET_DEV_LOOP_PROBE_ACK_PATH", &self.candidate_path)
            .env("FRET_DEV_LOOP_PROBE_SESSION_ID", &self.session_id)
            .env("FRET_DEV_LOOP_PROBE_RUN_ID", self.run_id.to_string())
            .env("FRET_DEV_LOOP_PROBE_SAMPLE_ID", self.sample_id.to_string())
            .env(
                "FRET_DEV_LOOP_PROBE_SAVED_AT_UNIX_NS",
                self.saved_at_unix_ns.to_string(),
            )
            .env("FRET_DEV_LOOP_PROBE_MODE", MODE)
            .env("FRET_DEV_LOOP_PROBE_CASE_ID", &self.case_id)
            .env("FRET_DEV_LOOP_PROBE_SOURCE_DIGEST", &self.source_digest);
    }

    pub(super) fn poll(&self) -> Result<Option<CommittedFrameObservation>, String> {
        if !self.candidate_path.is_file() {
            return Ok(None);
        }
        let bytes = std::fs::read(&self.candidate_path).map_err(|error| {
            format!(
                "failed to read committed-frame candidate `{}`: {error}",
                self.candidate_path.display()
            )
        })?;
        let ack: CommittedFrameAckV1 = serde_json::from_slice(&bytes).map_err(|error| {
            format!(
                "invalid committed-frame candidate `{}`: {error}",
                self.candidate_path.display()
            )
        })?;
        validate_ack_tuple(self, &ack)?;
        Ok(Some(CommittedFrameObservation {
            present_returned_at_unix_ns: ack.present_returned_at_unix_ns,
            committed_frame_id: ack.committed_frame_id,
            window_id: ack.window_id,
            child_pid: ack.child_pid,
        }))
    }

    fn validate(&self) -> Result<(), String> {
        validate_identifier("session_id", &self.session_id)?;
        validate_identifier("case_id", &self.case_id)?;
        if self.run_id == 0 || self.sample_id == 0 || self.saved_at_unix_ns == 0 {
            return Err("first-frame expectation IDs and timestamp must be non-zero".to_string());
        }
        validate_digest(&self.source_digest)?;
        if !self.candidate_path.is_absolute()
            || self.candidate_path.file_name().is_none()
            || !self.candidate_path.parent().is_some_and(Path::is_dir)
        {
            return Err(
                "first-frame acknowledgement path must be absolute with an existing parent"
                    .to_string(),
            );
        }
        if self.candidate_path.exists() {
            return Err("first-frame acknowledgement path already exists".to_string());
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct CensoredSampleV1 {
    schema_version: u32,
    session_id: String,
    run_id: u64,
    sample_id: u64,
    mode: String,
    case_id: String,
    source_digest: String,
    saved_at_unix_ns: u64,
    observed_at_unix_ns: u64,
    duration_lower_bound_ms: f64,
    reason: String,
    build_exit_code: Option<i32>,
    outcome: String,
}

#[derive(Debug, Clone)]
pub(super) struct PendingWatchProbe {
    session_id: String,
    run_id: u64,
    sample_id: u64,
    case_id: String,
    source_digest: String,
    saved_at_unix_ns: u64,
    // Wall-clock time is only a cross-process correlation value. Local deadlines must use this.
    accepted_at: Instant,
    source_path: PathBuf,
    candidate_path: PathBuf,
    outcome_path: PathBuf,
}

impl PendingWatchProbe {
    pub(super) fn first_frame_expectation(&self) -> FirstFrameExpectation {
        FirstFrameExpectation {
            session_id: self.session_id.clone(),
            run_id: self.run_id,
            sample_id: self.sample_id,
            case_id: self.case_id.clone(),
            source_digest: self.source_digest.clone(),
            saved_at_unix_ns: self.saved_at_unix_ns,
            candidate_path: self.candidate_path.clone(),
        }
    }

    pub(super) fn verify_source_digest(&self) -> Result<(), String> {
        let source = std::fs::read(&self.source_path).map_err(|error| {
            format!(
                "failed to re-read watch probe source `{}`: {error}",
                self.source_path.display()
            )
        })?;
        let observed_digest = format!("{:x}", Sha256::digest(&source));
        if observed_digest != self.source_digest {
            return Err(format!(
                "watch probe source digest changed before child spawn: expected {}, observed {}",
                self.source_digest, observed_digest
            ));
        }
        Ok(())
    }
}

#[derive(Debug)]
pub(super) struct WatchProbeCoordinator {
    workspace_root: PathBuf,
    artifact_dir: PathBuf,
    timeout: Duration,
    last_run_id: u64,
    last_sample_id: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ProbePoll {
    Pending,
    Committed,
    RightCensored,
    TimedOut,
}

impl WatchProbeCoordinator {
    pub(super) fn new(
        workspace_root: &Path,
        artifact_dir: &Path,
        timeout: Duration,
    ) -> Result<Self, String> {
        if timeout.is_zero() {
            return Err("watch probe timeout must be greater than zero".to_string());
        }
        let artifact_dir = if artifact_dir.is_absolute() {
            artifact_dir.to_path_buf()
        } else {
            workspace_root.join(artifact_dir)
        };
        std::fs::create_dir_all(&artifact_dir).map_err(|error| {
            format!(
                "failed to create watch probe directory `{}`: {error}",
                artifact_dir.display()
            )
        })?;
        let artifact_dir = artifact_dir.canonicalize().map_err(|error| {
            format!(
                "failed to resolve watch probe directory `{}`: {error}",
                artifact_dir.display()
            )
        })?;
        let workspace_root = workspace_root.canonicalize().map_err(|error| {
            format!(
                "failed to resolve workspace root `{}`: {error}",
                workspace_root.display()
            )
        })?;
        Ok(Self {
            workspace_root,
            artifact_dir,
            timeout,
            last_run_id: 0,
            last_sample_id: 0,
        })
    }

    pub(super) fn artifact_dir(&self) -> &Path {
        &self.artifact_dir
    }

    pub(super) fn accept_next_save(&mut self) -> Result<PendingWatchProbe, String> {
        let marker_path = self.artifact_dir.join(SAVE_MARKER_NAME);
        let marker = read_save_marker_when_ready(&marker_path, Duration::from_secs(2))?;
        let source_path = self.validate_save_marker(&marker)?;

        let candidate_path = self.artifact_dir.join(format!(
            "candidate-{}-{}-{}.json",
            marker.session_id, marker.sample_id, marker.run_id
        ));
        let outcome_path = self.artifact_dir.join(format!(
            "outcome-{}-{}-{}.json",
            marker.session_id, marker.sample_id, marker.run_id
        ));
        if candidate_path.exists() || outcome_path.exists() {
            return Err(format!(
                "watch probe artifact already exists for session={} sample={} run={}",
                marker.session_id, marker.sample_id, marker.run_id
            ));
        }
        let archived_marker_path = self.artifact_dir.join(format!(
            "save-{}-{}-{}.json",
            marker.session_id, marker.sample_id, marker.run_id
        ));
        if archived_marker_path.exists() {
            return Err(format!(
                "watch probe save archive already exists for session={} sample={} run={}",
                marker.session_id, marker.sample_id, marker.run_id
            ));
        }
        std::fs::rename(&marker_path, &archived_marker_path).map_err(|error| {
            format!(
                "failed to archive accepted watch save marker `{}` as `{}`: {error}",
                marker_path.display(),
                archived_marker_path.display()
            )
        })?;
        self.last_run_id = marker.run_id;
        self.last_sample_id = marker.sample_id;

        Ok(PendingWatchProbe {
            session_id: marker.session_id,
            run_id: marker.run_id,
            sample_id: marker.sample_id,
            case_id: marker.case_id,
            source_digest: marker.source_digest,
            saved_at_unix_ns: marker.saved_at_unix_ns,
            accepted_at: Instant::now(),
            source_path,
            candidate_path,
            outcome_path,
        })
    }

    pub(super) fn poll_completed(&self, active: &PendingWatchProbe) -> Result<ProbePoll, String> {
        if active.outcome_path.is_file() {
            return read_terminal_outcome(active);
        }

        if active.candidate_path.is_file() {
            let bytes = std::fs::read(&active.candidate_path).map_err(|error| {
                format!(
                    "failed to read committed-frame candidate `{}`: {error}",
                    active.candidate_path.display()
                )
            })?;
            let ack: CommittedFrameAckV1 = serde_json::from_slice(&bytes).map_err(|error| {
                format!(
                    "invalid committed-frame candidate `{}`: {error}",
                    active.candidate_path.display()
                )
            })?;
            validate_ack(active, &ack)?;
            match write_json_terminal(&active.outcome_path, &ack)? {
                TerminalPublish::Published => {
                    let _ = std::fs::remove_file(&active.candidate_path);
                }
                TerminalPublish::AlreadyPublished => {
                    return read_terminal_outcome(active);
                }
            }
            let latency_ms = ns_to_ms(
                ack.present_returned_at_unix_ns
                    .saturating_sub(active.saved_at_unix_ns),
            );
            eprintln!(
                "Watch probe: committed session={} sample={} run={} frame={} window={} child={} latency_ms={latency_ms:.3}",
                ack.session_id,
                ack.sample_id,
                ack.run_id,
                ack.committed_frame_id,
                ack.window_id,
                ack.child_pid,
            );
            return Ok(ProbePoll::Committed);
        }

        if active.accepted_at.elapsed() >= self.timeout {
            Ok(ProbePoll::TimedOut)
        } else {
            Ok(ProbePoll::Pending)
        }
    }

    pub(super) fn censor(&self, probe: &PendingWatchProbe, reason: &str) -> Result<(), String> {
        self.censor_with_build_exit_code(probe, reason, None)
    }

    pub(super) fn censor_with_build_exit_code(
        &self,
        probe: &PendingWatchProbe,
        reason: &str,
        build_exit_code: Option<i32>,
    ) -> Result<(), String> {
        validate_censor_reason(reason)?;
        validate_build_exit_code(reason, build_exit_code)?;
        let observed_at_unix_ns = unix_ns_now();
        let artifact = CensoredSampleV1 {
            schema_version: SCHEMA_VERSION,
            session_id: probe.session_id.clone(),
            run_id: probe.run_id,
            sample_id: probe.sample_id,
            mode: MODE.to_string(),
            case_id: probe.case_id.clone(),
            source_digest: probe.source_digest.clone(),
            saved_at_unix_ns: probe.saved_at_unix_ns,
            observed_at_unix_ns,
            duration_lower_bound_ms: probe.accepted_at.elapsed().as_secs_f64() * 1_000.0,
            reason: reason.to_string(),
            build_exit_code,
            outcome: "right_censored".to_string(),
        };
        match write_json_terminal(&probe.outcome_path, &artifact)? {
            TerminalPublish::Published => {
                eprintln!(
                    "Watch probe: right-censored session={} sample={} run={} reason={reason}",
                    probe.session_id, probe.sample_id, probe.run_id
                );
            }
            TerminalPublish::AlreadyPublished => {
                eprintln!(
                    "Watch probe: terminal outcome already published session={} sample={} run={}",
                    probe.session_id, probe.sample_id, probe.run_id
                );
            }
        }
        Ok(())
    }

    fn validate_save_marker(&self, marker: &SaveMarkerV1) -> Result<PathBuf, String> {
        if marker.schema_version != SCHEMA_VERSION {
            return Err(format!(
                "watch save marker schema_version must be {SCHEMA_VERSION}"
            ));
        }
        if marker.status != "ready" {
            return Err("watch save marker status must be `ready`".to_string());
        }
        validate_identifier("session_id", &marker.session_id)?;
        validate_identifier("case_id", &marker.case_id)?;
        if marker.run_id == 0 || marker.run_id <= self.last_run_id {
            return Err(format!(
                "watch save marker run_id must increase beyond {}",
                self.last_run_id
            ));
        }
        if marker.sample_id == 0 || marker.sample_id <= self.last_sample_id {
            return Err(format!(
                "watch save marker sample_id must increase beyond {}",
                self.last_sample_id
            ));
        }
        validate_digest(&marker.source_digest)?;
        if marker.saved_at_unix_ns == 0 {
            return Err("watch save marker saved_at_unix_ns must be non-zero".to_string());
        }

        let relative = Path::new(&marker.source_path);
        if relative.is_absolute() || relative.components().any(|part| part.as_os_str() == "..") {
            return Err("watch save marker source_path must be workspace-relative".to_string());
        }
        let source_path = self.workspace_root.join(relative);
        let source_path = source_path.canonicalize().map_err(|error| {
            format!(
                "watch save marker source `{}` cannot be resolved: {error}",
                source_path.display()
            )
        })?;
        if !source_path.starts_with(&self.workspace_root) || !source_path.is_file() {
            return Err("watch save marker source_path escapes the workspace".to_string());
        }
        let source = std::fs::read(&source_path).map_err(|error| {
            format!(
                "failed to read watch save marker source `{}`: {error}",
                source_path.display()
            )
        })?;
        let observed_digest = format!("{:x}", Sha256::digest(&source));
        if observed_digest != marker.source_digest {
            return Err(format!(
                "watch save marker digest mismatch for `{}`: expected {}, observed {}",
                marker.source_path, marker.source_digest, observed_digest
            ));
        }
        Ok(source_path)
    }
}

fn read_save_marker_when_ready(path: &Path, timeout: Duration) -> Result<SaveMarkerV1, String> {
    let started = Instant::now();
    loop {
        match std::fs::read(path) {
            Ok(bytes) => match serde_json::from_slice::<SaveMarkerV1>(&bytes) {
                Ok(marker) if marker.status == "ready" => return Ok(marker),
                Ok(_) | Err(_) if started.elapsed() < timeout => {}
                Ok(_) => return Err("watch save marker did not reach `ready` status".to_string()),
                Err(error) => {
                    return Err(format!(
                        "invalid watch save marker `{}`: {error}",
                        path.display()
                    ));
                }
            },
            Err(error)
                if error.kind() == std::io::ErrorKind::NotFound && started.elapsed() < timeout => {}
            Err(error) => {
                return Err(format!(
                    "failed to read watch save marker `{}`: {error}",
                    path.display()
                ));
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

fn validate_ack(expected: &PendingWatchProbe, ack: &CommittedFrameAckV1) -> Result<(), String> {
    validate_ack_tuple(&expected.first_frame_expectation(), ack)
}

fn validate_ack_tuple(
    expected: &FirstFrameExpectation,
    ack: &CommittedFrameAckV1,
) -> Result<(), String> {
    let tuple_matches = ack.schema_version == SCHEMA_VERSION
        && ack.session_id == expected.session_id
        && ack.run_id == expected.run_id
        && ack.sample_id == expected.sample_id
        && ack.mode == MODE
        && ack.case_id == expected.case_id
        && ack.source_digest == expected.source_digest
        && ack.saved_at_unix_ns == expected.saved_at_unix_ns
        && ack.outcome == "committed";
    if !tuple_matches {
        return Err("committed-frame ack does not match the active supervisor tuple".to_string());
    }
    if ack.present_returned_at_unix_ns == 0
        || ack.committed_frame_id == 0
        || ack.window_id == 0
        || ack.child_pid == 0
    {
        return Err("committed-frame ack contains an invalid committed outcome".to_string());
    }
    Ok(())
}

fn validate_censored(
    expected: &PendingWatchProbe,
    censored: &CensoredSampleV1,
) -> Result<(), String> {
    let tuple_matches = censored.schema_version == SCHEMA_VERSION
        && censored.session_id == expected.session_id
        && censored.run_id == expected.run_id
        && censored.sample_id == expected.sample_id
        && censored.mode == MODE
        && censored.case_id == expected.case_id
        && censored.source_digest == expected.source_digest
        && censored.saved_at_unix_ns == expected.saved_at_unix_ns
        && censored.outcome == "right_censored";
    if !tuple_matches || censored.observed_at_unix_ns == 0 {
        return Err(
            "right-censored outcome does not match the active watch probe tuple".to_string(),
        );
    }
    validate_censor_reason(&censored.reason)?;
    validate_build_exit_code(&censored.reason, censored.build_exit_code)?;
    Ok(())
}

fn validate_censor_reason(reason: &str) -> Result<(), String> {
    match reason {
        "build_process_failed"
        | "build_failed"
        | "built_executable_missing"
        | "child_spawn_failed"
        | "child_exit_before_commit"
        | "invalid_committed_frame_ack"
        | "harness_timeout"
        | "present_timeout"
        | "source_changed_before_build"
        | "source_changed_before_spawn"
        | "superseded_by_new_save"
        | "watch_process_exited" => Ok(()),
        _ => Err(format!(
            "watch probe right-censor reason is not allowed: {reason}"
        )),
    }
}

fn validate_build_exit_code(reason: &str, build_exit_code: Option<i32>) -> Result<(), String> {
    if reason != "build_failed" && build_exit_code.is_some() {
        return Err(
            "watch probe build_exit_code is only valid for a build_failed outcome".to_string(),
        );
    }
    if build_exit_code.is_some_and(|code| code < 0) {
        return Err("watch probe build_exit_code must be non-negative".to_string());
    }
    Ok(())
}

fn read_terminal_outcome(active: &PendingWatchProbe) -> Result<ProbePoll, String> {
    let bytes = std::fs::read(&active.outcome_path).map_err(|error| {
        format!(
            "failed to read watch probe outcome `{}`: {error}",
            active.outcome_path.display()
        )
    })?;
    let value: serde_json::Value = serde_json::from_slice(&bytes).map_err(|error| {
        format!(
            "invalid watch probe outcome `{}`: {error}",
            active.outcome_path.display()
        )
    })?;
    match value.get("outcome").and_then(serde_json::Value::as_str) {
        Some("committed") => {
            let ack: CommittedFrameAckV1 = serde_json::from_value(value).map_err(|error| {
                format!(
                    "invalid committed watch probe outcome `{}`: {error}",
                    active.outcome_path.display()
                )
            })?;
            validate_ack(active, &ack)?;
            Ok(ProbePoll::Committed)
        }
        Some("right_censored") => {
            if value.get("build_exit_code").is_none() {
                return Err(
                    "right-censored watch probe outcome is missing build_exit_code".to_string(),
                );
            }
            let censored: CensoredSampleV1 = serde_json::from_value(value).map_err(|error| {
                format!(
                    "invalid right-censored watch probe outcome `{}`: {error}",
                    active.outcome_path.display()
                )
            })?;
            validate_censored(active, &censored)?;
            Ok(ProbePoll::RightCensored)
        }
        outcome => Err(format!(
            "watch probe outcome has invalid outcome field: {outcome:?}"
        )),
    }
}

fn validate_identifier(field: &str, value: &str) -> Result<(), String> {
    if value.is_empty()
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._:-".contains(&byte))
    {
        return Err(format!(
            "watch save marker {field} must use ASCII [A-Za-z0-9._:-]"
        ));
    }
    Ok(())
}

fn validate_digest(value: &str) -> Result<(), String> {
    if value.len() != 64
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err("watch save marker source_digest must be 64 lowercase hex digits".to_string());
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TerminalPublish {
    Published,
    AlreadyPublished,
}

fn write_json_terminal<T: Serialize>(path: &Path, value: &T) -> Result<TerminalPublish, String> {
    let bytes = serde_json::to_vec_pretty(value).map_err(|error| error.to_string())?;
    let mut temporary_name = path
        .file_name()
        .ok_or_else(|| "watch probe outcome path has no file name".to_string())?
        .to_os_string();
    temporary_name.push(format!(".{}.tmp", std::process::id()));
    let temporary = path.with_file_name(temporary_name);
    let result = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
            .map_err(|error| {
                format!(
                    "failed to create watch probe outcome `{}`: {error}",
                    temporary.display()
                )
            })?;
        file.write_all(&bytes).map_err(|error| {
            format!(
                "failed to write watch probe outcome `{}`: {error}",
                temporary.display()
            )
        })?;
        file.sync_all().map_err(|error| {
            format!(
                "failed to sync watch probe outcome `{}`: {error}",
                temporary.display()
            )
        })?;
        drop(file);
        match std::fs::hard_link(&temporary, path) {
            Ok(()) => Ok(TerminalPublish::Published),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                Ok(TerminalPublish::AlreadyPublished)
            }
            Err(error) => Err(format!(
                "failed to publish watch probe outcome `{}`: {error}",
                path.display()
            )),
        }
    })();
    let _ = std::fs::remove_file(&temporary);
    result
}

fn unix_ns_now() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|duration| duration.as_nanos().min(u64::MAX as u128) as u64)
        .unwrap_or(0)
}

fn ns_to_ms(value: u64) -> f64 {
    value as f64 / 1_000_000.0
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;

    use super::*;

    fn temp_root(label: &str) -> PathBuf {
        let nonce = unix_ns_now();
        let path = std::env::temp_dir().join(format!(
            "fretboard-watch-probe-{label}-{}-{nonce}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).expect("create temp root");
        path
    }

    fn write_marker(root: &Path, artifact_dir: &Path, sample_id: u64) -> SaveMarkerV1 {
        let source_path = root.join("src/main.rs");
        std::fs::create_dir_all(source_path.parent().expect("source parent"))
            .expect("create source parent");
        std::fs::write(&source_path, "fn main() {}\n").expect("write source");
        let source_digest = format!(
            "{:x}",
            Sha256::digest(std::fs::read(&source_path).expect("read source"))
        );
        let marker = SaveMarkerV1 {
            schema_version: SCHEMA_VERSION,
            status: "ready".to_string(),
            session_id: "session-1".to_string(),
            run_id: sample_id,
            sample_id,
            case_id: "leaf-title".to_string(),
            source_path: "src/main.rs".to_string(),
            source_digest,
            saved_at_unix_ns: unix_ns_now(),
        };
        std::fs::create_dir_all(artifact_dir).expect("create artifact dir");
        std::fs::write(
            artifact_dir.join(SAVE_MARKER_NAME),
            serde_json::to_vec(&marker).expect("serialize marker"),
        )
        .expect("write marker");
        marker
    }

    #[test]
    fn save_marker_time_is_preserved_and_configures_child_tuple() {
        let root = temp_root("tuple");
        let artifacts = root.join(".fret/probe");
        let marker = write_marker(&root, &artifacts, 1);
        let mut coordinator =
            WatchProbeCoordinator::new(&root, &artifacts, Duration::from_secs(30))
                .expect("coordinator");

        let probe = coordinator.accept_next_save().expect("accept marker");
        let mut command = Command::new("app");
        probe
            .first_frame_expectation()
            .configure_child(&mut command);
        let env_value = |name: &str| {
            command
                .get_envs()
                .find(|(key, _)| *key == OsStr::new(name))
                .and_then(|(_, value)| value)
                .expect("probe tuple env")
        };

        assert_eq!(
            env_value("FRET_DEV_LOOP_PROBE_SAVED_AT_UNIX_NS"),
            OsStr::new(&marker.saved_at_unix_ns.to_string())
        );
        assert_eq!(
            env_value("FRET_DEV_LOOP_PROBE_SESSION_ID"),
            OsStr::new(&marker.session_id)
        );
        assert_eq!(
            env_value("FRET_DEV_LOOP_PROBE_RUN_ID"),
            OsStr::new(&marker.run_id.to_string())
        );
        assert_eq!(
            env_value("FRET_DEV_LOOP_PROBE_SAMPLE_ID"),
            OsStr::new(&marker.sample_id.to_string())
        );
        assert_eq!(env_value("FRET_DEV_LOOP_PROBE_MODE"), OsStr::new(MODE));
        assert_eq!(
            env_value("FRET_DEV_LOOP_PROBE_CASE_ID"),
            OsStr::new(&marker.case_id)
        );
        assert_eq!(
            env_value("FRET_DEV_LOOP_PROBE_SOURCE_DIGEST"),
            OsStr::new(&marker.source_digest)
        );
        assert_eq!(probe.run_id, marker.run_id);
        assert!(probe.candidate_path.is_absolute());
        assert!(probe.outcome_path.is_absolute());
        assert!(!artifacts.join(SAVE_MARKER_NAME).exists());
        assert!(
            artifacts.join("save-session-1-1-1.json").is_file(),
            "an accepted marker must be archived before the next save"
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn source_digest_mismatch_is_rejected() {
        let root = temp_root("digest");
        let artifacts = root.join(".fret/probe");
        let mut marker = write_marker(&root, &artifacts, 1);
        marker.source_digest = "0".repeat(64);
        std::fs::write(
            artifacts.join(SAVE_MARKER_NAME),
            serde_json::to_vec(&marker).expect("serialize marker"),
        )
        .expect("rewrite marker");
        let mut coordinator =
            WatchProbeCoordinator::new(&root, &artifacts, Duration::from_secs(30))
                .expect("coordinator");

        let error = coordinator
            .accept_next_save()
            .expect_err("digest mismatch must fail");

        assert!(error.contains("digest mismatch"));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn replayed_marker_run_id_is_rejected() {
        let root = temp_root("replayed-run");
        let artifacts = root.join(".fret/probe");
        write_marker(&root, &artifacts, 1);
        let mut coordinator =
            WatchProbeCoordinator::new(&root, &artifacts, Duration::from_secs(30))
                .expect("coordinator");
        coordinator.accept_next_save().expect("accept first marker");

        let mut replayed = write_marker(&root, &artifacts, 2);
        replayed.run_id = 1;
        std::fs::write(
            artifacts.join(SAVE_MARKER_NAME),
            serde_json::to_vec(&replayed).expect("serialize replayed marker"),
        )
        .expect("rewrite marker");

        let error = coordinator
            .accept_next_save()
            .expect_err("replayed run id must fail");

        assert!(error.contains("run_id must increase"));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn regressed_sample_id_is_rejected_even_when_run_id_increases() {
        let root = temp_root("replayed-sample");
        let artifacts = root.join(".fret/probe");
        write_marker(&root, &artifacts, 1);
        let mut coordinator =
            WatchProbeCoordinator::new(&root, &artifacts, Duration::from_secs(30))
                .expect("coordinator");
        coordinator.accept_next_save().expect("accept first marker");

        let mut regressed = write_marker(&root, &artifacts, 2);
        regressed.sample_id = 1;
        std::fs::write(
            artifacts.join(SAVE_MARKER_NAME),
            serde_json::to_vec(&regressed).expect("serialize regressed marker"),
        )
        .expect("rewrite marker");

        let error = coordinator
            .accept_next_save()
            .expect_err("regressed sample id must fail");

        assert!(error.contains("sample_id must increase"));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn saved_wall_clock_is_correlation_only() {
        let root = temp_root("wall-clock");
        let artifacts = root.join(".fret/probe");
        let mut marker = write_marker(&root, &artifacts, 1);
        marker.saved_at_unix_ns = u64::MAX;
        std::fs::write(
            artifacts.join(SAVE_MARKER_NAME),
            serde_json::to_vec(&marker).expect("serialize marker"),
        )
        .expect("rewrite marker");
        let mut coordinator =
            WatchProbeCoordinator::new(&root, &artifacts, Duration::from_secs(30))
                .expect("coordinator");

        let probe = coordinator
            .accept_next_save()
            .expect("wall-clock correlation value must not reject the probe");

        assert_eq!(probe.saved_at_unix_ns, u64::MAX);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn accepted_source_digest_is_revalidated_before_spawn() {
        let root = temp_root("digest-after-build");
        let artifacts = root.join(".fret/probe");
        write_marker(&root, &artifacts, 1);
        let mut coordinator =
            WatchProbeCoordinator::new(&root, &artifacts, Duration::from_secs(30))
                .expect("coordinator");
        let probe = coordinator.accept_next_save().expect("accept marker");
        std::fs::write(root.join("src/main.rs"), "fn main() { panic!() }\n")
            .expect("mutate source after acceptance");

        let error = probe
            .verify_source_digest()
            .expect_err("source mutation after the build must be rejected");

        assert!(error.contains("digest changed"));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn stale_ack_tuple_is_rejected() {
        let root = temp_root("stale-ack");
        let artifacts = root.join(".fret/probe");
        write_marker(&root, &artifacts, 1);
        let mut coordinator =
            WatchProbeCoordinator::new(&root, &artifacts, Duration::from_secs(30))
                .expect("coordinator");
        let probe = coordinator.accept_next_save().expect("accept marker");
        let ack = CommittedFrameAckV1 {
            schema_version: SCHEMA_VERSION,
            session_id: probe.session_id.clone(),
            run_id: probe.run_id + 1,
            sample_id: probe.sample_id,
            mode: MODE.to_string(),
            case_id: probe.case_id.clone(),
            source_digest: probe.source_digest.clone(),
            saved_at_unix_ns: probe.saved_at_unix_ns,
            present_returned_at_unix_ns: probe.saved_at_unix_ns + 1,
            committed_frame_id: 1,
            window_id: 1,
            child_pid: 1,
            outcome: "committed".to_string(),
        };

        let error = validate_ack(&probe, &ack).expect_err("stale ack must fail");

        assert!(error.contains("does not match"));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn timeout_and_late_candidate_produce_one_terminal_outcome() {
        let root = temp_root("single-terminal");
        let artifacts = root.join(".fret/probe");
        write_marker(&root, &artifacts, 1);
        let mut coordinator =
            WatchProbeCoordinator::new(&root, &artifacts, Duration::from_secs(30))
                .expect("coordinator");
        let probe = coordinator.accept_next_save().expect("accept marker");

        coordinator
            .censor(&probe, "present_timeout")
            .expect("publish timeout outcome");
        let late_ack = CommittedFrameAckV1 {
            schema_version: SCHEMA_VERSION,
            session_id: probe.session_id.clone(),
            run_id: probe.run_id,
            sample_id: probe.sample_id,
            mode: MODE.to_string(),
            case_id: probe.case_id.clone(),
            source_digest: probe.source_digest.clone(),
            saved_at_unix_ns: probe.saved_at_unix_ns,
            present_returned_at_unix_ns: probe.saved_at_unix_ns + 1,
            committed_frame_id: 1,
            window_id: 1,
            child_pid: 1,
            outcome: "committed".to_string(),
        };
        std::fs::write(
            &probe.candidate_path,
            serde_json::to_vec(&late_ack).expect("serialize late acknowledgement"),
        )
        .expect("write late candidate");

        assert_eq!(
            coordinator
                .poll_completed(&probe)
                .expect("read terminal outcome"),
            ProbePoll::RightCensored
        );
        let outcomes = std::fs::read_dir(&artifacts)
            .expect("read artifacts")
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name().to_string_lossy().starts_with("outcome-"))
            .count();
        assert_eq!(outcomes, 1);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn timeout_uses_probe_acceptance_monotonic_time() {
        let root = temp_root("monotonic-timeout");
        let artifacts = root.join(".fret/probe");
        write_marker(&root, &artifacts, 1);
        let mut coordinator =
            WatchProbeCoordinator::new(&root, &artifacts, Duration::from_millis(1))
                .expect("coordinator");
        let mut probe = coordinator.accept_next_save().expect("accept marker");
        probe.accepted_at = Instant::now() - Duration::from_secs(1);

        assert_eq!(
            coordinator.poll_completed(&probe).expect("poll probe"),
            ProbePoll::TimedOut
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn right_censor_preserves_the_build_exit_code() {
        let root = temp_root("build-exit");
        let artifacts = root.join(".fret/probe");
        write_marker(&root, &artifacts, 1);
        let mut coordinator =
            WatchProbeCoordinator::new(&root, &artifacts, Duration::from_secs(30))
                .expect("coordinator");
        let probe = coordinator.accept_next_save().expect("accept marker");

        coordinator
            .censor_with_build_exit_code(&probe, "build_failed", Some(17))
            .expect("publish censored outcome");
        let bytes = std::fs::read(&probe.outcome_path).expect("read outcome");
        let artifact: CensoredSampleV1 =
            serde_json::from_slice(&bytes).expect("decode censored outcome");

        assert_eq!(Some(17), artifact.build_exit_code);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn parent_deadline_reason_is_a_valid_terminal_outcome() {
        let root = temp_root("parent-deadline");
        let artifacts = root.join(".fret/probe");
        write_marker(&root, &artifacts, 1);
        let mut coordinator =
            WatchProbeCoordinator::new(&root, &artifacts, Duration::from_secs(30))
                .expect("coordinator");
        let probe = coordinator.accept_next_save().expect("accept marker");

        coordinator
            .censor(&probe, "harness_timeout")
            .expect("parent deadline must publish a terminal outcome");

        assert_eq!(
            coordinator
                .poll_completed(&probe)
                .expect("read terminal outcome"),
            ProbePoll::RightCensored
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn right_censored_outcome_requires_the_build_exit_code_field() {
        let root = temp_root("missing-build-exit");
        let artifacts = root.join(".fret/probe");
        write_marker(&root, &artifacts, 1);
        let mut coordinator =
            WatchProbeCoordinator::new(&root, &artifacts, Duration::from_secs(30))
                .expect("coordinator");
        let probe = coordinator.accept_next_save().expect("accept marker");
        let artifact = serde_json::json!({
            "schema_version": SCHEMA_VERSION,
            "session_id": probe.session_id,
            "run_id": probe.run_id,
            "sample_id": probe.sample_id,
            "mode": MODE,
            "case_id": probe.case_id,
            "source_digest": probe.source_digest,
            "saved_at_unix_ns": probe.saved_at_unix_ns,
            "observed_at_unix_ns": unix_ns_now(),
            "duration_lower_bound_ms": 0.0,
            "reason": "present_timeout",
            "outcome": "right_censored",
        });
        std::fs::write(
            &probe.outcome_path,
            serde_json::to_vec(&artifact).expect("serialize outcome"),
        )
        .expect("write outcome");

        let error = read_terminal_outcome(&probe).expect_err("missing field must fail");

        assert!(error.contains("build_exit_code"));
        let _ = std::fs::remove_dir_all(root);
    }
}
