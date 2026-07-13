"""Stable protocol values, validation, and statistics for live-code measurements."""

from __future__ import annotations

import math
from pathlib import Path
from typing import Any, NamedTuple, Sequence


SCHEMA_VERSION = 1
PROBE_VERSION = 1
SOURCE_PATH = Path("src/main.rs")


class CorpusSpec(NamedTuple):
    corpus_id: str
    token_a: bytes
    token_b: bytes


CORPUS_SPECS = (
    CorpusSpec("render-once-body-edit", b"0x1f_26_38", b"0x20_2a_3d"),
    CorpusSpec("view-body-edit", b"0x21_32_43", b"0x22_36_48"),
    CorpusSpec("handler-body-edit", b"0x23_42_51", b"0x24_46_56"),
    CorpusSpec("extension-registration-edit", b"0x25_52_61", b"0x26_56_66"),
)
CORPUS_IDS = tuple(spec.corpus_id for spec in CORPUS_SPECS)

CENSORED_REASONS = frozenset(
    {
        "build_process_failed",
        "build_failed",
        "built_executable_missing",
        "child_spawn_failed",
        "child_exit_before_commit",
        "harness_timeout",
        "invalid_committed_frame_ack",
        "present_timeout",
        "source_changed_before_build",
        "source_changed_before_spawn",
        "superseded_by_new_save",
        "watch_process_exited",
    }
)

# Compatibility aliases used by the single-corpus helper tests.
CORPUS_ID = CORPUS_SPECS[0].corpus_id
TOKEN_A = CORPUS_SPECS[0].token_a


def validate_ack(
    ack: dict[str, Any],
    *,
    session_id: str,
    run_id: int,
    sample_id: int,
    corpus_id: str = CORPUS_ID,
    saved_at_unix_ns: int,
    source_digest: str,
) -> dict[str, Any]:
    expected = {
        "schema_version": SCHEMA_VERSION,
        "session_id": session_id,
        "run_id": run_id,
        "sample_id": sample_id,
        "mode": "supervised_restart",
        "case_id": corpus_id,
        "source_digest": source_digest,
        "saved_at_unix_ns": saved_at_unix_ns,
        "outcome": "committed",
    }
    mismatches = {
        key: {"expected": value, "observed": ack.get(key)}
        for key, value in expected.items()
        if ack.get(key) != value
    }
    if mismatches:
        raise RuntimeError(f"committed-frame ack tuple mismatch: {mismatches}")
    for field in (
        "run_id",
        "present_returned_at_unix_ns",
        "committed_frame_id",
        "window_id",
        "child_pid",
    ):
        if not isinstance(ack.get(field), int) or ack[field] <= 0:
            raise RuntimeError(f"committed-frame ack has invalid {field}: {ack.get(field)!r}")
    return ack


def validate_right_censored(
    artifact: dict[str, Any],
    *,
    session_id: str,
    run_id: int,
    sample_id: int,
    corpus_id: str = CORPUS_ID,
    saved_at_unix_ns: int,
    source_digest: str,
) -> dict[str, Any]:
    expected = {
        "schema_version": SCHEMA_VERSION,
        "session_id": session_id,
        "run_id": run_id,
        "sample_id": sample_id,
        "mode": "supervised_restart",
        "case_id": corpus_id,
        "source_digest": source_digest,
        "saved_at_unix_ns": saved_at_unix_ns,
        "outcome": "right_censored",
    }
    mismatches = {
        key: {"expected": value, "observed": artifact.get(key)}
        for key, value in expected.items()
        if artifact.get(key) != value
    }
    if mismatches:
        raise RuntimeError(f"right-censored outcome tuple mismatch: {mismatches}")
    if not isinstance(artifact.get("run_id"), int) or artifact["run_id"] <= 0:
        raise RuntimeError("right-censored outcome has invalid run_id")
    validate_censor_fields(artifact)
    return artifact


def validate_censor_fields(artifact: dict[str, Any]) -> None:
    reason = artifact.get("reason")
    if not isinstance(reason, str) or reason not in CENSORED_REASONS:
        raise RuntimeError(f"right-censored outcome has unknown reason: {reason!r}")
    if "build_exit_code" not in artifact:
        raise RuntimeError("right-censored outcome is missing build_exit_code")
    build_exit_code = artifact["build_exit_code"]
    if build_exit_code is not None and (
        isinstance(build_exit_code, bool) or not isinstance(build_exit_code, int)
    ):
        raise RuntimeError("right-censored outcome has invalid build_exit_code")
    if build_exit_code is not None and build_exit_code < 0:
        raise RuntimeError("right-censored outcome has invalid build_exit_code")
    if reason != "build_failed" and build_exit_code is not None:
        raise RuntimeError(
            "right-censored outcome may carry build_exit_code only for build_failed"
        )


def build_committed_sample(
    ack: dict[str, Any],
    *,
    corpus_id: str = CORPUS_ID,
    iteration: int | None = None,
    profile: str | None = None,
    target: str | None = None,
    warmup: bool,
    artifact: Path,
    save_monotonic_ns: int,
    ack_observed_monotonic_ns: int,
) -> dict[str, Any]:
    if ack_observed_monotonic_ns < save_monotonic_ns:
        raise RuntimeError("parent monotonic clock moved backwards")
    return {
        **ack,
        "corpus_id": corpus_id,
        "iteration": iteration,
        "profile": profile,
        "target": target,
        "frame_id": ack["committed_frame_id"],
        "warmup": warmup,
        "save_monotonic_ns": save_monotonic_ns,
        "ack_observed_monotonic_ns": ack_observed_monotonic_ns,
        "latency_ns": ack_observed_monotonic_ns - save_monotonic_ns,
        "artifact": str(artifact),
    }


