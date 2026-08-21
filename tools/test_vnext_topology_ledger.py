#!/usr/bin/env python3

from __future__ import annotations

import unittest
from copy import deepcopy
from typing import Any
from unittest.mock import patch

from vnext_topology import ledger
from test_vnext_topology_support import package_entry, valid_config


def rules(violations: list[ledger.Violation]) -> set[str]:
    return {violation.rule for violation in violations}


class VnextTopologyLedgerTests(unittest.TestCase):
    def validate_frozen(self, config: dict[str, Any]) -> list[ledger.Violation]:
        frozen_config = valid_config()
        frozen_package_digest = ledger.package_final_contract_digest(
            frozen_config["packages"],
            future_target_packages=ledger.FROZEN_FUTURE_TARGET_PACKAGES,
        )
        frozen_target_roles = {
            name: entry["role"]
            for name, entry in frozen_config["target_packages"].items()
        }
        with (
            patch.object(
                ledger,
                "FROZEN_PACKAGE_FINAL_CONTRACT_DIGEST",
                frozen_package_digest,
            ),
            patch.object(ledger, "FROZEN_TARGET_PACKAGE_ROLES", frozen_target_roles),
            patch.object(
                ledger,
                "FROZEN_TARGET_PROFILES",
                deepcopy(frozen_config["target_profiles"]),
            ),
            patch.object(
                ledger,
                "FROZEN_PRESENT_TARGET_PACKAGES",
                frozenset(
                    name
                    for name, entry in frozen_config["target_packages"].items()
                    if entry["presence_state"] == "present"
                ),
            ),
        ):
            violations: list[ledger.Violation] = []
            ledger.validate_frozen_topology_contract(config, violations)
            return violations

    def validate_temporary(self, config: dict[str, Any]) -> list[ledger.Violation]:
        violations: list[ledger.Violation] = []
        ledger.validate_temporary_dependency_groups(config, violations)
        return violations

    def test_target_profile_requires_exact_role_and_distinct_hosts(self) -> None:
        config = valid_config()
        config["target_profiles"]["web"]["host"] = "fret-host-winit"

        violations: list[ledger.Violation] = []
        ledger.validate_target_profiles(config, violations)

        self.assertIn("target-profile-role", rules(violations))
        self.assertIn("target-profile-host-alias", rules(violations))

    def test_same_role_fake_target_owner_cannot_replace_frozen_owner(self) -> None:
        config = valid_config()
        config["target_packages"]["fret-host-browser"] = {
            "role": "web-host",
            "presence_state": "present",
        }
        config["target_profiles"]["web"]["host"] = "fret-host-browser"
        config["packages"]["fret-host-browser"] = package_entry(
            "fret-host-browser",
            "crates/fret-host-browser",
            "retain",
            "web-host",
        )

        violations = self.validate_frozen(config)

        self.assertIn("target-package-contract-drift", rules(violations))
        self.assertIn("target-profile-contract-drift", rules(violations))

    def test_final_package_disposition_cannot_be_self_authorized(self) -> None:
        config = valid_config()
        config["packages"]["fret-platform-native"]["disposition"] = "delete"

        violations = self.validate_frozen(config)

        self.assertIn("package-final-contract-drift", rules(violations))

    def test_absent_target_presence_may_advance_to_present(self) -> None:
        config = valid_config()
        config["target_packages"]["fret-host-winit"]["presence_state"] = "present"
        config["packages"]["fret-host-winit"] = package_entry(
            "fret-host-winit",
            "crates/fret-host-winit",
            "retain",
            "native-host",
        )

        self.assertEqual([], self.validate_frozen(config))

    def test_present_target_presence_cannot_move_back_to_absent(self) -> None:
        config = valid_config()
        config["target_packages"]["fret"]["presence_state"] = "absent"
        config["packages"]["fret"]["migration_state"] = "removed"

        violations = self.validate_frozen(config)

        self.assertIn("target-presence-regression", rules(violations))

    def test_allowed_value_lists_are_contractual(self) -> None:
        config = valid_config()
        config["allowed_dispositions"].append("compatibility-tombstone")

        violations: list[ledger.Violation] = []
        ledger.validate_schema(config, violations)

        self.assertIn("schema-allowed-values", rules(violations))

    def test_temporary_dependency_groups_require_exact_fields(self) -> None:
        cases = (
            (
                "temporary_workspace_dependency_groups",
                {
                    "sources": ["fret-platform-native"],
                    "targets": ["fret-core"],
                },
            ),
            (
                "temporary_external_dependency_groups",
                {
                    "sources": ["fret"],
                    "targets": ["wgpu"],
                    "remove_by": "U15a",
                    "reason": "legacy facade",
                },
            ),
        )
        for field, group in cases:
            with self.subTest(field=field):
                config = valid_config()
                config[field] = [group]

                violations = self.validate_temporary(config)

                self.assertIn("temporary-dependency-schema", rules(violations))

    def test_temporary_dependency_groups_reject_empty_sources_and_targets(self) -> None:
        for field in (
            "temporary_workspace_dependency_groups",
            "temporary_external_dependency_groups",
        ):
            for empty_field in ("sources", "targets"):
                with self.subTest(field=field, empty_field=empty_field):
                    config = valid_config()
                    group = {
                        "sources": ["fret"],
                        "targets": ["fret-core"]
                        if field.endswith("workspace_dependency_groups")
                        else ["wgpu"],
                        "remove_by": "U15a",
                    }
                    group[empty_field] = []
                    config[field] = [group]

                    violations = self.validate_temporary(config)

                    self.assertIn("temporary-dependency-schema", rules(violations))

    def test_temporary_dependency_groups_reject_blank_package_names(self) -> None:
        for field in (
            "temporary_workspace_dependency_groups",
            "temporary_external_dependency_groups",
        ):
            for blank_field in ("sources", "targets"):
                with self.subTest(field=field, blank_field=blank_field):
                    config = valid_config()
                    group = {
                        "sources": ["fret"],
                        "targets": ["fret-core"]
                        if field.endswith("workspace_dependency_groups")
                        else ["wgpu"],
                        "remove_by": "U15a",
                    }
                    group[blank_field] = ["   "]
                    config[field] = [group]

                    violations = self.validate_temporary(config)

                    self.assertIn("temporary-dependency-schema", rules(violations))

    def test_temporary_dependency_groups_reject_dangling_packages(self) -> None:
        cases = (
            (
                "temporary_workspace_dependency_groups",
                {
                    "sources": ["missing-source"],
                    "targets": ["fret-core"],
                    "remove_by": "U12",
                },
            ),
            (
                "temporary_workspace_dependency_groups",
                {
                    "sources": ["fret-platform-native"],
                    "targets": ["missing-target"],
                    "remove_by": "U12",
                },
            ),
            (
                "temporary_external_dependency_groups",
                {
                    "sources": ["missing-source"],
                    "targets": ["wgpu"],
                    "remove_by": "U15a",
                },
            ),
            (
                "temporary_external_dependency_groups",
                {
                    "sources": ["fret"],
                    "targets": ["fret-core"],
                    "remove_by": "U15a",
                },
            ),
        )
        for field, group in cases:
            with self.subTest(field=field, group=group):
                config = valid_config()
                config[field] = [group]

                violations = self.validate_temporary(config)

                self.assertIn("temporary-dependency-package", rules(violations))

    def test_temporary_dependency_groups_reject_removed_package_endpoints(self) -> None:
        cases = (
            (
                "temporary_workspace_dependency_groups",
                ["fret-platform-native"],
                ["fret-core"],
            ),
            (
                "temporary_workspace_dependency_groups",
                ["fret"],
                ["fret-platform-native"],
            ),
            (
                "temporary_external_dependency_groups",
                ["fret-platform-native"],
                ["wgpu"],
            ),
        )
        for field, sources, targets in cases:
            with self.subTest(field=field, sources=sources, targets=targets):
                config = valid_config()
                config["packages"]["fret-platform-native"]["migration_state"] = "removed"
                config[field] = [
                    {
                        "sources": sources,
                        "targets": targets,
                        "remove_by": "U20",
                    }
                ]

                violations = self.validate_temporary(config)

                self.assertIn("temporary-dependency-package", rules(violations))

    def test_temporary_dependency_groups_reject_duplicate_and_overlapping_pairs(self) -> None:
        for field, groups in (
            (
                "temporary_workspace_dependency_groups",
                [
                    {
                        "sources": ["fret-platform-native"],
                        "targets": ["fret-core"],
                        "remove_by": "U12",
                    },
                    {
                        "sources": ["fret-platform-native"],
                        "targets": ["fret-core", "fret-render-wgpu"],
                        "remove_by": "U20",
                    },
                ],
            ),
            (
                "temporary_external_dependency_groups",
                [
                    {
                        "sources": ["fret"],
                        "targets": ["wgpu"],
                        "remove_by": "U15a",
                    },
                    {
                        "sources": ["fret", "fret-platform-native"],
                        "targets": ["wgpu"],
                        "remove_by": "U20",
                    },
                ],
            ),
        ):
            with self.subTest(field=field):
                config = valid_config()
                config[field] = groups

                violations = self.validate_temporary(config)

                self.assertIn("temporary-dependency-duplicate", rules(violations))

    def test_temporary_dependency_group_arrays_must_be_unique(self) -> None:
        cases = (
            (
                "temporary_workspace_dependency_groups",
                ["fret-platform-native", "fret-platform-native"],
                ["fret-core"],
            ),
            (
                "temporary_workspace_dependency_groups",
                ["fret-platform-native"],
                ["fret-core", "fret-core"],
            ),
            (
                "temporary_external_dependency_groups",
                ["fret", "fret"],
                ["wgpu"],
            ),
            (
                "temporary_external_dependency_groups",
                ["fret"],
                ["wgpu", "wgpu"],
            ),
        )
        for field, sources, targets in cases:
            with self.subTest(field=field, sources=sources, targets=targets):
                config = valid_config()
                config[field] = [
                    {
                        "sources": sources,
                        "targets": targets,
                        "remove_by": "U20",
                    }
                ]

                violations = self.validate_temporary(config)

                self.assertIn("temporary-dependency-schema", rules(violations))

    def test_frozen_temporary_dependency_pairs_are_accepted(self) -> None:
        config = valid_config()
        config["packages"]["fret-render"] = package_entry(
            "fret-render",
            "crates/fret-render",
            "retain",
            "legacy-render-facade",
        )
        config["temporary_workspace_dependency_groups"] = [
            {
                "sources": ["fret-render"],
                "targets": ["fret-render-wgpu"],
                "remove_by": "U12",
            }
        ]
        config["temporary_external_dependency_groups"] = [
            {
                "sources": ["fret"],
                "targets": ["wgpu"],
                "remove_by": "U15a",
            }
        ]

        self.assertEqual([], self.validate_temporary(config))

    def test_u12_legacy_consumers_may_move_to_the_concrete_renderer(self) -> None:
        for source, path, role in (
            ("fret-bootstrap", "ecosystem/fret-bootstrap", "legacy-composition"),
            ("fret-framework", "crates/fret-framework", "legacy-aggregate"),
            ("fret-launch", "crates/fret-launch", "legacy-host-composition"),
        ):
            with self.subTest(source=source):
                config = valid_config()
                config["packages"][source] = package_entry(
                    source,
                    path,
                    "delete",
                    role,
                )
                config["temporary_workspace_dependency_groups"] = [
                    {
                        "sources": [source],
                        "targets": ["fret-render-wgpu"],
                        "remove_by": "U20",
                    }
                ]

                self.assertEqual([], self.validate_temporary(config))

    def test_temporary_dependency_allowances_may_shrink_to_empty(self) -> None:
        self.assertEqual([], self.validate_temporary(valid_config()))

    def test_temporary_dependency_remove_by_must_match_frozen_owner_unit(self) -> None:
        cases = (
            (
                "temporary_workspace_dependency_groups",
                "fret-render",
                "fret-render-wgpu",
                "U20",
            ),
            (
                "temporary_external_dependency_groups",
                "fret",
                "wgpu",
                "U20",
            ),
        )
        for field, source, target, remove_by in cases:
            with self.subTest(field=field):
                config = valid_config()
                config[field] = [
                    {
                        "sources": [source],
                        "targets": [target],
                        "remove_by": remove_by,
                    }
                ]

                violations = self.validate_temporary(config)

                self.assertIn("temporary-dependency-remove-by", rules(violations))

    def test_temporary_allowance_cannot_self_authorize_a_new_dependency_edge(self) -> None:
        cases = (
            (
                "temporary_workspace_dependency_groups",
                "fret-platform-native",
                "fret-render-wgpu",
                "U13",
            ),
            (
                "temporary_external_dependency_groups",
                "fret",
                "winit",
                "U15a",
            ),
        )
        for field, source, target, remove_by in cases:
            with self.subTest(field=field):
                config = valid_config()
                config[field] = [
                    {
                        "sources": [source],
                        "targets": [target],
                        "remove_by": remove_by,
                    }
                ]

                violations = self.validate_temporary(config)

                self.assertIn("temporary-dependency-not-baseline", rules(violations))

    def test_temporary_dependency_remove_by_accepts_current_plan_units(self) -> None:
        for remove_by in sorted(ledger.EXPECTED_IMPLEMENTATION_UNITS):
            with self.subTest(remove_by=remove_by):
                config = valid_config()
                config["temporary_external_dependency_groups"] = [
                    {
                        "sources": ["fret"],
                        "targets": ["wgpu"],
                        "remove_by": remove_by,
                    }
                ]

                violations = self.validate_temporary(config)

                self.assertNotIn("temporary-dependency-schema", rules(violations))

    def test_temporary_dependency_remove_by_rejects_invalid_and_retired_unit_names(self) -> None:
        for remove_by in (
            None,
            2,
            ["U12"],
            "U0",
            "U01",
            "U9",
            "U10",
            "U11",
            "U14",
            "U15",
            "U24",
            "U26",
        ):
            with self.subTest(remove_by=remove_by):
                config = valid_config()
                config["temporary_external_dependency_groups"] = [
                    {
                        "sources": ["fret"],
                        "targets": ["wgpu"],
                        "remove_by": remove_by,
                    }
                ]

                violations = self.validate_temporary(config)

                self.assertIn("temporary-dependency-schema", rules(violations))


if __name__ == "__main__":
    unittest.main()
