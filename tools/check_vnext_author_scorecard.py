#!/usr/bin/env python3
"""Enforce the vNext cold-author ceremony scorecard against pinned GPUI evidence."""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import subprocess
import sys
import tempfile
import tomllib
from pathlib import Path
from typing import Any, Sequence


ROOT = Path(__file__).resolve().parent.parent
DEFAULT_CONFIG = "tools/vnext/author_scorecard.toml"
VALID_ROLES = {"component", "domain", "event", "framework-wrapper", "view"}
REQUIRED_U8_CASES = {
    "stateless_child": {
        "fret_source": "tools/fixtures/vnext-author-scorecard/fret/src/cases/stateless_child.rs",
        "gpui_source": "tools/fixtures/vnext-author-scorecard/gpui/cases/stateless_child.rs",
        "fret_roles": {"Badge": "component"},
        "gpui_roles": {"Badge": "component"},
        "fret_expected": {
            "declared_type_count": 1,
            "explicit_trait_impls": 1,
            "declared_generic_parameters": 0,
            "explicit_context_parameters": 1,
            "task_generic_arguments": 0,
        },
        "fret_limits": {
            "framework_wrappers": 0,
            "derive_requests": 0,
            "explicit_conversion_calls": 0,
            "advanced_imports": 0,
            "glob_imports": 0,
            "module_aliases": 0,
            "unsafe_impls": 0,
            "unsafe_blocks": 0,
        },
    },
    "stateful_child": {
        "fret_source": "tools/fixtures/vnext-author-scorecard/fret/src/cases/stateful_child.rs",
        "gpui_source": "tools/fixtures/vnext-author-scorecard/gpui/cases/stateful_child.rs",
        "fret_roles": {"ChildView": "view", "ParentView": "view"},
        "gpui_roles": {"ChildView": "view", "ParentView": "view"},
        "fret_expected": {
            "declared_type_count": 2,
            "explicit_trait_impls": 2,
            "declared_generic_parameters": 0,
            "explicit_context_parameters": 2,
            "task_generic_arguments": 0,
        },
        "fret_limits": {
            "framework_wrappers": 0,
            "derive_requests": 0,
            "explicit_conversion_calls": 0,
            "advanced_imports": 0,
            "glob_imports": 0,
            "module_aliases": 0,
            "unsafe_impls": 0,
            "unsafe_blocks": 0,
        },
    },
    "owned_work": {
        "fret_source": "tools/fixtures/vnext-author-scorecard/fret/src/cases/owned_work.rs",
        "gpui_source": "tools/fixtures/vnext-author-scorecard/gpui/cases/owned_work.rs",
        "fret_roles": {"OwnedWorkState": "domain"},
        "gpui_roles": {"OwnedWorkState": "domain"},
        "fret_expected": {
            "declared_type_count": 1,
            "explicit_trait_impls": 0,
            "declared_generic_parameters": 0,
            "explicit_context_parameters": 1,
            "task_generic_arguments": 0,
        },
        "fret_limits": {
            "framework_wrappers": 0,
            "derive_requests": 0,
            "explicit_conversion_calls": 0,
            "advanced_imports": 0,
            "glob_imports": 0,
            "module_aliases": 0,
            "unsafe_impls": 0,
            "unsafe_blocks": 0,
        },
    },
}
FROZEN_U8_CONFIG = {
    "gpui_revision": "97110fd5a119eb5fad49524dc04d7c042193e8ab",
    "tool_manifest": "tools/vnext/author_scorecard/Cargo.toml",
    "fret_fixture_manifest": "tools/fixtures/vnext-author-scorecard/fret/Cargo.toml",
    "fret_source_root": "tools/fixtures/vnext-author-scorecard/fret/src",
    "gpui_fixture_root": "tools/fixtures/vnext-author-scorecard/gpui",
    "gpui_upstream_manifest": "tools/fixtures/vnext-author-scorecard/gpui/upstream.toml",
    "compared_metrics": [
        "framework_wrappers",
        "explicit_trait_impls",
        "derive_requests",
        "declared_generic_parameters",
        "explicit_generic_arguments",
        "explicit_context_parameters",
        "context_argument_passes",
        "explicit_conversion_calls",
        "advanced_imports",
        "glob_imports",
        "module_aliases",
        "unsafe_impls",
        "unsafe_blocks",
    ],
    "fret_framework_roots": ["fret", "fret_core", "fret_runtime", "fret_ui"],
    "fret_normal_imports": [
        "fret::ComponentCx",
        "fret::Entity",
        "fret::IntoElement",
        "fret::RenderOnce",
        "fret::Subscription",
        "fret::Task",
        "fret::UpdateCx",
        "fret::View",
        "fret::ViewCx",
        "fret::authoring::Fragment",
        "fret::authoring::ParentElement",
        "fret::sources::ByteChannelSender",
        "fret::sources::byte_channel",
    ],
    "gpui_framework_roots": ["gpui", "gpui_platform"],
    "gpui_normal_imports": [
        "gpui::App",
        "gpui::Context",
        "gpui::Entity",
        "gpui::IntoElement",
        "gpui::ParentElement",
        "gpui::Render",
        "gpui::RenderOnce",
        "gpui::Subscription",
        "gpui::Task",
        "gpui::Window",
        "gpui::div",
    ],
}
FROZEN_GPUI_UPSTREAM_MANIFEST_SHA256 = (
    "d68f4ff6e0f103cd065469f1b64442adb1dde5a2eabe080ba0731bab9f45543d"
)


