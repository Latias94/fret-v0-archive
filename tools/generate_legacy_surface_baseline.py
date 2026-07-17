#!/usr/bin/env python3
"""Generate the initial vNext legacy-surface ledger from a committed Git tree."""

from __future__ import annotations

import argparse
import sys
from pathlib import Path

import _legacy_surface_policy as policy
from _gate_lib import atomic_write_text


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--baseline-commit", required=True)
    parser.add_argument(
        "--root",
        type=Path,
        default=Path(__file__).resolve().parent.parent,
        help="Git repository whose committed baseline is scanned",
    )
    parser.add_argument(
        "--output",
        type=Path,
        default=policy.LEDGER_RELATIVE_PATH,
    )
    parser.add_argument(
        "--replace-existing",
        action="store_true",
        help=(
            "Atomically replace an existing uncommitted bootstrap ledger; "
            "ordinary reruns continue to reject drift"
        ),
    )
    args = parser.parse_args(argv)

    root = args.root.resolve()
    output = args.output if args.output.is_absolute() else root / args.output
    try:
        rendered = policy.render_initial_ledger(root, args.baseline_commit)
    except (KeyError, OSError, TypeError, ValueError) as error:
        raise SystemExit(f"could not generate baseline ledger: {error}") from error

    existed = output.exists()
    if existed:
        if output.read_text(encoding="utf-8") == rendered:
            print(f"unchanged {output}")
            return 0
        if not args.replace_existing:
            raise SystemExit(f"refusing to rewrite existing ledger: {output}")

    atomic_write_text(output, rendered)
    try:
        display = output.relative_to(root)
    except ValueError:
        display = output
    action = "replaced" if existed else "wrote"
    print(f"{action} {display}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
