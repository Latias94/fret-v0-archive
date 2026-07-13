#!/usr/bin/env python3
"""Tests for the immutable-source vNext mechanism oracle generator."""

from __future__ import annotations

import io
import importlib.util
import subprocess
import sys
import tempfile
import textwrap
import tomllib
import unittest
from contextlib import redirect_stderr, redirect_stdout
from pathlib import Path
from types import ModuleType
from unittest import mock

from vnext_mechanism_baseline import checker as mechanism_checker
from vnext_mechanism_baseline import snapshots as mechanism_snapshots


TOOLS_DIR = Path(__file__).parent


def load_generator() -> ModuleType:
    path = TOOLS_DIR / "generate_vnext_mechanism_oracles.py"
    spec = importlib.util.spec_from_file_location(
        "generate_vnext_mechanism_oracles", path
    )
    assert spec is not None
    module = importlib.util.module_from_spec(spec)
    assert spec.loader is not None
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


GENERATOR = load_generator()

MANIFEST_RELATIVE = "tools/vnext/mechanism_baseline.toml"
SOURCE_RELATIVE = "src/tests.rs"
SOURCE_TEXT = textwrap.dedent(
    """
    #[test]
    fn stable_contract() {
        assert_eq!(1 + 1, 2);
    }
    """
)
TEST_NAMES_SHA256 = "30e7c96632f463720bf0c363055098827008316f7a71c1565bee5ddf2fab37fa"


