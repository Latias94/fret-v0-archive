"""Validate the vNext behavior and performance mechanism baseline."""

from __future__ import annotations

import argparse
import json
import re
import sys
import tomllib
from collections import Counter
from pathlib import Path
from typing import Any, Mapping, Sequence

from .manifest_contract import (
    COMMIT_SHA_RE,
    REQUIRED_IDS,
    RequiredIds,
    Violation,
    _check_required_ids,
    _check_schema,
    _entries_by_id,
    _is_repo_relative_path,
    _string_set,
    baseline_contract_digest,
    canonical_json_digest,
    canonical_repo_relative_posix_path,
    fixture_metadata_digest,
    load_manifest,
    resolve_repo_relative_path,
    test_names_digest,
)
from .rust_tests import (
    RustTestContract,
    _attribute_is_cfg,
    discover_rust_test_contracts,
    lex_rust,
    nextest_inventory,
)
from .snapshots import (
    BaselineRefError,
    GitTreeSnapshot,
    ManifestAbsentAtRef,
    SnapshotReadError,
    WorkingTreeSnapshot,
    is_ancestor,
    manifest_at_ref,
    resolve_commit,
)


def _fixture_case_digests(value: Any, case_field: str) -> tuple[int, dict[str, str], str | None]:
    if not isinstance(value, dict):
        return 0, {}, "fixture root must be a JSON object"
    cases = value.get(case_field)
    if not isinstance(cases, list):
        return 0, {}, f"fixture field {case_field!r} must be an array"
    result: dict[str, str] = {}
    for index, case in enumerate(cases):
        if not isinstance(case, dict):
            return len(cases), {}, f"case {index} must be a JSON object"
        case_id = case.get("id")
        if not isinstance(case_id, str) or not case_id:
            return len(cases), {}, f"case {index} must have a stable non-empty id"
        if case_id in result:
            return len(cases), {}, f"duplicate case id {case_id!r}"
        result[case_id] = canonical_json_digest(case)
    return len(cases), result, None


def _manifest_fixture_case_digests(entry: Mapping[str, Any]) -> dict[str, str]:
    result: dict[str, str] = {}
    case_entries = entry.get("case_digests")
    if not isinstance(case_entries, list):
        return result
    for case_entry in case_entries:
        if not isinstance(case_entry, dict):
            continue
        case_id = case_entry.get("id")
        digest = case_entry.get("sha256")
        if isinstance(case_id, str) and isinstance(digest, str):
            result[case_id] = digest
    return result


