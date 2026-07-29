#!/usr/bin/env python3
"""Enforce code-free retention and one-way element-state migrations in Rust source."""

from __future__ import annotations

import argparse
import re
import sys
import tomllib
from collections import Counter
from pathlib import Path
from typing import Iterable, Sequence

from vnext_code_retention.source_index import (
    ProductionRustIndex,
    SourceIndexError,
)
from vnext_code_retention.contracts import (
    CheckResult,
    Debt,
    DefinitionReferenceInventoryPolicy,
    Finding,
    ForbiddenTokenSequence,
    FrameLocalAllowance,
    GenericElementStateAccessPolicy,
    GenericElementStateBoundary,
    MigratedElementState,
    MigratedElementStatePolicy,
    Policy,
    PolicyError,
    RemovedSymbolPolicy,
    RetainedOwner,
    RetainedOwnerKey,
    SealedType,
    Selector,
    TrackedRustDefinition,
    Violation,
)
from vnext_code_retention.migrated_state import (
    migrated_element_state_violations as _migrated_element_state_violations,
)
from vnext_code_retention.reference_resolver import (
    ReferenceResolver,
    TypeDefinition,
    TypeGraph,
    _canonical_local_type_path,
    _crate_source_root,
    _crate_type_path,
)
from vnext_code_retention.reference_scan import (
    TrackedDefinitionIndex,
    _call_end,
    _call_mentions_definition,
    tracked_reference_inventory,
)
from vnext_code_retention.retained_type_analysis import (
    DropIndex,
    RetainedTypeAnalysis,
    TypeAnalyzer,
    declared_rust_paths as _declared_rust_paths,
)
from vnext_code_retention.rust_syntax import (
    Field,
    IndexedRustSource,
    RustItem,
    RustParseError,
    RustUnit,
    _FIELD_RE,
    _IDENTIFIER_RE,
    _tokens,
    _trait_impl_targets,
    canonical_type_signature,
    lex_rust,
    parse_rust,
    retained_owner_inventory_sha256,
)
from vnext_mechanism_baseline.manifest_contract import (
    canonical_repo_relative_posix_path,
    resolve_repo_relative_path,
)


ROOT = Path(__file__).resolve().parent.parent
DEFAULT_POLICY = "tools/vnext/code_retention_zones.toml"

_SHA256_RE = re.compile(r"[0-9a-f]{64}\Z")


def _exact_repo_path(value: object, *, field: str) -> str:
    canonical = canonical_repo_relative_posix_path(value)
    if canonical is None:
        raise PolicyError(f"{field} must be a canonical path inside --root: {value!r}")
    if any(char in canonical for char in "*?[]{}"):
        raise PolicyError(f"{field} must not contain glob, regex, or platform escape syntax")
    return canonical


def _required_string(entry: dict[str, object], key: str, *, context: str) -> str:
    value = entry.get(key)
    if not isinstance(value, str) or not value.strip():
        raise PolicyError(f"{context}.{key} must be a non-empty string")
    return value


def _reject_removed_field(
    entry: dict[str, object],
    field: str,
    *,
    context: str,
    replacement: str,
) -> None:
    if field in entry:
        raise PolicyError(
            f"{context}.{field} was removed; declare {replacement} with exact Rust definitions"
        )


def _selector(entry: dict[str, object], *, context: str) -> Selector:
    path = _exact_repo_path(entry.get("path"), field=f"{context}.path")
    item = _required_string(entry, "item", context=context)
    field = _required_string(entry, "field", context=context)
    if _IDENTIFIER_RE.fullmatch(item) is None:
        raise PolicyError(f"{context}.item must be one exact Rust item name")
    if _FIELD_RE.fullmatch(field) is None:
        raise PolicyError(f"{context}.field must be one exact Rust field selector")
    return Selector(path, item.removeprefix("r#"), field.replace("r#", ""))


def _table_list(data: dict[str, object], key: str) -> list[dict[str, object]]:
    value = data.get(key, [])
    if not isinstance(value, list) or not all(isinstance(entry, dict) for entry in value):
        raise PolicyError(f"{key} must be an array of TOML tables")
    return value  # type: ignore[return-value]


def _hazards(entry: dict[str, object], *, context: str) -> tuple[str, ...]:
    value = entry.get("hazards")
    if not isinstance(value, list) or not value or not all(isinstance(item, str) for item in value):
        raise PolicyError(f"{context}.hazards must be a non-empty string array")
    normalized = tuple(sorted(set(value)))
    if len(normalized) != len(value):
        raise PolicyError(f"{context}.hazards must not contain duplicates")
    return normalized


def _string_array(entry: dict[str, object], key: str, *, context: str) -> tuple[str, ...]:
    value = entry.get(key)
    if not isinstance(value, list) or not all(isinstance(item, str) and item for item in value):
        raise PolicyError(f"{context}.{key} must be a non-empty string array")
    if not value:
        raise PolicyError(f"{context}.{key} must be a non-empty string array")
    if len(set(value)) != len(value):
        raise PolicyError(f"{context}.{key} must not contain duplicates")
    return tuple(value)


def _field_name_array(entry: dict[str, object], key: str, *, context: str) -> tuple[str, ...]:
    value = entry.get(key)
    if not isinstance(value, list) or not all(isinstance(item, str) for item in value):
        raise PolicyError(f"{context}.{key} must be an explicit string array")
    if len(set(value)) != len(value):
        raise PolicyError(f"{context}.{key} must not contain duplicates")
    for field in value:
        if _FIELD_RE.fullmatch(field) is None:
            raise PolicyError(f"{context}.{key} must contain exact Rust field names")
    return tuple(value)


def _rust_path_array(
    entry: dict[str, object],
    key: str,
    *,
    item: str,
    context: str,
) -> tuple[tuple[str, ...], ...]:
    value = entry.get(key, [])
    if not isinstance(value, list) or not all(isinstance(path, str) for path in value):
        raise PolicyError(f"{context}.{key} must be an explicit string array")

    paths: list[tuple[str, ...]] = []
    for path in value:
        parts = tuple(part.removeprefix("r#") for part in path.split("::"))
        if (
            len(parts) < 2
            or any(_IDENTIFIER_RE.fullmatch(part) is None for part in parts)
            or parts[0] in {"self", "super", "Self"}
            or parts[-1] != item
        ):
            raise PolicyError(
                f"{context}.{key} must contain canonical qualified Rust paths ending in {item!r}"
            )
        paths.append(parts)
    if len(set(paths)) != len(paths):
        raise PolicyError(f"{context}.{key} must not contain duplicates")
    return tuple(paths)


