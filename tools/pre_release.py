#!/usr/bin/env python3
"""Pre-release check runner (cross-platform, canonical entrypoint)."""

from __future__ import annotations

import argparse
import re
import shutil
import subprocess
import sys
from pathlib import Path


COMMIT_SHA_RE = re.compile(r"^(?:[0-9a-f]{40}|[0-9a-f]{64})$")
MECHANISM_BASELINE_PATH = "tools/vnext/mechanism_baseline.toml"


def _repo_root() -> Path:
    return (Path(__file__).resolve().parent / "..").resolve()


def _run_checked(name: str, argv: list[str]) -> None:
    print(f"[pre-release] {name}")
    proc = subprocess.run(argv, check=False)
    if proc.returncode != 0:
        raise SystemExit(f"Step failed: {name} (exit code: {proc.returncode})")


def _resolve_compare_ref(repo_root: Path, compare_ref: str) -> str:
    compare_ref = compare_ref.strip()
    if not compare_ref or set(compare_ref) == {"0"}:
        raise SystemExit("comparison ref is required and cannot be all zeros")

    proc = subprocess.run(
        ["git", "rev-parse", "--verify", f"{compare_ref}^{{commit}}"],
        cwd=repo_root,
        check=False,
        capture_output=True,
        text=True,
    )
    resolved = proc.stdout.strip()
    if proc.returncode != 0 or not resolved:
        detail = proc.stderr.strip()
        suffix = f": {detail}" if detail else ""
        raise SystemExit(f"comparison ref is unavailable: {compare_ref}{suffix}")
    if COMMIT_SHA_RE.fullmatch(resolved) is None:
        raise SystemExit(
            f"comparison ref did not resolve to a commit SHA: {compare_ref}"
        )
    return resolved


