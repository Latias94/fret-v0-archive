use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use fretboard::dev::native::{
    NATIVE_RESTART_REQUEST_PATH_ENV, NativeBuildFailureKind, NativeBuildOutcome,
    NativeCheckpointArtifact, NativeCheckpointEvidence, NativeExecutableArtifact,
    NativeLaunchCommand, NativeRecoveryHandoff, NativeRestartBudget, NativeRestartFailureKind,
    NativeRestartReason, NativeRestartRequest, NativeRestartSupervisor, NativeShutdownDisposition,
};
use serde_json::json;
use sha2::{Digest as _, Sha256};

const HELPER_ENV: &str = "FRETBOARD_NATIVE_RESTART_TEST_HELPER";
const BUILD_SOURCE_ENV: &str = "FRETBOARD_NATIVE_RESTART_BUILD_SOURCE";
const BUILD_OUTPUT_ENV: &str = "FRETBOARD_NATIVE_RESTART_BUILD_OUTPUT";

fn temp_dir(label: &str) -> PathBuf {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system time after epoch")
        .as_nanos();
    let path = std::env::temp_dir().join(format!(
        "fretboard-native-restart-{label}-{}-{nonce}",
        std::process::id()
    ));
    std::fs::create_dir_all(&path).expect("create test directory");
    path
}

fn budget(max_fast_crashes: usize) -> NativeRestartBudget {
    NativeRestartBudget::new(
        Duration::from_millis(150),
        Duration::from_millis(300),
        Duration::from_millis(5),
        Duration::from_secs(5),
        Duration::from_secs(1),
        max_fast_crashes,
    )
    .expect("valid test budget")
}

fn supervisor(root: &Path, max_fast_crashes: usize) -> NativeRestartSupervisor {
    NativeRestartSupervisor::new_in_artifact_dir(
        root.join("artifacts"),
        root.join("watch-restart.touch"),
        "fixture",
        format!("fixture-{}", std::process::id()),
        budget(max_fast_crashes),
    )
    .expect("create supervisor")
}

fn helper_launch(artifact: &NativeExecutableArtifact, mode: &str) -> NativeLaunchCommand {
    let mut launch = NativeLaunchCommand::new(
        artifact,
        std::env::current_dir().expect("current directory"),
    );
    launch
        .args(["--exact", "native_restart_helper", "--nocapture"])
        .env(HELPER_ENV, mode);
    launch
}

fn helper_launch_in_dir(
    artifact: &NativeExecutableArtifact,
    mode: &str,
    current_dir: &Path,
) -> NativeLaunchCommand {
    let mut launch = NativeLaunchCommand::new(artifact, current_dir);
    launch
        .args(["--exact", "native_restart_helper", "--nocapture"])
        .env(HELPER_ENV, mode);
    launch
}

fn helper_command(mode: &str) -> Command {
    let mut command = Command::new(std::env::current_exe().expect("test executable"));
    command
        .args(["--exact", "native_restart_helper", "--nocapture"])
        .env(HELPER_ENV, mode);
    command
}

fn build_staged_artifact(
    supervisor: &mut NativeRestartSupervisor,
    root: &Path,
    current_child: &mut Child,
) -> NativeExecutableArtifact {
    let source = std::env::current_exe().expect("test executable");
    let output = root.join(source.file_name().expect("test executable file name"));
    let mut build = helper_command("build-copy");
    build
        .env(BUILD_SOURCE_ENV, &source)
        .env(BUILD_OUTPUT_ENV, &output);
    let NativeBuildOutcome::Ready(ready) =
        supervisor.build_candidate(&mut build, &output, Some(current_child))
    else {
        panic!("the injected build must produce a staged executable");
    };
    assert_eq!(ready.current_child_pid(), Some(current_child.id()));
    assert_eq!(ready.current_child_alive(), Some(true));
    let artifact = ready.into_artifact();
    assert!(artifact.path().starts_with(supervisor.artifact_dir()));
    assert_ne!(artifact.path(), source);
    artifact
}

fn spawn_old_child(
    supervisor: &NativeRestartSupervisor,
    artifact: &NativeExecutableArtifact,
    mode: &str,
) -> Child {
    supervisor
        .launch_initial(artifact, &helper_launch(artifact, mode))
        .expect("launch old child")
}