def _check_fixtures(
    manifest: Mapping[str, Any],
    snapshot: WorkingTreeSnapshot | GitTreeSnapshot,
) -> list[Violation]:
    violations: list[Violation] = []
    for entry in manifest.get("json_fixtures", []):
        if not isinstance(entry, dict) or not _is_repo_relative_path(entry.get("path")):
            continue
        fixture_id = entry.get("id", "<unknown>")
        try:
            value = json.loads(snapshot.read_bytes(entry["path"]))
        except (SnapshotReadError, UnicodeDecodeError, json.JSONDecodeError) as error:
            violations.append(
                Violation("fixture-invalid", f"{fixture_id}: {entry['path']}: {error}")
            )
            continue
        count, case_digests, error = _fixture_case_digests(
            value, str(entry.get("case_field", ""))
        )
        if error is not None:
            violations.append(Violation("fixture-cases-invalid", f"{fixture_id}: {error}"))
            continue
        expected_case_digests = _manifest_fixture_case_digests(entry)
        for case_id in sorted(set(expected_case_digests) - set(case_digests)):
            violations.append(
                Violation(
                    "fixture-case-missing",
                    f"{fixture_id}: tracked case {case_id!r} is missing",
                )
            )
        for case_id in sorted(set(case_digests) - set(expected_case_digests)):
            violations.append(
                Violation(
                    "fixture-case-untracked",
                    f"{fixture_id}: observed untracked case {case_id!r}",
                )
            )
        for case_id in sorted(set(case_digests) & set(expected_case_digests)):
            if case_digests[case_id] != expected_case_digests[case_id]:
                violations.append(
                    Violation(
                        "fixture-case-content-drift",
                        f"{fixture_id}: case {case_id!r} SHA-256 is "
                        f"{case_digests[case_id]}, expected "
                        f"{expected_case_digests[case_id]}",
                    )
                )
        if count != entry.get("case_count"):
            violations.append(
                Violation(
                    "fixture-case-count-drift",
                    f"{fixture_id}: expected {entry.get('case_count')} cases, observed {count}",
                )
            )
        observed_case_ids_digest = test_names_digest(case_digests)
        if observed_case_ids_digest != entry.get("case_ids_sha256"):
            violations.append(
                Violation(
                    "fixture-case-id-drift",
                    f"{fixture_id}: case-id SHA-256 is {observed_case_ids_digest}, "
                    f"expected {entry.get('case_ids_sha256')}",
                )
            )
        if isinstance(value, dict):
            observed_metadata_digest = fixture_metadata_digest(
                value, str(entry.get("case_field", ""))
            )
            if observed_metadata_digest != entry.get("metadata_sha256"):
                violations.append(
                    Violation(
                        "fixture-metadata-drift",
                        f"{fixture_id}: metadata SHA-256 is {observed_metadata_digest}, "
                        f"expected {entry.get('metadata_sha256')}",
                    )
                )
        observed_digest = canonical_json_digest(value)
        if observed_digest != entry.get("normalized_sha256"):
            violations.append(
                Violation(
                    "fixture-digest-drift",
                    f"{fixture_id}: normalized SHA-256 is {observed_digest}, "
                    f"expected {entry.get('normalized_sha256')}",
                )
            )
    return violations


def _manifest_test_oracles(
    manifest: Mapping[str, Any], domain_id: str
) -> dict[str, tuple[str, ...]]:
    all_oracles = manifest.get("rust_test_oracles")
    if not isinstance(all_oracles, dict):
        return {}
    domain = all_oracles.get(domain_id)
    if not isinstance(domain, dict):
        return {}
    return {
        test_name: tuple(fingerprints)
        for test_name, fingerprints in domain.items()
        if isinstance(test_name, str)
        and isinstance(fingerprints, list)
        and all(isinstance(fingerprint, str) for fingerprint in fingerprints)
    }


