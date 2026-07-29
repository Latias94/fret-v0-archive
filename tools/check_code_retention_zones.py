#!/usr/bin/env python3
"""Enforce code-free retention and one-way element-state migrations in Rust source."""

from __future__ import annotations

import argparse
import hashlib
import os
import re
import sys
import tomllib
from collections import Counter
from dataclasses import dataclass
from pathlib import Path, PurePosixPath
from typing import Iterable, Sequence

from vnext.rust_source import mask_comments_literals_and_cfg_test_items
from vnext_mechanism_baseline.manifest_contract import (
    canonical_repo_relative_posix_path,
    resolve_repo_relative_path,
)
from vnext_mechanism_baseline.rust_tests import lex_rust


ROOT = Path(__file__).resolve().parent.parent
DEFAULT_POLICY = "tools/vnext/code_retention_zones.toml"

_IDENTIFIER_RE = re.compile(r"(?:r#)?[A-Za-z_][A-Za-z0-9_]*\Z")
_FIELD_RE = re.compile(
    r"(?:(?:r#)?[A-Za-z_][A-Za-z0-9_]*)(?:\.(?:(?:r#)?[A-Za-z_][A-Za-z0-9_]*|[0-9]+))?\Z"
)
_TOKEN_RE = re.compile(
    r"(?:r#)?[A-Za-z_][A-Za-z0-9_]*"
    r"|'[A-Za-z_][A-Za-z0-9_]*"
    r"|::|->|=>|\.\.=|\.\."
    r"|[0-9][A-Za-z0-9_.]*"
    r"|[^\s]"
)
_OPEN_TO_CLOSE = {"(": ")", "[": "]", "{": "}"}
_CLOSING = frozenset(_OPEN_TO_CLOSE.values())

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
# Exact immutable value types from pinned registry dependencies. Trust requires both this nominal
# path and Cargo provenance so a local module or dependency alias cannot impersonate the type.
_TRUSTED_EXTERNAL_VALUE_TYPES = {
    ("smol_str", "SmolStr"): ("smol_str", frozenset({"0.2"})),
}
_CORE_PRELUDE_GLOB_TYPES = frozenset(
    {"Option", "Result", "Send", "Sized", "Sync", "Unpin"}
)
_STD_PRELUDE_GLOB_TYPES = _CORE_PRELUDE_GLOB_TYPES | {"Box", "String", "Vec"}
_TRUSTED_TYPE_EXPORTS = {
    **{
        ("core", "prelude", version): _CORE_PRELUDE_GLOB_TYPES
        for version in ("rust_2015", "rust_2018", "rust_2021", "rust_2024", "v1")
    },
    **{
        ("std", "prelude", version): _STD_PRELUDE_GLOB_TYPES
        for version in ("rust_2015", "rust_2018", "rust_2021", "rust_2024", "v1")
    },
    ("alloc", "prelude", "v1"): frozenset({"Box", "String", "Vec"}),
    ("alloc", "borrow"): frozenset({"Cow"}),
    ("std", "borrow"): frozenset({"Cow"}),
    ("alloc", "boxed"): frozenset({"Box"}),
    ("std", "boxed"): frozenset({"Box"}),
    ("alloc", "collections"): frozenset(
        {"BTreeMap", "BTreeSet", "BinaryHeap", "LinkedList", "VecDeque"}
    ),
    ("std", "collections"): frozenset(
        {
            "BTreeMap",
            "BTreeSet",
            "BinaryHeap",
            "HashMap",
            "HashSet",
            "LinkedList",
            "VecDeque",
        }
    ),
    ("alloc", "collections", "binary_heap"): frozenset({"BinaryHeap"}),
    ("alloc", "collections", "btree_map"): frozenset({"BTreeMap"}),
    ("alloc", "collections", "btree_set"): frozenset({"BTreeSet"}),
    ("alloc", "collections", "linked_list"): frozenset({"LinkedList"}),
    ("alloc", "collections", "vec_deque"): frozenset({"VecDeque"}),
    ("std", "collections", "binary_heap"): frozenset({"BinaryHeap"}),
    ("std", "collections", "btree_map"): frozenset({"BTreeMap"}),
    ("std", "collections", "btree_set"): frozenset({"BTreeSet"}),
    ("std", "collections", "hash_map"): frozenset({"HashMap"}),
    ("std", "collections", "hash_set"): frozenset({"HashSet"}),
    ("std", "collections", "linked_list"): frozenset({"LinkedList"}),
    ("std", "collections", "vec_deque"): frozenset({"VecDeque"}),
    ("core", "marker"): frozenset({"PhantomData", "Send", "Sized", "Sync", "Unpin"}),
    ("std", "marker"): frozenset({"PhantomData", "Send", "Sized", "Sync", "Unpin"}),
    ("core", "cell"): frozenset({"RefCell"}),
    ("std", "cell"): frozenset({"RefCell"}),
    ("core", "ops"): frozenset({"Range", "RangeInclusive"}),
    ("std", "ops"): frozenset({"Range", "RangeInclusive"}),
    ("core", "option"): frozenset({"Option"}),
    ("std", "option"): frozenset({"Option"}),
    ("core", "result"): frozenset({"Result"}),
    ("std", "result"): frozenset({"Result"}),
    ("alloc", "rc"): frozenset({"Rc"}),
    ("std", "rc"): frozenset({"Rc"}),
    ("alloc", "string"): frozenset({"String"}),
    ("std", "string"): frozenset({"String"}),
    ("alloc", "sync"): frozenset({"Arc"}),
    ("std", "sync"): frozenset({"Arc", "Mutex"}),
    ("std", "sync", "atomic"): frozenset({"AtomicUsize"}),
    ("alloc", "vec"): frozenset({"Vec"}),
    ("std", "vec"): frozenset({"Vec"}),
    ("arrayvec",): frozenset({"ArrayVec"}),
    ("hashbrown",): frozenset({"HashMap", "HashSet"}),
    ("smallvec",): frozenset({"SmallVec"}),
}
_TRUSTED_TYPE_EXPORT_ROOTS = frozenset(path[0] for path in _TRUSTED_TYPE_EXPORTS)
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
_SHA256_RE = re.compile(r"[0-9a-f]{64}\Z")
class PolicyError(ValueError):
    """The policy cannot be interpreted safely."""


class RustParseError(ValueError):
    """A selected Rust source cannot be parsed by this source gate."""


@dataclass(frozen=True, order=True)
class Selector:
    path: str
    item: str
    field: str

    @property
    def label(self) -> str:
        return f"{self.path}:{self.item}.{self.field}"


@dataclass(frozen=True)
class Debt:
    selector: Selector
    type_signature: str
    hazards: tuple[str, ...]
    reason: str


@dataclass(frozen=True)
class FrameLocalAllowance:
    selector: Selector
    category: str
    type_signature: str
    hazards: tuple[str, ...]
    reason: str


@dataclass(frozen=True)
class SealedType:
    path: str
    item: str
    rust_paths: tuple[tuple[str, ...], ...]


@dataclass(frozen=True, order=True)
class RetainedOwnerKey:
    path: str
    item: str

    @property
    def label(self) -> str:
        return f"{self.path}:{self.item}"


@dataclass(frozen=True)
class RetainedOwner:
    key: RetainedOwnerKey
    rust_paths: tuple[tuple[str, ...], ...]
    field_inventory_sha256: str
    fully_analyzed_fields: tuple[str, ...]
    temporary_coverage_debt: str | None


@dataclass(frozen=True)
class RemovedSymbolPolicy:
    production_rust_roots: tuple[str, ...]
    identifiers: tuple[str, ...]


@dataclass(frozen=True)
class ForbiddenTokenSequence:
    path: str
    tokens: tuple[str, ...]
    reason: str


@dataclass(frozen=True)
class MigratedElementState:
    key: RetainedOwnerKey
    rust_paths: tuple[tuple[str, ...], ...]
    reference_inventory_sha256: str
    legacy_access_identifiers: tuple[str, ...]

    @property
    def label(self) -> str:
        return self.key.label


@dataclass(frozen=True)
class MigratedElementStatePolicy:
    production_rust_roots: tuple[str, ...]
    states: tuple[MigratedElementState, ...]


@dataclass(frozen=True)
class GenericElementStateBoundary:
    path: str
    allowed_state_key: RetainedOwnerKey | None
    allowed_state_rust_paths: tuple[tuple[str, ...], ...]
    access_identifiers: tuple[str, ...]


@dataclass(frozen=True)
class GenericElementStateAccessPolicy:
    production_rust_roots: tuple[str, ...]
    reference_inventory_sha256: str


@dataclass(frozen=True)
class IdentifierReferenceInventoryPolicy:
    production_rust_roots: tuple[str, ...]
    identifiers: tuple[str, ...]
    reference_inventory_sha256: str


@dataclass(frozen=True)
class Policy:
    retained_zones: tuple[Selector, ...]
    temporary_debts: tuple[Debt, ...]
    frame_local_allowances: tuple[FrameLocalAllowance, ...]
    sealed_types: tuple[SealedType, ...]
    retained_owners: tuple[RetainedOwner, ...]
    generic_element_state_access: GenericElementStateAccessPolicy
    generic_element_state_boundaries: tuple[GenericElementStateBoundary, ...]
    migrated_element_states: MigratedElementStatePolicy
    removed_symbols: RemovedSymbolPolicy
    forbidden_token_sequences: tuple[ForbiddenTokenSequence, ...]
    universal_element_dispatch_access: IdentifierReferenceInventoryPolicy


@dataclass(frozen=True)
class Violation:
    rule: str
    message: str
    path: str | None = None
    line: int | None = None


@dataclass(frozen=True)
class Finding:
    selector: Selector
    type_signature: str
    hazards: tuple[str, ...]
    line: int


@dataclass(frozen=True)
class CheckResult:
    violations: tuple[Violation, ...]
    accepted_debts: tuple[Debt, ...]
    retained_field_count: int
    frame_local_allowance_count: int
    production_rust_file_count: int
    removed_identifier_count: int
    migrated_element_state_file_count: int
    migrated_element_state_count: int
    generic_element_state_access_file_count: int
    generic_element_state_boundary_count: int
    universal_element_dispatch_access_file_count: int
    universal_element_dispatch_access_identifier_count: int
    retained_owner_count: int
    accepted_owner_coverage_debts: tuple[RetainedOwner, ...]


