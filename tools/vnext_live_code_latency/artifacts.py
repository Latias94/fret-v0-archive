"""Filesystem artifacts and executable evidence for live-code measurements."""

from __future__ import annotations

import hashlib
import json
import os
import time
from pathlib import Path
from typing import Any, NamedTuple, Sequence

from .protocol import CENSORED_REASONS, CORPUS_ID, CorpusSpec, SCHEMA_VERSION, SOURCE_PATH


FIXTURE_SOURCE_RELATIVE_PATH = Path("tools/fixtures/vnext-live-code-latency/main.rs")
ExecutableFingerprintCache = dict[tuple[str, int, int, int, int, int], str]


class FixtureWorkspace(NamedTuple):
    workspace_root: Path
    manifest_path: Path
    source_path: Path
    source_relative_path: Path


class TerminalPublication(NamedTuple):
    path: Path
    published: bool


def read_fixture_source(repository_root: Path) -> bytes:
    return (repository_root / FIXTURE_SOURCE_RELATIVE_PATH).read_bytes()


def create_fixture_workspace(
    repository_root: Path,
    workspace_root: Path,
    *,
    profile: str,
    fixture_source: bytes,
) -> FixtureWorkspace:
    repository_root = repository_root.resolve()
    workspace_root = workspace_root.resolve()
    workspace_root.mkdir(parents=True, exist_ok=False)
    source_path = workspace_root / SOURCE_PATH
    source_path.parent.mkdir(parents=True, exist_ok=True)
    source_path.write_bytes(fixture_source)

    quote = lambda path: json.dumps(path.resolve().as_posix())
    manifest = f"""[workspace]
members = ["."]
resolver = "3"

[package]
name = "fret-live-code-latency-fixture"
version = "0.0.0"
edition = "2024"
publish = false

[dependencies]
fret = {{ path = {quote(repository_root / "ecosystem/fret")}, default-features = false, features = ["desktop"] }}
fret-app = {{ path = {quote(repository_root / "crates/fret-app")} }}
fret-core = {{ path = {quote(repository_root / "crates/fret-core")} }}
fret-launch = {{ path = {quote(repository_root / "crates/fret-launch")} }}
fret-runtime = {{ path = {quote(repository_root / "crates/fret-runtime")} }}

[profile.dev]
opt-level = 1
debug = 1
codegen-units = 16
incremental = true

[profile.dev-fast]
inherits = "dev"
opt-level = 0
debug = 1
"""
    manifest_path = workspace_root / "Cargo.toml"
    manifest_path.write_text(manifest, encoding="utf-8")

    cargo_dir = workspace_root / ".cargo"
    cargo_dir.mkdir()
    shared_target = repository_root / "target/fret-vnext/live-code-fixture-target"
    (cargo_dir / "config.toml").write_text(
        f"[build]\ntarget-dir = {quote(shared_target)}\n",
        encoding="utf-8",
    )
    return FixtureWorkspace(
        workspace_root=workspace_root,
        manifest_path=manifest_path,
        source_path=source_path,
        source_relative_path=SOURCE_PATH,
    )


def atomic_replace_token(path: Path, old: bytes, new: bytes) -> tuple[int, int, str]:
    source = path.read_bytes()
    if source.count(old) != 1 or new in source:
        raise RuntimeError(
            f"expected exactly one {old!r} and no {new!r} in {path}"
        )
    updated = source.replace(old, new, 1)
    temp = path.with_name(f".{path.name}.vnext-latency-{os.getpid()}.tmp")
    try:
        with temp.open("wb") as handle:
            handle.write(updated)
            handle.flush()
            os.fsync(handle.fileno())
        os.chmod(temp, path.stat().st_mode)
        os.replace(temp, path)
        saved_at_monotonic_ns = time.monotonic_ns()
        saved_at_unix_ns = time.time_ns()
    finally:
        temp.unlink(missing_ok=True)
    return saved_at_unix_ns, saved_at_monotonic_ns, hashlib.sha256(updated).hexdigest()


def restore_original_token(path: Path, spec: CorpusSpec) -> None:
    source = path.read_bytes()
    if spec.token_b in source:
        atomic_replace_token(path, spec.token_b, spec.token_a)
        return
    if source.count(spec.token_a) != 1:
        raise RuntimeError(
            f"cannot safely restore {spec.corpus_id} measurement token in {path}"
        )


def restore_canonical_source(path: Path, corpus_specs: Sequence[CorpusSpec]) -> None:
    for spec in corpus_specs:
        restore_original_token(path, spec)


def verify_source_digest(path: Path, expected_digest: str) -> None:
    observed_digest = hashlib.sha256(path.read_bytes()).hexdigest()
    if observed_digest != expected_digest:
        raise RuntimeError(
            f"source digest changed for {path}: "
            f"expected {expected_digest}, observed {observed_digest}"
        )


