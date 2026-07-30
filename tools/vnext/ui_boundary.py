#!/usr/bin/env python3
"""Enforce the concrete, portable vNext ``fret-ui`` boundary.

The source half scans only production Rust surfaces and rejects the retired application-host
generation. The dependency half uses Cargo metadata resolve graphs for the host and wasm targets;
it never infers package identity from a dependency alias or from ``cargo tree`` text.
"""

from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
import tomllib
from collections import deque
from dataclasses import dataclass
from pathlib import Path
from typing import Any, Iterable, Mapping, Sequence

TOOLS_DIR = Path(__file__).resolve().parents[1]
if str(TOOLS_DIR) not in sys.path:
    sys.path.insert(0, str(TOOLS_DIR))

from vnext.rust_source import (  # noqa: E402
    mask_comments_literals_and_cfg_test_items as _mask_production_rust,
    matching_delimiter as _matching_delimiter,
)
from vnext_topology.workspace import (  # noqa: E402
    workspace_packages as _workspace_packages,
)

WORKSPACE_ROOT = Path(__file__).resolve().parents[2]
UI_SOURCE_ROOT = Path("crates/fret-ui/src")
ACTION_SOURCE = Path("action.rs")
ACTION_SOURCE_DIR = Path("action")
ACCESSIBILITY_SOURCE_DIR = Path("accessibility")
ACCESSIBILITY_OWNER_SOURCES = frozenset(
    {
        Path("tree/ui_tree_accessibility.rs"),
        Path("declarative/host_widget/accessibility.rs"),
    }
)
ACCESSIBILITY_ACTION_INGRESS = (
    Path("tree/ui_tree_accessibility.rs"),
    "dispatch_accessibility_action",
)
CURRENT_UI_DOCS = (
    Path("crates/fret-runtime/README.md"),
    Path("crates/fret-ui/README.md"),
    Path("crates/fret-app/README.md"),
    Path("docs/action-hooks.md"),
    Path("docs/crate-usage-guide.md"),
    Path("docs/shadcn-declarative-progress.md"),
    Path("docs/service-injection-and-overrides.md"),
    Path("docs/node-graph-how-to-build-like-xyflow.md"),
    Path("ecosystem/fret/README.md"),
    Path("ecosystem/fret-ui-kit/README.md"),
    Path("ecosystem/fret-ui-shadcn/README.md"),
)
REQUIRED_METADATA_PROFILES = ("host", "wasm")
WASM_TARGET = "wasm32-unknown-unknown"
DISPOSITION_MANIFEST = Path("tools/vnext/package_disposition.toml")
PORTABLE_INSTRUMENTATION_ROLE = "portable-instrumentation"

FORBIDDEN_SOURCE_SYMBOLS = (
    "UiHost",
    "GlobalsHost",
    "ModelsHost",
    "CommandsHost",
    "EffectSink",
    "TimeHost",
    "DragHost",
)

POLICY_ROOT_EXPORT_TERMS = (
    "Dialog",
    "Popover",
    "Menu",
    "Tooltip",
    "Dismiss",
    "AutoFocus",
    "FocusTrap",
    "RovingFocus",
    "Typeahead",
    "ScrollDismiss",
    "HoverIntent",
    "ResizablePanelGroup",
)
_EXTERNALLY_PUBLIC_ROOT_ITEM_RE = re.compile(
    r"\bpub\b(?!\s*\()\s+"
    r"(?:"
    r"(?P<use>use\s+[^;]+;)"
    r"|(?:(?:unsafe|async|const)\s+)*(?P<kind>type|struct|enum|trait|fn|mod)\s+"
    r"(?P<name>[A-Za-z_][A-Za-z0-9_]*)[^;{]*(?:;|\{)"
    r")"
)
_POLICY_PUBLIC_MEMBER_PATTERNS = (
    (
        "scroll-dismiss",
        re.compile(r"\bpub\s+fn\s+\w*scroll_dismiss\w*\b"),
    ),
    (
        "dismiss-action-hook",
        re.compile(
            r"\bpub\s+(?:enum|struct|type)\s+"
            r"(?:DismissReason|DismissRequestCx|OnDismissRequest|"
            r"OnDismissiblePointerMove)\b"
        ),
    ),
    (
        "dismissible-public-member",
        re.compile(
            r"(?i)\bpub\s+(?:fn|struct|enum|type|mod)\s+\w*dismissible\w*\b"
        ),
    ),
    (
        "auto-focus-action-hook",
        re.compile(
            r"\bpub\s+(?:struct|type)\s+"
            r"(?:AutoFocusRequestCx|OnOpenAutoFocus|OnCloseAutoFocus)\b"
        ),
    ),
)
_POLICY_PUBLIC_MEMBER_CANDIDATE_RE = re.compile(
    r"scroll_dismiss|dismiss|auto_?focus", re.IGNORECASE
)

PORTABLE_WEB_EXCEPTION_PACKAGES = frozenset(
    {"web-time", "js-sys", "wasm-bindgen"}
)


@dataclass(frozen=True)
class Violation:
    rule: str
    message: str
    path: Path | None = None
    line_no: int | None = None


@dataclass(frozen=True)
class PackageBoundary:
    role: str
    path: Path
    migration_state: str


@dataclass(frozen=True)
class BoundaryPolicy:
    packages: Mapping[str, PackageBoundary]

    def role(self, package_name: str) -> str | None:
        package = self.packages.get(package_name)
        return package.role if package is not None else None


def _production_rust_files(source_root: Path) -> Iterable[Path]:
    if not source_root.is_dir():
        raise FileNotFoundError(f"missing production Rust source root: {source_root}")
    for path in sorted(source_root.rglob("*.rs")):
        relative = path.relative_to(source_root)
        if "tests" in relative.parts or path.name == "tests.rs":
            continue
        yield path


def _line_no(source: str, offset: int) -> int:
    return source.count("\n", 0, offset) + 1


def _element_context_has_host_argument(source: str, angle_start: int) -> bool:
    index = angle_start + 1
    while index < len(source) and source[index].isspace():
        index += 1
    if index >= len(source) or source[index] != "'":
        return True
    index += 1
    lifetime = re.match(r"(?:[A-Za-z_][A-Za-z0-9_]*|_)", source[index:])
    if lifetime is None:
        return True
    index += lifetime.end()
    while index < len(source) and source[index].isspace():
        index += 1
    if index < len(source) and source[index] == ",":
        index += 1
        while index < len(source) and source[index].isspace():
            index += 1
    return index >= len(source) or source[index] != ">"


def _host_generic_matches(source: str) -> Iterable[tuple[str, int]]:
    pattern = re.compile(r"\b(UiTree|ElementContext|Widget)\s*(?:::\s*)?<")
    for match in pattern.finditer(source):
        ui_type = match.group(1)
        angle_start = source.find("<", match.start(1) + len(ui_type), match.end())
        if ui_type != "ElementContext" or _element_context_has_host_argument(
            source, angle_start
        ):
            yield ui_type, match.start(1)


