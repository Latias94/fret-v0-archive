"""Rust test lexing, oracle discovery, and nextest inventory parsing."""

from __future__ import annotations

import json
import re
import subprocess
from dataclasses import dataclass, field
from pathlib import Path
from typing import Iterable, Sequence

from .manifest_contract import canonical_json_digest
from .snapshots import GitTreeSnapshot, SnapshotReadError, WorkingTreeSnapshot


_MULTI_PUNCTUATION = tuple(
    sorted(
        {
            "..=",
            "...",
            "::",
            "->",
            "=>",
            "==",
            "!=",
            "<=",
            ">=",
            "&&",
            "||",
            "+=",
            "-=",
            "*=",
            "/=",
            "%=",
            "&=",
            "|=",
            "^=",
            "<<",
            ">>",
            "..",
        },
        key=len,
        reverse=True,
    )
)
_OPEN_TO_CLOSE = {"(": ")", "[": "]", "{": "}"}
_TEST_ATTRIBUTE_NAMES = {"test", "wasm_bindgen_test", "rstest", "test_case"}
_ORACLE_METHODS = {
    "expect",
    "expect_err",
    "unwrap",
    "unwrap_err",
    "unwrap_none",
}


@dataclass(frozen=True)
class RustToken:
    kind: str
    text: str
    start: int = field(default=0, compare=False, repr=False)


@dataclass(frozen=True)
class RustTestContract:
    name: str
    attributes: tuple[tuple[RustToken, ...], ...]
    oracle_fingerprints: tuple[str, ...]


def _raw_string_end(source: str, start: int) -> int | None:
    index = start
    if source.startswith("br", index) or source.startswith("rb", index):
        index += 2
    elif source.startswith("r", index):
        index += 1
    else:
        return None
    hash_start = index
    while index < len(source) and source[index] == "#":
        index += 1
    if index >= len(source) or source[index] != '"':
        return None
    hashes = source[hash_start:index]
    terminator = '"' + hashes
    end = source.find(terminator, index + 1)
    if end < 0:
        raise ValueError("unterminated Rust raw string literal")
    return end + len(terminator)


def _quoted_literal_end(source: str, start: int, quote: str) -> int:
    index = start + 1
    escaped = False
    while index < len(source):
        char = source[index]
        if escaped:
            escaped = False
        elif char == "\\":
            escaped = True
        elif char == quote:
            return index + 1
        index += 1
    raise ValueError(f"unterminated Rust {quote} literal")


def _looks_like_char_literal(source: str, start: int) -> bool:
    if start + 1 >= len(source):
        return False
    if source[start + 1] == "\\":
        return True
    if source[start + 1].isalpha() or source[start + 1] == "_":
        index = start + 2
        while index < len(source) and (
            source[index].isalnum() or source[index] == "_"
        ):
            index += 1
        return index < len(source) and source[index] == "'"
    return start + 2 < len(source) and source[start + 2] == "'"


