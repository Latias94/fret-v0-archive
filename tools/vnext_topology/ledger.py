"""Ledger schema and checker-owned topology contracts."""

from __future__ import annotations

import hashlib
import json
import re
from dataclasses import dataclass
from pathlib import Path
from typing import Any

import tomllib


EXPECTED_DISPOSITIONS = (
    "retain",
    "merge-into",
    "rename-to",
    "delete",
    "app-only",
    "deferred-ecosystem",
)
EXPECTED_BOUNDARY_ROLES = (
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
)
EXPECTED_TARGET_ROLES = frozenset(
    {
        "code-free-core",
        "portable-platform",
        "runtime",
        "backend-neutral-ui",
        "backend-neutral-render",
        "concrete-renderer",
        "native-host",
        "web-host",
        "live-code-adapter",
        "headless",
        "primitives",
        "diagnostics",
        "taught-facade",
        "recipe",
        "domain-extension",
        "manifest-producer",
    }
)
EXPECTED_CI_PROFILES = frozenset({"native", "web", "mobile"})
EXPECTED_IMPLEMENTATION_UNITS = frozenset(
    {
        "U1",
        "U2",
        "U3",
        "U4",
        "U5",
        "U6",
        "U7",
        "U8",
        "U9a",
        "U9b",
        "U9c",
        "U10a",
        "U10b",
        "U11a",
        "U11b",
        "U12",
        "U13",
        "U14a",
        "U14b",
        "U15a",
        "U15b",
        "U15c",
        "U16",
        "U17",
        "U18",
        "U19",
        "U20",
        "U21",
        "U22",
        "U23",
        "U24a",
        "U24b",
        "U25",
    }
)
MIGRATION_DISPOSITIONS = frozenset({"merge-into", "rename-to", "delete"})
SELF_TARGET_DISPOSITIONS = frozenset({"retain", "app-only", "deferred-ecosystem"})

# These are architectural identities, not progress fields. Keeping them checker-owned prevents a
# manifest-only edit from replacing an owner with a same-role lookalike. Presence may advance from
# absent to present as the corresponding implementation lands.
FROZEN_TARGET_PACKAGE_ROLES = {
    "fret-core": "code-free-core",
    "fret-platform": "portable-platform",
    "fret-runtime": "runtime",
    "fret-ui": "backend-neutral-ui",
    "fret-render": "backend-neutral-render",
    "fret-render-wgpu": "concrete-renderer",
    "fret-host-winit": "native-host",
    "fret-host-web": "web-host",
    "fret-live-subsecond": "live-code-adapter",
    "fret-ui-headless": "headless",
    "fret-ui-primitives": "primitives",
    "fret-diag-runtime": "diagnostics",
    "fret": "taught-facade",
    "fret-ui-shadcn": "recipe",
    "fret-docking": "domain-extension",
    "fretboard": "manifest-producer",
}
FROZEN_TARGET_PROFILES = {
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
}
FROZEN_PRESENT_TARGET_PACKAGES = frozenset(
    {
        "fret-core",
        "fret-platform",
        "fret-runtime",
        "fret-ui",
        "fret-render",
        "fret-render-wgpu",
        "fret-ui-headless",
        "fret",
        "fret-ui-shadcn",
        "fret-docking",
        "fretboard",
    }
)
FROZEN_FUTURE_TARGET_PACKAGES = frozenset(FROZEN_TARGET_PACKAGE_ROLES) - (
    FROZEN_PRESENT_TARGET_PACKAGES
)

# SHA-256 of the U2 package-name -> {disposition, targets} contract, excluding only the named
# future target owners above. Removed packages stay in the ledger, so present -> removed does not
# alter this contract. A future owner may enter only as retain/self.
FROZEN_PACKAGE_FINAL_CONTRACT_DIGEST = (
    "678bd1ec26749281133c3b43e4fca5f919b281e49831d292c29849700a9c89ab"
)