_PUBLIC_TRAIT_RE = re.compile(
    r"\bpub(?:\s*\([^)]*\))?\s+(?:unsafe\s+)?trait\s+"
    r"([A-Za-z_][A-Za-z0-9_]*)\b"
)
_CATCH_ALL_TRAIT_NAME_RE = re.compile(
    r"^(?:(?:Application|App|Runtime|Fret|Ui)(?:Host|Services?|Context|Container)|"
    r"Ui[A-Za-z0-9_]*ActionHost(?:Ext)?|Host)$"
)
_CATCH_ALL_CAPABILITY_FAMILIES = (
    re.compile(r"\b(?:Application|ModelStore|models_mut|with_global_mut|global_mut)\b"),
    re.compile(r"\b(?:Effect|push_effect|request_redraw|record_transient_event)\b"),
    re.compile(r"\b(?:CommandId|ActionId|dispatch_command|command_availability)\b"),
    re.compile(
        r"\b(?:TimerToken|ClipboardToken|next_timer_token|next_clipboard_token|"
        r"next_share_sheet_token)\b"
    ),
    re.compile(
        r"\b(?:request_focus|begin_drag|cancel_drag|capture_pointer|"
        r"release_pointer_capture|set_cursor_icon)\b"
    ),
)
_ACTION_DYN_TRAIT_RE = re.compile(
    r"\bdyn\s+"
    r"(?:(?:Send|Sync|'[A-Za-z_][A-Za-z0-9_]*)\s*\+\s+)*"
    r"(?:for\s*<[^>]+>\s*)?"
    r"(?:(?:[A-Za-z_][A-Za-z0-9_]*)\s*::\s*)*"
    r"([A-Za-z_][A-Za-z0-9_]*)\b"
)
_ACTION_ALLOWED_DYN_TRAITS = frozenset(
    {"Any", "Error", "Fn", "FnMut", "FnOnce", "Future", "Iterator", "Send", "Sync"}
)
_PUBLIC_STRUCT_RE = re.compile(
    r"\bpub(?:\s*\([^)]*\))?\s+struct\s+([A-Za-z_][A-Za-z0-9_]*)\b"
)
_EXTERNALLY_PUBLIC_NAMED_FIELD_RE = re.compile(
    r"(?m)^\s*pub(?!\s*\()\s+[A-Za-z_][A-Za-z0-9_]*\s*:\s*([^,\n}]+)"
)
_EXTERNALLY_PUBLIC_TUPLE_FIELD_RE = re.compile(
    r"(?:\(|,)\s*pub(?!\s*\()\s+([^,\n)]+)"
)
_PUBLIC_FREE_FN_RE = re.compile(
    r"\bpub(?:\s*\([^)]*\))?\s+(?:unsafe\s+)?(?:async\s+)?(?:const\s+)?fn\s+"
    r"([A-Za-z_][A-Za-z0-9_]*)\b"
)
_EXTERNALLY_PUBLIC_FN_RE = re.compile(
    r"\bpub\b(?!\s*\()\s+(?:unsafe\s+)?(?:async\s+)?(?:const\s+)?fn\s+"
    r"([A-Za-z_][A-Za-z0-9_]*)\b"
)
_RAW_ACTION_AUTHORITY_RE = re.compile(r"\b(?:Application|ModelStore)\b")
_SIGNATURE_MACRO_RE = re.compile(
    r"\b[A-Za-z_][A-Za-z0-9_]*(?:\s*::\s*[A-Za-z_][A-Za-z0-9_]*)*"
    r"\s*!\s*[({\[]"
)
_TYPE_ALIAS_RE = re.compile(
    r"\b(?:pub(?:\s*\([^)]*\))?\s+)?type\s+"
    r"([A-Za-z_][A-Za-z0-9_]*)\b[^;=]*=\s*([^;]+);"
)
_EXTERNALLY_PUBLIC_TYPE_ALIAS_RE = re.compile(
    r"\bpub\b(?!\s*\()\s+type\s+"
    r"([A-Za-z_][A-Za-z0-9_]*)\b[^;=]*=\s*([^;]+);"
)
_USE_ITEM_RE = re.compile(
    r"\b(?P<visibility>pub(?:\s*\([^)]*\))?\s+)?use\s+"
    r"(?P<body>[^;]+);"
)
_DEREF_IMPL_RE = re.compile(
    r"\bimpl(?:\s*<[^>{;]*>)?\s+"
    r"(?:(?:std\s*::\s*ops|core\s*::\s*ops)\s*::\s*)?"
    r"Deref(?:Mut)?\s+for\s+([A-Za-z_][A-Za-z0-9_]*)\b"
)
_IMPL_RE = re.compile(r"\bimpl\b")
_FUNCTION_RE = re.compile(r"\bfn\s+([A-Za-z_][A-Za-z0-9_]*)\b")
_ACCESSIBILITY_UI_SERVICES_RE = re.compile(r"\bUiServices\b")
_ACCESSIBILITY_SYNTHESIS_RE = re.compile(
    r"\b(KeyDown|KeyUp|KeyCode|dispatch_event|dispatch_command)\b"
)
_ACCESSIBILITY_ROLE_RE = re.compile(
    r"\b(?:SemanticsRole|role|[A-Za-z_][A-Za-z0-9_]*(?:_role|role_)[A-Za-z0-9_]*)\b",
    re.IGNORECASE,
)
_ACCESSIBILITY_ACTION_ALIAS_RE = re.compile(
    r"\b(?:"
    r"type\s+[A-Za-z_][A-Za-z0-9_]*(?:\s*<[^;=]*>)?\s*=\s*"
    r"(?:(?:[A-Za-z_][A-Za-z0-9_]*)\s*::\s*)*"
    r"SemanticsAction(?:Request|Outcome)\b"
    r"|SemanticsAction(?:Request|Outcome)\s+as\s+[A-Za-z_][A-Za-z0-9_]*\b"
    r")"
)


def _braced_item_range(source: str, start: int) -> tuple[int, int] | None:
    opening = source.find("{", start)
    terminator = source.find(";", start)
    if opening < 0 or (0 <= terminator < opening):
        return None
    return opening, _matching_delimiter(source, opening, "{", "}")


def _item_text(source: str, start: int) -> str:
    braced = _braced_item_range(source, start)
    if braced is not None:
        return source[start : braced[1]]
    terminator = source.find(";", start)
    return source[start:] if terminator < 0 else source[start : terminator + 1]


def _public_trait_items(source: str) -> Iterable[tuple[str, int, str]]:
    for match in _PUBLIC_TRAIT_RE.finditer(source):
        yield match.group(1), match.start(1), _item_text(source, match.start())


def _capability_family_indices(body: str) -> set[int]:
    return {
        index
        for index, pattern in enumerate(_CATCH_ALL_CAPABILITY_FAMILIES)
        if pattern.search(body) is not None
    }


