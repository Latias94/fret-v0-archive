#!/usr/bin/env python3
"""Create the immutable v3 legacy-surface checkpoint after the U7 transition commit."""

from __future__ import annotations

import argparse
import json
import sys
import tomllib
from collections import Counter
from pathlib import Path
from typing import Mapping, Sequence

TOOLS_DIR = Path(__file__).resolve().parent.parent
if str(TOOLS_DIR) not in sys.path:
    sys.path.insert(0, str(TOOLS_DIR))

import _legacy_surface_policy as base
from _gate_lib import atomic_write_text
from vnext import legacy_surface_v3 as active


PACKAGE_DISPOSITION = Path("tools/vnext/package_disposition.toml")


def _required_roots_at_commit(repo_root: Path, checkpoint_commit: str) -> set[str]:
    data = active._load_toml_at_commit(
        base, repo_root, checkpoint_commit, PACKAGE_DISPOSITION
    )
    if data is None:
        raise ValueError(f"checkpoint commit does not contain {PACKAGE_DISPOSITION}")
    roots = {
        entry["path"]
        for entry in data.get("packages", {}).values()
        if isinstance(entry, dict) and isinstance(entry.get("path"), str)
    }
    roots.update({".", ".github", "docs", "tools"})
    return roots


def _observation_key(item: active.ActiveObservation) -> tuple[str, str, str]:
    return item.root, item.path.as_posix(), item.rule


def _same_observations(
    left: list[active.ActiveObservation], right: list[active.ActiveObservation]
) -> bool:
    left_by_key = {_observation_key(item): item for item in left}
    right_by_key = {_observation_key(item): item for item in right}
    if set(left_by_key) != set(right_by_key):
        return False
    return all(
        left_by_key[key].count == right_by_key[key].count
        and Counter(left_by_key[key].fingerprints)
        == Counter(right_by_key[key].fingerprints)
        for key in left_by_key
    )


def _format_violations(violations: Sequence[object]) -> str:
    return "\n".join(
        f"- {getattr(item, 'rule', 'legacy-surface')}: "
        f"{getattr(item, 'message', str(item))}"
        for item in violations
    )


def render_checkpoint_ledger(
    checkpoint_commit: str,
    observations: list[active.ActiveObservation],
    *,
    allowances: Mapping[tuple[str, str, str], Sequence[str]] | None = None,
) -> str:
    lines = [
        f"schema_version = {active.CHECKPOINT_LEDGER_SCHEMA_VERSION}",
        f"scanner_contract_version = {active.SCANNER_CONTRACT_VERSION}",
        f"checkpoint_commit = {json.dumps(checkpoint_commit)}",
        f"scanner_contract_sha256 = {json.dumps(active.scanner_contract_digest())}",
        "",
        "# Generated once from checkpoint_commit. Baseline fields are immutable; ordinary",
        "# migration commits may only shrink allowance and allowance_fingerprints.",
    ]
    if not observations:
        lines.extend(["", "allowances = []"])
    for item in sorted(observations, key=_observation_key):
        allowance_fingerprints = tuple(
            item.fingerprints
            if allowances is None
            else allowances.get(_observation_key(item), item.fingerprints)
        )
        lines.extend(
            [
                "",
                "[[allowances]]",
                f"root = {json.dumps(item.root)}",
                f"path = {json.dumps(item.path.as_posix())}",
                f"rule = {json.dumps(item.rule)}",
                f"baseline = {item.count}",
                f"allowance = {len(allowance_fingerprints)}",
                "baseline_fingerprints = [",
                *(f"  {json.dumps(value)}," for value in item.fingerprints),
                "]",
                "allowance_fingerprints = [",
                *(f"  {json.dumps(value)}," for value in sorted(allowance_fingerprints)),
                "]",
            ]
        )
    return "\n".join(lines) + "\n"