@dataclass(frozen=True)
class Token:
    text: str
    start: int
    line: int


@dataclass(frozen=True)
class Field:
    name: str
    tokens: tuple[Token, ...]
    line: int


@dataclass(frozen=True)
class RustItem:
    name: str
    kind: str
    generics: tuple[str, ...]
    fields: tuple[Field, ...]
    alias_tokens: tuple[Token, ...]
    line: int
    scope: tuple[int, ...]


@dataclass(frozen=True)
class RustUnit:
    path: str
    items: dict[str, tuple[RustItem, ...]]
    use_bindings_by_scope: dict[
        tuple[int, ...], dict[str, tuple[tuple[str, ...], ...]]
    ]
    use_globs_by_scope: dict[tuple[int, ...], tuple[tuple[str, ...], ...]]
    inline_module_names: dict[int, str]
    inline_module_scopes_by_path: dict[tuple[str, ...], tuple[int, ...]]
    declared_type_names_by_scope: dict[tuple[int, ...], frozenset[str]]
    declared_module_names_by_scope: dict[tuple[int, ...], frozenset[str]]


@dataclass(frozen=True)
class LexicalScopeLayer:
    scope: tuple[int, ...]
    bindings: dict[str, tuple[tuple[str, ...], ...]]
    globs: tuple[tuple[str, ...], ...]
    declared_type_names: frozenset[str]


