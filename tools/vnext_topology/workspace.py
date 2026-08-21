"""Cargo workspace projection and package-ledger validation."""

from __future__ import annotations

import json
import subprocess
from pathlib import Path
from typing import Any

from vnext_topology import ledger


def cargo_metadata(root: Path) -> dict[str, Any]:
    proc = subprocess.run(
        ["cargo", "metadata", "--no-deps", "--format-version", "1"],
        cwd=root,
        check=False,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        encoding="utf-8",
        errors="replace",
    )
    if proc.returncode != 0:
        raise RuntimeError(proc.stderr.strip() or "cargo metadata failed")
    return json.loads(proc.stdout)


def workspace_packages(metadata: dict[str, Any]) -> dict[str, dict[str, Any]]:
    workspace_ids = set(metadata.get("workspace_members", []))
    result: dict[str, dict[str, Any]] = {}
    for package in metadata.get("packages", []):
        if package.get("id") not in workspace_ids:
            continue
        name = package.get("name")
        if isinstance(name, str):
            result[name] = package
    return result


def relative_package_path(root: Path, package: dict[str, Any]) -> str | None:
    manifest_path = package.get("manifest_path")
    if not isinstance(manifest_path, str):
        return None
    try:
        return Path(manifest_path).resolve().parent.relative_to(root.resolve()).as_posix()
    except ValueError:
        return None


def is_publishable(package: dict[str, Any]) -> bool:
    return package.get("publish") != []


def validate_target_packages(
    config: dict[str, Any],
    workspace: dict[str, dict[str, Any]],
    violations: list[ledger.Violation],
) -> None:
    target_packages = config.get("target_packages")
    if not isinstance(target_packages, dict):
        ledger.add_violation(violations, "target-package-schema", "target_packages must be a table")
        return

    package_entries = config.get("packages")
    package_entries = package_entries if isinstance(package_entries, dict) else {}
    mapped_targets = {
        target
        for entry in package_entries.values()
        if isinstance(entry, dict)
        for target in entry.get("targets", [])
        if isinstance(target, str)
    }

    for name, entry in target_packages.items():
        if not isinstance(entry, dict):
            ledger.add_violation(
                violations,
                "target-package-schema",
                f"target package {name!r} must be a table",
            )
            continue
        if set(entry) != ledger.TARGET_PACKAGE_FIELDS:
            ledger.add_violation(
                violations,
                "target-package-schema",
                f"target package {name!r} fields must be {sorted(ledger.TARGET_PACKAGE_FIELDS)}",
            )
        role = entry.get("role")
        if role not in ledger.EXPECTED_TARGET_ROLES:
            ledger.add_violation(
                violations,
                "target-package-role",
                f"target package {name!r} has unknown role {role!r}",
            )
        presence_state = entry.get("presence_state")
        if presence_state not in {"present", "absent"}:
            ledger.add_violation(
                violations,
                "target-package-state",
                f"target package {name!r} has invalid presence_state {presence_state!r}",
            )
        elif (name in workspace) != (presence_state == "present"):
            ledger.add_violation(
                violations,
                "target-state-drift",
                f"target package {name!r} is {presence_state!r} in the ledger but workspace presence disagrees",
            )
        if name not in mapped_targets:
            ledger.add_violation(
                violations,
                "target-owner-unmapped",
                f"target package {name!r} has no current package responsibility mapping",
            )


