"""Immutable, single-read Rust source snapshots for retention analysis."""

from __future__ import annotations

import os
import stat
from dataclasses import dataclass
from pathlib import Path
from types import MappingProxyType
from typing import Callable, Generic, Mapping, Sequence, TypeVar

from vnext_mechanism_baseline.manifest_contract import resolve_repo_relative_path


RecordT = TypeVar("RecordT")


class SourceIndexError(ValueError):
    """The requested Rust source snapshot cannot be built safely."""


def _resolve_inside_root(root: Path, relative: str) -> Path:
    candidate = resolve_repo_relative_path(root, relative)
    if candidate is None:
        raise SourceIndexError(f"source path escapes --root: {relative!r}")
    return candidate


def _literal_child_metadata(
    parent: Path,
    part: str,
    *,
    relative: str,
    kind: str,
) -> os.stat_result:
    candidate = parent / part
    try:
        with os.scandir(parent) as entries:
            for entry in entries:
                if entry.name == part:
                    return entry.stat(follow_symlinks=False)
    except OSError as error:
        raise SourceIndexError(f"cannot inspect {kind} {relative!r}: {error}") from error

    try:
        os.stat(candidate, follow_symlinks=False)
    except FileNotFoundError as error:
        raise SourceIndexError(f"{kind} does not exist: {relative!r}") from error
    except OSError as error:
        raise SourceIndexError(f"cannot inspect {kind} {relative!r}: {error}") from error
    raise SourceIndexError(
        f"{kind} must use the exact on-disk path spelling: {relative!r}"
    )


def _validated_directory(root: Path, relative: str) -> Path:
    _resolve_inside_root(root, relative)
    production_root = root / relative
    current = root
    metadata: os.stat_result | None = None
    for part in Path(relative).parts:
        parent = current
        current /= part
        metadata = _literal_child_metadata(
            parent,
            part,
            relative=relative,
            kind="production Rust root",
        )
        if stat.S_ISLNK(metadata.st_mode):
            raise SourceIndexError(
                f"production Rust root must not traverse symlinks: {relative!r}"
            )
    if metadata is None or not stat.S_ISDIR(metadata.st_mode):
        raise SourceIndexError(
            f"production Rust root is not a directory: {relative!r}"
        )
    return production_root


def _rust_files(root: Path, relative: str, production_root: Path) -> set[Path]:
    files: set[Path] = set()

    def raise_walk_error(error: OSError) -> None:
        raise error

    for current, directories, filenames in os.walk(
        production_root,
        followlinks=False,
        onerror=raise_walk_error,
    ):
        current_path = Path(current)
        try:
            current_path.resolve().relative_to(production_root)
        except ValueError as error:
            raise SourceIndexError(
                f"production Rust traversal escaped root {relative!r}: {current_path}"
            ) from error

        for name in (*directories, *filenames):
            candidate = current_path / name
            if not candidate.is_symlink():
                continue
            try:
                candidate.resolve().relative_to(production_root)
            except ValueError as error:
                rendered = candidate.relative_to(root).as_posix()
                raise SourceIndexError(
                    f"production Rust symlink escapes declared root: {rendered}"
                ) from error
            rendered = candidate.relative_to(root).as_posix()
            raise SourceIndexError(
                "production Rust traversal rejects symlinks to remain cycle-complete: "
                f"{rendered}"
            )

        for name in filenames:
            if not name.endswith(".rs"):
                continue
            files.add(current_path / name)
    return files


def _minimal_walk_roots(paths: Mapping[str, Path]) -> tuple[tuple[str, Path], ...]:
    selected: list[tuple[str, Path]] = []
    for relative, path in sorted(paths.items(), key=lambda entry: len(entry[1].parts)):
        if any(path.is_relative_to(parent) for _, parent in selected):
            continue
        selected.append((relative, path))
    return tuple(selected)


def _metadata_identity(metadata: os.stat_result) -> tuple[int, ...]:
    return (
        metadata.st_dev,
        metadata.st_ino,
        metadata.st_mode,
        metadata.st_size,
        metadata.st_mtime_ns,
        metadata.st_ctime_ns,
    )


def _validated_file_metadata(
    root: Path,
    path: Path,
    *,
    literal_spelling_is_known: bool = False,
) -> os.stat_result:
    try:
        relative = path.relative_to(root)
    except ValueError as error:
        raise SourceIndexError(f"indexed Rust source escapes root: {path}") from error

    current = root
    metadata: os.stat_result | None = None
    for part in relative.parts:
        parent = current
        current /= part
        if literal_spelling_is_known:
            try:
                metadata = os.stat(current, follow_symlinks=False)
            except OSError as error:
                raise SourceIndexError(
                    f"cannot inspect indexed Rust source "
                    f"{relative.as_posix()!r}: {error}"
                ) from error
        else:
            metadata = _literal_child_metadata(
                parent,
                part,
                relative=relative.as_posix(),
                kind="indexed Rust source",
            )
        if stat.S_ISLNK(metadata.st_mode):
            raise SourceIndexError(
                "indexed Rust source must not traverse symlinks: "
                f"{relative.as_posix()!r}"
            )

    if metadata is None or not stat.S_ISREG(metadata.st_mode):
        raise SourceIndexError(
            f"indexed Rust source must be a regular file: {relative.as_posix()!r}"
        )
    try:
        path.resolve(strict=True).relative_to(root)
    except (OSError, ValueError) as error:
        raise SourceIndexError(
            f"indexed Rust source escapes root: {relative.as_posix()!r}"
        ) from error
    return metadata


