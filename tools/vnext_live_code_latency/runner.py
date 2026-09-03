"""Supervised process loop for the vNext live-code latency harness."""

from __future__ import annotations

import argparse
import json
import os
import queue
import shutil
import signal
import subprocess
import threading
import time
from pathlib import Path
from typing import Any

from . import artifacts, environment, protocol


HARNESS_IMPLEMENTATION_RELATIVE_PATHS = (
    Path("tools/vnext_live_code_latency/__init__.py"),
    Path("tools/vnext_live_code_latency/protocol.py"),
    Path("tools/vnext_live_code_latency/artifacts.py"),
    Path("tools/vnext_live_code_latency/environment.py"),
    Path("tools/vnext_live_code_latency/runner.py"),
)


class ParentDeadlineTerminalRace(RuntimeError):
    """The parent deadline passed before it could claim the terminal artifact."""


class OutputPump:
    def __init__(self, process: subprocess.Popen[str], log_path: Path) -> None:
        self._process = process
        self._log_path = log_path
        self._lines: queue.Queue[str] = queue.Queue()
        self._capture_lines = threading.Event()
        self._capture_lines.set()
        self._thread = threading.Thread(target=self._run, daemon=True)
        self._thread.start()

    def _run(self) -> None:
        assert self._process.stdout is not None
        with self._log_path.open("w", encoding="utf-8") as log:
            for line in self._process.stdout:
                log.write(line)
                log.flush()
                self._capture_line(line.rstrip("\n"))

    def _capture_line(self, line: str) -> None:
        if self._capture_lines.is_set():
            self._lines.put(line)

    def disable_line_capture(self) -> None:
        self._capture_lines.clear()

    def wait_for(self, needle: str, timeout_s: float) -> None:
        deadline = time.monotonic() + timeout_s
        while time.monotonic() < deadline:
            if self._process.poll() is not None:
                raise RuntimeError(
                    f"fretboard exited before `{needle}` (status={self._process.returncode})"
                )
            try:
                line = self._lines.get(timeout=min(0.25, deadline - time.monotonic()))
            except queue.Empty:
                continue
            if needle == "Watch: child started" and "waiting for changes..." in line:
                raise RuntimeError(
                    "fretboard initial build failed before child startup; inspect watch.log"
                )
            if needle in line:
                return
        raise TimeoutError(f"timed out waiting for fretboard output `{needle}`")