def validate_ci_profiles(
    config: dict[str, Any],
    metadata: dict[str, Any],
    violations: list[ledger.Violation],
) -> None:
    profiles = config.get("ci_profiles")
    packages = config.get("packages")
    if not isinstance(profiles, dict) or not isinstance(packages, dict):
        ledger.add_violation(violations, "ci-profile-schema", "ci_profiles and packages must be tables")
        return
    if set(profiles) != ledger.EXPECTED_CI_PROFILES:
        ledger.add_violation(
            violations,
            "ci-profile-schema",
            f"ci_profiles must contain exactly {sorted(ledger.EXPECTED_CI_PROFILES)}",
        )

    app_packages = {
        name
        for name, entry in packages.items()
        if isinstance(entry, dict)
        and entry.get("disposition") == "app-only"
        and entry.get("migration_state") == "present"
    }
    covered: set[str] = set()
    for profile_name, names in profiles.items():
        if not isinstance(names, list) or not all(isinstance(name, str) for name in names):
            ledger.add_violation(
                violations,
                "ci-profile-schema",
                f"ci profile {profile_name!r} must be an array of package names",
            )
            continue
        if len(names) != len(set(names)):
            ledger.add_violation(
                violations,
                "ci-profile-duplicate",
                f"ci profile {profile_name!r} contains duplicate package names",
            )
        for name in names:
            if name not in app_packages:
                ledger.add_violation(
                    violations,
                    "ci-profile-non-app",
                    f"ci profile {profile_name!r} names non-app package {name!r}",
                )
            covered.add(name)

    missing = sorted(app_packages - covered)
    if missing:
        ledger.add_violation(
            violations,
            "ci-profile-uncovered-app",
            f"app-only packages lack an explicit CI profile: {', '.join(missing)}",
        )

    default_ids = set(metadata.get("workspace_default_members", []))
    workspace = workspace_packages(metadata)
    for name in sorted(app_packages):
        package = workspace.get(name)
        if package is not None and package.get("id") in default_ids:
            ledger.add_violation(
                violations,
                "app-only-default-member",
                f"app-only package {name!r} must remain outside workspace default-members",
            )


def validate_render_contract_consumers(
    config: dict[str, Any],
    metadata: dict[str, Any],
    violations: list[ledger.Violation],
) -> None:
    """Keep the retired render-core contract isolated after U12 changes ownership."""

    entries = config.get("packages")
    if not isinstance(entries, dict):
        return
    render_entry = entries.get("fret-render")
    if not isinstance(render_entry, dict) or render_entry.get("boundary_role") != "render-contract":
        return

    for package_name, package in sorted(workspace_packages(metadata).items()):
        dependencies = package.get("dependencies")
        if not isinstance(dependencies, list):
            continue
        if any(
            isinstance(dependency, dict) and dependency.get("name") == "fret-render-core"
            for dependency in dependencies
        ):
            ledger.add_violation(
                violations,
                "render-core-consumer",
                f"workspace package {package_name!r} directly depends on retired fret-render-core",
            )


