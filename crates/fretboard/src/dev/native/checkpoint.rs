use std::collections::HashSet;
use std::fs::OpenOptions;
use std::io::{Read as _, Write as _};
use std::path::{Component, Path};

use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

pub const NATIVE_RESTART_REQUEST_PATH_ENV: &str = "FRET_NATIVE_RESTART_REQUEST_PATH";
pub const NATIVE_RESTART_SESSION_ID_ENV: &str = "FRET_NATIVE_RESTART_SESSION_ID";
pub const NATIVE_RESTART_ATTEMPT_ENV: &str = "FRET_NATIVE_RESTART_ATTEMPT";
pub const NATIVE_RESTART_HANDOFF_PATH_ENV: &str = "FRET_NATIVE_RESTART_HANDOFF_PATH";

const SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NativeRestartResetClass {
    ComponentLocalState,
    Focus,
    KernelTextSelection,
    ControlledItemSelection,
    Scroll,
    ActiveDescendant,
    FocusProxy,
    PlatformVirtualCursor,
    DerivedSemanticsState,
    Hover,
    Press,
    PointerCapture,
    Animation,
    TransientOverlay,
    ImePreedit,
    UncheckpointedResourceState,
}

impl NativeRestartResetClass {
    pub const ALL: [Self; 16] = [
        Self::ComponentLocalState,
        Self::Focus,
        Self::KernelTextSelection,
        Self::ControlledItemSelection,
        Self::Scroll,
        Self::ActiveDescendant,
        Self::FocusProxy,
        Self::PlatformVirtualCursor,
        Self::DerivedSemanticsState,
        Self::Hover,
        Self::Press,
        Self::PointerCapture,
        Self::Animation,
        Self::TransientOverlay,
        Self::ImePreedit,
        Self::UncheckpointedResourceState,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NativeRestartReason {
    SourceChanged,
    ChildCrash,
    RuntimeRecovery,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NativeRestartRequest {
    schema_version: u32,
    session_id: String,
    attempt: u64,
    requested_at_unix_ns: u64,
    reason: NativeRestartReason,
    acknowledgement_file: String,
    checkpoint_file: String,
}

impl NativeRestartRequest {
    pub fn new(
        session_id: impl Into<String>,
        attempt: u64,
        requested_at_unix_ns: u64,
        reason: NativeRestartReason,
        acknowledgement_file: impl Into<String>,
        checkpoint_file: impl Into<String>,
    ) -> Result<Self, String> {
        let request = Self {
            schema_version: SCHEMA_VERSION,
            session_id: session_id.into(),
            attempt,
            requested_at_unix_ns,
            reason,
            acknowledgement_file: acknowledgement_file.into(),
            checkpoint_file: checkpoint_file.into(),
        };
        request.validate()?;
        Ok(request)
    }

    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    pub const fn attempt(&self) -> u64 {
        self.attempt
    }

    pub const fn reason(&self) -> NativeRestartReason {
        self.reason
    }

    pub fn acknowledgement_file(&self) -> &str {
        &self.acknowledgement_file
    }

    pub fn checkpoint_file(&self) -> &str {
        &self.checkpoint_file
    }

    pub fn write_once(&self, path: &Path) -> Result<(), String> {
        self.validate()?;
        write_json_once(path, self)
    }

    pub fn read(path: &Path) -> Result<Self, String> {
        let bytes = std::fs::read(path).map_err(|error| {
            format!(
                "failed to read restart request `{}`: {error}",
                path.display()
            )
        })?;
        let request: Self = serde_json::from_slice(&bytes)
            .map_err(|error| format!("invalid restart request `{}`: {error}", path.display()))?;
        request.validate()?;
        Ok(request)
    }

    fn validate(&self) -> Result<(), String> {
        if self.schema_version != SCHEMA_VERSION {
            return Err(format!(
                "native restart request schema_version must be {SCHEMA_VERSION}"
            ));
        }
        validate_identifier("session_id", &self.session_id)?;
        if self.attempt == 0 || self.requested_at_unix_ns == 0 {
            return Err(
                "native restart request attempt and timestamp must be non-zero".to_string(),
            );
        }
        validate_relative_file_name("acknowledgement_file", &self.acknowledgement_file)?;
        validate_relative_file_name("checkpoint_file", &self.checkpoint_file)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum NativeCheckpointEvidence {
    Captured {
        artifact: String,
        sha256: String,
        resource_snapshots: usize,
        window_attachments: usize,
    },
    Unavailable {
        reason: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeCheckpointArtifact {
    artifact: String,
    sha256: String,
    resource_snapshots: usize,
    window_attachments: usize,
}

impl NativeCheckpointArtifact {
    pub fn new(
        artifact: impl Into<String>,
        sha256: impl Into<String>,
        resource_snapshots: usize,
        window_attachments: usize,
    ) -> Result<Self, String> {
        let artifact = Self {
            artifact: artifact.into(),
            sha256: sha256.into(),
            resource_snapshots,
            window_attachments,
        };
        validate_relative_file_name("checkpoint artifact", &artifact.artifact)?;
        validate_sha256(&artifact.sha256)?;
        Ok(artifact)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NativeShutdownDisposition {
    Clean,
    CompletedWithFailure,
    RetainedAtProcessBoundary,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NativeRecoveryHandoff {
    schema_version: u32,
    session_id: String,
    attempt: u64,
    child_pid: u32,
    checkpoint: NativeCheckpointEvidence,
    shutdown: NativeShutdownDisposition,
    reset_classes: Vec<NativeRestartResetClass>,
    first_failure: String,
    outcome: String,
}

impl NativeRecoveryHandoff {
    pub fn unavailable(
        session_id: impl Into<String>,
        attempt: u64,
        child_pid: u32,
        reason: impl Into<String>,
        shutdown: NativeShutdownDisposition,
        first_failure: impl Into<String>,
    ) -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            session_id: session_id.into(),
            attempt,
            child_pid,
            checkpoint: NativeCheckpointEvidence::Unavailable {
                reason: reason.into(),
            },
            shutdown,
            reset_classes: NativeRestartResetClass::ALL.to_vec(),
            first_failure: first_failure.into(),
            outcome: "ready".to_string(),
        }
    }

    pub fn captured(
        session_id: impl Into<String>,
        attempt: u64,
        child_pid: u32,
        checkpoint: NativeCheckpointArtifact,
        shutdown: NativeShutdownDisposition,
        first_failure: impl Into<String>,
    ) -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            session_id: session_id.into(),
            attempt,
            child_pid,
            checkpoint: NativeCheckpointEvidence::Captured {
                artifact: checkpoint.artifact,
                sha256: checkpoint.sha256,
                resource_snapshots: checkpoint.resource_snapshots,
                window_attachments: checkpoint.window_attachments,
            },
            shutdown,
            reset_classes: NativeRestartResetClass::ALL.to_vec(),
            first_failure: first_failure.into(),
            outcome: "ready".to_string(),
        }
    }

    pub fn checkpoint(&self) -> &NativeCheckpointEvidence {
        &self.checkpoint
    }

    pub const fn shutdown(&self) -> NativeShutdownDisposition {
        self.shutdown
    }

    pub fn reset_classes(&self) -> &[NativeRestartResetClass] {
        &self.reset_classes
    }

    pub fn first_failure(&self) -> &str {
        &self.first_failure
    }

    pub fn write_terminal(&self, path: &Path) -> Result<(), String> {
        write_json_terminal(path, self)
    }

    pub(super) fn read_validated(
        path: &Path,
        artifact_dir: &Path,
        expected_session: &str,
        expected_attempt: u64,
        expected_child_pid: u32,
    ) -> Result<Self, String> {
        let bytes = std::fs::read(path).map_err(|error| {
            format!(
                "failed to read recovery handoff `{}`: {error}",
                path.display()
            )
        })?;
        let handoff: Self = serde_json::from_slice(&bytes)
            .map_err(|error| format!("invalid recovery handoff `{}`: {error}", path.display()))?;
        handoff.validate(
            artifact_dir,
            expected_session,
            expected_attempt,
            expected_child_pid,
        )?;
        Ok(handoff)
    }

    fn validate(
        &self,
        artifact_dir: &Path,
        expected_session: &str,
        expected_attempt: u64,
        expected_child_pid: u32,
    ) -> Result<(), String> {
        if self.schema_version != SCHEMA_VERSION
            || self.session_id != expected_session
            || self.attempt != expected_attempt
            || self.child_pid != expected_child_pid
            || self.outcome != "ready"
        {
            return Err("recovery handoff does not match the active restart attempt".to_string());
        }
        validate_identifier("session_id", &self.session_id)?;
        if self.attempt == 0 || self.child_pid == 0 || self.first_failure.trim().is_empty() {
            return Err("recovery handoff contains an invalid required field".to_string());
        }
        let reset_classes: HashSet<_> = self.reset_classes.iter().copied().collect();
        if self.reset_classes.len() != NativeRestartResetClass::ALL.len()
            || NativeRestartResetClass::ALL
                .iter()
                .any(|class| !reset_classes.contains(class))
        {
            return Err("recovery handoff must name the complete restart reset matrix".to_string());
        }
        match &self.checkpoint {
            NativeCheckpointEvidence::Captured {
                artifact,
                sha256,
                resource_snapshots: _,
                window_attachments: _,
            } => {
                validate_relative_file_name("checkpoint artifact", artifact)?;
                validate_sha256(sha256)?;
                let checkpoint_path = artifact_dir.join(artifact);
                let observed = sha256_file(&checkpoint_path)?;
                if observed != *sha256 {
                    return Err(format!(
                        "checkpoint digest mismatch: expected {sha256}, observed {observed}"
                    ));
                }
            }
            NativeCheckpointEvidence::Unavailable { reason } if reason.trim().is_empty() => {
                return Err("unavailable checkpoint must carry a reason".to_string());
            }
            NativeCheckpointEvidence::Unavailable { .. } => {}
        }
        Ok(())
    }
}

fn validate_identifier(field: &str, value: &str) -> Result<(), String> {
    if value.is_empty()
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._:-".contains(&byte))
    {
        return Err(format!(
            "native restart {field} must use ASCII [A-Za-z0-9._:-]"
        ));
    }
    Ok(())
}

fn validate_relative_file_name(field: &str, value: &str) -> Result<(), String> {
    let path = Path::new(value);
    if value.is_empty()
        || path.is_absolute()
        || path.components().count() != 1
        || !matches!(path.components().next(), Some(Component::Normal(_)))
    {
        return Err(format!(
            "native restart {field} must be one relative file name"
        ));
    }
    Ok(())
}

fn validate_sha256(value: &str) -> Result<(), String> {
    if value.len() != 64
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || matches!(byte, b'a'..=b'f'))
    {
        return Err("native restart sha256 must be 64 lowercase hex digits".to_string());
    }
    Ok(())
}

fn sha256_file(path: &Path) -> Result<String, String> {
    let mut file = std::fs::File::open(path)
        .map_err(|error| format!("failed to open checkpoint `{}`: {error}", path.display()))?;
    let mut digest = Sha256::new();
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|error| format!("failed to hash checkpoint `{}`: {error}", path.display()))?;
        if read == 0 {
            break;
        }
        digest.update(&buffer[..read]);
    }
    Ok(format!("{:x}", digest.finalize()))
}

fn write_json_once<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(value).map_err(|error| error.to_string())?;
    let temporary = temporary_path(path);
    let result = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
            .map_err(|error| {
                format!(
                    "failed to create restart protocol file `{}`: {error}",
                    temporary.display()
                )
            })?;
        file.write_all(&bytes).map_err(|error| error.to_string())?;
        file.sync_all().map_err(|error| error.to_string())?;
        drop(file);
        std::fs::hard_link(&temporary, path).map_err(|error| {
            format!(
                "failed to publish restart protocol file `{}`: {error}",
                path.display()
            )
        })
    })();
    let _ = std::fs::remove_file(&temporary);
    result
}

fn write_json_terminal<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(value).map_err(|error| error.to_string())?;
    let temporary = temporary_path(path);
    let result = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
            .map_err(|error| error.to_string())?;
        file.write_all(&bytes).map_err(|error| error.to_string())?;
        file.sync_all().map_err(|error| error.to_string())?;
        drop(file);
        std::fs::hard_link(&temporary, path).map_err(|error| {
            format!(
                "failed to publish terminal recovery handoff `{}`: {error}",
                path.display()
            )
        })
    })();
    let _ = std::fs::remove_file(&temporary);
    result
}

fn temporary_path(path: &Path) -> std::path::PathBuf {
    let mut file_name = path.file_name().unwrap_or_default().to_os_string();
    file_name.push(format!(".{}.tmp", std::process::id()));
    path.with_file_name(file_name)
}
