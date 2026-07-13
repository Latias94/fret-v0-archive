"""Working-tree and Git snapshots for mechanism baseline facts."""

from __future__ import annotations

import subprocess
import tomllib
from pathlib import Path
from typing import Any, Sequence

from .manifest_contract import COMMIT_SHA_RE, canonical_repo_relative_posix_path


class BaselineRefError(RuntimeError):
    """The requested comparison revision or manifest cannot be read safely."""


class ManifestAbsentAtRef(BaselineRefError):
    """The comparison revision exists but predates the baseline manifest."""


class SnapshotReadError(RuntimeError):
    """A source snapshot could not provide a tracked baseline fact."""


class WorkingTreeSnapshot:
    def __init__(self, root: Path) -> None:
        self.root = root
        self.label = "working tree"

    def read_bytes(self, relative_path: str) -> bytes:
        try:
            return (self.root / relative_path).read_bytes()
        except OSError as error:
            raise SnapshotReadError(f"cannot read {relative_path}: {error}") from error

    def rust_sources(
        self, relative_paths: Sequence[str]
    ) -> tuple[list[tuple[str, str]], list[str]]:
        files: list[Path] = []
        missing: list[str] = []
        for relative in relative_paths:
            path = self.root / relative
            if path.is_file():
                if path.suffix == ".rs":
                    files.append(path)
            elif path.is_dir():
                files.extend(sorted(path.rglob("*.rs")))
            else:
                missing.append(relative)
        sources: list[tuple[str, str]] = []
        for path in sorted(set(files)):
            relative = path.relative_to(self.root).as_posix()
            try:
                sources.append((relative, path.read_text(encoding="utf-8")))
            except (OSError, UnicodeDecodeError) as error:
                raise SnapshotReadError(f"cannot read {relative}: {error}") from error
        return sources, missing


class GitTreeSnapshot:
    def __init__(self, root: Path, commit: str) -> None:
        self.root = root
        self.commit = commit
        self.label = f"Git commit {commit}"

    def _run(self, argv: Sequence[str], *, text: bool = False) -> subprocess.CompletedProcess[Any]:
        return subprocess.run(
            list(argv),
            cwd=self.root,
            check=False,
            capture_output=True,
            text=text,
        )

    def read_bytes(self, relative_path: str) -> bytes:
        proc = self._run(["git", "show", f"{self.commit}:{relative_path}"])
        if proc.returncode != 0:
            detail = proc.stderr.decode("utf-8", errors="replace").strip()
            raise SnapshotReadError(
                detail or f"cannot read {relative_path} at {self.commit}"
            )
        return bytes(proc.stdout)

    def rust_sources(
        self, relative_paths: Sequence[str]
    ) -> tuple[list[tuple[str, str]], list[str]]:
        tracked: set[str] = set()
        missing: list[str] = []
        for relative in relative_paths:
            type_probe = self._run(
                ["git", "cat-file", "-t", f"{self.commit}:{relative}"],
                text=True,
            )
            if type_probe.returncode != 0:
                missing.append(relative)
                continue
            object_type = type_probe.stdout.strip()
            if object_type == "blob":
                if relative.endswith(".rs"):
                    tracked.add(relative)
                continue
            if object_type != "tree":
                raise SnapshotReadError(
                    f"{relative} at {self.commit} is {object_type!r}, expected blob or tree"
                )
            listing = self._run(
                [
                    "git",
                    "ls-tree",
                    "-r",
                    "--name-only",
                    "-z",
                    self.commit,
                    "--",
                    relative,
                ]
            )
            if listing.returncode != 0:
                detail = listing.stderr.decode("utf-8", errors="replace").strip()
                raise SnapshotReadError(
                    detail or f"cannot list {relative} at {self.commit}"
                )
            for raw_path in listing.stdout.split(b"\0"):
                if not raw_path:
                    continue
                try:
                    path = raw_path.decode("utf-8")
                except UnicodeDecodeError as error:
                    raise SnapshotReadError(
                        f"non-UTF-8 path below {relative} at {self.commit}: {error}"
                    ) from error
                if path.endswith(".rs"):
                    tracked.add(path)

        sources: list[tuple[str, str]] = []
        for relative in sorted(tracked):
            raw = self.read_bytes(relative)
            try:
                source = raw.decode("utf-8")
            except UnicodeDecodeError as error:
                raise SnapshotReadError(
                    f"{relative} at {self.commit} is not UTF-8: {error}"
                ) from error
            sources.append((relative, source))
        return sources, missing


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
        detail = proc.stderr.strip() or f"unknown revision {git_ref!r}"
        raise BaselineRefError(detail)
    return resolved


