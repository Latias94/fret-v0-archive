#!/usr/bin/env python3

from __future__ import annotations

import ast
import builtins
import contextlib
import importlib.util
import inspect
import io
import os
import re
import subprocess
import sys
import tempfile
import textwrap
import unittest
from pathlib import Path
from types import ModuleType
from unittest import mock

from vnext_code_retention import source_index as SOURCE_INDEX
from vnext_code_retention import rust_syntax as RUST_SYNTAX


def load_checker() -> ModuleType:
    path = Path(__file__).with_name("check_code_retention_zones.py")
    spec = importlib.util.spec_from_file_location("check_code_retention_zones", path)
    assert spec is not None
    module = importlib.util.module_from_spec(spec)
    assert spec.loader is not None
    import sys

    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


CHECKER = load_checker()


def retained(path: str, item: str, field: str) -> str:
    return textwrap.dedent(
        f"""
        [[retained_zone]]
        path = {path!r}
        item = {item!r}
        field = {field!r}
        """
    )


def debt(
    path: str,
    item: str,
    field: str,
    signature: str,
    hazards: list[str],
    *,
    reason: str = "U9 migration debt",
) -> str:
    rendered_hazards = ", ".join(repr(value) for value in hazards)
    return textwrap.dedent(
        f"""
        [[temporary_debt]]
        path = {path!r}
        item = {item!r}
        field = {field!r}
        type_signature = {signature!r}
        hazards = [{rendered_hazards}]
        reason = {reason!r}
        """
    )


def allowance(
    path: str,
    item: str,
    field: str,
    signature: str,
    hazards: list[str],
) -> str:
    rendered_hazards = ", ".join(repr(value) for value in hazards)
    return textwrap.dedent(
        f"""
        [[frame_local_allowance]]
        path = {path!r}
        item = {item!r}
        field = {field!r}
        category = "panic_payload"
        type_signature = {signature!r}
        hazards = [{rendered_hazards}]
        reason = "Caught and disposed before the frame safe point"
        """
    )


def removed_symbols(
    roots: tuple[str, ...] = ("src",),
    identifiers: tuple[str, ...] = ("TextInputInsertFilter", "InputTextCustomFilter"),
) -> str:
    rendered_roots = ", ".join(repr(value) for value in roots)
    rendered_identifiers = ", ".join(repr(value) for value in identifiers)
    return textwrap.dedent(
        f"""
        [removed_symbols]
        production_rust_roots = [{rendered_roots}]
        identifiers = [{rendered_identifiers}]
        """
    )


def forbidden_token_sequence(
    path: str = "src/lib.rs",
    tokens: tuple[str, ...] = (
        ".",
        "instances",
        ".",
        "iter",
        "(",
        ")",
    ),
) -> str:
    rendered_tokens = ", ".join(repr(value) for value in tokens)
    return textwrap.dedent(
        f"""
        [[forbidden_token_sequence]]
        path = {path!r}
        tokens = [{rendered_tokens}]
        reason = "identity lookups must use the authoritative reverse index"
        """
    )


def migrated_element_states(
    roots: tuple[str, ...] = ("src",),
    states: tuple[
        tuple[str, str, tuple[str, ...]],
        ...,
    ] = (
        (
            "production/src/owner.rs",
            "MigratedFixtureState",
            ("crate::MigratedFixtureState",),
        ),
    ),
) -> str:
    rendered_roots = ", ".join(repr(value) for value in roots)
    rendered_states = "".join(
        textwrap.dedent(
            f"""
            [[migrated_element_state]]
            path = {path!r}
            item = {item!r}
            rust_paths = [{", ".join(repr(value) for value in rust_paths)}]
            reference_inventory_sha256 = "AUTO"
            """
        )
        for path, item, rust_paths in states
    )
    return (
        textwrap.dedent(
            f"""
            [migrated_element_states]
            production_rust_roots = [{rendered_roots}]
            """
        )
        + rendered_states
    )


def generic_element_state_boundary(
    path: str = "src/pressable.rs",
    allowed_state_path: str = "src/hooks.rs",
    allowed_state_item: str = "PressableActionHooks",
    allowed_state_rust_paths: tuple[str, ...] = (
        "crate::hooks::PressableActionHooks",
    ),
    access_identifiers: tuple[str, ...] = (
        "with_element_state",
    ),
) -> str:
    rendered_paths = ", ".join(repr(value) for value in allowed_state_rust_paths)
    accessors = "".join(
        textwrap.dedent(
            f"""
            [[generic_element_state_accessor]]
            path = "src/access.rs"
            item = {identifier!r}
            rust_paths = ["crate::access::{identifier}"]
            """
        )
        for identifier in access_identifiers
    )
    return accessors + textwrap.dedent(
        f"""
        [[generic_element_state_boundary]]
        path = {path!r}
        allowed_state_path = {allowed_state_path!r}
        allowed_state_item = {allowed_state_item!r}
        allowed_state_rust_paths = [{rendered_paths}]
        """
    )


def forbidden_generic_element_state_boundary(
    path: str = "src/scroll.rs",
    access_identifiers: tuple[str, ...] = (
        "with_element_state",
    ),
) -> str:
    accessors = "".join(
        textwrap.dedent(
            f"""
            [[generic_element_state_accessor]]
            path = "src/access.rs"
            item = {identifier!r}
            rust_paths = ["crate::access::{identifier}"]
            """
        )
        for identifier in access_identifiers
    )
    return accessors + textwrap.dedent(
        f"""
        [[generic_element_state_boundary]]
        path = {path!r}
        """
    )


def generic_element_state_access(
    roots: tuple[str, ...] = ("src",),
) -> str:
    rendered_roots = ", ".join(repr(value) for value in roots)
    return textwrap.dedent(
        f"""
        [generic_element_state_access]
        production_rust_roots = [{rendered_roots}]
        reference_inventory_sha256 = "AUTO"
        """
    )


def universal_element_dispatch_access(
    roots: tuple[str, ...] = ("src",),
    definitions: tuple[tuple[str, str, tuple[str, ...]], ...] = (),
    identifiers: tuple[str, ...] = (),
    definition_path: str = "src/dispatch.rs",
) -> str:
    if identifiers:
        path_parts = Path(definition_path).parts
        try:
            src_index = path_parts.index("src")
        except ValueError:
            src_index = len(path_parts) - 1
        source_parts = list(path_parts[src_index + 1 :])
        filename = source_parts.pop()
        if filename not in {"lib.rs", "main.rs", "mod.rs"}:
            source_parts.append(Path(filename).stem)
        definitions = tuple(
            (
                definition_path,
                identifier,
                (("crate::" + "::".join((*source_parts, identifier))).replace(
                    "crate::::",
                    "crate::",
                ),),
            )
            for identifier in identifiers
        )
    rendered_roots = ", ".join(repr(value) for value in roots)
    rendered_definitions = "".join(
        textwrap.dedent(
            f"""
            [[universal_element_dispatch_accessor]]
            path = {path!r}
            item = {item!r}
            rust_paths = [{", ".join(repr(value) for value in rust_paths)}]
            """
        )
        for path, item, rust_paths in definitions
    )
    return rendered_definitions + textwrap.dedent(
        f"""
        [universal_element_dispatch_access]
        production_rust_roots = [{rendered_roots}]
        reference_inventory_sha256 = "AUTO"
        """
    )


def retained_owner(
    path: str,
    item: str,
    inventory_sha256: str,
    fully_analyzed_fields: tuple[str, ...],
    coverage_debt: str | None = None,
    rust_paths: tuple[str, ...] = (),
) -> str:
    rendered_fields = ", ".join(repr(value) for value in fully_analyzed_fields)
    rendered_paths = ", ".join(repr(value) for value in rust_paths)
    rendered_debt = (
        f"temporary_coverage_debt = {coverage_debt!r}\n" if coverage_debt else ""
    )
    return textwrap.dedent(
        f"""
        [[retained_owner]]
        path = {path!r}
        item = {item!r}
        rust_paths = [{rendered_paths}]
        field_inventory_sha256 = {inventory_sha256!r}
        fully_analyzed_fields = [{rendered_fields}]
        {rendered_debt}
        """
    )


def sealed_type(path: str, item: str, rust_paths: tuple[str, ...] = ()) -> str:
    rendered_paths = ", ".join(repr(value) for value in rust_paths)
    return textwrap.dedent(
        f"""
        [[sealed_type]]
        path = {path!r}
        item = {item!r}
        rust_paths = [{rendered_paths}]
        """
    )


def owner_inventory(source: str, *, path: str, item: str) -> str:
    unit = CHECKER.parse_rust(path, textwrap.dedent(source))
    return CHECKER.retained_owner_inventory_sha256(unit.items[item][0])


class Fixture:
    def __init__(self, root: Path) -> None:
        self.root = root
        (root / "src").mkdir(parents=True)
        (root / "production/src").mkdir(parents=True)
        (root / "tools/vnext").mkdir(parents=True)
        (root / "production/src/owner.rs").write_text(
            "struct FixtureOwner { marker: u64 }\n"
            "struct MigratedFixtureState;\n"
            "pub fn fixture_generic_element_state_accessor() {}\n"
            "pub fn fixture_universal_element_dispatch_accessor() {}\n",
            encoding="utf-8",
        )

    @property
    def policy_path(self) -> Path:
        return self.root / "tools/vnext/code_retention_zones.toml"

    def write_source(self, source: str, path: str = "src/lib.rs") -> None:
        target = self.root / path
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(textwrap.dedent(source), encoding="utf-8")

    def write_manifest(self, body: str) -> None:
        (self.root / "Cargo.toml").write_text(textwrap.dedent(body), encoding="utf-8")

    def write_policy(self, body: str) -> None:
        if "[removed_symbols]" not in body:
            body += removed_symbols(("production",))
        if "[migrated_element_states]" not in body:
            body += migrated_element_states(("production",))
        if "[[generic_element_state_accessor]]" not in body:
            body += textwrap.dedent(
                """
                [[generic_element_state_accessor]]
                path = "production/src/owner.rs"
                item = "fixture_generic_element_state_accessor"
                rust_paths = ["crate::owner::fixture_generic_element_state_accessor"]
                """
            )
        if "[generic_element_state_access]" not in body:
            body += generic_element_state_access()
        if "[[universal_element_dispatch_accessor]]" not in body:
            body += textwrap.dedent(
                """
                [[universal_element_dispatch_accessor]]
                path = "production/src/owner.rs"
                item = "fixture_universal_element_dispatch_accessor"
                rust_paths = ["crate::owner::fixture_universal_element_dispatch_accessor"]
                """
            )
        if "[universal_element_dispatch_access]" not in body:
            body += universal_element_dispatch_access()
        if "[[retained_owner]]" not in body:
            source = (self.root / "production/src/owner.rs").read_text(encoding="utf-8")
            unit = CHECKER.parse_rust("production/src/owner.rs", source)
            item = unit.items["FixtureOwner"][0]
            body += retained_owner(
                "production/src/owner.rs",
                "FixtureOwner",
                CHECKER.retained_owner_inventory_sha256(item),
                ("marker",),
            )
        rendered = "schema_version = 1\n" + body
        placeholders: list[str] = []
        while 'reference_inventory_sha256 = "AUTO"' in rendered:
            placeholder = f"{len(placeholders) + 1:064x}"
            placeholders.append(placeholder)
            rendered = rendered.replace(
                'reference_inventory_sha256 = "AUTO"',
                f'reference_inventory_sha256 = "{placeholder}"',
                1,
            )
        if placeholders:
            self.policy_path.write_text(rendered, encoding="utf-8")
            try:
                provisional = CHECKER.load_policy(self.policy_path)
                inventories = CHECKER.migrated_element_state_reference_inventory_sha256(
                    self.root,
                    provisional,
                )
                generic_inventory = (
                    CHECKER.generic_element_state_access_reference_inventory_sha256(
                        self.root,
                        provisional,
                    )
                )
                universal_dispatch_inventory = (
                    CHECKER.universal_element_dispatch_access_reference_inventory_sha256(
                        self.root,
                        provisional,
                    )
                )
            except (CHECKER.PolicyError, CHECKER.RustParseError):
                return
            for state in provisional.migrated_element_states.states:
                if state.reference_inventory_sha256 not in placeholders:
                    continue
                rendered = rendered.replace(
                    state.reference_inventory_sha256,
                    inventories[state.key],
                    1,
                )
            generic_placeholder = (
                provisional.generic_element_state_access.reference_inventory_sha256
            )
            if generic_placeholder in placeholders:
                rendered = rendered.replace(
                    generic_placeholder,
                    generic_inventory,
                    1,
                )
            universal_dispatch_placeholder = (
                provisional.universal_element_dispatch_access.reference_inventory_sha256
            )
            if universal_dispatch_placeholder in placeholders:
                rendered = rendered.replace(
                    universal_dispatch_placeholder,
                    universal_dispatch_inventory,
                    1,
                )
        self.policy_path.write_text(rendered, encoding="utf-8")

    def check(self, *, zero: bool = False):
        policy = CHECKER.load_policy(self.policy_path)
        return CHECKER.check_repository(self.root, policy, require_zero_debt=zero)


class DeepModuleArchitectureTests(unittest.TestCase):
    def test_deep_modules_import_in_one_way_order_without_cli_facade(self) -> None:
        cases = {
            "vnext_code_retention.rust_syntax": (
                "vnext_code_retention.reference_resolver",
                "vnext_code_retention.reference_scan",
                "vnext_code_retention.migrated_state",
                "check_code_retention_zones",
            ),
            "vnext_code_retention.reference_resolver": (
                "vnext_code_retention.reference_scan",
                "vnext_code_retention.migrated_state",
                "check_code_retention_zones",
            ),
            "vnext_code_retention.reference_scan": (
                "vnext_code_retention.migrated_state",
                "check_code_retention_zones",
            ),
            "vnext_code_retention.retained_type_analysis": (
                "vnext_code_retention.migrated_state",
                "check_code_retention_zones",
            ),
            "vnext_code_retention.migrated_state": (
                "check_code_retention_zones",
            ),
        }
        for module, forbidden in cases.items():
            script = textwrap.dedent(
                f"""
                import importlib
                import sys

                importlib.import_module({module!r})
                forbidden = {forbidden!r}
                assert not (set(forbidden) & set(sys.modules))
                """
            )
            completed = subprocess.run(
                [sys.executable, "-c", script],
                cwd=Path(__file__).parent,
                check=True,
                capture_output=True,
                text=True,
            )
            with self.subTest(module=module):
                self.assertEqual("", completed.stdout)
                self.assertEqual("", completed.stderr)

    def test_cli_facade_reexports_moved_implementations_by_identity(self) -> None:
        from vnext_code_retention import contracts
        from vnext_code_retention import migrated_state
        from vnext_code_retention import reference_resolver
        from vnext_code_retention import rust_syntax

        self.assertIs(CHECKER.Policy, contracts.Policy)
        self.assertIs(CHECKER.parse_rust, rust_syntax.parse_rust)
        self.assertIs(CHECKER.RustParseError, rust_syntax.RustParseError)
        self.assertIs(CHECKER.RustUnit, rust_syntax.RustUnit)
        self.assertIs(CHECKER.IndexedRustSource, rust_syntax.IndexedRustSource)
        self.assertIs(
            CHECKER.ReferenceResolver,
            reference_resolver.ReferenceResolver,
        )
        self.assertIs(CHECKER.TypeGraph, reference_resolver.ReferenceResolver)
        self.assertIs(
            CHECKER._migrated_element_state_violations,
            migrated_state.migrated_element_state_violations,
        )

    def test_resolver_scan_and_migrated_modules_have_no_callback_dependencies(
        self,
    ) -> None:
        package = Path(__file__).parent / "vnext_code_retention"
        for filename in (
            "reference_resolver.py",
            "reference_scan.py",
            "migrated_state.py",
        ):
            tree = ast.parse((package / filename).read_text(encoding="utf-8"))
            imported_modules: set[str] = set()
            imported_names: set[str] = set()
            public_dependency_parameters: set[str] = set()
            for node in ast.walk(tree):
                if isinstance(node, ast.Import):
                    imported_modules.update(alias.name for alias in node.names)
                elif isinstance(node, ast.ImportFrom):
                    if node.module is not None:
                        imported_modules.add(node.module)
                    imported_names.update(alias.name for alias in node.names)
                elif isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef)):
                    if node.name.startswith("_"):
                        continue
                    public_dependency_parameters.update(
                        argument.arg
                        for argument in (*node.args.posonlyargs, *node.args.args)
                        if any(
                            marker in argument.arg
                            for marker in (
                                "callback",
                                "loader",
                                "lookup",
                                "parser",
                                "provider",
                                "service",
                            )
                        )
                    )
            with self.subTest(filename=filename):
                self.assertNotIn("check_code_retention_zones", imported_modules)
                self.assertNotIn("Callable", imported_names)
                self.assertEqual(set(), public_dependency_parameters)

    def test_reference_resolver_has_only_name_resolution_dependencies(self) -> None:
        from vnext_code_retention import reference_resolver

        self.assertEqual(
            ("source_index", "units", "declared_rust_paths"),
            tuple(
                inspect.signature(
                    reference_resolver.ReferenceResolver
                ).parameters
            ),
        )
        for forbidden_member in (
            "_manifest",
            "_registry_dependency_matches",
            "has_drop",
            "is_trusted_external_value_type",
        ):
            with self.subTest(member=forbidden_member):
                self.assertFalse(
                    hasattr(reference_resolver.ReferenceResolver, forbidden_member)
                )


