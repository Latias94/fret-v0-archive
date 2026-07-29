"""Code-free retained-type classification built on exact reference resolution."""

from __future__ import annotations

import tomllib
from dataclasses import dataclass
from pathlib import Path
from types import MappingProxyType
from typing import Mapping, Sequence

from vnext_code_retention.contracts import (
    GenericElementStateBoundary,
    MigratedElementState,
    RetainedOwner,
    RetainedOwnerKey,
    SealedType,
)
from vnext_code_retention.reference_resolver import (
    ReferenceResolver,
    TypeDefinition,
    _TRUSTED_TYPE_EXPORTS,
    _canonical_local_type_path,
    _crate_source_root,
    _crate_type_path,
    _qualified_type_path,
)
from vnext_code_retention.rust_syntax import (
    RustItem,
    RustParseError,
    RustUnit,
    Token,
    _IDENTIFIER_RE,
    _array_length_token_indexes,
    _generic_arguments,
    _substitute,
)


_PRIMITIVES = frozenset(
    {
        "bool",
        "char",
        "f32",
        "f64",
        "i8",
        "i16",
        "i32",
        "i64",
        "i128",
        "isize",
        "str",
        "u8",
        "u16",
        "u32",
        "u64",
        "u128",
        "usize",
    }
)
_TYPE_SYNTAX_WORDS = frozenset(
    {
        "as",
        "const",
        "crate",
        "dyn",
        "extern",
        "for",
        "impl",
        "in",
        "mut",
        "self",
        "Self",
        "static",
        "std",
        "super",
        "where",
    }
)
_AUTO_TRAITS = frozenset({"Send", "Sized", "Sync", "Unpin"})
_TRUSTED_EXTERNAL_VALUE_TYPES = {
    ("smol_str", "SmolStr"): ("smol_str", frozenset({"0.2"})),
}
_STABLE_CONTAINERS = (
    frozenset().union(*_TRUSTED_TYPE_EXPORTS.values()).difference(_AUTO_TRAITS)
    - {"Cow"}
)
_DIRECT_HAZARDS = {
    "Any": "typed-any",
    "AnyElement": "any-element",
    "Future": "future",
    "TypeId": "type-id",
    "Waker": "waker",
}
_CALLBACK_TRAITS = frozenset({"Fn", "FnMut", "FnOnce"})
_BORROWING_TYPE_PATHS = frozenset(
    {
        ("alloc", "borrow", "Cow"),
        ("std", "borrow", "Cow"),
    }
)


@dataclass(frozen=True)
class DropIndex:
    exact: frozenset[tuple[str, tuple[str, ...]]]
    ambiguous_terminals: frozenset[tuple[str, str]]

    def contains(self, key: RetainedOwnerKey) -> bool:
        crate_root = _crate_source_root(key.path)
        rust_path = _crate_type_path(key.path, key.item)
        return (crate_root, rust_path) in self.exact or (
            crate_root,
            key.item,
        ) in self.ambiguous_terminals


def declared_rust_paths(
    sealed_types: Sequence[SealedType],
    retained_owners: Sequence[RetainedOwner],
    generic_element_state_boundaries: Sequence[GenericElementStateBoundary],
    migrated_element_states: Sequence[MigratedElementState],
) -> Mapping[RetainedOwnerKey, frozenset[tuple[str, ...]]]:
    declared_paths: dict[RetainedOwnerKey, set[tuple[str, ...]]] = {}
    for entry in sealed_types:
        declared_paths.setdefault(
            RetainedOwnerKey(entry.path, entry.item), set()
        ).update(entry.rust_paths)
    for owner in retained_owners:
        declared_paths.setdefault(owner.key, set()).update(owner.rust_paths)
    for state in migrated_element_states:
        declared_paths.setdefault(state.key, set()).update(state.rust_paths)
    for boundary in generic_element_state_boundaries:
        if boundary.allowed_state_key is not None:
            declared_paths.setdefault(boundary.allowed_state_key, set()).update(
                boundary.allowed_state_rust_paths
            )
    return MappingProxyType(
        {key: frozenset(paths) for key, paths in declared_paths.items()}
    )


