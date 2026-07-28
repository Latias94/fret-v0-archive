#!/usr/bin/env python3
"""Focused tests for Rust test discovery and nextest inventory parsing."""

from __future__ import annotations

import json
import subprocess
import textwrap
import unittest
from pathlib import Path
from unittest import mock

from vnext_mechanism_baseline import rust_tests


class RustTestDiscoveryTests(unittest.TestCase):
    def test_lexer_preserves_source_offsets_for_multi_character_tokens(self) -> None:
        source = "let rejected =\n    value == forbidden;"

        equality = next(token for token in rust_tests.lex_rust(source) if token.text == "==")

        self.assertEqual(source.index("=="), equality.start)

    def test_parser_ignores_comments_and_literals(self) -> None:
        source = textwrap.dedent(
            r'''
            /* #[test] fn fake() {} */
            const TEXT: &str = r#"#[test] fn also_fake() {}"#;

            #[test]
            fn real_test() {
                assert_eq!(TEXT.len() > 0, true);
            }
            '''
        )

        contracts = rust_tests.parse_rust_test_contracts(source)

        self.assertEqual(["real_test"], [contract.name for contract in contracts])
        self.assertEqual(2, len(contracts[0].oracle_fingerprints))

    def test_oracle_fingerprints_bind_assertions_to_execution_context(self) -> None:
        active = textwrap.dedent(
            """
            #[test]
            fn contract() {
                assert!(true);
            }
            """
        )
        unreachable = textwrap.dedent(
            """
            #[test]
            fn contract() {
                if false {
                    assert!(true);
                }
            }
            """
        )

        active_contract = rust_tests.parse_rust_test_contracts(active)[0]
        unreachable_contract = rust_tests.parse_rust_test_contracts(unreachable)[0]

        self.assertNotEqual(
            active_contract.oracle_fingerprints,
            unreachable_contract.oracle_fingerprints,
        )

    def test_file_cfg_attribute_is_effective_for_a_test(self) -> None:
        source = textwrap.dedent(
            """
            #![cfg(target_arch = "wasm32")]
            #[test]
            fn wasm_only() {
                assert!(true);
            }
            """
        )

        contract = rust_tests.parse_rust_test_contracts(source)[0]

        self.assertTrue(
            any(
                rust_tests._attribute_is_cfg(attribute)
                for attribute in contract.attributes
            )
        )

    def test_nextest_inventory_uses_structured_all_features_output(self) -> None:
        completed = subprocess.CompletedProcess(
            args=[],
            returncode=0,
            stdout=json.dumps(
                {
                    "rust-suites": {
                        "suite": {
                            "package-name": "fret-ui",
                            "status": "listed",
                            "testcases": {"tests::kept": {}},
                        }
                    }
                }
            ),
            stderr="",
        )

        with mock.patch.object(
            rust_tests.subprocess, "run", return_value=completed
        ) as run:
            inventory = rust_tests.nextest_inventory(Path("/repo"), ["fret-ui"])

        self.assertEqual({"fret-ui": {"tests::kept"}}, inventory)
        self.assertIn("--all-features", run.call_args.args[0])

    def test_nextest_inventory_fails_closed_on_malformed_json(self) -> None:
        completed = subprocess.CompletedProcess(
            args=[], returncode=0, stdout="not-json", stderr=""
        )

        with mock.patch.object(
            rust_tests.subprocess, "run", return_value=completed
        ):
            with self.assertRaisesRegex(RuntimeError, "invalid JSON"):
                rust_tests.nextest_inventory(Path("/repo"), ["fret-ui"])


if __name__ == "__main__":
    unittest.main()
