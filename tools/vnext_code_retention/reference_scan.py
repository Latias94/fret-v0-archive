"""Definition-bound Rust reference scanning and stable inventory helpers."""

from __future__ import annotations

import hashlib
from dataclasses import dataclass
from types import MappingProxyType
from typing import Mapping, Sequence

from vnext_code_retention.contracts import (
    PolicyError,
    RetainedOwnerKey,
    TrackedRustDefinition,
    Violation,
)
from vnext_code_retention.reference_resolver import (
    ReferenceResolver,
    RustPathIdentity,
    TypeDefinition,
    _crate_package_root,
    _qualified_type_path,
    _scope_module_path,
)
from vnext_code_retention.rust_syntax import (
    IndexedRustSource,
    RustFunction,
    RustUnit,
    RustValueBinding,
    Token,
    _IDENTIFIER_RE,
    _angle_end,
    _simple_impl_owner_path,
)
from vnext_code_retention.source_index import ProductionRustIndex, SourceIndexError


@dataclass(frozen=True, slots=True)
class ResolvedTrackedDefinition:
    contract: TrackedRustDefinition
    function: RustFunction
    identity: RustPathIdentity


@dataclass(frozen=True, slots=True)
class FunctionIdentity:
    identities: frozenset[RustPathIdentity]
    unresolved: bool
    function: RustFunction


ValueBindingKey = tuple[str, int]


def _fully_classified_function_names(
    all_functions_by_name: Mapping[str, Sequence[FunctionIdentity]],
    tracked_identities: frozenset[RustPathIdentity],
    *,
    methods_only: bool,
) -> frozenset[str]:
    classified: set[str] = set()
    for name, entries in all_functions_by_name.items():
        considered = tuple(
            entry
            for entry in entries
            if not methods_only or entry.function.is_method
        )
        if considered and all(
            not entry.unresolved
            and len(entry.identities) == 1
            and not tracked_identities.isdisjoint(entry.identities)
            for entry in considered
        ):
            classified.add(name)
    return frozenset(classified)


def _explicit_ufcs_owner_path(
    tokens: Sequence[Token],
    method_index: int,
) -> tuple[str, ...] | None:
    if (
        method_index < 3
        or tokens[method_index - 1].text != "::"
        or tokens[method_index - 2].text != ">"
    ):
        return None
    depth = 0
    opening = None
    for index in range(method_index - 2, -1, -1):
        if tokens[index].text == ">":
            depth += 1
        elif tokens[index].text == "<":
            depth -= 1
            if depth == 0:
                opening = index
                break
    if opening is None:
        return None

    owner_end = method_index - 2
    nested_depth = 0
    for index in range(opening + 1, owner_end):
        if tokens[index].text == "<":
            nested_depth += 1
        elif tokens[index].text == ">" and nested_depth:
            nested_depth -= 1
        elif tokens[index].text == "as" and nested_depth == 0:
            owner_end = index
            break
    return _simple_impl_owner_path(tokens[opening + 1 : owner_end])


def _resolved_function_identities(
    tokens: Sequence[Token],
    index: int,
    unit: RustUnit,
    resolver: ReferenceResolver,
    scope: tuple[int, ...],
) -> tuple[frozenset[RustPathIdentity], bool, tuple[str, ...]]:
    identifier = tokens[index].text.removeprefix("r#")
    owner_path = _explicit_ufcs_owner_path(tokens, index)
    if owner_path is not None:
        owner_identities, unresolved = (
            resolver.resolve_nominal_type_definition_identities(
                unit,
                owner_path,
                scope,
            )
        )
        return (
            frozenset(
                RustPathIdentity(
                    owner.package_root,
                    (*owner.path, identifier),
                )
                for owner in owner_identities
            ),
            unresolved,
            (identifier,),
        )

    reference_path = _qualified_type_path(tokens, index)
    resolved_paths, unresolved = resolver.resolve_function_reference_paths(
        unit,
        reference_path,
        scope,
    )
    return (
        resolver.reference_path_identities(unit, resolved_paths),
        unresolved,
        reference_path,
    )


def _visible_value_binding(
    bindings: Mapping[str, Mapping[str, tuple[RustValueBinding, ...]]],
    unit: RustUnit,
    name: str,
    index: int,
    scope: tuple[int, ...],
) -> RustValueBinding | None:
    candidates = (
        binding
        for binding in bindings.get(unit.path, {}).get(name, ())
        if binding.visible_from_index <= index
        and scope[: len(binding.scope)] == binding.scope
    )
    return max(
        candidates,
        key=lambda binding: (len(binding.scope), binding.visible_from_index),
        default=None,
    )


