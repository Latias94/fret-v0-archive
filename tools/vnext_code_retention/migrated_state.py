"""One-way migrated element-state enforcement."""

from __future__ import annotations

from typing import Sequence

from vnext_code_retention.contracts import (
    MigratedElementStatePolicy,
    PolicyError,
    RetainedOwnerKey,
    Violation,
)
from vnext_code_retention.reference_resolver import TypeDefinition, TypeGraph
from vnext_code_retention.reference_scan import (
    TrackedDefinitionIndex,
    _call_end,
    _call_mentions_definition,
    _is_type_id_of_callee,
    _reference_inventory_sha256,
    _token_mentions_definition,
)
from vnext_code_retention.rust_syntax import IndexedRustSource, _IDENTIFIER_RE
from vnext_code_retention.source_index import (
    ProductionRustIndex,
    SourceIndexError,
)


def _production_records(
    source_index: ProductionRustIndex[IndexedRustSource],
    roots: Sequence[str],
) -> tuple[IndexedRustSource, ...]:
    try:
        return source_index.files_for_roots(roots)
    except SourceIndexError as error:
        raise PolicyError(str(error)) from error


def _migrated_element_state_definitions(
    graph: TypeGraph,
    policy: MigratedElementStatePolicy,
) -> tuple[dict[RetainedOwnerKey, TypeDefinition], tuple[Violation, ...]]:
    definitions: dict[RetainedOwnerKey, TypeDefinition] = {}
    violations: list[Violation] = []
    for state in policy.states:
        exact = graph.exact(state.key)
        if len(exact) != 1:
            violations.append(
                Violation(
                    "stale-migrated-element-state",
                    "migrated element state must resolve to exactly one exact item: "
                    f"{state.label}",
                    state.key.path,
                    exact[0].item.line if exact else None,
                )
            )
            continue
        definitions[state.key] = exact[0]
    return definitions, tuple(violations)


def migrated_element_state_violations(
    source_index: ProductionRustIndex[IndexedRustSource],
    policy: MigratedElementStatePolicy,
    graph: TypeGraph,
    accessors: TrackedDefinitionIndex,
) -> tuple[tuple[Violation, ...], int, dict[RetainedOwnerKey, str]]:
    records = _production_records(source_index, policy.production_rust_roots)
    definitions, definition_violations = _migrated_element_state_definitions(
        graph,
        policy,
    )
    violations = list(definition_violations)
    reference_entries: dict[RetainedOwnerKey, list[str]] = {
        state.key: [] for state in policy.states
    }
    for record in records:
        relative = record.path
        unit = record.unit
        tokens = unit.tokens
        scopes = unit.scopes
        delimiter_pairs = unit.delimiter_pairs
        reference_cache: dict[
            tuple[RetainedOwnerKey, tuple[int, ...], tuple[str, ...]], bool
        ] = {}

        for state in policy.states:
            definition = definitions.get(state.key)
            if definition is None:
                continue
            for items in unit.items.values():
                for item in items:
                    if item.kind != "type" or not _call_mentions_definition(
                        item.alias_tokens,
                        0,
                        len(item.alias_tokens),
                        unit,
                        graph,
                        definition,
                        reference_cache,
                        item.scope,
                    ):
                        continue
                    violations.append(
                        Violation(
                            "migrated-element-state-type-alias",
                            f"migrated element state {state.label} must not be hidden "
                            f"behind type alias {item.name!r}",
                            relative,
                            item.line,
                        )
                    )
            for index, token in enumerate(tokens):
                identifier = token.text.removeprefix("r#")
                is_identifier = _IDENTIFIER_RE.fullmatch(token.text) is not None
                if not is_identifier:
                    continue

                if _token_mentions_definition(
                    tokens,
                    index,
                    unit,
                    graph,
                    definition,
                    reference_cache,
                    scopes[index],
                ):
                    # Count resolved references per source file without hashing nearby tokens.
                    # This catches remote type-inference changes while ordinary edits around an
                    # unchanged reference do not churn the migration policy.
                    reference_entries[state.key].append(f"{relative}\0{state.label}")

                call_end = _call_end(
                    tokens,
                    index,
                    delimiter_pairs,
                    path=relative,
                )
                if call_end is not None and accessors.reference_matches(
                    tokens,
                    index,
                    unit,
                    graph,
                    scopes[index],
                ):
                    if _call_mentions_definition(
                        tokens,
                        index + 1,
                        call_end + 1,
                        unit,
                        graph,
                        definition,
                        reference_cache,
                        scopes[index],
                        scopes,
                    ):
                        violations.append(
                            Violation(
                                "migrated-element-state-legacy-access",
                                f"migrated element state {state.label} must not "
                                f"use legacy generic access {identifier!r}",
                                relative,
                                token.line,
                            )
                        )

                if _is_type_id_of_callee(
                    tokens,
                    index,
                    unit,
                    graph,
                    scopes[index],
                ):
                    call_end = _call_end(
                        tokens,
                        index,
                        delimiter_pairs,
                        path=relative,
                    )
                    if call_end is not None and _call_mentions_definition(
                        tokens,
                        index + 1,
                        call_end + 1,
                        unit,
                        graph,
                        definition,
                        reference_cache,
                        scopes[index],
                        scopes,
                    ):
                        violations.append(
                            Violation(
                                "migrated-element-state-type-id",
                                f"migrated element state {state.label} must not "
                                "re-enter TypeId::of dispatch",
                                relative,
                                token.line,
                            )
                        )

    reference_inventories = {
        state.key: _reference_inventory_sha256(reference_entries[state.key])
        for state in policy.states
    }
    for state in policy.states:
        definition = definitions.get(state.key)
        if definition is None:
            continue
        observed = reference_inventories[state.key]
        if observed == state.reference_inventory_sha256:
            continue
        violations.append(
            Violation(
                "migrated-element-state-reference-inventory-drift",
                f"migrated element state {state.label} reference inventory drifted: "
                f"expected {state.reference_inventory_sha256}, observed {observed}",
                state.key.path,
                definition.item.line,
            )
        )

    return tuple(violations), len(records), reference_inventories
