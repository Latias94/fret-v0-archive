#!/usr/bin/env python3
"""Validate the vNext package disposition, target owners, and deletion ledger.

This gate intentionally distinguishes current package presence from ADR implementation alignment.
The disposition manifest records package facts and final ownership; alignment remains in
``docs/adr/IMPLEMENTATION_ALIGNMENT.md``.
"""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

import tomllib

from vnext_topology import ledger, service, workspace


WORKSPACE_ROOT = Path(__file__).resolve().parent.parent
DEFAULT_DISPOSITION = WORKSPACE_ROOT / "tools/vnext/package_disposition.toml"


def _format_violation(root: Path, violation: ledger.Violation) -> str:
    location = ""
    if violation.path is not None:
        try:
            rendered_path = violation.path.resolve().relative_to(root.resolve()).as_posix()
        except ValueError:
            rendered_path = str(violation.path)
        location = rendered_path
        if violation.line_no is not None:
            location += f":{violation.line_no}"
        location += ": "
    return f"{location}{violation.rule}: {violation.message}"


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--root",
        type=Path,
        default=WORKSPACE_ROOT,
        help="Repository root (default: current Fret checkout).",
    )
    parser.add_argument(
        "--manifest",
        type=Path,
        default=DEFAULT_DISPOSITION,
        help="Package disposition TOML path.",
    )
    args = parser.parse_args(argv)
    root = args.root.resolve()
    manifest = args.manifest
    if not manifest.is_absolute():
        manifest = (root / manifest).resolve()

    try:
        config = ledger.load_disposition(manifest)
        metadata = workspace.cargo_metadata(root)
    except (OSError, RuntimeError, tomllib.TOMLDecodeError, json.JSONDecodeError) as error:
        print(f"error: {error}", file=sys.stderr)
        return 2

    violations = service.check_topology(config, metadata, root=root)
    if violations:
        print(f"[vnext-topology] FAIL: {len(violations)} violation(s)", file=sys.stderr)
        for violation in violations:
            print(f"  - {_format_violation(root, violation)}", file=sys.stderr)
        return 1

    package_count = len(config.get("packages", {}))
    app_count = sum(
        1
        for entry in config.get("packages", {}).values()
        if isinstance(entry, dict) and entry.get("disposition") == "app-only"
    )
    print(
        f"[vnext-topology] ok: {package_count} packages classified; "
        f"{app_count} app-only packages have explicit CI profiles"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