def _path_exists_at_ref(repo_root: Path, commit_sha: str, relative_path: str) -> bool:
    proc = subprocess.run(
        ["git", "ls-tree", "--name-only", commit_sha, "--", relative_path],
        cwd=repo_root,
        check=False,
        capture_output=True,
        text=True,
    )
    if proc.returncode != 0:
        detail = proc.stderr.strip()
        suffix = f": {detail}" if detail else ""
        raise SystemExit(f"comparison tree is unavailable at {commit_sha}{suffix}")

    entries = [line for line in proc.stdout.splitlines() if line]
    if not entries:
        return False
    if entries != [relative_path]:
        raise SystemExit(
            "comparison tree returned an unexpected path while probing "
            f"{relative_path}: {entries!r}"
        )
    return True


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument(
        "--compare-ref",
        required=True,
        help=(
            "Git ref used by comparison-controlled architecture gates; it must resolve "
            "to an available commit"
        ),
    )
    parser.add_argument("--skip-fmt", action="store_true")
    parser.add_argument("--skip-clippy", action="store_true")
    parser.add_argument("--skip-nextest", action="store_true")
    parser.add_argument("--skip-icons", action="store_true")
    parser.add_argument("--skip-release-closure", action="store_true")
    parser.add_argument("--skip-portable-time", action="store_true")
    parser.add_argument("--skip-diff-check", action="store_true")
    parser.add_argument(
        "--release-config",
        default="release-plz.toml",
        help="release-plz config path for release closure check (default: release-plz.toml).",
    )
    parser.add_argument(
        "--release-write-order",
        default="docs/release/v0.1.0-publish-order.txt",
        help="Write computed publish order to this path (default: docs/release/v0.1.0-publish-order.txt).",
    )
    parser.add_argument("--release-strict-metadata", action="store_true")
    parser.add_argument("--release-print-publish-commands", action="store_true")
    args = parser.parse_args(argv)

    repo_root = _repo_root()
    py = sys.executable
    compare_ref = _resolve_compare_ref(repo_root, args.compare_ref)
    nextest_available = shutil.which("cargo-nextest") is not None
    mechanism_baseline_exists = _path_exists_at_ref(
        repo_root,
        compare_ref,
        MECHANISM_BASELINE_PATH,
    )

    _run_checked(
        "ADR supersession checker tests",
        [py, str(repo_root / "tools/test_check_adr_supersession.py")],
    )
    _run_checked(
        "Layering checker tests",
        [py, str(repo_root / "tools/test_check_layering.py")],
    )
    _run_checked(
        "Surface policy checker tests",
        [py, str(repo_root / "tools/test_check_surface_policy.py")],
    )
    _run_checked(
        "Legacy surface policy checker tests",
        [py, str(repo_root / "tools/test_legacy_surface_policy.py")],
    )
    _run_checked(
        "Execution surface checker tests",
        [py, str(repo_root / "tools/test_check_execution_surface.py")],
    )
    _run_checked(
        "vNext topology checker tests",
        [py, str(repo_root / "tools/test_check_vnext_topology.py")],
    )
    _run_checked(
        "vNext topology ledger tests",
        [py, str(repo_root / "tools/test_vnext_topology_ledger.py")],
    )
    _run_checked(
        "vNext topology workspace projection tests",
        [py, str(repo_root / "tools/test_vnext_topology_workspace.py")],
    )
    _run_checked(
        "vNext topology reference scanning tests",
        [py, str(repo_root / "tools/test_vnext_topology_references.py")],
    )
    _run_checked(
        "vNext async lifecycle checker tests",
        [py, str(repo_root / "tools/test_check_vnext_async_lifecycle.py")],
    )
    _run_checked(
        "vNext code-retention checker tests",
        [py, str(repo_root / "tools/test_check_code_retention_zones.py")],
    )
    _run_checked(
        "vNext UI boundary checker tests",
        [py, str(repo_root / "tools/test_check_vnext_ui_boundary.py")],
    )
    _run_checked(
        "vNext UI downstream boundary tests",
        [py, str(repo_root / "tools/test_vnext_ui_boundary_downstream.py")],
    )
    _run_checked(
        "vNext authoring contract tests",
        [py, str(repo_root / "tools/test_vnext_authoring.py")],
    )
    _run_checked(
        "vNext facade authoring contract tests",
        [py, str(repo_root / "tools/test_vnext_facade_authoring.py")],
    )
    _run_checked(
        "Fetch pinned GPUI scorecard reference",
        [py, str(repo_root / "tools/fetch_repo_refs.py"), "--zed-only"],
    )
    _run_checked(
        "vNext author scorecard tests",
        [py, str(repo_root / "tools/test_vnext_author_scorecard.py")],
    )
    _run_checked(
        "vNext author scorecard",
        [py, str(repo_root / "tools/check_vnext_author_scorecard.py")],
    )
    _run_checked(
        "vNext mechanism manifest contract tests",
        [
            py,
            str(repo_root / "tools/test_vnext_mechanism_manifest_contract.py"),
        ],
    )
    _run_checked(
        "vNext mechanism snapshot tests",
        [py, str(repo_root / "tools/test_vnext_mechanism_snapshots.py")],
    )
    _run_checked(
        "vNext mechanism Rust discovery tests",
        [py, str(repo_root / "tools/test_vnext_mechanism_rust_tests.py")],
    )
    _run_checked(
        "vNext mechanism checker fact tests",
        [py, str(repo_root / "tools/test_vnext_mechanism_checker.py")],
    )
    _run_checked(
        "vNext mechanism baseline checker tests",
        [py, str(repo_root / "tools/test_check_vnext_mechanism_baseline.py")],
    )
    _run_checked(
        "vNext mechanism oracle generator tests",
        [py, str(repo_root / "tools/test_generate_vnext_mechanism_oracles.py")],
    )
    _run_checked(
        "vNext live-code latency protocol tests",
        [py, str(repo_root / "tools/test_vnext_live_code_protocol.py")],
    )
    _run_checked(
        "vNext live-code latency artifact tests",
        [py, str(repo_root / "tools/test_vnext_live_code_artifacts.py")],
    )
    _run_checked(
        "vNext live-code latency environment tests",
        [py, str(repo_root / "tools/test_vnext_live_code_environment.py")],
    )
    _run_checked(
        "vNext live-code latency runner tests",
        [py, str(repo_root / "tools/test_vnext_live_code_runner.py")],
    )
    _run_checked(
        "vNext live-code latency CLI harness tests",
        [py, str(repo_root / "tools/test_measure_vnext_live_code_latency.py")],
    )
    _run_checked(
        "Consumption profile checker tests",
        [py, str(repo_root / "tools/test_check_consumption_profiles.py")],
    )
    _run_checked(
        "vNext CI wiring tests",
        [py, str(repo_root / "tools/test_vnext_ci_wiring.py")],
    )
    _run_checked(
        "Workstream catalog integrity",
        [py, str(repo_root / "tools/check_workstream_catalog.py")],
    )
    _run_checked(
        "ADR ID uniqueness",
        [py, str(repo_root / "tools/check_adr_numbers.py")],
    )
    _run_checked(
        "ADR supersession graph",
        [py, str(repo_root / "tools/check_adr_supersession.py")],
    )
    _run_checked(
        "vNext package topology",
        [py, str(repo_root / "tools/check_vnext_topology.py")],
    )
    mechanism_args = [
        py,
        str(repo_root / "tools/check_vnext_mechanism_baseline.py"),
        "--compare-ref",
        compare_ref,
    ]
    if not mechanism_baseline_exists:
        mechanism_args.append("--initial-baseline")
    if not args.skip_nextest and nextest_available:
        mechanism_args.append("--verify-compiled-inventory")
    _run_checked("vNext mechanism baseline", mechanism_args)
    _run_checked(
        "Workspace layering policy",
        [py, str(repo_root / "tools/check_layering.py")],
    )
    _run_checked(
        "Surface responsibility policy",
        [
            py,
            str(repo_root / "tools/check_surface_policy.py"),
            "--compare-ref",
            compare_ref,
        ],
    )
    _run_checked(
        "Consumption profiles",
        [py, str(repo_root / "tools/check_consumption_profiles.py")],
    )
    _run_checked(
        "Execution surface policy",
        [py, str(repo_root / "tools/check_execution_surface.py")],
    )
    _run_checked(
        "vNext asynchronous lifecycle policy",
        [py, str(repo_root / "tools/check_vnext_async_lifecycle.py")],
    )
    _run_checked(
        "vNext code-retention zones",
        [py, str(repo_root / "tools/check_code_retention_zones.py")],
    )
    _run_checked(
        "vNext UI boundary policy",
        [py, str(repo_root / "tools/check_vnext_ui_boundary.py")],
    )
    _run_checked(
        "Stringly command parsing policy",
        [py, str(repo_root / "tools/check_stringly_command_parsing.py")],
    )
    _run_checked(
        "Teaching surfaces policy (prefer action helpers)",
        [py, str(repo_root / "tools/gate_no_on_action_in_teaching_surfaces.py")],
    )
    _run_checked(
        "Teaching surfaces policy (default snippets use AppComponentCx)",
        [py, str(repo_root / "tools/gate_no_raw_app_context_in_default_teaching_snippets.py")],
    )
    _run_checked(
        "Fret surface policy (builder-only crate root)",
        [py, str(repo_root / "tools/gate_fret_builder_only_surface.py")],
    )
    _run_checked(
        "Fret launch surface policy (curated root exports)",
        [py, str(repo_root / "tools/gate_fret_launch_surface_contract.py")],
    )
    _run_checked(
        "Fret launch root snapshot policy",
        [py, str(repo_root / "tools/gate_fret_launch_root_surface_snapshot.py")],
    )
    _run_checked(
        "Fret framework launch facade policy (curated manual-assembly exports)",
        [py, str(repo_root / "tools/gate_fret_framework_launch_surface.py")],
    )
    _run_checked(
        "FnDriver example helper policy",
        [py, str(repo_root / "tools/gate_fn_driver_example_naming.py")],
    )
    _run_checked(
        "WinitAppDriver example hook coverage",
        [py, str(repo_root / "tools/gate_winit_driver_example_hook_coverage.py")],
    )
    _run_checked(
        "Teaching surfaces policy (no verbose models_mut action handlers)",
        [py, str(repo_root / "tools/gate_no_models_mut_in_action_handlers.py")],
    )
    _run_checked(
        "State policy (no first-party with_state compatibility alias usage)",
        [py, str(repo_root / "tools/gate_no_first_party_with_state_alias_usage.py")],
    )
    _run_checked(
        "Teaching surfaces policy (only approved advanced on_action_notify cases)",
        [
            py,
            str(repo_root / "tools/gate_only_allowed_on_action_notify_in_teaching_surfaces.py"),
        ],
    )
    _run_checked(
        "Teaching surfaces policy (default local-state path stays on use_local*)",
        [py, str(repo_root / "tools/gate_no_use_state_in_default_teaching_surfaces.py")],
    )
    _run_checked(
        "Teaching surfaces policy (default path avoids explicit notify)",
        [py, str(repo_root / "tools/gate_no_notify_in_default_teaching_surfaces.py")],
    )
    _run_checked(
        "Material3 snackbar default surface policy (prefer action_id)",
        [py, str(repo_root / "tools/gate_material3_snackbar_default_surface.py")],
    )
    _run_checked(
        "Menu default surface policy (prefer action)",
        [py, str(repo_root / "tools/gate_menu_action_default_surfaces.py")],
    )
    _run_checked(
        "Button default surface policy (prefer action)",
        [py, str(repo_root / "tools/gate_button_action_default_surfaces.py")],
    )
    _run_checked(
        "UI Gallery action-capable surface policy (prefer action)",
        [py, str(repo_root / "tools/gate_gallery_action_alias_default_surfaces.py")],
    )
    _run_checked(
        "AI elements shadcn import policy",
        [py, str(repo_root / "tools/gate_fret_ui_ai_curated_shadcn_surfaces.py")],
    )
    _run_checked(
        "Curated internal menu surface policy (prefer action)",
        [py, str(repo_root / "tools/gate_menu_action_curated_internal_surfaces.py")],
    )
    _run_checked(
        "Compat runner default-surface policy",
        [py, str(repo_root / "tools/gate_advanced_driver_default_surface.py")],
    )
    _run_checked(
        "Teaching surfaces policy (no legacy stack helpers)",
        [py, str(repo_root / "tools/gate_no_stack_in_cookbook.py")],
    )
    _run_checked(
        "Teaching surfaces policy (no legacy stack helpers in examples)",
        [py, str(repo_root / "tools/gate_no_stack_in_examples.py")],
    )
    _run_checked(
        "Teaching surfaces policy (no public stack helpers in ui kit)",
        [py, str(repo_root / "tools/gate_no_public_stack_in_ui_kit.py")],
    )

    if not args.skip_portable_time:
        _run_checked(
            "Portable time sources (prefer fret_core::time::Instant)",
            [py, str(repo_root / "tools/check_portable_time.py")],
        )

    if not args.skip_release_closure:
        closure_args = [
            py,
            str(repo_root / "tools/release_closure_check.py"),
            "--config",
            args.release_config,
        ]
        if args.release_write_order:
            closure_args += ["--write-order", args.release_write_order]
        if args.release_print_publish_commands:
            closure_args.append("--print-publish-commands")
        if args.release_strict_metadata:
            closure_args.append("--strict-metadata")
        _run_checked("Release scope closure + publish order", closure_args)

    if not args.skip_icons:
        icon_args = [py, str(repo_root / "tools/pre_release_icons.py")]
        if args.skip_diff_check:
            icon_args.append("--skip-diff-check")
        _run_checked("icons checks", icon_args)

    if not args.skip_fmt:
        _run_checked("cargo fmt --check", ["cargo", "fmt", "--all", "--", "--check"])

    if not args.skip_clippy:
        _run_checked(
            "cargo clippy (workspace, all targets)",
            ["cargo", "clippy", "--workspace", "--all-targets", "--", "-D", "warnings"],
        )

    if not args.skip_nextest:
        if not nextest_available:
            print(
                "[pre-release] warning: cargo-nextest is not installed; falling back to cargo test --workspace"
            )
            _run_checked(
                "cargo test --workspace",
                ["cargo", "test", "--workspace", "--no-fail-fast"],
            )
        else:
            _run_checked(
                "cargo nextest run --workspace",
                ["cargo", "nextest", "run", "--workspace", "--no-fail-fast"],
            )

    print("[pre-release] done")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
