"""Immutable Rust syntax snapshots used by code-retention analysis."""

from __future__ import annotations

import hashlib
import re
from dataclasses import dataclass
from types import MappingProxyType
from typing import Mapping, Sequence

from vnext.rust_source import mask_comments_literals_and_cfg_test_items
from vnext_mechanism_baseline.rust_tests import lex_rust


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


class RustParseError(ValueError):
    """A selected Rust source cannot be parsed by this source gate."""


@dataclass(frozen=True, slots=True)
class Token:
    text: str
    start: int
    line: int


@dataclass(frozen=True, slots=True)
class Field:
    name: str
    tokens: tuple[Token, ...]
    line: int


@dataclass(frozen=True, slots=True)
class RustItem:
    name: str
    kind: str
    generics: tuple[str, ...]
    fields: tuple[Field, ...]
    alias_tokens: tuple[Token, ...]
    line: int
    scope: tuple[int, ...]


@dataclass(frozen=True, slots=True)
class RustFunction:
    name: str
    line: int
    scope: tuple[int, ...]
    is_method: bool
    impl_owner_path: tuple[str, ...] | None


@dataclass(frozen=True, slots=True)
class RustValueBinding:
    name: str
    name_index: int
    visible_from_index: int
    scope: tuple[int, ...]
    initializer_start: int | None
    initializer_end: int | None


@dataclass(frozen=True, slots=True)
class RustUnit:
    path: str
    items: Mapping[str, tuple[RustItem, ...]]
    functions: Mapping[str, tuple[RustFunction, ...]]
    value_bindings: tuple[RustValueBinding, ...]
    use_bindings_by_scope: Mapping[
        tuple[int, ...], Mapping[str, tuple[tuple[str, ...], ...]]
    ]
    use_globs_by_scope: Mapping[tuple[int, ...], tuple[tuple[str, ...], ...]]
    inline_module_names: Mapping[int, str]
    inline_module_scopes_by_path: Mapping[tuple[str, ...], tuple[int, ...]]
    declared_type_names_by_scope: Mapping[tuple[int, ...], frozenset[str]]
    declared_function_names_by_scope: Mapping[tuple[int, ...], frozenset[str]]
    declared_module_names_by_scope: Mapping[tuple[int, ...], frozenset[str]]
    tokens: tuple[Token, ...]
    scopes: tuple[tuple[int, ...], ...]
    delimiter_pairs: Mapping[int, int]


@dataclass(frozen=True, slots=True)
class IndexedRustSource:
    source: str
    unit: RustUnit

    @property
    def path(self) -> str:
        return self.unit.path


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


def _declared_function_names_by_scope(
    functions: Mapping[str, Sequence[RustFunction]],
) -> dict[tuple[int, ...], frozenset[str]]:
    names: dict[tuple[int, ...], set[str]] = {}
    for name, definitions in functions.items():
        for definition in definitions:
            if not definition.is_method:
                names.setdefault(definition.scope, set()).add(name)
    return {
        scope: frozenset(sorted(scope_names))
        for scope, scope_names in sorted(names.items())
    }


def _simple_value_bindings(
    tokens: Sequence[Token],
    scopes: Sequence[tuple[int, ...]],
) -> tuple[RustValueBinding, ...]:
    bindings: list[RustValueBinding] = []
    for index, token in enumerate(tokens):
        if token.text != "let":
            continue
        cursor = index + 1
        if cursor < len(tokens) and tokens[cursor].text == "mut":
            cursor += 1
        if cursor >= len(tokens) or _IDENTIFIER_RE.fullmatch(tokens[cursor].text) is None:
            continue

        name_index = cursor
        if (
            name_index + 1 >= len(tokens)
            or tokens[name_index + 1].text not in {":", "=", ";"}
        ):
            continue
        scope = scopes[index]
        equals = None
        terminator = None
        for scan in range(cursor + 1, len(tokens)):
            if scopes[scan] != scope:
                continue
            if tokens[scan].text == "=" and equals is None:
                equals = scan
            elif tokens[scan].text == ";":
                terminator = scan
                break
        bindings.append(
            RustValueBinding(
                tokens[name_index].text.removeprefix("r#"),
                name_index,
                terminator + 1 if terminator is not None else len(tokens),
                scope,
                equals + 1 if equals is not None and terminator is not None else None,
                terminator if equals is not None and terminator is not None else None,
            )
        )
    return tuple(bindings)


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