def _tracked_rust_definitions(
    data: dict[str, object],
    table: str,
) -> tuple[TrackedRustDefinition, ...]:
    definitions: list[TrackedRustDefinition] = []
    for index, entry in enumerate(_table_list(data, table)):
        context = f"{table}[{index}]"
        source_path = _exact_repo_path(entry.get("path"), field=f"{context}.path")
        item = _required_string(entry, "item", context=context)
        if item.startswith("r#") or _IDENTIFIER_RE.fullmatch(item) is None:
            raise PolicyError(f"{context}.item must be one canonical exact Rust function name")
        rust_paths = _rust_path_array(
            entry,
            "rust_paths",
            item=item,
            context=context,
        )
        if len(rust_paths) != 1:
            raise PolicyError(
                f"{context}.rust_paths must bind exactly one canonical definition path"
            )
        if rust_paths[0][0] != "crate":
            raise PolicyError(
                f"{context}.rust_paths must bind a local crate:: definition path"
            )
        definitions.append(
            TrackedRustDefinition(
                RetainedOwnerKey(source_path, item),
                rust_paths,
            )
        )
    if not definitions:
        raise PolicyError(f"{table} must declare at least one exact definition")
    duplicates = sorted(
        key
        for key, count in Counter(definition.key for definition in definitions).items()
        if count > 1
    )
    if duplicates:
        raise PolicyError(
            f"{table} exact definitions must not contain duplicates: "
            + ", ".join(key.label for key in duplicates)
        )
    return tuple(definitions)


