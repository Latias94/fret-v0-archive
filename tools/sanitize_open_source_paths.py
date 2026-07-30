#!/usr/bin/env python3
"""
Sanitize developer-machine absolute paths in tracked docs/artifacts before open-source releases.

This script is intentionally conservative and only rewrites a small set of known, non-semantic
fields/areas (e.g. perf baseline `out_path`) where absolute paths add noise for readers.

Usage:
  python tools/sanitize_open_source_paths.py

Exit codes:
  0: no changes needed (or changes applied successfully)
  1: changes were applied (useful for CI gating if desired)
  2: error
"""

from __future__ import annotations

import json
import subprocess
import sys
from pathlib import Path
from typing import Any


def _repo_root() -> Path:
    try:
        out = subprocess.check_output(["git", "rev-parse", "--show-toplevel"])
    except Exception as e:
        raise RuntimeError("failed to locate repo root via git") from e
    return Path(out.decode("utf-8").strip()).resolve()


def _sanitize_perf_baseline_json(path: Path, repo_root: Path) -> bool:
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
    except Exception as e:
        raise RuntimeError(f"failed to parse json: {path}") from e

    if not isinstance(data, dict):
        return False

    out_path = data.get("out_path")
    if not isinstance(out_path, str) or not out_path:
        return False

    # Perf baseline `out_path` is just a generation artifact pointer; keep it repo-relative.
    rel = path.resolve().relative_to(repo_root.resolve()).as_posix()
    if out_path != rel:
        data["out_path"] = rel
        path.write_text(json.dumps(data, indent=2, sort_keys=False) + "\n", encoding="utf-8")
        return True
    return False


def main() -> int:
    try:
        repo_root = _repo_root()
    except Exception as e:
        print(f"error: {e}", file=sys.stderr)
        return 2

    changed = False

    # 1) Perf baseline JSON: normalize `out_path` to the file's repo-relative path.
    baselines_dir = repo_root / "docs/workstreams/perf-baselines"
    if baselines_dir.is_dir():
        for path in sorted(baselines_dir.glob("*.json")):
            if _sanitize_perf_baseline_json(path, repo_root):
                changed = True

    return 1 if changed else 0


if __name__ == "__main__":
    raise SystemExit(main())