def _is_trusted_stable_container(type_path: tuple[str, ...]) -> bool:
    if not type_path or type_path[-1] not in _STABLE_CONTAINERS:
        return False
    if len(type_path) == 1:
        return True
    trusted_exports = _TRUSTED_TYPE_EXPORTS.get(type_path[:-1])
    return trusted_exports is not None and type_path[-1] in trusted_exports


def _is_trusted_auto_trait(type_path: tuple[str, ...]) -> bool:
    if not type_path or type_path[-1] not in _AUTO_TRAITS:
        return False
    return len(type_path) == 1 or (
        len(type_path) == 3
        and type_path[0] in {"core", "std"}
        and type_path[1] == "marker"
    )


class RetainedTypeAnalysis:
    """Policy-aware retained-type analysis over a policy-neutral resolver."""

    def __init__(
        self,
        resolver: ReferenceResolver,
        sealed_types: Sequence[SealedType],
        retained_owners: Sequence[RetainedOwner],
        drop_index: DropIndex,
    ) -> None:
        self.resolver = resolver
        self.sealed_keys = frozenset(
            RetainedOwnerKey(entry.path, entry.item) for entry in sealed_types
        )
        self.owner_keys = frozenset(owner.key for owner in retained_owners)
        self.drop_index = drop_index
        self._manifest_cache: dict[Path, dict[str, object] | None] = {}

    @property
    def by_name(self) -> Mapping[str, tuple[TypeDefinition, ...]]:
        return self.resolver.by_name

    def exact(self, key: RetainedOwnerKey) -> tuple[TypeDefinition, ...]:
        return self.resolver.exact(key)

    def has_drop(self, definition: TypeDefinition) -> bool:
        return self.drop_index.contains(definition.key)

    def resolve_lexical_paths(
        self,
        unit: RustUnit,
        type_path: tuple[str, ...],
        scope: tuple[int, ...] = (),
    ):
        return self.resolver.resolve_lexical_paths(unit, type_path, scope)

    def local_relative_type_path(
        self,
        source_path: str,
        type_path: tuple[str, ...],
    ) -> tuple[str, ...] | None:
        return self.resolver.local_relative_type_path(source_path, type_path)

    def matches_rust_path(
        self,
        definition: TypeDefinition,
        source_path: str,
        rust_path: tuple[str, ...],
    ) -> bool:
        return self.resolver.matches_rust_path(definition, source_path, rust_path)

    def _manifest(self, path: Path) -> dict[str, object] | None:
        cached = self._manifest_cache.get(path)
        if cached is not None or path in self._manifest_cache:
            return cached
        try:
            with path.open("rb") as handle:
                parsed = tomllib.load(handle)
        except (FileNotFoundError, IsADirectoryError, NotADirectoryError):
            parsed = None
        self._manifest_cache[path] = parsed
        return parsed

    @staticmethod
    def _registry_dependency_matches(
        dependency: object,
        *,
        package: str,
        versions: frozenset[str],
    ) -> bool:
        if isinstance(dependency, str):
            return dependency in versions
        if not isinstance(dependency, dict):
            return False
        if dependency.get("package", package) != package:
            return False
        if any(key in dependency for key in ("git", "path", "registry")):
            return False
        return dependency.get("version") in versions

    def is_trusted_external_value_type(
        self,
        unit: RustUnit,
        type_path: tuple[str, ...],
    ) -> bool:
        trust = _TRUSTED_EXTERNAL_VALUE_TYPES.get(type_path)
        if trust is None:
            return False
        crate_name, versions = trust
        source_root = self.resolver.root / _crate_source_root(unit.path)
        manifest = self._manifest(source_root.parent / "Cargo.toml")
        if manifest is None:
            return False
        dependencies = manifest.get("dependencies", {})
        if not isinstance(dependencies, dict):
            return False
        dependency = dependencies.get(crate_name)
        if isinstance(dependency, dict) and dependency.get("workspace") is True:
            workspace_manifest = self._manifest(self.resolver.root / "Cargo.toml")
            if workspace_manifest is None:
                return False
            workspace = workspace_manifest.get("workspace", {})
            if not isinstance(workspace, dict):
                return False
            workspace_dependencies = workspace.get("dependencies", {})
            if not isinstance(workspace_dependencies, dict):
                return False
            dependency = workspace_dependencies.get(crate_name)
        return self._registry_dependency_matches(
            dependency,
            package=crate_name,
            versions=versions,
        )


