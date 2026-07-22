#!/usr/bin/env python3
"""Enforce the vNext owner-bound asynchronous lifecycle boundary."""

from __future__ import annotations

import argparse
import sys
import tomllib
from pathlib import Path
from typing import Sequence

from vnext_async_lifecycle import Violation, check_repository, load_policy
from vnext_mechanism_baseline.manifest_contract import resolve_repo_relative_path
from vnext_topology.workspace import cargo_metadata


ROOT = Path(__file__).resolve().parent.parent
DEFAULT_POLICY = "tools/vnext/async_lifecycle_policy.toml"


def _parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=ROOT)
    parser.add_argument("--policy", default=DEFAULT_POLICY)
    return parser


def _format(violation: Violation) -> str:
    location = f"{violation.path}: " if violation.path else ""
    return f"{location}{violation.rule}: {violation.message}"


def main(argv: Sequence[str] | None = None) -> int:
    args = _parser().parse_args(argv)
    root = args.root.resolve()
    policy_path = resolve_repo_relative_path(root, args.policy)
    if policy_path is None:
        print("error: --policy must be a canonical path inside --root", file=sys.stderr)
        return 2
    try:
        policy = load_policy(policy_path)
        metadata = cargo_metadata(root)
    except (OSError, ValueError, RuntimeError, tomllib.TOMLDecodeError) as error:
        print(f"error: {error}", file=sys.stderr)
        return 2

    violations = check_repository(root, policy, metadata)
    if violations:
        print(f"[vnext-async-lifecycle] FAIL: {len(violations)} violation(s)", file=sys.stderr)
        for violation in violations:
            print(f"  - {_format(violation)}", file=sys.stderr)
        return 1

    print(
        "[vnext-async-lifecycle] ok: runtime owner roots fully scanned; managed spawners accept "
        "only opaque owner-bound drivers; Application execution ports remain construction-bound; "
        "managed detach and discarded spawn results are barred; legacy query/mutation and "
        "direct-dispatcher budgets are frozen; native/web runners share one bounded poll owner and "
        "coalesced repoll contract"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())


__all__ = ["Violation", "check_repository", "load_policy", "main"]