class ScorecardError(RuntimeError):
    pass


def resolve_inside_root(root: Path, value: object) -> Path:
    if not isinstance(value, str) or not value:
        raise ScorecardError("repository-relative path must be a non-empty string")
    path = (root / value).resolve()
    if not path.is_relative_to(root):
        raise ScorecardError(f"path escapes repository root: {value}")
    return path


def command_output(result: subprocess.CompletedProcess[str]) -> str:
    return f"stdout:\n{result.stdout}\nstderr:\n{result.stderr}"


def load_config(config_path: Path) -> dict[str, Any]:
    if not config_path.is_file():
        raise ScorecardError(f"scorecard config is missing: {config_path}")
    with config_path.open("rb") as file:
        config = tomllib.load(file)
    if config.get("schema_version") != 1:
        raise ScorecardError("scorecard config must declare schema_version = 1")
    if config.get("phase") != "u8":
        raise ScorecardError("the checked-in scorecard must describe the U8 corpus")
    for field in (
        "fret_fixture_manifest",
        "fret_source_root",
        "gpui_fixture_root",
        "gpui_revision",
        "gpui_upstream_manifest",
        "tool_manifest",
    ):
        if not isinstance(config.get(field), str) or not config[field]:
            raise ScorecardError(f"scorecard config is missing a non-empty {field!r}")
    if not isinstance(config.get("cases"), list) or not config["cases"]:
        raise ScorecardError("scorecard config must declare at least one paired case")
    if not isinstance(config.get("compared_metrics"), list):
        raise ScorecardError("scorecard config must declare compared_metrics")
    return config


def verify_u8_corpus(config: dict[str, Any]) -> None:
    for field, expected_value in FROZEN_U8_CONFIG.items():
        if config.get(field) != expected_value:
            raise ScorecardError(
                f"U8 scorecard {field} disagrees with the frozen policy"
            )
    if config.get("allowances", []):
        raise ScorecardError("the frozen U8 scorecard cannot declare ceremony allowances")

    declared: dict[str, dict[str, Any]] = {}
    for case in config["cases"]:
        if not isinstance(case, dict):
            raise ScorecardError("scorecard cases must be tables")
        case_id = case.get("id")
        if not isinstance(case_id, str) or not case_id:
            raise ScorecardError("scorecard case has no non-empty id")
        if case_id in declared:
            raise ScorecardError(f"duplicate scorecard case id: {case_id}")
        declared[case_id] = case

    if declared.keys() != REQUIRED_U8_CASES.keys():
        missing = sorted(REQUIRED_U8_CASES.keys() - declared.keys())
        unexpected = sorted(declared.keys() - REQUIRED_U8_CASES.keys())
        raise ScorecardError(
            "U8 scorecard case ids must exactly match the frozen corpus; "
            f"missing={missing}, unexpected={unexpected}"
        )
    for case_id, expected in REQUIRED_U8_CASES.items():
        case = declared[case_id]
        for field, expected_value in expected.items():
            if case.get(field) != expected_value:
                raise ScorecardError(
                    f"{case_id}: frozen U8 {field} disagrees with the required corpus"
                )


def run_fixture_cargo(
    manifest: Path, target_dir: Path, *arguments: str
) -> subprocess.CompletedProcess[str]:
    environment = os.environ.copy()
    environment["CARGO_TARGET_DIR"] = str(target_dir)
    environment["CARGO_TERM_COLOR"] = "never"
    return subprocess.run(
        [
            "cargo",
            *arguments,
            "--offline",
            "--locked",
            "--manifest-path",
            str(manifest),
        ],
        cwd=manifest.parent,
        env=environment,
        check=False,
        capture_output=True,
        text=True,
    )


