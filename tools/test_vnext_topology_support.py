"""Synthetic topology fixtures shared by focused checker tests."""

from __future__ import annotations

from pathlib import Path
from typing import Any


def package_entry(
    name: str,
    path: str,
    disposition: str,
    boundary_role: str,
    *,
    targets: list[str] | None = None,
    migration_state: str = "present",
    publishable: bool = True,
) -> dict[str, Any]:
    return {
        "path": path,
        "disposition": disposition,
        "targets": targets or [name],
        "boundary_role": boundary_role,
        "migration_state": migration_state,
        "publishable": publishable,
    }


def valid_config() -> dict[str, Any]:
    return {
        "schema_version": 1,
        "baseline_commit": "0123456789abcdef",
        "contract_adr": "docs/adr/0338-vnext-crate-topology-and-host-boundaries.md",
        "allowed_dispositions": [
            "retain",
            "merge-into",
            "rename-to",
            "delete",
            "app-only",
            "deferred-ecosystem",
        ],
        "allowed_boundary_roles": [
            "code-free-core",
            "portable-support",
            "portable-instrumentation",
            "portable-platform",
            "portable-runtime",
            "ui-support",
            "ui-kernel",
            "ui-integration-migration",
            "render-contract",
            "renderer-support",
            "legacy-render-facade",
            "concrete-renderer",
            "diagnostics",
            "test-support",
            "native-target-adapter",
            "web-target-adapter",
            "native-host",
            "web-host",
            "live-adapter",
            "headless",
            "primitives",
            "recipe",
            "domain",
            "legacy-policy-aggregate",
            "composition",
            "legacy-composition",
            "legacy-host-composition",
            "legacy-aggregate",
            "target-adapter",
            "tooling",
            "app",
        ],
        "target_profiles": {
            "native": {
                "facade": "fret",
                "host": "fret-host-winit",
                "renderer": "fret-render-wgpu",
            },
            "web": {
                "facade": "fret",
                "host": "fret-host-web",
                "renderer": "fret-render-wgpu",
            },
        },
        "ci_profiles": {
            "native": ["fret-demo"],
            "web": [],
            "mobile": [],
        },
        "temporary_workspace_dependency_groups": [],
        "temporary_external_dependency_groups": [],
        "target_packages": {
            "fret": {
                "role": "taught-facade",
                "presence_state": "present",
            },
            "fret-render-wgpu": {
                "role": "concrete-renderer",
                "presence_state": "present",
            },
            "fret-host-winit": {
                "role": "native-host",
                "presence_state": "absent",
            },
            "fret-host-web": {
                "role": "web-host",
                "presence_state": "absent",
            },
        },
        "packages": {
            "fret-core": package_entry(
                "fret-core", "crates/fret-core", "retain", "code-free-core"
            ),
            "fret": package_entry(
                "fret", "ecosystem/fret", "retain", "composition"
            ),
            "fret-render-wgpu": package_entry(
                "fret-render-wgpu",
                "crates/fret-render-wgpu",
                "retain",
                "concrete-renderer",
            ),
            "fret-render": package_entry(
                "fret-render",
                "crates/fret-render",
                "retain",
                "legacy-render-facade",
            ),
            "fret-platform-native": package_entry(
                "fret-platform-native",
                "crates/fret-platform-native",
                "rename-to",
                "native-target-adapter",
                targets=["fret-host-winit"],
            ),
            "fret-platform-web": package_entry(
                "fret-platform-web",
                "crates/fret-platform-web",
                "rename-to",
                "web-target-adapter",
                targets=["fret-host-web"],
            ),
            "fret-demo": package_entry(
                "fret-demo",
                "apps/fret-demo",
                "app-only",
                "app",
                publishable=False,
            ),
        },
    }


def cargo_package(root: Path, name: str, entry: dict[str, Any]) -> dict[str, Any]:
    package_id = f"path+file://{root / entry['path']}#0.1.0"
    return {
        "id": package_id,
        "name": name,
        "manifest_path": str(root / entry["path"] / "Cargo.toml"),
        "publish": None if entry["publishable"] else [],
        "dependencies": [],
        "features": {},
    }


def metadata_for(root: Path, config: dict[str, Any]) -> dict[str, Any]:
    packages = [
        cargo_package(root, name, entry)
        for name, entry in config["packages"].items()
        if entry["migration_state"] == "present"
    ]
    return {
        "workspace_members": [package["id"] for package in packages],
        "workspace_default_members": [],
        "packages": packages,
    }


def write(path: Path, text: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8")
