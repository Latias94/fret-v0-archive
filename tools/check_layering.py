#!/usr/bin/env python3
"""Role-driven workspace dependency checks for ADR 0338.

The package disposition ledger classifies every current package. This checker evaluates every
declared dependency edge, including optional, target-specific, renamed, build, and development
dependencies. Feature-resolved consumption profiles remain a separate gate.
"""

from __future__ import annotations

import json
import subprocess
import sys
from dataclasses import dataclass
from pathlib import Path
from typing import Any, Mapping

import tomllib


WORKSPACE_ROOT = Path(__file__).resolve().parent.parent
DISPOSITION_PATH = WORKSPACE_ROOT / "tools/vnext/package_disposition.toml"


@dataclass(frozen=True)
class Violation:
    rule: str
    message: str


@dataclass(frozen=True)
class DependencyEdge:
    source: str
    target: str
    kind: str
    optional: bool
    target_cfg: str | None
    rename: str | None
    workspace: bool

    def describe(self, source_role: str, target_role: str | None = None) -> str:
        target = self.target
        if target_role is not None:
            target = f"{target}[{target_role}]"
        details = [f"kind={self.kind}"]
        if self.optional:
            details.append("optional=true")
        if self.target_cfg:
            details.append(f"cfg={self.target_cfg}")
        if self.rename:
            details.append(f"rename={self.rename}")
        return f"{self.source}[{source_role}] -> {target} ({', '.join(details)})"


ALL_ROLES = frozenset(
    {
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
    }
)

PORTABLE_BASE = frozenset(
    {"code-free-core", "portable-support", "portable-instrumentation"}
)
RUNTIME_BASE = PORTABLE_BASE | {"portable-platform", "portable-runtime"}
UI_BASE = RUNTIME_BASE | {"ui-support", "ui-kernel"}
POLICY_BASE = UI_BASE | {"headless", "primitives", "recipe", "domain"}

ALLOWED_WORKSPACE_TARGET_ROLES: dict[str, frozenset[str]] = {
    "code-free-core": frozenset(),
    "portable-support": PORTABLE_BASE,
    "portable-instrumentation": frozenset({"code-free-core"}),
    "portable-platform": PORTABLE_BASE,
    "portable-runtime": RUNTIME_BASE,
    "ui-support": RUNTIME_BASE | {"ui-support"},
    "ui-kernel": UI_BASE | {"diagnostics", "test-support"},
    "ui-integration-migration": frozenset(),
    "render-contract": PORTABLE_BASE | {"render-contract"},
    "renderer-support": PORTABLE_BASE | {"renderer-support"},
    "legacy-render-facade": frozenset(),
    "concrete-renderer": PORTABLE_BASE
    | {"render-contract", "renderer-support", "diagnostics"},
    "diagnostics": PORTABLE_BASE | {"diagnostics"},
    "test-support": PORTABLE_BASE | {"diagnostics", "test-support"},
    "native-target-adapter": PORTABLE_BASE
    | {"portable-platform", "diagnostics", "native-target-adapter"},
    "web-target-adapter": RUNTIME_BASE | {"web-target-adapter"},
    "native-host": UI_BASE | {"render-contract", "target-adapter"},
    "web-host": UI_BASE | {"render-contract", "target-adapter"},
    "live-adapter": PORTABLE_BASE | {"portable-runtime"},
    "headless": PORTABLE_BASE | {"headless"},
    "primitives": POLICY_BASE | {"ui-support"},
    "recipe": POLICY_BASE | {"ui-support", "test-support"},
    "domain": POLICY_BASE | {"ui-support", "diagnostics", "test-support"},
    "legacy-policy-aggregate": frozenset(),
    "composition": ALL_ROLES - {"app", "tooling"},
    "legacy-composition": frozenset(),
    # Migration hosts may consume pure conversion/decoding support. Every other legacy host edge
    # stays explicit temporary debt until the focused native/web hosts replace the aggregate.
    "legacy-host-composition": frozenset({"portable-support"}),
    "legacy-aggregate": frozenset(),
    "target-adapter": PORTABLE_BASE | {"domain", "target-adapter"},
    "tooling": PORTABLE_BASE | {"diagnostics", "tooling"},
    "app": ALL_ROLES,
}

