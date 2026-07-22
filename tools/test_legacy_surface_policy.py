#!/usr/bin/env python3

from __future__ import annotations

import importlib.util
import subprocess
import sys
import tempfile
import textwrap
import tomllib
import unittest
from collections import Counter
from pathlib import Path
from types import ModuleType
from unittest.mock import patch

TOOLS_DIR = Path(__file__).parent
if str(TOOLS_DIR) not in sys.path:
    sys.path.insert(0, str(TOOLS_DIR))

import _gate_lib as gate_lib
from vnext import legacy_surface_v3 as active_legacy_surface


def load_surface_policy_module() -> ModuleType:
    path = Path(__file__).with_name("check_surface_policy.py")
    spec = importlib.util.spec_from_file_location("check_surface_policy", path)
    assert spec is not None
    module = importlib.util.module_from_spec(spec)
    assert spec.loader is not None
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


def load_legacy_generator_module() -> ModuleType:
    path = Path(__file__).with_name("generate_legacy_surface_baseline.py")
    spec = importlib.util.spec_from_file_location("generate_legacy_surface_baseline", path)
    assert spec is not None
    module = importlib.util.module_from_spec(spec)
    assert spec.loader is not None
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


def load_active_checkpoint_generator_module() -> ModuleType:
    path = TOOLS_DIR / "vnext/generate_legacy_surface_checkpoint.py"
    spec = importlib.util.spec_from_file_location(
        "generate_legacy_surface_checkpoint", path
    )
    assert spec is not None
    module = importlib.util.module_from_spec(spec)
    assert spec.loader is not None
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


def load_active_checkpoint_shrinker_module() -> ModuleType:
    path = TOOLS_DIR / "vnext/shrink_legacy_surface_checkpoint.py"
    spec = importlib.util.spec_from_file_location(
        "shrink_legacy_surface_checkpoint", path
    )
    assert spec is not None
    module = importlib.util.module_from_spec(spec)
    assert spec.loader is not None
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


POLICY = load_surface_policy_module()
GENERATOR = load_legacy_generator_module()
ACTIVE_CHECKPOINT_GENERATOR = load_active_checkpoint_generator_module()
ACTIVE_CHECKPOINT_SHRINKER = load_active_checkpoint_shrinker_module()


