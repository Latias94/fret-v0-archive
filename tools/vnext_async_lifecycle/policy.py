"""Frozen policy schema and repository path confinement."""

from __future__ import annotations

import tomllib
from dataclasses import dataclass
from pathlib import Path
from typing import Any, Callable, Mapping

from vnext_mechanism_baseline.manifest_contract import (
    canonical_repo_relative_posix_path,
    resolve_repo_relative_path,
)


SCHEMA_VERSION = 2
CONTRACT_ADR = "docs/adr/0336-owned-runtime-code-and-code-free-retention.md"
RUNTIME_OWNER_ROOTS = ("crates/fret-runtime/src",)
TOP_LEVEL_FIELDS = {
    "schema_version",
    "contract_adr",
    "runtime_owner_roots",
    "legacy_patchable_surface",
    "mixed_legacy_adapter",
    "legacy_future_caller",
    "direct_dispatcher_caller",
}
LEGACY_FIELDS = {"package", "path", "remove_by", "reason"}
MIXED_FIELDS = LEGACY_FIELDS | {"source_root"}
LEGACY_CALLER_FIELDS = {"path", "send_calls", "local_calls"}
DISPATCHER_CALLER_FIELDS = {
    "path",
    "dispatch_on_main_thread",
    "dispatch_background",
    "dispatch_after",
    "wake",
}
FROZEN_LEGACY = (
    ("fret-query", "ecosystem/fret-query", "U21"),
    ("fret-mutation", "ecosystem/fret-mutation", "U21"),
)
FROZEN_MIXED = (
    (
        "fret-executor",
        "ecosystem/fret-executor",
        "ecosystem/fret-executor/src",
        "U21",
    ),
)
FROZEN_LEGACY_CALLERS = (
    ("ecosystem/fret-query/src/lib.rs", 1, 1),
    ("ecosystem/fret-mutation/src/lib.rs", 1, 1),
)
FROZEN_DISPATCHER_CALLERS = (
    ("apps/fret-cookbook/examples/async_inbox_basics.rs", 0, 0, 0, 3),
    ("apps/fret-minimal/src/main.rs", 0, 0, 1, 0),
    ("crates/fret-" "launch/src/runner/desktop/runner/dispatcher.rs", 3, 0, 3, 2),
    ("crates/fret-" "launch/src/runner/desktop/runner/mod.rs", 0, 1, 0, 1),
    ("crates/fret-" "launch/src/runner/desktop/runner/text_effects.rs", 0, 1, 0, 1),
    ("crates/fret-" "launch/src/runner/web/dispatcher.rs", 0, 0, 0, 1),
    ("crates/fret-host-web/src/document_visibility/wasm.rs", 0, 0, 0, 0),
    ("crates/fret-runtime/src/driver_exit.rs", 0, 0, 0, 1),
    ("crates/fret-runtime/src/application.rs", 0, 0, 0, 1),
    ("crates/fret-runtime/src/subscription/source.rs", 0, 0, 0, 1),
    ("ecosystem/fret-code-editor/src/editor/paint/rich.rs", 0, 1, 0, 1),
    ("ecosystem/fret-code-editor/src/editor/syntax.rs", 0, 1, 0, 1),
    ("ecosystem/fret-executor/src/lib.rs", 0, 3, 1, 2),
    ("ecosystem/fret-ui-assets/src/image_source.rs", 0, 1, 0, 2),
)


@dataclass(frozen=True)
class PolicyEntry:
    package: str
    path: str
    resolved_path: Path | None
    remove_by: str
    reason: str
    source_root: str | None = None
    resolved_source_root: Path | None = None


@dataclass(frozen=True)
class PolicyContract:
    contract_adr: Path | None
    runtime_owner_roots: tuple[Path, ...]
    legacy: tuple[PolicyEntry, ...]
    mixed: tuple[PolicyEntry, ...]
    legacy_callers: tuple["LegacyFutureCaller", ...]
    dispatcher_callers: tuple["DispatcherCaller", ...]


@dataclass(frozen=True)
class LegacyFutureCaller:
    path: str
    resolved_path: Path | None
    send_calls: int
    local_calls: int


@dataclass(frozen=True)
class DispatcherCaller:
    path: str
    resolved_path: Path | None
    dispatch_on_main_thread: int
    dispatch_background: int
    dispatch_after: int
    wake: int


def load_policy(path: Path) -> dict[str, Any]:
    with path.open("rb") as policy_file:
        value = tomllib.load(policy_file)
    if not isinstance(value, dict):
        raise ValueError("async lifecycle policy must be a TOML table")
    return value