GPU_DEPENDENCIES = frozenset({"naga", "wgpu"})
NATIVE_TARGET_DEPENDENCIES = frozenset(
    {
        "accesskit_winit",
        "android-activity",
        "arboard",
        "ndk",
        "objc",
        "objc2",
        "objc2-metal",
        "rfd",
        "webbrowser",
        "windows",
        "windows-sys",
        "winit",
        "wry",
    }
)
WEB_TARGET_DEPENDENCIES = frozenset({"js-sys", "web-sys"})
LIVE_CODE_DEPENDENCIES = frozenset({"subsecond", "subsecond-types"})
TARGET_SENSITIVE_DEPENDENCIES = (
    GPU_DEPENDENCIES
    | NATIVE_TARGET_DEPENDENCIES
    | WEB_TARGET_DEPENDENCIES
    | LIVE_CODE_DEPENDENCIES
)

# Cargo ecosystem backends are usually split into families (for example `windows-core`,
# `objc2-foundation`, or `wgpu-types`). Exact-name checks alone let a newly split SDK crate bypass
# portability. A family matches only at a crate-name token boundary so unrelated names such as
# `windowsize`, `metallic`, and `wasmtime` remain portable.
EXTERNAL_DEPENDENCY_FAMILIES: dict[str, frozenset[str]] = {
    "gpu": frozenset({"naga", "wgpu"}),
    "native": frozenset(
        {
            "android",
            "apple",
            "cocoa",
            "core-foundation",
            "core-graphics",
            "dispatch",
            "glutin",
            "io-kit",
            "jni",
            "mach",
            "metal",
            "ndk",
            "objc",
            "objc2",
            "security-framework",
            "system-configuration",
            "uikit",
            "wayland",
            "windows",
            "winit",
            "x11",
        }
    ),
    "web": frozenset({"gloo", "wasm", "web"}),
    "live": frozenset({"subsecond"}),
}
FAMILY_FORBIDDEN_REPRESENTATIVES = {
    "gpu": "wgpu",
    "native": "winit",
    "web": "web-sys",
    "live": "subsecond",
}

CORE_EXTRA_FORBIDDEN = frozenset(
    {
        "accesskit",
        "cosmic-text",
        "lyon",
        "raw-window-handle",
        "resvg",
        "taffy",
        "usvg",
    }
)

FORBIDDEN_EXTERNAL_BY_ROLE: dict[str, frozenset[str]] = {
    role: TARGET_SENSITIVE_DEPENDENCIES for role in ALL_ROLES
}
FORBIDDEN_EXTERNAL_BY_ROLE.update(
    {
        "code-free-core": TARGET_SENSITIVE_DEPENDENCIES | CORE_EXTRA_FORBIDDEN,
        "diagnostics": GPU_DEPENDENCIES | LIVE_CODE_DEPENDENCIES,
        "concrete-renderer": NATIVE_TARGET_DEPENDENCIES
        | WEB_TARGET_DEPENDENCIES
        | LIVE_CODE_DEPENDENCIES,
        "native-target-adapter": GPU_DEPENDENCIES
        | WEB_TARGET_DEPENDENCIES
        | LIVE_CODE_DEPENDENCIES,
        "native-host": GPU_DEPENDENCIES | WEB_TARGET_DEPENDENCIES | LIVE_CODE_DEPENDENCIES,
        "web-target-adapter": GPU_DEPENDENCIES
        | NATIVE_TARGET_DEPENDENCIES
        | LIVE_CODE_DEPENDENCIES,
        "web-host": GPU_DEPENDENCIES | NATIVE_TARGET_DEPENDENCIES | LIVE_CODE_DEPENDENCIES,
        "live-adapter": GPU_DEPENDENCIES
        | NATIVE_TARGET_DEPENDENCIES
        | WEB_TARGET_DEPENDENCIES,
        "target-adapter": GPU_DEPENDENCIES
        | WEB_TARGET_DEPENDENCIES
        | LIVE_CODE_DEPENDENCIES,
        "app": frozenset(),
    }
)


def _matches_crate_family(name: str, family: str) -> bool:
    return name == family or name.startswith(f"{family}-") or name.startswith(f"{family}_")


def _is_forbidden_external_dependency(role: str, dependency: str) -> bool:
    forbidden = FORBIDDEN_EXTERNAL_BY_ROLE[role]
    if dependency in forbidden:
        return True
    return any(
        FAMILY_FORBIDDEN_REPRESENTATIVES[category] in forbidden
        and any(
            _matches_crate_family(dependency, family)
            for family in EXTERNAL_DEPENDENCY_FAMILIES[category]
        )
        for category in EXTERNAL_DEPENDENCY_FAMILIES
    )

def _run_cargo_metadata() -> dict[str, Any]:
    proc = subprocess.run(
        ["cargo", "metadata", "--no-deps", "--format-version", "1"],
        cwd=WORKSPACE_ROOT,
        check=False,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        encoding="utf-8",
        errors="replace",
        text=True,
    )
    if proc.returncode != 0:
        raise RuntimeError(proc.stderr.strip() or "cargo metadata failed")
    return json.loads(proc.stdout)