def load_policy(path: Path) -> Policy:
    with path.open("rb") as handle:
        data = tomllib.load(handle)
    if data.get("schema_version") != 1:
        raise PolicyError("schema_version must be exactly 1")

    retained = tuple(
        _selector(entry, context=f"retained_zone[{index}]")
        for index, entry in enumerate(_table_list(data, "retained_zone"))
    )
    debts: list[Debt] = []
    for index, entry in enumerate(_table_list(data, "temporary_debt")):
        context = f"temporary_debt[{index}]"
        debts.append(
            Debt(
                selector=_selector(entry, context=context),
                type_signature=_required_string(entry, "type_signature", context=context),
                hazards=_hazards(entry, context=context),
                reason=_required_string(entry, "reason", context=context),
            )
        )

    allowances: list[FrameLocalAllowance] = []
    for index, entry in enumerate(_table_list(data, "frame_local_allowance")):
        context = f"frame_local_allowance[{index}]"
        category = _required_string(entry, "category", context=context)
        if category != "panic_payload":
            raise PolicyError(
                f"{context}.category must be 'panic_payload'; "
                "broad frame-local exemptions are forbidden"
            )
        allowances.append(
            FrameLocalAllowance(
                selector=_selector(entry, context=context),
                category=category,
                type_signature=_required_string(entry, "type_signature", context=context),
                hazards=_hazards(entry, context=context),
                reason=_required_string(entry, "reason", context=context),
            )
        )

    sealed: list[SealedType] = []
    for index, entry in enumerate(_table_list(data, "sealed_type")):
        context = f"sealed_type[{index}]"
        source_path = _exact_repo_path(entry.get("path"), field=f"{context}.path")
        item = _required_string(entry, "item", context=context)
        if _IDENTIFIER_RE.fullmatch(item) is None:
            raise PolicyError(f"{context}.item must be one exact Rust item name")
        canonical_item = item.removeprefix("r#")
        sealed.append(
            SealedType(
                source_path,
                canonical_item,
                _rust_path_array(
                    entry,
                    "rust_paths",
                    item=canonical_item,
                    context=context,
                ),
            )
        )

    owner_entries = _table_list(data, "retained_owner")
    if not owner_entries:
        raise PolicyError("at least one exact retained_owner table is required")
    owners: list[RetainedOwner] = []
    for index, entry in enumerate(owner_entries):
        context = f"retained_owner[{index}]"
        source_path = _exact_repo_path(entry.get("path"), field=f"{context}.path")
        item = _required_string(entry, "item", context=context)
        if _IDENTIFIER_RE.fullmatch(item) is None:
            raise PolicyError(f"{context}.item must be one exact Rust item name")
        canonical_item = item.removeprefix("r#")
        inventory_digest = _required_string(
            entry,
            "field_inventory_sha256",
            context=context,
        )
        if _SHA256_RE.fullmatch(inventory_digest) is None:
            raise PolicyError(f"{context}.field_inventory_sha256 must be lowercase SHA-256")
        coverage_debt = entry.get("temporary_coverage_debt")
        if coverage_debt is not None and (
            not isinstance(coverage_debt, str) or not coverage_debt.strip()
        ):
            raise PolicyError(f"{context}.temporary_coverage_debt must be a non-empty string")
        owners.append(
            RetainedOwner(
                key=RetainedOwnerKey(source_path, canonical_item),
                rust_paths=_rust_path_array(
                    entry,
                    "rust_paths",
                    item=canonical_item,
                    context=context,
                ),
                field_inventory_sha256=inventory_digest,
                fully_analyzed_fields=_field_name_array(
                    entry,
                    "fully_analyzed_fields",
                    context=context,
                ),
                temporary_coverage_debt=coverage_debt,
            )
        )

    removed_entry = data.get("removed_symbols")
    if removed_entry is None:
        raise PolicyError("removed_symbols must be one TOML table")
    if not isinstance(removed_entry, dict):
        raise PolicyError("removed_symbols must be one TOML table")
    roots = tuple(
        _exact_repo_path(value, field="removed_symbols.production_rust_roots")
        for value in _string_array(
            removed_entry,
            "production_rust_roots",
            context="removed_symbols",
        )
    )
    identifiers = _string_array(
        removed_entry,
        "identifiers",
        context="removed_symbols",
    )
    for identifier in identifiers:
        if identifier.startswith("r#") or _IDENTIFIER_RE.fullmatch(identifier) is None:
            raise PolicyError(
                "removed_symbols.identifiers must contain canonical exact Rust identifiers"
            )
    removed = RemovedSymbolPolicy(roots, identifiers)

    forbidden_token_sequences: list[ForbiddenTokenSequence] = []
    for index, entry in enumerate(_table_list(data, "forbidden_token_sequence")):
        context = f"forbidden_token_sequence[{index}]"
        source_path = _exact_repo_path(entry.get("path"), field=f"{context}.path")
        raw_sequence = entry.get("tokens")
        if not isinstance(raw_sequence, list) or not all(
            isinstance(token, str) for token in raw_sequence
        ):
            raise PolicyError(f"{context}.tokens must be an explicit string array")
        sequence = tuple(raw_sequence)
        if not sequence:
            raise PolicyError(f"{context}.tokens must not be empty")
        try:
            lexed = tuple(token.text for token in lex_rust(" ".join(sequence)))
        except ValueError as error:
            raise PolicyError(f"{context}.tokens must form valid Rust tokens: {error}") from error
        if lexed != sequence:
            raise PolicyError(
                f"{context}.tokens must be exact individual Rust tokens, not composite source text"
            )
        forbidden_token_sequences.append(
            ForbiddenTokenSequence(
                source_path,
                sequence,
                tuple(token.text for token in _tokens(" ".join(sequence))),
                _required_string(entry, "reason", context=context),
            )
        )
    duplicate_forbidden_sequences = sorted(
        sequence
        for sequence, count in Counter(
            (entry.path, entry.tokens) for entry in forbidden_token_sequences
        ).items()
        if count > 1
    )
    if duplicate_forbidden_sequences:
        labels = ", ".join(
            f"{path}: {' '.join(tokens)}" for path, tokens in duplicate_forbidden_sequences
        )
        raise PolicyError(f"forbidden_token_sequence entries must not duplicate: {labels}")

    universal_dispatch_entry = data.get("universal_element_dispatch_access")
    if not isinstance(universal_dispatch_entry, dict):
        raise PolicyError("universal_element_dispatch_access must be one TOML table")
    _reject_removed_field(
        universal_dispatch_entry,
        "identifiers",
        context="universal_element_dispatch_access",
        replacement="[[universal_element_dispatch_accessor]]",
    )
    universal_dispatch_roots = tuple(
        _exact_repo_path(
            value,
            field="universal_element_dispatch_access.production_rust_roots",
        )
        for value in _string_array(
            universal_dispatch_entry,
            "production_rust_roots",
            context="universal_element_dispatch_access",
        )
    )
    universal_dispatch_definitions = _tracked_rust_definitions(
        data,
        "universal_element_dispatch_accessor",
    )
    universal_dispatch_inventory_digest = _required_string(
        universal_dispatch_entry,
        "reference_inventory_sha256",
        context="universal_element_dispatch_access",
    )
    if _SHA256_RE.fullmatch(universal_dispatch_inventory_digest) is None:
        raise PolicyError(
            "universal_element_dispatch_access.reference_inventory_sha256 must be lowercase "
            "SHA-256"
        )
    universal_dispatch_access = DefinitionReferenceInventoryPolicy(
        universal_dispatch_roots,
        universal_dispatch_definitions,
        universal_dispatch_inventory_digest,
    )

    migrated_entry = data.get("migrated_element_states")
    if not isinstance(migrated_entry, dict):
        raise PolicyError("migrated_element_states must be one TOML table")
    migrated_roots = tuple(
        _exact_repo_path(value, field="migrated_element_states.production_rust_roots")
        for value in _string_array(
            migrated_entry,
            "production_rust_roots",
            context="migrated_element_states",
        )
    )
    migrated_state_entries = _table_list(data, "migrated_element_state")
    if not migrated_state_entries:
        raise PolicyError("at least one migrated_element_state table is required")
    migrated_states: list[MigratedElementState] = []
    for index, entry in enumerate(migrated_state_entries):
        context = f"migrated_element_state[{index}]"
        _reject_removed_field(
            entry,
            "legacy_access_identifiers",
            context=context,
            replacement="[[generic_element_state_accessor]]",
        )
        source_path = _exact_repo_path(entry.get("path"), field=f"{context}.path")
        item = _required_string(entry, "item", context=context)
        if item.startswith("r#") or _IDENTIFIER_RE.fullmatch(item) is None:
            raise PolicyError(f"{context}.item must be one canonical exact Rust item name")
        rust_paths = _rust_path_array(
            entry,
            "rust_paths",
            item=item,
            context=context,
        )
        if not rust_paths:
            raise PolicyError(f"{context}.rust_paths must bind at least one canonical Rust path")
        reference_inventory_digest = _required_string(
            entry,
            "reference_inventory_sha256",
            context=context,
        )
        if _SHA256_RE.fullmatch(reference_inventory_digest) is None:
            raise PolicyError(
                f"{context}.reference_inventory_sha256 must be lowercase SHA-256"
            )
        migrated_states.append(
            MigratedElementState(
                RetainedOwnerKey(source_path, item),
                rust_paths,
                reference_inventory_digest,
            )
        )
    duplicate_migrated_types = sorted(
        key
        for key, count in Counter(state.key for state in migrated_states).items()
        if count > 1
    )
    if duplicate_migrated_types:
        raise PolicyError(
            "migrated_element_state exact definitions must not contain duplicates: "
            + ", ".join(key.label for key in duplicate_migrated_types)
        )
    migrated = MigratedElementStatePolicy(migrated_roots, tuple(migrated_states))

    generic_boundaries: list[GenericElementStateBoundary] = []
    for index, entry in enumerate(_table_list(data, "generic_element_state_boundary")):
        context = f"generic_element_state_boundary[{index}]"
        _reject_removed_field(
            entry,
            "access_identifiers",
            context=context,
            replacement="[[generic_element_state_accessor]]",
        )
        source_path = _exact_repo_path(entry.get("path"), field=f"{context}.path")
        allowed_fields = (
            "allowed_state_path",
            "allowed_state_item",
            "allowed_state_rust_paths",
        )
        present_allowed_fields = tuple(field for field in allowed_fields if field in entry)
        if present_allowed_fields and len(present_allowed_fields) != len(allowed_fields):
            raise PolicyError(
                f"{context} must declare all allowed_state_* fields or omit all of them"
            )
        if present_allowed_fields:
            allowed_state_path = _exact_repo_path(
                entry.get("allowed_state_path"),
                field=f"{context}.allowed_state_path",
            )
            allowed_state_item = _required_string(
                entry,
                "allowed_state_item",
                context=context,
            )
            if (
                allowed_state_item.startswith("r#")
                or _IDENTIFIER_RE.fullmatch(allowed_state_item) is None
            ):
                raise PolicyError(
                    f"{context}.allowed_state_item must be one canonical exact Rust item name"
                )
            allowed_state_rust_paths = _rust_path_array(
                entry,
                "allowed_state_rust_paths",
                item=allowed_state_item,
                context=context,
            )
            if not allowed_state_rust_paths:
                raise PolicyError(
                    f"{context}.allowed_state_rust_paths must bind at least one canonical Rust path"
                )
            allowed_state_key = RetainedOwnerKey(allowed_state_path, allowed_state_item)
        else:
            allowed_state_key = None
            allowed_state_rust_paths = ()
        generic_boundaries.append(
            GenericElementStateBoundary(
                source_path,
                allowed_state_key,
                allowed_state_rust_paths,
            )
        )
    duplicate_generic_boundary_paths = sorted(
        path
        for path, count in Counter(
            boundary.path for boundary in generic_boundaries
        ).items()
        if count > 1
    )
    if duplicate_generic_boundary_paths:
        raise PolicyError(
            "generic_element_state_boundary paths must not contain duplicates: "
            + ", ".join(duplicate_generic_boundary_paths)
        )

    generic_access_entry = data.get("generic_element_state_access")
    if not isinstance(generic_access_entry, dict):
        raise PolicyError("generic_element_state_access must be one TOML table")
    _reject_removed_field(
        generic_access_entry,
        "identifiers",
        context="generic_element_state_access",
        replacement="[[generic_element_state_accessor]]",
    )
    generic_access_roots = tuple(
        _exact_repo_path(
            value,
            field="generic_element_state_access.production_rust_roots",
        )
        for value in _string_array(
            generic_access_entry,
            "production_rust_roots",
            context="generic_element_state_access",
        )
    )
    generic_access_inventory_digest = _required_string(
        generic_access_entry,
        "reference_inventory_sha256",
        context="generic_element_state_access",
    )
    if _SHA256_RE.fullmatch(generic_access_inventory_digest) is None:
        raise PolicyError(
            "generic_element_state_access.reference_inventory_sha256 must be lowercase SHA-256"
        )
    generic_access_definitions = _tracked_rust_definitions(
        data,
        "generic_element_state_accessor",
    )
    generic_access = GenericElementStateAccessPolicy(
        generic_access_roots,
        generic_access_definitions,
        generic_access_inventory_digest,
    )

    return Policy(
        retained_zones=retained,
        temporary_debts=tuple(debts),
        frame_local_allowances=tuple(allowances),
        sealed_types=tuple(sealed),
        retained_owners=tuple(owners),
        generic_element_state_access=generic_access,
        generic_element_state_boundaries=tuple(generic_boundaries),
        migrated_element_states=migrated,
        removed_symbols=removed,
        forbidden_token_sequences=tuple(forbidden_token_sequences),
        universal_element_dispatch_access=universal_dispatch_access,
    )


