"""Schema, canonical digests, and repository-contained manifest paths."""

from __future__ import annotations

import hashlib
import json
import re
import tomllib
from dataclasses import dataclass
from pathlib import Path, PurePosixPath, PureWindowsPath
from typing import Any, Iterable, Mapping


SCHEMA_VERSION = 2
KIND = "fret-vnext-mechanism-baseline"
TOP_LEVEL_KEYS = {
    "schema_version",
    "kind",
    "baseline_commit",
    "contract_adr",
    "json_fixtures",
    "rust_test_domains",
    "rust_test_oracles",
    "thresholds",
    "change_control",
}
JSON_FIXTURE_KEYS = {
    "id",
    "path",
    "case_field",
    "case_count",
    "case_digests",
    "case_ids_sha256",
    "metadata_sha256",
    "normalized_sha256",
}
FIXTURE_CASE_KEYS = {"id", "sha256"}
RUST_TEST_DOMAIN_KEYS = {
    "id",
    "paths",
    "cargo_packages",
    "host_inventory_exclusions",
    "minimum_test_count",
    "required_tests",
    "test_names",
    "test_names_sha256",
}
THRESHOLD_KEYS = {
    "id",
    "direction",
    "value",
    "unit",
    "source_kind",
    "path",
    "selector",
}
CHANGE_CONTROL_KEYS = {
    "behavior_change_adr",
    "from_contract_sha256",
    "to_contract_sha256",
}
DIRECTIONS = {"max", "min", "fixed"}
SOURCE_KINDS = {"json-pointer", "rust-const"}
HEX_64_RE = re.compile(r"^[0-9a-f]{64}$")
COMMIT_SHA_RE = re.compile(r"^(?:[0-9a-f]{40}|[0-9a-f]{64})$")


@dataclass(frozen=True)
class RequiredIds:
    fixtures: frozenset[str]
    domains: frozenset[str]
    thresholds: frozenset[str]


REQUIRED_IDS = RequiredIds(
    fixtures=frozenset(
        {
            "anchored-cross-root-coordinate-v1",
            "anchored-layout-invalidation-v1",
            "anchored-panel-placement-v1",
            "combobox-active-descendant-interaction-v1",
            "environment-view-cache-invalidation-v1",
            "focus-barrier-routing-v1",
            "focus-scope-interaction-v1",
            "focus-scope-nested-interaction-v1",
            "focus-scope-stale-parent-interaction-v1",
            "hit-test-routing-v1",
            "layout-dirty-invalidation-v1",
            "layout-primitives-v1",
            "pointer-occlusion-routing-v1",
            "pressable-key-activation-v1",
            "render-text-text-wrap-conformance-v1",
            "render-wgpu-text-wrap-conformance-v1",
            "retained-virtual-list-reconcile-v1",
            "roving-focus-interaction-v1",
            "scroll-handle-invalidation-v1",
            "semantics-relations-v1",
            "timer-dispatch-v1",
            "view-cache-lifecycle-v1",
            "virtual-list-window-update-v1",
        }
    ),
    domains=frozenset(
        {
            "docking",
            "render-text",
            "render-wgpu",
            "ui-mechanisms",
        }
    ),
    thresholds=frozenset(
        {
            "code-editor-resize-paint-cache-key-mismatch-max",
            "code-editor-resize-pointer-dispatch-us-max",
            "code-editor-resize-pointer-global-changes-max",
            "code-editor-resize-pointer-hit-test-us-max",
            "code-editor-resize-top-layout-us-max",
            "code-editor-resize-top-solve-us-max",
            "code-editor-resize-top-total-us-max",
            "docking-pointer-dispatch-us-max",
            "docking-pointer-global-changes-max",
            "docking-pointer-hit-test-us-max",
            "docking-renderer-encode-scene-us-max",
            "docking-renderer-encoder-finish-us-max",
            "docking-renderer-instance-bytes-max",
            "docking-renderer-prepare-svg-us-max",
            "docking-renderer-prepare-text-us-max",
            "docking-renderer-record-passes-us-max",
            "docking-renderer-text-ops-max",
            "docking-renderer-upload-us-max",
            "docking-top-layout-us-max",
            "docking-top-solve-us-max",
            "docking-top-total-us-max",
            "gallery-view-cache-paint-cache-key-mismatch-max",
            "gallery-view-cache-pointer-dispatch-us-max",
            "gallery-view-cache-pointer-global-changes-max",
            "gallery-view-cache-pointer-hit-test-us-max",
            "gallery-view-cache-top-layout-us-max",
            "gallery-view-cache-top-solve-us-max",
            "gallery-view-cache-top-total-us-max",
            "retained-gc-stale-liveness-offenders-max",
            "retained-parent-pointer-repair-nodes-max",
            "retained-pressure-warmup-frames-min",
            "retained-subtree-membership-scan-nodes-max",
        }
    ),
)


