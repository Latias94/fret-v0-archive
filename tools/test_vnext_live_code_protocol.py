#!/usr/bin/env python3
"""Focused tests for the live-code latency protocol."""

from __future__ import annotations

import unittest
from pathlib import Path

from vnext_live_code_latency import protocol


class LiveCodeLatencyProtocolTests(unittest.TestCase):
    def test_declares_all_supported_edit_corpora(self) -> None:
        self.assertEqual(
            {
                "render-once-body-edit",
                "view-body-edit",
                "handler-body-edit",
                "extension-registration-edit",
            },
            set(protocol.CORPUS_IDS),
        )
        self.assertEqual(4, len(protocol.CORPUS_SPECS))

    def test_campaign_rejects_censored_required_samples_instead_of_padding(self) -> None:
        samples = [
            {"warmup": False, "outcome": "committed", "latency_ns": 10},
            {"warmup": False, "outcome": "right_censored", "reason": "timeout"},
        ]

        with self.assertRaisesRegex(RuntimeError, "censored"):
            protocol.validate_campaign_samples(samples, warmups=0, required=2)

    def test_campaign_rejects_wrong_fixed_attempt_count_and_partition(self) -> None:
        committed = {"warmup": False, "outcome": "committed", "latency_ns": 10}
        with self.assertRaisesRegex(RuntimeError, "1/2 fixed attempts"):
            protocol.validate_campaign_samples([committed], warmups=0, required=2)
        with self.assertRaisesRegex(RuntimeError, "3/2 fixed attempts"):
            protocol.validate_campaign_samples(
                [committed, committed, committed], warmups=0, required=2
            )
        with self.assertRaisesRegex(RuntimeError, "partition"):
            protocol.validate_campaign_samples(
                [committed, committed], warmups=1, required=1
            )

    def test_invalid_campaign_summary_cannot_report_partial_percentiles(self) -> None:
        result = {
            "schema_version": protocol.SCHEMA_VERSION,
            "campaign_status": "invalid",
            "artifact_dir": "/tmp/artifacts",
            "contract": {
                "clock": "test",
                "start": "test",
                "committed_end": "test",
                "right_censor_end": "test",
                "wall_clock_role": "test",
            },
            "corpora": {
                protocol.CORPUS_ID: {
                    "status": "invalid",
                    "attempted_samples": 2,
                    "valid_samples": 1,
                    "censored_samples": 1,
                    "p50_ms": 42.0,
                    "p95_ms": 42.0,
                    "min_ms": 42.0,
                    "max_ms": 42.0,
                }
            },
            "samples": [],
        }

        with self.assertRaisesRegex(RuntimeError, "cannot report valid samples"):
            protocol.validate_measurement_result(result)

    def test_measurement_result_validator_rejects_missing_corpus_summary(self) -> None:
        with self.assertRaisesRegex(RuntimeError, "corpus summary"):
            protocol.validate_measurement_result(
                {
                    "schema_version": protocol.SCHEMA_VERSION,
                    "campaign_status": "valid",
                    "artifact_dir": "/tmp/artifacts",
                    "contract": {
                        "clock": "test",
                        "start": "test",
                        "committed_end": "test",
                        "right_censor_end": "test",
                        "wall_clock_role": "test",
                    },
                    "corpora": {},
                    "samples": [],
                }
            )

    def test_measurement_result_validator_requires_both_terminal_contracts(self) -> None:
        with self.assertRaisesRegex(RuntimeError, "committed_end"):
            protocol.validate_measurement_result(
                {
                    "schema_version": protocol.SCHEMA_VERSION,
                    "campaign_status": "invalid",
                    "artifact_dir": "/tmp/artifacts",
                    "contract": {
                        "clock": "test",
                        "start": "test",
                        "right_censor_end": "test",
                        "wall_clock_role": "test",
                    },
                    "corpora": {protocol.CORPUS_ID: {}},
                    "samples": [],
                }
            )

    def test_ack_tuple_rejects_wrong_run_payload(self) -> None:
        digest = "a" * 64
        ack = {
            "schema_version": 1,
            "session_id": "session-1",
            "run_id": 1,
            "sample_id": 2,
            "mode": "supervised_restart",
            "case_id": protocol.CORPUS_ID,
            "source_digest": digest,
            "saved_at_unix_ns": 100,
            "present_returned_at_unix_ns": 200,
            "committed_frame_id": 1,
            "window_id": 1,
            "child_pid": 1,
            "outcome": "committed",
        }

        with self.assertRaisesRegex(RuntimeError, "tuple mismatch"):
            protocol.validate_ack(
                {**ack, "run_id": 8},
                session_id="session-1",
                run_id=1,
                sample_id=2,
                saved_at_unix_ns=100,
                source_digest=digest,
            )

    def test_right_censored_artifact_requires_known_reason_and_exit_code(self) -> None:
        artifact = {
            "schema_version": 1,
            "session_id": "session-1",
            "run_id": 1,
            "sample_id": 2,
            "mode": "supervised_restart",
            "case_id": protocol.CORPUS_ID,
            "source_digest": "a" * 64,
            "saved_at_unix_ns": 100,
            "observed_at_unix_ns": 200,
            "duration_lower_bound_ms": 0.0001,
            "reason": "build_failed",
            "outcome": "right_censored",
        }

        with self.assertRaisesRegex(RuntimeError, "build_exit_code"):
            protocol.validate_right_censored(
                artifact,
                session_id="session-1",
                run_id=1,
                sample_id=2,
                saved_at_unix_ns=100,
                source_digest="a" * 64,
            )

        with self.assertRaisesRegex(RuntimeError, "unknown reason"):
            protocol.validate_right_censored(
                {**artifact, "build_exit_code": 1, "reason": "unknown"},
                session_id="session-1",
                run_id=1,
                sample_id=2,
                saved_at_unix_ns=100,
                source_digest="a" * 64,
            )

    def test_nearest_rank_percentiles_are_deterministic(self) -> None:
        values = [1.0, 2.0, 3.0, 4.0, 100.0]

        self.assertEqual(3.0, protocol.percentile_nearest_rank(values, 0.50))
        self.assertEqual(100.0, protocol.percentile_nearest_rank(values, 0.95))

    def test_committed_sample_uses_parent_monotonic_clock(self) -> None:
        ack = {
            "schema_version": 1,
            "session_id": "session-1",
            "run_id": 7,
            "sample_id": 2,
            "mode": "supervised_restart",
            "case_id": protocol.CORPUS_ID,
            "source_digest": "a" * 64,
            "saved_at_unix_ns": 100,
            "present_returned_at_unix_ns": 10_000,
            "committed_frame_id": 1,
            "window_id": 1,
            "child_pid": 1,
            "outcome": "committed",
        }

        sample = protocol.build_committed_sample(
            ack,
            warmup=False,
            artifact=Path("outcome.json"),
            save_monotonic_ns=1_000,
            ack_observed_monotonic_ns=1_250,
        )

        self.assertEqual(250, sample["latency_ns"])
        self.assertEqual(1_000, sample["save_monotonic_ns"])
        self.assertEqual(1_250, sample["ack_observed_monotonic_ns"])


if __name__ == "__main__":
    unittest.main()
