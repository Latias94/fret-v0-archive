use std::ffi::OsString;
use std::fmt;
use std::fs::OpenOptions;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use fret_core::{AppWindowId, FrameId};
use slotmap::Key as _;

const ACK_PATH_ENV: &str = "FRET_DEV_LOOP_PROBE_ACK_PATH";
const SESSION_ID_ENV: &str = "FRET_DEV_LOOP_PROBE_SESSION_ID";
const RUN_ID_ENV: &str = "FRET_DEV_LOOP_PROBE_RUN_ID";
const SAMPLE_ID_ENV: &str = "FRET_DEV_LOOP_PROBE_SAMPLE_ID";
const SAVED_AT_UNIX_NS_ENV: &str = "FRET_DEV_LOOP_PROBE_SAVED_AT_UNIX_NS";
const MODE_ENV: &str = "FRET_DEV_LOOP_PROBE_MODE";
const CASE_ID_ENV: &str = "FRET_DEV_LOOP_PROBE_CASE_ID";
const SOURCE_DIGEST_ENV: &str = "FRET_DEV_LOOP_PROBE_SOURCE_DIGEST";

const ALL_ENV_NAMES: [&str; 8] = [
    ACK_PATH_ENV,
    SESSION_ID_ENV,
    RUN_ID_ENV,
    SAMPLE_ID_ENV,
    SAVED_AT_UNIX_NS_ENV,
    MODE_ENV,
    CASE_ID_ENV,
    SOURCE_DIGEST_ENV,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ProbeMode {
    SupervisedRestart,
    InProcessPatch,
}

impl ProbeMode {
    fn parse(value: &str) -> Result<Self, ProbeConfigError> {
        match value {
            "supervised_restart" => Ok(Self::SupervisedRestart),
            "in_process_patch" => Ok(Self::InProcessPatch),
            _ => Err(ProbeConfigError::invalid(
                MODE_ENV,
                "expected supervised_restart or in_process_patch",
            )),
        }
    }

    const fn as_str(self) -> &'static str {
        match self {
            Self::SupervisedRestart => "supervised_restart",
            Self::InProcessPatch => "in_process_patch",
        }
    }
}

#[derive(Debug)]
pub(super) struct PendingCommittedFrameProbe {
    ack_path: PathBuf,
    session_id: String,
    run_id: u64,
    sample_id: u64,
    saved_at_unix_ns: u64,
    mode: ProbeMode,
    case_id: String,
    source_digest: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct CommittedFrameProbeInput {
    pub(super) present_returned_at_unix_ns: u64,
    pub(super) committed_frame_id: FrameId,
    pub(super) window: AppWindowId,
}

impl PendingCommittedFrameProbe {
    pub(super) fn from_env() -> Option<Self> {
        match Self::from_lookup(|name| std::env::var_os(name)) {
            Ok(Some(probe)) => {
                eprintln!(
                    "Committed-frame probe: armed session={} sample={} run={} candidate={}",
                    probe.session_id,
                    probe.sample_id,
                    probe.run_id,
                    probe.ack_path.display()
                );
                Some(probe)
            }
            Ok(None) => None,
            Err(error) => {
                eprintln!("error: committed-frame probe rejected: {error}");
                tracing::warn!(
                    error = %error,
                    "committed-frame probe disabled because its environment tuple is invalid"
                );
                None
            }
        }
    }

    fn from_lookup(
        mut lookup: impl FnMut(&str) -> Option<OsString>,
    ) -> Result<Option<Self>, ProbeConfigError> {
        let mut values = Vec::with_capacity(ALL_ENV_NAMES.len());
        for name in ALL_ENV_NAMES {
            values.push((name, lookup(name)));
        }

        if values.iter().all(|(_, value)| value.is_none()) {
            return Ok(None);
        }

        let mut take_required = |name: &'static str| -> Result<OsString, ProbeConfigError> {
            values
                .iter_mut()
                .find(|(candidate, _)| *candidate == name)
                .and_then(|(_, value)| value.take())
                .ok_or(ProbeConfigError::Missing { name })
        };

