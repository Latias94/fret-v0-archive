#!/usr/bin/env python3

from __future__ import annotations

import importlib.util
import sys
import textwrap
import unittest
from copy import deepcopy
from pathlib import Path
from types import ModuleType


def load_consumption_profiles_module() -> ModuleType:
    path = Path(__file__).with_name("check_consumption_profiles.py")
    spec = importlib.util.spec_from_file_location("check_consumption_profiles", path)
    assert spec is not None
    module = importlib.util.module_from_spec(spec)
    assert spec.loader is not None
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


PROFILES = load_consumption_profiles_module()


def disposition_fixture() -> dict:
    return {
        "ci_profiles": {
            "native": ["fret-demo", "fret-ui-gallery"],
            "web": ["fret-demo-web", "fret-ui-gallery-web"],
            "mobile": ["fret-ui-gallery-mobile"],
        },
        "target_packages": {
            "fret-host-winit": {
                "role": "native-host",
                "presence_state": "absent",
            },
            "fret-runtime": {
                "role": "runtime",
                "presence_state": "present",
            },
        },
        "packages": {
            "legacy-aggregate-package": {
                "disposition": "delete",
                "migration_state": "present",
                "boundary_role": "legacy-aggregate",
            },
            "fret-runtime": {
                "disposition": "retain",
                "migration_state": "present",
                "boundary_role": "portable-runtime",
            },
            "legacy-render-package": {
                "disposition": "retain",
                "migration_state": "present",
                "boundary_role": "legacy-render-facade",
            },
            "neutral-render-package": {
                "disposition": "retain",
                "migration_state": "present",
                "boundary_role": "render-contract",
            },
            "render-contract-migration-package": {
                "disposition": "merge-into",
                "migration_state": "present",
                "boundary_role": "render-contract",
            },
        },
    }


class ConsumptionProfileTests(unittest.TestCase):
    def test_tree_without_banned_backend_packages_passes(self) -> None:
        tree = textwrap.dedent(
            """
            fret v0.1.0 (/repo/ecosystem/fret)
            fret-core v0.1.0 (/repo/crates/fret-core)
            fret-runtime v0.1.0 (/repo/crates/fret-runtime)
            """
        ).strip()

        PROFILES._assert_tree_excludes("portable", tree, {"wgpu", "fret-runner-web"})

    def test_tree_with_native_renderer_backend_is_rejected(self) -> None:
        tree = textwrap.dedent(
            """
            fret v0.1.0 (/repo/ecosystem/fret)
            fret-render-wgpu v0.1.0 (/repo/crates/fret-render-wgpu)
            wgpu v26.0.1
            """
        ).strip()

        with self.assertRaisesRegex(SystemExit, "fret-render-wgpu, wgpu"):
            PROFILES._assert_tree_excludes("backend-free", tree, {"fret-render-wgpu", "wgpu"})

    def test_tree_with_web_backend_is_rejected(self) -> None:
        tree = textwrap.dedent(
            """
            fret v0.1.0 (/repo/ecosystem/fret)
            fret-platform-web v0.1.0 (/repo/crates/fret-platform-web)
            fret-runner-web v0.1.0 (/repo/crates/fret-runner-web)
            """
        ).strip()

        with self.assertRaisesRegex(SystemExit, "fret-platform-web, fret-runner-web"):
            PROFILES._assert_tree_excludes(
                "backend-free",
                tree,
                {"fret-platform-web", "fret-runner-web"},
            )

    def test_native_ci_profile_selects_every_declared_package(self) -> None:
        profile = PROFILES._ci_profile(disposition_fixture(), "native")

        self.assertEqual("native-apps", profile.label)
        self.assertEqual(
            (
                "cargo",
                "check",
                "--locked",
                "--all-targets",
                "-p",
                "fret-demo",
                "-p",
                "fret-ui-gallery",
            ),
            profile.argv,
        )
        self.assertEqual("native application compile coverage", profile.evidence)

    def test_web_ci_profile_uses_the_real_wasm_target(self) -> None:
        profile = PROFILES._ci_profile(disposition_fixture(), "web")

        self.assertIn("--target", profile.argv)
        self.assertIn("wasm32-unknown-unknown", profile.argv)
        self.assertEqual("wasm application compile coverage", profile.evidence)

    def test_mobile_ci_profile_is_explicitly_host_common_only(self) -> None:
        profile = PROFILES._ci_profile(disposition_fixture(), "mobile")

        self.assertNotIn("--target", profile.argv)
        self.assertEqual(
            "host/common mobile shell smoke; not Android or iOS validation",
            profile.evidence,
        )

    def test_unknown_or_empty_ci_profile_is_rejected(self) -> None:
        config = disposition_fixture()
        config["ci_profiles"]["web"] = []

        with self.assertRaisesRegex(SystemExit, "CI profile 'web' has no packages"):
            PROFILES._ci_profile(config, "web")
        with self.assertRaisesRegex(SystemExit, "unknown CI profile"):
            PROFILES._ci_profile(config, "desktop")

    def test_delete_package_is_named_migration_only_until_removed(self) -> None:
        config = disposition_fixture()

        self.assertEqual(
            "migration-only",
            PROFILES._package_profile_state(config, "legacy-aggregate-package"),
        )

        removed = deepcopy(config)
        removed["packages"]["legacy-aggregate-package"]["migration_state"] = "removed"
        self.assertEqual(
            "removed",
            PROFILES._package_profile_state(removed, "legacy-aggregate-package"),
        )

    def test_absent_target_package_is_reported_without_becoming_a_cargo_profile(self) -> None:
        config = disposition_fixture()

        self.assertEqual(
            ["fret-host-winit"],
            PROFILES._absent_target_packages(config),
        )

    def test_backend_free_workspace_denials_follow_roles_not_package_names(self) -> None:
        denied = PROFILES._packages_with_boundary_roles(
            disposition_fixture(),
            {"legacy-render-facade", "concrete-renderer"},
        )

        self.assertEqual({"legacy-render-package"}, denied)

    def test_migration_profile_role_ignores_the_retained_target_owner(self) -> None:
        package = PROFILES._migration_package_for_boundary_role(
            disposition_fixture(), "render-contract"
        )

        self.assertEqual("render-contract-migration-package", package)


if __name__ == "__main__":
    raise SystemExit(unittest.main())
