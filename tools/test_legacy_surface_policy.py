#!/usr/bin/env python3

from __future__ import annotations

import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import _legacy_surface_policy as policy
import check_surface_policy as surface_policy


def write(path: Path, text: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8")


def run_git(root: Path, *args: str) -> str:
    result = subprocess.run(
        ["git", *args],
        cwd=root,
        check=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )
    return result.stdout.strip()


def initialize_repository(root: Path, packages: dict[str, str]) -> str:
    run_git(root, "init", "--quiet")
    run_git(root, "config", "user.name", "Fret Gate Tests")
    run_git(root, "config", "user.email", "fret-gate-tests@example.invalid")
    package_entries = "\n".join(
        f'[packages."{name}"]\npath = "{path}"\n'
        for name, path in packages.items()
    )
    write(root / "tools/vnext/package_disposition.toml", package_entries)
    write_rule_contract(root)
    run_git(root, "add", ".")
    run_git(root, "commit", "--quiet", "-m", "test: baseline")
    return run_git(root, "rev-parse", "HEAD")


def write_rule_contract(
    root: Path,
    entries: dict[str, str] | None = None,
    scanner_digest: str | None = None,
) -> None:
    rules = policy.legacy_rule_contract_entries() if entries is None else entries
    scanner = (
        policy.legacy_scanner_contract_digest()
        if scanner_digest is None
        else scanner_digest
    )
    rendered = "\n".join(f'"{name}" = "{digest}"' for name, digest in sorted(rules.items()))
    write(
        root / policy.LEGACY_RULE_CONTRACT_PATH,
        (
            "schema_version = 1\n\n"
            f'[scanner]\ndigest = "{scanner}"\n\n'
            f"[rules]\n{rendered}\n"
        ),
    )


class LegacySurfaceAggregateTests(unittest.TestCase):
    def test_required_roots_are_derived_without_a_snapshot_ledger(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write(
                root / "tools/vnext/package_disposition.toml",
                '[packages.demo]\npath = "crates/demo"\n',
            )

            self.assertEqual(
                {".", ".github", "crates/demo", "docs", "tools"},
                policy.required_roots_from_disposition(root),
            )

    def test_current_scan_aggregates_by_root_and_rule(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write(
                root / "tools/vnext/package_disposition.toml",
                '[packages.demo]\npath = "crates/demo"\n',
            )
            write(
                root / "crates/demo/src/lib.rs",
                "fn first(_: AppUi<'_, '_>) {}\nfn second(_: AppUi<'_, '_>) {}\n",
            )

            counts = policy.scan_surface_counts(root)

            observed = counts[("crates/demo", "authoring.app-ui")]
            self.assertEqual(2, observed.count)
            self.assertEqual(Path("crates/demo/src/lib.rs"), observed.path)

    def test_rust_comments_literals_and_cfg_test_items_do_not_create_debt(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write(
                root / "tools/vnext/package_disposition.toml",
                '[packages.demo]\npath = "crates/demo"\n',
            )
            write(
                root / "crates/demo/src/lib.rs",
                """
                // AppUi<'_, '_>
                const OLD_NAME: &str = "AppUi<'_, '_>";
                #[cfg(test)]
                mod tests {
                    fn legacy(_: AppUi<'_, '_>) {}
                }
                fn active(_: AppUi<'_, '_>) {}
                """,
            )

            counts = policy.scan_surface_counts(root)

            self.assertEqual(
                1,
                counts[("crates/demo", "authoring.app-ui")].count,
            )

    def test_scaffold_template_literals_remain_part_of_the_generated_surface(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write(
                root / "tools/vnext/package_disposition.toml",
                '[packages.fretboard]\npath = "crates/fretboard"\n',
            )
            write(
                root / "crates/fretboard/src/scaffold/templates.rs",
                'const TEMPLATE: &str = "fn render(_: AppUi<\'_, \'_>) {}";\n',
            )

            counts = policy.scan_surface_counts(root)

            self.assertEqual(
                1,
                counts[("crates/fretboard", "authoring.app-ui")].count,
            )

    def test_workstream_memory_is_never_active_surface_debt(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write(
                root / "tools/vnext/package_disposition.toml",
                '[packages.demo]\npath = "crates/demo"\n',
            )
            write(
                root / "docs/workstreams/manifestless/FINAL_STATUS.md",
                "Historical AppUi<'_, '_> and fret-app evidence.\n",
            )
            write(
                root / "docs/workstreams/active/WORKSTREAM.json",
                '{"status":"active"}\n',
            )
            write(
                root / "docs/workstreams/active/TODO.md",
                "Current AppUi<'_, '_> instruction.\n",
            )

            self.assertEqual({}, policy.scan_surface_counts(root))

    def test_explicitly_historical_public_documents_are_ignored(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write(
                root / "tools/vnext/package_disposition.toml",
                '[packages.demo]\npath = "crates/demo"\n',
            )
            write(
                root / "docs/adr/old.md",
                "Status: Superseded\n\nAppUi<'_, '_> was the old interface.\n",
            )
            write(
                root / "docs/archive/old.md",
                "AppUi<'_, '_> was the old interface.\n",
            )

            self.assertEqual({}, policy.scan_surface_counts(root))

    def test_same_root_relocation_with_stable_count_passes(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write(root / "crates/demo/src/old.rs", "fn old(_: AppUi<'_, '_>) {}\n")
            baseline = initialize_repository(root, {"demo": "crates/demo"})
            run_git(
                root,
                "mv",
                "crates/demo/src/old.rs",
                "crates/demo/src/new.rs",
            )

            self.assertEqual([], policy.compare_surface_counts(root, baseline))

    def test_unchanged_repository_does_not_enumerate_the_baseline_tree(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            baseline = initialize_repository(root, {"demo": "crates/demo"})

            original_run = subprocess.run

            def reject_baseline_enumeration(command: list[str], *args, **kwargs):
                if "ls-tree" in command:
                    raise AssertionError("baseline tree must not be enumerated")
                return original_run(command, *args, **kwargs)

            with mock.patch.object(
                policy.subprocess,
                "run",
                side_effect=reject_baseline_enumeration,
            ):
                self.assertEqual([], policy.compare_surface_counts(root, baseline))

    def test_same_root_growth_fails_with_aggregate_counts(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            source = root / "crates/demo/src/lib.rs"
            write(source, "fn first(_: AppUi<'_, '_>) {}\n")
            baseline = initialize_repository(root, {"demo": "crates/demo"})
            write(
                source,
                "fn first(_: AppUi<'_, '_>) {}\nfn second(_: AppUi<'_, '_>) {}\n",
            )

            violations = policy.compare_surface_counts(root, baseline)

            self.assertEqual(1, len(violations))
            self.assertEqual("legacy-surface-growth", violations[0].rule)
            self.assertIn("'crates/demo'", violations[0].message)
            self.assertIn("'authoring.app-ui'", violations[0].message)
            self.assertIn("grew from 1", violations[0].message)
            self.assertIn("to 2 (+1)", violations[0].message)

    def test_public_legacy_reexports_are_counted_as_surface_growth(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            baseline = initialize_repository(root, {"demo": "crates/demo"})
            write(
                root / "crates/demo/src/lib.rs",
                "pub use crate::view::AppUi;\npub use fret_runtime::Model;\n",
            )

            violations = policy.compare_surface_counts(root, baseline)

            self.assertEqual(
                {"authoring.app-ui", "state.model"},
                {
                    violation.message.split("legacy surface '", 1)[1].split("'", 1)[0]
                    for violation in violations
                },
            )

    def test_source_specific_legacy_syntax_is_counted(self) -> None:
        app_ui = {"authoring.app-ui"}
        model = {"state.model"}
        scenarios = (
            (
                "grouped re-export",
                Path("crates/demo/src/lib.rs"),
                "pub use crate::legacy::{\n    AppUi,\n    Model,\n};\n",
                app_ui | model,
            ),
            ("public alias", Path("lib.rs"), "pub type Model = EntityModel;\n", model),
            ("Rust turbofish", Path("lib.rs"), "let _ = Model::<T>::new();\n", model),
            (
                "qualified Rust path",
                Path("lib.rs"),
                "type RuntimeModel<T> = fret_runtime::Model::<T>;\n",
                model,
            ),
            ("backticked documentation", Path("api.md"), "`AppUi<'_, '_>`\n", app_ui),
            (
                "line-start documentation",
                Path("api.md"),
                "AppUi<'_, '_> is the old context.\n",
                app_ui,
            ),
            (
                "qualified documentation path",
                Path("api.md"),
                "`fret_runtime::Model::<T>`\n",
                model,
            ),
        )
        for label, relative, source, expected in scenarios:
            with self.subTest(label=label):
                counts: dict[tuple[str, str], policy.SurfaceCount] = {}
                policy._merge_text_counts(
                    counts,
                    root_name="crates/demo",
                    relative=relative,
                    text=source,
                )
                self.assertEqual(
                    expected,
                    {rule_name for _, rule_name in counts},
                )

    def test_unrelated_bare_model_and_app_ui_names_are_not_legacy_debt(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            baseline = initialize_repository(root, {"demo": "crates/demo"})
            write(
                root / "crates/demo/src/lib.rs",
                "pub struct Model<T>(T);\npub struct AppUi<T>(T);\n"
                "pub struct Domain<T> { model: Model<T> }\n",
            )
            write(
                root / "docs/domain.md",
                "The domain uses Model<T> and AppUi<T> as local vocabulary.\n"
                "Domain type: Model<T>\n"
                "(Model<T>)\n",
            )

            self.assertEqual([], policy.compare_surface_counts(root, baseline))

    def test_existing_rule_contract_cannot_be_removed_with_the_scanner_rule(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            baseline = initialize_repository(root, {"demo": "crates/demo"})
            retained_rules = tuple(
                rule for rule in policy.RULES if rule.name != "authoring.app-ui"
            )
            retained_hints = {
                name: hints
                for name, hints in policy.RULE_HINTS.items()
                if name != "authoring.app-ui"
            }
            with mock.patch.object(policy, "RULES", retained_rules), mock.patch.object(
                policy,
                "RULE_HINTS",
                retained_hints,
            ):
                write_rule_contract(root)
                violations = policy.compare_surface_counts(root, baseline)

            self.assertEqual(1, len(violations))
            self.assertEqual(
                "legacy-surface-rule-contract-regressed",
                violations[0].rule,
            )
            self.assertIn("authoring.app-ui", violations[0].message)

    def test_existing_scanner_contract_cannot_relax_exclusions_or_masking(self) -> None:
        scenarios = (
            (
                "excluded paths",
                "EXCLUDED_PATH_PREFIXES",
                (("docs", "archive"), ("docs", "workstreams"), ("docs", "ignored")),
            ),
            ("Rust masking", "DEFAULT_RUST_MASKING", "none"),
        )
        for label, attribute, replacement in scenarios:
            with self.subTest(label=label), tempfile.TemporaryDirectory() as tmp:
                root = Path(tmp)
                baseline = initialize_repository(root, {"demo": "crates/demo"})
                with mock.patch.object(policy, attribute, replacement):
                    write_rule_contract(root)
                    violations = policy.compare_surface_counts(root, baseline)

                self.assertEqual(1, len(violations))
                self.assertEqual(
                    "legacy-surface-rule-contract-regressed",
                    violations[0].rule,
                )
                self.assertIn("scanner", violations[0].message)

    def test_existing_scanner_contract_binds_observed_scan_behavior(self) -> None:
        for function_name in (
            "_iter_worktree_files",
            "_source_for_scan",
            "_changed_worktree_paths",
            "_changed_surface_deltas",
        ):
            with self.subTest(function=function_name), tempfile.TemporaryDirectory() as tmp:
                root = Path(tmp)
                baseline = initialize_repository(root, {"demo": "crates/demo"})
                with mock.patch.object(policy, function_name):
                    write_rule_contract(root)
                    violations = policy.compare_surface_counts(root, baseline)

                self.assertEqual(1, len(violations))
                self.assertEqual(
                    "legacy-surface-rule-contract-regressed",
                    violations[0].rule,
                )
                self.assertIn("scanner", violations[0].message)

    def test_growth_diagnostic_points_to_the_changed_file(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write(root / "crates/demo/src/a.rs", "fn old(_: AppUi<'_, '_>) {}\n")
            baseline = initialize_repository(root, {"demo": "crates/demo"})
            added = root / "crates/demo/src/z.rs"
            write(added, "fn added(_: AppUi<'_, '_>) {}\n")

            violations = policy.compare_surface_counts(root, baseline)

            self.assertEqual(1, len(violations))
            self.assertEqual(added, violations[0].path)

    def test_reduction_passes_without_rewriting_a_checkpoint(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            source = root / "crates/demo/src/lib.rs"
            write(
                source,
                "fn first(_: AppUi<'_, '_>) {}\nfn second(_: AppUi<'_, '_>) {}\n",
            )
            baseline = initialize_repository(root, {"demo": "crates/demo"})
            write(source, "fn first(_: AppUi<'_, '_>) {}\n")

            self.assertEqual([], policy.compare_surface_counts(root, baseline))

    def test_cross_root_relocation_is_new_debt_for_the_destination(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            old = root / "crates/old/src/lib.rs"
            new = root / "crates/new/src/lib.rs"
            write(old, "fn old(_: AppUi<'_, '_>) {}\n")
            baseline = initialize_repository(
                root,
                {"old": "crates/old", "new": "crates/new"},
            )
            old.unlink()
            write(new, "fn new(_: AppUi<'_, '_>) {}\n")

            violations = policy.compare_surface_counts(root, baseline)

            self.assertEqual(1, len(violations))
            self.assertIn("'crates/new'", violations[0].message)

    def test_invalid_comparison_ref_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            initialize_repository(root, {"demo": "crates/demo"})

            with self.assertRaisesRegex(ValueError, "does not resolve"):
                policy.compare_surface_counts(root, "missing-ref")


class SurfacePolicyIntegrationTests(unittest.TestCase):
    def test_gate_requires_a_comparison_ref(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)

            violations = surface_policy.check_surface_policy(root, compare_ref=None)

            self.assertEqual(
                {"legacy-surface-compare-ref-required"},
                {violation.rule for violation in violations},
            )

    def test_gate_passes_an_unchanged_repository(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            baseline = initialize_repository(root, {"demo": "crates/demo"})

            self.assertEqual(
                [],
                surface_policy.check_surface_policy(root, compare_ref=baseline),
            )

    def test_gate_converts_invalid_git_state_to_a_closed_failure(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)

            violations = surface_policy.check_surface_policy(
                root,
                compare_ref="missing-ref",
            )

            self.assertEqual(1, len(violations))
            self.assertEqual("legacy-surface-scan-failed", violations[0].rule)


if __name__ == "__main__":
    unittest.main()
