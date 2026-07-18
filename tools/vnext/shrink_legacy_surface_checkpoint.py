#!/usr/bin/env python3
"""Shrink active v3 legacy-surface allowances to current observations."""

from __future__ import annotations

import argparse
import sys
from collections import Counter
from pathlib import Path
from typing import Mapping, Sequence

TOOLS_DIR = Path(__file__).resolve().parent.parent
if str(TOOLS_DIR) not in sys.path:
    sys.path.insert(0, str(TOOLS_DIR))

import _legacy_surface_policy as base
from _gate_lib import atomic_write_text
from vnext import legacy_surface_v3 as active
from vnext.generate_legacy_surface_checkpoint import render_checkpoint_ledger

ObservationKey = tuple[str, str, str]


def _observation_key(item: active.ActiveObservation) -> ObservationKey:
    return item.root, item.path.as_posix(), item.rule


def _observation_map(
    observations: Sequence[active.ActiveObservation],
) -> dict[ObservationKey, active.ActiveObservation]:
    return {_observation_key(item): item for item in observations}


def monotonic_shrink_errors(
    records: Mapping[ObservationKey, active.CheckpointRecord],
    observations: Mapping[ObservationKey, active.ActiveObservation],
) -> list[str]:
    errors: list[str] = []
    for key, observation in sorted(observations.items()):
        record = records.get(key)
        if record is None:
            errors.append(f"current callsite has no frozen checkpoint row: {key!r}")
            continue
        added = Counter(observation.fingerprints) - Counter(
            record.allowance_fingerprints
        )
        if added:
            errors.append(
                "current callsites replace or grow the frozen allowance for "
                f"{key!r}: {sum(added.values())} new fingerprint(s)"
            )
    return errors


def current_allowances(
    baseline: Sequence[active.ActiveObservation],
    observations: Mapping[ObservationKey, active.ActiveObservation],
) -> dict[ObservationKey, tuple[str, ...]]:
    return {
        _observation_key(item): (
            observations[_observation_key(item)].fingerprints
            if _observation_key(item) in observations
            else ()
        )
        for item in baseline
    }


def replacement_callsites(
    records: Mapping[ObservationKey, active.CheckpointRecord],
    files: Mapping[tuple[str, str], active.ActiveFile],
) -> list[str]:
    remaining = {
        key: Counter(record.allowance_fingerprints) for key, record in records.items()
    }
    replacements: list[str] = []
    for active_file in sorted(
        files.values(), key=lambda item: (item.root, item.path.as_posix())
    ):
        for callsite in active_file.callsites:
            key = (active_file.root, active_file.path.as_posix(), callsite.rule)
            fingerprint = active.checkpoint_callsite_fingerprint(active_file, callsite)
            allowed = remaining.get(key)
            if allowed is not None and allowed[fingerprint] > 0:
                allowed[fingerprint] -= 1
                continue
            replacements.append(
                f"{active_file.path.as_posix()}:{callsite.line_no}: "
                f"{callsite.rule}: {callsite.source.strip()}"
            )
    return replacements


def _baseline_errors(
    baseline: Mapping[ObservationKey, active.ActiveObservation],
    records: Mapping[ObservationKey, active.CheckpointRecord],
) -> list[str]:
    errors: list[str] = []
    for key in sorted(set(baseline) | set(records)):
        observation = baseline.get(key)
        record = records.get(key)
        if observation is None or record is None:
            errors.append(f"checkpoint row set differs from frozen blobs at {key!r}")
            continue
        if observation.count != record.baseline or Counter(
            observation.fingerprints
        ) != Counter(record.baseline_fingerprints):
            errors.append(f"checkpoint baseline content differs at {key!r}")
    return errors


def _format_schema_violations(violations: Sequence[object]) -> str:
    return "\n".join(
        f"- {getattr(item, 'rule', 'checkpoint-schema')}: "
        f"{getattr(item, 'message', str(item))}"
        for item in violations
    )


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--root",
        type=Path,
        default=Path(__file__).resolve().parents[2],
        help="Repository containing the active v3 checkpoint",
    )
    parser.add_argument(
        "--write",
        action="store_true",
        help="Atomically write the monotonic allowance shrink after validation",
    )
    args = parser.parse_args(argv)

    root = args.root.resolve()
    contract_error = active.validate_contract(root)
    if contract_error is not None:
        raise SystemExit(f"active v3 contract is invalid: {contract_error}")
    contract = active.load_active_contract(root)
    if contract.get("mode") != active.CHECKPOINT_MODE:
        raise SystemExit("active v3 contract is not in checkpoint mode")
    checkpoint_commit = contract.get("checkpoint_commit")
    if not isinstance(checkpoint_commit, str):
        raise SystemExit("active v3 contract does not name a checkpoint commit")

    roots = base.required_roots_from_disposition(root)
    ledger = active.load_checkpoint_ledger(root)
    records, schema_violations = active._parse_checkpoint_ledger(
        base,
        root,
        ledger,
        expected_checkpoint=checkpoint_commit,
        roots=roots,
    )
    if schema_violations:
        raise SystemExit(
            "active checkpoint ledger is invalid:\n"
            f"{_format_schema_violations(schema_violations)}"
        )

    _, baseline_observations = active.scan_checkpoint_observations_at_commit(
        base, root, checkpoint_commit, roots
    )
    baseline = _observation_map(baseline_observations)
    baseline_errors = _baseline_errors(baseline, records)
    if baseline_errors:
        raise SystemExit("\n".join(baseline_errors))

    current_files = active.scan_tree(base, root, roots)
    observations = _observation_map(active.checkpoint_observations(current_files))
    shrink_errors = monotonic_shrink_errors(records, observations)
    if shrink_errors:
        details = replacement_callsites(records, current_files)
        raise SystemExit("\n".join([*shrink_errors, *details]))

    rendered = render_checkpoint_ledger(
        checkpoint_commit,
        baseline_observations,
        allowances=current_allowances(baseline_observations, observations),
    )
    output = root / active.CHECKPOINT_LEDGER_RELATIVE_PATH
    current_text = output.read_text(encoding="utf-8")
    old_count = sum(record.allowance for record in records.values())
    new_count = sum(item.count for item in observations.values())
    changed_rows = sum(
        Counter(observations[key].fingerprints if key in observations else ())
        != Counter(record.allowance_fingerprints)
        for key, record in records.items()
    )

    if current_text == rendered:
        print(f"unchanged {active.CHECKPOINT_LEDGER_RELATIVE_PATH}")
        return 0
    if not args.write:
        print(
            f"would shrink {changed_rows} row(s) and {old_count - new_count} callsite(s); "
            "rerun with --write"
        )
        return 0

    atomic_write_text(output, rendered)
    print(
        f"shrunk {active.CHECKPOINT_LEDGER_RELATIVE_PATH}: "
        f"{changed_rows} row(s), {old_count} -> {new_count} callsite(s)"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