def _check_test_domains(
    manifest: Mapping[str, Any],
    snapshot: WorkingTreeSnapshot | GitTreeSnapshot,
) -> tuple[list[Violation], dict[str, list[RustTestContract]]]:
    violations: list[Violation] = []
    observed_domains: dict[str, list[RustTestContract]] = {}
    for entry in manifest.get("rust_test_domains", []):
        if not isinstance(entry, dict) or not isinstance(entry.get("paths"), list):
            continue
        domain_id = entry.get("id", "<unknown>")
        try:
            contracts, missing_paths = discover_rust_test_contracts(
                snapshot, entry["paths"]
            )
        except SnapshotReadError as error:
            violations.append(
                Violation("test-source-invalid", f"{domain_id}: {error}")
            )
            continue
        observed_domains[str(domain_id)] = contracts
        names = [contract.name for contract in contracts]
        for path in missing_paths:
            violations.append(
                Violation("test-path-missing", f"{domain_id}: missing {path}")
            )
        minimum = entry.get("minimum_test_count")
        if isinstance(minimum, int) and len(names) < minimum:
            violations.append(
                Violation(
                    "test-count-below-minimum",
                    f"{domain_id}: expected at least {minimum} tests, observed {len(names)}",
                )
            )
        expected_names = entry.get("test_names")
        if isinstance(expected_names, list):
            observed_name_set = set(names)
            expected_name_set = set(expected_names)
            missing_names = sorted(expected_name_set - observed_name_set)
            unexpected_names = sorted(observed_name_set - expected_name_set)
            if missing_names:
                violations.append(
                    Violation(
                        "test-name-missing",
                        f"{domain_id}: tracked tests are missing: {missing_names}",
                    )
                )
            if unexpected_names:
                violations.append(
                    Violation(
                        "test-name-untracked",
                        f"{domain_id}: observed untracked tests: {unexpected_names}",
                    )
                )
            if len(names) != len(observed_name_set):
                violations.append(
                    Violation(
                        "test-name-duplicate",
                        f"{domain_id}: test leaf names must be unique within the domain",
                    )
                )
        required = entry.get("required_tests")
        if isinstance(required, list):
            missing_tests = sorted(set(required) - set(names))
            if missing_tests:
                violations.append(
                    Violation(
                        "required-test-missing",
                        f"{domain_id}: missing tests {missing_tests}",
                    )
                )
        observed_digest = test_names_digest(names)
        if observed_digest != entry.get("test_names_sha256"):
            violations.append(
                Violation(
                    "test-name-set-drift",
                    f"{domain_id}: test-name SHA-256 is {observed_digest}, "
                    f"expected {entry.get('test_names_sha256')}",
                )
            )

        expected_oracles = _manifest_test_oracles(manifest, str(domain_id))
        for contract in contracts:
            if not contract.oracle_fingerprints:
                violations.append(
                    Violation(
                        "test-oracle-empty",
                        f"{domain_id}/{contract.name}: test body has no oracle contract",
                    )
                )
                continue
            expected = Counter(expected_oracles.get(contract.name, ()))
            observed = Counter(contract.oracle_fingerprints)
            missing_oracles = sorted((expected - observed).elements())
            untracked_oracles = sorted((observed - expected).elements())
            if missing_oracles:
                violations.append(
                    Violation(
                        "test-oracle-missing",
                        f"{domain_id}/{contract.name}: tracked oracle fingerprints are missing: "
                        f"{missing_oracles}",
                    )
                )
            if untracked_oracles:
                violations.append(
                    Violation(
                        "test-oracle-untracked",
                        f"{domain_id}/{contract.name}: observed oracle fingerprints need "
                        f"a manifest refresh: {untracked_oracles}",
                    )
                )
    return violations, observed_domains


def _has_direct_cfg_attribute(contract: RustTestContract) -> bool:
    return any(_attribute_is_cfg(attribute) for attribute in contract.attributes)


def _check_compiled_inventory(
    manifest: Mapping[str, Any],
    observed_domains: Mapping[str, Sequence[RustTestContract]],
    inventory: Mapping[str, set[str]],
) -> list[Violation]:
    violations: list[Violation] = []
    for entry in manifest.get("rust_test_domains", []):
        if not isinstance(entry, dict):
            continue
        domain_id = str(entry.get("id", "<unknown>"))
        packages = entry.get("cargo_packages")
        if not isinstance(packages, list):
            continue
        missing_packages = sorted(
            package
            for package in packages
            if isinstance(package, str) and package not in inventory
        )
        if missing_packages:
            violations.append(
                Violation(
                    "compiled-package-missing",
                    f"{domain_id}: nextest inventory omitted packages {missing_packages}",
                )
            )
        full_names = [
            test_name
            for package in packages
            if isinstance(package, str)
            for test_name in inventory.get(package, set())
        ]
        leaf_counts = Counter(name.rsplit("::", 1)[-1] for name in full_names)
        exclusions = _string_set(entry, "host_inventory_exclusions")
        contracts = {
            contract.name: contract
            for contract in observed_domains.get(domain_id, ())
        }
        for excluded in sorted(exclusions):
            contract = contracts.get(excluded)
            if contract is not None and not _has_direct_cfg_attribute(contract):
                violations.append(
                    Violation(
                        "compiled-exclusion-unbound",
                        f"{domain_id}/{excluded}: host inventory exclusion requires "
                        "an effective file, module, or function #[cfg(...)] attribute",
                    )
                )
        for test_name in sorted(_string_set(entry, "test_names")):
            count = leaf_counts[test_name]
            if test_name in exclusions:
                continue
            if count == 0:
                violations.append(
                    Violation(
                        "compiled-test-missing",
                        f"{domain_id}/{test_name}: source test is absent from the "
                        f"nextest inventory for {packages}",
                    )
                )
            elif count > 1:
                violations.append(
                    Violation(
                        "compiled-test-ambiguous",
                        f"{domain_id}/{test_name}: leaf name appears {count} times in "
                        f"the nextest inventory for {packages}",
                    )
                )
    return violations