def _function_identity(
    unit: RustUnit,
    function: RustFunction,
    resolver: ReferenceResolver,
) -> FunctionIdentity:
    if not function.is_method:
        module_path = _scope_module_path(unit, function.scope)
        identities = (
            frozenset(
                {
                    RustPathIdentity(
                        _crate_package_root(unit.path),
                        (*module_path, function.name),
                    )
                }
            )
            if module_path is not None
            else frozenset()
        )
        return FunctionIdentity(identities, not identities, function)
    if function.impl_owner_path is None:
        return FunctionIdentity(frozenset(), True, function)
    owner_identities, unresolved = (
        resolver.resolve_nominal_type_definition_identities(
            unit,
            function.impl_owner_path,
            function.scope,
        )
    )
    return FunctionIdentity(
        frozenset(
            RustPathIdentity(
                identity.package_root,
                (*identity.path, function.name),
            )
            for identity in owner_identities
        ),
        unresolved,
        function,
    )


class TrackedDefinitionIndex:
    """Exact function definitions plus conservative method-reference classification."""

    def __init__(
        self,
        definitions: Sequence[ResolvedTrackedDefinition],
        all_functions_by_name: Mapping[
            str,
            tuple[FunctionIdentity, ...],
        ],
        candidate_names: Sequence[str],
        value_bindings: Mapping[
            str,
            Mapping[str, tuple[RustValueBinding, ...]],
        ],
        tracked_value_bindings: frozenset[ValueBindingKey],
    ) -> None:
        self.definitions = tuple(definitions)
        self._candidate_names = frozenset(candidate_names)
        self._identities = frozenset(
            definition.identity for definition in definitions
        )
        self._value_bindings = value_bindings
        self._tracked_value_bindings = tracked_value_bindings
        self._value_binding_declarations = frozenset(
            (path, binding.name_index)
            for path, by_name in value_bindings.items()
            for bindings in by_name.values()
            for binding in bindings
        )
        tracked_identities = self._identities
        self._fully_classified_names = _fully_classified_function_names(
            all_functions_by_name,
            tracked_identities,
            methods_only=False,
        )
        self._fully_classified_method_names = _fully_classified_function_names(
            all_functions_by_name,
            tracked_identities,
            methods_only=True,
        )

    @classmethod
    def build(
        cls,
        source_index: ProductionRustIndex[IndexedRustSource],
        contracts: Sequence[TrackedRustDefinition],
        resolver: ReferenceResolver,
        *,
        stale_rule: str,
        subject: str,
    ) -> tuple[TrackedDefinitionIndex, tuple[Violation, ...]]:
        all_functions: dict[str, list[FunctionIdentity]] = {}
        use_bindings: list[tuple[str, tuple[tuple[str, ...], ...]]] = []
        value_bindings: dict[
            str,
            dict[str, list[RustValueBinding]],
        ] = {}
        for record in source_index.records:
            for name, functions in record.unit.functions.items():
                for function in functions:
                    all_functions.setdefault(name, []).append(
                        _function_identity(record.unit, function, resolver)
                    )
            for bindings in record.unit.use_bindings_by_scope.values():
                use_bindings.extend(bindings.items())
            for binding in record.unit.value_bindings:
                value_bindings.setdefault(record.path, {}).setdefault(
                    binding.name,
                    [],
                ).append(binding)

        definitions: list[ResolvedTrackedDefinition] = []
        violations: list[Violation] = []
        for contract in contracts:
            try:
                record = source_index.file(contract.key.path)
            except SourceIndexError as error:
                violations.append(
                    Violation(
                        stale_rule,
                        f"{subject} definition cannot be loaded: {contract.label}: {error}",
                        contract.key.path,
                    )
                )
                continue
            definition_path = contract.rust_paths[0]
            definition_identity = RustPathIdentity(
                _crate_package_root(contract.key.path),
                definition_path,
            )
            matching_functions = tuple(
                identity
                for function in record.unit.functions.get(contract.key.item, ())
                if not (identity := _function_identity(record.unit, function, resolver)).unresolved
                and identity.identities == frozenset({definition_identity})
            )
            if len(matching_functions) != 1:
                violations.append(
                    Violation(
                        stale_rule,
                        f"{subject} must resolve its canonical Rust path to exactly one "
                        f"function definition: {contract.label}",
                        contract.key.path,
                        (
                            matching_functions[0].function.line
                            if matching_functions
                            else None
                        ),
                    )
                )
                continue
            definitions.append(
                ResolvedTrackedDefinition(
                    contract,
                    matching_functions[0].function,
                    definition_identity,
                )
            )

        immutable_value_bindings = MappingProxyType(
            {
                path: MappingProxyType(
                    {
                        name: tuple(entries)
                        for name, entries in by_name.items()
                    }
                )
                for path, by_name in value_bindings.items()
            }
        )
        immutable_functions = MappingProxyType(
            {name: tuple(entries) for name, entries in all_functions.items()}
        )
        tracked_identities = frozenset(
            definition.identity for definition in definitions
        )
        candidate_names = {contract.key.item for contract in contracts}
        changed = True
        while changed:
            changed = False
            for alias, targets in use_bindings:
                if alias in candidate_names or not any(
                    target and target[-1] in candidate_names for target in targets
                ):
                    continue
                candidate_names.add(alias)
                changed = True

        tracked_value_bindings: set[ValueBindingKey] = set()
        reverse_dependencies: dict[ValueBindingKey, set[ValueBindingKey]] = {}
        bindings_by_key: dict[ValueBindingKey, RustValueBinding] = {}
        for record in source_index.records:
            unit = record.unit
            for binding in unit.value_bindings:
                key = (record.path, binding.name_index)
                bindings_by_key[key] = binding
                if binding.initializer_start is None or binding.initializer_end is None:
                    continue
                for index in range(
                    binding.initializer_start,
                    binding.initializer_end,
                ):
                    token = unit.tokens[index]
                    if _IDENTIFIER_RE.fullmatch(token.text) is None:
                        continue
                    identifier = token.text.removeprefix("r#")
                    visible_binding = _visible_value_binding(
                        immutable_value_bindings,
                        unit,
                        identifier,
                        index,
                        unit.scopes[index],
                    )
                    if visible_binding is None and identifier not in candidate_names:
                        continue
                    if (
                        _call_end(
                            unit.tokens,
                            index,
                            unit.delimiter_pairs,
                            path=unit.path,
                        )
                        is not None
                    ):
                        continue
                    if visible_binding is not None:
                        dependency = (record.path, visible_binding.name_index)
                        if dependency != key:
                            reverse_dependencies.setdefault(dependency, set()).add(key)
                        continue
                    identities, _, _ = _resolved_function_identities(
                        unit.tokens,
                        index,
                        unit,
                        resolver,
                        unit.scopes[index],
                    )
                    if not tracked_identities.isdisjoint(identities):
                        tracked_value_bindings.add(key)
                        break

        pending = list(tracked_value_bindings)
        while pending:
            dependency = pending.pop()
            for dependent in reverse_dependencies.get(dependency, ()):
                if dependent in tracked_value_bindings:
                    continue
                tracked_value_bindings.add(dependent)
                pending.append(dependent)
        candidate_names.update(
            bindings_by_key[key].name for key in tracked_value_bindings
        )

        return (
            cls(
                definitions,
                immutable_functions,
                tuple(sorted(candidate_names)),
                immutable_value_bindings,
                frozenset(tracked_value_bindings),
            ),
            tuple(violations),
        )

    def reference_matches(
        self,
        tokens: Sequence[Token],
        index: int,
        unit: RustUnit,
        resolver: ReferenceResolver,
        scope: tuple[int, ...],
    ) -> bool:
        if _IDENTIFIER_RE.fullmatch(tokens[index].text) is None:
            return False
        identifier = tokens[index].text.removeprefix("r#")
        if identifier not in self._candidate_names:
            return False
        if (unit.path, index) in self._value_binding_declarations:
            return False
        value_binding = _visible_value_binding(
            self._value_bindings,
            unit,
            identifier,
            index,
            scope,
        )
        if value_binding is not None:
            return (
                unit.path,
                value_binding.name_index,
            ) in self._tracked_value_bindings
        resolved_identities, _, reference_path = _resolved_function_identities(
            tokens,
            index,
            unit,
            resolver,
            scope,
        )
        if not self._identities.isdisjoint(resolved_identities):
            return True

        is_member_reference = index > 0 and tokens[index - 1].text in {".", "::"}
        if is_member_reference:
            return identifier in self._fully_classified_method_names
        return (
            len(reference_path) == 1
            and identifier in self._fully_classified_names
        )


