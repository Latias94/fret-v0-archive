#!/usr/bin/env python3

from __future__ import annotations

import importlib.util
import sys
import unittest
from pathlib import Path
from types import ModuleType
from typing import Any


def load_layering_module() -> ModuleType:
    path = Path(__file__).with_name("check_layering.py")
    spec = importlib.util.spec_from_file_location("check_layering", path)
    assert spec is not None
    module = importlib.util.module_from_spec(spec)
    assert spec.loader is not None
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


LAYERING = load_layering_module()


def package(
    name: str,
    *,
    features: dict[str, list[str]] | None = None,
    dependency_features: list[str] | None = None,
    dependencies: list[dict[str, Any]] | None = None,
) -> dict[str, Any]:
    declared_dependencies = list(dependencies or [])
    if dependency_features is not None:
        declared_dependencies.append(
            {
                "name": "fret-ui",
                "features": dependency_features,
            }
        )

    return {
        "id": f"path+file:///workspace/{name}#0.1.0",
        "name": name,
        "features": features or {},
        "dependencies": declared_dependencies,
    }


def metadata(*packages: dict[str, Any]) -> dict[str, Any]:
    return {
        "workspace_members": [p["id"] for p in packages],
        "packages": list(packages),
    }


class RetainedBridgeLayeringTests(unittest.TestCase):
    def test_deleted_bridge_feature_mapping_is_rejected(self) -> None:
        violations: list[object] = []

        LAYERING._check_unstable_retained_bridge_feature_mapping_allowlist(
            metadata(
                package(
                    "fret-node",
                    features={
                        "compat-retained-canvas": ["fret-ui/unstable-retained-bridge"],
                    },
                )
            ),
            allowlist={},
            violations=violations,
        )

        self.assertEqual(1, len(violations))
        self.assertEqual(
            "unstable-retained-bridge-feature-mapping-allowlist",
            violations[0].rule,
        )
        self.assertIn("fret-node/compat-retained-canvas", violations[0].message)

    def test_compat_feature_without_deleted_bridge_mapping_passes(self) -> None:
        violations: list[object] = []

        LAYERING._check_unstable_retained_bridge_feature_mapping_allowlist(
            metadata(
                package(
                    "fret-node",
                    features={
                        "compat-retained-canvas": ["fret-ui"],
                    },
                )
            ),
            allowlist={},
            violations=violations,
        )

        self.assertEqual([], violations)

    def test_default_feature_mapping_to_deleted_bridge_is_rejected(self) -> None:
        violations: list[object] = []

        LAYERING._check_unstable_retained_bridge_feature_mapping_allowlist(
            metadata(
                package(
                    "fret-node",
                    features={
                        "default": ["fret-ui/unstable-retained-bridge"],
                    },
                )
            ),
            allowlist={},
            violations=violations,
        )

        self.assertEqual(1, len(violations))
        self.assertIn("fret-node/default", violations[0].message)

    def test_direct_dependency_feature_is_rejected_by_default(self) -> None:
        violations: list[object] = []

        LAYERING._check_unstable_retained_bridge_dependency_allowlist(
            metadata(
                package(
                    "fret-chart",
                    dependency_features=["unstable-retained-bridge"],
                )
            ),
            allowlist=set(),
            violations=violations,
        )

        self.assertEqual(1, len(violations))
        self.assertEqual(
            "unstable-retained-bridge-dependency-allowlist",
            violations[0].rule,
        )


def dependency(
    name: str,
    *,
    kind: str | None = None,
    optional: bool = False,
    target: str | None = None,
    rename: str | None = None,
) -> dict[str, Any]:
    return {
        "name": name,
        "kind": kind,
        "optional": optional,
        "target": target,
        "rename": rename,
        "features": [],
    }