def _capability_families_are_catch_all(families: set[int]) -> bool:
    return (0 in families and len(families) >= 2) or len(families) >= 3


def _trait_supertrait_names(name: str, item: str) -> set[str]:
    opening = item.find("{")
    header = item if opening < 0 else item[:opening]
    declaration = re.search(rf"\btrait\s+{re.escape(name)}\b", header)
    if declaration is None:
        return set()
    bounds = header[declaration.end() :]
    colon = bounds.find(":")
    if colon < 0:
        return set()
    where_clause = bounds.find("where", colon + 1)
    if where_clause >= 0:
        bounds = bounds[colon + 1 : where_clause]
    else:
        bounds = bounds[colon + 1 :]
    return set(re.findall(r"\b[A-Za-z_][A-Za-z0-9_]*\b", bounds))


def _scan_public_catch_all_traits(
    source_records: Sequence[tuple[Path, Path, str, str]],
) -> list[Violation]:
    records: list[tuple[str, set[str], set[int], Path, int]] = []
    for relative, source_relative, original, source in source_records:
        if _is_action_source(source_relative):
            continue
        for name, offset, item in _public_trait_items(source):
            records.append(
                (
                    name,
                    _trait_supertrait_names(name, item),
                    _capability_family_indices(item),
                    relative,
                    _line_no(original, offset),
                )
            )

    families_by_name: dict[str, set[int]] = {}
    for name, _parents, families, _path, _line in records:
        families_by_name.setdefault(name, set()).update(families)

    changed = True
    while changed:
        changed = False
        for name, parents, families, _path, _line in records:
            resolved = set(families)
            for parent in parents:
                resolved.update(families_by_name.get(parent, set()))
            known = families_by_name.setdefault(name, set())
            if not resolved.issubset(known):
                known.update(resolved)
                changed = True

    violations: list[Violation] = []
    for name, _parents, _families, path, line_no in records:
        if name in FORBIDDEN_SOURCE_SYMBOLS:
            continue
        if not (
            _CATCH_ALL_TRAIT_NAME_RE.fullmatch(name)
            or _capability_families_are_catch_all(families_by_name[name])
        ):
            continue
        violations.append(
            Violation(
                "public-catch-all-host",
                f"public trait {name!r} recreates a replaceable application host",
                path,
                line_no,
            )
        )
    return violations


def _scan_public_raw_authority_exports(
    original: str, source: str, relative: Path
) -> list[Violation]:
    violations: list[Violation] = []
    for match in _EXTERNALLY_PUBLIC_TYPE_ALIAS_RE.finditer(source):
        authority = _RAW_ACTION_AUTHORITY_RE.search(match.group(2))
        if authority is None:
            continue
        violations.append(
            Violation(
                "public-raw-authority-alias",
                f"fret-ui publicly aliases raw {authority.group(0)} authority as "
                f"{match.group(1)!r}",
                relative,
                _line_no(original, match.start(1)),
            )
        )
    for match in _USE_ITEM_RE.finditer(source):
        visibility = match.group("visibility")
        if visibility is None or visibility.strip() != "pub":
            continue
        authority = _RAW_ACTION_AUTHORITY_RE.search(match.group("body"))
        if authority is None:
            continue
        violations.append(
            Violation(
                "public-raw-authority-alias",
                f"fret-ui publicly re-exports raw {authority.group(0)} authority",
                relative,
                _line_no(original, match.start()),
            )
        )
    return violations


def _scan_action_source(
    original: str, source: str, relative: Path
) -> list[Violation]:
    violations: list[Violation] = []
    impl_ranges = _impl_ranges(source)
    for match in _TYPE_ALIAS_RE.finditer(source):
        if _inside_ranges(match.start(), impl_ranges):
            continue
        authority = _RAW_ACTION_AUTHORITY_RE.search(match.group(2))
        if authority is None:
            continue
        violations.append(
            Violation(
                "public-action-raw-authority-alias",
                f"action source aliases raw {authority.group(0)} authority as "
                f"{match.group(1)!r}",
                relative,
                _line_no(original, match.start(1)),
            )
        )
    for match in _USE_ITEM_RE.finditer(source):
        body = match.group("body")
        for authority in _RAW_ACTION_AUTHORITY_RE.finditer(body):
            tail = body[authority.end() :]
            renamed = re.match(
                r"\s+as\s+([A-Za-z_][A-Za-z0-9_]*)", tail
            )
            if match.group("visibility") is None and renamed is None:
                continue
            exposed_name = (
                renamed.group(1) if renamed is not None else authority.group(0)
            )
            violations.append(
                Violation(
                    "public-action-raw-authority-alias",
                    f"action source exposes raw {authority.group(0)} authority as "
                    f"{exposed_name!r}",
                    relative,
                    _line_no(original, match.start()),
                )
            )
    for match in _DEREF_IMPL_RE.finditer(source):
        violations.append(
            Violation(
                "public-action-deref-authority",
                f"action context {match.group(1)!r} must expose explicit capabilities "
                "instead of Deref authority",
                relative,
                _line_no(original, match.start(1)),
            )
        )
    for trait_name, offset, _body in _public_trait_items(source):
        violations.append(
            Violation(
                "public-action-capability-trait",
                f"action.rs exposes public capability trait {trait_name!r}",
                relative,
                _line_no(original, offset),
            )
        )
    for match in _ACTION_DYN_TRAIT_RE.finditer(source):
        trait_name = match.group(1)
        if trait_name in _ACTION_ALLOWED_DYN_TRAITS:
            continue
        violations.append(
            Violation(
                "public-action-dyn-host",
                f"action.rs retains trait-object capability {trait_name!r}",
                relative,
                _line_no(original, match.start(1)),
            )
        )
    for match in _PUBLIC_STRUCT_RE.finditer(source):
        name = match.group(1)
        item = _item_text(source, match.start())
        adapter_name = re.search(r"(?:Adapter|Bridge)$", name) is not None
        raw_public_field = any(
            _RAW_ACTION_AUTHORITY_RE.search(field.group(1)) is not None
            for pattern in (
                _EXTERNALLY_PUBLIC_NAMED_FIELD_RE,
                _EXTERNALLY_PUBLIC_TUPLE_FIELD_RE,
            )
            for field in pattern.finditer(item)
        )
        if not adapter_name and not raw_public_field:
            continue
        violations.append(
            Violation(
                "public-action-adapter",
                f"action.rs exposes application capability adapter {name!r}",
                relative,
                _line_no(original, match.start(1)),
            )
        )
    for match in _EXTERNALLY_PUBLIC_FN_RE.finditer(source):
        function_name = match.group(1)
        if function_name in {"models", "models_mut"}:
            violations.append(
                Violation(
                    "public-action-model-store-accessor",
                    f"action.rs public function {function_name!r} preserves the retired "
                    "model-store accessor vocabulary",
                    relative,
                    _line_no(original, match.start(1)),
                )
            )
        item_range = _braced_item_range(source, match.end())
        if item_range is None:
            terminator = source.find(";", match.end())
            signature_end = len(source) if terminator < 0 else terminator
        else:
            signature_end = item_range[0]
        signature = source[match.start() : signature_end]
        authority = _RAW_ACTION_AUTHORITY_RE.search(signature)
        if authority is not None:
            violations.append(
                Violation(
                    "public-action-raw-authority",
                    f"action.rs public function {function_name!r} exposes raw "
                    f"{authority.group(0)} authority",
                    relative,
                    _line_no(original, authority.start() + match.start()),
                )
            )
            continue
        signature_macro = _SIGNATURE_MACRO_RE.search(signature)
        if signature_macro is not None:
            violations.append(
                Violation(
                    "public-action-unresolved-signature-macro",
                    f"action.rs public function {function_name!r} uses a type-position "
                    "macro, so raw authority cannot be proven absent",
                    relative,
                    _line_no(original, signature_macro.start() + match.start()),
                )
            )
    return violations