def _resolve_inside_root(root: Path, relative: str) -> Path:
    candidate = resolve_repo_relative_path(root, relative)
    if candidate is None:
        raise PolicyError(f"source path escapes --root: {relative!r}")
    return candidate


def _policy_unit_paths(policy: Policy) -> set[str]:
    paths = {selector.path for selector in policy.retained_zones}
    paths.update(debt.selector.path for debt in policy.temporary_debts)
    paths.update(allowance.selector.path for allowance in policy.frame_local_allowances)
    paths.update(entry.path for entry in policy.sealed_types)
    paths.update(owner.key.path for owner in policy.retained_owners)
    paths.update(boundary.path for boundary in policy.generic_element_state_boundaries)
    paths.update(
        boundary.allowed_state_key.path
        for boundary in policy.generic_element_state_boundaries
        if boundary.allowed_state_key is not None
    )
    paths.update(state.key.path for state in policy.migrated_element_states.states)
    paths.update(
        definition.key.path
        for definition in policy.generic_element_state_access.definitions
    )
    paths.update(
        definition.key.path
        for definition in policy.universal_element_dispatch_access.definitions
    )
    return paths


def _build_source_index(
    root: Path,
    policy: Policy,
) -> ProductionRustIndex[IndexedRustSource]:
    roots = {
        *policy.removed_symbols.production_rust_roots,
        *policy.migrated_element_states.production_rust_roots,
        *policy.generic_element_state_access.production_rust_roots,
        *policy.universal_element_dispatch_access.production_rust_roots,
    }
    for relative in _policy_unit_paths(policy):
        roots.add(_crate_source_root(relative))

    def record_factory(relative: str, source: str) -> IndexedRustSource:
        return IndexedRustSource(source, parse_rust(relative, source))

    try:
        return ProductionRustIndex.build(
            root,
            tuple(sorted(roots)),
            tuple(entry.path for entry in policy.forbidden_token_sequences),
            record_factory,
        )
    except SourceIndexError as error:
        raise PolicyError(str(error)) from error


def _source_record(
    source_index: ProductionRustIndex[IndexedRustSource],
    relative: str,
) -> IndexedRustSource:
    try:
        return source_index.file(relative)
    except SourceIndexError as error:
        raise PolicyError(str(error)) from error


def _production_records(
    source_index: ProductionRustIndex[IndexedRustSource],
    roots: Sequence[str],
) -> tuple[IndexedRustSource, ...]:
    try:
        return source_index.files_for_roots(roots)
    except SourceIndexError as error:
        raise PolicyError(str(error)) from error


def _load_drop_index(
    source_index: ProductionRustIndex[IndexedRustSource],
    graph: ReferenceResolver,
) -> DropIndex:
    crate_roots = sorted({_crate_source_root(path) for path in graph.units})
    exact: set[tuple[str, tuple[str, ...]]] = set()
    ambiguous_terminals: set[tuple[str, str]] = set()

    for record in _production_records(source_index, crate_roots):
        relative = record.path
        unit = record.unit
        tokens = unit.tokens
        scopes = unit.scopes
        implementations = _trait_impl_targets(
            tokens,
            path=relative,
            scopes=scopes,
        )
        if not implementations:
            continue
        crate_root = _crate_source_root(relative)
        module_path = _crate_type_path(relative, "__item__")[:-1]
        for trait_path, target, scope in implementations:
            lexical_trait = graph.resolve_lexical_paths(unit, trait_path, scope)
            resolved_traits, _ = graph.resolve_reference_paths(
                unit,
                trait_path,
                scope,
            )
            is_prelude_drop = (
                trait_path == ("Drop",)
                and (
                    lexical_trait.unresolved
                    or lexical_trait.paths == frozenset((("Drop",),))
                )
            )
            is_resolved_drop = bool(
                resolved_traits
                & {
                    ("core", "ops", "Drop"),
                    ("std", "ops", "Drop"),
                }
            )
            if not is_prelude_drop and not is_resolved_drop:
                continue
            resolved_targets, unresolved = graph.resolve_reference_paths(
                unit,
                target,
                scope,
            )
            if unresolved:
                ambiguous_terminals.add((crate_root, target[-1]))
            if not resolved_targets:
                ambiguous_terminals.add((crate_root, target[-1]))
                continue
            for resolved_target in resolved_targets:
                canonical = _canonical_local_type_path(relative, resolved_target)
                if canonical is None:
                    canonical = (*module_path, *resolved_target)
                    ambiguous_terminals.add((crate_root, resolved_target[-1]))
                exact.add((crate_root, canonical))

    return DropIndex(frozenset(exact), frozenset(ambiguous_terminals))


def _removed_symbol_violations(
    source_index: ProductionRustIndex[IndexedRustSource],
    policy: RemovedSymbolPolicy,
) -> tuple[tuple[Violation, ...], int]:
    if not policy.production_rust_roots:
        return (), 0
    records = _production_records(source_index, policy.production_rust_roots)
    identifiers = frozenset(policy.identifiers)
    violations: list[Violation] = []
    for record in records:
        source = record.source
        if not any(identifier in source for identifier in identifiers):
            continue
        for token in record.unit.tokens:
            identifier = token.text.removeprefix("r#")
            if identifier not in identifiers or _IDENTIFIER_RE.fullmatch(token.text) is None:
                continue
            violations.append(
                Violation(
                    "removed-production-rust-symbol",
                    f"removed Rust identifier {identifier!r} must not be reintroduced",
                    record.path,
                    token.line,
                )
            )
    return tuple(violations), len(records)


def _generic_element_state_access_reference_inventory(
    source_index: ProductionRustIndex[IndexedRustSource],
    policy: GenericElementStateAccessPolicy,
    graph: ReferenceResolver,
    definitions: TrackedDefinitionIndex,
) -> tuple[str, int]:
    return tracked_reference_inventory(
        source_index,
        policy.production_rust_roots,
        graph,
        definitions,
    )


def _generic_element_state_access_violations(
    source_index: ProductionRustIndex[IndexedRustSource],
    policy: GenericElementStateAccessPolicy,
    graph: ReferenceResolver,
    definitions: TrackedDefinitionIndex,
) -> tuple[tuple[Violation, ...], int, str]:
    observed, file_count = _generic_element_state_access_reference_inventory(
        source_index,
        policy,
        graph,
        definitions,
    )
    if observed == policy.reference_inventory_sha256:
        return (), file_count, observed
    return (
        (
            Violation(
                "generic-element-state-access-reference-inventory-drift",
                "generic element-state access reference inventory drifted: "
                f"expected {policy.reference_inventory_sha256}, observed {observed}",
            ),
        ),
        file_count,
        observed,
    )


