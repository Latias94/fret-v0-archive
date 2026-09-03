use std::collections::VecDeque;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::atomic::{AtomicU64, Ordering};

use fret_core::time::{Duration, Instant, SystemTime};
use serde::Serialize;

use super::build_watch::{NativeBuildOutcome, NativeExecutableArtifact, build_candidate};
use super::checkpoint::{
    NATIVE_RESTART_ATTEMPT_ENV, NATIVE_RESTART_HANDOFF_PATH_ENV, NATIVE_RESTART_REQUEST_PATH_ENV,
    NATIVE_RESTART_SESSION_ID_ENV, NativeRestartReason, NativeRestartRequest,
};
use super::evidence::{
    CommittedRestartEvidence, FailedRestartEvidence, write_committed_evidence,
    write_failed_evidence,
};
use super::recovery::{NativeChildHandoff, NativeHandoffRequest, request_child_handoff};
use crate::dev::live_code_latency::{CommittedFrameObservation, FirstFrameExpectation};

static NEXT_SESSION_SEQUENCE: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NativeRestartBudget {
    graceful_shutdown: Duration,
    first_frame: Duration,
    poll_interval: Duration,
    crash_window: Duration,
    fast_crash_threshold: Duration,
    max_fast_crashes: usize,
}

impl Default for NativeRestartBudget {
    fn default() -> Self {
        Self {
            graceful_shutdown: Duration::from_millis(1_500),
            first_frame: Duration::from_secs(120),
            poll_interval: Duration::from_millis(10),
            crash_window: Duration::from_secs(60),
            fast_crash_threshold: Duration::from_secs(10),
            max_fast_crashes: 5,
        }
    }
}

impl NativeRestartBudget {
    pub fn new(
        graceful_shutdown: Duration,
        first_frame: Duration,
        poll_interval: Duration,
        crash_window: Duration,
        fast_crash_threshold: Duration,
        max_fast_crashes: usize,
    ) -> Result<Self, String> {
        if graceful_shutdown.is_zero()
            || first_frame.is_zero()
            || poll_interval.is_zero()
            || crash_window.is_zero()
            || fast_crash_threshold.is_zero()
            || max_fast_crashes == 0
        {
            return Err("native restart budgets must all be greater than zero".to_string());
        }
        Ok(Self {
            graceful_shutdown,
            first_frame,
            poll_interval,
            crash_window,
            fast_crash_threshold,
            max_fast_crashes,
        })
    }

    pub const fn graceful_shutdown(self) -> Duration {
        self.graceful_shutdown
    }

    pub const fn first_frame(self) -> Duration {
        self.first_frame
    }
}

/// Re-creatable command line for one exact native executable artifact.
#[derive(Debug, Clone)]
pub struct NativeLaunchCommand {
    program: PathBuf,
    current_dir: PathBuf,
    args: Vec<OsString>,
    env: Vec<(OsString, OsString)>,
}

impl NativeLaunchCommand {
    pub fn new(artifact: &NativeExecutableArtifact, current_dir: impl Into<PathBuf>) -> Self {
        Self {
            program: artifact.path().to_path_buf(),
            current_dir: current_dir.into(),
            args: Vec::new(),
            env: Vec::new(),
        }
    }

    pub fn arg(&mut self, arg: impl AsRef<OsStr>) -> &mut Self {
        self.args.push(arg.as_ref().to_os_string());
        self
    }