def lex_rust(source: str) -> list[RustToken]:
    """Tokenize Rust enough to parse attributes/functions without line heuristics."""

    tokens: list[RustToken] = []
    index = 0
    while index < len(source):
        char = source[index]
        if char.isspace():
            index += 1
            continue
        if source.startswith("//", index):
            newline = source.find("\n", index + 2)
            index = len(source) if newline < 0 else newline + 1
            continue
        if source.startswith("/*", index):
            depth = 1
            cursor = index + 2
            while cursor < len(source) and depth:
                if source.startswith("/*", cursor):
                    depth += 1
                    cursor += 2
                elif source.startswith("*/", cursor):
                    depth -= 1
                    cursor += 2
                else:
                    cursor += 1
            if depth:
                raise ValueError("unterminated Rust block comment")
            index = cursor
            continue

        raw_end = _raw_string_end(source, index)
        if raw_end is not None:
            tokens.append(RustToken("literal", source[index:raw_end], index))
            index = raw_end
            continue
        string_start = index
        if char in {"b", "c"} and index + 1 < len(source) and source[index + 1] == '"':
            string_start = index + 1
        if source[string_start] == '"':
            end = _quoted_literal_end(source, string_start, '"')
            tokens.append(RustToken("literal", source[index:end], index))
            index = end
            continue
        if char == "'" and _looks_like_char_literal(source, index):
            end = _quoted_literal_end(source, index, "'")
            tokens.append(RustToken("literal", source[index:end], index))
            index = end
            continue
        if char == "_" or char.isalpha():
            end = index + 1
            while end < len(source) and (
                source[end] == "_" or source[end].isalnum()
            ):
                end += 1
            tokens.append(RustToken("ident", source[index:end], index))
            index = end
            continue
        if char.isdigit():
            end = index + 1
            while end < len(source) and (
                source[end].isalnum() or source[end] in {"_", "."}
            ):
                end += 1
            tokens.append(RustToken("literal", source[index:end], index))
            index = end
            continue
        punctuation = next(
            (
                candidate
                for candidate in _MULTI_PUNCTUATION
                if source.startswith(candidate, index)
            ),
            char,
        )
        tokens.append(RustToken("punct", punctuation, index))
        index += len(punctuation)
    return tokens


def _matching_token(tokens: Sequence[RustToken], start: int) -> int:
    opening = tokens[start].text
    closing = _OPEN_TO_CLOSE.get(opening)
    if closing is None:
        raise ValueError(f"token {opening!r} is not an opening delimiter")
    stack = [closing]
    for index in range(start + 1, len(tokens)):
        text = tokens[index].text
        if text in _OPEN_TO_CLOSE:
            stack.append(_OPEN_TO_CLOSE[text])
        elif text in {")", "]", "}"}:
            if text != stack[-1]:
                raise ValueError(
                    f"mismatched Rust delimiter: expected {stack[-1]!r}, observed {text!r}"
                )
            stack.pop()
            if not stack:
                return index
    raise ValueError(f"unterminated Rust delimiter {opening!r}")


def _attribute_is_test(attribute: Sequence[RustToken]) -> bool:
    identifiers = [token.text for token in attribute if token.kind == "ident"]
    if not identifiers:
        return False
    head = identifiers[0]
    if head in _TEST_ATTRIBUTE_NAMES:
        return True
    if head == "cfg_attr":
        return any(name in _TEST_ATTRIBUTE_NAMES for name in identifiers[1:])
    before_args: list[str] = []
    for token in attribute:
        if token.text == "(":
            break
        if token.kind == "ident":
            before_args.append(token.text)
    return bool(before_args and before_args[-1] == "test")


def _attribute_is_cfg(attribute: Sequence[RustToken]) -> bool:
    return bool(
        attribute
        and attribute[0].kind == "ident"
        and attribute[0].text == "cfg"
    )


def _effective_cfg_attributes(
    tokens: Sequence[RustToken], position: int
) -> list[tuple[RustToken, ...]]:
    effective: list[tuple[RustToken, ...]] = []
    index = 0
    while index + 2 < len(tokens):
        inner = tokens[index].text == "#" and tokens[index + 1].text == "!"
        bracket = index + 2 if inner else index + 1
        if tokens[index].text != "#" or tokens[bracket].text != "[":
            index += 1
            continue
        attributes: list[tuple[RustToken, ...]] = []
        cursor = index
        while cursor + 1 < len(tokens) and tokens[cursor].text == "#":
            is_inner = cursor + 2 < len(tokens) and tokens[cursor + 1].text == "!"
            open_index = cursor + 2 if is_inner else cursor + 1
            if open_index >= len(tokens) or tokens[open_index].text != "[":
                break
            end = _matching_token(tokens, open_index)
            attribute = tuple(tokens[open_index + 1 : end])
            if _attribute_is_cfg(attribute):
                attributes.append(attribute)
            cursor = end + 1
        if not attributes:
            index += 1
            continue
        if inner:
            effective.extend(attributes)
            index = cursor
            continue

        body_start = cursor
        while body_start < len(tokens) and tokens[body_start].text not in {"{", ";"}:
            body_start += 1
        if body_start < len(tokens) and tokens[body_start].text == "{":
            body_end = _matching_token(tokens, body_start)
            if body_start < position < body_end:
                effective.extend(attributes)
        index = cursor
    return effective


