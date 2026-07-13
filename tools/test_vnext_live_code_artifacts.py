#!/usr/bin/env python3
"""Focused tests for live-code latency artifacts."""

from __future__ import annotations

import hashlib
import json
import os
import tempfile
import time
import unittest
from pathlib import Path
from unittest import mock

from vnext_live_code_latency import artifacts, protocol


REPOSITORY_ROOT = Path(__file__).resolve().parent.parent


class LiveCodeLatencyArtifactTests(unittest.TestCase):
    def test_fixture_source_contains_one_live_token_per_corpus(self) -> None:
        source = artifacts.read_fixture_source(REPOSITORY_ROOT)

        for spec in protocol.CORPUS_SPECS:
            self.assertEqual(1, source.count(spec.token_a))
            self.assertNotIn(spec.token_b, source)

    def test_worktree_evidence_includes_untracked_source_hashes(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            tracked = root / "tracked.rs"
            untracked = root / "probe.rs"
            tracked.write_bytes(b"tracked")
            untracked.write_bytes(b"untracked")

            evidence = artifacts.hash_evidence_files(root, [tracked, untracked])

            self.assertEqual(
                hashlib.sha256(untracked.read_bytes()).hexdigest(),
                evidence["probe.rs"],
            )

    def test_artifact_reference_stays_relative_for_an_external_archive(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            artifact_dir = Path(tmp) / "external-archive"
            artifact_dir.mkdir()
            outcome = artifact_dir / "outcome.json"
            outcome.write_text("{}", encoding="utf-8")

            self.assertEqual(
                "outcome.json",
                artifacts.artifact_reference(outcome, artifact_dir),
            )

    def test_atomic_replace_records_post_rename_digest_and_restores(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "source.rs"
            path.write_bytes(b"const COLOR: u32 = 0x1f_26_38;\n")
            spec = protocol.CORPUS_SPECS[0]

            saved_at_unix_ns, saved_at_monotonic_ns, digest = (
                artifacts.atomic_replace_token(path, spec.token_a, spec.token_b)
            )

            self.assertGreater(saved_at_unix_ns, 0)
            self.assertGreater(saved_at_monotonic_ns, 0)
            self.assertEqual(
                digest,
                hashlib.sha256(path.read_bytes()).hexdigest(),
            )
            artifacts.restore_original_token(path, spec)
            self.assertIn(spec.token_a, path.read_bytes())

    def test_fixture_workspace_is_isolated_from_repository_watcher(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "repo"
            workspace = Path(tmp) / "fixture"
            root.mkdir()

            fixture = artifacts.create_fixture_workspace(
                root,
                workspace,
                profile="dev-fast",
                fixture_source=artifacts.read_fixture_source(REPOSITORY_ROOT),
            )

            manifest = fixture.manifest_path.read_text(encoding="utf-8")
            self.assertIn("[workspace]", manifest)
            self.assertIn('members = ["."]', manifest)
            self.assertIn(str(root / "crates/fret-launch"), manifest)
            self.assertEqual(workspace.resolve(), fixture.workspace_root)
            self.assertEqual(Path("src/main.rs"), fixture.source_relative_path)
            self.assertEqual(
                1,
                fixture.source_path.read_bytes().count(protocol.TOKEN_A),
            )
            self.assertFalse(fixture.workspace_root.is_relative_to(root.resolve()))

    def test_source_digest_is_revalidated_after_build(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            source = Path(tmp) / "main.rs"
            source.write_bytes(b"fn main() {}\n")
            digest = hashlib.sha256(source.read_bytes()).hexdigest()
            artifacts.verify_source_digest(source, digest)

            source.write_bytes(b"fn main() { panic!() }\n")

            with self.assertRaisesRegex(RuntimeError, "source digest changed"):
                artifacts.verify_source_digest(source, digest)

    def test_executable_fingerprint_reuses_sha256_for_stable_metadata(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            executable = Path(tmp) / "fixture"
            executable.write_bytes(b"fixture executable v1\n")
            cache = {}

            with mock.patch.object(
                Path,
                "read_bytes",
                autospec=True,
                side_effect=Path.read_bytes,
            ) as read_bytes:
                first = artifacts.executable_fingerprint(executable, cache)
                second = artifacts.executable_fingerprint(executable, cache)

            self.assertEqual(
                "5f7c9c7c8f2ca4f1b4fc8d69c938730da73c738ac273ad4bb7095d9facee7fbd",
                first["sha256"],
            )
            self.assertEqual(first, second)
            self.assertEqual(1, read_bytes.call_count)

    def test_executable_fingerprint_rehashes_after_metadata_change(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            executable = Path(tmp) / "fixture"
            executable.write_bytes(b"fixture executable v1\n")
            cache = {}

            with mock.patch.object(
                Path,
                "read_bytes",
                autospec=True,
                side_effect=Path.read_bytes,
            ) as read_bytes:
                first = artifacts.executable_fingerprint(executable, cache)
                before = executable.stat()
                executable.write_bytes(b"fixture executable v2\n")
                os.utime(
                    executable,
                    ns=(before.st_atime_ns, before.st_mtime_ns + 1_000_000),
                )
                second = artifacts.executable_fingerprint(executable, cache)

            self.assertEqual(
                "5f7c9c7c8f2ca4f1b4fc8d69c938730da73c738ac273ad4bb7095d9facee7fbd",
                first["sha256"],
            )
            self.assertEqual(
                "06c04e2451e65f4bfa427faad94b12505d30367585ad232ebc349f7a3874814e",
                second["sha256"],
            )
            self.assertEqual(2, read_bytes.call_count)

    def test_parent_timeout_publishes_correlated_terminal_artifact(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            artifact_dir = Path(tmp)
            publication = artifacts.publish_parent_right_censor(
                artifact_dir,
                session_id="session-1",
                run_id=7,
                sample_id=2,
                corpus_id=protocol.CORPUS_ID,
                saved_at_unix_ns=100,
                source_digest="a" * 64,
                save_monotonic_ns=time.monotonic_ns() - 1,
                reason="harness_timeout",
            )
            self.assertTrue(publication.published)
            artifact = json.loads(publication.path.read_text(encoding="utf-8"))

            self.assertEqual("right_censored", artifact["outcome"])
            self.assertEqual("harness_timeout", artifact["reason"])
            self.assertEqual(7, artifact["run_id"])
            self.assertIn("build_exit_code", artifact)
            protocol.validate_right_censored(
                artifact,
                session_id="session-1",
                run_id=7,
                sample_id=2,
                saved_at_unix_ns=100,
                source_digest="a" * 64,
            )

    def test_parent_censor_never_overwrites_committed_terminal_artifact(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            artifact_dir = Path(tmp)
            path = artifact_dir / "outcome-session-1-2-7.json"
            committed = {"outcome": "committed", "sentinel": "keep"}
            path.write_text(json.dumps(committed), encoding="utf-8")

            publication = artifacts.publish_parent_right_censor(
                artifact_dir,
                session_id="session-1",
                run_id=7,
                sample_id=2,
                corpus_id=protocol.CORPUS_ID,
                saved_at_unix_ns=100,
                source_digest="a" * 64,
                save_monotonic_ns=time.monotonic_ns() - 1,
                reason="harness_timeout",
            )

            self.assertFalse(publication.published)
            self.assertEqual(path, publication.path)
            self.assertEqual(committed, json.loads(path.read_text(encoding="utf-8")))


if __name__ == "__main__":
    unittest.main()
