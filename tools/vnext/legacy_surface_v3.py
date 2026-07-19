"""Active semantic scanner for the vNext legacy-surface retirement gate.

The v2 scanner remains frozen in ``tools/_legacy_surface_policy.py`` because its output is
immutable baseline evidence. This module owns the active v3 comparison contract: it projects
authorized callsites from a trusted compare commit through the narrow U7 host-shape rewrite.
"""

from __future__ import annotations

import hashlib
import inspect
import json
import re
import subprocess
import tempfile
from bisect import bisect_right
from collections import Counter
from contextlib import contextmanager
from dataclasses import dataclass
from pathlib import Path
from typing import Any, Iterable, Iterator, Mapping, Sequence

import tomllib

from vnext import rust_source
from vnext.rust_source import (
    mask_cfg_test_items,
    mask_comments_literals_and_cfg_test_items,
)


SCANNER_CONTRACT_VERSION = 3
CONTRACT_RELATIVE_PATH = Path("tools/vnext/legacy_surface_active.toml")
CHECKPOINT_LEDGER_RELATIVE_PATH = Path(
    "tools/vnext/legacy_surface_v3_allowance.toml"
)
PACKAGE_DISPOSITION_RELATIVE_PATH = Path("tools/vnext/package_disposition.toml")
TRANSITION_ID = "u7-concrete-application-host-shape"
ACTIVE_CONTRACT_SCHEMA_VERSION = 2
CHECKPOINT_LEDGER_SCHEMA_VERSION = 1
PENDING_TRANSITION_MODE = "pending-transition"
CHECKPOINT_MODE = "checkpoint"
MIN_CONTEXT_TOKENS_EACH_SIDE = 2
TRANSITION_ANCHOR_TOKENS_EACH_SIDE = 3
CHECKPOINT_CONTEXT_TOKENS_EACH_SIDE = 8
MAX_DECLARATION_HEADER_TOKENS = 1024

# The pending U7 commit is the only point where a retired callsite may change
# ownership before the v3 checkpoint freezes its exact destination. Each domain
# is deliberately smaller than a crate-wide or rule-wide pool.
_TRANSITION_RELOCATION_DOMAINS = (
    (
        "application-global-service-owner",
        frozenset(
            {
                ("crates/fret-app", "state.global-api"),
                ("crates/fret-runtime", "state.global-api"),
            }
        ),
    ),
    (
        "component-child-bound-owner",
        frozenset(
            {
                ("ecosystem/fret", "authoring.into-ui-element"),
                ("ecosystem/fret-genui-shadcn", "authoring.into-ui-element"),
                ("ecosystem/fret-ui-kit", "authoring.into-ui-element"),
                ("ecosystem/fret-ui-shadcn", "authoring.into-ui-element"),
            }
        ),
    ),
    (
        "fret-app-model-store-owner",
        frozenset({("crates/fret-app", "state.model-store")}),
    ),
)

# Cross-rule capacity is never shared implicitly. These one-time U7 rewrites name
# the exact source cells and cap each destination group independently. The final
# checkpoint freezes the resulting callsites by fingerprint.
_TRANSITION_REWRITE_DOMAINS = (
    (
        "cookbook-host-free-child",
        frozenset(
            {
                ("apps/fret-cookbook", "authoring.into-ui-element"),
                ("apps/fret-cookbook", "host.element-context-generic"),
            }
        ),
        (
            (
                "ui-child",
                frozenset({("apps/fret-cookbook", "authoring.ui-child")}),
                10,
            ),
        ),
    ),
    (
        "examples-action-model-capability",
        frozenset(
            {
                ("apps/fret-examples", "host.ui-host"),
                ("apps/fret-examples", "state.model-store"),
            }
        ),
        (
            (
                "typed-model",
                frozenset({("apps/fret-examples", "state.model")}),
                22,
            ),
        ),
    ),
    (
        "ui-runtime-and-action-model-owners",
        frozenset({("crates/fret-ui", "state.model-store")}),
        (
            (
                "runtime-model-store",
                frozenset({("crates/fret-runtime", "state.model-store")}),
                7,
            ),
            (
                "typed-action-models",
                frozenset(
                    {
                        ("crates/fret-ui", "state.model"),
                        ("crates/fret-ui", "state.weak-model"),
                    }
                ),
                9,
            ),
        ),
    ),
    (
        "mutation-action-model-capability",
        frozenset(
            {
                ("ecosystem/fret-mutation", "host.element-context-generic"),
                ("ecosystem/fret-mutation", "host.ui-host"),
                ("ecosystem/fret-mutation", "state.model-store"),
            }
        ),
        (
            (
                "typed-model",
                frozenset({("ecosystem/fret-mutation", "state.model")}),
                10,
            ),
        ),
    ),
    (
        "node-action-model-capability",
        frozenset(
            {
                ("ecosystem/fret-node", "host.ui-host"),
                ("ecosystem/fret-node", "state.model-store"),
            }
        ),
        (
            (
                "typed-model",
                frozenset({("ecosystem/fret-node", "state.model")}),
                9,
            ),
        ),
    ),
    (
        "editor-action-model-capability",
        frozenset({("ecosystem/fret-ui-editor", "state.model-store")}),
        (
            (
                "typed-model",
                frozenset({("ecosystem/fret-ui-editor", "state.model")}),
                1,
            ),
        ),
    ),
    (
        "ui-kit-action-model-capability",
        frozenset(
            {
                ("ecosystem/fret-ui-kit", "host.ui-host"),
                ("ecosystem/fret-ui-kit", "state.model-store"),
            }
        ),
        (
            (
                "typed-model",
                frozenset({("ecosystem/fret-ui-kit", "state.model")}),
                12,
            ),
        ),
    ),
    (
        "shadcn-action-model-capability",
        frozenset({("ecosystem/fret-ui-shadcn", "state.model-store")}),
        (
            (
                "typed-model",
                frozenset({("ecosystem/fret-ui-shadcn", "state.model")}),
                1,
            ),
        ),
    ),
    (
        "facade-local-state-model-store",
        frozenset({("ecosystem/fret", "host.ui-host")}),
        (
            (
                "model-store",
                frozenset({("ecosystem/fret", "state.model-store")}),
                3,
            ),
        ),
    ),
    (
        "node-guide-concrete-render-context",
        frozenset(
            {
                ("docs", "compat.fret-app"),
                ("docs", "host.element-context-generic"),
            }
        ),
        (
            (
                "app-ui",
                frozenset({("docs", "authoring.app-ui")}),
                1,
            ),
        ),
    ),
)

# U7 removes host-generic propagation from the integrated UI mechanism crate.
# Ecosystem authoring adapters remain retirement work for later migration units.
_HOST_SHAPE_TRANSITION_ROOTS = frozenset({"crates/fret-ui"})

_ACTIVE_SELF_REFERENTIAL_GOVERNANCE_FILES = frozenset(
    {
        "docs/workstreams/fret-vnext-architecture-refactor-v1/EVIDENCE_AND_GATES.md",
        "docs/workstreams/fret-vnext-architecture-refactor-v1/TODO.md",
    }
)

_ACTIVE_POLICY_FIXTURE_FILES = frozenset(
    {
        "ecosystem/fret-imui/src/tests/models_text_lifecycle/harness.rs",
        "ecosystem/fret-ui-shadcn/tests/web_vs_fret_layout/harness.rs",
        "tools/examples_source_tree_policy/__init__.py",
        "tools/examples_source_tree_policy/advanced_helpers.py",
        "tools/examples_source_tree_policy/app_facing.py",
        "tools/examples_source_tree_policy/core_lanes.py",
        "tools/examples_source_tree_policy/gate.py",
        "tools/examples_source_tree_policy/grouped_state.py",
        "tools/examples_source_tree_policy/interop.py",
        "tools/examples_source_tree_policy/manual.py",
        "tools/examples_source_tree_policy/owner_split.py",
        "tools/examples_source_tree_policy/structural_lanes.py",
    }
)

_ACTIVE_EXCLUDED_POLICY_FILES = (
    _ACTIVE_SELF_REFERENTIAL_GOVERNANCE_FILES | _ACTIVE_POLICY_FIXTURE_FILES
)

# Rust literals are not API callsites except where the file is itself a source
# generator. The offset-preserving masks still remove cfg(test) assertions from
# this template owner while retaining the generated Rust programs.
_ACTIVE_LITERAL_BEARING_RUST_FILES = frozenset(
    {"crates/fretboard/src/scaffold/templates.rs"}
)

_TOKEN_RE = re.compile(
    r"'(?:[A-Za-z_][A-Za-z0-9_]*|_)"
    r"|[A-Za-z_][A-Za-z0-9_]*(?:-[A-Za-z_][A-Za-z0-9_]*)*"
    r"|::|->|=>|&&|\|\||==|!=|<=|>=|[^\s]"
)
_IDENTIFIER_RE = re.compile(r"[A-Za-z_][A-Za-z0-9_]*")
_CONTEXT_GENERIC_TYPES = frozenset({"ElementContext", "ElementContextAccess"})
_HOST_SHAPE_RULES = frozenset(
    {
        "authoring.into-ui-element",
        "host.element-context-generic",
        "host.ui-tree-generic",
        "host.widget-generic",
    }
)
_DECLARATION_TOKENS = frozenset(
    {"const", "enum", "fn", "macro_rules", "mod", "static", "struct", "trait", "type"}
)
_HOST_BOUND_DECLARATION_TOKENS = frozenset({"enum", "fn", "impl", "struct", "trait", "type"})


