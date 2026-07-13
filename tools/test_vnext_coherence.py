#!/usr/bin/env python3

from __future__ import annotations

import os
import subprocess
import tempfile
import unittest
from pathlib import Path


FIXTURE_ROOT = Path(__file__).parent / "fixtures" / "vnext-coherence"
ROOT_MANIFEST = FIXTURE_ROOT / "Cargo.toml"
DOWNSTREAM_PACKAGE = "fret-vnext-coherence-downstream"


def run_cargo(*args: str, target_dir: Path) -> subprocess.CompletedProcess[str]:
    env = os.environ.copy()
    env["CARGO_TARGET_DIR"] = str(target_dir)
    env["CARGO_TERM_COLOR"] = "never"
    return subprocess.run(
        ["cargo", *args],
        cwd=FIXTURE_ROOT,
        env=env,
        check=False,
        capture_output=True,
        text=True,
    )


def command_output(result: subprocess.CompletedProcess[str]) -> str:
    return f"stdout:\n{result.stdout}\nstderr:\n{result.stderr}"


class VnextCoherenceTests(unittest.TestCase):
    def test_positive_downstream_matrix_compiles_and_lowers_once(self) -> None:
        with tempfile.TemporaryDirectory(prefix="fret-vnext-coherence-") as tmp:
            target_dir = Path(tmp)
            checked = run_cargo(
                "check",
                "--offline",
                "--locked",
                "--workspace",
                "--manifest-path",
                str(ROOT_MANIFEST),
                target_dir=target_dir,
            )
            self.assertEqual(0, checked.returncode, command_output(checked))

            executed = run_cargo(
                "run",
                "--quiet",
                "--offline",
                "--locked",
                "--manifest-path",
                str(ROOT_MANIFEST),
                "-p",
                DOWNSTREAM_PACKAGE,
                target_dir=target_dir,
            )
            self.assertEqual(0, executed.returncode, command_output(executed))

    def test_render_once_and_advanced_lanes_remain_distinct(self) -> None:
        source = (FIXTURE_ROOT / "downstream" / "src" / "main.rs").read_text(
            encoding="utf-8"
        )

        self.assertIn("impl RenderOnce for Badge", source)
        self.assertNotIn("impl IntoElement for Badge", source)
        self.assertIn('.child(Badge("direct"))', source)
        self.assertIn('.children([Badge("first"), Badge("second")])', source)
        self.assertNotIn('.child(Badge("direct"),', source)
        self.assertNotIn("derive(IntoElement", source)
        self.assertNotIn("GlobalElementId", source)
        self.assertNotIn("UiHost", source)
        self.assertIn('.child(Text("direct"))', source)
        self.assertIn("impl IntoElement for AdvancedElement", source)
        self.assertNotIn("impl RenderOnce for AdvancedElement", source)

    def test_literal_blanket_rejects_an_intentional_overlap(self) -> None:
        manifest = FIXTURE_ROOT / "cases" / "overlap" / "Cargo.toml"
        with tempfile.TemporaryDirectory(prefix="fret-vnext-overlap-") as tmp:
            result = run_cargo(
                "check",
                "--offline",
                "--locked",
                "--manifest-path",
                str(manifest),
                target_dir=Path(tmp),
            )

        output = command_output(result)
        self.assertNotEqual(0, result.returncode, output)
        self.assertIn("error[E0119]", result.stderr)
        self.assertIn("ConflictingElement", result.stderr)
        self.assertIn("where T: RenderOnce", result.stderr)

    def test_view_rejects_multiple_roots_without_a_fragment(self) -> None:
        manifest = FIXTURE_ROOT / "cases" / "multiple_roots" / "Cargo.toml"
        with tempfile.TemporaryDirectory(prefix="fret-vnext-multiple-roots-") as tmp:
            result = run_cargo(
                "check",
                "--offline",
                "--locked",
                "--manifest-path",
                str(manifest),
                target_dir=Path(tmp),
            )

        output = command_output(result)
        self.assertNotEqual(0, result.returncode, output)
        self.assertIn("error[E0277]", result.stderr)
        self.assertIn("(Text, Text)", result.stderr)
        self.assertIn("IntoElement", result.stderr)


if __name__ == "__main__":
    unittest.main()