# Checker-owned upper bounds keep temporary dependency allowances monotonic. The manifest may
# remove any pair as migration lands, but it cannot authorize an arbitrary post-U2 edge. U12 is
# the recorded ownership transition for the three U20 legacy consumers below, so both the old
# facade edge and its concrete-backend replacement are frozen while that migration remains open.
FROZEN_TEMPORARY_WORKSPACE_DEPENDENCIES: dict[
    str, tuple[str, frozenset[str]]
] = {
    "fret-bootstrap": (
        "U20",
        frozenset(
            {
                "fret-app",
                "fret-assets",
                "fret-canvas",
                "fret-core",
                "fret-diag-protocol",
                "fret-diag-ws",
                "fret-i18n",
                "fret-i18n-fluent",
                "fret-icons",
                "fret-icons-lucide",
                "fret-icons-radix",
                "fret-launch",
                "fret-perf",
                "fret-render",
                # U12 replaces the compatibility facade with the neutral contract.  Legacy U20
                # consumers may point at the concrete backend during that atomic ownership move.
                "fret-render-wgpu",
                "fret-runtime",
                "fret-ui",
                "fret-ui-app",
                "fret-ui-assets",
                "fret-ui-kit",
                "fret-ui-shadcn",
                "fret-window-style-profiles",
            }
        ),
    ),
    "fret-chart": ("U16", frozenset({"fret-ui-kit"})),
    "fret-code-editor": ("U21", frozenset({"fret-ui-kit"})),
    "fret-code-view": ("U16", frozenset({"fret-ui-kit"})),
    "fret-framework": (
        "U20",
        frozenset(
            {
                "fret-app",
                "fret-core",
                "fret-fonts",
                "fret-launch",
                "fret-platform",
                "fret-platform-native",
                "fret-platform-web",
                "fret-render",
                "fret-render-wgpu",
                "fret-runner-web",
                "fret-runner-winit",
                "fret-runtime",
                "fret-ui",
            }
        ),
    ),
    "fret-genui-shadcn": ("U16", frozenset({"fret-ui-kit"})),
    "fret-imui": ("U16", frozenset({"fret-ui-kit"})),
    "fret-launch": (
        "U20",
        frozenset(
            {
                "fret-app",
                "fret-assets",
                "fret-core",
                "fret-diag-protocol",
                "fret-fonts",
                "fret-fonts-cjk",
                "fret-fonts-emoji",
                "fret-perf",
                "fret-platform",
                "fret-platform-native",
                "fret-platform-web",
                "fret-render",
                "fret-render-wgpu",
                "fret-runner-web",
                "fret-runner-winit",
                "fret-runtime",
                "fret-webview",
                "fret-webview-wry",
            }
        ),
    ),
    "fret-markdown": ("U16", frozenset({"fret-ui-kit"})),
    "fret-node": ("U21", frozenset({"fret-ui-kit"})),
    "fret-plot": ("U21", frozenset({"fret-ui-kit"})),
    "fret-plot3d": ("U21", frozenset({"fret-ui-kit"})),
    "fret-render": ("U12", frozenset({"fret-render-wgpu"})),
    "fret-router-ui": ("U21", frozenset({"fret-ui-kit"})),
    "fret-ui-ai": ("U16", frozenset({"fret-ui-kit"})),
    "fret-ui-app": ("U7", frozenset({"fret-app", "fret-core", "fret-ui"})),
    "fret-ui-assets": ("U16", frozenset({"fret-ui-kit"})),
    "fret-ui-editor": ("U16", frozenset({"fret-ui-kit"})),
    "fret-ui-kit": (
        "U23",
        frozenset(
            {
                "fret-app",
                "fret-authoring",
                "fret-core",
                "fret-dnd",
                "fret-icons",
                "fret-interaction",
                "fret-query",
                "fret-runtime",
                "fret-ui",
                "fret-ui-headless",
                "fret-viewport-tooling",
            }
        ),
    ),
    "fret-ui-magic": ("U16", frozenset({"fret-ui-kit"})),
    "fret-ui-material3": ("U16", frozenset({"fret-ui-kit"})),
    "fret-ui-shadcn": (
        "U16",
        frozenset({"fret-ui-app", "fret-ui-kit"}),
    ),
    "fret-workspace": ("U21", frozenset({"fret-ui-kit"})),
}
FROZEN_TEMPORARY_EXTERNAL_DEPENDENCIES: dict[
    str, tuple[str, frozenset[str]]
] = {
    "fret": ("U15a", frozenset({"wgpu"})),
    "fret-bootstrap": ("U20", frozenset({"subsecond", "windows-sys"})),
    "fret-core": ("U3", frozenset({"web-time"})),
    "fret-executor": ("U21", frozenset({"wasm-bindgen-futures"})),
    "fret-launch": (
        "U20",
        frozenset(
            {
                "js-sys",
                "objc",
                "objc2",
                "objc2-app-kit",
                "objc2-core-foundation",
                "objc2-foundation",
                "objc2-metal",
                "objc2-ui-kit",
                "subsecond",
                "wasm-bindgen",
                "wasm-bindgen-futures",
                "web-sys",
                "wgpu",
                "windows",
                "windows-sys",
                "winit",
            }
        ),
    ),
    "fret-render-text": ("U12", frozenset({"wasm-bindgen-test"})),
    "fret-render-wgpu": ("U12", frozenset({"wasm-bindgen-test"})),
    "fret-router": (
        "U21",
        frozenset({"js-sys", "wasm-bindgen", "wasm-bindgen-test", "web-sys"}),
    ),
    "fret-ui-assets": (
        "U16",
        frozenset({"js-sys", "wasm-bindgen", "wasm-bindgen-futures", "web-sys"}),
    ),
    "fret-ui-shadcn": ("U16", frozenset({"wasm-bindgen", "web-sys"})),
}
FROZEN_TEMPORARY_DEPENDENCIES = {
    "workspace": FROZEN_TEMPORARY_WORKSPACE_DEPENDENCIES,
    "external": FROZEN_TEMPORARY_EXTERNAL_DEPENDENCIES,
}

