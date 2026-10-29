#!/usr/bin/env python3

from __future__ import annotations

import importlib.util
import json
import sys
import tempfile
import textwrap
import unittest
from pathlib import Path
from types import ModuleType


TOOLS_DIR = Path(__file__).parent
if str(TOOLS_DIR) not in sys.path:
    sys.path.insert(0, str(TOOLS_DIR))


def load_checker_module() -> ModuleType:
    path = Path(__file__).with_name("check_adr_supersession.py")
    spec = importlib.util.spec_from_file_location("check_adr_supersession", path)
    assert spec is not None
    module = importlib.util.module_from_spec(spec)
    assert spec.loader is not None
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


CHECKER = load_checker_module()


EXPECTED_DOMAINS = {
    "public-authoring": "0004",
    "runtime-code": "0005",
}
EXPECTED_SUPERSESSIONS = {
    "0004": ("0001", "0002"),
    "0005": ("0001",),
}
EXPECTED_AMENDMENTS = {
    "0004": ("0003",),
    "0005": (),
}


def write_adr(
    root: Path,
    adr_id: str,
    *,
    metadata: dict[str, object] | None = None,
    body: str = "",
) -> Path:
    path = root / f"{adr_id}-adr-{adr_id}.md"
    rendered_metadata = ""
    if metadata is not None:
        rendered_metadata = (
            "<!-- fret-adr-metadata\n"
            f"{json.dumps(metadata, indent=2, sort_keys=True)}\n"
            "-->\n\n"
        )
    path.write_text(
        f"# ADR {adr_id}: Fixture\n\n{rendered_metadata}"
        + textwrap.dedent(body).lstrip(),
        encoding="utf-8",
    )
    return path


def replacement_metadata(
    domains: list[str],
    *,
    supersedes: list[str],
    amends: list[str],
    alignment: str = "not-implemented",
) -> dict[str, object]:
    return {
        "schema_version": 1,
        "status": "accepted-vnext-contract-freeze",
        "alignment": alignment,
        "vnext_contract_domains": domains,
        "supersedes": supersedes,
        "amends": amends,
    }


def superseded_metadata(replacements: list[str]) -> dict[str, object]:
    return {
        "schema_version": 1,
        "status": "superseded",
        "superseded_by": replacements,
    }


def amended_metadata(amenders: list[str]) -> dict[str, object]:
    return {
        "schema_version": 1,
        "amended_by": amenders,
    }


def write_valid_fixture(root: Path) -> None:
    write_adr(root, "0001", metadata=superseded_metadata(["0004", "0005"]))
    write_adr(root, "0002", metadata=superseded_metadata(["0004"]))
    write_adr(root, "0003", metadata=amended_metadata(["0004"]))
    write_adr(
        root,
        "0004",
        metadata=replacement_metadata(
            ["public-authoring"],
            supersedes=["0001", "0002"],
            amends=["0003"],
        ),
    )
    write_adr(
        root,
        "0005",
        metadata=replacement_metadata(
            ["runtime-code"],
            supersedes=["0001"],
            amends=[],
        ),
    )


def check_fixture(root: Path):
    return CHECKER.check_adr_supersession(
        root,
        expected_domain_owners=EXPECTED_DOMAINS,
        expected_supersession_edges=EXPECTED_SUPERSESSIONS,
        expected_amendment_edges=EXPECTED_AMENDMENTS,
    )


