#!/usr/bin/env python3
"""Focused tests for the live-code latency runner."""

from __future__ import annotations

import json
import queue
import tempfile
import threading
import time
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest import mock

from vnext_live_code_latency import protocol, runner


REPOSITORY_ROOT = Path(__file__).resolve().parent.parent


class LiveCodeLatencyRunnerTests(unittest.TestCase):
    def test_run_measurement_requires_an_explicit_repository_root(self) -> None:
        with self.assertRaisesRegex(TypeError, "root"):
            runner.run_measurement(SimpleNamespace())

    def test_output_pump_stops_queuing_lines_after_startup(self) -> None:
        pump = object.__new__(runner.OutputPump)
        pump._lines = queue.Queue()
        pump._capture_lines = threading.Event()
        pump._capture_lines.set()

        pump._capture_line("before-ready")
        pump.disable_line_capture()
        pump._capture_line("after-ready")

        self.assertEqual("before-ready", pump._lines.get_nowait())
        self.assertTrue(pump._lines.empty())

    def test_output_pump_reports_initial_build_failure_without_waiting_for_timeout(self) -> None:
        class RunningProcess:
            returncode = None

            @staticmethod
            def poll() -> None:
                return None

        pump = object.__new__(runner.OutputPump)
        pump._process = RunningProcess()
        pump._lines = queue.Queue()
        pump._lines.put("  waiting for changes...")

        with self.assertRaisesRegex(RuntimeError, "initial build failed"):
            pump.wait_for("Watch: child started", 1.0)

    def test_measurement_evidence_includes_every_implementation_module(self) -> None:
        evidence = {
            path.relative_to(REPOSITORY_ROOT).as_posix()
            for path in runner.measurement_evidence_paths(REPOSITORY_ROOT)
        }

        self.assertTrue(
            {
                "tools/vnext_live_code_latency/__init__.py",
                "tools/vnext_live_code_latency/protocol.py",
                "tools/vnext_live_code_latency/artifacts.py",
                "tools/vnext_live_code_latency/environment.py",
                "tools/vnext_live_code_latency/runner.py",
                "crates/fretboard/src/dev/native/build_watch.rs",
                "crates/fretboard/src/dev/native/checkpoint.rs",
                "crates/fretboard/src/dev/native/evidence.rs",
                "crates/fretboard/src/dev/native/recovery.rs",
                "crates/fretboard/src/dev/native/supervisor.rs",
                "crates/fretboard/tests/live_code_latency.rs",
                "crates/fretboard/tests/native_restart_supervision.rs",
            }.issubset(evidence)
        )

    def test_wait_censors_when_parent_deadline_expires(self) -> None:
        class RunningProcess:
            returncode = None

            @staticmethod
            def poll() -> None:
                return None

        with tempfile.TemporaryDirectory() as tmp:
            artifact_dir = Path(tmp)
            outcome, path, artifact, observed_at = runner.wait_for_sample_artifact(
                artifact_dir,
                session_id="session-1",
                run_id=7,
                sample_id=2,
                corpus_id=protocol.CORPUS_ID,
                saved_at_unix_ns=100,
                source_digest="a" * 64,
                save_monotonic_ns=time.monotonic_ns() - 1,
                deadline_monotonic_ns=time.monotonic_ns() - 1,
                process=RunningProcess(),
            )

            self.assertEqual("right_censored", outcome)
            self.assertEqual("harness_timeout", artifact["reason"])
            self.assertTrue(path.is_file())
            self.assertGreater(observed_at, 0)

    def test_wait_censors_when_watch_process_exits(self) -> None:
        class ExitedProcess:
            returncode = 17

            @staticmethod
            def poll() -> int:
                return 17

        with tempfile.TemporaryDirectory() as tmp:
            artifact_dir = Path(tmp)
            outcome, path, artifact, observed_at = runner.wait_for_sample_artifact(
                artifact_dir,
                session_id="session-1",
                run_id=7,
                sample_id=2,
                corpus_id=protocol.CORPUS_ID,
                saved_at_unix_ns=100,
                source_digest="a" * 64,
                save_monotonic_ns=time.monotonic_ns() - 1,
                deadline_monotonic_ns=time.monotonic_ns() + 1_000_000_000,
                process=ExitedProcess(),
            )

            self.assertEqual("right_censored", outcome)
            self.assertEqual("watch_process_exited", artifact["reason"])
            self.assertTrue(path.is_file())
            self.assertGreater(observed_at, 0)

    def test_wait_uses_correlated_outcome_path_without_directory_scan(self) -> None:
        class RunningProcess:
            returncode = None

            @staticmethod
            def poll() -> None:
                return None

        with tempfile.TemporaryDirectory() as tmp:
            artifact_dir = Path(tmp)
            for index in range(256):
                (artifact_dir / f"unrelated-{index}.json").write_text(
                    "{}", encoding="utf-8"
                )
            outcome_path = artifact_dir / "outcome-session-1-2-7.json"
            outcome_path.write_text(
                json.dumps({"outcome": "committed"}), encoding="utf-8"
            )

            with mock.patch.object(
                Path,
                "glob",
                side_effect=AssertionError("outcome lookup scanned the artifact directory"),
            ):
                outcome, path, _, observed_at = runner.wait_for_sample_artifact(
                    artifact_dir,
                    session_id="session-1",
                    run_id=7,
                    sample_id=2,
                    corpus_id=protocol.CORPUS_ID,
                    saved_at_unix_ns=100,
                    source_digest="a" * 64,
                    save_monotonic_ns=time.monotonic_ns(),
                    deadline_monotonic_ns=time.monotonic_ns() + 1_000_000_000,
                    process=RunningProcess(),
                )

            self.assertEqual("committed", outcome)
            self.assertEqual(outcome_path, path)
            self.assertGreater(observed_at, 0)

    def test_parent_deadline_rejects_competing_committed_terminal(self) -> None:
        class RunningProcess:
            returncode = None

            @staticmethod
            def poll() -> None:
                return None

        with tempfile.TemporaryDirectory() as tmp:
            artifact_dir = Path(tmp)
            outcome_path = artifact_dir / "outcome-session-1-2-7.json"
            outcome_path.write_text(
                json.dumps({"outcome": "committed", "sentinel": "child-won"}),
                encoding="utf-8",
            )

            with self.assertRaisesRegex(runner.ParentDeadlineTerminalRace, "deadline"):
                runner.wait_for_sample_artifact(
                    artifact_dir,
                    session_id="session-1",
                    run_id=7,
                    sample_id=2,
                    corpus_id=protocol.CORPUS_ID,
                    saved_at_unix_ns=100,
                    source_digest="a" * 64,
                    save_monotonic_ns=time.monotonic_ns() - 1,
                    deadline_monotonic_ns=time.monotonic_ns() - 1,
                    process=RunningProcess(),
                )

            self.assertEqual(
                {"outcome": "committed", "sentinel": "child-won"},
                json.loads(outcome_path.read_text(encoding="utf-8")),
            )

    def test_wait_ignores_late_candidate_after_terminal_outcome(self) -> None:
        class RunningProcess:
            returncode = None

            @staticmethod
            def poll() -> None:
                return None

        with tempfile.TemporaryDirectory() as tmp:
            artifact_dir = Path(tmp)
            session_id = "session-1"
            sample_id = 2
            outcome_path = artifact_dir / f"outcome-{session_id}-{sample_id}-7.json"
            candidate_path = artifact_dir / f"candidate-{session_id}-{sample_id}-7.json"
            outcome_path.write_text(
                json.dumps(
                    {
                        "schema_version": 1,
                        "session_id": session_id,
                        "run_id": 7,
                        "sample_id": sample_id,
                        "mode": "supervised_restart",
                        "case_id": protocol.CORPUS_ID,
                        "source_digest": "a" * 64,
                        "saved_at_unix_ns": 100,
                        "observed_at_unix_ns": 200,
                        "duration_lower_bound_ms": 0.0001,
                        "reason": "present_timeout",
                        "outcome": "right_censored",
                    }
                ),
                encoding="utf-8",
            )
            candidate_path.write_text("{}", encoding="utf-8")

            outcome, path, artifact, observed_at = runner.wait_for_sample_artifact(
                artifact_dir,
                session_id=session_id,
                run_id=7,
                sample_id=sample_id,
                corpus_id=protocol.CORPUS_ID,
                saved_at_unix_ns=100,
                source_digest="a" * 64,
                save_monotonic_ns=time.monotonic_ns(),
                deadline_monotonic_ns=time.monotonic_ns() + 100_000_000,
                process=RunningProcess(),
            )

            self.assertEqual("right_censored", outcome)
            self.assertEqual(outcome_path, path)
            self.assertEqual("present_timeout", artifact["reason"])
            self.assertGreater(observed_at, 0)


if __name__ == "__main__":
    unittest.main()