@dataclass(frozen=True)
class Token:
    value: str
    start: int
    end: int


@dataclass(frozen=True)
class ActiveCallsite:
    rule: str
    token_index: int
    owner: str
    line_no: int
    source: str
    host_shape: str | None
    transition_anchor: str | None


@dataclass(frozen=True)
class ActiveFile:
    root: str
    path: Path
    tokens: tuple[str, ...]
    callsites: tuple[ActiveCallsite, ...]


@dataclass(frozen=True)
class ActiveObservation:
    root: str
    path: Path
    rule: str
    count: int
    fingerprints: tuple[str, ...]
    line_no: int
    source: str


@dataclass(frozen=True)
class CheckpointRecord:
    baseline: int
    allowance: int
    baseline_fingerprints: tuple[str, ...]
    allowance_fingerprints: tuple[str, ...]


def _raw_tokens(source: str) -> list[Token]:
    return [Token(match.group(0), match.start(), match.end()) for match in _TOKEN_RE.finditer(source)]


def _next_token(tokens: Sequence[Token], index: int, value: str) -> int | None:
    candidate = index + 1
    if candidate < len(tokens) and tokens[candidate].value == value:
        return candidate
    return None


def _generic_end(tokens: Sequence[Token], angle_index: int) -> int | None:
    depth = 0
    for index in range(angle_index, len(tokens)):
        value = tokens[index].value
        if value == "<":
            depth += 1
        elif value == ">":
            depth -= 1
            if depth == 0:
                return index
    return None


def _top_level_generic_arguments(
    tokens: Sequence[Token], angle_index: int, end_index: int
) -> list[list[Token]]:
    arguments: list[list[Token]] = [[]]
    angle_depth = 0
    round_depth = 0
    square_depth = 0
    brace_depth = 0
    for token in tokens[angle_index + 1 : end_index]:
        value = token.value
        if value == "<":
            angle_depth += 1
        elif value == ">" and angle_depth:
            angle_depth -= 1
        elif value == "(":
            round_depth += 1
        elif value == ")" and round_depth:
            round_depth -= 1
        elif value == "[":
            square_depth += 1
        elif value == "]" and square_depth:
            square_depth -= 1
        elif value == "{":
            brace_depth += 1
        elif value == "}" and brace_depth:
            brace_depth -= 1
        if (
            value == ","
            and angle_depth == 0
            and round_depth == 0
            and square_depth == 0
            and brace_depth == 0
        ):
            arguments.append([])
        else:
            arguments[-1].append(token)
    return [argument for argument in arguments if argument]


def _is_lifetime_argument(argument: Sequence[Token]) -> bool:
    return len(argument) == 1 and argument[0].value.startswith("'")


def _element_context_has_host_argument(tokens: Sequence[Token], symbol_index: int) -> bool:
    angle_index = _next_token(tokens, symbol_index, "<")
    if angle_index is None:
        return False
    end_index = _generic_end(tokens, angle_index)
    if end_index is None:
        return True
    arguments = _top_level_generic_arguments(tokens, angle_index, end_index)
    return any(not _is_lifetime_argument(argument) for argument in arguments)


def _import_aliases(tokens: Sequence[Token], crate_name: str, item_name: str) -> set[str]:
    aliases: set[str] = set()
    for index, token in enumerate(tokens):
        if token.value != "use":
            continue
        end = index + 1
        while end < len(tokens) and tokens[end].value != ";":
            end += 1
        declaration = tokens[index + 1 : end]
        values = [token.value for token in declaration]
        if values[:1] == ["::"]:
            values = values[1:]
        if values[:2] != [crate_name, "::"]:
            continue
        tail = values[2:]
        candidates: list[list[str]] = []
        if tail[:1] == ["{"] and tail[-1:] == ["}"]:
            current: list[str] = []
            depth = 0
            for value in tail[1:-1]:
                if value == "{":
                    depth += 1
                elif value == "}" and depth:
                    depth -= 1
                if value == "," and depth == 0:
                    candidates.append(current)
                    current = []
                else:
                    current.append(value)
            candidates.append(current)
        else:
            candidates.append(tail)
        for candidate in candidates:
            if candidate == [item_name]:
                aliases.add(item_name)
            elif (
                len(candidate) == 3
                and candidate[:2] == [item_name, "as"]
                and _IDENTIFIER_RE.fullmatch(candidate[2])
            ):
                aliases.add(candidate[2])
    return aliases


def _matching_brace_ends(tokens: Sequence[Token]) -> dict[int, int]:
    stack: list[int] = []
    ends: dict[int, int] = {}
    for index, token in enumerate(tokens):
        if token.value == "{":
            stack.append(index)
        elif token.value == "}" and stack:
            ends[stack.pop()] = index
    return ends


def _declaration_spans(tokens: Sequence[Token]) -> list[tuple[int, int, int]]:
    spans: list[tuple[int, int, int]] = []
    brace_ends = _matching_brace_ends(tokens)
    for start, token in enumerate(tokens):
        if token.value not in _HOST_BOUND_DECLARATION_TOKENS:
            continue
        if token.value == "impl" and start and tokens[start - 1].value == "->":
            continue
        angle_depth = 0
        round_depth = 0
        square_depth = 0
        search_end = min(len(tokens), start + 1 + MAX_DECLARATION_HEADER_TOKENS)
        for header_end in range(start + 1, search_end):
            value = tokens[header_end].value
            if value == "<":
                angle_depth += 1
            elif value == ">" and angle_depth:
                angle_depth -= 1
            elif value == "(":
                round_depth += 1
            elif value == ")" and round_depth:
                round_depth -= 1
            elif value == "[":
                square_depth += 1
            elif value == "]" and square_depth:
                square_depth -= 1
            if angle_depth or round_depth or square_depth:
                continue
            if value == ";":
                spans.append((start, header_end, header_end))
                break
            if value == "{":
                spans.append(
                    (
                        start,
                        header_end,
                        brace_ends.get(header_end, header_end),
                    )
                )
                break
            if value == "}":
                break
    return spans


def _has_ui_host_bound(
    tokens: Sequence[Token],
    declaration_spans: Sequence[tuple[int, int, int]],
    parameter: str,
    symbol_index: int,
) -> bool:
    enclosing_headers = [
        (start, header_end)
        for start, header_end, declaration_end in declaration_spans
        if start <= symbol_index <= declaration_end
    ]
    for start, header_end in enclosing_headers:
        header = tokens[start : header_end + 1]
        for index, token in enumerate(header):
            if token.value != parameter or index + 1 >= len(header):
                continue
            if header[index + 1].value != ":":
                continue
            for candidate in header[index + 2 : index + 14]:
                if candidate.value == "UiHost":
                    return True
                if candidate.value in {",", "=", ";", "{"}:
                    break
    return False


def _argument_values(argument: Sequence[Token]) -> tuple[str, ...]:
    values = tuple(token.value for token in argument)
    return values[1:] if values[:1] == ("::",) else values


def _classify_host_argument(
    argument: Sequence[Token],
    all_tokens: Sequence[Token],
    declaration_spans: Sequence[tuple[int, int, int]],
    symbol_index: int,
    legacy_app_aliases: set[str],
    application_aliases: set[str],
) -> str:
    values = _argument_values(argument)
    if values == ("fret_app", "::", "App"):
        return "legacy-app"
    if values == ("fret_runtime", "::", "Application"):
        return "application"
    if len(values) == 1 and values[0] in legacy_app_aliases:
        return "legacy-app"
    if len(values) == 1 and values[0] in application_aliases:
        return "application"
    if (
        len(values) == 1
        and _IDENTIFIER_RE.fullmatch(values[0])
        and _has_ui_host_bound(
            all_tokens, declaration_spans, values[0], symbol_index
        )
    ):
        return f"legacy-generic:{values[0]}"
    return "other:" + " ".join(values)


def _host_shape_for_symbol(
    tokens: Sequence[Token],
    symbol_index: int,
    declaration_spans: Sequence[tuple[int, int, int]],
    legacy_app_aliases: set[str],
    application_aliases: set[str],
) -> str | None:
    angle_index = _next_token(tokens, symbol_index, "<")
    if angle_index is None:
        return None
    end_index = _generic_end(tokens, angle_index)
    if end_index is None:
        return "other:<unclosed>"
    arguments = [
        argument
        for argument in _top_level_generic_arguments(tokens, angle_index, end_index)
        if not _is_lifetime_argument(argument)
    ]
    if not arguments:
        return None
    if len(arguments) != 1:
        return "other:" + ",".join(" ".join(_argument_values(item)) for item in arguments)
    return _classify_host_argument(
        arguments[0],
        all_tokens=tokens,
        declaration_spans=declaration_spans,
        symbol_index=symbol_index,
        legacy_app_aliases=legacy_app_aliases,
        application_aliases=application_aliases,
    )


