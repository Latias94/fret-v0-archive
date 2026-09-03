use std::path::Path;
use std::process::Child;

use fret_core::time::{Duration, Instant, SystemTime};

use super::checkpoint::{NativeRecoveryHandoff, NativeRestartRequest};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NativeChildHandoff {
    Acknowledged {
        handoff: NativeRecoveryHandoff,
        exit_status: String,
    },
    ExitedWithoutAcknowledgement {
        exit_status: String,
    },
    ForcedAfterGrace {
        handoff: Option<NativeRecoveryHandoff>,
        exit_status: String,
    },
    InvalidAcknowledgement {
        message: String,
        forced: bool,
        exit_status: String,
    },
    AlreadyExited {
        exit_status: String,
    },
}

impl NativeChildHandoff {
    pub fn valid_handoff(&self) -> Option<&NativeRecoveryHandoff> {
        match self {
            Self::Acknowledged { handoff, .. } => Some(handoff),
            Self::ForcedAfterGrace {
                handoff: Some(handoff),
                ..
            } => Some(handoff),
            Self::ExitedWithoutAcknowledgement { .. }
            | Self::ForcedAfterGrace { handoff: None, .. }
            | Self::InvalidAcknowledgement { .. }
            | Self::AlreadyExited { .. } => None,
        }
    }

    pub const fn forced(&self) -> bool {
        matches!(
            self,
            Self::ForcedAfterGrace { .. } | Self::InvalidAcknowledgement { forced: true, .. }
        )
    }
}

pub(super) struct NativeHandoffRequest<'a> {
    pub(super) request: &'a NativeRestartRequest,
    pub(super) request_path: &'a Path,
    pub(super) acknowledgement_path: &'a Path,
    pub(super) artifact_dir: &'a Path,
    pub(super) restart_trigger_path: &'a Path,
    pub(super) grace_period: Duration,
    pub(super) poll_interval: Duration,
}

pub(super) fn request_child_handoff(
    child: &mut Child,
    input: NativeHandoffRequest<'_>,
) -> Result<NativeChildHandoff, String> {
    if let Some(status) = child.try_wait().map_err(|error| error.to_string())? {
        return Ok(NativeChildHandoff::AlreadyExited {
            exit_status: status.to_string(),
        });
    }
    if input.acknowledgement_path.exists() {
        return Err(format!(
            "recovery acknowledgement path already exists: {}",
            input.acknowledgement_path.display()
        ));
    }

    input.request.write_once(input.request_path)?;
    poke_restart_trigger(input.restart_trigger_path, input.request.attempt())?;

    let started = Instant::now();
    let mut valid_handoff = None;
    let mut invalid_handoff = None;
    loop {
        if valid_handoff.is_none()
            && invalid_handoff.is_none()
            && input.acknowledgement_path.is_file()
        {
            match NativeRecoveryHandoff::read_validated(
                input.acknowledgement_path,
                input.artifact_dir,
                input.request.session_id(),
                input.request.attempt(),
                child.id(),
            ) {
                Ok(handoff) => valid_handoff = Some(handoff),
                Err(error) => invalid_handoff = Some(error),
            }
        }

        if let Some(status) = child.try_wait().map_err(|error| error.to_string())? {
            let exit_status = status.to_string();
            return if let Some(handoff) = valid_handoff {
                Ok(NativeChildHandoff::Acknowledged {
                    handoff,
                    exit_status,
                })
            } else if let Some(message) = invalid_handoff {
                Ok(NativeChildHandoff::InvalidAcknowledgement {
                    message,
                    forced: false,
                    exit_status,
                })
            } else {
                Ok(NativeChildHandoff::ExitedWithoutAcknowledgement { exit_status })
            };
        }

        if started.elapsed() >= input.grace_period {
            break;
        }
        std::thread::sleep(input.poll_interval);
    }

    force_terminate(child)?;
    let status = child.wait().map_err(|error| error.to_string())?;
    let exit_status = status.to_string();
    if let Some(message) = invalid_handoff {
        return Ok(NativeChildHandoff::InvalidAcknowledgement {
            message,
            forced: true,
            exit_status,
        });
    }
    Ok(NativeChildHandoff::ForcedAfterGrace {
        handoff: valid_handoff,
        exit_status,
    })
}

fn force_terminate(child: &mut Child) -> Result<(), String> {
    match child.kill() {
        Ok(()) => Ok(()),
        Err(error) => match child.try_wait() {
            Ok(Some(_)) => Ok(()),
            Ok(None) => Err(format!(
                "failed to force-terminate child pid {}: {error}",
                child.id()
            )),
            Err(status_error) => Err(format!(
                "failed to force-terminate child pid {}: {error}; status check also failed: {status_error}",
                child.id()
            )),
        },
    }
}

fn poke_restart_trigger(path: &Path, attempt: u64) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let timestamp = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    std::fs::write(path, format!("restart-{attempt}-{timestamp}"))
        .map_err(|error| error.to_string())
}