@dataclass(frozen=True)
class LexicalResolution:
    paths: frozenset[tuple[str, ...]]
    unresolved: bool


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
    universal_dispatch_identifiers = _string_array(
        universal_dispatch_entry,
        "identifiers",
        context="universal_element_dispatch_access",
    )
    for identifier in universal_dispatch_identifiers:
        if identifier.startswith("r#") or _IDENTIFIER_RE.fullmatch(identifier) is None:
            raise PolicyError(
                "universal_element_dispatch_access.identifiers must contain canonical exact "
                "Rust identifiers"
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
    universal_dispatch_access = IdentifierReferenceInventoryPolicy(
        universal_dispatch_roots,
        universal_dispatch_identifiers,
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
        legacy_access_identifiers = _string_array(
            entry,
            "legacy_access_identifiers",
            context=context,
        )
        for identifier in legacy_access_identifiers:
            if identifier.startswith("r#") or _IDENTIFIER_RE.fullmatch(identifier) is None:
                raise PolicyError(
                    f"{context}.legacy_access_identifiers must contain canonical exact "
                    "Rust identifiers"
                )
        migrated_states.append(
            MigratedElementState(
                RetainedOwnerKey(source_path, item),
                rust_paths,
                reference_inventory_digest,
                legacy_access_identifiers,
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
        access_identifiers = _string_array(
            entry,
            "access_identifiers",
            context=context,
        )
        if not access_identifiers:
            raise PolicyError(f"{context}.access_identifiers must not be empty")
        for identifier in access_identifiers:
            if identifier.startswith("r#") or _IDENTIFIER_RE.fullmatch(identifier) is None:
                raise PolicyError(
                    f"{context}.access_identifiers must contain canonical exact Rust identifiers"
                )
        generic_boundaries.append(
            GenericElementStateBoundary(
                source_path,
                allowed_state_key,
                allowed_state_rust_paths,
                access_identifiers,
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
    generic_access = GenericElementStateAccessPolicy(
        generic_access_roots,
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


def _tokens(source: str) -> list[Token]:
    result: list[Token] = []
    line = 1
    cursor = 0
    for match in _TOKEN_RE.finditer(source):
        line += source.count("\n", cursor, match.start())
        result.append(Token(match.group(), match.start(), line))
        cursor = match.end()
    return result


def _delimiter_pairs(tokens: Sequence[Token], *, path: str) -> dict[int, int]:
    stack: list[tuple[str, int]] = []
    pairs: dict[int, int] = {}
    for index, token in enumerate(tokens):
        if token.text in _OPEN_TO_CLOSE:
            stack.append((_OPEN_TO_CLOSE[token.text], index))
        elif token.text in _CLOSING:
            if not stack or stack[-1][0] != token.text:
                raise RustParseError(f"{path}:{token.line}: mismatched delimiter {token.text!r}")
            _, opening = stack.pop()
            pairs[opening] = index
    if stack:
        expected, opening = stack[-1]
        token = tokens[opening]
        raise RustParseError(
            f"{path}:{token.line}: unterminated delimiter {token.text!r}; expected {expected!r}"
        )
    return pairs


def _angle_end(tokens: Sequence[Token], start: int, *, path: str) -> int:
    depth = 0
    for index in range(start, len(tokens)):
        if tokens[index].text == "<":
            depth += 1
        elif tokens[index].text == ">":
            depth -= 1
            if depth == 0:
                return index
    raise RustParseError(f"{path}:{tokens[start].line}: unterminated generic argument list")


def _split_top_level(tokens: Sequence[Token], separator: str) -> list[tuple[Token, ...]]:
    parts: list[tuple[Token, ...]] = []
    start = 0
    delimiter_stack: list[str] = []
    angle_depth = 0
    for index, token in enumerate(tokens):
        text = token.text
        if text in _OPEN_TO_CLOSE:
            delimiter_stack.append(_OPEN_TO_CLOSE[text])
        elif text in _CLOSING:
            if delimiter_stack and delimiter_stack[-1] == text:
                delimiter_stack.pop()
        elif not delimiter_stack and text == "<":
            angle_depth += 1
        elif not delimiter_stack and text == ">" and angle_depth:
            angle_depth -= 1
        elif text == separator and not delimiter_stack and angle_depth == 0:
            parts.append(tuple(tokens[start:index]))
            start = index + 1
    parts.append(tuple(tokens[start:]))
    return parts


def _strip_field_prefix(tokens: Sequence[Token]) -> tuple[Token, ...]:
    index = 0
    while index < len(tokens) and tokens[index].text == "#":
        if index + 1 >= len(tokens) or tokens[index + 1].text != "[":
            break
        depth = 1
        index += 2
        while index < len(tokens) and depth:
            depth += tokens[index].text == "["
            depth -= tokens[index].text == "]"
            index += 1
    if index < len(tokens) and tokens[index].text == "pub":
        index += 1
        if index < len(tokens) and tokens[index].text == "(":
            depth = 1
            index += 1
            while index < len(tokens) and depth:
                depth += tokens[index].text == "("
                depth -= tokens[index].text == ")"
                index += 1
    return tuple(tokens[index:])


def _named_fields(tokens: Sequence[Token], *, prefix: str = "") -> tuple[Field, ...]:
    fields: list[Field] = []
    for segment in _split_top_level(tokens, ","):
        segment = _strip_field_prefix(segment)
        if not segment:
            continue
        colon = next((index for index, token in enumerate(segment) if token.text == ":"), None)
        if colon is None or colon == 0 or colon + 1 >= len(segment):
            continue
        name_token = segment[colon - 1]
        if _IDENTIFIER_RE.fullmatch(name_token.text) is None:
            continue
        name = name_token.text.removeprefix("r#")
        fields.append(Field(prefix + name, tuple(segment[colon + 1 :]), name_token.line))
    return tuple(fields)


def _tuple_fields(tokens: Sequence[Token], *, prefix: str = "") -> tuple[Field, ...]:
    fields: list[Field] = []
    for index, segment in enumerate(_split_top_level(tokens, ",")):
        segment = _strip_field_prefix(segment)
        if segment:
            fields.append(Field(f"{prefix}{index}", segment, segment[0].line))
    return tuple(fields)


def _generic_parameters(tokens: Sequence[Token]) -> tuple[str, ...]:
    parameters: list[str] = []
    for segment in _split_top_level(tokens, ","):
        if not segment or segment[0].text.startswith("'"):
            continue
        if segment[0].text == "const":
            continue
        first = segment[0].text.removeprefix("r#")
        if _IDENTIFIER_RE.fullmatch(first):
            parameters.append(first)
    return tuple(parameters)


def _enum_fields(tokens: Sequence[Token]) -> tuple[Field, ...]:
    fields: list[Field] = []
    for variant in _split_top_level(tokens, ","):
        variant = _strip_field_prefix(variant)
        if not variant or _IDENTIFIER_RE.fullmatch(variant[0].text) is None:
            continue
        name = variant[0].text.removeprefix("r#")
        if len(variant) > 1 and variant[1].text == "(":
            fields.extend(_tuple_fields(variant[2:-1], prefix=f"{name}."))
        elif len(variant) > 1 and variant[1].text == "{":
            fields.extend(_named_fields(variant[2:-1], prefix=f"{name}."))
    return tuple(fields)


def _use_path(
    tokens: Sequence[Token],
    *,
    path: str,
) -> tuple[str, ...]:
    tokens = tuple(tokens)
    if tokens and tokens[0].text == "::":
        tokens = tokens[1:]
    if not tokens:
        raise RustParseError(f"{path}: empty use path")

    parts: list[str] = []
    for index, token in enumerate(tokens):
        if index % 2 == 0:
            if _IDENTIFIER_RE.fullmatch(token.text) is None:
                raise RustParseError(
                    f"{path}:{token.line}: unsupported token {token.text!r} in use path"
                )
            parts.append(token.text.removeprefix("r#"))
        elif token.text != "::":
            raise RustParseError(
                f"{path}:{token.line}: expected '::' in use path, found {token.text!r}"
            )
    if len(tokens) % 2 == 0:
        raise RustParseError(f"{path}:{tokens[-1].line}: use path must end in an identifier")
    return tuple(parts)


def _join_use_path(
    prefix: tuple[str, ...],
    suffix: tuple[str, ...],
    *,
    path: str,
    line: int,
) -> tuple[str, ...]:
    if not prefix:
        return suffix
    if suffix[0] == "self":
        return (*prefix, *suffix[1:])
    if suffix[0] in {"crate", "super"}:
        raise RustParseError(
            f"{path}:{line}: absolute or parent-relative use path cannot be nested under a group"
        )
    return (*prefix, *suffix)


def _parse_use_tree(
    tokens: Sequence[Token],
    *,
    prefix: tuple[str, ...],
    path: str,
) -> tuple[tuple[tuple[str, tuple[str, ...]], ...], tuple[tuple[str, ...], ...]]:
    tokens = tuple(tokens)
    if not tokens:
        return (), ()

    group_start = next((index for index, token in enumerate(tokens) if token.text == "{"), None)
    if group_start is not None:
        depth = 0
        group_end = None
        for index in range(group_start, len(tokens)):
            depth += tokens[index].text == "{"
            depth -= tokens[index].text == "}"
            if depth == 0:
                group_end = index
                break
        if group_end is None or group_end != len(tokens) - 1:
            raise RustParseError(
                f"{path}:{tokens[group_start].line}: grouped use tree must consume the whole branch"
            )
        base = tokens[:group_start]
        if base:
            if base[-1].text != "::":
                raise RustParseError(
                    f"{path}:{base[-1].line}: grouped use tree requires a preceding '::'"
                )
            base_path = _use_path(base[:-1], path=path)
            nested_prefix = _join_use_path(
                prefix,
                base_path,
                path=path,
                line=base[0].line,
            )
        else:
            nested_prefix = prefix

        bindings: list[tuple[str, tuple[str, ...]]] = []
        globs: list[tuple[str, ...]] = []
        for branch in _split_top_level(tokens[group_start + 1 : group_end], ","):
            branch_bindings, branch_globs = _parse_use_tree(
                branch,
                prefix=nested_prefix,
                path=path,
            )
            bindings.extend(branch_bindings)
            globs.extend(branch_globs)
        return tuple(bindings), tuple(globs)

    if tokens[-1].text == "*":
        if len(tokens) == 1:
            return (), (prefix,)
        if len(tokens) < 3 or tokens[-2].text != "::":
            raise RustParseError(
                f"{path}:{tokens[-1].line}: malformed glob use tree"
            )
        glob_path = _join_use_path(
            prefix,
            _use_path(tokens[:-2], path=path),
            path=path,
            line=tokens[0].line,
        )
        return (), (glob_path,)

    as_indices = [index for index, token in enumerate(tokens) if token.text == "as"]
    if len(as_indices) > 1:
        raise RustParseError(f"{path}:{tokens[0].line}: use tree has multiple 'as' clauses")
    if as_indices:
        as_index = as_indices[0]
        if as_index == 0 or as_index + 2 != len(tokens):
            raise RustParseError(f"{path}:{tokens[as_index].line}: malformed use rename")
        alias_token = tokens[as_index + 1]
        if _IDENTIFIER_RE.fullmatch(alias_token.text) is None:
            raise RustParseError(
                f"{path}:{alias_token.line}: use rename must end in one identifier"
            )
        alias = alias_token.text.removeprefix("r#")
        target_suffix = _use_path(tokens[:as_index], path=path)
    else:
        alias = ""
        target_suffix = _use_path(tokens, path=path)

    target = _join_use_path(
        prefix,
        target_suffix,
        path=path,
        line=tokens[0].line,
    )
    if not target:
        raise RustParseError(f"{path}:{tokens[0].line}: use tree resolves to an empty path")
    if not alias:
        alias = target[-1]
    if alias == "_":
        return (), ()
    return ((alias, target),), ()


def _brace_scopes(tokens: Sequence[Token], *, path: str) -> tuple[tuple[int, ...], ...]:
    stack: list[int] = []
    scopes: list[tuple[int, ...]] = []
    for index, token in enumerate(tokens):
        scopes.append(tuple(stack))
        if token.text == "{":
            stack.append(index)
        elif token.text == "}":
            if not stack:
                raise RustParseError(f"{path}:{token.line}: unmatched '}}'")
            stack.pop()
    if stack:
        token = tokens[stack[-1]]
        raise RustParseError(f"{path}:{token.line}: unmatched '{{'")
    return tuple(scopes)


def _use_imports_by_scope(
    tokens: Sequence[Token],
    *,
    path: str,
    scopes: Sequence[tuple[int, ...]] | None = None,
) -> tuple[
    dict[tuple[int, ...], dict[str, tuple[tuple[str, ...], ...]]],
    dict[tuple[int, ...], tuple[tuple[str, ...], ...]],
]:
    if scopes is None:
        scopes = _brace_scopes(tokens, path=path)
    collected: dict[tuple[int, ...], dict[str, set[tuple[str, ...]]]] = {}
    collected_globs: dict[tuple[int, ...], set[tuple[str, ...]]] = {}
    index = 0
    while index < len(tokens):
        text = tokens[index].text
        is_precise_capture = index + 1 < len(tokens) and tokens[index + 1].text == "<"
        if text == "use" and not is_precise_capture:
            delimiter_stack: list[str] = []
            terminator = None
            for scan in range(index + 1, len(tokens)):
                candidate = tokens[scan].text
                if candidate in _OPEN_TO_CLOSE:
                    delimiter_stack.append(_OPEN_TO_CLOSE[candidate])
                elif candidate in _CLOSING:
                    if not delimiter_stack or delimiter_stack[-1] != candidate:
                        raise RustParseError(
                            f"{path}:{tokens[scan].line}: mismatched delimiter in use declaration"
                        )
                    delimiter_stack.pop()
                elif candidate == ";" and not delimiter_stack:
                    terminator = scan
                    break
            if terminator is None:
                raise RustParseError(f"{path}:{tokens[index].line}: unterminated use declaration")
            scope = scopes[index]
            if any(token.text == "$" for token in tokens[index + 1 : terminator]):
                index = terminator + 1
                continue
            bindings, globs = _parse_use_tree(
                tokens[index + 1 : terminator],
                prefix=(),
                path=path,
            )
            scope_bindings = collected.setdefault(scope, {})
            for alias, target in bindings:
                scope_bindings.setdefault(alias, set()).add(target)
            collected_globs.setdefault(scope, set()).update(globs)
            index = terminator + 1
            continue
        index += 1
    return (
        {
            scope: {
                alias: tuple(sorted(targets))
                for alias, targets in sorted(bindings.items())
            }
            for scope, bindings in sorted(collected.items())
        },
        {
            scope: tuple(sorted(globs))
            for scope, globs in sorted(collected_globs.items())
        },
    )


def _inline_module_scope_names(tokens: Sequence[Token]) -> dict[int, str]:
    openings: dict[int, str] = {}
    for index, token in enumerate(tokens):
        if (
            token.text != "mod"
            or index + 2 >= len(tokens)
            or _IDENTIFIER_RE.fullmatch(tokens[index + 1].text) is None
        ):
            continue
        if tokens[index + 2].text == "{":
            openings[index + 2] = tokens[index + 1].text.removeprefix("r#")
    return openings


def _inline_module_scopes_by_path(
    inline_module_names: dict[int, str],
    scopes: Sequence[tuple[int, ...]],
) -> dict[tuple[str, ...], tuple[int, ...]]:
    return {
        (
            *(
                inline_module_names[parent]
                for parent in scopes[opening]
                if parent in inline_module_names
            ),
            name,
        ): (*scopes[opening], opening)
        for opening, name in inline_module_names.items()
    }


def _visible_scope_chain(
    inline_module_names: dict[int, str],
    scope: tuple[int, ...],
) -> tuple[tuple[int, ...], ...]:
    module_positions = [
        position
        for position, opening in enumerate(scope)
        if opening in inline_module_names
    ]
    first_visible_depth = module_positions[-1] + 1 if module_positions else 0
    return tuple(
        scope[:depth]
        for depth in range(len(scope), first_visible_depth - 1, -1)
    )


def _visible_scope_layers(
    unit: RustUnit,
    scope: tuple[int, ...],
) -> tuple[LexicalScopeLayer, ...]:
    return tuple(
        LexicalScopeLayer(
            visible_scope,
            unit.use_bindings_by_scope.get(visible_scope, {}),
            unit.use_globs_by_scope.get(visible_scope, ()),
            unit.declared_type_names_by_scope.get(visible_scope, frozenset()),
        )
        for visible_scope in _visible_scope_chain(unit.inline_module_names, scope)
    )


def _effective_bindings(
    layers: Sequence[LexicalScopeLayer],
    layer_index: int,
) -> dict[str, tuple[tuple[str, ...], ...]]:
    bindings: dict[str, tuple[tuple[str, ...], ...]] = {}
    for layer in reversed(layers[layer_index:]):
        bindings.update(layer.bindings)
    return bindings


def _declared_type_names_by_scope(
    tokens: Sequence[Token],
    scopes: Sequence[tuple[int, ...]],
) -> dict[tuple[int, ...], frozenset[str]]:
    names: dict[tuple[int, ...], set[str]] = {}
    item_kinds = frozenset({"enum", "mod", "struct", "trait", "type", "union"})
    for index, token in enumerate(tokens):
        if (
            token.text in item_kinds
            and index + 1 < len(tokens)
            and _IDENTIFIER_RE.fullmatch(tokens[index + 1].text) is not None
        ):
            names.setdefault(scopes[index], set()).add(
                tokens[index + 1].text.removeprefix("r#")
            )
            continue
        if (
            token.text == "extern"
            and index + 2 < len(tokens)
            and tokens[index + 1].text == "crate"
            and _IDENTIFIER_RE.fullmatch(tokens[index + 2].text) is not None
        ):
            alias = tokens[index + 2].text.removeprefix("r#")
            if (
                index + 4 < len(tokens)
                and tokens[index + 3].text == "as"
                and _IDENTIFIER_RE.fullmatch(tokens[index + 4].text) is not None
            ):
                alias = tokens[index + 4].text.removeprefix("r#")
            if alias != "_":
                names.setdefault(scopes[index], set()).add(alias)
    return {
        scope: frozenset(sorted(scope_names))
        for scope, scope_names in sorted(names.items())
    }


def _declared_module_names_by_scope(
    tokens: Sequence[Token],
    scopes: Sequence[tuple[int, ...]],
) -> dict[tuple[int, ...], frozenset[str]]:
    names: dict[tuple[int, ...], set[str]] = {}
    for index, token in enumerate(tokens):
        if (
            token.text == "mod"
            and index + 1 < len(tokens)
            and _IDENTIFIER_RE.fullmatch(tokens[index + 1].text) is not None
        ):
            names.setdefault(scopes[index], set()).add(
                tokens[index + 1].text.removeprefix("r#")
            )
    return {
        scope: frozenset(sorted(scope_names))
        for scope, scope_names in sorted(names.items())
    }


def _resolve_use_path(
    type_path: tuple[str, ...],
    bindings: dict[str, tuple[tuple[str, ...], ...]],
    *,
    resolving: frozenset[str] = frozenset(),
) -> frozenset[tuple[str, ...]]:
    if not type_path:
        return frozenset()
    alias = type_path[0]
    targets = bindings.get(alias)
    if targets is None:
        return frozenset((type_path,))
    if alias in resolving:
        return frozenset()

    resolved: set[tuple[str, ...]] = set()
    next_resolving = resolving | {alias}
    for target in targets:
        combined = (*target, *type_path[1:])
        resolved.update(
            _resolve_use_path(combined, bindings, resolving=next_resolving)
        )
    return frozenset(resolved)


def _trait_impl_targets(
    tokens: Sequence[Token],
    *,
    path: str,
    scopes: Sequence[tuple[int, ...]] | None = None,
) -> frozenset[
    tuple[tuple[str, ...], tuple[str, ...], tuple[int, ...]]
]:
    if scopes is None:
        scopes = _brace_scopes(tokens, path=path)
    implementations: set[
        tuple[tuple[str, ...], tuple[str, ...], tuple[int, ...]]
    ] = set()
    for index, token in enumerate(tokens):
        if token.text != "impl":
            continue
        cursor = index + 1
        if cursor < len(tokens) and tokens[cursor].text == "<":
            depth = 0
            while cursor < len(tokens):
                depth += tokens[cursor].text == "<"
                depth -= tokens[cursor].text == ">"
                cursor += 1
                if depth == 0:
                    break

        angle_depth = 0
        delimiter_depth = 0
        for_index = None
        end = None
        for scan in range(cursor, len(tokens)):
            text = tokens[scan].text
            if text in {"(", "["}:
                delimiter_depth += 1
            elif text in {")", "]"} and delimiter_depth:
                delimiter_depth -= 1
            elif not delimiter_depth and text == "<":
                angle_depth += 1
            elif not delimiter_depth and text == ">" and angle_depth:
                angle_depth -= 1
            elif not delimiter_depth and angle_depth == 0 and text == "for":
                for_index = scan
                break
            elif not delimiter_depth and angle_depth == 0 and text in {"{", ";"}:
                end = scan
                break
        if for_index is None or end is not None:
            continue
        trait_identifiers: list[str] = []
        angle_depth = 0
        delimiter_depth = 0
        for candidate in tokens[cursor:for_index]:
            text = candidate.text
            if text in {"(", "["}:
                delimiter_depth += 1
            elif text in {")", "]"} and delimiter_depth:
                delimiter_depth -= 1
            elif not delimiter_depth and text == "<":
                angle_depth += 1
            elif not delimiter_depth and text == ">" and angle_depth:
                angle_depth -= 1
            elif (
                not delimiter_depth
                and angle_depth == 0
                and _IDENTIFIER_RE.fullmatch(text)
            ):
                trait_identifiers.append(text.removeprefix("r#"))
        if not trait_identifiers:
            continue

        target_identifiers: list[str] = []
        for scan in range(for_index + 1, len(tokens)):
            text = tokens[scan].text
            if text in {"<", "where", "{"}:
                break
            if _IDENTIFIER_RE.fullmatch(text):
                target_identifiers.append(text.removeprefix("r#"))
        if target_identifiers:
            implementations.add(
                (
                    tuple(trait_identifiers),
                    tuple(target_identifiers),
                    scopes[index],
                )
            )
    return frozenset(implementations)


def parse_rust(path: str, source: str) -> RustUnit:
    try:
        lex_rust(source)
    except ValueError as error:
        raise RustParseError(f"{path}: {error}") from error
    masked = mask_comments_literals_and_cfg_test_items(source)
    tokens = _tokens(masked)
    pairs = _delimiter_pairs(tokens, path=path)
    scopes = _brace_scopes(tokens, path=path)
    items: dict[str, list[RustItem]] = {}

    for index, token in enumerate(tokens):
        if token.text not in {"struct", "enum", "type"} or index + 1 >= len(tokens):
            continue
        name_token = tokens[index + 1]
        if _IDENTIFIER_RE.fullmatch(name_token.text) is None:
            continue
        name = name_token.text.removeprefix("r#")
        cursor = index + 2
        generics: tuple[str, ...] = ()
        if cursor < len(tokens) and tokens[cursor].text == "<":
            end = _angle_end(tokens, cursor, path=path)
            generics = _generic_parameters(tokens[cursor + 1 : end])
            cursor = end + 1

        if token.text == "type":
            equals = None
            terminator = None
            delimiter_stack: list[str] = []
            angle_depth = 0
            for scan in range(cursor, len(tokens)):
                text = tokens[scan].text
                if text in _OPEN_TO_CLOSE:
                    delimiter_stack.append(_OPEN_TO_CLOSE[text])
                elif text in _CLOSING and delimiter_stack:
                    delimiter_stack.pop()
                elif not delimiter_stack and text == "<":
                    angle_depth += 1
                elif not delimiter_stack and text == ">" and angle_depth:
                    angle_depth -= 1
                elif not delimiter_stack and angle_depth == 0 and text == "=":
                    equals = scan
                elif not delimiter_stack and angle_depth == 0 and text == ";":
                    terminator = scan
                    break
                elif not delimiter_stack and angle_depth == 0 and text == "{" and equals is None:
                    break
            if equals is None or terminator is None or equals + 1 >= terminator:
                continue
            item = RustItem(
                name,
                "type",
                generics,
                (),
                tuple(tokens[equals + 1 : terminator]),
                name_token.line,
                scopes[index],
            )
            items.setdefault(name, []).append(item)
            continue

        body_index = None
        for scan in range(cursor, len(tokens)):
            if tokens[scan].text in {"{", "(", ";"}:
                body_index = scan
                break
        if body_index is None:
            raise RustParseError(f"{path}:{name_token.line}: missing body for {token.text} {name}")
        opening = tokens[body_index].text
        fields: tuple[Field, ...] = ()
        if opening in {"{", "("}:
            end = pairs[body_index]
            body = tokens[body_index + 1 : end]
            if token.text == "enum":
                fields = _enum_fields(body)
            elif opening == "{":
                fields = _named_fields(body)
            else:
                fields = _tuple_fields(body)
        item = RustItem(
            name,
            token.text,
            generics,
            fields,
            (),
            name_token.line,
            scopes[index],
        )
        items.setdefault(name, []).append(item)

    use_bindings_by_scope, use_globs_by_scope = _use_imports_by_scope(
        tokens,
        path=path,
        scopes=scopes,
    )
    declared_type_names_by_scope = _declared_type_names_by_scope(tokens, scopes)
    declared_module_names_by_scope = _declared_module_names_by_scope(tokens, scopes)
    inline_module_names = _inline_module_scope_names(tokens)
    return RustUnit(
        path,
        {name: tuple(entries) for name, entries in items.items()},
        use_bindings_by_scope,
        use_globs_by_scope,
        inline_module_names,
        _inline_module_scopes_by_path(inline_module_names, scopes),
        declared_type_names_by_scope,
        declared_module_names_by_scope,
    )


def canonical_type_signature(tokens: Sequence[Token]) -> str:
    return " ".join(token.text for token in tokens)


def retained_owner_inventory_sha256(item: RustItem) -> str:
    payload = "\n".join(
        f"{field.name}\0{canonical_type_signature(field.tokens)}" for field in item.fields
    )
    return hashlib.sha256(payload.encode("utf-8")).hexdigest()


def _crate_type_path(path: str, item: str) -> tuple[str, ...]:
    parts = PurePosixPath(path).parts
    try:
        src_index = max(index for index, part in enumerate(parts) if part == "src")
    except ValueError as error:
        raise PolicyError(f"Rust source path has no src component: {path!r}") from error
    source_parts = list(parts[src_index + 1 :])
    if not source_parts or not source_parts[-1].endswith(".rs"):
        raise PolicyError(f"Rust source path must end in .rs: {path!r}")
    filename = source_parts.pop()
    if filename not in {"lib.rs", "main.rs", "mod.rs"}:
        source_parts.append(filename.removesuffix(".rs"))
    return ("crate", *source_parts, item)


def _crate_source_root(path: str) -> str:
    parts = PurePosixPath(path).parts
    try:
        src_index = max(index for index, part in enumerate(parts) if part == "src")
    except ValueError as error:
        raise PolicyError(f"Rust source path has no src component: {path!r}") from error
    return PurePosixPath(*parts[: src_index + 1]).as_posix()


def _source_module_path(path: str) -> tuple[str, ...] | None:
    if "src" not in PurePosixPath(path).parts:
        return None
    return _crate_type_path(path, "__item__")[:-1]


def _scope_module_path(
    unit: RustUnit,
    scope: tuple[int, ...],
) -> tuple[str, ...] | None:
    source_module = _source_module_path(unit.path)
    if source_module is None:
        return None
    return (
        *source_module,
        *(
            unit.inline_module_names[opening]
            for opening in scope
            if opening in unit.inline_module_names
        ),
    )


def _external_crate_type_path(path: str, item: str) -> tuple[str, ...] | None:
    parts = PurePosixPath(path).parts
    try:
        src_index = max(index for index, part in enumerate(parts) if part == "src")
    except ValueError as error:
        raise PolicyError(f"Rust source path has no src component: {path!r}") from error
    if src_index == 0:
        return None
    local_path = _crate_type_path(path, item)
    crate_name = parts[src_index - 1].replace("-", "_")
    return (crate_name, *local_path[1:])


def _canonical_local_type_path(
    source_path: str,
    type_path: tuple[str, ...],
) -> tuple[str, ...] | None:
    if not type_path:
        return None
    if type_path[0] == "crate":
        return type_path

    module_path = list(_crate_type_path(source_path, "__item__")[:-1])
    cursor = 0
    if type_path[0] == "self":
        cursor = 1
    else:
        while cursor < len(type_path) and type_path[cursor] == "super":
            if len(module_path) == 1:
                return None
            module_path.pop()
            cursor += 1
        if cursor == 0:
            return None
    return (*module_path, *type_path[cursor:])


def _qualified_type_path(tokens: Sequence[Token], index: int) -> tuple[str, ...]:
    parts = [tokens[index].text.removeprefix("r#")]
    cursor = index
    while (
        cursor >= 2
        and tokens[cursor - 1].text == "::"
        and _IDENTIFIER_RE.fullmatch(tokens[cursor - 2].text) is not None
    ):
        parts.append(tokens[cursor - 2].text.removeprefix("r#"))
        cursor -= 2
    parts.reverse()
    return tuple(parts)


def _is_trusted_stable_container(
    type_path: tuple[str, ...],
) -> bool:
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


def _generic_arguments(tokens: Sequence[Token], index: int) -> tuple[tuple[Token, ...], ...]:
    if index + 1 >= len(tokens) or tokens[index + 1].text != "<":
        return ()
    depth = 0
    end = None
    for scan in range(index + 1, len(tokens)):
        if tokens[scan].text == "<":
            depth += 1
        elif tokens[scan].text == ">":
            depth -= 1
            if depth == 0:
                end = scan
                break
    if end is None:
        return ()
    return tuple(_split_top_level(tokens[index + 2 : end], ","))


def _substitute(
    tokens: Sequence[Token],
    substitutions: dict[str, tuple[Token, ...]],
) -> tuple[Token, ...]:
    result: list[Token] = []
    for token in tokens:
        replacement = substitutions.get(token.text.removeprefix("r#"))
        result.extend(replacement if replacement is not None else (token,))
    return tuple(result)


def _array_length_token_indexes(tokens: Sequence[Token]) -> frozenset[int]:
    """Return tokens that occur only inside an array-length const expression.

    Array lengths are values, not nominal types. Treating the identifier in
    ``[T; CAPACITY]`` as a type makes a fully sealed data product fail closed
    for the wrong reason; the element type ``T`` must still be analyzed.
    """

    delimiter_stack: list[tuple[str, bool]] = []
    ignored: set[int] = set()
    for index, token in enumerate(tokens):
        inside_array_length = any(in_length for _, in_length in delimiter_stack)
        if token.text in _OPEN_TO_CLOSE:
            if inside_array_length:
                ignored.add(index)
            delimiter_stack.append((_OPEN_TO_CLOSE[token.text], False))
            continue
        if token.text in _CLOSING:
            if inside_array_length:
                ignored.add(index)
            if delimiter_stack and delimiter_stack[-1][0] == token.text:
                delimiter_stack.pop()
            continue
        if token.text == ";" and delimiter_stack and delimiter_stack[-1][0] == "]":
            delimiter_stack[-1] = (
                delimiter_stack[-1][0],
                True,
            )
            continue
        if inside_array_length:
            ignored.add(index)
    return frozenset(ignored)


@dataclass(frozen=True)
class TypeDefinition:
    key: RetainedOwnerKey
    unit: RustUnit
    item: RustItem


@dataclass(frozen=True)
class ModuleImportSurface:
    path: str
    declared_type_names: frozenset[str]
    declared_module_names: frozenset[str]
    bindings: dict[str, tuple[tuple[str, ...], ...]]
    globs: tuple[tuple[str, ...], ...]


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


def _declared_rust_paths(
    sealed_types: Sequence[SealedType],
    retained_owners: Sequence[RetainedOwner],
    generic_element_state_boundaries: Sequence[GenericElementStateBoundary],
    migrated_element_states: Sequence[MigratedElementState],
) -> dict[RetainedOwnerKey, set[tuple[str, ...]]]:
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
    return declared_paths


class TypeGraph:
    def __init__(
        self,
        root: Path,
        units: dict[str, RustUnit],
        sealed_types: Sequence[SealedType],
        retained_owners: Sequence[RetainedOwner],
        generic_element_state_boundaries: Sequence[GenericElementStateBoundary],
        migrated_element_states: Sequence[MigratedElementState],
        drop_index: DropIndex,
    ) -> None:
        self.root = root.resolve()
        self.units = units
        self.sealed_keys = frozenset(
            RetainedOwnerKey(entry.path, entry.item) for entry in sealed_types
        )
        self.owner_keys = frozenset(owner.key for owner in retained_owners)
        self.drop_index = drop_index
        self._module_surface_cache: dict[
            tuple[str, tuple[str, ...]], tuple[ModuleImportSurface, ...]
        ] = {}
        self._rust_unit_cache: dict[str, RustUnit] = dict(units)
        self._scope_layer_cache: dict[
            tuple[str, tuple[int, ...]], tuple[LexicalScopeLayer, ...]
        ] = {}
        self._manifest_cache: dict[Path, dict[str, object] | None] = {}
        by_name: dict[str, list[TypeDefinition]] = {}
        for path, unit in units.items():
            for name, items in unit.items.items():
                for item in items:
                    by_name.setdefault(name, []).append(
                        TypeDefinition(RetainedOwnerKey(path, name), unit, item)
                    )
        self.by_name = {
            name: tuple(sorted(entries, key=lambda entry: (entry.key.path, entry.item.line)))
            for name, entries in by_name.items()
        }
        self.rust_paths = {}
        declared_paths = _declared_rust_paths(
            sealed_types,
            retained_owners,
            generic_element_state_boundaries,
            migrated_element_states,
        )
        for definitions in self.by_name.values():
            for definition in definitions:
                module_path = _scope_module_path(
                    definition.unit,
                    definition.item.scope,
                )
                local_path = (
                    (*module_path, definition.key.item)
                    if module_path is not None
                    else _crate_type_path(definition.key.path, definition.key.item)
                )
                paths = {local_path}
                external_root = _external_crate_type_path(
                    definition.key.path,
                    "__item__",
                )
                if external_root is not None:
                    paths.add((external_root[0], *local_path[1:]))
                paths.update(declared_paths.get(definition.key, ()))
                self.rust_paths[definition.key] = frozenset(paths)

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
        source_root = self.root / _crate_source_root(unit.path)
        manifest = self._manifest(source_root.parent / "Cargo.toml")
        if manifest is None:
            return False
        dependencies = manifest.get("dependencies", {})
        if not isinstance(dependencies, dict):
            return False
        dependency = dependencies.get(crate_name)
        if isinstance(dependency, dict) and dependency.get("workspace") is True:
            workspace_manifest = self._manifest(self.root / "Cargo.toml")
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

    def _module_source_paths(
        self,
        source_path: str,
        module_path: tuple[str, ...],
    ) -> tuple[Path, ...]:
        if not module_path or module_path[0] != "crate":
            return ()
        source_root = self.root / _crate_source_root(source_path)
        tail = module_path[1:]
        candidates = (
            (source_root / "lib.rs", source_root / "main.rs")
            if not tail
            else (
                source_root.joinpath(*tail).with_suffix(".rs"),
                source_root.joinpath(*tail, "mod.rs"),
            )
        )
        return tuple(candidate for candidate in candidates if candidate.is_file())

    def _module_surfaces(
        self,
        source_path: str,
        module_path: tuple[str, ...],
    ) -> tuple[ModuleImportSurface, ...]:
        key = (_crate_source_root(source_path), module_path)
        cached = self._module_surface_cache.get(key)
        if cached is not None:
            return cached

        candidates: list[Path] = list(
            self._module_source_paths(source_path, module_path)
        )
        for depth in range(len(module_path) - 1, 0, -1):
            candidates.extend(
                self._module_source_paths(source_path, module_path[:depth])
            )

        surfaces: list[ModuleImportSurface] = []
        for candidate in dict.fromkeys(candidates):
            relative = candidate.relative_to(self.root).as_posix()
            unit = self._rust_unit_cache.get(relative)
            if unit is None:
                unit = parse_rust(relative, candidate.read_text(encoding="utf-8"))
                self._rust_unit_cache[relative] = unit
            source_module = _source_module_path(relative)
            if source_module is None or module_path[: len(source_module)] != source_module:
                continue
            relative_module_path = module_path[len(source_module) :]
            if relative_module_path:
                scope = unit.inline_module_scopes_by_path.get(relative_module_path)
                if scope is None:
                    continue
            else:
                scope = ()
            surfaces.append(
                ModuleImportSurface(
                    relative,
                    unit.declared_type_names_by_scope.get(scope, frozenset()),
                    unit.declared_module_names_by_scope.get(scope, frozenset()),
                    unit.use_bindings_by_scope.get(scope, {}),
                    unit.use_globs_by_scope.get(scope, ()),
                )
            )
        result = tuple(surfaces)
        self._module_surface_cache[key] = result
        return result

    def _declared_relative_module_path(
        self,
        source_path: str,
        parent_module: tuple[str, ...],
        relative_path: tuple[str, ...],
    ) -> tuple[str, ...] | None:
        module_path = parent_module
        for segment in relative_path:
            surfaces = self._module_surfaces(source_path, module_path)
            if len(surfaces) != 1 or segment not in surfaces[0].declared_module_names:
                return None
            module_path = (*module_path, segment)
            if len(self._module_surfaces(source_path, module_path)) != 1:
                return None
        return module_path

    def _local_module_paths(
        self,
        source_path: str,
        import_path: tuple[str, ...],
    ) -> tuple[tuple[str, ...], ...]:
        if not import_path:
            return ()
        if _source_module_path(source_path) is None:
            return ()
        canonical = _canonical_local_type_path(source_path, import_path)
        if canonical is not None:
            return (
                (canonical,)
                if len(self._module_surfaces(source_path, canonical)) == 1
                else ()
            )

        external_path = _external_crate_type_path(source_path, "__item__")
        if external_path is not None and import_path[0] == external_path[0]:
            candidate = self._declared_relative_module_path(
                source_path,
                ("crate",),
                import_path[1:],
            )
            return (candidate,) if candidate is not None else ()

        current_module = _crate_type_path(source_path, "__item__")[:-1]
        candidates = {
            candidate
            for parent_module in (current_module, ("crate",))
            if (
                candidate := self._declared_relative_module_path(
                    source_path,
                    parent_module,
                    import_path,
                )
            )
            is not None
        }
        return tuple(sorted(candidates))

    def _normalize_imported_item_path(
        self,
        source_path: str,
        item_path: tuple[str, ...],
    ) -> tuple[tuple[str, ...], bool]:
        if not item_path:
            return (), True
        canonical = _canonical_local_type_path(source_path, item_path)
        if canonical is not None:
            return canonical, False

        external_path = _external_crate_type_path(source_path, "__item__")
        if external_path is not None and item_path[0] == external_path[0]:
            return ("crate", *item_path[1:]), False

        local_modules = self._local_module_paths(source_path, item_path[:-1])
        if len(local_modules) == 1:
            return (*local_modules[0], item_path[-1]), False
        if len(local_modules) > 1:
            return item_path, True
        return item_path, False

    def _resolve_module_name(
        self,
        source_path: str,
        module_path: tuple[str, ...],
        name: str,
        visiting: frozenset[tuple[str, tuple[str, ...], str]],
    ) -> tuple[frozenset[tuple[str, ...]], bool]:
        visit_key = (_crate_source_root(source_path), module_path, name)
        if visit_key in visiting:
            return frozenset(), True
        surfaces = self._module_surfaces(source_path, module_path)
        if len(surfaces) != 1:
            return frozenset(), True

        surface = surfaces[0]
        resolved: set[tuple[str, ...]] = set()
        unresolved = False
        if name in surface.declared_type_names:
            resolved.add((*module_path, name))
        if name in surface.bindings:
            imported = _resolve_use_path((name,), surface.bindings)
            if not imported:
                unresolved = True
            for item_path in imported:
                normalized, ambiguous = self._normalize_imported_item_path(
                    surface.path,
                    item_path,
                )
                resolved.add(normalized)
                unresolved |= ambiguous
        if resolved or unresolved:
            return frozenset(resolved), unresolved

        next_visiting = visiting | {visit_key}
        for glob in surface.globs:
            expanded_globs = _resolve_use_path(glob, surface.bindings)
            if len(expanded_globs) != 1:
                unresolved = True
            for expanded_glob in expanded_globs:
                nested, nested_unresolved = self._resolve_glob_name(
                    surface.path,
                    expanded_glob,
                    name,
                    next_visiting,
                )
                resolved.update(nested)
                unresolved |= nested_unresolved
        return frozenset(resolved), unresolved

    def _resolve_glob_name(
        self,
        source_path: str,
        glob_path: tuple[str, ...],
        name: str,
        visiting: frozenset[tuple[str, tuple[str, ...], str]],
    ) -> tuple[frozenset[tuple[str, ...]], bool]:
        if glob_path and glob_path[0] in _TRUSTED_TYPE_EXPORT_ROOTS:
            current_module = _source_module_path(source_path)
            if current_module is not None:
                current_surfaces = self._module_surfaces(source_path, current_module)
                if len(current_surfaces) != 1:
                    return frozenset(), True
                if glob_path[0] in current_surfaces[0].declared_type_names:
                    return frozenset(), True

        local_modules = self._local_module_paths(source_path, glob_path)
        if len(local_modules) == 1:
            return self._resolve_module_name(
                source_path,
                local_modules[0],
                name,
                visiting,
            )
        if len(local_modules) > 1:
            return frozenset(), True

        trusted_exports = _TRUSTED_TYPE_EXPORTS.get(glob_path)
        if trusted_exports is not None:
            if name in trusted_exports:
                return frozenset(((*glob_path, name),)), False
            return frozenset(), False
        return frozenset(), True

    def resolve_glob_name(
        self,
        unit: RustUnit,
        name: str,
        use_bindings: dict[str, tuple[tuple[str, ...], ...]],
        use_globs: tuple[tuple[str, ...], ...],
        trusted_root_shadows: frozenset[str] = frozenset(),
    ) -> tuple[frozenset[tuple[str, ...]], bool]:
        resolved: set[tuple[str, ...]] = set()
        unresolved = False
        for glob in use_globs:
            if glob and glob[0] in trusted_root_shadows:
                unresolved = True
                continue
            expanded_globs = _resolve_use_path(glob, use_bindings)
            if len(expanded_globs) != 1:
                unresolved = True
            for expanded_glob in expanded_globs:
                paths, path_unresolved = self._resolve_glob_name(
                    unit.path,
                    expanded_glob,
                    name,
                    frozenset(),
                )
                resolved.update(paths)
                unresolved |= path_unresolved
        return frozenset(resolved), unresolved

    def scope_layers(
        self,
        unit: RustUnit,
        scope: tuple[int, ...],
    ) -> tuple[LexicalScopeLayer, ...]:
        key = (unit.path, scope)
        cached = self._scope_layer_cache.get(key)
        if cached is None:
            cached = _visible_scope_layers(unit, scope)
            self._scope_layer_cache[key] = cached
        return cached

    @staticmethod
    def _trusted_root_shadows(
        layers: Sequence[LexicalScopeLayer],
        layer_index: int,
    ) -> frozenset[str]:
        shadows: set[str] = set()
        for name in _TRUSTED_TYPE_EXPORT_ROOTS:
            for layer in layers[layer_index:]:
                if name in layer.bindings:
                    break
                if name in layer.declared_type_names:
                    shadows.add(name)
                    break
        return frozenset(shadows)

    def resolve_lexical_paths(
        self,
        unit: RustUnit,
        type_path: tuple[str, ...],
        scope: tuple[int, ...] = (),
    ) -> LexicalResolution:
        if not type_path:
            return LexicalResolution(frozenset(), True)
        if type_path[0] in {"crate", "self", "super"}:
            return LexicalResolution(frozenset((type_path,)), False)

        name = type_path[0]
        layers = self.scope_layers(unit, scope)
        for layer_index, layer in enumerate(layers):
            has_declaration = name in layer.declared_type_names
            has_binding = name in layer.bindings
            if has_declaration or has_binding:
                paths: set[tuple[str, ...]] = set()
                if has_declaration:
                    module_path = _scope_module_path(unit, layer.scope)
                    if module_path is not None:
                        paths.add((*module_path, *type_path))
                if has_binding:
                    paths.update(
                        _resolve_use_path(
                            type_path,
                            _effective_bindings(layers, layer_index),
                        )
                    )
                return LexicalResolution(
                    frozenset(paths),
                    has_declaration == has_binding or len(paths) != 1,
                )

            if not layer.globs:
                continue
            effective_bindings = _effective_bindings(layers, layer_index)
            glob_paths, unresolved = self.resolve_glob_name(
                unit,
                name,
                effective_bindings,
                layer.globs,
                self._trusted_root_shadows(layers, layer_index),
            )
            resolved = frozenset(
                (*glob_path, *type_path[1:]) for glob_path in glob_paths
            )
            if resolved or unresolved:
                return LexicalResolution(
                    resolved,
                    unresolved or len(resolved) != 1,
                )

        return LexicalResolution(frozenset((type_path,)), False)

    def local_relative_type_path(
        self,
        source_path: str,
        type_path: tuple[str, ...],
    ) -> tuple[str, ...] | None:
        """Resolve a relative ``use child::Type`` path only when it names a local module."""

        if len(type_path) < 2 or type_path[0] in {"crate", "self", "super"}:
            return None
        current_module = _crate_type_path(source_path, "__item__")[:-1]
        candidate_module = self._declared_relative_module_path(
            source_path,
            current_module,
            type_path[:-1],
        )
        if candidate_module is None:
            return None
        return (*candidate_module, type_path[-1])

    def _expand_local_reexport_path(
        self,
        source_path: str,
        item_path: tuple[str, ...],
        visiting: frozenset[tuple[str, tuple[str, ...]]],
    ) -> tuple[frozenset[tuple[str, ...]], bool]:
        if _source_module_path(source_path) is None:
            return frozenset((item_path,)), True
        normalized, unresolved = self._normalize_imported_item_path(
            source_path,
            item_path,
        )
        paths = {normalized}
        if len(normalized) < 2 or normalized[0] != "crate":
            return frozenset(paths), unresolved

        visit_key = (_crate_source_root(source_path), normalized)
        if visit_key in visiting:
            return frozenset(paths), True
        module_path = normalized[:-1]
        surfaces = self._module_surfaces(source_path, module_path)
        if len(surfaces) != 1:
            return frozenset(paths), unresolved

        resolved, nested_unresolved = self._resolve_module_name(
            source_path,
            module_path,
            normalized[-1],
            frozenset(),
        )
        unresolved |= nested_unresolved
        next_visiting = visiting | {visit_key}
        for candidate in resolved:
            if candidate == normalized:
                continue
            nested, candidate_unresolved = self._expand_local_reexport_path(
                source_path,
                candidate,
                next_visiting,
            )
            paths.update(nested)
            unresolved |= candidate_unresolved
        return frozenset(paths), unresolved

    def resolve_reference_paths(
        self,
        unit: RustUnit,
        type_path: tuple[str, ...],
        scope: tuple[int, ...] = (),
    ) -> tuple[frozenset[tuple[str, ...]], bool]:
        """Resolve one source path to canonical identities without terminal-name guessing."""

        resolution = self.resolve_lexical_paths(unit, type_path, scope)
        resolved_paths = resolution.paths
        unresolved = resolution.unresolved or not resolved_paths
        paths: set[tuple[str, ...]] = set()

        for resolved_path in resolved_paths:
            if len(resolved_path) == 1:
                source_module = _scope_module_path(unit, scope)
                if source_module is not None:
                    paths.add((*source_module, resolved_path[0]))
                else:
                    unresolved = True
                continue
            expanded, expanded_unresolved = self._expand_local_reexport_path(
                unit.path,
                resolved_path,
                frozenset(),
            )
            paths.update(expanded)
            unresolved |= expanded_unresolved
        return frozenset(paths), unresolved

    def reference_matches(
        self,
        definition: TypeDefinition,
        unit: RustUnit,
        type_path: tuple[str, ...],
        scope: tuple[int, ...] = (),
    ) -> bool:
        paths, _ = self.resolve_reference_paths(unit, type_path, scope)
        return any(
            self.matches_rust_path(definition, unit.path, path) for path in paths
        )

    def matches_rust_path(
        self,
        definition: TypeDefinition,
        source_path: str,
        rust_path: tuple[str, ...],
    ) -> bool:
        if (
            rust_path[0] == "crate"
            and _crate_source_root(definition.key.path) != _crate_source_root(source_path)
        ):
            return False
        return rust_path in self.rust_paths[definition.key]

    def exact(self, key: RetainedOwnerKey) -> tuple[TypeDefinition, ...]:
        return tuple(
            definition
            for definition in self.by_name.get(key.item, ())
            if definition.key == key
        )

    def has_drop(self, definition: TypeDefinition) -> bool:
        return self.drop_index.contains(definition.key)


class TypeAnalyzer:
    def __init__(self, graph: TypeGraph, unit: RustUnit) -> None:
        self.graph = graph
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
        if self.graph.has_drop(definition):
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
            resolution = self.graph.resolve_lexical_paths(unit, source_path, scope)
            if resolution.unresolved or len(resolution.paths) != 1:
                hazards.add("ambiguous-import")
                continue
            qualified_path = next(iter(resolution.paths))
            name = qualified_path[-1]
            if qualified_path in _BORROWING_TYPE_PATHS:
                hazards.add("borrowed-reference")
            candidates = self.graph.by_name.get(name, ())
            sealed_candidates = tuple(
                definition
                for definition in candidates
                if definition.key in self.graph.sealed_keys
            )
            if len(qualified_path) > 1:
                canonical_path = _canonical_local_type_path(unit.path, qualified_path)
                match_paths = {qualified_path}
                if canonical_path is not None:
                    match_paths.add(canonical_path)
                else:
                    local_relative_path = self.graph.local_relative_type_path(
                        unit.path,
                        qualified_path,
                    )
                    if local_relative_path is not None:
                        match_paths.add(local_relative_path)
                path_candidates = tuple(
                    definition
                    for definition in candidates
                    if any(
                        self.graph.matches_rust_path(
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
                ) or self.graph.is_trusted_external_value_type(
                    unit,
                    qualified_path,
                ):
                    continue
                unknown_type = True
                continue

            definition = candidates[0]
            item = definition.item
            if self.graph.has_drop(definition):
                hazards.add("drop-glue")
            if definition.key in stack:
                continue
            if definition.key in self.graph.owner_keys and definition.key != root_key:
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
            nested_full = True if definition.key in self.graph.sealed_keys else full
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


def _resolve_inside_root(root: Path, relative: str) -> Path:
    candidate = resolve_repo_relative_path(root, relative)
    if candidate is None:
        raise PolicyError(f"source path escapes --root: {relative!r}")
    return candidate


def _production_rust_files(root: Path, roots: Sequence[str]) -> tuple[Path, ...]:
    root = root.resolve()
    files: set[Path] = set()

    def raise_walk_error(error: OSError) -> None:
        raise error

    for relative in roots:
        declared = root / relative
        if declared.is_symlink():
            raise PolicyError(f"production Rust root must not be a symlink: {relative!r}")
        production_root = _resolve_inside_root(root, relative)
        if not production_root.exists():
            raise PolicyError(f"production Rust root does not exist: {relative!r}")
        if not production_root.is_dir():
            raise PolicyError(f"production Rust root is not a directory: {relative!r}")

        for current, directories, filenames in os.walk(
            production_root,
            followlinks=False,
            onerror=raise_walk_error,
        ):
            current_path = Path(current)
            try:
                current_path.resolve().relative_to(production_root)
            except ValueError as error:
                raise PolicyError(
                    f"production Rust traversal escaped root {relative!r}: {current_path}"
                ) from error

            for name in (*directories, *filenames):
                candidate = current_path / name
                if not candidate.is_symlink():
                    continue
                try:
                    candidate.resolve().relative_to(production_root)
                except ValueError as error:
                    rendered = candidate.relative_to(root).as_posix()
                    raise PolicyError(
                        f"production Rust symlink escapes declared root: {rendered}"
                    ) from error
                rendered = candidate.relative_to(root).as_posix()
                raise PolicyError(
                    "production Rust traversal rejects symlinks to remain cycle-complete: "
                    f"{rendered}"
                )

            for name in filenames:
                if not name.endswith(".rs"):
                    continue
                candidate = current_path / name
                if candidate.is_file():
                    files.add(candidate.resolve())
    return tuple(sorted(files))


def _load_drop_index(root: Path, graph: TypeGraph) -> DropIndex:
    crate_roots = sorted({_crate_source_root(path) for path in graph.units})
    exact: set[tuple[str, tuple[str, ...]]] = set()
    ambiguous_terminals: set[tuple[str, str]] = set()
    resolved_root = root.resolve()

    for path in _production_rust_files(root, crate_roots):
        relative = path.relative_to(resolved_root).as_posix()
        source = path.read_text(encoding="utf-8")
        try:
            lex_rust(source)
        except ValueError as error:
            raise RustParseError(f"{relative}: {error}") from error
        masked = mask_comments_literals_and_cfg_test_items(source)
        tokens = _tokens(masked)
        scopes = _brace_scopes(tokens, path=relative)
        implementations = _trait_impl_targets(
            tokens,
            path=relative,
            scopes=scopes,
        )
        if not implementations:
            continue
        unit = parse_rust(relative, source)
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
    root: Path,
    policy: RemovedSymbolPolicy,
) -> tuple[tuple[Violation, ...], int]:
    if not policy.production_rust_roots:
        return (), 0
    files = _production_rust_files(root, policy.production_rust_roots)
    identifiers = frozenset(policy.identifiers)
    violations: list[Violation] = []
    root = root.resolve()
    for path in files:
        source = path.read_text(encoding="utf-8")
        if not any(identifier in source for identifier in identifiers):
            continue
        relative = path.relative_to(root).as_posix()
        try:
            lex_rust(source)
        except ValueError as error:
            raise RustParseError(f"{relative}: {error}") from error
        masked = mask_comments_literals_and_cfg_test_items(source)
        for token in _tokens(masked):
            identifier = token.text.removeprefix("r#")
            if identifier not in identifiers or _IDENTIFIER_RE.fullmatch(token.text) is None:
                continue
            violations.append(
                Violation(
                    "removed-production-rust-symbol",
                    f"removed Rust identifier {identifier!r} must not be reintroduced",
                    relative,
                    token.line,
                )
            )
    return tuple(violations), len(files)


def _call_end(
    tokens: Sequence[Token],
    callee_index: int,
    delimiter_pairs: dict[int, int],
    *,
    path: str,
) -> int | None:
    cursor = callee_index + 1
    if (
        cursor + 1 < len(tokens)
        and tokens[cursor].text == "::"
        and tokens[cursor + 1].text == "<"
    ):
        cursor = _angle_end(tokens, cursor + 1, path=path) + 1
    if cursor >= len(tokens) or tokens[cursor].text != "(":
        return None
    return delimiter_pairs[cursor]


def _call_mentions_definition(
    tokens: Sequence[Token],
    start: int,
    end: int,
    unit: RustUnit,
    graph: TypeGraph,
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
            matches = graph.reference_matches(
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
    graph: TypeGraph,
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
    # Alias declarations contain the canonical item token and are therefore inventoried at their
    # introduction point. Legacy calls through an alias remain covered by the call-site resolver.
    if identifier != definition.key.item:
        return False
    return _call_mentions_definition(
        tokens,
        index,
        index + 1,
        unit,
        graph,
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


def _resolved_terminal_matches(
    tokens: Sequence[Token],
    index: int,
    unit: RustUnit,
    graph: TypeGraph,
    terminals: frozenset[str],
    scope: tuple[int, ...],
) -> bool:
    reference_path = _qualified_type_path(tokens, index)
    resolved_paths, _ = graph.resolve_reference_paths(unit, reference_path, scope)
    return any(path and path[-1] in terminals for path in resolved_paths)


def _is_type_id_reference(
    tokens: Sequence[Token],
    index: int,
    unit: RustUnit,
    graph: TypeGraph,
    scope: tuple[int, ...],
) -> bool:
    reference_path = _qualified_type_path(tokens, index)
    resolved_paths, _ = graph.resolve_reference_paths(unit, reference_path, scope)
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
    graph: TypeGraph,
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
        and _is_type_id_reference(tokens, receiver_index, unit, graph, scope)
    )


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


def _migrated_element_state_violations(
    root: Path,
    policy: MigratedElementStatePolicy,
    graph: TypeGraph,
) -> tuple[tuple[Violation, ...], int, dict[RetainedOwnerKey, str]]:
    files = _production_rust_files(root, policy.production_rust_roots)
    definitions, definition_violations = _migrated_element_state_definitions(
        graph,
        policy,
    )
    violations = list(definition_violations)
    reference_entries: dict[RetainedOwnerKey, list[str]] = {
        state.key: [] for state in policy.states
    }
    root = root.resolve()

    for path in files:
        source = path.read_text(encoding="utf-8")
        relative = path.relative_to(root).as_posix()
        unit = parse_rust(relative, source)
        masked = mask_comments_literals_and_cfg_test_items(source)
        tokens = _tokens(masked)
        scopes = _brace_scopes(tokens, path=relative)
        delimiter_pairs = _delimiter_pairs(tokens, path=relative)
        reference_cache: dict[
            tuple[RetainedOwnerKey, tuple[int, ...], tuple[str, ...]], bool
        ] = {}

        for state in policy.states:
            definition = definitions.get(state.key)
            if definition is None:
                continue
            legacy_access_identifiers = frozenset(state.legacy_access_identifiers)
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
                    reference_entries[state.key].append(
                        _reference_inventory_entry(relative, tokens, index)
                    )

                call_end = _call_end(
                    tokens,
                    index,
                    delimiter_pairs,
                    path=relative,
                )
                if call_end is not None and (
                    identifier in legacy_access_identifiers
                    or _resolved_terminal_matches(
                        tokens,
                        index,
                        unit,
                        graph,
                        legacy_access_identifiers,
                        scopes[index],
                    )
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

    return tuple(violations), len(files), reference_inventories


def _generic_element_state_access_identifiers(
    boundaries: Sequence[GenericElementStateBoundary],
) -> frozenset[str]:
    return frozenset(
        identifier
        for boundary in boundaries
        for identifier in boundary.access_identifiers
    )


def _identifier_reference_inventory(
    root: Path,
    production_rust_roots: Sequence[str],
    identifiers: frozenset[str],
    graph: TypeGraph,
) -> tuple[str, int]:
    files = _production_rust_files(root, production_rust_roots)
    reference_entries: list[str] = []
    root = root.resolve()

    sources = {path: path.read_text(encoding="utf-8") for path in files}
    candidate_spellings = set(identifiers)
    parsed_units: dict[Path, RustUnit] = {}
    inspected_alias_sources: set[Path] = set()

    # Follow explicit use/re-export aliases to a fixed point. This keeps the source prefilter cheap
    # while ensuring a later call through an already accepted alias is still inventoried.
    while True:
        alias_sources = {
            path
            for path, source in sources.items()
            if path not in inspected_alias_sources
            and any(spelling in source for spelling in candidate_spellings)
        }
        if not alias_sources:
            break
        inspected_alias_sources.update(alias_sources)
        discovered_aliases: set[str] = set()
        for path in alias_sources:
            relative = path.relative_to(root).as_posix()
            unit = parsed_units.get(path)
            if unit is None:
                unit = parse_rust(relative, sources[path])
                parsed_units[path] = unit
            for scope, bindings in unit.use_bindings_by_scope.items():
                for alias in bindings:
                    resolved_paths, _ = graph.resolve_reference_paths(
                        unit,
                        (alias,),
                        scope,
                    )
                    if any(
                        resolved_path and resolved_path[-1] in identifiers
                        for resolved_path in resolved_paths
                    ):
                        discovered_aliases.add(alias)
        candidate_spellings.update(discovered_aliases)

    for path, source in sources.items():
        if not any(spelling in source for spelling in candidate_spellings):
            continue
        relative = path.relative_to(root).as_posix()
        unit = parsed_units.get(path)
        if unit is None:
            unit = parse_rust(relative, source)
            parsed_units[path] = unit
        tokens = _tokens(mask_comments_literals_and_cfg_test_items(source))
        scopes = _brace_scopes(tokens, path=relative)
        for index, token in enumerate(tokens):
            if _IDENTIFIER_RE.fullmatch(token.text) is None:
                continue
            identifier = token.text.removeprefix("r#")
            is_tracked_reference = identifier in identifiers or (
                identifier in candidate_spellings
                and _resolved_terminal_matches(
                    tokens,
                    index,
                    unit,
                    graph,
                    identifiers,
                    scopes[index],
                )
            )
            if is_tracked_reference:
                reference_entries.append(
                    _reference_inventory_entry(relative, tokens, index)
                )

    return _reference_inventory_sha256(reference_entries), len(files)


def _generic_element_state_access_reference_inventory(
    root: Path,
    policy: GenericElementStateAccessPolicy,
    boundaries: Sequence[GenericElementStateBoundary],
    graph: TypeGraph,
) -> tuple[str, int]:
    return _identifier_reference_inventory(
        root,
        policy.production_rust_roots,
        _generic_element_state_access_identifiers(boundaries),
        graph,
    )


def _generic_element_state_access_violations(
    root: Path,
    policy: GenericElementStateAccessPolicy,
    boundaries: Sequence[GenericElementStateBoundary],
    graph: TypeGraph,
) -> tuple[tuple[Violation, ...], int, str]:
    observed, file_count = _generic_element_state_access_reference_inventory(
        root,
        policy,
        boundaries,
        graph,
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
    root: Path,
    policy: IdentifierReferenceInventoryPolicy,
    graph: TypeGraph,
) -> tuple[tuple[Violation, ...], int, str]:
    observed, file_count = _identifier_reference_inventory(
        root,
        policy.production_rust_roots,
        frozenset(policy.identifiers),
        graph,
    )
    if observed == policy.reference_inventory_sha256:
        return (), file_count, observed
    return (
        (
            Violation(
                "universal-element-dispatch-access-reference-inventory-drift",
                "universal element dispatch access reference inventory drifted: "
                f"expected {policy.reference_inventory_sha256}, observed {observed}",
            ),
        ),
        file_count,
        observed,
    )


def _generic_element_state_boundary_violations(
    root: Path,
    boundaries: Sequence[GenericElementStateBoundary],
    graph: TypeGraph,
) -> tuple[Violation, ...]:
    violations: list[Violation] = []
    root = root.resolve()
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

        source_path = _resolve_inside_root(root, boundary.path)
        source = source_path.read_text(encoding="utf-8")
        unit = parse_rust(boundary.path, source)
        masked = mask_comments_literals_and_cfg_test_items(source)
        tokens = _tokens(masked)
        scopes = _brace_scopes(tokens, path=boundary.path)
        delimiter_pairs = _delimiter_pairs(tokens, path=boundary.path)
        access_identifiers = frozenset(boundary.access_identifiers)
        reference_cache: dict[
            tuple[RetainedOwnerKey, tuple[int, ...], tuple[str, ...]], bool
        ] = {}

        for index, token in enumerate(tokens):
            if _IDENTIFIER_RE.fullmatch(token.text) is None:
                continue
            identifier = token.text.removeprefix("r#")
            is_generic_access = identifier in access_identifiers or (
                _resolved_terminal_matches(
                    tokens,
                    index,
                    unit,
                    graph,
                    access_identifiers,
                    scopes[index],
                )
            )
            if not is_generic_access:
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


def _load_units(root: Path, policy: Policy) -> dict[str, RustUnit]:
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
    units: dict[str, RustUnit] = {}
    for relative in sorted(paths):
        path = _resolve_inside_root(root, relative)
        source = path.read_text(encoding="utf-8")
        units[relative] = parse_rust(relative, source)
    return units


def _forbidden_token_sequence_violations(
    root: Path,
    policies: Sequence[ForbiddenTokenSequence],
) -> tuple[Violation, ...]:
    violations: list[Violation] = []
    for policy in policies:
        source = _resolve_inside_root(root, policy.path).read_text(encoding="utf-8")
        tokens = lex_rust(mask_comments_literals_and_cfg_test_items(source))
        width = len(policy.tokens)
        for start in range(len(tokens) - width + 1):
            if tuple(token.text for token in tokens[start : start + width]) != policy.tokens:
                continue
            violations.append(
                Violation(
                    "forbidden-token-sequence",
                    f"{policy.reason}: {' '.join(policy.tokens)}",
                    policy.path,
                    source.count("\n", 0, tokens[start].start) + 1,
                )
            )
            break
    return tuple(violations)


def migrated_element_state_reference_inventory_sha256(
    root: Path,
    policy: Policy,
) -> dict[RetainedOwnerKey, str]:
    units = _load_units(root, policy)
    graph = TypeGraph(
        root,
        units,
        policy.sealed_types,
        policy.retained_owners,
        policy.generic_element_state_boundaries,
        policy.migrated_element_states.states,
        DropIndex(frozenset(), frozenset()),
    )
    graph.drop_index = _load_drop_index(root, graph)
    _, _, inventories = _migrated_element_state_violations(
        root,
        policy.migrated_element_states,
        graph,
    )
    return inventories


def generic_element_state_access_reference_inventory_sha256(
    root: Path,
    policy: Policy,
) -> str:
    units = _load_units(root, policy)
    graph = TypeGraph(
        root,
        units,
        policy.sealed_types,
        policy.retained_owners,
        policy.generic_element_state_boundaries,
        policy.migrated_element_states.states,
        DropIndex(frozenset(), frozenset()),
    )
    digest, _ = _generic_element_state_access_reference_inventory(
        root,
        policy.generic_element_state_access,
        policy.generic_element_state_boundaries,
        graph,
    )
    return digest


def universal_element_dispatch_access_reference_inventory_sha256(
    root: Path,
    policy: Policy,
) -> str:
    units = _load_units(root, policy)
    graph = TypeGraph(
        root,
        units,
        policy.sealed_types,
        policy.retained_owners,
        policy.generic_element_state_boundaries,
        policy.migrated_element_states.states,
        DropIndex(frozenset(), frozenset()),
    )
    digest, _ = _identifier_reference_inventory(
        root,
        policy.universal_element_dispatch_access.production_rust_roots,
        frozenset(policy.universal_element_dispatch_access.identifiers),
        graph,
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


def _sealed_type_violations(graph: TypeGraph, policy: Policy) -> list[Violation]:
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
    graph: TypeGraph,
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
    units = _load_units(root, policy)
    graph = TypeGraph(
        root,
        units,
        policy.sealed_types,
        policy.retained_owners,
        policy.generic_element_state_boundaries,
        policy.migrated_element_states.states,
        DropIndex(frozenset(), frozenset()),
    )
    graph.drop_index = _load_drop_index(root, graph)
    violations: list[Violation] = []
    violations.extend(
        _forbidden_token_sequence_violations(root, policy.forbidden_token_sequences)
    )
    removed_symbol_violations, production_rust_file_count = _removed_symbol_violations(
        root,
        policy.removed_symbols,
    )
    violations.extend(removed_symbol_violations)
    violations.extend(
        _generic_element_state_boundary_violations(
            root,
            policy.generic_element_state_boundaries,
            graph,
        )
    )
    (
        generic_access_violations,
        generic_element_state_access_file_count,
        _generic_element_state_access_reference_inventory_digest,
    ) = _generic_element_state_access_violations(
        root,
        policy.generic_element_state_access,
        policy.generic_element_state_boundaries,
        graph,
    )
    violations.extend(generic_access_violations)
    (
        universal_dispatch_access_violations,
        universal_element_dispatch_access_file_count,
        _universal_element_dispatch_access_reference_inventory_digest,
    ) = _universal_element_dispatch_access_violations(
        root,
        policy.universal_element_dispatch_access,
        graph,
    )
    violations.extend(universal_dispatch_access_violations)
    (
        migrated_element_state_violations,
        migrated_element_state_file_count,
        _migrated_element_state_reference_inventories,
    ) = _migrated_element_state_violations(
        root,
        policy.migrated_element_states,
        graph,
    )
    violations.extend(migrated_element_state_violations)
    violations.extend(_sealed_type_violations(graph, policy))
    fully_analyzed_by_owner = _owner_fully_analyzed_fields(policy)
    (
        owner_violations,
        findings,
        accepted_owner_coverage_debts,
        analyzed_owner_fields,
    ) = _retained_owner_findings(
        graph,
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
        hazards = TypeAnalyzer(graph, units[selector.path]).analyze(field.tokens, item)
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
        hazards = TypeAnalyzer(graph, units[allowance.selector.path]).analyze(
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
        universal_element_dispatch_access_identifier_count=len(
            policy.universal_element_dispatch_access.identifiers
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
        f"{result.universal_element_dispatch_access_identifier_count} universal element-dispatch "
        f"access identifier(s) with an exact reference inventory across "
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
    "Finding",
    "ForbiddenTokenSequence",
    "GenericElementStateAccessPolicy",
    "GenericElementStateBoundary",
    "IdentifierReferenceInventoryPolicy",
    "MigratedElementState",
    "MigratedElementStatePolicy",
    "Policy",
    "PolicyError",
    "RustParseError",
    "Selector",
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