def verify_fret_fixture(root: Path, config: dict[str, Any], target_dir: Path) -> None:
    manifest = resolve_inside_root(root, config["fret_fixture_manifest"])
    expected_fret_manifest = (root / "ecosystem" / "fret" / "Cargo.toml").resolve()
    metadata = run_fixture_cargo(
        manifest, target_dir, "metadata", "--format-version=1", "--no-deps"
    )
    if metadata.returncode != 0:
        raise ScorecardError(
            "scorecard Fret fixture metadata failed\n" + command_output(metadata)
        )

    payload = json.loads(metadata.stdout)
    fixture = next(
        (
            package
            for package in payload["packages"]
            if Path(package["manifest_path"]).resolve() == manifest
        ),
        None,
    )
    if fixture is None:
        raise ScorecardError("scorecard Fret fixture is missing from cargo metadata")

    dependencies = fixture["dependencies"]
    if len(dependencies) != 1:
        names = [dependency["name"] for dependency in dependencies]
        raise ScorecardError(
            "scorecard Fret fixture must depend directly on exactly `fret`; "
            f"found {names}"
        )
    dependency = dependencies[0]
    dependency_path = Path(dependency["path"]) / "Cargo.toml"
    if (
        dependency["name"] != "fret"
        or dependency["kind"] is not None
        or dependency_path.resolve() != expected_fret_manifest
        or dependency["uses_default_features"]
        or dependency["features"]
    ):
        raise ScorecardError(
            "scorecard Fret fixture must use only the local `fret` package with "
            "default features disabled and no explicit feature opt-ins"
        )

    check = run_fixture_cargo(manifest, target_dir, "check")
    if check.returncode != 0:
        raise ScorecardError(
            "scorecard Fret authoring corpus does not compile\n" + command_output(check)
        )