        let ack_path = PathBuf::from(take_required(ACK_PATH_ENV)?);
        validate_ack_path(&ack_path)?;

        let session_id = parse_identifier(SESSION_ID_ENV, take_required(SESSION_ID_ENV)?)?;
        let run_id = parse_nonzero_u64(RUN_ID_ENV, take_required(RUN_ID_ENV)?)?;
        let sample_id = parse_nonzero_u64(SAMPLE_ID_ENV, take_required(SAMPLE_ID_ENV)?)?;
        let saved_at_unix_ns =
            parse_nonzero_u64(SAVED_AT_UNIX_NS_ENV, take_required(SAVED_AT_UNIX_NS_ENV)?)?;

        let mode = ProbeMode::parse(&parse_utf8(MODE_ENV, take_required(MODE_ENV)?)?)?;
        let case_id = parse_identifier(CASE_ID_ENV, take_required(CASE_ID_ENV)?)?;
        let source_digest = parse_source_digest(take_required(SOURCE_DIGEST_ENV)?)?;

        Ok(Some(Self {
            ack_path,
            session_id,
            run_id,
            sample_id,
            saved_at_unix_ns,
            mode,
            case_id,
            source_digest,
        }))
    }

    fn write_ack(&self, input: CommittedFrameProbeInput) -> Result<(), ProbeWriteError> {
        if input.present_returned_at_unix_ns == 0 {
            return Err(ProbeWriteError::InvalidPresentTime(
                "present timestamp is zero",
            ));
        }
        let payload = format!(
            concat!(
                "{{\"schema_version\":1,",
                "\"session_id\":\"{}\",",
                "\"run_id\":{},",
                "\"sample_id\":{},",
                "\"mode\":\"{}\",",
                "\"case_id\":\"{}\",",
                "\"source_digest\":\"{}\",",
                "\"saved_at_unix_ns\":{},",
                "\"present_returned_at_unix_ns\":{},",
                "\"committed_frame_id\":{},",
                "\"window_id\":{},",
                "\"child_pid\":{},",
                "\"outcome\":\"committed\"}}\n"
            ),
            self.session_id,
            self.run_id,
            self.sample_id,
            self.mode.as_str(),
            self.case_id,
            self.source_digest,
            self.saved_at_unix_ns,
            input.present_returned_at_unix_ns,
            input.committed_frame_id.0,
            input.window.data().as_ffi(),
            std::process::id(),
        );

        write_atomic(
            &self.ack_path,
            payload.as_bytes(),
            self.run_id,
            self.sample_id,
        )
    }
}

pub(super) fn acknowledge_first_committed_frame(
    pending: &mut Option<PendingCommittedFrameProbe>,
    input: CommittedFrameProbeInput,
) {
    let Some(probe) = pending.take() else {
        return;
    };

    match probe.write_ack(input) {
        Ok(()) => {
            eprintln!(
                "Committed-frame probe: candidate published session={} sample={} run={} frame={}",
                probe.session_id, probe.sample_id, probe.run_id, input.committed_frame_id.0
            );
        }
        Err(error) => {
            eprintln!(
                "error: committed-frame probe candidate failed session={} sample={} run={}: {error}",
                probe.session_id, probe.sample_id, probe.run_id
            );
            tracing::warn!(
                error = %error,
                session_id = %probe.session_id,
                run_id = probe.run_id,
                sample_id = probe.sample_id,
                ack_path = %probe.ack_path.display(),
                "failed to publish committed-frame probe acknowledgement"
            );
        }
    }
}