class AdrSupersessionTests(unittest.TestCase):
    def test_complete_multi_edge_graph_and_primary_amendments_pass(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write_valid_fixture(root)

            self.assertEqual([], check_fixture(root))

    def test_replacement_alignment_can_advance_with_implementation(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write_valid_fixture(root)
            write_adr(
                root,
                "0004",
                metadata=replacement_metadata(
                    ["public-authoring"],
                    supersedes=["0001", "0002"],
                    amends=["0003"],
                    alignment="partially-aligned",
                ),
            )

            self.assertEqual([], check_fixture(root))

    def test_unknown_replacement_alignment_is_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write_valid_fixture(root)
            write_adr(
                root,
                "0004",
                metadata=replacement_metadata(
                    ["public-authoring"],
                    supersedes=["0001", "0002"],
                    amends=["0003"],
                    alignment="mostly-done",
                ),
            )

            violations = check_fixture(root)

            self.assertIn("replacement-alignment", {item.rule for item in violations})

    def test_forward_only_supersession_edge_is_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write_valid_fixture(root)
            write_adr(root, "0001", metadata=superseded_metadata(["0004"]))

            violations = check_fixture(root)

            self.assertIn("one-way-supersedes", {item.rule for item in violations})

    def test_reverse_only_supersession_edge_is_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write_valid_fixture(root)
            write_adr(root, "0005", metadata=replacement_metadata(
                ["runtime-code"], supersedes=[], amends=[]
            ))

            violations = check_fixture(root)

            self.assertIn("one-way-superseded-by", {item.rule for item in violations})

    def test_forward_only_amendment_edge_is_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write_valid_fixture(root)
            write_adr(root, "0003", metadata=amended_metadata([]))

            violations = check_fixture(root)

            self.assertIn("one-way-amends", {item.rule for item in violations})

    def test_reverse_only_amendment_edge_is_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write_valid_fixture(root)
            write_adr(
                root,
                "0004",
                metadata=replacement_metadata(
                    ["public-authoring"],
                    supersedes=["0001", "0002"],
                    amends=[],
                ),
            )

            violations = check_fixture(root)

            self.assertIn("one-way-amended-by", {item.rule for item in violations})

    def test_reference_to_missing_adr_file_is_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write_valid_fixture(root)
            write_adr(
                root,
                "0005",
                metadata=replacement_metadata(
                    ["runtime-code"],
                    supersedes=["0001", "0999"],
                    amends=[],
                ),
            )

            violations = check_fixture(root)

            self.assertIn("missing-target", {item.rule for item in violations})
            self.assertTrue(any("0999" in item.message for item in violations))

    def test_duplicate_active_owner_is_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write_valid_fixture(root)
            write_adr(
                root,
                "0005",
                metadata=replacement_metadata(
                    ["public-authoring", "runtime-code"],
                    supersedes=["0001"],
                    amends=[],
                ),
            )

            violations = check_fixture(root)

            self.assertIn("duplicate-domain-owner", {item.rule for item in violations})

    def test_wrong_active_owner_is_rejected_even_when_unique(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write_valid_fixture(root)
            write_adr(
                root,
                "0004",
                metadata=replacement_metadata(
                    ["runtime-code"],
                    supersedes=["0001", "0002"],
                    amends=["0003"],
                ),
            )
            write_adr(
                root,
                "0005",
                metadata=replacement_metadata(
                    ["public-authoring"],
                    supersedes=["0001"],
                    amends=[],
                ),
            )

            violations = check_fixture(root)

            self.assertIn("wrong-domain-owner", {item.rule for item in violations})

    def test_wrong_replacement_and_superseded_statuses_are_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write_valid_fixture(root)
            replacement = replacement_metadata(
                ["runtime-code"], supersedes=["0001"], amends=[]
            )
            replacement["status"] = "superseded"
            write_adr(root, "0005", metadata=replacement)
            old = superseded_metadata(["0004"])
            old["status"] = "accepted-vnext-contract-freeze"
            write_adr(root, "0002", metadata=old)

            violations = check_fixture(root)
            rules = {item.rule for item in violations}

            self.assertIn("replacement-status", rules)
            self.assertIn("superseded-status", rules)

    def test_superseded_adr_cannot_declare_an_active_domain(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write_valid_fixture(root)
            metadata = superseded_metadata(["0004", "0005"])
            metadata["vnext_contract_domains"] = ["runtime-code"]
            write_adr(root, "0001", metadata=metadata)

            violations = check_fixture(root)

            self.assertIn("superseded-active-domain", {item.rule for item in violations})

    def test_amended_adr_cannot_also_be_marked_superseded(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write_valid_fixture(root)
            write_adr(
                root,
                "0003",
                metadata={
                    "schema_version": 1,
                    "status": "superseded",
                    "superseded_by": ["0004"],
                    "amended_by": ["0004"],
                },
            )

            violations = check_fixture(root)

            self.assertIn("amended-is-superseded", {item.rule for item in violations})

    def test_frozen_replacement_may_amend_owner_and_previously_amended_contract(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write_valid_fixture(root)

            public_authoring = replacement_metadata(
                ["public-authoring"],
                supersedes=["0001", "0002"],
                amends=["0003"],
            )
            public_authoring["amended_by"] = ["0006"]
            write_adr(root, "0004", metadata=public_authoring)
            write_adr(root, "0003", metadata=amended_metadata(["0004", "0006"]))
            write_adr(
                root,
                "0006",
                metadata=replacement_metadata(
                    ["ui-handler-contexts"],
                    supersedes=[],
                    amends=["0003", "0004"],
                ),
            )

            domain_owners = dict(EXPECTED_DOMAINS)
            domain_owners["ui-handler-contexts"] = "0006"
            supersessions = dict(EXPECTED_SUPERSESSIONS)
            supersessions["0006"] = ()
            amendments = dict(EXPECTED_AMENDMENTS)
            amendments["0006"] = ("0003", "0004")

            self.assertEqual(
                [],
                CHECKER.check_adr_supersession(
                    root,
                    expected_domain_owners=domain_owners,
                    expected_supersession_edges=supersessions,
                    expected_amendment_edges=amendments,
                ),
            )

    def test_non_replacement_amendment_cannot_claim_an_active_domain(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write_valid_fixture(root)
            write_adr(
                root,
                "0003",
                metadata={
                    "schema_version": 1,
                    "status": "accepted-vnext-contract-freeze",
                    "vnext_contract_domains": ["unowned-domain"],
                    "amended_by": ["0004"],
                },
            )

            violations = check_fixture(root)

            self.assertIn(
                "amended-active-domain",
                {item.rule for item in violations},
            )

    def test_unsorted_and_duplicate_arrays_are_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write_valid_fixture(root)
            write_adr(
                root,
                "0004",
                metadata=replacement_metadata(
                    ["public-authoring", "public-authoring"],
                    supersedes=["0002", "0001"],
                    amends=["0003"],
                ),
            )

            violations = check_fixture(root)
            rules = {item.rule for item in violations}

            self.assertIn("metadata-array-duplicate", rules)
            self.assertIn("metadata-array-order", rules)

    def test_duplicate_metadata_blocks_are_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write_valid_fixture(root)
            path = root / "0001-adr-0001.md"
            path.write_text(
                path.read_text(encoding="utf-8")
                + "\n<!-- fret-adr-metadata\n{}\n-->\n",
                encoding="utf-8",
            )

            violations = check_fixture(root)

            self.assertIn("metadata-count", {item.rule for item in violations})

    def test_relation_cycle_is_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write_valid_fixture(root)
            metadata = superseded_metadata(["0004", "0005"])
            metadata["amends"] = ["0004"]
            write_adr(root, "0001", metadata=metadata)

            violations = check_fixture(root)

            self.assertIn("decision-cycle", {item.rule for item in violations})

    def test_historical_body_links_are_not_interpreted_as_graph_edges(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write_valid_fixture(root)
            write_adr(
                root,
                "0003",
                metadata=amended_metadata(["0004"]),
                body="""
                ## Historical context

                An abandoned draft said "Superseded by ADR 0999", "Amended by ADR 0998",
                and linked [ADR 0997](0997-never-created.md). None is decision metadata.
                """,
            )

            self.assertEqual([], check_fixture(root))


if __name__ == "__main__":
    raise SystemExit(unittest.main())