def verify_gpui_evidence(root: Path, config: dict[str, Any]) -> None:
    verify_u8_corpus(config)
    manifest = resolve_inside_root(root, config["gpui_upstream_manifest"])
    if not manifest.is_file():
        raise ScorecardError(f"GPUI evidence manifest is missing: {manifest}")
    actual_manifest_hash = hashlib.sha256(manifest.read_bytes()).hexdigest()
    if actual_manifest_hash != FROZEN_GPUI_UPSTREAM_MANIFEST_SHA256:
        raise ScorecardError(
            "GPUI evidence manifest hash disagrees with frozen U8 policy: "
            f"expected {FROZEN_GPUI_UPSTREAM_MANIFEST_SHA256}, found {actual_manifest_hash}"
        )
    with manifest.open("rb") as file:
        evidence = tomllib.load(file)
    if evidence.get("schema_version") != 1:
        raise ScorecardError("GPUI evidence manifest must declare schema_version = 1")
    if evidence.get("revision") != config["gpui_revision"]:
        raise ScorecardError("scorecard and GPUI evidence revision disagree")
    repository = evidence.get("repository")
    if not isinstance(repository, str) or not repository:
        raise ScorecardError("GPUI evidence manifest has no repository path")
    repo_path = resolve_inside_root(root, repository)
    revision = subprocess.run(
        ["git", "-C", str(repo_path), "rev-parse", "HEAD"],
        cwd=root,
        check=False,
        capture_output=True,
        text=True,
    )
    if revision.returncode != 0:
        raise ScorecardError(
            "pinned GPUI checkout is unavailable\n" + command_output(revision)
        )
    if revision.stdout.strip() != config["gpui_revision"]:
        raise ScorecardError(
            "pinned GPUI checkout is at an unexpected revision: "
            f"expected {config['gpui_revision']}, found {revision.stdout.strip()}"
        )

    sources = evidence.get("sources")
    if not isinstance(sources, list) or not sources:
        raise ScorecardError("GPUI evidence manifest must list source hashes")
    source_paths: set[str] = set()
    for source in sources:
        if not isinstance(source, dict):
            raise ScorecardError("GPUI evidence source entries must be tables")
        relative_path = source.get("path")
        expected_hash = source.get("sha256")
        if not isinstance(relative_path, str) or not isinstance(expected_hash, str):
            raise ScorecardError("GPUI evidence source entries need path and sha256")
        path = resolve_inside_root(repo_path, relative_path)
        if not path.is_file():
            raise ScorecardError(f"pinned GPUI source is missing: {relative_path}")
        actual_hash = hashlib.sha256(path.read_bytes()).hexdigest()
        if actual_hash != expected_hash:
            raise ScorecardError(
                f"pinned GPUI source hash drifted for {relative_path}: "
                f"expected {expected_hash}, found {actual_hash}"
            )
        source_paths.add(relative_path)

    adapted_cases = evidence.get("adapted_cases")
    if not isinstance(adapted_cases, list) or not adapted_cases:
        raise ScorecardError("GPUI evidence manifest must list adapted case hashes")
    fixture_root = resolve_inside_root(root, config["gpui_fixture_root"])
    adapted_paths: set[Path] = set()
    for adapted_case in adapted_cases:
        if not isinstance(adapted_case, dict):
            raise ScorecardError("GPUI adapted case entries must be tables")
        relative_path = adapted_case.get("path")
        expected_hash = adapted_case.get("sha256")
        upstream_sources = adapted_case.get("upstream_sources")
        if not isinstance(relative_path, str) or not isinstance(expected_hash, str):
            raise ScorecardError("GPUI adapted case entries need path and sha256")
        if (
            not isinstance(upstream_sources, list)
            or not upstream_sources
            or not all(isinstance(source, str) and source for source in upstream_sources)
        ):
            raise ScorecardError(
                "GPUI adapted case entries need non-empty upstream_sources"
            )
        if len(set(upstream_sources)) != len(upstream_sources):
            raise ScorecardError(
                f"GPUI adapted case repeats an upstream source: {relative_path}"
            )
        missing_sources = sorted(set(upstream_sources) - source_paths)
        if missing_sources:
            raise ScorecardError(
                f"GPUI adapted case references unhashed upstream sources: {missing_sources}"
            )
        path = (fixture_root / relative_path).resolve()
        if not path.is_relative_to(fixture_root):
            raise ScorecardError(f"GPUI adapted case escapes fixture root: {relative_path}")
        if not path.is_file():
            raise ScorecardError(f"GPUI adapted case is missing: {relative_path}")
        if path in adapted_paths:
            raise ScorecardError(f"duplicate GPUI adapted case: {relative_path}")
        actual_hash = hashlib.sha256(path.read_bytes()).hexdigest()
        if actual_hash != expected_hash:
            raise ScorecardError(
                f"GPUI adapted case hash drifted for {relative_path}: "
                f"expected {expected_hash}, found {actual_hash}"
            )
        adapted_paths.add(path)

    required_adapted_paths = {
        resolve_inside_root(root, required["gpui_source"])
        for required in REQUIRED_U8_CASES.values()
    }
    if adapted_paths != required_adapted_paths:
        missing = sorted(
            str(path.relative_to(root)) for path in required_adapted_paths - adapted_paths
        )
        unexpected = sorted(
            str(path.relative_to(root)) for path in adapted_paths - required_adapted_paths
        )
        raise ScorecardError(
            "GPUI adapted cases must exactly match the frozen U8 corpus; "
            f"missing={missing}, unexpected={unexpected}"
        )

    for case_id, required in REQUIRED_U8_CASES.items():
        source = resolve_inside_root(root, required["gpui_source"])
        if not source.is_relative_to(fixture_root):
            raise ScorecardError(f"{case_id}: GPUI source must stay inside the GPUI fixture")
        if source not in adapted_paths:
            raise ScorecardError(
                f"{case_id}: GPUI source has no pinned adapted-case evidence"
            )


def run_analyzer(
    root: Path,
    tool_manifest: Path,
    sources: Sequence[Path],
    target_dir: Path,
) -> dict[Path, dict[str, Any]]:
    environment = os.environ.copy()
    environment["CARGO_TARGET_DIR"] = str(target_dir)
    environment["CARGO_TERM_COLOR"] = "never"
    command = [
        "cargo",
        "run",
        "--offline",
        "--locked",
        "--quiet",
        "--manifest-path",
        str(tool_manifest),
        "--",
        *(str(source) for source in sources),
    ]
    result = subprocess.run(
        command,
        cwd=root,
        env=environment,
        check=False,
        capture_output=True,
        text=True,
    )
    if result.returncode != 0:
        raise ScorecardError("author scorecard AST analysis failed\n" + command_output(result))
    try:
        reports = json.loads(result.stdout)
    except json.JSONDecodeError as error:
        raise ScorecardError(
            "author scorecard emitted invalid JSON\n" + command_output(result)
        ) from error
    if not isinstance(reports, list) or len(reports) != len(sources):
        raise ScorecardError("author scorecard returned an unexpected number of reports")
    by_path: dict[Path, dict[str, Any]] = {}
    for report in reports:
        if not isinstance(report, dict) or not isinstance(report.get("source"), str):
            raise ScorecardError("author scorecard returned a malformed report")
        path = Path(report["source"]).resolve()
        if path in by_path or path not in sources:
            raise ScorecardError("author scorecard reported an unknown or duplicate source")
        if not isinstance(report.get("metrics"), dict):
            raise ScorecardError("author scorecard report has no metrics object")
        by_path[path] = report["metrics"]
    return by_path