def _normalize_tokens(
    source: str,
    *,
    side: str,
    raw_tokens: Sequence[Token] | None = None,
    declaration_spans: Sequence[tuple[int, int, int]] | None = None,
) -> tuple[list[Token], dict[int, int]]:
    if side not in {"compare", "current"}:
        raise ValueError(f"unknown active scanner side: {side}")
    raw = list(raw_tokens) if raw_tokens is not None else _raw_tokens(source)
    legacy_app_aliases = _import_aliases(raw, "fret_app", "App")
    application_aliases = _import_aliases(raw, "fret_runtime", "Application")
    normalized: list[Token] = []
    origin_to_normalized: dict[int, int] = {}
    index = 0
    while index < len(raw):
        token = raw[index]
        value = token.value
        origin_to_normalized[token.start] = len(normalized)
        normalized.append(token)

        if value in _CONTEXT_GENERIC_TYPES:
            angle_index = _next_token(raw, index, "<")
            end_index = _generic_end(raw, angle_index) if angle_index is not None else None
            if angle_index is not None and end_index is not None:
                arguments = _top_level_generic_arguments(raw, angle_index, end_index)
                retained = [argument for argument in arguments if _is_lifetime_argument(argument)]
                if declaration_spans is None:
                    declaration_spans = _declaration_spans(raw)
                host_shape = _host_shape_for_symbol(
                    raw,
                    index,
                    declaration_spans,
                    legacy_app_aliases,
                    application_aliases,
                )
                declared_transition_shape = (
                    side == "compare"
                    and host_shape is not None
                    and host_shape.startswith("legacy-")
                ) or (side == "current" and host_shape == "application")
                if declared_transition_shape:
                    normalized.append(Token("<", raw[angle_index].start, raw[angle_index].end))
                    if retained:
                        lifetime = retained[0][0]
                        normalized.append(Token(lifetime.value, lifetime.start, lifetime.end))
                    normalized.append(Token(">", raw[end_index].start, raw[end_index].end))
                    for skipped in raw[angle_index : end_index + 1]:
                        origin_to_normalized.setdefault(skipped.start, len(normalized) - 1)
                    index = end_index + 1
                    continue
        index += 1
    return normalized, origin_to_normalized


def _transition_anchor(tokens: Sequence[Token], symbol_index: int) -> str | None:
    angle_index = _next_token(tokens, symbol_index, "<")
    if angle_index is None:
        return None
    end_index = _generic_end(tokens, angle_index)
    if end_index is None:
        return None
    before = [
        token.value
        for token in tokens[
            max(0, symbol_index - TRANSITION_ANCHOR_TOKENS_EACH_SIDE) : symbol_index
        ]
    ]
    after = [
        token.value
        for token in tokens[
            end_index + 1 : end_index + 1 + TRANSITION_ANCHOR_TOKENS_EACH_SIDE
        ]
    ]
    canonical = [*before, tokens[symbol_index].value, "<application>", *after]
    return " ".join(canonical)


def _owner_by_token(tokens: Sequence[Token]) -> list[str]:
    owners: list[str] = []
    owner = "<file>"
    for index, token in enumerate(tokens):
        if token.value in _DECLARATION_TOKENS:
            cursor = index + 1
            if token.value == "macro_rules" and cursor < len(tokens) and tokens[cursor].value == "!":
                cursor += 1
            while cursor < len(tokens) and not _IDENTIFIER_RE.fullmatch(tokens[cursor].value):
                cursor += 1
            if cursor < len(tokens):
                owner = f"{token.value}:{tokens[cursor].value}"
        owners.append(owner)
    return owners


def _token_index_for_match(
    raw_tokens: Sequence[Token],
    raw_token_ends: Sequence[int],
    origin_to_normalized: Mapping[int, int],
    start: int,
    end: int,
) -> tuple[int, int] | None:
    raw_index = bisect_right(raw_token_ends, start)
    while raw_index < len(raw_tokens):
        token = raw_tokens[raw_index]
        if token.start >= end:
            return None
        normalized_index = origin_to_normalized.get(token.start)
        if normalized_index is not None:
            return raw_index, normalized_index
        raw_index += 1
    return None


def _scan_file(
    base: Any,
    root_name: str,
    repo_root: Path,
    path: Path,
    *,
    side: str,
) -> ActiveFile | None:
    original = path.read_text(encoding="utf-8", errors="replace")
    relative = path.relative_to(repo_root).as_posix()
    if not any(
        hint in original
        for rule_hints in base.RULE_HINTS.values()
        for hint in rule_hints
    ):
        return None
    source = original
    if path.suffix == ".rs":
        if relative in _ACTIVE_LITERAL_BEARING_RUST_FILES:
            source = mask_cfg_test_items(source)
        else:
            source = mask_comments_literals_and_cfg_test_items(source)
    if not any(
        hint in source
        for rule_hints in base.RULE_HINTS.values()
        for hint in rule_hints
    ):
        return None
    raw = _raw_tokens(source)
    raw_token_ends = [token.end for token in raw]
    legacy_app_aliases = _import_aliases(raw, "fret_app", "App")
    application_aliases = _import_aliases(raw, "fret_runtime", "Application")
    needs_host_bound_proof = "UiHost" in source and any(
        symbol in source
        for symbol in (*_CONTEXT_GENERIC_TYPES, "IntoUiElement", "UiTree", "Widget")
    )
    declaration_spans = (
        _declaration_spans(raw) if needs_host_bound_proof else ()
    )
    normalized, origin_to_normalized = _normalize_tokens(
        source,
        side=side,
        raw_tokens=raw,
        declaration_spans=declaration_spans,
    )
    owners = (
        _owner_by_token(normalized)
        if path.suffix == ".rs"
        else ["<file>"] * len(normalized)
    )
    lines = original.splitlines()
    line_starts = [0, *(match.end() for match in re.finditer("\n", source))]
    callsites: list[ActiveCallsite] = []
    for rule in base.RULES:
        if not any(hint in source for hint in base.RULE_HINTS[rule.rule]):
            continue
        for match in rule.regex.finditer(source):
            indices = _token_index_for_match(
                raw,
                raw_token_ends,
                origin_to_normalized,
                match.start(),
                match.end(),
            )
            if indices is None:
                continue
            raw_index, token_index = indices
            if (
                rule.rule == "host.element-context-generic"
                and not _element_context_has_host_argument(raw, raw_index)
            ):
                continue
            line_index = bisect_right(line_starts, match.start()) - 1
            line_no = line_index + 1
            source_line = lines[line_index].strip() if lines else ""
            host_shape = (
                _host_shape_for_symbol(
                    raw,
                    raw_index,
                    declaration_spans or (),
                    legacy_app_aliases,
                    application_aliases,
                )
                if rule.rule in _HOST_SHAPE_RULES
                else None
            )
            callsites.append(
                ActiveCallsite(
                    rule=rule.rule,
                    token_index=token_index,
                    owner=owners[token_index],
                    line_no=line_no,
                    source=source_line,
                    host_shape=host_shape,
                    transition_anchor=(
                        _transition_anchor(normalized, token_index)
                        if rule.rule in _HOST_SHAPE_RULES
                        else None
                    ),
                )
            )
    if not callsites:
        return None
    return ActiveFile(
        root=root_name,
        path=path.relative_to(repo_root),
        tokens=tuple(token.value for token in normalized),
        callsites=tuple(sorted(callsites, key=lambda item: (item.token_index, item.rule))),
    )


def scan_tree(
    base: Any,
    repo_root: Path,
    roots: set[str],
    *,
    side: str = "current",
) -> dict[tuple[str, str], ActiveFile]:
    files: dict[tuple[str, str], ActiveFile] = {}
    seen_files: set[Path] = set()
    for root_name in sorted(roots):
        for path in base._iter_root_files(repo_root, root_name):
            resolved = path.resolve()
            if resolved in seen_files:
                continue
            seen_files.add(resolved)
            relative = path.relative_to(repo_root).as_posix()
            if relative in _ACTIVE_EXCLUDED_POLICY_FILES:
                continue
            active_file = _scan_file(base, root_name, repo_root, path, side=side)
            if active_file is not None:
                files[(root_name, active_file.path.as_posix())] = active_file
    return files


def checkpoint_callsite_fingerprint(
    active_file: ActiveFile, callsite: ActiveCallsite
) -> str:
    start = max(0, callsite.token_index - CHECKPOINT_CONTEXT_TOKENS_EACH_SIDE)
    end = min(
        len(active_file.tokens),
        callsite.token_index + CHECKPOINT_CONTEXT_TOKENS_EACH_SIDE + 1,
    )
    payload = {
        "root": active_file.root,
        "path": active_file.path.as_posix(),
        "rule": callsite.rule,
        "owner": callsite.owner,
        "host_shape": callsite.host_shape,
        "context": active_file.tokens[start:end],
        "symbol_offset": callsite.token_index - start,
    }
    encoded = json.dumps(payload, sort_keys=True, separators=(",", ":")).encode("utf-8")
    return hashlib.sha256(encoded).hexdigest()


