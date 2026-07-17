"""Offset-preserving Rust source masking shared by vNext source gates."""

from __future__ import annotations

import re
from itertools import chain


_CHAR_LITERAL_RE = re.compile(
    r"'(?:[^\\'\n]|\\(?:[nrt0\\'\"]|x[0-9A-Fa-f]{2}|u\{[0-9A-Fa-f_]{1,6}\}))'"
)
_CFG_TEST_RE = re.compile(r"#\s*\[\s*cfg\s*\(\s*test\s*\)\s*\]")
_RAW_STRING_START_RE = re.compile(r'(?:br|cr|r)(?P<hashes>#{0,255})"')


def _blank(chars: list[str], start: int, end: int) -> None:
    for index in range(start, min(end, len(chars))):
        if chars[index] != "\n":
            chars[index] = " "


def _raw_string_end(source: str, start: int) -> int | None:
    if start > 0 and (source[start - 1].isalnum() or source[start - 1] == "_"):
        return None
    match = _RAW_STRING_START_RE.match(source, start)
    if match is None:
        return None
    delimiter = '"' + match.group("hashes")
    body_start = match.end()
    close = source.find(delimiter, body_start)
    return len(source) if close < 0 else close + len(delimiter)


def mask_comments_and_literals(source: str) -> str:
    """Blank comments and literals while preserving offsets and line breaks."""

    chars = list(source)
    index = 0
    while index < len(source):
        if source.startswith("//", index):
            end = source.find("\n", index + 2)
            end = len(source) if end < 0 else end
            _blank(chars, index, end)
            index = end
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
            _blank(chars, index, cursor)
            index = cursor
            continue
        if source[index] == "'":
            char_literal = _CHAR_LITERAL_RE.match(source, index)
            if char_literal is not None:
                _blank(chars, index, char_literal.end())
                index = char_literal.end()
                continue
        raw_end = (
            _raw_string_end(source, index)
            if source[index] in {"b", "c", "r"}
            else None
        )
        if raw_end is not None:
            _blank(chars, index, raw_end)
            index = raw_end
            continue
        quote_start = index + 1 if source.startswith(('b"', 'c"'), index) else index
        if source[quote_start : quote_start + 1] == '"':
            cursor = quote_start + 1
            while cursor < len(source):
                if source[cursor] == "\\":
                    cursor += 2
                    continue
                cursor += 1
                if source[cursor - 1] == '"':
                    break
            _blank(chars, index, cursor)
            index = cursor
            continue
        index += 1
    return "".join(chars)


def matching_delimiter(source: str, start: int, opening: str, closing: str) -> int:
    depth = 0
    for index in range(start, len(source)):
        char = source[index]
        if char == opening:
            depth += 1
        elif char == closing:
            depth -= 1
            if depth == 0:
                return index + 1
    return len(source)


def _cfg_test_item_end(source: str, start: int) -> int:
    index = start
    delimiters: list[str] = []
    while index < len(source):
        char = source[index]
        if char == "(":
            delimiters.append(")")
        elif char == "[":
            delimiters.append("]")
        elif char == "{":
            if not delimiters:
                return matching_delimiter(source, index, "{", "}")
            delimiters.append("}")
        elif char in ")]}":
            if not delimiters:
                return index
            if delimiters[-1] != char:
                return start
            delimiters.pop()
        elif (
            char == ">"
            and not delimiters
            and source[index - 1 : index] not in {"=", "-"}
        ):
            return index
        elif char in {",", ";"} and not delimiters:
            return index + 1
        index += 1
    return len(source)


def _mask_cfg_test_items(source: str, lexical_source: str) -> str:
    matches = _CFG_TEST_RE.finditer(lexical_source)
    first_match = next(matches, None)
    if first_match is None:
        return source
    chars = list(source)
    for match in chain((first_match,), matches):
        if all(char.isspace() for char in chars[match.start() : match.end()]):
            continue
        _blank(
            chars,
            match.start(),
            _cfg_test_item_end(lexical_source, match.end()),
        )
    return "".join(chars)


def mask_cfg_test_items(source: str) -> str:
    """Blank items guarded by a pure ``cfg(test)`` attribute."""

    return _mask_cfg_test_items(source, mask_comments_and_literals(source))


def mask_comments_literals_and_cfg_test_items(source: str) -> str:
    """Blank Rust lexical trivia and pure ``cfg(test)`` items in one pass."""

    lexical_source = mask_comments_and_literals(source)
    return _mask_cfg_test_items(lexical_source, lexical_source)
