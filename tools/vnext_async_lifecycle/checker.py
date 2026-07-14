"""Repository-wide facts for the vNext asynchronous lifecycle contract."""

from __future__ import annotations

import json
import re
from dataclasses import dataclass
from pathlib import Path
from typing import Any, Mapping

from vnext_topology.workspace import relative_package_path, workspace_packages

from .policy import CONTRACT_ADR, PolicyContract, validate_policy
from .rust_contract import (
    LEGACY_RUNTIME_IDENTIFIERS,
    MIXED_LEGACY_IDENTIFIERS,
    MIXED_VNEXT_IDENTIFIERS,
    contains_discarded_spawn,
    contains_with_wake,
    direct_dispatcher_call_counts,
    dispatcher_contract_errors,
    future_spawner_contract_errors,
    identifiers,
    legacy_future_call_counts,
    legacy_future_spawner_contract_errors,
    opaque_driver_contract_errors,
    parse_rust,
    rejection_ownership_errors,
    runtime_driver_surface_errors,
)


CURRENT_SOURCE_ROOTS = ("crates", "ecosystem", "apps")
ADR_METADATA_PATTERN = re.compile(
    r"<!--\s*fret-adr-metadata\s*(\{.*?\})\s*-->", re.DOTALL
)


@dataclass(frozen=True, order=True)
class Violation:
    rule: str
    message: str
    path: str | None = None


class Collector:
    def __init__(self) -> None:
        self.violations: list[Violation] = []

    def add(self, rule: str, message: str, path: str | None = None) -> None:
        self.violations.append(Violation(rule, message, path))


def _relative(root: Path, path: Path) -> str:
    return path.resolve().relative_to(root.resolve()).as_posix()


def _rust_files(root: Path, source_root: Path, collector: Collector) -> list[Path]:
    files: list[Path] = []
    resolved_repo = root.resolve()
    resolved_source = source_root.resolve()
    for path in source_root.rglob("*.rs"):
        try:
            resolved = path.resolve(strict=True)
            resolved.relative_to(resolved_repo)
            resolved.relative_to(resolved_source)
        except (OSError, RuntimeError, ValueError):
            collector.add(
                "path-confinement",
                "Rust source escaped its declared repository root",
                path.as_posix(),
            )
            continue
        if not resolved.is_file():
            collector.add("path-confinement", "Rust source is not a file", _relative(root, path))
            continue
        files.append(path)
    return sorted(files)


def _tokens(
    root: Path,
    path: Path,
    cache: dict[Path, list[Any] | None],
    collector: Collector,
) -> list[Any] | None:
    resolved = path.resolve()
    if resolved in cache:
        return cache[resolved]
    relative = _relative(root, path)
    try:
        source = path.read_text(encoding="utf-8")
        parsed = parse_rust(source)
    except (OSError, UnicodeError, ValueError) as error:
        collector.add("rust-parse", str(error), relative)
        cache[resolved] = None
        return None
    cache[resolved] = parsed
    return parsed


def _check_adr(root: Path, policy: PolicyContract, collector: Collector) -> None:
    if policy.contract_adr is None:
        return
    relative = _relative(root, policy.contract_adr)
    try:
        source = policy.contract_adr.read_text(encoding="utf-8")
        matched = ADR_METADATA_PATTERN.search(source)
        if matched is None:
            raise ValueError("missing fret-adr-metadata block")
        metadata = json.loads(matched.group(1))
    except (OSError, UnicodeError, ValueError, json.JSONDecodeError) as error:
        collector.add("contract-adr", str(error), relative)
        return
    if metadata.get("status") != "accepted-vnext-contract-freeze":
        collector.add("contract-adr", "contract ADR must remain an accepted vNext freeze", relative)
    domains = metadata.get("vnext_contract_domains")
    if not isinstance(domains, list) or "runtime-code-ownership" not in domains:
        collector.add("contract-adr", "contract ADR must own runtime-code-ownership", relative)


def _check_packages(
    root: Path,
    policy: PolicyContract,
    metadata: Mapping[str, Any],
    collector: Collector,
) -> None:
    packages = workspace_packages(dict(metadata))
    for entry in (*policy.legacy, *policy.mixed):
        package = packages.get(entry.package)
        if package is None:
            collector.add("package-path", f"workspace package {entry.package!r} is missing", entry.path)
            continue
        observed = relative_package_path(root, package)
        if observed != entry.path:
            collector.add(
                "package-path",
                f"package {entry.package!r} resolves to {observed!r}, expected {entry.path!r}",
                entry.path,
            )

    runtime = packages.get("fret-runtime")
    if runtime is None:
        collector.add("package-path", "workspace package 'fret-runtime' is missing", "crates/fret-runtime")
        return
    legacy_names = {entry.package for entry in policy.legacy}
    dependencies = {
        dependency.get("name")
        for dependency in runtime.get("dependencies", [])
        if isinstance(dependency, dict)
    }
    for package in sorted(legacy_names & dependencies):
        collector.add(
            "runtime-legacy-dependency",
            f"fret-runtime must not depend on legacy patchable package {package}",
            "crates/fret-runtime/Cargo.toml",
        )