def _universal_element_dispatch_access_violations(
    source_index: ProductionRustIndex[IndexedRustSource],
    policy: DefinitionReferenceInventoryPolicy,
    graph: ReferenceResolver,
) -> tuple[tuple[Violation, ...], int, str]:
    definitions, definition_violations = TrackedDefinitionIndex.build(
        source_index,
        policy.definitions,
        graph,
        stale_rule="stale-universal-element-dispatch-accessor",
        subject="universal element-dispatch accessor",
    )
    observed, file_count = tracked_reference_inventory(
        source_index,
        policy.production_rust_roots,
        graph,
        definitions,
    )
    violations = list(definition_violations)
    if observed != policy.reference_inventory_sha256:
        violations.append(
            Violation(
                "universal-element-dispatch-access-reference-inventory-drift",
                "universal element-dispatch access reference inventory drifted: "
                f"expected {policy.reference_inventory_sha256}, observed {observed}",
            )
        )
    return tuple(violations), file_count, observed


def _generic_element_state_boundary_violations(
    source_index: ProductionRustIndex[IndexedRustSource],
    boundaries: Sequence[GenericElementStateBoundary],
    graph: ReferenceResolver,
    accessors: TrackedDefinitionIndex,
) -> tuple[Violation, ...]:
    violations: list[Violation] = []
    for boundary in boundaries:
        allowed_definition: TypeDefinition | None = None
        if boundary.allowed_state_key is not None:
            definitions = graph.exact(boundary.allowed_state_key)
            if len(definitions) != 1:
                violations.append(
                    Violation(
                        "stale-generic-element-state-boundary",
                        "allowed generic element state must resolve to exactly one exact item: "
                        f"{boundary.allowed_state_key.label}",
                        boundary.allowed_state_key.path,
                        definitions[0].item.line if definitions else None,
                    )
                )
                continue
            allowed_definition = definitions[0]

        record = _source_record(source_index, boundary.path)
        unit = record.unit
        tokens = unit.tokens
        scopes = unit.scopes
        delimiter_pairs = unit.delimiter_pairs
        reference_cache: dict[
            tuple[RetainedOwnerKey, tuple[int, ...], tuple[str, ...]], bool
        ] = {}

        for index, token in enumerate(tokens):
            if _IDENTIFIER_RE.fullmatch(token.text) is None:
                continue
            identifier = token.text.removeprefix("r#")
            if not accessors.reference_matches(
                tokens,
                index,
                unit,
                graph,
                scopes[index],
            ):
                continue
            call_end = _call_end(tokens, index, delimiter_pairs, path=boundary.path)
            if allowed_definition is None:
                constraint = "not retain any generic element state"
            else:
                if call_end is None:
                    continue
                if _call_mentions_definition(
                    tokens,
                    index + 1,
                    call_end + 1,
                    unit,
                    graph,
                    allowed_definition,
                    reference_cache,
                    scopes[index],
                    scopes,
                ):
                    continue
                constraint = f"use only {boundary.allowed_state_key.label}"
            violations.append(
                Violation(
                    "generic-element-state-boundary",
                    f"generic element-state access {identifier!r} in {boundary.path} must "
                    f"{constraint}",
                    boundary.path,
                    token.line,
                )
            )
            if allowed_definition is None:
                break

    return tuple(violations)


def _load_units(
    source_index: ProductionRustIndex[IndexedRustSource],
    policy: Policy,
) -> dict[str, RustUnit]:
    return {
        relative: _source_record(source_index, relative).unit
        for relative in sorted(_policy_unit_paths(policy))
    }


def _forbidden_token_sequence_violations(
    source_index: ProductionRustIndex[IndexedRustSource],
    policies: Sequence[ForbiddenTokenSequence],
) -> tuple[Violation, ...]:
    violations: list[Violation] = []
    for policy in policies:
        record = _source_record(source_index, policy.path)
        tokens = record.unit.tokens
        width = len(policy.analysis_tokens)
        for start in range(len(tokens) - width + 1):
            if (
                tuple(token.text for token in tokens[start : start + width])
                != policy.analysis_tokens
            ):
                continue
            violations.append(
                Violation(
                    "forbidden-token-sequence",
                    f"{policy.reason}: {' '.join(policy.tokens)}",
                    policy.path,
                    tokens[start].line,
                )
            )
            break
    return tuple(violations)


def _build_type_graph(
    policy: Policy,
    source_index: ProductionRustIndex[IndexedRustSource],
) -> tuple[dict[str, RustUnit], ReferenceResolver, RetainedTypeAnalysis]:
    units = _load_units(source_index, policy)
    graph = ReferenceResolver(
        source_index,
        units,
        _declared_rust_paths(
            policy.sealed_types,
            policy.retained_owners,
            policy.generic_element_state_boundaries,
            policy.migrated_element_states.states,
        ),
    )
    type_analysis = RetainedTypeAnalysis(
        graph,
        policy.sealed_types,
        policy.retained_owners,
        _load_drop_index(source_index, graph),
    )
    return units, graph, type_analysis


def _generic_accessor_index(
    source_index: ProductionRustIndex[IndexedRustSource],
    policy: GenericElementStateAccessPolicy,
    graph: ReferenceResolver,
) -> tuple[TrackedDefinitionIndex, tuple[Violation, ...]]:
    return TrackedDefinitionIndex.build(
        source_index,
        policy.definitions,
        graph,
        stale_rule="stale-generic-element-state-accessor",
        subject="generic element-state accessor",
    )


def _require_definition_index(
    index_and_violations: tuple[TrackedDefinitionIndex, tuple[Violation, ...]],
) -> TrackedDefinitionIndex:
    index, violations = index_and_violations
    if violations:
        raise PolicyError("; ".join(violation.message for violation in violations))
    return index


def migrated_element_state_reference_inventory_sha256(
    root: Path,
    policy: Policy,
) -> dict[RetainedOwnerKey, str]:
    source_index = _build_source_index(root, policy)
    _, graph, _ = _build_type_graph(policy, source_index)
    accessors = _require_definition_index(
        _generic_accessor_index(
            source_index,
            policy.generic_element_state_access,
            graph,
        )
    )
    _, _, inventories = _migrated_element_state_violations(
        source_index,
        policy.migrated_element_states,
        graph,
        accessors,
    )
    return inventories


def generic_element_state_access_reference_inventory_sha256(
    root: Path,
    policy: Policy,
) -> str:
    source_index = _build_source_index(root, policy)
    _, graph, _ = _build_type_graph(policy, source_index)
    accessors = _require_definition_index(
        _generic_accessor_index(
            source_index,
            policy.generic_element_state_access,
            graph,
        )
    )
    digest, _ = _generic_element_state_access_reference_inventory(
        source_index,
        policy.generic_element_state_access,
        graph,
        accessors,
    )
    return digest


def universal_element_dispatch_access_reference_inventory_sha256(
    root: Path,
    policy: Policy,
) -> str:
    source_index = _build_source_index(root, policy)
    _, graph, _ = _build_type_graph(policy, source_index)
    definitions = _require_definition_index(
        TrackedDefinitionIndex.build(
            source_index,
            policy.universal_element_dispatch_access.definitions,
            graph,
            stale_rule="stale-universal-element-dispatch-accessor",
            subject="universal element-dispatch accessor",
        )
    )
    digest, _ = tracked_reference_inventory(
        source_index,
        policy.universal_element_dispatch_access.production_rust_roots,
        graph,
        definitions,
    )
    return digest