def write(path: Path, text: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8")


def commit_all(root: Path, message: str) -> str:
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
            message,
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


def manifest_text(*, extra: str = "") -> str:
    text = (
        textwrap.dedent(
            f"""
            schema_version = 2
            kind = "fret-vnext-mechanism-baseline"
            baseline_commit = "{'0' * 40}"
            contract_adr = "docs/adr/0338-vnext-crate-topology-and-host-boundaries.md"
            json_fixtures = []
            thresholds = []

            [[rust_test_domains]]
            id = "unit"
            paths = ["{SOURCE_RELATIVE}"]
            cargo_packages = ["fixture-package"]
            host_inventory_exclusions = []
            minimum_test_count = 1
            required_tests = ["stable_contract"]
            test_names = ["stable_contract"]
            test_names_sha256 = "{TEST_NAMES_SHA256}"
            """
        ).strip()
        + "\n"
    )
    if extra:
        text += "\n" + textwrap.dedent(extra).strip() + "\n"
    return text


def minimal_manifest_text() -> str:
    return textwrap.dedent(
        """
        schema_version = 2
        kind = "fret-vnext-mechanism-baseline"
        baseline_commit = "0000000000000000000000000000000000000000"
        contract_adr = "docs/adr/0338-vnext-crate-topology-and-host-boundaries.md"
        json_fixtures = []
        rust_test_domains = []
        thresholds = []
        """
    ).lstrip()


def seed_generator_repo(
    root: Path, *, comparison_commit: bool = False
) -> tuple[str | None, str, Path]:
    subprocess.run(["git", "init", "-q"], cwd=root, check=True)
    comparison = None
    if comparison_commit:
        write(root / "README.md", "comparison\n")
        comparison = commit_all(root, "comparison")
    write(root / SOURCE_RELATIVE, SOURCE_TEXT)
    foundation = commit_all(root, "foundation")
    manifest = root / MANIFEST_RELATIVE
    write(manifest, manifest_text())
    return comparison, foundation, manifest


class GenerateVnextMechanismOraclesTests(unittest.TestCase):
    def test_source_ref_preview_matches_write_and_binds_the_commit(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            _, source_ref, manifest = seed_generator_repo(root)
            original = manifest.read_bytes()
            preview = io.StringIO()

            with (
                mock.patch.object(GENERATOR, "_repo_root", return_value=root),
                redirect_stdout(preview),
            ):
                result = GENERATOR.main(
                    [
                        "--manifest",
                        MANIFEST_RELATIVE,
                        "--source-ref",
                        source_ref,
                    ]
                )

            self.assertEqual(0, result)
            self.assertEqual(original, manifest.read_bytes())
            prospective = preview.getvalue()
            self.assertIn(f'baseline_commit = "{source_ref}"', prospective)

            with mock.patch.object(GENERATOR, "_repo_root", return_value=root):
                result = GENERATOR.main(
                    [
                        "--manifest",
                        MANIFEST_RELATIVE,
                        "--source-ref",
                        source_ref,
                        "--write",
                    ]
                )

            self.assertEqual(0, result)
            generated = manifest.read_text(encoding="utf-8")
            self.assertEqual(prospective, generated)
            self.assertIn(GENERATOR.START_MARKER, generated)
            self.assertIn('"stable_contract" = [', generated)

    def test_manifest_path_must_be_canonical_repo_relative_posix(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            _, _, manifest = seed_generator_repo(root)
            aliases = (
                str(manifest),
                f"./{MANIFEST_RELATIVE}",
                "tools//vnext/mechanism_baseline.toml",
                "tools/vnext/../vnext/mechanism_baseline.toml",
                r"tools\vnext\mechanism_baseline.toml",
                "C:/outside/mechanism_baseline.toml",
                f"{MANIFEST_RELATIVE}/",
            )

            for alias in aliases:
                with self.subTest(alias=alias):
                    stdout = io.StringIO()
                    stderr = io.StringIO()
                    with (
                        mock.patch.object(
                            GENERATOR, "_repo_root", return_value=root
                        ),
                        redirect_stdout(stdout),
                        redirect_stderr(stderr),
                    ):
                        result = GENERATOR.main(["--manifest", alias])

                    self.assertEqual(1, result)
                    self.assertEqual("", stdout.getvalue())
                    self.assertIn(
                        "canonical repo-relative POSIX path", stderr.getvalue()
                    )

    def test_manifest_symlink_outside_repo_is_not_published(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            parent = Path(tmp)
            root = parent / "repository"
            root.mkdir()
            outside = parent / "outside"
            outside.mkdir()
            external_manifest = outside / "mechanism_baseline.toml"
            write(external_manifest, minimal_manifest_text())
            manifest_parent = root / "tools"
            manifest_parent.mkdir()
            linked_directory = manifest_parent / "vnext"
            try:
                linked_directory.symlink_to(outside, target_is_directory=True)
            except OSError as error:
                self.skipTest(f"cannot create directory symlink: {error}")
            original = external_manifest.read_bytes()
            stderr = io.StringIO()

            with (
                mock.patch.object(GENERATOR, "_repo_root", return_value=root),
                redirect_stderr(stderr),
            ):
                result = GENERATOR.main(
                    ["--manifest", MANIFEST_RELATIVE, "--write"]
                )

            self.assertEqual(1, result)
            self.assertEqual(original, external_manifest.read_bytes())
            self.assertTrue(linked_directory.is_symlink())
            self.assertIn("must resolve within repository root", stderr.getvalue())

    def test_generated_markers_must_be_unique_and_ordered(self) -> None:
        generated = (
            f"{GENERATOR.START_MARKER}\n"
            "generated = true\n"
            f"{GENERATOR.END_MARKER}\n"
        )
        malformed = (
            (
                f"{GENERATOR.START_MARKER}\n"
                f"{GENERATOR.START_MARKER}\n"
                f"{GENERATOR.END_MARKER}\n"
            ),
            (
                f"{GENERATOR.START_MARKER}\n"
                f"{GENERATOR.END_MARKER}\n"
                f"{GENERATOR.END_MARKER}\n"
            ),
            f"{GENERATOR.END_MARKER}\n{GENERATOR.START_MARKER}\n",
        )

        for text in malformed:
            with self.subTest(text=text):
                with self.assertRaises(RuntimeError):
                    GENERATOR._replace_generated_section(text, generated)

    def test_invalid_prospective_toml_is_not_published(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            _, _, manifest = seed_generator_repo(root)
            write(
                manifest,
                manifest_text(
                    extra=f"""
                    [rust_test_oracles.unit]
                    stable_contract = [{"a" * 64!r}]
                    """
                ),
            )
            original = manifest.read_bytes()
            stderr = io.StringIO()

            with (
                mock.patch.object(GENERATOR, "_repo_root", return_value=root),
                redirect_stderr(stderr),
            ):
                result = GENERATOR.main(
                    ["--manifest", MANIFEST_RELATIVE, "--write"]
                )

            self.assertEqual(1, result)
            self.assertEqual(original, manifest.read_bytes())
            self.assertIn(
                "prospective mechanism manifest is not valid TOML",
                stderr.getvalue(),
            )

    def test_atomic_publish_failure_preserves_the_original_bytes(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            _, _, manifest = seed_generator_repo(root)
            original = manifest.read_bytes()
            stderr = io.StringIO()

            with (
                mock.patch.object(GENERATOR, "_repo_root", return_value=root),
                mock.patch(
                    "os.replace", side_effect=OSError("simulated publish failure")
                ),
                redirect_stderr(stderr),
            ):
                result = GENERATOR.main(
                    ["--manifest", MANIFEST_RELATIVE, "--write"]
                )

            self.assertEqual(1, result)
            self.assertEqual(original, manifest.read_bytes())
            self.assertIn("simulated publish failure", stderr.getvalue())
            self.assertEqual(
                [manifest.name],
                sorted(path.name for path in manifest.parent.iterdir()),
            )

    def test_generator_and_checker_prove_both_git_baseline_stages(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            comparison, foundation, manifest = seed_generator_repo(
                root, comparison_commit=True
            )
            assert comparison is not None

            with mock.patch.object(GENERATOR, "_repo_root", return_value=root):
                result = GENERATOR.main(
                    [
                        "--manifest",
                        MANIFEST_RELATIVE,
                        "--source-ref",
                        foundation,
                        "--write",
                    ]
                )
            self.assertEqual(0, result)
            binding = commit_all(root, "bind mechanism baseline")

            checker = mechanism_checker
            current = tomllib.loads(manifest.read_text(encoding="utf-8"))
            required_ids = checker.RequiredIds(
                fixtures=frozenset(),
                domains=frozenset({"unit"}),
                thresholds=frozenset(),
            )
            with self.assertRaises(mechanism_snapshots.ManifestAbsentAtRef):
                mechanism_snapshots.manifest_at_ref(
                    root, MANIFEST_RELATIVE, comparison
                )
            initial_violations = checker.check_baseline(
                current,
                root=root,
                required_ids=required_ids,
            )
            lineage_violations, baseline = checker._check_baseline_lineage(
                current,
                root=root,
                compare_ref=comparison,
                initial_baseline=True,
            )
            initial_violations.extend(lineage_violations)
            assert baseline is not None
            initial_violations.extend(
                checker._check_initial_baseline_snapshot(
                    current,
                    root=root,
                    baseline_commit=baseline,
                )
            )
            self.assertEqual([], initial_violations)

            write(root / "later.txt", "later\n")
            commit_all(root, "later comparison")
            previous = mechanism_snapshots.manifest_at_ref(
                root, MANIFEST_RELATIVE, binding
            )
            later_violations = checker.check_baseline(
                current,
                root=root,
                previous_manifest=previous,
                required_ids=required_ids,
            )
            lineage_violations, _ = checker._check_baseline_lineage(
                current,
                root=root,
                compare_ref=binding,
                initial_baseline=False,
            )
            later_violations.extend(lineage_violations)
            self.assertEqual([], later_violations)

    def test_binding_rejects_missing_duplicate_or_malformed_assignments(self) -> None:
        source_ref = "a" * 40
        for text, expected in (
            ("kind = \"fret\"\n", "exactly one baseline_commit"),
            (
                'baseline_commit = "old"\nbaseline_commit = "old"\n',
                "exactly one baseline_commit",
            ),
            ('baseline_commit = "old"\n', "canonical full commit SHA"),
        ):
            with self.subTest(text=text):
                with self.assertRaisesRegex(RuntimeError, expected):
                    GENERATOR._bind_baseline_commit(text, source_ref)

    def test_worktree_regeneration_does_not_rebind_the_baseline(self) -> None:
        current = "b" * 40
        text = f'baseline_commit = "{current}"\n'

        self.assertEqual(text, GENERATOR._bind_baseline_commit(text, None))

if __name__ == "__main__":
    unittest.main()