def stop_process_group(process: subprocess.Popen[str]) -> None:
    if process.poll() is not None:
        return
    try:
        os.killpg(process.pid, signal.SIGINT)
        process.wait(timeout=10)
        return
    except (ProcessLookupError, subprocess.TimeoutExpired):
        pass
    try:
        os.killpg(process.pid, signal.SIGTERM)
        process.wait(timeout=10)
    except (ProcessLookupError, subprocess.TimeoutExpired):
        try:
            os.killpg(process.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
        process.wait(timeout=10)


def wait_for_sample_artifact(
    artifact_dir: Path,
    *,
    session_id: str,
    run_id: int,
    sample_id: int,
    corpus_id: str,
    saved_at_unix_ns: int,
    source_digest: str,
    save_monotonic_ns: int,
    deadline_monotonic_ns: int,
    process: subprocess.Popen[str],
) -> tuple[str, Path, dict[str, Any], int]:
    outcome_path = artifacts.outcome_artifact_path(
        artifact_dir,
        session_id=session_id,
        sample_id=sample_id,
        run_id=run_id,
    )
    while True:
        observed_monotonic_ns = time.monotonic_ns()
        if observed_monotonic_ns >= deadline_monotonic_ns:
            publication = artifacts.publish_parent_right_censor(
                artifact_dir,
                session_id=session_id,
                run_id=run_id,
                sample_id=sample_id,
                corpus_id=corpus_id,
                saved_at_unix_ns=saved_at_unix_ns,
                source_digest=source_digest,
                save_monotonic_ns=save_monotonic_ns,
                reason="harness_timeout",
            )
            if not publication.published:
                raise ParentDeadlineTerminalRace(
                    "parent deadline lost the terminal-artifact race for "
                    f"session={session_id} sample={sample_id} run={run_id}; "
                    f"raw artifact remains at {publication.path}"
                )
            artifact = json.loads(publication.path.read_text(encoding="utf-8"))
            return "right_censored", publication.path, artifact, observed_monotonic_ns

        if outcome_path.is_file():
            # A visible file is not enough: the parent must have observed it before its own
            # deadline. Re-enter the deadline branch when the poll crossed that boundary.
            observed_monotonic_ns = time.monotonic_ns()
            if observed_monotonic_ns >= deadline_monotonic_ns:
                continue
            artifact = json.loads(outcome_path.read_text(encoding="utf-8"))
            outcome = artifact.get("outcome")
            if outcome not in {"committed", "right_censored"}:
                raise RuntimeError(
                    f"sample {sample_id} produced invalid terminal outcome {outcome!r}"
                )
            return outcome, outcome_path, artifact, observed_monotonic_ns
        if process.poll() is not None:
            publication = artifacts.publish_parent_right_censor(
                artifact_dir,
                session_id=session_id,
                run_id=run_id,
                sample_id=sample_id,
                corpus_id=corpus_id,
                saved_at_unix_ns=saved_at_unix_ns,
                source_digest=source_digest,
                save_monotonic_ns=save_monotonic_ns,
                reason="watch_process_exited",
            )
            if publication.published:
                artifact = json.loads(publication.path.read_text(encoding="utf-8"))
                return (
                    "right_censored",
                    publication.path,
                    artifact,
                    observed_monotonic_ns,
                )
            continue
        remaining_ns = deadline_monotonic_ns - observed_monotonic_ns
        time.sleep(min(0.01, remaining_ns / 1_000_000_000))


def measurement_evidence_paths(root: Path) -> list[Path]:
    return [
        root / "Cargo.lock",
        root / "tools/measure_vnext_live_code_latency.py",
        root / "tools/test_measure_vnext_live_code_latency.py",
        root / artifacts.FIXTURE_SOURCE_RELATIVE_PATH,
        *(root / path for path in HARNESS_IMPLEMENTATION_RELATIVE_PATHS),
        root / "tools/vnext/live_code_latency_baseline.toml",
        root / "tools/vnext/live_code_state_retention.toml",
        root / "crates/fretboard/src/dev/contracts.rs",
        root / "crates/fretboard/src/dev/live_code_latency.rs",
        root / "crates/fretboard/src/dev/native.rs",
        root / "crates/fretboard/src/dev/native/build_watch.rs",
        root / "crates/fretboard/src/dev/native/checkpoint.rs",
        root / "crates/fretboard/src/dev/native/evidence.rs",
        root / "crates/fretboard/src/dev/native/recovery.rs",
        root / "crates/fretboard/src/dev/native/supervisor.rs",
        root / "crates/fretboard/tests/live_code_latency.rs",
        root / "crates/fretboard/tests/native_restart_supervision.rs",
        root / "crates/fret-launch/src/runner/desktop/runner/committed_frame_probe.rs",
        root / "crates/fret-launch/src/runner/desktop/runner/scheduling_diagnostics.rs",
        root / "crates/fret-launch/src/runner/desktop/runner/window_redraw_present_finish.rs",
        root / "crates/fret-launch/src/runner/desktop/runner/window_redraw_present_submit.rs",
    ]


def run_measurement(
    args: argparse.Namespace,
    *,
    root: Path,
) -> dict[str, Any]:
    if (
        args.samples < 1
        or args.warmups < 0
        or args.poll_ms < 1
        or args.timeout_ms < 1
        or args.startup_timeout_ms < 1
    ):
        raise ValueError(
            "samples/poll/timeout/startup-timeout must be positive and warmups non-negative"
        )
    root = root.resolve()
    session_id = time.strftime("restart-%Y%m%dT%H%M%SZ", time.gmtime()) + f"-{os.getpid()}"
    artifact_dir = (
        args.artifact_dir
        if args.artifact_dir is not None
        else root / "target/fret-vnext/live-code-latency" / session_id
    ).resolve()
    artifact_dir.mkdir(parents=True, exist_ok=False)
    output = (args.output or artifact_dir / "measurement.json").resolve()
    fixture_parent = root / "target/fret-vnext/live-code-workspaces"
    fixture_parent.mkdir(parents=True, exist_ok=True)
    fixture = artifacts.create_fixture_workspace(
        root,
        fixture_parent / session_id,
        profile=args.profile,
        fixture_source=artifacts.read_fixture_source(root),
    )
    shared_target_dir = root / "target/fret-vnext/live-code-fixture-target"
    process_environment = {
        **os.environ,
        "CARGO_TARGET_DIR": str(shared_target_dir),
        "FRET_FIRST_FRAME_SMOKE_LOG": "1",
    }
    lockfile = subprocess.run(
        [
            "cargo",
            "generate-lockfile",
            "--manifest-path",
            str(fixture.manifest_path),
        ],
        cwd=fixture.workspace_root,
        env=process_environment,
        check=False,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
    )
    (artifact_dir / "fixture-prepare.log").write_text(
        lockfile.stdout,
        encoding="utf-8",
    )
    if not lockfile.returncode == 0:
        raise RuntimeError(
            f"failed to prepare fixture lockfile (status={lockfile.returncode})"
        )
    source_path = fixture.source_path
    source = source_path.read_bytes()
    for spec in protocol.CORPUS_SPECS:
        if source.count(spec.token_a) != 1 or spec.token_b in source:
            raise RuntimeError(
                "measurement fixture is not canonical for "
                f"{spec.corpus_id} in {protocol.SOURCE_PATH}"
            )

    fixture_evidence = artifact_dir / "fixture"
    fixture_evidence.mkdir()
    shutil.copy2(fixture.manifest_path, fixture_evidence / "Cargo.toml")
    shutil.copy2(fixture.source_path, fixture_evidence / "main.rs")
    shutil.copy2(fixture.workspace_root / "Cargo.lock", fixture_evidence / "Cargo.lock")
    shutil.copy2(
        fixture.workspace_root / ".cargo/config.toml",
        fixture_evidence / "cargo-config.toml",
    )
    command = [
        "cargo",
        "run",
        "-p",
        "fretboard",
        "--",
        "dev",
        "native",
        "--manifest-path",
        str(fixture.manifest_path),
        "--bin",
        "fret-live-code-latency-fixture",
        "--profile",
        args.profile,
        "--watch",
        "--watch-poll-ms",
        str(args.poll_ms),
        "--watch-probe-dir",
        str(artifact_dir),
        "--watch-probe-timeout-ms",
        str(args.timeout_ms),
    ]
    evidence_paths = measurement_evidence_paths(root)
    captured_environment = environment.collect_environment(
        root,
        source_path,
        command,
        args.poll_ms,
        args.profile,
        evidence_paths,
    )
    captured_environment["cargo_target_dir"] = str(shared_target_dir)
    captured_environment["fixture_evidence_sha256"] = artifacts.hash_evidence_files(
        fixture_evidence,
        sorted(path for path in fixture_evidence.iterdir() if path.is_file()),
    )
    preflight_blockers = environment.environment_blockers(captured_environment)
    artifacts.write_json_atomic(
        artifact_dir / "preflight.json",
        {
            "schema_version": protocol.SCHEMA_VERSION,
            "status": "blocked" if preflight_blockers else "ready",
            "blockers": preflight_blockers,
            "environment": captured_environment,
        },
    )
    if preflight_blockers and not args.allow_unqualified_environment:
        shutil.rmtree(fixture.workspace_root, ignore_errors=True)
        raise RuntimeError(
            f"campaign environment is not qualified: {', '.join(preflight_blockers)}"
        )
    selected_ids = tuple(dict.fromkeys(args.corpora or protocol.CORPUS_IDS))
    selected_specs = tuple(
        spec for spec in protocol.CORPUS_SPECS if spec.corpus_id in selected_ids
    )
    if len(selected_specs) != len(selected_ids):
        raise ValueError("unknown or duplicate corpus selection")

    samples: list[dict[str, Any]] = []
    samples_by_corpus: dict[str, list[dict[str, Any]]] = {
        spec.corpus_id: [] for spec in selected_specs
    }
    sample_id = 0
    current_tokens = {spec.corpus_id: spec.token_a for spec in selected_specs}
    target = "fret-live-code-latency-fixture::fret-live-code-latency-fixture"
    executable = shared_target_dir / args.profile / "fret-live-code-latency-fixture"
    executable_fingerprint_cache: artifacts.ExecutableFingerprintCache = {}
    process: subprocess.Popen[str] | None = None
    try:
        process = subprocess.Popen(
            command,
            cwd=root,
            env=process_environment,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
            bufsize=1,
            start_new_session=True,
        )
        pump = OutputPump(process, artifact_dir / "watch.log")
        pump.wait_for("Watch: child started", args.startup_timeout_ms / 1000)
        pump.wait_for("render window=", args.startup_timeout_ms / 1000)
        pump.disable_line_capture()
        time.sleep(args.initial_ready_wait_ms / 1000)
        stop_after_censor = False
        for spec in selected_specs:
            for iteration in range(1, args.warmups + args.samples + 1):
                sample_id += 1
                run_id = sample_id
                warmup = iteration <= args.warmups
                current_token = current_tokens[spec.corpus_id]
                next_token = (
                    spec.token_b if current_token == spec.token_a else spec.token_a
                )
                saved_at_unix_ns, save_monotonic_ns, source_digest = (
                    artifacts.atomic_replace_token(source_path, current_token, next_token)
                )
                current_tokens[spec.corpus_id] = next_token
                artifacts.verify_source_digest(source_path, source_digest)
                artifacts.write_save_marker(
                    artifact_dir,
                    session_id=session_id,
                    run_id=run_id,
                    sample_id=sample_id,
                    source_path=fixture.source_relative_path,
                    corpus_id=spec.corpus_id,
                    saved_at_unix_ns=saved_at_unix_ns,
                    source_digest=source_digest,
                )
                deadline_monotonic_ns = (
                    save_monotonic_ns + args.timeout_ms * 1_000_000
                )
                outcome, path, artifact, outcome_observed_monotonic_ns = (
                    wait_for_sample_artifact(
                        artifact_dir,
                        session_id=session_id,
                        run_id=run_id,
                        sample_id=sample_id,
                        corpus_id=spec.corpus_id,
                        saved_at_unix_ns=saved_at_unix_ns,
                        source_digest=source_digest,
                        save_monotonic_ns=save_monotonic_ns,
                        deadline_monotonic_ns=deadline_monotonic_ns,
                        process=process,
                    )
                )
                fingerprint = (
                    artifacts.executable_fingerprint(
                        executable, executable_fingerprint_cache
                    )
                    if executable.is_file()
                    else None
                )
                executable_sha256 = (
                    fingerprint["sha256"] if fingerprint is not None else None
                )
                if outcome == "committed":
                    if fingerprint is None:
                        raise RuntimeError(
                            "committed sample is missing its supervised executable"
                        )
                    ack = protocol.validate_ack(
                        artifact,
                        session_id=session_id,
                        run_id=run_id,
                        sample_id=sample_id,
                        corpus_id=spec.corpus_id,
                        saved_at_unix_ns=saved_at_unix_ns,
                        source_digest=source_digest,
                    )
                    sample = protocol.build_committed_sample(
                        ack,
                        corpus_id=spec.corpus_id,
                        iteration=iteration,
                        profile=args.profile,
                        target=target,
                        warmup=warmup,
                        artifact=Path(artifacts.artifact_reference(path, artifact_dir)),
                        save_monotonic_ns=save_monotonic_ns,
                        ack_observed_monotonic_ns=outcome_observed_monotonic_ns,
                    )
                    sample["executable_fingerprint"] = fingerprint
                    sample["executable_sha256"] = executable_sha256
                else:
                    censored = protocol.validate_right_censored(
                        artifact,
                        session_id=session_id,
                        run_id=run_id,
                        sample_id=sample_id,
                        corpus_id=spec.corpus_id,
                        saved_at_unix_ns=saved_at_unix_ns,
                        source_digest=source_digest,
                    )
                    sample = {
                        **censored,
                        "corpus_id": spec.corpus_id,
                        "iteration": iteration,
                        "profile": args.profile,
                        "target": target,
                        "warmup": warmup,
                        "save_monotonic_ns": save_monotonic_ns,
                        "deadline_monotonic_ns": deadline_monotonic_ns,
                        "outcome_observed_monotonic_ns": outcome_observed_monotonic_ns,
                        "duration_lower_bound_ns": (
                            outcome_observed_monotonic_ns - save_monotonic_ns
                        ),
                        "build_exit_code": artifact.get("build_exit_code"),
                        "executable_sha256": executable_sha256,
                        "artifact": artifacts.artifact_reference(path, artifact_dir),
                    }
                    stop_after_censor = True
                samples.append(sample)
                samples_by_corpus[spec.corpus_id].append(sample)
                print(
                    f"{spec.corpus_id} sample {iteration}: {outcome}"
                    + (
                        f" {sample['latency_ns'] / 1_000_000:.3f} ms"
                        if outcome == "committed"
                        else f" reason={sample.get('reason')}"
                    ),
                    flush=True,
                )
                if stop_after_censor:
                    break
            if stop_after_censor:
                break
    finally:
        if process is not None:
            stop_process_group(process)
        if source_path.is_file():
            artifacts.restore_canonical_source(source_path, protocol.CORPUS_SPECS)
        shutil.rmtree(fixture.workspace_root, ignore_errors=True)

    corpus_summaries: dict[str, dict[str, Any]] = {}
    validation_errors: dict[str, str] = {}
    if preflight_blockers:
        validation_errors["environment"] = ", ".join(preflight_blockers)
    measured: list[dict[str, Any]] = []
    for spec in selected_specs:
        corpus_samples = samples_by_corpus[spec.corpus_id]
        try:
            corpus_measured = protocol.validate_campaign_samples(
                corpus_samples,
                warmups=args.warmups,
                required=args.samples,
            )
        except RuntimeError as error:
            validation_errors[spec.corpus_id] = str(error)
            corpus_measured = [
                sample
                for sample in corpus_samples
                if not sample["warmup"] and sample.get("outcome") == "committed"
            ]
        measured.extend(corpus_measured)
        latencies_ms = [
            sample["latency_ns"] / 1_000_000 for sample in corpus_measured
        ]
        corpus_summaries[spec.corpus_id] = {
            "status": (
                "valid" if spec.corpus_id not in validation_errors else "invalid"
            ),
            "attempted_samples": len(corpus_samples),
            "valid_samples": len(corpus_measured),
            "censored_samples": sum(
                sample.get("outcome") != "committed" for sample in corpus_samples
            ),
            "p50_ms": (
                protocol.percentile_nearest_rank(latencies_ms, 0.50)
                if latencies_ms
                else None
            ),
            "p95_ms": (
                protocol.percentile_nearest_rank(latencies_ms, 0.95)
                if latencies_ms
                else None
            ),
            "min_ms": min(latencies_ms) if latencies_ms else None,
            "max_ms": max(latencies_ms) if latencies_ms else None,
        }

    if validation_errors:
        measured = []
        for summary in corpus_summaries.values():
            summary.update(
                {
                    "status": "invalid",
                    "valid_samples": 0,
                    "p50_ms": None,
                    "p95_ms": None,
                    "min_ms": None,
                    "max_ms": None,
                }
            )

    result = {
        "schema_version": protocol.SCHEMA_VERSION,
        "kind": "fret-vnext-live-code-latency-samples",
        "session_id": session_id,
        "artifact_dir": artifact_dir.as_posix(),
        "recorded_at_unix_ns": time.time_ns(),
        "environment": captured_environment,
        "contract": {
            "clock": "single-parent-process-monotonic-ns",
            "start": "return-from-atomic-source-rename",
            "committed_end": "matching-terminal-artifact-observed-before-validation",
            "right_censor_end": "parent-monotonic-deadline-or-watch-exit-terminal-artifact",
            "wall_clock_role": "tuple-correlation-only",
            "committed_ack_semantics": (
                "surface-present-return-followed-by-committed-frame-bookkeeping"
            ),
            "warmup_samples": args.warmups,
            "required_valid_samples": args.samples,
            "fixed_attempt_budget": True,
            "censored_attempts_invalidate_campaign": True,
            "parent_deadline_is_terminal": True,
            "timeout_ms": args.timeout_ms,
        },
        "campaign_status": "invalid" if validation_errors else "valid",
        "preflight_blockers": preflight_blockers,
        "validation_errors": validation_errors,
        "summary": {
            "valid_samples": len(measured),
            "censored_samples": sum(
                sample.get("outcome") != "committed" for sample in samples
            ),
            "attempted_samples": len(samples),
        },
        "corpora": corpus_summaries,
        "samples": samples,
    }
    protocol.validate_measurement_result(result)
    artifacts.write_json_atomic(output, result)
    return result