def validate_package_entries(
    config: dict[str, Any],
    metadata: dict[str, Any],
    root: Path,
    violations: list[ledger.Violation],
) -> None:
    entries = config.get("packages")
    target_packages = config.get("target_packages")
    if not isinstance(entries, dict) or not isinstance(target_packages, dict):
        ledger.add_violation(violations, "package-schema", "packages and target_packages must be tables")
        return

    workspace = workspace_packages(metadata)
    present_entries = {
        name
        for name, entry in entries.items()
        if isinstance(entry, dict) and entry.get("migration_state") == "present"
    }
    removed_entries = {
        name
        for name, entry in entries.items()
        if isinstance(entry, dict) and entry.get("migration_state") == "removed"
    }

    for name in sorted(set(workspace) - present_entries):
        rule = "removed-package-present" if name in removed_entries else "workspace-package-unclassified"
        ledger.add_violation(
            violations,
            rule,
            f"workspace package {name!r} is not classified as present in the disposition ledger",
        )
    for name in sorted(present_entries - set(workspace)):
        ledger.add_violation(
            violations,
            "present-package-missing",
            f"ledger package {name!r} is present but missing from cargo metadata",
        )

    seen_paths: dict[str, str] = {}
    for name, entry in entries.items():
        if not isinstance(entry, dict):
            ledger.add_violation(violations, "package-schema", f"package {name!r} must be a table")
            continue
        if set(entry) != ledger.PACKAGE_FIELDS:
            ledger.add_violation(
                violations,
                "package-schema",
                f"package {name!r} fields must be {sorted(ledger.PACKAGE_FIELDS)}",
            )

        path = entry.get("path")
        if (
            not isinstance(path, str)
            or not path
            or Path(path).is_absolute()
            or ".." in Path(path).parts
        ):
            ledger.add_violation(
                violations,
                "package-path",
                f"package {name!r} must use a non-empty repo-relative path without '..'",
            )
        elif path in seen_paths:
            ledger.add_violation(
                violations,
                "duplicate-package-path",
                f"packages {seen_paths[path]!r} and {name!r} both claim {path!r}",
            )
        else:
            seen_paths[path] = name

        disposition = entry.get("disposition")
        role = entry.get("boundary_role")
        migration_state = entry.get("migration_state")
        targets = entry.get("targets")
        publishable = entry.get("publishable")

        if disposition not in ledger.EXPECTED_DISPOSITIONS:
            ledger.add_violation(
                violations,
                "package-disposition",
                f"package {name!r} has invalid disposition {disposition!r}",
            )
        if role not in ledger.EXPECTED_BOUNDARY_ROLES:
            ledger.add_violation(
                violations,
                "package-boundary-role",
                f"package {name!r} has invalid boundary_role {role!r}",
            )
        if migration_state not in {"present", "removed"}:
            ledger.add_violation(
                violations,
                "package-migration-state",
                f"package {name!r} has invalid migration_state {migration_state!r}",
            )
        if not isinstance(publishable, bool):
            ledger.add_violation(
                violations,
                "package-publishability",
                f"package {name!r} publishable must be boolean",
            )

        if (
            not isinstance(targets, list)
            or not targets
            or not all(isinstance(target, str) for target in targets)
        ):
            ledger.add_violation(
                violations,
                "package-targets",
                f"package {name!r} must have a non-empty string target list",
            )
            targets = []
        elif len(targets) != len(set(targets)):
            ledger.add_violation(
                violations,
                "package-targets",
                f"package {name!r} has duplicate target owners",
            )

        if disposition in ledger.SELF_TARGET_DISPOSITIONS and targets != [name]:
            ledger.add_violation(
                violations,
                "self-target-disposition",
                f"{disposition} package {name!r} must target only itself",
            )
        if disposition in {"merge-into", "rename-to"} and (len(targets) != 1 or name in targets):
            ledger.add_violation(
                violations,
                "migration-target-cardinality",
                f"{disposition} package {name!r} must have exactly one non-self target",
            )
        if disposition in ledger.MIGRATION_DISPOSITIONS:
            for target in targets:
                if target not in target_packages:
                    ledger.add_violation(
                        violations,
                        "unknown-target-owner",
                        f"migration package {name!r} names undeclared target owner {target!r}",
                    )
        else:
            for target in targets:
                if target not in entries and target not in target_packages:
                    ledger.add_violation(
                        violations,
                        "unknown-target-owner",
                        f"package {name!r} names undeclared target owner {target!r}",
                    )

        if migration_state == "removed" and disposition not in ledger.MIGRATION_DISPOSITIONS:
            ledger.add_violation(
                violations,
                "removed-retained-package",
                f"package {name!r} cannot be removed with disposition {disposition!r}",
            )

        if disposition == "app-only":
            if role != "app":
                ledger.add_violation(
                    violations,
                    "disposition-role-mismatch",
                    f"app-only package {name!r} must use boundary_role 'app'",
                )
            if isinstance(path, str) and not path.startswith("apps/"):
                ledger.add_violation(
                    violations,
                    "app-only-path",
                    f"app-only package {name!r} must live under apps/",
                )
            if publishable is not False:
                ledger.add_violation(
                    violations,
                    "app-only-publishable",
                    f"app-only package {name!r} must set publish = false",
                )
        elif role == "app":
            ledger.add_violation(
                violations,
                "disposition-role-mismatch",
                f"non-app package {name!r} cannot use boundary_role 'app'",
            )

        if disposition == "deferred-ecosystem" and role not in {"domain", "recipe"}:
            ledger.add_violation(
                violations,
                "disposition-role-mismatch",
                f"deferred ecosystem package {name!r} must use boundary_role 'domain' or 'recipe'",
            )

        package = workspace.get(name)
        if package is not None and migration_state == "present":
            actual_path = relative_package_path(root, package)
            if actual_path != path:
                ledger.add_violation(
                    violations,
                    "package-path-drift",
                    f"package {name!r} path is {actual_path!r}, ledger declares {path!r}",
                )
            actual_publishable = is_publishable(package)
            if actual_publishable != publishable:
                ledger.add_violation(
                    violations,
                    "package-publishability-drift",
                    f"package {name!r} publishable is {actual_publishable}, ledger declares {publishable!r}",
                )

        if migration_state == "removed" and isinstance(path, str) and (root / path).exists():
            ledger.add_violation(
                violations,
                "removed-package-path-exists",
                f"removed package {name!r} still has a tombstone path at {path}",
                path=root / path,
            )