def _expand_temporary_groups(
    groups: object,
) -> dict[tuple[str, str], str]:
    allowances: dict[tuple[str, str], str] = {}
    if not isinstance(groups, list):
        return allowances
    for group in groups:
        if not isinstance(group, dict):
            continue
        remove_by = group.get("remove_by")
        sources = group.get("sources")
        targets = group.get("targets")
        if (
            not isinstance(remove_by, str)
            or not isinstance(sources, list)
            or not isinstance(targets, list)
        ):
            continue
        for source in sources:
            for target in targets:
                if isinstance(source, str) and isinstance(target, str):
                    allowances[(source, target)] = remove_by
    return allowances


def _load_policy(
    path: Path = DISPOSITION_PATH,
) -> tuple[dict[str, str], dict[tuple[str, str], str], dict[tuple[str, str], str]]:
    config = tomllib.loads(path.read_text(encoding="utf-8"))
    packages = config.get("packages", {})
    roles = {
        name: entry["boundary_role"]
        for name, entry in packages.items()
        if isinstance(entry, dict) and entry.get("migration_state") == "present"
    }
    workspace_allowances = _expand_temporary_groups(
        config.get("temporary_workspace_dependency_groups")
    )
    external_allowances = _expand_temporary_groups(
        config.get("temporary_external_dependency_groups")
    )
    return roles, workspace_allowances, external_allowances


def _load_roles(path: Path = DISPOSITION_PATH) -> dict[str, str]:
    roles, _, _ = _load_policy(path)
    return roles


def _normalize_kind(raw: object) -> str:
    if raw in {None, "normal"}:
        return "normal"
    if raw in {"dev", "development"}:
        return "development"
    return str(raw)


def collect_declared_edges(metadata: dict[str, Any]) -> list[DependencyEdge]:
    workspace_ids = set(metadata.get("workspace_members", []))
    workspace_names = {
        str(package.get("name"))
        for package in metadata.get("packages", [])
        if package.get("id") in workspace_ids
    }
    edges: list[DependencyEdge] = []
    for package in metadata.get("packages", []):
        if package.get("id") not in workspace_ids:
            continue
        source = str(package.get("name"))
        for dependency in package.get("dependencies", []):
            target = dependency.get("name")
            if not isinstance(target, str):
                continue
            edges.append(
                DependencyEdge(
                    source=source,
                    target=target,
                    kind=_normalize_kind(dependency.get("kind")),
                    optional=bool(dependency.get("optional", False)),
                    target_cfg=(
                        str(dependency["target"])
                        if dependency.get("target") is not None
                        else None
                    ),
                    rename=(
                        str(dependency["rename"])
                        if dependency.get("rename") is not None
                        else None
                    ),
                    workspace=target in workspace_names,
                )
            )
    return edges


def check_role_boundaries(
    metadata: dict[str, Any],
    roles: Mapping[str, str],
    *,
    workspace_allowances: Mapping[tuple[str, str], str],
    external_allowances: Mapping[tuple[str, str], str],
    require_allowances_used: bool,
) -> list[Violation]:
    violations: list[Violation] = []
    workspace_ids = set(metadata.get("workspace_members", []))
    workspace_names = {
        str(package.get("name"))
        for package in metadata.get("packages", [])
        if package.get("id") in workspace_ids
    }

    for name in sorted(workspace_names):
        role = roles.get(name)
        if role is None:
            violations.append(
                Violation(
                    rule="role-coverage",
                    message=f"Layering violation (role-coverage): workspace package {name!r} has no boundary role",
                )
            )
        elif role not in ALL_ROLES:
            violations.append(
                Violation(
                    rule="role-coverage",
                    message=f"Layering violation (role-coverage): workspace package {name!r} has unknown role {role!r}",
                )
            )

    used_workspace_allowances: set[tuple[str, str]] = set()
    used_external_allowances: set[tuple[str, str]] = set()
    for edge in collect_declared_edges(metadata):
        source_role = roles.get(edge.source)
        if source_role not in ALL_ROLES:
            continue

        if edge.workspace:
            target_role = roles.get(edge.target)
            if target_role not in ALL_ROLES:
                continue
            allowed_roles = ALLOWED_WORKSPACE_TARGET_ROLES[source_role]
            if target_role not in allowed_roles:
                key = (edge.source, edge.target)
                if key in workspace_allowances:
                    used_workspace_allowances.add(key)
                    continue
                violations.append(
                    Violation(
                        rule="role-workspace-edge",
                        message=(
                            "Layering violation (role-workspace-edge): "
                            f"{edge.describe(source_role, target_role)}"
                        ),
                    )
                )
                continue

            if target_role == "test-support" and edge.kind != "development":
                violations.append(
                    Violation(
                        rule="test-support-edge-kind",
                        message=(
                            "Layering violation (test-support-edge-kind): test-support is dev-only: "
                            f"{edge.describe(source_role, target_role)}"
                        ),
                    )
                )
            continue

        if not _is_forbidden_external_dependency(source_role, edge.target):
            continue
        key = (edge.source, edge.target)
        if key in external_allowances:
            used_external_allowances.add(key)
            continue
        violations.append(
            Violation(
                rule="role-external-edge",
                message=(
                    "Layering violation (role-external-edge): "
                    f"{edge.source}[{source_role}] -> external crate {edge.target} "
                    f"(kind={edge.kind}, optional={str(edge.optional).lower()}, "
                    f"cfg={edge.target_cfg!r}, rename={edge.rename!r})"
                ),
            )
        )

    if require_allowances_used:
        for key, remove_by in workspace_allowances.items():
            if key not in used_workspace_allowances:
                violations.append(
                    Violation(
                        rule="stale-temporary-allowance",
                        message=(
                            "Layering violation (stale-temporary-allowance): workspace edge "
                            f"{key[0]} -> {key[1]} allowance for {remove_by} is unused"
                        ),
                    )
                )
        for key, remove_by in external_allowances.items():
            if key not in used_external_allowances:
                violations.append(
                    Violation(
                        rule="stale-temporary-allowance",
                        message=(
                            "Layering violation (stale-temporary-allowance): external edge "
                            f"{key[0]} -> {key[1]} allowance for {remove_by} is unused"
                        ),
                    )
                )

    return violations