def checkpoint_observations(
    active_files: Mapping[tuple[str, str], ActiveFile],
) -> list[ActiveObservation]:
    grouped: dict[tuple[str, str, str], list[tuple[ActiveFile, ActiveCallsite]]] = {}
    for active_file in active_files.values():
        for callsite in active_file.callsites:
            key = (active_file.root, active_file.path.as_posix(), callsite.rule)
            grouped.setdefault(key, []).append((active_file, callsite))
    observations: list[ActiveObservation] = []
    for (root, path, rule), callsites in sorted(grouped.items()):
        sample_file, sample_callsite = min(
            callsites, key=lambda item: item[1].token_index
        )
        observations.append(
            ActiveObservation(
                root=root,
                path=Path(path),
                rule=rule,
                count=len(callsites),
                fingerprints=tuple(
                    sorted(
                        checkpoint_callsite_fingerprint(active_file, callsite)
                        for active_file, callsite in callsites
                    )
                ),
                line_no=sample_callsite.line_no,
                source=sample_callsite.source,
            )
        )
    return observations


def scan_checkpoint_observations(
    base: Any, repo_root: Path, roots: set[str]
) -> list[ActiveObservation]:
    return checkpoint_observations(scan_tree(base, repo_root, roots, side="current"))


@contextmanager
def materialized_commit(
    base: Any, repo_root: Path, git_ref: str, roots: set[str]
) -> Iterator[tuple[str, Path]]:
    commit = base.resolve_commit(repo_root, git_ref)
    selected: list[tuple[str, str]] = []
    for object_id, path in base._tree_blobs_at_commit(repo_root, commit):
        candidate = Path(path)
        if candidate.suffix not in base.TEXT_SUFFIXES:
            continue
        root_name = _owning_scan_root(base, path, roots)
        if root_name is not None and base._is_scannable_path_location(
            root_name, candidate
        ):
            selected.append((object_id, path))
    with tempfile.TemporaryDirectory(prefix="fret-legacy-active-v3-") as tmp:
        snapshot_root = Path(tmp) / "snapshot"
        snapshot_root.mkdir()
        if selected:
            process = subprocess.Popen(
                ["git", "cat-file", "--batch"],
                cwd=repo_root,
                stdin=subprocess.PIPE,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
            )
            if process.stdin is None or process.stdout is None:
                raise ValueError("could not open active-scanner Git blob reader")
            try:
                for expected_id, path in selected:
                    process.stdin.write(f"{expected_id}\n".encode("ascii"))
                    process.stdin.flush()
                    header = process.stdout.readline().decode("ascii", errors="replace").strip()
                    fields = header.split()
                    if len(fields) != 3 or fields[0] != expected_id or fields[1] != "blob":
                        raise ValueError(f"could not read active compare blob {path}")
                    size = int(fields[2])
                    content = process.stdout.read(size)
                    if len(content) != size or process.stdout.read(1) != b"\n":
                        raise ValueError(f"active compare blob {path} was truncated")
                    relative = Path(path)
                    if relative.is_absolute() or ".." in relative.parts:
                        raise ValueError("active compare tree contains an unsafe path")
                    is_workstream_manifest = (
                        len(relative.parts) >= 4
                        and relative.parts[:2] == ("docs", "workstreams")
                        and relative.name == "WORKSTREAM.json"
                    )
                    has_rule_hint = any(
                        hint.encode("utf-8") in content
                        for rule_hints in base.RULE_HINTS.values()
                        for hint in rule_hints
                    )
                    if not has_rule_hint and not is_workstream_manifest:
                        continue
                    target = snapshot_root / relative
                    target.parent.mkdir(parents=True, exist_ok=True)
                    target.write_bytes(content)
                process.stdin.close()
                if process.wait() != 0:
                    error = process.stderr.read().decode("utf-8", errors="replace").strip()
                    raise ValueError(f"active compare blob reader failed: {error}")
            finally:
                if not process.stdin.closed:
                    process.stdin.close()
                process.stdout.close()
                if process.stderr is not None:
                    process.stderr.close()
                if process.poll() is None:
                    process.kill()
                    process.wait()
        yield commit, snapshot_root


def _owning_scan_root(base: Any, path: str, roots: set[str]) -> str | None:
    parts = Path(path).parts
    relative = Path(path)
    candidates = [".", *("/".join(parts[:end]) for end in range(1, len(parts) + 1))]
    return min(
        (
            candidate
            for candidate in candidates
            if candidate in roots
            and base._path_belongs_to_scan_root(path, candidate)
            and base._is_scannable_path_location(candidate, relative)
        ),
        default=None,
    )


def scan_checkpoint_observations_at_commit(
    base: Any, repo_root: Path, git_ref: str, roots: set[str]
) -> tuple[str, list[ActiveObservation]]:
    with materialized_commit(base, repo_root, git_ref, roots) as (commit, snapshot):
        return commit, scan_checkpoint_observations(base, snapshot, roots)


def _load_toml_at_commit(
    base: Any, repo_root: Path, git_ref: str, relative_path: Path
) -> dict[str, Any] | None:
    commit = base.resolve_commit(repo_root, git_ref)
    listed = subprocess.run(
        ["git", "ls-tree", "--name-only", commit, "--", relative_path.as_posix()],
        cwd=repo_root,
        check=False,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )
    if listed.returncode != 0:
        raise ValueError(f"could not inspect {relative_path} at {commit}")
    if not listed.stdout.strip():
        return None
    shown = subprocess.run(
        ["git", "show", f"{commit}:{relative_path.as_posix()}"],
        cwd=repo_root,
        check=False,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )
    if shown.returncode != 0:
        raise ValueError(f"could not read {relative_path} at {commit}")
    return tomllib.loads(shown.stdout)


def required_roots_at_commit(base: Any, repo_root: Path, git_ref: str) -> set[str]:
    data = _load_toml_at_commit(
        base, repo_root, git_ref, PACKAGE_DISPOSITION_RELATIVE_PATH
    )
    if data is None:
        raise ValueError(
            f"commit does not contain {PACKAGE_DISPOSITION_RELATIVE_PATH}"
        )
    roots = {
        entry["path"]
        for entry in data.get("packages", {}).values()
        if isinstance(entry, dict) and isinstance(entry.get("path"), str)
    }
    roots.update({".", ".github", "docs", "tools"})
    invalid = sorted(
        root
        for root in roots
        if not root
        or Path(root).is_absolute()
        or ".." in Path(root).parts
        or (root != "." and Path(root).as_posix() != root)
    )
    if invalid:
        raise ValueError(
            f"package disposition contains invalid scan roots: {invalid}"
        )
    return roots


def load_active_contract(repo_root: Path) -> dict[str, Any]:
    return tomllib.loads(
        (repo_root / CONTRACT_RELATIVE_PATH).read_text(encoding="utf-8")
    )


def load_active_contract_at_ref(
    base: Any, repo_root: Path, git_ref: str
) -> dict[str, Any] | None:
    return _load_toml_at_commit(base, repo_root, git_ref, CONTRACT_RELATIVE_PATH)


def active_contract_was_committed(repo_root: Path) -> bool:
    """Conservatively decide whether v3 activation is required by HEAD history."""

    inspected = subprocess.run(
        [
            "git",
            "rev-list",
            "--full-history",
            "--max-count=1",
            "HEAD",
            "--",
            CONTRACT_RELATIVE_PATH.as_posix(),
        ],
        cwd=repo_root,
        check=False,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )
    if inspected.returncode != 0:
        raise ValueError("could not inspect active v3 contract history")
    if inspected.stdout.strip():
        return True
    shallow = subprocess.run(
        ["git", "rev-parse", "--is-shallow-repository"],
        cwd=repo_root,
        check=False,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )
    if shallow.returncode != 0 or shallow.stdout.strip() not in {"true", "false"}:
        raise ValueError("could not determine whether v3 contract history is complete")
    return shallow.stdout.strip() == "true"


def load_checkpoint_ledger(repo_root: Path) -> dict[str, Any]:
    return tomllib.loads(
        (repo_root / CHECKPOINT_LEDGER_RELATIVE_PATH).read_text(encoding="utf-8")
    )


def load_checkpoint_ledger_at_ref(
    base: Any, repo_root: Path, git_ref: str
) -> dict[str, Any] | None:
    return _load_toml_at_commit(
        base, repo_root, git_ref, CHECKPOINT_LEDGER_RELATIVE_PATH
    )


def _is_canonical_commit(value: Any) -> bool:
    return isinstance(value, str) and re.fullmatch(r"[0-9a-f]{40}", value) is not None