def _read_stable_source(
    root: Path,
    path: Path,
    *,
    literal_spelling_is_known: bool = False,
) -> str:
    relative = path.relative_to(root).as_posix()
    before = _validated_file_metadata(
        root,
        path,
        literal_spelling_is_known=literal_spelling_is_known,
    )
    flags = (
        os.O_RDONLY
        | getattr(os, "O_BINARY", 0)
        | getattr(os, "O_CLOEXEC", 0)
        | getattr(os, "O_NOFOLLOW", 0)
    )
    try:
        descriptor = os.open(path, flags)
    except OSError as error:
        raise SourceIndexError(
            f"cannot open indexed Rust source {relative!r}: {error}"
        ) from error

    try:
        opened_before = os.fstat(descriptor)
        if (
            not stat.S_ISREG(opened_before.st_mode)
            or _metadata_identity(opened_before) != _metadata_identity(before)
        ):
            raise SourceIndexError(
                f"indexed Rust source changed while opening: {relative!r}"
            )

        chunks: list[bytes] = []
        while chunk := os.read(descriptor, 1024 * 1024):
            chunks.append(chunk)

        opened_after = os.fstat(descriptor)
        after = _validated_file_metadata(
            root,
            path,
            literal_spelling_is_known=literal_spelling_is_known,
        )
        identities = {
            _metadata_identity(before),
            _metadata_identity(opened_before),
            _metadata_identity(opened_after),
            _metadata_identity(after),
        }
        if len(identities) != 1:
            raise SourceIndexError(
                f"indexed Rust source changed while reading: {relative!r}"
            )
    finally:
        os.close(descriptor)

    try:
        source = b"".join(chunks).decode("utf-8")
    except UnicodeDecodeError as error:
        raise SourceIndexError(
            f"indexed Rust source is not valid UTF-8: {relative!r}"
        ) from error
    # Preserve the previous text-reader contract so inventories do not depend on checkout EOLs.
    return source.replace("\r\n", "\n").replace("\r", "\n")


@dataclass(frozen=True, slots=True)
class ProductionRustIndex(Generic[RecordT]):
    """One immutable analysis snapshot of every selected Rust source."""

    root: Path
    records: tuple[RecordT, ...]
    _by_path: Mapping[str, RecordT]
    _records_by_root: Mapping[str, tuple[tuple[str, RecordT], ...]]

    @classmethod
    def build(
        cls,
        root: Path,
        roots: Sequence[str],
        exact_paths: Sequence[str],
        record_factory: Callable[[str, str], RecordT],
    ) -> ProductionRustIndex[RecordT]:
        resolved_root = root.resolve()
        root_paths = {
            relative: _validated_directory(resolved_root, relative)
            for relative in dict.fromkeys(roots)
        }
        files: set[Path] = set()
        for relative, production_root in _minimal_walk_roots(root_paths):
            files.update(_rust_files(resolved_root, relative, production_root))

        for relative in dict.fromkeys(exact_paths):
            declared = resolved_root / relative
            _resolve_inside_root(resolved_root, relative)
            if declared.suffix != ".rs":
                raise SourceIndexError(
                    f"indexed Rust source must be an existing .rs file: {relative!r}"
                )
            _validated_file_metadata(resolved_root, declared)
            files.add(declared)

        by_path: dict[str, RecordT] = {}
        for path in sorted(files):
            relative = path.relative_to(resolved_root).as_posix()
            # Walked names come from directory entries; explicit paths were validated above.
            source = _read_stable_source(
                resolved_root,
                path,
                literal_spelling_is_known=True,
            )
            record = record_factory(relative, source)
            by_path[relative] = record
        records_by_root = {
            relative: tuple(
                (path, record)
                for path, record in by_path.items()
                if (resolved_root / path).is_relative_to(production_root)
            )
            for relative, production_root in root_paths.items()
        }
        return cls(
            resolved_root,
            tuple(by_path.values()),
            MappingProxyType(by_path),
            MappingProxyType(records_by_root),
        )

    def file(self, relative: str) -> RecordT:
        try:
            return self._by_path[relative]
        except KeyError as error:
            raise SourceIndexError(
                f"Rust source is outside the immutable analysis snapshot: {relative!r}"
            ) from error

    def contains(self, relative: str) -> bool:
        return relative in self._by_path

    def files_for_roots(self, roots: Sequence[str]) -> tuple[RecordT, ...]:
        selected: dict[str, RecordT] = {}
        for relative in dict.fromkeys(roots):
            try:
                records = self._records_by_root[relative]
            except KeyError as error:
                raise SourceIndexError(
                    f"production Rust root is outside the analysis snapshot: {relative!r}"
                ) from error
            selected.update(records)
        return tuple(selected[path] for path in sorted(selected))