def _json_pointer(value: Any, pointer: str) -> Any:
    if pointer == "":
        return value
    if not pointer.startswith("/"):
        raise ValueError("JSON pointer must begin with '/'")
    current = value
    for raw_token in pointer[1:].split("/"):
        token = raw_token.replace("~1", "/").replace("~0", "~")
        if isinstance(current, list):
            current = current[int(token)]
        elif isinstance(current, dict):
            current = current[token]
        else:
            raise KeyError(token)
    return current


def _rust_const_number(source: str, symbol: str) -> int | float:
    tokens = lex_rust(source)
    for index, token in enumerate(tokens[:-1]):
        if token.text != "const" or tokens[index + 1].text != symbol:
            continue
        cursor = index + 2
        while cursor < len(tokens) and tokens[cursor].text not in {"=", ";"}:
            cursor += 1
        if cursor >= len(tokens) or tokens[cursor].text != "=":
            raise ValueError(f"const {symbol} has no literal initializer")
        end = cursor + 1
        while end < len(tokens) and tokens[end].text != ";":
            end += 1
        initializer = tokens[cursor + 1 : end]
        if len(initializer) != 1 or initializer[0].kind != "literal":
            raise ValueError(f"const {symbol} initializer is not one numeric literal")
        raw = initializer[0].text
        if raw.startswith('"') and raw.endswith('"'):
            raw = json.loads(raw)
        if not isinstance(raw, str) or re.fullmatch(
            r"[0-9_]+(?:\.[0-9_]+)?", raw
        ) is None:
            raise ValueError(f"const {symbol} initializer is not numeric: {raw!r}")
        raw = raw.replace("_", "")
        return float(raw) if "." in raw else int(raw)
    raise KeyError(symbol)


def _read_threshold(
    entry: Mapping[str, Any], snapshot: WorkingTreeSnapshot | GitTreeSnapshot
) -> int | float:
    source = snapshot.read_bytes(str(entry["path"]))
    source_kind = entry.get("source_kind")
    if source_kind == "json-pointer":
        value = json.loads(source)
        selected = _json_pointer(value, str(entry["selector"]))
        if isinstance(selected, bool) or not isinstance(selected, (int, float)):
            raise TypeError(f"selected value is not numeric: {selected!r}")
        return selected
    if source_kind == "rust-const":
        return _rust_const_number(
            source.decode("utf-8"), str(entry["selector"])
        )
    raise ValueError(f"unsupported source_kind {source_kind!r}")


def _check_thresholds(
    manifest: Mapping[str, Any],
    snapshot: WorkingTreeSnapshot | GitTreeSnapshot,
) -> list[Violation]:
    violations: list[Violation] = []
    for entry in manifest.get("thresholds", []):
        if not isinstance(entry, dict) or not _is_repo_relative_path(entry.get("path")):
            continue
        threshold_id = entry.get("id", "<unknown>")
        try:
            observed = _read_threshold(entry, snapshot)
        except (
            SnapshotReadError,
            UnicodeDecodeError,
            ValueError,
            TypeError,
            KeyError,
            IndexError,
            json.JSONDecodeError,
        ) as error:
            violations.append(
                Violation(
                    "threshold-source-invalid",
                    f"{threshold_id}: cannot read {entry.get('path')}: {error}",
                )
            )
            continue
        if observed != entry.get("value"):
            violations.append(
                Violation(
                    "threshold-source-drift",
                    f"{threshold_id}: source value is {observed}, expected {entry.get('value')}",
                )
            )
    return violations