def _validate_active_contract_data(data: Mapping[str, Any]) -> str | None:
    common_fields = {
        "schema_version",
        "mode",
        "scanner_contract_version",
        "scanner_contract_sha256",
        "transition",
    }
    mode = data.get("mode")
    if mode == PENDING_TRANSITION_MODE:
        expected_fields = common_fields | {"transition_compare_commit"}
    elif mode == CHECKPOINT_MODE:
        expected_fields = common_fields | {"checkpoint_commit", "checkpoint_ledger"}
    else:
        return (
            f"active scanner mode must be {PENDING_TRANSITION_MODE!r} or "
            f"{CHECKPOINT_MODE!r}"
        )
    if set(data) != expected_fields:
        return f"active scanner contract fields must be exactly {sorted(expected_fields)}"
    if data.get("schema_version") != ACTIVE_CONTRACT_SCHEMA_VERSION:
        return (
            "active scanner contract schema_version must be "
            f"{ACTIVE_CONTRACT_SCHEMA_VERSION}"
        )
    if data.get("scanner_contract_version") != SCANNER_CONTRACT_VERSION:
        return f"active scanner contract version must be {SCANNER_CONTRACT_VERSION}"
    if data.get("transition") != TRANSITION_ID:
        return f"active scanner transition must be {TRANSITION_ID!r}"
    if data.get("scanner_contract_sha256") != scanner_contract_digest():
        return "active scanner contract digest drifted"
    if mode == PENDING_TRANSITION_MODE:
        transition_compare = data.get("transition_compare_commit")
        if not _is_canonical_commit(transition_compare):
            return "pending transition_compare_commit must be a canonical commit"
    else:
        if not _is_canonical_commit(data.get("checkpoint_commit")):
            return "checkpoint_commit must be a canonical commit"
        if data.get("checkpoint_ledger") != CHECKPOINT_LEDGER_RELATIVE_PATH.as_posix():
            return (
                "checkpoint_ledger must be "
                f"{CHECKPOINT_LEDGER_RELATIVE_PATH.as_posix()!r}"
            )
    return None


def active_mode(repo_root: Path) -> str:
    mode = load_active_contract(repo_root).get("mode")
    if not isinstance(mode, str):
        raise ValueError("active scanner contract does not declare a mode")
    return mode


def _is_ancestor(repo_root: Path, older: str, newer: str) -> bool:
    checked = subprocess.run(
        ["git", "merge-base", "--is-ancestor", older, newer],
        cwd=repo_root,
        check=False,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.PIPE,
    )
    if checked.returncode not in {0, 1}:
        raise ValueError(f"could not validate Git ancestry for {older} and {newer}")
    return checked.returncode == 0


def _path_belongs_to_root(root: str, path: str) -> bool:
    candidate = Path(path)
    if candidate.is_absolute() or ".." in candidate.parts:
        return False
    if root == ".":
        return len(candidate.parts) == 1
    try:
        candidate.relative_to(Path(root))
        return True
    except ValueError:
        return False


def _fingerprints(
    value: Any, *, field: str, key: tuple[str, str, str], errors: list[str]
) -> tuple[str, ...]:
    if not isinstance(value, list) or not all(
        isinstance(item, str) and re.fullmatch(r"[0-9a-f]{64}", item)
        for item in value
    ):
        errors.append(f"{field} for {key!r} must be a list of SHA-256 digests")
        return ()
    if value != sorted(value):
        errors.append(f"{field} for {key!r} must be sorted")
    return tuple(value)


def _parse_checkpoint_ledger(
    base: Any,
    repo_root: Path,
    ledger: Mapping[str, Any],
    *,
    expected_checkpoint: str,
    roots: set[str],
) -> tuple[dict[tuple[str, str, str], CheckpointRecord], list[Any]]:
    ledger_path = repo_root / CHECKPOINT_LEDGER_RELATIVE_PATH
    violations: list[Any] = []
    expected_fields = {
        "schema_version",
        "scanner_contract_version",
        "checkpoint_commit",
        "scanner_contract_sha256",
        "allowances",
    }
    errors: list[str] = []
    if set(ledger) != expected_fields:
        errors.append(f"checkpoint ledger fields must be exactly {sorted(expected_fields)}")
    if ledger.get("schema_version") != CHECKPOINT_LEDGER_SCHEMA_VERSION:
        errors.append(
            "checkpoint ledger schema_version must be "
            f"{CHECKPOINT_LEDGER_SCHEMA_VERSION}"
        )
    if ledger.get("scanner_contract_version") != SCANNER_CONTRACT_VERSION:
        errors.append(
            f"checkpoint scanner version must be {SCANNER_CONTRACT_VERSION}"
        )
    if ledger.get("scanner_contract_sha256") != scanner_contract_digest():
        errors.append("checkpoint scanner contract digest drifted")
    if ledger.get("checkpoint_commit") != expected_checkpoint:
        errors.append("checkpoint_commit differs from the active scanner contract")
    raw_allowances = ledger.get("allowances")
    if not isinstance(raw_allowances, list):
        errors.append("checkpoint allowances must be an array of tables")
        raw_allowances = []

    records: dict[tuple[str, str, str], CheckpointRecord] = {}
    entry_fields = {
        "root",
        "path",
        "rule",
        "baseline",
        "allowance",
        "baseline_fingerprints",
        "allowance_fingerprints",
    }
    for entry in raw_allowances:
        if not isinstance(entry, dict) or set(entry) != entry_fields:
            errors.append(
                f"checkpoint allowance fields must be exactly {sorted(entry_fields)}"
            )
            continue
        root = entry.get("root")
        path = entry.get("path")
        rule = entry.get("rule")
        if not all(isinstance(value, str) for value in (root, path, rule)):
            errors.append("checkpoint allowance root, path, and rule must be strings")
            continue
        key = (root, path, rule)
        if root not in roots:
            errors.append(f"checkpoint allowance {key!r} uses an unknown scan root")
        if not _path_belongs_to_root(root, path):
            errors.append(f"checkpoint allowance path {path!r} is outside root {root!r}")
        if rule not in base.RULE_BY_NAME:
            errors.append(f"checkpoint allowance {key!r} uses an unknown rule")
        baseline = entry.get("baseline")
        allowance = entry.get("allowance")
        if (
            not isinstance(baseline, int)
            or isinstance(baseline, bool)
            or baseline < 0
            or not isinstance(allowance, int)
            or isinstance(allowance, bool)
            or allowance < 0
        ):
            errors.append(f"checkpoint counts for {key!r} must be non-negative integers")
            continue
        baseline_fingerprints = _fingerprints(
            entry.get("baseline_fingerprints"),
            field="baseline_fingerprints",
            key=key,
            errors=errors,
        )
        allowance_fingerprints = _fingerprints(
            entry.get("allowance_fingerprints"),
            field="allowance_fingerprints",
            key=key,
            errors=errors,
        )
        if len(baseline_fingerprints) != baseline:
            errors.append(f"baseline fingerprint count for {key!r} does not match baseline")
        if len(allowance_fingerprints) != allowance:
            errors.append(
                f"allowance fingerprint count for {key!r} does not match allowance"
            )
        if allowance > baseline or not (
            Counter(allowance_fingerprints) <= Counter(baseline_fingerprints)
        ):
            errors.append(f"allowance callsites for {key!r} are not a baseline subset")
        if key in records:
            errors.append(f"checkpoint allowance {key!r} is duplicated")
        records[key] = CheckpointRecord(
            baseline=baseline,
            allowance=allowance,
            baseline_fingerprints=baseline_fingerprints,
            allowance_fingerprints=allowance_fingerprints,
        )
    for message in errors:
        violations.append(
            base.LedgerViolation(
                "legacy-surface-v3-checkpoint-schema", message, ledger_path
            )
        )
    return records, violations


def _observation_map(
    observations: Iterable[ActiveObservation],
) -> dict[tuple[str, str, str], ActiveObservation]:
    return {
        (item.root, item.path.as_posix(), item.rule): item for item in observations
    }