@dataclass(frozen=True)
class Violation:
    rule: str
    message: str


def _canonical_json_bytes(value: Any) -> bytes:
    return json.dumps(
        value,
        ensure_ascii=False,
        sort_keys=True,
        separators=(",", ":"),
    ).encode("utf-8")


def canonical_json_digest(value: Any) -> str:
    return hashlib.sha256(_canonical_json_bytes(value)).hexdigest()


def fixture_metadata_digest(value: Mapping[str, Any], case_field: str) -> str:
    metadata = {key: item for key, item in value.items() if key != case_field}
    return canonical_json_digest(metadata)


def test_names_digest(names: Iterable[str]) -> str:
    payload = "\n".join(sorted(names)).encode("utf-8")
    return hashlib.sha256(payload).hexdigest()


def baseline_contract_digest(manifest: Mapping[str, Any]) -> str:
    contract = {key: value for key, value in manifest.items() if key != "change_control"}
    return canonical_json_digest(contract)


def build_change_control(
    previous_manifest: Mapping[str, Any],
    current_manifest: Mapping[str, Any],
    adr_path: str,
) -> dict[str, str]:
    return {
        "behavior_change_adr": adr_path,
        "from_contract_sha256": baseline_contract_digest(previous_manifest),
        "to_contract_sha256": baseline_contract_digest(current_manifest),
    }


def canonical_repo_relative_posix_path(value: Any) -> str | None:
    """Return a unique repo-relative POSIX spelling, or reject an alias."""

    if not isinstance(value, str) or not value:
        return None
    if "\\" in value or "\x00" in value:
        return None
    path = PurePosixPath(value)
    windows_path = PureWindowsPath(value)
    canonical = path.as_posix()
    if (
        path.is_absolute()
        or windows_path.drive
        or not path.parts
        or ".." in path.parts
        or canonical == "."
        or value != canonical
    ):
        return None
    return canonical


def resolve_repo_relative_path(root: Path, value: Any) -> Path | None:
    """Resolve a canonical repository path without following a symlink outside root."""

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


def _is_repo_relative_path(value: Any) -> bool:
    if not isinstance(value, str) or not value:
        return False
    path = Path(value)
    return not path.is_absolute() and ".." not in path.parts


def _unknown_keys(
    value: Mapping[str, Any],
    allowed: set[str],
    *,
    owner: str,
) -> list[Violation]:
    unknown = sorted(set(value) - allowed)
    if not unknown:
        return []
    return [
        Violation(
            "schema-unknown-field",
            f"{owner} has unknown fields: {', '.join(unknown)}",
        )
    ]


def _check_unique_ids(entries: Any, owner: str) -> list[Violation]:
    if not isinstance(entries, list):
        return [Violation("schema-field-type", f"{owner} must be an array of tables")]
    violations: list[Violation] = []
    seen: set[str] = set()
    for index, entry in enumerate(entries):
        if not isinstance(entry, dict):
            violations.append(
                Violation("schema-field-type", f"{owner}[{index}] must be a table")
            )
            continue
        entry_id = entry.get("id")
        if not isinstance(entry_id, str) or not entry_id:
            violations.append(
                Violation("schema-id", f"{owner}[{index}] must have a non-empty id")
            )
            continue
        if entry_id in seen:
            violations.append(
                Violation("schema-duplicate-id", f"{owner} repeats id {entry_id!r}")
            )
        seen.add(entry_id)
    return violations