TOP_LEVEL_FIELDS = frozenset(
    {
        "schema_version",
        "baseline_commit",
        "contract_adr",
        "allowed_dispositions",
        "allowed_boundary_roles",
        "target_profiles",
        "ci_profiles",
        "target_packages",
        "temporary_workspace_dependency_groups",
        "temporary_external_dependency_groups",
        "packages",
    }
)
PACKAGE_FIELDS = frozenset(
    {
        "path",
        "disposition",
        "targets",
        "boundary_role",
        "migration_state",
        "publishable",
    }
)
TARGET_PACKAGE_FIELDS = frozenset({"role", "presence_state"})
TARGET_PROFILE_FIELDS = frozenset({"facade", "host", "renderer"})
TEMPORARY_DEPENDENCY_GROUP_FIELDS = frozenset({"sources", "targets", "remove_by"})


@dataclass(frozen=True)
class Violation:
    rule: str
    message: str
    path: Path | None = None
    line_no: int | None = None


def add_violation(
    violations: list[Violation],
    rule: str,
    message: str,
    *,
    path: Path | None = None,
    line_no: int | None = None,
) -> None:
    violations.append(Violation(rule=rule, message=message, path=path, line_no=line_no))


def load_disposition(path: Path) -> dict[str, Any]:
    return tomllib.loads(path.read_text(encoding="utf-8"))


def package_final_contract_digest(
    packages: object,
    *,
    future_target_packages: frozenset[str],
) -> str:
    if not isinstance(packages, dict):
        canonical: object = packages
    else:
        canonical = {
            name: {
                "disposition": entry.get("disposition"),
                "targets": entry.get("targets"),
            }
            if isinstance(entry, dict)
            else entry
            for name, entry in packages.items()
            if name not in future_target_packages
        }
    payload = json.dumps(
        canonical,
        sort_keys=True,
        separators=(",", ":"),
        default=repr,
    ).encode("utf-8")
    return hashlib.sha256(payload).hexdigest()