def _is_accessibility_owner_source(relative: Path) -> bool:
    return (
        relative in ACCESSIBILITY_OWNER_SOURCES
        or relative == ACCESSIBILITY_SOURCE_DIR / "mod.rs"
        or ACCESSIBILITY_SOURCE_DIR in relative.parents
    )


def _is_action_source(relative: Path) -> bool:
    return relative == ACTION_SOURCE or ACTION_SOURCE_DIR in relative.parents


def _impl_ranges(source: str) -> list[tuple[int, int]]:
    ranges: list[tuple[int, int]] = []
    for match in _IMPL_RE.finditer(source):
        braced = _braced_item_range(source, match.end())
        if braced is not None:
            ranges.append(braced)
    return ranges


def _inside_ranges(offset: int, ranges: Sequence[tuple[int, int]]) -> bool:
    return any(start < offset < end for start, end in ranges)


def _function_items(source: str) -> Iterable[tuple[str, int, str, str]]:
    for match in _FUNCTION_RE.finditer(source):
        braced = _braced_item_range(source, match.end())
        if braced is None:
            continue
        yield (
            match.group(1),
            match.start(1),
            source[match.start() : braced[0]],
            source[braced[0] : braced[1]],
        )


def _trait_function_signatures(
    source: str,
) -> Iterable[tuple[str, int, str]]:
    for trait_match in _PUBLIC_TRAIT_RE.finditer(source):
        trait_range = _braced_item_range(source, trait_match.end())
        if trait_range is None:
            continue
        body_start = trait_range[0] + 1
        body = source[body_start : trait_range[1] - 1]
        cursor = 0
        while match := _FUNCTION_RE.search(body, cursor):
            item_range = _braced_item_range(body, match.end())
            if item_range is None:
                terminator = body.find(";", match.end())
                signature_end = len(body) if terminator < 0 else terminator
                cursor = len(body) if terminator < 0 else terminator + 1
            else:
                signature_end = item_range[0]
                cursor = item_range[1]
            yield (
                match.group(1),
                body_start + match.start(1),
                body[match.start() : signature_end],
            )


def _is_accessibility_action_execution(function_name: str, signature: str) -> bool:
    if re.search(r"\bSemanticsAction(?:Request|Outcome)?\b", signature) is not None:
        return True
    if "accessibility_action" in function_name:
        return not any(
            excluded in function_name
            for excluded in ("capabilit", "bind", "publish", "query")
        )
    return (
        "action" in function_name
        and function_name.startswith(("dispatch", "execute", "handle", "perform"))
    )


def _scan_accessibility_source(
    original: str, source: str, relative: Path
) -> list[Violation]:
    violations: list[Violation] = []
    impl_ranges = _impl_ranges(source)
    for match in _PUBLIC_FREE_FN_RE.finditer(source):
        if _inside_ranges(match.start(), impl_ranges):
            continue
        function_name = match.group(1)
        violations.append(
            Violation(
                "accessibility-module-public-free-function",
                f"accessibility owner exposes module-level function {function_name!r}",
                relative,
                _line_no(original, match.start(1)),
            )
        )
    for match in _ACCESSIBILITY_UI_SERVICES_RE.finditer(source):
        violations.append(
            Violation(
                "accessibility-ui-services-ingress",
                "accessibility owner accepts retired UiServices ingress",
                relative,
                _line_no(original, match.start()),
            )
        )
    for match in _ACCESSIBILITY_SYNTHESIS_RE.finditer(source):
        violations.append(
            Violation(
                "accessibility-input-synthesis",
                f"accessibility owner synthesizes input through {match.group(1)!r}",
                relative,
                _line_no(original, match.start(1)),
            )
        )
    return violations


def _scan_accessibility_role_dispatch(
    source_records: Sequence[tuple[Path, Path, str, str]],
) -> list[Violation]:
    functions: list[tuple[str, int, str, str, Path, str]] = []
    for relative, source_relative, original, source in source_records:
        if not _is_accessibility_owner_source(source_relative):
            continue
        for function_name, offset, signature, body in _function_items(source):
            functions.append(
                (function_name, offset, signature, body, relative, original)
            )

    by_name: dict[str, list[int]] = {}
    for index, (function_name, *_rest) in enumerate(functions):
        by_name.setdefault(function_name, []).append(index)

    reachable = {
        index
        for index, (function_name, _offset, signature, _body, _path, _original)
        in enumerate(functions)
        if _is_accessibility_action_execution(function_name, signature)
    }
    queue = deque(reachable)
    while queue:
        index = queue.popleft()
        body = functions[index][3]
        for called_name, candidates in by_name.items():
            call_sites = re.finditer(
                rf"\b{re.escape(called_name)}\s*\(", body
            )
            if not any(
                not body[: call.start()].rstrip().endswith(("::", "."))
                for call in call_sites
            ):
                continue
            for candidate in candidates:
                if candidate in reachable:
                    continue
                reachable.add(candidate)
                queue.append(candidate)

    violations: list[Violation] = []
    for index in sorted(reachable):
        function_name, offset, _signature, body, relative, original = functions[index]
        if _ACCESSIBILITY_ROLE_RE.search(body) is None:
            continue
        violations.append(
            Violation(
                "accessibility-role-dispatch",
                f"accessibility action execution path reaches role dispatch in "
                f"{function_name!r}",
                relative,
                _line_no(original, offset),
            )
        )
    return violations