def _field_for(
    selector: Selector,
    units: dict[str, RustUnit],
) -> tuple[RustItem, Field] | Violation:
    unit = units[selector.path]
    items = unit.items.get(selector.item, ())
    if not items:
        return Violation(
            "stale-selector",
            f"item {selector.item!r} no longer exists for exact selector {selector.label}",
            selector.path,
        )
    if len(items) != 1:
        return Violation(
            "ambiguous-selector",
            f"item {selector.item!r} appears {len(items)} times; exact selector is ambiguous",
            selector.path,
            items[0].line,
        )
    item = items[0]
    fields = [field for field in item.fields if field.name == selector.field]
    if not fields:
        return Violation(
            "stale-selector",
            f"field {selector.field!r} no longer exists for exact selector {selector.label}",
            selector.path,
            item.line,
        )
    if len(fields) != 1:
        return Violation(
            "ambiguous-selector",
            f"field {selector.field!r} appears {len(fields)} times",
            selector.path,
            fields[0].line,
        )
    return item, fields[0]


def _duplicates(values: Iterable[Selector]) -> set[Selector]:
    return {value for value, count in Counter(values).items() if count > 1}


def _sealed_type_violations(
    graph: RetainedTypeAnalysis,
    policy: Policy,
) -> list[Violation]:
    violations: list[Violation] = []
    sealed_keys = [RetainedOwnerKey(entry.path, entry.item) for entry in policy.sealed_types]
    for key, count in Counter(sealed_keys).items():
        if count > 1:
            violations.append(
                Violation(
                    "duplicate-sealed-type",
                    f"sealed type is listed more than once: {key.label}",
                    key.path,
                )
            )
    for key in dict.fromkeys(sealed_keys):
        exact = graph.exact(key)
        if len(exact) != 1:
            violations.append(
                Violation(
                    "stale-sealed-type",
                    f"sealed type must resolve to exactly one exact item: {key.label}",
                    key.path,
                )
            )
            continue
        same_name = graph.by_name.get(key.item, ())
        if len(same_name) != 1:
            locations = ", ".join(definition.key.label for definition in same_name)
            violations.append(
                Violation(
                    "ambiguous-sealed-type",
                    f"sealed type name {key.item!r} is ambiguous across loaded units: {locations}",
                    key.path,
                    exact[0].item.line,
                )
            )
            continue
        definition = exact[0]
        hazards = TypeAnalyzer(graph, definition.unit).analyze_item(definition)
        if hazards:
            violations.append(
                Violation(
                    "sealed-type-code-bearing",
                    f"sealed type definition carries {list(hazards)!r}",
                    key.path,
                    definition.item.line,
                )
            )
    return violations


def _owner_fully_analyzed_fields(
    policy: Policy,
) -> dict[RetainedOwnerKey, frozenset[str]]:
    fields_by_owner: dict[RetainedOwnerKey, set[str]] = {
        owner.key: set(owner.fully_analyzed_fields) for owner in policy.retained_owners
    }
    exact_selectors = (
        *policy.retained_zones,
        *(debt.selector for debt in policy.temporary_debts),
    )
    for selector in exact_selectors:
        key = RetainedOwnerKey(selector.path, selector.item)
        if key in fields_by_owner:
            fields_by_owner[key].add(selector.field)
    return {key: frozenset(fields) for key, fields in fields_by_owner.items()}


def _retained_owner_findings(
    graph: RetainedTypeAnalysis,
    policy: Policy,
    fully_analyzed_by_owner: dict[RetainedOwnerKey, frozenset[str]],
) -> tuple[
    list[Violation],
    dict[Selector, Finding],
    list[RetainedOwner],
    frozenset[Selector],
]:
    violations: list[Violation] = []
    findings: dict[Selector, Finding] = {}
    accepted_coverage_debts: list[RetainedOwner] = []
    analyzed_owner_fields: set[Selector] = set()
    owner_counts = Counter(owner.key for owner in policy.retained_owners)
    for key, count in owner_counts.items():
        if count > 1:
            violations.append(
                Violation(
                    "duplicate-retained-owner",
                    f"retained owner is listed {count} times: {key.label}",
                    key.path,
                )
            )

    owners_by_key: dict[RetainedOwnerKey, RetainedOwner] = {}
    for owner in policy.retained_owners:
        owners_by_key.setdefault(owner.key, owner)
    for key, owner in sorted(owners_by_key.items()):
        exact = graph.exact(key)
        if len(exact) != 1:
            violations.append(
                Violation(
                    "stale-retained-owner",
                    f"retained owner must resolve to exactly one item: {key.label}",
                    key.path,
                )
            )
            continue
        definition = exact[0]
        item = definition.item
        observed_digest = retained_owner_inventory_sha256(item)
        if observed_digest != owner.field_inventory_sha256:
            violations.append(
                Violation(
                    "retained-owner-inventory-drift",
                    f"expected {owner.field_inventory_sha256}, observed {observed_digest}",
                    key.path,
                    item.line,
                )
            )
        if graph.has_drop(definition):
            violations.append(
                Violation(
                    "retained-owner-code-bearing",
                    f"{key.label} carries ['drop-glue'] through its Drop implementation",
                    key.path,
                    item.line,
                )
            )

        fields_by_name = {field.name: field for field in item.fields}
        fully_analyzed = fully_analyzed_by_owner[key]
        missing = sorted(fully_analyzed.difference(fields_by_name))
        for field_name in missing:
            violations.append(
                Violation(
                    "retained-owner-fully-analyzed-field-missing",
                    f"fully analyzed field no longer exists: {key.label}.{field_name}",
                    key.path,
                    item.line,
                )
            )
        partial_fields = [
            field for field in item.fields if field.name not in fully_analyzed
        ]
        if partial_fields and owner.temporary_coverage_debt is None:
            violations.append(
                Violation(
                    "missing-retained-owner-coverage-debt",
                    f"{key.label} has {len(partial_fields)} field(s) outside full analysis",
                    key.path,
                    item.line,
                )
            )
        elif not partial_fields and owner.temporary_coverage_debt is not None:
            violations.append(
                Violation(
                    "stale-retained-owner-coverage-debt",
                    f"{key.label} is fully analyzed and must not retain coverage debt",
                    key.path,
                    item.line,
                )
            )
        elif partial_fields:
            accepted_coverage_debts.append(owner)

        analyzer = TypeAnalyzer(graph, definition.unit)
        for field in item.fields:
            selector = Selector(key.path, key.item, field.name)
            full = field.name in fully_analyzed
            hazards = analyzer.analyze(
                field.tokens,
                item,
                full=full,
            )
            if full:
                analyzed_owner_fields.add(selector)
            if not hazards:
                continue
            findings[selector] = Finding(
                selector,
                canonical_type_signature(field.tokens),
                hazards,
                field.line,
            )
    return (
        violations,
        findings,
        accepted_coverage_debts,
        frozenset(analyzed_owner_fields),
    )


def check_repository(root: Path, policy: Policy, *, require_zero_debt: bool = False) -> CheckResult:
    source_index = _build_source_index(root, policy)
    return _check_indexed_repository(
        policy,
        source_index,
        require_zero_debt=require_zero_debt,
    )