def profile_case(
    metrics: dict[str, Any],
    roles: dict[str, Any],
    framework_roots: Sequence[str],
    normal_imports: Sequence[str],
) -> dict[str, int]:
    declared_types = metrics.get("declared_types")
    if not isinstance(declared_types, list):
        raise ScorecardError("AST report has no declared_types list")
    type_names: set[str] = set()
    for declared in declared_types:
        if not isinstance(declared, dict) or not isinstance(declared.get("name"), str):
            raise ScorecardError("AST report has a malformed declared type")
        type_names.add(declared["name"])

    if not isinstance(roles, dict):
        raise ScorecardError("case roles must be an inline table")
    role_names = set(roles)
    missing = sorted(type_names - role_names)
    extra = sorted(role_names - type_names)
    if missing or extra:
        fragments = []
        if missing:
            fragments.append(f"missing role classifications for {missing}")
        if extra:
            fragments.append(f"role classifications name no declared type: {extra}")
        raise ScorecardError("; ".join(fragments))
    invalid_roles = sorted({value for value in roles.values() if value not in VALID_ROLES})
    if invalid_roles:
        raise ScorecardError(f"unknown type roles: {invalid_roles}")

    imports = metrics.get("imports")
    if not isinstance(imports, list) or not all(isinstance(item, str) for item in imports):
        raise ScorecardError("AST report has a malformed imports list")
    framework_roots_set = set(framework_roots)
    normal_imports_set = set(normal_imports)
    advanced_imports = sum(
        item.split("::", 1)[0] in framework_roots_set and item not in normal_imports_set
        for item in imports
    )

    scalar_names = (
        "explicit_trait_impls",
        "derive_requests",
        "declared_generic_parameters",
        "explicit_generic_arguments",
        "task_generic_arguments",
        "explicit_context_parameters",
        "context_argument_passes",
        "explicit_conversion_calls",
        "glob_imports",
        "module_aliases",
        "unsafe_impls",
        "unsafe_blocks",
    )
    profile = {"declared_type_count": len(type_names)}
    for name in scalar_names:
        value = metrics.get(name)
        if not isinstance(value, int) or value < 0:
            raise ScorecardError(f"AST report has an invalid {name}")
        profile[name] = value
    profile["framework_wrappers"] = sum(
        role == "framework-wrapper" for role in roles.values()
    )
    profile["advanced_imports"] = advanced_imports
    return profile


def evaluate_case(
    case: dict[str, Any],
    fret_profile: dict[str, int],
    gpui_profile: dict[str, int],
    compared_metrics: Sequence[str],
) -> list[str]:
    case_id = case.get("id")
    if not isinstance(case_id, str) or not case_id:
        return ["case has no non-empty id"]
    violations: list[str] = []
    expected = case.get("fret_expected", {})
    limits = case.get("fret_limits", {})
    if not isinstance(expected, dict) or not isinstance(limits, dict):
        return [f"{case_id}: expected and limits must be inline tables"]

    for metric, expected_value in expected.items():
        if metric not in fret_profile or not isinstance(expected_value, int):
            violations.append(f"{case_id}: invalid Fret expected metric {metric!r}")
            continue
        if fret_profile[metric] != expected_value:
            violations.append(
                f"{case_id}: Fret {metric} expected {expected_value}, found {fret_profile[metric]}"
            )
    for metric, limit in limits.items():
        if metric not in fret_profile or not isinstance(limit, int):
            violations.append(f"{case_id}: invalid Fret limit metric {metric!r}")
            continue
        if fret_profile[metric] > limit:
            violations.append(
                f"{case_id}: Fret {metric} limit {limit}, found {fret_profile[metric]}"
            )

    for metric in compared_metrics:
        if metric not in fret_profile or metric not in gpui_profile:
            violations.append(f"{case_id}: unknown compared metric {metric!r}")
            continue
        delta = fret_profile[metric] - gpui_profile[metric]
        if delta > 0:
            violations.append(
                f"{case_id}: Fret adds {delta} {metric} over GPUI"
            )
    return violations