def _public_accessibility_action_ingresses(
    original: str,
    source: str,
    root_relative: Path,
    source_relative: Path,
) -> list[tuple[Path, str, Path, int]]:
    ingresses: list[tuple[Path, str, Path, int]] = []
    for function_name, offset, signature in _trait_function_signatures(source):
        if (
            re.search(r"\bSemanticsActionRequest\b", signature) is None
            or re.search(r"\bSemanticsActionOutcome\b", signature) is None
        ):
            continue
        ingresses.append(
            (
                source_relative,
                function_name,
                root_relative,
                _line_no(original, offset),
            )
        )
    for match in _EXTERNALLY_PUBLIC_FN_RE.finditer(source):
        opening = source.find("{", match.end())
        terminator = source.find(";", match.end())
        if terminator >= 0 and (opening < 0 or terminator < opening):
            signature_end = terminator
        elif opening >= 0:
            signature_end = opening
        else:
            signature_end = len(source)
        signature = source[match.start() : signature_end]
        if (
            re.search(r"\bSemanticsActionRequest\b", signature) is None
            or re.search(r"\bSemanticsActionOutcome\b", signature) is None
        ):
            continue
        ingresses.append(
            (
                source_relative,
                match.group(1),
                root_relative,
                _line_no(original, match.start(1)),
            )
        )
    return ingresses


def _scan_public_policy_vocabulary(
    original: str,
    source: str,
    relative: Path,
    source_relative: Path,
) -> list[Violation]:
    violations: list[Violation] = []
    if source_relative == Path("lib.rs"):
        for match in _EXTERNALLY_PUBLIC_ROOT_ITEM_RE.finditer(source):
            statement = match.group(0)
            normalized = statement.casefold().replace("_", "")
            terms = [
                term
                for term in POLICY_ROOT_EXPORT_TERMS
                if term.casefold() in normalized
            ]
            if match.group("kind") == "mod":
                # The resizable-panel module is a mechanism namespace used by recipe
                # crates. Component-policy modules remain forbidden at the root.
                terms = [
                    term
                    for term in terms
                    if not (
                        term == "ResizablePanelGroup"
                        and match.group("name") == "resizable_panel_group"
                    )
                ]
            if terms:
                violations.append(
                    Violation(
                        "policy-coded-ui-root-export",
                        "fret-ui root exports component policy vocabulary: "
                        + ", ".join(terms),
                        relative,
                        _line_no(original, match.start()),
                    )
                )

    if _POLICY_PUBLIC_MEMBER_CANDIDATE_RE.search(source) is None:
        return violations

    seen_member_offsets: set[int] = set()
    for rule, pattern in _POLICY_PUBLIC_MEMBER_PATTERNS:
        for match in pattern.finditer(source):
            if match.start() in seen_member_offsets:
                continue
            seen_member_offsets.add(match.start())
            violations.append(
                Violation(
                    f"policy-coded-ui-public-member:{rule}",
                    "fret-ui public APIs must expose interaction facts; component "
                    "policy belongs in headless or recipe crates",
                    relative,
                    _line_no(original, match.start()),
                )
            )
    return violations


def scan_ui_source(
    root: Path, *, require_accessibility_ingress: bool = False
) -> list[Violation]:
    root = root.resolve()
    source_root = root / UI_SOURCE_ROOT
    violations: list[Violation] = []
    accessibility_action_ingresses: list[tuple[Path, str, Path, int]] = []
    source_records: list[tuple[Path, Path, str, str]] = []
    symbol_pattern = re.compile(
        r"\b(" + "|".join(map(re.escape, FORBIDDEN_SOURCE_SYMBOLS)) + r")\b"
    )
    for path in _production_rust_files(source_root):
        original = path.read_text(encoding="utf-8")
        source = _mask_production_rust(original)
        relative = path.resolve().relative_to(root)
        source_relative = path.relative_to(source_root)
        source_records.append((relative, source_relative, original, source))
        violations.extend(
            _scan_public_policy_vocabulary(
                original,
                source,
                relative,
                source_relative,
            )
        )
        accessibility_action_ingresses.extend(
            _public_accessibility_action_ingresses(
                original,
                source,
                relative,
                source_relative,
            )
        )

        for match in _ACCESSIBILITY_ACTION_ALIAS_RE.finditer(source):
            violations.append(
                Violation(
                    "accessibility-action-ingress-alias",
                    "SemanticsActionRequest and SemanticsActionOutcome must retain their "
                    "canonical names so the unique public dispatcher inventory cannot be hidden",
                    relative,
                    _line_no(original, match.start()),
                )
            )

        for match in symbol_pattern.finditer(source):
            symbol = match.group(1)
            violations.append(
                Violation(
                    "forbidden-ui-symbol",
                    f"production fret-ui still references retired symbol {symbol!r}",
                    relative,
                    _line_no(original, match.start(1)),
                )
            )

        for ui_type, offset in _host_generic_matches(source):
            violations.append(
                Violation(
                    "host-generic-ui-type",
                    f"{ui_type} retains a non-lifetime generic application/host argument",
                    relative,
                    _line_no(original, offset),
                )
            )

        if _is_action_source(source_relative):
            violations.extend(_scan_action_source(original, source, relative))
        else:
            violations.extend(
                _scan_public_raw_authority_exports(original, source, relative)
            )
        if _is_accessibility_owner_source(source_relative):
            violations.extend(_scan_accessibility_source(original, source, relative))

    violations.extend(_scan_public_catch_all_traits(source_records))
    violations.extend(_scan_accessibility_role_dispatch(source_records))

    observed_ingresses = [
        (source_relative, function_name)
        for source_relative, function_name, _path, _line_no_value in accessibility_action_ingresses
    ]
    if (
        require_accessibility_ingress or accessibility_action_ingresses
    ) and observed_ingresses != [ACCESSIBILITY_ACTION_INGRESS]:
        observed = ", ".join(
            f"{path.as_posix()}::{function_name}"
            for path, function_name in observed_ingresses
        ) or "none"
        unexpected = next(
            (
                ingress
                for ingress in accessibility_action_ingresses
                if ingress[:2] != ACCESSIBILITY_ACTION_INGRESS
            ),
            accessibility_action_ingresses[0] if accessibility_action_ingresses else None,
        )
        violations.append(
            Violation(
                "accessibility-action-ingress-count",
                "fret-ui must expose exactly one public SemanticsActionRequest -> "
                "SemanticsActionOutcome ingress at "
                f"{ACCESSIBILITY_ACTION_INGRESS[0].as_posix()}::"
                f"{ACCESSIBILITY_ACTION_INGRESS[1]}; found {observed}",
                unexpected[2] if unexpected is not None else None,
                unexpected[3] if unexpected is not None else None,
            )
        )

    return violations