def _check_indexed_repository(
    policy: Policy,
    source_index: ProductionRustIndex[IndexedRustSource],
    *,
    require_zero_debt: bool = False,
) -> CheckResult:
    units, graph, type_analysis = _build_type_graph(policy, source_index)
    violations: list[Violation] = []
    generic_accessors, generic_accessor_violations = _generic_accessor_index(
        source_index,
        policy.generic_element_state_access,
        graph,
    )
    violations.extend(generic_accessor_violations)
    violations.extend(
        _forbidden_token_sequence_violations(
            source_index,
            policy.forbidden_token_sequences,
        )
    )
    removed_symbol_violations, production_rust_file_count = _removed_symbol_violations(
        source_index,
        policy.removed_symbols,
    )
    violations.extend(removed_symbol_violations)
    violations.extend(
        _generic_element_state_boundary_violations(
            source_index,
            policy.generic_element_state_boundaries,
            graph,
            generic_accessors,
        )
    )
    (
        generic_access_violations,
        generic_element_state_access_file_count,
        _generic_element_state_access_reference_inventory_digest,
    ) = _generic_element_state_access_violations(
        source_index,
        policy.generic_element_state_access,
        graph,
        generic_accessors,
    )
    violations.extend(generic_access_violations)
    (
        universal_dispatch_access_violations,
        universal_element_dispatch_access_file_count,
        _universal_element_dispatch_access_reference_inventory_digest,
    ) = _universal_element_dispatch_access_violations(
        source_index,
        policy.universal_element_dispatch_access,
        graph,
    )
    violations.extend(universal_dispatch_access_violations)
    (
        migrated_element_state_violations,
        migrated_element_state_file_count,
        _migrated_element_state_reference_inventories,
    ) = _migrated_element_state_violations(
        source_index,
        policy.migrated_element_states,
        graph,
        generic_accessors,
    )
    violations.extend(migrated_element_state_violations)
    violations.extend(_sealed_type_violations(type_analysis, policy))
    fully_analyzed_by_owner = _owner_fully_analyzed_fields(policy)
    (
        owner_violations,
        findings,
        accepted_owner_coverage_debts,
        analyzed_owner_fields,
    ) = _retained_owner_findings(
        type_analysis,
        policy,
        fully_analyzed_by_owner,
    )
    violations.extend(owner_violations)
    # A debt entry is itself an exact retained-field declaration. Keeping it in one table avoids
    # duplicating every migration coordinate while still requiring clean retained fields to be
    # listed under ``retained_zone``.
    retained_unique = tuple(
        dict.fromkeys(
            (*policy.retained_zones, *(debt.selector for debt in policy.temporary_debts))
        )
    )
    for selector in sorted(_duplicates(policy.retained_zones)):
        violations.append(
            Violation(
                "duplicate-retained-zone",
                f"retained zone is listed more than once: {selector.label}",
            )
        )
    for selector in sorted(_duplicates(debt.selector for debt in policy.temporary_debts)):
        violations.append(
            Violation(
                "duplicate-temporary-debt",
                f"temporary debt is listed more than once: {selector.label}",
            )
        )
    for selector in sorted(
        _duplicates(allowance.selector for allowance in policy.frame_local_allowances)
    ):
        violations.append(
            Violation(
                "duplicate-frame-local-allowance",
                f"frame-local allowance is listed more than once: {selector.label}",
            )
        )

    retained_set = set(retained_unique)
    for allowance in policy.frame_local_allowances:
        if allowance.selector in retained_set:
            violations.append(
                Violation(
                    "overlapping-zone-classification",
                    f"field cannot be both retained and frame-local: {allowance.selector.label}",
                )
            )

    for selector in retained_unique:
        resolved = _field_for(selector, units)
        if isinstance(resolved, Violation):
            violations.append(resolved)
            continue
        if selector in analyzed_owner_fields:
            continue
        item, field = resolved
        hazards = TypeAnalyzer(type_analysis, units[selector.path]).analyze(
            field.tokens,
            item,
        )
        if hazards:
            findings[selector] = Finding(
                selector,
                canonical_type_signature(field.tokens),
                hazards,
                field.line,
            )

    for allowance in dict.fromkeys(policy.frame_local_allowances):
        resolved = _field_for(allowance.selector, units)
        if isinstance(resolved, Violation):
            violations.append(resolved)
            continue
        item, field = resolved
        hazards = TypeAnalyzer(type_analysis, units[allowance.selector.path]).analyze(
            field.tokens,
            item,
        )
        signature = canonical_type_signature(field.tokens)
        if not hazards:
            violations.append(
                Violation(
                    "stale-frame-local-allowance",
                    "frame-local panic payload allowance no longer guards a code-bearing field",
                    allowance.selector.path,
                    field.line,
                )
            )
        elif signature != allowance.type_signature or hazards != allowance.hazards:
            violations.append(
                Violation(
                    "frame-local-allowance-drift",
                    f"expected {allowance.type_signature!r} {list(allowance.hazards)!r}, "
                    f"observed {signature!r} {list(hazards)!r}",
                    allowance.selector.path,
                    field.line,
                )
            )

    debt_by_selector: dict[Selector, Debt] = {}
    for debt in policy.temporary_debts:
        debt_by_selector.setdefault(debt.selector, debt)

    accepted: list[Debt] = []
    for selector, finding in sorted(findings.items()):
        debt = debt_by_selector.get(selector)
        if debt is None:
            violations.append(
                Violation(
                    "unclassified-retained-code",
                    f"{finding.type_signature!r} carries {list(finding.hazards)!r} "
                    "without exact debt",
                    selector.path,
                    finding.line,
                )
            )
            continue
        if debt.type_signature != finding.type_signature or debt.hazards != finding.hazards:
            violations.append(
                Violation(
                    "temporary-debt-drift",
                    f"ledger expected {debt.type_signature!r} {list(debt.hazards)!r}, "
                    f"observed {finding.type_signature!r} {list(finding.hazards)!r}",
                    selector.path,
                    finding.line,
                )
            )
            continue
        accepted.append(debt)

    for selector, debt in sorted(debt_by_selector.items()):
        if selector not in findings:
            violations.append(
                Violation(
                    "stale-temporary-debt",
                    f"ledger entry has no matching code-bearing retained field: {selector.label}",
                    selector.path,
                )
            )

    if require_zero_debt:
        for debt in accepted:
            violations.append(
                Violation(
                    "temporary-debt-remains",
                    f"zero-debt mode rejects {debt.selector.label}: {debt.reason}",
                    debt.selector.path,
                )
            )
        for owner in accepted_owner_coverage_debts:
            violations.append(
                Violation(
                    "retained-owner-coverage-debt-remains",
                    f"zero-debt mode rejects {owner.key.label}: "
                    f"{owner.temporary_coverage_debt}",
                    owner.key.path,
                )
            )

    return CheckResult(
        violations=tuple(violations),
        accepted_debts=tuple(sorted(accepted, key=lambda debt: debt.selector)),
        retained_field_count=len(retained_unique),
        frame_local_allowance_count=len(policy.frame_local_allowances),
        production_rust_file_count=production_rust_file_count,
        removed_identifier_count=len(policy.removed_symbols.identifiers),
        migrated_element_state_file_count=migrated_element_state_file_count,
        migrated_element_state_count=len(policy.migrated_element_states.states),
        generic_element_state_access_file_count=generic_element_state_access_file_count,
        generic_element_state_boundary_count=len(policy.generic_element_state_boundaries),
        universal_element_dispatch_access_file_count=(
            universal_element_dispatch_access_file_count
        ),
        universal_element_dispatch_access_definition_count=len(
            policy.universal_element_dispatch_access.definitions
        ),
        retained_owner_count=len(
            dict.fromkeys(owner.key for owner in policy.retained_owners)
        ),
        accepted_owner_coverage_debts=tuple(
            sorted(accepted_owner_coverage_debts, key=lambda owner: owner.key)
        ),
    )


