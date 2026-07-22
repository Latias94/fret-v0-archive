#!/usr/bin/env python3

from __future__ import annotations

import importlib.util
import subprocess
import sys
import tomllib
import unittest
from pathlib import Path
from types import ModuleType
from unittest.mock import patch


TOOLS_DIR = Path(__file__).parent
ROOT = TOOLS_DIR.parent


def load_pre_release_module() -> ModuleType:
    path = TOOLS_DIR / "pre_release.py"
    spec = importlib.util.spec_from_file_location("pre_release", path)
    assert spec is not None
    module = importlib.util.module_from_spec(spec)
    assert spec.loader is not None
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


def load_gates_full_module() -> ModuleType:
    path = TOOLS_DIR / "gates_full.py"
    spec = importlib.util.spec_from_file_location("gates_full", path)
    assert spec is not None
    module = importlib.util.module_from_spec(spec)
    assert spec.loader is not None
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


PRE_RELEASE = load_pre_release_module()
GATES_FULL = load_gates_full_module()

EXPECTED_APP_ONLY_PACKAGES = {
    "fret-clip-mask-stress",
    "fret-cookbook",
    "fret-demo",
    "fret-demo-web",
    "fret-devtools",
    "fret-devtools-mcp",
    "fret-devtools-ws",
    "fret-diag-export",
    "fret-diag-scriptgen",
    "fret-editor",
    "fret-examples",
    "fret-examples-imui",
    "fret-first-open",
    "fret-minimal",
    "fret-quad-material-stress",
    "fret-renderdoc",
    "fret-svg-atlas-stress",
    "fret-typography-real-shaping-gates",
    "fret-ui-gallery",
    "fret-ui-gallery-mobile",
    "fret-ui-gallery-web",
    "fretboard-dev",
}


