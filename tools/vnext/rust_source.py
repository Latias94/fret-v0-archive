"""Offset-preserving Rust source masking shared by vNext source gates."""

from __future__ import annotations

import re
from dataclasses import dataclass, field
from itertools import chain


_CHAR_LITERAL_RE = re.compile(
    r"'(?:[^\\'\n]|\\(?:[nrt0\\'\"]|x[0-9A-Fa-f]{2}|u\{[0-9A-Fa-f_]{1,6}\}))'"
)
_CFG_TEST_RE = re.compile(r"#\s*\[\s*cfg\s*\(\s*test\s*\)\s*\]")
_RAW_STRING_START_RE = re.compile(r'(?:br|cr|r)(?P<hashes>#{0,255})"')
_LEXICAL_TOKEN_RE = re.compile(
    r"//|/\*|(?<![A-Za-z0-9_])(?:br|cr|r)#{0,255}\"|"
    + _CHAR_LITERAL_RE.pattern
    + r'|[bc]?"'
)
_BLOCK_COMMENT_DELIMITER_RE = re.compile(r"/\*|\*/")
_NON_NEWLINE_RE = re.compile(r"[^\n]")
_MULTI_PUNCTUATION = tuple(
    sorted(
        {
            "..=", "...", "::", "->", "=>", "==", "!=", "<=", ">=", "&&",
            "||", "+=", "-=", "*=", "/=", "%=", "&=", "|=", "^=", "<<", ">>",
            "..",
        },
        key=len,
        reverse=True,
    )
)


@dataclass(frozen=True)
class RustToken:
    kind: str
    text: str
    start: int = field(default=0, compare=False, repr=False)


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


def _normal_string_end(source: str, quote_start: int) -> int:
    cursor = quote_start + 1
    while True:
        quote = source.find('"', cursor)
        if quote < 0:
            return len(source)
        backslash_count = 0
        index = quote - 1
        while index >= quote_start and source[index] == "\\":
            backslash_count += 1
            index -= 1
        if backslash_count % 2 == 0:
            return quote + 1
        cursor = quote + 1


def _block_comment_end(source: str, start: int) -> int:
    depth = 1
    cursor = start + 2
    while match := _BLOCK_COMMENT_DELIMITER_RE.search(source, cursor):
        depth += 1 if match.group(0) == "/*" else -1
        cursor = match.end()
        if depth == 0:
            return cursor
    return len(source)


def _blank_lexical_segment(source: str, start: int, end: int) -> str:
    return _NON_NEWLINE_RE.sub(" ", source[start:end])


def mask_comments_and_literals(source: str) -> str:
    """Blank comments and literals while preserving offsets and line breaks."""

    pieces: list[str] = []
    copied_through = 0
    search_from = 0
    while match := _LEXICAL_TOKEN_RE.search(source, search_from):
        start = match.start()
        token = match.group(0)
        if token == "//":
            end = source.find("\n", match.end())
            end = len(source) if end < 0 else end
        elif token == "/*":
            end = _block_comment_end(source, start)
        elif token.startswith(("r", "br", "cr")):
            end = _raw_string_end(source, start)
            if end is None:
                search_from = match.end()
                continue
        elif token.startswith("'"):
            end = match.end()
        else:
            end = _normal_string_end(source, match.end() - 1)
        pieces.append(source[copied_through:start])
        pieces.append(_blank_lexical_segment(source, start, end))
        copied_through = end
        search_from = end
    pieces.append(source[copied_through:])
    return "".join(pieces)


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


def _token_raw_string_end(source: str, start: int) -> int | None:
    index = start
    if source.startswith(("br", "rb"), index):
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
    terminator = '"' + source[hash_start:index]
    end = source.find(terminator, index + 1)
    if end < 0:
        raise ValueError("unterminated Rust raw string literal")
    return end + len(terminator)


def _token_block_comment_end(source: str, start: int) -> int:
    depth = 1
    index = start + 2
    while index < len(source) and depth:
        if source.startswith("/*", index):
            depth += 1
            index += 2
        elif source.startswith("*/", index):
            depth -= 1
            index += 2
        else:
            index += 1
    if depth:
        raise ValueError("unterminated Rust block comment")
    return index


def lex_rust(source: str) -> list[RustToken]:
    """Tokenize Rust sufficiently for repository source-policy checks."""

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
            index = _token_block_comment_end(source, index)
            continue

        raw_end = _token_raw_string_end(source, index)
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
            while end < len(source) and (source[end] == "_" or source[end].isalnum()):
                end += 1
            tokens.append(RustToken("ident", source[index:end], index))
            index = end
            continue
        if char.isdigit():
            end = index + 1
            while end < len(source) and (source[end].isalnum() or source[end] in {"_", "."}):
                end += 1
            tokens.append(RustToken("literal", source[index:end], index))
            index = end
            continue
        punctuation = next(
            (item for item in _MULTI_PUNCTUATION if source.startswith(item, index)),
            char,
        )
        tokens.append(RustToken("punct", punctuation, index))
        index += len(punctuation)
    return tokens