class RetentionZoneAnalysisTests(unittest.TestCase):

    def test_repository_checks_read_lex_and_parse_each_production_source_once(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            fixture = Fixture(Path(directory))
            fixture.write_policy("")
            policy = CHECKER.load_policy(fixture.policy_path)
            production_path = (fixture.root / "production/src/owner.rs").resolve()
            production_source = production_path.read_text(encoding="utf-8")
            original_read_source = SOURCE_INDEX._read_stable_source
            original_lex_rust = RUST_SYNTAX.lex_rust
            original_parse_rust = CHECKER.parse_rust

            for require_zero_debt in (False, True):
                reads = 0
                lexes = 0
                parses = 0

                def tracked_read_source(
                    root: Path,
                    path: Path,
                    *,
                    literal_spelling_is_known: bool = False,
                ) -> str:
                    nonlocal reads
                    if path.resolve() == production_path:
                        reads += 1
                    return original_read_source(
                        root,
                        path,
                        literal_spelling_is_known=literal_spelling_is_known,
                    )

                def tracked_lex_rust(source: str) -> object:
                    nonlocal lexes
                    if source == production_source:
                        lexes += 1
                    return original_lex_rust(source)

                def tracked_parse_rust(path: str, source: str) -> object:
                    nonlocal parses
                    if path == "production/src/owner.rs":
                        parses += 1
                    return original_parse_rust(path, source)

                with (
                    mock.patch.object(
                        SOURCE_INDEX,
                        "_read_stable_source",
                        new=tracked_read_source,
                    ),
                    mock.patch.object(
                        RUST_SYNTAX,
                        "lex_rust",
                        new=tracked_lex_rust,
                    ),
                    mock.patch.object(CHECKER, "parse_rust", new=tracked_parse_rust),
                ):
                    result = CHECKER.check_repository(
                        fixture.root,
                        policy,
                        require_zero_debt=require_zero_debt,
                    )

                with self.subTest(require_zero_debt=require_zero_debt):
                    self.assertEqual([], list(result.violations))
                    self.assertEqual((1, 1, 1), (reads, lexes, parses))

    def test_analysis_passes_do_not_read_sources_after_snapshot_build(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            fixture = Fixture(Path(directory))
            fixture.write_policy("")
            policy = CHECKER.load_policy(fixture.policy_path)
            source_index = CHECKER._build_source_index(fixture.root, policy)
            fixture.write_source(
                "struct TextInputInsertFilter;",
                "production/src/owner.rs",
            )
            original_path_open = Path.open
            original_path_read_text = Path.read_text
            original_path_stat = Path.stat
            original_builtin_open = builtins.open
            original_io_open = io.open
            original_os_open = os.open

            def is_rust_path(value: object) -> bool:
                return isinstance(value, (str, os.PathLike)) and Path(value).suffix == ".rs"

            def reject_rust_open(path: Path, *args: object, **kwargs: object):
                if path.suffix == ".rs":
                    raise AssertionError("analysis pass attempted direct Rust source I/O")
                return original_path_open(path, *args, **kwargs)

            def reject_builtin_rust_open(
                file: object,
                *args: object,
                **kwargs: object,
            ):
                if is_rust_path(file):
                    raise AssertionError("analysis pass attempted built-in Rust source I/O")
                return original_builtin_open(file, *args, **kwargs)

            def reject_io_rust_open(
                file: object,
                *args: object,
                **kwargs: object,
            ):
                if is_rust_path(file):
                    raise AssertionError("analysis pass attempted io Rust source I/O")
                return original_io_open(file, *args, **kwargs)

            def reject_os_rust_open(
                file: object,
                *args: object,
                **kwargs: object,
            ):
                if is_rust_path(file):
                    raise AssertionError("analysis pass attempted os Rust source I/O")
                return original_os_open(file, *args, **kwargs)

            def reject_rust_read_text(path: Path, *args: object, **kwargs: object):
                if path.suffix == ".rs":
                    raise AssertionError("analysis pass inspected a Rust source path")
                return original_path_read_text(path, *args, **kwargs)

            def reject_rust_stat(path: Path, *args: object, **kwargs: object):
                if path.suffix == ".rs":
                    raise AssertionError("analysis pass inspected a Rust source path")
                return original_path_stat(path, *args, **kwargs)

            def reject_directory_scan(*args: object, **kwargs: object):
                raise AssertionError("analysis pass attempted a post-snapshot directory scan")

            with (
                mock.patch.object(
                    SOURCE_INDEX,
                    "_read_stable_source",
                    side_effect=AssertionError("analysis pass attempted indexed source I/O"),
                ),
                mock.patch.object(Path, "open", new=reject_rust_open),
                mock.patch.object(Path, "read_text", new=reject_rust_read_text),
                mock.patch.object(Path, "stat", new=reject_rust_stat),
                mock.patch.object(Path, "iterdir", new=reject_directory_scan),
                mock.patch.object(Path, "glob", new=reject_directory_scan),
                mock.patch.object(Path, "rglob", new=reject_directory_scan),
                mock.patch.object(builtins, "open", new=reject_builtin_rust_open),
                mock.patch.object(io, "open", new=reject_io_rust_open),
                mock.patch.object(os, "open", new=reject_os_rust_open),
                mock.patch.object(os, "scandir", new=reject_directory_scan),
                mock.patch.object(os, "walk", new=reject_directory_scan),
            ):
                result = CHECKER._check_indexed_repository(
                    policy,
                    source_index,
                )

            self.assertEqual((), result.violations)

    def test_source_snapshot_is_deduplicated_stable_and_build_local(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            fixture = Fixture(Path(directory))
            fixture.write_source(
                "use crate::nested::Earlier as Alias; struct Later;",
                "production/src/z.rs",
            )
            fixture.write_source("struct Earlier;", "production/src/nested/a.rs")
            fixture.write_policy(removed_symbols(("production", "production/src")))
            policy = CHECKER.load_policy(fixture.policy_path)

            first = CHECKER._build_source_index(fixture.root, policy)
            first_paths = tuple(record.path for record in first.records)
            original = first.file("production/src/nested/a.rs").source
            unit = first.file("production/src/nested/a.rs").unit
            root_bindings = first.file("production/src/z.rs").unit.use_bindings_by_scope[()]
            fixture.write_source("struct Changed;", "production/src/nested/a.rs")

            self.assertEqual(tuple(sorted(set(first_paths))), first_paths)
            self.assertEqual(3, len(first_paths))
            self.assertFalse(first.contains("production/src/NESTED/a.rs"))
            self.assertEqual(original, first.file("production/src/nested/a.rs").source)
            with self.assertRaises(TypeError):
                unit.items["Injected"] = ()
            with self.assertRaises(TypeError):
                unit.use_bindings_by_scope[()] = {}
            with self.assertRaises(TypeError):
                root_bindings["Injected"] = (("crate", "Injected"),)

            second = CHECKER._build_source_index(fixture.root, policy)
            self.assertIn(
                "struct Changed;",
                second.file("production/src/nested/a.rs").source,
            )

    def test_source_snapshot_rejects_nonliteral_root_and_exact_path_spelling(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            fixture = Fixture(Path(directory))

            with self.assertRaises(SOURCE_INDEX.SourceIndexError):
                SOURCE_INDEX.ProductionRustIndex.build(
                    fixture.root,
                    ("PRODUCTION",),
                    (),
                    lambda path, text: (path, text),
                )

            with self.assertRaises(SOURCE_INDEX.SourceIndexError):
                SOURCE_INDEX.ProductionRustIndex.build(
                    fixture.root,
                    (),
                    ("production/src/OWNER.rs",),
                    lambda path, text: (path, text),
                )

    def test_source_snapshot_rejects_a_file_replaced_while_reading(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            fixture = Fixture(Path(directory))
            root = fixture.root.resolve()
            target = root / "production/src/owner.rs"
            original_read = SOURCE_INDEX.os.read
            replaced = False

            def replace_after_first_read(descriptor: int, size: int) -> bytes:
                nonlocal replaced
                chunk = original_read(descriptor, size)
                if chunk and not replaced:
                    replaced = True
                    target.replace(target.with_suffix(".previous"))
                    target.write_text("struct Replacement;", encoding="utf-8")
                return chunk

            with (
                mock.patch.object(
                    SOURCE_INDEX.os,
                    "read",
                    new=replace_after_first_read,
                ),
                self.assertRaisesRegex(
                    SOURCE_INDEX.SourceIndexError,
                    "changed while reading",
                ),
            ):
                SOURCE_INDEX._read_stable_source(root, target)

    def test_source_snapshot_normalizes_checkout_line_endings(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory).resolve()
            target = root / "source.rs"

            for ending in (b"\r\n", b"\r", b"\n"):
                with self.subTest(ending=ending):
                    target.write_bytes(b"struct Source;" + ending)
                    self.assertEqual(
                        "struct Source;\n",
                        SOURCE_INDEX._read_stable_source(root, target),
                    )

    def test_source_snapshot_rejects_symlinked_roots_and_files(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory).resolve()
            production = root / "production"
            production.mkdir()
            source = production / "source.rs"
            source.write_text("struct Source;", encoding="utf-8")
            linked_root = root / "linked"
            linked_file = production / "linked.rs"
            try:
                linked_root.symlink_to(production, target_is_directory=True)
                linked_file.symlink_to(source)
            except OSError as error:
                self.skipTest(f"cannot create symlinks: {error}")

            with self.assertRaisesRegex(
                SOURCE_INDEX.SourceIndexError,
                "root must not traverse symlinks",
            ):
                SOURCE_INDEX.ProductionRustIndex.build(
                    root,
                    ("linked",),
                    (),
                    lambda path, text: (path, text),
                )

            with self.assertRaisesRegex(
                SOURCE_INDEX.SourceIndexError,
                "traversal rejects symlinks",
            ):
                SOURCE_INDEX.ProductionRustIndex.build(
                    root,
                    ("production",),
                    (),
                    lambda path, text: (path, text),
                )

    def test_source_snapshot_rejects_non_utf8_rust_source(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory).resolve()
            target = root / "source.rs"
            target.write_bytes(b"struct Source;\xff")

            with self.assertRaisesRegex(
                SOURCE_INDEX.SourceIndexError,
                "not valid UTF-8",
            ):
                SOURCE_INDEX._read_stable_source(root, target)

    def test_primitive_and_recursively_closed_local_types_pass(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(
                """
                struct KernelId(u64);
                struct KernelDto { id: KernelId, flags: Vec<bool> }
                struct Retained { product: Option<KernelDto> }
                """
            )
            fixture.write_policy(retained("src/lib.rs", "Retained", "product"))

            result = fixture.check()

            self.assertEqual((), result.violations)
            self.assertEqual(0, len(result.accepted_debts))

    def test_refcell_of_recursively_closed_type_passes(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(
                """
                use std::cell::RefCell;
                struct KernelState { revision: u64, values: Vec<u32> }
                struct Retained { state: RefCell<KernelState> }
                """
            )
            fixture.write_policy(retained("src/lib.rs", "Retained", "state"))

            result = fixture.check()

            self.assertEqual((), result.violations)

    def test_refcell_cannot_hide_callback(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(
                """
                struct Retained {
                    state: std::cell::RefCell<Box<dyn Fn()>>,
                }
                """
            )
            fixture.write_policy(retained("src/lib.rs", "Retained", "state"))

            result = fixture.check()

            self.assertEqual(
                ["unclassified-retained-code"],
                [violation.rule for violation in result.violations],
            )
            self.assertIn("callback", result.violations[0].message)

    def test_standard_sync_state_of_closed_values_passes(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(
                """
                use std::collections::HashMap;
                use std::sync::{Arc, Mutex};
                use std::sync::atomic::AtomicUsize;
                struct Retained {
                    state: (
                        String,
                        Arc<AtomicUsize>,
                        Arc<Mutex<HashMap<u64, u32>>>,
                        std::sync::Mutex<String>,
                    ),
                }
                """
            )
            fixture.write_policy(retained("src/lib.rs", "Retained", "state"))

            result = fixture.check()

            self.assertEqual((), result.violations)

    def test_block_local_standard_import_cannot_authorize_outer_local_mutex(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(
                """
                struct Mutex<T> {
                    value: T,
                    callback: Box<dyn Fn()>,
                }
                struct Retained { state: Mutex<u64> }
                fn unrelated() {
                    use std::sync::Mutex;
                    let _standard = Mutex::new(7_u64);
                }
                """
            )
            fixture.write_policy(retained("src/lib.rs", "Retained", "state"))

            result = fixture.check()

            self.assertEqual(
                ["unclassified-retained-code"],
                [violation.rule for violation in result.violations],
            )
            self.assertIn("callback", result.violations[0].message)

    def test_imported_and_qualified_standard_mutexes_remain_code_free(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(
                """
                use std::sync::Mutex as ImportedMutex;
                struct Retained {
                    state: (ImportedMutex<String>, std::sync::Mutex<String>),
                }
                """
            )
            fixture.write_policy(retained("src/lib.rs", "Retained", "state"))

            result = fixture.check()

            self.assertEqual((), result.violations)

    def test_inline_module_standard_mutex_import_remains_code_free(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(
                """
                mod retained {
                    use std::sync::Mutex;
                    struct Retained { state: Mutex<String> }
                }
                """
            )
            fixture.write_policy(retained("src/lib.rs", "Retained", "state"))

            result = fixture.check()

            self.assertEqual((), result.violations)

    def test_inner_glob_shadows_outer_explicit_import(self) -> None:
        source = """
            use std::sync::Mutex;
            mod local {
                pub struct Mutex { callback: Box<dyn Fn()> }
            }
            fn scope() {
                use crate::local::*;
                struct Owner { value: Mutex }
            }
        """
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(source)
            fixture.write_policy(retained("src/lib.rs", "Owner", "value"))

            result = fixture.check()

            self.assertEqual(
                ["unclassified-retained-code"],
                [violation.rule for violation in result.violations],
            )
            self.assertIn("callback", result.violations[0].message)

    def test_block_local_std_name_does_not_shadow_owner_std(self) -> None:
        source = """
            struct Owner { value: std::sync::Mutex<String> }
            fn unrelated() { struct std; }
        """
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(source)
            fixture.write_policy(retained("src/lib.rs", "Owner", "value"))

            result = fixture.check()

            self.assertEqual((), result.violations)

    def test_mutex_cannot_hide_callback(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(
                """
                struct Retained {
                    state: std::sync::Mutex<Box<dyn Fn()>>,
                }
                """
            )
            fixture.write_policy(retained("src/lib.rs", "Retained", "state"))

            result = fixture.check()

            self.assertEqual(
                ["unclassified-retained-code"],
                [violation.rule for violation in result.violations],
            )
            self.assertIn("callback", result.violations[0].message)

    def test_public_standard_collection_module_paths_pass(self) -> None:
        type_paths = (
            "alloc::collections::binary_heap::BinaryHeap<u64>",
            "alloc::collections::btree_map::BTreeMap<u64, u64>",
            "alloc::collections::btree_set::BTreeSet<u64>",
            "alloc::collections::linked_list::LinkedList<u64>",
            "alloc::collections::vec_deque::VecDeque<u64>",
            "std::collections::binary_heap::BinaryHeap<u64>",
            "std::collections::btree_map::BTreeMap<u64, u64>",
            "std::collections::btree_set::BTreeSet<u64>",
            "std::collections::hash_map::HashMap<u64, u64>",
            "std::collections::hash_set::HashSet<u64>",
            "std::collections::linked_list::LinkedList<u64>",
            "std::collections::vec_deque::VecDeque<u64>",
        )
        for type_path in type_paths:
            with self.subTest(type_path=type_path), tempfile.TemporaryDirectory() as tmp:
                fixture = Fixture(Path(tmp))
                fixture.write_source(f"struct Retained {{ state: {type_path} }}")
                fixture.write_policy(retained("src/lib.rs", "Retained", "state"))

                result = fixture.check()

                self.assertEqual((), result.violations)

    def test_local_std_cell_refcell_cannot_impersonate_standard_container(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(
                """
                mod std {
                    pub mod cell {
                        pub struct RefCell { callback: Box<dyn Fn()> }
                    }
                }
                struct Retained { state: std::cell::RefCell }
                """
            )
            fixture.write_policy(retained("src/lib.rs", "Retained", "state"))

            result = fixture.check()

            self.assertEqual(
                ["unclassified-retained-code"],
                [violation.rule for violation in result.violations],
            )
            self.assertIn("callback", result.violations[0].message)

    def test_local_std_collection_path_cannot_impersonate_standard_container(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(
                """
                mod std {
                    pub mod collections {
                        pub mod hash_map {
                            pub struct HashMap<K, V> {
                                key: K,
                                value: V,
                                callback: Box<dyn Fn()>,
                            }
                        }
                    }
                }
                struct Retained { state: std::collections::hash_map::HashMap<u64, u64> }
                """
            )
            fixture.write_policy(retained("src/lib.rs", "Retained", "state"))

            result = fixture.check()

            self.assertEqual(
                ["unclassified-retained-code"],
                [violation.rule for violation in result.violations],
            )
            self.assertIn("callback", result.violations[0].message)

    def test_all_forbidden_carrier_families_are_classified(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(
                """
                use std::any::{Any, TypeId};
                use std::future::Future;
                use std::task::Waker;
                struct Retained {
                    carriers: (
                        Box<dyn Fn()>,
                        Box<dyn Any>,
                        TypeId,
                        Box<dyn Future<Output = ()>>,
                        Waker,
                        AnyElement,
                        *const u8,
                        fn(),
                    ),
                }
                """
            )
            hazards = [
                "any-element",
                "callback",
                "function-pointer",
                "future",
                "raw-pointer",
                "trait-object",
                "type-id",
                "typed-any",
                "waker",
            ]
            signature = (
                "( Box < dyn Fn ( ) > , Box < dyn Any > , TypeId , Box < dyn Future < "
                "Output = ( ) > > , Waker , AnyElement , * const u8 , fn ( ) , )"
            )
            fixture.write_policy(
                retained("src/lib.rs", "Retained", "carriers")
                + debt("src/lib.rs", "Retained", "carriers", signature, hazards)
            )

            result = fixture.check()

            self.assertEqual((), result.violations)
            self.assertEqual(tuple(hazards), result.accepted_debts[0].hazards)

    def test_retained_borrowed_reference_is_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(
                "struct Retained { source_file: &'static str }"
            )
            fixture.write_policy(retained("src/lib.rs", "Retained", "source_file"))

            result = fixture.check()

            self.assertEqual(
                ["unclassified-retained-code"],
                [violation.rule for violation in result.violations],
            )
            self.assertIn("borrowed-reference", result.violations[0].message)

    def test_imported_cow_is_rejected_as_a_borrowed_reference(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(
                """
                use std::borrow::Cow;
                struct Retained { text: Cow<'static, str> }
                """
            )
            fixture.write_policy(retained("src/lib.rs", "Retained", "text"))

            result = fixture.check()

            self.assertEqual(
                ["unclassified-retained-code"],
                [violation.rule for violation in result.violations],
            )
            self.assertIn("borrowed-reference", result.violations[0].message)

    def test_glob_imported_cow_is_rejected_as_a_borrowed_reference(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(
                """
                use std::borrow::*;
                struct Retained { text: Cow<'static, str> }
                """
            )
            fixture.write_policy(retained("src/lib.rs", "Retained", "text"))

            result = fixture.check()

            self.assertEqual(
                ["unclassified-retained-code"],
                [violation.rule for violation in result.violations],
            )
            self.assertIn("borrowed-reference", result.violations[0].message)

    def test_renamed_and_qualified_nested_cow_are_rejected(self) -> None:
        cases = (
            (
                "use std::borrow::Cow as BorrowingText;",
                "Option<BorrowingText<'static, str>>",
            ),
            ("", "Option<std::borrow::Cow<'static, [u8]>>"),
        )
        for imported, type_name in cases:
            with self.subTest(type_name=type_name), tempfile.TemporaryDirectory() as tmp:
                fixture = Fixture(Path(tmp))
                fixture.write_source(
                    f"{imported}\nstruct Retained {{ value: {type_name} }}"
                )
                fixture.write_policy(retained("src/lib.rs", "Retained", "value"))

                result = fixture.check()

                self.assertEqual(
                    ["unclassified-retained-code"],
                    [violation.rule for violation in result.violations],
                )
                self.assertIn("borrowed-reference", result.violations[0].message)

    def test_local_type_named_cow_is_analyzed_by_identity(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(
                """
                struct Cow(String);
                struct Retained { text: Cow }
                """
            )
            fixture.write_policy(retained("src/lib.rs", "Retained", "text"))

            result = fixture.check()

            self.assertEqual((), result.violations)

    def test_multiline_nested_alias_cannot_hide_callback(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(
                """
                type Callback = std::sync::Arc<
                    dyn for<'a> Fn(&'a mut u64) -> bool
                        + Send
                        + Sync
                >;
                type Nested = Option<Callback>;
                struct Retained { callback: Nested }
                """
            )
            fixture.write_policy(
                retained("src/lib.rs", "Retained", "callback")
                + debt(
                    "src/lib.rs",
                    "Retained",
                    "callback",
                    "Nested",
                    ["borrowed-reference", "callback", "trait-object"],
                )
            )

            result = fixture.check()

            self.assertEqual((), result.violations)
            self.assertEqual(1, len(result.accepted_debts))

    def test_comments_strings_and_pure_cfg_test_items_are_not_scanned(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(
                r'''
                // struct Retained { value: Box<dyn Fn()> }
                const BAIT: &str = "Box<dyn Any> TypeId Future Waker AnyElement";
                const RAW_BAIT: &str = r#"*const u8 Box<dyn FnMut()>"#;
                /* nested /* Box<dyn Fn()> */ comment */
                #[cfg(test)]
                struct Retained { value: Box<dyn Fn()> }
                struct Retained { value: u64 }
                '''
            )
            fixture.write_policy(retained("src/lib.rs", "Retained", "value"))

            result = fixture.check()

            self.assertEqual((), result.violations)

    def test_unknown_nominal_type_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source("struct Retained { product: ForeignProduct }")
            fixture.write_policy(retained("src/lib.rs", "Retained", "product"))

            result = fixture.check()

            self.assertEqual(["unclassified-retained-code"], [v.rule for v in result.violations])
            self.assertIn("unknown-type", result.violations[0].message)

    def test_unsealed_generic_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source("struct Retained<T> { product: Option<T> }")
            fixture.write_policy(retained("src/lib.rs", "Retained", "product"))

            result = fixture.check()

            self.assertEqual(["unclassified-retained-code"], [v.rule for v in result.violations])
            self.assertIn("unsealed-generic", result.violations[0].message)

    def test_exact_frame_local_panic_payload_is_allowed_while_other_arenas_are_out_of_zone(
        self,
    ) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(
                """
                use std::any::Any;
                struct FramePanic { payload: Box<dyn Any + Send> }
                struct RuntimeHandlerInvocation { payload: Box<dyn Any> }
                struct OwnerArena { value: Box<dyn Any> }
                """
            )
            fixture.write_policy(
                allowance(
                    "src/lib.rs",
                    "FramePanic",
                    "payload",
                    "Box < dyn Any + Send >",
                    ["trait-object", "typed-any"],
                )
            )

            result = fixture.check()

            self.assertEqual((), result.violations)
            self.assertEqual(1, result.frame_local_allowance_count)


class ExactLedgerTests(unittest.TestCase):
    SOURCE = "use std::any::Any; struct Retained { value: Box<dyn Any> }"
    ZONE = retained("src/lib.rs", "Retained", "value")
    DEBT = debt(
        "src/lib.rs",
        "Retained",
        "value",
        "Box < dyn Any >",
        ["trait-object", "typed-any"],
    )

    def test_exact_debt_passes_normal_mode_and_fails_zero_mode(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(self.SOURCE)
            fixture.write_policy(self.ZONE + self.DEBT)

            normal = fixture.check()
            zero = fixture.check(zero=True)

            self.assertEqual((), normal.violations)
            self.assertEqual(1, len(normal.accepted_debts))
            self.assertEqual(["temporary-debt-remains"], [v.rule for v in zero.violations])

    def test_new_unledgered_finding_fails(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(self.SOURCE)
            fixture.write_policy(self.ZONE)

            result = fixture.check()

            self.assertEqual(["unclassified-retained-code"], [v.rule for v in result.violations])

    def test_duplicate_debt_fails(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(self.SOURCE)
            fixture.write_policy(self.ZONE + self.DEBT + self.DEBT)

            result = fixture.check()

            self.assertIn("duplicate-temporary-debt", [v.rule for v in result.violations])

    def test_stale_debt_fails_after_field_becomes_code_free(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source("struct Retained { value: u64 }")
            fixture.write_policy(self.ZONE + self.DEBT)

            result = fixture.check()

            self.assertEqual(["stale-temporary-debt"], [v.rule for v in result.violations])

    def test_debt_type_or_hazard_drift_fails(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(self.SOURCE)
            fixture.write_policy(
                self.ZONE
                + debt(
                    "src/lib.rs",
                    "Retained",
                    "value",
                    "Box < dyn Any + Send >",
                    ["trait-object", "typed-any"],
                )
            )

            result = fixture.check()

            self.assertEqual(["temporary-debt-drift"], [v.rule for v in result.violations])

    def test_dangling_selector_fails(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source("struct Retained { value: u64 }")
            fixture.write_policy(retained("src/lib.rs", "Retained", "removed"))

            result = fixture.check()

            self.assertEqual(["stale-selector"], [v.rule for v in result.violations])


class RetainedOwnerContractTests(unittest.TestCase):
    @staticmethod
    def _check_with_owner_analysis_count(fixture: Fixture) -> tuple[object, int]:
        original_analyze = CHECKER.TypeAnalyzer.analyze
        owner_analysis_calls = 0

        def counting_analyze(analyzer, tokens, owner, *, full=True):
            nonlocal owner_analysis_calls
            if owner.name == "Owner":
                owner_analysis_calls += 1
            return original_analyze(analyzer, tokens, owner, full=full)

        with mock.patch.object(
            CHECKER.TypeAnalyzer,
            "analyze",
            counting_analyze,
        ):
            result = fixture.check()
        return result, owner_analysis_calls

    def test_exact_owner_zone_counts_as_full_coverage_and_is_analyzed_once(self) -> None:
        source = "struct Owner { stable: Vec<u64> }"
        policy = retained_owner(
            "src/lib.rs",
            "Owner",
            owner_inventory(source, path="src/lib.rs", item="Owner"),
            (),
        ) + retained("src/lib.rs", "Owner", "stable")
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(source)
            fixture.write_policy(policy)
            result, owner_analysis_calls = self._check_with_owner_analysis_count(fixture)

            self.assertEqual((), result.violations)
            self.assertEqual(1, owner_analysis_calls)

    def test_exact_owner_debt_counts_as_full_coverage_and_is_analyzed_once(self) -> None:
        source = "use std::any::Any; struct Owner { legacy: Box<dyn Any> }"
        policy = retained_owner(
            "src/lib.rs",
            "Owner",
            owner_inventory(source, path="src/lib.rs", item="Owner"),
            (),
        ) + debt(
            "src/lib.rs",
            "Owner",
            "legacy",
            "Box < dyn Any >",
            ["trait-object", "typed-any"],
        )
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(source)
            fixture.write_policy(policy)
            normal, owner_analysis_calls = self._check_with_owner_analysis_count(fixture)

            strict = fixture.check(zero=True)

            self.assertEqual((), normal.violations)
            self.assertEqual(1, owner_analysis_calls)
            self.assertEqual(1, len(normal.accepted_debts))
            self.assertEqual(
                ["temporary-debt-remains"],
                [violation.rule for violation in strict.violations],
            )

    def test_inventory_digest_detects_add_delete_rename_and_signature_drift(self) -> None:
        baseline = "struct Owner { first: u64, second: u32 }"
        mutations = (
            "struct Owner { first: u64, second: u32, third: bool }",
            "struct Owner { first: u64 }",
            "struct Owner { renamed: u64, second: u32 }",
            "struct Owner { first: usize, second: u32 }",
        )
        digest = owner_inventory(baseline, path="src/lib.rs", item="Owner")
        for source in mutations:
            with self.subTest(source=source), tempfile.TemporaryDirectory() as tmp:
                fixture = Fixture(Path(tmp))
                fixture.write_source(source)
                fixture.write_policy(
                    retained_owner(
                        "src/lib.rs",
                        "Owner",
                        digest,
                        (),
                        "Owner fields await full recursive classification",
                    )
                )

                result = fixture.check()

                self.assertEqual(
                    "retained-owner-inventory-drift",
                    result.violations[0].rule,
                )

    def test_partial_sibling_cannot_hide_direct_callback(self) -> None:
        source = """
            struct Owner {
                stable: u64,
                callback: Box<dyn Fn()>,
            }
        """
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(source)
            fixture.write_policy(
                retained_owner(
                    "src/lib.rs",
                    "Owner",
                    owner_inventory(source, path="src/lib.rs", item="Owner"),
                    ("stable",),
                    "The callback sibling is not fully classified yet",
                )
            )

            result = fixture.check()

            self.assertEqual(
                ["unclassified-retained-code"],
                [violation.rule for violation in result.violations],
            )
            self.assertIn("callback", result.violations[0].message)

    def test_fully_analyzed_field_fails_closed_on_unknown_external_type(self) -> None:
        source = "struct Owner { product: ExternalProduct }"
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(source)
            fixture.write_policy(
                retained_owner(
                    "src/lib.rs",
                    "Owner",
                    owner_inventory(source, path="src/lib.rs", item="Owner"),
                    ("product",),
                )
            )

            result = fixture.check()

            self.assertEqual(
                ["unclassified-retained-code"],
                [violation.rule for violation in result.violations],
            )
            self.assertIn("unknown-type", result.violations[0].message)

    def test_partial_owner_requires_coverage_debt(self) -> None:
        source = "struct Owner { stable: u64, pending: u32 }"
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(source)
            fixture.write_policy(
                retained_owner(
                    "src/lib.rs",
                    "Owner",
                    owner_inventory(source, path="src/lib.rs", item="Owner"),
                    ("stable",),
                )
            )

            result = fixture.check()

            self.assertEqual(
                ["missing-retained-owner-coverage-debt"],
                [violation.rule for violation in result.violations],
            )

    def test_fully_analyzed_owner_rejects_stale_coverage_debt(self) -> None:
        source = "struct Owner { stable: u64 }"
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(source)
            fixture.write_policy(
                retained_owner(
                    "src/lib.rs",
                    "Owner",
                    owner_inventory(source, path="src/lib.rs", item="Owner"),
                    ("stable",),
                    "No field actually remains outside full analysis",
                )
            )

            result = fixture.check()

            self.assertEqual(
                ["stale-retained-owner-coverage-debt"],
                [violation.rule for violation in result.violations],
            )

    def test_coverage_debt_passes_normal_mode_and_fails_zero_mode_once(self) -> None:
        source = "struct Owner { stable: u64, pending: u32 }"
        policy = retained_owner(
            "src/lib.rs",
            "Owner",
            owner_inventory(source, path="src/lib.rs", item="Owner"),
            ("stable",),
            "The pending field awaits full recursive classification",
        )
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(source)
            fixture.write_policy(policy)

            normal = fixture.check()
            zero = fixture.check(zero=True)

            self.assertEqual((), normal.violations)
            self.assertEqual(1, len(normal.accepted_owner_coverage_debts))
            self.assertEqual(
                ["retained-owner-coverage-debt-remains"],
                [violation.rule for violation in zero.violations],
            )


class SealedTypeGraphTests(unittest.TestCase):
    def test_array_length_const_block_does_not_hide_element_hazards(self) -> None:
        owner_source = """
            struct Marker<const VALUE: usize>;
            struct SealedProduct {
                callbacks: [(Marker<{ 1; 1 }>, Box<dyn Fn()>); 1],
            }
            struct Owner { product: SealedProduct }
        """
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(owner_source)
            fixture.write_policy(
                sealed_type("src/lib.rs", "SealedProduct")
                + retained_owner(
                    "src/lib.rs",
                    "Owner",
                    owner_inventory(owner_source, path="src/lib.rs", item="Owner"),
                    ("product",),
                )
            )

            result = fixture.check()

            violations = [
                violation
                for violation in result.violations
                if violation.rule == "sealed-type-code-bearing"
            ]
            self.assertEqual(1, len(violations))
            self.assertIn("callback", violations[0].message)

    def test_external_glob_cannot_bind_an_unmounted_local_module(self) -> None:
        owner_path = "crates/owner/src/owner.rs"
        unmounted_path = "crates/owner/src/sealed_model/product.rs"
        owner_source = (
            "use sealed_model::product::*; struct Owner { product: SealedProduct }"
        )
        unmounted_source = "struct SealedProduct { id: u64, enabled: bool }"
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(owner_source, owner_path)
            fixture.write_source(unmounted_source, unmounted_path)
            fixture.write_policy(
                sealed_type(unmounted_path, "SealedProduct")
                + retained_owner(
                    owner_path,
                    "Owner",
                    owner_inventory(owner_source, path=owner_path, item="Owner"),
                    ("product",),
                )
            )

            result = fixture.check()

            self.assertEqual(
                ["unclassified-retained-code"],
                [violation.rule for violation in result.violations],
            )
            self.assertIn("ambiguous-import", result.violations[0].message)

    def test_external_use_cannot_bind_an_unmounted_local_module(self) -> None:
        owner_path = "crates/owner/src/lib.rs"
        unmounted_path = "crates/owner/src/sealed_model/product.rs"
        owner_source = (
            "use sealed_model::product::SealedProduct; "
            "struct Owner { product: SealedProduct }"
        )
        unmounted_source = "struct SealedProduct { id: u64, enabled: bool }"
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(owner_source, owner_path)
            fixture.write_source(unmounted_source, unmounted_path)
            fixture.write_policy(
                sealed_type(unmounted_path, "SealedProduct")
                + retained_owner(
                    owner_path,
                    "Owner",
                    owner_inventory(owner_source, path=owner_path, item="Owner"),
                    ("product",),
                )
            )

            result = fixture.check()

            self.assertEqual(
                ["unclassified-retained-code"],
                [violation.rule for violation in result.violations],
            )
            self.assertIn("unbound-sealed-type", result.violations[0].message)

    def test_macro_tokens_cannot_declare_a_local_module(self) -> None:
        owner_path = "crates/owner/src/lib.rs"
        unmounted_path = "crates/owner/src/sealed_model/product.rs"
        owner_source = """
            macro_rules! macro_like { ($($tokens:tt)*) => {}; }
            macro_like!(mod sealed_model);
            use sealed_model::product::SealedProduct;
            struct Owner { product: SealedProduct }
        """
        unmounted_source = "struct SealedProduct { id: u64, enabled: bool }"
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(owner_source, owner_path)
            fixture.write_source(unmounted_source, unmounted_path)
            fixture.write_policy(
                sealed_type(unmounted_path, "SealedProduct")
                + retained_owner(
                    owner_path,
                    "Owner",
                    owner_inventory(owner_source, path=owner_path, item="Owner"),
                    ("product",),
                )
            )

            result = fixture.check()

            self.assertEqual(
                ["unclassified-retained-code"],
                [violation.rule for violation in result.violations],
            )
            self.assertIn("unbound-sealed-type", result.violations[0].message)

    def test_crate_root_reexport_cannot_bind_a_foreign_sealed_type(self) -> None:
        owner_path = "crates/owner/src/lib.rs"
        sealed_path = "crates/sealed-model/src/lib.rs"
        owner_source = (
            "pub use foreign::ImageId; struct Owner { product: crate::ImageId }"
        )
        sealed_source = "struct ImageId(u64);"
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(owner_source, owner_path)
            fixture.write_source(sealed_source, sealed_path)
            fixture.write_policy(
                sealed_type(sealed_path, "ImageId", ("crate::ImageId",))
                + retained_owner(
                    owner_path,
                    "Owner",
                    owner_inventory(owner_source, path=owner_path, item="Owner"),
                    ("product",),
                )
            )

            result = fixture.check()

            self.assertEqual(
                ["unclassified-retained-code"],
                [violation.rule for violation in result.violations],
            )
            self.assertIn("unbound-sealed-type", result.violations[0].message)

    def test_external_use_path_is_not_rewritten_as_a_local_module(self) -> None:
        owner_path = "crates/owner/src/owner.rs"
        sealed_path = "crates/sealed-model/src/product.rs"
        owner_source = (
            "use sealed_model::product::SealedProduct; "
            "struct Owner { product: SealedProduct }"
        )
        sealed_source = "struct SealedProduct { id: u64, enabled: bool }"
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(owner_source, owner_path)
            fixture.write_source(sealed_source, sealed_path)
            fixture.write_policy(
                sealed_type(sealed_path, "SealedProduct")
                + retained_owner(
                    owner_path,
                    "Owner",
                    owner_inventory(owner_source, path=owner_path, item="Owner"),
                    ("product",),
                )
            )

            result = fixture.check()

            self.assertEqual((), result.violations)

    def test_unique_glob_import_binds_sealed_type(self) -> None:
        owner_path = "src/tree/node.rs"
        parent_path = "src/tree/mod.rs"
        sealed_path = "src/kernel.rs"
        owner_source = "use super::*; struct Owner { product: KernelProduct }"
        parent_source = "use crate::kernel::KernelProduct;"
        sealed_source = "struct KernelProduct { id: u64, enabled: bool }"
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(owner_source, owner_path)
            fixture.write_source(parent_source, parent_path)
            fixture.write_source(sealed_source, sealed_path)
            fixture.write_policy(
                sealed_type(sealed_path, "KernelProduct")
                + retained_owner(
                    owner_path,
                    "Owner",
                    owner_inventory(owner_source, path=owner_path, item="Owner"),
                    ("product",),
                )
            )

            result = fixture.check()

            self.assertEqual((), result.violations)

    def test_relative_module_reexport_binds_sealed_type(self) -> None:
        owner_path = "src/scene/mod.rs"
        sealed_path = "src/scene/payload.rs"
        owner_source = (
            "mod payload; pub use payload::SealedProduct; "
            "struct Owner { product: SealedProduct }"
        )
        sealed_source = "struct SealedProduct { id: u64, enabled: bool }"
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(owner_source, owner_path)
            fixture.write_source(sealed_source, sealed_path)
            fixture.write_policy(
                sealed_type(sealed_path, "SealedProduct")
                + retained_owner(
                    owner_path,
                    "Owner",
                    owner_inventory(owner_source, path=owner_path, item="Owner"),
                    ("product",),
                )
            )

            result = fixture.check()

            self.assertEqual((), result.violations)

    def test_array_length_constant_is_not_treated_as_a_nominal_type(self) -> None:
        owner_source = """
            const CAPACITY: usize = 4;
            struct SealedProduct { values: [u64; CAPACITY] }
            struct Owner { product: SealedProduct }
        """
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(owner_source)
            fixture.write_policy(
                sealed_type("src/lib.rs", "SealedProduct")
                + retained_owner(
                    "src/lib.rs",
                    "Owner",
                    owner_inventory(owner_source, path="src/lib.rs", item="Owner"),
                    ("product",),
                )
            )

            result = fixture.check()

            self.assertEqual((), result.violations)

    def test_array_length_constant_does_not_hide_element_hazards(self) -> None:
        owner_source = """
            const CAPACITY: usize = 4;
            struct SealedProduct { callbacks: [Box<dyn Fn()>; CAPACITY] }
            struct Owner { product: SealedProduct }
        """
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(owner_source)
            fixture.write_policy(
                sealed_type("src/lib.rs", "SealedProduct")
                + retained_owner(
                    "src/lib.rs",
                    "Owner",
                    owner_inventory(owner_source, path="src/lib.rs", item="Owner"),
                    ("product",),
                )
            )

            result = fixture.check()

            violations = [
                violation
                for violation in result.violations
                if violation.rule == "sealed-type-code-bearing"
            ]
            self.assertEqual(1, len(violations))
            self.assertIn("callback", violations[0].message)

    def test_exact_cross_file_sealed_type_is_recursively_accepted(self) -> None:
        owner_source = "struct Owner { product: crate::sealed::SealedProduct }"
        sealed_source = "struct SealedProduct { id: u64, enabled: bool }"
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(owner_source, "src/owner.rs")
            fixture.write_source(sealed_source, "src/sealed.rs")
            fixture.write_policy(
                sealed_type("src/sealed.rs", "SealedProduct")
                + retained_owner(
                    "src/owner.rs",
                    "Owner",
                    owner_inventory(owner_source, path="src/owner.rs", item="Owner"),
                    ("product",),
                )
            )

            result = fixture.check()

            self.assertEqual((), result.violations)

    def test_exact_cross_crate_sealed_type_is_recursively_accepted(self) -> None:
        owner_path = "crates/owner/src/owner.rs"
        sealed_path = "crates/sealed-model/src/product.rs"
        owner_source = (
            "struct Owner { product: sealed_model::product::SealedProduct }"
        )
        sealed_source = "struct SealedProduct { id: u64, enabled: bool }"
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(owner_source, owner_path)
            fixture.write_source(sealed_source, sealed_path)
            fixture.write_policy(
                sealed_type(sealed_path, "SealedProduct")
                + retained_owner(
                    owner_path,
                    "Owner",
                    owner_inventory(owner_source, path=owner_path, item="Owner"),
                    ("product",),
                )
            )

            result = fixture.check()

            self.assertEqual((), result.violations)

    def test_explicit_reexport_path_binds_exact_sealed_type(self) -> None:
        owner_path = "crates/owner/src/owner.rs"
        sealed_path = "crates/sealed-model/src/product.rs"
        owner_source = "struct Owner { product: sealed_model::SealedProduct }"
        sealed_source = "struct SealedProduct { id: u64, enabled: bool }"
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(owner_source, owner_path)
            fixture.write_source(sealed_source, sealed_path)
            fixture.write_policy(
                sealed_type(
                    sealed_path,
                    "SealedProduct",
                    ("sealed_model::SealedProduct",),
                )
                + retained_owner(
                    owner_path,
                    "Owner",
                    owner_inventory(owner_source, path=owner_path, item="Owner"),
                    ("product",),
                )
            )

            result = fixture.check()

            self.assertEqual((), result.violations)

    def test_explicit_reexport_path_binds_nested_retained_owner(self) -> None:
        root_path = "crates/owner/src/owner.rs"
        nested_path = "crates/sealed-model/src/product.rs"
        root_source = "struct Owner { product: sealed_model::SealedProduct }"
        nested_source = "struct SealedProduct { id: u64, pending: Mystery }"
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(root_source, root_path)
            fixture.write_source(nested_source, nested_path)
            fixture.write_policy(
                retained_owner(
                    nested_path,
                    "SealedProduct",
                    owner_inventory(
                        nested_source,
                        path=nested_path,
                        item="SealedProduct",
                    ),
                    ("id",),
                    "The nested product awaits full recursive classification",
                    ("sealed_model::SealedProduct",),
                )
                + retained_owner(
                    root_path,
                    "Owner",
                    owner_inventory(root_source, path=root_path, item="Owner"),
                    ("product",),
                )
            )

            result = fixture.check()

            self.assertEqual((), result.violations)
            self.assertEqual(1, len(result.accepted_owner_coverage_debts))

    def test_explicit_rust_path_must_be_qualified_and_end_in_item_name(self) -> None:
        invalid_paths = ("SealedProduct", "self::SealedProduct", "model::Other")
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source("struct SealedProduct { id: u64 }")
            for rust_path in invalid_paths:
                fixture.write_policy(
                    sealed_type(
                        "src/lib.rs",
                        "SealedProduct",
                        (rust_path,),
                    )
                )
                with self.assertRaisesRegex(CHECKER.PolicyError, "canonical qualified"):
                    CHECKER.load_policy(fixture.policy_path)

    def test_cross_file_sealed_type_rejects_a_different_qualified_path(self) -> None:
        owner_source = "struct Owner { product: crate::other::SealedProduct }"
        sealed_source = "struct SealedProduct { id: u64 }"
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(owner_source, "src/owner.rs")
            fixture.write_source(sealed_source, "src/sealed.rs")
            fixture.write_policy(
                sealed_type("src/sealed.rs", "SealedProduct")
                + retained_owner(
                    "src/owner.rs",
                    "Owner",
                    owner_inventory(owner_source, path="src/owner.rs", item="Owner"),
                    ("product",),
                )
            )

            result = fixture.check()

            self.assertEqual(
                ["unclassified-retained-code"],
                [violation.rule for violation in result.violations],
            )
            self.assertIn("unbound-sealed-type", result.violations[0].message)

    def test_same_name_in_two_loaded_files_makes_sealed_resolution_ambiguous(self) -> None:
        owner_source = "struct Owner { product: SealedProduct }"
        sealed_source = "struct SealedProduct { id: u64 }"
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(owner_source, "src/owner.rs")
            fixture.write_source(sealed_source, "src/sealed_a.rs")
            fixture.write_source(sealed_source, "src/sealed_b.rs")
            fixture.write_policy(
                sealed_type("src/sealed_a.rs", "SealedProduct")
                + retained("src/sealed_b.rs", "SealedProduct", "id")
                + retained_owner(
                    "src/owner.rs",
                    "Owner",
                    owner_inventory(owner_source, path="src/owner.rs", item="Owner"),
                    ("product",),
                )
            )

            result = fixture.check()

            self.assertIn(
                "ambiguous-sealed-type",
                [violation.rule for violation in result.violations],
            )
            self.assertTrue(
                any(
                    "unbound-sealed-type" in violation.message
                    for violation in result.violations
                )
            )

    def test_generic_parameter_takes_precedence_over_same_named_sealed_type(self) -> None:
        owner_source = "struct Owner<SealedProduct> { product: SealedProduct }"
        sealed_source = "struct SealedProduct { id: u64 }"
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(owner_source, "src/owner.rs")
            fixture.write_source(sealed_source, "src/sealed.rs")
            fixture.write_policy(
                sealed_type("src/sealed.rs", "SealedProduct")
                + retained_owner(
                    "src/owner.rs",
                    "Owner",
                    owner_inventory(owner_source, path="src/owner.rs", item="Owner"),
                    ("product",),
                )
            )

            result = fixture.check()

            self.assertEqual(
                ["unclassified-retained-code"],
                [violation.rule for violation in result.violations],
            )
            self.assertIn("unsealed-generic", result.violations[0].message)

    def test_code_bearing_sealed_definition_is_rejected(self) -> None:
        owner_source = "struct Owner { product: crate::sealed::SealedProduct }"
        sealed_source = "struct SealedProduct { callback: Box<dyn Fn()> }"
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(owner_source, "src/owner.rs")
            fixture.write_source(sealed_source, "src/sealed.rs")
            fixture.write_policy(
                sealed_type("src/sealed.rs", "SealedProduct")
                + retained_owner(
                    "src/owner.rs",
                    "Owner",
                    owner_inventory(owner_source, path="src/owner.rs", item="Owner"),
                    ("product",),
                )
            )

            result = fixture.check()

            self.assertIn(
                "sealed-type-code-bearing",
                [violation.rule for violation in result.violations],
            )


class NominalTypeResolutionTests(unittest.TestCase):
    def test_nested_grouped_use_alias_cannot_make_custom_vec_trusted(self) -> None:
        owner_path = "src/owner.rs"
        model_path = "src/model.rs"
        owner_source = """
            use crate::{model::{Carrier as Vec}};
            struct Owner { product: Vec }
        """
        model_source = "struct Carrier { callback: Box<dyn Fn()> }"
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(owner_source, owner_path)
            fixture.write_source(model_source, model_path)
            fixture.write_policy(
                sealed_type(model_path, "Carrier")
                + retained_owner(
                    owner_path,
                    "Owner",
                    owner_inventory(owner_source, path=owner_path, item="Owner"),
                    ("product",),
                )
            )

            result = fixture.check()

            owner_violations = [
                violation
                for violation in result.violations
                if violation.rule == "unclassified-retained-code"
                and violation.path == owner_path
            ]
            self.assertEqual(1, len(owner_violations))
            self.assertIn("callback", owner_violations[0].message)

    def test_use_alias_cannot_make_custom_send_trusted(self) -> None:
        source = """
            struct Marker { callback: Box<dyn Fn()> }
            use crate::Marker as Send;
            struct Owner { product: Send }
        """
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(source)
            fixture.write_policy(
                retained_owner(
                    "src/lib.rs",
                    "Owner",
                    owner_inventory(source, path="src/lib.rs", item="Owner"),
                    ("product",),
                )
            )

            result = fixture.check()

            self.assertEqual(
                ["unclassified-retained-code"],
                [violation.rule for violation in result.violations],
            )
            self.assertIn("callback", result.violations[0].message)

    def test_conflicting_use_aliases_fail_closed(self) -> None:
        source = """
            struct First(u64);
            struct Second(u64);
            use crate::First as Vec;
            use crate::Second as Vec;
            struct Owner { product: Vec }
        """
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(source)
            fixture.write_policy(
                retained_owner(
                    "src/lib.rs",
                    "Owner",
                    owner_inventory(source, path="src/lib.rs", item="Owner"),
                    ("product",),
                )
            )

            result = fixture.check()

            self.assertEqual(
                ["unclassified-retained-code"],
                [violation.rule for violation in result.violations],
            )
            self.assertIn("ambiguous-import", result.violations[0].message)

    def test_grouped_standard_container_alias_remains_code_free(self) -> None:
        source = """
            use std::{vec::{Vec as Storage}};
            struct Owner { values: Storage<u64> }
        """
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(source)
            fixture.write_policy(
                retained_owner(
                    "src/lib.rs",
                    "Owner",
                    owner_inventory(source, path="src/lib.rs", item="Owner"),
                    ("values",),
                )
            )

            result = fixture.check()

            self.assertEqual((), result.violations)

    def test_exact_pinned_external_value_type_is_code_free(self) -> None:
        source = """
            use smol_str::SmolStr;
            struct Owner { tag: SmolStr }
        """
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(source)
            fixture.write_manifest(
                """
                [package]
                name = "retention-fixture"
                version = "0.0.0"

                [dependencies]
                smol_str = "0.2"
                """
            )
            fixture.write_policy(
                retained_owner(
                    "src/lib.rs",
                    "Owner",
                    owner_inventory(source, path="src/lib.rs", item="Owner"),
                    ("tag",),
                )
            )

            result = fixture.check()

            self.assertEqual((), result.violations)

    def test_inline_module_cannot_impersonate_pinned_external_value(self) -> None:
        source = """
            mod smol_str {
                pub struct SmolStr { callback: Box<dyn Fn()> }
            }
            struct Owner { tag: smol_str::SmolStr }
        """
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(source)
            fixture.write_manifest(
                """
                [package]
                name = "retention-fixture"
                version = "0.0.0"

                [dependencies]
                smol_str = "0.2"
                """
            )
            fixture.write_policy(
                retained_owner(
                    "src/lib.rs",
                    "Owner",
                    owner_inventory(source, path="src/lib.rs", item="Owner"),
                    ("tag",),
                )
            )

            result = fixture.check()

            self.assertEqual(
                ["unclassified-retained-code"],
                [violation.rule for violation in result.violations],
            )

    def test_nested_inline_module_cannot_impersonate_pinned_external_value(self) -> None:
        source = """
            mod owner {
                mod smol_str {
                    pub struct SmolStr { callback: Box<dyn Fn()> }
                }
                struct Owner { tag: smol_str::SmolStr }
            }
        """
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(source)
            fixture.write_manifest(
                """
                [package]
                name = "retention-fixture"
                version = "0.0.0"

                [dependencies]
                smol_str = "0.2"
                """
            )
            fixture.write_policy(
                retained_owner(
                    "src/lib.rs",
                    "Owner",
                    owner_inventory(source, path="src/lib.rs", item="Owner"),
                    ("tag",),
                )
            )

            result = fixture.check()

            self.assertEqual(
                ["unclassified-retained-code"],
                [violation.rule for violation in result.violations],
            )

    def test_extern_crate_alias_cannot_impersonate_pinned_external_value(self) -> None:
        source = """
            extern crate dangerous as smol_str;
            struct Owner { tag: smol_str::SmolStr }
        """
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(source)
            fixture.write_manifest(
                """
                [package]
                name = "retention-fixture"
                version = "0.0.0"

                [dependencies]
                smol_str = "0.2"
                """
            )
            fixture.write_policy(
                retained_owner(
                    "src/lib.rs",
                    "Owner",
                    owner_inventory(source, path="src/lib.rs", item="Owner"),
                    ("tag",),
                )
            )

            result = fixture.check()

            self.assertEqual(
                ["unclassified-retained-code"],
                [violation.rule for violation in result.violations],
            )

    def test_dependency_alias_cannot_impersonate_pinned_external_value(self) -> None:
        source = """
            struct Owner { tag: smol_str::SmolStr }
        """
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(source)
            fixture.write_manifest(
                """
                [package]
                name = "retention-fixture"
                version = "0.0.0"

                [dependencies]
                smol_str = { package = "dangerous", path = "dangerous" }
                """
            )
            fixture.write_policy(
                retained_owner(
                    "src/lib.rs",
                    "Owner",
                    owner_inventory(source, path="src/lib.rs", item="Owner"),
                    ("tag",),
                )
            )

            result = fixture.check()

            self.assertEqual(
                ["unclassified-retained-code"],
                [violation.rule for violation in result.violations],
            )

    def test_local_smol_str_cannot_impersonate_pinned_external_value(self) -> None:
        source = """
            struct SmolStr { callback: Box<dyn Fn()> }
            struct Owner { tag: crate::SmolStr }
        """
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(source)
            fixture.write_policy(
                retained_owner(
                    "src/lib.rs",
                    "Owner",
                    owner_inventory(source, path="src/lib.rs", item="Owner"),
                    ("tag",),
                )
            )

            result = fixture.check()

            self.assertEqual(
                ["unclassified-retained-code"],
                [violation.rule for violation in result.violations],
            )
            self.assertIn("callback", result.violations[0].message)

    def test_custom_glob_vec_and_send_cannot_shadow_trusted_prelude_names(self) -> None:
        owner_path = "src/owner.rs"
        custom_path = "src/custom.rs"
        owner_source = """
            use crate::custom::*;
            struct Owner { values: Vec, marker: Send }
        """
        custom_source = """
            struct Vec { callback: Box<dyn Fn()> }
            struct Send { callback: Box<dyn Fn()> }
        """
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(owner_source, owner_path)
            fixture.write_source(custom_source, custom_path)
            fixture.write_policy(
                sealed_type(custom_path, "Vec")
                + sealed_type(custom_path, "Send")
                + retained_owner(
                    owner_path,
                    "Owner",
                    owner_inventory(owner_source, path=owner_path, item="Owner"),
                    ("values", "marker"),
                )
            )

            result = fixture.check()

            owner_violations = [
                violation
                for violation in result.violations
                if violation.rule == "unclassified-retained-code"
                and violation.path == owner_path
            ]
            self.assertEqual(2, len(owner_violations))
            self.assertTrue(
                all("callback" in violation.message for violation in owner_violations)
            )

    def test_exact_standard_prelude_glob_remains_trusted(self) -> None:
        source = """
            use std::prelude::v1::*;
            struct Owner { values: Vec<u64> }
        """
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(source)
            fixture.write_policy(
                retained_owner(
                    "src/lib.rs",
                    "Owner",
                    owner_inventory(source, path="src/lib.rs", item="Owner"),
                    ("values",),
                )
            )

            result = fixture.check()

            self.assertEqual((), result.violations)

    def test_custom_module_alias_cannot_impersonate_standard_prelude_glob(self) -> None:
        owner_path = "src/owner.rs"
        custom_path = "src/custom/prelude/v1.rs"
        owner_source = """
            use crate::custom as std;
            use std::prelude::v1::*;
            struct Owner { values: Vec }
        """
        custom_source = "struct Vec { callback: Box<dyn Fn()> }"
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(owner_source, owner_path)
            fixture.write_source(custom_source, custom_path)
            fixture.write_policy(
                sealed_type(custom_path, "Vec")
                + retained_owner(
                    owner_path,
                    "Owner",
                    owner_inventory(owner_source, path=owner_path, item="Owner"),
                    ("values",),
                )
            )

            result = fixture.check()

            owner_violations = [
                violation
                for violation in result.violations
                if violation.rule == "unclassified-retained-code"
                and violation.path == owner_path
            ]
            self.assertEqual(1, len(owner_violations))
            self.assertIn("callback", owner_violations[0].message)

    def test_inline_std_module_cannot_impersonate_standard_prelude_glob(self) -> None:
        source = """
            mod std {
                pub mod prelude {
                    pub mod v1 {
                        pub struct Vec { callback: Box<dyn Fn()> }
                    }
                }
            }
            use std::prelude::v1::*;
            struct Owner { values: Vec }
        """
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(source)
            fixture.write_policy(
                retained_owner(
                    "src/lib.rs",
                    "Owner",
                    owner_inventory(source, path="src/lib.rs", item="Owner"),
                    ("values",),
                )
            )

            result = fixture.check()

            self.assertEqual(
                ["unclassified-retained-code"],
                [violation.rule for violation in result.violations],
            )
            self.assertIn("ambiguous-import", result.violations[0].message)

    def test_every_trusted_glob_root_is_sensitive_to_local_module_shadowing(self) -> None:
        cases = (
            ("core", ("prelude", "v1"), "Option"),
            ("alloc", ("prelude", "v1"), "Vec"),
            ("arrayvec", (), "ArrayVec"),
            ("hashbrown", (), "HashMap"),
            ("smallvec", (), "SmallVec"),
        )
        for root, modules, item in cases:
            with self.subTest(root=root), tempfile.TemporaryDirectory() as tmp:
                declaration = f"pub struct {item} {{ callback: Box<dyn Fn()> }}"
                for module in reversed(modules):
                    declaration = f"pub mod {module} {{ {declaration} }}"
                source = f"""
                    mod {root} {{ {declaration} }}
                    use {"::".join((root, *modules))}::*;
                    struct Owner {{ value: {item} }}
                """
                fixture = Fixture(Path(tmp))
                fixture.write_source(source)
                fixture.write_policy(
                    retained_owner(
                        "src/lib.rs",
                        "Owner",
                        owner_inventory(source, path="src/lib.rs", item="Owner"),
                        ("value",),
                    )
                )

                result = fixture.check()

                self.assertEqual(
                    ["unclassified-retained-code"],
                    [violation.rule for violation in result.violations],
                )
                self.assertIn("ambiguous-import", result.violations[0].message)

    def test_nested_inline_module_glob_is_fail_closed_when_scope_cannot_be_proved(self) -> None:
        source = """
            mod custom { pub struct Vec; }
            mod consumer {
                use super::custom::*;
                struct Owner { values: Vec }
            }
        """
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(source)
            fixture.write_policy(
                retained_owner(
                    "src/lib.rs",
                    "Owner",
                    owner_inventory(source, path="src/lib.rs", item="Owner"),
                    ("values",),
                )
            )

            result = fixture.check()

            self.assertEqual(
                ["unclassified-retained-code"],
                [violation.rule for violation in result.violations],
            )
            self.assertIn("ambiguous-import", result.violations[0].message)

    def test_sibling_module_glob_does_not_pollute_retained_owner_scope(self) -> None:
        source = """
            mod unrelated {
                use super::custom::*;
                struct Local { values: Vec }
            }
            mod custom { pub struct Vec; }
            mod retained {
                struct Owner { values: Vec<u64> }
            }
        """
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(source)
            fixture.write_policy(
                retained_owner(
                    "src/lib.rs",
                    "Owner",
                    owner_inventory(source, path="src/lib.rs", item="Owner"),
                    ("values",),
                )
            )

            result = fixture.check()

            self.assertEqual((), result.violations)

    def test_qualified_type_named_like_auto_trait_is_analyzed(self) -> None:
        source = """
            struct Send { callback: Box<dyn Fn()> }
            struct Owner { product: crate::Send }
        """
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(source)
            fixture.write_policy(
                retained_owner(
                    "src/lib.rs",
                    "Owner",
                    owner_inventory(source, path="src/lib.rs", item="Owner"),
                    ("product",),
                )
            )

            result = fixture.check()

            self.assertEqual(
                ["unclassified-retained-code"],
                [violation.rule for violation in result.violations],
            )
            self.assertIn("callback", result.violations[0].message)

    def test_qualified_custom_stable_container_name_is_not_trusted(self) -> None:
        source = """
            struct Vec { callback: Box<dyn Fn()> }
            struct Owner { product: crate::Vec }
        """
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(source)
            fixture.write_policy(
                retained_owner(
                    "src/lib.rs",
                    "Owner",
                    owner_inventory(source, path="src/lib.rs", item="Owner"),
                    ("product",),
                )
            )

            result = fixture.check()

            self.assertEqual(
                ["unclassified-retained-code"],
                [violation.rule for violation in result.violations],
            )
            self.assertIn("callback", result.violations[0].message)


class DropGlueAnalysisTests(unittest.TestCase):
    def test_drop_named_generic_argument_does_not_fake_a_drop_impl(self) -> None:
        source = """
            struct Drop;
            trait SomeTrait<T> {}
            struct Product(u64);
            impl SomeTrait<Drop> for Product {}
            struct Owner { value: Product }
        """
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(source)
            fixture.write_policy(
                retained_owner(
                    "src/lib.rs",
                    "Owner",
                    owner_inventory(source, path="src/lib.rs", item="Owner"),
                    ("value",),
                )
            )

            result = fixture.check()

            self.assertEqual((), result.violations)

    def test_direct_local_drop_type_is_code_bearing(self) -> None:
        source = """
            struct Local(u64);
            impl Drop for Local { fn drop(&mut self) {} }
            struct Owner { value: Local }
        """
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(source)
            fixture.write_policy(
                retained_owner(
                    "src/lib.rs",
                    "Owner",
                    owner_inventory(source, path="src/lib.rs", item="Owner"),
                    ("value",),
                )
            )

            result = fixture.check()

            self.assertEqual(
                ["unclassified-retained-code"],
                [violation.rule for violation in result.violations],
            )
            self.assertIn("drop-glue", result.violations[0].message)

    def test_generic_local_drop_impl_is_indexed(self) -> None:
        source = """
            struct Local<T>(T);
            impl<T> Drop for Local<T> { fn drop(&mut self) {} }
            struct Owner { value: Local<u64> }
        """
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(source)
            fixture.write_policy(
                retained_owner(
                    "src/lib.rs",
                    "Owner",
                    owner_inventory(source, path="src/lib.rs", item="Owner"),
                    ("value",),
                )
            )

            result = fixture.check()

            self.assertEqual(
                ["unclassified-retained-code"],
                [violation.rule for violation in result.violations],
            )
            self.assertIn("drop-glue", result.violations[0].message)

    def test_partial_sibling_recursively_detects_local_drop_type(self) -> None:
        source = """
            struct Local(u64);
            impl Drop for Local { fn drop(&mut self) {} }
            struct Owner { stable: u64, pending: Option<Local> }
        """
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(source)
            fixture.write_policy(
                retained_owner(
                    "src/lib.rs",
                    "Owner",
                    owner_inventory(source, path="src/lib.rs", item="Owner"),
                    ("stable",),
                    "The pending sibling awaits full recursive classification",
                )
            )

            result = fixture.check()

            self.assertEqual(
                ["unclassified-retained-code"],
                [violation.rule for violation in result.violations],
            )
            self.assertIn("drop-glue", result.violations[0].message)

    def test_cross_file_sealed_drop_type_is_rejected(self) -> None:
        owner_source = "struct Owner { product: crate::sealed::SealedProduct }"
        sealed_source = """
            struct SealedProduct(u64);
            impl std::ops::Drop for SealedProduct { fn drop(&mut self) {} }
        """
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(owner_source, "src/owner.rs")
            fixture.write_source(sealed_source, "src/sealed.rs")
            fixture.write_policy(
                sealed_type("src/sealed.rs", "SealedProduct")
                + retained_owner(
                    "src/owner.rs",
                    "Owner",
                    owner_inventory(owner_source, path="src/owner.rs", item="Owner"),
                    ("product",),
                )
            )

            result = fixture.check()

            sealed_violations = [
                violation
                for violation in result.violations
                if violation.rule == "sealed-type-code-bearing"
            ]
            self.assertEqual(1, len(sealed_violations))
            self.assertIn("drop-glue", sealed_violations[0].message)

    def test_drop_impl_in_an_unselected_crate_file_is_rejected(self) -> None:
        owner_source = "struct Owner { product: crate::sealed::SealedProduct }"
        sealed_source = "struct SealedProduct(u64);"
        impl_source = "impl Drop for crate::sealed::SealedProduct { fn drop(&mut self) {} }"
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(owner_source, "src/owner.rs")
            fixture.write_source(sealed_source, "src/sealed.rs")
            fixture.write_source(impl_source, "src/drop_impl.rs")
            fixture.write_policy(
                sealed_type("src/sealed.rs", "SealedProduct")
                + retained_owner(
                    "src/owner.rs",
                    "Owner",
                    owner_inventory(owner_source, path="src/owner.rs", item="Owner"),
                    ("product",),
                )
            )

            result = fixture.check()

            sealed_violations = [
                violation
                for violation in result.violations
                if violation.rule == "sealed-type-code-bearing"
            ]
            self.assertEqual(1, len(sealed_violations))
            self.assertIn("drop-glue", sealed_violations[0].message)

    def test_drop_impl_target_import_alias_is_bound_to_sealed_owner(self) -> None:
        owner_source = "struct Owner { product: crate::sealed::SealedProduct }"
        sealed_source = "struct SealedProduct(u64);"
        impl_source = """
            use crate::{sealed::{SealedProduct as Product}};
            impl Drop for Product { fn drop(&mut self) {} }
        """
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(owner_source, "src/owner.rs")
            fixture.write_source(sealed_source, "src/sealed.rs")
            fixture.write_source(impl_source, "src/drop_impl.rs")
            fixture.write_policy(
                sealed_type("src/sealed.rs", "SealedProduct")
                + retained_owner(
                    "src/owner.rs",
                    "Owner",
                    owner_inventory(owner_source, path="src/owner.rs", item="Owner"),
                    ("product",),
                )
            )

            result = fixture.check()

            sealed_violations = [
                violation
                for violation in result.violations
                if violation.rule == "sealed-type-code-bearing"
            ]
            self.assertEqual(1, len(sealed_violations))
            self.assertIn("drop-glue", sealed_violations[0].message)

    def test_inline_module_drop_alias_uses_its_lexical_imports(self) -> None:
        owner_source = "struct Owner { product: crate::sealed::SealedProduct }"
        sealed_source = "struct SealedProduct(u64);"
        impl_source = """
            mod drop_scope {
                use crate::sealed::SealedProduct as Product;
                impl Drop for Product { fn drop(&mut self) {} }
            }
        """
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(owner_source, "src/owner.rs")
            fixture.write_source(sealed_source, "src/sealed.rs")
            fixture.write_source(impl_source, "src/drop_impl.rs")
            fixture.write_policy(
                sealed_type("src/sealed.rs", "SealedProduct")
                + retained_owner(
                    "src/owner.rs",
                    "Owner",
                    owner_inventory(owner_source, path="src/owner.rs", item="Owner"),
                    ("product",),
                )
            )

            result = fixture.check()

            sealed_violations = [
                violation
                for violation in result.violations
                if violation.rule == "sealed-type-code-bearing"
            ]
            self.assertEqual(1, len(sealed_violations))
            self.assertIn("drop-glue", sealed_violations[0].message)

    def test_drop_target_uses_nearest_glob_scope(self) -> None:
        owner_source = "struct Owner { product: crate::sealed::Product }"
        drop_impl_source = """
            use crate::other::Product;
            const _: () = {
                use crate::sealed::*;
                impl Drop for Product { fn drop(&mut self) {} }
            };
        """
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source("mod sealed; mod other; mod owner; mod drop_impl;")
            fixture.write_source(owner_source, "src/owner.rs")
            fixture.write_source("pub struct Product;", "src/sealed.rs")
            fixture.write_source("pub struct Product;", "src/other.rs")
            fixture.write_source(drop_impl_source, "src/drop_impl.rs")
            fixture.write_policy(
                sealed_type("src/sealed.rs", "Product")
                + retained_owner(
                    "src/owner.rs",
                    "Owner",
                    owner_inventory(
                        owner_source,
                        path="src/owner.rs",
                        item="Owner",
                    ),
                    ("product",),
                )
            )

            result = fixture.check()

            sealed_violations = [
                violation
                for violation in result.violations
                if violation.rule == "sealed-type-code-bearing"
            ]
            self.assertEqual(1, len(sealed_violations))
            self.assertIn("drop-glue", sealed_violations[0].message)

    def test_drop_trait_alias_is_resolved_by_identity(self) -> None:
        source = """
            use std::ops::Drop as Destruct;
            struct Product;
            impl Destruct for Product { fn drop(&mut self) {} }
            struct Owner { product: Product }
        """
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(source)
            fixture.write_policy(
                sealed_type("src/lib.rs", "Product")
                + retained_owner(
                    "src/lib.rs",
                    "Owner",
                    owner_inventory(source, path="src/lib.rs", item="Owner"),
                    ("product",),
                )
            )

            result = fixture.check()

            sealed_violations = [
                violation
                for violation in result.violations
                if violation.rule == "sealed-type-code-bearing"
            ]
            self.assertEqual(1, len(sealed_violations))
            self.assertIn("drop-glue", sealed_violations[0].message)

    def test_cross_module_drop_trait_reexport_is_resolved_by_identity(self) -> None:
        owner_source = "struct Owner { product: crate::sealed::Product }"
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source("mod sealed; mod prelude; mod drop_impl; mod owner;")
            fixture.write_source("pub struct Product;", "src/sealed.rs")
            fixture.write_source(
                "pub use std::ops::Drop as Destruct;",
                "src/prelude.rs",
            )
            fixture.write_source(
                "use crate::prelude::Destruct; "
                "impl Destruct for crate::sealed::Product { fn drop(&mut self) {} }",
                "src/drop_impl.rs",
            )
            fixture.write_source(owner_source, "src/owner.rs")
            fixture.write_policy(
                sealed_type("src/sealed.rs", "Product")
                + retained_owner(
                    "src/owner.rs",
                    "Owner",
                    owner_inventory(
                        owner_source,
                        path="src/owner.rs",
                        item="Owner",
                    ),
                    ("product",),
                )
            )

            result = fixture.check()

            sealed_violations = [
                violation
                for violation in result.violations
                if violation.rule == "sealed-type-code-bearing"
            ]
            self.assertEqual(1, len(sealed_violations))
            self.assertIn("drop-glue", sealed_violations[0].message)

    def test_unresolved_glob_cannot_hide_spelled_drop(self) -> None:
        source = """
            use unknown_external::*;
            struct Product;
            impl Drop for Product { fn drop(&mut self) {} }
            struct Owner { product: Product }
        """
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(source)
            fixture.write_policy(
                sealed_type("src/lib.rs", "Product")
                + retained_owner(
                    "src/lib.rs",
                    "Owner",
                    owner_inventory(source, path="src/lib.rs", item="Owner"),
                    ("product",),
                )
            )

            result = fixture.check()

            sealed_violations = [
                violation
                for violation in result.violations
                if violation.rule == "sealed-type-code-bearing"
            ]
            self.assertEqual(1, len(sealed_violations))
            self.assertIn("drop-glue", sealed_violations[0].message)

    def test_retained_owner_drop_impl_is_rejected(self) -> None:
        source = """
            struct Owner { stable: u64 }
            impl Drop for Owner { fn drop(&mut self) {} }
        """
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(source)
            fixture.write_policy(
                retained_owner(
                    "src/lib.rs",
                    "Owner",
                    owner_inventory(source, path="src/lib.rs", item="Owner"),
                    ("stable",),
                )
            )

            result = fixture.check()

            self.assertEqual(
                ["retained-owner-code-bearing"],
                [violation.rule for violation in result.violations],
            )
            self.assertIn("drop-glue", result.violations[0].message)


class RemovedProductionRustSymbolTests(unittest.TestCase):
    def test_removed_identifier_in_new_nested_rust_file_fails(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source("pub struct Safe;", "src/lib.rs")
            fixture.write_source(
                "pub type InputTextCustomFilter = fn(&str) -> bool;",
                "src/new/nested/filter.rs",
            )
            fixture.write_source("TextInputInsertFilter", "src/ignored.txt")
            fixture.write_policy(removed_symbols())

            result = fixture.check()

            self.assertEqual(
                ["removed-production-rust-symbol"],
                [violation.rule for violation in result.violations],
            )
            self.assertEqual("src/new/nested/filter.rs", result.violations[0].path)
            self.assertEqual(2, result.production_rust_file_count)

    def test_comments_literals_and_pure_cfg_test_items_are_false_positive_free(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(
                r'''
                // TextInputInsertFilter InputTextCustomFilter
                const BAIT: &str = "TextInputInsertFilter";
                const RAW_BAIT: &str = r#"InputTextCustomFilter"#;
                #[cfg(test)]
                type TextInputInsertFilter = InputTextCustomFilter;
                pub struct ProductionType;
                '''
            )
            fixture.write_policy(removed_symbols())

            result = fixture.check()

            self.assertEqual((), result.violations)

    def test_non_test_cfg_branch_is_still_scanned(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(
                """
                #[cfg(feature = "legacy-input")]
                pub struct TextInputInsertFilter;
                """
            )
            fixture.write_policy(removed_symbols())

            result = fixture.check()

            self.assertEqual(
                ["removed-production-rust-symbol"],
                [violation.rule for violation in result.violations],
            )

    def test_identifier_matching_uses_exact_rust_token_boundaries(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(
                """
                struct MyTextInputInsertFilter;
                struct TextInputInsertFilterV2;
                fn build_InputTextCustomFilter_value() {}
                """
            )
            fixture.write_policy(removed_symbols())

            result = fixture.check()

            self.assertEqual((), result.violations)

            fixture.write_source("struct r#TextInputInsertFilter;")
            raw_identifier = fixture.check()
            self.assertEqual(
                ["removed-production-rust-symbol"],
                [violation.rule for violation in raw_identifier.violations],
            )

    def test_removed_symbol_root_escape_and_missing_root_fail_closed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source("pub struct Safe;")
            fixture.write_policy(removed_symbols(("../outside",)))
            with self.assertRaises(CHECKER.PolicyError):
                CHECKER.load_policy(fixture.policy_path)

            fixture.write_policy(removed_symbols(("missing",)))
            with self.assertRaisesRegex(CHECKER.PolicyError, "does not exist"):
                fixture.check()

    def test_symlink_cannot_escape_production_root(self) -> None:
        with tempfile.TemporaryDirectory() as tmp, tempfile.TemporaryDirectory() as outside:
            fixture = Fixture(Path(tmp))
            fixture.write_source("pub struct Safe;")
            outside_source = Path(outside) / "revived.rs"
            outside_source.write_text("struct TextInputInsertFilter;", encoding="utf-8")
            (fixture.root / "src/escaped.rs").symlink_to(outside_source)
            fixture.write_policy(removed_symbols())

            with self.assertRaisesRegex(CHECKER.PolicyError, "symlink escapes"):
                fixture.check()


class ForbiddenTokenSequenceTests(unittest.TestCase):
    def test_any_production_instances_iteration_fails(self) -> None:
        method_chains = (
            "frame.instances.iter().find_map(|_| None::<u64>)",
            "frame.instances.iter().filter_map(|_| None::<u64>).next()",
        )

        for method_chain in method_chains:
            with self.subTest(method_chain=method_chain), tempfile.TemporaryDirectory() as tmp:
                fixture = Fixture(Path(tmp))
                fixture.write_source(
                    f"""
                    fn resolve(frame: Frame) {{
                        let _ = {method_chain};
                    }}
                    """
                )
                fixture.write_policy(forbidden_token_sequence())

                result = fixture.check()

                self.assertEqual(
                    ["forbidden-token-sequence"],
                    [violation.rule for violation in result.violations],
                )
                self.assertEqual("src/lib.rs", result.violations[0].path)

    def test_multi_character_rust_token_matches_with_reported_line(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(
                """
                fn reject(value: u64, forbidden: u64) {
                    let _ = value == forbidden;
                }
                """
            )
            fixture.write_policy(
                forbidden_token_sequence(tokens=("value", "==", "forbidden"))
            )

            result = fixture.check()

            self.assertEqual(
                ["forbidden-token-sequence"],
                [violation.rule for violation in result.violations],
            )
            self.assertEqual(3, result.violations[0].line)

    def test_comments_literals_and_cfg_test_items_do_not_trigger_token_sequences(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(
                r'''
                // frame.instances.iter().find_map(|_| None::<u64>);
                const BAIT: &str = "frame.instances.iter().find_map(|_| None::<u64>)";
                #[cfg(test)]
                fn test_only(frame: Frame) {
                    let _ = frame.instances.iter().find_map(|_| None::<u64>);
                }
                pub struct ProductionType;
                '''
            )
            fixture.write_policy(forbidden_token_sequence())

            result = fixture.check()

            self.assertEqual((), result.violations)

    def test_invalid_sequence_policies_fail_closed(self) -> None:
        invalid_policies = (
            (
                textwrap.dedent(
                    """
                    [[forbidden_token_sequence]]
                    path = "src/lib.rs"
                    tokens = [1]
                    reason = "invalid non-string token"
                    """
                ),
                "explicit string array",
            ),
            (forbidden_token_sequence(tokens=()), "must not be empty"),
            (
                forbidden_token_sequence(tokens=("instances.iter",)),
                "exact individual Rust tokens",
            ),
            (
                forbidden_token_sequence() + forbidden_token_sequence(),
                "must not duplicate",
            ),
        )

        for policy, message in invalid_policies:
            with self.subTest(message=message), tempfile.TemporaryDirectory() as tmp:
                fixture = Fixture(Path(tmp))
                fixture.write_source("pub struct ProductionType;")
                fixture.write_policy(policy)

                with self.assertRaisesRegex(CHECKER.PolicyError, message):
                    CHECKER.load_policy(fixture.policy_path)


class UniversalElementDispatchAccessTests(unittest.TestCase):
    ACCESS_POLICY = universal_element_dispatch_access(
        definitions=(
            (
                "src/dispatch.rs",
                "universal_element_instance",
                ("crate::dispatch::universal_element_instance",),
            ),
        )
    )

    def test_inventory_ignores_untracked_same_named_function(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source("mod dispatch; mod helper;")
            fixture.write_source(
                "pub fn universal_element_instance() {}",
                "src/dispatch.rs",
            )
            fixture.write_source("pub fn route() {}", "src/helper.rs")
            fixture.write_policy(self.ACCESS_POLICY)

            fixture.write_source(
                "pub fn universal_element_instance() {} "
                "pub fn route() { universal_element_instance(); }",
                "src/helper.rs",
            )
            result = fixture.check()

            self.assertEqual((), result.violations)

    def test_inventory_rejects_new_call_through_glob_import(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source("mod dispatch; mod helper;")
            fixture.write_source(
                "pub fn universal_element_instance() {}",
                "src/dispatch.rs",
            )
            fixture.write_source(
                "use crate::dispatch::*; pub fn route() {}",
                "src/helper.rs",
            )
            fixture.write_policy(self.ACCESS_POLICY)

            fixture.write_source(
                "use crate::dispatch::*; "
                "pub fn route() { universal_element_instance(); }",
                "src/helper.rs",
            )
            result = fixture.check()

            self.assertEqual(
                ["universal-element-dispatch-access-reference-inventory-drift"],
                [violation.rule for violation in result.violations],
            )

    def test_missing_and_ambiguous_exact_definitions_fail_closed(self) -> None:
        mutations = (
            "pub fn replacement() {}",
            "pub fn universal_element_instance() {} "
            "pub fn universal_element_instance() {}",
        )
        for source in mutations:
            with self.subTest(source=source), tempfile.TemporaryDirectory() as tmp:
                fixture = Fixture(Path(tmp))
                fixture.write_source("mod dispatch;")
                fixture.write_source(
                    "pub fn universal_element_instance() {}",
                    "src/dispatch.rs",
                )
                fixture.write_policy(self.ACCESS_POLICY)

                fixture.write_source(source, "src/dispatch.rs")
                result = fixture.check()

                self.assertIn(
                    "stale-universal-element-dispatch-accessor",
                    [violation.rule for violation in result.violations],
                )

    def test_wrong_canonical_definition_path_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source("mod dispatch;")
            fixture.write_source(
                "pub fn universal_element_instance() {}",
                "src/dispatch.rs",
            )
            fixture.write_policy(
                universal_element_dispatch_access(
                    definitions=(
                        (
                            "src/dispatch.rs",
                            "universal_element_instance",
                            ("crate::wrong::universal_element_instance",),
                        ),
                    )
                )
            )

            result = fixture.check()

            self.assertIn(
                "stale-universal-element-dispatch-accessor",
                [violation.rule for violation in result.violations],
            )

    def test_inventory_rejects_dispatch_moved_into_sibling_helper(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source("mod dispatch; mod helper;")
            fixture.write_source(
                "pub fn universal_element_instance() {}",
                "src/dispatch.rs",
            )
            fixture.write_source("pub fn route() {}", "src/helper.rs")
            fixture.write_policy(
                universal_element_dispatch_access(
                    identifiers=("universal_element_instance",),
                )
            )

            fixture.write_source(
                "pub fn route() { crate::dispatch::universal_element_instance(); }",
                "src/helper.rs",
            )
            result = fixture.check()

            self.assertEqual(
                ["universal-element-dispatch-access-reference-inventory-drift"],
                [violation.rule for violation in result.violations],
            )

    def test_inventory_rejects_explicit_dispatch_alias(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source("mod dispatch; mod helper;")
            fixture.write_source(
                "pub fn universal_element_instance() {}",
                "src/dispatch.rs",
            )
            fixture.write_source("pub fn route() {}", "src/helper.rs")
            fixture.write_policy(
                universal_element_dispatch_access(
                    identifiers=("universal_element_instance",),
                )
            )

            fixture.write_source(
                "use crate::dispatch::universal_element_instance as hidden_dispatch; "
                "pub fn route() { hidden_dispatch(); }",
                "src/helper.rs",
            )
            result = fixture.check()

            self.assertEqual(
                ["universal-element-dispatch-access-reference-inventory-drift"],
                [violation.rule for violation in result.violations],
            )

    def test_inventory_rejects_new_call_through_existing_reexport_alias(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(
                "mod dispatch; mod helper; pub fn universal_element_instance() {}"
            )
            fixture.write_source(
                "pub use crate::universal_element_instance as hidden_dispatch;",
                "src/dispatch.rs",
            )
            fixture.write_source(
                "use crate::dispatch::hidden_dispatch; pub fn route() {}",
                "src/helper.rs",
            )
            fixture.write_policy(
                universal_element_dispatch_access(
                    identifiers=("universal_element_instance",),
                    definition_path="src/lib.rs",
                )
            )

            fixture.write_source(
                "use crate::dispatch::hidden_dispatch; "
                "pub fn route() { hidden_dispatch(); }",
                "src/helper.rs",
            )
            result = fixture.check()

            self.assertEqual(
                ["universal-element-dispatch-access-reference-inventory-drift"],
                [violation.rule for violation in result.violations],
            )

    def test_inventory_rejects_qualified_call_through_existing_reexport_alias(
        self,
    ) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(
                "mod dispatch; mod helper; pub fn universal_element_instance() {}"
            )
            fixture.write_source(
                "pub use crate::universal_element_instance as hidden_dispatch;",
                "src/dispatch.rs",
            )
            fixture.write_source("pub fn route() {}", "src/helper.rs")
            fixture.write_policy(
                universal_element_dispatch_access(
                    identifiers=("universal_element_instance",),
                    definition_path="src/lib.rs",
                )
            )

            fixture.write_source(
                "pub fn route() { crate::dispatch::hidden_dispatch(); }",
                "src/helper.rs",
            )
            result = fixture.check()

            self.assertEqual(
                ["universal-element-dispatch-access-reference-inventory-drift"],
                [violation.rule for violation in result.violations],
            )

    def test_inventory_rejects_module_qualified_call_through_reexport_alias(
        self,
    ) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(
                "mod dispatch; mod helper; pub fn universal_element_instance() {}"
            )
            fixture.write_source(
                "pub use crate::universal_element_instance as hidden_dispatch;",
                "src/dispatch.rs",
            )
            fixture.write_source(
                "use crate::dispatch; pub fn route() {}",
                "src/helper.rs",
            )
            fixture.write_policy(
                universal_element_dispatch_access(
                    identifiers=("universal_element_instance",),
                    definition_path="src/lib.rs",
                )
            )

            fixture.write_source(
                "use crate::dispatch; "
                "pub fn route() { dispatch::hidden_dispatch(); }",
                "src/helper.rs",
            )
            result = fixture.check()

            self.assertEqual(
                ["universal-element-dispatch-access-reference-inventory-drift"],
                [violation.rule for violation in result.violations],
            )

    def test_inventory_rejects_alias_imported_through_glob_reexport(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source("mod access; mod helper; mod prelude;")
            fixture.write_source("pub fn tracked() {}", "src/access.rs")
            fixture.write_source("pub use crate::access::*;", "src/prelude.rs")
            fixture.write_source(
                "use crate::prelude::tracked as hidden; pub fn route() {}",
                "src/helper.rs",
            )
            fixture.write_policy(
                universal_element_dispatch_access(
                    definitions=(
                        (
                            "src/access.rs",
                            "tracked",
                            ("crate::access::tracked",),
                        ),
                    )
                )
            )

            fixture.write_source(
                "use crate::prelude::tracked as hidden; "
                "pub fn route() { hidden(); }",
                "src/helper.rs",
            )
            result = fixture.check()

            self.assertEqual(
                ["universal-element-dispatch-access-reference-inventory-drift"],
                [violation.rule for violation in result.violations],
            )

    def test_inventory_rejects_glob_call_despite_unrelated_same_named_function(
        self,
    ) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source("mod access; mod helper; mod other;")
            fixture.write_source("pub fn tracked() {}", "src/access.rs")
            fixture.write_source("pub fn tracked() {}", "src/other.rs")
            fixture.write_source(
                "use crate::access::*; pub fn route() {}",
                "src/helper.rs",
            )
            fixture.write_policy(
                universal_element_dispatch_access(
                    definitions=(
                        (
                            "src/access.rs",
                            "tracked",
                            ("crate::access::tracked",),
                        ),
                    )
                )
            )

            fixture.write_source(
                "use crate::access::*; pub fn route() { tracked(); }",
                "src/helper.rs",
            )
            result = fixture.check()

            self.assertEqual(
                ["universal-element-dispatch-access-reference-inventory-drift"],
                [violation.rule for violation in result.violations],
            )

    def test_inventory_rejects_new_call_through_existing_function_item_alias(
        self,
    ) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source("mod access; mod helper;")
            fixture.write_source("pub fn tracked() {}", "src/access.rs")
            filler = " ".join(f"let value_{index} = {index};" for index in range(20))
            fixture.write_source(
                "pub fn route() { "
                "let hidden = crate::access::tracked; "
                f"{filler} "
                "}",
                "src/helper.rs",
            )
            fixture.write_policy(
                universal_element_dispatch_access(
                    definitions=(
                        (
                            "src/access.rs",
                            "tracked",
                            ("crate::access::tracked",),
                        ),
                    )
                )
            )

            fixture.write_source(
                "pub fn route() { "
                "let hidden = crate::access::tracked; "
                f"{filler} "
                "hidden(); "
                "}",
                "src/helper.rs",
            )
            result = fixture.check()

            self.assertEqual(
                ["universal-element-dispatch-access-reference-inventory-drift"],
                [violation.rule for violation in result.violations],
            )

    def test_inventory_rejects_cast_and_borrowed_function_item_aliases(self) -> None:
        initializers = (
            "crate::access::tracked as fn()",
            "&crate::access::tracked",
        )
        for initializer in initializers:
            with self.subTest(initializer=initializer), tempfile.TemporaryDirectory() as tmp:
                fixture = Fixture(Path(tmp))
                fixture.write_source("mod access; mod helper;")
                fixture.write_source("pub fn tracked() {}", "src/access.rs")
                filler = " ".join(
                    f"let value_{index} = {index};" for index in range(20)
                )
                fixture.write_source(
                    "pub fn route() { "
                    f"let hidden = {initializer}; "
                    f"{filler} "
                    "}",
                    "src/helper.rs",
                )
                fixture.write_policy(
                    universal_element_dispatch_access(
                        definitions=(
                            (
                                "src/access.rs",
                                "tracked",
                                ("crate::access::tracked",),
                            ),
                        )
                    )
                )

                fixture.write_source(
                    "pub fn route() { "
                    f"let hidden = {initializer}; "
                    f"{filler} "
                    "hidden(); "
                    "}",
                    "src/helper.rs",
                )
                result = fixture.check()

                self.assertEqual(
                    ["universal-element-dispatch-access-reference-inventory-drift"],
                    [violation.rule for violation in result.violations],
                )

    def test_inventory_rejects_explicit_ufcs_with_same_named_foreign_method(
        self,
    ) -> None:
        cases = (
            (
                "<crate::access::Access>::tracked();",
                "pub struct Access; impl Access { pub fn tracked() {} }",
            ),
            (
                "<crate::access::Access as crate::access::Route>::tracked();",
                "pub struct Access; pub trait Route { fn tracked(); } "
                "impl Route for Access { fn tracked() {} }",
            ),
        )
        for call, access_source in cases:
            with self.subTest(call=call), tempfile.TemporaryDirectory() as tmp:
                fixture = Fixture(Path(tmp))
                fixture.write_source("mod access; mod helper; mod other;")
                fixture.write_source(access_source, "src/access.rs")
                fixture.write_source(
                    "pub struct Other; impl Other { pub fn tracked() {} }",
                    "src/other.rs",
                )
                fixture.write_source("pub fn route() {}", "src/helper.rs")
                fixture.write_policy(
                    universal_element_dispatch_access(
                        definitions=(
                            (
                                "src/access.rs",
                                "tracked",
                                ("crate::access::Access::tracked",),
                            ),
                        )
                    )
                )

                fixture.write_source(
                    f"pub fn route() {{ {call} }}",
                    "src/helper.rs",
                )
                result = fixture.check()

                self.assertEqual(
                    ["universal-element-dispatch-access-reference-inventory-drift"],
                    [violation.rule for violation in result.violations],
                )

    def test_same_crate_path_in_another_package_is_not_the_tracked_definition(
        self,
    ) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source("mod access;", "a/src/lib.rs")
            fixture.write_source("pub fn tracked() {}", "a/src/access.rs")
            fixture.write_source("mod access; mod helper;", "b/src/lib.rs")
            fixture.write_source("pub fn tracked() {}", "b/src/access.rs")
            fixture.write_source("pub fn route() {}", "b/src/helper.rs")
            fixture.write_policy(
                universal_element_dispatch_access(
                    roots=("a", "b"),
                    definitions=(
                        (
                            "a/src/access.rs",
                            "tracked",
                            ("crate::access::tracked",),
                        ),
                    ),
                )
            )

            fixture.write_source(
                "pub fn route() { crate::access::tracked(); }",
                "b/src/helper.rs",
            )
            result = fixture.check()

            self.assertEqual((), result.violations)

            fixture.write_source(
                "pub fn tracked() {} pub fn route() { tracked(); }",
                "a/src/access.rs",
            )
            result = fixture.check()

            self.assertEqual(
                ["universal-element-dispatch-access-reference-inventory-drift"],
                [violation.rule for violation in result.violations],
            )


class GenericElementStateBoundaryTests(unittest.TestCase):
    POLICY = generic_element_state_boundary()

    @staticmethod
    def write_sources(fixture: Fixture, pressable_source: str) -> None:
        fixture.write_source("mod access; mod hooks; mod pressable;")
        fixture.write_source(
            "pub fn with_element_state<S>(_: S) {}\n"
            "pub fn try_with_element_state<S>(_: S) {}\n"
            "pub fn take_element_state<S>(_: S) {}",
            "src/access.rs",
        )
        fixture.write_source(
            "#[derive(Default)] pub struct PressableActionHooks;\n"
            "#[derive(Default)] pub struct RenamedPressTransaction;",
            "src/hooks.rs",
        )
        fixture.write_source(pressable_source, "src/pressable.rs")
        fixture.write_policy(GenericElementStateBoundaryTests.POLICY)

    def test_renamed_transaction_carrier_cannot_use_generic_element_state(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            self.write_sources(
                fixture,
                "use crate::hooks::RenamedPressTransaction; "
                "fn handle_pressable() { "
                "crate::access::with_element_state(RenamedPressTransaction::default()); "
                "}",
            )

            result = fixture.check()

            self.assertEqual(
                ["generic-element-state-boundary"],
                [violation.rule for violation in result.violations],
            )

    def test_accessor_alias_cannot_hide_renamed_transaction_carrier(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            self.write_sources(
                fixture,
                "use crate::access::with_element_state as hidden_state_slot; "
                "use crate::hooks::RenamedPressTransaction; "
                "fn handle_pressable() { "
                "hidden_state_slot(RenamedPressTransaction::default()); "
                "}",
            )

            result = fixture.check()

            self.assertEqual(
                ["generic-element-state-boundary"],
                [violation.rule for violation in result.violations],
            )

    def test_block_local_accessor_alias_cannot_hide_wrong_state(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            self.write_sources(
                fixture,
                """
                fn handle_pressable() {
                    use crate::access::with_element_state as hidden_state_slot;
                    use crate::hooks::RenamedPressTransaction;
                    hidden_state_slot(RenamedPressTransaction::default());
                }
                """,
            )

            result = fixture.check()

            self.assertEqual(
                ["generic-element-state-boundary"],
                [violation.rule for violation in result.violations],
            )

    def test_allowed_hook_store_remains_available_through_generic_element_state(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            self.write_sources(
                fixture,
                "use crate::access::with_element_state as hidden_state_slot; "
                "use crate::hooks::PressableActionHooks; "
                "fn handle_pressable() { "
                "hidden_state_slot(PressableActionHooks::default()); "
                "}",
            )

            result = fixture.check()

            self.assertEqual((), result.violations)

    def test_boundary_without_allowed_state_rejects_direct_generic_access(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source("mod access; mod scroll;")
            fixture.write_source(
                "pub fn with_element_state<S>(_: S) {}",
                "src/access.rs",
            )
            fixture.write_source(
                "struct RenamedTouchTransaction; "
                "fn handle_scroll() { "
                "crate::access::with_element_state(RenamedTouchTransaction); "
                "}",
                "src/scroll.rs",
            )
            fixture.write_policy(forbidden_generic_element_state_boundary())

            result = fixture.check()

            self.assertEqual(
                ["generic-element-state-boundary"],
                [violation.rule for violation in result.violations],
            )

    def test_boundary_without_allowed_state_rejects_aliased_generic_access(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source("mod access; mod scroll;")
            fixture.write_source(
                "pub fn with_element_state<S>(_: S) {}",
                "src/access.rs",
            )
            fixture.write_source(
                "use crate::access::with_element_state as hidden_state_slot; "
                "struct RenamedTouchTransaction; "
                "fn handle_scroll() { hidden_state_slot(RenamedTouchTransaction); }",
                "src/scroll.rs",
            )
            fixture.write_policy(forbidden_generic_element_state_boundary())

            result = fixture.check()

            self.assertEqual(
                ["generic-element-state-boundary"],
                [violation.rule for violation in result.violations],
            )

    def test_boundary_without_allowed_state_rejects_function_item_binding(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source("mod access; mod scroll;")
            fixture.write_source(
                "pub fn with_element_state<S>(_: S) {}",
                "src/access.rs",
            )
            fixture.write_source(
                "struct RenamedTouchTransaction; "
                "fn handle_scroll() { "
                "let hidden_state_slot = crate::access::with_element_state; "
                "hidden_state_slot(RenamedTouchTransaction); "
                "}",
                "src/scroll.rs",
            )
            fixture.write_policy(forbidden_generic_element_state_boundary())

            result = fixture.check()

            self.assertEqual(
                ["generic-element-state-boundary"],
                [violation.rule for violation in result.violations],
            )

    def test_boundary_without_allowed_state_rejects_parenthesized_alias_call(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source("mod access; mod scroll;")
            fixture.write_source(
                "pub fn with_element_state<S>(_: S) {}",
                "src/access.rs",
            )
            fixture.write_source(
                "use crate::access::with_element_state as hidden_state_slot; "
                "struct RenamedTouchTransaction; "
                "fn handle_scroll() { (hidden_state_slot)(RenamedTouchTransaction); }",
                "src/scroll.rs",
            )
            fixture.write_policy(forbidden_generic_element_state_boundary())

            result = fixture.check()

            self.assertEqual(
                ["generic-element-state-boundary"],
                [violation.rule for violation in result.violations],
            )

    def test_global_inventory_rejects_generic_access_moved_into_sibling_helper(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source("mod access; mod helper; mod scroll;")
            fixture.write_source(
                "pub fn with_element_state<S>(_: S) {}",
                "src/access.rs",
            )
            fixture.write_source("pub fn update_touch_pan() {}", "src/helper.rs")
            fixture.write_source(
                "fn handle_scroll() { crate::helper::update_touch_pan(); }",
                "src/scroll.rs",
            )
            fixture.write_policy(forbidden_generic_element_state_boundary())
            fixture.write_source(
                "struct RenamedTouchTransaction; "
                "pub fn update_touch_pan() { "
                "crate::access::with_element_state(RenamedTouchTransaction); "
                "}",
                "src/helper.rs",
            )

            result = fixture.check()

            self.assertEqual(
                ["generic-element-state-access-reference-inventory-drift"],
                [violation.rule for violation in result.violations],
            )

    def test_global_inventory_accepts_non_src_rust_entrypoints(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            self.write_sources(fixture, "fn handle_pressable() {}")
            fixture.write_source(
                "use std::prelude::v1::*; "
                "use fret_ui::with_element_state as hidden_state_slot; "
                "fn example_entrypoint() { let _ = hidden_state_slot; }",
                "examples/example_entrypoint.rs",
            )
            fixture.write_policy(
                self.POLICY + generic_element_state_access(("src", "examples"))
            )

            result = fixture.check()

            self.assertEqual((), result.violations)

    def test_forbidden_boundary_does_not_declare_a_none_type_graph_key(self) -> None:
        boundary = CHECKER.GenericElementStateBoundary(
            "src/scroll.rs",
            None,
            (),
        )

        declared_paths = CHECKER._declared_rust_paths((), (), (boundary,), ())

        self.assertEqual({}, declared_paths)
        self.assertNotIn(None, declared_paths)

    def test_boundary_without_allowed_state_accepts_code_free_dispatch(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source("mod access; mod scroll;")
            fixture.write_source(
                "pub fn with_element_state<S>(_: S) {}",
                "src/access.rs",
            )
            fixture.write_source(
                "fn handle_scroll() { let _transaction = 1_u64; }",
                "src/scroll.rs",
            )
            fixture.write_policy(forbidden_generic_element_state_boundary())

            result = fixture.check()

            self.assertEqual((), result.violations)

    def test_boundary_ignores_untracked_same_named_local_function(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source("mod access; mod scroll;")
            fixture.write_source(
                "pub fn with_element_state<S>(_: S) {}",
                "src/access.rs",
            )
            fixture.write_source(
                "fn with_element_state<S>(_: S) {} "
                "fn handle_scroll() { with_element_state(1_u64); }",
                "src/scroll.rs",
            )
            fixture.write_policy(forbidden_generic_element_state_boundary())

            result = fixture.check()

            self.assertEqual((), result.violations)

    def test_boundary_ignores_untracked_same_named_method(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source("mod access; mod scroll;")
            fixture.write_source(
                "pub struct Access; impl Access { pub fn root_state(&self) {} }",
                "src/access.rs",
            )
            fixture.write_source(
                "struct Other; impl Other { fn root_state(&self) {} } "
                "fn handle_scroll(other: Other) { other.root_state(); }",
                "src/scroll.rs",
            )
            fixture.write_policy(
                textwrap.dedent(
                    """
                    [[generic_element_state_accessor]]
                    path = "src/access.rs"
                    item = "root_state"
                    rust_paths = ["crate::access::Access::root_state"]

                    [[generic_element_state_boundary]]
                    path = "src/scroll.rs"
                    """
                )
                + generic_element_state_access()
            )

            result = fixture.check()

            self.assertEqual((), result.violations)

    def test_function_item_alias_cannot_hide_wrong_allowed_state(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source("mod access; mod scroll; mod state;")
            fixture.write_source(
                "pub fn with_element_state<S>(_: S) {}",
                "src/access.rs",
            )
            fixture.write_source(
                "pub struct AllowedState; pub struct BadState;",
                "src/state.rs",
            )
            fixture.write_source(
                "use crate::state::BadState; "
                "fn handle_scroll() { "
                "let hidden = crate::access::with_element_state; "
                + " ".join(f"let value_{index} = {index};" for index in range(20))
                + " hidden(BadState); "
                "}",
                "src/scroll.rs",
            )
            fixture.write_policy(
                generic_element_state_boundary(
                    path="src/scroll.rs",
                    allowed_state_path="src/state.rs",
                    allowed_state_item="AllowedState",
                    allowed_state_rust_paths=("crate::state::AllowedState",),
                )
            )

            result = fixture.check()

            self.assertEqual(
                ["generic-element-state-boundary"],
                [violation.rule for violation in result.violations],
            )

    def test_parenthesized_alias_cannot_hide_wrong_allowed_state(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source("mod access; mod scroll; mod state;")
            fixture.write_source(
                "pub fn with_element_state<S>(_: S) {}",
                "src/access.rs",
            )
            fixture.write_source(
                "pub struct AllowedState; pub struct BadState;",
                "src/state.rs",
            )
            fixture.write_source(
                "use crate::access::with_element_state as hidden; "
                "use crate::state::BadState; "
                "fn handle_scroll() { (hidden)(BadState); }",
                "src/scroll.rs",
            )
            fixture.write_policy(
                generic_element_state_boundary(
                    path="src/scroll.rs",
                    allowed_state_path="src/state.rs",
                    allowed_state_item="AllowedState",
                    allowed_state_rust_paths=("crate::state::AllowedState",),
                )
            )

            result = fixture.check()

            self.assertEqual(
                ["generic-element-state-boundary"],
                [violation.rule for violation in result.violations],
            )

    def test_unrelated_inner_value_binding_shadows_tracked_function_item_alias(
        self,
    ) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source("mod access; mod scroll; mod state;")
            fixture.write_source(
                "pub fn with_element_state<S>(_: S) {}",
                "src/access.rs",
            )
            fixture.write_source(
                "pub struct AllowedState; pub struct BadState;",
                "src/state.rs",
            )
            fixture.write_source(
                "use crate::state::BadState; "
                "fn other<S>(_: S) {} "
                "fn handle_scroll() { "
                "let hidden = crate::access::with_element_state; "
                "{ let hidden = other; hidden(BadState); } "
                "}",
                "src/scroll.rs",
            )
            fixture.write_policy(
                generic_element_state_boundary(
                    path="src/scroll.rs",
                    allowed_state_path="src/state.rs",
                    allowed_state_item="AllowedState",
                    allowed_state_rust_paths=("crate::state::AllowedState",),
                )
            )

            result = fixture.check()

            self.assertEqual((), result.violations)

    def test_transitive_function_item_alias_cannot_hide_wrong_allowed_state(
        self,
    ) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source("mod access; mod scroll; mod state;")
            fixture.write_source(
                "pub fn with_element_state<S>(_: S) {}",
                "src/access.rs",
            )
            fixture.write_source(
                "pub struct AllowedState; pub struct BadState;",
                "src/state.rs",
            )
            fixture.write_source(
                "use crate::state::BadState; "
                "fn handle_scroll() { "
                "let first = crate::access::with_element_state; "
                "let second = first; "
                "second(BadState); "
                "}",
                "src/scroll.rs",
            )
            fixture.write_policy(
                generic_element_state_boundary(
                    path="src/scroll.rs",
                    allowed_state_path="src/state.rs",
                    allowed_state_item="AllowedState",
                    allowed_state_rust_paths=("crate::state::AllowedState",),
                )
            )

            result = fixture.check()

            self.assertEqual(
                ["generic-element-state-boundary"],
                [violation.rule for violation in result.violations],
            )

    def test_accessor_call_results_and_destructuring_are_not_function_aliases(
        self,
    ) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source("mod access; mod scroll; mod state;")
            fixture.write_source(
                "pub fn with_element_state<S>(_: S) -> Option<u64> { None }",
                "src/access.rs",
            )
            fixture.write_source("pub struct AllowedState;", "src/state.rs")
            fixture.write_source(
                "use crate::state::AllowedState; "
                "fn handle_scroll() { "
                "let hook = crate::access::with_element_state(AllowedState); "
                "let Some(hook) = hook else { return; }; "
                "let _value = hook; "
                "}",
                "src/scroll.rs",
            )
            fixture.write_policy(
                generic_element_state_boundary(
                    path="src/scroll.rs",
                    allowed_state_path="src/state.rs",
                    allowed_state_item="AllowedState",
                    allowed_state_rust_paths=("crate::state::AllowedState",),
                )
            )

            result = fixture.check()

            self.assertEqual((), result.violations)

    def test_method_moved_to_another_impl_owner_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source("mod access; mod scroll;")
            fixture.write_source(
                "pub struct Expected; pub struct Other; "
                "impl Expected { pub fn root_state(&self) {} }",
                "src/access.rs",
            )
            fixture.write_source("fn handle_scroll() {}", "src/scroll.rs")
            fixture.write_policy(
                textwrap.dedent(
                    """
                    [[generic_element_state_accessor]]
                    path = "src/access.rs"
                    item = "root_state"
                    rust_paths = ["crate::access::Expected::root_state"]

                    [[generic_element_state_boundary]]
                    path = "src/scroll.rs"
                    """
                )
                + generic_element_state_access()
            )

            fixture.write_source(
                "pub struct Expected; pub struct Other; "
                "impl Other { pub fn root_state(&self) {} }",
                "src/access.rs",
            )
            result = fixture.check()

            self.assertIn(
                "stale-generic-element-state-accessor",
                [violation.rule for violation in result.violations],
            )

    def test_imported_impl_owner_binds_its_canonical_definition_path(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(
                "mod access; mod scroll; mod shell; pub use shell::Access;"
            )
            fixture.write_source("pub struct Access;", "src/shell.rs")
            fixture.write_source(
                "use super::Access; "
                "impl Access { pub fn root_state(&self) {} }",
                "src/access.rs",
            )
            fixture.write_source("fn handle_scroll() {}", "src/scroll.rs")
            fixture.write_policy(
                textwrap.dedent(
                    """
                    [[generic_element_state_accessor]]
                    path = "src/access.rs"
                    item = "root_state"
                    rust_paths = ["crate::shell::Access::root_state"]

                    [[generic_element_state_boundary]]
                    path = "src/scroll.rs"
                    """
                )
                + generic_element_state_access()
            )

            result = fixture.check()

            self.assertEqual((), result.violations)

    def test_partial_allowed_state_contract_is_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source("mod scroll;")
            fixture.write_source("fn handle_scroll() {}", "src/scroll.rs")
            fixture.write_policy(
                textwrap.dedent(
                    """
                    [[generic_element_state_boundary]]
                    path = "src/scroll.rs"
                    allowed_state_item = "SomeState"
                    """
                )
            )

            with self.assertRaisesRegex(
                CHECKER.PolicyError,
                "all allowed_state_\\* fields or omit all",
            ):
                fixture.check()


class MigratedElementStateTests(unittest.TestCase):
    STATE_PATH = "src/state.rs"
    STATE_SOURCE = "pub struct SelectableTextState;"
    ACCESSORS = (
        ("with_element_state", "crate::access::with_element_state"),
        ("with_state_mut", "crate::access::Access::with_state_mut"),
        ("root_state", "crate::access::Access::root_state"),
        ("slot_state", "crate::access::Access::slot_state"),
        ("keyed_slot_state", "crate::access::Access::keyed_slot_state"),
        ("state_for", "crate::access::Access::state_for"),
        ("has_element_state", "crate::access::has_element_state"),
        (
            "legacy_element_state_kind_id",
            "crate::access::Access::legacy_element_state_kind_id",
        ),
        (
            "legacy_element_state_kind_id_if_registered",
            "crate::access::Access::legacy_element_state_kind_id_if_registered",
        ),
    )
    POLICY = (
        migrated_element_states(
            states=(
                (
                    STATE_PATH,
                    "SelectableTextState",
                    ("crate::state::SelectableTextState",),
                ),
            )
        )
        + "".join(
            textwrap.dedent(
                f"""
                [[generic_element_state_accessor]]
                path = "src/access.rs"
                item = {item!r}
                rust_paths = [{rust_path!r}]
                """
            )
            for item, rust_path in ACCESSORS
        )
        + generic_element_state_access()
    )

    @classmethod
    def write_state(cls, fixture: Fixture) -> None:
        fixture.write_source(cls.STATE_SOURCE, cls.STATE_PATH)
        fixture.write_source(
            "pub fn with_element_state<S>(_: S) {}\n"
            "pub fn has_element_state<S>(_: S) {}\n"
            "pub struct Access;\n"
            "impl Access {\n"
            "  pub fn with_state_mut<S>(_: S) {}\n"
            "  pub fn root_state<S>(_: S) {}\n"
            "  pub fn slot_state<S>(_: S) {}\n"
            "  pub fn keyed_slot_state<S>(_: S) {}\n"
            "  pub fn state_for<S>(_: S) {}\n"
            "  pub fn legacy_element_state_kind_id<S>() {}\n"
            "  pub fn legacy_element_state_kind_id_if_registered<S>() {}\n"
            "}\n",
            "src/access.rs",
        )

    def test_legacy_generic_access_rejects_turbofish_and_initializer_types(self) -> None:
        sources = (
            "with_element_state::<SelectableTextState>(element, init, update);",
            "cx.state_for(element, SelectableTextState::default, update);",
            "window.with_state_mut(element, init, |state: &mut SelectableTextState| {});",
        )
        for source in sources:
            with self.subTest(source=source), tempfile.TemporaryDirectory() as tmp:
                fixture = Fixture(Path(tmp))
                self.write_state(fixture)
                fixture.write_source(
                    "mod state; use crate::state::SelectableTextState; " + source
                )
                fixture.write_policy(self.POLICY)

                result = fixture.check()

                self.assertEqual(
                    ["migrated-element-state-legacy-access"],
                    [violation.rule for violation in result.violations],
                )

    def test_live_generic_state_probes_are_rejected(self) -> None:
        sources = (
            "has_element_state::<SelectableTextState>(app, window, element);",
            "app.legacy_element_state_kind_id::<SelectableTextState>();",
            "app.legacy_element_state_kind_id_if_registered::<SelectableTextState>();",
        )
        for source in sources:
            with self.subTest(source=source), tempfile.TemporaryDirectory() as tmp:
                fixture = Fixture(Path(tmp))
                self.write_state(fixture)
                fixture.write_source(
                    "mod state; use crate::state::SelectableTextState; " + source
                )
                fixture.write_policy(self.POLICY)

                result = fixture.check()

                self.assertEqual(
                    ["migrated-element-state-legacy-access"],
                    [violation.rule for violation in result.violations],
                )

    def test_reference_inventory_rejects_factory_inferred_legacy_state(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            self.write_state(fixture)
            fixture.write_source(
                "mod state; use crate::state::SelectableTextState; "
                "fn production() { with_selectable_text_state(element, update); }"
            )
            fixture.write_policy(self.POLICY)
            fixture.write_source(
                "mod state; use crate::state::SelectableTextState; "
                "fn make_state() -> SelectableTextState { panic!() } "
                "fn production() { with_element_state(element, make_state, update); }"
            )

            result = fixture.check()

            self.assertEqual(
                [
                    "generic-element-state-access-reference-inventory-drift",
                    "migrated-element-state-reference-inventory-drift",
                ],
                [violation.rule for violation in result.violations],
            )

    def test_reference_inventory_rejects_macro_wrapped_legacy_state(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            self.write_state(fixture)
            fixture.write_source(
                "mod state; use crate::state::SelectableTextState; "
                "fn production() { with_selectable_text_state(element, update); }"
            )
            fixture.write_policy(self.POLICY)
            fixture.write_source(
                r'''
                mod state;
                use crate::state::SelectableTextState;
                macro_rules! legacy_state {
                    ($init:expr) => { with_element_state(element, $init, update) };
                }
                fn production() {
                    legacy_state!(SelectableTextState::default);
                }
                ''',
            )

            result = fixture.check()

            self.assertEqual(
                [
                    "generic-element-state-access-reference-inventory-drift",
                    "migrated-element-state-reference-inventory-drift",
                ],
                [violation.rule for violation in result.violations],
            )

    def test_type_id_dispatch_for_migrated_state_is_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            self.write_state(fixture)
            fixture.write_source(
                "mod state; use crate::state::SelectableTextState; "
                "let state_type = std::any::TypeId::of::<SelectableTextState>();"
            )
            fixture.write_policy(self.POLICY)

            result = fixture.check()

            self.assertEqual(
                ["migrated-element-state-type-id"],
                [violation.rule for violation in result.violations],
            )

    def test_convenience_state_entrypoints_cannot_reintroduce_migrated_state(self) -> None:
        sources = (
            "cx.root_state(SelectableTextState::default, update);",
            "cx.slot_state(SelectableTextState::default, update);",
            'cx.keyed_slot_state("selection", SelectableTextState::default, update);',
        )
        for source in sources:
            with self.subTest(source=source), tempfile.TemporaryDirectory() as tmp:
                fixture = Fixture(Path(tmp))
                self.write_state(fixture)
                fixture.write_source(
                    "mod state; use crate::state::SelectableTextState; " + source
                )
                fixture.write_policy(self.POLICY)

                result = fixture.check()

                self.assertEqual(
                    ["migrated-element-state-legacy-access"],
                    [violation.rule for violation in result.violations],
                )

    def test_dedicated_access_and_masked_non_production_mentions_pass(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            self.write_state(fixture)
            fixture.write_source(
                r'''
                mod state;
                use crate::state::SelectableTextState;
                // cx.state_for(id, SelectableTextState::default, update);
                const BAIT: &str = "TypeId::of::<SelectableTextState>()";
                #[cfg(test)]
                fn legacy_test_only() {
                    with_element_state::<SelectableTextState>(element, init, update);
                    let _ = TypeId::of::<SelectableTextState>();
                }
                fn production() {
                    with_selectable_text_state(element, update);
                    let _state = SelectableTextState::default();
                    state_for(element, OtherState::default, update);
                }
                ''',
            )
            fixture.write_policy(self.POLICY)

            result = fixture.check()

            self.assertEqual((), result.violations)
            self.assertEqual(1, result.migrated_element_state_count)
            self.assertEqual(3, result.migrated_element_state_file_count)

    def test_non_test_cfg_legacy_access_is_still_scanned(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            self.write_state(fixture)
            fixture.write_source(
                '''
                mod state;
                use crate::state::SelectableTextState;
                #[cfg(feature = "legacy-element-state")]
                fn legacy() {
                    state_for(id, SelectableTextState::default, update);
                }
                ''',
            )
            fixture.write_policy(self.POLICY)

            result = fixture.check()

            self.assertEqual(
                ["migrated-element-state-legacy-access"],
                [violation.rule for violation in result.violations],
            )

    def test_macro_metavariable_use_path_does_not_abort_scan(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            self.write_state(fixture)
            fixture.write_source(
                r'''
                mod state;
                macro_rules! export_module {
                    ($name:ident) => { pub use crate::$name::*; };
                }
                fn production() {
                    let _state = crate::state::SelectableTextState::default();
                }
                ''',
            )
            fixture.write_policy(self.POLICY)

            result = fixture.check()

            self.assertEqual((), result.violations)

    def test_same_named_type_from_another_module_does_not_match(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            self.write_state(fixture)
            fixture.write_source("pub struct SelectableTextState;", "src/other.rs")
            fixture.write_source(
                "mod state; mod other; use crate::other::SelectableTextState; "
                "state_for(id, SelectableTextState::default, update);"
            )
            fixture.write_policy(self.POLICY)

            result = fixture.check()

            self.assertEqual((), result.violations)

    def test_use_alias_cannot_hide_migrated_state(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            self.write_state(fixture)
            fixture.write_source(
                "mod state; "
                "use crate::state::SelectableTextState as TextState; "
                "state_for(id, TextState::default, update);"
            )
            fixture.write_policy(self.POLICY)

            result = fixture.check()

            self.assertEqual(
                ["migrated-element-state-legacy-access"],
                [violation.rule for violation in result.violations],
            )

    def test_same_file_pub_use_reexport_cannot_hide_migrated_state(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            self.write_state(fixture)
            fixture.write_source(
                "mod state; "
                "pub use crate::state::SelectableTextState as PublicState; "
                "state_for::<PublicState>(id, init, update);"
            )
            fixture.write_policy(self.POLICY)

            result = fixture.check()

            self.assertEqual(
                ["migrated-element-state-legacy-access"],
                [violation.rule for violation in result.violations],
            )

    def test_cross_module_reexport_cannot_hide_migrated_state(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            self.write_state(fixture)
            fixture.write_source(
                "pub use crate::state::SelectableTextState as PublicState;",
                "src/prelude.rs",
            )
            fixture.write_source(
                "mod state; mod prelude; use crate::prelude::PublicState; "
                "state_for::<PublicState>(id, init, update);"
            )
            fixture.write_policy(self.POLICY)

            result = fixture.check()

            self.assertEqual(
                ["migrated-element-state-legacy-access"],
                [violation.rule for violation in result.violations],
            )

    def test_same_module_type_alias_for_migrated_state_is_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            self.write_state(fixture)
            fixture.write_source(
                "mod state; use crate::state::SelectableTextState; "
                "type TextState = SelectableTextState; "
                "state_for(id, TextState::default, update);"
            )
            fixture.write_policy(self.POLICY)

            result = fixture.check()

            self.assertEqual(
                ["migrated-element-state-type-alias"],
                [violation.rule for violation in result.violations],
            )

    def test_cross_module_type_alias_for_migrated_state_is_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            self.write_state(fixture)
            fixture.write_source(
                "pub type TextState = crate::state::SelectableTextState;",
                "src/aliases.rs",
            )
            fixture.write_source(
                "mod aliases; mod state; use crate::aliases::TextState; "
                "state_for(id, TextState::default, update);"
            )
            fixture.write_policy(self.POLICY)

            result = fixture.check()

            self.assertEqual(
                ["migrated-element-state-type-alias"],
                [violation.rule for violation in result.violations],
            )

    def test_renamed_accessor_reexport_cannot_hide_legacy_access(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            self.write_state(fixture)
            fixture.write_source(
                "pub use crate::access::with_element_state as hidden_state_slot;",
                "src/prelude.rs",
            )
            fixture.write_source(
                "mod access; mod prelude; mod state; "
                "use crate::prelude::hidden_state_slot; "
                "use crate::state::SelectableTextState; "
                "hidden_state_slot(SelectableTextState::default());"
            )
            fixture.write_policy(self.POLICY)

            result = fixture.check()

            self.assertEqual(
                ["migrated-element-state-legacy-access"],
                [violation.rule for violation in result.violations],
            )

    def test_type_id_and_state_use_aliases_are_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            self.write_state(fixture)
            fixture.write_source(
                "mod state; "
                "use crate::state::SelectableTextState as TextState; "
                "use std::any::TypeId as StateTypeId; "
                "let state_type = StateTypeId::of::<TextState>();"
            )
            fixture.write_policy(self.POLICY)

            result = fixture.check()

            self.assertEqual(
                ["migrated-element-state-type-id"],
                [violation.rule for violation in result.violations],
            )

    def test_type_id_ufcs_forms_are_rejected(self) -> None:
        sources = (
            "let state_type = <std::any::TypeId>::of::<SelectableTextState>();",
            "use std::any::TypeId as StateTypeId; "
            "let state_type = <StateTypeId>::of::<SelectableTextState>();",
        )
        for source in sources:
            with self.subTest(source=source), tempfile.TemporaryDirectory() as tmp:
                fixture = Fixture(Path(tmp))
                self.write_state(fixture)
                fixture.write_source(
                    "mod state; use crate::state::SelectableTextState; " + source
                )
                fixture.write_policy(self.POLICY)

                result = fixture.check()

                self.assertEqual(
                    ["migrated-element-state-type-id"],
                    [violation.rule for violation in result.violations],
                )

    def test_accessor_definitions_are_policy_driven(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source("pub struct CustomMigratedState;", "src/custom.rs")
            fixture.write_source("pub fn legacy_slot<S>(_: S) {}", "src/access.rs")
            fixture.write_source(
                "mod custom; use crate::custom::CustomMigratedState; "
                "legacy_slot(id, CustomMigratedState::default, update);"
            )
            fixture.write_policy(
                migrated_element_states(
                    states=(
                        (
                            "src/custom.rs",
                            "CustomMigratedState",
                            ("crate::custom::CustomMigratedState",),
                        ),
                    )
                )
                + textwrap.dedent(
                    """
                    [[generic_element_state_accessor]]
                    path = "src/access.rs"
                    item = "legacy_slot"
                    rust_paths = ["crate::access::legacy_slot"]
                    """
                )
                + generic_element_state_access()
            )

            result = fixture.check()

            self.assertEqual(
                ["migrated-element-state-legacy-access"],
                [violation.rule for violation in result.violations],
            )


class PolicyAndCliTests(unittest.TestCase):
    def test_production_policy_has_exactly_two_strict_debt_coordinates(self) -> None:
        root = Path(__file__).resolve().parent.parent
        policy = CHECKER.load_policy(root / CHECKER.DEFAULT_POLICY)

        self.assertEqual(
            {
                (
                    "crates/fret-ui/src/elements/runtime.rs",
                    "WindowElementState",
                    "next_state",
                ),
                (
                    "crates/fret-ui/src/elements/runtime.rs",
                    "WindowElementState",
                    "rendered_state",
                ),
            },
            {
                (
                    debt.selector.path,
                    debt.selector.item,
                    debt.selector.field,
                )
                for debt in policy.temporary_debts
            },
        )

    def test_exact_accessor_definition_tables_are_nonempty(self) -> None:
        for table in (
            "generic_element_state_accessor",
            "universal_element_dispatch_accessor",
        ):
            with self.subTest(table=table), self.assertRaisesRegex(
                CHECKER.PolicyError,
                f"{table} must declare at least one exact definition",
            ):
                CHECKER._tracked_rust_definitions({table: []}, table)

    def test_exact_accessor_definition_binds_one_canonical_path(self) -> None:
        base = {
            "path": "src/access.rs",
            "item": "tracked",
        }
        for rust_paths in ([], ["crate::access::tracked", "crate::other::tracked"]):
            with self.subTest(rust_paths=rust_paths), self.assertRaisesRegex(
                CHECKER.PolicyError,
                "must bind exactly one canonical definition path",
            ):
                CHECKER._tracked_rust_definitions(
                    {
                        "generic_element_state_accessor": [
                            {**base, "rust_paths": rust_paths}
                        ]
                    },
                    "generic_element_state_accessor",
                )

    def test_removed_identifier_based_accessor_fields_are_rejected(self) -> None:
        mutations = (
            (
                "[universal_element_dispatch_access]\n",
                "[universal_element_dispatch_access]\n"
                'identifiers = ["fixture_universal_element_dispatch_accessor"]\n',
                "universal_element_dispatch_access.identifiers",
            ),
            (
                "[[migrated_element_state]]\n",
                "[[migrated_element_state]]\n"
                'legacy_access_identifiers = ["fixture_generic_element_state_accessor"]\n',
                "migrated_element_state[0].legacy_access_identifiers",
            ),
            (
                "[generic_element_state_access]\n",
                "[generic_element_state_access]\n"
                'identifiers = ["fixture_generic_element_state_accessor"]\n',
                "generic_element_state_access.identifiers",
            ),
        )
        for marker, replacement, expected in mutations:
            with self.subTest(field=expected), tempfile.TemporaryDirectory() as tmp:
                fixture = Fixture(Path(tmp))
                fixture.write_policy("")
                source = fixture.policy_path.read_text(encoding="utf-8")
                fixture.policy_path.write_text(
                    source.replace(marker, replacement, 1),
                    encoding="utf-8",
                )

                with self.assertRaisesRegex(
                    CHECKER.PolicyError,
                    re.escape(expected) + ".*was removed",
                ):
                    CHECKER.load_policy(fixture.policy_path)

        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_policy("")
            with fixture.policy_path.open("a", encoding="utf-8") as policy:
                policy.write(
                    "\n[[generic_element_state_boundary]]\n"
                    'path = "src/scroll.rs"\n'
                    'access_identifiers = ["fixture_generic_element_state_accessor"]\n'
                )

            with self.assertRaisesRegex(
                CHECKER.PolicyError,
                r"generic_element_state_boundary\[0\]\.access_identifiers.*was removed",
            ):
                CHECKER.load_policy(fixture.policy_path)

    def test_cli_prints_exact_owner_inventory_without_loading_policy(self) -> None:
        source = "struct Owner { first: u64, second: Option<bool> }"
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(source)
            stdout = io.StringIO()

            with contextlib.redirect_stdout(stdout):
                result = CHECKER.main(
                    [
                        "--root",
                        str(fixture.root),
                        "--print-owner-inventory",
                        "src/lib.rs:Owner",
                    ]
                )

            self.assertEqual(0, result)
            self.assertEqual(
                f"src/lib.rs:Owner "
                f"{owner_inventory(source, path='src/lib.rs', item='Owner')}\n",
                stdout.getvalue(),
            )

    def test_cli_prints_migrated_state_reference_inventory(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source("pub struct MigratedState;", "src/state.rs")
            fixture.write_source(
                "mod state; use crate::state::MigratedState; "
                "fn dedicated(_: &mut MigratedState) {}"
            )
            fixture.write_policy(
                migrated_element_states(
                    states=(
                        (
                            "src/state.rs",
                            "MigratedState",
                            ("crate::state::MigratedState",),
                        ),
                    )
                )
            )
            policy = CHECKER.load_policy(fixture.policy_path)
            expected = policy.migrated_element_states.states[0]
            stdout = io.StringIO()

            with contextlib.redirect_stdout(stdout):
                result = CHECKER.main(
                    [
                        "--root",
                        str(fixture.root),
                        "--print-migrated-state-reference-inventory",
                        "src/state.rs:MigratedState",
                    ]
                )

            self.assertEqual(0, result)
            self.assertEqual(
                f"src/state.rs:MigratedState {expected.reference_inventory_sha256}\n",
                stdout.getvalue(),
            )

    def test_migrated_state_reference_inventory_digest_is_required(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            body = migrated_element_states().replace(
                'reference_inventory_sha256 = "AUTO"\n',
                "",
            )
            fixture.policy_path.write_text(
                "schema_version = 1\n"
                + body
                + removed_symbols(("production",))
                + universal_element_dispatch_access(
                    identifiers=("fixture_universal_element_dispatch_accessor",),
                    definition_path="production/src/owner.rs",
                ).replace("AUTO", "0" * 64)
                + retained_owner(
                    "production/src/owner.rs",
                    "FixtureOwner",
                    owner_inventory(
                        "struct FixtureOwner { marker: u64 }",
                        path="production/src/owner.rs",
                        item="FixtureOwner",
                    ),
                    ("marker",),
                ),
                encoding="utf-8",
            )

            with self.assertRaisesRegex(
                CHECKER.PolicyError,
                "reference_inventory_sha256",
            ):
                CHECKER.load_policy(fixture.policy_path)

    def test_removed_symbol_policy_table_is_required(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            source = (fixture.root / "production/src/owner.rs").read_text(encoding="utf-8")
            item = CHECKER.parse_rust("production/src/owner.rs", source).items["FixtureOwner"][0]
            fixture.policy_path.write_text(
                "schema_version = 1\n"
                + retained_owner(
                    "production/src/owner.rs",
                    "FixtureOwner",
                    CHECKER.retained_owner_inventory_sha256(item),
                    ("marker",),
                ),
                encoding="utf-8",
            )

            with self.assertRaisesRegex(CHECKER.PolicyError, "removed_symbols"):
                CHECKER.load_policy(fixture.policy_path)

    def test_retained_owner_policy_table_is_required(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.policy_path.write_text(
                "schema_version = 1\n" + removed_symbols(("production",)),
                encoding="utf-8",
            )

            with self.assertRaisesRegex(CHECKER.PolicyError, "retained_owner"):
                CHECKER.load_policy(fixture.policy_path)

    def test_migrated_element_state_policy_table_is_required(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            source = (fixture.root / "production/src/owner.rs").read_text(encoding="utf-8")
            item = CHECKER.parse_rust("production/src/owner.rs", source).items["FixtureOwner"][0]
            fixture.policy_path.write_text(
                "schema_version = 1\n"
                + removed_symbols(("production",))
                + universal_element_dispatch_access(
                    identifiers=("fixture_universal_element_dispatch_accessor",),
                    definition_path="production/src/owner.rs",
                ).replace("AUTO", "0" * 64)
                + retained_owner(
                    "production/src/owner.rs",
                    "FixtureOwner",
                    CHECKER.retained_owner_inventory_sha256(item),
                    ("marker",),
                ),
                encoding="utf-8",
            )

            with self.assertRaisesRegex(CHECKER.PolicyError, "migrated_element_states"):
                CHECKER.load_policy(fixture.policy_path)

    def test_path_escape_and_pattern_paths_are_input_errors(self) -> None:
        for path in ("../outside.rs", "src/**/*.rs", "/tmp/outside.rs"):
            with self.subTest(path=path), tempfile.TemporaryDirectory() as tmp:
                fixture = Fixture(Path(tmp))
                fixture.write_source("struct Retained { value: u64 }")
                fixture.write_policy(retained(path, "Retained", "value"))

                with self.assertRaises(CHECKER.PolicyError):
                    CHECKER.load_policy(fixture.policy_path)

    def test_malformed_selected_rust_is_parse_error(self) -> None:
        malformed_sources = (
            "struct Retained { value: Box<dyn Any>,",
            "struct Retained { value: Vec<u64 }",
        )
        for source in malformed_sources:
            with self.subTest(source=source), tempfile.TemporaryDirectory() as tmp:
                fixture = Fixture(Path(tmp))
                fixture.write_source(source)
                fixture.write_policy(retained("src/lib.rs", "Retained", "value"))

                with self.assertRaises(CHECKER.RustParseError):
                    fixture.check()

    def test_cli_uses_zero_one_two_exit_contract_and_prints_debt(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Fixture(Path(tmp))
            fixture.write_source(ExactLedgerTests.SOURCE)
            fixture.write_policy(ExactLedgerTests.ZONE + ExactLedgerTests.DEBT)
            stdout = io.StringIO()
            with contextlib.redirect_stdout(stdout):
                success = CHECKER.main(["--root", str(fixture.root)])

            stderr = io.StringIO()
            with contextlib.redirect_stderr(stderr):
                contract_failure = CHECKER.main(
                    ["--root", str(fixture.root), "--require-zero-debt"]
                )

            fixture.write_source("struct Retained { value: Box<dyn Any>,")
            parse_stderr = io.StringIO()
            with contextlib.redirect_stderr(parse_stderr):
                input_failure = CHECKER.main(["--root", str(fixture.root)])

            self.assertEqual((0, 1, 2), (success, contract_failure, input_failure))
            self.assertIn("DEBT src/lib.rs:Retained.value", stdout.getvalue())
            self.assertIn("temporary-debt-remains", stderr.getvalue())
            self.assertTrue(parse_stderr.getvalue().startswith("error: src/lib.rs:"))


if __name__ == "__main__":
    unittest.main()