def _simple_impl_owner_path(tokens: Sequence[Token]) -> tuple[str, ...] | None:
    if not tokens or _IDENTIFIER_RE.fullmatch(tokens[0].text) is None:
        return None
    owner = [tokens[0].text.removeprefix("r#")]
    cursor = 1
    while cursor + 1 < len(tokens) and tokens[cursor].text == "::":
        if _IDENTIFIER_RE.fullmatch(tokens[cursor + 1].text) is None:
            return None
        owner.append(tokens[cursor + 1].text.removeprefix("r#"))
        cursor += 2
    if cursor == len(tokens):
        return tuple(owner)
    if tokens[cursor].text != "<":
        return None
    depth = 0
    while cursor < len(tokens):
        depth += tokens[cursor].text == "<"
        depth -= tokens[cursor].text == ">"
        cursor += 1
        if depth == 0:
            break
    return tuple(owner) if cursor == len(tokens) and depth == 0 else None


def _impl_bodies(
    tokens: Sequence[Token],
) -> Mapping[int, tuple[str, ...] | None]:
    bodies: dict[int, tuple[str, ...] | None] = {}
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

        delimiter_depth = 0
        angle_depth = 0
        for_index = None
        owner_end = None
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
            elif (
                not delimiter_depth
                and angle_depth == 0
                and owner_end is None
                and text == "for"
            ):
                for_index = scan
            elif (
                not delimiter_depth
                and angle_depth == 0
                and owner_end is None
                and text == "where"
            ):
                owner_end = scan
            elif not delimiter_depth and angle_depth == 0 and text == "{":
                target_start = for_index + 1 if for_index is not None else cursor
                target_end = owner_end if owner_end is not None else scan
                bodies[scan] = _simple_impl_owner_path(
                    tokens[target_start:target_end]
                )
                break
            elif not delimiter_depth and angle_depth == 0 and text == ";":
                break
    return MappingProxyType(bodies)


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
    functions: dict[str, list[RustFunction]] = {}
    impl_bodies = _impl_bodies(tokens)

    for index, token in enumerate(tokens[:-1]):
        if token.text != "fn":
            continue
        name_token = tokens[index + 1]
        if _IDENTIFIER_RE.fullmatch(name_token.text) is None:
            continue
        name = name_token.text.removeprefix("r#")
        direct_scope = scopes[index][-1] if scopes[index] else None
        is_method = direct_scope in impl_bodies
        functions.setdefault(name, []).append(
            RustFunction(
                name,
                name_token.line,
                scopes[index],
                is_method,
                impl_bodies.get(direct_scope) if is_method else None,
            )
        )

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
    declared_function_names_by_scope = _declared_function_names_by_scope(functions)
    declared_module_names_by_scope = _declared_module_names_by_scope(tokens, scopes)
    inline_module_names = _inline_module_scope_names(tokens)
    return RustUnit(
        path,
        MappingProxyType(
            {name: tuple(entries) for name, entries in items.items()}
        ),
        MappingProxyType(
            {name: tuple(entries) for name, entries in functions.items()}
        ),
        _simple_value_bindings(tokens, scopes),
        MappingProxyType(
            {
                scope: MappingProxyType(dict(bindings))
                for scope, bindings in use_bindings_by_scope.items()
            }
        ),
        MappingProxyType(dict(use_globs_by_scope)),
        MappingProxyType(dict(inline_module_names)),
        MappingProxyType(
            _inline_module_scopes_by_path(inline_module_names, scopes)
        ),
        MappingProxyType(dict(declared_type_names_by_scope)),
        MappingProxyType(dict(declared_function_names_by_scope)),
        MappingProxyType(dict(declared_module_names_by_scope)),
        tuple(tokens),
        scopes,
        MappingProxyType(pairs),
    )


def canonical_type_signature(tokens: Sequence[Token]) -> str:
    return " ".join(token.text for token in tokens)


def retained_owner_inventory_sha256(item: RustItem) -> str:
    payload = "\n".join(
        f"{field.name}\0{canonical_type_signature(field.tokens)}" for field in item.fields
    )
    return hashlib.sha256(payload.encode("utf-8")).hexdigest()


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
