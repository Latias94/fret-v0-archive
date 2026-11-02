#!/usr/bin/env python3
"""Compile gates for portable consumers and explicit non-default app profiles."""

from __future__ import annotations

import argparse
import subprocess
import sys
import tomllib
from dataclasses import dataclass
from pathlib import Path
from typing import Any


WORKSPACE_ROOT = Path(__file__).resolve().parent.parent
DEFAULT_DISPOSITION = WORKSPACE_ROOT / "tools/vnext/package_disposition.toml"
CI_PROFILE_NAMES = frozenset({"native", "web", "mobile"})


@dataclass(frozen=True)
class CompileProfile:
    label: str
    argv: tuple[str, ...]
    evidence: str


def _run_checked(name: str, argv: list[str]) -> None:
    print(f"[profiles] {name}")
    proc = subprocess.run(argv, check=False)
    if proc.returncode != 0:
        raise SystemExit(f"Step failed: {name} (exit code: {proc.returncode})")


def _run_captured(name: str, argv: list[str]) -> str:
    print(f"[profiles] {name}")
    proc = subprocess.run(argv, check=False, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    if proc.returncode != 0:
        print(proc.stdout, end="")
        raise SystemExit(f"Step failed: {name} (exit code: {proc.returncode})")
    return proc.stdout


def _assert_tree_excludes(name: str, tree_output: str, banned_packages: set[str]) -> None:
    found: list[str] = []
    for line in tree_output.splitlines():
        package = line.strip().split(" v", 1)[0]
        if package in banned_packages:
            found.append(package)
    if found:
        banned = ", ".join(sorted(set(found)))
        raise SystemExit(f"{name} pulled backend/render packages: {banned}")


def _load_disposition(path: Path) -> dict[str, Any]:
    try:
        return tomllib.loads(path.read_text(encoding="utf-8"))
    except (OSError, tomllib.TOMLDecodeError) as error:
        raise SystemExit(f"Unable to load vNext package disposition {path}: {error}") from error


def _ci_profile(config: dict[str, Any], name: str) -> CompileProfile:
    profiles = config.get("ci_profiles")
    if name not in CI_PROFILE_NAMES or not isinstance(profiles, dict) or name not in profiles:
        raise SystemExit(f"unknown CI profile {name!r}; expected one of {sorted(CI_PROFILE_NAMES)}")

    packages = profiles[name]
    if not isinstance(packages, list) or not all(isinstance(package, str) for package in packages):
        raise SystemExit(f"CI profile {name!r} must be an array of package names")
    if not packages:
        raise SystemExit(f"CI profile {name!r} has no packages")

    argv = ["cargo", "check", "--locked", "--all-targets"]
    if name == "web":
        argv.extend(["--target", "wasm32-unknown-unknown"])
    for package in packages:
        argv.extend(["-p", package])

    labels = {
        "native": "native-apps",
        "web": "web-apps",
        "mobile": "mobile-host-common",
    }
    evidence = {
        "native": "native application compile coverage",
        "web": "wasm application compile coverage",
        "mobile": "host/common mobile shell smoke; not Android or iOS validation",
    }
    return CompileProfile(labels[name], tuple(argv), evidence[name])


def _package_profile_state(config: dict[str, Any], package_name: str) -> str:
    packages = config.get("packages")
    entry = packages.get(package_name) if isinstance(packages, dict) else None
    if not isinstance(entry, dict):
        raise SystemExit(f"Package {package_name!r} is missing from the disposition manifest")

    migration_state = entry.get("migration_state")
    if migration_state == "removed":
        return "removed"
    if migration_state != "present":
        raise SystemExit(
            f"Package {package_name!r} has unknown migration_state {migration_state!r}"
        )
    if entry.get("disposition") in {"delete", "merge-into", "rename-to"}:
        return "migration-only"
    return "current"


def _migration_package_for_boundary_role(
    config: dict[str, Any], boundary_role: str
) -> str:
    packages = config.get("packages")
    if not isinstance(packages, dict):
        raise SystemExit("packages must be a table in the disposition manifest")
    matches = sorted(
        name
        for name, entry in packages.items()
        if isinstance(entry, dict)
        and entry.get("boundary_role") == boundary_role
        and entry.get("disposition") in {"delete", "merge-into", "rename-to"}
    )
    if len(matches) != 1:
        raise SystemExit(
            f"Expected exactly one package with boundary role {boundary_role!r}, found {matches}"
        )
    return matches[0]


def _packages_with_boundary_roles(
    config: dict[str, Any], boundary_roles: set[str]
) -> set[str]:
    packages = config.get("packages")
    if not isinstance(packages, dict):
        raise SystemExit("packages must be a table in the disposition manifest")
    return {
        name
        for name, entry in packages.items()
        if isinstance(entry, dict)
        and entry.get("migration_state") == "present"
        and entry.get("boundary_role") in boundary_roles
    }


def _absent_target_packages(config: dict[str, Any]) -> list[str]:
    target_packages = config.get("target_packages")
    if not isinstance(target_packages, dict):
        raise SystemExit("target_packages must be a table in the disposition manifest")
    return sorted(
        name
        for name, entry in target_packages.items()
        if isinstance(entry, dict) and entry.get("presence_state") == "absent"
    )


def _migration_profile_enabled(config: dict[str, Any], package_name: str) -> bool:
    state = _package_profile_state(config, package_name)
    if state == "migration-only":
        print(
            f"[profiles] migration-only: {package_name} remains a temporary pre-vNext profile"
        )
        return True
    if state == "removed":
        print(f"[profiles] retired migration profile: {package_name}")
        return False
    raise SystemExit(
        f"Legacy aggregate profile {package_name!r} is no longer classified migration-only; "
        "replace this check with its vNext owner profile"
    )


def _run_portable_profiles(config: dict[str, Any]) -> None:
    absent_targets = _absent_target_packages(config)
    if absent_targets:
        print(
            "[profiles] target packages not yet present (no cargo profile claimed): "
            + ", ".join(absent_targets)
        )

    # Current packages that already own portable vNext responsibilities.
    _run_checked("contracts: fret-core", ["cargo", "check", "-p", "fret-core", "--locked"])
    _run_checked("contracts: fret-runtime", ["cargo", "check", "-p", "fret-runtime", "--locked"])
    _run_checked(
        "contracts: standalone docking locked dependencies",
        ["cargo", "fetch", "--locked", "--manifest-path",
         str(WORKSPACE_ROOT / "tools/fixtures/vnext-docking-contract/Cargo.toml")],
    )
    _run_checked(
        "contracts: standalone docking Extension profile",
        [sys.executable, str(WORKSPACE_ROOT / "tools/test_vnext_docking_contract.py")],
    )
    _run_checked("contracts: fret-platform (contracts)", ["cargo", "check", "-p", "fret-platform", "--locked"])
    render_contract_migration = _migration_package_for_boundary_role(config, "render-contract")
    if _migration_profile_enabled(config, render_contract_migration):
        _run_checked(
            f"migration-only contracts: {render_contract_migration}",
            ["cargo", "check", "-p", render_contract_migration, "--locked"],
        )

    _run_checked("ui-substrate: fret-ui", ["cargo", "check", "-p", "fret-ui", "--locked"])

    assembly_migration = _migration_package_for_boundary_role(config, "legacy-aggregate")
    if _migration_profile_enabled(config, assembly_migration):
        _run_checked(
            f"migration-only assembly: {assembly_migration} (core+runtime+ui)",
            [
                "cargo",
                "check",
                "-p",
                assembly_migration,
                "--locked",
                "--no-default-features",
                "--features",
                "core,runtime,ui",
            ],
        )

    launch_migration = _migration_package_for_boundary_role(
        config, "legacy-host-composition"
    )
    banned_backend_packages = _packages_with_boundary_roles(
        config,
        {
            "legacy-host-composition",
            "legacy-render-facade",
            "concrete-renderer",
            "native-target-adapter",
            "web-target-adapter",
            "native-host",
            "web-host",
            "target-adapter",
        },
    ) | {"wgpu", "winit"}
    _assert_tree_excludes(
        "app-authoring: fret --no-default-features",
        _run_captured(
            "app-authoring: fret --no-default-features tree",
            [
                "cargo",
                "tree",
                "-p",
                "fret",
                "--locked",
                "--no-default-features",
                "-e",
                "normal",
                "--prefix",
                "none",
            ],
        ),
        banned_backend_packages,
    )
    _assert_tree_excludes(
        "app-authoring: fret app",
        _run_captured(
            "app-authoring: fret app tree",
            [
                "cargo",
                "tree",
                "-p",
                "fret",
                "--locked",
                "--no-default-features",
                "--features",
                "app",
                "-e",
                "normal",
                "--prefix",
                "none",
            ],
        ),
        banned_backend_packages,
    )
    bootstrap_migration = _migration_package_for_boundary_role(
        config, "legacy-composition"
    )
    bootstrap_enabled = _migration_profile_enabled(config, bootstrap_migration)
    if bootstrap_enabled:
        _assert_tree_excludes(
            f"migration-only bootstrap: {bootstrap_migration} --no-default-features",
            _run_captured(
                f"migration-only bootstrap: {bootstrap_migration} --no-default-features tree",
                [
                    "cargo",
                    "tree",
                    "-p",
                    bootstrap_migration,
                    "--locked",
                    "--no-default-features",
                    "-e",
                    "normal",
                    "--prefix",
                    "none",
                ],
            ),
            banned_backend_packages,
        )
    _run_checked(
        "app-authoring: fret app check",
        ["cargo", "check", "-p", "fret", "--locked", "--no-default-features", "--features", "app"],
    )
    _run_checked(
        "app-authoring: fret default facade check",
        ["cargo", "check", "-p", "fret", "--locked"],
    )
    _run_checked(
        "app-authoring: fret batteries facade check",
        ["cargo", "check", "-p", "fret", "--locked", "--features", "batteries"],
    )
    _run_checked(
        "app-authoring: fret app authoring spec test check",
        [
            "cargo",
            "check",
            "-p",
            "fret",
            "--locked",
            "--no-default-features",
            "--features",
            "app",
            "--test",
            "backend_free_app_authoring_profile",
        ],
    )
    if bootstrap_enabled:
        _run_checked(
            f"migration-only bootstrap: {bootstrap_migration} no-default check",
            [
                "cargo",
                "check",
                "-p",
                bootstrap_migration,
                "--locked",
                "--no-default-features",
            ],
        )
        _run_checked(
            f"migration-only bootstrap: {bootstrap_migration} no-default planning test check",
            [
                "cargo",
                "check",
                "-p",
                bootstrap_migration,
                "--locked",
                "--no-default-features",
                "--test",
                "backend_free_bootstrap_profile",
            ],
        )

    if _migration_profile_enabled(config, launch_migration):
        _run_checked(
            f"migration-only launch: {launch_migration}",
            ["cargo", "check", "-p", launch_migration, "--locked"],
        )


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument(
        "--manifest",
        type=Path,
        default=DEFAULT_DISPOSITION,
        help="vNext package disposition manifest",
    )
    parser.add_argument(
        "--ci-profile",
        choices=sorted(CI_PROFILE_NAMES),
        help="compile one explicit non-default app profile",
    )
    args = parser.parse_args(argv)

    config = _load_disposition(args.manifest.resolve())
    if args.ci_profile:
        profile = _ci_profile(config, args.ci_profile)
        print(f"[profiles] evidence: {profile.evidence}")
        _run_checked(profile.label, list(profile.argv))
    else:
        _run_portable_profiles(config)

    print("[profiles] done")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
