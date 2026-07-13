#!/usr/bin/env python3
"""CLI and composition tests for the vNext mechanism checker facade."""

from __future__ import annotations

import importlib.util
import io
import tempfile
import unittest
from contextlib import redirect_stdout
from pathlib import Path
from types import ModuleType
from unittest import mock

from vnext_mechanism_baseline import checker
from vnext_mechanism_baseline.snapshots import BaselineRefError


def load_facade() -> ModuleType:
    path = Path(__file__).with_name("check_vnext_mechanism_baseline.py")
    spec = importlib.util.spec_from_file_location(
        "check_vnext_mechanism_baseline_facade", path
    )
    assert spec is not None
    module = importlib.util.module_from_spec(spec)
    assert spec.loader is not None
    spec.loader.exec_module(module)
    return module


FACADE = load_facade()


class MechanismCheckerFacadeTests(unittest.TestCase):
    def test_facade_delegates_to_the_internal_cli(self) -> None:
        self.assertIs(checker.main, FACADE.main)

    def test_manifest_argument_requires_a_canonical_path(self) -> None:
        output = io.StringIO()

        with redirect_stdout(output):
            result = FACADE.main(
                ["--manifest", "tools/../tools/vnext/mechanism_baseline.toml"]
            )

        self.assertEqual(1, result)
        self.assertIn("canonical repo-relative POSIX path", output.getvalue())

    def test_manifest_argument_rejects_symlink_outside_repo_root(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            parent = Path(tmp)
            root = parent / "repository"
            root.mkdir()
            outside = parent / "outside"
            outside.mkdir()
            (outside / "mechanism_baseline.toml").write_text(
                "schema_version = 2\n", encoding="utf-8"
            )
            (root / "tools").mkdir()
            linked_directory = root / "tools/vnext"
            try:
                linked_directory.symlink_to(outside, target_is_directory=True)
            except OSError as error:
                self.skipTest(f"cannot create directory symlink: {error}")
            output = io.StringIO()

            with (
                mock.patch.object(checker, "_repo_root", return_value=root),
                redirect_stdout(output),
            ):
                result = FACADE.main(
                    ["--manifest", "tools/vnext/mechanism_baseline.toml"]
                )

            self.assertEqual(1, result)
            self.assertIn("must resolve within repository root", output.getvalue())

    def test_initial_baseline_requires_a_comparison_ref(self) -> None:
        output = io.StringIO()

        with (
            mock.patch.object(checker, "load_manifest", return_value={}),
            redirect_stdout(output),
        ):
            result = FACADE.main(["--initial-baseline"])

        self.assertEqual(1, result)
        self.assertIn("requires --compare-ref", output.getvalue())

    def test_invalid_comparison_ref_fails_closed(self) -> None:
        output = io.StringIO()

        with (
            mock.patch.object(checker, "load_manifest", return_value={}),
            mock.patch.object(
                checker,
                "manifest_at_ref",
                side_effect=BaselineRefError("unknown revision 'missing'"),
            ),
            redirect_stdout(output),
        ):
            result = FACADE.main(
                ["--compare-ref", "missing", "--initial-baseline"]
            )

        self.assertEqual(1, result)
        self.assertIn("cannot load comparison baseline", output.getvalue())

    def test_compiled_inventory_reuses_the_static_baseline_scan(self) -> None:
        manifest = {"rust_test_domains": [{"cargo_packages": ["fret-ui"]}]}
        output = io.StringIO()

        with (
            mock.patch.object(checker, "load_manifest", return_value=manifest),
            mock.patch.object(checker, "check_baseline", return_value=[]) as baseline,
            mock.patch.object(
                checker, "_check_baseline_lineage", return_value=([], None)
            ),
            mock.patch.object(
                checker,
                "nextest_inventory",
                return_value={"fret-ui": set()},
            ),
            mock.patch.object(checker, "_check_compiled_inventory", return_value=[]),
            redirect_stdout(output),
        ):
            result = FACADE.main(["--verify-compiled-inventory"])

        self.assertEqual(0, result)
        baseline.assert_called_once()
        self.assertIn("[vnext-mechanism-baseline] ok", output.getvalue())


if __name__ == "__main__":
    unittest.main()
