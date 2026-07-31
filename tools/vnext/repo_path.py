"""Canonical repository-relative path helpers shared by vNext gates."""

from __future__ import annotations

from pathlib import Path, PurePosixPath, PureWindowsPath
from typing import Any


def canonical_repo_relative_posix_path(value: Any) -> str | None:
    """Return a unique repo-relative POSIX spelling, or reject an alias."""

    if not isinstance(value, str) or not value or "\\" in value or "\x00" in value:
        return None
    path = PurePosixPath(value)
    canonical = path.as_posix()
    if (
        path.is_absolute()
        or PureWindowsPath(value).drive
        or not path.parts
        or ".." in path.parts
        or canonical == "."
        or value != canonical
    ):
        return None
    return canonical


def resolve_repo_relative_path(root: Path, value: Any) -> Path | None:
    """Resolve a canonical repository path without escaping through a symlink."""

    relative = canonical_repo_relative_posix_path(value)
    if relative is None:
        return None
    try:
        resolved_root = root.resolve()
        resolved_path = (resolved_root / relative).resolve()
        resolved_path.relative_to(resolved_root)
    except (OSError, RuntimeError, ValueError):
        return None
    return resolved_path