def check_checkpoint(
    base: Any,
    repo_root: Path,
    compare_commit: str,
    roots: set[str],
    contract: Mapping[str, Any],
    *,
    current_files: Mapping[tuple[str, str], ActiveFile] | None = None,
) -> list[Any]:
    violations: list[Any] = []
    contract_path = repo_root / CONTRACT_RELATIVE_PATH
    ledger_path = repo_root / CHECKPOINT_LEDGER_RELATIVE_PATH
    contract_error = _validate_active_contract_data(contract)
    if contract_error is not None or contract.get("mode") != CHECKPOINT_MODE:
        return [
            base.LedgerViolation(
                "legacy-surface-v3-checkpoint-schema",
                contract_error or "active contract is not in checkpoint mode",
                contract_path,
            )
        ]
    checkpoint_commit = contract.get("checkpoint_commit")
    if not isinstance(checkpoint_commit, str):
        return [
            base.LedgerViolation(
                "legacy-surface-v3-checkpoint-schema",
                "active checkpoint contract does not name a checkpoint_commit",
                contract_path,
            )
        ]

    head = base.resolve_commit(repo_root, "HEAD")
    if not _is_ancestor(repo_root, checkpoint_commit, head):
        violations.append(
            base.LedgerViolation(
                "legacy-surface-v3-checkpoint-lineage",
                "checkpoint_commit must be an ancestor of HEAD",
                contract_path,
            )
        )
    if not _is_ancestor(repo_root, compare_commit, head):
        violations.append(
            base.LedgerViolation(
                "legacy-surface-v3-checkpoint-lineage",
                "comparison commit must be an ancestor of HEAD",
                contract_path,
            )
        )

    pending_contract = load_active_contract_at_ref(
        base, repo_root, checkpoint_commit
    )
    pending_error = (
        "checkpoint commit does not contain the pending-transition contract"
        if pending_contract is None
        else _validate_active_contract_data(pending_contract)
    )
    if (
        pending_error is not None
        or pending_contract is None
        or pending_contract.get("mode") != PENDING_TRANSITION_MODE
    ):
        violations.append(
            base.LedgerViolation(
                "legacy-surface-v3-checkpoint-transition",
                pending_error
                or "checkpoint commit must retain the pending-transition contract",
                contract_path,
            )
        )
        transition_compare: str | None = None
    else:
        transition_compare = pending_contract.get("transition_compare_commit")
        if (
            not isinstance(transition_compare, str)
            or transition_compare == checkpoint_commit
            or not _is_ancestor(repo_root, transition_compare, checkpoint_commit)
        ):
            violations.append(
                base.LedgerViolation(
                    "legacy-surface-v3-checkpoint-transition",
                    "checkpoint_commit must strictly descend from transition_compare_commit",
                    contract_path,
                )
            )
            transition_compare = None

    if transition_compare is not None:
        allowance_budgets, v2_violations = (
            base.committed_transition_allowance_budgets(
                repo_root,
                compare_commit=transition_compare,
                transition_commit=checkpoint_commit,
                required_roots=roots,
            )
        )
        violations.extend(v2_violations)
        if not v2_violations:
            violations.extend(
                check_transition_between_commits(
                    base,
                    repo_root,
                    transition_compare,
                    checkpoint_commit,
                    roots,
                    allowance_budget=allowance_budgets.current,
                    transition_allowance_budget=allowance_budgets.compare,
                )
            )

    compare_contract = load_active_contract_at_ref(base, repo_root, compare_commit)
    compare_kind: str | None = None
    if transition_compare is not None and compare_commit == transition_compare:
        if compare_contract is not None:
            violations.append(
                base.LedgerViolation(
                    "legacy-surface-v3-checkpoint-compare-untrusted",
                    "transition base unexpectedly contains an active v3 contract",
                    contract_path,
                )
            )
        else:
            compare_kind = "transition-base"
    elif compare_commit == checkpoint_commit:
        if compare_contract != pending_contract:
            violations.append(
                base.LedgerViolation(
                    "legacy-surface-v3-checkpoint-compare-untrusted",
                    "checkpoint binding must compare against its exact pending contract",
                    contract_path,
                )
            )
        else:
            compare_kind = "pending-checkpoint"
    elif compare_contract is None:
        if transition_compare is not None and _is_ancestor(
            repo_root, compare_commit, transition_compare
        ):
            compare_kind = "pre-transition-base"
        else:
            violations.append(
                base.LedgerViolation(
                    "legacy-surface-v3-checkpoint-compare-untrusted",
                    "comparison commit is outside the transition/checkpoint lineage",
                    contract_path,
                )
            )
    else:
        compare_contract_error = _validate_active_contract_data(compare_contract)
        if (
            compare_contract_error is not None
            or compare_contract.get("mode") != CHECKPOINT_MODE
            or compare_contract.get("checkpoint_commit") != checkpoint_commit
            or not _is_ancestor(repo_root, checkpoint_commit, compare_commit)
        ):
            violations.append(
                base.LedgerViolation(
                    "legacy-surface-v3-checkpoint-compare-untrusted",
                    compare_contract_error
                    or "comparison commit belongs to a different checkpoint lineage",
                    contract_path,
                )
            )
        else:
            compare_kind = "checkpoint"

    try:
        ledger = load_checkpoint_ledger(repo_root)
    except (OSError, tomllib.TOMLDecodeError) as error:
        violations.append(
            base.LedgerViolation(
                "legacy-surface-v3-checkpoint-missing",
                f"active checkpoint ledger is unreadable: {error}",
                ledger_path,
            )
        )
        return violations
    records, schema_violations = _parse_checkpoint_ledger(
        base,
        repo_root,
        ledger,
        expected_checkpoint=checkpoint_commit,
        roots=roots,
    )
    violations.extend(schema_violations)
    if schema_violations:
        return violations

    _, baseline_observations = scan_checkpoint_observations_at_commit(
        base, repo_root, checkpoint_commit, roots
    )
    baseline = _observation_map(baseline_observations)
    for key in sorted(set(baseline) | set(records)):
        observation = baseline.get(key)
        record = records.get(key)
        if (
            observation is None
            or record is None
            or observation.count != record.baseline
            or Counter(observation.fingerprints)
            != Counter(record.baseline_fingerprints)
        ):
            violations.append(
                base.LedgerViolation(
                    "legacy-surface-v3-checkpoint-baseline-content",
                    f"checkpoint baseline row {key!r} does not match checkpoint blobs",
                    ledger_path,
                )
            )

    current = _observation_map(
        checkpoint_observations(current_files)
        if current_files is not None
        else scan_checkpoint_observations(base, repo_root, roots)
    )
    for key in sorted(set(current) | set(records)):
        observation = current.get(key)
        record = records.get(key)
        observed_count = observation.count if observation is not None else 0
        observed_fingerprints = observation.fingerprints if observation is not None else ()
        if record is None:
            path = repo_root / key[1]
            violations.append(
                base.LedgerViolation(
                    "legacy-surface-v3-checkpoint-growth",
                    f"v3 active callsite {key!r} has no checkpoint allowance",
                    path,
                    observation.line_no if observation is not None else 1,
                    observation.source if observation is not None else "",
                )
            )
            continue
        if observed_count != record.allowance:
            violations.append(
                base.LedgerViolation(
                    "legacy-surface-v3-checkpoint-observed-count",
                    f"{key[2]} observed {observed_count}, checkpoint allowance is {record.allowance}",
                    repo_root / key[1],
                    observation.line_no if observation is not None else 1,
                    observation.source if observation is not None else "",
                )
            )
        if Counter(observed_fingerprints) != Counter(record.allowance_fingerprints):
            violations.append(
                base.LedgerViolation(
                    "legacy-surface-v3-checkpoint-callsite-replaced",
                    f"{key[2]} callsite fingerprints differ from the checkpoint allowance",
                    repo_root / key[1],
                    observation.line_no if observation is not None else 1,
                    observation.source if observation is not None else "",
                )
            )

    compare_checkpoint_ledger = (
        load_checkpoint_ledger_at_ref(base, repo_root, compare_commit)
        if compare_kind == "checkpoint"
        else None
    )
    if compare_kind == "checkpoint" and compare_checkpoint_ledger is None:
        violations.append(
            base.LedgerViolation(
                "legacy-surface-v3-checkpoint-compare-untrusted",
                "comparison checkpoint contract has no checkpoint ledger",
                ledger_path,
            )
        )
    elif compare_kind in {
        "pre-transition-base",
        "transition-base",
        "pending-checkpoint",
    }:
        for key, record in records.items():
            if (
                record.allowance != record.baseline
                or Counter(record.allowance_fingerprints)
                != Counter(record.baseline_fingerprints)
            ):
                violations.append(
                    base.LedgerViolation(
                        "legacy-surface-v3-checkpoint-initial-shrink",
                        f"initial checkpoint row {key!r} must begin at its full baseline",
                        ledger_path,
                    )
                )
    elif compare_kind == "checkpoint" and compare_checkpoint_ledger is not None:
        compare_records, compare_schema_violations = _parse_checkpoint_ledger(
            base,
            repo_root,
            compare_checkpoint_ledger,
            expected_checkpoint=checkpoint_commit,
            roots=roots,
        )
        if compare_schema_violations:
            violations.append(
                base.LedgerViolation(
                    "legacy-surface-v3-checkpoint-compare-untrusted",
                    "comparison checkpoint ledger is invalid",
                    ledger_path,
                )
            )
        else:
            for key, compare_record in compare_records.items():
                record = records.get(key)
                if record is None:
                    violations.append(
                        base.LedgerViolation(
                            "legacy-surface-v3-checkpoint-entry-removed",
                            f"checkpoint row {key!r} must remain after reaching zero",
                            ledger_path,
                        )
                    )
                    continue
                if (
                    record.baseline != compare_record.baseline
                    or Counter(record.baseline_fingerprints)
                    != Counter(compare_record.baseline_fingerprints)
                ):
                    violations.append(
                        base.LedgerViolation(
                            "legacy-surface-v3-checkpoint-baseline-edited",
                            f"checkpoint baseline row {key!r} changed",
                            ledger_path,
                        )
                    )
                if (
                    record.allowance > compare_record.allowance
                    or not (
                        Counter(record.allowance_fingerprints)
                        <= Counter(compare_record.allowance_fingerprints)
                    )
                ):
                    violations.append(
                        base.LedgerViolation(
                            "legacy-surface-v3-checkpoint-allowance-growth",
                            f"checkpoint allowance row {key!r} may only shrink",
                            ledger_path,
                        )
                    )
            for key in set(records) - set(compare_records):
                record = records[key]
                if (
                    record.baseline != 0
                    or record.allowance != 0
                    or record.baseline_fingerprints
                    or record.allowance_fingerprints
                ):
                    violations.append(
                        base.LedgerViolation(
                            "legacy-surface-v3-checkpoint-new-entry-not-clean",
                            f"new checkpoint row {key!r} must enter at zero",
                            ledger_path,
                        )
                    )
    return violations