def tracked_reference_inventory(
    source_index: ProductionRustIndex[IndexedRustSource],
    production_rust_roots: Sequence[str],
    resolver: ReferenceResolver,
    definitions: TrackedDefinitionIndex,
) -> tuple[str, int]:
    try:
        records = source_index.files_for_roots(production_rust_roots)
    except SourceIndexError as error:
        raise PolicyError(str(error)) from error
    entries: list[str] = []
    for record in records:
        unit = record.unit
        for index, token in enumerate(unit.tokens):
            if definitions.reference_matches(
                unit.tokens,
                index,
                unit,
                resolver,
                unit.scopes[index],
            ):
                entries.append(
                    _reference_inventory_entry(record.path, unit.tokens, index)
                )
    return _reference_inventory_sha256(entries), len(records)


def _call_end(
    tokens: Sequence[Token],
    callee_index: int,
    delimiter_pairs: dict[int, int],
    *,
    path: str,
) -> int | None:
    path_start = callee_index
    while (
        path_start >= 2
        and tokens[path_start - 1].text == "::"
        and _IDENTIFIER_RE.fullmatch(tokens[path_start - 2].text) is not None
    ):
        path_start -= 2
    cursor = callee_index + 1
    if (
        cursor + 1 < len(tokens)
        and tokens[cursor].text == "::"
        and tokens[cursor + 1].text == "<"
    ):
        cursor = _angle_end(tokens, cursor + 1, path=path) + 1
    while (
        path_start > 0
        and cursor < len(tokens)
        and tokens[path_start - 1].text == "("
        and tokens[cursor].text == ")"
        and delimiter_pairs.get(path_start - 1) == cursor
    ):
        path_start -= 1
        cursor += 1
    if cursor >= len(tokens) or tokens[cursor].text != "(":
        return None
    return delimiter_pairs[cursor]