def write(path: Path, text: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(textwrap.dedent(text).lstrip(), encoding="utf-8")


def init_git_repository(root: Path) -> None:
    subprocess.run(["git", "init", "-q"], cwd=root, check=True)
    subprocess.run(
        ["git", "config", "user.email", "fret-test@example.invalid"],
        cwd=root,
        check=True,
    )
    subprocess.run(
        ["git", "config", "user.name", "Fret Test"],
        cwd=root,
        check=True,
    )


def git_output(root: Path, *args: str) -> str:
    completed = subprocess.run(
        ["git", *args],
        cwd=root,
        check=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )
    return completed.stdout.strip()


def prepare_legacy_baseline_repository(root: Path) -> tuple[str, str]:
    root.mkdir(parents=True, exist_ok=True)
    init_git_repository(root)
    source = "fn original() { let _state: LocalState<u8>; }"
    write(root / "crates/demo/src/lib.rs", source)
    subprocess.run(["git", "add", "crates/demo/src/lib.rs"], cwd=root, check=True)
    subprocess.run(["git", "commit", "-qm", "baseline"], cwd=root, check=True)
    commit = git_output(root, "rev-parse", "HEAD")
    write(
        root / "tools/vnext/package_disposition.toml",
        """
        [packages.demo]
        path = "crates/demo"
        """,
    )
    return commit, source


def legacy_ledger(
    *,
    roots: list[tuple[str, str]],
    allowances: list[tuple[str, str, str, int, int]],
    fingerprints: dict[
        tuple[str, str, str], tuple[list[str], list[str]]
    ] | None = None,
) -> dict[str, object]:
    entries: list[dict[str, object]] = []
    for root, path, rule, baseline, allowance in allowances:
        key = (root, path, rule)
        if fingerprints is not None and key in fingerprints:
            baseline_fingerprints, allowance_fingerprints = fingerprints[key]
        else:
            baseline_fingerprints = [
                POLICY.legacy_surface.callsite_fingerprint(
                    rule,
                    f"synthetic baseline callsite {index}",
                    rule,
                )
                for index in range(baseline)
            ]
            allowance_fingerprints = list(baseline_fingerprints[:allowance])
            allowance_fingerprints.extend(
                POLICY.legacy_surface.callsite_fingerprint(
                    rule,
                    f"synthetic allowance callsite {index}",
                    rule,
                )
                for index in range(len(allowance_fingerprints), allowance)
            )
        entries.append(
            {
                "root": root,
                "path": path,
                "rule": rule,
                "baseline": baseline,
                "allowance": allowance,
                "baseline_fingerprints": sorted(baseline_fingerprints),
                "allowance_fingerprints": sorted(allowance_fingerprints),
            }
        )
    return {
        "schema_version": POLICY.legacy_surface.SCHEMA_VERSION,
        "scanner_contract_version": POLICY.legacy_surface.SCANNER_CONTRACT_VERSION,
        "baseline_commit": "a" * 40,
        "scanner_contract_sha256": POLICY.legacy_surface.scanner_contract_digest(),
        "roots": [{"path": path, "state": state} for path, state in roots],
        "allowances": entries,
    }


def write_pending_active_contract(root: Path, transition_compare: str) -> None:
    write(
        root / active_legacy_surface.CONTRACT_RELATIVE_PATH,
        f"""
        schema_version = {active_legacy_surface.ACTIVE_CONTRACT_SCHEMA_VERSION}
        mode = {active_legacy_surface.PENDING_TRANSITION_MODE!r}
        scanner_contract_version = {active_legacy_surface.SCANNER_CONTRACT_VERSION}
        scanner_contract_sha256 = {active_legacy_surface.scanner_contract_digest()!r}
        transition = {active_legacy_surface.TRANSITION_ID!r}
        transition_compare_commit = {transition_compare!r}
        """,
    )


def prepare_active_transition_repository(root: Path) -> tuple[str, dict[str, object]]:
    root.mkdir(parents=True, exist_ok=True)
    init_git_repository(root)
    write(
        root / "tools/vnext/package_disposition.toml",
        """
        [packages.demo]
        path = "crates/demo"
        """,
    )
    write(
        root / "crates/demo/src/lib.rs",
        "fn original() { let state: LocalState<u8> = make_state(); consume(state); }",
    )
    subprocess.run(["git", "add", "."], cwd=root, check=True)
    subprocess.run(["git", "commit", "-qm", "legacy baseline"], cwd=root, check=True)
    baseline = git_output(root, "rev-parse", "HEAD")
    write(
        root / POLICY.legacy_surface.LEDGER_RELATIVE_PATH,
        POLICY.legacy_surface.render_initial_ledger(root, baseline),
    )
    subprocess.run(["git", "add", "."], cwd=root, check=True)
    subprocess.run(["git", "commit", "-qm", "transition compare"], cwd=root, check=True)
    transition_compare = git_output(root, "rev-parse", "HEAD")
    return (
        transition_compare,
        POLICY.legacy_surface.load_ledger(
            root / POLICY.legacy_surface.LEDGER_RELATIVE_PATH
        ),
    )


def prepare_active_checkpoint_repository(
    root: Path,
) -> tuple[str, str, list[active_legacy_surface.ActiveObservation]]:
    root.mkdir(parents=True, exist_ok=True)
    init_git_repository(root)
    write(
        root / "crates/demo/src/lib.rs",
        "fn render() { let state: LocalState<u8> = make_state(); consume(state); }",
    )
    write(
        root / "tools/vnext/package_disposition.toml",
        """
        [packages.demo]
        path = "crates/demo"
        """,
    )
    subprocess.run(["git", "add", "."], cwd=root, check=True)
    subprocess.run(["git", "commit", "-qm", "legacy baseline"], cwd=root, check=True)
    baseline = git_output(root, "rev-parse", "HEAD")
    write(
        root / POLICY.legacy_surface.LEDGER_RELATIVE_PATH,
        POLICY.legacy_surface.render_initial_ledger(root, baseline),
    )
    subprocess.run(["git", "add", "."], cwd=root, check=True)
    subprocess.run(["git", "commit", "-qm", "transition compare"], cwd=root, check=True)
    transition_compare = git_output(root, "rev-parse", "HEAD")
    write_pending_active_contract(root, transition_compare)
    subprocess.run(["git", "add", "."], cwd=root, check=True)
    subprocess.run(["git", "commit", "-qm", "u7 checkpoint"], cwd=root, check=True)
    checkpoint = git_output(root, "rev-parse", "HEAD")
    _, observations = active_legacy_surface.scan_checkpoint_observations_at_commit(
        POLICY.legacy_surface,
        root,
        checkpoint,
        {"crates/demo"},
    )
    write(
        root / active_legacy_surface.CHECKPOINT_LEDGER_RELATIVE_PATH,
        ACTIVE_CHECKPOINT_GENERATOR.render_checkpoint_ledger(checkpoint, observations),
    )
    write(
        root / active_legacy_surface.CONTRACT_RELATIVE_PATH,
        ACTIVE_CHECKPOINT_GENERATOR.render_checkpoint_contract(checkpoint),
    )
    return transition_compare, checkpoint, observations


class LegacySurfaceAllowanceTests(unittest.TestCase):
    def check(
        self,
        root: Path,
        ledger: dict[str, object],
        *,
        required_roots: set[str] | None = None,
        compare_ledger: dict[str, object] | None = None,
    ):
        return POLICY.legacy_surface.check_ledger(
            root,
            ledger,
            required_roots=(
                required_roots if required_roots is not None else {"crates/demo"}
            ),
            compare_ledger=compare_ledger,
        )

    def test_exact_file_rule_allowance_passes(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write(root / "crates/demo/src/lib.rs", "fn render(_: &mut AppUi<'_, '_>) {}")
            ledger = legacy_ledger(
                roots=[("crates/demo", "coexisting")],
                allowances=[
                    (
                        "crates/demo",
                        "crates/demo/src/lib.rs",
                        "authoring.app-ui",
                        1,
                        1,
                    )
                ],
                fingerprints={
                    (
                        "crates/demo",
                        "crates/demo/src/lib.rs",
                        "authoring.app-ui",
                    ): (
                        [
                            POLICY.legacy_surface.callsite_fingerprint(
                                "authoring.app-ui",
                                "fn render(_: &mut AppUi<'_, '_>) {}",
                                "AppUi<",
                            )
                        ],
                        [
                            POLICY.legacy_surface.callsite_fingerprint(
                                "authoring.app-ui",
                                "fn render(_: &mut AppUi<'_, '_>) {}",
                                "AppUi<",
                            )
                        ],
                    )
                },
            )

            self.assertEqual([], self.check(root, ledger))

    def test_new_old_surface_use_exceeding_allowance_fails(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write(
                root / "crates/demo/src/lib.rs",
                "fn a(_: &mut AppUi<'_, '_>) {}\nfn b(_: &mut AppUi<'_, '_>) {}",
            )
            ledger = legacy_ledger(
                roots=[("crates/demo", "coexisting")],
                allowances=[
                    (
                        "crates/demo",
                        "crates/demo/src/lib.rs",
                        "authoring.app-ui",
                        1,
                        1,
                    )
                ],
            )

            violations = self.check(root, ledger)

            self.assertIn("legacy-surface-observed-count", {v.rule for v in violations})

    def test_deletion_without_shrinking_allowance_fails(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write(root / "crates/demo/src/lib.rs", "pub struct View;")
            ledger = legacy_ledger(
                roots=[("crates/demo", "coexisting")],
                allowances=[
                    (
                        "crates/demo",
                        "crates/demo/src/lib.rs",
                        "authoring.app-ui",
                        1,
                        1,
                    )
                ],
            )

            violations = self.check(root, ledger)

            self.assertIn("legacy-surface-observed-count", {v.rule for v in violations})

    def test_allowance_cannot_exceed_frozen_baseline(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write(root / "crates/demo/src/lib.rs", "LocalState<u8> LocalState<u16>")
            ledger = legacy_ledger(
                roots=[("crates/demo", "coexisting")],
                allowances=[
                    (
                        "crates/demo",
                        "crates/demo/src/lib.rs",
                        "state.local-state",
                        1,
                        2,
                    )
                ],
            )

            violations = self.check(root, ledger)

            self.assertIn("legacy-surface-baseline-growth", {v.rule for v in violations})

    def test_migrated_root_requires_zero_observation_and_allowance(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write(root / "crates/demo/src/lib.rs", "use fret_ui::UiHost;")
            ledger = legacy_ledger(
                roots=[("crates/demo", "migrated")],
                allowances=[
                    (
                        "crates/demo",
                        "crates/demo/src/lib.rs",
                        "host.ui-host",
                        1,
                        1,
                    )
                ],
            )

            violations = self.check(root, ledger)
            rules = {v.rule for v in violations}

            self.assertIn("legacy-surface-migrated-root", rules)
            self.assertIn("legacy-surface-migrated-allowance", rules)

    def test_rule_counts_cannot_trade_model_for_plugin(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write(root / "crates/demo/src/lib.rs", "pub struct PluginRegistrar;")
            ledger = legacy_ledger(
                roots=[("crates/demo", "coexisting")],
                allowances=[
                    (
                        "crates/demo",
                        "crates/demo/src/lib.rs",
                        "state.model",
                        1,
                        1,
                    ),
                    (
                        "crates/demo",
                        "crates/demo/src/lib.rs",
                        "extension.plugin-registrar",
                        0,
                        0,
                    ),
                ],
            )

            violations = self.check(root, ledger)

            self.assertGreaterEqual(
                sum(v.rule == "legacy-surface-observed-count" for v in violations),
                2,
            )

    def test_same_rule_count_cannot_replace_a_frozen_callsite(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write(
                root / "crates/demo/src/lib.rs",
                "fn replacement() { let _state: LocalState<u8>; }",
            )
            ledger = legacy_ledger(
                roots=[("crates/demo", "coexisting")],
                allowances=[
                    (
                        "crates/demo",
                        "crates/demo/src/lib.rs",
                        "state.local-state",
                        1,
                        1,
                    )
                ],
                fingerprints={
                    (
                        "crates/demo",
                        "crates/demo/src/lib.rs",
                        "state.local-state",
                    ): (
                        [
                            POLICY.legacy_surface.callsite_fingerprint(
                                "state.local-state",
                                "fn original() { let _state: LocalState<u8>; }",
                                "LocalState",
                            )
                        ],
                        [
                            POLICY.legacy_surface.callsite_fingerprint(
                                "state.local-state",
                                "fn original() { let _state: LocalState<u8>; }",
                                "LocalState",
                            )
                        ],
                    )
                },
            )

            violations = self.check(root, ledger)

            self.assertIn("legacy-surface-callsite-replaced", {v.rule for v in violations})

    def test_compare_ref_rejects_allowance_growth_and_baseline_edits(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write(root / "crates/demo/src/lib.rs", "LocalState<u8> LocalState<u16>")
            base = legacy_ledger(
                roots=[("crates/demo", "coexisting")],
                allowances=[
                    (
                        "crates/demo",
                        "crates/demo/src/lib.rs",
                        "state.local-state",
                        1,
                        1,
                    )
                ],
            )
            current = legacy_ledger(
                roots=[("crates/demo", "coexisting")],
                allowances=[
                    (
                        "crates/demo",
                        "crates/demo/src/lib.rs",
                        "state.local-state",
                        2,
                        2,
                    )
                ],
            )

            violations = self.check(root, current, compare_ledger=base)
            rules = {v.rule for v in violations}

            self.assertIn("legacy-surface-allowance-growth", rules)
            self.assertIn("legacy-surface-baseline-edited", rules)

    def test_compare_ref_rejects_reintroducing_a_deleted_baseline_callsite(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            source = "fn old() { let _state: LocalState<u8>; }"
            write(root / "crates/demo/src/lib.rs", source)
            key = ("crates/demo", "crates/demo/src/lib.rs", "state.local-state")
            fingerprint = POLICY.legacy_surface.callsite_fingerprint(
                "state.local-state",
                source,
                "LocalState",
            )
            base = legacy_ledger(
                roots=[("crates/demo", "coexisting")],
                allowances=[(*key, 1, 0)],
                fingerprints={key: ([fingerprint], [])},
            )
            current = legacy_ledger(
                roots=[("crates/demo", "coexisting")],
                allowances=[(*key, 1, 1)],
                fingerprints={key: ([fingerprint], [fingerprint])},
            )

            violations = self.check(root, current, compare_ledger=base)
            rules = {v.rule for v in violations}

            self.assertIn("legacy-surface-allowance-growth", rules)
            self.assertIn("legacy-surface-allowance-fingerprint-growth", rules)

    def test_baseline_commit_must_be_a_full_lowercase_sha(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            ledger = legacy_ledger(roots=[("crates/demo", "migrated")], allowances=[])
            ledger["baseline_commit"] = "HEAD"

            violations = self.check(root, ledger)

            self.assertIn("legacy-surface-schema", {v.rule for v in violations})

    def test_migrated_state_cannot_roll_back(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            base = legacy_ledger(roots=[("crates/demo", "migrated")], allowances=[])
            current = legacy_ledger(roots=[("crates/demo", "coexisting")], allowances=[])

            violations = self.check(root, current, compare_ledger=base)

            self.assertIn("legacy-surface-state-rollback", {v.rule for v in violations})

    def test_new_root_must_start_migrated_and_zero(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write(root / "crates/new/src/lib.rs", "pub struct PluginRegistrar;")
            base = legacy_ledger(roots=[("crates/demo", "migrated")], allowances=[])
            current = legacy_ledger(
                roots=[("crates/demo", "migrated"), ("crates/new", "coexisting")],
                allowances=[
                    (
                        "crates/new",
                        "crates/new/src/lib.rs",
                        "extension.plugin-registrar",
                        1,
                        1,
                    )
                ],
            )

            violations = self.check(
                root,
                current,
                required_roots={"crates/demo", "crates/new"},
                compare_ledger=base,
            )

            self.assertIn("legacy-surface-new-root-not-clean", {v.rule for v in violations})

    def test_missing_required_root_fails(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            ledger = legacy_ledger(roots=[("crates/demo", "migrated")], allowances=[])

            violations = self.check(
                root,
                ledger,
                required_roots={"crates/demo", "crates/new"},
            )

            self.assertIn("legacy-surface-root-coverage", {v.rule for v in violations})

    def test_only_explicitly_historical_docs_are_excluded(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write(root / "docs/architecture.md", "Use `fret-app`.")
            write(
                root / "docs/adr/0001-active.md",
                "Status: Accepted\n\nActive `fret-app` migration contract.",
            )
            write(
                root / "docs/adr/0002-history.md",
                "Status: Superseded\n\nHistorical `fret-app`.",
            )
            write(
                root / "docs/plans/active.md",
                "---\ntype: refactor\n---\nActive `fret-app` plan.",
            )
            write(
                root / "docs/plans/history.md",
                "---\nartifact_role: historical\n---\nHistorical `fret-app` plan.",
            )
            write(root / "docs/release/current.md", "Current `fret-app` release migration.")
            write(
                root / "docs/workstreams/active/WORKSTREAM.json",
                '{"status": "active"}',
            )
            write(
                root / "docs/workstreams/active/DESIGN.md",
                "Active `fret-app` workstream.",
            )
            write(
                root / "docs/workstreams/closed/WORKSTREAM.json",
                '{"status": "closed"}',
            )
            write(
                root / "docs/workstreams/closed/DESIGN.md",
                "Closed `fret-app` workstream.",
            )
            write(root / "docs/archive/old.md", "Archived `fret-app` evidence.")

            observations = POLICY.legacy_surface.scan_observations(root, {"docs"})

            matches = [item for item in observations if item.rule == "compat.fret-app"]
            self.assertEqual(
                {
                    Path("docs/architecture.md"),
                    Path("docs/adr/0001-active.md"),
                    Path("docs/plans/active.md"),
                    Path("docs/release/current.md"),
                    Path("docs/workstreams/active/DESIGN.md"),
                },
                {item.path for item in matches},
            )

    def test_tool_scanner_does_not_descend_into_generated_subtrees(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            active = root / "tools/active.rs"
            fixtures = root / "tools/fixtures"
            checker_implementation = root / "tools/vnext_topology"
            target = root / "tools/cache/target"
            write(active, "fn active() { let _: LocalState<u8>; }\n")
            write(fixtures / "generated.rs", "let _: LocalState<u16>;\n")
            write(checker_implementation / "ledger.py", "let _: LocalState<u32>;\n")
            write(target / "generated.rs", "let _: LocalState<u32>;\n")
            blocked = {fixtures.resolve(), checker_implementation.resolve(), target.resolve()}
            entered: list[Path] = []
            original_walk = POLICY.legacy_surface.os.walk

            def guarded_walk(*args: object, **kwargs: object):
                for current, dirnames, filenames in original_walk(*args, **kwargs):
                    candidate = Path(current).resolve()
                    if candidate in blocked:
                        entered.append(candidate)
                        raise AssertionError(
                            f"legacy scanner entered excluded directory: {candidate}"
                        )
                    yield current, dirnames, filenames
                    if candidate == (root / "tools").resolve() and "fixtures" in dirnames:
                        raise AssertionError("legacy scanner did not prune tools/fixtures")
                    if candidate == (root / "tools").resolve() and "vnext_topology" in dirnames:
                        raise AssertionError("legacy scanner did not prune tools/vnext_topology")
                    if candidate == (root / "tools/cache").resolve() and "target" in dirnames:
                        raise AssertionError("legacy scanner did not prune nested target")

            with patch.object(POLICY.legacy_surface.os, "walk", new=guarded_walk):
                observations = POLICY.legacy_surface.scan_observations(root, {"tools"})

            self.assertEqual([], entered)
            self.assertEqual(
                [Path("tools/active.rs")],
                [item.path for item in observations if item.rule == "state.local-state"],
            )

    def test_baseline_scan_does_not_materialize_generated_tool_subtrees(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "repo"
            root.mkdir()
            init_git_repository(root)
            write(root / "tools/active.rs", "fn active() { let _: LocalState<u8>; }\n")
            write(
                root / "tools/fixtures/corpus/generated.rs",
                "let _: LocalState<u16>;\n",
            )
            write(
                root / "tools/vnext_topology/ledger.py",
                "let _: LocalState<u32>;\n",
            )
            write(
                root / "tools/cache/target/generated.rs",
                "let _: LocalState<u32>;\n",
            )
            subprocess.run(["git", "add", "."], cwd=root, check=True)
            subprocess.run(["git", "commit", "-qm", "baseline"], cwd=root, check=True)
            commit = git_output(root, "rev-parse", "HEAD")
            original_write_bytes = Path.write_bytes
            materialized: list[Path] = []

            def guarded_write_bytes(path: Path, data: bytes) -> int:
                parts = path.resolve().parts
                try:
                    tools_index = parts.index("tools")
                except ValueError:
                    return original_write_bytes(path, data)
                tail = parts[tools_index + 1 :]
                if tail[:1] in {("fixtures",), ("vnext_topology",)} or "target" in tail:
                    materialized.append(path)
                    raise AssertionError(f"baseline scan materialized excluded path: {path}")
                return original_write_bytes(path, data)

            with patch.object(Path, "write_bytes", new=guarded_write_bytes):
                resolved, observations = POLICY.legacy_surface.scan_observations_at_commit(
                    root,
                    commit,
                    {"tools"},
                )

            self.assertEqual(commit, resolved)
            self.assertEqual([], materialized)
            self.assertEqual(
                [Path("tools/active.rs")],
                [item.path for item in observations if item.rule == "state.local-state"],
            )

    def test_scanner_digest_binds_non_pattern_coverage_contracts(self) -> None:
        ledger = legacy_ledger(roots=[("crates/demo", "migrated")], allowances=[])
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            with patch.object(
                POLICY.legacy_surface,
                "ALWAYS_HISTORICAL_DOC_DIRS",
                POLICY.legacy_surface.ALWAYS_HISTORICAL_DOC_DIRS | {"plans"},
            ):
                violations = self.check(root, ledger)

        self.assertIn("legacy-surface-scanner-contract", {v.rule for v in violations})

    def test_scanner_digest_binds_legacy_rule_regex_implementation(self) -> None:
        original_digest = POLICY.legacy_surface.scanner_contract_digest()
        original_getsource = POLICY.legacy_surface.inspect.getsource

        def changed_legacy_rule_source(target: object) -> str:
            source = original_getsource(target)
            if target is POLICY.legacy_surface.LegacyRule:
                return source + "\n# changed regex normalization contract\n"
            return source

        with patch.object(
            POLICY.legacy_surface.inspect,
            "getsource",
            side_effect=changed_legacy_rule_source,
        ):
            changed_digest = POLICY.legacy_surface.scanner_contract_digest()

        self.assertNotEqual(original_digest, changed_digest)

    def test_retained_ui_tree_name_is_allowed_but_old_host_generics_are_tracked(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write(
                root / "crates/demo/src/lib.rs",
                """
                pub struct RuntimeTree { tree_name: &'static str }
                const RETAINED_ENGINE: &str = "UiTree";
                struct OldHost<H> {
                    tree: UiTree<H>,
                    context: ElementContext<'static, H>,
                    widget: Widget<H>,
                }
                """,
            )

            observations = POLICY.legacy_surface.scan_observations(root, {"crates/demo"})

            by_rule = {item.rule: item.count for item in observations}
            self.assertNotIn("host.ui-tree", by_rule)
            self.assertEqual(1, by_rule["host.ui-tree-generic"])
            self.assertEqual(1, by_rule["host.element-context-generic"])
            self.assertEqual(1, by_rule["host.widget-generic"])

    def test_active_v3_element_context_requires_a_non_lifetime_argument(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write(
                root / "crates/demo/src/lib.rs",
                """
                pub fn concrete(cx: &mut ElementContext<'_>) {}
                pub fn static_lifetime(cx: &mut ElementContext<'static,>) {}
                pub fn legacy<H>(cx: &mut ElementContext<'_, H>) {}
                """,
            )

            files = active_legacy_surface.scan_tree(
                POLICY.legacy_surface, root, {"crates/demo"}
            )
            callsites = [
                callsite
                for active_file in files.values()
                for callsite in active_file.callsites
                if callsite.rule == "host.element-context-generic"
            ]

            self.assertEqual(1, len(callsites))
            self.assertIn("legacy<H>", callsites[0].source)

    def test_active_v3_projects_only_the_declared_u7_host_shape_transition(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            init_git_repository(root)
            source = root / "crates/fret-ui/src/lib.rs"
            write(
                source,
                """
                pub fn render<H: UiHost>(
                    cx: &mut ElementContext<'_, H>,
                    state: &Model<bool>,
                ) -> impl IntoUiElement<H> {
                    build(cx, state)
                }
                """,
            )
            subprocess.run(["git", "add", "."], cwd=root, check=True)
            subprocess.run(["git", "commit", "-qm", "compare"], cwd=root, check=True)
            compare = git_output(root, "rev-parse", "HEAD")
            write(
                source,
                """
                use fret_runtime::Application;

                pub fn render(
                    cx: &mut ElementContext<'_>,
                    state: &Model<bool>,
                ) -> impl IntoUiElement<Application> {
                    build(cx, state)
                }
                """,
            )

            violations = active_legacy_surface.check_transition(
                POLICY.legacy_surface,
                root,
                compare,
                {"crates/fret-ui"},
            )

            self.assertEqual([], violations)

    def test_active_v3_skips_callsite_alignment_without_current_callsites(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            init_git_repository(root)
            source = root / "crates/demo/src/lib.rs"
            write(source, "pub fn stable() -> bool { true }")
            subprocess.run(["git", "add", "."], cwd=root, check=True)
            subprocess.run(["git", "commit", "-qm", "compare"], cwd=root, check=True)
            compare = git_output(root, "rev-parse", "HEAD")
            write(source, "pub fn stable() -> bool { false }")

            violations = active_legacy_surface.check_transition(
                POLICY.legacy_surface,
                root,
                compare,
                {"crates/demo"},
            )

            self.assertEqual([], violations)

    def test_active_v3_skips_tokenization_without_any_rule_hint(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            source = root / "crates/demo/src/lib.rs"
            write(source, "pub fn stable() -> bool { true }")

            with patch.object(
                active_legacy_surface,
                "_raw_tokens",
                side_effect=AssertionError("tokenization must be skipped"),
            ):
                active_file = active_legacy_surface._scan_file(
                    POLICY.legacy_surface,
                    "crates/demo",
                    root,
                    source,
                    side="current",
                )

            self.assertIsNone(active_file)

    def test_active_v3_materialized_paths_resolve_to_their_declared_scan_root(
        self,
    ) -> None:
        roots = {".", "crates/fret-ui", "docs"}

        self.assertEqual(
            ".",
            active_legacy_surface._owning_scan_root(
                POLICY.legacy_surface, "README.md", roots
            ),
        )
        self.assertEqual(
            "crates/fret-ui",
            active_legacy_surface._owning_scan_root(
                POLICY.legacy_surface, "crates/fret-ui/src/lib.rs", roots
            ),
        )
        self.assertEqual(
            "docs",
            active_legacy_surface._owning_scan_root(
                POLICY.legacy_surface, "docs/architecture.md", roots
            ),
        )
        self.assertEqual(
            "apps/demo/src/lib.rs",
            active_legacy_surface._owning_scan_root(
                POLICY.legacy_surface,
                "apps/demo/src/lib.rs",
                {"apps/demo/src/lib.rs"},
            ),
        )
        self.assertIsNone(
            active_legacy_surface._owning_scan_root(
                POLICY.legacy_surface, "apps/demo/src/lib.rs", roots
            )
        )

    def test_active_v3_materializes_an_exact_file_root_excluded_by_its_parent(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            init_git_repository(root)
            source = root / "tools/test_active_fixture.rs"
            write(source, "pub trait Fixture: UiHost {}")
            subprocess.run(["git", "add", "."], cwd=root, check=True)
            subprocess.run(["git", "commit", "-qm", "fixture"], cwd=root, check=True)
            expected_commit = git_output(root, "rev-parse", "HEAD")

            commit, observations = (
                active_legacy_surface.scan_checkpoint_observations_at_commit(
                    POLICY.legacy_surface,
                    root,
                    expected_commit,
                    {"tools", "tools/test_active_fixture.rs"},
                )
            )

            self.assertEqual(expected_commit, commit)
            self.assertEqual(1, len(observations))
            observation = observations[0]
            self.assertEqual("tools/test_active_fixture.rs", observation.root)
            self.assertEqual(Path("tools/test_active_fixture.rs"), observation.path)
            self.assertEqual("host.ui-host", observation.rule)
            self.assertEqual(1, observation.count)

    def test_active_v3_projects_an_unchanged_callsite_at_file_start(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            init_git_repository(root)
            source = root / "crates/demo/src/lib.rs"
            write(source, "use fret_app::App;\npub fn stable() {}")
            subprocess.run(["git", "add", "."], cwd=root, check=True)
            subprocess.run(["git", "commit", "-qm", "compare"], cwd=root, check=True)
            compare = git_output(root, "rev-parse", "HEAD")

            observations = active_legacy_surface.checkpoint_observations(
                active_legacy_surface.scan_tree(
                    POLICY.legacy_surface, root, {"crates/demo"}
                )
            )
            violations = active_legacy_surface.check_transition(
                POLICY.legacy_surface,
                root,
                compare,
                {"crates/demo"},
            )

            self.assertEqual(1, len(observations))
            observation = observations[0]
            self.assertEqual("crates/demo", observation.root)
            self.assertEqual(Path("crates/demo/src/lib.rs"), observation.path)
            self.assertEqual("compat.fret-app", observation.rule)
            self.assertEqual(1, observation.line_no)
            self.assertEqual("use fret_app::App;", observation.source)
            self.assertEqual(
                ("9b5db4be6f3990be720b0d811ce63d4ab24eb674519e8aef3ac9835902ad71e3",),
                observation.fingerprints,
            )
            self.assertEqual([], violations)

    def test_active_v3_non_rust_keywords_do_not_create_false_owners(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            init_git_repository(root)
            source = root / "docs/current.md"
            write(
                source,
                """
                The current type is documented here.
                The compatibility package is `fret-app` for this example.
                """,
            )
            subprocess.run(["git", "add", "."], cwd=root, check=True)
            subprocess.run(["git", "commit", "-qm", "compare"], cwd=root, check=True)
            compare = git_output(root, "rev-parse", "HEAD")
            write(
                source,
                """
                The current trait is documented here.
                The compatibility package is `fret-app` for this example.
                """,
            )

            violations = active_legacy_surface.check_transition(
                POLICY.legacy_surface,
                root,
                compare,
                {"docs"},
            )

            self.assertEqual([], violations)

    def test_active_v3_ignores_rust_comments_literals_and_cfg_test_items(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write(
                root / "crates/demo/src/lib.rs",
                '''
                pub struct Production {
                    model: Model<u8>,
                }

                // #[cfg(test)] must not hide the production item that follows it.
                pub struct ProductionAfterComment {
                    model: Model<u16>,
                }

                const FAKE_CFG_MARKER: &str = "#[cfg(test)] Model<u32> UiHost";
                pub struct ProductionAfterLiteral {
                    model: Model<u32>,
                }

                #[cfg(test)]
                mod tests {
                    struct TestOnly {
                        model: Model<u64>,
                    }
                }
                ''',
            )

            files = active_legacy_surface.scan_tree(
                POLICY.legacy_surface, root, {"crates/demo"}
            )
            by_rule = Counter(
                callsite.rule
                for active_file in files.values()
                for callsite in active_file.callsites
            )

            self.assertEqual(3, by_rule["state.model"])
            self.assertEqual(0, by_rule["host.ui-host"])

    def test_active_v3_cfg_test_mask_stops_at_fields_variants_arms_and_parameters(
        self,
    ) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write(
                root / "crates/demo/src/lib.rs",
                """
                pub struct Fields {
                    #[cfg(test)]
                    test: Model<u8>,
                    production: UiHost,
                }

                pub struct Tuple(
                    #[cfg(test)]
                    Model<u16>,
                    UiHost,
                );

                pub enum Variants {
                    #[cfg(test)]
                    Test(Model<u32>, UiHost),
                    Production(Model<u64>),
                }

                pub fn select(
                    #[cfg(test)] test: Model<u128>,
                    production: WeakModel,
                ) {
                    match production {
                        #[cfg(test)]
                        Test => make::<Model<u256>>(),
                        Production => make::<UiHost>(),
                    }
                }

                pub fn generic_parameter<U, #[cfg(test)] T>() {
                    let production: UiHost = make();
                }
                """,
            )

            files = active_legacy_surface.scan_tree(
                POLICY.legacy_surface, root, {"crates/demo"}
            )
            by_rule = Counter(
                callsite.rule
                for active_file in files.values()
                for callsite in active_file.callsites
            )

            self.assertEqual(1, by_rule["state.model"])
            self.assertEqual(4, by_rule["host.ui-host"])
            self.assertEqual(1, by_rule["state.weak-model"])

    def test_active_v3_masks_byte_raw_and_c_raw_string_contents(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write(
                root / "crates/demo/src/lib.rs",
                '''
                const BYTE_RAW: &[u8] = br#"quoted " #[cfg(test)] Model<u8> UiHost"#;
                const C_RAW: &CStr = cr##"quoted " #[cfg(test)] Model<u16> UiHost"##;

                pub struct Production {
                    model: Model<u32>,
                    host: UiHost,
                }
                ''',
            )

            files = active_legacy_surface.scan_tree(
                POLICY.legacy_surface, root, {"crates/demo"}
            )
            by_rule = Counter(
                callsite.rule
                for active_file in files.values()
                for callsite in active_file.callsites
            )

            self.assertEqual(1, by_rule["state.model"])
            self.assertEqual(1, by_rule["host.ui-host"])

    def test_active_v3_keeps_generated_rust_templates_but_ignores_their_tests(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write(
                root / "crates/fretboard/src/scaffold/templates.rs",
                '''
                const TEMPLATE: &str = r#"
                pub struct Generated {
                    model: Model<u8>,
                }
                "#;

                #[cfg(test)]
                mod tests {
                    const FORBIDDEN_MARKER: &str = "UiHost";
                    struct TestOnly {
                        model: Model<u16>,
                    }
                }
                ''',
            )

            files = active_legacy_surface.scan_tree(
                POLICY.legacy_surface, root, {"crates/fretboard"}
            )
            by_rule = Counter(
                callsite.rule
                for active_file in files.values()
                for callsite in active_file.callsites
            )

            self.assertEqual(1, by_rule["state.model"])
            self.assertEqual(0, by_rule["host.ui-host"])

    def test_active_v3_excludes_source_policy_implementation_vocabulary(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write(
                root / "tools/examples_source_tree_policy/interop.py",
                '''
                REQUIRED = "AppUi<'_>"
                FORBIDDEN = "IntoUiElement"
                ''',
            )

            files = active_legacy_surface.scan_tree(
                POLICY.legacy_surface, root, {"tools"}
            )

            self.assertEqual({}, files)

    def test_active_v3_rejects_undeclared_host_shape_replacements(self) -> None:
        cases = {
            "into-other-host": (
                """
                pub fn render<H: UiHost>() -> impl IntoUiElement<H> { build() }
                """,
                """
                pub fn render() -> impl IntoUiElement<OtherHost> { build() }
                """,
            ),
            "element-context-other-host": (
                """
                pub fn render<H: UiHost>(cx: &mut ElementContext<'_, H>) {}
                """,
                """
                pub fn render(cx: &mut ElementContext<'_, OtherHost>) {}
                """,
            ),
            "ui-tree-other-host": (
                """
                pub struct Surface<H: UiHost> { tree: UiTree<H> }
                """,
                """
                pub struct Surface { tree: UiTree<OtherHost> }
                """,
            ),
            "widget-other-host": (
                """
                pub struct Surface<H: UiHost> { widget: Widget<H> }
                """,
                """
                pub struct Surface { widget: Widget<OtherHost> }
                """,
            ),
            "unproven-application-name": (
                """
                pub fn render<H: UiHost>() -> impl IntoUiElement<H> { build() }
                """,
                """
                pub struct Application;
                pub fn render() -> impl IntoUiElement<Application> { build() }
                """,
            ),
        }
        for name, (compare_source, current_source) in cases.items():
            with self.subTest(name=name), tempfile.TemporaryDirectory() as tmp:
                root = Path(tmp)
                init_git_repository(root)
                source = root / "crates/fret-ui/src/lib.rs"
                write(source, compare_source)
                subprocess.run(["git", "add", "."], cwd=root, check=True)
                subprocess.run(["git", "commit", "-qm", "compare"], cwd=root, check=True)
                compare = git_output(root, "rev-parse", "HEAD")
                write(source, current_source)

                violations = active_legacy_surface.check_transition(
                    POLICY.legacy_surface,
                    root,
                    compare,
                    {"crates/fret-ui"},
                )

                self.assertTrue(
                    any(
                        violation.rule == "legacy-surface-active-growth"
                        for violation in violations
                    ),
                    violations,
                )

    def test_active_v3_accepts_application_replacements_for_all_host_shapes(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            init_git_repository(root)
            source = root / "crates/fret-ui/src/lib.rs"
            write(
                source,
                """
                pub struct Surface<H: UiHost> {
                    tree: UiTree<H>,
                    widget: Widget<H>,
                }
                """,
            )
            subprocess.run(["git", "add", "."], cwd=root, check=True)
            subprocess.run(["git", "commit", "-qm", "compare"], cwd=root, check=True)
            compare = git_output(root, "rev-parse", "HEAD")
            write(
                source,
                """
                use fret_runtime::Application as RuntimeApplication;

                pub struct Surface {
                    tree: UiTree<RuntimeApplication>,
                    widget: Widget<RuntimeApplication>,
                }
                """,
            )

            violations = active_legacy_surface.check_transition(
                POLICY.legacy_surface,
                root,
                compare,
                {"crates/fret-ui"},
            )

            self.assertEqual([], violations)

    def test_active_v3_does_not_borrow_ui_host_bounds_from_another_owner(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            init_git_repository(root)
            source = root / "crates/fret-ui/src/lib.rs"
            write(
                source,
                """
                pub fn unrelated<H: UiHost>() {}
                pub fn render<H>() -> impl IntoUiElement<H> { build() }
                """,
            )
            subprocess.run(["git", "add", "."], cwd=root, check=True)
            subprocess.run(["git", "commit", "-qm", "compare"], cwd=root, check=True)
            compare = git_output(root, "rev-parse", "HEAD")
            write(
                source,
                """
                use fret_runtime::Application;

                pub fn unrelated<H: UiHost>() {}
                pub fn render() -> impl IntoUiElement<Application> { build() }
                """,
            )

            violations = active_legacy_surface.check_transition(
                POLICY.legacy_surface,
                root,
                compare,
                {"crates/fret-ui"},
            )

            self.assertTrue(
                any("concrete Application host shapes" in item.message for item in violations)
            )

    def test_active_v3_allows_same_root_relocation_but_rejects_net_growth(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            init_git_repository(root)
            source = root / "crates/demo/src/old.rs"
            write(
                source,
                """
                pub fn original() {
                    let state: LocalState<u8> = make_state();
                    consume(state);
                }
                """,
            )
            subprocess.run(["git", "add", "."], cwd=root, check=True)
            subprocess.run(["git", "commit", "-qm", "compare"], cwd=root, check=True)
            compare = git_output(root, "rev-parse", "HEAD")
            source.unlink()
            replacement = root / "crates/demo/src/new.rs"
            write(
                replacement,
                """
                pub fn replacement() {
                    let state: LocalState<u8> = make_state();
                    consume(state);
                }
                """,
            )

            relocation_violations = active_legacy_surface.check_transition(
                POLICY.legacy_surface,
                root,
                compare,
                {"crates/demo"},
            )

            self.assertEqual([], relocation_violations)
            write(
                replacement,
                """
                pub fn replacement() {
                    let state: LocalState<u8> = make_state();
                    consume(state);
                }
                pub fn added() {
                    let state: LocalState<u16> = make_state();
                    consume(state);
                }
                """,
            )

            growth_violations = active_legacy_surface.check_transition(
                POLICY.legacy_surface,
                root,
                compare,
                {"crates/demo"},
            )

            self.assertIn(
                "legacy-surface-active-growth",
                {item.rule for item in growth_violations},
            )

    def test_active_v3_allows_only_declared_same_rule_cross_root_relocation(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            init_git_repository(root)
            write(root / "crates/fret-ui/src/store.rs", "pub struct ModelStore;")
            subprocess.run(["git", "add", "."], cwd=root, check=True)
            subprocess.run(["git", "commit", "-qm", "compare"], cwd=root, check=True)
            compare = git_output(root, "rev-parse", "HEAD")
            (root / "crates/fret-ui/src/store.rs").unlink()
            write(root / "crates/fret-runtime/src/store.rs", "pub struct ModelStore;")

            violations = active_legacy_surface.check_transition(
                POLICY.legacy_surface,
                root,
                compare,
                {"crates/fret-ui", "crates/fret-runtime"},
            )

            self.assertEqual([], violations)

    def test_active_v3_allows_only_bounded_declared_cross_rule_rewrites(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            init_git_repository(root)
            source = root / "apps/fret-cookbook/src/lib.rs"
            write(
                source,
                "pub fn old<T: IntoUiElement>() { consume::<T>(); }",
            )
            subprocess.run(["git", "add", "."], cwd=root, check=True)
            subprocess.run(["git", "commit", "-qm", "compare"], cwd=root, check=True)
            compare = git_output(root, "rev-parse", "HEAD")
            write(source, "pub fn current() -> UiChild { build() }")

            violations = active_legacy_surface.check_transition(
                POLICY.legacy_surface,
                root,
                compare,
                {"apps/fret-cookbook"},
            )

            self.assertEqual([], violations)

            write(
                source,
                "pub fn one() -> UiChild { build() }\npub fn two() -> UiChild { build() }",
            )
            growth = active_legacy_surface.check_transition(
                POLICY.legacy_surface,
                root,
                compare,
                {"apps/fret-cookbook"},
            )

            self.assertIn(
                "legacy-surface-active-rewrite-growth",
                {violation.rule for violation in growth},
            )

    def test_active_v3_cross_rule_rewrite_rejects_growth_in_any_source_cell(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            init_git_repository(root)
            source = root / "apps/fret-examples/src/lib.rs"
            write(
                source,
                "pub trait First: UiHost {}\npub trait Second: UiHost {}",
            )
            subprocess.run(["git", "add", "."], cwd=root, check=True)
            subprocess.run(["git", "commit", "-qm", "compare"], cwd=root, check=True)
            compare = git_output(root, "rev-parse", "HEAD")
            write(
                source,
                "pub struct Replacement { store: ModelStore, model: Model<u8> }",
            )

            violations = active_legacy_surface.check_transition(
                POLICY.legacy_surface,
                root,
                compare,
                {"apps/fret-examples"},
            )

            self.assertIn(
                "legacy-surface-active-rewrite-source-growth",
                {violation.rule for violation in violations},
            )

    def test_active_v3_cross_rule_rewrite_enforces_each_destination_cap(self) -> None:
        cases = {
            "runtime-model-store": (8, 8),
            "typed-action-models": (7, 10),
        }
        for expected_group, (runtime_count, typed_count) in cases.items():
            with self.subTest(expected_group=expected_group):
                with tempfile.TemporaryDirectory() as tmp:
                    root = Path(tmp)
                    init_git_repository(root)
                    ui_source = root / "crates/fret-ui/src/lib.rs"
                    write(
                        ui_source,
                        "\n".join(
                            f"pub struct Old{index} {{ store: ModelStore }}"
                            for index in range(runtime_count + typed_count)
                        ),
                    )
                    subprocess.run(["git", "add", "."], cwd=root, check=True)
                    subprocess.run(
                        ["git", "commit", "-qm", "compare"], cwd=root, check=True
                    )
                    compare = git_output(root, "rev-parse", "HEAD")
                    write(
                        root / "crates/fret-runtime/src/lib.rs",
                        "\n".join(
                            f"pub struct Runtime{index} {{ store: ModelStore }}"
                            for index in range(runtime_count)
                        ),
                    )
                    write(
                        ui_source,
                        "\n".join(
                            f"pub struct Typed{index} {{ model: Model<u8> }}"
                            for index in range(typed_count)
                        ),
                    )

                    violations = active_legacy_surface.check_transition(
                        POLICY.legacy_surface,
                        root,
                        compare,
                        {"crates/fret-runtime", "crates/fret-ui"},
                    )

                    matching = [
                        violation
                        for violation in violations
                        if violation.rule == "legacy-surface-active-rewrite-growth"
                        and expected_group in violation.message
                    ]
                    self.assertEqual(1, len(matching), violations)

    def test_active_v3_cross_rule_rewrite_uses_the_transition_budget(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            init_git_repository(root)
            ui_source = root / "crates/fret-ui/src/lib.rs"
            write(
                ui_source,
                """
                pub struct OldFirst { store: ModelStore }
                pub struct OldSecond { store: ModelStore }
                """,
            )
            subprocess.run(["git", "add", "."], cwd=root, check=True)
            subprocess.run(["git", "commit", "-qm", "compare"], cwd=root, check=True)
            compare = git_output(root, "rev-parse", "HEAD")
            write(
                root / "crates/fret-runtime/src/lib.rs",
                "pub struct Runtime { store: ModelStore }",
            )
            write(ui_source, "pub struct Typed { model: Model<u8> }")

            violations = active_legacy_surface.check_transition(
                POLICY.legacy_surface,
                root,
                compare,
                {"crates/fret-runtime", "crates/fret-ui"},
                allowance_budget=Counter(),
                transition_allowance_budget=Counter(
                    {("crates/fret-ui", "state.model-store"): 2}
                ),
            )

            self.assertEqual([], violations)

    def test_active_v3_never_trades_deleted_crate_names_for_driver_growth(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            init_git_repository(root)
            source = root / "crates/fret-launch/src/lib.rs"
            write(source, "use fret_app::App;")
            subprocess.run(["git", "add", "."], cwd=root, check=True)
            subprocess.run(["git", "commit", "-qm", "compare"], cwd=root, check=True)
            compare = git_output(root, "rev-parse", "HEAD")
            write(source, "pub struct FnDriver; pub struct WinitAppDriver;")

            violations = active_legacy_surface.check_transition(
                POLICY.legacy_surface,
                root,
                compare,
                {"crates/fret-launch"},
            )

            self.assertGreaterEqual(
                sum(item.rule == "legacy-surface-active-growth" for item in violations),
                2,
            )

    def test_active_v3_rejects_allowance_reduced_below_observed_callsites(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            init_git_repository(root)
            source_text = "fn render() { let state: LocalState<u8> = make_state(); }"
            write(
                root / "tools/vnext/package_disposition.toml",
                '''
                [packages.demo]
                path = "crates/demo"
                ''',
            )
            write(root / "crates/demo/src/lib.rs", source_text)
            subprocess.run(["git", "add", "."], cwd=root, check=True)
            subprocess.run(["git", "commit", "-qm", "baseline"], cwd=root, check=True)
            baseline = git_output(root, "rev-parse", "HEAD")
            write(
                root / POLICY.legacy_surface.LEDGER_RELATIVE_PATH,
                POLICY.legacy_surface.render_initial_ledger(root, baseline),
            )
            subprocess.run(["git", "add", "."], cwd=root, check=True)
            subprocess.run(["git", "commit", "-qm", "compare"], cwd=root, check=True)
            compare = git_output(root, "rev-parse", "HEAD")
            write(
                root / active_legacy_surface.CONTRACT_RELATIVE_PATH,
                f"""
                schema_version = 2
                mode = {active_legacy_surface.PENDING_TRANSITION_MODE!r}
                scanner_contract_version = 3
                scanner_contract_sha256 = {
                    active_legacy_surface.scanner_contract_digest()!r
                }
                transition = {active_legacy_surface.TRANSITION_ID!r}
                transition_compare_commit = {compare!r}
                """,
            )
            compare_ledger = POLICY.legacy_surface.load_ledger_at_ref(root, compare)
            assert compare_ledger is not None
            current_ledger = POLICY.legacy_surface.load_ledger(
                root / POLICY.legacy_surface.LEDGER_RELATIVE_PATH
            )
            row = next(
                entry
                for entry in current_ledger["allowances"]
                if entry["root"] == "crates/demo"
                and entry["path"] == "crates/demo/src/lib.rs"
                and entry["rule"] == "state.local-state"
            )
            row["allowance"] = 0
            row["allowance_fingerprints"] = []

            violations = POLICY.legacy_surface.check_ledger(
                root,
                current_ledger,
                required_roots=POLICY.legacy_surface.required_roots_from_disposition(root),
                compare_ledger=compare_ledger,
                compare_commit=compare,
            )

            self.assertIn(
                "legacy-surface-active-allowance-underflow",
                {violation.rule for violation in violations},
            )

    def test_active_v3_composes_v2_monotonicity_with_the_v3_transition_scan(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            init_git_repository(root)
            write(
                root / "tools/vnext/package_disposition.toml",
                """
                [packages.fret-ui]
                path = "crates/fret-ui"

                [packages.fret-runtime]
                path = "crates/fret-runtime"
                """,
            )
            source = root / "crates/fret-ui/src/lib.rs"
            write(source, "pub struct Legacy { store: ModelStore }")
            subprocess.run(["git", "add", "."], cwd=root, check=True)
            subprocess.run(["git", "commit", "-qm", "baseline"], cwd=root, check=True)
            baseline = git_output(root, "rev-parse", "HEAD")
            write(
                root / POLICY.legacy_surface.LEDGER_RELATIVE_PATH,
                POLICY.legacy_surface.render_initial_ledger(root, baseline),
            )
            subprocess.run(["git", "add", "."], cwd=root, check=True)
            subprocess.run(
                ["git", "commit", "-qm", "transition compare"], cwd=root, check=True
            )
            transition_compare = git_output(root, "rev-parse", "HEAD")
            ledger_path = root / POLICY.legacy_surface.LEDGER_RELATIVE_PATH
            ledger_header, ledger_row = ledger_path.read_text(
                encoding="utf-8"
            ).split("[[allowances]]", maxsplit=1)
            self.assertNotIn("[[allowances]]", ledger_row)
            self.assertIn('rule = "state.model-store"', ledger_row)
            ledger_row = ledger_row.replace("allowance = 1", "allowance = 0", 1)
            fingerprints_header, fingerprints_tail = ledger_row.split(
                "allowance_fingerprints = [", maxsplit=1
            )
            _fingerprints, ledger_tail = fingerprints_tail.split("]", maxsplit=1)
            ledger_path.write_text(
                f"{ledger_header}[[allowances]]{fingerprints_header}"
                f"allowance_fingerprints = []{ledger_tail}",
                encoding="utf-8",
            )
            write(source, "pub struct Replacement { model: Model<u8> }")
            subprocess.run(["git", "add", "."], cwd=root, check=True)
            subprocess.run(
                ["git", "commit", "-qm", "authorized v3 rewrite"],
                cwd=root,
                check=True,
            )
            transition_commit = git_output(root, "rev-parse", "HEAD")
            required_roots = POLICY.legacy_surface.required_roots_from_disposition(root)

            budgets, v2_violations = (
                POLICY.legacy_surface.committed_transition_allowance_budgets(
                    root,
                    compare_commit=transition_compare,
                    transition_commit=transition_commit,
                    required_roots=required_roots,
                )
            )
            transition_violations = (
                active_legacy_surface.check_transition_between_commits(
                    POLICY.legacy_surface,
                    root,
                    transition_compare,
                    transition_commit,
                    required_roots,
                    allowance_budget=budgets.current,
                    transition_allowance_budget=budgets.compare,
                )
            )
            swapped_budget_violations = (
                active_legacy_surface.check_transition_between_commits(
                    POLICY.legacy_surface,
                    root,
                    transition_compare,
                    transition_commit,
                    required_roots,
                    allowance_budget=budgets.compare,
                    transition_allowance_budget=budgets.current,
                )
            )

            self.assertEqual([], v2_violations)
            source_cell = ("crates/fret-ui", "state.model-store")
            self.assertEqual(1, budgets.compare[source_cell])
            self.assertEqual(0, budgets.current[source_cell])
            self.assertEqual([], transition_violations)
            self.assertIn(
                "legacy-surface-active-allowance-underflow",
                {violation.rule for violation in swapped_budget_violations},
            )

    def test_active_v3_contract_digest_tamper_is_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write(
                root / active_legacy_surface.CONTRACT_RELATIVE_PATH,
                f"""
                schema_version = 2
                mode = {active_legacy_surface.PENDING_TRANSITION_MODE!r}
                scanner_contract_version = 3
                scanner_contract_sha256 = {'0' * 64!r}
                transition = {active_legacy_surface.TRANSITION_ID!r}
                transition_compare_commit = {'a' * 40!r}
                """,
            )

            error = active_legacy_surface.validate_contract(root)

            self.assertEqual("active scanner contract digest drifted", error)

    def test_active_v3_contract_validation_is_independent_of_pr_compare_commit(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write_pending_active_contract(root, "a" * 40)

            error = active_legacy_surface.validate_contract(root)

            self.assertIsNone(error)

    def test_active_v3_clean_pending_transition_only_requires_a_checkpoint(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            transition_compare, ledger = prepare_active_transition_repository(root)
            write_pending_active_contract(root, transition_compare)
            compare_ledger = POLICY.legacy_surface.load_ledger_at_ref(
                root, transition_compare
            )
            assert compare_ledger is not None

            violations = POLICY.legacy_surface.check_ledger(
                root,
                ledger,
                required_roots=POLICY.legacy_surface.required_roots_from_disposition(
                    root
                ),
                compare_ledger=compare_ledger,
                compare_commit=transition_compare,
            )

            self.assertEqual(
                ["legacy-surface-active-checkpoint-required"],
                [violation.rule for violation in violations],
            )

    def test_active_v3_activation_survives_committed_contract_deletion(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            transition_compare, ledger = prepare_active_transition_repository(root)
            contract_path = root / active_legacy_surface.CONTRACT_RELATIVE_PATH
            write_pending_active_contract(root, transition_compare)
            subprocess.run(["git", "add", "."], cwd=root, check=True)
            subprocess.run(["git", "commit", "-qm", "activate v3"], cwd=root, check=True)
            contract_path.unlink()
            subprocess.run(["git", "add", "-A"], cwd=root, check=True)
            subprocess.run(
                ["git", "commit", "-qm", "delete active contract"], cwd=root, check=True
            )
            compare_ledger = POLICY.legacy_surface.load_ledger_at_ref(
                root, transition_compare
            )
            assert compare_ledger is not None

            violations = POLICY.legacy_surface.check_ledger(
                root,
                ledger,
                required_roots={"crates/demo"},
                compare_ledger=compare_ledger,
                compare_commit=transition_compare,
            )
            rules = {violation.rule for violation in violations}

            self.assertIn("legacy-surface-active-scanner-contract", rules)
            self.assertIn("legacy-surface-active-scan-skipped", rules)

    def test_active_v3_activation_survives_add_delete_merge_history(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            transition_compare, ledger = prepare_active_transition_repository(root)
            main_branch = git_output(root, "branch", "--show-current")
            subprocess.run(
                ["git", "switch", "-q", "-c", "activation-side"],
                cwd=root,
                check=True,
            )
            contract_path = root / active_legacy_surface.CONTRACT_RELATIVE_PATH
            write_pending_active_contract(root, transition_compare)
            subprocess.run(["git", "add", "."], cwd=root, check=True)
            subprocess.run(["git", "commit", "-qm", "activate v3"], cwd=root, check=True)
            contract_path.unlink()
            subprocess.run(["git", "add", "-A"], cwd=root, check=True)
            subprocess.run(["git", "commit", "-qm", "delete v3"], cwd=root, check=True)
            subprocess.run(["git", "switch", "-q", main_branch], cwd=root, check=True)
            write(root / "main.txt", "unrelated history")
            subprocess.run(["git", "add", "."], cwd=root, check=True)
            subprocess.run(["git", "commit", "-qm", "advance main"], cwd=root, check=True)
            subprocess.run(
                [
                    "git",
                    "merge",
                    "--no-ff",
                    "-m",
                    "merge activation history",
                    "activation-side",
                ],
                cwd=root,
                check=True,
                stdout=subprocess.DEVNULL,
            )
            compare_ledger = POLICY.legacy_surface.load_ledger_at_ref(
                root, transition_compare
            )
            assert compare_ledger is not None

            violations = POLICY.legacy_surface.check_ledger(
                root,
                ledger,
                required_roots=POLICY.legacy_surface.required_roots_from_disposition(
                    root
                ),
                compare_ledger=compare_ledger,
                compare_commit=transition_compare,
            )
            rules = {violation.rule for violation in violations}

            self.assertIn("legacy-surface-active-scanner-contract", rules)
            self.assertIn("legacy-surface-active-scan-skipped", rules)

    def test_active_v3_shallow_history_is_conservatively_active(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            temp_root = Path(tmp)
            source = temp_root / "source"
            transition_compare, _ledger = prepare_active_transition_repository(source)
            contract_path = source / active_legacy_surface.CONTRACT_RELATIVE_PATH
            write_pending_active_contract(source, transition_compare)
            subprocess.run(["git", "add", "."], cwd=source, check=True)
            subprocess.run(["git", "commit", "-qm", "activate v3"], cwd=source, check=True)
            contract_path.unlink()
            subprocess.run(["git", "add", "-A"], cwd=source, check=True)
            subprocess.run(["git", "commit", "-qm", "delete v3"], cwd=source, check=True)
            shallow = temp_root / "shallow"
            subprocess.run(
                ["git", "clone", "-q", "--depth", "1", source.as_uri(), str(shallow)],
                check=True,
            )

            self.assertEqual("true", git_output(shallow, "rev-parse", "--is-shallow-repository"))
            self.assertFalse(
                (shallow / active_legacy_surface.CONTRACT_RELATIVE_PATH).exists()
            )
            self.assertTrue(active_legacy_surface.active_contract_was_committed(shallow))

    def test_active_v3_ignores_activation_outside_head_ancestry(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            transition_compare, ledger = prepare_active_transition_repository(root)
            main_branch = git_output(root, "branch", "--show-current")
            subprocess.run(
                ["git", "switch", "-q", "-c", "unmerged-activation"],
                cwd=root,
                check=True,
            )
            write_pending_active_contract(root, transition_compare)
            subprocess.run(["git", "add", "."], cwd=root, check=True)
            subprocess.run(["git", "commit", "-qm", "side activation"], cwd=root, check=True)
            subprocess.run(["git", "switch", "-q", main_branch], cwd=root, check=True)
            compare_ledger = POLICY.legacy_surface.load_ledger_at_ref(
                root, transition_compare
            )
            assert compare_ledger is not None

            violations = POLICY.legacy_surface.check_ledger(
                root,
                ledger,
                required_roots=POLICY.legacy_surface.required_roots_from_disposition(
                    root
                ),
                compare_ledger=compare_ledger,
                compare_commit=transition_compare,
            )

            self.assertFalse(active_legacy_surface.active_contract_was_committed(root))
            self.assertEqual([], violations)

    def test_active_v3_invalid_contracts_fail_closed_before_scanning(self) -> None:
        cases = {
            "malformed-toml": "schema_version = [",
            "wrong-schema": None,
        }
        for name, replacement in cases.items():
            with self.subTest(name=name):
                with tempfile.TemporaryDirectory() as tmp:
                    root = Path(tmp)
                    transition_compare, ledger = prepare_active_transition_repository(root)
                    if replacement is None:
                        write_pending_active_contract(root, transition_compare)
                        contract_path = (
                            root / active_legacy_surface.CONTRACT_RELATIVE_PATH
                        )
                        contract_path.write_text(
                            contract_path.read_text(encoding="utf-8").replace(
                                f"schema_version = {active_legacy_surface.ACTIVE_CONTRACT_SCHEMA_VERSION}",
                                "schema_version = 999",
                            ),
                            encoding="utf-8",
                        )
                    else:
                        write(
                            root / active_legacy_surface.CONTRACT_RELATIVE_PATH,
                            replacement,
                        )
                    compare_ledger = POLICY.legacy_surface.load_ledger_at_ref(
                        root, transition_compare
                    )
                    assert compare_ledger is not None

                    violations = POLICY.legacy_surface.check_ledger(
                        root,
                        ledger,
                        required_roots={"crates/demo"},
                        compare_ledger=compare_ledger,
                        compare_commit=transition_compare,
                    )
                    rules = {violation.rule for violation in violations}

                    self.assertIn("legacy-surface-active-scanner-contract", rules)
                    self.assertIn("legacy-surface-active-scan-skipped", rules)

    def test_active_v3_rejects_a_pinned_base_outside_head_lineage(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            transition_compare, ledger = prepare_active_transition_repository(root)
            tree = git_output(root, "rev-parse", f"{transition_compare}^{{tree}}")
            detached_process = subprocess.run(
                ["git", "commit-tree", tree, "-p", transition_compare],
                cwd=root,
                check=True,
                input="detached transition base\n",
                stdout=subprocess.PIPE,
                text=True,
            )
            detached_transition = detached_process.stdout.strip()
            write_pending_active_contract(root, detached_transition)
            compare_ledger = POLICY.legacy_surface.load_ledger_at_ref(
                root, transition_compare
            )
            assert compare_ledger is not None

            violations = POLICY.legacy_surface.check_ledger(
                root,
                ledger,
                required_roots={"crates/demo"},
                compare_ledger=compare_ledger,
                compare_commit=transition_compare,
            )

            self.assertIn(
                "legacy-surface-active-transition-lineage",
                {violation.rule for violation in violations},
            )

    def test_active_v3_missing_or_malformed_transition_ledgers_fail_closed(self) -> None:
        for mode in ("missing", "malformed"):
            with self.subTest(mode=mode):
                with tempfile.TemporaryDirectory() as tmp:
                    root = Path(tmp)
                    init_git_repository(root)
                    write(
                        root / "tools/vnext/package_disposition.toml",
                        """
                        [packages.demo]
                        path = "crates/demo"
                        """,
                    )
                    write(
                        root / "crates/demo/src/lib.rs",
                        "fn original() { let state: LocalState<u8>; consume(state); }",
                    )
                    subprocess.run(["git", "add", "."], cwd=root, check=True)
                    subprocess.run(
                        ["git", "commit", "-qm", "pre-ledger base"],
                        cwd=root,
                        check=True,
                    )
                    pre_ledger = git_output(root, "rev-parse", "HEAD")
                    valid_ledger = POLICY.legacy_surface.render_initial_ledger(
                        root, pre_ledger
                    )
                    if mode == "malformed":
                        write(
                            root / POLICY.legacy_surface.LEDGER_RELATIVE_PATH,
                            "schema_version = [",
                        )
                        subprocess.run(["git", "add", "."], cwd=root, check=True)
                        subprocess.run(
                            ["git", "commit", "-qm", "malformed transition ledger"],
                            cwd=root,
                            check=True,
                        )
                    else:
                        subprocess.run(
                            ["git", "commit", "--allow-empty", "-qm", "no transition ledger"],
                            cwd=root,
                            check=True,
                        )
                    transition_base = git_output(root, "rev-parse", "HEAD")
                    write(
                        root / POLICY.legacy_surface.LEDGER_RELATIVE_PATH,
                        valid_ledger,
                    )
                    write_pending_active_contract(root, transition_base)
                    ledger = POLICY.legacy_surface.load_ledger(
                        root / POLICY.legacy_surface.LEDGER_RELATIVE_PATH
                    )

                    violations = POLICY.legacy_surface.check_ledger(
                        root,
                        ledger,
                        required_roots={"crates/demo"},
                        compare_ledger=None,
                        compare_commit=pre_ledger,
                    )
                    rules = {violation.rule for violation in violations}

                    self.assertIn("legacy-surface-active-compare-untrusted", rules)
                    self.assertIn("legacy-surface-active-scan-skipped", rules)

    def test_active_v3_pending_scan_uses_pinned_base_and_reports_checkpoint_after_growth(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            init_git_repository(root)
            write(
                root / "tools/vnext/package_disposition.toml",
                '''
                [packages.demo]
                path = "crates/demo"
                ''',
            )
            source = root / "crates/demo/src/lib.rs"
            write(source, "fn original() { let _state: LocalState<u8>; }")
            subprocess.run(["git", "add", "."], cwd=root, check=True)
            subprocess.run(["git", "commit", "-qm", "baseline"], cwd=root, check=True)
            baseline = git_output(root, "rev-parse", "HEAD")
            write(
                root / POLICY.legacy_surface.LEDGER_RELATIVE_PATH,
                POLICY.legacy_surface.render_initial_ledger(root, baseline),
            )
            subprocess.run(["git", "add", "."], cwd=root, check=True)
            subprocess.run(["git", "commit", "-qm", "pr base"], cwd=root, check=True)
            pr_base = git_output(root, "rev-parse", "HEAD")
            subprocess.run(
                ["git", "commit", "--allow-empty", "-qm", "transition base"],
                cwd=root,
                check=True,
            )
            transition_base = git_output(root, "rev-parse", "HEAD")
            write_pending_active_contract(root, transition_base)
            write(
                source,
                '''
                fn original() { let _state: LocalState<u8>; }
                fn added() { let _state: LocalState<u16>; }
                ''',
            )
            ledger = POLICY.legacy_surface.load_ledger(
                root / POLICY.legacy_surface.LEDGER_RELATIVE_PATH
            )
            compare_ledger = POLICY.legacy_surface.load_ledger_at_ref(root, pr_base)
            assert compare_ledger is not None

            violations = POLICY.legacy_surface.check_ledger(
                root,
                ledger,
                required_roots=POLICY.legacy_surface.required_roots_from_disposition(root),
                compare_ledger=compare_ledger,
                compare_commit=pr_base,
            )
            rules = {violation.rule for violation in violations}

            self.assertIn("legacy-surface-active-growth", rules)
            self.assertIn("legacy-surface-active-checkpoint-required", rules)
            self.assertNotIn("legacy-surface-active-scanner-contract", rules)

    def test_active_v3_pending_scan_and_contract_validation_run_for_pre_ledger_pr_base(
        self,
    ) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            init_git_repository(root)
            write(
                root / "tools/vnext/package_disposition.toml",
                '''
                [packages.demo]
                path = "crates/demo"
                ''',
            )
            source = root / "crates/demo/src/lib.rs"
            write(source, "fn original() { let _state: LocalState<u8>; }")
            subprocess.run(["git", "add", "."], cwd=root, check=True)
            subprocess.run(["git", "commit", "-qm", "pre-ledger base"], cwd=root, check=True)
            pre_ledger_base = git_output(root, "rev-parse", "HEAD")
            write(
                root / POLICY.legacy_surface.LEDGER_RELATIVE_PATH,
                POLICY.legacy_surface.render_initial_ledger(root, pre_ledger_base),
            )
            subprocess.run(["git", "add", "."], cwd=root, check=True)
            subprocess.run(["git", "commit", "-qm", "transition base"], cwd=root, check=True)
            transition_base = git_output(root, "rev-parse", "HEAD")
            write_pending_active_contract(root, transition_base)
            write(
                source,
                '''
                fn original() { let _state: LocalState<u8>; }
                fn added() { let _state: LocalState<u16>; }
                ''',
            )
            ledger = POLICY.legacy_surface.load_ledger(
                root / POLICY.legacy_surface.LEDGER_RELATIVE_PATH
            )

            violations = POLICY.legacy_surface.check_ledger(
                root,
                ledger,
                required_roots=POLICY.legacy_surface.required_roots_from_disposition(root),
                compare_ledger=None,
                compare_commit=pre_ledger_base,
            )
            rules = {violation.rule for violation in violations}

            self.assertIn("legacy-surface-active-growth", rules)
            self.assertIn("legacy-surface-active-checkpoint-required", rules)

            contract_path = root / active_legacy_surface.CONTRACT_RELATIVE_PATH
            contract_text = contract_path.read_text(encoding="utf-8")
            contract_path.write_text(
                contract_text.replace(
                    active_legacy_surface.scanner_contract_digest(), "0" * 64
                ),
                encoding="utf-8",
            )

            tampered = POLICY.legacy_surface.check_ledger(
                root,
                ledger,
                required_roots=POLICY.legacy_surface.required_roots_from_disposition(root),
                compare_ledger=None,
                compare_commit=pre_ledger_base,
            )
            tampered_rules = {violation.rule for violation in tampered}

            self.assertIn("legacy-surface-active-scanner-contract", tampered_rules)
            self.assertIn("legacy-surface-active-scan-skipped", tampered_rules)

    def test_active_v3_pending_scan_rejects_an_unrelated_pr_compare_lineage(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            init_git_repository(root)
            write(
                root / "tools/vnext/package_disposition.toml",
                '''
                [packages.demo]
                path = "crates/demo"
                ''',
            )
            write(root / "crates/demo/src/lib.rs", "fn original() { let _state: LocalState<u8>; }")
            subprocess.run(["git", "add", "."], cwd=root, check=True)
            subprocess.run(["git", "commit", "-qm", "baseline"], cwd=root, check=True)
            baseline = git_output(root, "rev-parse", "HEAD")
            write(
                root / POLICY.legacy_surface.LEDGER_RELATIVE_PATH,
                POLICY.legacy_surface.render_initial_ledger(root, baseline),
            )
            subprocess.run(["git", "add", "."], cwd=root, check=True)
            subprocess.run(["git", "commit", "-qm", "transition base"], cwd=root, check=True)
            transition_base = git_output(root, "rev-parse", "HEAD")
            write_pending_active_contract(root, transition_base)
            tree = git_output(root, "rev-parse", f"{transition_base}^{{tree}}")
            unrelated_process = subprocess.run(
                ["git", "commit-tree", tree],
                cwd=root,
                check=True,
                input="unrelated compare\n",
                stdout=subprocess.PIPE,
                text=True,
            )
            unrelated = unrelated_process.stdout.strip()
            ledger = POLICY.legacy_surface.load_ledger(
                root / POLICY.legacy_surface.LEDGER_RELATIVE_PATH
            )
            compare_ledger = POLICY.legacy_surface.load_ledger_at_ref(root, unrelated)
            assert compare_ledger is not None

            violations = POLICY.legacy_surface.check_ledger(
                root,
                ledger,
                required_roots=POLICY.legacy_surface.required_roots_from_disposition(root),
                compare_ledger=compare_ledger,
                compare_commit=unrelated,
            )

            self.assertIn(
                "legacy-surface-active-compare-lineage",
                {violation.rule for violation in violations},
            )

    def test_active_v3_checkpoint_replays_committed_blobs(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            _transition_compare, checkpoint, _observations = (
                prepare_active_checkpoint_repository(root)
            )
            contract = active_legacy_surface.load_active_contract(root)

            violations = active_legacy_surface.check_checkpoint(
                POLICY.legacy_surface,
                root,
                checkpoint,
                {"crates/demo"},
                contract,
            )

            self.assertEqual([], violations)

    def test_active_v3_checkpoint_uses_historical_roots_after_new_clean_package(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            _transition_compare, checkpoint, _observations = (
                prepare_active_checkpoint_repository(root)
            )
            disposition_path = root / "tools/vnext/package_disposition.toml"
            write(
                disposition_path,
                disposition_path.read_text(encoding="utf-8")
                + '''

                [packages.future]
                path = "crates/future"
                ''',
            )
            write(root / "crates/future/src/lib.rs", "pub struct FuturePackage;")
            ledger_path = root / POLICY.legacy_surface.LEDGER_RELATIVE_PATH
            ledger_text = ledger_path.read_text(encoding="utf-8")
            write(
                ledger_path,
                ledger_text.replace(
                    "\n[[allowances]]",
                    '''

                    [[roots]]
                    path = "crates/future"
                    state = "migrated"

                    [[allowances]]''',
                    1,
                ),
            )
            ledger = POLICY.legacy_surface.load_ledger(ledger_path)
            compare_ledger = POLICY.legacy_surface.load_ledger_at_ref(root, checkpoint)
            assert compare_ledger is not None

            violations = POLICY.legacy_surface.check_ledger(
                root,
                ledger,
                required_roots=POLICY.legacy_surface.required_roots_from_disposition(
                    root
                ),
                compare_ledger=compare_ledger,
                compare_commit=checkpoint,
            )

            self.assertEqual([], violations)
            write(
                root / "crates/future/src/lib.rs",
                "use fret_ui::AppUi;\nfn legacy<T: AppUi<u8>>() {}",
            )

            growth = POLICY.legacy_surface.check_ledger(
                root,
                ledger,
                required_roots=POLICY.legacy_surface.required_roots_from_disposition(
                    root
                ),
                compare_ledger=compare_ledger,
                compare_commit=checkpoint,
            )
            growth_rules = {violation.rule for violation in growth}

            self.assertIn("legacy-surface-v3-checkpoint-growth", growth_rules)
            self.assertIn("legacy-surface-migrated-root", growth_rules)

    def test_active_v3_checkpoint_accepts_the_pre_transition_pr_base(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            transition_compare, checkpoint, _observations = (
                prepare_active_checkpoint_repository(root)
            )
            pre_transition = git_output(root, "rev-parse", f"{transition_compare}^")
            subprocess.run(["git", "add", "."], cwd=root, check=True)
            subprocess.run(["git", "commit", "-qm", "bind checkpoint"], cwd=root, check=True)
            contract = active_legacy_surface.load_active_contract(root)

            violations = active_legacy_surface.check_checkpoint(
                POLICY.legacy_surface,
                root,
                pre_transition,
                {"crates/demo"},
                contract,
            )

            self.assertEqual([], violations)
            self.assertNotEqual(pre_transition, transition_compare)
            self.assertNotEqual(transition_compare, checkpoint)

    def test_active_v3_checkpoint_replays_pre_transition_base_from_trusted_binding(
        self,
    ) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            transition_compare, checkpoint, observations = (
                prepare_active_checkpoint_repository(root)
            )
            pre_transition = git_output(root, "rev-parse", f"{transition_compare}^")
            subprocess.run(["git", "add", "."], cwd=root, check=True)
            subprocess.run(["git", "commit", "-qm", "bind checkpoint"], cwd=root, check=True)
            key = (
                observations[0].root,
                observations[0].path.as_posix(),
                observations[0].rule,
            )
            write(root / "crates/demo/src/lib.rs", "fn render() { replacement(); }")
            write(
                root / active_legacy_surface.CHECKPOINT_LEDGER_RELATIVE_PATH,
                ACTIVE_CHECKPOINT_GENERATOR.render_checkpoint_ledger(
                    checkpoint, observations, allowances={key: ()}
                ),
            )

            violations = POLICY.legacy_surface.check_ledger(
                root,
                POLICY.legacy_surface.load_ledger(
                    root / POLICY.legacy_surface.LEDGER_RELATIVE_PATH
                ),
                required_roots=POLICY.legacy_surface.required_roots_from_disposition(
                    root
                ),
                compare_commit=pre_transition,
            )

            self.assertEqual([], violations)

    def test_active_v3_checkpoint_refuses_a_pre_shrunk_binding(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            transition_compare, checkpoint, observations = (
                prepare_active_checkpoint_repository(root)
            )
            pre_transition = git_output(root, "rev-parse", f"{transition_compare}^")
            key = (
                observations[0].root,
                observations[0].path.as_posix(),
                observations[0].rule,
            )
            write(root / "crates/demo/src/lib.rs", "fn render() { replacement(); }")
            write(
                root / active_legacy_surface.CHECKPOINT_LEDGER_RELATIVE_PATH,
                ACTIVE_CHECKPOINT_GENERATOR.render_checkpoint_ledger(
                    checkpoint, observations, allowances={key: ()}
                ),
            )
            subprocess.run(["git", "add", "."], cwd=root, check=True)
            subprocess.run(
                ["git", "commit", "-qm", "bind checkpoint with shrink"],
                cwd=root,
                check=True,
            )

            violations = POLICY.legacy_surface.check_ledger(
                root,
                POLICY.legacy_surface.load_ledger(
                    root / POLICY.legacy_surface.LEDGER_RELATIVE_PATH
                ),
                required_roots=POLICY.legacy_surface.required_roots_from_disposition(
                    root
                ),
                compare_commit=pre_transition,
            )

            rules = {violation.rule for violation in violations}
            self.assertIn("legacy-surface-v3-checkpoint-binding-untrusted", rules)
            self.assertIn("legacy-surface-v3-checkpoint-initial-shrink", rules)

    def test_active_v3_checkpoint_refuses_an_unreadable_first_binding(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            transition_compare, checkpoint, observations = (
                prepare_active_checkpoint_repository(root)
            )
            pre_transition = git_output(root, "rev-parse", f"{transition_compare}^")
            ledger_path = root / active_legacy_surface.CHECKPOINT_LEDGER_RELATIVE_PATH
            write(ledger_path, "allowances = [")
            subprocess.run(["git", "add", "."], cwd=root, check=True)
            subprocess.run(
                ["git", "commit", "-qm", "bind unreadable checkpoint ledger"],
                cwd=root,
                check=True,
            )
            write(
                ledger_path,
                ACTIVE_CHECKPOINT_GENERATOR.render_checkpoint_ledger(
                    checkpoint, observations
                ),
            )
            subprocess.run(["git", "add", "."], cwd=root, check=True)
            subprocess.run(
                ["git", "commit", "-qm", "repair checkpoint ledger"],
                cwd=root,
                check=True,
            )

            violations = POLICY.legacy_surface.check_ledger(
                root,
                POLICY.legacy_surface.load_ledger(
                    root / POLICY.legacy_surface.LEDGER_RELATIVE_PATH
                ),
                required_roots=POLICY.legacy_surface.required_roots_from_disposition(
                    root
                ),
                compare_commit=pre_transition,
            )

            self.assertIn(
                "legacy-surface-v3-checkpoint-binding-untrusted",
                {violation.rule for violation in violations},
            )

    def test_active_v3_checkpoint_refuses_source_shrink_before_binding(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            transition_compare, checkpoint, observations = (
                prepare_active_checkpoint_repository(root)
            )
            pre_transition = git_output(root, "rev-parse", f"{transition_compare}^")
            key = (
                observations[0].root,
                observations[0].path.as_posix(),
                observations[0].rule,
            )
            write(root / "crates/demo/src/lib.rs", "fn render() { replacement(); }")
            subprocess.run(["git", "add", "."], cwd=root, check=True)
            subprocess.run(
                ["git", "commit", "-qm", "remove source before checkpoint binding"],
                cwd=root,
                check=True,
            )
            write(
                root / active_legacy_surface.CHECKPOINT_LEDGER_RELATIVE_PATH,
                ACTIVE_CHECKPOINT_GENERATOR.render_checkpoint_ledger(
                    checkpoint, observations, allowances={key: ()}
                ),
            )
            subprocess.run(["git", "add", "."], cwd=root, check=True)
            subprocess.run(
                ["git", "commit", "-qm", "shrink checkpoint ledger"],
                cwd=root,
                check=True,
            )

            violations = POLICY.legacy_surface.check_ledger(
                root,
                POLICY.legacy_surface.load_ledger(
                    root / POLICY.legacy_surface.LEDGER_RELATIVE_PATH
                ),
                required_roots=POLICY.legacy_surface.required_roots_from_disposition(
                    root
                ),
                compare_commit=pre_transition,
            )

            self.assertIn(
                "legacy-surface-v3-checkpoint-binding-untrusted",
                {violation.rule for violation in violations},
            )

    def test_active_v3_initial_checkpoint_binding_cannot_pre_shrink(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            _transition_compare, checkpoint, observations = (
                prepare_active_checkpoint_repository(root)
            )
            key = (
                observations[0].root,
                observations[0].path.as_posix(),
                observations[0].rule,
            )
            write(
                root / active_legacy_surface.CHECKPOINT_LEDGER_RELATIVE_PATH,
                ACTIVE_CHECKPOINT_GENERATOR.render_checkpoint_ledger(
                    checkpoint, observations, allowances={key: ()}
                ),
            )
            write(root / "crates/demo/src/lib.rs", "fn render() { replacement(); }")
            contract = active_legacy_surface.load_active_contract(root)

            violations = active_legacy_surface.check_checkpoint(
                POLICY.legacy_surface,
                root,
                checkpoint,
                {"crates/demo"},
                contract,
            )

            self.assertIn(
                "legacy-surface-v3-checkpoint-initial-shrink",
                {item.rule for item in violations},
            )

    def test_active_v3_checkpoint_rejects_baseline_edits_and_entry_removal(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            _transition_compare, checkpoint, observations = (
                prepare_active_checkpoint_repository(root)
            )
            subprocess.run(["git", "add", "."], cwd=root, check=True)
            subprocess.run(["git", "commit", "-qm", "activate checkpoint"], cwd=root, check=True)
            compare = git_output(root, "rev-parse", "HEAD")
            contract = active_legacy_surface.load_active_contract(root)
            original_fingerprint = observations[0].fingerprints[0]
            tampered_fingerprint = "0" * 64
            ledger_path = root / active_legacy_surface.CHECKPOINT_LEDGER_RELATIVE_PATH
            tampered = ledger_path.read_text(encoding="utf-8").replace(
                original_fingerprint, tampered_fingerprint
            )
            write(ledger_path, tampered)

            baseline_violations = active_legacy_surface.check_checkpoint(
                POLICY.legacy_surface,
                root,
                compare,
                {"crates/demo"},
                contract,
            )

            self.assertIn(
                "legacy-surface-v3-checkpoint-baseline-edited",
                {item.rule for item in baseline_violations},
            )
            write(
                ledger_path,
                ACTIVE_CHECKPOINT_GENERATOR.render_checkpoint_ledger(checkpoint, []),
            )

            removal_violations = active_legacy_surface.check_checkpoint(
                POLICY.legacy_surface,
                root,
                compare,
                {"crates/demo"},
                contract,
            )

            self.assertIn(
                "legacy-surface-v3-checkpoint-entry-removed",
                {item.rule for item in removal_violations},
            )

    def test_active_v3_checkpoint_blocks_remove_then_readd(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            _transition_compare, checkpoint, observations = (
                prepare_active_checkpoint_repository(root)
            )
            subprocess.run(["git", "add", "."], cwd=root, check=True)
            subprocess.run(["git", "commit", "-qm", "activate checkpoint"], cwd=root, check=True)
            source = root / "crates/demo/src/lib.rs"
            write(source, "fn render() { replacement(); }")
            key = (
                observations[0].root,
                observations[0].path.as_posix(),
                observations[0].rule,
            )
            write(
                root / active_legacy_surface.CHECKPOINT_LEDGER_RELATIVE_PATH,
                ACTIVE_CHECKPOINT_GENERATOR.render_checkpoint_ledger(
                    checkpoint, observations, allowances={key: ()}
                ),
            )
            compare = git_output(root, "rev-parse", "HEAD")
            contract = active_legacy_surface.load_active_contract(root)

            shrink_violations = active_legacy_surface.check_checkpoint(
                POLICY.legacy_surface,
                root,
                compare,
                {"crates/demo"},
                contract,
            )

            self.assertEqual([], shrink_violations)
            subprocess.run(["git", "add", "."], cwd=root, check=True)
            subprocess.run(["git", "commit", "-qm", "remove legacy callsite"], cwd=root, check=True)
            compare = git_output(root, "rev-parse", "HEAD")
            write(
                source,
                "fn render() { let state: LocalState<u8> = make_state(); consume(state); }",
            )

            readd_violations = active_legacy_surface.check_checkpoint(
                POLICY.legacy_surface,
                root,
                compare,
                {"crates/demo"},
                contract,
            )

            self.assertIn(
                "legacy-surface-v3-checkpoint-observed-count",
                {item.rule for item in readd_violations},
            )
            write(
                root / active_legacy_surface.CHECKPOINT_LEDGER_RELATIVE_PATH,
                ACTIVE_CHECKPOINT_GENERATOR.render_checkpoint_ledger(
                    checkpoint, observations
                ),
            )

            growth_violations = active_legacy_surface.check_checkpoint(
                POLICY.legacy_surface,
                root,
                compare,
                {"crates/demo"},
                contract,
            )

            self.assertIn(
                "legacy-surface-v3-checkpoint-allowance-growth",
                {item.rule for item in growth_violations},
            )

    def test_active_v3_checkpoint_generator_is_reproducible(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            _transition_compare, checkpoint, _observations = (
                prepare_active_checkpoint_repository(root)
            )
            pending_text = git_output(
                root,
                "show",
                f"{checkpoint}:{active_legacy_surface.CONTRACT_RELATIVE_PATH.as_posix()}",
            )
            write(root / active_legacy_surface.CONTRACT_RELATIVE_PATH, pending_text)
            (root / active_legacy_surface.CHECKPOINT_LEDGER_RELATIVE_PATH).unlink()
            command = [
                sys.executable,
                str(TOOLS_DIR / "vnext/generate_legacy_surface_checkpoint.py"),
                "--root",
                str(root),
                "--checkpoint-commit",
                checkpoint,
            ]

            first = subprocess.run(command, check=False, capture_output=True, text=True)
            first_ledger = (
                root / active_legacy_surface.CHECKPOINT_LEDGER_RELATIVE_PATH
            ).read_text(encoding="utf-8")
            second = subprocess.run(command, check=False, capture_output=True, text=True)

            self.assertEqual(0, first.returncode, first.stderr)
            self.assertEqual(0, second.returncode, second.stderr)
            self.assertEqual(
                first_ledger,
                (root / active_legacy_surface.CHECKPOINT_LEDGER_RELATIVE_PATH).read_text(
                    encoding="utf-8"
                ),
            )
            self.assertEqual(None, active_legacy_surface.validate_contract(root))

    def test_active_v3_checkpoint_generator_rejects_growth_without_writing(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            _transition_compare, checkpoint, _observations = (
                prepare_active_checkpoint_repository(root)
            )
            pending_text = git_output(
                root,
                "show",
                f"{checkpoint}:{active_legacy_surface.CONTRACT_RELATIVE_PATH.as_posix()}",
            )
            write(root / active_legacy_surface.CONTRACT_RELATIVE_PATH, pending_text)
            (root / active_legacy_surface.CHECKPOINT_LEDGER_RELATIVE_PATH).unlink()
            write(
                root / "crates/demo/src/lib.rs",
                """
                fn render() {
                    let first: LocalState<u8> = make_state();
                    let second: LocalState<u16> = make_state();
                    consume((first, second));
                }
                """,
            )
            subprocess.run(["git", "add", "."], cwd=root, check=True)
            subprocess.run(["git", "commit", "-qm", "invalid transition"], cwd=root, check=True)
            invalid_checkpoint = git_output(root, "rev-parse", "HEAD")
            ledger_path = root / active_legacy_surface.CHECKPOINT_LEDGER_RELATIVE_PATH
            write(ledger_path, "sentinel = 'unchanged'\n")
            before_contract = (
                root / active_legacy_surface.CONTRACT_RELATIVE_PATH
            ).read_text(encoding="utf-8")
            command = [
                sys.executable,
                str(TOOLS_DIR / "vnext/generate_legacy_surface_checkpoint.py"),
                "--root",
                str(root),
                "--checkpoint-commit",
                invalid_checkpoint,
            ]

            completed = subprocess.run(
                command, check=False, capture_output=True, text=True
            )

            self.assertNotEqual(0, completed.returncode)
            self.assertIn("did not pass the pending U7 transition gate", completed.stderr)
            self.assertEqual("sentinel = 'unchanged'\n", ledger_path.read_text())
            self.assertEqual(
                before_contract,
                (root / active_legacy_surface.CONTRACT_RELATIVE_PATH).read_text(
                    encoding="utf-8"
                ),
            )

    def test_similar_vnext_names_do_not_match_retired_rules(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write(
                root / "crates/demo/src/lib.rs",
                "pub struct RenderOnce; pub struct GlobalElementId; pub struct PluginMetadata;",
            )

            observations = POLICY.legacy_surface.scan_observations(root, {"crates/demo"})

            self.assertEqual([], observations)

    def test_generator_uses_canonical_commit_blobs_and_is_reproducible(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            temp_root = Path(tmp)
            root = temp_root / "repo"
            baseline_commit, baseline_source = prepare_legacy_baseline_repository(root)
            write(
                root / "crates/demo/src/lib.rs",
                "fn replacement() { let _state: LocalState<u16>; }",
            )
            output = temp_root / "outside-ledger.toml"
            command = [
                sys.executable,
                str(TOOLS_DIR / "generate_legacy_surface_baseline.py"),
                "--root",
                str(root),
                "--baseline-commit",
                baseline_commit[:12],
                "--output",
                str(output),
            ]

            first = subprocess.run(command, check=False, capture_output=True, text=True)

            self.assertEqual(0, first.returncode, first.stderr)
            ledger = tomllib.loads(output.read_text(encoding="utf-8"))
            self.assertEqual(baseline_commit, ledger["baseline_commit"])
            row = next(
                entry
                for entry in ledger["allowances"]
                if entry["rule"] == "state.local-state"
            )
            baseline_fingerprint = POLICY.legacy_surface.callsite_fingerprint(
                "state.local-state",
                baseline_source,
                "LocalState",
            )
            replacement_fingerprint = POLICY.legacy_surface.callsite_fingerprint(
                "state.local-state",
                "fn replacement() { let _state: LocalState<u16>; }",
                "LocalState",
            )
            self.assertEqual([baseline_fingerprint], row["baseline_fingerprints"])
            self.assertNotIn(replacement_fingerprint, row["baseline_fingerprints"])

            second = subprocess.run(command, check=False, capture_output=True, text=True)
            self.assertEqual(0, second.returncode, second.stderr)
            self.assertIn("unchanged", second.stdout)

            corrupted = output.read_text(encoding="utf-8") + "# local corruption\n"
            output.write_text(corrupted, encoding="utf-8")
            third = subprocess.run(command, check=False, capture_output=True, text=True)
            self.assertNotEqual(0, third.returncode)
            self.assertIn("refusing to rewrite", third.stderr)
            self.assertEqual(corrupted, output.read_text(encoding="utf-8"))

    def test_generator_explicitly_rebinds_an_uncommitted_bootstrap_ledger(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "repo"
            compare_commit, _ = prepare_legacy_baseline_repository(root)
            generator = [
                sys.executable,
                str(TOOLS_DIR / "generate_legacy_surface_baseline.py"),
                "--root",
                str(root),
            ]

            initial = subprocess.run(
                [*generator, "--baseline-commit", compare_commit],
                check=False,
                capture_output=True,
                text=True,
            )
            self.assertEqual(0, initial.returncode, initial.stderr)
            ledger_path = root / POLICY.legacy_surface.LEDGER_RELATIVE_PATH
            initial_text = ledger_path.read_text(encoding="utf-8")

            write(
                root / "crates/demo/src/lib.rs",
                "fn foundation() { let _state: LocalState<u16>; }",
            )
            subprocess.run(
                [
                    "git",
                    "add",
                    "crates/demo/src/lib.rs",
                    "tools/vnext/package_disposition.toml",
                ],
                cwd=root,
                check=True,
            )
            subprocess.run(
                ["git", "commit", "-qm", "foundation"],
                cwd=root,
                check=True,
            )
            foundation_commit = git_output(root, "rev-parse", "HEAD")

            refused = subprocess.run(
                [*generator, "--baseline-commit", foundation_commit],
                check=False,
                capture_output=True,
                text=True,
            )
            self.assertNotEqual(0, refused.returncode)
            self.assertIn("refusing to rewrite", refused.stderr)
            self.assertEqual(initial_text, ledger_path.read_text(encoding="utf-8"))

            replaced = subprocess.run(
                [
                    *generator,
                    "--baseline-commit",
                    foundation_commit,
                    "--replace-existing",
                ],
                check=False,
                capture_output=True,
                text=True,
            )
            self.assertEqual(0, replaced.returncode, replaced.stderr)
            self.assertIn("replaced", replaced.stdout)
            ledger = tomllib.loads(ledger_path.read_text(encoding="utf-8"))
            self.assertEqual(foundation_commit, ledger["baseline_commit"])
            self.assertEqual(
                [],
                POLICY._check_legacy_surface_ledger(
                    root,
                    compare_ref=compare_commit,
                    required=True,
                ),
            )

    def test_generator_atomic_replacement_failure_preserves_existing_ledger(
        self,
    ) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            output = Path(tmp) / "legacy-surface.toml"
            output.write_text("old ledger\n", encoding="utf-8")

            with patch.object(
                gate_lib.os,
                "replace",
                side_effect=OSError("publish failed"),
            ):
                with self.assertRaisesRegex(OSError, "publish failed"):
                    GENERATOR.atomic_write_text(output, "new ledger\n")

            self.assertEqual("old ledger\n", output.read_text(encoding="utf-8"))
            self.assertEqual([output], list(output.parent.iterdir()))

    def test_initial_introduction_rebuilds_baseline_from_git_blobs(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "repo"
            baseline_commit, _ = prepare_legacy_baseline_repository(root)
            generator = subprocess.run(
                [
                    sys.executable,
                    str(TOOLS_DIR / "generate_legacy_surface_baseline.py"),
                    "--root",
                    str(root),
                    "--baseline-commit",
                    baseline_commit,
                ],
                check=False,
                capture_output=True,
                text=True,
            )
            self.assertEqual(0, generator.returncode, generator.stderr)

            violations = POLICY._check_legacy_surface_ledger(
                root,
                compare_ref=baseline_commit,
                required=True,
            )
            self.assertEqual([], violations)

            unavailable = POLICY._check_legacy_surface_ledger(
                root,
                compare_ref="missing-comparison-ref",
                required=True,
            )
            self.assertEqual(
                {"legacy-surface-ledger-unreadable"},
                {v.rule for v in unavailable},
            )

            ledger_path = root / POLICY.legacy_surface.LEDGER_RELATIVE_PATH
            text = ledger_path.read_text(encoding="utf-8")
            ledger = tomllib.loads(text)
            fingerprint = ledger["allowances"][0]["baseline_fingerprints"][0]
            ledger_path.write_text(text.replace(fingerprint, "0" * 64), encoding="utf-8")

            forged = POLICY._check_legacy_surface_ledger(
                root,
                compare_ref=baseline_commit,
                required=True,
            )
            self.assertIn("legacy-surface-baseline-content", {v.rule for v in forged})

    def test_retired_root_is_an_append_only_zero_allowance_tombstone(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            key = ("crates/demo", "crates/demo/src/lib.rs", "state.local-state")
            fingerprint = POLICY.legacy_surface.callsite_fingerprint(
                "state.local-state",
                "fn old() { let _state: LocalState<u8>; }",
                "LocalState",
            )
            base = legacy_ledger(
                roots=[("crates/demo", "coexisting")],
                allowances=[(*key, 1, 1)],
                fingerprints={key: ([fingerprint], [fingerprint])},
            )
            retired = legacy_ledger(
                roots=[("crates/demo", "migrated")],
                allowances=[(*key, 1, 0)],
                fingerprints={key: ([fingerprint], [])},
            )

            self.assertEqual(
                [],
                self.check(
                    root,
                    retired,
                    required_roots=set(),
                    compare_ledger=base,
                ),
            )

            nonzero = legacy_ledger(
                roots=[("crates/demo", "migrated")],
                allowances=[(*key, 1, 1)],
                fingerprints={key: ([fingerprint], [fingerprint])},
            )
            violations = self.check(
                root,
                nonzero,
                required_roots=set(),
                compare_ledger=base,
            )
            self.assertIn("legacy-surface-root-tombstone", {v.rule for v in violations})

            removed = legacy_ledger(roots=[], allowances=[])
            removed_violations = self.check(
                root,
                removed,
                required_roots=set(),
                compare_ledger=base,
            )
            self.assertIn("legacy-surface-root-removed", {v.rule for v in removed_violations})

    def test_main_surface_gate_requires_a_comparison_ref(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write(root / "crates/demo/src/lib.rs", "fn render(_: &mut AppUi<'_, '_>) {}")
            write(
                root / "tools/vnext/package_disposition.toml",
                """
                [packages.demo]
                path = "crates/demo"
                """,
            )
            write(
                root / POLICY.legacy_surface.LEDGER_RELATIVE_PATH,
                f"""
                schema_version = 2
                scanner_contract_version = 2
                baseline_commit = {('a' * 40)!r}
                scanner_contract_sha256 = {
                    POLICY.legacy_surface.scanner_contract_digest()!r
                }

                [[roots]]
                path = "."
                state = "migrated"

                [[roots]]
                path = ".github"
                state = "migrated"

                [[roots]]
                path = "crates/demo"
                state = "migrated"

                [[roots]]
                path = "docs"
                state = "migrated"

                [[roots]]
                path = "tools"
                state = "migrated"
                """,
            )

            violations = POLICY.check_surface_policy(
                root,
                default_surfaces=[],
                advanced_manual_surfaces=[],
                comparison_surfaces=[],
                internal_harness_surfaces=[],
                renderer_lab_surfaces=[],
                policy_recipe_surfaces=[],
                mechanism_root_surfaces=[],
                public_example_scan_roots=[],
                enforce_legacy_surface=True,
            )

            self.assertEqual(
                {"legacy-surface-compare-ref-required"},
                {v.rule for v in violations},
            )

    def test_required_repository_ledger_cannot_be_deleted(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)

            violations = POLICY.check_surface_policy(
                root,
                default_surfaces=[],
                advanced_manual_surfaces=[],
                comparison_surfaces=[],
                internal_harness_surfaces=[],
                renderer_lab_surfaces=[],
                policy_recipe_surfaces=[],
                mechanism_root_surfaces=[],
                public_example_scan_roots=[],
                enforce_legacy_surface=True,
            )

            self.assertEqual(1, len(violations))
            self.assertEqual("legacy-surface-ledger-missing", violations[0].rule)


class ActiveCheckpointShrinkerTests(unittest.TestCase):
    @staticmethod
    def observation(
        *, path: str = "crates/demo/src/lib.rs", fingerprints: tuple[str, ...]
    ) -> active_legacy_surface.ActiveObservation:
        return active_legacy_surface.ActiveObservation(
            root="crates/demo",
            path=Path(path),
            rule="rule.demo",
            count=len(fingerprints),
            fingerprints=fingerprints,
            line_no=1,
            source="",
        )

    @staticmethod
    def record(
        *, allowance_fingerprints: tuple[str, ...]
    ) -> active_legacy_surface.CheckpointRecord:
        return active_legacy_surface.CheckpointRecord(
            baseline=2,
            allowance=len(allowance_fingerprints),
            baseline_fingerprints=("a", "b"),
            allowance_fingerprints=allowance_fingerprints,
        )

    def test_monotonic_shrink_accepts_a_subset_of_the_current_allowance(self) -> None:
        observation = self.observation(fingerprints=("a",))
        key = (observation.root, observation.path.as_posix(), observation.rule)

        errors = ACTIVE_CHECKPOINT_SHRINKER.monotonic_shrink_errors(
            {key: self.record(allowance_fingerprints=("a", "b"))},
            {key: observation},
        )

        self.assertEqual([], errors)

    def test_monotonic_shrink_rejects_replacement_fingerprints(self) -> None:
        observation = self.observation(fingerprints=("c",))
        key = (observation.root, observation.path.as_posix(), observation.rule)

        errors = ACTIVE_CHECKPOINT_SHRINKER.monotonic_shrink_errors(
            {key: self.record(allowance_fingerprints=("a", "b"))},
            {key: observation},
        )

        self.assertEqual(1, len(errors))
        self.assertIn("replace or grow", errors[0])

    def test_monotonic_shrink_rejects_a_new_checkpoint_row(self) -> None:
        observation = self.observation(fingerprints=("a",))
        key = (observation.root, observation.path.as_posix(), observation.rule)

        errors = ACTIVE_CHECKPOINT_SHRINKER.monotonic_shrink_errors(
            {},
            {key: observation},
        )

        self.assertEqual(1, len(errors))
        self.assertIn("no frozen checkpoint row", errors[0])

    def test_current_allowances_clear_rows_absent_from_the_worktree(self) -> None:
        present = self.observation(fingerprints=("a",))
        absent = self.observation(
            path="crates/demo/src/removed.rs", fingerprints=("b",)
        )
        present_key = (present.root, present.path.as_posix(), present.rule)
        absent_key = (absent.root, absent.path.as_posix(), absent.rule)

        allowances = ACTIVE_CHECKPOINT_SHRINKER.current_allowances(
            [present, absent],
            {present_key: present},
        )

        self.assertEqual(("a",), allowances[present_key])
        self.assertEqual((), allowances[absent_key])

    def test_replacement_callsites_names_the_unfrozen_source(self) -> None:
        active_file = active_legacy_surface.ActiveFile(
            root="crates/demo",
            path=Path("crates/demo/src/lib.rs"),
            tokens=("pub", "struct", "Replacement"),
            callsites=(
                active_legacy_surface.ActiveCallsite(
                    rule="rule.demo",
                    token_index=2,
                    owner="module",
                    line_no=7,
                    source="pub struct Replacement;",
                    host_shape=None,
                    transition_anchor=None,
                ),
            ),
        )
        key = (active_file.root, active_file.path.as_posix(), "rule.demo")

        replacements = ACTIVE_CHECKPOINT_SHRINKER.replacement_callsites(
            {key: self.record(allowance_fingerprints=("a", "b"))},
            {(active_file.root, active_file.path.as_posix()): active_file},
        )

        self.assertEqual(1, len(replacements))
        self.assertIn("crates/demo/src/lib.rs:7", replacements[0])
        self.assertIn("pub struct Replacement;", replacements[0])


if __name__ == "__main__":
    unittest.main()