def _transition_cell_counts(
    files: Mapping[tuple[str, str], ActiveFile],
) -> Counter[tuple[str, str]]:
    return Counter(
        (active_file.root, callsite.rule)
        for active_file in files.values()
        for callsite in active_file.callsites
    )


def _transition_cell_samples(
    files: Mapping[tuple[str, str], ActiveFile],
) -> dict[tuple[str, str], tuple[ActiveFile, ActiveCallsite]]:
    return {
        (active_file.root, callsite.rule): (active_file, callsite)
        for active_file in files.values()
        for callsite in active_file.callsites
    }


def _transition_domain_by_cell() -> dict[tuple[str, str], str]:
    membership: dict[tuple[str, str], str] = {}
    for name, cells in _TRANSITION_RELOCATION_DOMAINS:
        rules = {rule for _root, rule in cells}
        if len(rules) != 1:
            raise RuntimeError(
                f"legacy transition domain {name!r} may not trade capacity across rules"
            )
        for cell in cells:
            previous = membership.setdefault(cell, name)
            if previous != name:
                raise RuntimeError(
                    f"legacy transition cell {cell!r} belongs to both {previous!r} and {name!r}"
                )
    for name, source_cells, destination_groups in _TRANSITION_REWRITE_DOMAINS:
        destination_cells: set[tuple[str, str]] = set()
        for group_name, cells, growth_limit in destination_groups:
            if growth_limit < 0:
                raise RuntimeError(
                    f"legacy rewrite destination {name!r}/{group_name!r} has a negative cap"
                )
            overlap = destination_cells & cells
            if overlap:
                raise RuntimeError(
                    f"legacy rewrite destination {name!r} repeats cells {sorted(overlap)!r}"
                )
            destination_cells.update(cells)
        overlap = set(source_cells) & destination_cells
        if overlap:
            raise RuntimeError(
                f"legacy rewrite domain {name!r} uses cells as both source and destination: "
                f"{sorted(overlap)!r}"
            )
        for cell in set(source_cells) | destination_cells:
            previous = membership.setdefault(cell, name)
            if previous != name:
                raise RuntimeError(
                    f"legacy transition cell {cell!r} belongs to both {previous!r} and {name!r}"
                )
    return membership


def _host_shape_counts(
    files: Mapping[tuple[str, str], ActiveFile],
) -> Counter[tuple[str, str, str | None]]:
    return Counter(
        (active_file.root, callsite.rule, callsite.host_shape)
        for active_file in files.values()
        for callsite in active_file.callsites
        if active_file.root in _HOST_SHAPE_TRANSITION_ROOTS
        and callsite.rule in _HOST_SHAPE_RULES
    )


def _append_growth_violation(
    base: Any,
    violations: list[Any],
    repo_root: Path,
    samples: Mapping[tuple[str, str], tuple[ActiveFile, ActiveCallsite]],
    cells: Iterable[tuple[str, str]],
    message: str,
    *,
    rule: str = "legacy-surface-active-growth",
) -> None:
    sample = next((samples[cell] for cell in cells if cell in samples), None)
    if sample is None:
        violations.append(base.LedgerViolation(rule, message, repo_root))
        return
    active_file, callsite = sample
    violations.append(
        base.LedgerViolation(
            rule,
            message,
            repo_root / active_file.path,
            callsite.line_no,
            callsite.source,
        )
    )


def _check_host_shape_transition(
    base: Any,
    repo_root: Path,
    compare: Mapping[tuple[str, str], ActiveFile],
    current: Mapping[tuple[str, str], ActiveFile],
    samples: Mapping[tuple[str, str], tuple[ActiveFile, ActiveCallsite]],
) -> list[Any]:
    compare_shapes = _host_shape_counts(compare)
    current_shapes = _host_shape_counts(current)
    violations: list[Any] = []
    cells = {
        (root, rule)
        for root, rule, _shape in set(compare_shapes) | set(current_shapes)
    }
    for cell in sorted(cells):
        root, rule = cell
        compare_legacy = sum(
            count
            for (candidate_root, candidate_rule, shape), count in compare_shapes.items()
            if (candidate_root, candidate_rule) == cell
            and shape is not None
            and shape.startswith("legacy-")
        )
        application_capacity = compare_shapes[(root, rule, "application")] + compare_legacy
        current_application = current_shapes[(root, rule, "application")]
        if current_application > application_capacity:
            _append_growth_violation(
                base,
                violations,
                repo_root,
                samples,
                (cell,),
                f"{cell!r} has {current_application} concrete Application host shapes, but only "
                f"{application_capacity} compare-ref Application or declared legacy host shapes",
            )
        current_forbidden = sum(
            count
            for (candidate_root, candidate_rule, shape), count in current_shapes.items()
            if (candidate_root, candidate_rule) == cell and shape != "application"
        )
        if current_forbidden:
            _append_growth_violation(
                base,
                violations,
                repo_root,
                samples,
                (cell,),
                f"{cell!r} retains {current_forbidden} non-Application host shapes after "
                "the U7 integrated-boundary transition",
            )
    return violations


def check_transition_files(
    base: Any,
    repo_root: Path,
    compare: Mapping[tuple[str, str], ActiveFile],
    current: Mapping[tuple[str, str], ActiveFile],
    *,
    allowance_budget: Mapping[tuple[str, str], int] | None = None,
    transition_allowance_budget: Mapping[tuple[str, str], int] | None = None,
) -> list[Any]:
    violations: list[Any] = []
    compare_counts = _transition_cell_counts(compare)
    current_counts = _transition_cell_counts(current)
    samples = _transition_cell_samples(current)
    membership = _transition_domain_by_cell()
    seen_cells: set[tuple[str, str]] = set()

    for name, domain_cells in _TRANSITION_RELOCATION_DOMAINS:
        seen_cells.update(domain_cells)
        compare_count = sum(compare_counts[cell] for cell in domain_cells)
        current_count = sum(current_counts[cell] for cell in domain_cells)
        if current_count > compare_count:
            _append_growth_violation(
                base,
                violations,
                repo_root,
                samples,
                domain_cells,
                f"transition domain {name!r} grew from {compare_count} to {current_count}",
            )
        domain_budget = (
            transition_allowance_budget
            if transition_allowance_budget is not None
            else allowance_budget
        )
        if domain_budget is not None:
            allowed = sum(domain_budget.get(cell, 0) for cell in domain_cells)
            if current_count > allowed:
                _append_growth_violation(
                    base,
                    violations,
                    repo_root,
                    samples,
                    domain_cells,
                    f"transition domain {name!r} observes {current_count} active callsites, "
                    f"but its monotonic v2 allowance budget is {allowed}",
                    rule="legacy-surface-active-allowance-underflow",
                )

    for name, source_cells, destination_groups in _TRANSITION_REWRITE_DOMAINS:
        destination_cells = frozenset(
            cell
            for _group_name, cells, _growth_limit in destination_groups
            for cell in cells
        )
        domain_cells = frozenset(set(source_cells) | set(destination_cells))
        seen_cells.update(domain_cells)

        source_decrease = 0
        for source_cell in source_cells:
            compare_source = compare_counts[source_cell]
            current_source = current_counts[source_cell]
            if current_source > compare_source:
                _append_growth_violation(
                    base,
                    violations,
                    repo_root,
                    samples,
                    frozenset({source_cell}),
                    f"rewrite domain {name!r} source cell {source_cell!r} grew from "
                    f"{compare_source} to {current_source}",
                    rule="legacy-surface-active-rewrite-source-growth",
                )
            else:
                source_decrease += compare_source - current_source
        destination_growth = 0
        for group_name, group_cells, growth_limit in destination_groups:
            compare_group = sum(compare_counts[cell] for cell in group_cells)
            current_group = sum(current_counts[cell] for cell in group_cells)
            group_growth = max(0, current_group - compare_group)
            destination_growth += group_growth
            if group_growth > growth_limit:
                _append_growth_violation(
                    base,
                    violations,
                    repo_root,
                    samples,
                    group_cells,
                    f"rewrite domain {name!r} destination {group_name!r} grew by "
                    f"{group_growth}, above its cap of {growth_limit}",
                    rule="legacy-surface-active-rewrite-growth",
                )

        if destination_growth > source_decrease:
            _append_growth_violation(
                base,
                violations,
                repo_root,
                samples,
                destination_cells,
                f"rewrite domain {name!r} grew destinations by {destination_growth}, but "
                f"its declared sources decreased by only {source_decrease}",
                rule="legacy-surface-active-rewrite-growth",
            )

        compare_count = sum(compare_counts[cell] for cell in domain_cells)
        current_count = sum(current_counts[cell] for cell in domain_cells)
        if current_count > compare_count:
            _append_growth_violation(
                base,
                violations,
                repo_root,
                samples,
                domain_cells,
                f"rewrite domain {name!r} grew in aggregate from {compare_count} to "
                f"{current_count}",
                rule="legacy-surface-active-rewrite-growth",
            )

        domain_budget = (
            transition_allowance_budget
            if transition_allowance_budget is not None
            else allowance_budget
        )
        if domain_budget is not None:
            allowed = sum(domain_budget.get(cell, 0) for cell in domain_cells)
            if current_count > allowed:
                _append_growth_violation(
                    base,
                    violations,
                    repo_root,
                    samples,
                    domain_cells,
                    f"rewrite domain {name!r} observes {current_count} active callsites, "
                    f"but its monotonic v2 transition budget is {allowed}",
                    rule="legacy-surface-active-allowance-underflow",
                )

    for cell in sorted((set(compare_counts) | set(current_counts)) - seen_cells):
        compare_count = compare_counts[cell]
        current_count = current_counts[cell]
        if current_count > compare_count:
            _append_growth_violation(
                base,
                violations,
                repo_root,
                samples,
                (cell,),
                f"legacy surface cell {cell!r} grew from {compare_count} to {current_count}",
            )
        if allowance_budget is not None:
            allowed = allowance_budget.get(cell, 0)
            if current_count > allowed:
                _append_growth_violation(
                    base,
                    violations,
                    repo_root,
                    samples,
                    (cell,),
                    f"legacy surface cell {cell!r} observes {current_count} active callsites, "
                    f"but its monotonic v2 allowance budget is {allowed}",
                    rule="legacy-surface-active-allowance-underflow",
                )

    violations.extend(
        _check_host_shape_transition(base, repo_root, compare, current, samples)
    )
    return violations