def _format_violation(violation: Violation) -> str:
    location = ""
    if violation.path is not None:
        location = violation.path
        if violation.line is not None:
            location += f":{violation.line}"
        location += ": "
    return f"{location}{violation.rule}: {violation.message}"


def _parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=ROOT)
    parser.add_argument("--policy", default=DEFAULT_POLICY)
    parser.add_argument(
        "--print-owner-inventory",
        action="append",
        default=[],
        metavar="PATH:ITEM",
        help="Print the exact retained-owner field inventory digest and exit.",
    )
    parser.add_argument(
        "--print-migrated-state-reference-inventory",
        action="append",
        default=[],
        metavar="PATH:ITEM",
        help="Print the exact migrated-state production-reference digest and exit.",
    )
    parser.add_argument(
        "--print-generic-element-state-access-reference-inventory",
        action="store_true",
        help="Print the exact production generic element-state access digest and exit.",
    )
    parser.add_argument(
        "--print-universal-element-dispatch-access-reference-inventory",
        action="store_true",
        help="Print the exact production universal element-dispatch access digest and exit.",
    )
    parser.add_argument(
        "--require-zero-debt",
        action="store_true",
        help="Fail while any exact temporary debt entry still matches production source.",
    )
    return parser


def _print_owner_inventories(root: Path, coordinates: Sequence[str]) -> None:
    for coordinate in coordinates:
        path_value, separator, item_value = coordinate.rpartition(":")
        if not separator or not path_value or _IDENTIFIER_RE.fullmatch(item_value) is None:
            raise PolicyError(
                "--print-owner-inventory must use canonical PATH:ITEM coordinates"
            )
        relative = _exact_repo_path(path_value, field="--print-owner-inventory path")
        item_name = item_value.removeprefix("r#")
        source = _resolve_inside_root(root, relative).read_text(encoding="utf-8")
        unit = parse_rust(relative, source)
        items = unit.items.get(item_name, ())
        if len(items) != 1:
            raise PolicyError(
                f"--print-owner-inventory must resolve exactly one item: "
                f"{relative}:{item_name}"
            )
        print(
            f"{relative}:{item_name} "
            f"{retained_owner_inventory_sha256(items[0])}"
        )


def _print_migrated_state_reference_inventories(
    root: Path,
    policy: Policy,
    coordinates: Sequence[str],
) -> None:
    inventories = migrated_element_state_reference_inventory_sha256(root, policy)
    by_label = {key.label: digest for key, digest in inventories.items()}
    for coordinate in coordinates:
        path_value, separator, item_value = coordinate.rpartition(":")
        if not separator or not path_value or _IDENTIFIER_RE.fullmatch(item_value) is None:
            raise PolicyError(
                "--print-migrated-state-reference-inventory must use canonical "
                "PATH:ITEM coordinates"
            )
        relative = _exact_repo_path(
            path_value,
            field="--print-migrated-state-reference-inventory path",
        )
        label = f"{relative}:{item_value.removeprefix('r#')}"
        digest = by_label.get(label)
        if digest is None:
            raise PolicyError(
                "--print-migrated-state-reference-inventory must name one configured "
                f"migrated state: {label}"
            )
        print(f"{label} {digest}")


def main(argv: Sequence[str] | None = None) -> int:
    args = _parser().parse_args(argv)
    root = args.root.resolve()
    try:
        if args.print_owner_inventory:
            _print_owner_inventories(root, args.print_owner_inventory)
            return 0
        policy_relative = _exact_repo_path(args.policy, field="--policy")
        policy_path = _resolve_inside_root(root, policy_relative)
        policy = load_policy(policy_path)
        if args.print_migrated_state_reference_inventory:
            _print_migrated_state_reference_inventories(
                root,
                policy,
                args.print_migrated_state_reference_inventory,
            )
            return 0
        if args.print_generic_element_state_access_reference_inventory:
            print(generic_element_state_access_reference_inventory_sha256(root, policy))
            return 0
        if args.print_universal_element_dispatch_access_reference_inventory:
            print(
                universal_element_dispatch_access_reference_inventory_sha256(root, policy)
            )
            return 0
        result = check_repository(root, policy, require_zero_debt=args.require_zero_debt)
    except (OSError, PolicyError, RustParseError, tomllib.TOMLDecodeError) as error:
        print(f"error: {error}", file=sys.stderr)
        return 2

    if result.violations:
        print(
            f"[code-retention-zones] FAIL: {len(result.violations)} violation(s)",
            file=sys.stderr,
        )
        for violation in result.violations:
            print(f"  - {_format_violation(violation)}", file=sys.stderr)
        return 1

    print(
        f"[code-retention-zones] ok: {result.retained_field_count} exact retained field(s); "
        f"{len(result.accepted_debts)} temporary debt item(s); "
        f"{result.retained_owner_count} retained owner(s); "
        f"{len(result.accepted_owner_coverage_debts)} owner coverage debt item(s); "
        f"{result.frame_local_allowance_count} exact frame-local panic allowance(s); "
        f"{result.migrated_element_state_count} migrated element state(s) absent from legacy "
        f"generic access and TypeId dispatch with exact production reference inventories across "
        f"{result.migrated_element_state_file_count} production Rust file(s); "
        f"{result.generic_element_state_boundary_count} generic element-state boundary(s) with "
        f"an exact access-reference inventory across "
        f"{result.generic_element_state_access_file_count} production Rust file(s); "
        f"{result.universal_element_dispatch_access_definition_count} universal element-dispatch "
        f"definition(s) with an exact reference inventory across "
        f"{result.universal_element_dispatch_access_file_count} production Rust file(s); "
        f"{result.removed_identifier_count} removed identifier(s) absent from "
        f"{result.production_rust_file_count} production Rust file(s)"
    )
    for debt in result.accepted_debts:
        print(
            f"  DEBT {debt.selector.label} [{', '.join(debt.hazards)}]: {debt.reason}"
        )
    fully_analyzed_by_owner = _owner_fully_analyzed_fields(policy)
    for owner in result.accepted_owner_coverage_debts:
        print(
            f"  COVERAGE-DEBT {owner.key.label} "
            f"[{len(fully_analyzed_by_owner[owner.key])} fully analyzed]: "
            f"{owner.temporary_coverage_debt}"
        )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())


__all__ = [
    "CheckResult",
    "DefinitionReferenceInventoryPolicy",
    "Finding",
    "ForbiddenTokenSequence",
    "GenericElementStateAccessPolicy",
    "GenericElementStateBoundary",
    "MigratedElementState",
    "MigratedElementStatePolicy",
    "Policy",
    "PolicyError",
    "RustParseError",
    "Selector",
    "TrackedRustDefinition",
    "Violation",
    "canonical_type_signature",
    "check_repository",
    "generic_element_state_access_reference_inventory_sha256",
    "load_policy",
    "main",
    "migrated_element_state_reference_inventory_sha256",
    "parse_rust",
    "retained_owner_inventory_sha256",
    "universal_element_dispatch_access_reference_inventory_sha256",
]
