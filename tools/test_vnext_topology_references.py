#!/usr/bin/env python3

from __future__ import annotations

import json
import os
import tempfile
import unittest
from pathlib import Path
from typing import Any
from unittest.mock import patch

from vnext_topology import ledger, references
from test_vnext_topology_support import valid_config, write


def removed_config() -> dict[str, Any]:
    config = valid_config()
    config["packages"]["fret-platform-native"]["migration_state"] = "removed"
    return config


def check_references(config: dict[str, Any], root: Path) -> list[ledger.Violation]:
    violations: list[ledger.Violation] = []
    references.check_removed_references(config, root, violations)
    return violations


def rules(violations: list[ledger.Violation]) -> set[str]:
    return {violation.rule for violation in violations}


class VnextTopologyReferenceTests(unittest.TestCase):
    def test_removed_package_without_active_references_passes(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            self.assertEqual([], check_references(removed_config(), Path(tmp)))

    def test_active_reference_walk_prunes_generated_tool_subtrees(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            active = root / "tools/active.toml"
            fixture = root / "tools/fixtures/corpus/target/generated.toml"
            cached_target = root / "tools/cache/target/generated.toml"
            checker_implementation = root / "tools/vnext_topology/ledger.py"
            ui_boundary_checker = root / "tools/vnext/ui_boundary.py"
            frozen_surface_ledger = root / "tools/vnext/legacy_surface_allowance.toml"
            versioned_surface_ledger = (
                root / "tools/vnext/legacy_surface_v3_allowance.toml"
            )
            frozen_surface_scanner = root / "tools/_legacy_surface_policy.py"
            write(active, "active = true\n")
            write(fixture, "ignored = true\n")
            write(cached_target, "ignored = true\n")
            write(checker_implementation, "ignored = true\n")
            write(ui_boundary_checker, "ignored = true\n")
            write(frozen_surface_ledger, "ignored = true\n")
            write(versioned_surface_ledger, "ignored = true\n")
            write(frozen_surface_scanner, "ignored = true\n")

            blocked = {
                fixture.parent.parent.parent.resolve(),
                cached_target.parent.resolve(),
                checker_implementation.parent.resolve(),
            }
            entered: list[Path] = []
            original_scandir = os.scandir

            def guarded_scandir(path: str | bytes | os.PathLike[str] | os.PathLike[bytes]):
                candidate = Path(path).resolve()
                if candidate in blocked:
                    entered.append(candidate)
                    raise AssertionError(
                        f"active-reference walk entered excluded directory: {candidate}"
                    )
                return original_scandir(path)

            with patch.object(os, "scandir", side_effect=guarded_scandir):
                observed = set(references.iter_active_reference_files(root))

            self.assertIn(active, observed)
            self.assertNotIn(fixture, observed)
            self.assertNotIn(cached_target, observed)
            self.assertNotIn(checker_implementation, observed)
            self.assertNotIn(ui_boundary_checker, observed)
            self.assertNotIn(frozen_surface_ledger, observed)
            self.assertNotIn(versioned_surface_ledger, observed)
            self.assertNotIn(frozen_surface_scanner, observed)
            self.assertEqual([], entered)

    def test_active_reference_scan_uses_public_historical_policy_api(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            historical = root / "docs/history.md"
            write(historical, "Historical `fret-platform-native` evidence.\n")
            historical_workstreams = frozenset({"closed-lane"})

            with (
                patch.object(
                    references.legacy_surface,
                    "historical_workstream_slugs",
                    return_value=historical_workstreams,
                ) as workstream_slugs,
                patch.object(
                    references.legacy_surface,
                    "is_explicitly_historical_doc",
                    return_value=True,
                ) as is_historical,
            ):
                violations = check_references(removed_config(), root)

            self.assertEqual([], violations)
            workstream_slugs.assert_called_once_with(root)
            is_historical.assert_called_once_with(
                root,
                historical,
                historical_workstreams=historical_workstreams,
            )

    def test_removed_package_reference_categories_fail(self) -> None:
        fixtures = {
            "Cargo.toml": 'fret-platform-native = { path = "crates/fret-platform-native" }',
            "Cargo.lock": 'name = "fret-platform-native"',
            ".github/workflows/ci.yml": "run: cargo check -p fret-platform-native",
            "crates/fretboard/src/scaffold/templates.rs": (
                'const DEP: &str = "fret-platform-native";'
            ),
            "docs/first-hour.md": "Install `fret-platform-native`.",
            "release-plz.toml": 'name = "fret-platform-native"',
            "crates/fret-runtime/src/lib.rs": "use fret_platform_native::NativeHost;",
        }
        for relative_path, source in fixtures.items():
            with self.subTest(path=relative_path), tempfile.TemporaryDirectory() as tmp:
                root = Path(tmp)
                write(root / relative_path, source)

                violations = check_references(removed_config(), root)

                self.assertIn("removed-package-reference", rules(violations))

    def test_explicit_negative_document_contracts_may_name_removed_packages(self) -> None:
        fixtures = {
            "docs/adr/target.md": (
                "The runtime owner absorbs `fret-platform-native`; delete the old boundary."
            ),
            "docs/adr/final-state.md": (
                "The final graph has no active package named `fret-platform-native`."
            ),
            "docs/plans/migration.md": (
                "Move backend ownership from `fret-platform-native` into the host crate."
            ),
            "docs/adr/disposition.md": (
                "`fret-platform-native` loses its consumers and is removed."
            ),
            "docs/plans/disposition-table.md": (
                "| `fret-platform-native` | Merge into the target host |"
            ),
            "docs/first-hour-retired.md": (
                "Do not use\n`fret-platform-native`; the package is retired."
            ),
        }
        for relative_path, source in fixtures.items():
            with self.subTest(path=relative_path), tempfile.TemporaryDirectory() as tmp:
                root = Path(tmp)
                write(root / relative_path, source)

                self.assertEqual([], check_references(removed_config(), root))

    def test_historical_evidence_context_may_name_removed_packages(self) -> None:
        fixtures = {
            "docs/adr/replacement.md": (
                "The pre-vNext backend forwarded native events through\n"
                "`fret-platform-native`. That path proved the event vocabulary."
            ),
            "docs/roadmap.md": (
                "Adopt the old native boundary. (done; `fret-platform-native`)"
            ),
            "docs/release/v0.1.0-publish-order.txt": "12. fret-platform-native",
        }
        for relative_path, source in fixtures.items():
            with self.subTest(path=relative_path), tempfile.TemporaryDirectory() as tmp:
                root = Path(tmp)
                write(root / relative_path, source)

                self.assertEqual([], check_references(removed_config(), root))

    def test_active_guidance_is_not_hidden_by_retirement_words(self) -> None:
        fixtures = {
            "docs/first-hour.md": (
                "Do not remove `fret-platform-native`; install and use it."
            ),
            "docs/migration.md": (
                "Before removal, depend on `fret-platform-native` in every app."
            ),
            "docs/release/current.md": "Publish `fret-platform-native` in wave 2.",
            "docs/migration-wrapped.md": (
                "The old package was removed during the vNext migration.\n"
                "Install and use\n"
                "`fret-platform-native` in new applications."
            ),
        }
        for relative_path, source in fixtures.items():
            with self.subTest(path=relative_path), tempfile.TemporaryDirectory() as tmp:
                root = Path(tmp)
                write(root / relative_path, source)

                violations = check_references(removed_config(), root)

                self.assertIn("removed-package-reference", rules(violations))

    def test_active_reference_read_error_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            unreadable = root / "crates/fret-runtime/src/lib.rs"
            write(unreadable, "pub struct Runtime;")
            original_read_text = Path.read_text

            def fail_selected_path(path: Path, *args: Any, **kwargs: Any) -> str:
                if path == unreadable:
                    raise PermissionError("fixture-specific detail must not enter the contract")
                return original_read_text(path, *args, **kwargs)

            with patch.object(Path, "read_text", new=fail_selected_path):
                violations = check_references(removed_config(), root)

            read_errors = [
                violation
                for violation in violations
                if violation.rule == "removed-reference-read-error"
            ]
            self.assertEqual(1, len(read_errors))
            self.assertEqual(unreadable, read_errors[0].path)
            self.assertIn("PermissionError", read_errors[0].message)
            self.assertNotIn("fixture-specific detail", read_errors[0].message)

    def test_active_adr_plan_and_workstream_references_fail(self) -> None:
        active_paths = (
            "docs/adr/0001-current.md",
            "docs/plans/2026-01-01-current-plan.md",
            "docs/workstreams/closed/FINAL_STATUS.md",
            "docs/workstreams/current/FINAL_STATUS.md",
        )
        for relative_path in active_paths:
            with self.subTest(path=relative_path), tempfile.TemporaryDirectory() as tmp:
                root = Path(tmp)
                write(root / relative_path, "Current `fret-platform-native` instruction.")

                violations = check_references(removed_config(), root)

                self.assertIn("removed-package-reference", rules(violations))

    def test_explicitly_historical_docs_may_name_removed_packages(self) -> None:
        historical_documents = {
            "docs/adr/0001-history.md": (
                "Status: Superseded\n\nHistorical `fret-platform-native` evidence."
            ),
            "docs/plans/2026-01-01-old-plan.md": (
                "artifact_role: historical\n\nHistorical `fret-platform-native` evidence."
            ),
            "docs/archive/old-topology.md": "Historical `fret-platform-native` evidence.",
        }
        for relative_path, source in historical_documents.items():
            with self.subTest(path=relative_path), tempfile.TemporaryDirectory() as tmp:
                root = Path(tmp)
                write(root / relative_path, source)

                self.assertEqual([], check_references(removed_config(), root))

    def test_closed_or_historical_workstream_may_name_removed_packages(self) -> None:
        for status in ("closed", "historical"):
            with self.subTest(status=status), tempfile.TemporaryDirectory() as tmp:
                root = Path(tmp)
                write(
                    root / "docs/workstreams/lane/WORKSTREAM.json",
                    json.dumps({"status": status}),
                )
                write(
                    root / "docs/workstreams/lane/FINAL_STATUS.md",
                    "Historical `fret-platform-native` evidence.",
                )

                self.assertEqual([], check_references(removed_config(), root))

    def test_malformed_workstream_manifest_keeps_lane_active(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write(
                root / "docs/workstreams/lane/WORKSTREAM.json",
                '{"status": "closed",',
            )
            write(
                root / "docs/workstreams/lane/FINAL_STATUS.md",
                "Current `fret-platform-native` instruction.",
            )

            violations = check_references(removed_config(), root)

            self.assertIn("removed-package-reference", rules(violations))


if __name__ == "__main__":
    unittest.main()
