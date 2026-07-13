#!/usr/bin/env python3

from __future__ import annotations

import importlib.util
import subprocess
import sys
import tempfile
import textwrap
import tomllib
import unittest
from pathlib import Path
from types import ModuleType
from unittest.mock import patch


TOOLS_DIR = Path(__file__).parent
if str(TOOLS_DIR) not in sys.path:
    sys.path.insert(0, str(TOOLS_DIR))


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


POLICY = load_surface_policy_module()
GENERATOR = load_legacy_generator_module()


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
                GENERATOR.os,
                "replace",
                side_effect=OSError("publish failed"),
            ):
                with self.assertRaisesRegex(OSError, "publish failed"):
                    GENERATOR._atomic_write_text(output, "new ledger\n")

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


if __name__ == "__main__":
    unittest.main()