def _baseline_relaxations(
    previous: Mapping[str, Any],
    current: Mapping[str, Any],
) -> list[str]:
    changes: list[str] = []

    if previous.get("baseline_commit") != current.get("baseline_commit"):
        changes.append("changed baseline_commit")

    previous_fixtures = _entries_by_id(previous, "json_fixtures")
    current_fixtures = _entries_by_id(current, "json_fixtures")
    for fixture_id, old in previous_fixtures.items():
        new = current_fixtures.get(fixture_id)
        if new is None:
            changes.append(f"removed fixture {fixture_id}")
            continue
        for field in ("path", "case_field"):
            if old.get(field) != new.get(field):
                changes.append(f"changed fixture {fixture_id} {field}")
        old_cases = _manifest_fixture_case_digests(old)
        new_cases = _manifest_fixture_case_digests(new)
        for case_id, old_digest in sorted(old_cases.items()):
            new_digest = new_cases.get(case_id)
            if new_digest is None:
                changes.append(f"removed fixture case {fixture_id}/{case_id}")
            elif new_digest != old_digest:
                changes.append(f"changed fixture case {fixture_id}/{case_id}")
        if old.get("metadata_sha256") != new.get("metadata_sha256"):
            changes.append(f"changed fixture metadata {fixture_id}")

    previous_domains = _entries_by_id(previous, "rust_test_domains")
    current_domains = _entries_by_id(current, "rust_test_domains")
    for domain_id, old in previous_domains.items():
        new = current_domains.get(domain_id)
        if new is None:
            changes.append(f"removed Rust test domain {domain_id}")
            continue
        old_paths = _string_set(old, "paths")
        new_paths = _string_set(new, "paths")
        for path in sorted(old_paths - new_paths):
            changes.append(f"removed Rust test path {domain_id}/{path}")
        old_tests = _string_set(old, "required_tests")
        new_tests = _string_set(new, "required_tests")
        for test_name in sorted(old_tests - new_tests):
            changes.append(f"removed required Rust test {domain_id}/{test_name}")
        old_test_names = _string_set(old, "test_names")
        new_test_names = _string_set(new, "test_names")
        for test_name in sorted(old_test_names - new_test_names):
            changes.append(f"removed Rust test {domain_id}/{test_name}")
        old_minimum = old.get("minimum_test_count")
        new_minimum = new.get("minimum_test_count")
        if isinstance(old_minimum, int) and isinstance(new_minimum, int):
            if new_minimum < old_minimum:
                changes.append(f"reduced Rust test minimum {domain_id}")

        previous_oracles = _manifest_test_oracles(previous, domain_id)
        current_oracles = _manifest_test_oracles(current, domain_id)
        for test_name, old_fingerprints in previous_oracles.items():
            new_fingerprints = current_oracles.get(test_name, ())
            removed = Counter(old_fingerprints) - Counter(new_fingerprints)
            if removed:
                changes.append(
                    f"removed or changed Rust oracle {domain_id}/{test_name}: "
                    f"{sorted(removed.elements())}"
                )

    previous_thresholds = _entries_by_id(previous, "thresholds")
    current_thresholds = _entries_by_id(current, "thresholds")
    for threshold_id, old in previous_thresholds.items():
        new = current_thresholds.get(threshold_id)
        if new is None:
            changes.append(f"removed threshold {threshold_id}")
            continue
        for field in ("direction", "source_kind", "path", "selector", "unit"):
            if old.get(field) != new.get(field):
                changes.append(f"changed threshold {threshold_id} {field}")
        old_value = old.get("value")
        new_value = new.get("value")
        direction = old.get("direction")
        if (
            isinstance(old_value, (int, float))
            and not isinstance(old_value, bool)
            and isinstance(new_value, (int, float))
            and not isinstance(new_value, bool)
        ):
            if direction == "max" and new_value > old_value:
                changes.append(
                    f"loosened max threshold {threshold_id}: {old_value} -> {new_value}"
                )
            elif direction == "min" and new_value < old_value:
                changes.append(
                    f"loosened min threshold {threshold_id}: {old_value} -> {new_value}"
                )
            elif direction == "fixed" and new_value != old_value:
                changes.append(
                    f"changed fixed threshold {threshold_id}: {old_value} -> {new_value}"
                )
    return changes


