#!/usr/bin/env python3
"""Focused tests for mechanism-baseline working-tree and Git snapshots."""

from __future__ import annotations

import subprocess
import tempfile
import unittest
from pathlib import Path
from typing import Any
from unittest import mock

from vnext_mechanism_baseline import snapshots


def write(path: Path, text: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8")


def commit_all(root: Path) -> str:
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
    return subprocess.run(
        ["git", "rev-parse", "HEAD"],
        cwd=root,
        check=True,
        capture_output=True,
        text=True,
    ).stdout.strip()


class SnapshotTests(unittest.TestCase):
    def test_working_tree_snapshot_discovers_only_rust_sources(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write(root / "src/lib.rs", "fn live() {}\n")
            write(root / "src/notes.txt", "ignored\n")

            sources, missing = snapshots.WorkingTreeSnapshot(root).rust_sources(
                ["src", "missing"]
            )

            self.assertEqual([("src/lib.rs", "fn live() {}\n")], sources)
            self.assertEqual(["missing"], missing)

    def test_git_snapshot_reads_the_committed_tree(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            subprocess.run(["git", "init", "-q"], cwd=root, check=True)
            write(root / "src/lib.rs", "fn committed() {}\n")
            commit = commit_all(root)
            write(root / "src/lib.rs", "fn working_tree() {}\n")

            sources, missing = snapshots.GitTreeSnapshot(
                root, commit
            ).rust_sources(["src"])

            self.assertEqual([("src/lib.rs", "fn committed() {}\n")], sources)
            self.assertEqual([], missing)

    def test_manifest_reader_distinguishes_absence_from_invalid_ref(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            subprocess.run(["git", "init", "-q"], cwd=root, check=True)
            write(root / "tools/existing.toml", "schema_version = 2\n")
            commit_all(root)

            self.assertEqual(
                {"schema_version": 2},
                snapshots.manifest_at_ref(root, "tools/existing.toml", "HEAD"),
            )
            with self.assertRaises(snapshots.ManifestAbsentAtRef):
                snapshots.manifest_at_ref(root, "tools/missing.toml", "HEAD")
            with self.assertRaises(snapshots.BaselineRefError):
                snapshots.manifest_at_ref(root, "tools/missing.toml", "missing")

    def test_manifest_tree_query_failure_is_not_initial_absence(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            subprocess.run(["git", "init", "-q"], cwd=root, check=True)
            write(root / "README.md", "seed\n")
            commit_all(root)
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
                snapshots.subprocess, "run", side_effect=fail_tree_query
            ):
                with self.assertRaisesRegex(
                    snapshots.BaselineRefError, "simulated tree query failure"
                ) as context:
                    snapshots.manifest_at_ref(root, "tools/missing.toml", "HEAD")

            self.assertNotIsInstance(
                context.exception, snapshots.ManifestAbsentAtRef
            )


if __name__ == "__main__":
    unittest.main()