def _path(
    root: Path,
    value: Any,
    *,
    label: str,
    expect_directory: bool,
    add: Callable[[str, str, str | None], None],
) -> Path | None:
    canonical = canonical_repo_relative_posix_path(value)
    resolved = resolve_repo_relative_path(root, value)
    if canonical is None or resolved is None:
        add("path-confinement", f"{label} must be a canonical repo-relative POSIX path", None)
        return None
    if expect_directory and not resolved.is_dir():
        add("path-confinement", f"{label} must resolve to an existing directory", canonical)
        return None
    if not expect_directory and not resolved.is_file():
        add("path-confinement", f"{label} must resolve to an existing file", canonical)
        return None
    return resolved


def _entries(
    root: Path,
    raw: Any,
    *,
    label: str,
    fields: set[str],
    frozen: tuple[tuple[str, ...], ...],
    mixed: bool,
    add: Callable[[str, str, str | None], None],
) -> tuple[PolicyEntry, ...]:
    if not isinstance(raw, list):
        add("policy-schema", f"{label} must be an array of tables", None)
        return ()
    entries: list[PolicyEntry] = []
    observed_contract: list[tuple[str, ...]] = []
    seen_packages: set[str] = set()
    seen_paths: set[str] = set()
    for index, item in enumerate(raw):
        owner = f"{label}[{index}]"
        if not isinstance(item, dict):
            add("policy-schema", f"{owner} must be a table", None)
            continue
        if set(item) != fields:
            add(
                "policy-schema",
                f"{owner} fields must be exactly {sorted(fields)}",
                None,
            )
        package = item.get("package")
        path = item.get("path")
        remove_by = item.get("remove_by")
        reason = item.get("reason")
        source_root = item.get("source_root") if mixed else None
        if not all(isinstance(value, str) and value for value in (package, path, remove_by)):
            add("policy-schema", f"{owner} package/path/remove_by must be non-empty strings", None)
            continue
        if not isinstance(reason, str) or not reason.strip():
            add("policy-schema", f"{owner} reason must be a non-empty explanation", None)
            reason = ""
        if package in seen_packages or path in seen_paths:
            add("policy-schema", f"{owner} repeats a package or path", path)
        seen_packages.add(package)
        seen_paths.add(path)
        if mixed and (not isinstance(source_root, str) or not source_root):
            add("policy-schema", f"{owner} source_root must be a non-empty string", None)
            source_root = None

        resolved_path = _path(
            root,
            path,
            label=f"{owner}.path",
            expect_directory=True,
            add=add,
        )
        resolved_source = None
        if source_root is not None:
            resolved_source = _path(
                root,
                source_root,
                label=f"{owner}.source_root",
                expect_directory=True,
                add=add,
            )
            if resolved_path is not None and resolved_source is not None:
                try:
                    resolved_source.relative_to(resolved_path)
                except ValueError:
                    add(
                        "path-confinement",
                        f"{owner}.source_root must remain inside its package path",
                        source_root,
                    )
        contract = (
            (package, path, source_root, remove_by)
            if mixed
            else (package, path, remove_by)
        )
        observed_contract.append(contract)
        entries.append(
            PolicyEntry(
                package=package,
                path=path,
                resolved_path=resolved_path,
                remove_by=remove_by,
                reason=reason,
                source_root=source_root,
                resolved_source_root=resolved_source,
            )
        )
    if tuple(observed_contract) != frozen:
        add(
            "policy-schema",
            f"{label} must equal the checker-owned contract {frozen!r}",
            None,
        )
    return tuple(entries)


def _nonnegative_int(
    value: Any,
    *,
    label: str,
    add: Callable[[str, str, str | None], None],
) -> int:
    if isinstance(value, bool) or not isinstance(value, int) or value < 0:
        add("policy-schema", f"{label} must be a non-negative integer", None)
        return 0
    return value


def _legacy_callers(
    root: Path,
    raw: Any,
    add: Callable[[str, str, str | None], None],
) -> tuple[LegacyFutureCaller, ...]:
    if not isinstance(raw, list):
        add("policy-schema", "legacy_future_caller must be an array of tables", None)
        return ()
    entries: list[LegacyFutureCaller] = []
    observed: list[tuple[str, int, int]] = []
    for index, item in enumerate(raw):
        owner = f"legacy_future_caller[{index}]"
        if not isinstance(item, dict) or set(item) != LEGACY_CALLER_FIELDS:
            add(
                "policy-schema",
                f"{owner} fields must be exactly {sorted(LEGACY_CALLER_FIELDS)}",
                None,
            )
            continue
        path = item.get("path")
        send_calls = _nonnegative_int(item.get("send_calls"), label=f"{owner}.send_calls", add=add)
        local_calls = _nonnegative_int(
            item.get("local_calls"), label=f"{owner}.local_calls", add=add
        )
        resolved = _path(
            root,
            path,
            label=f"{owner}.path",
            expect_directory=False,
            add=add,
        )
        canonical = canonical_repo_relative_posix_path(path)
        if canonical is None:
            continue
        observed.append((canonical, send_calls, local_calls))
        entries.append(LegacyFutureCaller(canonical, resolved, send_calls, local_calls))
    if tuple(observed) != FROZEN_LEGACY_CALLERS:
        add(
            "policy-schema",
            f"legacy_future_caller must equal the checker-owned contract {FROZEN_LEGACY_CALLERS!r}",
            None,
        )
    return tuple(entries)