def _check_required_ids(
    manifest: Mapping[str, Any], required: RequiredIds
) -> list[Violation]:
    violations: list[Violation] = []
    for key, expected, rule, label in (
        ("json_fixtures", required.fixtures, "required-fixture-missing", "fixture"),
        (
            "rust_test_domains",
            required.domains,
            "required-domain-missing",
            "Rust test domain",
        ),
        ("thresholds", required.thresholds, "required-threshold-missing", "threshold"),
    ):
        observed = set(_entries_by_id(manifest, key))
        missing = sorted(expected - observed)
        if missing:
            violations.append(
                Violation(rule, f"checker-owned {label} IDs are missing: {missing}")
            )
    return violations


def _check_schema(manifest: Mapping[str, Any]) -> list[Violation]:
    violations = _unknown_keys(manifest, TOP_LEVEL_KEYS, owner="manifest")
    if manifest.get("schema_version") != SCHEMA_VERSION:
        violations.append(
            Violation(
                "schema-version",
                f"schema_version must be {SCHEMA_VERSION}",
            )
        )
    if manifest.get("kind") != KIND:
        violations.append(Violation("schema-kind", f"kind must be {KIND!r}"))
    baseline_commit = manifest.get("baseline_commit")
    if not isinstance(baseline_commit, str) or COMMIT_SHA_RE.fullmatch(
        baseline_commit
    ) is None:
        violations.append(
            Violation(
                "schema-baseline-commit",
                "baseline_commit must be a canonical lowercase full commit SHA",
            )
        )
    if not _is_repo_relative_path(manifest.get("contract_adr")):
        violations.append(
            Violation("schema-contract-adr", "contract_adr must be a repo-relative path")
        )

    fixtures = manifest.get("json_fixtures")
    domains = manifest.get("rust_test_domains")
    thresholds = manifest.get("thresholds")
    violations.extend(_check_unique_ids(fixtures, "json_fixtures"))
    violations.extend(_check_unique_ids(domains, "rust_test_domains"))
    violations.extend(_check_unique_ids(thresholds, "thresholds"))

    if isinstance(fixtures, list):
        for index, entry in enumerate(fixtures):
            if not isinstance(entry, dict):
                continue
            owner = f"json_fixtures[{index}]"
            violations.extend(_unknown_keys(entry, JSON_FIXTURE_KEYS, owner=owner))
            if not _is_repo_relative_path(entry.get("path")):
                violations.append(
                    Violation("schema-path", f"{owner}.path must be repo-relative")
                )
            if not isinstance(entry.get("case_field"), str) or not entry.get("case_field"):
                violations.append(
                    Violation("schema-case-field", f"{owner}.case_field must be non-empty")
                )
            if not isinstance(entry.get("case_count"), int) or entry.get("case_count", -1) < 0:
                violations.append(
                    Violation("schema-case-count", f"{owner}.case_count must be non-negative")
                )
            case_digests = entry.get("case_digests")
            if not isinstance(case_digests, list):
                violations.append(
                    Violation(
                        "schema-case-digests",
                        f"{owner}.case_digests must be an array of id/SHA-256 tables",
                    )
                )
            else:
                seen_case_ids: set[str] = set()
                for case_index, case_entry in enumerate(case_digests):
                    case_owner = f"{owner}.case_digests[{case_index}]"
                    if not isinstance(case_entry, dict):
                        violations.append(
                            Violation(
                                "schema-case-digests",
                                f"{case_owner} must be a table",
                            )
                        )
                        continue
                    violations.extend(
                        _unknown_keys(case_entry, FIXTURE_CASE_KEYS, owner=case_owner)
                    )
                    case_id = case_entry.get("id")
                    if not isinstance(case_id, str) or not case_id:
                        violations.append(
                            Violation(
                                "schema-case-digest-id",
                                f"{case_owner}.id must be non-empty",
                            )
                        )
                    elif case_id in seen_case_ids:
                        violations.append(
                            Violation(
                                "schema-case-digest-id",
                                f"{owner}.case_digests repeats id {case_id!r}",
                            )
                        )
                    else:
                        seen_case_ids.add(case_id)
                    case_digest = case_entry.get("sha256")
                    if not isinstance(case_digest, str) or not HEX_64_RE.fullmatch(
                        case_digest
                    ):
                        violations.append(
                            Violation(
                                "schema-case-digest",
                                f"{case_owner}.sha256 must be lowercase SHA-256",
                            )
                        )
                if isinstance(entry.get("case_count"), int) and entry.get(
                    "case_count"
                ) != len(case_digests):
                    violations.append(
                        Violation(
                            "schema-case-count",
                            f"{owner}.case_count must equal len(case_digests)",
                        )
                    )
                if len(seen_case_ids) == len(case_digests):
                    expected_ids_digest = test_names_digest(seen_case_ids)
                    if entry.get("case_ids_sha256") != expected_ids_digest:
                        violations.append(
                            Violation(
                                "schema-case-id-digest",
                                f"{owner}.case_ids_sha256 does not match case_digests",
                            )
                        )
            case_ids_digest = entry.get("case_ids_sha256")
            if not isinstance(case_ids_digest, str) or not HEX_64_RE.fullmatch(
                case_ids_digest
            ):
                violations.append(
                    Violation(
                        "schema-case-id-digest",
                        f"{owner}.case_ids_sha256 must be lowercase SHA-256",
                    )
                )
            metadata_digest = entry.get("metadata_sha256")
            if not isinstance(metadata_digest, str) or not HEX_64_RE.fullmatch(
                metadata_digest
            ):
                violations.append(
                    Violation(
                        "schema-fixture-metadata-digest",
                        f"{owner}.metadata_sha256 must be lowercase SHA-256",
                    )
                )
            digest = entry.get("normalized_sha256")
            if not isinstance(digest, str) or not HEX_64_RE.fullmatch(digest):
                violations.append(
                    Violation(
                        "schema-fixture-digest",
                        f"{owner}.normalized_sha256 must be lowercase SHA-256",
                    )
                )

    if isinstance(domains, list):
        for index, entry in enumerate(domains):
            if not isinstance(entry, dict):
                continue
            owner = f"rust_test_domains[{index}]"
            violations.extend(_unknown_keys(entry, RUST_TEST_DOMAIN_KEYS, owner=owner))
            paths = entry.get("paths")
            if not isinstance(paths, list) or not paths or not all(
                _is_repo_relative_path(path) for path in paths
            ):
                violations.append(
                    Violation(
                        "schema-test-paths",
                        f"{owner}.paths must contain repo-relative paths",
                    )
                )
            cargo_packages = entry.get("cargo_packages")
            if (
                not isinstance(cargo_packages, list)
                or not cargo_packages
                or not all(
                    isinstance(package, str) and package for package in cargo_packages
                )
            ):
                violations.append(
                    Violation(
                        "schema-cargo-packages",
                        f"{owner}.cargo_packages must be a non-empty array of package names",
                    )
                )
            elif len(cargo_packages) != len(set(cargo_packages)):
                violations.append(
                    Violation(
                        "schema-cargo-packages",
                        f"{owner}.cargo_packages contains duplicates",
                    )
                )
            exclusions = entry.get("host_inventory_exclusions", [])
            if not isinstance(exclusions, list) or not all(
                isinstance(name, str) and name for name in exclusions
            ):
                violations.append(
                    Violation(
                        "schema-host-inventory-exclusions",
                        f"{owner}.host_inventory_exclusions must be an array of test names",
                    )
                )
            elif len(exclusions) != len(set(exclusions)):
                violations.append(
                    Violation(
                        "schema-host-inventory-exclusions",
                        f"{owner}.host_inventory_exclusions contains duplicates",
                    )
                )
            minimum = entry.get("minimum_test_count")
            if not isinstance(minimum, int) or minimum < 1:
                violations.append(
                    Violation(
                        "schema-test-minimum",
                        f"{owner}.minimum_test_count must be positive",
                    )
                )
            required = entry.get("required_tests")
            if not isinstance(required, list) or not all(
                isinstance(name, str) and name for name in required
            ):
                violations.append(
                    Violation(
                        "schema-required-tests",
                        f"{owner}.required_tests must be an array of names",
                    )
                )
            elif len(required) != len(set(required)):
                violations.append(
                    Violation(
                        "schema-required-tests",
                        f"{owner}.required_tests contains duplicates",
                    )
                )
            test_names = entry.get("test_names")
            if not isinstance(test_names, list) or not test_names or not all(
                isinstance(name, str) and name for name in test_names
            ):
                violations.append(
                    Violation(
                        "schema-test-names",
                        f"{owner}.test_names must be a non-empty array of names",
                    )
                )
            elif len(test_names) != len(set(test_names)):
                violations.append(
                    Violation(
                        "schema-test-names",
                        f"{owner}.test_names contains duplicates",
                    )
                )
            else:
                if test_names != sorted(test_names):
                    violations.append(
                        Violation(
                            "schema-test-names",
                            f"{owner}.test_names must be sorted",
                        )
                    )
                if isinstance(required, list):
                    missing_required = sorted(set(required) - set(test_names))
                    if missing_required:
                        violations.append(
                            Violation(
                                "schema-required-tests",
                                f"{owner}.required_tests are absent from test_names: "
                                f"{missing_required}",
                            )
                        )
                if isinstance(exclusions, list):
                    unknown_exclusions = sorted(set(exclusions) - set(test_names))
                    if unknown_exclusions:
                        violations.append(
                            Violation(
                                "schema-host-inventory-exclusions",
                                f"{owner}.host_inventory_exclusions are absent from "
                                f"test_names: {unknown_exclusions}",
                            )
                        )
                if isinstance(minimum, int) and minimum > len(test_names):
                    violations.append(
                        Violation(
                            "schema-test-minimum",
                            f"{owner}.minimum_test_count exceeds len(test_names)",
                        )
                    )
                expected_test_digest = test_names_digest(test_names)
                if entry.get("test_names_sha256") != expected_test_digest:
                    violations.append(
                        Violation(
                            "schema-test-digest",
                            f"{owner}.test_names_sha256 does not match test_names",
                        )
                    )
            digest = entry.get("test_names_sha256")
            if not isinstance(digest, str) or not HEX_64_RE.fullmatch(digest):
                violations.append(
                    Violation(
                        "schema-test-digest",
                        f"{owner}.test_names_sha256 must be lowercase SHA-256",
                    )
                )

    rust_oracles = manifest.get("rust_test_oracles")
    if not isinstance(rust_oracles, dict):
        violations.append(
            Violation(
                "schema-rust-test-oracles",
                "rust_test_oracles must be a table keyed by domain and test",
            )
        )
    elif isinstance(domains, list):
        domain_entries = _entries_by_id(manifest, "rust_test_domains")
        unknown_domains = sorted(set(rust_oracles) - set(domain_entries))
        if unknown_domains:
            violations.append(
                Violation(
                    "schema-rust-test-oracles",
                    f"rust_test_oracles has unknown domains: {unknown_domains}",
                )
            )
        for domain_id, domain in domain_entries.items():
            expected_tests = _string_set(domain, "test_names")
            oracle_table = rust_oracles.get(domain_id)
            if not isinstance(oracle_table, dict):
                violations.append(
                    Violation(
                        "schema-rust-test-oracles",
                        f"rust_test_oracles.{domain_id} must be a test table",
                    )
                )
                continue
            missing_tests = sorted(expected_tests - set(oracle_table))
            extra_tests = sorted(set(oracle_table) - expected_tests)
            if missing_tests:
                violations.append(
                    Violation(
                        "schema-test-oracle-missing",
                        f"{domain_id}: tests without an oracle contract: {missing_tests}",
                    )
                )
            if extra_tests:
                violations.append(
                    Violation(
                        "schema-test-oracle-untracked",
                        f"{domain_id}: oracle contracts without tracked tests: {extra_tests}",
                    )
                )
            for test_name, fingerprints in oracle_table.items():
                owner = f"rust_test_oracles.{domain_id}.{test_name}"
                if (
                    not isinstance(fingerprints, list)
                    or not fingerprints
                    or not all(
                        isinstance(fingerprint, str)
                        and HEX_64_RE.fullmatch(fingerprint)
                        for fingerprint in fingerprints
                    )
                ):
                    violations.append(
                        Violation(
                            "schema-test-oracle",
                            f"{owner} must be a non-empty array of lowercase SHA-256 values",
                        )
                    )
                elif fingerprints != sorted(fingerprints):
                    violations.append(
                        Violation(
                            "schema-test-oracle",
                            f"{owner} must be sorted",
                        )
                    )

    if isinstance(thresholds, list):
        for index, entry in enumerate(thresholds):
            if not isinstance(entry, dict):
                continue
            owner = f"thresholds[{index}]"
            violations.extend(_unknown_keys(entry, THRESHOLD_KEYS, owner=owner))
            if entry.get("direction") not in DIRECTIONS:
                violations.append(
                    Violation(
                        "schema-threshold-direction",
                        f"{owner}.direction must be one of {sorted(DIRECTIONS)}",
                    )
                )
            value = entry.get("value")
            if isinstance(value, bool) or not isinstance(value, (int, float)):
                violations.append(
                    Violation(
                        "schema-threshold-value",
                        f"{owner}.value must be numeric",
                    )
                )
            if not isinstance(entry.get("unit"), str) or not entry.get("unit"):
                violations.append(
                    Violation("schema-threshold-unit", f"{owner}.unit must be non-empty")
                )
            source_kind = entry.get("source_kind")
            if source_kind not in SOURCE_KINDS:
                violations.append(
                    Violation(
                        "schema-threshold-source-kind",
                        f"{owner}.source_kind must be one of {sorted(SOURCE_KINDS)}",
                    )
                )
            if not _is_repo_relative_path(entry.get("path")):
                violations.append(
                    Violation("schema-path", f"{owner}.path must be repo-relative")
                )
            selector = entry.get("selector")
            if not isinstance(selector, str) or not selector:
                violations.append(
                    Violation(
                        "schema-threshold-selector",
                        f"{owner}.selector is required for numeric threshold sources",
                    )
                )

    change_control = manifest.get("change_control")
    if change_control is not None:
        if not isinstance(change_control, dict):
            violations.append(
                Violation("schema-change-control", "change_control must be a table")
            )
        else:
            violations.extend(
                _unknown_keys(change_control, CHANGE_CONTROL_KEYS, owner="change_control")
            )
            if not _is_repo_relative_path(change_control.get("behavior_change_adr")):
                violations.append(
                    Violation(
                        "schema-change-control-adr",
                        "change_control.behavior_change_adr must be repo-relative",
                    )
                )
            for key in ("from_contract_sha256", "to_contract_sha256"):
                digest = change_control.get(key)
                if not isinstance(digest, str) or not HEX_64_RE.fullmatch(digest):
                    violations.append(
                        Violation(
                            "schema-change-control-digest",
                            f"change_control.{key} must be lowercase SHA-256",
                        )
                    )
    return violations


def _entries_by_id(manifest: Mapping[str, Any], key: str) -> dict[str, Mapping[str, Any]]:
    result: dict[str, Mapping[str, Any]] = {}
    entries = manifest.get(key)
    if not isinstance(entries, list):
        return result
    for entry in entries:
        if isinstance(entry, dict) and isinstance(entry.get("id"), str):
            result[entry["id"]] = entry
    return result


def _string_set(entry: Mapping[str, Any], key: str) -> set[str]:
    values = entry.get(key)
    if not isinstance(values, list):
        return set()
    return {value for value in values if isinstance(value, str)}


def load_manifest(path: Path) -> dict[str, Any]:
    with path.open("rb") as handle:
        return tomllib.load(handle)