fn validate_ack_path(path: &Path) -> Result<(), ProbeConfigError> {
    if !path.is_absolute() {
        return Err(ProbeConfigError::invalid(
            ACK_PATH_ENV,
            "path must be absolute",
        ));
    }
    if path.file_name().is_none() {
        return Err(ProbeConfigError::invalid(
            ACK_PATH_ENV,
            "path must name an acknowledgement file",
        ));
    }
    let Some(parent) = path.parent() else {
        return Err(ProbeConfigError::invalid(
            ACK_PATH_ENV,
            "path has no parent directory",
        ));
    };
    if !parent.is_dir() {
        return Err(ProbeConfigError::invalid(
            ACK_PATH_ENV,
            "parent directory does not exist",
        ));
    }
    match path.try_exists() {
        Ok(false) => Ok(()),
        Ok(true) => Err(ProbeConfigError::invalid(
            ACK_PATH_ENV,
            "acknowledgement path already exists",
        )),
        Err(_) => Err(ProbeConfigError::invalid(
            ACK_PATH_ENV,
            "acknowledgement path cannot be inspected",
        )),
    }
}

fn parse_identifier(name: &'static str, value: OsString) -> Result<String, ProbeConfigError> {
    let value = parse_utf8(name, value)?;
    if value.is_empty()
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b':' | b'-'))
    {
        return Err(ProbeConfigError::invalid(
            name,
            "identifier must match ASCII [A-Za-z0-9._:-]+",
        ));
    }
    Ok(value)
}

fn parse_source_digest(value: OsString) -> Result<String, ProbeConfigError> {
    let value = parse_utf8(SOURCE_DIGEST_ENV, value)?;
    if value.len() != 64
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || matches!(byte, b'a'..=b'f'))
    {
        return Err(ProbeConfigError::invalid(
            SOURCE_DIGEST_ENV,
            "digest must contain exactly 64 lowercase hexadecimal characters",
        ));
    }
    Ok(value)
}

fn parse_nonzero_u64(name: &'static str, value: OsString) -> Result<u64, ProbeConfigError> {
    let value = parse_utf8(name, value)?;
    value
        .parse::<u64>()
        .ok()
        .filter(|value| *value != 0)
        .ok_or_else(|| ProbeConfigError::invalid(name, "expected a non-zero unsigned integer"))
}

fn parse_utf8(name: &'static str, value: OsString) -> Result<String, ProbeConfigError> {
    value
        .into_string()
        .map_err(|_| ProbeConfigError::invalid(name, "value must be valid UTF-8"))
}

fn write_atomic(
    destination: &Path,
    payload: &[u8],
    run_id: u64,
    sample_id: u64,
) -> Result<(), ProbeWriteError> {
    let Some(file_name) = destination.file_name() else {
        return Err(ProbeWriteError::MissingDestinationFileName);
    };
    let mut temporary_name = file_name.to_os_string();
    temporary_name.push(format!(
        ".{}.{}.{}.tmp",
        std::process::id(),
        run_id,
        sample_id
    ));
    let temporary = destination.with_file_name(temporary_name);

    let result = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
            .map_err(|source| ProbeWriteError::Io {
                operation: "create temporary acknowledgement",
                source,
            })?;
        file.write_all(payload)
            .map_err(|source| ProbeWriteError::Io {
                operation: "write temporary acknowledgement",
                source,
            })?;
        file.sync_all().map_err(|source| ProbeWriteError::Io {
            operation: "sync temporary acknowledgement",
            source,
        })?;
        drop(file);

        std::fs::hard_link(&temporary, destination).map_err(|source| {
            if source.kind() == std::io::ErrorKind::AlreadyExists {
                ProbeWriteError::DestinationExists
            } else {
                ProbeWriteError::Io {
                    operation: "publish acknowledgement",
                    source,
                }
            }
        })
    })();

    let _ = std::fs::remove_file(&temporary);
    result
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ProbeConfigError {
    Missing {
        name: &'static str,
    },
    Invalid {
        name: &'static str,
        reason: &'static str,
    },
}

impl ProbeConfigError {
    const fn invalid(name: &'static str, reason: &'static str) -> Self {
        Self::Invalid { name, reason }
    }
}

impl fmt::Display for ProbeConfigError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing { name } => write!(formatter, "missing {name}"),
            Self::Invalid { name, reason } => write!(formatter, "invalid {name}: {reason}"),
        }
    }
}