class VnextCiWiringTests(unittest.TestCase):
    def test_manifest_ci_profiles_cover_the_frozen_app_only_set(self) -> None:
        manifest = tomllib.loads(
            (ROOT / "tools/vnext/package_disposition.toml").read_text(encoding="utf-8")
        )
        app_only = {
            name
            for name, package in manifest["packages"].items()
            if package["disposition"] == "app-only"
            and package["migration_state"] == "present"
        }
        covered = {
            package
            for packages in manifest["ci_profiles"].values()
            for package in packages
        }

        self.assertEqual(EXPECTED_APP_ONLY_PACKAGES, app_only)
        self.assertEqual(app_only, covered)

    def test_ci_uses_workspace_clippy_nextest_and_all_app_profiles(self) -> None:
        workflow = (ROOT / ".github/workflows/ci.yml").read_text(encoding="utf-8")
        compact = " ".join(workflow.split())

        self.assertIn(
            "fetch-depth: ${{ runner.os == 'Linux' && '0' || '1' }}",
            workflow,
        )
        self.assertIn(
            "cargo clippy --workspace --all-targets -- -D warnings",
            compact,
        )
        self.assertIn(
            "cargo nextest run --workspace --no-fail-fast",
            compact,
        )
        self.assertIn(
            "python3 tools/check_vnext_mechanism_baseline.py "
            "--verify-compiled-inventory",
            compact,
        )
        for profile in ("native", "web", "mobile"):
            self.assertIn(
                f"python3 tools/check_consumption_profiles.py --ci-profile {profile}",
                compact,
            )
        self.assertIn("not Android or iOS validation", workflow)

    def test_consistency_runs_comparison_gates_with_the_same_resolved_sha(self) -> None:
        workflow = (ROOT / ".github/workflows/consistency-checks.yml").read_text(
            encoding="utf-8"
        )

        self.assertIn("fetch-depth: 0", workflow)
        self.assertIn("python3 tools/test_check_adr_supersession.py", workflow)
        self.assertIn("python3 tools/check_adr_supersession.py", workflow)
        self.assertIn("python3 tools/test_check_surface_policy.py", workflow)
        self.assertIn("python3 tools/test_legacy_surface_policy.py", workflow)
        self.assertIn("python3 tools/test_check_execution_surface.py", workflow)
        self.assertIn("python3 tools/test_check_layering.py", workflow)
        self.assertIn("python3 tools/test_check_vnext_topology.py", workflow)
        self.assertIn("python3 tools/test_vnext_topology_ledger.py", workflow)
        self.assertIn("python3 tools/test_vnext_topology_workspace.py", workflow)
        self.assertIn("python3 tools/test_vnext_topology_references.py", workflow)
        self.assertIn("python3 tools/test_check_vnext_async_lifecycle.py", workflow)
        self.assertIn("python3 tools/check_vnext_async_lifecycle.py", workflow)
        self.assertIn("python3 tools/test_check_code_retention_zones.py", workflow)
        self.assertIn("python3 tools/check_code_retention_zones.py", workflow)
        self.assertIn("python3 tools/test_check_vnext_ui_boundary.py", workflow)
        self.assertIn("python3 tools/check_vnext_ui_boundary.py", workflow)
        self.assertIn(
            "cargo fetch --locked --manifest-path "
            "tools/fixtures/vnext-ui-boundary/Cargo.toml",
            workflow,
        )
        self.assertIn(
            "python3 tools/test_vnext_ui_boundary_downstream.py", workflow
        )
        self.assertIn(
            "cargo fetch --locked --manifest-path "
            "tools/fixtures/vnext-authoring/Cargo.toml",
            workflow,
        )
        self.assertIn("python3 tools/test_vnext_authoring.py", workflow)
        self.assertIn(
            "cargo fetch --locked --manifest-path "
            "tools/fixtures/vnext-facade-authoring/Cargo.toml",
            workflow,
        )
        self.assertIn("python3 tools/test_vnext_facade_authoring.py", workflow)
        self.assertIn(
            "cargo fetch --locked --manifest-path "
            "tools/vnext/author_scorecard/Cargo.toml",
            workflow,
        )
        self.assertIn(
            "cargo fetch --locked --manifest-path "
            "tools/fixtures/vnext-author-scorecard/fret/Cargo.toml",
            workflow,
        )
        fetch_reference = "python3 tools/fetch_repo_refs.py --zed-only"
        self.assertIn(fetch_reference, workflow)
        self.assertLess(
            workflow.index(fetch_reference),
            workflow.index("python3 tools/test_vnext_author_scorecard.py"),
        )
        self.assertIn("python3 tools/test_vnext_author_scorecard.py", workflow)
        self.assertIn("python3 tools/check_vnext_author_scorecard.py", workflow)
        self.assertIn(
            "python3 tools/test_vnext_mechanism_manifest_contract.py", workflow
        )
        self.assertIn("python3 tools/test_vnext_mechanism_snapshots.py", workflow)
        self.assertIn("python3 tools/test_vnext_mechanism_rust_tests.py", workflow)
        self.assertIn("python3 tools/test_vnext_mechanism_checker.py", workflow)
        self.assertIn("python3 tools/test_check_vnext_mechanism_baseline.py", workflow)
        self.assertIn("python3 tools/test_generate_vnext_mechanism_oracles.py", workflow)
        self.assertIn("python3 tools/test_vnext_live_code_protocol.py", workflow)
        self.assertIn("python3 tools/test_vnext_live_code_artifacts.py", workflow)
        self.assertIn("python3 tools/test_vnext_live_code_environment.py", workflow)
        self.assertIn("python3 tools/test_vnext_live_code_runner.py", workflow)
        self.assertIn("python3 tools/test_measure_vnext_live_code_latency.py", workflow)
        self.assertIn("python3 tools/check_vnext_topology.py", workflow)
        self.assertIn("Resolve architecture comparison base", workflow)
        self.assertIn('git rev-parse --verify "${candidate}^{commit}"', workflow)
        self.assertIn(
            'python3 tools/check_surface_policy.py --compare-ref "$COMPARISON_SHA"',
            workflow,
        )
        self.assertIn(
            'mechanism_args=(--compare-ref "$COMPARISON_SHA")',
            workflow,
        )
        self.assertIn(
            'python3 tools/check_vnext_mechanism_baseline.py "${mechanism_args[@]}"',
            workflow,
        )
        self.assertEqual(2, workflow.count('--compare-ref "$COMPARISON_SHA"'))

    def test_consistency_only_bootstraps_an_absent_mechanism_baseline(self) -> None:
        workflow = (ROOT / ".github/workflows/consistency-checks.yml").read_text(
            encoding="utf-8"
        )
        policies = workflow.split(
            "      - name: Check comparison-controlled architecture policies",
            maxsplit=1,
        )[1].split("\n      - name:", maxsplit=1)[0]

        self.assertIn(
            'git ls-tree --name-only "$COMPARISON_SHA" -- '
            "tools/vnext/mechanism_baseline.toml",
            policies,
        )
        self.assertIn('if [[ -z "$mechanism_baseline_entry" ]]; then', policies)
        self.assertIn('mechanism_args+=(--initial-baseline)', policies)
        self.assertNotIn(
            'check_surface_policy.py --initial-baseline',
            policies,
        )
        self.assertNotIn(
            'check_vnext_mechanism_baseline.py --compare-ref '
            '"$COMPARISON_SHA" --initial-baseline',
            policies,
        )

    def test_consistency_fails_closed_without_an_available_comparison_sha(self) -> None:
        workflow = (ROOT / ".github/workflows/consistency-checks.yml").read_text(
            encoding="utf-8"
        )
        resolver = workflow.split(
            "      - name: Resolve architecture comparison base", maxsplit=1
        )[1].split("\n      - name:", maxsplit=1)[0]

        self.assertIn(
            'if [[ -z "$candidate" ]] || [[ "$candidate" =~ ^0+$ ]]; then',
            resolver,
        )
        self.assertIn("::error::architecture comparison base is required", resolver)
        self.assertIn("git rev-parse --verify", resolver)
        self.assertIn("::error::architecture comparison base unavailable", resolver)
        self.assertGreaterEqual(resolver.count("exit 1"), 2)
        self.assertNotIn("available=false", resolver)

    def test_pre_release_requires_a_comparison_ref(self) -> None:
        with patch.object(PRE_RELEASE, "_run_checked") as run_checked:
            with self.assertRaises(SystemExit) as raised:
                PRE_RELEASE.main(
                    [
                        "--skip-fmt",
                        "--skip-clippy",
                        "--skip-nextest",
                        "--skip-icons",
                        "--skip-release-closure",
                        "--skip-portable-time",
                    ]
                )

        self.assertEqual(2, raised.exception.code)
        run_checked.assert_not_called()

    def test_pre_release_rejects_an_unavailable_comparison_ref(self) -> None:
        failed = subprocess.CompletedProcess(
            args=["git", "rev-parse"], returncode=1, stdout="", stderr="unknown revision"
        )
        with patch.object(PRE_RELEASE.subprocess, "run", return_value=failed):
            with self.assertRaisesRegex(SystemExit, "comparison ref is unavailable"):
                PRE_RELEASE._resolve_compare_ref(ROOT, "missing-ref")

    def test_pre_release_rejects_empty_and_all_zero_comparison_refs(self) -> None:
        with patch.object(PRE_RELEASE.subprocess, "run") as run:
            for invalid in ("", "   ", "0" * 40, "0" * 64):
                with self.subTest(invalid=invalid):
                    with self.assertRaisesRegex(
                        SystemExit, "comparison ref is required"
                    ):
                        PRE_RELEASE._resolve_compare_ref(ROOT, invalid)

        run.assert_not_called()

    def test_pre_release_normalizes_comparison_ref_to_an_object_id(self) -> None:
        resolved = "a" * 40
        success = subprocess.CompletedProcess(
            args=["git", "rev-parse"], returncode=0, stdout=f"{resolved}\n", stderr=""
        )
        with patch.object(PRE_RELEASE.subprocess, "run", return_value=success):
            self.assertEqual(
                resolved,
                PRE_RELEASE._resolve_compare_ref(ROOT, "requested-ref"),
            )

        malformed = subprocess.CompletedProcess(
            args=["git", "rev-parse"], returncode=0, stdout="not-a-sha\n", stderr=""
        )
        with patch.object(PRE_RELEASE.subprocess, "run", return_value=malformed):
            with self.assertRaisesRegex(SystemExit, "did not resolve to a commit SHA"):
                PRE_RELEASE._resolve_compare_ref(ROOT, "requested-ref")

    def test_pre_release_fails_closed_when_comparison_tree_cannot_be_read(self) -> None:
        failed = subprocess.CompletedProcess(
            args=["git", "ls-tree"], returncode=128, stdout="", stderr="bad tree"
        )
        with patch.object(PRE_RELEASE.subprocess, "run", return_value=failed):
            with self.assertRaisesRegex(SystemExit, "comparison tree is unavailable"):
                PRE_RELEASE._path_exists_at_ref(
                    ROOT,
                    "a" * 40,
                    "tools/vnext/mechanism_baseline.toml",
                )

    def test_gates_full_requires_comparison_ref_when_running_pre_release(self) -> None:
        with patch.object(GATES_FULL, "_run_checked") as run_checked:
            with self.assertRaises(SystemExit) as raised:
                GATES_FULL.main(["--skip-web-goldens"])

        self.assertEqual(2, raised.exception.code)
        run_checked.assert_not_called()

    def test_gates_full_forwards_comparison_ref_to_pre_release(self) -> None:
        calls: list[tuple[str, list[str]]] = []

        with patch.object(
            GATES_FULL,
            "_run_checked",
            side_effect=lambda name, argv: calls.append((name, argv)),
        ):
            result = GATES_FULL.main(
                [
                    "--compare-ref",
                    "requested-comparison-ref",
                    "--skip-web-goldens",
                ]
            )

        self.assertEqual(0, result)
        self.assertEqual(1, len(calls))
        self.assertEqual(
            [
                sys.executable,
                str(ROOT / "tools/pre_release.py"),
                "--compare-ref",
                "requested-comparison-ref",
                "--skip-icons",
            ],
            calls[0][1],
        )

    def test_gates_full_skip_pre_release_does_not_require_comparison_ref(self) -> None:
        with patch.object(GATES_FULL, "_run_checked") as run_checked:
            result = GATES_FULL.main(
                ["--skip-pre-release", "--skip-web-goldens"]
            )

        self.assertEqual(0, result)
        run_checked.assert_not_called()

    def test_pre_release_dispatches_vnext_gates_and_workspace_nextest(self) -> None:
        calls: list[tuple[str, list[str]]] = []

        def record(name: str, argv: list[str]) -> None:
            calls.append((name, argv))

        with patch.object(PRE_RELEASE, "_run_checked", side_effect=record), patch.object(
            PRE_RELEASE.shutil, "which", return_value="/usr/bin/cargo-nextest"
        ), patch.object(
            PRE_RELEASE, "_resolve_compare_ref", return_value="a" * 40
        ) as resolve_compare_ref, patch.object(
            PRE_RELEASE, "_path_exists_at_ref", return_value=False
        ) as path_exists:
            result = PRE_RELEASE.main(
                [
                    "--compare-ref",
                    "requested-comparison-ref",
                    "--skip-fmt",
                    "--skip-clippy",
                    "--skip-icons",
                    "--skip-release-closure",
                    "--skip-portable-time",
                ]
            )

        self.assertEqual(0, result)
        resolve_compare_ref.assert_called_once_with(ROOT, "requested-comparison-ref")
        path_exists.assert_called_once_with(
            ROOT,
            "a" * 40,
            "tools/vnext/mechanism_baseline.toml",
        )
        by_name = dict(calls)
        py = sys.executable
        self.assertEqual(
            [py, str(ROOT / "tools/test_check_adr_supersession.py")],
            by_name["ADR supersession checker tests"],
        )
        self.assertEqual(
            [py, str(ROOT / "tools/check_adr_supersession.py")],
            by_name["ADR supersession graph"],
        )
        self.assertEqual(
            [py, str(ROOT / "tools/test_check_surface_policy.py")],
            by_name["Surface policy checker tests"],
        )
        self.assertEqual(
            [py, str(ROOT / "tools/test_legacy_surface_policy.py")],
            by_name["Legacy surface policy checker tests"],
        )
        self.assertEqual(
            [py, str(ROOT / "tools/test_check_execution_surface.py")],
            by_name["Execution surface checker tests"],
        )
        self.assertEqual(
            [py, str(ROOT / "tools/test_check_vnext_topology.py")],
            by_name["vNext topology checker tests"],
        )
        self.assertEqual(
            [py, str(ROOT / "tools/test_vnext_topology_ledger.py")],
            by_name["vNext topology ledger tests"],
        )
        self.assertEqual(
            [py, str(ROOT / "tools/test_vnext_topology_workspace.py")],
            by_name["vNext topology workspace projection tests"],
        )
        self.assertEqual(
            [py, str(ROOT / "tools/test_vnext_topology_references.py")],
            by_name["vNext topology reference scanning tests"],
        )
        self.assertEqual(
            [py, str(ROOT / "tools/test_check_vnext_async_lifecycle.py")],
            by_name["vNext async lifecycle checker tests"],
        )
        self.assertEqual(
            [py, str(ROOT / "tools/test_check_code_retention_zones.py")],
            by_name["vNext code-retention checker tests"],
        )
        self.assertEqual(
            [py, str(ROOT / "tools/test_check_vnext_ui_boundary.py")],
            by_name["vNext UI boundary checker tests"],
        )
        self.assertEqual(
            [py, str(ROOT / "tools/test_vnext_ui_boundary_downstream.py")],
            by_name["vNext UI downstream boundary tests"],
        )
        self.assertEqual(
            [py, str(ROOT / "tools/test_vnext_authoring.py")],
            by_name["vNext authoring contract tests"],
        )
        self.assertEqual(
            [py, str(ROOT / "tools/test_vnext_facade_authoring.py")],
            by_name["vNext facade authoring contract tests"],
        )
        self.assertEqual(
            [py, str(ROOT / "tools/fetch_repo_refs.py"), "--zed-only"],
            by_name["Fetch pinned GPUI scorecard reference"],
        )
        self.assertEqual(
            [py, str(ROOT / "tools/test_vnext_author_scorecard.py")],
            by_name["vNext author scorecard tests"],
        )
        self.assertEqual(
            [
                py,
                str(ROOT / "tools/check_vnext_author_scorecard.py"),
            ],
            by_name["vNext author scorecard"],
        )
        self.assertEqual(
            [py, str(ROOT / "tools/check_vnext_async_lifecycle.py")],
            by_name["vNext asynchronous lifecycle policy"],
        )
        self.assertEqual(
            [py, str(ROOT / "tools/check_code_retention_zones.py")],
            by_name["vNext code-retention zones"],
        )
        self.assertEqual(
            [py, str(ROOT / "tools/check_vnext_ui_boundary.py")],
            by_name["vNext UI boundary policy"],
        )
        self.assertEqual(
            [
                py,
                str(
                    ROOT
                    / "tools/test_vnext_mechanism_manifest_contract.py"
                ),
            ],
            by_name["vNext mechanism manifest contract tests"],
        )
        self.assertEqual(
            [py, str(ROOT / "tools/test_vnext_mechanism_snapshots.py")],
            by_name["vNext mechanism snapshot tests"],
        )
        self.assertEqual(
            [py, str(ROOT / "tools/test_vnext_mechanism_rust_tests.py")],
            by_name["vNext mechanism Rust discovery tests"],
        )
        self.assertEqual(
            [py, str(ROOT / "tools/test_vnext_mechanism_checker.py")],
            by_name["vNext mechanism checker fact tests"],
        )
        self.assertEqual(
            [py, str(ROOT / "tools/test_check_vnext_mechanism_baseline.py")],
            by_name["vNext mechanism baseline checker tests"],
        )
        self.assertEqual(
            [py, str(ROOT / "tools/test_generate_vnext_mechanism_oracles.py")],
            by_name["vNext mechanism oracle generator tests"],
        )
        self.assertEqual(
            [py, str(ROOT / "tools/test_vnext_live_code_protocol.py")],
            by_name["vNext live-code latency protocol tests"],
        )
        self.assertEqual(
            [py, str(ROOT / "tools/test_vnext_live_code_artifacts.py")],
            by_name["vNext live-code latency artifact tests"],
        )
        self.assertEqual(
            [py, str(ROOT / "tools/test_vnext_live_code_environment.py")],
            by_name["vNext live-code latency environment tests"],
        )
        self.assertEqual(
            [py, str(ROOT / "tools/test_vnext_live_code_runner.py")],
            by_name["vNext live-code latency runner tests"],
        )
        self.assertEqual(
            [py, str(ROOT / "tools/test_measure_vnext_live_code_latency.py")],
            by_name["vNext live-code latency CLI harness tests"],
        )
        self.assertEqual(
            [py, str(ROOT / "tools/check_vnext_topology.py")],
            by_name["vNext package topology"],
        )
        self.assertEqual(
            [
                py,
                str(ROOT / "tools/check_vnext_mechanism_baseline.py"),
                "--compare-ref",
                "a" * 40,
                "--initial-baseline",
                "--verify-compiled-inventory",
            ],
            by_name["vNext mechanism baseline"],
        )
        self.assertEqual(
            [
                py,
                str(ROOT / "tools/check_surface_policy.py"),
                "--compare-ref",
                "a" * 40,
            ],
            by_name["Surface responsibility policy"],
        )
        self.assertEqual(
            ["cargo", "nextest", "run", "--workspace", "--no-fail-fast"],
            by_name["cargo nextest run --workspace"],
        )

    def test_pre_release_does_not_bootstrap_an_existing_mechanism_baseline(
        self,
    ) -> None:
        calls: list[tuple[str, list[str]]] = []

        with patch.object(
            PRE_RELEASE,
            "_run_checked",
            side_effect=lambda name, argv: calls.append((name, argv)),
        ), patch.object(
            PRE_RELEASE.shutil, "which", return_value="/usr/bin/cargo-nextest"
        ), patch.object(
            PRE_RELEASE, "_resolve_compare_ref", return_value="b" * 40
        ), patch.object(
            PRE_RELEASE, "_path_exists_at_ref", return_value=True
        ):
            result = PRE_RELEASE.main(
                [
                    "--compare-ref",
                    "requested-comparison-ref",
                    "--skip-fmt",
                    "--skip-clippy",
                    "--skip-nextest",
                    "--skip-icons",
                    "--skip-release-closure",
                    "--skip-portable-time",
                ]
            )

        self.assertEqual(0, result)
        by_name = dict(calls)
        self.assertEqual(
            [
                sys.executable,
                str(ROOT / "tools/check_vnext_mechanism_baseline.py"),
                "--compare-ref",
                "b" * 40,
            ],
            by_name["vNext mechanism baseline"],
        )


if __name__ == "__main__":
    unittest.main()