def _adr_is_accepted(text: str) -> bool:
    metadata_match = re.search(
        r"<!--\s*fret-adr-metadata\s*(\{.*?\})\s*-->",
        text,
        flags=re.DOTALL,
    )
    if metadata_match is not None:
        try:
            status = json.loads(metadata_match.group(1)).get("status", "")
        except json.JSONDecodeError:
            status = ""
        if isinstance(status, str) and status.lower().startswith("accepted"):
            return True
    return re.search(r"(?mi)^Status:\s*Accepted(?:\s|\(|$)", text) is not None


def _check_change_control(
    current: Mapping[str, Any],
    previous: Mapping[str, Any] | None,
    root: Path,
) -> list[Violation]:
    if previous is None:
        return []
    changes = _baseline_relaxations(previous, current)
    control = current.get("change_control")
    if not changes:
        if control is not None:
            return [
                Violation(
                    "unused-change-control",
                    "change_control is present but this revision does not relax the baseline",
                )
            ]
        return []
    detail = "; ".join(changes)
    if not isinstance(control, dict):
        return [
            Violation(
                "unauthorized-baseline-relaxation",
                f"baseline relaxation requires a bound Accepted behavior-change ADR: {detail}",
            )
        ]

    violations: list[Violation] = []
    expected_before = baseline_contract_digest(previous)
    expected_after = baseline_contract_digest(current)
    if control.get("from_contract_sha256") != expected_before:
        violations.append(
            Violation(
                "behavior-change-binding",
                "change_control.from_contract_sha256 does not bind the previous baseline",
            )
        )
    if control.get("to_contract_sha256") != expected_after:
        violations.append(
            Violation(
                "behavior-change-binding",
                "change_control.to_contract_sha256 does not bind the current baseline",
            )
        )
    adr_relative = control.get("behavior_change_adr")
    if not _is_repo_relative_path(adr_relative):
        return violations
    adr_path = root / str(adr_relative)
    try:
        text = adr_path.read_text(encoding="utf-8")
    except OSError as error:
        violations.append(
            Violation(
                "behavior-change-adr-missing",
                f"cannot read behavior-change ADR {adr_relative}: {error}",
            )
        )
        return violations
    if not _adr_is_accepted(text):
        violations.append(
            Violation(
                "behavior-change-adr-not-accepted",
                f"behavior-change ADR is not Accepted: {adr_relative}",
            )
        )
    lower_text = text.lower()
    if (
        "mechanism baseline" not in lower_text
        or expected_before not in text
        or expected_after not in text
    ):
        violations.append(
            Violation(
                "behavior-change-adr-unbound",
                f"{adr_relative} must name the mechanism baseline transition and both digests",
            )
        )
    return violations