def _fingerprint_tokens(tokens: Sequence[RustToken]) -> str:
    payload = [[token.kind, token.text] for token in tokens]
    return canonical_json_digest(payload)


def _fingerprint_test_body(tokens: Sequence[RustToken]) -> str:
    payload = {
        "kind": "rust-test-body-v1",
        "tokens": [[token.kind, token.text] for token in tokens],
    }
    return canonical_json_digest(payload)


def _top_level_statements(tokens: Sequence[RustToken]) -> list[list[RustToken]]:
    statements: list[list[RustToken]] = []
    start = 0
    stack: list[str] = []
    for index, token in enumerate(tokens):
        text = token.text
        if text in _OPEN_TO_CLOSE:
            stack.append(_OPEN_TO_CLOSE[text])
        elif text in {")", "]", "}"}:
            if stack and stack[-1] == text:
                stack.pop()
        elif text == ";" and not stack:
            if start < index:
                statements.append(list(tokens[start:index]))
            start = index + 1
    if start < len(tokens):
        statements.append(list(tokens[start:]))
    return [statement for statement in statements if statement]


def _oracle_fingerprints(body: Sequence[RustToken]) -> tuple[str, ...]:
    fingerprints: list[str] = []
    index = 0
    while index < len(body):
        token = body[index]
        if token.text == "!" and index > 0 and body[index - 1].kind == "ident":
            macro_name = body[index - 1].text
            if macro_name.startswith("assert") and index + 1 < len(body):
                opening = body[index + 1].text
                if opening in _OPEN_TO_CLOSE:
                    end = _matching_token(body, index + 1)
                    fingerprints.append(
                        _fingerprint_tokens(body[index - 1 : end + 1])
                    )
                    index = end + 1
                    continue
        if (
            token.text == "."
            and index + 2 < len(body)
            and body[index + 1].kind == "ident"
            and body[index + 1].text in _ORACLE_METHODS
            and body[index + 2].text == "("
        ):
            end = _matching_token(body, index + 2)
            fingerprints.append(_fingerprint_tokens(body[index : end + 1]))
            index = end + 1
            continue
        if (
            token.kind == "ident"
            and token.text.startswith("assert")
            and index + 1 < len(body)
            and body[index + 1].text == "("
        ):
            end = _matching_token(body, index + 1)
            fingerprints.append(_fingerprint_tokens(body[index : end + 1]))
            index = end + 1
            continue
        index += 1

    if not fingerprints:
        fingerprints.extend(
            _fingerprint_tokens(statement)
            for statement in _top_level_statements(body)
        )
    fingerprints.append(_fingerprint_test_body(body))
    return tuple(sorted(fingerprints))