class RoleDrivenLayeringTests(unittest.TestCase):
    def check(
        self,
        packages: list[dict[str, Any]],
        roles: dict[str, str],
        *,
        workspace_allowances: dict[tuple[str, str], str] | None = None,
        external_allowances: dict[tuple[str, str], str] | None = None,
        require_allowances_used: bool = False,
    ) -> list[Any]:
        return LAYERING.check_role_boundaries(
            metadata(*packages),
            roles,
            workspace_allowances=workspace_allowances or {},
            external_allowances=external_allowances or {},
            require_allowances_used=require_allowances_used,
        )

    def test_declared_edges_include_optional_cfg_renamed_build_dependencies(self) -> None:
        source = package(
            "portable",
            dependencies=[
                dependency(
                    "native-backend",
                    kind="build",
                    optional=True,
                    target="cfg(target_os = \"linux\")",
                    rename="backend_alias",
                )
            ],
        )
        target = package("native-backend")

        edges = LAYERING.collect_declared_edges(metadata(source, target))

        self.assertEqual(1, len(edges))
        self.assertEqual("build", edges[0].kind)
        self.assertTrue(edges[0].optional)
        self.assertEqual('cfg(target_os = "linux")', edges[0].target_cfg)
        self.assertEqual("backend_alias", edges[0].rename)

    def test_code_free_core_rejects_every_workspace_dependency_kind(self) -> None:
        source = package(
            "core",
            dependencies=[dependency("support", kind="development", optional=True)],
        )
        support = package("support")

        violations = self.check(
            [source, support],
            {"core": "code-free-core", "support": "portable-support"},
        )

        self.assertIn("role-workspace-edge", {v.rule for v in violations})
        self.assertTrue(any("core[code-free-core] -> support[portable-support]" in v.message for v in violations))

    def test_portable_instrumentation_depends_only_on_code_free_core(self) -> None:
        core = package("core", dependencies=[dependency("instrumentation")])
        instrumentation = package(
            "instrumentation",
            dependencies=[dependency("core"), dependency("support")],
        )
        support = package("support")
        ui = package("ui", dependencies=[dependency("instrumentation")])

        violations = self.check(
            [core, instrumentation, support, ui],
            {
                "core": "code-free-core",
                "instrumentation": "portable-instrumentation",
                "support": "portable-support",
                "ui": "ui-kernel",
            },
        )

        self.assertEqual(2, len(violations))
        self.assertEqual({"role-workspace-edge"}, {item.rule for item in violations})
        messages = "\n".join(item.message for item in violations)
        self.assertIn(
            "core[code-free-core] -> instrumentation[portable-instrumentation]",
            messages,
        )
        self.assertIn(
            "instrumentation[portable-instrumentation] -> support[portable-support]",
            messages,
        )

    def test_core_and_portable_roles_reject_target_external_dependencies(self) -> None:
        core = package("core", dependencies=[dependency("wgpu", kind="development")])
        runtime = package("runtime", dependencies=[dependency("web-sys", optional=True)])

        violations = self.check(
            [core, runtime],
            {"core": "code-free-core", "runtime": "portable-runtime"},
        )

        self.assertEqual(2, sum(v.rule == "role-external-edge" for v in violations))

    def test_portable_roles_reject_platform_sdk_and_backend_crate_families(self) -> None:
        family_members = (
            "objc2-foundation",
            "windows-core",
            "android-system-properties",
            "ndk-context",
            "jni-sys",
            "apple-sdk",
            "core-foundation-sys",
            "core-graphics-types",
            "metal-rs",
            "cocoa-foundation",
            "js-sys",
            "web-time",
            "wasm-bindgen",
            "winit_input_helper",
            "wgpu-types",
            "subsecond-build",
        )
        portable = package(
            "portable",
            dependencies=[dependency(name) for name in family_members],
        )

        violations = self.check([portable], {"portable": "portable-runtime"})

        self.assertEqual(
            set(family_members),
            {
                violation.message.split("external crate ", 1)[1].split(" ", 1)[0]
                for violation in violations
                if violation.rule == "role-external-edge"
            },
        )

    def test_platform_family_matching_does_not_reject_unrelated_portable_crates(self) -> None:
        portable_names = (
            "window-vibrancy",
            "website-test",
            "metallic",
            "androidify",
            "objcet",
            "wasmtime",
            "subseconds",
            "windowsize",
            "foundation-core",
        )
        portable = package(
            "portable",
            dependencies=[dependency(name) for name in portable_names],
        )

        violations = self.check([portable], {"portable": "portable-runtime"})

        self.assertEqual([], violations)

    def test_family_match_does_not_broaden_exact_temporary_allowance(self) -> None:
        portable = package(
            "portable",
            dependencies=[dependency("windows-sys"), dependency("windows-core")],
        )

        violations = self.check(
            [portable],
            {"portable": "portable-runtime"},
            external_allowances={("portable", "windows-sys"): "U3"},
        )

        self.assertEqual(1, len(violations))
        self.assertIn("windows-core", violations[0].message)

    def test_portable_runtime_rejects_target_adapter_role(self) -> None:
        runtime = package("runtime", dependencies=[dependency("native")])
        native = package("native")

        violations = self.check(
            [runtime, native],
            {"runtime": "portable-runtime", "native": "native-target-adapter"},
        )

        self.assertIn("role-workspace-edge", {v.rule for v in violations})

    def test_ui_kernel_allows_taffy_but_rejects_wgpu(self) -> None:
        ui = package("ui", dependencies=[dependency("taffy"), dependency("wgpu")])

        violations = self.check([ui], {"ui": "ui-kernel"})

        self.assertEqual(1, len([v for v in violations if v.rule == "role-external-edge"]))
        self.assertTrue(any("wgpu" in v.message for v in violations))
        self.assertFalse(any("taffy" in v.message for v in violations))

    def test_render_contract_allows_raw_window_handle_but_rejects_wgpu(self) -> None:
        render = package(
            "render",
            dependencies=[dependency("raw-window-handle"), dependency("wgpu")],
        )

        violations = self.check([render], {"render": "render-contract"})

        self.assertTrue(any("wgpu" in v.message for v in violations))
        self.assertFalse(any("raw-window-handle" in v.message for v in violations))

    def test_concrete_renderer_allows_render_contract_and_wgpu_but_not_host_or_winit(self) -> None:
        renderer = package(
            "renderer",
            dependencies=[dependency("render"), dependency("host"), dependency("wgpu"), dependency("winit")],
        )
        render = package("render")
        host = package("host")

        violations = self.check(
            [renderer, render, host],
            {
                "renderer": "concrete-renderer",
                "render": "render-contract",
                "host": "native-host",
            },
        )
        messages = "\n".join(v.message for v in violations)

        self.assertIn("host[native-host]", messages)
        self.assertIn("winit", messages)
        self.assertNotIn("external crate wgpu", messages)

    def test_native_host_allows_ports_and_winit_but_rejects_renderer_subsecond_and_recipe(self) -> None:
        host = package(
            "host",
            dependencies=[
                dependency("runtime"),
                dependency("ui"),
                dependency("render"),
                dependency("renderer"),
                dependency("recipe"),
                dependency("winit"),
                dependency("wgpu"),
                dependency("subsecond"),
            ],
        )
        packages = [
            host,
            package("runtime"),
            package("ui"),
            package("render"),
            package("renderer"),
            package("recipe"),
        ]
        roles = {
            "host": "native-host",
            "runtime": "portable-runtime",
            "ui": "ui-kernel",
            "render": "render-contract",
            "renderer": "concrete-renderer",
            "recipe": "recipe",
        }

        violations = self.check(packages, roles)
        messages = "\n".join(v.message for v in violations)

        self.assertIn("renderer[concrete-renderer]", messages)
        self.assertIn("recipe[recipe]", messages)
        self.assertIn("wgpu", messages)
        self.assertIn("subsecond", messages)
        self.assertNotIn("external crate winit", messages)

    def test_web_host_allows_web_sys_but_rejects_wgpu(self) -> None:
        host = package("host", dependencies=[dependency("web-sys"), dependency("wgpu")])

        violations = self.check([host], {"host": "web-host"})

        self.assertTrue(any("wgpu" in v.message for v in violations))
        self.assertFalse(any("web-sys" in v.message for v in violations))

    def test_legacy_host_composition_allows_portable_support_without_allowance(self) -> None:
        host = package("legacy-host", dependencies=[dependency("a11y-mapping")])
        support = package("a11y-mapping")

        violations = self.check(
            [host, support],
            {
                "legacy-host": "legacy-host-composition",
                "a11y-mapping": "portable-support",
            },
        )

        self.assertEqual([], violations)

    def test_legacy_host_composition_rejects_non_support_workspace_roles(self) -> None:
        host = package(
            "legacy-host",
            dependencies=[dependency("runtime"), dependency("recipe")],
        )
        runtime = package("runtime")
        recipe = package("recipe")

        violations = self.check(
            [host, runtime, recipe],
            {
                "legacy-host": "legacy-host-composition",
                "runtime": "portable-runtime",
                "recipe": "recipe",
            },
        )

        self.assertEqual(2, len(violations))
        self.assertEqual({"role-workspace-edge"}, {v.rule for v in violations})
        messages = "\n".join(v.message for v in violations)
        self.assertIn("runtime[portable-runtime]", messages)
        self.assertIn("recipe[recipe]", messages)

    def test_live_adapter_allows_runtime_and_subsecond_but_rejects_host(self) -> None:
        adapter = package(
            "adapter",
            dependencies=[dependency("runtime"), dependency("host"), dependency("subsecond")],
        )
        runtime = package("runtime")
        host = package("host")

        violations = self.check(
            [adapter, runtime, host],
            {
                "adapter": "live-adapter",
                "runtime": "portable-runtime",
                "host": "native-host",
            },
        )

        self.assertEqual(1, len([v for v in violations if v.rule == "role-workspace-edge"]))
        self.assertFalse(any("external crate subsecond" in v.message for v in violations))

    def test_recipe_rejects_renderer_and_platform_sdk(self) -> None:
        recipe = package(
            "recipe",
            dependencies=[dependency("renderer"), dependency("windows-sys")],
        )
        renderer = package("renderer")

        violations = self.check(
            [recipe, renderer],
            {"recipe": "recipe", "renderer": "concrete-renderer"},
        )

        self.assertEqual(
            {"role-workspace-edge", "role-external-edge"},
            {v.rule for v in violations},
        )

    def test_test_support_is_only_allowed_as_a_development_edge(self) -> None:
        harness = package("harness")
        ui_normal = package("ui-normal", dependencies=[dependency("harness")])
        ui_dev = package("ui-dev", dependencies=[dependency("harness", kind="development")])
        roles = {
            "harness": "test-support",
            "ui-normal": "ui-kernel",
            "ui-dev": "ui-kernel",
        }

        normal_violations = self.check([ui_normal, harness], roles)
        dev_violations = self.check([ui_dev, harness], roles)

        self.assertIn("test-support-edge-kind", {v.rule for v in normal_violations})
        self.assertEqual([], dev_violations)

    def test_temporary_allowance_is_exact_and_new_edge_still_fails(self) -> None:
        aggregate = package(
            "aggregate",
            dependencies=[dependency("old-host"), dependency("new-host")],
        )
        old_host = package("old-host")
        new_host = package("new-host")
        roles = {
            "aggregate": "legacy-aggregate",
            "old-host": "native-target-adapter",
            "new-host": "web-target-adapter",
        }

        violations = self.check(
            [aggregate, old_host, new_host],
            roles,
            workspace_allowances={("aggregate", "old-host"): "U20"},
        )

        self.assertEqual(1, len([v for v in violations if v.rule == "role-workspace-edge"]))
        self.assertTrue(any("new-host" in v.message for v in violations))

    def test_stale_temporary_allowance_fails_when_enforced(self) -> None:
        aggregate = package("aggregate")

        violations = self.check(
            [aggregate],
            {"aggregate": "legacy-aggregate"},
            workspace_allowances={("aggregate", "old-host"): "U20"},
            require_allowances_used=True,
        )

        self.assertIn("stale-temporary-allowance", {v.rule for v in violations})

    def test_missing_role_classification_fails(self) -> None:
        violations = self.check([package("unclassified")], {})

        self.assertIn("role-coverage", {v.rule for v in violations})


if __name__ == "__main__":
    unittest.main()
