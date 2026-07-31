"""Small Git revision helpers shared by repository policy gates."""

from __future__ import annotations

import re
import subprocess
from pathlib import Path


COMMIT_SHA_RE = re.compile(r"^(?:[0-9a-f]{40}|[0-9a-f]{64})$")


class BaselineRefError(RuntimeError):
    """The requested comparison revision cannot be resolved safely."""


def resolve_commit(root: Path, git_ref: str) -> str:
    try:
        proc = subprocess.run(
            ["git", "rev-parse", "--verify", "--quiet", f"{git_ref}^{{commit}}"],
            cwd=root,
            check=False,
            capture_output=True,
            text=True,
        )
    except OSError as error:
        raise BaselineRefError(
            f"cannot resolve Git revision {git_ref!r}: {error}"
        ) from error
    resolved = proc.stdout.strip()
    if proc.returncode != 0 or COMMIT_SHA_RE.fullmatch(resolved) is None:
        raise BaselineRefError(proc.stderr.strip() or f"unknown revision {git_ref!r}")
    return resolved