class TypeAnalyzer:
    def __init__(self, analysis: RetainedTypeAnalysis, unit: RustUnit) -> None:
        self.analysis = analysis
        self.unit = unit

    def analyze(
        self,
        tokens: Sequence[Token],
        owner: RustItem,
        *,
        full: bool = True,
    ) -> tuple[str, ...]:
        angle_depth = 0
        for token in tokens:
            if token.text == "<":
                angle_depth += 1
            elif token.text == ">":
                angle_depth -= 1
                if angle_depth < 0:
                    raise RustParseError(
                        f"{self.unit.path}:{token.line}: unmatched '>' in retained field type"
                    )
        if angle_depth:
            line = tokens[0].line if tokens else owner.line
            raise RustParseError(
                f"{self.unit.path}:{line}: unterminated '<' in retained field type"
            )
        root_key = RetainedOwnerKey(self.unit.path, owner.name)
        return tuple(
            sorted(
                self._analyze(
                    tuple(tokens),
                    self.unit,
                    owner.scope,
                    frozenset(owner.generics),
                    (),
                    root_key,
                    full,
                )
            )
        )

    def analyze_item(self, definition: TypeDefinition) -> tuple[str, ...]:
        item = definition.item
        hazards: set[str] = set()
        if item.generics:
            hazards.add("unsealed-generic")
        if self.analysis.has_drop(definition):
            hazards.add("drop-glue")
        stack = (definition.key,)
        if item.kind == "type":
            hazards.update(
                self._analyze(
                    item.alias_tokens,
                    definition.unit,
                    item.scope,
                    frozenset(item.generics),
                    stack,
                    definition.key,
                    True,
                )
            )
        else:
            for field in item.fields:
                hazards.update(
                    self._analyze(
                        field.tokens,
                        definition.unit,
                        item.scope,
                        frozenset(item.generics),
                        stack,
                        definition.key,
                        True,
                    )
                )
        return tuple(sorted(hazards))

    def _analyze(
        self,
        tokens: tuple[Token, ...],
        unit: RustUnit,
        scope: tuple[int, ...],
        generic_names: frozenset[str],
        stack: tuple[RetainedOwnerKey, ...],
        root_key: RetainedOwnerKey,
        full: bool,
    ) -> set[str]:
        hazards: set[str] = set()
        array_length_tokens = _array_length_token_indexes(tokens)
        for index, token in enumerate(tokens):
            if index in array_length_tokens:
                continue
            text = token.text.removeprefix("r#")
            if text == "&":
                hazards.add("borrowed-reference")
            if text == "dyn":
                hazards.add("trait-object")
            if text in _CALLBACK_TRAITS:
                hazards.add("callback")
            if text == "fn":
                hazards.add("function-pointer")
            direct = _DIRECT_HAZARDS.get(text)
            if direct is not None:
                hazards.add(direct)
            if (
                text == "*"
                and index + 1 < len(tokens)
                and tokens[index + 1].text in {"const", "mut"}
            ):
                hazards.add("raw-pointer")

        unknown_type = False
        for index, token in enumerate(tokens):
            if index in array_length_tokens:
                continue
            if _IDENTIFIER_RE.fullmatch(token.text) is None:
                continue
            source_name = token.text.removeprefix("r#")
            if index + 1 < len(tokens) and tokens[index + 1].text == "::":
                continue
            if source_name in generic_names:
                hazards.add("unsealed-generic")
                continue
            if source_name in _PRIMITIVES:
                continue
            if source_name in _TYPE_SYNTAX_WORDS:
                continue

            source_path = _qualified_type_path(tokens, index)
            resolution = self.analysis.resolve_lexical_paths(unit, source_path, scope)
            if resolution.unresolved or len(resolution.paths) != 1:
                hazards.add("ambiguous-import")
                continue
            qualified_path = next(iter(resolution.paths))
            name = qualified_path[-1]
            if qualified_path in _BORROWING_TYPE_PATHS:
                hazards.add("borrowed-reference")
            candidates = self.analysis.by_name.get(name, ())
            sealed_candidates = tuple(
                definition
                for definition in candidates
                if definition.key in self.analysis.sealed_keys
            )
            if len(qualified_path) > 1:
                canonical_path = _canonical_local_type_path(unit.path, qualified_path)
                match_paths = {qualified_path}
                if canonical_path is not None:
                    match_paths.add(canonical_path)
                else:
                    local_relative_path = self.analysis.local_relative_type_path(
                        unit.path,
                        qualified_path,
                    )
                    if local_relative_path is not None:
                        match_paths.add(local_relative_path)
                path_candidates = tuple(
                    definition
                    for definition in candidates
                    if any(
                        self.analysis.matches_rust_path(
                            definition,
                            unit.path,
                            match_path,
                        )
                        for match_path in match_paths
                    )
                )
                if sealed_candidates and len(path_candidates) != 1:
                    hazards.add("unbound-sealed-type")
                    continue
                candidates = path_candidates
            elif sealed_candidates:
                local_candidates = tuple(
                    definition
                    for definition in sealed_candidates
                    if definition.unit.path == unit.path
                )
                if len(local_candidates) != 1:
                    hazards.add("unbound-sealed-type")
                    continue
                candidates = local_candidates

            if _is_trusted_auto_trait(qualified_path) and not candidates:
                continue
            if len(candidates) > 1:
                hazards.add("ambiguous-type")
                continue
            if not candidates:
                if _is_trusted_stable_container(
                    qualified_path,
                ) or self.analysis.is_trusted_external_value_type(
                    unit,
                    qualified_path,
                ):
                    continue
                unknown_type = True
                continue

            definition = candidates[0]
            item = definition.item
            if self.analysis.has_drop(definition):
                hazards.add("drop-glue")
            if definition.key in stack:
                continue
            if (
                definition.key in self.analysis.owner_keys
                and definition.key != root_key
            ):
                continue

            arguments = _generic_arguments(tokens, index)
            substitutions = {
                parameter: arguments[position]
                for position, parameter in enumerate(item.generics)
                if position < len(arguments)
            }
            missing = set(item.generics).difference(substitutions)
            if missing:
                hazards.add("unsealed-generic")
            next_stack = (*stack, definition.key)
            nested_full = (
                True if definition.key in self.analysis.sealed_keys else full
            )
            if item.kind == "type":
                expanded = _substitute(item.alias_tokens, substitutions)
                hazards.update(
                    self._analyze(
                        expanded,
                        definition.unit,
                        item.scope,
                        frozenset(missing),
                        next_stack,
                        root_key,
                        nested_full,
                    )
                )
            else:
                for field in item.fields:
                    expanded = _substitute(field.tokens, substitutions)
                    hazards.update(
                        self._analyze(
                            expanded,
                            definition.unit,
                            item.scope,
                            frozenset(missing),
                            next_stack,
                            root_key,
                            nested_full,
                        )
                    )

        if full and unknown_type and not hazards:
            hazards.add("unknown-type")
        return hazards