_RETIRED_UI_DOC_PATTERNS = (
    (re.compile(r"\bUiHost\b"), "UiHost"),
    (re.compile(r"\bui_host\b"), "ui_host module"),
    (re.compile(r"\bGlobalsHost\b"), "GlobalsHost"),
    (
        re.compile(r"\bUi[A-Za-z0-9_]*ActionHost(?:Ext)?\b"),
        "Ui*ActionHost",
    ),
    (re.compile(r"\bfret_app\s*::\s*App\b"), "fret_app::App"),
    (re.compile(r"\bfret\s*::\s*App\b"), "fret::App"),
    (re.compile(r"\bfret\s*::\s*app\s*::\s*App\b"), "fret::app::App"),
    (re.compile(r"&\s*mut\s+App\b"), "raw App callback type"),
    (
        re.compile(r"\bRenderContextAccess\s*<[^>\n]*,"),
        "host-generic RenderContextAccess",
    ),
    (
        re.compile(r"\bElementContext\s*<[^>\n]*,"),
        "ElementContext with a host type argument",
    ),
    (
        re.compile(r"\bElementContext\s*<\s*(?!')[^>,\n]+\s*>"),
        "ElementContext with a host-only type argument",
    ),
    (
        re.compile(r"\bIntoUiElement\s*<[^>\n]+>"),
        "generic IntoUiElement",
    ),
    (
        re.compile(
            r"\.listen\s*\(\s*\|\s*[^|,\n]+\s*,\s*[^|\n]+\|"
        ),
        "two-parameter listener callback",
    ),
)


def scan_current_ui_docs(root: Path) -> list[Violation]:
    """Reject retired host shapes in the small set of current U7 teaching surfaces."""

    root = root.resolve()
    violations: list[Violation] = []
    for relative in CURRENT_UI_DOCS:
        path = root / relative
        if not path.is_file():
            violations.append(
                Violation(
                    "missing-current-ui-doc",
                    "current UI documentation gate lost a required teaching surface",
                    relative,
                )
            )
            continue
        source = path.read_text(encoding="utf-8")
        for pattern, shape in _RETIRED_UI_DOC_PATTERNS:
            for match in pattern.finditer(source):
                violations.append(
                    Violation(
                        "retired-ui-host-doc-shape",
                        f"current UI documentation still teaches retired {shape}",
                        relative,
                        _line_no(source, match.start()),
                    )
                )
    return violations


_PUBLIC_INSTRUMENTATION_FN_RE = re.compile(
    r"\bpub\s+(?:unsafe\s+)?(?:async\s+)?(?:const\s+)?fn\s+"
    r"([A-Za-z_][A-Za-z0-9_]*)\b"
)
_PUBLIC_INSTRUMENTATION_NON_FN_RE = re.compile(
    r"\bpub\s+(struct|enum|trait|type|static|const(?!\s+fn\b)|mod|use|macro)\b"
)
_EXPORTED_INSTRUMENTATION_MACRO_RE = re.compile(
    r"#\s*\[\s*macro_export\s*\]"
)
_INSTRUMENTATION_RUNTIME_SOURCE_PATTERNS = (
    (
        re.compile(
            r"\b[A-Za-z0-9_]*(?:collector|exporter|subscriber)[A-Za-z0-9_]*\b",
            re.IGNORECASE,
        ),
        "collector/exporter/subscriber implementation",
    ),
    (
        re.compile(
            r"\b[A-Za-z0-9_]*(?:set_global_default|set_default|try_init|install|spawn)"
            r"[A-Za-z0-9_]*\b"
        ),
        "runtime installation or task ownership",
    ),
    (
        re.compile(r"\b(?:Runtime|Registry|OnceLock|LazyLock)\b"),
        "global diagnostics runtime state",
    ),
    (re.compile(r"\b(?:pub\s+)?static\s+[A-Za-z_]"), "global static state"),
    (re.compile(r"\bthread_local\s*!"), "thread-local runtime state"),
    (
        re.compile(r"\bstd\s*::\s*(?:thread|net|fs|process)\b"),
        "thread, I/O, or process runtime",
    ),
)


def scan_portable_instrumentation_source(
    root: Path, policy: BoundaryPolicy
) -> list[Violation]:
    root = root.resolve()
    violations: list[Violation] = []
    for package_name, package in sorted(policy.packages.items()):
        if (
            package.role != PORTABLE_INSTRUMENTATION_ROLE
            or package.migration_state != "present"
        ):
            continue
        source_root = root / package.path / "src"
        for path in _production_rust_files(source_root):
            original = path.read_text(encoding="utf-8")
            source = _mask_production_rust(original)
            relative = path.resolve().relative_to(root)
            for match in _PUBLIC_INSTRUMENTATION_FN_RE.finditer(source):
                function_name = match.group(1)
                if function_name.startswith("measure"):
                    continue
                violations.append(
                    Violation(
                        "portable-instrumentation-public-surface",
                        f"{package_name!r} exposes non-measurement function "
                        f"{function_name!r}",
                        relative,
                        _line_no(original, match.start(1)),
                    )
                )
            for match in _PUBLIC_INSTRUMENTATION_NON_FN_RE.finditer(source):
                violations.append(
                    Violation(
                        "portable-instrumentation-public-surface",
                        f"{package_name!r} exposes public {match.group(1)!r}; portable "
                        "instrumentation may expose only measurement functions",
                        relative,
                        _line_no(original, match.start(1)),
                    )
                )
            for match in _EXPORTED_INSTRUMENTATION_MACRO_RE.finditer(source):
                violations.append(
                    Violation(
                        "portable-instrumentation-public-surface",
                        f"{package_name!r} exports a macro; portable instrumentation may "
                        "expose only measurement functions",
                        relative,
                        _line_no(original, match.start()),
                    )
                )
            for pattern, responsibility in _INSTRUMENTATION_RUNTIME_SOURCE_PATTERNS:
                for match in pattern.finditer(source):
                    violations.append(
                        Violation(
                            "portable-instrumentation-runtime",
                            f"{package_name!r} contains forbidden {responsibility}",
                            relative,
                            _line_no(original, match.start()),
                        )
                    )
    return violations


def _run_captured(argv: Sequence[str], *, root: Path) -> str:
    process = subprocess.run(
        list(argv),
        cwd=root,
        check=False,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        encoding="utf-8",
        errors="replace",
    )
    if process.returncode != 0:
        detail = process.stderr.strip() or process.stdout.strip() or "command failed"
        raise RuntimeError(f"{' '.join(argv)}: {detail}")
    return process.stdout


def _host_triple(root: Path) -> str:
    output = _run_captured(["rustc", "-vV"], root=root)
    for line in output.splitlines():
        if line.startswith("host: "):
            host = line.removeprefix("host: ").strip()
            if host:
                return host
    raise RuntimeError("rustc -vV did not report a host triple")


def _cargo_metadata(root: Path, target: str) -> dict[str, Any]:
    output = _run_captured(
        [
            "cargo",
            "metadata",
            "--locked",
            "--all-features",
            "--format-version",
            "1",
            "--filter-platform",
            target,
        ],
        root=root,
    )
    try:
        metadata = json.loads(output)
    except json.JSONDecodeError as error:
        raise RuntimeError(f"cargo metadata returned invalid JSON for {target}: {error}") from error
    if not isinstance(metadata, dict):
        raise RuntimeError(f"cargo metadata returned a non-object for {target}")
    return metadata