def _dispatcher_callers(
    root: Path,
    raw: Any,
    add: Callable[[str, str, str | None], None],
) -> tuple[DispatcherCaller, ...]:
    if not isinstance(raw, list):
        add("policy-schema", "direct_dispatcher_caller must be an array of tables", None)
        return ()
    entries: list[DispatcherCaller] = []
    observed: list[tuple[str, int, int, int, int]] = []
    count_fields = (
        "dispatch_on_main_thread",
        "dispatch_background",
        "dispatch_after",
        "wake",
    )
    for index, item in enumerate(raw):
        owner = f"direct_dispatcher_caller[{index}]"
        if not isinstance(item, dict) or set(item) != DISPATCHER_CALLER_FIELDS:
            add(
                "policy-schema",
                f"{owner} fields must be exactly {sorted(DISPATCHER_CALLER_FIELDS)}",
                None,
            )
            continue
        path = item.get("path")
        counts = tuple(
            _nonnegative_int(item.get(field), label=f"{owner}.{field}", add=add)
            for field in count_fields
        )
        resolved = _path(
            root,
            path,
            label=f"{owner}.path",
            expect_directory=False,
            add=add,
        )
        canonical = canonical_repo_relative_posix_path(path)
        if canonical is None:
            continue
        observed.append((canonical, *counts))
        entries.append(DispatcherCaller(canonical, resolved, *counts))
    if tuple(observed) != FROZEN_DISPATCHER_CALLERS:
        add(
            "policy-schema",
            "direct_dispatcher_caller must equal the checker-owned contract "
            f"{FROZEN_DISPATCHER_CALLERS!r}",
            None,
        )
    return tuple(entries)


def validate_policy(
    root: Path,
    raw: Mapping[str, Any],
    add: Callable[[str, str, str | None], None],
) -> PolicyContract:
    if set(raw) != TOP_LEVEL_FIELDS:
        add(
            "policy-schema",
            f"top-level fields must be exactly {sorted(TOP_LEVEL_FIELDS)}",
            None,
        )
    if raw.get("schema_version") != SCHEMA_VERSION:
        add("policy-schema", f"schema_version must be {SCHEMA_VERSION}", None)

    contract_value = raw.get("contract_adr")
    if contract_value != CONTRACT_ADR:
        add("policy-schema", f"contract_adr must be {CONTRACT_ADR!r}", None)
    contract_adr = _path(
        root,
        contract_value,
        label="contract_adr",
        expect_directory=False,
        add=add,
    )

    roots_value = raw.get("runtime_owner_roots")
    if roots_value != list(RUNTIME_OWNER_ROOTS):
        add(
            "policy-schema",
            f"runtime_owner_roots must equal {list(RUNTIME_OWNER_ROOTS)!r}",
            None,
        )
    runtime_roots: list[Path] = []
    if not isinstance(roots_value, list):
        add("policy-schema", "runtime_owner_roots must be an array", None)
    else:
        for index, value in enumerate(roots_value):
            resolved = _path(
                root,
                value,
                label=f"runtime_owner_roots[{index}]",
                expect_directory=True,
                add=add,
            )
            if resolved is not None:
                runtime_roots.append(resolved)

    legacy = _entries(
        root,
        raw.get("legacy_patchable_surface"),
        label="legacy_patchable_surface",
        fields=LEGACY_FIELDS,
        frozen=FROZEN_LEGACY,
        mixed=False,
        add=add,
    )
    mixed_entries = _entries(
        root,
        raw.get("mixed_legacy_adapter"),
        label="mixed_legacy_adapter",
        fields=MIXED_FIELDS,
        frozen=FROZEN_MIXED,
        mixed=True,
        add=add,
    )
    legacy_callers = _legacy_callers(root, raw.get("legacy_future_caller"), add)
    dispatcher_callers = _dispatcher_callers(root, raw.get("direct_dispatcher_caller"), add)
    return PolicyContract(
        contract_adr=contract_adr,
        runtime_owner_roots=tuple(runtime_roots),
        legacy=legacy,
        mixed=mixed_entries,
        legacy_callers=legacy_callers,
        dispatcher_callers=dispatcher_callers,
    )
