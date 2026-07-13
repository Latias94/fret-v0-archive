#!/usr/bin/env python3
"""Focused tests for the vNext mechanism manifest contract."""

from __future__ import annotations

import tempfile
import unittest
from pathlib import Path

from vnext_mechanism_baseline import manifest_contract as contract


class ManifestContractTests(unittest.TestCase):
    def test_canonical_path_has_one_repo_relative_posix_spelling(self) -> None:
        value = "tools/vnext/mechanism_baseline.toml"

        self.assertEqual(value, contract.canonical_repo_relative_posix_path(value))
        for alias in (
            "",
            f"./{value}",
            "tools//vnext/mechanism_baseline.toml",
            "tools/vnext/../vnext/mechanism_baseline.toml",
            r"tools\vnext\mechanism_baseline.toml",
            "C:/outside/mechanism_baseline.toml",
            f"{value}/",
            f"/{value}",
        ):
            with self.subTest(alias=alias):
                self.assertIsNone(
                    contract.canonical_repo_relative_posix_path(alias)
                )

    def test_resolved_path_must_remain_inside_repository_root(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            parent = Path(tmp)
            root = parent / "repository"
            root.mkdir()
            outside = parent / "outside"
            outside.mkdir()
            (root / "tools").mkdir()
            linked_directory = root / "tools/vnext"
            try:
                linked_directory.symlink_to(outside, target_is_directory=True)
            except OSError as error:
                self.skipTest(f"cannot create directory symlink: {error}")

            self.assertIsNone(
                contract.resolve_repo_relative_path(
                    root, "tools/vnext/mechanism_baseline.toml"
                )
            )

    def test_resolved_path_accepts_an_unaliased_path_inside_root(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            expected = root.resolve() / "tools/vnext/mechanism_baseline.toml"

            self.assertEqual(
                expected,
                contract.resolve_repo_relative_path(
                    root, "tools/vnext/mechanism_baseline.toml"
                ),
            )

    def test_canonical_json_digest_is_stable(self) -> None:
        self.assertEqual(
            "43258cff783fe7036d8a43033f830adfc60ec037382473548ac742b888292777",
            contract.canonical_json_digest({"b": 2, "a": 1}),
        )

    def test_schema_rejects_unknown_top_level_fields(self) -> None:
        rules = {
            violation.rule
            for violation in contract._check_schema(
                {"schema_version": contract.SCHEMA_VERSION, "unexpected": True}
            )
        }

        self.assertIn("schema-unknown-field", rules)


if __name__ == "__main__":
    unittest.main()
