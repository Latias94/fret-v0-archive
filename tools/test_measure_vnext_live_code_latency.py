#!/usr/bin/env python3
"""CLI and integration tests for the vNext native live-code latency harness."""

from __future__ import annotations

import contextlib
import importlib.util
import io
import tomllib
import unittest
from pathlib import Path
from unittest import mock

from vnext_live_code_latency import protocol


MODULE_PATH = Path(__file__).with_name("measure_vnext_live_code_latency.py")
REPOSITORY_ROOT = MODULE_PATH.parent.parent
BASELINE_PATH = MODULE_PATH.parent / "vnext" / "live_code_latency_baseline.toml"
SPEC = importlib.util.spec_from_file_location("measure_vnext_live_code_latency", MODULE_PATH)
assert SPEC is not None and SPEC.loader is not None
MEASURE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(MEASURE)


class LiveCodeLatencyCliTests(unittest.TestCase):
    def test_cli_defaults_are_stable(self) -> None:
        args = MEASURE.parse_args([])

        self.assertEqual(30, args.samples)
        self.assertEqual(3, args.warmups)
        self.assertEqual(800, args.poll_ms)
        self.assertEqual(240_000, args.timeout_ms)
        self.assertEqual(240_000, args.startup_timeout_ms)
        self.assertEqual("dev-fast", args.profile)
        self.assertEqual(3_000, args.initial_ready_wait_ms)
        self.assertIsNone(args.corpora)
        self.assertIsNone(args.artifact_dir)
        self.assertIsNone(args.output)
        self.assertFalse(args.allow_unqualified_environment)

    def test_cli_accepts_all_existing_overrides(self) -> None:
        args = MEASURE.parse_args(
            [
                "--samples",
                "2",
                "--warmups",
                "1",
                "--poll-ms",
                "25",
                "--timeout-ms",
                "500",
                "--startup-timeout-ms",
                "750",
                "--profile",
                "dev",
                "--initial-ready-wait-ms",
                "10",
                "--corpus",
                protocol.CORPUS_IDS[0],
                "--artifact-dir",
                "artifacts",
                "--output",
                "measurement.json",
                "--allow-unqualified-environment",
            ]
        )

        self.assertEqual(2, args.samples)
        self.assertEqual(1, args.warmups)
        self.assertEqual(25, args.poll_ms)
        self.assertEqual(500, args.timeout_ms)
        self.assertEqual(750, args.startup_timeout_ms)
        self.assertEqual("dev", args.profile)
        self.assertEqual(10, args.initial_ready_wait_ms)
        self.assertEqual([protocol.CORPUS_IDS[0]], args.corpora)
        self.assertEqual(Path("artifacts"), args.artifact_dir)
        self.assertEqual(Path("measurement.json"), args.output)
        self.assertTrue(args.allow_unqualified_environment)

    def test_main_forwards_explicit_repository_root_and_reports_success(self) -> None:
        result = {
            "campaign_status": "valid",
            "validation_errors": {},
            "corpora": {
                protocol.CORPUS_ID: {
                    "status": "valid",
                    "valid_samples": 1,
                    "p50_ms": 1.25,
                    "p95_ms": 1.5,
                }
            },
        }
        stdout = io.StringIO()
        with (
            mock.patch.object(MEASURE.runner, "run_measurement", return_value=result) as run,
            contextlib.redirect_stdout(stdout),
        ):
            exit_code = MEASURE.main(["--samples", "1"])

        self.assertEqual(0, exit_code)
        self.assertEqual(REPOSITORY_ROOT, run.call_args.kwargs["root"])
        self.assertEqual(1, run.call_args.args[0].samples)
        self.assertIn("p50=1.250 ms p95=1.500 ms", stdout.getvalue())

    def test_main_preserves_runner_error_exit_code(self) -> None:
        stderr = io.StringIO()
        with (
            mock.patch.object(
                MEASURE.runner,
                "run_measurement",
                side_effect=RuntimeError("fixture failed"),
            ),
            contextlib.redirect_stderr(stderr),
        ):
            exit_code = MEASURE.main([])

        self.assertEqual(1, exit_code)
        self.assertIn("error: fixture failed", stderr.getvalue())

    def test_main_preserves_invalid_campaign_exit_code(self) -> None:
        result = {
            "campaign_status": "invalid",
            "validation_errors": {protocol.CORPUS_ID: "censored"},
            "corpora": {protocol.CORPUS_ID: {"status": "invalid"}},
        }
        stderr = io.StringIO()
        with (
            mock.patch.object(MEASURE.runner, "run_measurement", return_value=result),
            contextlib.redirect_stderr(stderr),
        ):
            exit_code = MEASURE.main([])

        self.assertEqual(1, exit_code)
        self.assertIn("error: campaign invalid", stderr.getvalue())


class LiveCodeLatencyIntegrationTests(unittest.TestCase):
    def test_censor_reason_enum_matches_checked_in_baseline(self) -> None:
        baseline = tomllib.loads(BASELINE_PATH.read_text(encoding="utf-8"))

        self.assertEqual(
            set(protocol.CENSORED_REASONS),
            set(baseline["sample_schema"]["censored_reasons"]),
        )

    def test_rust_and_python_censor_reason_vocabularies_match(self) -> None:
        rust_protocol = (
            REPOSITORY_ROOT / "crates/fretboard/src/dev/live_code_latency.rs"
        ).read_text(encoding="utf-8")
        baseline = tomllib.loads(BASELINE_PATH.read_text(encoding="utf-8"))

        for reason in baseline["sample_schema"]["censored_reasons"]:
            self.assertIn(f'"{reason}"', rust_protocol)


if __name__ == "__main__":
    unittest.main()
