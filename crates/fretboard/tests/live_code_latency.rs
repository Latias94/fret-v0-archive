use std::path::{Path, PathBuf};
use std::process::Child;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use fretboard::dev::native::{
    NATIVE_RESTART_REQUEST_PATH_ENV, NativeCheckpointArtifact, NativeExecutableArtifact,
    NativeLaunchCommand, NativeRecoveryHandoff, NativeRestartBudget, NativeRestartReason,
    NativeRestartRequest, NativeRestartSupervisor, NativeShutdownDisposition,
};
use serde_json::json;
use sha2::{Digest as _, Sha256};

const HELPER_ENV: &str = "FRETBOARD_LIVE_CODE_LATENCY_TEST_HELPER";
const SAMPLE_COUNT: usize = 7;

fn temp_dir() -> PathBuf {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system time after epoch")
        .as_nanos();
    let path = std::env::temp_dir().join(format!(
        "fretboard-live-code-latency-{}-{nonce}",
        std::process::id()
    ));
    std::fs::create_dir_all(&path).expect("create test directory");
    path
}

fn launch(artifact: &NativeExecutableArtifact) -> NativeLaunchCommand {
    let mut launch = NativeLaunchCommand::new(
        artifact,
        std::env::current_dir().expect("current directory"),
    );
    launch
        .args(["--exact", "live_code_latency_helper", "--nocapture"])
        .env(HELPER_ENV, "loop");
    launch
}

fn stop_child(child: &mut Child) {
    if child.try_wait().ok().flatten().is_none() {
        let _ = child.kill();
    }
    let _ = child.wait();
}

fn percentile(samples: &[f64], percentile: f64) -> f64 {
    assert!(!samples.is_empty());
    let mut sorted = samples.to_vec();
    sorted.sort_by(f64::total_cmp);
    let rank = (percentile * sorted.len() as f64).ceil() as usize;
    sorted[rank.saturating_sub(1).min(sorted.len() - 1)]
}

#[test]
fn repeated_supervised_restarts_produce_raw_p50_p95_evidence() {
    let root = temp_dir();
    let budget = NativeRestartBudget::new(
        Duration::from_millis(500),
        Duration::from_millis(500),
        Duration::from_millis(2),
        Duration::from_secs(5),
        Duration::from_secs(1),
        3,
    )
    .expect("valid budget");
    let mut supervisor = NativeRestartSupervisor::new_in_artifact_dir(
        root.join("artifacts"),
        root.join("watch-restart.touch"),
        "latency-fixture",
        format!("latency-fixture-{}", std::process::id()),
        budget,
    )
    .expect("create supervisor");
    let artifact =
        NativeExecutableArtifact::capture(&std::env::current_exe().expect("test executable"))
            .expect("capture test executable");
    let launch = launch(&artifact);
    let mut child = supervisor
        .launch_initial(&artifact, &launch)
        .expect("launch initial child");
    let mut samples = Vec::with_capacity(SAMPLE_COUNT);

    for attempt in 1..=SAMPLE_COUNT {
        let success = supervisor
            .restart(
                &mut child,
                &artifact,
                &launch,
                NativeRestartReason::SourceChanged,
            )
            .expect("replacement must commit its first frame");
        let evidence: serde_json::Value = serde_json::from_slice(
            &std::fs::read(success.evidence_path()).expect("read restart evidence"),
        )
        .expect("decode restart evidence");
        assert_eq!(evidence["schema_version"], 1);
        assert_eq!(evidence["mode"], "supervised_restart");
        assert_eq!(evidence["attempt"], attempt as u64);
        assert_eq!(evidence["restart_reason"], "source_changed");
        assert_eq!(evidence["outcome"], "committed");
        assert_eq!(evidence["handoff"]["checkpoint_status"], "captured");
        assert_eq!(evidence["handoff"]["reset_classes"], 16);
        assert_eq!(evidence["first_frame"]["child_pid"], success.child_id());
        let elapsed_ms = evidence["elapsed_ms"]
            .as_f64()
            .expect("numeric elapsed milliseconds");
        assert!(elapsed_ms.is_finite() && elapsed_ms > 0.0);
        samples.push(elapsed_ms);
        child = success.into_child();
    }

    let p50_ms = percentile(&samples, 0.50);
    let p95_ms = percentile(&samples, 0.95);
    assert!(p95_ms >= p50_ms);
    assert_eq!(samples.len(), SAMPLE_COUNT);
    eprintln!(
        "provisional supervised_restart samples={SAMPLE_COUNT} p50_ms={p50_ms:.3} p95_ms={p95_ms:.3}"
    );

    stop_child(&mut child);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn live_code_latency_helper() {
    if std::env::var_os(HELPER_ENV).is_none() {
        return;
    }
    publish_first_frame_if_requested();
    publish_recovery_handoff();
}

fn publish_first_frame_if_requested() {
    let Some(path) = std::env::var_os("FRET_DEV_LOOP_PROBE_ACK_PATH").map(PathBuf::from) else {
        return;
    };
    let env = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("missing {name}"));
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
        "present_returned_at_unix_ns": unix_ns_now(),
        "committed_frame_id": 1,
        "window_id": 1,
        "child_pid": std::process::id(),
        "outcome": "committed",
    });
    write_once(
        &path,
        &serde_json::to_vec(&payload).expect("encode first frame"),
    );
}

fn publish_recovery_handoff() {
    let request_path = PathBuf::from(
        std::env::var_os(NATIVE_RESTART_REQUEST_PATH_ENV).expect("restart request path"),
    );
    wait_for_file(&request_path);
    let request = NativeRestartRequest::read(&request_path).expect("read restart request");
    let artifact_dir = request_path.parent().expect("artifact directory");
    let checkpoint_path = artifact_dir.join(request.checkpoint_file());
    let checkpoint = format!("durable-sample-{}", request.attempt());
    std::fs::write(&checkpoint_path, checkpoint.as_bytes()).expect("write checkpoint");
    let handoff = NativeRecoveryHandoff::captured(
        request.session_id(),
        request.attempt(),
        std::process::id(),
        NativeCheckpointArtifact::new(
            request.checkpoint_file(),
            format!("{:x}", Sha256::digest(checkpoint.as_bytes())),
            1,
            1,
        )
        .expect("valid checkpoint artifact"),
        NativeShutdownDisposition::Clean,
        "planned_source_restart",
    );
    handoff
        .write_terminal(&artifact_dir.join(request.acknowledgement_file()))
        .expect("publish recovery handoff");
}

fn wait_for_file(path: &Path) {
    let started = std::time::Instant::now();
    while !path.is_file() {
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "timed out waiting for {}",
            path.display()
        );
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn write_once(path: &Path, bytes: &[u8]) {
    let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
    std::fs::write(&temporary, bytes).expect("write temporary first frame");
    std::fs::hard_link(&temporary, path).expect("publish first frame");
    std::fs::remove_file(temporary).expect("remove temporary first frame");
}

fn unix_ns_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system time after epoch")
        .as_nanos()
        .min(u64::MAX as u128) as u64
}