#[derive(Debug)]
enum ProbeWriteError {
    InvalidPresentTime(&'static str),
    MissingDestinationFileName,
    DestinationExists,
    Io {
        operation: &'static str,
        source: std::io::Error,
    },
}

impl fmt::Display for ProbeWriteError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidPresentTime(reason) => formatter.write_str(reason),
            Self::MissingDestinationFileName => {
                formatter.write_str("acknowledgement path has no file name")
            }
            Self::DestinationExists => {
                formatter.write_str("acknowledgement destination already exists")
            }
            Self::Io { operation, source } => write!(formatter, "{operation}: {source}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicU64, Ordering};

    use slotmap::KeyData;

    use super::*;

    static NEXT_TEST_DIR: AtomicU64 = AtomicU64::new(1);

    fn test_dir(label: &str) -> PathBuf {
        let sequence = NEXT_TEST_DIR.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "fret-committed-frame-probe-{label}-{}-{sequence}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("create probe test directory");
        path
    }

    fn valid_values(ack_path: &Path) -> HashMap<&'static str, OsString> {
        HashMap::from([
            (ACK_PATH_ENV, ack_path.as_os_str().to_os_string()),
            (SESSION_ID_ENV, OsString::from("session-1")),
            (RUN_ID_ENV, OsString::from("41")),
            (SAMPLE_ID_ENV, OsString::from("7")),
            (SAVED_AT_UNIX_NS_ENV, OsString::from("1000")),
            (MODE_ENV, OsString::from("supervised_restart")),
            (CASE_ID_ENV, OsString::from("render-once.body:edit")),
            (SOURCE_DIGEST_ENV, OsString::from("a".repeat(64))),
        ])
    }

    fn parse_values(
        values: &HashMap<&'static str, OsString>,
    ) -> Result<Option<PendingCommittedFrameProbe>, ProbeConfigError> {
        PendingCommittedFrameProbe::from_lookup(|name| values.get(name).cloned())
    }

    #[test]
    fn no_probe_environment_is_disabled_without_error() {
        let values = HashMap::new();
        assert!(
            parse_values(&values)
                .expect("empty environment is valid")
                .is_none()
        );
    }

    #[test]
    fn partial_or_invalid_probe_environment_is_rejected() {
        let dir = test_dir("invalid");
        let ack_path = dir.join("ack.json");

        let mut partial = HashMap::new();
        partial.insert(SESSION_ID_ENV, OsString::from("session-1"));
        assert!(parse_values(&partial).is_err());

        let mut invalid_identifier = valid_values(&ack_path);
        invalid_identifier.insert(CASE_ID_ENV, OsString::from("contains space"));
        assert!(parse_values(&invalid_identifier).is_err());

        let mut invalid_digest = valid_values(&ack_path);
        invalid_digest.insert(SOURCE_DIGEST_ENV, OsString::from("A".repeat(64)));
        assert!(parse_values(&invalid_digest).is_err());

        std::fs::remove_dir_all(dir).expect("remove probe test directory");
    }

    #[test]
    fn wall_clock_order_is_correlation_only() {
        let dir = test_dir("wall-correlation");
        let ack_path = dir.join("candidate.json");
        let mut values = valid_values(&ack_path);
        values.insert(SAVED_AT_UNIX_NS_ENV, OsString::from("2001"));
        let probe = parse_values(&values)
            .expect("wall-clock skew must not reject the tuple")
            .expect("configured probe");

        probe
            .write_ack(CommittedFrameProbeInput {
                present_returned_at_unix_ns: 500,
                committed_frame_id: FrameId(1),
                window: AppWindowId::from(KeyData::from_ffi(2)),
            })
            .expect("wall-clock ordering must not reject a committed candidate");

        assert!(ack_path.is_file());
        std::fs::remove_dir_all(dir).expect("remove probe test directory");
    }