def render_checkpoint_contract(checkpoint_commit: str) -> str:
    return "\n".join(
        [
            f"schema_version = {active.ACTIVE_CONTRACT_SCHEMA_VERSION}",
            f"mode = {json.dumps(active.CHECKPOINT_MODE)}",
            f"scanner_contract_version = {active.SCANNER_CONTRACT_VERSION}",
            f"scanner_contract_sha256 = {json.dumps(active.scanner_contract_digest())}",
            f"transition = {json.dumps(active.TRANSITION_ID)}",
            f"checkpoint_commit = {json.dumps(checkpoint_commit)}",
            "checkpoint_ledger = "
            f"{json.dumps(active.CHECKPOINT_LEDGER_RELATIVE_PATH.as_posix())}",
            "",
        ]
    )


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--checkpoint-commit", required=True)
    parser.add_argument(
        "--root",
        type=Path,
        default=Path(__file__).resolve().parents[2],
        help="Git repository containing the committed U7 transition",
    )
    parser.add_argument(
        "--output",
        type=Path,
        default=active.CHECKPOINT_LEDGER_RELATIVE_PATH,
    )
    parser.add_argument(
        "--contract-output",
        type=Path,
        default=active.CONTRACT_RELATIVE_PATH,
    )
    parser.add_argument(
        "--replace-existing",
        action="store_true",
        help="Replace an uncommitted checkpoint artifact after an interrupted bootstrap",
    )
    args = parser.parse_args(argv)

    root = args.root.resolve()
    output = args.output if args.output.is_absolute() else root / args.output
    contract_output = (
        args.contract_output
        if args.contract_output.is_absolute()
        else root / args.contract_output
    )
    checkpoint_commit = base.resolve_commit(root, args.checkpoint_commit)
    current_contract = active.load_active_contract(root)
    contract_error = active.validate_contract(root)
    if contract_error is not None:
        raise SystemExit(f"active v3 contract is invalid: {contract_error}")
    head = base.resolve_commit(root, "HEAD")
    committed_contract = active.load_active_contract_at_ref(
        base, root, checkpoint_commit
    )
    if committed_contract is None:
        raise SystemExit("checkpoint commit does not contain the active v3 contract")
    if current_contract.get("mode") == active.PENDING_TRANSITION_MODE:
        if committed_contract != current_contract:
            raise SystemExit(
                "checkpoint commit must contain the current pending-transition contract"
            )
        transition_compare = current_contract["transition_compare_commit"]
    elif current_contract.get("mode") == active.CHECKPOINT_MODE:
        if current_contract.get("checkpoint_commit") != checkpoint_commit:
            raise SystemExit("active contract names a different checkpoint_commit")
        committed_error = active._validate_active_contract_data(committed_contract)
        if (
            committed_error is not None
            or committed_contract.get("mode") != active.PENDING_TRANSITION_MODE
        ):
            raise SystemExit(
                "checkpoint commit must retain the trusted pending-transition contract"
            )
        transition_compare = committed_contract["transition_compare_commit"]
    else:
        raise SystemExit("active contract is not in a checkpointable mode")
    if transition_compare == checkpoint_commit or not active._is_ancestor(
        root, transition_compare, checkpoint_commit
    ):
        raise SystemExit(
            "checkpoint commit must strictly descend from transition_compare_commit"
        )
    if not active._is_ancestor(root, checkpoint_commit, head):
        raise SystemExit("checkpoint commit must be an ancestor of HEAD")
    roots = _required_roots_at_commit(root, checkpoint_commit)
    if roots != base.required_roots_from_disposition(root):
        raise SystemExit("package disposition drifted after checkpoint_commit")
    allowance_budgets, v2_violations = base.committed_transition_allowance_budgets(
        root,
        compare_commit=transition_compare,
        transition_commit=checkpoint_commit,
        required_roots=roots,
    )
    if v2_violations:
        raise SystemExit(
            "checkpoint commit does not preserve the trusted v2 transition ledger:\n"
            f"{_format_violations(v2_violations)}"
        )
    transition_violations = active.check_transition_between_commits(
        base,
        root,
        transition_compare,
        checkpoint_commit,
        roots,
        allowance_budget=allowance_budgets.current,
        transition_allowance_budget=allowance_budgets.compare,
    )
    if transition_violations:
        raise SystemExit(
            "checkpoint commit did not pass the pending U7 transition gate:\n"
            f"{_format_violations(transition_violations)}"
        )
    _, checkpoint_observations = active.scan_checkpoint_observations_at_commit(
        base, root, checkpoint_commit, roots
    )
    current_observations = active.scan_checkpoint_observations(base, root, roots)
    if not _same_observations(checkpoint_observations, current_observations):
        raise SystemExit(
            "working tree legacy callsites differ from checkpoint_commit; commit or revert them first"
        )

    ledger_text = render_checkpoint_ledger(
        checkpoint_commit, checkpoint_observations
    )
    contract_text = render_checkpoint_contract(checkpoint_commit)
    if output.exists() and output.read_text(encoding="utf-8") != ledger_text:
        if not args.replace_existing:
            raise SystemExit(f"refusing to rewrite existing checkpoint ledger: {output}")
    atomic_write_text(output, ledger_text)
    atomic_write_text(contract_output, contract_text)
    try:
        display_output = output.relative_to(root)
    except ValueError:
        display_output = output
    try:
        display_contract = contract_output.relative_to(root)
    except ValueError:
        display_contract = contract_output
    print(f"wrote {display_output}")
    print(f"wrote {display_contract}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