def validate_frozen_topology_contract(
    config: dict[str, Any], violations: list[Violation]
) -> None:
    target_packages = config.get("target_packages")
    if isinstance(target_packages, dict):
        actual_roles = {
            name: entry.get("role") if isinstance(entry, dict) else None
            for name, entry in target_packages.items()
        }
        if actual_roles != FROZEN_TARGET_PACKAGE_ROLES:
            add_violation(
                violations,
                "target-package-contract-drift",
                "target package names and roles must exactly match the checker-owned U2 contract",
            )
        for name in sorted(FROZEN_PRESENT_TARGET_PACKAGES):
            entry = target_packages.get(name)
            if isinstance(entry, dict) and entry.get("presence_state") == "absent":
                add_violation(
                    violations,
                    "target-presence-regression",
                    f"target package {name!r} was present at U2 and cannot return to absent",
                )

    profiles = config.get("target_profiles")
    if profiles != FROZEN_TARGET_PROFILES:
        add_violation(
            violations,
            "target-profile-contract-drift",
            "native/web facade, host, and renderer owners must exactly match the checker-owned U2 contract",
        )

    packages = config.get("packages")
    digest = package_final_contract_digest(
        packages,
        future_target_packages=FROZEN_FUTURE_TARGET_PACKAGES,
    )
    if digest != FROZEN_PACKAGE_FINAL_CONTRACT_DIGEST:
        add_violation(
            violations,
            "package-final-contract-drift",
            "package names, final dispositions, or final targets drifted from the checker-owned U2 contract",
        )
    if isinstance(packages, dict):
        for name in sorted(FROZEN_FUTURE_TARGET_PACKAGES & set(packages)):
            entry = packages[name]
            if not isinstance(entry, dict):
                continue
            if entry.get("disposition") != "retain" or entry.get("targets") != [name]:
                add_violation(
                    violations,
                    "future-target-final-contract",
                    f"future target package {name!r} must enter as retain with itself as sole target",
                )


def validate_schema(config: dict[str, Any], violations: list[Violation]) -> None:
    unknown = sorted(set(config) - TOP_LEVEL_FIELDS)
    missing = sorted(TOP_LEVEL_FIELDS - set(config))
    if unknown or missing:
        add_violation(
            violations,
            "schema-fields",
            f"top-level fields drifted (missing={missing}, unknown={unknown})",
        )

    if config.get("schema_version") != 1:
        add_violation(
            violations,
            "schema-version",
            f"schema_version must be 1, found {config.get('schema_version')!r}",
        )

    baseline_commit = config.get("baseline_commit")
    if (
        not isinstance(baseline_commit, str)
        or re.fullmatch(r"[0-9a-f]{7,40}", baseline_commit) is None
    ):
        add_violation(
            violations,
            "schema-baseline-commit",
            "baseline_commit must be a 7-40 character lowercase Git object ID",
        )

    if tuple(config.get("allowed_dispositions", [])) != EXPECTED_DISPOSITIONS:
        add_violation(
            violations,
            "schema-allowed-values",
            "allowed_dispositions must exactly match the checker-owned disposition vocabulary",
        )
    if tuple(config.get("allowed_boundary_roles", [])) != EXPECTED_BOUNDARY_ROLES:
        add_violation(
            violations,
            "schema-allowed-values",
            "allowed_boundary_roles must exactly match the checker-owned role vocabulary",
        )


def validate_target_profiles(config: dict[str, Any], violations: list[Violation]) -> None:
    profiles = config.get("target_profiles")
    target_packages = config.get("target_packages")
    if not isinstance(profiles, dict) or not isinstance(target_packages, dict):
        add_violation(
            violations,
            "target-profile-schema",
            "target_profiles and target_packages must be tables",
        )
        return
    if set(profiles) != {"native", "web"}:
        add_violation(
            violations,
            "target-profile-schema",
            "target_profiles must contain exactly native and web",
        )

    expected_host_roles = {"native": "native-host", "web": "web-host"}
    for profile_name in ("native", "web"):
        profile = profiles.get(profile_name)
        if not isinstance(profile, dict):
            add_violation(
                violations,
                "target-profile-schema",
                f"target profile {profile_name!r} must be a table",
            )
            continue
        if set(profile) != TARGET_PROFILE_FIELDS:
            add_violation(
                violations,
                "target-profile-schema",
                f"target profile {profile_name!r} fields must be {sorted(TARGET_PROFILE_FIELDS)}",
            )

        expected_roles = {
            "facade": "taught-facade",
            "host": expected_host_roles[profile_name],
            "renderer": "concrete-renderer",
        }
        for field, expected_role in expected_roles.items():
            target = profile.get(field)
            target_entry = target_packages.get(target) if isinstance(target, str) else None
            role = target_entry.get("role") if isinstance(target_entry, dict) else None
            if role != expected_role:
                add_violation(
                    violations,
                    "target-profile-role",
                    f"{profile_name}.{field} must select role {expected_role!r}, found {target!r} ({role!r})",
                )

    native = profiles.get("native")
    web = profiles.get("web")
    if isinstance(native, dict) and isinstance(web, dict) and native.get("host") == web.get("host"):
        add_violation(
            violations,
            "target-profile-host-alias",
            "native and web profiles must select distinct target hosts",
        )


