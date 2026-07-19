"""Active-reference scanning for package removals."""

from __future__ import annotations

import os
import re
from pathlib import Path
from typing import Any, Iterable

import _legacy_surface_policy as legacy_surface

from vnext_topology import ledger


ACTIVE_TEXT_SUFFIXES = legacy_surface.TEXT_SUFFIXES
_NEGATED_RETIREMENT_TEMPLATE = (
    r"\b(?:do\s+not|must\s+not|never)\s+"
    r"(?:remove|delete|retire|absorb|supersede)\b[^.\n]{0,120}{name}"
)
_NEGATIVE_REFERENCE_TEMPLATES = (
    r"\b(?:absorb|absorbs|absorbed|delete|deletes|deleted|remove|removes|removed|"
    r"retire|retires|retired|replace|replaces|replaced|supersede|supersedes|"
    r"superseded|merge|merges|merged)\b[^.\n]{0,180}{name}",
    r"\b(?:move|moves|moved|migrate|migrates|migrated)\b[^.\n]{0,140}"
    r"\bfrom\s+[^.\n]{0,80}{name}",
    r"\b(?:no|zero)\s+(?:active\s+)?(?:packages?|crates?|dependencies|dependency|"
    r"consumers?|references?|compatibility|facades?|wrappers?)\b[^.\n]{0,180}{name}",
    r"\b(?:does\s+not|do\s+not|must\s+not|never)\s+"
    r"(?:include|ship|publish|reference|depend\s+on|use)\b[^.\n]{0,160}{name}",
    r"{name}[^.\n]{0,140}\b(?:is|are|was|were|has\s+been|have\s+been|"
    r"will\s+be|must\s+be)?\s*(?:removed|deleted|retired|absorbed|superseded|"
    r"forbidden|unsupported|absent|merge|merged)\b",
    r"{name}[^.\n]{0,140}\b(?:loses?|lost)\s+(?:its\s+)?"
    r"(?:dependency|dependencies|consumer|consumers|owner|ownership)\b",
    r"{name}[^.\n]{0,180}\b(?:has|have)\s+no\s+(?:active\s+)?"
    r"(?:packages?|crates?|dependencies|consumers?|references?|facades?|wrappers?)\b",
    r"\bzero\s+[^.\n]{0,80}{name}\s+(?:dependencies|consumers?|references?)\b",
    r"\b(?:behavior|implementation|evidence|owner|ownership)\s+from\s+"
    r"[^.\n]{0,80}{name}",
)
_HISTORICAL_EVIDENCE_MARKERS = (
    "pre-vnext",
    "historical evidence",
    "historical record",
    "superseded",
    "formerly",
    "previously",
    "that path proved",
    "(done;",
)
_ACTIVE_GUIDANCE_TEMPLATE = (
    r"\b(?:install|use|depend\s+on|add|publish|build|run|retain|keep)\b"
    r"[^.\n]{0,120}{name}"
)
_NEGATED_ACTIVE_GUIDANCE_PREFIX_RE = re.compile(
    r"\b(?:do(?:es)?\s+not|must\s+not|never|no\s+longer)\s*$",
    flags=re.IGNORECASE,
)


def is_active_reference_file(
    root: Path,
    path: Path,
    *,
    historical_workstreams: frozenset[str],
) -> bool:
    try:
        relative = path.relative_to(root)
    except ValueError:
        return False
    if path.suffix not in ACTIVE_TEXT_SUFFIXES and path.name not in {"Cargo.lock", "Cargo.toml"}:
        return False
    if any(part in {".git", "repo-ref", "target"} for part in relative.parts):
        return False
    if relative.parts and relative.parts[0] == "docs":
        if legacy_surface.is_explicitly_historical_doc(
            root,
            path,
            historical_workstreams=historical_workstreams,
        ):
            return False
    if relative.parts and relative.parts[0] == "tools":
        if len(relative.parts) >= 2 and relative.parts[1] in {
            "fixtures",
            "vnext_topology",
        }:
            return False
        is_versioned_surface_allowance = (
            path.name.startswith("legacy_surface_")
            and path.name.endswith("_allowance.toml")
        )
        if path.name.startswith("test_") or path.name in {
            "_legacy_surface_policy.py",
            "check_vnext_topology.py",
            "legacy_surface_allowance.toml",
            "package_disposition.toml",
            "ui_boundary.py",
        } or is_versioned_surface_allowance:
            return False
    return True


def iter_active_reference_files(root: Path) -> Iterable[Path]:
    roots = [
        root / "Cargo.toml",
        root / "Cargo.lock",
        root / "README.md",
        root / "STRATEGY.md",
        root / "release-plz.toml",
        root / ".github",
        root / "apps",
        root / "crates",
        root / "docs",
        root / "ecosystem",
        root / "tools",
    ]
    seen: set[Path] = set()
    historical_workstreams = legacy_surface.historical_workstream_slugs(root)
    for candidate in roots:
        if candidate.is_file():
            paths = [candidate]
        elif candidate.is_dir():
            paths = iter_reference_tree_files(root, candidate)
        else:
            continue
        for path in paths:
            if (
                not path.is_file()
                or path in seen
                or not is_active_reference_file(
                    root,
                    path,
                    historical_workstreams=historical_workstreams,
                )
            ):
                continue
            seen.add(path)
            yield path


