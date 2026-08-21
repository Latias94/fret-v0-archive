#!/usr/bin/env python3

from __future__ import annotations

import tempfile
import unittest
from pathlib import Path

from vnext_topology import ledger, workspace
from test_vnext_topology_support import (
    cargo_package,
    metadata_for,
    package_entry,
    valid_config,
)


def rules(violations: list[ledger.Violation]) -> set[str]:
    return {violation.rule for violation in violations}


class VnextTopologyWorkspaceTests(unittest.TestCase):
    def test_workspace_package_missing_from_ledger_is_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            config = valid_config()
            metadata = metadata_for(root, config)
            extra = package_entry("fret-extra", "crates/fret-extra", "retain", "kernel")
            metadata["packages"].append(cargo_package(root, "fret-extra", extra))
            metadata["workspace_members"].append(metadata["packages"][-1]["id"])
            violations: list[ledger.Violation] = []

            workspace.validate_package_entries(config, metadata, root, violations)

            self.assertIn("workspace-package-unclassified", rules(violations))
            self.assertTrue(any("fret-extra" in violation.message for violation in violations))

    def test_present_ledger_package_missing_from_workspace_is_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            config = valid_config()
            metadata = metadata_for(root, config)
            metadata["packages"] = [
                package for package in metadata["packages"] if package["name"] != "fret-demo"
            ]
            metadata["workspace_members"] = [
                package["id"] for package in metadata["packages"]
            ]
            violations: list[ledger.Violation] = []

            workspace.validate_package_entries(config, metadata, root, violations)

            self.assertIn("present-package-missing", rules(violations))

    def test_manifest_path_and_publishability_must_match_metadata(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            config = valid_config()
            metadata = metadata_for(root, config)
            demo = next(package for package in metadata["packages"] if package["name"] == "fret-demo")
            demo["manifest_path"] = str(root / "apps/wrong/Cargo.toml")
            demo["publish"] = None
            violations: list[ledger.Violation] = []

            workspace.validate_package_entries(config, metadata, root, violations)

            self.assertIn("package-path-drift", rules(violations))
            self.assertIn("package-publishability-drift", rules(violations))

    def test_app_only_package_must_be_under_apps_and_non_publishable(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            config = valid_config()
            config["packages"]["fret-demo"]["path"] = "crates/fret-demo"
            config["packages"]["fret-demo"]["publishable"] = True
            violations: list[ledger.Violation] = []

            workspace.validate_package_entries(
                config,
                metadata_for(root, config),
                root,
                violations,
            )

            self.assertIn("app-only-path", rules(violations))
            self.assertIn("app-only-publishable", rules(violations))

    def test_disposition_role_pairing_is_enforced(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            config = valid_config()
            config["packages"]["fret-demo"]["boundary_role"] = "kernel"
            violations: list[ledger.Violation] = []

            workspace.validate_package_entries(
                config,
                metadata_for(root, config),
                root,
                violations,
            )

            self.assertIn("disposition-role-mismatch", rules(violations))

    def test_migration_target_must_name_a_declared_target_owner(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            config = valid_config()
            config["packages"]["fret-platform-native"]["targets"] = ["unknown-host"]
            violations: list[ledger.Violation] = []

            workspace.validate_package_entries(
                config,
                metadata_for(root, config),
                root,
                violations,
            )

            self.assertIn("unknown-target-owner", rules(violations))

    def test_absent_target_package_cannot_exist_in_workspace(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            config = valid_config()
            metadata = metadata_for(root, config)
            host_entry = package_entry(
                "fret-host-winit", "crates/fret-host-winit", "retain", "backend"
            )
            metadata["packages"].append(cargo_package(root, "fret-host-winit", host_entry))
            metadata["workspace_members"].append(metadata["packages"][-1]["id"])
            violations: list[ledger.Violation] = []

            workspace.validate_target_packages(
                config,
                workspace.workspace_packages(metadata),
                violations,
            )

            self.assertIn("target-state-drift", rules(violations))

    def test_removed_package_must_be_absent_from_workspace(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            config = valid_config()
            config["packages"]["fret-platform-native"]["migration_state"] = "removed"
            metadata = metadata_for(root, valid_config())
            violations: list[ledger.Violation] = []

            workspace.validate_package_entries(config, metadata, root, violations)

            self.assertIn("removed-package-present", rules(violations))

    def test_removed_package_path_cannot_remain_as_a_tombstone(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            config = valid_config()
            config["packages"]["fret-platform-native"]["migration_state"] = "removed"
            (root / "crates/fret-platform-native").mkdir(parents=True)
            violations: list[ledger.Violation] = []

            workspace.validate_package_entries(
                config,
                metadata_for(root, config),
                root,
                violations,
            )

            self.assertIn("removed-package-path-exists", rules(violations))

    def test_every_app_requires_ci_coverage_and_exclusion_from_default_members(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            config = valid_config()
            config["ci_profiles"]["native"] = []
            metadata = metadata_for(root, config)
            demo = next(package for package in metadata["packages"] if package["name"] == "fret-demo")
            metadata["workspace_default_members"] = [demo["id"]]
            violations: list[ledger.Violation] = []

            workspace.validate_ci_profiles(config, metadata, violations)

            self.assertIn("ci-profile-uncovered-app", rules(violations))
            self.assertIn("app-only-default-member", rules(violations))

    def test_duplicate_package_paths_are_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            config = valid_config()
            config["packages"]["fret-demo"]["path"] = "crates/fret-core"
            violations: list[ledger.Violation] = []

            workspace.validate_package_entries(
                config,
                metadata_for(root, config),
                root,
                violations,
            )

            self.assertIn("duplicate-package-path", rules(violations))

    def test_render_contract_rejects_direct_render_core_consumers(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            config = valid_config()
            config["packages"]["fret-render"]["boundary_role"] = "render-contract"
            metadata = metadata_for(root, config)
            demo = next(package for package in metadata["packages"] if package["name"] == "fret-demo")
            demo["dependencies"].append({"name": "fret-render-core"})
            violations: list[ledger.Violation] = []

            workspace.validate_render_contract_consumers(config, metadata, violations)

            self.assertIn("render-core-consumer", rules(violations))
            self.assertTrue(any("fret-demo" in violation.message for violation in violations))


if __name__ == "__main__":
    unittest.main()