    pub fn args<I, S>(&mut self, args: I) -> &mut Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        self.args
            .extend(args.into_iter().map(|arg| arg.as_ref().to_os_string()));
        self
    }

    pub fn env(&mut self, key: impl AsRef<OsStr>, value: impl AsRef<OsStr>) -> &mut Self {
        self.env
            .push((key.as_ref().to_os_string(), value.as_ref().to_os_string()));
        self
    }

    pub fn envs<I, K, V>(&mut self, env: I) -> &mut Self
    where
        I: IntoIterator<Item = (K, V)>,
        K: AsRef<OsStr>,
        V: AsRef<OsStr>,
    {
        self.env.extend(
            env.into_iter()
                .map(|(key, value)| (key.as_ref().to_os_string(), value.as_ref().to_os_string())),
        );
        self
    }

    fn command(&self) -> Command {
        let mut command = Command::new(&self.program);
        command.current_dir(&self.current_dir).args(&self.args);
        for (key, value) in &self.env {
            command.env(key, value);
        }
        command
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NativeRestartFailureKind {
    HandoffRequestFailed,
    ArtifactChanged,
    ChildSpawnFailed,
    InvalidFirstFrameAcknowledgement,
    FirstFrameTimedOut,
    EarlyChildExit,
    CrashLoopExhausted,
}

#[derive(Debug, Clone)]
pub struct NativeRestartFailure {
    kind: NativeRestartFailureKind,
    message: String,
    evidence_path: PathBuf,
}

impl NativeRestartFailure {
    pub const fn kind(&self) -> NativeRestartFailureKind {
        self.kind
    }

    pub fn message(&self) -> &str {
        &self.message
    }

    pub fn evidence_path(&self) -> &Path {
        &self.evidence_path
    }
}

#[derive(Debug)]
pub struct NativeRestartSuccess {
    child: Child,
    handoff: NativeChildHandoff,
    first_frame: NativeFirstFrameCommit,
    evidence_path: PathBuf,
}

impl NativeRestartSuccess {
    pub fn child_id(&self) -> u32 {
        self.child.id()
    }

    pub fn handoff(&self) -> &NativeChildHandoff {
        &self.handoff
    }

    pub const fn first_frame(&self) -> NativeFirstFrameCommit {
        self.first_frame
    }

    pub fn evidence_path(&self) -> &Path {
        &self.evidence_path
    }

    pub fn into_child(self) -> Child {
        self.child
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NativeFirstFrameCommit {
    present_returned_at_unix_ns: u64,
    committed_frame_id: u64,
    window_id: u64,
    child_pid: u32,
}

impl NativeFirstFrameCommit {
    pub const fn present_returned_at_unix_ns(self) -> u64 {
        self.present_returned_at_unix_ns
    }

    pub const fn committed_frame_id(self) -> u64 {
        self.committed_frame_id
    }

    pub const fn window_id(self) -> u64 {
        self.window_id
    }

    pub const fn child_pid(self) -> u32 {
        self.child_pid
    }
}

impl From<CommittedFrameObservation> for NativeFirstFrameCommit {
    fn from(value: CommittedFrameObservation) -> Self {
        Self {
            present_returned_at_unix_ns: value.present_returned_at_unix_ns(),
            committed_frame_id: value.committed_frame_id(),
            window_id: value.window_id(),
            child_pid: value.child_pid(),
        }
    }
}

#[derive(Debug)]
pub struct NativeRestartSupervisor {
    target_label: String,
    session_id: String,
    artifact_dir: PathBuf,
    restart_trigger_path: PathBuf,
    budget: NativeRestartBudget,
    next_attempt: u64,
    next_artifact: u64,
    fast_crashes: VecDeque<Instant>,
}

impl NativeRestartSupervisor {
    pub fn new(
        workspace_root: &Path,
        target_label: impl Into<String>,
        budget: NativeRestartBudget,
    ) -> Result<Self, String> {
        let target_label = target_label.into();
        let session_id = allocate_session_id(&target_label);
        let artifact_dir = workspace_root
            .join(".fret")
            .join("native-restart")
            .join(&session_id);
        let restart_trigger_path = artifact_dir.join("watch-restart.touch");
        Self::new_in_artifact_dir(
            artifact_dir,
            restart_trigger_path,
            target_label,
            session_id,
            budget,
        )
    }

    pub fn new_in_artifact_dir(
        artifact_dir: PathBuf,
        restart_trigger_path: PathBuf,
        target_label: impl Into<String>,
        session_id: impl Into<String>,
        budget: NativeRestartBudget,
    ) -> Result<Self, String> {
        let target_label = target_label.into();
        let session_id = session_id.into();
        validate_identifier("target label", &sanitize_identifier(&target_label))?;
        validate_identifier("session ID", &session_id)?;
        std::fs::create_dir_all(&artifact_dir).map_err(|error| {
            format!(
                "failed to create native restart artifact directory `{}`: {error}",
                artifact_dir.display()
            )
        })?;
        let artifact_dir = artifact_dir.canonicalize().map_err(|error| {
            format!(
                "failed to resolve native restart artifact directory `{}`: {error}",
                artifact_dir.display()
            )
        })?;
        initialize_restart_trigger(&restart_trigger_path)?;
        Ok(Self {
            target_label,
            session_id,
            artifact_dir,
            restart_trigger_path,
            budget,
            next_attempt: 1,
            next_artifact: 1,
            fast_crashes: VecDeque::new(),
        })
    }

    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    pub fn artifact_dir(&self) -> &Path {
        &self.artifact_dir
    }

    pub fn build_candidate(
        &mut self,
        command: &mut Command,
        executable: &Path,
        current_child: Option<&mut Child>,
    ) -> NativeBuildOutcome {
        let sequence = self.next_artifact;
        self.next_artifact = self.next_artifact.saturating_add(1);
        let file_name = executable
            .file_name()
            .unwrap_or_else(|| OsStr::new("native-app"));
        let mut staged_name = OsString::from(format!("candidate-{sequence}-"));
        staged_name.push(file_name);
        let staged_executable = self.artifact_dir.join(staged_name);
        build_candidate(command, executable, &staged_executable, current_child)
    }

    pub fn launch_initial(
        &self,
        artifact: &NativeExecutableArtifact,
        launch: &NativeLaunchCommand,
    ) -> Result<Child, String> {
        self.launch_initial_with_expectation(artifact, launch, None)
    }

    pub(super) fn launch_initial_with_expectation(
        &self,
        artifact: &NativeExecutableArtifact,
        launch: &NativeLaunchCommand,
        first_frame: Option<&FirstFrameExpectation>,
    ) -> Result<Child, String> {
        artifact.verify_current()?;
        let mut command = launch.command();
        self.configure_child_protocol(&mut command, 0, None, self.next_attempt);
        if let Some(first_frame) = first_frame {
            first_frame.configure_child(&mut command);
        }
        command.spawn().map_err(|error| error.to_string())
    }

    pub fn restart(
        &mut self,
        current: &mut Child,
        artifact: &NativeExecutableArtifact,
        launch: &NativeLaunchCommand,
        reason: NativeRestartReason,
    ) -> Result<NativeRestartSuccess, NativeRestartFailure> {
        self.restart_with_expectation(current, artifact, launch, reason, None)
    }

    pub(super) fn restart_with_expectation(
        &mut self,
        current: &mut Child,
        artifact: &NativeExecutableArtifact,
        launch: &NativeLaunchCommand,
        reason: NativeRestartReason,
        external_first_frame: Option<FirstFrameExpectation>,
    ) -> Result<NativeRestartSuccess, NativeRestartFailure> {
        let attempt = self.next_attempt;
        self.next_attempt = self.next_attempt.saturating_add(1);
        let started = Instant::now();
        let old_child_pid = current.id();
        let acknowledgement_file = format!("handoff-{attempt}.json");
        let checkpoint_file = format!("checkpoint-{attempt}.json");
        let request_path = self.artifact_dir.join(format!("request-{attempt}.json"));
        let acknowledgement_path = self.artifact_dir.join(&acknowledgement_file);
        let request = NativeRestartRequest::new(
            self.session_id.clone(),
            attempt,
            unix_ns_now(),
            reason,
            acknowledgement_file,
            checkpoint_file,
        )
        .map_err(|message| {
            self.failure(
                attempt,
                reason,
                old_child_pid,
                None,
                artifact,
                None,
                NativeRestartFailureKind::HandoffRequestFailed,
                message,
                started,
            )
        })?;

        let handoff = request_child_handoff(
            current,
            NativeHandoffRequest {
                request: &request,
                request_path: &request_path,
                acknowledgement_path: &acknowledgement_path,
                artifact_dir: &self.artifact_dir,
                restart_trigger_path: &self.restart_trigger_path,
                grace_period: self.budget.graceful_shutdown,
                poll_interval: self.budget.poll_interval,
            },
        )
        .map_err(|message| {
            self.failure(
                attempt,
                reason,
                old_child_pid,
                None,
                artifact,
                None,
                NativeRestartFailureKind::HandoffRequestFailed,
                message,
                started,
            )
        })?;

        artifact.verify_current().map_err(|message| {
            self.failure(
                attempt,
                reason,
                old_child_pid,
                None,
                artifact,
                Some(&handoff),
                NativeRestartFailureKind::ArtifactChanged,
                message,
                started,
            )
        })?;

        let expectation = match external_first_frame {
            Some(expectation) => expectation,
            None => self
                .internal_first_frame_expectation(attempt, artifact)
                .map_err(|message| {
                    self.failure(
                        attempt,
                        reason,
                        old_child_pid,
                        None,
                        artifact,
                        Some(&handoff),
                        NativeRestartFailureKind::InvalidFirstFrameAcknowledgement,
                        message,
                        started,
                    )
                })?,
        };
        let mut command = launch.command();
        self.configure_child_protocol(
            &mut command,
            attempt,
            handoff
                .valid_handoff()
                .map(|_| acknowledgement_path.as_path()),
            self.next_attempt,
        );
        expectation.configure_child(&mut command);
        let mut replacement = command.spawn().map_err(|error| {
            self.failure(
                attempt,
                reason,
                old_child_pid,
                None,
                artifact,
                Some(&handoff),
                NativeRestartFailureKind::ChildSpawnFailed,
                error.to_string(),
                started,
            )
        })?;
        let new_child_pid = replacement.id();
        let launch_started = Instant::now();
        let first_frame = loop {
            match expectation.poll() {
                Ok(Some(observation)) if observation.child_pid() == new_child_pid => {
                    break observation;
                }
                Ok(Some(observation)) => {
                    let message = format!(
                        "first-frame acknowledgement names child {}, expected {new_child_pid}",
                        observation.child_pid()
                    );
                    terminate_replacement(&mut replacement);
                    return Err(self.failure(
                        attempt,
                        reason,
                        old_child_pid,
                        Some(new_child_pid),
                        artifact,
                        Some(&handoff),
                        NativeRestartFailureKind::InvalidFirstFrameAcknowledgement,
                        message,
                        started,
                    ));
                }
                Ok(None) => {}
                Err(message) => {
                    terminate_replacement(&mut replacement);
                    return Err(self.failure(
                        attempt,
                        reason,
                        old_child_pid,
                        Some(new_child_pid),
                        artifact,
                        Some(&handoff),
                        NativeRestartFailureKind::InvalidFirstFrameAcknowledgement,
                        message,
                        started,
                    ));
                }
            }
            match replacement.try_wait() {
                Ok(Some(status)) => {
                    let kind = self.record_early_exit(launch_started.elapsed());
                    return Err(self.failure(
                        attempt,
                        reason,
                        old_child_pid,
                        Some(new_child_pid),
                        artifact,
                        Some(&handoff),
                        kind,
                        format!("replacement exited before its first committed frame: {status}"),
                        started,
                    ));
                }
                Ok(None) => {}
                Err(error) => {
                    terminate_replacement(&mut replacement);
                    return Err(self.failure(
                        attempt,
                        reason,
                        old_child_pid,
                        Some(new_child_pid),
                        artifact,
                        Some(&handoff),
                        NativeRestartFailureKind::EarlyChildExit,
                        format!("failed to inspect replacement process: {error}"),
                        started,
                    ));
                }
            }
            if launch_started.elapsed() >= self.budget.first_frame {
                terminate_replacement(&mut replacement);
                return Err(self.failure(
                    attempt,
                    reason,
                    old_child_pid,
                    Some(new_child_pid),
                    artifact,
                    Some(&handoff),
                    NativeRestartFailureKind::FirstFrameTimedOut,
                    format!(
                        "replacement did not commit a frame within {} ms",
                        self.budget.first_frame.as_millis()
                    ),
                    started,
                ));
            }
            std::thread::sleep(self.budget.poll_interval);
        };
        let evidence_path = self.evidence_path(attempt);
        let first_frame = NativeFirstFrameCommit::from(first_frame);
        if let Err(message) = write_committed_evidence(
            &evidence_path,
            CommittedRestartEvidence {
                session_id: &self.session_id,
                attempt,
                restart_reason: reason,
                target_label: &self.target_label,
                artifact,
                old_child_pid,
                new_child_pid,
                handoff: &handoff,
                first_frame,
                elapsed: started.elapsed(),
            },
        ) {
            terminate_replacement(&mut replacement);
            return Err(NativeRestartFailure {
                kind: NativeRestartFailureKind::InvalidFirstFrameAcknowledgement,
                message,
                evidence_path,
            });
        }
        Ok(NativeRestartSuccess {
            child: replacement,
            handoff,
            first_frame,
            evidence_path,
        })
    }

    fn configure_child_protocol(
        &self,
        command: &mut Command,
        attempt: u64,
        handoff_path: Option<&Path>,
        next_request_attempt: u64,
    ) {
        command
            .env(NATIVE_RESTART_SESSION_ID_ENV, &self.session_id)
            .env(NATIVE_RESTART_ATTEMPT_ENV, attempt.to_string())
            .env(
                NATIVE_RESTART_REQUEST_PATH_ENV,
                self.artifact_dir
                    .join(format!("request-{next_request_attempt}.json")),
            )
            .env(
                "FRET_WATCH_RESTART_TRIGGER_PATH",
                &self.restart_trigger_path,
            );
        if let Some(path) = handoff_path {
            command.env(NATIVE_RESTART_HANDOFF_PATH_ENV, path);
        } else {
            command.env_remove(NATIVE_RESTART_HANDOFF_PATH_ENV);
        }
    }

    fn internal_first_frame_expectation(
        &self,
        attempt: u64,
        artifact: &NativeExecutableArtifact,
    ) -> Result<FirstFrameExpectation, String> {
        FirstFrameExpectation::new(
            self.session_id.clone(),
            attempt,
            attempt,
            sanitize_identifier(&self.target_label),
            artifact.sha256().to_string(),
            unix_ns_now(),
            self.artifact_dir
                .join(format!("first-frame-{attempt}.json")),
        )
    }

    fn record_early_exit(&mut self, elapsed: Duration) -> NativeRestartFailureKind {
        let now = Instant::now();
        if elapsed <= self.budget.fast_crash_threshold {
            self.fast_crashes.push_back(now);
        }
        while self
            .fast_crashes
            .front()
            .is_some_and(|instant| now.duration_since(*instant) > self.budget.crash_window)
        {
            self.fast_crashes.pop_front();
        }
        if self.fast_crashes.len() >= self.budget.max_fast_crashes {
            NativeRestartFailureKind::CrashLoopExhausted
        } else {
            NativeRestartFailureKind::EarlyChildExit
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn failure(
        &self,
        attempt: u64,
        reason: NativeRestartReason,
        old_child_pid: u32,
        new_child_pid: Option<u32>,
        artifact: &NativeExecutableArtifact,
        handoff: Option<&NativeChildHandoff>,
        kind: NativeRestartFailureKind,
        message: String,
        started: Instant,
    ) -> NativeRestartFailure {
        let evidence_path = self.evidence_path(attempt);
        let write_error = write_failed_evidence(
            &evidence_path,
            FailedRestartEvidence {
                session_id: &self.session_id,
                attempt,
                restart_reason: reason,
                target_label: &self.target_label,
                artifact,
                old_child_pid,
                new_child_pid,
                handoff,
                kind,
                message: &message,
                elapsed: started.elapsed(),
            },
        )
        .err();
        NativeRestartFailure {
            kind,
            message: match write_error {
                Some(write_error) => {
                    format!("{message}; failed to write restart evidence: {write_error}")
                }
                None => message,
            },
            evidence_path,
        }
    }

    fn evidence_path(&self, attempt: u64) -> PathBuf {
        self.artifact_dir.join(format!("restart-{attempt}.json"))
    }
}

fn terminate_replacement(child: &mut Child) {
    if child.try_wait().ok().flatten().is_none() {
        let _ = child.kill();
    }
    let _ = child.wait();
}

fn allocate_session_id(target_label: &str) -> String {
    let timestamp = unix_ns_now();
    let sequence = NEXT_SESSION_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    format!(
        "{}-{}-{timestamp}-{sequence}",
        sanitize_identifier(target_label),
        std::process::id()
    )
}

fn initialize_restart_trigger(path: &Path) -> Result<(), String> {
    if path.is_file() {
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| {
            format!(
                "failed to create native restart trigger directory `{}`: {error}",
                parent.display()
            )
        })?;
    }
    std::fs::write(path, format!("init-{}", unix_ns_now())).map_err(|error| {
        format!(
            "failed to initialize native restart trigger `{}`: {error}",
            path.display()
        )
    })
}

fn sanitize_identifier(value: &str) -> String {
    let mut output = String::with_capacity(value.len().max(1));
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b':' | b'-') {
            output.push(char::from(byte));
        } else {
            output.push('-');
        }
    }
    if output.is_empty() {
        output.push_str("native");
    }
    output
}

fn validate_identifier(field: &str, value: &str) -> Result<(), String> {
    if value.is_empty()
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._:-".contains(&byte))
    {
        return Err(format!("native restart {field} is not a valid identifier"));
    }
    Ok(())
}

fn unix_ns_now() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|duration| duration.as_nanos().min(u64::MAX as u128) as u64)
        .unwrap_or(1)
}