def check_scorecard(
    root: Path,
    config: dict[str, Any],
    target_dir: Path,
) -> tuple[list[dict[str, Any]], list[str]]:
    verify_u8_corpus(config)
    verify_fret_fixture(root, config, target_dir)
    verify_gpui_evidence(root, config)

    tool_manifest = resolve_inside_root(root, config["tool_manifest"])
    fret_source_root = resolve_inside_root(root, config["fret_source_root"])
    gpui_fixture_root = resolve_inside_root(root, config["gpui_fixture_root"])
    source_pairs: list[tuple[dict[str, Any], Path, Path]] = []
    sources: list[Path] = []
    seen_case_ids: set[str] = set()
    for case in config["cases"]:
        if not isinstance(case, dict):
            raise ScorecardError("scorecard cases must be tables")
        case_id = case.get("id")
        if not isinstance(case_id, str) or not case_id:
            raise ScorecardError("scorecard case has no non-empty id")
        if case_id in seen_case_ids:
            raise ScorecardError(f"duplicate scorecard case id: {case_id}")
        seen_case_ids.add(case_id)
        fret_source = resolve_inside_root(root, case.get("fret_source"))
        gpui_source = resolve_inside_root(root, case.get("gpui_source"))
        if not fret_source.is_relative_to(fret_source_root):
            raise ScorecardError(f"{case_id}: Fret source must stay inside the Fret fixture")
        if not gpui_source.is_relative_to(gpui_fixture_root):
            raise ScorecardError(f"{case_id}: GPUI source must stay inside the GPUI fixture")
        if not fret_source.is_file() or not gpui_source.is_file():
            raise ScorecardError(f"{case_id}: scorecard source file is missing")
        source_pairs.append((case, fret_source, gpui_source))
        sources.extend((fret_source, gpui_source))

    reports = run_analyzer(root, tool_manifest, sources, target_dir)
    violations: list[str] = []
    summaries: list[dict[str, Any]] = []
    for case, fret_source, gpui_source in source_pairs:
        try:
            fret_profile = profile_case(
                reports[fret_source],
                case.get("fret_roles", {}),
                config["fret_framework_roots"],
                config["fret_normal_imports"],
            )
            gpui_profile = profile_case(
                reports[gpui_source],
                case.get("gpui_roles", {}),
                config["gpui_framework_roots"],
                config["gpui_normal_imports"],
            )
        except ScorecardError as error:
            violations.append(f"{case['id']}: {error}")
            continue
        violations.extend(
            evaluate_case(
                case,
                fret_profile,
                gpui_profile,
                config["compared_metrics"],
            )
        )
        summaries.append(
            {
                "case": case["id"],
                "fret": fret_profile,
                "gpui": gpui_profile,
            }
        )
    return summaries, violations


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--config", default=DEFAULT_CONFIG)
    parser.add_argument("--phase", default="u8")
    parser.add_argument("--json", action="store_true")
    return parser


def main(argv: Sequence[str] | None = None) -> int:
    args = build_parser().parse_args(argv)
    root = ROOT.resolve()
    if args.phase != "u8":
        print(
            "error: only the U8 scorecard corpus exists; native/web starter scoring belongs to U15/U19/U24",
            file=sys.stderr,
        )
        return 2
    try:
        config = load_config(resolve_inside_root(root, args.config))
        with tempfile.TemporaryDirectory(prefix="fret-vnext-author-scorecard-") as temporary:
            summaries, violations = check_scorecard(root, config, Path(temporary))
    except (OSError, ScorecardError, tomllib.TOMLDecodeError, json.JSONDecodeError) as error:
        print(f"error: {error}", file=sys.stderr)
        return 2

    if args.json:
        print(json.dumps({"cases": summaries, "violations": violations}, sort_keys=True))
    if violations:
        print(
            f"[vnext-author-scorecard] FAIL: {len(violations)} violation(s)",
            file=sys.stderr,
        )
        for violation in violations:
            print(f"  - {violation}", file=sys.stderr)
        return 1
    if not args.json:
        print(
            "[vnext-author-scorecard] ok: U8 cold-author corpus compiles through only `fret`; "
            f"{len(summaries)} paired cases have no unexplained ceremony over pinned GPUI "
            f"{config['gpui_revision']}"
        )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