    #[test]
    fn acknowledgement_is_atomic_and_has_the_v1_schema() {
        let dir = test_dir("ack");
        let ack_path = dir.join("ack.json");
        let values = valid_values(&ack_path);
        let probe = parse_values(&values)
            .expect("valid environment")
            .expect("configured probe");
        let window = AppWindowId::from(KeyData::from_ffi(55));

        probe
            .write_ack(CommittedFrameProbeInput {
                present_returned_at_unix_ns: 1_500,
                committed_frame_id: FrameId(9),
                window,
            })
            .expect("write acknowledgement");

        let actual = std::fs::read_to_string(&ack_path).expect("read acknowledgement");
        let expected = format!(
            concat!(
                "{{\"schema_version\":1,",
                "\"session_id\":\"session-1\",",
                "\"run_id\":41,",
                "\"sample_id\":7,",
                "\"mode\":\"supervised_restart\",",
                "\"case_id\":\"render-once.body:edit\",",
                "\"source_digest\":\"{}\",",
                "\"saved_at_unix_ns\":1000,",
                "\"present_returned_at_unix_ns\":1500,",
                "\"committed_frame_id\":9,",
                "\"window_id\":{},",
                "\"child_pid\":{},",
                "\"outcome\":\"committed\"}}\n"
            ),
            "a".repeat(64),
            window.data().as_ffi(),
            std::process::id(),
        );
        assert_eq!(actual, expected);

        let entries = std::fs::read_dir(&dir)
            .expect("read probe directory")
            .collect::<Result<Vec<_>, _>>()
            .expect("collect probe directory");
        assert_eq!(entries.len(), 1, "temporary acknowledgement must be gone");
        assert_eq!(entries[0].path(), ack_path);

        std::fs::remove_dir_all(dir).expect("remove probe test directory");
    }

    #[test]
    fn only_the_first_committed_frame_attempts_an_acknowledgement() {
        let dir = test_dir("one-shot");
        let ack_path = dir.join("ack.json");
        let values = valid_values(&ack_path);
        let mut pending = parse_values(&values).expect("valid environment");
        let window = AppWindowId::from(KeyData::from_ffi(8));

        acknowledge_first_committed_frame(
            &mut pending,
            CommittedFrameProbeInput {
                present_returned_at_unix_ns: 1_400,
                committed_frame_id: FrameId(1),
                window,
            },
        );
        assert!(pending.is_none());
        assert!(ack_path.is_file());

        std::fs::remove_file(&ack_path).expect("remove first acknowledgement");
        acknowledge_first_committed_frame(
            &mut pending,
            CommittedFrameProbeInput {
                present_returned_at_unix_ns: 1_500,
                committed_frame_id: FrameId(2),
                window,
            },
        );
        assert!(
            !ack_path.exists(),
            "a later frame must not perform filesystem I/O"
        );

        std::fs::remove_dir_all(dir).expect("remove probe test directory");
    }

    #[test]
    fn acknowledgement_failure_is_non_fatal_and_consumes_the_probe() {
        let dir = test_dir("write-failure");
        let ack_path = dir.join("ack.json");
        let values = valid_values(&ack_path);
        let mut pending = parse_values(&values).expect("valid environment");
        std::fs::write(&ack_path, "stale").expect("create conflicting acknowledgement");

        acknowledge_first_committed_frame(
            &mut pending,
            CommittedFrameProbeInput {
                present_returned_at_unix_ns: 1_400,
                committed_frame_id: FrameId(1),
                window: AppWindowId::from(KeyData::from_ffi(9)),
            },
        );

        assert!(pending.is_none());
        assert_eq!(
            std::fs::read_to_string(&ack_path).expect("read conflicting acknowledgement"),
            "stale"
        );
        let entries = std::fs::read_dir(&dir)
            .expect("read probe directory")
            .collect::<Result<Vec<_>, _>>()
            .expect("collect probe directory");
        assert_eq!(entries.len(), 1, "failed write must clean its temp file");

        std::fs::remove_dir_all(dir).expect("remove probe test directory");
    }
}