def check_baseline(
    manifest: Mapping[str, Any],
    *,
    root: Path,
    previous_manifest: Mapping[str, Any] | None = None,
    compiled_inventory: Mapping[str, set[str]] | None = None,
    observed_domains_out: dict[str, set[str]] | None = None,
    required_ids: RequiredIds = REQUIRED_IDS,
) -> list[Violation]:
    violations = _check_schema(manifest)
    violations.extend(_check_required_ids(manifest, required_ids))
    if previous_manifest is not None:
        violations.extend(
            Violation(
                "comparison-schema-invalid",
                f"comparison manifest [{violation.rule}]: {violation.message}",
            )
            for violation in _check_schema(previous_manifest)
        )
        violations.extend(
            Violation(
                "comparison-required-id-missing",
                f"comparison manifest [{violation.rule}]: {violation.message}",
            )
            for violation in _check_required_ids(previous_manifest, required_ids)
        )
    snapshot = WorkingTreeSnapshot(root)
    violations.extend(_check_fixtures(manifest, snapshot))
    test_violations, observed_domains = _check_test_domains(manifest, snapshot)
    violations.extend(test_violations)
    if observed_domains_out is not None:
        observed_domains_out.update(observed_domains)
    if compiled_inventory is not None:
        violations.extend(
            _check_compiled_inventory(manifest, observed_domains, compiled_inventory)
        )
    violations.extend(_check_thresholds(manifest, snapshot))
    violations.extend(_check_change_control(manifest, previous_manifest, root))
    return violations


def _check_baseline_lineage(
    manifest: Mapping[str, Any],
    *,
    root: Path,
    compare_ref: str | None,
    initial_baseline: bool,
) -> tuple[list[Violation], str | None]:
    raw_baseline = manifest.get("baseline_commit")
    if not isinstance(raw_baseline, str) or COMMIT_SHA_RE.fullmatch(raw_baseline) is None:
        return [], None
    violations: list[Violation] = []
    try:
        baseline = resolve_commit(root, raw_baseline)
        head = resolve_commit(root, "HEAD")
        if baseline != raw_baseline:
            violations.append(
                Violation(
                    "baseline-commit-not-canonical",
                    f"baseline_commit resolves to {baseline}, expected exact full SHA",
                )
            )
        if not is_ancestor(root, baseline, head):
            violations.append(
                Violation(
                    "baseline-commit-not-ancestor",
                    f"baseline_commit {baseline} is not an ancestor of HEAD {head}",
                )
            )
        if compare_ref is not None:
            comparison = resolve_commit(root, compare_ref)
            if not is_ancestor(root, comparison, head):
                violations.append(
                    Violation(
                        "comparison-not-ancestor",
                        f"comparison commit {comparison} is not an ancestor of HEAD {head}",
                    )
                )
            if initial_baseline:
                if not is_ancestor(root, comparison, baseline):
                    violations.append(
                        Violation(
                            "initial-baseline-lineage",
                            f"initial comparison {comparison} must be an ancestor of "
                            f"baseline_commit {baseline}",
                        )
                    )
            elif not is_ancestor(root, baseline, comparison):
                violations.append(
                    Violation(
                        "baseline-comparison-lineage",
                        f"baseline_commit {baseline} must be an ancestor of "
                        f"comparison commit {comparison}",
                    )
                )
    except BaselineRefError as error:
        violations.append(
            Violation("baseline-commit-unreadable", str(error))
        )
        return violations, None
    return violations, baseline


def _check_initial_baseline_snapshot(
    manifest: Mapping[str, Any], *, root: Path, baseline_commit: str
) -> list[Violation]:
    snapshot = GitTreeSnapshot(root, baseline_commit)
    violations: list[Violation] = []
    fact_checks: list[Violation] = []
    fact_checks.extend(_check_fixtures(manifest, snapshot))
    test_violations, _ = _check_test_domains(manifest, snapshot)
    fact_checks.extend(test_violations)
    fact_checks.extend(_check_thresholds(manifest, snapshot))
    for violation in fact_checks:
        violations.append(
            Violation(
                f"baseline-{violation.rule}",
                f"{snapshot.label}: {violation.message}",
            )
        )
    return violations


def _repo_root() -> Path:
    return Path(__file__).resolve().parents[2]


def _report_violations(violations: Sequence[Violation]) -> bool:
    if not violations:
        return False
    print(f"[vnext-mechanism-baseline] {len(violations)} violation(s)")
    for violation in violations:
        print(f"  - [{violation.rule}] {violation.message}")
    return True


