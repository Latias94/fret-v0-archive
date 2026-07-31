#!/usr/bin/env python3
"""Check that critical vNext mechanism tests remain compiled."""

from __future__ import annotations

import argparse
import json
import subprocess
import sys
import tomllib
from pathlib import Path
from typing import Sequence

from vnext.repo_path import resolve_repo_relative_path

ROOT = Path(__file__).resolve().parent.parent
DEFAULT_INVENTORY = "tools/vnext/mechanism_sentinels.toml"


def _parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=ROOT)
    parser.add_argument("--inventory", default=DEFAULT_INVENTORY)
    return parser


def _load(root: Path, relative: str) -> list[str]:
    path = resolve_repo_relative_path(root, relative)
    if path is None:
        raise ValueError("inventory must be a canonical path inside --root")
    with path.open("rb") as handle:
        document = tomllib.load(handle)
    if (
        document.get("schema_version") != 1
        or document.get("kind") != "fret-vnext-mechanism-sentinels"
    ):
        raise ValueError("invalid mechanism sentinel inventory header")
    tests = document.get("tests")
    if (
        not isinstance(tests, list)
        or not tests
        or any(not isinstance(item, str) or "::" not in item for item in tests)
    ):
        raise ValueError("tests must be a non-empty list of complete nextest IDs")
    if tests != sorted(set(tests)):
        raise ValueError("tests must be sorted and unique")
    return tests


def _compiled_ids(root: Path, packages: set[str]) -> set[str]:
    argv = [
        "cargo",
        "nextest",
        "list",
        "--message-format",
        "json",
        "--all-features",
    ]
    for package in sorted(packages):
        argv.extend(["--package", package])
    result = subprocess.run(
        argv,
        cwd=root,
        capture_output=True,
        text=True,
        check=False,
    )
    if result.returncode != 0:
        detail = result.stderr.strip() or result.stdout.strip()
        raise RuntimeError(
            f"cargo nextest list failed with exit code {result.returncode}: {detail}"
        )
    try:
        document = json.loads(result.stdout)
    except json.JSONDecodeError as error:
        raise RuntimeError(f"cargo nextest list returned invalid JSON: {error}") from error
    suites = document.get("rust-suites") if isinstance(document, dict) else None
    if not isinstance(suites, dict):
        raise RuntimeError("cargo nextest list JSON has no rust-suites object")
    compiled: set[str] = set()
    for suite_id, suite in suites.items():
        if not isinstance(suite, dict) or suite.get("package-name") not in packages:
            continue
        if suite.get("status") != "listed" or not isinstance(suite.get("testcases"), dict):
            raise RuntimeError(f"nextest suite {suite_id!r} was not listed")
        compiled.update(
            f"{suite_id}::{name}"
            for name in suite["testcases"]
            if isinstance(name, str)
        )
    return compiled


def main(argv: Sequence[str] | None = None) -> int:
    args = _parser().parse_args(argv)
    root = args.root.resolve()
    try:
        tests = _load(root, args.inventory)
        packages = {test.split("::", 1)[0] for test in tests}
        missing = sorted(set(tests) - _compiled_ids(root, packages))
    except (OSError, ValueError, RuntimeError, tomllib.TOMLDecodeError) as error:
        print(f"[vnext-mechanism-sentinels] FAIL: {error}", file=sys.stderr)
        return 2
    if missing:
        print(
            f"[vnext-mechanism-sentinels] FAIL: {len(missing)} missing compiled test(s)",
            file=sys.stderr,
        )
        for test in missing:
            print(f"  - {test}", file=sys.stderr)
        return 1
    print(
        f"[vnext-mechanism-sentinels] ok: {len(tests)} compiled mechanism sentinels"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