def iter_reference_tree_files(root: Path, candidate: Path) -> Iterable[Path]:
    """Walk active roots without descending into paths that no policy can scan."""

    for current, dirnames, filenames in os.walk(candidate):
        current_path = Path(current)
        try:
            relative = current_path.relative_to(root)
        except ValueError:
            continue
        skip_names = {".git", "__pycache__", "repo-ref", "target"}
        if relative.parts[:1] == ("tools",):
            skip_names.update({"fixtures", "vnext_topology"})
        dirnames[:] = [name for name in dirnames if name not in skip_names]
        for name in filenames:
            yield current_path / name


def removed_name_pattern(name: str) -> re.Pattern[str]:
    return re.compile(legacy_surface.crate_name_pattern(name))


def _reference_block(lines: list[str], line_index: int) -> str:
    start = line_index
    while start > 0 and lines[start - 1].strip() and line_index - start < 6:
        start -= 1
    end = line_index + 1
    while end < len(lines) and lines[end].strip() and end - line_index <= 6:
        end += 1
    return " ".join(line.strip() for line in lines[start:end])


def _pattern_for_name(template: str, name_pattern: str) -> str:
    return template.replace("{name}", name_pattern)


def _has_active_guidance(block: str, name_pattern: str) -> bool:
    pattern = re.compile(
        _pattern_for_name(_ACTIVE_GUIDANCE_TEMPLATE, name_pattern),
        flags=re.IGNORECASE,
    )
    for match in pattern.finditer(block):
        prefix = block[max(0, match.start() - 32) : match.start()]
        if _NEGATED_ACTIVE_GUIDANCE_PREFIX_RE.search(prefix) is None:
            return True
    return False


def _is_historical_release_evidence(root: Path, path: Path) -> bool:
    try:
        relative = path.relative_to(root)
    except ValueError:
        return False
    return (
        relative.parts[:2] == ("docs", "release")
        and path.suffix == ".txt"
        and any(token in path.stem for token in ("dry-run", "publish-order", "publish-waves"))
    )


def is_allowed_removed_document_reference(
    root: Path,
    path: Path,
    lines: list[str],
    line_index: int,
    name: str,
) -> bool:
    try:
        relative = path.relative_to(root)
    except ValueError:
        return False
    if relative.parts[:1] != ("docs",):
        return False
    if _is_historical_release_evidence(root, path):
        return True

    escaped_name = legacy_surface.crate_name_pattern(name)
    line = lines[line_index]
    block = _reference_block(lines, line_index)
    if re.search(
        _pattern_for_name(_NEGATED_RETIREMENT_TEMPLATE, escaped_name),
        block,
        flags=re.IGNORECASE,
    ):
        return False
    if _has_active_guidance(block, escaped_name):
        return False
    if any(
        re.search(_pattern_for_name(template, escaped_name), line, flags=re.IGNORECASE)
        for template in _NEGATIVE_REFERENCE_TEMPLATES
    ):
        return True

    if any(
        re.search(_pattern_for_name(template, escaped_name), block, flags=re.IGNORECASE)
        for template in _NEGATIVE_REFERENCE_TEMPLATES
    ):
        return True
    normalized_block = block.lower()
    if not any(marker in normalized_block for marker in _HISTORICAL_EVIDENCE_MARKERS):
        return False
    return True


def check_removed_references(
    config: dict[str, Any], root: Path, violations: list[ledger.Violation]
) -> None:
    entries = config.get("packages")
    if not isinstance(entries, dict):
        return
    removed = {
        name: removed_name_pattern(name)
        for name, entry in entries.items()
        if isinstance(entry, dict) and entry.get("migration_state") == "removed"
    }
    if not removed:
        return

    for path in iter_active_reference_files(root):
        try:
            source = path.read_text(encoding="utf-8", errors="replace")
        except OSError as error:
            ledger.add_violation(
                violations,
                "removed-reference-read-error",
                f"could not scan active reference file ({type(error).__name__})",
                path=path,
            )
            continue
        lines = source.splitlines()
        for line_no, line in enumerate(lines, start=1):
            for name, pattern in removed.items():
                if pattern.search(line) is None:
                    continue
                if is_allowed_removed_document_reference(
                    root,
                    path,
                    lines,
                    line_no - 1,
                    name,
                ):
                    continue
                ledger.add_violation(
                    violations,
                    "removed-package-reference",
                    f"removed package {name!r} remains referenced",
                    path=path,
                    line_no=line_no,
                )