def load_metadata_profiles(root: Path) -> dict[str, dict[str, Any]]:
    host = _host_triple(root)
    return {
        "host": _cargo_metadata(root, host),
        "wasm": _cargo_metadata(root, WASM_TARGET),
    }


def load_boundary_policy(root: Path) -> BoundaryPolicy:
    manifest_path = root / DISPOSITION_MANIFEST
    config = tomllib.loads(manifest_path.read_text(encoding="utf-8"))
    entries = config.get("packages")
    if not isinstance(entries, dict):
        raise ValueError(f"{DISPOSITION_MANIFEST} packages must be a table")
    packages: dict[str, PackageBoundary] = {}
    for name, entry in entries.items():
        if not isinstance(name, str) or not isinstance(entry, dict):
            raise ValueError(f"{DISPOSITION_MANIFEST} has an invalid package entry")
        role = entry.get("boundary_role")
        relative_path = entry.get("path")
        migration_state = entry.get("migration_state")
        if not all(isinstance(value, str) for value in (role, relative_path, migration_state)):
            raise ValueError(
                f"{DISPOSITION_MANIFEST} package {name!r} lacks role/path/migration_state"
            )
        path = Path(relative_path)
        if path.is_absolute() or ".." in path.parts:
            raise ValueError(
                f"{DISPOSITION_MANIFEST} package {name!r} has a non-canonical path"
            )
        packages[name] = PackageBoundary(role, path, migration_state)
    return BoundaryPolicy(packages)


def _package_index(metadata: Mapping[str, Any]) -> dict[str, Mapping[str, Any]]:
    result: dict[str, Mapping[str, Any]] = {}
    for package in metadata.get("packages", []):
        if isinstance(package, dict) and isinstance(package.get("id"), str):
            result[package["id"]] = package
    return result


def _normal_graph(metadata: Mapping[str, Any]) -> dict[str, tuple[str, ...]]:
    resolve = metadata.get("resolve")
    if not isinstance(resolve, dict) or not isinstance(resolve.get("nodes"), list):
        raise ValueError("cargo metadata is missing resolve.nodes")
    graph: dict[str, tuple[str, ...]] = {}
    for node in resolve["nodes"]:
        if not isinstance(node, dict) or not isinstance(node.get("id"), str):
            continue
        normal: list[str] = []
        for dependency in node.get("deps", []):
            if not isinstance(dependency, dict) or not isinstance(dependency.get("pkg"), str):
                continue
            dep_kinds = dependency.get("dep_kinds", [])
            if any(
                isinstance(dep_kind, dict) and dep_kind.get("kind") is None
                for dep_kind in dep_kinds
            ):
                normal.append(dependency["pkg"])
        graph[node["id"]] = tuple(normal)
    return graph


def _workspace_package_id(
    metadata: Mapping[str, Any], package_name: str
) -> str | None:
    packages = _package_index(metadata)
    for package_id in metadata.get("workspace_members", []):
        package = packages.get(package_id)
        if package is not None and package.get("name") == package_name:
            return package_id
    return None


def _walk_graph(
    graph: Mapping[str, Iterable[str]], root: str, *, blocked: str | None = None
) -> tuple[set[str], dict[str, str]]:
    seen: set[str] = set()
    predecessor: dict[str, str] = {}
    queue = deque([root])
    while queue:
        package_id = queue.popleft()
        if package_id in seen:
            continue
        seen.add(package_id)
        for dependency_id in graph.get(package_id, ()):
            if dependency_id == blocked or dependency_id in seen:
                continue
            predecessor.setdefault(dependency_id, package_id)
            queue.append(dependency_id)
    return seen, predecessor


def _render_path(
    package_id: str,
    root_id: str,
    predecessor: Mapping[str, str],
    packages: Mapping[str, Mapping[str, Any]],
) -> str:
    path = [package_id]
    while path[-1] != root_id and path[-1] in predecessor:
        path.append(predecessor[path[-1]])
    path.reverse()
    return " -> ".join(str(packages[item].get("name", item)) for item in path)


def _forbidden_dependency_reason(
    package_name: str, boundary_role: str | None
) -> str | None:
    if boundary_role == "diagnostics":
        return "diagnostics runtime/owner"
    if boundary_role == "recipe":
        return "component/recipe policy"
    if boundary_role in {"legacy-policy-aggregate"}:
        return "component policy aggregate"
    if boundary_role in {"composition", "legacy-composition", "legacy-host-composition"}:
        return "composition/bootstrap policy"
    if package_name == "winit" or package_name.startswith("wgpu"):
        return "native/GPU backend"
    if package_name == "web-sys" or package_name.startswith("accesskit"):
        return "target accessibility/browser adapter"
    if package_name.startswith("subsecond") or package_name.startswith("dioxus"):
        return "live-code implementation"
    if package_name in {"fret-app", "fret-ui-app", "fret-launch"}:
        return "legacy application integration"
    if package_name.startswith("fret-render") or package_name.startswith("fret-platform"):
        return "render/platform owner"
    if package_name == "fret-bootstrap" or package_name.startswith("fret-bootstrap-"):
        return "composition/bootstrap policy"
    if package_name in {
        "fret-ui-ai",
        "fret-ui-headless",
        "fret-ui-kit",
        "fret-ui-material3",
        "fret-ui-primitives",
        "fret-ui-shadcn",
    } or (package_name.startswith("fret-") and "recipe" in package_name):
        return "component/recipe policy"
    if package_name.startswith(("fret-diag", "fret-devtools", "fretboard", "fret-renderdoc")):
        return "diagnostics policy"
    return None


_INSTRUMENTATION_RUNTIME_DEPENDENCY_PREFIXES = (
    "metrics",
    "opentelemetry",
    "perfetto",
    "prometheus",
    "sentry",
    "tracing-appender",
    "tracing-subscriber",
    "tracy",
)


def _instrumentation_dependency_reason(
    package_name: str, boundary_role: str | None
) -> str | None:
    general = _forbidden_dependency_reason(package_name, boundary_role)
    if general is not None:
        return general
    if boundary_role is not None and boundary_role != "code-free-core":
        return "workspace dependency outside the code-free core"
    if package_name.startswith(_INSTRUMENTATION_RUNTIME_DEPENDENCY_PREFIXES):
        return "collector/exporter/subscriber runtime"
    return None


def _check_instrumentation_closure(
    profile: str,
    instrumentation_id: str,
    graph: Mapping[str, Iterable[str]],
    packages: Mapping[str, Mapping[str, Any]],
    policy: BoundaryPolicy,
) -> list[Violation]:
    closure, predecessor = _walk_graph(graph, instrumentation_id)
    violations: list[Violation] = []
    for package_id in sorted(
        closure - {instrumentation_id},
        key=lambda item: str(packages[item].get("name")),
    ):
        package_name = packages[package_id].get("name")
        if not isinstance(package_name, str):
            continue
        reason = _instrumentation_dependency_reason(
            package_name, policy.role(package_name)
        )
        if reason is None:
            continue
        violations.append(
            Violation(
                "portable-instrumentation-dependency",
                f"{profile} portable instrumentation closure reaches {package_name!r} "
                f"({reason}): "
                f"{_render_path(package_id, instrumentation_id, predecessor, packages)}",
            )
        )
    return violations


