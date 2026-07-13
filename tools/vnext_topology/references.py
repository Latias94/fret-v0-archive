"""Active-reference scanning for package removals."""

from __future__ import annotations

import os
import re
from pathlib import Path
from typing import Any, Iterable

import _legacy_surface_policy as legacy_surface

from vnext_topology import ledger


ACTIVE_TEXT_SUFFIXES = legacy_surface.TEXT_SUFFIXES


def is_active_reference_file(
    root: Path,
    path: Path,
    *,
    historical_workstreams: frozenset[str],
) -> bool:
    try:
        relative = path.relative_to(root)
    except ValueError:
        return False
    if path.suffix not in ACTIVE_TEXT_SUFFIXES and path.name not in {"Cargo.lock", "Cargo.toml"}:
        return False
    if any(part in {".git", "repo-ref", "target"} for part in relative.parts):
        return False
    if relative.parts and relative.parts[0] == "docs":
        if legacy_surface.is_explicitly_historical_doc(
            root,
            path,
            historical_workstreams=historical_workstreams,
        ):
            return False
    if relative.parts and relative.parts[0] == "tools":
        if len(relative.parts) >= 2 and relative.parts[1] in {
            "fixtures",
            "vnext_topology",
        }:
            return False
        if path.name.startswith("test_") or path.name in {
            "check_vnext_topology.py",
            "package_disposition.toml",
        }:
            return False
    return True


def iter_active_reference_files(root: Path) -> Iterable[Path]:
    roots = [
        root / "Cargo.toml",
        root / "Cargo.lock",
        root / "README.md",
        root / "STRATEGY.md",
        root / "release-plz.toml",
        root / ".github",
        root / "apps",
        root / "crates",
        root / "docs",
        root / "ecosystem",
        root / "tools",
    ]
    seen: set[Path] = set()
    historical_workstreams = legacy_surface.historical_workstream_slugs(root)
    for candidate in roots:
        if candidate.is_file():
            paths = [candidate]
        elif candidate.is_dir():
            paths = iter_reference_tree_files(root, candidate)
        else:
            continue
        for path in paths:
            if (
                not path.is_file()
                or path in seen
                or not is_active_reference_file(
                    root,
                    path,
                    historical_workstreams=historical_workstreams,
                )
            ):
                continue
            seen.add(path)
            yield path


def iter_reference_tree_files(root: Path, candidate: Path) -> Iterable[Path]:
    """Walk active roots without descending into paths that no policy can scan."""

    for current, dirnames, filenames in os.walk(candidate):
        current_path = Path(current)
        try:
            relative = current_path.relative_to(root)
        except ValueError:
            continue
        skip_names = {".git", "__pycache__", "repo-ref", "target"}
        if relative.parts[:1] == ("tools",):
            skip_names.update({"fixtures", "vnext_topology"})
        dirnames[:] = [name for name in dirnames if name not in skip_names]
        for name in filenames:
            yield current_path / name


def removed_name_pattern(name: str) -> re.Pattern[str]:
    return re.compile(legacy_surface.crate_name_pattern(name))


def check_removed_references(
    config: dict[str, Any], root: Path, violations: list[ledger.Violation]
) -> None:
    entries = config.get("packages")
    if not isinstance(entries, dict):
        return
    removed = {
        name: removed_name_pattern(name)
        for name, entry in entries.items()
        if isinstance(entry, dict) and entry.get("migration_state") == "removed"
    }
    if not removed:
        return

    for path in iter_active_reference_files(root):
        try:
            source = path.read_text(encoding="utf-8", errors="replace")
        except OSError as error:
            ledger.add_violation(
                violations,
                "removed-reference-read-error",
                f"could not scan active reference file ({type(error).__name__})",
                path=path,
            )
            continue
        for line_no, line in enumerate(source.splitlines(), start=1):
            for name, pattern in removed.items():
                if pattern.search(line) is None:
                    continue
                ledger.add_violation(
                    violations,
                    "removed-package-reference",
                    f"removed package {name!r} remains referenced",
                    path=path,
                    line_no=line_no,
                )