def _check_unstable_retained_bridge_dependency_allowlist(
    metadata: dict[str, Any],
    *,
    allowlist: set[str],
    violations: list[Violation],
) -> None:
    """Reject packages that enable the deleted retained bridge directly."""
    workspace_ids = set(metadata["workspace_members"])
    for package in metadata["packages"]:
        if package["id"] not in workspace_ids:
            continue
        source = package["name"]
        for dependency in package.get("dependencies", []):
            if dependency.get("name") != "fret-ui":
                continue
            features = dependency.get("features") or []
            if "unstable-retained-bridge" in features and source not in allowlist:
                violations.append(
                    Violation(
                        rule="unstable-retained-bridge-dependency-allowlist",
                        message=(
                            "Layering violation (unstable-retained-bridge-dependency-allowlist): "
                            f"{source} must not enable fret-ui/unstable-retained-bridge directly"
                        ),
                    )
                )


def _check_unstable_retained_bridge_feature_mapping_allowlist(
    metadata: dict[str, Any],
    *,
    allowlist: dict[str, set[str]],
    violations: list[Violation],
) -> None:
    """Reject feature forwarding that regrows the deleted retained bridge."""
    workspace_ids = set(metadata["workspace_members"])
    target = "fret-ui/unstable-retained-bridge"
    for package in metadata["packages"]:
        if package["id"] not in workspace_ids:
            continue
        source = str(package["name"])
        allowed_features = allowlist.get(source, set())
        for feature_name, mapped_features in (package.get("features") or {}).items():
            if target not in mapped_features or feature_name in allowed_features:
                continue
            violations.append(
                Violation(
                    rule="unstable-retained-bridge-feature-mapping-allowlist",
                    message=(
                        "Layering violation (unstable-retained-bridge-feature-mapping-allowlist): "
                        f"{source}/{feature_name} must not map to {target}"
                    ),
                )
            )


def main(argv: list[str]) -> int:
    if argv:
        print("error: this script takes no arguments", file=sys.stderr)
        return 2
    try:
        metadata = _run_cargo_metadata()
        roles, workspace_allowances, external_allowances = _load_policy()
    except (OSError, RuntimeError, tomllib.TOMLDecodeError, json.JSONDecodeError) as error:
        print(f"error: {error}", file=sys.stderr)
        return 2

    violations = check_role_boundaries(
        metadata,
        roles,
        workspace_allowances=workspace_allowances,
        external_allowances=external_allowances,
        require_allowances_used=True,
    )
    _check_unstable_retained_bridge_dependency_allowlist(
        metadata,
        allowlist=set(),
        violations=violations,
    )
    _check_unstable_retained_bridge_feature_mapping_allowlist(
        metadata,
        allowlist={},
        violations=violations,
    )

    if violations:
        for violation in violations:
            print(violation.message, file=sys.stderr)
        return 1

    print(f"[layering] ok: {len(roles)} package roles; all declared dependency edges checked")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