def main(argv: Sequence[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--manifest",
        default="tools/vnext/mechanism_baseline.toml",
        help="Canonical repo-relative POSIX baseline manifest path",
    )
    parser.add_argument(
        "--compare-ref",
        help="Git ref whose prior manifest controls baseline relaxation",
    )
    parser.add_argument(
        "--initial-baseline",
        action="store_true",
        help=(
            "Explicitly allow first introduction when the manifest is absent at a valid "
            "--compare-ref"
        ),
    )
    parser.add_argument(
        "--print-contract-digest",
        action="store_true",
        help="Print the current baseline contract digest after validation",
    )
    parser.add_argument(
        "--verify-compiled-inventory",
        action="store_true",
        help=(
            "Build and query the declared packages with cargo nextest list, then "
            "prove every host-applicable tracked test is compiled"
        ),
    )
    args = parser.parse_args(argv)

    root = _repo_root()
    manifest_relative = canonical_repo_relative_posix_path(args.manifest)
    if manifest_relative is None:
        print(
            "[vnext-mechanism-baseline] --manifest must be a canonical "
            "repo-relative POSIX path"
        )
        return 1
    manifest_path = resolve_repo_relative_path(root, manifest_relative)
    if manifest_path is None:
        print(
            "[vnext-mechanism-baseline] --manifest must resolve within repository root"
        )
        return 1
    try:
        manifest = load_manifest(manifest_path)
    except (OSError, tomllib.TOMLDecodeError) as error:
        print(f"[vnext-mechanism-baseline] cannot load {args.manifest}: {error}")
        return 1
    if args.initial_baseline and not args.compare_ref:
        print(
            "[vnext-mechanism-baseline] --initial-baseline requires --compare-ref "
            "to prove that the manifest is absent from a valid base revision"
        )
        return 1
    previous = None
    if args.compare_ref:
        try:
            previous = manifest_at_ref(root, manifest_relative, args.compare_ref)
        except ManifestAbsentAtRef as error:
            if not args.initial_baseline:
                print(
                    f"[vnext-mechanism-baseline] {error}; pass --initial-baseline only "
                    "for the reviewed first introduction"
                )
                return 1
            print(
                f"[vnext-mechanism-baseline] explicit initial baseline: {error}"
            )
        except BaselineRefError as error:
            print(
                "[vnext-mechanism-baseline] cannot load comparison baseline: "
                f"{error}"
            )
            return 1
        else:
            if args.initial_baseline:
                print(
                    "[vnext-mechanism-baseline] --initial-baseline is invalid because "
                    f"{manifest_relative} already exists at {args.compare_ref}"
                )
                return 1

    observed_domains: dict[str, set[str]] = {}
    violations = check_baseline(
        manifest,
        root=root,
        previous_manifest=previous,
        observed_domains_out=observed_domains,
    )
    lineage_violations, baseline_commit = _check_baseline_lineage(
        manifest,
        root=root,
        compare_ref=args.compare_ref,
        initial_baseline=args.initial_baseline,
    )
    violations.extend(lineage_violations)
    if args.initial_baseline and baseline_commit is not None:
        violations.extend(
            _check_initial_baseline_snapshot(
                manifest,
                root=root,
                baseline_commit=baseline_commit,
            )
        )
    if _report_violations(violations):
        return 1

    if args.verify_compiled_inventory:
        packages = {
            package
            for entry in manifest.get("rust_test_domains", [])
            if isinstance(entry, dict)
            for package in entry.get("cargo_packages", [])
            if isinstance(package, str) and package
        }
        try:
            compiled_inventory = nextest_inventory(root, packages)
        except RuntimeError as error:
            print(f"[vnext-mechanism-baseline] compiled inventory failed: {error}")
            return 1
        inventory_violations = _check_compiled_inventory(
            manifest,
            observed_domains,
            compiled_inventory,
        )
        if _report_violations(inventory_violations):
            return 1
    if args.print_contract_digest:
        print(baseline_contract_digest(manifest))
    print("[vnext-mechanism-baseline] ok")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
