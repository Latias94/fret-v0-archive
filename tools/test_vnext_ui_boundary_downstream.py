#!/usr/bin/env python3

from __future__ import annotations

import os
import subprocess
import tempfile
import unittest
from pathlib import Path


FIXTURE_ROOT = Path(__file__).parent / "fixtures" / "vnext-ui-boundary"
POSITIVE_MANIFEST = FIXTURE_ROOT / "Cargo.toml"
NEGATIVE_CASES = (
    (FIXTURE_ROOT / "cases" / "ui_host" / "Cargo.toml", "UiHost"),
    (
        FIXTURE_ROOT / "cases" / "ui_action_host" / "Cargo.toml",
        "UiActionHost",
    ),
)


def run_cargo_check(
    manifest: Path, *, target_dir: Path
) -> subprocess.CompletedProcess[str]:
    env = os.environ.copy()
    env["CARGO_TARGET_DIR"] = str(target_dir)
    env["CARGO_TERM_COLOR"] = "never"
    return subprocess.run(
        [
            "cargo",
            "check",
            "--offline",
            "--locked",
            "--manifest-path",
            str(manifest),
        ],
        cwd=FIXTURE_ROOT,
        env=env,
        check=False,
        capture_output=True,
        text=True,
    )


def command_output(result: subprocess.CompletedProcess[str]) -> str:
    return f"stdout:\n{result.stdout}\nstderr:\n{result.stderr}"


class VnextUiBoundaryDownstreamTests(unittest.TestCase):
    def test_current_surface_compiles_and_retired_hosts_are_unresolved(self) -> None:
        with tempfile.TemporaryDirectory(prefix="fret-vnext-ui-boundary-") as tmp:
            target_dir = Path(tmp)
            positive = run_cargo_check(POSITIVE_MANIFEST, target_dir=target_dir)
            self.assertEqual(0, positive.returncode, command_output(positive))

            for manifest, retired_symbol in NEGATIVE_CASES:
                with self.subTest(retired_symbol=retired_symbol):
                    negative = run_cargo_check(manifest, target_dir=target_dir)
                    output = command_output(negative)
                    self.assertNotEqual(0, negative.returncode, output)
                    self.assertIn("error[E0432]", negative.stderr, output)
                    self.assertIn(retired_symbol, negative.stderr, output)


if __name__ == "__main__":
    unittest.main()
