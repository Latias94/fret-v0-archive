use std::fs::{File, OpenOptions};
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};

use sha2::{Digest as _, Sha256};

/// Immutable identity of one executable produced by a successful native build.
///
/// The supervisor rechecks this identity immediately before spawn so a later filesystem write
/// cannot silently substitute a different artifact after the build has been accepted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeExecutableArtifact {
    path: PathBuf,
    size_bytes: u64,
    sha256: String,
}

impl NativeExecutableArtifact {
    pub fn capture(path: &Path) -> Result<Self, String> {
        if !path.is_file() {
            return Err(format!(
                "expected built executable at `{}` but it was not found",
                path.display()
            ));
        }
        let path = path.canonicalize().map_err(|error| {
            format!(
                "failed to resolve built executable `{}`: {error}",
                path.display()
            )
        })?;
        let metadata = std::fs::metadata(&path).map_err(|error| {
            format!(
                "failed to inspect built executable `{}`: {error}",
                path.display()
            )
        })?;
        let mut file = File::open(&path).map_err(|error| {
            format!(
                "failed to open built executable `{}`: {error}",
                path.display()
            )
        })?;
        let mut digest = Sha256::new();
        let mut buffer = [0_u8; 64 * 1024];
        loop {
            let read = file.read(&mut buffer).map_err(|error| {
                format!(
                    "failed to hash built executable `{}`: {error}",
                    path.display()
                )
            })?;
            if read == 0 {
                break;
            }
            digest.update(&buffer[..read]);
        }
        Ok(Self {
            path,
            size_bytes: metadata.len(),
            sha256: format!("{:x}", digest.finalize()),
        })
    }

    pub fn verify_current(&self) -> Result<(), String> {
        let current = Self::capture(&self.path)?;
        if current == *self {
            Ok(())
        } else {
            Err(format!(
                "built executable changed after acceptance: expected sha256={} size={}, observed sha256={} size={}",
                self.sha256, self.size_bytes, current.sha256, current.size_bytes
            ))
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub const fn size_bytes(&self) -> u64 {
        self.size_bytes
    }

    pub fn sha256(&self) -> &str {
        &self.sha256
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeBuildFailureKind {
    BuildProcessFailed,
    BuildFailed,
    BuiltExecutableUnavailable,
    CurrentChildStatusUnavailable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeBuildFailure {
    kind: NativeBuildFailureKind,
    message: String,
    exit_code: Option<i32>,
    current_child_pid: Option<u32>,
    current_child_alive: Option<bool>,
}

impl NativeBuildFailure {
    pub const fn kind(&self) -> NativeBuildFailureKind {
        self.kind
    }

    pub fn message(&self) -> &str {
        &self.message
    }

    pub const fn exit_code(&self) -> Option<i32> {
        self.exit_code
    }

    pub const fn current_child_pid(&self) -> Option<u32> {
        self.current_child_pid
    }

    /// `Some(true)` is the build-failure continuity proof: the supervisor did not stop the
    /// current child before or during the failed replacement build.
    pub const fn current_child_alive(&self) -> Option<bool> {
        self.current_child_alive
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeBuildReady {
    artifact: NativeExecutableArtifact,
    current_child_pid: Option<u32>,
    current_child_alive: Option<bool>,
}

impl NativeBuildReady {
    pub fn artifact(&self) -> &NativeExecutableArtifact {
        &self.artifact
    }

    pub fn into_artifact(self) -> NativeExecutableArtifact {
        self.artifact
    }

    pub const fn current_child_pid(&self) -> Option<u32> {
        self.current_child_pid
    }

    pub const fn current_child_alive(&self) -> Option<bool> {
        self.current_child_alive
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NativeBuildOutcome {
    Ready(NativeBuildReady),
    Failed(NativeBuildFailure),
}

pub(super) fn build_candidate(
    command: &mut Command,
    executable: &Path,
    staged_executable: &Path,
    mut current_child: Option<&mut Child>,
) -> NativeBuildOutcome {
    let current_child_pid = current_child.as_ref().map(|child| child.id());
    let status = match command.status() {
        Ok(status) => status,
        Err(error) => {
            return NativeBuildOutcome::Failed(NativeBuildFailure {
                kind: NativeBuildFailureKind::BuildProcessFailed,
                message: error.to_string(),
                exit_code: None,
                current_child_pid,
                current_child_alive: child_alive(&mut current_child).ok().flatten(),
            });
        }
    };
    let current_child_alive = match child_alive(&mut current_child) {
        Ok(alive) => alive,
        Err(error) => {
            return NativeBuildOutcome::Failed(NativeBuildFailure {
                kind: NativeBuildFailureKind::CurrentChildStatusUnavailable,
                message: error,
                exit_code: status.code(),
                current_child_pid,
                current_child_alive: None,
            });
        }
    };
    if !status.success() {
        return NativeBuildOutcome::Failed(NativeBuildFailure {
            kind: NativeBuildFailureKind::BuildFailed,
            message: format!("build exited with status: {status}"),
            exit_code: status.code(),
            current_child_pid,
            current_child_alive,
        });
    }
    match stage_executable(executable, staged_executable) {
        Ok(artifact) => NativeBuildOutcome::Ready(NativeBuildReady {
            artifact,
            current_child_pid,
            current_child_alive,
        }),
        Err(message) => NativeBuildOutcome::Failed(NativeBuildFailure {
            kind: NativeBuildFailureKind::BuiltExecutableUnavailable,
            message,
            exit_code: status.code(),
            current_child_pid,
            current_child_alive,
        }),
    }
}

fn stage_executable(source: &Path, destination: &Path) -> Result<NativeExecutableArtifact, String> {
    if !source.is_file() {
        return Err(format!(
            "expected built executable at `{}` but it was not found",
            source.display()
        ));
    }
    if destination.exists() {
        return Err(format!(
            "staged executable destination already exists: `{}`",
            destination.display()
        ));
    }
    let mut temporary_name = destination
        .file_name()
        .ok_or_else(|| "staged executable path has no file name".to_string())?
        .to_os_string();
    temporary_name.push(format!(".{}.tmp", std::process::id()));
    let temporary = destination.with_file_name(temporary_name);
    let result = (|| {
        std::fs::copy(source, &temporary).map_err(|error| {
            format!(
                "failed to stage built executable `{}` as `{}`: {error}",
                source.display(),
                temporary.display()
            )
        })?;
        OpenOptions::new()
            .read(true)
            .write(true)
            .open(&temporary)
            .and_then(|file| file.sync_all())
            .map_err(|error| {
                format!(
                    "failed to sync staged executable `{}`: {error}",
                    temporary.display()
                )
            })?;
        std::fs::hard_link(&temporary, destination).map_err(|error| {
            format!(
                "failed to publish staged executable `{}`: {error}",
                destination.display()
            )
        })?;
        NativeExecutableArtifact::capture(destination)
    })();
    let _ = std::fs::remove_file(&temporary);
    result
}

fn child_alive(child: &mut Option<&mut Child>) -> Result<Option<bool>, String> {
    child
        .as_mut()
        .map(|child| {
            child
                .try_wait()
                .map(|status| status.is_none())
                .map_err(|error| error.to_string())
        })
        .transpose()
}