def check_transition(
    base: Any,
    repo_root: Path,
    compare_ref: str,
    roots: set[str],
    *,
    current_files: Mapping[tuple[str, str], ActiveFile] | None = None,
    allowance_budget: Mapping[tuple[str, str], int] | None = None,
    transition_allowance_budget: Mapping[tuple[str, str], int] | None = None,
) -> list[Any]:
    current = (
        dict(current_files)
        if current_files is not None
        else scan_tree(base, repo_root, roots, side="current")
    )
    with materialized_commit(base, repo_root, compare_ref, roots) as (_commit, snapshot):
        compare = scan_tree(base, snapshot, roots, side="compare")
    return check_transition_files(
        base,
        repo_root,
        compare,
        current,
        allowance_budget=allowance_budget,
        transition_allowance_budget=transition_allowance_budget,
    )


def check_transition_between_commits(
    base: Any,
    repo_root: Path,
    compare_ref: str,
    current_ref: str,
    roots: set[str],
    *,
    allowance_budget: Mapping[tuple[str, str], int] | None = None,
    transition_allowance_budget: Mapping[tuple[str, str], int] | None = None,
) -> list[Any]:
    with materialized_commit(base, repo_root, compare_ref, roots) as (
        _compare_commit,
        compare_snapshot,
    ):
        compare = scan_tree(base, compare_snapshot, roots, side="compare")
    with materialized_commit(base, repo_root, current_ref, roots) as (
        _current_commit,
        current_snapshot,
    ):
        current = scan_tree(base, current_snapshot, roots, side="current")
    return check_transition_files(
        base,
        repo_root,
        compare,
        current,
        allowance_budget=allowance_budget,
        transition_allowance_budget=transition_allowance_budget,
    )


_CONTRACT_FUNCTIONS = (
    "_raw_tokens",
    "_next_token",
    "_generic_end",
    "_top_level_generic_arguments",
    "_is_lifetime_argument",
    "_element_context_has_host_argument",
    "_import_aliases",
    "_matching_brace_ends",
    "_declaration_spans",
    "_has_ui_host_bound",
    "_argument_values",
    "_classify_host_argument",
    "_host_shape_for_symbol",
    "_normalize_tokens",
    "_transition_anchor",
    "_owner_by_token",
    "_token_index_for_match",
    "_owning_scan_root",
    "_scan_file",
    "scan_tree",
    "checkpoint_callsite_fingerprint",
    "checkpoint_observations",
    "scan_checkpoint_observations",
    "materialized_commit",
    "scan_checkpoint_observations_at_commit",
    "_load_toml_at_commit",
    "load_active_contract",
    "load_active_contract_at_ref",
    "active_contract_was_committed",
    "load_checkpoint_ledger",
    "load_checkpoint_ledger_at_ref",
    "_is_canonical_commit",
    "_validate_active_contract_data",
    "active_mode",
    "_is_ancestor",
    "_path_belongs_to_root",
    "_fingerprints",
    "_parse_checkpoint_ledger",
    "_observation_map",
    "check_checkpoint",
    "_transition_cell_counts",
    "_transition_cell_samples",
    "_transition_domain_by_cell",
    "_host_shape_counts",
    "_append_growth_violation",
    "_check_host_shape_transition",
    "check_transition_files",
    "check_transition",
    "check_transition_between_commits",
)


def scanner_contract_digest() -> str:
    contract = {
        "version": SCANNER_CONTRACT_VERSION,
        "transition": TRANSITION_ID,
        "token_pattern": _TOKEN_RE.pattern,
        "context_generic_types": sorted(_CONTEXT_GENERIC_TYPES),
        "host_shape_rules": sorted(_HOST_SHAPE_RULES),
        "host_shape_transition_roots": sorted(_HOST_SHAPE_TRANSITION_ROOTS),
        "declaration_tokens": sorted(_DECLARATION_TOKENS),
        "host_bound_declaration_tokens": sorted(_HOST_BOUND_DECLARATION_TOKENS),
        "transition_relocation_domains": [
            (name, sorted(cells)) for name, cells in _TRANSITION_RELOCATION_DOMAINS
        ],
        "transition_rewrite_domains": [
            (
                name,
                sorted(source_cells),
                [
                    (group_name, sorted(cells), growth_limit)
                    for group_name, cells, growth_limit in destination_groups
                ],
            )
            for name, source_cells, destination_groups in _TRANSITION_REWRITE_DOMAINS
        ],
        "active_excluded_policy_files": {
            "self_referential_governance": sorted(
                _ACTIVE_SELF_REFERENTIAL_GOVERNANCE_FILES
            ),
            "policy_fixtures": sorted(_ACTIVE_POLICY_FIXTURE_FILES),
        },
        "active_literal_bearing_rust_files": sorted(
            _ACTIVE_LITERAL_BEARING_RUST_FILES
        ),
        "rust_source_masking": inspect.getsource(rust_source),
        "minimum_context_each_side": MIN_CONTEXT_TOKENS_EACH_SIDE,
        "transition_anchor_tokens_each_side": TRANSITION_ANCHOR_TOKENS_EACH_SIDE,
        "checkpoint_context_tokens_each_side": CHECKPOINT_CONTEXT_TOKENS_EACH_SIDE,
        "max_declaration_header_tokens": MAX_DECLARATION_HEADER_TOKENS,
        "active_contract_schema_version": ACTIVE_CONTRACT_SCHEMA_VERSION,
        "checkpoint_ledger_schema_version": CHECKPOINT_LEDGER_SCHEMA_VERSION,
        "active_modes": [PENDING_TRANSITION_MODE, CHECKPOINT_MODE],
        "checkpoint_ledger_path": CHECKPOINT_LEDGER_RELATIVE_PATH.as_posix(),
        "matching": (
            "explicit relocation and bounded directional rewrite domains with monotonic "
            "aggregate budgets plus legacy-to-Application-only host-shape conversion"
        ),
        "data_model": {
            name: inspect.getsource(globals()[name])
            for name in (
                "Token",
                "ActiveCallsite",
                "ActiveFile",
                "ActiveObservation",
                "CheckpointRecord",
            )
        },
        "implementation": {
            name: inspect.getsource(globals()[name]) for name in _CONTRACT_FUNCTIONS
        },
    }
    payload = json.dumps(contract, sort_keys=True, separators=(",", ":")).encode("utf-8")
    return hashlib.sha256(payload).hexdigest()


def validate_contract(repo_root: Path) -> str | None:
    path = repo_root / CONTRACT_RELATIVE_PATH
    try:
        data = tomllib.loads(path.read_text(encoding="utf-8"))
    except (OSError, tomllib.TOMLDecodeError) as error:
        return f"active scanner contract is unreadable: {error}"
    return _validate_active_contract_data(data)


__all__ = [
    "CONTRACT_RELATIVE_PATH",
    "CHECKPOINT_LEDGER_RELATIVE_PATH",
    "SCANNER_CONTRACT_VERSION",
    "TRANSITION_ID",
    "ACTIVE_CONTRACT_SCHEMA_VERSION",
    "CHECKPOINT_LEDGER_SCHEMA_VERSION",
    "PENDING_TRANSITION_MODE",
    "CHECKPOINT_MODE",
    "active_mode",
    "active_contract_was_committed",
    "check_checkpoint",
    "check_transition",
    "check_transition_between_commits",
    "check_transition_files",
    "checkpoint_observations",
    "load_active_contract",
    "scan_tree",
    "scan_checkpoint_observations",
    "scan_checkpoint_observations_at_commit",
    "scanner_contract_digest",
    "validate_contract",
]