def _check_sources(root: Path, policy: PolicyContract, collector: Collector) -> int:
    cache: dict[Path, list[Any] | None] = {}
    scanned: set[Path] = set()
    legacy_calls: dict[str, tuple[int, int]] = {}
    dispatcher_calls: dict[str, tuple[int, int, int, int]] = {}
    mixed_roots = tuple(
        entry.resolved_source_root.resolve()
        for entry in policy.mixed
        if entry.resolved_source_root is not None
    )
    for root_name in CURRENT_SOURCE_ROOTS:
        source_root = root / root_name
        if not source_root.is_dir():
            continue
        for path in _rust_files(root, source_root, collector):
            scanned.add(path.resolve())
            tokens = _tokens(root, path, cache, collector)
            if tokens is None:
                continue
            relative = _relative(root, path)
            if contains_with_wake(tokens):
                collector.add(
                    "late-driver-binding",
                    "with_wake permits late or repeated runtime notifier binding",
                    relative,
                )
            if contains_discarded_spawn(tokens):
                collector.add(
                    "discarded-spawn",
                    "spawner Result must not be explicitly discarded",
                    relative,
                )

            is_test_source = "tests" in path.relative_to(root).parts
            if is_test_source:
                continue
            resolved = path.resolve()
            inside_mixed = any(
                resolved == mixed_root or mixed_root in resolved.parents
                for mixed_root in mixed_roots
            )
            if not inside_mixed:
                send_calls, local_calls = legacy_future_call_counts(tokens)
                if send_calls or local_calls:
                    legacy_calls[relative] = (send_calls, local_calls)
            direct = direct_dispatcher_call_counts(tokens)
            if any(direct):
                dispatcher_calls[relative] = direct

    expected_legacy = {
        entry.path: (entry.send_calls, entry.local_calls)
        for entry in policy.legacy_callers
    }
    for path in sorted(set(legacy_calls) | set(expected_legacy)):
        observed = legacy_calls.get(path, (0, 0))
        ceiling = expected_legacy.get(path)
        if ceiling is None or any(value > limit for value, limit in zip(observed, ceiling)):
            collector.add(
                "legacy-future-growth",
                f"legacy send/local calls {observed} exceed frozen ceiling {ceiling}",
                path,
            )

    expected_dispatcher = {
        entry.path: (
            entry.dispatch_on_main_thread,
            entry.dispatch_background,
            entry.dispatch_after,
            entry.wake,
        )
        for entry in policy.dispatcher_callers
    }
    for path in sorted(set(dispatcher_calls) | set(expected_dispatcher)):
        observed = dispatcher_calls.get(path, (0, 0, 0, 0))
        ceiling = expected_dispatcher.get(path)
        if ceiling is None or any(value > limit for value, limit in zip(observed, ceiling)):
            collector.add(
                "direct-dispatcher-growth",
                "direct Dispatcher calls "
                f"{observed} exceed frozen main/background/after/wake ceiling {ceiling}",
                path,
            )

    for source_root in policy.runtime_owner_roots:
        for path in _rust_files(root, source_root, collector):
            scanned.add(path.resolve())
            tokens = _tokens(root, path, cache, collector)
            if tokens is None:
                continue
            leaked = sorted(identifiers(tokens) & LEGACY_RUNTIME_IDENTIFIERS)
            if leaked:
                collector.add(
                    "legacy-runtime-surface",
                    f"vNext runtime owner source uses legacy async identifiers: {leaked}",
                    _relative(root, path),
                )
            for error in runtime_driver_surface_errors(tokens):
                collector.add(
                    "runtime-driver-surface",
                    error,
                    _relative(root, path),
                )

    execution = root / "crates/fret-runtime/src/execution.rs"
    if not execution.is_file():
        collector.add(
            "opaque-driver-contract",
            "missing runtime execution contract source",
            "crates/fret-runtime/src/execution.rs",
        )
    else:
        tokens = _tokens(root, execution, cache, collector)
        if tokens is not None:
            for error in dispatcher_contract_errors(tokens):
                collector.add(
                    "dispatcher-contract",
                    error,
                    _relative(root, execution),
                )
            for error in opaque_driver_contract_errors(tokens):
                collector.add(
                    "opaque-driver-contract",
                    error,
                    _relative(root, execution),
                )

    for entry in policy.mixed:
        source_root = entry.resolved_source_root
        if source_root is None:
            continue
        all_identifiers: set[str] = set()
        source_tokens: list[Any] = []
        for path in _rust_files(root, source_root, collector):
            scanned.add(path.resolve())
            tokens = _tokens(root, path, cache, collector)
            if tokens is None:
                continue
            all_identifiers.update(identifiers(tokens))
            source_tokens.extend(tokens)
        missing_vnext = sorted(MIXED_VNEXT_IDENTIFIERS - all_identifiers)
        missing_legacy = sorted(MIXED_LEGACY_IDENTIFIERS - all_identifiers)
        if missing_vnext or missing_legacy:
            collector.add(
                "mixed-adapter-contract",
                f"mixed adapter is missing vNext {missing_vnext} or legacy {missing_legacy} identifiers",
                entry.source_root,
            )
        for error in future_spawner_contract_errors(source_tokens):
            collector.add("future-spawner-contract", error, entry.source_root)
        for error in legacy_future_spawner_contract_errors(source_tokens):
            collector.add("legacy-future-spawner-contract", error, entry.source_root)
        for error in rejection_ownership_errors(source_tokens):
            collector.add("rejection-ownership", error, entry.source_root)

    return len(scanned)


def check_repository(
    root: Path,
    raw_policy: Mapping[str, Any],
    metadata: Mapping[str, Any],
) -> list[Violation]:
    root = root.resolve()
    collector = Collector()
    policy = validate_policy(root, raw_policy, collector.add)
    _check_adr(root, policy, collector)
    _check_packages(root, policy, metadata, collector)
    _check_sources(root, policy, collector)
    return sorted(set(collector.violations), key=lambda item: (item.path or "", item.rule, item.message))