def _call_mentions_definition(
    tokens: Sequence[Token],
    start: int,
    end: int,
    unit: RustUnit,
    resolver: ReferenceResolver,
    definition: TypeDefinition,
    cache: dict[
        tuple[RetainedOwnerKey, tuple[int, ...], tuple[str, ...]], bool
    ],
    scope: tuple[int, ...],
    token_scopes: Sequence[tuple[int, ...]] | None = None,
) -> bool:
    for index in range(start, end):
        if _IDENTIFIER_RE.fullmatch(tokens[index].text) is None:
            continue
        reference_scope = token_scopes[index] if token_scopes is not None else scope
        type_path = _qualified_type_path(tokens, index)
        cache_key = (definition.key, reference_scope, type_path)
        matches = cache.get(cache_key)
        if matches is None:
            matches = resolver.reference_matches(
                definition,
                unit,
                type_path,
                reference_scope,
            )
            cache[cache_key] = matches
        if matches:
            return True
    return False


def _token_mentions_definition(
    tokens: Sequence[Token],
    index: int,
    unit: RustUnit,
    resolver: ReferenceResolver,
    definition: TypeDefinition,
    cache: dict[
        tuple[RetainedOwnerKey, tuple[int, ...], tuple[str, ...]], bool
    ],
    scope: tuple[int, ...],
) -> bool:
    token = tokens[index]
    if _IDENTIFIER_RE.fullmatch(token.text) is None:
        return False
    identifier = token.text.removeprefix("r#")
    # Alias declarations inventory the canonical item at their introduction point. Calls through
    # the alias remain covered by the call-site resolver.
    if identifier != definition.key.item:
        return False
    return _call_mentions_definition(
        tokens,
        index,
        index + 1,
        unit,
        resolver,
        definition,
        cache,
        scope,
    )


def _reference_inventory_entry(
    path: str,
    tokens: Sequence[Token],
    index: int,
) -> str:
    start = max(0, index - 12)
    end = min(len(tokens), index + 13)
    context = " ".join(token.text for token in tokens[start:end])
    return f"{path}\0{context}"


def _reference_inventory_sha256(entries: Sequence[str]) -> str:
    payload = "\n".join(sorted(entries))
    return hashlib.sha256(payload.encode("utf-8")).hexdigest()


def _is_type_id_reference(
    tokens: Sequence[Token],
    index: int,
    unit: RustUnit,
    resolver: ReferenceResolver,
    scope: tuple[int, ...],
) -> bool:
    reference_path = _qualified_type_path(tokens, index)
    resolved_paths, _ = resolver.resolve_reference_paths(unit, reference_path, scope)
    return bool(
        resolved_paths
        & {
            ("core", "any", "TypeId"),
            ("std", "any", "TypeId"),
        }
    )


def _is_type_id_of_callee(
    tokens: Sequence[Token],
    index: int,
    unit: RustUnit,
    resolver: ReferenceResolver,
    scope: tuple[int, ...],
) -> bool:
    if (
        tokens[index].text.removeprefix("r#") != "of"
        or index < 2
        or tokens[index - 1].text != "::"
    ):
        return False

    receiver_index = index - 2
    if tokens[receiver_index].text == ">":
        depth = 1
        cursor = receiver_index - 1
        while cursor >= 0 and depth:
            if tokens[cursor].text == ">":
                depth += 1
            elif tokens[cursor].text == "<":
                depth -= 1
            cursor -= 1
        if depth or receiver_index == 0:
            return False
        receiver_index -= 1

    return (
        _IDENTIFIER_RE.fullmatch(tokens[receiver_index].text) is not None
        and _is_type_id_reference(tokens, receiver_index, unit, resolver, scope)
    )
