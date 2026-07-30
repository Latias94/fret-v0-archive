#!/usr/bin/env python3
"""Fail-closed monotonic gate for retiring the pre-vNext public surface.

Compiled authoring fixtures, Cargo dependency gates, and the vNext UI boundary own
the durable architecture contracts. Historical per-demo markers and quarantine
classifications are intentionally retired. This gate has one migration responsibility:
legacy debt in any package/root and rule aggregate may shrink, but it may not grow.
"""

from __future__ import annotations

import argparse
import sys
from pathlib import Path
from typing import Sequence

import _legacy_surface_policy as legacy_surface


WORKSPACE_ROOT = Path(__file__).resolve().parent.parent
GATE_NAME = "legacy surface delta policy"
SurfaceViolation = legacy_surface.LegacySurfaceViolation


def check_surface_policy(
    root: Path,
    *,
    compare_ref: str | None,
) -> list[SurfaceViolation]:
    policy_path = root / "tools/_legacy_surface_policy.py"
    if compare_ref is None:
        return [
            SurfaceViolation(
                rule="legacy-surface-compare-ref-required",
                path=policy_path,
                line_no=1,
                message=(
                    "legacy-surface validation requires a comparison commit; "
                    "current-only validation cannot prove monotonic retirement"
                ),
            )
        ]

    try:
        return legacy_surface.compare_surface_counts(root, compare_ref)
    except (OSError, KeyError, TypeError, ValueError) as error:
        return [
            SurfaceViolation(
                rule="legacy-surface-scan-failed",
                path=policy_path,
                line_no=1,
                message=f"could not compare the legacy surface: {error}",
            )
        ]


def _print_violations(root: Path, violations: Sequence[SurfaceViolation]) -> None:
    print(f"[gate] {GATE_NAME}")
    if not violations:
        print("[gate] ok")
        return

    print(f"[gate] FAIL: {len(violations)} violation(s)")
    for violation in violations[:80]:
        try:
            relative = violation.path.resolve().relative_to(root.resolve())
        except ValueError:
            relative = violation.path
        print(f"  - {relative}:{violation.line_no}: {violation.rule}")
        print(f"      {violation.message}")
        if violation.source:
            print(f"      {violation.source}")
    if len(violations) > 80:
        print(f"  ... and {len(violations) - 80} more")


def main(argv: Sequence[str]) -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument(
        "--root",
        type=Path,
        default=WORKSPACE_ROOT,
        help="repository root to scan (default: current Fret workspace root)",
    )
    parser.add_argument(
        "--compare-ref",
        required=True,
        help="Git commit used as the monotonic aggregate baseline",
    )
    args = parser.parse_args(argv)

    root = args.root.resolve()
    violations = check_surface_policy(root, compare_ref=args.compare_ref)
    _print_violations(root, violations)
    return 1 if violations else 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
