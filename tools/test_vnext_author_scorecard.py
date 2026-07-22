#!/usr/bin/env python3

from __future__ import annotations

import hashlib
import importlib.util
import tempfile
import unittest
from copy import deepcopy
from pathlib import Path
from types import ModuleType
from unittest.mock import patch


ROOT = Path(__file__).resolve().parents[1]


def load_checker() -> ModuleType:
    path = Path(__file__).with_name("check_vnext_author_scorecard.py")
    spec = importlib.util.spec_from_file_location("check_vnext_author_scorecard", path)
    assert spec is not None
    module = importlib.util.module_from_spec(spec)
    assert spec.loader is not None
    spec.loader.exec_module(module)
    return module


CHECKER = load_checker()


class VnextAuthorScorecardTests(unittest.TestCase):
    def setUp(self) -> None:
        self.config = CHECKER.load_config(
            ROOT / "tools/vnext/author_scorecard.toml"
        )

    def test_syn_analyzer_counts_author_owned_ceremony(self) -> None:
        source = """
use fret::View as AuthorView;

#[derive(Clone, Debug)]
struct Wrapper<T>(T);

unsafe impl Send for Wrapper<u8> {}

fn consume(_value: ()) {}

fn pass_context(cx: &mut ViewCx<Wrapper<u8>>) {
    consume(cx);
    let _ = 1_u8 as u16;
    let _ = Into::<u16>::into(1_u8);
}
"""
        tool_manifest = ROOT / "tools/vnext/author_scorecard/Cargo.toml"
        with tempfile.TemporaryDirectory(prefix="fret-scorecard-mutation-") as temporary:
            source_path = Path(temporary) / "mutation.rs"
            source_path.write_text(source)
            reports = CHECKER.run_analyzer(
                ROOT,
                tool_manifest,
                [source_path.resolve()],
                Path(temporary) / "target",
            )
        metrics = reports[source_path.resolve()]
        self.assertEqual(1, metrics["explicit_trait_impls"])
        self.assertEqual(2, metrics["derive_requests"])
        self.assertEqual(1, metrics["declared_generic_parameters"])
        self.assertEqual(1, metrics["explicit_context_parameters"])
        self.assertEqual(1, metrics["context_argument_passes"])
        self.assertGreaterEqual(metrics["explicit_conversion_calls"], 2)
        self.assertEqual(1, metrics["module_aliases"])
        self.assertEqual(1, metrics["unsafe_impls"])

    def test_profile_requires_each_declared_type_to_have_a_role(self) -> None:
        metrics = {
            "declared_types": [{"name": "Unclassified", "kind": "struct"}],
            "explicit_trait_impls": 0,
            "derive_requests": 0,
            "declared_generic_parameters": 0,
            "explicit_generic_arguments": 0,
            "task_generic_arguments": 0,
            "explicit_context_parameters": 0,
            "context_argument_passes": 0,
            "explicit_conversion_calls": 0,
            "glob_imports": 0,
            "module_aliases": 0,
            "unsafe_impls": 0,
            "unsafe_blocks": 0,
            "imports": [],
        }
        with self.assertRaisesRegex(CHECKER.ScorecardError, "missing role"):
            CHECKER.profile_case(metrics, {}, ["fret"], [])

    def test_positive_ceremony_delta_is_rejected(self) -> None:
        case = {
            "id": "mutation",
            "fret_expected": {},
            "fret_limits": {},
        }
        violations = CHECKER.evaluate_case(
            case,
            {"explicit_conversion_calls": 1},
            {"explicit_conversion_calls": 0},
            ["explicit_conversion_calls"],
        )
        self.assertEqual(1, len(violations))
        self.assertIn("Fret adds 1 explicit_conversion_calls over GPUI", violations[0])

    def test_pinned_gpui_revision_cannot_drift(self) -> None:
        drifted = deepcopy(self.config)
        drifted["gpui_revision"] = "0" * 40
        with self.assertRaisesRegex(CHECKER.ScorecardError, "revision disagree"):
            CHECKER.verify_gpui_evidence(ROOT, drifted)

    def test_pinned_gpui_adapted_case_cannot_drift(self) -> None:
        evidence_path = (
            ROOT / "tools/fixtures/vnext-author-scorecard/gpui/upstream.toml"
        )
        evidence = evidence_path.read_text()
        expected_hash = (
            "cc4fd0dbe3d0bd9e2806cb43546386d177e0af270ae89a61e1acae87cc8f687a"
        )
        with tempfile.TemporaryDirectory(
            prefix="fret-scorecard-evidence-", dir=ROOT
        ) as temporary:
            copied_evidence = Path(temporary) / "upstream.toml"
            copied_evidence.write_text(evidence.replace(expected_hash, "0" * 64, 1))
            drifted = deepcopy(self.config)
            drifted["gpui_upstream_manifest"] = str(
                copied_evidence.relative_to(ROOT)
            )
            frozen_policy = deepcopy(CHECKER.FROZEN_U8_CONFIG)
            frozen_policy["gpui_upstream_manifest"] = drifted["gpui_upstream_manifest"]
            with (
                patch.object(CHECKER, "FROZEN_U8_CONFIG", frozen_policy),
                patch.object(
                    CHECKER,
                    "FROZEN_GPUI_UPSTREAM_MANIFEST_SHA256",
                    hashlib.sha256(copied_evidence.read_bytes()).hexdigest(),
                ),
            ):
                with self.assertRaisesRegex(
                    CHECKER.ScorecardError, "adapted case hash drifted"
                ):
                    CHECKER.verify_gpui_evidence(ROOT, drifted)

    def test_pinned_gpui_evidence_manifest_cannot_be_rewritten(self) -> None:
        evidence_path = (
            ROOT / "tools/fixtures/vnext-author-scorecard/gpui/upstream.toml"
        )
        evidence = evidence_path.read_text(encoding="utf-8")
        expected_hash = (
            "cc4fd0dbe3d0bd9e2806cb43546386d177e0af270ae89a61e1acae87cc8f687a"
        )
        with tempfile.TemporaryDirectory(
            prefix="fret-scorecard-evidence-", dir=ROOT
        ) as temporary:
            copied_evidence = Path(temporary) / "upstream.toml"
            copied_evidence.write_text(
                evidence.replace(expected_hash, "0" * 64, 1), encoding="utf-8"
            )
            drifted = deepcopy(self.config)
            drifted["gpui_upstream_manifest"] = str(
                copied_evidence.relative_to(ROOT)
            )
            frozen_policy = deepcopy(CHECKER.FROZEN_U8_CONFIG)
            frozen_policy["gpui_upstream_manifest"] = drifted["gpui_upstream_manifest"]
            with patch.object(CHECKER, "FROZEN_U8_CONFIG", frozen_policy):
                with self.assertRaisesRegex(
                    CHECKER.ScorecardError, "manifest hash disagrees with frozen U8 policy"
                ):
                    CHECKER.verify_gpui_evidence(ROOT, drifted)

    def test_required_u8_case_cannot_be_removed(self) -> None:
        drifted = deepcopy(self.config)
        drifted["cases"] = [
            case for case in drifted["cases"] if case["id"] != "owned_work"
        ]
        with self.assertRaisesRegex(
            CHECKER.ScorecardError, "must exactly match the frozen corpus"
        ):
            CHECKER.verify_u8_corpus(drifted)

    def test_nonempty_allowances_are_rejected(self) -> None:
        drifted = deepcopy(self.config)
        drifted["allowances"] = [
            {
                "case": "stateless_child",
                "metric": "explicit_conversion_calls",
                "count": 1,
            }
        ]

        with self.assertRaisesRegex(
            CHECKER.ScorecardError, "cannot declare ceremony allowances"
        ):
            CHECKER.verify_u8_corpus(drifted)

    def test_required_u8_policy_cannot_be_relaxed(self) -> None:
        drifted = deepcopy(self.config)
        owned_work = next(case for case in drifted["cases"] if case["id"] == "owned_work")
        owned_work["fret_expected"]["explicit_context_parameters"] = 0

        with self.assertRaisesRegex(
            CHECKER.ScorecardError, "frozen U8 fret_expected disagrees"
        ):
            CHECKER.verify_u8_corpus(drifted)

        drifted = deepcopy(self.config)
        drifted["compared_metrics"].remove("unsafe_blocks")
        with self.assertRaisesRegex(
            CHECKER.ScorecardError, "compared_metrics disagrees with the frozen policy"
        ):
            CHECKER.verify_u8_corpus(drifted)

    def test_unsafe_blocks_are_a_hard_fret_limit(self) -> None:
        case = next(case for case in self.config["cases"] if case["id"] == "owned_work")
        metrics = set(self.config["compared_metrics"])
        metrics.update(case["fret_expected"])
        metrics.update(case["fret_limits"])
        fret_profile = {metric: 0 for metric in metrics}
        fret_profile["unsafe_blocks"] = 1
        gpui_profile = {metric: 0 for metric in metrics}

        violations = CHECKER.evaluate_case(
            case,
            fret_profile,
            gpui_profile,
            self.config["compared_metrics"],
        )

        self.assertIn("owned_work: Fret unsafe_blocks limit 0, found 1", violations)


if __name__ == "__main__":
    unittest.main()