def is_ancestor(root: Path, ancestor: str, descendant: str) -> bool:
    try:
        proc = subprocess.run(
            ["git", "merge-base", "--is-ancestor", ancestor, descendant],
            cwd=root,
            check=False,
            capture_output=True,
            text=True,
        )
    except OSError as error:
        raise BaselineRefError(
            f"cannot compare commit lineage {ancestor} -> {descendant}: {error}"
        ) from error
    if proc.returncode == 0:
        return True
    if proc.returncode == 1:
        return False
    detail = proc.stderr.strip()
    raise BaselineRefError(
        detail or f"cannot compare commit lineage {ancestor} -> {descendant}"
    )


def manifest_at_ref(root: Path, relative_path: str, git_ref: str) -> dict[str, Any]:
    relative_path = canonical_repo_relative_posix_path(relative_path)
    if relative_path is None:
        raise BaselineRefError(
            "manifest path must be a canonical repo-relative POSIX path"
        )
    commit = resolve_commit(root, git_ref)

    try:
        manifest_probe = subprocess.run(
            ["git", "ls-tree", "-z", "--full-tree", commit, "--", relative_path],
            cwd=root,
            check=False,
            capture_output=True,
        )
    except OSError as error:
        raise BaselineRefError(
            f"cannot query comparison manifest {relative_path} at {git_ref}: {error}"
        ) from error
    if manifest_probe.returncode != 0:
        detail = manifest_probe.stderr.decode("utf-8", errors="replace").strip()
        suffix = f": {detail}" if detail else ""
        raise BaselineRefError(
            f"cannot query comparison manifest {relative_path} at {git_ref}{suffix}"
        )

    entries = [entry for entry in manifest_probe.stdout.split(b"\0") if entry]
    if not entries:
        raise ManifestAbsentAtRef(
            f"{relative_path} is absent at valid revision {git_ref}"
        )
    expected_path = relative_path.encode("utf-8")
    if len(entries) != 1:
        raise BaselineRefError(
            f"comparison manifest query returned {len(entries)} entries for "
            f"{relative_path!r} at {git_ref}"
        )
    metadata, separator, observed_path = entries[0].partition(b"\t")
    fields = metadata.split()
    if (
        separator != b"\t"
        or observed_path != expected_path
        or len(fields) != 3
        or fields[1] != b"blob"
    ):
        raise BaselineRefError(
            f"comparison manifest query returned an unexpected object for "
            f"{relative_path!r} at {git_ref}"
        )

    try:
        proc = subprocess.run(
            ["git", "show", f"{commit}:{relative_path}"],
            cwd=root,
            check=False,
            capture_output=True,
        )
    except OSError as error:
        raise BaselineRefError(
            f"cannot read comparison manifest {relative_path} at {git_ref}: {error}"
        ) from error
    if proc.returncode != 0:
        detail = proc.stderr.decode("utf-8", errors="replace").strip()
        raise BaselineRefError(
            detail or f"cannot read {relative_path} at revision {git_ref}"
        )
    try:
        text = proc.stdout.decode("utf-8")
    except UnicodeDecodeError as error:
        raise BaselineRefError(
            f"comparison manifest is not UTF-8: {error}"
        ) from error
    try:
        return tomllib.loads(text)
    except tomllib.TOMLDecodeError as error:
        raise BaselineRefError(
            f"comparison manifest is not valid TOML: {error}"
        ) from error