fn stop_child(child: &mut Child) {
    if child.try_wait().ok().flatten().is_none() {
        let _ = child.kill();
    }
    let _ = child.wait();
}

#[test]
fn failed_build_leaves_the_current_child_running() {
    let root = temp_dir("build-continuity");
    let mut supervisor = supervisor(&root, 3);
    let artifact =
        NativeExecutableArtifact::capture(&std::env::current_exe().expect("test executable"))
            .expect("capture test executable");
    let mut child = spawn_old_child(&supervisor, &artifact, "old-ignore");
    let old_pid = child.id();
    let mut build = helper_command("build-fail");

    let outcome = supervisor.build_candidate(&mut build, artifact.path(), Some(&mut child));
    let NativeBuildOutcome::Failed(failure) = outcome else {
        panic!("the injected build must fail");
    };

    assert_eq!(failure.kind(), NativeBuildFailureKind::BuildFailed);
    assert_eq!(failure.exit_code(), Some(17));
    assert_eq!(failure.current_child_pid(), Some(old_pid));
    assert_eq!(failure.current_child_alive(), Some(true));
    assert!(child.try_wait().expect("inspect old child").is_none());
    stop_child(&mut child);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn successful_restart_waits_for_checkpoint_shutdown_and_first_frame() {
    let root = temp_dir("committed");
    let mut supervisor = supervisor(&root, 3);
    let artifact =
        NativeExecutableArtifact::capture(&std::env::current_exe().expect("test executable"))
            .expect("capture test executable");
    let mut old = spawn_old_child(&supervisor, &artifact, "old-captured");
    let old_pid = old.id();
    let replacement_artifact = build_staged_artifact(&mut supervisor, &root, &mut old);
    let success = supervisor
        .restart(
            &mut old,
            &replacement_artifact,
            &helper_launch(&replacement_artifact, "replacement-commit"),
            NativeRestartReason::SourceChanged,
        )
        .expect("restart should commit");

    assert_ne!(success.child_id(), old_pid);
    assert_eq!(success.first_frame().child_pid(), success.child_id());
    assert_eq!(success.first_frame().committed_frame_id(), 1);
    let handoff = success.handoff().valid_handoff().expect("valid handoff");
    assert!(matches!(
        handoff.checkpoint(),
        NativeCheckpointEvidence::Captured {
            resource_snapshots: 1,
            window_attachments: 1,
            ..
        }
    ));
    let evidence: serde_json::Value = serde_json::from_slice(
        &std::fs::read(success.evidence_path()).expect("read restart evidence"),
    )
    .expect("decode restart evidence");
    assert_eq!(evidence["mode"], "supervised_restart");
    assert_eq!(evidence["restart_reason"], "source_changed");
    assert_eq!(evidence["outcome"], "committed");
    assert_eq!(evidence["handoff"]["checkpoint_status"], "captured");
    assert_eq!(
        evidence["artifact_path"],
        replacement_artifact.path().display().to_string()
    );

    let mut replacement = success.into_child();
    stop_child(&mut replacement);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn spawn_failure_is_distinct_after_the_old_child_handoff() {
    let root = temp_dir("spawn-failure");
    let mut supervisor = supervisor(&root, 3);
    let artifact =
        NativeExecutableArtifact::capture(&std::env::current_exe().expect("test executable"))
            .expect("capture test executable");
    let mut old = spawn_old_child(&supervisor, &artifact, "old-unavailable");
    let launch = helper_launch_in_dir(
        &artifact,
        "replacement-commit",
        &root.join("missing-current-directory"),
    );
    let failure = supervisor
        .restart(
            &mut old,
            &artifact,
            &launch,
            NativeRestartReason::SourceChanged,
        )
        .expect_err("an unavailable current directory must fail child spawn");

    assert_eq!(failure.kind(), NativeRestartFailureKind::ChildSpawnFailed);
    let evidence: serde_json::Value = serde_json::from_slice(
        &std::fs::read(failure.evidence_path()).expect("read restart failure evidence"),
    )
    .expect("decode restart failure evidence");
    assert_eq!(evidence["failure_kind"], "child_spawn_failed");
    assert_eq!(evidence["restart_reason"], "source_changed");
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn non_cooperative_child_is_forced_outside_the_process_boundary() {
    let root = temp_dir("forced");
    let mut supervisor = supervisor(&root, 3);
    let artifact =
        NativeExecutableArtifact::capture(&std::env::current_exe().expect("test executable"))
            .expect("capture test executable");
    let mut old = spawn_old_child(&supervisor, &artifact, "old-ignore");
    let success = supervisor
        .restart(
            &mut old,
            &artifact,
            &helper_launch(&artifact, "replacement-commit"),
            NativeRestartReason::SourceChanged,
        )
        .expect("forced restart should still commit");

    assert!(success.handoff().forced());
    assert!(success.handoff().valid_handoff().is_none());
    let mut replacement = success.into_child();
    stop_child(&mut replacement);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn unavailable_checkpoint_is_visible_without_claiming_continuity() {
    let root = temp_dir("checkpoint-unavailable");
    let mut supervisor = supervisor(&root, 3);
    let artifact =
        NativeExecutableArtifact::capture(&std::env::current_exe().expect("test executable"))
            .expect("capture test executable");
    let mut old = spawn_old_child(&supervisor, &artifact, "old-unavailable");
    let success = supervisor
        .restart(
            &mut old,
            &artifact,
            &helper_launch(&artifact, "replacement-commit"),
            NativeRestartReason::RuntimeRecovery,
        )
        .expect("reset-only restart should commit");
    assert!(matches!(
        success
            .handoff()
            .valid_handoff()
            .expect("acknowledged handoff")
            .checkpoint(),
        NativeCheckpointEvidence::Unavailable { reason }
            if reason == "checkpoint_contention"
    ));
    assert_eq!(
        success
            .handoff()
            .valid_handoff()
            .expect("acknowledged handoff")
            .reset_classes()
            .len(),
        16
    );
    let mut replacement = success.into_child();
    stop_child(&mut replacement);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn first_frame_timeout_and_early_exit_are_distinct() {
    let root = temp_dir("first-frame-failures");
    let mut supervisor = supervisor(&root, 3);
    let artifact =
        NativeExecutableArtifact::capture(&std::env::current_exe().expect("test executable"))
            .expect("capture test executable");

    let mut first_old = spawn_old_child(&supervisor, &artifact, "old-unavailable");
    let timeout = supervisor
        .restart(
            &mut first_old,
            &artifact,
            &helper_launch(&artifact, "replacement-no-ack"),
            NativeRestartReason::SourceChanged,
        )
        .expect_err("missing first frame must time out");
    assert_eq!(timeout.kind(), NativeRestartFailureKind::FirstFrameTimedOut);

    let mut second_old = spawn_old_child(&supervisor, &artifact, "old-unavailable");
    let early = supervisor
        .restart(
            &mut second_old,
            &artifact,
            &helper_launch(&artifact, "replacement-crash"),
            NativeRestartReason::SourceChanged,
        )
        .expect_err("early exit must remain distinct");
    assert_eq!(early.kind(), NativeRestartFailureKind::EarlyChildExit);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn repeated_fast_exits_exhaust_the_crash_loop_budget() {
    let root = temp_dir("crash-loop");
    let mut supervisor = supervisor(&root, 2);
    let artifact =
        NativeExecutableArtifact::capture(&std::env::current_exe().expect("test executable"))
            .expect("capture test executable");

    let mut first_old = spawn_old_child(&supervisor, &artifact, "old-unavailable");
    let first = supervisor
        .restart(
            &mut first_old,
            &artifact,
            &helper_launch(&artifact, "replacement-crash"),
            NativeRestartReason::SourceChanged,
        )
        .expect_err("first replacement exits early");
    assert_eq!(first.kind(), NativeRestartFailureKind::EarlyChildExit);

    let mut second_old = spawn_old_child(&supervisor, &artifact, "old-unavailable");
    let second = supervisor
        .restart(
            &mut second_old,
            &artifact,
            &helper_launch(&artifact, "replacement-crash"),
            NativeRestartReason::SourceChanged,
        )
        .expect_err("second replacement exhausts the budget");
    assert_eq!(second.kind(), NativeRestartFailureKind::CrashLoopExhausted);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn native_restart_helper() {
    let Some(mode) = std::env::var_os(HELPER_ENV).and_then(|value| value.into_string().ok()) else {
        return;
    };
    match mode.as_str() {
        "build-copy" => {
            let source = std::env::var_os(BUILD_SOURCE_ENV).expect("build source");
            let output = std::env::var_os(BUILD_OUTPUT_ENV).expect("build output");
            std::fs::copy(source, output).expect("copy built executable");
        }
        "build-fail" => std::process::exit(17),
        "old-ignore" => std::thread::sleep(Duration::from_secs(30)),
        "old-captured" => old_child_handoff(true),
        "old-unavailable" => old_child_handoff(false),
        "replacement-commit" => {
            publish_first_frame_ack();
            std::thread::sleep(Duration::from_secs(30));
        }
        "replacement-no-ack" => std::thread::sleep(Duration::from_secs(30)),
        "replacement-crash" => std::process::exit(23),
        other => panic!("unknown helper mode: {other}"),
    }
}

fn old_child_handoff(captured: bool) {
    let request_path = PathBuf::from(
        std::env::var_os(NATIVE_RESTART_REQUEST_PATH_ENV).expect("restart request path"),
    );
    wait_for_file(&request_path);
    let request = NativeRestartRequest::read(&request_path).expect("read restart request");
    let artifact_dir = request_path.parent().expect("artifact directory");
    let acknowledgement_path = artifact_dir.join(request.acknowledgement_file());
    let handoff = if captured {
        let checkpoint_path = artifact_dir.join(request.checkpoint_file());
        let checkpoint = b"durable-resource-and-attachment";
        std::fs::write(&checkpoint_path, checkpoint).expect("write checkpoint");
        NativeRecoveryHandoff::captured(
            request.session_id(),
            request.attempt(),
            std::process::id(),
            NativeCheckpointArtifact::new(
                request.checkpoint_file(),
                format!("{:x}", Sha256::digest(checkpoint)),
                1,
                1,
            )
            .expect("valid checkpoint artifact"),
            NativeShutdownDisposition::Clean,
            "planned_source_restart",
        )
    } else {
        NativeRecoveryHandoff::unavailable(
            request.session_id(),
            request.attempt(),
            std::process::id(),
            "checkpoint_contention",
            NativeShutdownDisposition::CompletedWithFailure,
            "runtime_recovery",
        )
    };
    handoff
        .write_terminal(&acknowledgement_path)
        .expect("publish handoff");
}

fn publish_first_frame_ack() {
    let env = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("missing {name}"));
    let path = PathBuf::from(env("FRET_DEV_LOOP_PROBE_ACK_PATH"));
    let payload = json!({
        "schema_version": 1,
        "session_id": env("FRET_DEV_LOOP_PROBE_SESSION_ID"),
        "run_id": env("FRET_DEV_LOOP_PROBE_RUN_ID").parse::<u64>().expect("run ID"),
        "sample_id": env("FRET_DEV_LOOP_PROBE_SAMPLE_ID").parse::<u64>().expect("sample ID"),
        "mode": env("FRET_DEV_LOOP_PROBE_MODE"),
        "case_id": env("FRET_DEV_LOOP_PROBE_CASE_ID"),
        "source_digest": env("FRET_DEV_LOOP_PROBE_SOURCE_DIGEST"),
        "saved_at_unix_ns": env("FRET_DEV_LOOP_PROBE_SAVED_AT_UNIX_NS")
            .parse::<u64>()
            .expect("saved timestamp"),
        "present_returned_at_unix_ns": SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("present timestamp")
            .as_nanos()
            .min(u64::MAX as u128) as u64,
        "committed_frame_id": 1,
        "window_id": 1,
        "child_pid": std::process::id(),
        "outcome": "committed",
    });
    let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
    std::fs::write(
        &temporary,
        serde_json::to_vec(&payload).expect("encode first frame"),
    )
    .expect("write first frame");
    std::fs::rename(&temporary, &path).expect("publish first frame");
}

fn wait_for_file(path: &Path) {
    let started = std::time::Instant::now();
    while !path.is_file() {
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "timed out waiting for {}",
            path.display()
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}