def validate_temporary_dependency_groups(
    config: dict[str, Any], violations: list[Violation]
) -> None:
    packages = config.get("packages")
    if not isinstance(packages, dict):
        return
    package_names = {
        name
        for name, entry in packages.items()
        if isinstance(entry, dict) and entry.get("migration_state") == "present"
    }
    seen_pairs: set[tuple[str, str, str]] = set()
    for field, kind in (
        ("temporary_workspace_dependency_groups", "workspace"),
        ("temporary_external_dependency_groups", "external"),
    ):
        frozen_dependencies = FROZEN_TEMPORARY_DEPENDENCIES[kind]
        groups = config.get(field)
        if not isinstance(groups, list):
            add_violation(
                violations,
                "temporary-dependency-schema",
                f"{field} must be an array of tables",
            )
            continue
        for index, group in enumerate(groups):
            label = f"{field}[{index}]"
            if not isinstance(group, dict) or set(group) != TEMPORARY_DEPENDENCY_GROUP_FIELDS:
                add_violation(
                    violations,
                    "temporary-dependency-schema",
                    f"{label} fields must be {sorted(TEMPORARY_DEPENDENCY_GROUP_FIELDS)}",
                )
                continue
            sources = group.get("sources")
            targets = group.get("targets")
            remove_by = group.get("remove_by")
            remove_by_valid = (
                isinstance(remove_by, str) and remove_by in EXPECTED_IMPLEMENTATION_UNITS
            )
            if (
                not isinstance(sources, list)
                or not sources
                or not all(isinstance(source, str) and source.strip() for source in sources)
                or len(sources) != len(set(sources))
            ):
                add_violation(
                    violations,
                    "temporary-dependency-schema",
                    f"{label}.sources must be a non-empty unique string array",
                )
                continue
            if (
                not isinstance(targets, list)
                or not targets
                or not all(isinstance(target, str) and target.strip() for target in targets)
                or len(targets) != len(set(targets))
            ):
                add_violation(
                    violations,
                    "temporary-dependency-schema",
                    f"{label}.targets must be a non-empty unique string array",
                )
                continue
            if not remove_by_valid:
                add_violation(
                    violations,
                    "temporary-dependency-schema",
                    f"{label}.remove_by must name one current implementation unit",
                )
            for source in sources:
                source_known = source in package_names
                if not source_known:
                    add_violation(
                        violations,
                        "temporary-dependency-package",
                        f"{label} names unknown or removed source package {source!r}",
                    )
                for target in targets:
                    target_is_workspace = target in package_names
                    target_kind_valid = True
                    if kind == "workspace" and not target_is_workspace:
                        add_violation(
                            violations,
                            "temporary-dependency-package",
                            f"{label} names unknown or removed workspace target package {target!r}",
                        )
                        target_kind_valid = False
                    if kind == "external" and target_is_workspace:
                        add_violation(
                            violations,
                            "temporary-dependency-package",
                            f"{label} classifies workspace package {target!r} as external",
                        )
                        target_kind_valid = False
                    if source_known and target_kind_valid:
                        expected = frozen_dependencies.get(source)
                        if expected is None or target not in expected[1]:
                            add_violation(
                                violations,
                                "temporary-dependency-not-baseline",
                                f"{label} cannot add post-U2 {kind} allowance {source!r} -> {target!r}",
                            )
                        elif remove_by_valid and remove_by != expected[0]:
                            add_violation(
                                violations,
                                "temporary-dependency-remove-by",
                                f"{label} must remove {source!r} -> {target!r} by {expected[0]}, not {remove_by}",
                            )
                    pair = (kind, source, target)
                    if pair in seen_pairs:
                        add_violation(
                            violations,
                            "temporary-dependency-duplicate",
                            f"temporary dependency allowance {source!r} -> {target!r} is duplicated",
                        )
                    seen_pairs.add(pair)
