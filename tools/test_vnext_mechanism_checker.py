#!/usr/bin/env python3

from __future__ import annotations

import hashlib
import io
import json
import subprocess
import tempfile
import textwrap
import tomllib
import unittest
from contextlib import redirect_stdout
from copy import deepcopy
from pathlib import Path
from typing import Any
from unittest import mock

from vnext_mechanism_baseline import checker as CHECKER
from vnext_mechanism_baseline import manifest_contract as CONTRACT
from vnext_mechanism_baseline import rust_tests as RUST_TESTS
from vnext_mechanism_baseline import snapshots as SNAPSHOTS


def canonical_json_digest(value: Any) -> str:
    encoded = json.dumps(
        value,
        ensure_ascii=False,
        sort_keys=True,
        separators=(",", ":"),
    ).encode("utf-8")
    return hashlib.sha256(encoded).hexdigest()


def fixture_metadata_digest(fixture: dict[str, Any], case_field: str) -> str:
    return canonical_json_digest(
        {key: value for key, value in fixture.items() if key != case_field}
    )


def write(path: Path, text: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8")


TEST_SOURCE = textwrap.dedent(
    """
    #[test]
    fn identity_is_stable() {
        assert_eq!(1 + 1, 2);
    }

    #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test)]
    #[test]
    fn stale_id_fails_closed() {
        assert!(true);
    }

    fn helper_is_not_a_test() {}
    """
)


def source_oracles(source: str) -> dict[str, list[str]]:
    return {
        contract.name: list(contract.oracle_fingerprints)
        for contract in RUST_TESTS.parse_rust_test_contracts(source)
    }


def valid_manifest(fixture: dict[str, Any], source: str = TEST_SOURCE) -> dict[str, Any]:
    test_names = ["identity_is_stable", "stale_id_fails_closed"]
    return {
        "schema_version": 2,
        "kind": "fret-vnext-mechanism-baseline",
        "baseline_commit": "0" * 40,
        "contract_adr": "docs/adr/0338-vnext-crate-topology-and-host-boundaries.md",
        "json_fixtures": [
            {
                "id": "layout",
                "path": "fixtures/layout.json",
                "case_field": "cases",
                "case_count": 2,
                "case_digests": [
                    {
                        "id": case["id"],
                        "sha256": canonical_json_digest(case),
                    }
                    for case in fixture["cases"]
                ],
                "case_ids_sha256": CONTRACT.test_names_digest(
                    case["id"] for case in fixture["cases"]
                ),
                "metadata_sha256": fixture_metadata_digest(fixture, "cases"),
                "normalized_sha256": canonical_json_digest(fixture),
            }
        ],
        "rust_test_domains": [
            {
                "id": "retained-ui",
                "paths": ["src/tests.rs"],
                "cargo_packages": ["fret-ui"],
                "host_inventory_exclusions": [],
                "minimum_test_count": 2,
                "required_tests": test_names,
                "test_names": test_names,
                "test_names_sha256": CONTRACT.test_names_digest(test_names),
            }
        ],
        "rust_test_oracles": {"retained-ui": source_oracles(source)},
        "thresholds": [
            {
                "id": "layout-max",
                "direction": "max",
                "value": 10,
                "unit": "microseconds",
                "source_kind": "json-pointer",
                "path": "perf.json",
                "selector": "/thresholds/max_layout_us",
            },
            {
                "id": "repair-scan-max",
                "direction": "max",
                "value": 0,
                "unit": "nodes",
                "source_kind": "rust-const",
                "path": "src/retained_pressure.rs",
                "selector": "REPAIR_SCAN_MAX",
            },
        ],
    }


def seed_valid_root(root: Path) -> dict[str, Any]:
    fixture = {
        "schema_version": 1,
        "cases": [
            {"id": "basic", "expected": {"width": 10}},
            {"id": "nested", "expected": {"width": 20}},
        ],
    }
    write(root / "fixtures/layout.json", json.dumps(fixture, indent=2))
    write(root / "src/tests.rs", TEST_SOURCE)
    write(
        root / "perf.json",
        json.dumps({"thresholds": {"max_layout_us": 10}}),
    )
    write(
        root / "src/retained_pressure.rs",
        "pub const REPAIR_SCAN_MAX: u64 = 0;\n",
    )
    write(
        root / "docs/adr/0338-vnext-crate-topology-and-host-boundaries.md",
        "# ADR 0338\n\nStatus: Accepted (vNext contract freeze)\n",
    )
    return valid_manifest(fixture)


class MechanismBaselineTests(unittest.TestCase):
    def check(
        self,
        root: Path,
        manifest: dict[str, Any],
        previous: dict[str, Any] | None = None,
    ) -> list[Any]:
        return CHECKER.check_baseline(
            manifest,
            root=root,
            previous_manifest=previous,
            required_ids=CHECKER.RequiredIds(
                fixtures=frozenset({"layout"}),
                domains=frozenset({"retained-ui"}),
                thresholds=frozenset({"layout-max", "repair-scan-max"}),
            ),
        )

    def test_valid_baseline_passes_and_json_formatting_is_ignored(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            manifest = seed_valid_root(root)
            fixture_path = root / "fixtures/layout.json"
            fixture = json.loads(fixture_path.read_text(encoding="utf-8"))
            fixture_path.write_text(
                json.dumps(fixture, separators=(",", ":")),
                encoding="utf-8",
            )

            self.assertEqual([], self.check(root, manifest))

    def test_fixture_behavior_change_is_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            manifest = seed_valid_root(root)
            fixture_path = root / "fixtures/layout.json"
            fixture = json.loads(fixture_path.read_text(encoding="utf-8"))
            fixture["cases"][0]["expected"]["width"] = 11
            fixture_path.write_text(json.dumps(fixture), encoding="utf-8")

            rules = {violation.rule for violation in self.check(root, manifest)}

            self.assertIn("fixture-case-content-drift", rules)

    def test_fixture_case_removal_is_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            manifest = seed_valid_root(root)
            fixture_path = root / "fixtures/layout.json"
            fixture = json.loads(fixture_path.read_text(encoding="utf-8"))
            fixture["cases"].pop()
            fixture_path.write_text(json.dumps(fixture), encoding="utf-8")

            rules = {violation.rule for violation in self.check(root, manifest)}

            self.assertIn("fixture-case-missing", rules)
            self.assertIn("fixture-case-count-drift", rules)

    def test_fixture_case_deletion_with_manifest_refresh_requires_adr(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            previous = seed_valid_root(root)
            current = deepcopy(previous)
            fixture_path = root / "fixtures/layout.json"
            fixture = json.loads(fixture_path.read_text(encoding="utf-8"))
            fixture["cases"].pop()
            fixture_path.write_text(json.dumps(fixture), encoding="utf-8")

            fixture_entry = current["json_fixtures"][0]
            fixture_entry["case_count"] = 1
            fixture_entry["case_digests"].pop()
            fixture_entry["case_ids_sha256"] = CONTRACT.test_names_digest(
                case["id"] for case in fixture["cases"]
            )
            fixture_entry["normalized_sha256"] = canonical_json_digest(fixture)

            rules = {
                violation.rule
                for violation in self.check(root, current, previous)
            }

            self.assertIn("unauthorized-baseline-relaxation", rules)

    def test_fixture_rebaseline_requires_a_behavior_change_adr(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            previous = seed_valid_root(root)
            current = deepcopy(previous)
            fixture_path = root / "fixtures/layout.json"
            fixture = json.loads(fixture_path.read_text(encoding="utf-8"))
            fixture["cases"][0]["expected"]["width"] = 11
            fixture_path.write_text(json.dumps(fixture), encoding="utf-8")
            fixture_entry = current["json_fixtures"][0]
            fixture_entry["case_digests"][0]["sha256"] = canonical_json_digest(
                fixture["cases"][0]
            )
            fixture_entry["normalized_sha256"] = canonical_json_digest(fixture)

            rules = {
                violation.rule
                for violation in self.check(root, current, previous)
            }

            self.assertIn("unauthorized-baseline-relaxation", rules)

    def test_fixture_case_addition_needs_manifest_refresh_but_no_adr(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            previous = seed_valid_root(root)
            current = deepcopy(previous)
            fixture_path = root / "fixtures/layout.json"
            fixture = json.loads(fixture_path.read_text(encoding="utf-8"))
            added = {"id": "wide", "expected": {"width": 30}}
            fixture["cases"].append(added)
            fixture_path.write_text(json.dumps(fixture), encoding="utf-8")

            fixture_entry = current["json_fixtures"][0]
            fixture_entry["case_count"] = 3
            fixture_entry["case_digests"].append(
                {"id": added["id"], "sha256": canonical_json_digest(added)}
            )
            fixture_entry["case_ids_sha256"] = CONTRACT.test_names_digest(
                case["id"] for case in fixture["cases"]
            )
            fixture_entry["normalized_sha256"] = canonical_json_digest(fixture)

            self.assertEqual([], self.check(root, current, previous))

    def test_untracked_fixture_case_addition_is_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            manifest = seed_valid_root(root)
            fixture_path = root / "fixtures/layout.json"
            fixture = json.loads(fixture_path.read_text(encoding="utf-8"))
            fixture["cases"].append({"id": "wide", "expected": {"width": 30}})
            fixture_path.write_text(json.dumps(fixture), encoding="utf-8")

            rules = {violation.rule for violation in self.check(root, manifest)}

            self.assertIn("fixture-case-untracked", rules)

    def test_fixture_case_rename_with_manifest_refresh_requires_adr(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            previous = seed_valid_root(root)
            current = deepcopy(previous)
            fixture_path = root / "fixtures/layout.json"
            fixture = json.loads(fixture_path.read_text(encoding="utf-8"))
            fixture["cases"][0]["id"] = "basic-renamed"
            fixture_path.write_text(json.dumps(fixture), encoding="utf-8")

            fixture_entry = current["json_fixtures"][0]
            fixture_entry["case_digests"][0] = {
                "id": "basic-renamed",
                "sha256": canonical_json_digest(fixture["cases"][0]),
            }
            fixture_entry["case_ids_sha256"] = CONTRACT.test_names_digest(
                case["id"] for case in fixture["cases"]
            )
            fixture_entry["normalized_sha256"] = canonical_json_digest(fixture)

            rules = {
                violation.rule
                for violation in self.check(root, current, previous)
            }

            self.assertIn("unauthorized-baseline-relaxation", rules)

    def test_required_test_deletion_is_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            manifest = seed_valid_root(root)
            write(
                root / "src/tests.rs",
                "#[test]\nfn identity_is_stable() {}\n",
            )

            rules = {violation.rule for violation in self.check(root, manifest)}

            self.assertIn("test-name-missing", rules)
            self.assertIn("test-count-below-minimum", rules)
            self.assertIn("test-name-set-drift", rules)

    def test_test_set_rebaseline_requires_a_behavior_change_adr(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            previous = seed_valid_root(root)
            current = deepcopy(previous)
            write(root / "src/tests.rs", "#[test]\nfn identity_is_stable() {}\n")
            domain = current["rust_test_domains"][0]
            domain["minimum_test_count"] = 1
            domain["required_tests"] = ["identity_is_stable"]
            domain["test_names"] = ["identity_is_stable"]
            domain["test_names_sha256"] = CONTRACT.test_names_digest(
                ["identity_is_stable"]
            )

            rules = {
                violation.rule
                for violation in self.check(root, current, previous)
            }

            self.assertIn("unauthorized-baseline-relaxation", rules)

    def test_test_addition_needs_manifest_refresh_but_no_adr(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            previous = seed_valid_root(root)
            current = deepcopy(previous)
            source = TEST_SOURCE + textwrap.dedent(
                """

                #[test]
                fn added_coverage() {
                    assert!(true);
                }
                """
            )
            write(root / "src/tests.rs", source)
            domain = current["rust_test_domains"][0]
            domain["test_names"] = [
                "added_coverage",
                "identity_is_stable",
                "stale_id_fails_closed",
            ]
            domain["test_names_sha256"] = CONTRACT.test_names_digest(
                domain["test_names"]
            )
            current["rust_test_oracles"]["retained-ui"] = source_oracles(source)

            self.assertEqual([], self.check(root, current, previous))

    def test_untracked_test_addition_is_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            manifest = seed_valid_root(root)
            with (root / "src/tests.rs").open("a", encoding="utf-8") as handle:
                handle.write("\n#[test]\nfn added_coverage() {}\n")

            rules = {violation.rule for violation in self.check(root, manifest)}

            self.assertIn("test-name-untracked", rules)

    def test_test_rename_with_manifest_refresh_requires_adr(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            previous = seed_valid_root(root)
            current = deepcopy(previous)
            write(
                root / "src/tests.rs",
                textwrap.dedent(
                    """
                    #[test]
                    fn identity_is_stable_renamed() {}

                    #[test]
                    fn stale_id_fails_closed() {}
                    """
                ),
            )
            domain = current["rust_test_domains"][0]
            domain["required_tests"] = ["stale_id_fails_closed"]
            domain["test_names"] = [
                "identity_is_stable_renamed",
                "stale_id_fails_closed",
            ]
            domain["test_names_sha256"] = CONTRACT.test_names_digest(
                domain["test_names"]
            )

            rules = {
                violation.rule
                for violation in self.check(root, current, previous)
            }

            self.assertIn("unauthorized-baseline-relaxation", rules)

    def test_new_fixture_and_test_domains_need_no_adr(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            previous = seed_valid_root(root)
            current = deepcopy(previous)
            fixture = {"schema_version": 1, "cases": [{"id": "new", "ok": True}]}
            write(root / "fixtures/new.json", json.dumps(fixture))
            current["json_fixtures"].append(
                {
                    "id": "new-fixture-domain",
                    "path": "fixtures/new.json",
                    "case_field": "cases",
                    "case_count": 1,
                    "case_digests": [
                        {
                            "id": "new",
                            "sha256": canonical_json_digest(fixture["cases"][0]),
                        }
                    ],
                    "case_ids_sha256": CONTRACT.test_names_digest(["new"]),
                    "metadata_sha256": fixture_metadata_digest(fixture, "cases"),
                    "normalized_sha256": canonical_json_digest(fixture),
                }
            )
            new_source = "#[test]\nfn new_domain_test() { assert!(true); }\n"
            write(root / "src/new_tests.rs", new_source)
            current["rust_test_domains"].append(
                {
                    "id": "new-test-domain",
                    "paths": ["src/new_tests.rs"],
                    "cargo_packages": ["new-test-package"],
                    "host_inventory_exclusions": [],
                    "minimum_test_count": 1,
                    "required_tests": ["new_domain_test"],
                    "test_names": ["new_domain_test"],
                    "test_names_sha256": CONTRACT.test_names_digest(
                        ["new_domain_test"]
                    ),
                }
            )
            current["rust_test_oracles"]["new-test-domain"] = source_oracles(
                new_source
            )

            self.assertEqual([], self.check(root, current, previous))

    def test_cfg_test_helper_is_not_counted_as_a_test(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write(
                root / "src/tests.rs",
                textwrap.dedent(
                    """
                    #[cfg(test)]
                    fn helper_is_not_a_test() {}

                    #[test]
                    fn real_test() {}
                    """
                ),
            )

            names, missing = RUST_TESTS.discover_rust_tests(root, ["src/tests.rs"])

            self.assertEqual([], missing)
            self.assertEqual(["real_test"], names)

    def test_checker_owned_required_ids_reject_an_omitted_domain(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            manifest = seed_valid_root(root)
            manifest["rust_test_domains"] = []

            rules = {violation.rule for violation in self.check(root, manifest)}

            self.assertIn("required-domain-missing", rules)

    def test_checker_owned_required_ids_reject_omitted_fixture_and_thresholds(
        self,
    ) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for key, rule in (
                ("json_fixtures", "required-fixture-missing"),
                ("thresholds", "required-threshold-missing"),
            ):
                with self.subTest(key=key):
                    manifest = seed_valid_root(root)
                    manifest[key] = []

                    rules = {
                        violation.rule for violation in self.check(root, manifest)
                    }

                    self.assertIn(rule, rules)

    def test_clearing_a_tracked_test_body_is_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            manifest = seed_valid_root(root)
            write(
                root / "src/tests.rs",
                textwrap.dedent(
                    """
                    #[test]
                    fn identity_is_stable() {}

                    #[test]
                    fn stale_id_fails_closed() {}
                    """
                ),
            )

            rules = {violation.rule for violation in self.check(root, manifest)}

            self.assertIn("test-oracle-empty", rules)

    def test_tracked_test_must_exist_in_the_nextest_inventory(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            manifest = seed_valid_root(root)
            manifest["rust_test_domains"][0]["cargo_packages"] = ["fret-ui"]
            inventory = {"fret-ui": {"tests::identity_is_stable"}}

            violations = CHECKER.check_baseline(
                manifest,
                root=root,
                compiled_inventory=inventory,
            )
            rules = {violation.rule for violation in violations}

            self.assertIn("compiled-test-missing", rules)

    def test_rust_tokenizer_ignores_comments_and_literals_and_keeps_multiline_attrs(
        self,
    ) -> None:
        source = textwrap.dedent(
            r'''
            /* nested /* #[test] fn fake() {} */ comment */
            const TEXT: &str = r#"#[test] fn also_fake() {}"#;

            #[cfg_attr(
                target_arch = "wasm32",
                wasm_bindgen_test
            )]
            #[test]
            async fn real_test() {
                assert_eq!(TEXT.len() > 0, true);
            }
            '''
        )

        contracts = RUST_TESTS.parse_rust_test_contracts(source)

        self.assertEqual(["real_test"], [contract.name for contract in contracts])
        self.assertTrue(contracts[0].oracle_fingerprints)

    def test_file_and_module_cfg_attributes_bind_host_inventory_exclusions(self) -> None:
        source = textwrap.dedent(
            """
            #![cfg(unix)]

            #[cfg(target_arch = "wasm32")]
            mod browser {
                #[test]
                fn browser_only() {
                    assert!(true);
                }
            }
            """
        )

        contracts = RUST_TESTS.parse_rust_test_contracts(source)

        self.assertEqual(["browser_only"], [contract.name for contract in contracts])
        cfg_count = sum(
            1
            for attribute in contracts[0].attributes
            if RUST_TESTS._attribute_is_cfg(attribute)
        )
        self.assertEqual(2, cfg_count)

    def test_changing_an_existing_assertion_requires_a_behavior_change_adr(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            previous = seed_valid_root(root)
            current = deepcopy(previous)
            source = TEST_SOURCE.replace("assert_eq!(1 + 1, 2)", "assert_eq!(2 + 2, 4)")
            write(root / "src/tests.rs", source)
            current["rust_test_oracles"]["retained-ui"] = source_oracles(source)

            rules = {
                violation.rule
                for violation in self.check(root, current, previous)
            }

            self.assertIn("unauthorized-baseline-relaxation", rules)

    def test_adding_an_assertion_strengthens_the_oracle_without_an_adr(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            previous = seed_valid_root(root)
            current = deepcopy(previous)
            source = TEST_SOURCE.replace(
                "assert_eq!(1 + 1, 2);",
                "assert_eq!(1 + 1, 2);\n    assert!(2 > 1);",
            )
            write(root / "src/tests.rs", source)
            current["rust_test_oracles"]["retained-ui"] = source_oracles(source)

            self.assertEqual([], self.check(root, current, previous))

    def test_nextest_inventory_uses_structured_all_features_output(self) -> None:
        payload = {
            "rust-suites": {
                "fret-ui": {
                    "package-name": "fret-ui",
                    "status": "listed",
                    "testcases": {
                        "tree::tests::identity_is_stable": {
                            "ignored": False,
                        }
                    },
                }
            }
        }
        completed = subprocess.CompletedProcess(
            args=["cargo", "nextest", "list"],
            returncode=0,
            stdout=json.dumps(payload),
            stderr="",
        )
        with mock.patch.object(
            RUST_TESTS.subprocess, "run", return_value=completed
        ) as run:
            inventory = RUST_TESTS.nextest_inventory(Path("/repo"), ["fret-ui"])

        self.assertEqual(
            {"fret-ui": {"tree::tests::identity_is_stable"}}, inventory
        )
        argv = run.call_args.args[0]
        self.assertIn("--all-features", argv)
        self.assertIn("--message-format", argv)

    def test_nextest_inventory_fails_closed_on_malformed_json(self) -> None:
        completed = subprocess.CompletedProcess(
            args=["cargo", "nextest", "list"],
            returncode=0,
            stdout="not-json",
            stderr="",
        )
        with mock.patch.object(
            RUST_TESTS.subprocess, "run", return_value=completed
        ):
            with self.assertRaisesRegex(RuntimeError, "invalid JSON"):
                RUST_TESTS.nextest_inventory(Path("/repo"), ["fret-ui"])

    def test_threshold_source_loosening_is_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            manifest = seed_valid_root(root)
            write(
                root / "perf.json",
                json.dumps({"thresholds": {"max_layout_us": 11}}),
            )

            rules = {violation.rule for violation in self.check(root, manifest)}

            self.assertIn("threshold-source-drift", rules)

    def test_policy_threshold_without_numeric_source_is_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            manifest = seed_valid_root(root)
            threshold = manifest["thresholds"][1]
            threshold["source_kind"] = "policy"
            threshold.pop("selector")

            rules = {violation.rule for violation in self.check(root, manifest)}

            self.assertIn("schema-threshold-source-kind", rules)

    def test_rust_constant_threshold_source_drift_is_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            manifest = seed_valid_root(root)
            write(
                root / "src/retained_pressure.rs",
                "pub const REPAIR_SCAN_MAX: u64 = 1;\n",
            )

            rules = {violation.rule for violation in self.check(root, manifest)}

            self.assertIn("threshold-source-drift", rules)

    def test_manifest_relaxation_requires_an_accepted_behavior_change_adr(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            previous = seed_valid_root(root)
            current = deepcopy(previous)
            current["thresholds"][0]["value"] = 11
            write(
                root / "perf.json",
                json.dumps({"thresholds": {"max_layout_us": 11}}),
            )

            rules = {
                violation.rule
                for violation in self.check(root, current, previous)
            }

            self.assertIn("unauthorized-baseline-relaxation", rules)

    def test_non_accepted_or_unbound_adr_cannot_authorize_relaxation(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            previous = seed_valid_root(root)
            current = deepcopy(previous)
            current["thresholds"][0]["value"] = 11
            write(
                root / "perf.json",
                json.dumps({"thresholds": {"max_layout_us": 11}}),
            )
            write(
                root / "docs/adr/0999-layout-relaxation.md",
                "# ADR 0999: Layout relaxation\n\nStatus: Proposed\n",
            )
            current["change_control"] = CONTRACT.build_change_control(
                previous,
                current,
                "docs/adr/0999-layout-relaxation.md",
            )

            rules = {
                violation.rule
                for violation in self.check(root, current, previous)
            }

            self.assertIn("behavior-change-adr-not-accepted", rules)

    def test_accepted_but_unbound_adr_cannot_authorize_relaxation(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            previous = seed_valid_root(root)
            current = deepcopy(previous)
            current["thresholds"][0]["value"] = 11
            write(
                root / "perf.json",
                json.dumps({"thresholds": {"max_layout_us": 11}}),
            )
            adr_path = "docs/adr/0999-layout-relaxation.md"
            current["change_control"] = CONTRACT.build_change_control(
                previous,
                current,
                adr_path,
            )
            write(
                root / adr_path,
                "# ADR 0999: Unrelated decision\n\nStatus: Accepted\n",
            )

            rules = {
                violation.rule
                for violation in self.check(root, current, previous)
            }

            self.assertIn("behavior-change-adr-unbound", rules)

    def test_bound_accepted_behavior_change_adr_allows_intentional_relaxation(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            previous = seed_valid_root(root)
            current = deepcopy(previous)
            current["thresholds"][0]["value"] = 11
            write(
                root / "perf.json",
                json.dumps({"thresholds": {"max_layout_us": 11}}),
            )
            adr_path = "docs/adr/0999-layout-relaxation.md"
            current["change_control"] = CONTRACT.build_change_control(
                previous,
                current,
                adr_path,
            )
            before = current["change_control"]["from_contract_sha256"]
            after = current["change_control"]["to_contract_sha256"]
            write(
                root / adr_path,
                textwrap.dedent(
                    f"""
                    # ADR 0999: Intentional layout behavior change

                    Status: Accepted

                    Mechanism baseline transition: `{before}` -> `{after}`.
                    """
                ),
            )

            self.assertEqual([], self.check(root, current, previous))

    def test_strengthening_threshold_needs_no_behavior_change_adr(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            previous = seed_valid_root(root)
            current = deepcopy(previous)
            current["thresholds"][0]["value"] = 9
            write(
                root / "perf.json",
                json.dumps({"thresholds": {"max_layout_us": 9}}),
            )

            self.assertEqual([], self.check(root, current, previous))

    def test_invalid_compare_ref_fails_even_for_explicit_initial_baseline(self) -> None:
        manifest = {"schema_version": 1}
        output = io.StringIO()
        with (
            mock.patch.object(CHECKER, "load_manifest", return_value=manifest),
            mock.patch.object(
                CHECKER,
                "manifest_at_ref",
                side_effect=SNAPSHOTS.BaselineRefError("unknown revision 'missing'"),
            ),
            mock.patch.object(CHECKER, "check_baseline", return_value=[]),
            redirect_stdout(output),
        ):
            result = CHECKER.main(
                ["--compare-ref", "missing", "--initial-baseline"]
            )

        self.assertEqual(1, result)
        self.assertIn("cannot load comparison baseline", output.getvalue())

    def test_initial_baseline_requires_a_comparison_ref(self) -> None:
        manifest = {"schema_version": 1}
        output = io.StringIO()
        with (
            mock.patch.object(CHECKER, "load_manifest", return_value=manifest),
            mock.patch.object(CHECKER, "check_baseline", return_value=[]),
            redirect_stdout(output),
        ):
            result = CHECKER.main(["--initial-baseline"])

        self.assertEqual(1, result)
        self.assertIn("requires --compare-ref", output.getvalue())

    def test_manifest_argument_requires_a_canonical_repo_relative_posix_path(
        self,
    ) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            manifest = root / "tools/vnext/mechanism_baseline.toml"
            write(manifest, "schema_version = 2\n")
            aliases = (
                str(manifest),
                "./tools/vnext/mechanism_baseline.toml",
                "tools//vnext/mechanism_baseline.toml",
                "tools/vnext/../vnext/mechanism_baseline.toml",
                r"tools\vnext\mechanism_baseline.toml",
                "C:/outside/mechanism_baseline.toml",
                "tools/vnext/mechanism_baseline.toml/",
            )

            for alias in aliases:
                with self.subTest(alias=alias):
                    output = io.StringIO()
                    with (
                        mock.patch.object(CHECKER, "_repo_root", return_value=root),
                        redirect_stdout(output),
                    ):
                        result = CHECKER.main(["--manifest", alias])

                    self.assertEqual(1, result)
                    self.assertIn(
                        "canonical repo-relative POSIX path", output.getvalue()
                    )

    def test_manifest_argument_rejects_symlink_outside_repo_root(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            parent = Path(tmp)
            root = parent / "repository"
            root.mkdir()
            outside = parent / "outside"
            outside.mkdir()
            write(outside / "mechanism_baseline.toml", "schema_version = 2\n")
            tools_directory = root / "tools"
            tools_directory.mkdir()
            linked_directory = tools_directory / "vnext"
            try:
                linked_directory.symlink_to(outside, target_is_directory=True)
            except OSError as error:
                self.skipTest(f"cannot create directory symlink: {error}")
            output = io.StringIO()

            with (
                mock.patch.object(CHECKER, "_repo_root", return_value=root),
                redirect_stdout(output),
            ):
                result = CHECKER.main(
                    ["--manifest", "tools/vnext/mechanism_baseline.toml"]
                )

            self.assertEqual(1, result)
            self.assertIn("must resolve within repository root", output.getvalue())

    def test_compiled_inventory_reuses_the_first_static_baseline_scan(self) -> None:
        manifest = {"rust_test_domains": [{"cargo_packages": ["fret-ui"]}]}
        output = io.StringIO()
        with (
            mock.patch.object(CHECKER, "load_manifest", return_value=manifest),
            mock.patch.object(CHECKER, "check_baseline", return_value=[]) as baseline,
            mock.patch.object(
                CHECKER, "_check_baseline_lineage", return_value=([], None)
            ),
            mock.patch.object(
                CHECKER, "nextest_inventory", return_value={"fret-ui": set()}
            ),
            mock.patch.object(CHECKER, "_check_compiled_inventory", return_value=[]) as inventory,
            redirect_stdout(output),
        ):
            result = CHECKER.main(["--verify-compiled-inventory"])

        self.assertEqual(0, result)
        self.assertEqual(1, baseline.call_count)
        inventory.assert_called_once()

    def test_manifest_reader_distinguishes_invalid_ref_from_initial_absence(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            subprocess.run(["git", "init", "-q"], cwd=root, check=True)
            write(root / "README.md", "baseline\n")
            write(root / "tools/existing.toml", "schema_version = 2\n")
            subprocess.run(["git", "add", "."], cwd=root, check=True)
            subprocess.run(
                [
                    "git",
                    "-c",
                    "user.name=Baseline Test",
                    "-c",
                    "user.email=baseline@example.invalid",
                    "commit",
                    "-qm",
                    "seed",
                ],
                cwd=root,
                check=True,
            )

            with self.assertRaises(SNAPSHOTS.BaselineRefError):
                SNAPSHOTS.manifest_at_ref(root, "tools/missing.toml", "no-such-ref")
            with self.assertRaises(SNAPSHOTS.ManifestAbsentAtRef):
                SNAPSHOTS.manifest_at_ref(root, "tools/missing.toml", "HEAD")
            self.assertEqual(
                {"schema_version": 2},
                SNAPSHOTS.manifest_at_ref(root, "tools/existing.toml", "HEAD"),
            )
            with self.assertRaisesRegex(
                SNAPSHOTS.BaselineRefError,
                "canonical repo-relative POSIX path",
            ) as context:
                SNAPSHOTS.manifest_at_ref(
                    root,
                    "tools/../tools/existing.toml",
                    "HEAD",
                )
            self.assertNotIsInstance(
                context.exception,
                SNAPSHOTS.ManifestAbsentAtRef,
            )

            real_run = subprocess.run

            def fail_tree_query(
                argv: list[str], **kwargs: Any
            ) -> subprocess.CompletedProcess[Any]:
                if argv[:2] == ["git", "ls-tree"]:
                    return subprocess.CompletedProcess(
                        argv,
                        2,
                        stdout=b"",
                        stderr=b"simulated tree query failure",
                    )
                return real_run(argv, **kwargs)

            with mock.patch.object(
                SNAPSHOTS.subprocess,
                "run",
                side_effect=fail_tree_query,
            ):
                with self.assertRaisesRegex(
                    SNAPSHOTS.BaselineRefError,
                    "simulated tree query failure",
                ) as context:
                    SNAPSHOTS.manifest_at_ref(
                        root,
                        "tools/existing.toml",
                        "HEAD",
                    )
            self.assertNotIsInstance(
                context.exception,
                SNAPSHOTS.ManifestAbsentAtRef,
            )

    def test_initial_baseline_rebuilds_facts_from_immutable_git_blobs(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            manifest = seed_valid_root(root)
            subprocess.run(["git", "init", "-q"], cwd=root, check=True)
            subprocess.run(["git", "add", "."], cwd=root, check=True)
            subprocess.run(
                [
                    "git",
                    "-c",
                    "user.name=Baseline Test",
                    "-c",
                    "user.email=baseline@example.invalid",
                    "commit",
                    "-qm",
                    "seed facts",
                ],
                cwd=root,
                check=True,
            )
            baseline = subprocess.run(
                ["git", "rev-parse", "HEAD"],
                cwd=root,
                check=True,
                capture_output=True,
                text=True,
            ).stdout.strip()
            manifest["baseline_commit"] = baseline

            current_fixture = {
                "schema_version": 1,
                "cases": [
                    {"id": "basic", "expected": {"width": 99}},
                    {"id": "nested", "expected": {"width": 20}},
                ],
            }
            write(
                root / "fixtures/layout.json",
                json.dumps(current_fixture, indent=2),
            )
            fixture_entry = manifest["json_fixtures"][0]
            fixture_entry["case_digests"] = [
                {
                    "id": case["id"],
                    "sha256": canonical_json_digest(case),
                }
                for case in current_fixture["cases"]
            ]
            fixture_entry["metadata_sha256"] = fixture_metadata_digest(
                current_fixture, "cases"
            )
            fixture_entry["normalized_sha256"] = canonical_json_digest(
                current_fixture
            )
            current_source = TEST_SOURCE.replace(
                "assert_eq!(1 + 1, 2)", "assert_eq!(2 + 2, 4)"
            )
            write(root / "src/tests.rs", current_source)
            manifest["rust_test_oracles"]["retained-ui"] = source_oracles(
                current_source
            )
            write(
                root / "perf.json",
                json.dumps({"thresholds": {"max_layout_us": 11}}),
            )
            manifest["thresholds"][0]["value"] = 11

            self.assertEqual([], self.check(root, manifest))
            rules = {
                violation.rule
                for violation in CHECKER._check_initial_baseline_snapshot(
                    manifest,
                    root=root,
                    baseline_commit=baseline,
                )
            }

            self.assertIn("baseline-fixture-case-content-drift", rules)
            self.assertIn("baseline-test-oracle-missing", rules)
            self.assertIn("baseline-threshold-source-drift", rules)

    def test_initial_baseline_lineage_requires_comparison_before_snapshot(
        self,
    ) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            manifest = seed_valid_root(root)
            subprocess.run(["git", "init", "-q"], cwd=root, check=True)
            subprocess.run(["git", "add", "."], cwd=root, check=True)
            subprocess.run(
                [
                    "git",
                    "-c",
                    "user.name=Baseline Test",
                    "-c",
                    "user.email=baseline@example.invalid",
                    "commit",
                    "-qm",
                    "comparison",
                ],
                cwd=root,
                check=True,
            )
            comparison = subprocess.run(
                ["git", "rev-parse", "HEAD"],
                cwd=root,
                check=True,
                capture_output=True,
                text=True,
            ).stdout.strip()
            write(root / "later.txt", "baseline\n")
            subprocess.run(["git", "add", "later.txt"], cwd=root, check=True)
            subprocess.run(
                [
                    "git",
                    "-c",
                    "user.name=Baseline Test",
                    "-c",
                    "user.email=baseline@example.invalid",
                    "commit",
                    "-qm",
                    "baseline snapshot",
                ],
                cwd=root,
                check=True,
            )
            baseline = subprocess.run(
                ["git", "rev-parse", "HEAD"],
                cwd=root,
                check=True,
                capture_output=True,
                text=True,
            ).stdout.strip()
            manifest["baseline_commit"] = baseline

            violations, resolved = CHECKER._check_baseline_lineage(
                manifest,
                root=root,
                compare_ref=comparison,
                initial_baseline=True,
            )

            self.assertEqual([], violations)
            self.assertEqual(baseline, resolved)

    def test_semantically_invalid_comparison_manifest_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            current = seed_valid_root(root)
            previous = deepcopy(current)
            previous["rust_test_domains"][0].pop("test_names")

            rules = {
                violation.rule
                for violation in self.check(root, current, previous)
            }

            self.assertIn("comparison-schema-invalid", rules)

    def test_missing_ref_manifest_fails_without_initial_baseline_opt_in(self) -> None:
        manifest = {"schema_version": 1}
        output = io.StringIO()
        with (
            mock.patch.object(CHECKER, "load_manifest", return_value=manifest),
            mock.patch.object(
                CHECKER,
                "manifest_at_ref",
                side_effect=SNAPSHOTS.ManifestAbsentAtRef(
                    "manifest absent at valid revision"
                ),
            ),
            mock.patch.object(CHECKER, "check_baseline", return_value=[]),
            redirect_stdout(output),
        ):
            result = CHECKER.main(["--compare-ref", "HEAD"])

        self.assertEqual(1, result)
        self.assertIn("--initial-baseline", output.getvalue())

    def test_explicit_initial_baseline_allows_absent_manifest_at_valid_ref(self) -> None:
        manifest = {"schema_version": 1}
        output = io.StringIO()
        with (
            mock.patch.object(CHECKER, "load_manifest", return_value=manifest),
            mock.patch.object(
                CHECKER,
                "manifest_at_ref",
                side_effect=SNAPSHOTS.ManifestAbsentAtRef(
                    "manifest absent at valid revision"
                ),
            ),
            mock.patch.object(CHECKER, "check_baseline", return_value=[]),
            redirect_stdout(output),
        ):
            result = CHECKER.main(
                ["--compare-ref", "HEAD", "--initial-baseline"]
            )

        self.assertEqual(0, result)
        self.assertIn("explicit initial baseline", output.getvalue())

    def test_malformed_ref_manifest_fails_even_for_initial_baseline(self) -> None:
        manifest = {"schema_version": 1}
        output = io.StringIO()
        with (
            mock.patch.object(CHECKER, "load_manifest", return_value=manifest),
            mock.patch.object(
                CHECKER,
                "manifest_at_ref",
                side_effect=SNAPSHOTS.BaselineRefError(
                    "comparison manifest is not valid TOML"
                ),
            ),
            mock.patch.object(CHECKER, "check_baseline", return_value=[]),
            redirect_stdout(output),
        ):
            result = CHECKER.main(
                ["--compare-ref", "HEAD", "--initial-baseline"]
            )

        self.assertEqual(1, result)
        self.assertIn("not valid TOML", output.getvalue())


class LiveCodeBaselineContractTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.root = Path(__file__).resolve().parent.parent
        with (cls.root / "tools/vnext/live_code_latency_baseline.toml").open(
            "rb"
        ) as handle:
            cls.latency = tomllib.load(handle)
        with (cls.root / "tools/vnext/live_code_state_retention.toml").open(
            "rb"
        ) as handle:
            cls.retention = tomllib.load(handle)

    def test_latency_baseline_does_not_invent_unmeasured_numbers(self) -> None:
        self.assertEqual(
            "blocked-display-asleep",
            self.latency["measurement_status"],
        )
        restart = self.latency["results"]["supervised_restart"]
        patch = self.latency["results"]["subsecond_patch"]
        self.assertEqual("unmeasured", restart["status"])
        self.assertEqual("not-implemented", patch["status"])
        self.assertEqual([], restart["valid_samples"])
        self.assertEqual([], restart["censored_samples"])
        self.assertNotIn("p50_ms", restart)
        self.assertNotIn("p95_ms", restart)
        self.assertNotIn("p50_ms", patch)
        self.assertNotIn("p95_ms", patch)

    def test_latency_baseline_declares_the_data_driven_restart_corpora(self) -> None:
        self.assertEqual(
            {
                "render-once-body-edit",
                "view-body-edit",
                "handler-body-edit",
                "extension-registration-edit",
            },
            {entry["id"] for entry in self.latency["corpora"]},
        )
        self.assertEqual("implemented", self.latency["environment_contract"]["capture_status"])
        self.assertTrue(self.latency["measurement_contract"]["fixed_attempts"])
        self.assertTrue(
            self.latency["measurement_contract"]["censored_attempts_invalidate_campaign"]
        )

    def test_latency_endpoint_and_pairing_gate_are_explicit(self) -> None:
        contract = self.latency["measurement_contract"]
        self.assertIn("SurfaceTexture::present() returns", contract["end"])
        self.assertEqual(
            "parent-assigned-monotonic-run-id-validated-by-fretboard",
            contract["run_correlation"],
        )
        self.assertIn("parent monotonic deadline", contract["right_censor_end"])
        self.assertEqual(
            "parent-harness-atomically-publishes-a-correlated-right-censor",
            contract["terminal_timeout_owner"],
        )
        self.assertIn("fails the campaign closed", contract["deadline_race_policy"])
        self.assertEqual(
            800,
            self.latency["current_public_loop"]["default_poll_interval_ms"],
        )
        self.assertEqual(
            10,
            self.latency["current_public_loop"]["active_probe_poll_interval_ms"],
        )
        gate = self.latency["default_enablement_gate"]
        self.assertEqual(0.60, gate["p50_patch_to_restart_ratio_max"])
        self.assertEqual(0.75, gate["p95_patch_to_restart_ratio_max"])
        self.assertEqual(
            "paired-same-machine-same-corpus-same-profile",
            gate["comparison"],
        )

    def test_retention_matrix_covers_every_adr_0337_state_class(self) -> None:
        expected = {
            "unsaved-domain-data",
            "controlled-drafts",
            "window-workspace-attachment",
            "focus",
            "selection",
            "scroll",
            "overlay",
            "hover",
            "press",
            "animation",
        }
        states = self.retention["states"]
        self.assertEqual(expected, {state["id"] for state in states})
        for state in states:
            with self.subTest(state=state["id"]):
                self.assertIn(
                    state["current_status"],
                    {"not-implemented", "unproven"},
                )
                for field in (
                    "stable_identity",
                    "successful_patch_outcome",
                    "snapshot_carrier",
                    "invalid_target_fallback",
                    "future_test",
                    "owner_unit",
                    "owner_adrs",
                ):
                    self.assertIn(field, state)

    def test_ephemeral_interaction_state_resets(self) -> None:
        by_id = {state["id"]: state for state in self.retention["states"]}
        self.assertEqual("none", by_id["hover"]["snapshot_carrier"])
        self.assertEqual("none", by_id["press"]["snapshot_carrier"])
        self.assertEqual("none", by_id["animation"]["snapshot_carrier"])
        self.assertEqual("Remain closed.", by_id["overlay"]["invalid_target_fallback"])

if __name__ == "__main__":
    unittest.main()