def parse_rust_test_contracts(source: str) -> list[RustTestContract]:
    tokens = lex_rust(source)
    contracts: list[RustTestContract] = []
    index = 0
    while index < len(tokens):
        if (
            tokens[index].text != "#"
            or index + 1 >= len(tokens)
            or tokens[index + 1].text != "["
        ):
            index += 1
            continue
        attributes: list[tuple[RustToken, ...]] = []
        cursor = index
        while (
            cursor + 1 < len(tokens)
            and tokens[cursor].text == "#"
            and tokens[cursor + 1].text == "["
        ):
            end = _matching_token(tokens, cursor + 1)
            attributes.append(tuple(tokens[cursor + 2 : end]))
            cursor = end + 1

        while cursor < len(tokens):
            text = tokens[cursor].text
            if text in {"async", "const", "default", "unsafe"}:
                cursor += 1
                continue
            if text == "extern":
                cursor += 1
                if cursor < len(tokens) and tokens[cursor].kind == "literal":
                    cursor += 1
                continue
            if text == "pub":
                cursor += 1
                if cursor < len(tokens) and tokens[cursor].text == "(":
                    cursor = _matching_token(tokens, cursor) + 1
                continue
            break
        if cursor >= len(tokens) or tokens[cursor].text != "fn":
            index += 1
            continue
        if cursor + 1 >= len(tokens) or tokens[cursor + 1].kind != "ident":
            raise ValueError("Rust fn token is not followed by an identifier")
        test_name = tokens[cursor + 1].text
        body_start = cursor + 2
        while body_start < len(tokens) and tokens[body_start].text not in {"{", ";"}:
            body_start += 1
        if body_start >= len(tokens) or tokens[body_start].text == ";":
            index = body_start + 1
            continue
        body_end = _matching_token(tokens, body_start)
        if any(_attribute_is_test(attribute) for attribute in attributes):
            effective_attributes = attributes + _effective_cfg_attributes(
                tokens, body_start
            )
            contracts.append(
                RustTestContract(
                    name=test_name,
                    attributes=tuple(effective_attributes),
                    oracle_fingerprints=_oracle_fingerprints(
                        tokens[body_start + 1 : body_end]
                    ),
                )
            )
        index = body_end + 1
    return contracts


def discover_rust_test_contracts(
    snapshot: WorkingTreeSnapshot | GitTreeSnapshot,
    relative_paths: Sequence[str],
) -> tuple[list[RustTestContract], list[str]]:
    sources, missing = snapshot.rust_sources(relative_paths)
    contracts: list[RustTestContract] = []
    for relative, source in sources:
        try:
            contracts.extend(parse_rust_test_contracts(source))
        except ValueError as error:
            raise SnapshotReadError(
                f"cannot parse Rust tests in {relative}: {error}"
            ) from error
    return sorted(contracts, key=lambda contract: contract.name), missing


def discover_rust_tests(
    root: Path, relative_paths: Sequence[str]
) -> tuple[list[str], list[str]]:
    contracts, missing = discover_rust_test_contracts(
        WorkingTreeSnapshot(root), relative_paths
    )
    return [contract.name for contract in contracts], missing


def nextest_inventory(
    root: Path, packages: Iterable[str]
) -> dict[str, set[str]]:
    selected = sorted(set(packages))
    argv = [
        "cargo",
        "nextest",
        "list",
        "--message-format",
        "json",
        "--all-features",
    ]
    for package in selected:
        argv.extend(["--package", package])
    proc = subprocess.run(
        argv,
        cwd=root,
        check=False,
        capture_output=True,
        text=True,
    )
    if proc.returncode != 0:
        detail = proc.stderr.strip() or proc.stdout.strip()
        raise RuntimeError(
            f"cargo nextest list failed with exit code {proc.returncode}: {detail}"
        )
    try:
        payload = json.loads(proc.stdout)
    except json.JSONDecodeError as error:
        raise RuntimeError(f"cargo nextest list returned invalid JSON: {error}") from error
    suites = payload.get("rust-suites") if isinstance(payload, dict) else None
    if not isinstance(suites, dict):
        raise RuntimeError("cargo nextest list JSON has no rust-suites object")
    inventory: dict[str, set[str]] = {package: set() for package in selected}
    for suite_id, suite in suites.items():
        if not isinstance(suite, dict):
            raise RuntimeError(f"nextest suite {suite_id!r} is not an object")
        package = suite.get("package-name")
        testcases = suite.get("testcases")
        status = suite.get("status")
        if not isinstance(package, str) or package not in inventory:
            continue
        if status != "listed" or not isinstance(testcases, dict):
            raise RuntimeError(
                f"nextest suite {suite_id!r} for {package} was not listed"
            )
        for test_name in testcases:
            if not isinstance(test_name, str) or not test_name:
                raise RuntimeError(
                    f"nextest suite {suite_id!r} contains an invalid test name"
                )
            inventory[package].add(test_name)
    return inventory