def _check_profile(
    profile: str, metadata: Mapping[str, Any], policy: BoundaryPolicy
) -> list[Violation]:
    packages = _package_index(metadata)
    root_id = _workspace_package_id(metadata, "fret-ui")
    if root_id is None:
        return [
            Violation(
                "missing-fret-ui-package",
                f"{profile} metadata has no workspace package named 'fret-ui'",
            )
        ]
    graph = _normal_graph(metadata)
    runtime_id = _workspace_package_id(metadata, "fret-runtime")
    if runtime_id is None or runtime_id not in graph.get(root_id, ()):
        violations = [
            Violation(
                "missing-direct-runtime-dependency",
                f"{profile} fret-ui must have a direct normal dependency on the workspace "
                "package identity 'fret-runtime'",
            )
        ]
    else:
        violations = []
    closure, predecessor = _walk_graph(graph, root_id)
    fret_core_id = _workspace_package_id(metadata, "fret-core")
    bypass_closure, bypass_predecessor = _walk_graph(
        graph, root_id, blocked=fret_core_id
    )

    for package_id in sorted(
        closure - {root_id}, key=lambda item: str(packages[item].get("name"))
    ):
        package_name = packages[package_id].get("name")
        if not isinstance(package_name, str):
            continue
        boundary_role = policy.role(package_name)
        reason = _forbidden_dependency_reason(package_name, boundary_role)
        path_predecessor = predecessor
        if package_name in PORTABLE_WEB_EXCEPTION_PACKAGES:
            if package_id not in bypass_closure:
                continue
            reason = "web-only support outside the fret-core portability subtree"
            path_predecessor = bypass_predecessor
        if reason is None:
            continue
        violations.append(
            Violation(
                "forbidden-normal-dependency",
                f"{profile} fret-ui normal closure reaches {package_name!r} ({reason}): "
                f"{_render_path(package_id, root_id, path_predecessor, packages)}",
            )
        )
    for package_id in sorted(closure - {root_id}):
        package_name = packages[package_id].get("name")
        if (
            isinstance(package_name, str)
            and policy.role(package_name) == PORTABLE_INSTRUMENTATION_ROLE
        ):
            violations.extend(
                _check_instrumentation_closure(
                    profile, package_id, graph, packages, policy
                )
            )
    return violations


def _dependency_target_name(dependency: Mapping[str, Any]) -> str | None:
    name = dependency.get("name")
    return name if isinstance(name, str) else None


def _check_removed_fret_ui_app(metadata: Mapping[str, Any]) -> list[Violation]:
    workspace = _workspace_packages(metadata)
    violations: list[Violation] = []
    if "fret-ui-app" in workspace:
        violations.append(
            Violation(
                "removed-fret-ui-app-package-remains",
                "fret-ui-app was removed in U7 and must not remain a workspace package",
            )
        )

    consumers = {
        name
        for name, package in workspace.items()
        if name != "fret-ui-app"
        and any(
            isinstance(dependency, dict)
            and _dependency_target_name(dependency) == "fret-ui-app"
            for dependency in package.get("dependencies", [])
        )
    }
    if consumers:
        violations.append(
            Violation(
                "fret-ui-app-consumer-remains",
                "fret-ui-app must have zero active direct consumers after U7; found "
                f"{', '.join(sorted(consumers))}",
            )
        )
    return violations


def check_removed_fret_ui_app_path(root: Path) -> list[Violation]:
    bridge_path = root / "crates/fret-ui-app"
    if not bridge_path.exists():
        return []
    return [
        Violation(
            "removed-fret-ui-app-path-remains",
            "the removed fret-ui-app package path must not exist",
            bridge_path.relative_to(root),
        )
    ]


def check_metadata_profiles(
    profiles: Mapping[str, Mapping[str, Any]],
    policy: BoundaryPolicy | None = None,
) -> list[Violation]:
    policy = policy or BoundaryPolicy({})
    violations: list[Violation] = []
    for profile in REQUIRED_METADATA_PROFILES:
        metadata = profiles.get(profile)
        if metadata is None:
            violations.append(
                Violation(
                    "missing-metadata-profile",
                    f"required cargo metadata profile {profile!r} was not provided",
                )
            )
            continue
        violations.extend(_check_profile(profile, metadata, policy))

    # Package manifests are target-independent. Inspect one complete metadata package table so an
    # inactive target-specific or renamed dependency cannot evade the bridge isolation contract.
    manifest_metadata = next(
        (profiles[name] for name in REQUIRED_METADATA_PROFILES if name in profiles),
        None,
    )
    if manifest_metadata is not None:
        violations.extend(_check_removed_fret_ui_app(manifest_metadata))
    return violations


def check_repository(
    root: Path,
    profiles: Mapping[str, Mapping[str, Any]],
    policy: BoundaryPolicy,
) -> list[Violation]:
    return [
        *scan_ui_source(root, require_accessibility_ingress=True),
        *scan_current_ui_docs(root),
        *scan_portable_instrumentation_source(root, policy),
        *check_removed_fret_ui_app_path(root),
        *check_metadata_profiles(profiles, policy),
    ]


def _format_violation(violation: Violation) -> str:
    location = ""
    if violation.path is not None:
        location = violation.path.as_posix()
        if violation.line_no is not None:
            location += f":{violation.line_no}"
        location += ": "
    return f"{location}{violation.rule}: {violation.message}"


def main(argv: Sequence[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--root",
        type=Path,
        default=WORKSPACE_ROOT,
        help="Repository root (default: current Fret checkout).",
    )
    args = parser.parse_args(argv)
    root = args.root.resolve()
    try:
        policy = load_boundary_policy(root)
        profiles = load_metadata_profiles(root)
        violations = check_repository(root, profiles, policy)
    except (OSError, RuntimeError, ValueError) as error:
        print(f"error: {error}", file=sys.stderr)
        return 2

    if violations:
        print(
            f"[vnext-ui-boundary] FAIL: {len(violations)} violation(s)",
            file=sys.stderr,
        )
        for violation in violations:
            print(f"  - {_format_violation(violation)}", file=sys.stderr)
        return 1

    print(
        "[vnext-ui-boundary] ok: production UI uses concrete Application services; "
        "host + wasm use the direct runtime owner and portable closures; fret-ui-app is removed"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())


__all__ = [
    "BoundaryPolicy",
    "PackageBoundary",
    "Violation",
    "check_metadata_profiles",
    "check_removed_fret_ui_app_path",
    "check_repository",
    "load_boundary_policy",
    "load_metadata_profiles",
    "main",
    "scan_ui_source",
    "scan_current_ui_docs",
    "scan_portable_instrumentation_source",
]