def write_json_atomic(path: Path, value: Any) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    temp = path.with_name(f".{path.name}.{os.getpid()}.tmp")
    try:
        with temp.open("w", encoding="utf-8") as handle:
            json.dump(value, handle, indent=2, sort_keys=True)
            handle.write("\n")
            handle.flush()
            os.fsync(handle.fileno())
        os.replace(temp, path)
    finally:
        temp.unlink(missing_ok=True)


def write_json_terminal(path: Path, value: Any) -> bool:
    """Publish one terminal artifact without replacing a competing outcome."""

    path.parent.mkdir(parents=True, exist_ok=True)
    temp = path.with_name(f".{path.name}.{os.getpid()}.tmp")
    try:
        with temp.open("x", encoding="utf-8") as handle:
            json.dump(value, handle, indent=2, sort_keys=True)
            handle.write("\n")
            handle.flush()
            os.fsync(handle.fileno())
        try:
            os.link(temp, path)
        except FileExistsError:
            return False
        return True
    finally:
        temp.unlink(missing_ok=True)


def outcome_artifact_path(
    artifact_dir: Path,
    *,
    session_id: str,
    sample_id: int,
    run_id: int,
) -> Path:
    return artifact_dir / f"outcome-{session_id}-{sample_id}-{run_id}.json"


def artifact_reference(path: Path, artifact_dir: Path) -> str:
    """Use an artifact-directory-relative reference so external archives remain supported."""

    return path.resolve().relative_to(artifact_dir.resolve()).as_posix()


def executable_fingerprint(
    executable: Path,
    cache: ExecutableFingerprintCache | None = None,
) -> dict[str, int | str]:
    try:
        metadata = executable.stat()
    except OSError as error:
        raise RuntimeError(
            f"could not stat supervised executable {executable}: {error}"
        ) from error
    if not executable.is_file():
        raise RuntimeError(f"supervised executable does not exist: {executable}")
    cache_key = (
        executable.resolve().as_posix(),
        metadata.st_dev,
        metadata.st_ino,
        metadata.st_size,
        metadata.st_mtime_ns,
        metadata.st_ctime_ns,
    )
    sha256 = cache.get(cache_key) if cache is not None else None
    if sha256 is None:
        sha256 = hashlib.sha256(executable.read_bytes()).hexdigest()
        if cache is not None:
            cache[cache_key] = sha256
    return {
        "path": executable.as_posix(),
        "size_bytes": metadata.st_size,
        "modified_at_unix_ns": metadata.st_mtime_ns,
        "sha256": sha256,
    }


def hash_evidence_files(root: Path, paths: Sequence[Path]) -> dict[str, str]:
    root = root.resolve()
    evidence: dict[str, str] = {}
    for path in paths:
        path = path.resolve()
        if not path.is_file():
            raise RuntimeError(f"evidence file does not exist: {path}")
        try:
            relative = path.relative_to(root).as_posix()
        except ValueError as error:
            raise RuntimeError(f"evidence file is outside repository root: {path}") from error
        if relative in evidence:
            raise RuntimeError(f"duplicate evidence file: {relative}")
        evidence[relative] = hashlib.sha256(path.read_bytes()).hexdigest()
    return dict(sorted(evidence.items()))


def write_save_marker(
    artifact_dir: Path,
    *,
    session_id: str,
    run_id: int,
    sample_id: int,
    source_path: Path,
    corpus_id: str = CORPUS_ID,
    saved_at_unix_ns: int,
    source_digest: str,
) -> None:
    write_json_atomic(
        artifact_dir / "pending-save.json",
        {
            "schema_version": SCHEMA_VERSION,
            "status": "ready",
            "session_id": session_id,
            "run_id": run_id,
            "sample_id": sample_id,
            "case_id": corpus_id,
            "source_path": source_path.as_posix(),
            "source_digest": source_digest,
            "saved_at_unix_ns": saved_at_unix_ns,
        },
    )


def publish_parent_right_censor(
    artifact_dir: Path,
    *,
    session_id: str,
    run_id: int,
    sample_id: int,
    corpus_id: str,
    saved_at_unix_ns: int,
    source_digest: str,
    save_monotonic_ns: int,
    reason: str,
) -> TerminalPublication:
    if reason not in CENSORED_REASONS:
        raise ValueError(f"parent censor reason is not allowed: {reason}")
    observed_monotonic_ns = time.monotonic_ns()
    outcome_path = outcome_artifact_path(
        artifact_dir,
        session_id=session_id,
        sample_id=sample_id,
        run_id=run_id,
    )
    published = write_json_terminal(
        outcome_path,
        {
            "schema_version": SCHEMA_VERSION,
            "session_id": session_id,
            "run_id": run_id,
            "sample_id": sample_id,
            "mode": "supervised_restart",
            "case_id": corpus_id,
            "source_digest": source_digest,
            "saved_at_unix_ns": saved_at_unix_ns,
            "observed_at_unix_ns": time.time_ns(),
            "duration_lower_bound_ms": (
                max(0, observed_monotonic_ns - save_monotonic_ns) / 1_000_000
            ),
            "reason": reason,
            "build_exit_code": None,
            "outcome": "right_censored",
        },
    )
    return TerminalPublication(path=outcome_path, published=published)