def percentile_nearest_rank(values: Sequence[float], percentile: float) -> float:
    if not values:
        raise ValueError("percentile requires at least one value")
    ordered = sorted(values)
    rank = max(1, math.ceil(percentile * len(ordered)))
    return ordered[rank - 1]


def validate_campaign_samples(
    samples: Sequence[dict[str, Any]],
    *,
    warmups: int,
    required: int,
) -> list[dict[str, Any]]:
    expected_attempts = warmups + required
    if len(samples) != expected_attempts:
        raise RuntimeError(
            f"campaign produced {len(samples)}/{expected_attempts} fixed attempts"
        )
    warmup_samples = [sample for sample in samples if sample.get("warmup") is True]
    measured = [sample for sample in samples if sample.get("warmup") is False]
    if len(warmup_samples) != warmups or len(measured) != required:
        raise RuntimeError(
            "campaign warmup/required sample partition does not match the fixed budget"
        )
    censored = [sample for sample in samples if sample.get("outcome") != "committed"]
    if censored:
        reasons = sorted({str(sample.get("reason", "unknown")) for sample in censored})
        raise RuntimeError(
            f"campaign has {len(censored)} censored fixed attempts: {', '.join(reasons)}"
        )
    return measured


def validate_measurement_result(result: dict[str, Any]) -> None:
    required_keys = {
        "schema_version",
        "campaign_status",
        "contract",
        "corpora",
        "samples",
    }
    missing = sorted(required_keys - result.keys())
    if missing:
        raise RuntimeError(f"measurement result is missing keys: {', '.join(missing)}")
    if result["schema_version"] != SCHEMA_VERSION:
        raise RuntimeError("measurement result schema_version is unsupported")
    artifact_dir = result.get("artifact_dir")
    if not isinstance(artifact_dir, str) or not artifact_dir:
        raise RuntimeError("measurement result artifact_dir must be a non-empty string")
    contract = result["contract"]
    if not isinstance(contract, dict):
        raise RuntimeError("measurement result contract must be an object")
    for field in (
        "clock",
        "start",
        "committed_end",
        "right_censor_end",
        "wall_clock_role",
    ):
        if not isinstance(contract.get(field), str) or not contract[field]:
            raise RuntimeError(f"measurement result contract has invalid {field}")
    corpora = result["corpora"]
    if not isinstance(corpora, dict) or not corpora:
        raise RuntimeError("measurement result has no corpus summary")
    unknown = sorted(set(corpora) - set(CORPUS_IDS))
    if unknown:
        raise RuntimeError(f"measurement result has unknown corpus summary: {unknown}")
    for sample in result["samples"]:
        corpus_id = sample.get("corpus_id")
        if corpus_id not in corpora:
            raise RuntimeError(f"sample references corpus without summary: {corpus_id!r}")
        if not isinstance(sample.get("iteration"), int) or sample["iteration"] < 1:
            raise RuntimeError("sample iteration must be a positive integer")
        if sample.get("outcome") == "committed":
            required = {
                "run_id",
                "child_pid",
                "committed_frame_id",
                "frame_id",
                "ack_observed_monotonic_ns",
                "latency_ns",
            }
        elif sample.get("outcome") == "right_censored":
            required = {
                "run_id",
                "reason",
                "deadline_monotonic_ns",
                "build_exit_code",
            }
        else:
            raise RuntimeError("sample outcome must be committed or right_censored")
        missing_sample = sorted(key for key in required if key not in sample)
        if missing_sample:
            raise RuntimeError(
                f"sample is missing fields: {', '.join(missing_sample)}"
            )
        if sample.get("outcome") == "right_censored":
            validate_censor_fields(sample)
        else:
            fingerprint = sample.get("executable_fingerprint")
            if not isinstance(fingerprint, dict):
                raise RuntimeError("committed sample has invalid executable_fingerprint")
            if not isinstance(fingerprint.get("path"), str) or not fingerprint["path"]:
                raise RuntimeError("committed sample fingerprint has invalid path")
            for field in ("size_bytes", "modified_at_unix_ns"):
                value = fingerprint.get(field)
                if isinstance(value, bool) or not isinstance(value, int) or value < 0:
                    raise RuntimeError(
                        f"committed sample fingerprint has invalid {field}"
                    )

    if result["campaign_status"] not in {"valid", "invalid"}:
        raise RuntimeError("measurement result campaign_status must be valid or invalid")
    for corpus_id, summary in corpora.items():
        if not isinstance(summary, dict):
            raise RuntimeError(f"corpus summary must be an object: {corpus_id}")
        for field in (
            "status",
            "attempted_samples",
            "valid_samples",
            "censored_samples",
            "p50_ms",
            "p95_ms",
            "min_ms",
            "max_ms",
        ):
            if field not in summary:
                raise RuntimeError(f"corpus summary is missing {field}: {corpus_id}")
        if summary["status"] not in {"valid", "invalid"}:
            raise RuntimeError(f"corpus summary has invalid status: {corpus_id}")
        if result["campaign_status"] == "invalid":
            if summary["status"] != "invalid":
                raise RuntimeError("invalid campaign cannot contain a valid corpus summary")
            if summary["valid_samples"] != 0:
                raise RuntimeError("invalid campaign cannot report valid samples")
            if any(
                summary[field] is not None
                for field in ("p50_ms", "p95_ms", "min_ms", "max_ms")
            ):
                raise RuntimeError("invalid campaign cannot report latency percentiles")
